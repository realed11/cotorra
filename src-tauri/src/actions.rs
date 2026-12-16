use crate::audio_feedback::{Cue, SoundType};
use crate::audio_toolkit::VadPolicy;
use crate::cleanup::ahead::WorkAhead;
use crate::cleanup::{CapturedContext, CleanupManager, PieceStats};
use crate::context::DictationContext;
use crate::managers::audio::{recording_notice_code, AudioRecordingManager};
use crate::managers::history::{HistoryEntry, HistoryManager};
use crate::managers::model::ModelManager;
use crate::managers::transcription::policy::{live_decode, LiveDecode, ModelTraits};
use crate::managers::transcription::StreamWorkKind;
use crate::managers::transcription::{Transcription, TranscriptionManager};
use crate::notices::{self, Notice, NoticeAction, NoticeCode, NoticeSource};
use crate::output_rules::{self, OutputAction, OutputKey, Rules};
use crate::settings::{get_settings, AppSettings, OverlayStyle};
use crate::shortcut;
use crate::timings::{self, KeyDown, Timing, Timings};
use crate::tray::{set_tray_state, TrayIconState};
use crate::utils::{
    self, show_processing_overlay, show_recording_overlay, show_transcribing_overlay,
};
use crate::TranscriptionCoordinator;
use log::{debug, error, warn};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// How a dictation ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum TranscriptionOutcome {
    /// The text was typed.
    Typed,
    /// Nothing was heard, so nothing was typed.
    Empty,
    /// The microphone sent only digital silence (e.g. muted).
    Silent,
    /// Transcribing or pasting failed.
    Failed,
}

/// Emitted when a dictation finishes (not on cancel); onboarding uses it to measure speed.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct TranscriptionCompleteEvent {
    pub outcome: TranscriptionOutcome,
    pub audio_seconds: f64,
    pub wait_seconds: f64,
}

fn emit_transcription_complete(
    app: &AppHandle,
    outcome: TranscriptionOutcome,
    sample_count: usize,
    stop_time: Instant,
) {
    let event = TranscriptionCompleteEvent {
        outcome,
        audio_seconds: sample_count as f64
            / crate::audio_toolkit::constants::WHISPER_SAMPLE_RATE as f64,
        wait_seconds: stop_time.elapsed().as_secs_f64(),
    };
    if let Err(e) = event.emit(app) {
        warn!("Failed to emit transcription complete: {e}");
    }
}

/// Nothing to type: `Silent` if the microphone sent only zeros, else `Empty`.
fn empty_outcome(input_silent: bool) -> TranscriptionOutcome {
    if input_silent {
        TranscriptionOutcome::Silent
    } else {
        TranscriptionOutcome::Empty
    }
}

/// Ends a dictation that has nothing to type. A microphone that sent only
/// digital silence (muted, or the wrong default device) gets a notice, so it
/// doesn't look like the model missed the speech (#1899).
fn finish_without_text(
    app: &AppHandle,
    input_silent: bool,
    sample_count: usize,
    stop_time: Instant,
) {
    if input_silent {
        warn!("The microphone sent only digital silence; nothing was transcribed");
        notices::raise(
            app,
            Notice::new(NoticeCode::MicrophoneSilent, NoticeSource::Dictation)
                .with_action(NoticeAction::OpenMicrophoneSettings),
        );
    } else {
        utils::hide_recording_overlay(app);
    }
    set_tray_state(app, TrayIconState::Idle);
    emit_transcription_complete(app, empty_outcome(input_silent), sample_count, stop_time);
}

const CANCELLATION_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Deadline for the whole post-processing step, retries included. The HTTP
/// client only bounds connecting, so an endpoint that accepts the request and
/// never answers would otherwise hold the dictation until a proxy gives up.
const POST_PROCESS_TIMEOUT: Duration = Duration::from_secs(60);

/// Bumped per recording session, so a late paste from an earlier session
/// doesn't reset the tray or hide the overlay of a newer one.
static RECORDING_SESSION: AtomicU64 = AtomicU64::new(0);

/// Drop guard that finishes the transcription pipeline, including immediate
/// model unloading on early exits.
struct FinishGuard(AppHandle, Arc<TranscriptionManager>);
impl Drop for FinishGuard {
    fn drop(&mut self) {
        self.1.maybe_unload_immediately("transcription session");
        if let Some(c) = self.0.try_state::<TranscriptionCoordinator>() {
            c.notify_processing_finished();
        }
    }
}

// Shortcut Action Trait
pub trait ShortcutAction: Send + Sync {
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str);
    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str);
}

// Transcribe Action
struct TranscribeAction {
    post_process: bool,
}

/// Field name for structured output JSON schema
const TRANSCRIPTION_FIELD: &str = "transcription";

/// Strip invisible Unicode characters that some LLMs may insert
fn strip_invisible_chars(s: &str) -> String {
    s.replace(['\u{200B}', '\u{200C}', '\u{200D}', '\u{FEFF}'], "")
}

/// Strip a leading `<think>...</think>` block. Some endpoints can't disable
/// reasoning, and some local servers put the reasoning text into `content`
/// instead of a separate field — without this the user would get the model's
/// chain of thought pasted along with the cleaned transcription.
fn strip_think_block(s: &str) -> &str {
    if let Some(rest) = s.trim_start().strip_prefix("<think>") {
        if let Some(end) = rest.find("</think>") {
            return rest[end + "</think>".len()..].trim_start();
        }
    }
    s
}

/// Build a system prompt from the user's prompt template.
/// Removes `${output}` placeholder since the transcription is sent as the user message.
fn build_system_prompt(prompt_template: &str) -> String {
    prompt_template.replace("${output}", "").trim().to_string()
}

/// Returns `true` when a transcription has no meaningful content to
/// post-process (empty or whitespace-only). Used to skip the post-processing
/// LLM call when nothing was actually transcribed, which would otherwise make
/// the model reply with an error message such as "you need to provide the
/// transcription".
fn is_blank_transcription(transcription: &str) -> bool {
    transcription.trim().is_empty()
}

fn non_blank_post_processed_text(text: String) -> Option<String> {
    if is_blank_transcription(&text) {
        warn!(
            "Post-processing returned an empty response. Falling back to original transcription."
        );
        None
    } else {
        Some(text)
    }
}

async fn complete_unless_cancelled<F, C>(operation: F, is_cancelled: C) -> Option<F::Output>
where
    F: Future,
    C: Fn() -> bool,
{
    tokio::pin!(operation);

    loop {
        if is_cancelled() {
            return None;
        }

        if let Ok(result) =
            tokio::time::timeout(CANCELLATION_POLL_INTERVAL, operation.as_mut()).await
        {
            return Some(result);
        }
    }
}

/// The live-text panel does not exist in this fork: every style shows the
/// compact indicator, also while a streaming model is transcribing.
fn should_use_streaming_overlay(_style: OverlayStyle, _is_streaming: bool) -> bool {
    false
}

/// What became of a transcription's post-processing.
#[derive(Debug, PartialEq, Eq)]
enum PostProcessOutcome {
    /// There was no speech to process.
    Skipped,
    Done(String),
    /// The user asked for it, but it couldn't run or produced nothing, so the
    /// transcript goes out as it is.
    Failed,
}

