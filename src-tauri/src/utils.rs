use crate::audio_feedback::{Cue, SoundType};
use crate::managers::audio::AudioRecordingManager;
use crate::managers::transcription::TranscriptionManager;
use crate::shortcut;
use crate::TranscriptionCoordinator;
use log::info;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

// Re-export all utility modules for easy access
pub use crate::clipboard::*;
pub use crate::overlay::*;
pub use crate::tray::*;

/// Error types and codes that cloud providers and llama-server are known to
/// send. Only these are repeated in the log: any other value could be text
/// the answer copied from the request.
const KNOWN_ERROR_KINDS: &[&str] = &[
    "api_error",
    "authentication_error",
    "billing_error",
    "context_length_exceeded",
    "exceed_context_size_error",
    "insufficient_quota",
    "invalid_api_key",
    "invalid_request_error",
    "model_not_found",
    "not_found_error",
    "not_supported_error",
    "overloaded_error",
    "permission_error",
    "rate_limit_error",
    "rate_limit_exceeded",
    "request_too_large",
    "server_error",
    "timeout_error",
    "unavailable_error",
];

/// Bodies above this are not parsed: an error object is a few hundred bytes.
const ERROR_BODY_PARSE_LIMIT: usize = 16 * 1024;

/// The body's size and, when it is the usual JSON error object
/// (`{"error": {"type": …, "code": …}}`), the error's type and code if they
/// are among [`KNOWN_ERROR_KINDS`].
pub fn redact_error_body(body: &str) -> String {
    let parsed = (body.len() <= ERROR_BODY_PARSE_LIMIT)
        .then(|| serde_json::from_str::<serde_json::Value>(body).ok())
        .flatten();
    let error = parsed.as_ref().and_then(|value| value.get("error"));
    let mut summary = format!("[REDACTED, {} bytes", body.len());
    for name in ["type", "code"] {
        let kind = error
            .and_then(|error| error.get(name))
            .and_then(serde_json::Value::as_str)
            .and_then(|kind| KNOWN_ERROR_KINDS.iter().find(|known| **known == kind));
        if let Some(kind) = kind {
            summary.push_str(&format!(", {name} {kind}"));
        }
    }
    summary.push(']');
    summary
}

/// Main window's opening and minimum page size, in logical pixels.
pub const MAIN_WINDOW_SIZE: (f64, f64) = (1040.0, 720.0);

/// Title bar height in logical pixels (macOS draws it inside the inner size).
/// Call on the main thread.
pub fn measure_title_bar(window: &tauri::WebviewWindow) -> f64 {
    let Ok(ptr) = window.ns_window() else {
        return 0.0;
    };
    // SAFETY: `ns_window` is the live NSWindow behind `window`, and this runs
    // on the main thread.
    let ns_window = unsafe { &*(ptr as *const objc2_app_kit::NSWindow) };
    (ns_window.frame().size.height - ns_window.contentLayoutRect().size.height).max(0.0)
}

/// Centralized cancellation function that can be called from anywhere in the app.
/// Handles cancelling both recording and transcription operations and updates UI state.
pub fn cancel_current_operation(app: &AppHandle) {
    cancel(app, true);
}

/// A lone tap in double-tap mode expired. Restore audio without adding
/// an explicit cancellation sound to a stray key press.
pub fn discard_tap(app: &AppHandle) {
    cancel(app, false);
}

fn cancel(app: &AppHandle, explicit: bool) {
    info!("Initiating operation cancellation...");

    // Unregister the cancel shortcut asynchronously
    shortcut::unregister_cancel_shortcut(app);

    // Cancel any ongoing recording
    let audio_manager = app.state::<Arc<AudioRecordingManager>>();
    let recording_was_active = audio_manager.is_recording();
    let cue = (recording_was_active || crate::tray::dictation_in_progress(app)).then(Cue::next);
    // Start fading immediately, even if the device takes time to close.
    if explicit && recording_was_active {
        hide_cancelled_overlay(app);
    } else {
        hide_recording_overlay(app);
    }

    let cancelled_samples = audio_manager.cancel_recording();
    let input_silent = audio_manager.last_input_silent();
    if let Some(cue) = cue {
        // A recoverable dictation sounds once, when Undo actually appears.
        // Silent or short recordings have no card to give this feedback.
        let undo_card = notices_enabled()
            && cancelled_samples
                .as_ref()
                .is_some_and(|samples| crate::recovery::worth_keeping(samples, input_silent));
        cue.finish(app, (explicit && !undo_card).then_some(SoundType::Cancel));
    }

    // Abandon any live streaming transcription, and stop a transcription
    // already in progress
    let tm = app.state::<Arc<TranscriptionManager>>();
    tm.cancel_stream();
    tm.cancel_transcription();
    // And whatever was cleaned while the user spoke.
    if let Some(cleanup) = app.try_state::<Arc<crate::cleanup::CleanupManager>>() {
        cleanup.discard_work_ahead();
    }

    set_tray_state(app, crate::tray::TrayIconState::Idle);
    // A cancel can be a slip: keep a recording with speech in it, and offer
    // it back on the indicator.
    if let Some(samples) = cancelled_samples {
        crate::recovery::keep_cancelled(app, samples, input_silent);
    }

    // Unload model if immediate unload is enabled. Done before notifying the
    // coordinator, so a recording started next always loads afresh; it
    // doesn't wait for the cancelled work, so it never blocks this thread.
    tm.maybe_unload_immediately("cancellation");

    // Notify coordinator so it can keep lifecycle state coherent.
    if let Some(coordinator) = app.try_state::<TranscriptionCoordinator>() {
        coordinator.notify_cancel(recording_was_active);
    }

    info!("Operation cancellation completed - returned to idle state");
}

