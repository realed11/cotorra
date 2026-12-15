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
use crate::settings::{get_settings, write_settings, AppSettings};
use log::{debug, info, warn};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tracker::Anchor;

/// Willow starts reading 0.2 s after the paste: the app has taken it by then.
const START_DELAY: Duration = Duration::from_millis(200);
/// Pause between two reads of the field.
const POLL: Duration = Duration::from_millis(250);
/// While a word is changing, get its last letters before the user sends
/// the message. Once typing stops, go back to the usual rate.
const TYPING_POLL: Duration = Duration::from_millis(80);
/// The longest a paste is followed.
const TIMEOUT: Duration = Duration::from_secs(30);
/// Confirm a stable replacement quickly. Deleting a word or moving its
/// punctuation is not a replacement and must leave time to type it back.
const SETTLED: Duration = Duration::from_millis(900);
const INCOMPLETE: Duration = Duration::from_secs(4);

/// Bumped by every followed paste, so a newer one ends the session of an
/// older one.
static SESSION: AtomicU64 = AtomicU64::new(0);

/// Why a session ended.
#[derive(Debug, PartialEq, Eq)]
enum End {
    /// The user pressed Enter: a new line after the paste.
    Enter,
    /// Another dictation started. The last edit still counts.
    Recording,
    /// Another paste followed, or privacy settings changed. Discard edits.
    Cancelled,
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
pub fn follow_paste(app: &AppHandle, pasted: String, sent_at: Instant) {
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
        .spawn(move || {
            std::thread::sleep(START_DELAY.saturating_sub(sent_at.elapsed()));
            follow(&app, session, &pasted);
        });
    if let Err(e) = spawned {
        warn!("Could not start following the paste: {e}");
    }
}

fn can_learn(settings: &AppSettings, bundle_id: &str) -> bool {
    settings.learn_from_corrections
        && settings.cleanup_use_context
        && !crate::context::is_excluded(bundle_id, &settings.context_excluded_apps)
        && !apps::is_code_app(bundle_id)
}

fn follow(app: &AppHandle, session: u64, pasted: &str) {
    let Some(target) = crate::context::frontmost_identity(app) else {
        return;
    };
    let settings = get_settings(app);
    if !can_learn(&settings, &target.bundle_id) {
        return debug!("Not learning from edits: disabled or excluded");
    }
    if SESSION.load(Ordering::SeqCst) != session {
        return;
    }
    let field = match tracker::focused(target.pid) {
        Ok(field) => field,
        Err(skip) => return debug!("Not following the paste: {skip:?}"),
    };
    // Some apps still expose the pre-paste value at 200 ms. Retry once
    // in the same field only, never on a secure or oversized field.
    let located = match field.locate(pasted) {
        Ok(None) | Err(tracker::Skip::MissingCursor | tracker::Skip::NoTextReadback) => {
            std::thread::sleep(POLL);
            if SESSION.load(Ordering::SeqCst) != session || recording(app) {
                return;
            }
            field
                .refocused(target.pid)
                .and_then(|current| current.locate(pasted))
        }
        result => result,
    };
    let anchor = match located {
        Ok(Some(anchor)) => anchor,
        Ok(None) => return debug!("Not following the paste: not found at the cursor"),
        Err(skip) => return debug!("Not following the paste: {skip:?}"),
    };
    let original = pasted.trim();
    let (edited, end) = watch(&anchor, original, |delay| {
        std::thread::sleep(delay);
        if SESSION.load(Ordering::SeqCst) != session {
            return Err(End::Cancelled);
        }
        let finishing = recording(app);
        let value = field
            .refocused(target.pid)
            .and_then(|current| current.value())
            .map_err(|skip| {
                debug!("Cannot read the paste again: {skip:?}");
                End::AccessFailure
            })?;
        Ok((value, finishing))
    });
    debug!("Stopped following the paste: {end:?}");
    if edited == original || SESSION.load(Ordering::SeqCst) != session {
        return;
    }
    let settings = get_settings(app);
    let terms = rules::learnable_terms(
        original,
        &edited,
        anchor.continues_sentence(),
        &settings.custom_words,
        &|word| is_common_word(app, word, &settings.spoken_languages),
    );
    if terms.is_empty() {
        debug!("No new vocabulary in the edit");
    } else {
        learn(app, session, &target.bundle_id, terms);
    }
}

/// A new recording ends the watch *after* the read, so a word finished
/// just before the shortcut is not lost. A cancelled session reads nothing.
fn watch(
    anchor: &Anchor,
    original: &str,
    read: impl FnMut(Duration) -> Result<(String, bool), End>,
) -> (String, End) {
    watch_with_clock(anchor, original, read, Instant::now)
}

fn watch_with_clock(
    anchor: &Anchor,
    original: &str,
    mut read: impl FnMut(Duration) -> Result<(String, bool), End>,
    now: impl Fn() -> Instant,
) -> (String, End) {
    let started = now();
    let mut last = original.to_string();
    let mut last_edit: Option<Instant> = None;
    let mut replacement = rules::Candidates::default();
    let mut changed_at = started;
    let original_lines = original.matches('\n').count();
    loop {
        let typing = last_edit.is_some_and(|at| now().duration_since(at) < POLL);
        let (value, finishing) = match read(if typing { TYPING_POLL } else { POLL }) {
            Ok(reading) => reading,
            Err(End::Cancelled) => return (original.to_string(), End::Cancelled),
            Err(end) => return (last, end),
        };
        let Some(region) = anchor.region(&value) else {
            return (last, End::ContentChanged);
        };
        // A chat app can clear the field on Enter without inserting a
        // newline. Do not follow the next message in the same field.
        if region.trim().is_empty() {
            return (last, End::ContentChanged);
        }
        // A line break the paste didn't have is the user pressing Enter: keep
        // what came before it.
        let new_lines = region.matches('\n').count();
        if new_lines > original_lines {
            if let Some((before_enter, _)) = region.rsplit_once('\n') {
                last = before_enter.trim().to_string();
            }
            return (last, End::Enter);
        }
        let region = region.trim();
        let now = now();
        if region != last {
            last = region.to_string();
            last_edit = Some(now);
            // Compare just the substituted words so typing elsewhere does
            // not restart their timer. Consult the system dictionary only
            // once, after settling and rechecking the privacy boundary.
            let words = rules::candidates(original, region, anchor.continues_sentence());
            if replacement != words {
                changed_at = now;
                replacement = words;
            }
        }
        if finishing {
            return (last, End::Recording);
        }
        // A shorter spelling may be deliberate. Give a prefix the same
        // grace as a deletion, then accept it if it hasn't grown.
        let settle = if replacement.has_prefix {
            INCOMPLETE
        } else {
            SETTLED
        };
        if (!replacement.terms.is_empty() && now.duration_since(changed_at) >= settle)
            || last_edit.is_some_and(|at| now.duration_since(at) >= INCOMPLETE)
        {
            return (last, End::Settled);
        }
        if now.duration_since(started) >= TIMEOUT {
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
fn learn(app: &AppHandle, session: u64, bundle_id: &str, terms: Vec<String>) {
    let mut settings = get_settings(app);
    if !can_learn(&settings, bundle_id) || SESSION.load(Ordering::SeqCst) != session {
        return;
    }
    let added = add_terms(&mut settings, terms);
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

fn add_terms(settings: &mut AppSettings, terms: Vec<String>) -> Vec<String> {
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
    added
}

/// Undo for [`learn`]: takes the words out of the dictionary again.
pub fn forget(app: &AppHandle, words: &[String]) {
    let mut settings = get_settings(app);
    undo_terms(&mut settings, words);
    write_settings(app, settings);
    announce_dictionary_change(app);
    info!("Forgot {} learned term(s)", words.len());
}

fn undo_terms(settings: &mut AppSettings, words: &[String]) {
    // The user may have deleted the learned term and added it manually
    // while the notice was still offering Undo.
    settings
        .custom_words
        .retain(|known| !words.contains(known) || !settings.learned_words.contains(known));
    settings
        .learned_words
        .retain(|known| !words.contains(known));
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

#[cfg(test)]
mod tests;
