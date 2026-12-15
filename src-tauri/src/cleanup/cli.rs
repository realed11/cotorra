//! `--clean-text FILE`, debug builds only: runs a transcript through the
//! dictation's own text path (voice commands, the cleanup with its real
//! deadlines, the output rules) and prints what would be pasted and how
//! long the cleanup took. No microphone, no paste, no window.
//!
//! It starts its own `llama-server` on a free port and stops it on exit,
//! with the default model for this Mac (`--cleanup-model` for another) from
//! the app's models folder (only read; `COTORRA_CLEANUP_MODELS` points
//! elsewhere). Settings are the defaults: the user's are never read or
//! written.
//!
//! The model starts loading when the "recording" starts, as in the app; the
//! transcript arrives `--speak-ms` later (default 0, the worst case after an
//! idle unload). `--repeat N` cleans it again N-1 times on the loaded model.
//!
//! A `.json` file is a list of benchmark samples instead (the format of
//! `bench/cleanup/samples.json`): each goes through the same path with its
//! own context (app, tone, vocabulary, text before the cursor), is checked
//! against its `must_contain`, `must_not_contain` and `lines`, and a score
//! is printed at the end. `--pieces` cuts every text as a dictation is cut
//! while it is spoken, each piece cleaned on its own, as when every piece
//! was cleaned ahead; without it, as after the release. `--json` prints one
//! line per sample.

use super::{
    clean_pieces, clean_text, deadline_for, models, sidecar_path, split, warm, CleanupOutcome,
};
use crate::cleanup::apps::AppCategory;
use crate::cleanup::prompt::PromptInput;
use crate::cli::CliArgs;
use crate::output_rules::{self, Rules};
use crate::settings::{get_default_settings, CleanupModelId, CleanupTone};
use serde::{Deserialize, Serialize};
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

/// One benchmark sample, as `bench/cleanup/*.json` holds them.
#[derive(Deserialize)]
struct Sample {
    id: String,
    lang: Option<String>,
    #[serde(default)]
    spoken_languages: Vec<String>,
    text: String,
    app: Option<String>,
    category: Option<String>,
    tone: Option<String>,
    #[serde(default)]
    vocabulary: Vec<String>,
    /// Terms added by editing a previous paste.
    #[serde(default)]
    learned_words: Vec<String>,
    before: Option<String>,
    /// Names seen around the cursor, as the context would give them.
    #[serde(default)]
    names: Vec<String>,
    /// Words the system's spell checker would know, which this path cannot
    /// ask: the ones of every sample together stand in for it.
    #[serde(default)]
    ordinary_words: Vec<String>,
    #[serde(default)]
    must_contain: Vec<String>,
    #[serde(default)]
    must_not_contain: Vec<String>,
    lines: Option<usize>,
    /// Whether the items of a numbered or bulleted list end in a period.
    list_item_period: Option<bool>,
    /// The "dictate punctuation" setting, off unless the sample turns it on.
    #[serde(default)]
    spoken_punctuation: bool,
}

/// One sample's result.
#[derive(Serialize)]
struct Scored {
    id: String,
    passed: bool,
    outcome: String,
    ms: u128,
    missing: Vec<String>,
    forbidden: Vec<String>,
    lines: Option<usize>,
    /// What sent the first eligible piece to the model (`plain::Sign`).
    /// Absent if every piece was skipped or handled by the rules.
    asked: Option<String>,
    pasted: String,
}