/// Returns true when the environment variable is set to a truthy value
/// (e.g. "1", "true", "yes", "on").
/// "0", "false", "no", "off" and empty string are treated as falsy (case-insensitive).
/// Returns false when the variable is not set.
pub fn env_flag_enabled(name: &str) -> bool {
    match std::env::var(name) {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "" | "0" | "false" | "no" | "off"
        ),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_flag_enabled_true_for_truthy_values() {
        for value in ["1", "true", "TRUE", "yes", "on", " 1 "] {
            std::env::set_var("HANDY_TEST_FLAG_TRUTHY", value);
            assert!(env_flag_enabled("HANDY_TEST_FLAG_TRUTHY"), "{value:?}");
        }
        std::env::remove_var("HANDY_TEST_FLAG_TRUTHY");
    }

    #[test]
    fn env_flag_enabled_false_for_falsy_or_unset() {
        assert!(!env_flag_enabled("HANDY_TEST_FLAG_UNSET"));

        for value in ["0", "false", "FALSE", "no", "off", ""] {
            std::env::set_var("HANDY_TEST_FLAG_FALSY", value);
            assert!(!env_flag_enabled("HANDY_TEST_FLAG_FALSY"), "{value:?}");
        }
        std::env::remove_var("HANDY_TEST_FLAG_FALSY");
    }

    #[test]
    fn an_error_body_keeps_its_known_type_and_code_but_not_its_message() {
        let cloud = r#"{"error":{"message":"No model for: mañana llamo a Lucía","type":"invalid_request_error","param":null,"code":"model_not_found"}}"#;
        assert_eq!(
            redact_error_body(cloud),
            format!(
                "[REDACTED, {} bytes, type invalid_request_error, code model_not_found]",
                cloud.len()
            )
        );

        // llama-server's code is the HTTP status, which the caller logs itself.
        let local = r#"{"error":{"code":400,"message":"mañana llamo a Lucía","type":"exceed_context_size_error"}}"#;
        assert_eq!(
            redact_error_body(local),
            format!(
                "[REDACTED, {} bytes, type exceed_context_size_error]",
                local.len()
            )
        );
    }

    #[test]
    fn an_error_body_cannot_pass_a_name_or_a_number_off_as_its_kind() {
        for body in [
            r#"{"error":{"type":"Lucia","code":"Lucia.Ortega"}}"#,
            r#"{"error":{"type":"lucia_ortega","code":4821}}"#,
            r#"{"error":{"type":4821,"code":"4821"}}"#,
        ] {
            assert_eq!(
                redact_error_body(body),
                format!("[REDACTED, {} bytes]", body.len()),
                "{body:?}"
            );
        }
    }

    #[test]
    fn an_oversized_error_body_is_measured_but_not_parsed() {
        let padding = "1,".repeat(ERROR_BODY_PARSE_LIMIT);
        let body = format!(r#"{{"error":{{"type":"server_error"}},"padding":[{padding}1]}}"#);
        assert_eq!(
            redact_error_body(&body),
            format!("[REDACTED, {} bytes]", body.len())
        );
    }

    #[test]
    fn debug_builds_also_hide_the_error_body() {
        let kept = redact_error_body("mañana llamo a Lucía").contains("Lucía");
        assert!(!kept);
    }

    #[test]
    fn an_error_body_that_is_prose_keeps_only_its_size() {
        for body in [
            "mañana llamo a Lucía",
            "",
            r#"{"error":"mañana llamo a Lucía"}"#,
            r#"{"error":{"type":"mañana llamo a Lucía","code":"llamo a Lucía"}}"#,
            r#"{"error":{"type":"","code":null}}"#,
            r#"[{"error":{"type":"invalid_request_error"}}]"#,
        ] {
            assert_eq!(
                redact_error_body(body),
                format!("[REDACTED, {} bytes]", body.len()),
                "{body:?}"
            );
        }
    }
}
