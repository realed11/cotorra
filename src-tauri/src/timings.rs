//! How long each dictation made the speaker wait, kept on this Mac.
//!
//! One row per dictation that reached the paste, in `timings.db` in the
//! app's data folder: the time from the key release to the paste keys, the
//! stages it is made of, and what was ready before the release. Figures and
//! model names only: never the text, its language, nor the app dictated
//! into. Nothing here leaves the Mac; `cotorra --timings` prints a summary
//! of it (see [`run_cli`]), so the wait can be read without the log, which
//! rotates within the hour.
//!
//! The file is this module's own: the history database and its migrations
//! are not touched.

use anyhow::{Context, Result};
use log::{debug, warn};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FILE_NAME: &str = "timings.db";

/// Rows kept: about a year of heavy use, under a megabyte.
const KEPT_ROWS: i64 = 20_000;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS dictation_timings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    version TEXT NOT NULL,
    audio_ms INTEGER NOT NULL,
    held_ms INTEGER,
    wait_ms INTEGER NOT NULL,
    stop_ms INTEGER NOT NULL,
    transcription_ms INTEGER NOT NULL,
    context_ms INTEGER,
    cleanup_ms INTEGER NOT NULL,
    rules_ms INTEGER NOT NULL,
    paste_ms INTEGER NOT NULL,
    chunks INTEGER,
    chunks_ahead INTEGER,
    tail_reads INTEGER,
    tail_read_used INTEGER,
    quiet_ms INTEGER,
    pieces INTEGER NOT NULL,
    pieces_ahead INTEGER NOT NULL,
    pieces_by_rules INTEGER NOT NULL,
    load_wait_ms INTEGER NOT NULL,
    speech_model TEXT NOT NULL,
    cleanup_model TEXT,
    speech_loaded INTEGER,
    cleanup_loaded INTEGER,
    cleanup_outcome TEXT NOT NULL
);";

/// What was known when the key went down.
#[derive(Clone, Copy, Debug)]
pub struct KeyDown {
    pub at: Instant,
    /// The speech model was in memory already.
    pub speech_loaded: bool,
    /// The cleanup server was running with its model loaded; `None` when
    /// the dictation does not use it.
    pub cleanup_loaded: Option<bool>,
}

/// One dictation's wait, from the key release to the paste keys.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Timing {
    /// Seconds since 1970 when it was pasted.
    pub at: i64,
    pub version: String,
    /// Speech the recording kept.
    pub audio_ms: u64,
    /// From the key going down to its release.
    pub held_ms: Option<u64>,
    /// From the release to the paste keys: what the speaker waited.
    pub wait_ms: u64,
    /// Stopping the recorder and taking its samples.
    pub stop_ms: u64,
    /// What the speech model still had to decode.
    pub transcription_ms: u64,
    /// The Accessibility read, made while the recording started.
    pub context_ms: Option<u64>,
    /// The cleanup, the wait for a loading model included.
    pub cleanup_ms: u64,
    /// The output rules and the user's hook.
    pub rules_ms: u64,
    /// From the text being ready to the paste keys.
    pub paste_ms: u64,
    /// Chunks the recording was decoded in; `None` when in one run.
    pub chunks: Option<u64>,
    /// Chunks decoded before the release.
    pub chunks_ahead: Option<u64>,
    /// Tentative reads made as the speaker went quiet.
    pub tail_reads: Option<u64>,
    /// The last chunk was one of those reads.
    pub tail_read_used: Option<bool>,
    /// How long the speaker had been quiet at the release, as far as the
    /// audio says (it stops 450 ms after a word); `None` when every chunk
    /// was closed already.
    pub quiet_ms: Option<u64>,
    /// Pieces the cleanup worked on.
    pub pieces: u64,
    /// Pieces whose reply was asked for while the speaker talked.
    pub pieces_ahead: u64,
    /// Pieces the rules cleaned without the model.
    pub pieces_by_rules: u64,
    /// How long the cleanup waited for its model to load.
    pub load_wait_ms: u64,
    pub speech_model: String,
    pub cleanup_model: Option<String>,
    pub speech_loaded: Option<bool>,
    pub cleanup_loaded: Option<bool>,
    /// `CleanupOutcome::summary`: what happened and which guard decided it.
    pub cleanup_outcome: String,
}