/// `key` is the provider's key, read only once a request is to be made.
async fn post_process_transcription(
    settings: &AppSettings,
    transcription: &str,
    key: impl std::future::Future<Output = Result<String, String>>,
) -> PostProcessOutcome {
    if is_blank_transcription(transcription) {
        debug!("Post-processing skipped because the transcription is empty");
        return PostProcessOutcome::Skipped;
    }

    let provider = match settings.active_post_process_provider().cloned() {
        Some(provider) => provider,
        None => {
            debug!("Post-processing enabled but no provider is selected");
            return PostProcessOutcome::Failed;
        }
    };

    let model = settings
        .post_process_models
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();

    if model.trim().is_empty() {
        debug!(
            "Post-processing skipped because provider '{}' has no model configured",
            provider.id
        );
        return PostProcessOutcome::Failed;
    }

    let selected_prompt_id = match &settings.post_process_selected_prompt_id {
        Some(id) => id.clone(),
        None => {
            debug!("Post-processing skipped because no prompt is selected");
            return PostProcessOutcome::Failed;
        }
    };

    let prompt = match settings
        .post_process_prompts
        .iter()
        .find(|prompt| prompt.id == selected_prompt_id)
    {
        Some(prompt) => prompt.prompt.clone(),
        None => {
            debug!(
                "Post-processing skipped because prompt '{}' was not found",
                selected_prompt_id
            );
            return PostProcessOutcome::Failed;
        }
    };

    if prompt.trim().is_empty() {
        debug!("Post-processing skipped because the selected prompt is empty");
        return PostProcessOutcome::Failed;
    }

    debug!(
        "Starting LLM post-processing with provider '{}' (model: {})",
        provider.id, model
    );

    let api_key = match key.await {
        Ok(key) => key,
        Err(e) => {
            error!("Post-processing failed: no key for '{}': {e}", provider.id);
            return PostProcessOutcome::Failed;
        }
    };

    // Ask these providers to skip reasoning/thinking — post-processing rarely
    // benefits from it and it adds seconds of latency. llm_client picks the
    // field the endpoint understands and retries without it if rejected.
    let disable_reasoning = matches!(provider.id.as_str(), "custom" | "openrouter");

    if provider.supports_structured_output {
        debug!("Using structured outputs for provider '{}'", provider.id);

        let system_prompt = build_system_prompt(&prompt);
        let user_content = transcription.to_string();

        // Define JSON schema for transcription output
        let json_schema = serde_json::json!({
            "type": "object",
            "properties": {
                (TRANSCRIPTION_FIELD): {
                    "type": "string",
                    "description": "The cleaned and processed transcription text"
                }
            },
            "required": [TRANSCRIPTION_FIELD],
            "additionalProperties": false
        });

        match crate::llm_client::send_chat_completion_with_schema(
            &provider,
            api_key.clone(),
            &model,
            user_content,
            Some(system_prompt),
            Some(json_schema),
            disable_reasoning,
        )
        .await
        {
            Ok(Some(content)) => {
                // Parse the JSON response to extract the transcription field
                let content = strip_think_block(&content);
                match serde_json::from_str::<serde_json::Value>(content) {
                    Ok(json) => {
                        if let Some(transcription_value) =
                            json.get(TRANSCRIPTION_FIELD).and_then(|t| t.as_str())
                        {
                            let result = strip_invisible_chars(transcription_value);
                            debug!(
                                "Structured output post-processing succeeded for provider '{}'. Output length: {} chars",
                                provider.id,
                                result.len()
                            );
                            return PostProcessOutcome::Done(result);
                        } else {
                            error!("Structured output response missing 'transcription' field");
                            return PostProcessOutcome::Done(strip_invisible_chars(content));
                        }
                    }
                    Err(e) => {
                        error!(
                            "Failed to parse structured output JSON: {}. Returning raw content.",
                            e
                        );
                        return PostProcessOutcome::Done(strip_invisible_chars(content));
                    }
                }
            }
            Ok(None) => {
                error!("LLM API response has no content");
                return PostProcessOutcome::Failed;
            }
            Err(e) => {
                warn!(
                    "Structured output failed for provider '{}': {}. Falling back to legacy mode.",
                    provider.id, e
                );
                // Fall through to legacy mode below
            }
        }
    }

    // Legacy mode: Replace ${output} variable in the prompt with the actual text
    let processed_prompt = prompt.replace("${output}", transcription);
    debug!("Processed prompt length: {} chars", processed_prompt.len());

    match crate::llm_client::send_chat_completion(
        &provider,
        api_key,
        &model,
        processed_prompt,
        disable_reasoning,
    )
    .await
    {
        Ok(Some(content)) => {
            let content = strip_invisible_chars(strip_think_block(&content));
            debug!(
                "LLM post-processing succeeded for provider '{}'. Output length: {} chars",
                provider.id,
                content.len()
            );
            PostProcessOutcome::Done(content)
        }
        Ok(None) => {
            error!("LLM API response has no content");
            PostProcessOutcome::Failed
        }
        Err(e) => {
            error!(
                "LLM post-processing failed for provider '{}': {}. Falling back to original transcription.",
                provider.id,
                e
            );
            PostProcessOutcome::Failed
        }
    }
}

pub(crate) struct ProcessedTranscription {
    pub final_text: String,
    pub post_processed_text: Option<String>,
    pub post_process_prompt: Option<String>,
    /// `final_text` is the bare transcript because post-processing failed.
    pub post_process_failed: bool,
    /// `final_text` is the bare transcript because the local cleanup model
    /// could not run at all; this is why.
    pub cleanup_error: Option<String>,
    /// What the local cleanup did, for the dictation's timing; `None` when
    /// a provider processed it or nothing did.
    pub cleanup: Option<CleanupSummary>,
}

/// The local cleanup of one dictation in figures: nothing of its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CleanupSummary {
    /// `CleanupOutcome::summary`.
    pub outcome: String,
    pub pieces: PieceStats,
    /// How long the context read took when the recording started.
    pub context_read: Option<Duration>,
}

/// The main shortcut's cleanup: the local model, with the raw transcript as
/// the result whenever it is late, drifts or cannot run. Only the last of
/// those is worth telling the user about; the first two are the guards
/// working. Logs how long each stage of the dictation took, so a latency
/// regression can be read from the log.
pub(crate) async fn clean_locally(
    cleanup: &CleanupManager,
    settings: &AppSettings,
    transcription: &str,
    language: Option<&str>,
    transcription_took: Duration,
    context: &CapturedContext,
    ahead: Option<&WorkAhead>,
) -> ProcessedTranscription {
    let report = cleanup
        .clean_dictation(settings, transcription, language, context, ahead)
        .await;
    debug!(
        "Dictation stages: transcription {} ms, context read {}, cleanup {} ms ({})",
        transcription_took.as_millis(),
        report
            .context_read
            .map_or("none".to_string(), |read| format!(
                "{} ms",
                read.as_millis()
            )),
        report.elapsed.as_millis(),
        report.outcome.summary()
    );
    let cleanup = CleanupSummary {
        outcome: report.outcome.summary(),
        pieces: report.pieces,
        context_read: report.context_read,
    };
    let (cleaned, cleanup_error) = report.into_text_and_error();
    ProcessedTranscription {
        final_text: cleaned.clone().unwrap_or_else(|| transcription.to_string()),
        post_processed_text: cleaned,
        post_process_prompt: None,
        post_process_failed: false,
        cleanup_error,
        cleanup: Some(cleanup),
    }
}

