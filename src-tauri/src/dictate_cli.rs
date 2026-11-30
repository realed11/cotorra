//! `--dictate-file WAV`, debug builds only: a dictation of a speech file,
//! run as if the file were being spoken into the microphone, for measuring
//! how long a dictation takes after the key is released.
//!
//! The file's audio goes through the recording's own voice detection
//! ([`CaptureSink`]) one frame at a time at real-time pace, so the speech
//! model sees what it would see live. When the audio ends (plus `--tail-ms`
//! of the key still held) the key is "released" and the dictation runs the
//! app's own steps: the transcription of the recording, the voice commands,
//! the local cleanup and the output rules. Nothing is pasted, the microphone
//! is never opened and no Accessibility context is read.
//!
//! Run it with `COTORRA_DATA_DIR` pointing at a folder of its own (with a
//! `settings_store.json` and a `cleanup-models` folder, which may hold links
//! to the app's model files): the app's own settings are then never read or
//! written. `--repeat N` dictates the file N times on the loaded models.

use crate::actions::{clean_locally, output_text, partial_sink};
use crate::audio_toolkit::VadPolicy;
use crate::audio_toolkit::{constants::WHISPER_SAMPLE_RATE, read_wav_samples, CaptureSink};
use crate::cleanup::{CapturedContext, CleanupManager};
use crate::cli::CliArgs;
use crate::managers::audio::create_capture_vad;
use crate::managers::transcription::policy::{live_decode, LiveDecode, ModelTraits};
use crate::managers::transcription::TranscriptionManager;
use crate::output_rules::{self, Rules};
use crate::settings::{get_settings, write_settings};
use handy_recorder::{AudioChunk, Sink};
use serde::Serialize;
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// One dictation of the file: how long each stage took after the release,
/// and what would have been pasted.
#[derive(Serialize)]
struct Run {
    /// Seconds of speech the recording kept.
    recorded_secs: f64,
    transcription_ms: u128,
    cleanup_ms: u128,
    rules_ms: u128,
    /// From the key release to the text being ready to paste.
    release_to_ready_ms: u128,
    cleanup: String,
    transcript: String,
    pasted: String,
}

/// Runs `--dictate-file`; the process exit code.
pub fn run(app: &AppHandle, wav: &Path, args: &CliArgs) -> i32 {
    if !cfg!(debug_assertions) {
        eprintln!("error: --dictate-file is only available in debug builds");
        return 2;
    }
    if std::env::var_os("COTORRA_DATA_DIR").is_none() {
        eprintln!("error: set COTORRA_DATA_DIR so the app's own settings are left alone");
        return 2;
    }
    let audio = match read_wav_samples(wav) {
        Ok(audio) => audio,
        Err(e) => {
            eprintln!("error: cannot read {}: {e:#}", wav.display());
            return 2;
        }
    };
    let tm = Arc::clone(&app.state::<Arc<TranscriptionManager>>());
    // Never read what is on this Mac's screen; this folder's settings are
    // the CLI's own.
    let mut settings = get_settings(app);
    if settings.cleanup_use_context {
        settings.cleanup_use_context = false;
        write_settings(app, settings.clone());
    }
    if let Err(e) = tm.load_model(&settings.selected_model) {
        eprintln!("error: cannot load {}: {e:#}", settings.selected_model);
        return 1;
    }
    let cleanup = app
        .try_state::<Arc<CleanupManager>>()
        .map(|cleanup| Arc::clone(&cleanup));

    let mut failed = false;
    for run in 1..=args.repeat.unwrap_or(1).max(1) {
        match dictate(app, &tm, cleanup.as_ref(), &audio, args) {
            Ok(result) => {
                if args.json {
                    match serde_json::to_string(&result) {
                        Ok(line) => println!("{line}"),
                        Err(e) => eprintln!("error: {e}"),
                    }
                } else {
                    println!(
                        "run {run}: {:.1} s of speech; release to ready {} ms (transcription {} ms, cleanup {} ms: {}, rules {} ms)\n{}\n",
                        result.recorded_secs,
                        result.release_to_ready_ms,
                        result.transcription_ms,
                        result.cleanup_ms,
                        result.cleanup,
                        result.rules_ms,
                        result.pasted
                    );
                }
            }
            Err(e) => {
                eprintln!("error: run {run}: {e:#}");
                failed = true;
            }
        }
    }
    i32::from(failed)
}