/// Milliseconds of a duration, for a [`Timing`].
pub fn ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

/// The app's record of its dictations' waits.
pub struct Timings {
    path: PathBuf,
    key_down: Mutex<Option<KeyDown>>,
}

impl Timings {
    /// `data_dir` is the app's data folder. Nothing is opened until the
    /// first dictation is recorded.
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(FILE_NAME),
            key_down: Mutex::new(None),
        }
    }

    fn slot(&self) -> MutexGuard<'_, Option<KeyDown>> {
        self.key_down.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A recording started.
    pub fn key_down(&self, key_down: KeyDown) {
        *self.slot() = Some(key_down);
    }

    /// What was known when the recording that just ended started.
    pub fn take_key_down(&self) -> Option<KeyDown> {
        self.slot().take()
    }

    /// Keeps `timing`, on a thread of its own: the disk is never waited for
    /// by a dictation.
    pub fn record(&self, timing: Timing) {
        let path = self.path.clone();
        let spawned = std::thread::Builder::new()
            .name("timings".into())
            .spawn(move || match keep(&path, timing) {
                Ok(wait_ms) => {
                    debug!("Dictation timing kept: {wait_ms} ms from the release to the paste");
                }
                Err(e) => warn!("Could not keep the dictation's timing: {e:#}"),
            });
        if let Err(e) = spawned {
            warn!("Could not start the timings thread: {e}");
        }
    }
}

/// Keeps `timing` in the data folder's file, dated now, and waits for the
/// disk: for the replay of `--dictate-file`, whose profile keeps the waits
/// it measured so `--timings` can sum them up. Not left out of a release
/// build: the replay is compiled into one and only refuses to run there.
pub fn keep_in(data_dir: &Path, timing: Timing) -> Result<()> {
    keep(&data_dir.join(FILE_NAME), timing).map(|_| ())
}

/// Dates `timing` and writes it; its wait, for the log.
fn keep(path: &Path, mut timing: Timing) -> Result<u64> {
    timing.at = now();
    timing.version = env!("CARGO_PKG_VERSION").to_string();
    insert(path, &timing)?;
    Ok(timing.wait_ms)
}

fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
    conn.busy_timeout(Duration::from_secs(2))?;
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

fn insert(path: &Path, timing: &Timing) -> Result<()> {
    let conn = open(path)?;
    conn.execute(
        "INSERT INTO dictation_timings (
            at, version, audio_ms, held_ms, wait_ms, stop_ms, transcription_ms, context_ms,
            cleanup_ms, rules_ms, paste_ms, chunks, chunks_ahead, tail_reads, tail_read_used,
            pieces, pieces_ahead, pieces_by_rules, load_wait_ms, speech_model, cleanup_model,
            speech_loaded, cleanup_loaded, cleanup_outcome, quiet_ms
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
            ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
        params![
            timing.at,
            timing.version,
            timing.audio_ms,
            timing.held_ms,
            timing.wait_ms,
            timing.stop_ms,
            timing.transcription_ms,
            timing.context_ms,
            timing.cleanup_ms,
            timing.rules_ms,
            timing.paste_ms,
            timing.chunks,
            timing.chunks_ahead,
            timing.tail_reads,
            timing.tail_read_used,
            timing.pieces,
            timing.pieces_ahead,
            timing.pieces_by_rules,
            timing.load_wait_ms,
            timing.speech_model,
            timing.cleanup_model,
            timing.speech_loaded,
            timing.cleanup_loaded,
            timing.cleanup_outcome,
            timing.quiet_ms,
        ],
    )?;
    conn.execute(
        "DELETE FROM dictation_timings WHERE id <= (SELECT MAX(id) FROM dictation_timings) - ?1",
        params![KEPT_ROWS],
    )?;
    Ok(())
}