pub(crate) async fn process_transcription_output(
    app: &AppHandle,
    transcription: &str,
    post_process: bool,
) -> ProcessedTranscription {
    let settings = get_settings(app);
    let mut final_text = transcription.to_string();
    let mut post_processed_text: Option<String> = None;
    let mut post_process_prompt: Option<String> = None;
    let mut post_process_failed = false;

    if post_process {
        // A reply that's blank once cleaned is no better than none.
        let outcome = match tokio::time::timeout(
            POST_PROCESS_TIMEOUT,
            post_process_transcription(
                &settings,
                &final_text,
                crate::provider_keys::read(app, &settings, &settings.post_process_provider_id),
            ),
        )
        .await
        {
            Ok(PostProcessOutcome::Done(text)) => non_blank_post_processed_text(text)
                .map_or(PostProcessOutcome::Failed, PostProcessOutcome::Done),
            Ok(outcome) => outcome,
            Err(_) => {
                warn!(
                    "Post-processing timed out after {:?}; pasting the original transcription",
                    POST_PROCESS_TIMEOUT
                );
                PostProcessOutcome::Failed
            }
        };
        match outcome {
            PostProcessOutcome::Skipped => {}
            PostProcessOutcome::Failed => post_process_failed = true,
            PostProcessOutcome::Done(processed_text) => {
                post_processed_text = Some(processed_text.clone());
                final_text = processed_text;

                if let Some(prompt_id) = &settings.post_process_selected_prompt_id {
                    if let Some(prompt) = settings
                        .post_process_prompts
                        .iter()
                        .find(|prompt| &prompt.id == prompt_id)
                    {
                        post_process_prompt = Some(prompt.prompt.clone());
                    }
                }
            }
        }
    }

    ProcessedTranscription {
        final_text,
        post_processed_text,
        post_process_prompt,
        post_process_failed,
        cleanup_error: None,
        cleanup: None,
    }
}

/// The text to paste for a dictation. `text` is the cleaned text, or the
/// transcript when nothing cleaned it; `spoken` is the transcript. It goes
/// through the output rules, then the user's hook, and last is joined to
/// what is before the cursor in `context`.
pub(crate) async fn output_text(
    app: &AppHandle,
    text: &str,
    spoken: &str,
    rules: &Rules<'_>,
    context: Option<&DictationContext>,
) -> String {
    let rewritten = output_rules::rewrite(text, spoken, rules);
    let hooked = crate::transcription_hook::apply(app, rewritten).await;
    rules.join(&hooked, context)
}

/// One call into the paste machinery.
#[derive(Debug, PartialEq, Eq)]
enum PasteStep {
    /// Paste the text and, once it has landed, press the key.
    Paste {
        text: String,
        then_press: Option<OutputKey>,
    },
    Press(OutputKey),
}

/// Groups a dictation's actions into paste steps. A key right after a paste
/// travels with it: only the paste knows when its text has landed (it waits
/// for the app to read the clipboard, or the delay of the legacy path), which
/// is how the auto-submit setting sends its key too.
fn paste_steps(actions: Vec<OutputAction>) -> Vec<PasteStep> {
    let mut steps = Vec::new();
    let mut actions = actions.into_iter().peekable();
    while let Some(action) = actions.next() {
        steps.push(match action {
            OutputAction::Paste(text) => {
                let then_press = match actions.peek() {
                    Some(OutputAction::PressKey(key)) => Some(*key),
                    _ => None,
                };
                if then_press.is_some() {
                    actions.next();
                }
                PasteStep::Paste { text, then_press }
            }
            OutputAction::PressKey(key) => PasteStep::Press(key),
        });
    }
    steps
}

/// Runs a dictation's actions in the focused app, in order. Call from a
/// worker thread, like [`utils::paste`]. Stops at the first step that fails,
/// is blocked or found no text field: a key pressed after a paste that did
/// not land would act on whatever was there before.
///
/// `on_sent` runs once, when the first paste is on its way into the app. That
/// is when the speaker sees the text; this returns later, after the clipboard
/// is back.
pub(crate) fn run_output_actions(
    actions: Vec<OutputAction>,
    app: &AppHandle,
    on_sent: impl FnOnce(),
) -> Result<utils::PasteOutcome, String> {
    let mut on_sent = Some(on_sent);
    let mut sent = || {
        if let Some(on_sent) = on_sent.take() {
            on_sent()
        }
    };
    for step in paste_steps(actions) {
        match step {
            PasteStep::Paste { text, then_press } => {
                let outcome = utils::paste(text, then_press, app.clone(), &mut sent)?;
                if outcome != utils::PasteOutcome::Pasted {
                    return Ok(outcome);
                }
            }
            PasteStep::Press(key) => utils::press_key(key, app)?,
        }
    }
    Ok(utils::PasteOutcome::Pasted)
}