/// Whole words for a plain needle, so "eh" does not match "hecho"; any
/// substring otherwise. A `must_contain` entry may list alternatives: `diez|10`.
pub(crate) fn has(out: &str, needle: &str) -> bool {
    if needle.chars().all(|c| c.is_alphanumeric() || c == ' ') {
        out.match_indices(needle).any(|(start, matched)| {
            let before = out[..start].chars().next_back();
            let after = out[start + matched.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    } else {
        out.contains(needle)
    }
}

fn category(name: &str) -> AppCategory {
    match name {
        "personal" => AppCategory::Personal,
        "work" => AppCategory::Work,
        "email" => AppCategory::Email,
        _ => AppCategory::Other,
    }
}

fn tone(name: &str) -> CleanupTone {
    match name {
        "casual" => CleanupTone::Casual,
        "very casual" => CleanupTone::VeryCasual,
        _ => CleanupTone::None,
    }
}

/// Runs `--clean-text`; the process exit code.
pub fn run(file: &Path, args: &CliArgs) -> i32 {
    if !cfg!(debug_assertions) {
        eprintln!("error: --clean-text is only available in debug builds");
        return 2;
    }
    let contents = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("error: cannot read {}: {e}", file.display());
            return 1;
        }
    };
    let Some(models_dir) = models_dir() else {
        eprintln!("error: no models folder");
        return 1;
    };
    let id = match args.cleanup_model.as_deref() {
        None => models::default_model(),
        Some(name) => match serde_json::from_value::<CleanupModelId>(name.into()) {
            Ok(id) => id,
            Err(_) => {
                eprintln!("error: no cleanup model {name}");
                return 2;
            }
        },
    };
    let model = models::model(id);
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
    };
    let server = match super::LlamaServer::new() {
        Ok(server) => server,
        Err(e) => {
            eprintln!("error: {e:#}");
            return 1;
        }
    };

    let code = if file.extension().is_some_and(|ext| ext == "json") {
        match serde_json::from_str::<Vec<Sample>>(&contents) {
            Ok(samples) => {
                let ordinary: std::collections::HashSet<String> = samples
                    .iter()
                    .flat_map(|sample| sample.ordinary_words.iter().cloned())
                    .collect();
                // No sample names any: nothing can say, as in a build with
                // no spell checker to ask.
                if !ordinary.is_empty() {
                    crate::audio_toolkit::set_ordinary_word_check(move |word| {
                        Some(ordinary.contains(word))
                    });
                }
                bench(&server, &launch, model, &samples, args)
            }
            Err(e) => {
                eprintln!("error: {} is not a list of samples: {e}", file.display());
                2
            }
        }
    } else {
        one(&server, &launch, model, contents.trim(), args)
    };
    server.stop();
    code
}

/// Cleans one sample's text as a dictation would, with its context.
async fn clean_sample(
    server: &std::sync::Arc<super::LlamaServer>,
    launch: &super::Launch,
    model: &models::CleanupModel,
    sample: &Sample,
    pieces: bool,
) -> (String, CleanupOutcome, Duration, Option<String>) {
    let mut settings = get_default_settings();
    settings.custom_words.clone_from(&sample.vocabulary);
    settings.learned_words.clone_from(&sample.learned_words);
    let category = sample.category.as_deref().map(category);
    let rules = Rules::new(&settings, None, sample.lang.as_deref())
        .in_tone(sample.tone.as_deref().map_or(CleanupTone::None, tone))
        .for_sample(category, sample.spoken_punctuation);
    let spoken = output_rules::dictated(&sample.text, settings.voice_press_enter, &rules).text;
    let started = Instant::now();
    let prepared = super::prepare(&spoken, &settings, &sample.names, sample.lang.as_deref());
    let input = PromptInput {
        text: &prepared,
        language: sample.lang.as_deref(),
        spoken_languages: &sample.spoken_languages,
        app: sample.app.as_deref(),
        category,
        tone: None,
        vocabulary: &sample.vocabulary,
        before: sample.before.as_deref(),
        names: &sample.names,
    };
    let outcome = if pieces && prepared.chars().count() <= super::MAX_DICTATION_CHARS {
        let cut = split::pieces(&prepared);
        clean_pieces(server, launch.clone(), model.format, &input, cut, None).await
    } else {
        clean_text(server, launch.clone(), model.format, &input, None).await
    };
    let took = started.elapsed();
    // Keep diagnostics out of the measured path. A sign on the whole
    // text might not exist on any piece actually sent to the server.
    let asked = if matches!(outcome, CleanupOutcome::Skipped(_)) {
        None
    } else {
        let cut = if pieces {
            split::pieces(&prepared)
        } else {
            super::release_pieces(&input, None)
        };
        let terms = super::piece_vocabularies(&cut, &input);
        super::piece_inputs(&input, &cut, &terms)
            .iter()
            .filter(|piece| super::guard::skip_reason(piece.text).is_none())
            .find_map(|piece| super::plain::judged(piece).err())
            .map(|sign| format!("{sign:?}"))
    };
    let cleaned = match &outcome {
        CleanupOutcome::Cleaned(text) => text.as_str(),
        _ => prepared.as_ref(),
    };
    (
        output_rules::rewrite(cleaned, &spoken, &rules),
        outcome,
        took,
        asked,
    )
}

