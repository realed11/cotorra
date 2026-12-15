use crate::input::{self, EnigoState};
use crate::output_rules::OutputKey;
use crate::saved_clipboard::SavedClipboard;
use crate::settings::{get_settings, AppSettings, AutoSubmitKey, ClipboardHandling, PasteMethod};
use enigo::{Direction, Enigo, Key, Keyboard};
use log::info;
use std::sync::{mpsc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

/// Serializes pastes: overlapping ones would restore each other's transcript as
/// the user's clipboard. Only taken by `paste`, which never runs on the main thread.
static PASTE_LOCK: Mutex<()> = Mutex::new(());

/// How long Cmd stays down after the V of a paste, for the apps that ask the
/// keyboard whether it is held instead of reading it from the V itself. The
/// paste that waits for the app to read the clipboard can tell a missed chord,
/// so it holds for less ([`crate::paste_tx`]).
const CHORD_HOLD: Duration = Duration::from_millis(100);

/// Runs `f` with the shared Enigo on the main thread (macOS TIS APIs require it)
/// and waits for the result. Runs inline if already on the main thread, so no deadlock.
fn with_enigo<T: Send + 'static>(
    app_handle: &AppHandle,
    f: impl FnOnce(&mut Enigo) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    let app = app_handle.clone();
    app_handle
        .run_on_main_thread(move || {
            let result = (|| {
                let enigo_state = app
                    .try_state::<EnigoState>()
                    .ok_or("Enigo state not initialized")?;
                let mut enigo = enigo_state
                    .0
                    .lock()
                    .map_err(|e| format!("Failed to lock Enigo: {}", e))?;
                f(&mut enigo)
            })();
            let _ = tx.send(result);
        })
        .map_err(|e| format!("Failed to run input on the main thread: {}", e))?;
    // A dropped closure (event loop shutting down) closes the channel.
    rx.recv()
        .map_err(|_| "Main thread dropped the input request".to_string())?
}

fn write_text_to_clipboard(app_handle: &AppHandle, text: &str) -> Result<(), String> {
    app_handle
        .clipboard()
        .write_text(text)
        .map_err(|e| format!("Failed to write to clipboard: {}", e))
}

fn finish_clipboard_paste(
    paste_result: Result<(), String>,
    paste_delay_after_ms: u64,
    restore_clipboard: impl FnOnce(),
) -> Result<(), String> {
    std::thread::sleep(Duration::from_millis(paste_delay_after_ms));
    restore_clipboard();
    paste_result
}

/// Pastes text using the clipboard: saves current content, writes text, sends paste keystroke, restores clipboard.
/// `on_sent` runs as soon as the keystroke is out, which is when the text
/// shows up in the app: the rest only puts the clipboard back.
fn paste_via_clipboard(
    text: &str,
    app_handle: &AppHandle,
    paste_delay_ms: u64,
    paste_delay_after_ms: u64,
    on_sent: &mut dyn FnMut(),
) -> Result<(), String> {
    let saved = SavedClipboard::take(app_handle);

    // Write text to clipboard first
    write_text_to_clipboard(app_handle, text)?;

    std::thread::sleep(Duration::from_millis(paste_delay_ms));

    // Capture key injection errors so the original clipboard is restored before
    // propagating them to the caller.
    // The legacy path cannot detect a mistimed chord, so it keeps the
    // conservative modifier hold. It waits here, not on the main thread, which
    // stays free; Cmd is let go even when the V failed.
    let pressed = with_enigo(app_handle, input::press_paste_chord);
    if pressed.is_ok() {
        on_sent();
        std::thread::sleep(CHORD_HOLD);
    }
    let paste_result = pressed.and(with_enigo(app_handle, input::release_paste_chord));

    // Restore the original clipboard even when key injection failed.
    finish_clipboard_paste(paste_result, paste_delay_after_ms, || {
        saved.restore(app_handle)
    })
}

/// Types text directly by simulating individual key presses.
fn paste_direct(text: &str, app_handle: &AppHandle) -> Result<(), String> {
    let text = text.to_string();
    with_enigo(app_handle, move |enigo| {
        input::paste_text_direct(enigo, &text)
    })
}

