//! Checks on `capabilities/*.json`: what each window may ask of the app.
//!
//! The content policy keeps a foreign script from running in a window. These
//! permissions bound what one could do if it ran anyway: a window that can
//! open any link can send data out in the address, and one that can read
//! files can read the dictations. So each window gets what the interface
//! calls and no more, and a change to either file has to be made here too.

use serde_json::{json, Value};

/// The capability files, by name. A file this module does not expect fails
/// the test that looks for it.
fn capability(file: &str) -> Value {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities");
    let files: Vec<String> = std::fs::read_dir(dir)
        .expect("read capabilities")
        .map(|entry| {
            entry
                .expect("read entry")
                .file_name()
                .into_string()
                .unwrap()
        })
        .collect();
    let mut sorted = files.clone();
    sorted.sort();
    assert_eq!(sorted, ["default.json", "overlay.json"]);

    let text = std::fs::read_to_string(format!("{dir}/{file}")).expect("read capability");
    serde_json::from_str(&text).expect("parse capability")
}

#[test]
fn the_main_window_has_what_the_interface_calls_and_no_more() {
    let main = capability("default.json");
    assert_eq!(main["windows"], json!(["main"]));
    assert_eq!(
        main["permissions"],
        json!([
            // `listen`, for the app's events, focus changes and dropped files.
            "core:event:allow-listen",
            "core:event:allow-unlisten",
            // `getVersion`, in About and What's New.
            "core:app:allow-version",
            // The title bar strip: drag, and double click to zoom.
            "core:window:allow-start-dragging",
            "core:window:allow-internal-toggle-maximize",
            // The system language, when none is saved.
            "os:allow-locale",
            // Picking files to transcribe.
            "dialog:allow-open",
            "updater:allow-check",
            "updater:allow-download-and-install",
            // Restart after an update, or after granting a permission.
            "process:allow-restart",
            "macos-permissions:allow-check-accessibility-permission",
            "macos-permissions:allow-request-accessibility-permission",
            "macos-permissions:allow-check-microphone-permission",
            "macos-permissions:allow-request-microphone-permission",
            // Each address the interface opens, whole: the plugin compares
            // the text, so a pattern such as `.../cotorra/*` would also let
            // through `.../cotorra/../../other`, which the browser resolves
            // to another page. No `app` either: the default browser opens it.
            {
                "identifier": "opener:allow-open-url",
                "allow": [
                    { "url": "https://github.com/realed11/cotorra" },
                    { "url": "https://github.com/realed11/cotorra#models" },
                    { "url": "https://github.com/realed11/cotorra/issues/new" },
                    { "url": "https://github.com/cjpais/Handy" }
                ]
            }
        ])
    );
}

#[test]
fn the_overlay_listens_and_is_dragged_and_no_more() {
    let overlay = capability("overlay.json");
    assert_eq!(overlay["windows"], json!(["recording_overlay"]));
    assert_eq!(
        overlay["permissions"],
        json!([
            "core:event:allow-listen",
            "core:event:allow-unlisten",
            "core:window:allow-start-dragging",
            "os:allow-locale"
        ])
    );
}
