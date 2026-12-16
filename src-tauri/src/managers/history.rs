use anyhow::{anyhow, Result};
use chrono::{DateTime, Local, NaiveDate, Utc};
use log::{debug, error, info, warn};
use rusqlite::{params, Connection, OptionalExtension};
use rusqlite_migration::{MigrationDefinitionError, Migrations, M};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tempfile::TempPath;

use crate::language_detection::{LanguageDecision, LanguageSource};

/// Database migrations for transcription history.
/// Each migration is applied in order. The library tracks which migrations
/// have been applied using SQLite's user_version pragma.
///
/// Note: For users upgrading from tauri-plugin-sql, migrate_from_tauri_plugin_sql()
/// converts the old _sqlx_migrations table tracking to the user_version pragma,
/// ensuring migrations don't re-run on existing databases.
static MIGRATIONS: &[M] = &[
    M::up(
        "CREATE TABLE IF NOT EXISTS transcription_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_name TEXT NOT NULL,
            timestamp INTEGER NOT NULL,
            saved BOOLEAN NOT NULL DEFAULT 0,
            title TEXT NOT NULL,
            transcription_text TEXT NOT NULL
        );",
    ),
    M::up("ALTER TABLE transcription_history ADD COLUMN post_processed_text TEXT;"),
    M::up("ALTER TABLE transcription_history ADD COLUMN post_process_prompt TEXT;"),
    M::up("ALTER TABLE transcription_history ADD COLUMN post_process_requested BOOLEAN NOT NULL DEFAULT 0;"),
    // One row per day with any dictation. Kept apart from the history so the
    // totals survive its pruning.
    M::up(
        "CREATE TABLE IF NOT EXISTS dictation_days (
            day TEXT PRIMARY KEY,
            words INTEGER NOT NULL DEFAULT 0,
            speaking_ms INTEGER NOT NULL DEFAULT 0
        );",
    ),
];

/// Nullable columns added outside [`MIGRATIONS`]; see
/// [`HistoryManager::apply_migrations`].
const ADDED_COLUMNS: &[&str] = &[
    "source_name",
    "language",
    "language_source",
    "status",
    "pasted_text",
];

/// How much of each paste the user changed afterwards: one row per paste the
/// app tried to follow (`learning::follow_paste`), with word counts and no
/// text. The counts are null for a paste whose field could not be read.
/// Created outside [`MIGRATIONS`] for the same reason as the columns above.
const PASTE_EDITS_TABLE: &str = "CREATE TABLE IF NOT EXISTS paste_edits (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp INTEGER NOT NULL,
    ended TEXT NOT NULL,
    words INTEGER,
    substituted INTEGER,
    deleted INTEGER,
    inserted INTEGER,
    repunctuated INTEGER
);";

/// Rows of `paste_edits` kept; the oldest go first.
const PASTE_EDITS_KEPT: i64 = 5_000;

/// `status` of a dictation that was cancelled and kept so it can be
/// recovered. Any other entry has no status.
const STATUS_CANCELLED: &str = "cancelled";

/// Every column a [`HistoryEntry`] is read from.
const ENTRY_COLUMNS: &str = "id, file_name, timestamp, saved, title, transcription_text, \
    post_processed_text, post_process_prompt, post_process_requested, source_name, language, \
    language_source, status, pasted_text";

/// What the home screen shows about all dictation so far.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct DictationStats {
    pub words: i64,
    /// Time spent speaking, as measured from the recorded audio.
    pub speaking_ms: i64,
    /// Days in a row with at least one dictation, counting today or, when
    /// there is none yet today, up to yesterday.
    pub streak_days: i64,
}

/// How much the user had to correct what was pasted, over some stretch of
/// time. Counts only.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct EditSummary {
    /// Pastes the app tried to follow.
    pub pastes: i64,
    /// Those whose field could be read to their end.
    pub followed: i64,
    /// Followed pastes the user left as they were.
    pub untouched: i64,
    /// Words of the followed pastes.
    pub words: i64,
    /// Those of them the user replaced or took out.
    pub corrected_words: i64,
}