impl ShortcutAction for TranscribeAction {
    fn start(&self, app: &AppHandle, binding_id: &str, _shortcut_str: &str) {
        let start_time = Instant::now();
        debug!("TranscribeAction::start called for binding: {}", binding_id);

        // Load model in the background
        let tm = app.state::<Arc<TranscriptionManager>>();
        let rm = app.state::<Arc<AudioRecordingManager>>();

        // Load ASR model and VAD model in parallel
        let kickoff_started = Instant::now();
        // An empty selection has nothing to load; the check below says so.
        let selected_model = get_settings(app).selected_model;
        let speech_loaded = tm.is_model_loaded();
        let load_started = !selected_model.is_empty() && tm.initiate_model_load(true);
        let rm_clone = Arc::clone(&rm);
        std::thread::spawn(move || {
            if let Err(e) = rm_clone.preload_vad() {
                debug!("VAD pre-load failed: {}", e);
            }
        });
        let kickoff_elapsed = kickoff_started.elapsed();

        // Don't open the mic if nothing can transcribe the recording. A load
        // started above reports its own failure; one already running doesn't.
        if !tm.is_model_loaded() {
            if selected_model.is_empty() {
                warn!("Not starting recording: no model is selected");
                tm.raise_no_model_selected();
                return;
            }
            if let Err(e) = app
                .state::<Arc<ModelManager>>()
                .get_model_path(&selected_model)
            {
                warn!("Not starting recording: no model can transcribe it ({})", e);
                if !load_started {
                    tm.raise_model_load_failed(&selected_model, &e);
                }
                return;
            }
        }

        let binding_id = binding_id.to_string();
        RECORDING_SESSION.fetch_add(1, Ordering::SeqCst);
        let start_cue = Cue::next();
        // Acknowledge the key before tray updates and stream planning. Only
        // the first real mic buffer will light the waveform and sound the cue.
        let overlay_started = Instant::now();
        show_recording_overlay(app);
        let overlay_elapsed = overlay_started.elapsed();
        let tray_started = Instant::now();
        set_tray_state(app, TrayIconState::Recording);
        let tray_elapsed = tray_started.elapsed();

        // Get the microphone mode to determine audio feedback timing
        let plan_started = Instant::now();
        let settings = get_settings(app);
        let is_always_on = settings.always_on_microphone;

        let selected_model_info = app
            .state::<Arc<ModelManager>>()
            .get_model_info(&settings.selected_model);

        // Use the app-facing model capability as the single pre-recording source
        // for live streaming decisions. Unknown support is represented as false
        // until the model registry is updated by discovery or runtime load.
        let model_supports_streaming = selected_model_info
            .as_ref()
            .map(|m| m.supports_streaming)
            .unwrap_or(false);
        let vad_policy = if !settings.vad_enabled {
            VadPolicy::Disabled
        } else if model_supports_streaming {
            VadPolicy::Streaming
        } else {
            VadPolicy::Offline
        };
        // Before the model loads, whether it keeps its accuracy on long audio
        // is unknown, so assume not: the worker decides again with the loaded
        // model, and a wrong guess costs only an idle worker.
        let expected_model = ModelTraits {
            streaming: model_supports_streaming,
            long_form: false,
            work_ahead: false,
        };
        if live_decode(expected_model, settings.long_form_chunking) != LiveDecode::None {
            tm.start_stream_with(partial_sink(app));
        }
        let plan_elapsed = plan_started.elapsed();

        // Everything above runs before capture can begin, so each span here is
        // added keypress->capture latency.
        debug!(
            "start-path pre-recording steps: model_kickoff={:?} tray={:?} settings+stream_plan={:?} overlay={:?}",
            kickoff_elapsed,
            tray_elapsed,
            plan_elapsed,
            overlay_elapsed
        );
        debug!("Microphone mode - always_on: {}", is_always_on);

        let mut recording_error: Option<anyhow::Error> = None;
        let recording_start_time = Instant::now();
        match rm.try_start_recording(&binding_id, vad_policy) {
            Ok(readiness) => {
                debug!(
                    "Recording request accepted in {:?}; waiting for first microphone samples",
                    recording_start_time.elapsed()
                );
                let generation = readiness.generation();
                let app_clone = app.clone();
                let rm_clone = Arc::clone(&rm);
                std::thread::spawn(move || {
                    if !readiness.wait() {
                        debug!("Microphone readiness wait ended without receiving samples");
                        return;
                    }

                    // Development-only preview hook for evaluating the brief
                    // arming animation on hardware that normally starts too fast
                    // to make it visible.
                    #[cfg(debug_assertions)]
                    if let Ok(delay_ms) = std::env::var("HANDY_DEBUG_MIC_READY_DELAY_MS")
                        .unwrap_or_default()
                        .parse::<u64>()
                    {
                        let delay_ms = delay_ms.min(10_000);
                        if delay_ms > 0 {
                            debug!("Delaying microphone-ready cue by {delay_ms}ms for UI preview");
                            std::thread::sleep(Duration::from_millis(delay_ms));
                        }
                    }

                    if !rm_clone.is_recording_readiness_current(generation) {
                        debug!("Microphone became ready for an inactive recording");
                        return;
                    }

                    debug!("Microphone is receiving samples; recording is ready");
                    utils::emit_recording_ready(&app_clone, generation);

                    start_cue.ready(&app_clone, generation);
                });
            }
            Err(e) => {
                debug!("Failed to start recording: {}", e);
                recording_error = Some(e);
            }
        }

        if recording_error.is_none() {
            // Dynamically register the cancel shortcut in a separate task to avoid deadlock
            shortcut::register_cancel_shortcut(app);
            // Read where the text is going and load the cleanup model while
            // the user speaks. The post-processing shortcut uses the
            // provider instead of the model, but its text is joined to the
            // field all the same.
            let mut cleanup_loaded = None;
            if let Some(cleanup) = app.try_state::<Arc<CleanupManager>>() {
                if !self.post_process {
                    cleanup_loaded = cleanup.model_state(&settings).map(|(_, loaded)| loaded);
                }
                cleanup.on_recording_start(!self.post_process);
            }
            // What this dictation's wait will be read against (`timings`).
            if let Some(timings) = app.try_state::<Timings>() {
                timings.key_down(KeyDown {
                    at: start_time,
                    speech_loaded,
                    cleanup_loaded,
                });
            }
        } else {
            // Starting failed (for example due to blocked microphone permissions).
            // Revert UI state so we don't stay stuck in the recording overlay.
            tm.cancel_stream();
            set_tray_state(app, TrayIconState::Idle);
            if let Some(err) = recording_error {
                notices::raise(
                    app,
                    Notice::new(recording_notice_code(&err), NoticeSource::Dictation)
                        .with_detail(format!("{err:#}")),
                );
            }
        }

        debug!(
            "TranscribeAction::start completed in {:?}",
            start_time.elapsed()
        );
    }

