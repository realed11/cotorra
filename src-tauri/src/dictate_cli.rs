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
//!
//! A folder in place of the file dictates every `.wav` in it, in name
//! order, on the same loaded models: the way to replay recordings of a real
//! voice (the app keeps each dictation's in its `recordings` folder, with
//! the silences its voice detection removed). `--no-tail-read` leaves the
//! last chunk for the release, `--early-tail-read` reads it as soon as the
//! speaker goes quiet (another text: see `TailRead`), and `--fast` feeds the
//! audio without waiting, which says nothing of the times and is for
//! comparing the texts of many files.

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
use crate::timings::{self, Timing};
use handy_recorder::{AudioChunk, Sink};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// One dictation of the file: how long each stage took after the release,
/// and what would have been pasted.
#[derive(Serialize)]
struct Run {
    /// The file dictated.
    file: String,
    /// Seconds of speech the recording kept.
    recorded_secs: f64,
    /// Chunks the recording was decoded in, and how many before the release.
    chunks: usize,
    chunks_ahead: usize,
    /// Tentative reads made as the speaker went quiet, and whether the last
    /// chunk's transcript is one of them.
    tail_reads: usize,
    tail_read_used: bool,
    /// How long the speaker had been quiet at the release, as far as the
    /// audio says.
    quiet_ms: Option<u64>,
    /// The most a frame was fed behind its time. A busy machine holds the
    /// audio back, and 200 ms without any is a pause to the recording: a
    /// run that was this late may be cut where the speaker never paused,
    /// and its times and text say nothing.
    feed_late_ms: u128,
    /// Pieces the cleanup worked on, how many had been asked for before the
    /// release, and how many the rules cleaned without the model.
    pieces: usize,
    pieces_ahead: usize,
    pieces_by_rules: usize,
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
    let files = match wav_files(wav) {
        Ok(files) => files,
        Err(e) => {
            eprintln!("error: cannot read {}: {e:#}", wav.display());
            return 2;
        }
    };
    // Without a window or a microphone this is an app in the background, and
    // App Nap then holds its timers back: after a few minutes the audio was
    // fed up to 169 ms late, which the recording takes for pauses. Held
    // until the last file is done.
    let _awake = objc2_foundation::NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        objc2_foundation::NSActivityOptions::UserInitiated
            | objc2_foundation::NSActivityOptions::LatencyCritical,
        &objc2_foundation::NSString::from_str("Replaying a dictation at the pace it was spoken"),
    );
    // Read when a recording's decode begins.
    if args.no_tail_read {
        std::env::set_var("COTORRA_TAIL_READ", "0");
    } else if args.early_tail_read {
        std::env::set_var("COTORRA_TAIL_READ", "early");
    }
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
    for file in &files {
        let audio = match read_wav_samples(file) {
            Ok(audio) => audio,
            Err(e) => {
                eprintln!("error: cannot read {}: {e:#}", file.display());
                failed = true;
                continue;
            }
        };
        for run in 1..=args.repeat.unwrap_or(1).max(1) {
            match dictate(app, &tm, cleanup.as_ref(), file, &audio, args) {
                Ok(result) => {
                    if args.json {
                        match serde_json::to_string(&result) {
                            Ok(line) => println!("{line}"),
                            Err(e) => eprintln!("error: {e}"),
                        }
                    } else {
                        println!(
                            "run {run}: {:.1} s of speech; release to ready {} ms (transcription {} ms, {} of {} chunks ahead{}; cleanup {} ms: {}, rules {} ms)\n{}\n",
                            result.recorded_secs,
                            result.release_to_ready_ms,
                            result.transcription_ms,
                            result.chunks_ahead,
                            result.chunks,
                            if result.tail_read_used {
                                ", the last read as the speaker went quiet"
                            } else {
                                ""
                            },
                            result.cleanup_ms,
                            result.cleanup,
                            result.rules_ms,
                            result.pasted
                        );
                    }
                }
                Err(e) => {
                    eprintln!("error: run {run} of {}: {e:#}", file.display());
                    failed = true;
                }
            }
        }
    }
    i32::from(failed)
}