/// Consecutive days ending today, or yesterday when today has none yet.
/// `days` holds every day with a dictation, in any order.
fn streak_ending(today: NaiveDate, days: &[NaiveDate]) -> i64 {
    let has = |day: NaiveDate| days.contains(&day);
    let mut day = if has(today) {
        today
    } else {
        match today.pred_opt() {
            Some(yesterday) if has(yesterday) => yesterday,
            _ => return 0,
        }
    };
    let mut streak = 0;
    while has(day) {
        streak += 1;
        match day.pred_opt() {
            Some(previous) => day = previous,
            None => break,
        }
    }
    streak
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct PaginatedHistory {
    pub entries: Vec<HistoryEntry>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
#[serde(tag = "action")]
pub enum HistoryUpdatePayload {
    #[serde(rename = "added")]
    Added { entry: HistoryEntry },
    #[serde(rename = "updated")]
    Updated { entry: HistoryEntry },
    #[serde(rename = "deleted")]
    Deleted { id: i64 },
    #[serde(rename = "toggled")]
    Toggled { id: i64 },
    /// Every entry went at once.
    #[serde(rename = "cleared")]
    Cleared,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct HistoryEntry {
    pub id: i64,
    pub file_name: String,
    pub timestamp: i64,
    pub saved: bool,
    pub title: String,
    pub transcription_text: String,
    pub post_processed_text: Option<String>,
    /// The text as it went into the app, after the output rules (dictionary
    /// corrections, text shortcuts, tone) and joined to the field. `None` for
    /// an entry that was never pasted: an older one, a file, a dictation
    /// transcribed again. The clipboard's text that "paste clipboard" put
    /// after it is not the speaker's, and is never in here.
    pub pasted_text: Option<String>,
    pub post_process_prompt: Option<String>,
    pub post_process_requested: bool,
    /// The name of the file this entry was transcribed from; `None` for a
    /// dictation.
    pub source_name: Option<String>,
    /// The language it was transcribed in, when known.
    pub language: Option<String>,
    /// How that language was chosen; `None` before it was recorded.
    pub language_source: Option<LanguageSource>,
    /// A dictation the user cancelled, kept untranscribed so they can
    /// recover it.
    pub cancelled: bool,
}

impl HistoryEntry {
    /// The entry's text as the user last saw it: what was pasted, else the
    /// cleaned text, else the transcript. `textOf` in useDictations.ts is the
    /// same choice for the window.
    pub fn shown_text(&self) -> &str {
        [&self.pasted_text, &self.post_processed_text]
            .into_iter()
            .filter_map(|text| text.as_deref())
            .map(str::trim)
            .find(|text| !text.is_empty())
            .unwrap_or(self.transcription_text.trim())
    }
}

pub struct HistoryManager {
    app_handle: AppHandle,
    recordings_dir: PathBuf,
    db_path: PathBuf,
    transcriptions: Transcriptions,
}

/// The transcription an entry is saved with, by its number.
pub const FIRST_TRANSCRIPTION: u64 = 0;

/// How many times each entry was transcribed again since the app started, so
/// that a text written for one transcript is not kept on the next, which may
/// well say the same.
#[derive(Default)]
struct Transcriptions(Mutex<HashMap<i64, u64>>);

impl Transcriptions {
    fn counts(&self) -> MutexGuard<'_, HashMap<i64, u64>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `write`, which replaces the transcript of `id` and says whether
    /// it did. The number of the one it wrote, if so.
    fn replace<E>(
        &self,
        id: i64,
        write: impl FnOnce() -> std::result::Result<bool, E>,
    ) -> std::result::Result<Option<u64>, E> {
        let mut counts = self.counts();
        if !write()? {
            return Ok(None);
        }
        let count = counts.entry(id).or_insert(FIRST_TRANSCRIPTION);
        *count += 1;
        Ok(Some(*count))
    }

    /// Runs `write` if `id` still has its transcription number `count`.
    fn while_still<T>(&self, id: i64, count: u64, write: impl FnOnce() -> T) -> Option<T> {
        let counts = self.counts();
        (counts.get(&id).copied().unwrap_or(FIRST_TRANSCRIPTION) == count).then(write)
    }
}

/// A transcription's language as its two columns.
fn split_language(language: Option<LanguageDecision>) -> (Option<String>, Option<LanguageSource>) {
    match language {
        Some(decision) => (decision.language, Some(decision.source)),
        None => (None, None),
    }
}

/// Lets the window load the recordings, to play a dictation back: the files
/// right in `recordings_dir`, not its subfolders. The asset protocol's scope
/// is empty in `tauri.conf.json`, so this is all the app opens to the window.
/// Tauri itself adds the files a person picks in a dialog or drops on the
/// window, for as long as the app runs.
fn allow_playback<R: tauri::Runtime>(
    app: &impl Manager<R>,
    recordings_dir: &std::path::Path,
) -> Result<()> {
    app.asset_protocol_scope()
        .allow_directory(recordings_dir, false)?;
    Ok(())
}

fn recording_path(dir: &Path, name: &str) -> Result<PathBuf> {
    let file = Path::new(name);
    if file.file_name() != Some(name.as_ref()) || file.extension() != Some("wav".as_ref()) {
        anyhow::bail!("Invalid recording name");
    }
    let path = dir.join(file);
    if path.is_symlink() {
        anyhow::bail!("A recording cannot be a symbolic link");
    }
    Ok(path)
}

// Recheck retention eligibility at deletion time. Roll back the row if the
// recording cannot be removed, so the user can see it and retry.
fn delete_recording(conn: &mut Connection, dir: &Path, id: i64, explicit: bool) -> Result<bool> {
    let tx = conn.transaction()?;
    let name = tx
        .query_row(
            "DELETE FROM transcription_history WHERE id = ?1
         AND (?2 OR (saved = 0 AND source_name IS NULL)) RETURNING file_name",
            params![id, explicit],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    let Some(name) = name else {
        return Ok(false);
    };
    if let Err(e) = fs::remove_file(recording_path(dir, &name)?) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into());
        }
    }
    tx.commit()?;
    Ok(true)
}

impl HistoryManager {
    pub fn new(app_handle: &AppHandle) -> Result<Self> {
        // Create recordings directory in app data dir
        let app_data_dir = crate::portable::app_data_dir(app_handle)?;
        let recordings_dir = app_data_dir.join("recordings");
        let db_path = app_data_dir.join("history.db");

        crate::portable::private_directory(&recordings_dir)?;
        allow_playback(app_handle, &recordings_dir)?;

        let manager = Self {
            app_handle: app_handle.clone(),
            recordings_dir,
            db_path,
            transcriptions: Transcriptions::default(),
        };

        // Initialize database and run migrations synchronously
        manager.init_database()?;

        Ok(manager)
    }

    fn init_database(&self) -> Result<()> {
        let mut conn = self.get_connection()?;

        // Handle migration from tauri-plugin-sql to rusqlite_migration
        // tauri-plugin-sql used _sqlx_migrations table, rusqlite_migration uses user_version pragma
        self.migrate_from_tauri_plugin_sql(&conn)?;

        // Validate migrations in debug builds
        #[cfg(debug_assertions)]
        Migrations::new(MIGRATIONS.to_vec())
            .validate()
            .expect("Invalid migrations");

        // Get current version before migration
        let version_before: i32 =
            conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        debug!("Database version before migration: {}", version_before);

        Self::apply_migrations(&mut conn)?;

        // Get version after migration
        let version_after: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

        if version_after > version_before {
            info!(
                "Database migrated from version {} to {}",
                version_before, version_after
            );
        } else {
            debug!("Database already at latest version {}", version_after);
        }

        Ok(())
    }

    /// Bring the schema up to date. A newer Handy's database opens as is:
    /// migrations only add columns, and every query names its columns.
    fn apply_migrations(conn: &mut Connection) -> Result<()> {
        match Migrations::new(MIGRATIONS.to_vec()).to_latest(conn) {
            Err(rusqlite_migration::Error::MigrationDefinition(
                MigrationDefinitionError::DatabaseTooFarAhead,
            )) => {
                warn!("history.db is from a newer version of Handy; opening it without migrating")
            }
            other => other?,
        }

        // Not a migration: a higher user_version makes released builds refuse
        // the database, while an extra nullable column is invisible to them.
        for column in ADDED_COLUMNS {
            if !Self::has_column(conn, column)? {
                conn.execute(
                    &format!("ALTER TABLE transcription_history ADD COLUMN {column} TEXT"),
                    [],
                )?;
                info!("Added the {column} column to transcription history");
            }
        }
        conn.execute_batch(PASTE_EDITS_TABLE)?;

        Ok(())
    }

    fn has_column(conn: &Connection, name: &str) -> Result<bool> {
        Ok(conn.query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('transcription_history') WHERE name = ?1",
            [name],
            |row| row.get(0),
        )?)
    }

    /// Migrate from tauri-plugin-sql's migration tracking to rusqlite_migration's.
    /// tauri-plugin-sql used a _sqlx_migrations table, while rusqlite_migration uses
    /// SQLite's user_version pragma. This function checks if the old system was in use
    /// and sets the user_version accordingly so migrations don't re-run.
    fn migrate_from_tauri_plugin_sql(&self, conn: &Connection) -> Result<()> {
        // Check if the old _sqlx_migrations table exists
        let has_sqlx_migrations: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='_sqlx_migrations'",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);

        if !has_sqlx_migrations {
            return Ok(());
        }

        // Check current user_version
        let current_version: i32 =
            conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

        if current_version > 0 {
            // Already migrated to rusqlite_migration system
            return Ok(());
        }

        // Get the highest version from the old migrations table
        let old_version: i32 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations WHERE success = 1",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);

        if old_version > 0 {
            info!(
                "Migrating from tauri-plugin-sql (version {}) to rusqlite_migration",
                old_version
            );

            // Set user_version to match the old migration state
            conn.pragma_update(None, "user_version", old_version)?;

            // Optionally drop the old migrations table (keeping it doesn't hurt)
            // conn.execute("DROP TABLE IF EXISTS _sqlx_migrations", [])?;

            info!(
                "Migration tracking converted: user_version set to {}",
                old_version
            );
        }

        Ok(())
    }

    fn get_connection(&self) -> Result<Connection> {
        let conn = Connection::open(&self.db_path)?;
        conn.pragma_update(None, "secure_delete", true)?;
        Ok(conn)
    }

    /// Count a finished dictation towards the home screen's totals.
    pub fn record_dictation(&self, words: usize, speaking_ms: u64) -> Result<()> {
        if words == 0 {
            return Ok(());
        }
        let day = Local::now().format("%Y-%m-%d").to_string();
        self.get_connection()?.execute(
            "INSERT INTO dictation_days (day, words, speaking_ms) VALUES (?1, ?2, ?3)
             ON CONFLICT(day) DO UPDATE SET
                 words = words + excluded.words,
                 speaking_ms = speaking_ms + excluded.speaking_ms",
            params![day, words as i64, speaking_ms as i64],
        )?;
        Ok(())
    }

    /// Keeps what the user did to a paste, in word counts (`None` for a
    /// paste that could not be followed), and how the session `ended`.
    pub fn record_paste_edits(
        &self,
        stats: Option<&crate::learning::rules::EditStats>,
        ended: &str,
    ) -> Result<()> {
        Self::insert_paste_edits(&self.get_connection()?, stats, ended)
    }

    fn insert_paste_edits(
        conn: &Connection,
        stats: Option<&crate::learning::rules::EditStats>,
        ended: &str,
    ) -> Result<()> {
        let count = |pick: fn(&crate::learning::rules::EditStats) -> usize| {
            stats.map(|stats| pick(stats) as i64)
        };
        conn.execute(
            "INSERT INTO paste_edits
                 (timestamp, ended, words, substituted, deleted, inserted, repunctuated)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                Utc::now().timestamp(),
                ended,
                count(|stats| stats.words),
                count(|stats| stats.substituted),
                count(|stats| stats.deleted),
                count(|stats| stats.inserted),
                count(|stats| stats.repunctuated),
            ],
        )?;
        conn.execute(
            "DELETE FROM paste_edits WHERE id <= (SELECT MAX(id) FROM paste_edits) - ?1",
            [PASTE_EDITS_KEPT],
        )?;
        Ok(())
    }

    /// How much the pastes since `since` (a Unix time) had to be corrected.
    pub fn edit_summary(&self, since: i64) -> Result<EditSummary> {
        Self::edit_summary_with_conn(&self.get_connection()?, since)
    }

    fn edit_summary_with_conn(conn: &Connection, since: i64) -> Result<EditSummary> {
        Ok(conn.query_row(
            "SELECT COUNT(*),
                    COUNT(words),
                    COALESCE(SUM(substituted + deleted = 0 AND inserted = 0), 0),
                    COALESCE(SUM(words), 0),
                    COALESCE(SUM(substituted + deleted), 0)
             FROM paste_edits WHERE timestamp >= ?1",
            [since],
            |row| {
                Ok(EditSummary {
                    pastes: row.get(0)?,
                    followed: row.get(1)?,
                    untouched: row.get(2)?,
                    words: row.get(3)?,
                    corrected_words: row.get(4)?,
                })
            },
        )?)
    }

    pub fn dictation_stats(&self) -> Result<DictationStats> {
        let conn = self.get_connection()?;
        let (words, speaking_ms) = conn.query_row(
            "SELECT COALESCE(SUM(words), 0), COALESCE(SUM(speaking_ms), 0) FROM dictation_days",
            [],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )?;
        let days = conn
            .prepare("SELECT day FROM dictation_days")?
            .query_map([], |row| row.get::<_, String>(0))?
            .filter_map(|day| day.ok())
            .filter_map(|day| NaiveDate::parse_from_str(&day, "%Y-%m-%d").ok())
            .collect::<Vec<_>>();
        Ok(DictationStats {
            words,
            speaking_ms,
            streak_days: streak_ending(Local::now().date_naive(), &days),
        })
    }

    fn map_history_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
        Ok(HistoryEntry {
            id: row.get("id")?,
            file_name: row.get("file_name")?,
            timestamp: row.get("timestamp")?,
            saved: row.get("saved")?,
            title: row.get("title")?,
            transcription_text: row.get("transcription_text")?,
            post_processed_text: row.get("post_processed_text")?,
            pasted_text: row.get("pasted_text")?,
            post_process_prompt: row.get("post_process_prompt")?,
            post_process_requested: row.get("post_process_requested")?,
            source_name: row.get("source_name")?,
            language: row.get("language")?,
            language_source: row
                .get::<_, Option<String>>("language_source")?
                .as_deref()
                .and_then(LanguageSource::parse),
            cancelled: row.get::<_, Option<String>>("status")?.as_deref() == Some(STATUS_CANCELLED),
        })
    }

    pub fn stage_recording(&self, samples: &[f32]) -> Result<TempPath> {
        crate::audio_toolkit::save_wav_file(&self.recordings_dir, samples)
    }

    pub fn save_entry(
        &self,
        recording: TempPath,
        transcription_text: String,
        post_process_requested: bool,
        post_processed_text: Option<String>,
        post_process_prompt: Option<String>,
        language: Option<LanguageDecision>,
    ) -> Result<HistoryEntry> {
        let (language, language_source) = split_language(language);
        let entry = self.insert_entry(
            recording,
            HistoryEntry {
                id: 0,
                file_name: String::new(),
                timestamp: Utc::now().timestamp(),
                saved: false,
                title: String::new(),
                transcription_text,
                post_processed_text,
                pasted_text: None,
                post_process_prompt,
                post_process_requested,
                source_name: None,
                language,
                language_source,
                cancelled: false,
            },
        )?;

        self.cleanup_old_entries()?;

        Ok(entry)
    }

    /// Keep a cancelled dictation so the user can still recover it.
    pub fn save_cancelled_entry(&self, recording: TempPath) -> Result<HistoryEntry> {
        let entry = self.insert_entry(
            recording,
            HistoryEntry {
                id: 0,
                file_name: String::new(),
                timestamp: Utc::now().timestamp(),
                saved: false,
                title: String::new(),
                transcription_text: String::new(),
                post_processed_text: None,
                pasted_text: None,
                post_process_prompt: None,
                post_process_requested: false,
                source_name: None,
                language: None,
                language_source: None,
                cancelled: true,
            },
        )?;
        self.cleanup_old_entries()?;
        Ok(entry)
    }

    /// Save the entry for an imported file.
    /// Retention never removes it (only deleting it does); never
    /// post-processed.
    pub fn save_file_entry(
        &self,
        recording: TempPath,
        source_name: String,
    ) -> Result<HistoryEntry> {
        self.insert_entry(
            recording,
            HistoryEntry {
                id: 0,
                file_name: String::new(),
                timestamp: Utc::now().timestamp(),
                saved: false,
                title: String::new(),
                transcription_text: String::new(),
                post_processed_text: None,
                pasted_text: None,
                post_process_prompt: None,
                post_process_requested: false,
                source_name: Some(source_name),
                language: None,
                language_source: None,
                cancelled: false,
            },
        )
    }

    /// Insert `entry`, filling in its id and title, and announce it.
    fn insert_entry(
        &self,
        mut recording: TempPath,
        mut entry: HistoryEntry,
    ) -> Result<HistoryEntry> {
        entry.file_name = recording
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow!("Invalid recording name"))?
            .to_owned();
        entry.title = self.format_timestamp_title(entry.timestamp);

        let conn = self.get_connection()?;
        conn.execute(
            "INSERT INTO transcription_history (
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested,
                source_name,
                language,
                language_source,
                status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                &entry.file_name,
                entry.timestamp,
                entry.saved,
                &entry.title,
                &entry.transcription_text,
                &entry.post_processed_text,
                &entry.post_process_prompt,
                entry.post_process_requested,
                &entry.source_name,
                &entry.language,
                entry.language_source.map(LanguageSource::as_str),
                entry.cancelled.then_some(STATUS_CANCELLED),
            ],
        )?;
        recording.disable_cleanup(true);
        entry.id = conn.last_insert_rowid();

        debug!("Saved history entry with id {}", entry.id);

        // Emit typed event for real-time frontend updates
        if let Err(e) = (HistoryUpdatePayload::Added {
            entry: entry.clone(),
        })
        .emit(&self.app_handle)
        {
            error!("Failed to emit history-updated event: {}", e);
        }

        Ok(entry)
    }

    /// Update an existing history entry with new transcription results (used
    /// by retry and recovery). A recovered cancelled dictation becomes an
    /// ordinary one. What an earlier transcript pasted is forgotten: it is not
    /// what this one says. Returns the number of this transcription, for
    /// [`Self::set_pasted_text`].
    pub fn update_transcription(
        &self,
        id: i64,
        transcription_text: String,
        post_processed_text: Option<String>,
        post_process_prompt: Option<String>,
        language: Option<LanguageDecision>,
    ) -> Result<u64> {
        let (language, language_source) = split_language(language);
        let conn = self.get_connection()?;
        let count = self.transcriptions.replace(id, || {
            conn.execute(
                "UPDATE transcription_history
             SET transcription_text = ?1,
                 post_processed_text = ?2,
                 post_process_prompt = ?3,
                 language = ?4,
                 language_source = ?5,
                 pasted_text = NULL,
                 status = NULL
             WHERE id = ?6",
                params![
                    transcription_text,
                    post_processed_text,
                    post_process_prompt,
                    language,
                    language_source.map(LanguageSource::as_str),
                    id
                ],
            )
            .map(|updated| updated > 0)
        })?;

        let Some(count) = count else {
            return Err(anyhow!("History entry {} not found", id));
        };

        debug!("Updated transcription for history entry {}", id);
        self.announce_update(&conn, id)?;
        Ok(count)
    }

    /// Reads entry `id` again and tells the window it changed.
    fn announce_update(&self, conn: &Connection, id: i64) -> Result<HistoryEntry> {
        let entry = conn.query_row(
            &format!("SELECT {ENTRY_COLUMNS} FROM transcription_history WHERE id = ?1"),
            params![id],
            Self::map_history_entry,
        )?;
        if let Err(e) = (HistoryUpdatePayload::Updated {
            entry: entry.clone(),
        })
        .emit(&self.app_handle)
        {
            error!("Failed to emit history-updated event: {}", e);
        }
        Ok(entry)
    }

    /// Keeps the text of entry `id` as it was written to be pasted, from its
    /// transcription number `count` ([`FIRST_TRANSCRIPTION`], or the one
    /// [`Self::update_transcription`] gave). An entry that is gone by now (the
    /// retention limit can be zero) is not an error, nor one transcribed
    /// again meanwhile: it is left alone.
    pub fn set_pasted_text(&self, id: i64, count: u64, text: &str) -> Result<()> {
        let conn = self.get_connection()?;
        let kept = self.transcriptions.while_still(id, count, || {
            Self::set_pasted_text_with_conn(&conn, id, text)
        });
        if kept.transpose()?.unwrap_or(false) {
            self.announce_update(&conn, id)?;
        }
        Ok(())
    }

    fn set_pasted_text_with_conn(conn: &Connection, id: i64, text: &str) -> Result<bool> {
        if text.trim().is_empty() {
            return Ok(false);
        }
        Ok(conn.execute(
            "UPDATE transcription_history SET pasted_text = ?1 WHERE id = ?2",
            params![text, id],
        )? > 0)
    }

    pub fn cleanup_old_entries(&self) -> Result<()> {
        let retention_period = crate::settings::get_recording_retention_period(&self.app_handle);

        match retention_period {
            crate::settings::RecordingRetentionPeriod::Never => {
                // Don't delete anything
                Ok(())
            }
            crate::settings::RecordingRetentionPeriod::PreserveLimit => {
                // Use the old count-based logic with history_limit
                let limit = crate::settings::get_history_limit(&self.app_handle);
                self.cleanup_by_count(limit)
            }
            _ => {
                // Use time-based logic
                self.cleanup_by_time(retention_period)
            }
        }
    }

    fn delete_entries_and_files(&self, entries: &[i64]) -> Result<usize> {
        let mut conn = self.get_connection()?;
        let mut count = 0;
        let mut failure = None;
        for &id in entries {
            match delete_recording(&mut conn, &self.recordings_dir, id, false) {
                Ok(true) => count += 1,
                Ok(false) => (),
                Err(err) => failure = Some(err),
            }
        }
        failure.map_or(Ok(count), Err)
    }

    fn cleanup_by_count(&self, limit: usize) -> Result<()> {
        let conn = self.get_connection()?;

        // Unsaved dictations, newest first. Transcribed files are only ever
        // deleted explicitly, and don't count toward the limit.
        let mut stmt = conn.prepare(
            "SELECT id FROM transcription_history WHERE saved = 0 AND source_name IS NULL ORDER BY timestamp DESC, id DESC"
        )?;

        let entries = stmt
            .query_map([], |row| row.get::<_, i64>("id"))?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        if entries.len() > limit {
            let entries_to_delete = &entries[limit..];
            let deleted_count = self.delete_entries_and_files(entries_to_delete)?;

            if deleted_count > 0 {
                debug!("Cleaned up {} old history entries by count", deleted_count);
            }
        }

        Ok(())
    }

    fn cleanup_by_time(
        &self,
        retention_period: crate::settings::RecordingRetentionPeriod,
    ) -> Result<()> {
        let conn = self.get_connection()?;

        // Calculate cutoff timestamp (current time minus retention period)
        let now = Utc::now().timestamp();
        let cutoff_timestamp = match retention_period {
            crate::settings::RecordingRetentionPeriod::Days3 => now - (3 * 24 * 60 * 60), // 3 days in seconds
            crate::settings::RecordingRetentionPeriod::Weeks2 => now - (2 * 7 * 24 * 60 * 60), // 2 weeks in seconds
            crate::settings::RecordingRetentionPeriod::Months3 => now - (3 * 30 * 24 * 60 * 60), // 3 months in seconds (approximate)
            _ => unreachable!("Should not reach here"),
        };

        // Unsaved dictations older than the cutoff; transcribed files are only
        // ever deleted explicitly.
        let mut stmt = conn.prepare(
            "SELECT id FROM transcription_history WHERE saved = 0 AND source_name IS NULL AND timestamp < ?1",
        )?;

        let entries_to_delete = stmt
            .query_map(params![cutoff_timestamp], |row| row.get::<_, i64>("id"))?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let deleted_count = self.delete_entries_and_files(&entries_to_delete)?;

        if deleted_count > 0 {
            debug!(
                "Cleaned up {} old history entries based on retention period",
                deleted_count
            );
        }

        Ok(())
    }

    pub async fn get_history_entries(
        &self,
        cursor: Option<i64>,
        limit: Option<usize>,
    ) -> Result<PaginatedHistory> {
        let conn = self.get_connection()?;
        let limit = limit.map(|l| l.min(100));

        let mut entries: Vec<HistoryEntry> = match (cursor, limit) {
            (Some(cursor_id), Some(lim)) => {
                let fetch_count = (lim + 1) as i64;
                let mut stmt = conn.prepare(&format!(
                    "SELECT {ENTRY_COLUMNS}
                     FROM transcription_history
                     WHERE id < ?1
                     ORDER BY id DESC
                     LIMIT ?2"
                ))?;
                let result = stmt
                    .query_map(params![cursor_id, fetch_count], Self::map_history_entry)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                result
            }
            (None, Some(lim)) => {
                let fetch_count = (lim + 1) as i64;
                let mut stmt = conn.prepare(&format!(
                    "SELECT {ENTRY_COLUMNS}
                     FROM transcription_history
                     ORDER BY id DESC
                     LIMIT ?1"
                ))?;
                let result = stmt
                    .query_map(params![fetch_count], Self::map_history_entry)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                result
            }
            (_, None) => {
                let mut stmt = conn.prepare(&format!(
                    "SELECT {ENTRY_COLUMNS}
                     FROM transcription_history
                     ORDER BY id DESC"
                ))?;
                let result = stmt
                    .query_map([], Self::map_history_entry)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                result
            }
        };

        let has_more = limit.is_some_and(|lim| entries.len() > lim);
        if has_more {
            entries.pop();
        }

        Ok(PaginatedHistory { entries, has_more })
    }

    #[cfg(test)]
    fn get_latest_entry_with_conn(conn: &Connection) -> Result<Option<HistoryEntry>> {
        let mut stmt = conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS}
             FROM transcription_history
             ORDER BY timestamp DESC
             LIMIT 1"
        ))?;

        let entry = stmt.query_row([], Self::map_history_entry).optional()?;
        Ok(entry)
    }

    /// Get the latest dictation with non-empty transcription text. Files are
    /// left out: a long file's transcript is never the "last transcript".
    pub fn get_latest_completed_entry(&self) -> Result<Option<HistoryEntry>> {
        let conn = self.get_connection()?;
        Self::get_latest_completed_entry_with_conn(&conn)
    }

    fn get_latest_completed_entry_with_conn(conn: &Connection) -> Result<Option<HistoryEntry>> {
        let mut stmt = conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS}
             FROM transcription_history
             WHERE transcription_text != '' AND source_name IS NULL
             ORDER BY timestamp DESC
             LIMIT 1"
        ))?;

        let entry = stmt.query_row([], Self::map_history_entry).optional()?;
        Ok(entry)
    }

    pub async fn toggle_saved_status(&self, id: i64) -> Result<()> {
        let conn = self.get_connection()?;

        // Get current saved status
        let current_saved: bool = conn.query_row(
            "SELECT saved FROM transcription_history WHERE id = ?1",
            params![id],
            |row| row.get("saved"),
        )?;

        let new_saved = !current_saved;

        conn.execute(
            "UPDATE transcription_history SET saved = ?1 WHERE id = ?2",
            params![new_saved, id],
        )?;

        debug!("Toggled saved status for entry {}: {}", id, new_saved);

        // Emit history updated event
        if let Err(e) = (HistoryUpdatePayload::Toggled { id }).emit(&self.app_handle) {
            error!("Failed to emit history-updated event: {}", e);
        }

        Ok(())
    }

    pub fn get_audio_file_path(&self, file_name: &str) -> Result<PathBuf> {
        recording_path(&self.recordings_dir, file_name)
    }

    pub async fn get_entry_by_id(&self, id: i64) -> Result<Option<HistoryEntry>> {
        let conn = self.get_connection()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS}
             FROM transcription_history
             WHERE id = ?1"
        ))?;

        let entry = stmt.query_row([id], Self::map_history_entry).optional()?;

        Ok(entry)
    }

    /// The id of every entry, saved ones and transcribed files included.
    pub fn all_ids(&self) -> Result<Vec<i64>> {
        let conn = self.get_connection()?;
        let mut stmt = conn.prepare("SELECT id FROM transcription_history")?;
        let ids = stmt
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    }

    /// "Delete all dictations": every entry and its recording, whatever the
    /// retention spares. The day figures of the summary are counts with no
    /// text, and stay. An entry whose recording cannot be removed is kept,
    /// and the error returned once the others are gone.
    pub fn delete_all(&self) -> Result<usize> {
        let ids = self.all_ids()?;
        let mut conn = self.get_connection()?;
        let mut count = 0;
        let mut failure = None;
        for id in ids {
            match delete_recording(&mut conn, &self.recordings_dir, id, true) {
                Ok(true) => count += 1,
                Ok(false) => (),
                Err(err) => failure = Some(err),
            }
        }
        debug!("Deleted the whole history: {count} entries");
        if let Err(e) = HistoryUpdatePayload::Cleared.emit(&self.app_handle) {
            error!("Failed to emit history-updated event: {}", e);
        }
        failure.map_or(Ok(count), Err)
    }

    pub async fn delete_entry(&self, id: i64) -> Result<()> {
        delete_recording(&mut self.get_connection()?, &self.recordings_dir, id, true)?;

        debug!("Deleted history entry with id: {}", id);

        // Emit history updated event
        if let Err(e) = (HistoryUpdatePayload::Deleted { id }).emit(&self.app_handle) {
            error!("Failed to emit history-updated event: {}", e);
        }

        Ok(())
    }

    fn format_timestamp_title(&self, timestamp: i64) -> String {
        if let Some(utc_datetime) = DateTime::from_timestamp(timestamp, 0) {
            // Convert UTC to local timezone
            let local_datetime = utc_datetime.with_timezone(&Local);
            local_datetime.format("%B %e, %Y - %l:%M%p").to_string()
        } else {
            format!("Recording {}", timestamp)
        }
    }
}