    fn stop(&self, app: &AppHandle, binding_id: &str, _shortcut_str: &str) {
        let stop_cue = Cue::next();
        // Prevent a slow microphone from emitting a ready event or start chime
        // after the user has already requested stop.
        app.state::<Arc<AudioRecordingManager>>()
            .invalidate_recording_readiness();

        // Unregister the cancel shortcut when transcription stops
        shortcut::unregister_cancel_shortcut(app);

        let stop_time = Instant::now();
        debug!("TranscribeAction::stop called for binding: {}", binding_id);
        let key_down = app
            .try_state::<Timings>()
            .and_then(|timings| timings.take_key_down());

        let ah = app.clone();
        let rm = Arc::clone(&app.state::<Arc<AudioRecordingManager>>());
        let tm = Arc::clone(&app.state::<Arc<TranscriptionManager>>());
        let hm = Arc::clone(&app.state::<Arc<HistoryManager>>());

        set_tray_state(app, TrayIconState::Transcribing);
        // Stop should give immediate visual feedback. Live streaming can keep
        // the larger panel, but it still switches from listening to a working
        // spinner while the stream finalizes. Non-streaming paths use the
        // compact transcribing pill (None no-ops in show_*).
        let style = get_settings(app).overlay_style;
        // Capture this before finalizing the stream so every later working state
        // targets the same overlay that was shown for this transcription.
        let use_streaming_overlay = should_use_streaming_overlay(style, tm.is_streaming());
        if use_streaming_overlay {
            tm.emit_stream_working(StreamWorkKind::Transcribing);
        } else {
            show_transcribing_overlay(app);
        }

        let binding_id = binding_id.to_string(); // Clone binding_id for the async task
        let post_process = self.post_process;
        let cancel_generation = rm.cancel_generation();

        tauri::async_runtime::spawn(async move {
            let _guard = FinishGuard(ah.clone(), Arc::clone(&tm));
            debug!(
                "Starting async transcription task for binding: {}",
                binding_id
            );

            // What the cleanup did while the user spoke; whatever is not
            // used is stopped when this ends, however it ends.
            let ahead = ah
                .try_state::<Arc<CleanupManager>>()
                .and_then(|cleanup| cleanup.take_work_ahead());
            let stop_recording_time = Instant::now();
            let samples = rm.stop_recording(&binding_id, cancel_generation);
            // Never record the stop cue into the optional trailing buffer.
            // A cancellation or a newer cue supersedes this one.
            stop_cue.finish(&ah, samples.as_ref().map(|_| SoundType::Stop));
            if let Some(samples) = samples {
                // Read now: by the time transcribing ends, another take may
                // have replaced it.
                let input_silent = rm.last_input_silent();
                let stop_took = stop_recording_time.elapsed();
                debug!(
                    "Recording stopped and samples retrieved in {:?}, sample count: {}",
                    stop_took,
                    samples.len()
                );

                if rm.was_cancelled_since(cancel_generation) {
                    debug!("Transcription operation cancelled after recording stop");
                    tm.cancel_stream();
                    utils::hide_recording_overlay(&ah);
                    set_tray_state(&ah, TrayIconState::Idle);
                    return;
                }

                if samples.is_empty() {
                    debug!("Recording produced no audio samples; skipping persistence");
                    // Tear down any streaming worker so its channel doesn't leak
                    // and block the next start_stream.
                    tm.cancel_stream();
                    finish_without_text(&ah, input_silent, 0, stop_time);
                } else {
                    // Save WAV concurrently with transcription
                    let sample_count = samples.len();
                    let hm_for_wav = Arc::clone(&hm);
                    let samples_for_wav = samples.clone();
                    let wav_handle = tauri::async_runtime::spawn_blocking(move || {
                        hm_for_wav.stage_recording(&samples_for_wav)
                    });

                    // Transcribe concurrently with WAV save: the live decode's
                    // result when it has one (all audio was already fed to it),
                    // otherwise a batch run of the samples. A cancel is surfaced
                    // as an error, so it never starts a batch run.
                    let transcription_time = Instant::now();
                    let transcription_result = tm.transcribe_recording(samples);

                    let wav = match wav_handle.await {
                        Ok(Ok(recording)) => Some(recording),
                        Ok(Err(e)) => {
                            error!("Failed to save WAV file: {}", e);
                            None
                        }
                        Err(e) => {
                            error!("WAV save task panicked: {}", e);
                            None
                        }
                    };

                    if rm.was_cancelled_since(cancel_generation) {
                        debug!("Transcription operation cancelled before output handling");
                        utils::hide_recording_overlay(&ah);
                        set_tray_state(&ah, TrayIconState::Idle);
                        return;
                    }

                    match transcription_result {
                        Ok(Transcription {
                            text: transcription,
                            language,
                            decode,
                        }) => {
                            let transcription_took = transcription_time.elapsed();
                            debug!("Transcription completed in {:?}", transcription_took);

                            // The main shortcut cleans with the local model
                            // when it is enabled and downloaded; the second
                            // shortcut keeps the provider of the settings.
                            let settings = get_settings(&ah);
                            let cleanup_manager = ah
                                .try_state::<Arc<CleanupManager>>()
                                .map(|cleanup| Arc::clone(&cleanup));
                            // Where the text goes, read when the recording
                            // started: for the cleanup and for the join.
                            let captured = cleanup_manager
                                .as_ref()
                                .map(|cleanup| cleanup.take_context(&settings))
                                .unwrap_or_default();
                            let language_code = language
                                .as_ref()
                                .and_then(|decision| decision.language.clone());
                            // The rules with one right answer run in code,
                            // around the cleanup. Voice commands come first:
                            // they are steps to run, not words to clean, and
                            // a model shown one tends to obey or drop it.
                            let rules = Rules::new(
                                &settings,
                                captured.context.as_ref(),
                                language_code.as_deref(),
                            );
                            let output_rules::Dictated {
                                text: spoken,
                                press_enter,
                                paste_clipboard,
                            } = output_rules::dictated(
                                &transcription,
                                settings.voice_press_enter,
                                &rules,
                            );
                            let cleanup = cleanup_manager.filter(|_| !post_process);
                            // Only say "processing" when a model will be asked.
                            let will_clean = cleanup
                                .as_ref()
                                .is_some_and(|cleanup| cleanup.will_clean(&settings, &spoken));
                            if post_process || will_clean {
                                if use_streaming_overlay {
                                    tm.emit_stream_working(StreamWorkKind::Polishing);
                                } else {
                                    show_processing_overlay(&ah);
                                }
                            }
                            let processing_started = Instant::now();
                            let processing = async {
                                match &cleanup {
                                    Some(cleanup) => {
                                        clean_locally(
                                            cleanup,
                                            &settings,
                                            &spoken,
                                            language_code.as_deref(),
                                            transcription_took,
                                            &captured,
                                            ahead.as_deref(),
                                        )
                                        .await
                                    }
                                    None => {
                                        process_transcription_output(&ah, &spoken, post_process)
                                            .await
                                    }
                                }
                            };
                            let Some(processed) = complete_unless_cancelled(processing, || {
                                rm.was_cancelled_since(cancel_generation)
                            })
                            .await
                            else {
                                debug!("Transcription operation cancelled during output handling");
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                return;
                            };

                            if rm.was_cancelled_since(cancel_generation) {
                                debug!("Transcription operation cancelled before paste");
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                return;
                            }

                            // This dictation's wait so far, in figures; the
                            // paste completes it.
                            let cleanup_summary = processed.cleanup.clone();
                            let pieces = cleanup_summary
                                .as_ref()
                                .map(|cleanup| cleanup.pieces)
                                .unwrap_or_default();
                            let mut timing = Timing {
                                audio_ms: (sample_count / 16) as u64,
                                held_ms: key_down
                                    .map(|key| timings::ms(stop_time.duration_since(key.at))),
                                stop_ms: timings::ms(stop_took),
                                transcription_ms: timings::ms(transcription_took),
                                context_ms: captured.read_in.map(timings::ms),
                                cleanup_ms: timings::ms(processing_started.elapsed()),
                                chunks: decode.map(|decode| decode.chunks as u64),
                                chunks_ahead: decode.map(|decode| decode.while_recording as u64),
                                tail_reads: decode.map(|decode| decode.tail_reads as u64),
                                tail_read_used: decode.map(|decode| decode.tail_read_used),
                                quiet_ms: decode.and_then(|decode| decode.quiet_ms),
                                pieces: pieces.pieces as u64,
                                pieces_ahead: pieces.ahead as u64,
                                pieces_by_rules: pieces.by_rules as u64,
                                load_wait_ms: timings::ms(pieces.load_wait),
                                speech_model: settings.selected_model.clone(),
                                cleanup_model: cleanup.as_ref().and_then(|cleanup| {
                                    cleanup
                                        .model_state(&settings)
                                        .map(|(name, _)| name.to_string())
                                }),
                                speech_loaded: key_down.map(|key| key.speech_loaded),
                                cleanup_loaded: key_down.and_then(|key| key.cleanup_loaded),
                                cleanup_outcome: match &cleanup_summary {
                                    Some(cleanup) => cleanup.outcome.clone(),
                                    None if post_process => "provider".to_string(),
                                    None => "none".to_string(),
                                },
                                ..Timing::default()
                            };

                            // Count it towards the home screen's totals. The
                            // audio is 16 kHz, so 16 samples are a millisecond.
                            let counted_words = processed
                                .post_processed_text
                                .as_deref()
                                .unwrap_or(&spoken)
                                .split_whitespace()
                                .count();
                            let post_processed_text = processed.post_processed_text.clone();
                            let post_process_prompt = processed.post_process_prompt.clone();
                            let hm_for_history = Arc::clone(&hm);
                            // The text as pasted, once the rules below have
                            // written it. Dropped unsent if they never do.
                            let (pasted_tx, pasted_rx) = std::sync::mpsc::channel::<String>();
                            // On its own thread: the database writes wait for
                            // the disk, and the paste must not wait for them.
                            let history = move || {
                                if let Err(err) = hm_for_history
                                    .record_dictation(counted_words, (sample_count / 16) as u64)
                                {
                                    error!("Failed to record dictation stats: {}", err);
                                }
                                // Save to history if WAV was saved
                                if let Some(recording) = wav {
                                    let saved = hm_for_history.save_entry(
                                        recording,
                                        transcription,
                                        post_process,
                                        post_processed_text,
                                        post_process_prompt,
                                        language,
                                    );
                                    // Saved before the rules are done: the
                                    // user's hook may take half a minute.
                                    let kept = saved.and_then(|entry| {
                                        let count = hm_for_history.transcription_of(entry.id);
                                        match pasted_rx.recv() {
                                            Ok(text) => hm_for_history
                                                .set_pasted_text(entry.id, count, &text),
                                            Err(_) => Ok(()),
                                        }
                                    });
                                    if let Err(err) = kept {
                                        error!("Failed to save history entry: {}", err);
                                    }
                                }
                            };
                            if let Err(e) = std::thread::Builder::new()
                                .name("history".into())
                                .spawn(history)
                            {
                                error!("Failed to start the history thread: {:?}", e);
                            }

                            // The rest of the rules, and the user's hook.
                            let rules_started = Instant::now();
                            let Some(text) = complete_unless_cancelled(
                                output_text(
                                    &ah,
                                    &processed.final_text,
                                    &spoken,
                                    &rules,
                                    captured.context.as_ref(),
                                ),
                                || rm.was_cancelled_since(cancel_generation),
                            )
                            .await
                            else {
                                debug!("Transcription operation cancelled during hook");
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                return;
                            };
                            timing.rules_ms = timings::ms(rules_started.elapsed());
                            // For the history, without the clipboard's text
                            // that may follow it: that is not the speaker's.
                            // No one listens when no recording was saved.
                            let _ = pasted_tx.send(text.clone());
                            // What will happen, never the text itself.
                            debug!(
                                "Dictation output: {} chars to paste{}",
                                text.chars().count(),
                                if press_enter { ", then Enter" } else { "" }
                            );
                            let text = if paste_clipboard {
                                utils::with_clipboard_text(&ah, text)
                            } else {
                                text
                            };
                            let actions = output_rules::compose(text, press_enter);

                            if actions.is_empty() {
                                finish_without_text(&ah, input_silent, sample_count, stop_time);
                            } else {
                                let ah_clone = ah.clone();
                                let paste_time = Instant::now();
                                let post_process_failed = processed.post_process_failed;
                                let cleanup_error = processed.cleanup_error;
                                let rm_for_paste = Arc::clone(&rm);
                                // Taken before the paste thread exists, and so
                                // before the next session can start.
                                let session = RECORDING_SESSION.load(Ordering::SeqCst);
                                // Off the main thread: paste sleeps between steps, and a
                                // paste into Handy's own windows needs the main thread free.
                                std::thread::Builder::new()
                                    .name("paste".into())
                                    .spawn(move || {
                                        // A new session may have taken over the
                                        // UI while this paste ran.
                                        let owns_ui =
                                            || RECORDING_SESSION.load(Ordering::SeqCst) == session;
                                        if rm_for_paste.was_cancelled_since(cancel_generation) {
                                            debug!(
                                                "Transcription operation cancelled before paste"
                                            );
                                            if owns_ui() {
                                                utils::hide_recording_overlay(&ah_clone);
                                                set_tray_state(&ah_clone, TrayIconState::Idle);
                                            }
                                            return;
                                        }

                                        // With nothing to tell the speaker, the
                                        // indicator goes as soon as the text is in
                                        // the app, not once the clipboard is back.
                                        let nothing_to_say =
                                            !post_process_failed && cleanup_error.is_none();
                                        let hidden_early = std::cell::Cell::new(false);
                                        let on_sent = || {
                                            let (waited, pasting) =
                                                (stop_time.elapsed(), paste_time.elapsed());
                                            debug!(
                                                "Paste keys sent {:?} after the release, {:?} into the paste",
                                                waited, pasting
                                            );
                                            if let Some(timings) = ah_clone.try_state::<Timings>() {
                                                timings.record(Timing {
                                                    wait_ms: timings::ms(waited),
                                                    paste_ms: timings::ms(pasting),
                                                    ..timing.clone()
                                                });
                                            }
                                            if nothing_to_say && owns_ui() {
                                                utils::hide_recording_overlay(&ah_clone);
                                                hidden_early.set(true);
                                            }
                                        };
                                        let (outcome, notice) =
                                            match run_output_actions(actions, &ah_clone, on_sent) {
                                                Ok(utils::PasteOutcome::Pasted) => {
                                                    debug!(
                                                        "Text pasted successfully in {:?}",
                                                        paste_time.elapsed()
                                                    );
                                                    // Leave a newer session's notice alone.
                                                    if owns_ui() {
                                                        notices::clear(
                                                            &ah_clone,
                                                            NoticeSource::Dictation,
                                                        );
                                                    }
                                                    let notice = if post_process_failed {
                                                        Some(Notice::new(
                                                            NoticeCode::PostProcessFailed,
                                                            NoticeSource::Dictation,
                                                        ))
                                                    } else {
                                                        cleanup_error.map(|error| {
                                                            Notice::new(
                                                                NoticeCode::CleanupFailed,
                                                                NoticeSource::Dictation,
                                                            )
                                                            .with_detail(error)
                                                        })
                                                    };
                                                    (TranscriptionOutcome::Typed, notice)
                                                }
                                                // The text is on the clipboard.
                                                Ok(utils::PasteOutcome::Copied) => (
                                                    TranscriptionOutcome::Typed,
                                                    Some(Notice::new(
                                                        NoticeCode::NoTextField,
                                                        NoticeSource::Dictation,
                                                    )),
                                                ),
                                                Err(e) => {
                                                    error!("Failed to paste transcription: {}", e);
                                                    (
                                                        TranscriptionOutcome::Failed,
                                                        Some(Notice::new(
                                                            NoticeCode::PasteFailed,
                                                            NoticeSource::Dictation,
                                                        )),
                                                    )
                                                }
                                            };
                                        match (owns_ui(), notice) {
                                            (true, Some(notice)) => {
                                                notices::raise(&ah_clone, notice)
                                            }
                                            (true, None) => {
                                                if !hidden_early.get() {
                                                    utils::hide_recording_overlay(&ah_clone)
                                                }
                                            }
                                            (false, Some(notice)) => {
                                                notices::raise_without_overlay(&ah_clone, notice)
                                            }
                                            (false, None) => {}
                                        }
                                        if owns_ui() {
                                            set_tray_state(&ah_clone, TrayIconState::Idle);
                                        }
                                        emit_transcription_complete(
                                            &ah_clone,
                                            outcome,
                                            sample_count,
                                            stop_time,
                                        );
                                    })
                                    .map(|_| ())
                                    .unwrap_or_else(|e| {
                                        error!("Failed to start the paste thread: {:?}", e);
                                        utils::hide_recording_overlay(&ah);
                                        set_tray_state(&ah, TrayIconState::Idle);
                                        emit_transcription_complete(
                                            &ah,
                                            TranscriptionOutcome::Failed,
                                            sample_count,
                                            stop_time,
                                        );
                                    });
                            }
                        }
                        Err(err) => {
                            if rm.was_cancelled_since(cancel_generation) {
                                debug!(
                                    "Transcription operation cancelled after transcription error"
                                );
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                return;
                            }

                            error!("Transcription failed: {}", err);
                            // The recording is kept with no text, so the
                            // notice's button, or the Dictations page, can
                            // transcribe it again.
                            let kept = wav.and_then(|recording| {
                                hm.save_entry(
                                    recording,
                                    String::new(),
                                    post_process,
                                    None,
                                    None,
                                    None,
                                )
                                .map_err(|save_err| {
                                    error!("Failed to save failed history entry: {}", save_err)
                                })
                                .ok()
                            });
                            let notice = Notice::new(
                                NoticeCode::TranscriptionFailed,
                                NoticeSource::Dictation,
                            )
                            .with_detail(err.to_string());
                            notices::raise(
                                &ah,
                                match kept {
                                    Some(entry) => {
                                        notice.with_action(NoticeAction::RetryDictation {
                                            entry_id: entry.id,
                                        })
                                    }
                                    None => notice,
                                },
                            );
                            set_tray_state(&ah, TrayIconState::Idle);
                            emit_transcription_complete(
                                &ah,
                                TranscriptionOutcome::Failed,
                                sample_count,
                                stop_time,
                            );
                        }
                    }
                }
            } else {
                debug!("No samples retrieved from recording stop");
                // Tear down any streaming worker so its channel doesn't leak.
                tm.cancel_stream();
                utils::hide_recording_overlay(&ah);
                set_tray_state(&ah, TrayIconState::Idle);
                if !rm.was_cancelled_since(cancel_generation) {
                    emit_transcription_complete(&ah, TranscriptionOutcome::Empty, 0, stop_time);
                }
            }
        });

        debug!(
            "TranscribeAction::stop completed in {:?}",
            stop_time.elapsed()
        );
    }
}