/// `path` itself, or every `.wav` in it when it is a folder, in name order.
fn wav_files(path: &Path) -> anyhow::Result<Vec<PathBuf>> {
    if !path.is_dir() {
        return Ok(vec![path.to_path_buf()]);
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(path)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|file| file.extension().is_some_and(|ext| ext == "wav"))
        .collect();
    files.sort();
    anyhow::ensure!(!files.is_empty(), "no .wav file in the folder");
    Ok(files)
}

/// One dictation of `audio`, spoken at real-time pace.
fn dictate(
    app: &AppHandle,
    tm: &Arc<TranscriptionManager>,
    cleanup: Option<&Arc<CleanupManager>>,
    file: &Path,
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
    let mut feed_late = Duration::ZERO;
    for (i, chunk) in audio.chunks(frame).enumerate() {
        let mut samples = chunk.to_vec();
        samples.resize(frame, 0.0);
        sink.process_chunk(AudioChunk {
            samples: &samples,
            sample_rate: WHISPER_SAMPLE_RATE,
            channels: 1,
            valid_frames: chunk.len(),
        });
        if !args.fast {
            let due = started + pace * (i as u32 + 1);
            let now = Instant::now();
            feed_late = feed_late.max(now.saturating_duration_since(due));
            std::thread::sleep(due.saturating_duration_since(now));
        }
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
    let mut pieces = crate::cleanup::PieceStats::default();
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
            if let Some(cleanup) = &processed.cleanup {
                pieces = cleanup.pieces;
            }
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

    let decode = transcription.decode.unwrap_or_default();
    let ready = released.elapsed();
    // A profile of its own keeps the waits it measured (never the app's:
    // these are not dictations anyone waited for).
    if let Some(data_dir) = crate::portable::data_dir() {
        let kept = timings::keep_in(
            data_dir,
            Timing {
                audio_ms: (recorded_secs * 1000.0) as u64,
                held_ms: Some(timings::ms(released.duration_since(started))),
                wait_ms: timings::ms(ready),
                transcription_ms: timings::ms(transcription_took),
                cleanup_ms: timings::ms(cleanup_took),
                rules_ms: timings::ms(rules_took),
                chunks: transcription.decode.map(|_| decode.chunks as u64),
                chunks_ahead: transcription.decode.map(|_| decode.while_recording as u64),
                tail_reads: transcription.decode.map(|_| decode.tail_reads as u64),
                tail_read_used: transcription.decode.map(|_| decode.tail_read_used),
                quiet_ms: decode.quiet_ms,
                pieces: pieces.pieces as u64,
                pieces_ahead: pieces.ahead as u64,
                pieces_by_rules: pieces.by_rules as u64,
                load_wait_ms: timings::ms(pieces.load_wait),
                speech_model: settings.selected_model.clone(),
                cleanup_model: cleanup.and_then(|cleanup| {
                    cleanup
                        .model_state(&settings)
                        .map(|(name, _)| name.to_string())
                }),
                cleanup_outcome: summary.clone(),
                ..Timing::default()
            },
        );
        if let Err(e) = kept {
            eprintln!("warning: the timing was not kept: {e:#}");
        }
    }
    Ok(Run {
        file: file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        recorded_secs,
        chunks: decode.chunks,
        chunks_ahead: decode.while_recording,
        tail_reads: decode.tail_reads,
        tail_read_used: decode.tail_read_used,
        quiet_ms: decode.quiet_ms,
        feed_late_ms: feed_late.as_millis(),
        pieces: pieces.pieces,
        pieces_ahead: pieces.ahead,
        pieces_by_rules: pieces.by_rules,
        transcription_ms: transcription_took.as_millis(),
        cleanup_ms: cleanup_took.as_millis(),
        rules_ms: rules_took.as_millis(),
        release_to_ready_ms: ready.as_millis(),
        cleanup: summary,
        transcript: transcription.text,
        pasted,
    })
}
