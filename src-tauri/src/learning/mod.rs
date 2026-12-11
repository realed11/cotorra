//! Learning words from the user's own corrections (the auto-dictionary).
//!
//! After a paste, [`follow_paste`] watches the field it went into for a short
//! while. When the user replaces a word of the paste with a name or a term
//! (see [`rules`]), that word goes into the dictionary and the indicator says
//! so, with an Undo.
//!
//! It reads the other app's text, so it runs only while both "Learn words
//! from my corrections" and the cleanup's "use context" setting are on, never
//! in a terminal or a code editor, and never in a password field.

pub mod rules;
mod tracker;

use crate::cleanup::apps;
use crate::managers::audio::AudioRecordingManager;
use crate::notices::{self, Notice, NoticeAction, NoticeCode, NoticeSource};
use crate::settings::{get_settings, write_settings};
use log::{debug, info, warn};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tracker::{Anchor, Snapshot};

/// Willow starts reading 0.2 s after the paste: the app has taken it by then.
const START_DELAY: Duration = Duration::from_millis(200);
/// Pause between two reads of the field.
const POLL: Duration = Duration::from_millis(250);
/// The longest a paste is followed.
const TIMEOUT: Duration = Duration::from_secs(30);
/// After an edit, this long without another one ends the session.
const SETTLED: Duration = Duration::from_secs(4);

/// Bumped by every followed paste, so a newer one ends the session of an
/// older one.
static SESSION: AtomicU64 = AtomicU64::new(0);

/// Why a session ended.
#[derive(Debug)]
enum End {
    /// The user pressed Enter: a new line after the paste.
    Enter,
    /// Another dictation started, or another paste followed.
    Superseded,
    /// The focus moved to another element.
    ElementChanged,
    /// The text around the paste changed (sent, cleared, rewritten).
    ContentChanged,
    /// The field could no longer be read.
    AccessFailure,
    Settled,
    Timeout,
}

/// A change to privacy settings also cancels a pending first read and
/// discards any edits the old session saw before the change.
pub fn stop_following() {
    SESSION.fetch_add(1, Ordering::SeqCst);
}

/// Starts following the field `pasted` just went into, if the settings allow
/// it. Returns at once; the session runs on its own thread.
pub fn follow_paste(app: &AppHandle, pasted: String) {
    let settings = get_settings(app);
    if !settings.learn_from_corrections || !settings.cleanup_use_context {
        return;
    }
    if pasted.split_whitespace().count() > rules::MAX_WORDS {
        return;
    }
    let session = SESSION.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("learn-from-edits".into())
        .spawn(move || follow(&app, session, &pasted));
    if let Err(e) = spawned {
        warn!("Could not start following the paste: {e}");
    }
}

fn follow(app: &AppHandle, session: u64, pasted: &str) {
    std::thread::sleep(START_DELAY);
    let Some(target) = crate::context::frontmost_identity(app) else {
        return;
    };
    let settings = get_settings(app);
    if !settings.learn_from_corrections || !settings.cleanup_use_context {
        return;
    }
    if crate::context::is_excluded(&target.bundle_id, &settings.context_excluded_apps) {
        return debug!("Not learning from edits in {}: excluded", target.bundle_id);
    }
    if apps::is_code_app(&target.bundle_id) {
        debug!(
            "Not learning from edits in {}: a code app",
            target.bundle_id
        );
        return;
    }
    if SESSION.load(Ordering::SeqCst) != session {
        return;
    }
    let first = match tracker::read(target.pid) {
        Ok(snapshot) => snapshot,
        Err(skip) => return debug!("Not following the paste: {skip:?}"),
    };
    let Some(anchor) = Anchor::locate(&first.value, first.cursor, pasted) else {
        return debug!("Not following the paste: it is not right before the cursor");
    };
    let original = pasted.trim().to_string();

    let (edited, end) = watch(app, session, target.pid, &first, &anchor, &original);
    debug!("Stopped following the paste: {end:?}");
    if edited == original || SESSION.load(Ordering::SeqCst) != session {
        return;
    }
    let settings = get_settings(app);
    let terms = rules::learnable_terms(
        &original,
        &edited,
        anchor.continues_sentence(),
        &settings.custom_words,
        &|word| is_common_word(app, word, &settings.spoken_languages),
    );
    if !terms.is_empty() && SESSION.load(Ordering::SeqCst) == session {
        learn(app, terms);
    }
}

