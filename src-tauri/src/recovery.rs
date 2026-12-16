//! Cancelled dictations that can be recovered.
//!
//! Escape used to throw the audio away. Now a cancelled recording with speech
//! in it is kept as a history entry marked cancelled, and the indicator offers
//! it back ("Dictation cancelled. Not on purpose?" with Undo). Undo
//! transcribes, cleans and pastes it as the dictation would have; Home can
//! recover it later without pasting.

use crate::actions::{output_text, run_output_actions};
use crate::audio_toolkit::read_wav_samples;
use crate::cleanup::{CapturedContext, CleanupManager};
use crate::managers::history::HistoryManager;
use crate::managers::transcription::TranscriptionManager;
use crate::notices::{self, Notice, NoticeAction, NoticeCode, NoticeSource};
use crate::output_rules::{self, Rules};
use crate::settings::get_settings;
use crate::utils;
use anyhow::{anyhow, Result};
use log::{debug, error, info};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Less audio than this is a slip of the key, not a dictation: one second at
/// 16 kHz. With voice detection on, only the speech counts towards it.
const MIN_SAMPLES: usize = 16_000;

/// Whether a cancelled recording is worth keeping.
pub(crate) fn worth_keeping(samples: &[f32], input_silent: bool) -> bool {
    !input_silent && samples.len() >= MIN_SAMPLES
}

/// Keeps a cancelled recording in history and offers it back on the
/// indicator. A short or silent one is discarded, as before.
pub fn keep_cancelled(app: &AppHandle, samples: Vec<f32>, input_silent: bool) {
    if !worth_keeping(&samples, input_silent) {
        debug!(
            "Cancelled recording discarded ({} samples, silent: {input_silent})",
            samples.len()
        );
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("keep-cancelled".into())
        .spawn(move || match save(&app, &samples) {
            Ok(entry_id) => {
                info!("Kept the cancelled dictation as history entry {entry_id}");
                notices::inform(
                    &app,
                    Notice::new(NoticeCode::DictationCancelled, NoticeSource::Dictation)
                        .with_action(NoticeAction::RecoverDictation { entry_id }),
                );
            }
            Err(e) => error!("Could not keep the cancelled dictation: {e:#}"),
        });
    if let Err(e) = spawned {
        error!("Could not start keeping the cancelled dictation: {e}");
    }
}

fn save(app: &AppHandle, samples: &[f32]) -> Result<i64> {
    let hm = app.state::<Arc<HistoryManager>>();
    let recording = hm.stage_recording(samples)?;
    Ok(hm.save_cancelled_entry(recording)?.id)
}

/// Undo on the indicator: recovers the entry and pastes it, on a thread of
/// its own. A failure is reported like a dictation's.
pub fn recover_in_background(app: &AppHandle, entry_id: i64) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("recover-dictation".into())
        .spawn(move || {
            if let Err(e) = recover(&app, entry_id, true) {
                error!("Could not recover history entry {entry_id}: {e:#}");
                notices::raise(
                    &app,
                    Notice::new(NoticeCode::TranscriptionFailed, NoticeSource::Dictation)
                        .with_detail(format!("{e:#}"))
                        .with_action(NoticeAction::RetryDictation { entry_id }),
                );
            }
        });
    if let Err(e) = spawned {
        error!("Could not start recovering the dictation: {e}");
    }
}

/// Transcribes and cleans a cancelled dictation, and makes it an ordinary
/// history entry. With `paste`, the text then goes where the cursor is, with
/// the indicator showing the work. Blocks: call it off the main thread.
pub fn recover(app: &AppHandle, entry_id: i64, paste: bool) -> Result<()> {
    if crate::tray::dictation_in_progress(app) {
        return Err(anyhow!("A dictation is under way"));
    }
    let hm = Arc::clone(&app.state::<Arc<HistoryManager>>());
    let tm = Arc::clone(&app.state::<Arc<TranscriptionManager>>());
    let entry = tauri::async_runtime::block_on(hm.get_entry_by_id(entry_id))?
        .ok_or_else(|| anyhow!("History entry {entry_id} not found"))?;
    let samples = read_wav_samples(hm.get_audio_file_path(&entry.file_name)?)?;
    let sample_count = samples.len();

    if paste {
        utils::show_transcribing_overlay(app);
    }
    let result = transcribe_and_clean(app, &tm, samples, paste);
    let recovered = match result {
        Ok(recovered) => recovered,
        Err(e) => {
            if paste {
                utils::hide_recording_overlay(app);
            }
            return Err(e);
        }
    };

    hm.update_transcription(
        entry_id,
        recovered.transcript.clone(),
        recovered.cleaned.clone(),
        None,
        None,
    )?;
    let count = hm.transcription_of(entry_id);
    if let Err(e) = hm.record_dictation(
        recovered.text().split_whitespace().count(),
        (sample_count / 16) as u64,
    ) {
        error!("Failed to record dictation stats: {e}");
    }
    if paste {
        deliver(app, &hm, entry_id, count, recovered);
    }
    Ok(())
}