fn bench(
    server: &std::sync::Arc<super::LlamaServer>,
    launch: &super::Launch,
    model: &models::CleanupModel,
    samples: &[Sample],
    args: &CliArgs,
) -> i32 {
    let runs = args.repeat.unwrap_or(1).max(1);
    tauri::async_runtime::block_on(async {
        if let Err(e) = warm(server, launch.clone(), model.format).await {
            eprintln!("error: the server did not start: {e:#}");
            return 1;
        }
        let mut passed = 0;
        let mut total = 0;
        let mut times = Vec::new();
        for _ in 0..runs {
            for sample in samples {
                let (pasted, outcome, took, asked) =
                    clean_sample(server, launch, model, sample, args.pieces).await;
                let missing: Vec<String> = sample
                    .must_contain
                    .iter()
                    .filter(|needle| !needle.split('|').any(|alt| has(&pasted, alt)))
                    .cloned()
                    .collect();
                let forbidden: Vec<String> = sample
                    .must_not_contain
                    .iter()
                    .filter(|needle| has(&pasted, needle))
                    .cloned()
                    .collect();
                let lines = pasted.lines().count();
                let lines_ok = sample.lines.is_none_or(|wanted| wanted == lines);
                let periods_ok = sample.list_item_period.is_none_or(|period| {
                    pasted
                        .lines()
                        .filter(|line| split::ends_in_list_item(line))
                        .all(|item| item.trim_end().ends_with('.') == period)
                });
                let ok = missing.is_empty() && forbidden.is_empty() && lines_ok && periods_ok;
                passed += usize::from(ok);
                total += 1;
                times.push(took);
                let scored = Scored {
                    id: sample.id.clone(),
                    passed: ok,
                    outcome: outcome.summary(),
                    ms: took.as_millis(),
                    missing,
                    forbidden,
                    lines: sample.lines.map(|_| lines),
                    asked,
                    pasted,
                };
                if args.json {
                    match serde_json::to_string(&scored) {
                        Ok(line) => println!("{line}"),
                        Err(e) => eprintln!("error: {e}"),
                    }
                } else {
                    println!(
                        "{} {:>5} ms  {}  {}{}{}{}\n        {:?}",
                        if ok { "ok  " } else { "FAIL" },
                        scored.ms,
                        scored.id,
                        scored.outcome,
                        if scored.missing.is_empty() {
                            String::new()
                        } else {
                            format!("  missing={:?}", scored.missing)
                        },
                        if scored.forbidden.is_empty() {
                            String::new()
                        } else {
                            format!("  forbidden={:?}", scored.forbidden)
                        },
                        match (lines_ok, periods_ok) {
                            (true, true) => String::new(),
                            (false, _) => format!("  lines={lines}"),
                            (true, false) => "  list item periods".to_string(),
                        },
                        scored.pasted
                    );
                }
            }
        }
        times.sort();
        let median = times.get(times.len() / 2).copied().unwrap_or_default();
        let max = times.last().copied().unwrap_or_default();
        eprintln!(
            "{}{}: {passed}/{total} passed, median {} ms, max {} ms",
            model.name,
            if args.pieces { " in pieces" } else { "" },
            median.as_millis(),
            max.as_millis()
        );
        i32::from(passed < total)
    })
}

fn one(
    server: &std::sync::Arc<super::LlamaServer>,
    launch: &super::Launch,
    model: &models::CleanupModel,
    transcript: &str,
    args: &CliArgs,
) -> i32 {
    let settings = get_default_settings();
    let language =
        crate::audio_toolkit::detect_output_language(transcript, &settings.spoken_languages);
    let rules = Rules::new(&settings, None, language.as_deref());
    let spoken = output_rules::dictated(transcript, settings.voice_press_enter, &rules).text;
    let prepared = super::prepare(&spoken, &settings, &[], language.as_deref());
    let input = PromptInput {
        text: &prepared,
        language: language.as_deref(),
        spoken_languages: &settings.spoken_languages,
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
            let format = model.format;
            tauri::async_runtime::spawn(async move { warm(&server, launch, format).await })
        };
        tokio::time::sleep(speak).await;
        for run in 1..=runs {
            let started = Instant::now();
            let outcome = if args.pieces {
                let cut = split::pieces(&prepared);
                clean_pieces(server, launch.clone(), model.format, &input, cut, None).await
            } else {
                clean_text(server, launch.clone(), model.format, &input, None).await
            };
            let took = started.elapsed();
            let cleaned = match &outcome {
                CleanupOutcome::Cleaned(text) => text.as_str(),
                _ => prepared.as_ref(),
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
    i32::from(failed)
}