/// Where a recording's transcript goes while it is still being made: to the
/// cleanup, which cleans what it can of it ahead of the release. The cleanup
/// of the recording in progress is looked up each time, so a recording
/// without one (the post-processing shortcut, the cleanup off) costs
/// nothing.
pub(crate) fn partial_sink(app: &AppHandle) -> Option<crate::managers::transcription::PartialSink> {
    let cleanup = Arc::clone(&*app.try_state::<Arc<CleanupManager>>()?);
    Some(Box::new(move |partial| {
        if let Some(ahead) = cleanup.work_ahead() {
            ahead.offer(partial);
        }
    }))
}

/// Pastes the most recent dictation again, where the cursor is now: the text
/// that was pasted then, joined to this field the way a dictation would be.
/// One with no pasted text (it was transcribed again, or is from before it
/// was kept) goes through the output rules now. A "press enter" it ended with
/// is taken off and not pressed again: sending a message twice is not what
/// pasting again asks for.
fn paste_last_transcript(app: &AppHandle) {
    if app.state::<Arc<AudioRecordingManager>>().is_recording() {
        debug!("Not pasting the last transcript while recording");
        return;
    }
    let app = app.clone();
    // Off the main thread: paste sleeps between steps and needs it free.
    let spawned = std::thread::Builder::new()
        .name("paste-last".into())
        .spawn(move || {
            let entry = match app
                .state::<Arc<HistoryManager>>()
                .get_latest_completed_entry()
            {
                Ok(Some(entry)) => entry,
                Ok(None) => return debug!("No dictation in history to paste again"),
                Err(e) => return error!("Failed to read the last dictation: {e}"),
            };
            let settings = get_settings(&app);
            let context = settings
                .cleanup_use_context
                .then(|| crate::context::capture(&app, false))
                .flatten();
            let rules = Rules::new(&settings, context.as_ref(), entry.language.as_deref());
            let text = match pasted_before(&entry) {
                Some(pasted) => rules.join(pasted, context.as_ref()),
                None => {
                    let spoken = output_rules::dictated(
                        entry.shown_text(),
                        settings.voice_press_enter,
                        &rules,
                    )
                    .text;
                    tauri::async_runtime::block_on(output_text(
                        &app,
                        &spoken,
                        &spoken,
                        &rules,
                        context.as_ref(),
                    ))
                }
            };
            let actions = output_rules::compose(text, false);
            let notice = match run_output_actions(actions, &app, || {}) {
                Ok(utils::PasteOutcome::Pasted) => return debug!("Pasted the last transcript"),
                Ok(utils::PasteOutcome::Copied) => NoticeCode::NoTextField,
                Err(e) => {
                    error!("Failed to paste the last transcript: {e}");
                    NoticeCode::PasteFailed
                }
            };
            notices::raise(&app, Notice::new(notice, NoticeSource::Dictation));
        });
    if let Err(e) = spawned {
        error!("Failed to start the paste thread: {e:?}");
    }
}