/// The dictations of the last `days` days (all of them with `None`), oldest
/// first.
fn load(path: &Path, days: Option<u64>) -> Result<Vec<Timing>> {
    let conn = open(path)?;
    let since = days.map_or(0, |days| {
        now().saturating_sub(i64::try_from(days.saturating_mul(86_400)).unwrap_or(i64::MAX))
    });
    let mut statement = conn.prepare(
        "SELECT at, version, audio_ms, held_ms, wait_ms, stop_ms, transcription_ms, context_ms,
            cleanup_ms, rules_ms, paste_ms, chunks, chunks_ahead, tail_reads, tail_read_used,
            pieces, pieces_ahead, pieces_by_rules, load_wait_ms, speech_model, cleanup_model,
            speech_loaded, cleanup_loaded, cleanup_outcome, quiet_ms
        FROM dictation_timings WHERE at >= ?1 ORDER BY id",
    )?;
    let rows = statement.query_map(params![since], |row| {
        Ok(Timing {
            at: row.get(0)?,
            version: row.get(1)?,
            audio_ms: row.get(2)?,
            held_ms: row.get(3)?,
            wait_ms: row.get(4)?,
            stop_ms: row.get(5)?,
            transcription_ms: row.get(6)?,
            context_ms: row.get(7)?,
            cleanup_ms: row.get(8)?,
            rules_ms: row.get(9)?,
            paste_ms: row.get(10)?,
            chunks: row.get(11)?,
            chunks_ahead: row.get(12)?,
            tail_reads: row.get(13)?,
            tail_read_used: row.get(14)?,
            pieces: row.get(15)?,
            pieces_ahead: row.get(16)?,
            pieces_by_rules: row.get(17)?,
            load_wait_ms: row.get(18)?,
            speech_model: row.get(19)?,
            cleanup_model: row.get(20)?,
            speech_loaded: row.get(21)?,
            cleanup_loaded: row.get(22)?,
            cleanup_outcome: row.get(23)?,
            quiet_ms: row.get(24)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("read the dictation timings")
}

/// The value `percent` of the way through `sorted`, which must be in order.
fn percentile(sorted: &[u64], percent: usize) -> u64 {
    match sorted.len() {
        0 => 0,
        len => sorted[((len - 1) * percent).div_ceil(100).min(len - 1)],
    }
}

fn sorted(values: impl Iterator<Item = u64>) -> Vec<u64> {
    let mut values: Vec<u64> = values.collect();
    values.sort_unstable();
    values
}

/// "n   p50   p90   p99   max" of `values`, in milliseconds.
fn spread(values: impl Iterator<Item = u64>) -> String {
    let values = sorted(values);
    if values.is_empty() {
        return format!("{:>5}", 0);
    }
    format!(
        "{:>5} {:>7} {:>7} {:>7} {:>7}",
        values.len(),
        percentile(&values, 50),
        percentile(&values, 90),
        percentile(&values, 99),
        values[values.len() - 1]
    )
}

fn share(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "none".to_string();
    }
    format!(
        "{part} of {whole} ({:.0} %)",
        100.0 * part as f64 / whole as f64
    )
}

/// The summary `cotorra --timings` prints: the wait and where it went.
fn summary(timings: &[Timing]) -> String {
    use std::fmt::Write;

    let mut out = String::new();
    let Some((first, last)) = timings.first().zip(timings.last()) else {
        return "No dictation has been timed yet.\n".to_string();
    };
    let day = |at: i64| {
        chrono::DateTime::from_timestamp(at, 0).map_or_else(String::new, |time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
    };
    let _ = writeln!(
        out,
        "{} dictations, {} to {}",
        timings.len(),
        day(first.at),
        day(last.at)
    );
    let _ = writeln!(
        out,
        "\nFrom the key release to the paste keys, in ms:\n{:<26} {:>5} {:>7} {:>7} {:>7} {:>7}",
        "", "n", "p50", "p90", "p99", "max"
    );
    let mut line = |label: &str, values: &mut dyn Iterator<Item = u64>| {
        let _ = writeln!(out, "{label:<26} {}", spread(values));
    };
    line("all", &mut timings.iter().map(|t| t.wait_ms));
    for (label, range) in [
        ("under 5 s of speech", 0..5_000),
        ("5 to 15 s", 5_000..15_000),
        ("15 to 40 s", 15_000..40_000),
        ("over 40 s", 40_000..u64::MAX),
    ] {
        line(
            label,
            &mut timings
                .iter()
                .filter(|t| range.contains(&t.audio_ms))
                .map(|t| t.wait_ms),
        );
    }
    line(
        "models in memory",
        &mut timings
            .iter()
            .filter(|t| t.speech_loaded == Some(true) && t.cleanup_loaded != Some(false))
            .map(|t| t.wait_ms),
    );
    line(
        "a model had to load",
        &mut timings
            .iter()
            .filter(|t| t.speech_loaded == Some(false) || t.cleanup_loaded == Some(false))
            .map(|t| t.wait_ms),
    );

    let _ = writeln!(
        out,
        "\nIts stages, in ms:\n{:<26} {:>5} {:>7} {:>7} {:>7} {:>7}",
        "", "n", "p50", "p90", "p99", "max"
    );
    let mut line = |label: &str, values: &mut dyn Iterator<Item = u64>| {
        let _ = writeln!(out, "{label:<26} {}", spread(values));
    };
    line(
        "stopping the recorder",
        &mut timings.iter().map(|t| t.stop_ms),
    );
    line(
        "transcription",
        &mut timings.iter().map(|t| t.transcription_ms),
    );
    line("cleanup", &mut timings.iter().map(|t| t.cleanup_ms));
    line(
        "  of it, a model loading",
        &mut timings
            .iter()
            .filter(|t| t.load_wait_ms > 0)
            .map(|t| t.load_wait_ms),
    );
    line("rules and hook", &mut timings.iter().map(|t| t.rules_ms));
    line("paste", &mut timings.iter().map(|t| t.paste_ms));
    line(
        "context read (key down)",
        &mut timings.iter().filter_map(|t| t.context_ms),
    );

    let chunked: Vec<&Timing> = timings.iter().filter(|t| t.chunks.is_some()).collect();
    let _ = writeln!(out, "\nDone before the release:");
    let _ = writeln!(
        out,
        "  nothing left to transcribe: {}",
        share(
            chunked
                .iter()
                .filter(|t| t.chunks == t.chunks_ahead)
                .count(),
            chunked.len()
        )
    );
    let _ = writeln!(
        out,
        "  last chunk read as the speaker went quiet: {}",
        share(
            chunked
                .iter()
                .filter(|t| t.tail_read_used == Some(true))
                .count(),
            chunked.len()
        )
    );
    let quiet = sorted(timings.iter().filter_map(|t| t.quiet_ms));
    if !quiet.is_empty() {
        let _ = writeln!(
            out,
            "  the speaker had been quiet for (ms, of at most 450): p10 {}, p50 {}, p90 {}",
            percentile(&quiet, 10),
            percentile(&quiet, 50),
            percentile(&quiet, 90)
        );
    }
    let asked: Vec<&Timing> = timings
        .iter()
        .filter(|t| t.pieces > t.pieces_by_rules)
        .collect();
    let _ = writeln!(
        out,
        "  dictations the model was asked about: {}",
        share(asked.len(), timings.len())
    );
    let _ = writeln!(
        out,
        "  of those, every piece asked ahead: {}",
        share(
            asked
                .iter()
                .filter(|t| t.pieces_ahead + t.pieces_by_rules >= t.pieces)
                .count(),
            asked.len()
        )
    );

    let mut outcomes: Vec<(String, usize)> = Vec::new();
    for timing in timings {
        match outcomes
            .iter_mut()
            .find(|(outcome, _)| *outcome == timing.cleanup_outcome)
        {
            Some((_, count)) => *count += 1,
            None => outcomes.push((timing.cleanup_outcome.clone(), 1)),
        }
    }
    outcomes.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let _ = writeln!(out, "\nCleanup outcomes:");
    for (outcome, count) in outcomes {
        let _ = writeln!(out, "  {outcome}: {count}");
    }

    let mut slowest: Vec<&Timing> = timings.iter().collect();
    slowest.sort_by_key(|timing| std::cmp::Reverse(timing.wait_ms));
    let _ = writeln!(out, "\nSlowest:");
    for timing in slowest.iter().take(5) {
        let _ = writeln!(
            out,
            "  {} ms for {:.1} s of speech: transcription {}, cleanup {} ({}{}), rules {}, paste {}{}",
            timing.wait_ms,
            timing.audio_ms as f64 / 1000.0,
            timing.transcription_ms,
            timing.cleanup_ms,
            timing.cleanup_outcome,
            if timing.load_wait_ms > 0 {
                format!(", {} ms loading", timing.load_wait_ms)
            } else {
                String::new()
            },
            timing.rules_ms,
            timing.paste_ms,
            if timing.speech_loaded == Some(false) || timing.cleanup_loaded == Some(false) {
                "; a model had to load"
            } else {
                ""
            }
        );
    }
    out
}

/// `cotorra --timings`: prints the summary of the dictations timed on this
/// Mac (`--days N` for the last N days, `--json` for one line per
/// dictation) and returns the exit code. Reads the file only; it may be run
/// while the app is open.
pub fn run_cli(data_dir: &Path, days: Option<u64>, json: bool) -> i32 {
    let path = data_dir.join(FILE_NAME);
    if !path.is_file() {
        println!("No dictation has been timed yet.");
        return 0;
    }
    let timings = match load(&path, days) {
        Ok(timings) => timings,
        Err(e) => {
            eprintln!("error: {e:#}");
            return 1;
        }
    };
    if json {
        for timing in &timings {
            match serde_json::to_string(timing) {
                Ok(line) => println!("{line}"),
                Err(e) => eprintln!("error: {e}"),
            }
        }
    } else {
        print!("{}", summary(&timings));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing(wait_ms: u64, audio_ms: u64) -> Timing {
        Timing {
            at: now(),
            version: "0.0.0".to_string(),
            audio_ms,
            wait_ms,
            transcription_ms: wait_ms / 2,
            cleanup_ms: wait_ms / 4,
            chunks: Some(2),
            chunks_ahead: Some(1),
            tail_reads: Some(1),
            tail_read_used: Some(false),
            pieces: 1,
            speech_model: "parakeet".to_string(),
            cleanup_model: Some("gemma-4-e2b".to_string()),
            speech_loaded: Some(true),
            cleanup_loaded: Some(true),
            cleanup_outcome: "cleaned".to_string(),
            ..Timing::default()
        }
    }

    #[test]
    fn a_timing_comes_back_as_it_was_kept() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join(FILE_NAME);
        let first = Timing {
            held_ms: Some(9_000),
            context_ms: None,
            tail_read_used: Some(true),
            load_wait_ms: 1_200,
            ..timing(300, 8_000)
        };
        insert(&path, &first).expect("kept");
        insert(&path, &timing(40, 2_000)).expect("kept");
        let kept = load(&path, None).expect("read");
        assert_eq!(kept, vec![first, timing(40, 2_000)]);
        // Only the last days' when asked.
        let old = Timing {
            at: now() - 3 * 86_400,
            ..timing(900, 1_000)
        };
        insert(&path, &old).expect("kept");
        assert_eq!(load(&path, Some(1)).expect("read").len(), 2);
        assert_eq!(load(&path, None).expect("read").len(), 3);
    }

    #[test]
    fn percentiles_are_values_that_were_measured() {
        let values = sorted([40, 300, 20, 100, 60].into_iter());
        assert_eq!(percentile(&values, 50), 60);
        assert_eq!(percentile(&values, 90), 300);
        assert_eq!(percentile(&values, 0), 20);
        assert_eq!(percentile(&[], 50), 0);
        assert_eq!(percentile(&[7], 99), 7);
    }

    #[test]
    fn the_summary_says_where_the_wait_went() {
        let mut slow = timing(2_400, 3_000);
        slow.cleanup_loaded = Some(false);
        slow.load_wait_ms = 1_900;
        slow.pieces_by_rules = 0;
        let mut plain = timing(120, 20_000);
        plain.pieces_by_rules = 1;
        plain.chunks_ahead = Some(2);
        plain.tail_read_used = Some(true);
        let text = summary(&[slow, plain, timing(200, 9_000)]);
        assert!(text.starts_with("3 dictations, "), "{text}");
        assert!(text.contains("a model had to load"), "{text}");
        assert!(
            text.contains("nothing left to transcribe: 1 of 3 (33 %)"),
            "{text}"
        );
        assert!(
            text.contains("dictations the model was asked about: 2 of 3"),
            "{text}"
        );
        assert!(text.contains("2400 ms for 3.0 s of speech"), "{text}");
        assert!(text.contains("1900 ms loading"), "{text}");
        assert_eq!(summary(&[]), "No dictation has been timed yet.\n");
    }
}