#[cfg(test)]
mod tests {
    use tauri::Manager;

    #[test]
    fn a_text_written_for_an_earlier_transcription_is_not_kept() {
        let transcriptions = Transcriptions::default();
        let write = |count| transcriptions.while_still(7, count, || ()).is_some();
        assert!(write(FIRST_TRANSCRIPTION));
        // A retry that writes nothing leaves the one there was.
        assert_eq!(transcriptions.replace(7, || Err("failed")), Err("failed"));
        assert_eq!(transcriptions.replace(7, || Ok::<_, ()>(false)), Ok(None));
        assert!(write(FIRST_TRANSCRIPTION));
        // Transcribed again, with whatever text, before the first one's
        // writer gets to run; and once more.
        let second = transcriptions
            .replace(7, || Ok::<_, ()>(true))
            .unwrap()
            .unwrap();
        assert!(!write(FIRST_TRANSCRIPTION));
        assert!(write(second));
        let third = transcriptions
            .replace(7, || Ok::<_, ()>(true))
            .unwrap()
            .unwrap();
        assert!(!write(second) && write(third));
        // Another entry goes its own way.
        assert!(transcriptions
            .while_still(8, FIRST_TRANSCRIPTION, || ())
            .is_some());
    }

    #[test]
    fn the_window_can_load_a_recording_and_no_other_file() {
        let app = tauri::test::mock_app();
        let data = tempfile::tempdir().expect("temp dir");
        let recordings = data.path().join("recordings");
        std::fs::create_dir_all(recordings.join("inner")).expect("create dirs");
        let file = |path: std::path::PathBuf| {
            std::fs::write(&path, b"x").expect("write file");
            path
        };
        let recording = file(recordings.join("cotorra-1.wav"));
        let nested = file(recordings.join("inner").join("cotorra-2.wav"));
        let database = file(data.path().join("history.db"));
        let settings = file(data.path().join("settings_store.json"));

        let scope = app.asset_protocol_scope();
        assert!(
            !scope.is_allowed(&recording),
            "nothing is served before the recordings are allowed"
        );

        super::allow_playback(&app, &recordings).expect("allow playback");

        assert!(scope.is_allowed(&recording));
        assert!(!scope.is_allowed(&nested));
        assert!(!scope.is_allowed(&database));
        assert!(!scope.is_allowed(&settings));
        assert!(!scope.is_allowed(recordings.join("..").join("history.db")));
    }