/// What `entry` pasted, without the spaces that joined it to the field it
/// went to. Its line breaks stay: the speaker asked for those.
fn pasted_before(entry: &HistoryEntry) -> Option<&str> {
    entry
        .pasted_text
        .as_deref()
        .map(|text| text.trim_matches([' ', '\t']))
        .filter(|text| !text.trim().is_empty())
}

// Paste Last Transcript Action
struct PasteLastAction;

impl ShortcutAction for PasteLastAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Nothing on press: see `stop`.
    }

    /// On release, so the paste keystroke Cotorra sends is not typed while
    /// the shortcut's own keys are still going down, and a held shortcut
    /// pastes once however long it is held.
    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        paste_last_transcript(app);
    }
}

// Cancel Action
struct CancelAction;

impl ShortcutAction for CancelAction {
    fn start(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        utils::cancel_current_operation(app);
    }

    fn stop(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Nothing to do on stop for cancel
    }
}

// Test Action
struct TestAction;

impl ShortcutAction for TestAction {
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        log::info!(
            "Shortcut ID '{}': Started - {} (App: {})", // Changed "Pressed" to "Started" for consistency
            binding_id,
            shortcut_str,
            app.package_info().name
        );
    }

    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        log::info!(
            "Shortcut ID '{}': Stopped - {} (App: {})", // Changed "Released" to "Stopped" for consistency
            binding_id,
            shortcut_str,
            app.package_info().name
        );
    }
}