pub(crate) fn send_return_key(enigo: &mut Enigo, key_type: AutoSubmitKey) -> Result<(), String> {
    match key_type {
        AutoSubmitKey::Enter => {
            enigo
                .key(Key::Return, Direction::Press)
                .map_err(|e| format!("Failed to press Return key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Release)
                .map_err(|e| format!("Failed to release Return key: {}", e))?;
        }
        AutoSubmitKey::CtrlEnter => {
            enigo
                .key(Key::Control, Direction::Press)
                .map_err(|e| format!("Failed to press Control key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Press)
                .map_err(|e| format!("Failed to press Return key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Release)
                .map_err(|e| format!("Failed to release Return key: {}", e))?;
            enigo
                .key(Key::Control, Direction::Release)
                .map_err(|e| format!("Failed to release Control key: {}", e))?;
        }
        AutoSubmitKey::CmdEnter => {
            enigo
                .key(Key::Meta, Direction::Press)
                .map_err(|e| format!("Failed to press Meta/Cmd key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Press)
                .map_err(|e| format!("Failed to press Return key: {}", e))?;
            enigo
                .key(Key::Return, Direction::Release)
                .map_err(|e| format!("Failed to release Return key: {}", e))?;
            enigo
                .key(Key::Meta, Direction::Release)
                .map_err(|e| format!("Failed to release Meta/Cmd key: {}", e))?;
        }
    }

    Ok(())
}

fn should_send_auto_submit(auto_submit: bool, paste_method: PasteMethod) -> bool {
    auto_submit && paste_method != PasteMethod::None
}

/// What [`paste`] did with the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteOutcome {
    Pasted,
    /// No text field had the focus, so the text was put on the clipboard
    /// for the user to paste instead of being pasted into nothing.
    Copied,
}

/// Whether `paste_method` works by sending keystrokes to the focused window.
fn sends_keys(paste_method: PasteMethod) -> bool {
    match paste_method {
        PasteMethod::Direct | PasteMethod::CtrlV => true,
        PasteMethod::None => false,
    }
}

/// The key a paste is followed by: the one a voice command asked for, else
/// the auto-submit setting's. Never both, so a dictation that ends in "press
/// enter" with auto-submit on is still sent once.
fn submit_key(then_press: Option<OutputKey>, settings: &AppSettings) -> Option<AutoSubmitKey> {
    match then_press {
        Some(OutputKey::Enter) => Some(AutoSubmitKey::Enter),
        None => settings.auto_submit.then_some(settings.auto_submit_key),
    }
}

/// Whether `text` should get the trailing space of the setting. After a line
/// break (a "new line" command at the end) a space would only indent the
/// next line.
fn wants_trailing_space(text: &str) -> bool {
    !text.ends_with(char::is_whitespace)
}

/// Pastes `text` into the focused app, then presses `then_press` once the
/// paste has landed. Call from a worker thread, never the main thread: it
/// sleeps between steps (input injection hops via `with_enigo`).
///
/// `on_sent` runs once the text is on its way into the app, well before this
/// returns: what follows waits for the app and puts the clipboard back. It
/// does not run when nothing was sent.
pub fn paste(
    text: String,
    then_press: Option<OutputKey>,
    app_handle: AppHandle,
    on_sent: &mut dyn FnMut(),
) -> Result<PasteOutcome, String> {
    let _paste = PASTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let settings = get_settings(&app_handle);
    let submit = submit_key(then_press, &settings);

    // A paste with nothing to take it would lose the text: leave it on the
    // clipboard instead (Willow does the same).
    if sends_keys(settings.paste_method) && nothing_to_paste_into(&app_handle) {
        write_text_to_clipboard(&app_handle, &text)?;
        return Ok(PasteOutcome::Copied);
    }

    let pasted = text.clone();
    // A paste followed by Enter sent the text away: nothing left to follow.
    let follow = sends_keys(settings.paste_method) && submit.is_none();
    // Measure the first vocabulary read from Cmd+V. Holding the chord and
    // restoring the clipboard already take most of that delay.
    let mut sent_at = None;
    let result = paste_as_configured(text, submit, app_handle.clone(), settings, &mut || {
        sent_at = Some(Instant::now());
        on_sent();
    });
    if result.is_ok() && follow {
        if let Some(sent_at) = sent_at {
            crate::learning::follow_paste(&app_handle, pasted, sent_at);
        }
    }
    result.map(|()| PasteOutcome::Pasted)
}

/// `text` followed by the clipboard's text, for a dictation that ended with
/// "paste clipboard". Joined before the paste, so the two land as one, with
/// any paste method, and the key that follows comes after both. A clipboard
/// that holds no text adds nothing.
pub fn with_clipboard_text(app_handle: &AppHandle, text: String) -> String {
    let copied = match app_handle.clipboard().read_text() {
        Ok(copied) => copied,
        Err(e) => {
            log::debug!("\"Paste clipboard\": the clipboard holds no text ({e})");
            return text;
        }
    };
    if text.is_empty() || text.ends_with(char::is_whitespace) || copied.is_empty() {
        return text + &copied;
    }
    format!("{text} {copied}")
}

/// Presses `key` in the focused app, for a dictation that was nothing but
/// the command. Like [`paste`], call from a worker thread. With the paste
/// method set to none Cotorra sends no keys at all, so this does nothing.
pub fn press_key(key: OutputKey, app_handle: &AppHandle) -> Result<(), String> {
    let _paste = PASTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let settings = get_settings(app_handle);
    let Some(key) = submit_key(Some(key), &settings)
        .filter(|_| should_send_auto_submit(true, settings.paste_method))
    else {
        return Ok(());
    };
    with_enigo(app_handle, move |enigo| send_return_key(enigo, key))
}

/// Whether the frontmost app definitely has no text field focused. Fails
/// open: an app whose focus Accessibility can't be trusted about, this app, or
/// an answer Accessibility can't give all paste as usual.
fn nothing_to_paste_into(app_handle: &AppHandle) -> bool {
    use crate::context::{frontmost_identity, paste_target, PasteTarget};

    let Some(identity) = frontmost_identity(app_handle) else {
        return false;
    };
    if crate::cleanup::apps::has_unreliable_focus(&identity.bundle_id) {
        return false;
    }
    let asked = std::time::Instant::now();
    let target = paste_target(identity.pid);
    log::debug!(
        "Paste target in {}: {:?} ({:?})",
        identity.bundle_id,
        target,
        asked.elapsed()
    );
    target == PasteTarget::NotEditable
}

fn paste_as_configured(
    text: String,
    submit: Option<AutoSubmitKey>,
    app_handle: AppHandle,
    settings: AppSettings,
    on_sent: &mut dyn FnMut(),
) -> Result<(), String> {
    let paste_method = settings.paste_method;
    let paste_delay_ms = settings.paste_delay_ms;
    let paste_delay_after_ms = settings.paste_delay_after_ms;

    // Append trailing space if setting is enabled
    let text = if settings.append_trailing_space && wants_trailing_space(&text) {
        format!("{} ", text)
    } else {
        text
    };

    info!(
        "Using paste method: {:?}, delay before: {}ms, delay after: {}ms",
        paste_method, paste_delay_ms, paste_delay_after_ms
    );

    // Perform the paste operation
    match paste_method {
        PasteMethod::None => {
            info!("PasteMethod::None selected - skipping paste action");
        }
        PasteMethod::Direct => {
            paste_direct(&text, &app_handle)?;
            on_sent();
        }
        PasteMethod::CtrlV => {
            // Debug-gated receipt-sequenced paste (#502): restore the clipboard
            // after the target actually reads the transcript, not on a timer.
            // On success it fully handles the paste (including auto-submit and
            // clipboard handling) asynchronously; on failure fall through to
            // the legacy path untouched.
            if settings.reliable_paste {
                // Runs entirely on the main thread, as it requires.
                let (text, app) = (text.clone(), app_handle.clone());
                let (auto_submit, auto_submit_key, clipboard_handling) = (
                    submit.is_some(),
                    submit.unwrap_or_default(),
                    settings.clipboard_handling,
                );
                let reliable_result = with_enigo(&app_handle, move |enigo| {
                    crate::paste_tx::try_reliable_paste(
                        &text,
                        &app,
                        &paste_method,
                        enigo,
                        auto_submit,
                        auto_submit_key,
                        clipboard_handling,
                    )
                });
                match reliable_result {
                    Ok(()) => {
                        on_sent();
                        return Ok(());
                    }
                    Err(e) => {
                        log::warn!("Reliable paste unavailable ({e}); falling back to legacy paste")
                    }
                }
            }
            paste_via_clipboard(
                &text,
                &app_handle,
                paste_delay_ms,
                paste_delay_after_ms,
                on_sent,
            )?
        }
    }

    if let Some(key) = submit.filter(|_| should_send_auto_submit(true, paste_method)) {
        std::thread::sleep(Duration::from_millis(50));
        if let Err(error) = with_enigo(&app_handle, move |enigo| send_return_key(enigo, key)) {
            log::warn!("Paste succeeded, but auto-submit failed: {error}");
        }
    }

    // After pasting, optionally copy to clipboard based on settings
    if settings.clipboard_handling == ClipboardHandling::CopyToClipboard {
        write_text_to_clipboard(&app_handle, &text)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_spoken_enter_replaces_the_auto_submit_key() {
        let mut settings = crate::settings::get_default_settings();
        assert_eq!(submit_key(None, &settings), None);
        assert_eq!(
            submit_key(Some(OutputKey::Enter), &settings),
            Some(AutoSubmitKey::Enter)
        );
        settings.auto_submit = true;
        settings.auto_submit_key = AutoSubmitKey::CmdEnter;
        assert_eq!(submit_key(None, &settings), Some(AutoSubmitKey::CmdEnter));
        // One key, and the one that was said.
        assert_eq!(
            submit_key(Some(OutputKey::Enter), &settings),
            Some(AutoSubmitKey::Enter)
        );
    }

    #[test]
    fn no_trailing_space_after_a_line_break() {
        assert!(wants_trailing_space("Hola."));
        assert!(!wants_trailing_space("Hola.\n"));
        assert!(!wants_trailing_space("Hola. "));
    }

    #[test]
    fn auto_submit_requires_setting_enabled() {
        assert!(!should_send_auto_submit(false, PasteMethod::CtrlV));
        assert!(!should_send_auto_submit(false, PasteMethod::Direct));
    }

    #[test]
    fn auto_submit_skips_none_paste_method() {
        assert!(!should_send_auto_submit(true, PasteMethod::None));
    }

    #[test]
    fn auto_submit_runs_for_active_paste_methods() {
        assert!(should_send_auto_submit(true, PasteMethod::CtrlV));
        assert!(should_send_auto_submit(true, PasteMethod::Direct));
    }

    #[test]
    fn clipboard_is_restored_before_key_injection_error_is_returned() {
        let restored = Cell::new(false);
        let result = finish_clipboard_paste(Err("input failed".into()), 0, || {
            restored.set(true);
        });

        assert_eq!(result.unwrap_err(), "input failed");
        assert!(restored.get());
    }
}