/// One dictation of `audio`, spoken at real-time pace.
fn dictate(
    app: &AppHandle,
    tm: &Arc<TranscriptionManager>,
    cleanup: Option<&Arc<CleanupManager>>,
    audio: &[f32],
    args: &CliArgs,
) -> anyhow::Result<Run> {
    let settings = get_settings(app);

    // The key goes down: as `TranscribeAction::start` does, minus the
    // microphone and the context (which the settings turn off).
    if let Some(cleanup) = cleanup {
        if args.single_pass {
            cleanup.warm_model(&settings);
        } else {
            cleanup.on_recording_start(true);
        }
    }
    let model_streams = app
        .state::<Arc<crate::managers::model::ModelManager>>()
        .get_model_info(&settings.selected_model)
        .is_some_and(|model| model.supports_streaming);
    let expected = ModelTraits {
        streaming: model_streams,
        long_form: false,
        work_ahead: false,
    };
    if !args.single_pass && live_decode(expected, settings.long_form_chunking) != LiveDecode::None {
        tm.start_stream_with(partial_sink(app));
    }
    let policy = match (settings.vad_enabled, model_streams) {
        (false, _) => VadPolicy::Disabled,
        (true, true) => VadPolicy::Streaming,
        (true, false) => VadPolicy::Offline,
    };
    let vad = create_capture_vad(settings.vad_backend, app)?;
    let frame = vad.frame_samples();
    let router = tm.stream_router();
    let (ready, _ready_rx) = mpsc::channel();
    let mut sink = CaptureSink::new(
        vad,
        policy,
        Arc::new(|_levels| {}),
        Arc::new(move |pcm: &[f32]| router.feed(pcm)),
        ready,
    );

    // The speech, one frame at a time, as the recorder delivers it, then
    // silence while the key stays down.
    let pace = Duration::from_secs_f64(frame as f64 / WHISPER_SAMPLE_RATE as f64);
    let tail = args.tail_ms.unwrap_or(0) as usize * WHISPER_SAMPLE_RATE as usize / 1000;
    let mut audio = audio.to_vec();
    audio.resize(audio.len() + tail, 0.0);
    let started = Instant::now();
    for (i, chunk) in audio.chunks(frame).enumerate() {
        let mut samples = chunk.to_vec();
        samples.resize(frame, 0.0);
        sink.process_chunk(AudioChunk {
            samples: &samples,
            sample_rate: WHISPER_SAMPLE_RATE,
            channels: 1,
            valid_frames: chunk.len(),
        });
        let due = started + pace * (i as u32 + 1);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }

    // The key comes up.
    let released = Instant::now();
    let ahead = cleanup.and_then(|cleanup| cleanup.take_work_ahead());
    let samples = sink.finish().samples;
    let recorded_secs = samples.len() as f64 / WHISPER_SAMPLE_RATE as f64;
    let transcription = tm.transcribe_recording(samples)?;
    let transcription_took = released.elapsed();

    let cleanup_started = Instant::now();
    let language = transcription
        .language
        .as_ref()
        .and_then(|decision| decision.language.clone());
    let captured = CapturedContext::default();
    let rules = Rules::new(&settings, None, language.as_deref());
    let spoken = output_rules::dictated(&transcription.text, settings.voice_press_enter, &rules);
    let (processed, summary) = match cleanup {
        Some(cleanup) => {
            let processed = tauri::async_runtime::block_on(clean_locally(
                cleanup,
                &settings,
                &spoken.text,
                language.as_deref(),
                transcription_took,
                &captured,
                ahead.as_deref(),
            ));
            let summary = if processed.post_processed_text.is_some() {
                "cleaned".to_string()
            } else {
                processed
                    .cleanup_error
                    .clone()
                    .map_or("not cleaned".to_string(), |e| format!("failed: {e}"))
            };
            (processed.final_text, summary)
        }
        None => (spoken.text.clone(), "no cleanup".to_string()),
    };
    let cleanup_took = cleanup_started.elapsed();

    let rules_started = Instant::now();
    let pasted =
        tauri::async_runtime::block_on(output_text(app, &processed, &spoken.text, &rules, None));
    let rules_took = rules_started.elapsed();

    Ok(Run {
        recorded_secs,
        transcription_ms: transcription_took.as_millis(),
        cleanup_ms: cleanup_took.as_millis(),
        rules_ms: rules_took.as_millis(),
        release_to_ready_ms: released.elapsed().as_millis(),
        cleanup: summary,
        transcript: transcription.text,
        pasted,
    })
}
