//! `--clean-text FILE`, debug builds only: runs a transcript through the
//! dictation's own text path (voice commands, the cleanup with its real
//! deadlines, the output rules) and prints what would be pasted and how
//! long the cleanup took. No microphone, no paste, no window.
//!
//! It starts its own `llama-server` on a free port and stops it on exit,
//! with the default model for this Mac from the app's models folder (only
//! read; `COTORRA_CLEANUP_MODELS` points elsewhere). Settings are the
//! defaults: the user's are never read or written.
//!
//! The model starts loading when the "recording" starts, as in the app; the
//! transcript arrives `--speak-ms` later (default 0, the worst case after an
//! idle unload). `--repeat N` cleans it again N-1 times on the loaded model.

use super::{clean_text, deadline_for, models, sidecar_path, warm, CleanupOutcome};
use crate::cleanup::prompt::PromptInput;
use crate::cli::CliArgs;
use crate::output_rules::{self, Rules};
use crate::settings::get_default_settings;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn models_dir() -> Option<PathBuf> {
    std::env::var_os("COTORRA_CLEANUP_MODELS")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| {
                PathBuf::from(home)
                    .join("Library/Application Support/dev.cotorra.app")
                    .join(super::MODELS_DIR)
            })
        })
}

/// Runs `--clean-text`; the process exit code.
pub fn run(file: &Path, args: &CliArgs) -> i32 {
    if !cfg!(debug_assertions) {
        eprintln!("error: --clean-text is only available in debug builds");
        return 2;
    }
    let transcript = match std::fs::read_to_string(file) {
        Ok(text) => text.trim().to_string(),
        Err(e) => {
            eprintln!("error: cannot read {}: {e}", file.display());
            return 1;
        }
    };
    let Some(models_dir) = models_dir() else {
        eprintln!("error: no models folder");
        return 1;
    };
    let model = models::model(models::default_model());
    if !model.is_downloaded_in(&models_dir) {
        eprintln!("error: {} is not in {}", model.name, models_dir.display());
        return 1;
    }
    let binary = match sidecar_path() {
        Ok(binary) => binary,
        Err(e) => {
            eprintln!("error: {e:#}");
            return 1;
        }
    };
    let launch = super::Launch {
        binary,
        model: model.path_in(&models_dir),
        log: None,
    };
    let server = match super::LlamaServer::new() {
        Ok(server) => server,
        Err(e) => {
            eprintln!("error: {e:#}");
            return 1;
        }
    };

    let settings = get_default_settings();
    let language =
        crate::audio_toolkit::detect_output_language(&transcript, &settings.spoken_languages);
    let rules = Rules::new(&settings, None, language.as_deref());
    let spoken = output_rules::dictated(&transcript, settings.voice_press_enter, &rules).text;
    let input = PromptInput {
        text: &spoken,
        language: language.as_deref(),
        ..PromptInput::default()
    };
    println!(
        "{}: {} words, {} characters, language {}, deadline {:?} once loaded",
        model.name,
        spoken.split_whitespace().count(),
        spoken.chars().count(),
        language.as_deref().unwrap_or("unknown"),
        deadline_for(&spoken)
    );

    let speak = Duration::from_millis(args.speak_ms.unwrap_or(0));
    let runs = args.repeat.unwrap_or(1).max(1);
    let mut failed = false;
    tauri::async_runtime::block_on(async {
        // The recording starts: the model loads while the user speaks.
        let warming = {
            let server = server.clone();
            let launch = launch.clone();
            tauri::async_runtime::spawn(async move { warm(&server, launch, model.format).await })
        };
        tokio::time::sleep(speak).await;
        for run in 1..=runs {
            let started = Instant::now();
            let outcome = clean_text(&server, launch.clone(), model.format, &input, None).await;
            let took = started.elapsed();
            let cleaned = match &outcome {
                CleanupOutcome::Cleaned(text) => text.as_str(),
                _ => spoken.as_str(),
            };
            let pasted = output_rules::rewrite(cleaned, &spoken, &rules);
            failed |= !matches!(outcome, CleanupOutcome::Cleaned(_));
            println!(
                "\nrun {run}: {} in {} ms{}\n{pasted}",
                outcome.summary(),
                took.as_millis(),
                if run == 1 {
                    format!(
                        " (transcript arrived {} ms after the load began)",
                        speak.as_millis()
                    )
                } else {
                    String::new()
                }
            );
        }
        let _ = warming.await;
    });
    server.stop();
    i32::from(failed)
}