/// Reads the field until the session ends, and returns the last state of the
/// region that held the paste.
fn watch(
    app: &AppHandle,
    session: u64,
    pid: i32,
    first: &Snapshot,
    anchor: &Anchor,
    original: &str,
) -> (String, End) {
    let started = Instant::now();
    let mut last = original.to_string();
    let mut last_edit: Option<Instant> = None;
    loop {
        std::thread::sleep(POLL);
        if SESSION.load(Ordering::SeqCst) != session || recording(app) {
            return (last, End::Superseded);
        }
        let Ok(snapshot) = tracker::read(pid) else {
            return (last, End::AccessFailure);
        };
        if snapshot.element != first.element {
            return (last, End::ElementChanged);
        }
        let Some(region) = anchor.region(&snapshot.value) else {
            return (last, End::ContentChanged);
        };
        // A line break the paste didn't have is the user pressing Enter: keep
        // what came before it.
        let new_lines = region.matches('\n').count();
        if new_lines > original.matches('\n').count() {
            if let Some((before_enter, _)) = region.rsplit_once('\n') {
                last = before_enter.trim().to_string();
            }
            return (last, End::Enter);
        }
        let region = region.trim();
        if region != last {
            last = region.to_string();
            last_edit = Some(Instant::now());
        }
        if last_edit.is_some_and(|at| at.elapsed() >= SETTLED) {
            return (last, End::Settled);
        }
        if started.elapsed() >= TIMEOUT {
            return (last, End::Timeout);
        }
    }
}

/// Whether a new dictation is recording. The one whose paste is followed
/// ended before the paste.
fn recording(app: &AppHandle) -> bool {
    app.try_state::<Arc<AudioRecordingManager>>()
        .is_some_and(|recorder| recorder.is_recording())
}

/// Adds `terms` to the dictionary and says so on the indicator.
fn learn(app: &AppHandle, terms: Vec<String>) {
    let mut settings = get_settings(app);
    let mut added = Vec::new();
    for term in terms {
        let lower = term.to_lowercase();
        if settings
            .custom_words
            .iter()
            .any(|known| known.to_lowercase() == lower)
        {
            continue;
        }
        settings.custom_words.push(term.clone());
        settings.learned_words.push(term.clone());
        added.push(term);
    }
    if added.is_empty() {
        return;
    }
    info!("Learned {} term(s) from a correction", added.len());
    write_settings(app, settings);
    announce_dictionary_change(app);
    notices::inform(
        app,
        Notice::new(NoticeCode::WordLearned, NoticeSource::Dictation)
            .with_detail(added.join(", "))
            .with_action(NoticeAction::ForgetWords { words: added }),
    );
}

/// Undo for [`learn`]: takes the words out of the dictionary again.
pub fn forget(app: &AppHandle, words: &[String]) {
    let mut settings = get_settings(app);
    settings.custom_words.retain(|known| !words.contains(known));
    settings
        .learned_words
        .retain(|known| !words.contains(known));
    write_settings(app, settings);
    announce_dictionary_change(app);
    info!("Forgot {} learned term(s)", words.len());
}

fn announce_dictionary_change(app: &AppHandle) {
    let _ = app.emit(
        "settings-changed",
        serde_json::json!({ "setting": "custom_words" }),
    );
}

/// Whether the system spell checker knows `word` in any of the user's
/// languages. When it can't be asked, every word counts as known, so only
/// the stronger signs (capitals, digits) can make a term.
fn is_common_word(app: &AppHandle, word: &str, languages: &[String]) -> bool {
    let (sender, receiver) = std::sync::mpsc::channel();
    let word = word.to_string();
    let languages = languages.to_vec();
    // NSSpellChecker is AppKit, which belongs to the main thread.
    if app
        .run_on_main_thread(move || {
            let _ = sender.send(spelling::is_known(&word, &languages));
        })
        .is_err()
    {
        return true;
    }
    receiver
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or(true)
}

mod spelling {
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSNotFound, NSString};

    /// Whether the spell checker accepts `word` in one of `languages` (codes
    /// such as `es` or `en-US`), or in its automatic language when it has
    /// none of them. Call on the main thread.
    pub fn is_known(word: &str, languages: &[String]) -> bool {
        let checker = NSSpellChecker::sharedSpellChecker();
        let available: Vec<String> = checker
            .availableLanguages()
            .iter()
            .map(|language| language.to_string())
            .collect();
        let mut chosen: Vec<String> = languages
            .iter()
            .map(|code| code.split(['-', '_']).next().unwrap_or(code).to_string())
            .filter(|code| available.iter().any(|known| known == code))
            .collect();
        chosen.dedup();

        let text = NSString::from_str(word);
        let check = |language: Option<&NSString>| {
            // SAFETY: a null word count is allowed.
            let range = unsafe {
                checker.checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                    &text,
                    0,
                    language,
                    false,
                    0,
                    std::ptr::null_mut(),
                )
            };
            range.location == NSNotFound as usize
        };
        if chosen.is_empty() {
            return check(None);
        }
        chosen
            .iter()
            .any(|language| check(Some(&NSString::from_str(language))))
    }
}