    /// The settings that keep a script injected into the window from running
    /// or reading files: see `app.security` in `tauri.conf.json`.
    #[test]
    fn the_config_allows_only_the_apps_scripts_and_serves_no_file() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).expect("parse config");
        let security = &config["app"]["security"];

        assert_eq!(security["csp"]["script-src"], "'self'");
        assert_eq!(security["csp"]["default-src"], "'self'");
        assert_eq!(security["csp"]["object-src"], "'none'");
        // Tauri must stay free to add the hash of `index.html`'s inline script
        // to `script-src`, or the policy blocks that script.
        assert_eq!(
            security["dangerousDisableAssetCspModification"],
            serde_json::json!(["style-src"])
        );
        assert_eq!(security["assetProtocol"]["scope"], serde_json::json!([]));
    }

    #[test]
    fn streak_counts_back_from_today_or_yesterday() {
        let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        let today = day(30);
        assert_eq!(super::streak_ending(today, &[]), 0);
        assert_eq!(super::streak_ending(today, &[day(30)]), 1);
        assert_eq!(super::streak_ending(today, &[day(28), day(29), day(30)]), 3);
        // Nothing yet today: yesterday's run still stands.
        assert_eq!(super::streak_ending(today, &[day(28), day(29)]), 2);
        // A gap ends it.
        assert_eq!(super::streak_ending(today, &[day(26), day(27), day(30)]), 1);
        assert_eq!(super::streak_ending(today, &[day(27), day(28)]), 0);
    }

    use super::*;
    use rusqlite::{params, Connection};

    fn setup_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch(
            "CREATE TABLE transcription_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_name TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                saved BOOLEAN NOT NULL DEFAULT 0,
                title TEXT NOT NULL,
                transcription_text TEXT NOT NULL,
                post_processed_text TEXT,
                post_process_prompt TEXT,
                post_process_requested BOOLEAN NOT NULL DEFAULT 0,
                source_name TEXT,
                language TEXT,
                language_source TEXT,
                status TEXT,
                pasted_text TEXT
            );",
        )
        .expect("create transcription_history table");
        conn
    }

    fn insert_entry(conn: &Connection, timestamp: i64, text: &str, post_processed: Option<&str>) {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                format!("handy-{}.wav", timestamp),
                timestamp,
                false,
                format!("Recording {}", timestamp),
                text,
                post_processed,
                Option::<String>::None,
                false,
            ],
        )
        .expect("insert history entry");
    }

    #[test]
    fn failed_removal_keeps_the_entry_for_retry() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut conn = setup_conn();
        insert_entry(&conn, 10, "sample", None);
        let path = dir.path().join("handy-10.wav");
        fs::create_dir(&path)?;
        for explicit in [false, true] {
            assert!(delete_recording(&mut conn, dir.path(), 1, explicit).is_err());
            assert_eq!(
                conn.query_row("SELECT count(*) FROM transcription_history", [], |r| r
                    .get::<_, i64>(0))?,
                1
            );
        }
        fs::remove_dir(path)?;
        assert!(delete_recording(&mut conn, dir.path(), 1, true)?);
        Ok(())
    }

    #[test]
    fn retention_rechecks_saved_and_imported_entries() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut conn = setup_conn();
        for id in 1..=3 {
            insert_entry(&conn, id, "sample", None);
            fs::write(dir.path().join(format!("handy-{id}.wav")), [])?;
        }
        conn.execute(
            "UPDATE transcription_history SET saved = 1 WHERE id = 1",
            [],
        )?;
        conn.execute(
            "UPDATE transcription_history SET source_name = 'input.wav' WHERE id = 2",
            [],
        )?;
        for id in 1..=3 {
            assert_eq!(delete_recording(&mut conn, dir.path(), id, false)?, id == 3);
            assert_eq!(dir.path().join(format!("handy-{id}.wav")).exists(), id != 3);
        }
        assert!(delete_recording(&mut conn, dir.path(), 1, true)?);
        assert!(delete_recording(&mut conn, dir.path(), 2, true)?);
        assert_eq!(dir.path().read_dir()?.count(), 0);
        Ok(())
    }

    #[test]
    fn recordings_must_be_direct_wav_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("example.wav");
        assert_eq!(recording_path(dir.path(), "example.wav")?, path);
        std::os::unix::fs::symlink(path, dir.path().join("link.wav"))?;
        for invalid in ["subfolder/file.wav", "file.txt", "link.wav", "../file.wav"] {
            assert!(recording_path(dir.path(), invalid).is_err());
        }
        Ok(())
    }

    fn user_version(conn: &Connection) -> i32 {
        conn.pragma_query_value(None, "user_version", |row| row.get(0))
            .expect("read user_version")
    }

    fn only_entry(conn: &Connection) -> HistoryEntry {
        HistoryManager::get_latest_completed_entry_with_conn(conn)
            .expect("read the entry")
            .expect("there is one")
    }

    #[test]
    fn an_entry_reads_as_what_was_pasted() {
        let conn = setup_conn();
        insert_entry(&conn, 10, " oí esto ", Some(" Oí esto. "));
        assert_eq!(only_entry(&conn).shown_text(), "Oí esto.");
        // Nothing to paste (the dictation was a command) leaves it as it is.
        assert!(!HistoryManager::set_pasted_text_with_conn(&conn, 1, " \n").expect("no update"));
        assert_eq!(only_entry(&conn).pasted_text, None);

        // With its line break and the space that joined it to the field.
        let pasted = " Oí esto.\nUn saludo, Ana.";
        assert!(HistoryManager::set_pasted_text_with_conn(&conn, 1, pasted).expect("update"));
        let entry = only_entry(&conn);
        assert_eq!(entry.pasted_text.as_deref(), Some(pasted));
        assert_eq!(entry.shown_text(), "Oí esto.\nUn saludo, Ana.");
        assert_eq!(entry.post_processed_text.as_deref(), Some(" Oí esto. "));

        // An entry the retention limit already took.
        assert!(!HistoryManager::set_pasted_text_with_conn(&conn, 2, "x").expect("no row"));
    }

    #[test]
    fn an_entry_without_a_paste_reads_as_before() {
        let conn = setup_conn();
        insert_entry(&conn, 10, " oí esto ", Some("  "));
        assert_eq!(only_entry(&conn).shown_text(), "oí esto");
        conn.execute(
            "UPDATE transcription_history SET post_processed_text = NULL",
            [],
        )
        .expect("update");
        assert_eq!(only_entry(&conn).shown_text(), "oí esto");
    }

    #[test]
    fn migrating_adds_columns_without_raising_the_version() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        for column in ADDED_COLUMNS {
            assert!(HistoryManager::has_column(&conn, column).expect("read table info"));
        }
        assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);

        // Opening it again changes nothing.
        HistoryManager::apply_migrations(&mut conn).expect("migrate again");
        assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);
    }

    #[test]
    fn edits_after_a_paste_are_summed_without_their_words() {
        use crate::learning::rules::edit_stats;
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        let record = |old: &str, new: &str, ended: &str| {
            HistoryManager::insert_paste_edits(&conn, edit_stats(old, new).as_ref(), ended)
                .expect("record")
        };
        record("Llama a Marta mañana.", "Llama a Marta mañana.", "timeout");
        record("Llama a marta mañana.", "Llama a Marta mañana.", "enter");
        record("Mira post hoc aquí.", "Mira PostHog aquí.", "recording");
        HistoryManager::insert_paste_edits(&conn, None, "not_followed").expect("record");

        let summary = HistoryManager::edit_summary_with_conn(&conn, 0).expect("summary");
        assert_eq!(
            summary,
            EditSummary {
                pastes: 4,
                followed: 3,
                untouched: 1,
                words: 12,
                corrected_words: 3,
            }
        );
        let later = Utc::now().timestamp() + 60;
        assert_eq!(
            HistoryManager::edit_summary_with_conn(&conn, later).expect("summary"),
            EditSummary::default()
        );
    }

    #[test]
    fn a_database_from_a_newer_handy_still_opens() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        conn.execute(
            "ALTER TABLE transcription_history ADD COLUMN from_the_future TEXT",
            [],
        )
        .expect("add newer column");
        conn.pragma_update(None, "user_version", MIGRATIONS.len() as i32 + 3)
            .expect("set newer version");

        HistoryManager::apply_migrations(&mut conn).expect("open newer database");
        insert_entry(&conn, 100, "still works", None);
        let entry = HistoryManager::get_latest_entry_with_conn(&conn)
            .expect("fetch latest entry")
            .expect("entry exists");
        assert_eq!(entry.transcription_text, "still works");
    }

    #[test]
    fn reads_the_language_and_ignores_an_unknown_source() {
        let conn = setup_conn();
        let latest = |source: &str| {
            conn.execute(
                "INSERT INTO transcription_history (file_name, timestamp, title, transcription_text, language, language_source)
                 VALUES ('a.wav', (SELECT COUNT(*) FROM transcription_history), 'a', 'hallo', 'de', ?1)",
                [source],
            )
            .expect("insert entry");
            HistoryManager::get_latest_entry_with_conn(&conn)
                .unwrap()
                .unwrap()
        };
        let entry = latest("detected");
        assert_eq!(entry.language.as_deref(), Some("de"));
        assert_eq!(entry.language_source, Some(LanguageSource::Detected));
        assert_eq!(latest("from_the_future").language_source, None);
    }

    #[test]
    fn a_cancelled_dictation_is_marked_and_is_never_the_last_transcript() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "completed", None);
        conn.execute(
            "INSERT INTO transcription_history (file_name, timestamp, title, transcription_text, status)
             VALUES ('c.wav', 200, 'c', '', 'cancelled')",
            [],
        )
        .expect("insert cancelled entry");

        let latest = HistoryManager::get_latest_entry_with_conn(&conn)
            .unwrap()
            .unwrap();
        assert!(latest.cancelled);
        let completed = HistoryManager::get_latest_completed_entry_with_conn(&conn)
            .unwrap()
            .unwrap();
        assert_eq!(completed.transcription_text, "completed");
        assert!(!completed.cancelled);
    }

    #[test]
    fn get_latest_entry_returns_none_when_empty() {
        let conn = setup_conn();
        let entry = HistoryManager::get_latest_entry_with_conn(&conn).expect("fetch latest entry");
        assert!(entry.is_none());
    }

    #[test]
    fn get_latest_entry_returns_newest_entry() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "first", None);
        insert_entry(&conn, 200, "second", Some("processed"));

        let entry = HistoryManager::get_latest_entry_with_conn(&conn)
            .expect("fetch latest entry")
            .expect("entry exists");

        assert_eq!(entry.timestamp, 200);
        assert_eq!(entry.transcription_text, "second");
        assert_eq!(entry.post_processed_text.as_deref(), Some("processed"));
    }

    #[test]
    fn get_latest_completed_entry_skips_empty_entries() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "completed", None);
        insert_entry(&conn, 200, "", None);

        let entry = HistoryManager::get_latest_completed_entry_with_conn(&conn)
            .expect("fetch latest completed entry")
            .expect("completed entry exists");

        assert_eq!(entry.timestamp, 100);
        assert_eq!(entry.transcription_text, "completed");
    }

    #[test]
    fn get_latest_completed_entry_skips_files() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "dictated", None);
        conn.execute(
            "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text, source_name)
             VALUES ('handy-file-1.wav', 200, 1, 'file', 'from a file', 'talk.mp3')",
            [],
        )
        .expect("insert file entry");

        let entry = HistoryManager::get_latest_completed_entry_with_conn(&conn)
            .expect("fetch latest completed entry")
            .expect("completed entry exists");

        assert_eq!(entry.transcription_text, "dictated");
    }
}