/// A recovered dictation, and what the dictation's own pipeline needs to
/// paste it the same way.
struct Recovered {
    transcript: String,
    /// The transcript with its voice commands carried out.
    spoken: String,
    press_enter: bool,
    cleaned: Option<String>,
    context: CapturedContext,
}

impl Recovered {
    fn text(&self) -> &str {
        self.cleaned.as_deref().unwrap_or(&self.spoken)
    }
}

fn transcribe_and_clean(
    app: &AppHandle,
    tm: &TranscriptionManager,
    samples: Vec<f32>,
    paste: bool,
) -> Result<Recovered> {
    tm.initiate_model_load(true);
    let transcript = tm.transcribe(samples)?;
    if transcript.trim().is_empty() {
        return Err(anyhow!("The recording has no speech"));
    }

    let settings = get_settings(app);
    let cleanup = app
        .try_state::<Arc<CleanupManager>>()
        .map(|cleanup| Arc::clone(&cleanup));
    // The context read when the cancelled recording started is still there,
    // unless a dictation since has used it.
    let context = cleanup
        .as_ref()
        .map(|cleanup| cleanup.take_context(&settings))
        .unwrap_or_default();
    let rules = Rules::new(&settings, context.context.as_ref(), None);
    let output_rules::Dictated {
        text: spoken,
        press_enter,
        // The clipboard is not what it was when the dictation was cancelled.
        paste_clipboard: _,
    } = output_rules::dictated(&transcript, settings.voice_press_enter, &rules);

    let mut cleaned = None;
    if let Some(cleanup) = cleanup {
        if paste && cleanup.will_clean(&settings, &spoken) {
            utils::show_processing_overlay(app);
        }
        let report = tauri::async_runtime::block_on(
            cleanup.clean_dictation(&settings, &spoken, None, &context, None),
        );
        (cleaned, _) = report.into_text_and_error();
    }
    Ok(Recovered {
        transcript,
        spoken,
        press_enter,
        cleaned,
        context,
    })
}

/// Pastes the recovered text through the dictation's own output rules.
fn deliver(app: &AppHandle, hm: &HistoryManager, entry_id: i64, count: u64, recovered: Recovered) {
    let settings = get_settings(app);
    let context = recovered.context.context.as_ref();
    let rules = Rules::new(&settings, context, None);
    let text = tauri::async_runtime::block_on(output_text(
        app,
        recovered.text(),
        &recovered.spoken,
        &rules,
        context,
    ));
    let pasted = text.clone();
    let actions = output_rules::compose(text, recovered.press_enter);
    let notice = match run_output_actions(actions, app, || {}) {
        Ok(utils::PasteOutcome::Pasted) => None,
        Ok(utils::PasteOutcome::Copied) => Some(NoticeCode::NoTextField),
        Err(e) => {
            error!("Failed to paste the recovered dictation: {e}");
            Some(NoticeCode::PasteFailed)
        }
    };
    match notice {
        Some(code) => notices::raise(app, Notice::new(code, NoticeSource::Dictation)),
        None => utils::hide_recording_overlay(app),
    }
    if let Err(e) = hm.set_pasted_text(entry_id, count, &pasted) {
        error!("Failed to keep the recovered dictation's pasted text: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_second_or_more_of_real_audio_is_kept() {
        assert!(worth_keeping(&vec![0.1; MIN_SAMPLES], false));
        assert!(!worth_keeping(&vec![0.1; MIN_SAMPLES - 1], false));
        assert!(!worth_keeping(&vec![0.0; MIN_SAMPLES * 4], true));
        assert!(!worth_keeping(&[], false));
    }
}