// Static Action Map
pub static ACTION_MAP: Lazy<HashMap<String, Arc<dyn ShortcutAction>>> = Lazy::new(|| {
    let mut map = HashMap::new();
    map.insert(
        "transcribe".to_string(),
        Arc::new(TranscribeAction {
            post_process: false,
        }) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "transcribe_with_post_process".to_string(),
        Arc::new(TranscribeAction { post_process: true }) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "cancel".to_string(),
        Arc::new(CancelAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "paste_last_transcript".to_string(),
        Arc::new(PasteLastAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "test".to_string(),
        Arc::new(TestAction) as Arc<dyn ShortcutAction>,
    );
    map
});

#[cfg(test)]
mod tests {
    use super::{
        complete_unless_cancelled, is_blank_transcription, non_blank_post_processed_text,
        paste_steps, pasted_before, post_process_transcription, should_use_streaming_overlay,
        strip_invisible_chars, strip_think_block, PasteStep, PostProcessOutcome,
    };
    use crate::managers::history::HistoryEntry;
    use crate::output_rules::{compose, OutputAction, OutputKey};
    use crate::settings::{get_default_settings, AppSettings, OverlayStyle};
    use std::future;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn pasting_again_starts_from_the_text_and_not_its_joint() {
        let entry = |pasted: Option<&str>| HistoryEntry {
            id: 1,
            file_name: String::new(),
            timestamp: 0,
            saved: false,
            title: String::new(),
            transcription_text: "te veo mañana".into(),
            post_processed_text: None,
            pasted_text: pasted.map(Into::into),
            post_process_prompt: None,
            post_process_requested: false,
            source_name: None,
            language: None,
            language_source: None,
            cancelled: false,
        };
        assert_eq!(
            pasted_before(&entry(Some(" te veo mañana "))),
            Some("te veo mañana")
        );
        assert_eq!(
            pasted_before(&entry(Some("\nUn saludo, Ana."))),
            Some("\nUn saludo, Ana.")
        );
        assert_eq!(pasted_before(&entry(Some(" \n"))), None);
        assert_eq!(pasted_before(&entry(None)), None);
    }

    /// Settings that run unstructured post-processing against `base_url`.
    fn post_process_settings(base_url: &str) -> AppSettings {
        let mut settings = get_default_settings();
        let provider = settings
            .post_process_providers
            .iter_mut()
            .find(|provider| provider.id == settings.post_process_provider_id)
            .expect("the default provider exists");
        provider.base_url = base_url.to_string();
        provider.supports_structured_output = false;
        let provider_id = provider.id.clone();
        settings
            .post_process_models
            .insert(provider_id, "model".to_string());
        settings.post_process_selected_prompt_id =
            settings.post_process_prompts.first().map(|p| p.id.clone());
        settings
    }

    /// Answers one chat completion request with `body`, and returns its URL.
    fn serve_once(body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 8192];
            let _ = stream.read(&mut request);
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).unwrap();
        });
        format!("http://{address}")
    }

    fn run_post_process(settings: &AppSettings, transcription: &str) -> PostProcessOutcome {
        tauri::async_runtime::block_on(post_process_transcription(
            settings,
            transcription,
            future::ready(Ok(String::new())),
        ))
    }

    #[test]
    fn blank_speech_is_skipped_but_missing_setup_failed() {
        let settings = post_process_settings("http://127.0.0.1:1");
        assert_eq!(
            run_post_process(&settings, "  "),
            PostProcessOutcome::Skipped
        );

        let mut settings = post_process_settings("http://127.0.0.1:1");
        settings.post_process_models.clear();
        assert_eq!(
            run_post_process(&settings, "hello"),
            PostProcessOutcome::Failed
        );
    }

    #[test]
    fn a_post_processing_reply_is_done() {
        let url = serve_once(r#"{"choices":[{"message":{"content":"polished"}}]}"#);
        assert_eq!(
            run_post_process(&post_process_settings(&url), "hello"),
            PostProcessOutcome::Done("polished".to_string())
        );
    }

    #[test]
    fn a_post_processing_reply_with_no_content_failed() {
        let url = serve_once(r#"{"choices":[]}"#);
        assert_eq!(
            run_post_process(&post_process_settings(&url), "hello"),
            PostProcessOutcome::Failed
        );
    }

    #[test]
    fn blank_transcription_is_detected() {
        assert!(is_blank_transcription(""));
        assert!(is_blank_transcription("   "));
        assert!(is_blank_transcription("\t\n  \r\n"));
    }

    #[test]
    fn non_blank_transcription_is_kept() {
        assert!(!is_blank_transcription("hello"));
        assert!(!is_blank_transcription("  hello  "));
    }

    #[test]
    fn blank_post_processed_text_is_rejected() {
        for text in ["", "   ", "\t\n\r\n", "\u{00A0}\u{2003}"] {
            assert_eq!(non_blank_post_processed_text(text.to_string()), None);
        }
    }

    #[test]
    fn cleaned_empty_post_processed_text_is_rejected() {
        for text in [
            "\u{200B}\u{200C}\u{200D}\u{FEFF}",
            "<think>reasoning only</think>",
            "<think>reasoning only</think>\n\u{200B} ",
        ] {
            let text = strip_invisible_chars(strip_think_block(text));
            assert_eq!(non_blank_post_processed_text(text), None);
        }
    }

    #[test]
    fn non_blank_post_processed_text_is_preserved() {
        for text in ["Cleaned text.", "  정리된 문장입니다.\n", "0"] {
            assert_eq!(
                non_blank_post_processed_text(text.to_string()),
                Some(text.to_string())
            );
        }
    }

    #[test]
    fn completed_operation_returns_its_output() {
        let result = tauri::async_runtime::block_on(complete_unless_cancelled(
            future::ready("done"),
            || false,
        ));

        assert_eq!(result, Some("done"));
    }

    #[test]
    fn pending_operation_stops_after_cancellation() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancelled_for_thread = Arc::clone(&cancelled);
        let cancel_thread = thread::spawn(move || {
            thread::sleep(Duration::from_millis(10));
            cancelled_for_thread.store(true, Ordering::Release);
        });

        let result = tauri::async_runtime::block_on(complete_unless_cancelled(
            future::pending::<()>(),
            || cancelled.load(Ordering::Acquire),
        ));

        cancel_thread.join().unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn leading_think_block_is_stripped() {
        assert_eq!(
            strip_think_block("<think>pondering...</think>Cleaned text."),
            "Cleaned text."
        );
        assert_eq!(
            strip_think_block("  \n<think>multi\nline</think>\n  Cleaned text."),
            "Cleaned text."
        );
    }

    #[test]
    fn content_without_think_block_is_unchanged() {
        assert_eq!(strip_think_block("Cleaned text."), "Cleaned text.");
        assert_eq!(
            strip_think_block("Mentions <think> mid-sentence."),
            "Mentions <think> mid-sentence."
        );
        // Unclosed block: leave untouched rather than guess
        assert_eq!(
            strip_think_block("<think>never closed"),
            "<think>never closed"
        );
    }

    #[test]
    fn a_key_after_a_paste_travels_with_it() {
        assert_eq!(
            paste_steps(compose("Hola.".to_string(), true)),
            vec![PasteStep::Paste {
                text: "Hola.".to_string(),
                then_press: Some(OutputKey::Enter),
            }]
        );
        assert_eq!(
            paste_steps(compose("Hola.".to_string(), false)),
            vec![PasteStep::Paste {
                text: "Hola.".to_string(),
                then_press: None,
            }]
        );
        // The dictation was nothing but the command.
        assert_eq!(
            paste_steps(compose(String::new(), true)),
            vec![PasteStep::Press(OutputKey::Enter)]
        );
        // Each key goes with the paste before it, and only one per paste.
        assert_eq!(
            paste_steps(vec![
                OutputAction::Paste("a".to_string()),
                OutputAction::Paste("b".to_string()),
                OutputAction::PressKey(OutputKey::Enter),
                OutputAction::PressKey(OutputKey::Enter),
            ]),
            vec![
                PasteStep::Paste {
                    text: "a".to_string(),
                    then_press: None,
                },
                PasteStep::Paste {
                    text: "b".to_string(),
                    then_press: Some(OutputKey::Enter),
                },
                PasteStep::Press(OutputKey::Enter),
            ]
        );
    }

    #[test]
    fn no_style_uses_the_streaming_overlay() {
        assert!(!should_use_streaming_overlay(OverlayStyle::Pill, true));
        assert!(!should_use_streaming_overlay(OverlayStyle::None, true));
    }
}
