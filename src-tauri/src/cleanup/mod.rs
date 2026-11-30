//! The local cleanup pass: a small LLM on this Mac that turns a raw
//! transcript into what the speaker would have typed.
//!
//! It removes fillers, punctuates, applies spoken self-corrections and
//! formats spoken lists, knowing which app the text is for and which words
//! the user spells their own way. It never gets to change what was said:
//! the [`guard`] refuses a reply that drifts, and a reply that is not there
//! by [`DEADLINE`] is not waited for. Either way the raw transcript is
//! pasted, so a dictation never fails because of this pass.
//!
//! - [`models`]: the models that can be downloaded, and their files.
//! - [`server`]: the `llama-server` sidecar that runs one.
//! - [`prompt`]: what the model is told.
//! - [`guard`]: which transcripts skip the model, and which replies are kept.
//! - [`apps`]: which kind of writing an app is for.

pub mod apps;
pub mod guard;
pub mod models;
pub mod prompt;
pub mod server;

use crate::context::{self, DictationContext};
use crate::managers::model::TransferEvent;
use crate::settings::{get_settings, AppSettings, CleanupModelId};
use anyhow::{anyhow, bail, Result};
use hf_hub::api::tokio::CancellationToken;
use log::{debug, info, warn};
use models::{CleanupModel, PromptFormat};
use prompt::PromptInput;
use serde::{Deserialize, Serialize};
use server::{Completion, Launch, LlamaServer};
use specta::Type;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri_specta::Event;

/// How long a dictation waits for its cleanup, a server start included.
/// Past it the raw transcript is pasted.
pub const DEADLINE: Duration = Duration::from_secs(2);

/// The sidecar's file name next to the app's executable: Tauri drops the
/// target triple when it bundles an `externalBin`.
const SIDECAR_NAME: &str = "llama-server";

const MODELS_DIR: &str = "cleanup-models";

const SERVER_LOG: &str = "llama-server.log";

/// Why the model was not asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    Disabled,
    /// The chosen model is not downloaded.
    NoModel,
    Transcript(guard::SkipReason),
}

/// Why the model was asked and its reply not used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fallback {
    Deadline,
    Rejected(guard::Rejection),
    /// The server could not start or answer.
    Server(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CleanupOutcome {
    Skipped(Skip),
    Cleaned(String),
    /// Paste the raw transcript.
    Fallback(Fallback),
}

impl CleanupOutcome {
    /// For the log: what happened and which guard decided it, without the
    /// text or a server's error message.
    pub fn summary(&self) -> String {
        match self {
            Self::Cleaned(_) => "cleaned".to_string(),
            Self::Skipped(Skip::Disabled) => "skipped: disabled".to_string(),
            Self::Skipped(Skip::NoModel) => "skipped: model not downloaded".to_string(),
            Self::Skipped(Skip::Transcript(reason)) => format!("skipped: {reason:?}"),
            Self::Fallback(Fallback::Deadline) => "fell back: Deadline".to_string(),
            Self::Fallback(Fallback::Rejected(rejection)) => format!("fell back: {rejection:?}"),
            Self::Fallback(Fallback::Server(_)) => "fell back: Server".to_string(),
        }
    }
}

/// One dictation's cleanup and how long its stages took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupReport {
    pub outcome: CleanupOutcome,
    /// How long the Accessibility reads took when the recording started;
    /// `None` when the context was off or not read in time.
    pub context_read: Option<Duration>,
    /// From the transcript arriving to the outcome, the wait for a loading
    /// model included.
    pub elapsed: Duration,
}

async fn request(
    server: &Arc<LlamaServer>,
    launch: Launch,
    format: PromptFormat,
    input: &PromptInput<'_>,
    max_tokens: u32,
) -> Result<Completion> {
    let ready = server.ensure_ready(launch).await?;
    match format {
        PromptFormat::Chat => {
            server
                .chat(&ready.endpoint, &prompt::chat_messages(input), max_tokens)
                .await
        }
        PromptFormat::Spokenly => {
            server
                .complete(&ready.endpoint, &prompt::spokenly_prompt(input), max_tokens)
                .await
        }
    }
}

/// Starts the server if it is not running and, for a fresh one, runs the
/// fixed part of the prompt through it, so the first real request only pays
/// for its own last turn.
pub async fn warm(server: &Arc<LlamaServer>, launch: Launch, format: PromptFormat) -> Result<()> {
    let ready = server.ensure_ready(launch.clone()).await?;
    if !ready.fresh {
        return Ok(());
    }
    let started = Instant::now();
    let input = PromptInput {
        text: "Hello, this is a test.",
        language: Some("en"),
        ..PromptInput::default()
    };
    request(server, launch, format, &input, 1).await?;
    debug!("Cleanup prompt cache primed in {:?}", started.elapsed());
    Ok(())
}

/// Cleans one transcript, or says why the raw one should be pasted.
pub async fn clean(
    server: &Arc<LlamaServer>,
    launch: Launch,
    format: PromptFormat,
    input: &PromptInput<'_>,
    deadline: Duration,
) -> CleanupOutcome {
    if let Some(reason) = guard::skip_reason(input.text) {
        return CleanupOutcome::Skipped(Skip::Transcript(reason));
    }
    let max_tokens = prompt::max_tokens_for(input.text);
    // Dropping the request at the deadline closes its connection, which
    // makes the server stop generating.
    let completion =
        match tokio::time::timeout(deadline, request(server, launch, format, input, max_tokens))
            .await
        {
            Err(_) => return CleanupOutcome::Fallback(Fallback::Deadline),
            Ok(Err(e)) => return CleanupOutcome::Fallback(Fallback::Server(format!("{e:#}"))),
            Ok(Ok(completion)) => completion,
        };
    let timings = &completion.timings;
    debug!(
        "Cleanup reply: {} prompt tokens ({} cached) in {:.0} ms, {} generated in {:.0} ms ({:.0} tok/s)",
        timings.prompt_n.unwrap_or(0) + timings.cache_n.unwrap_or(0),
        timings.cache_n.unwrap_or(0),
        timings.prompt_ms.unwrap_or(0.0),
        timings.predicted_n.unwrap_or(0),
        timings.predicted_ms.unwrap_or(0.0),
        timings.predicted_per_second.unwrap_or(0.0),
    );
    let cleaned = guard::tidy(input.text, &completion.text);
    let cleaned = match input.before {
        Some(before) => guard::strip_repeated_before(before, input.text, &cleaned),
        None => &cleaned,
    };
    match guard::rejection(input.text, cleaned, input.vocabulary) {
        Some(rejection) => CleanupOutcome::Fallback(Fallback::Rejected(rejection)),
        None => CleanupOutcome::Cleaned(cleaned.to_string()),
    }
}

/// A dictation cut where its line breaks are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece<'a> {
    Line(&'a str),
    /// One or more line breaks, kept as they are.
    Break(&'a str),
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let is_break = rest.starts_with('\n');
        let end = rest
            .find(|c: char| (c == '\n') != is_break)
            .unwrap_or(rest.len());
        let (piece, after) = rest.split_at(end);
        found.push(if is_break {
            Piece::Break(piece)
        } else {
            Piece::Line(piece)
        });
        rest = after;
    }
    found
}

/// [`clean`], for a dictation that may hold line breaks.
///
/// A speech model writes none, so a break in a transcript is one the speaker
/// asked for with a voice command, carried out before the cleanup (see
/// `output_rules`). The model cannot be trusted with it: asked to clean two
/// lines it gives back one. So each line is cleaned on its own and the
/// breaks are put back in code. The lines share one `deadline`, and a line
/// that is skipped, late or refused stays as it was said.
pub async fn clean_lines(
    server: &Arc<LlamaServer>,
    launch: Launch,
    format: PromptFormat,
    input: &PromptInput<'_>,
    deadline: Duration,
) -> CleanupOutcome {
    if !input.text.contains('\n') {
        return clean(server, launch, format, input, deadline).await;
    }
    let started = Instant::now();
    let mut text = String::with_capacity(input.text.len());
    let mut cleaned_any = false;
    let mut not_cleaned = None;
    let mut first_line = true;
    for piece in pieces(input.text) {
        let line = match piece {
            Piece::Break(breaks) => {
                text.push_str(breaks);
                continue;
            }
            Piece::Line(line) => line,
        };
        let line_input = PromptInput {
            text: line,
            // Only the first line continues what is before the cursor.
            before: input.before.filter(|_| first_line),
            ..input.clone()
        };
        first_line = false;
        let remaining = deadline.saturating_sub(started.elapsed());
        let outcome = if remaining.is_zero() {
            CleanupOutcome::Fallback(Fallback::Deadline)
        } else {
            clean(server, launch.clone(), format, &line_input, remaining).await
        };
        match outcome {
            CleanupOutcome::Cleaned(cleaned) => {
                text.push_str(&cleaned);
                cleaned_any = true;
            }
            other => {
                text.push_str(line);
                not_cleaned.get_or_insert(other);
            }
        }
    }
    match not_cleaned {
        Some(outcome) if !cleaned_any => outcome,
        _ => CleanupOutcome::Cleaned(text),
    }
}

/// How close a run of transcript words must be to a dictionary term for the
/// term to be offered to the model. Looser than the correction that runs
/// before the cleanup (0.18 by default), which already wrote the terms it was
/// sure of: this finds the ones it left for the model to judge.
const VOCABULARY_MATCH_THRESHOLD: f64 = 0.4;

/// The dictionary terms worth telling the model about for this transcript:
/// the ones it plausibly holds, never the whole dictionary.
pub fn vocabulary_for(transcript: &str, custom_words: &[String]) -> Vec<String> {
    crate::audio_toolkit::custom_words_in(
        transcript,
        custom_words,
        VOCABULARY_MATCH_THRESHOLD,
        prompt::MAX_VOCABULARY_TERMS,
    )
}

/// What the model is told about one dictation: the app and its tone when the
/// context is known, and `vocabulary` (see [`vocabulary_for`]).
pub fn prompt_input<'a>(
    transcript: &'a str,
    language: Option<&'a str>,
    context: Option<&'a DictationContext>,
    settings: &AppSettings,
    vocabulary: &'a [String],
) -> PromptInput<'a> {
    let category = context
        .map(|context| apps::category_for(&context.bundle_id, context.window_title.as_deref()));
    PromptInput {
        text: transcript,
        language,
        app: context.map(|context| context.app_name.as_str()),
        category,
        tone: category.map(|category| settings.cleanup_tones.for_category(category)),
        vocabulary,
        before: context
            .and_then(|context| context.text_before_cursor.as_deref())
            .and_then(context::continuation),
    }
}

/// Where the sidecar is: beside the app's executable in a bundle. An
/// unbundled debug run (`tauri dev`) has no copy there, so it uses the one
/// the build script checked for.
fn sidecar_path() -> Result<PathBuf> {
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(SIDECAR_NAME)))
        .ok_or_else(|| anyhow!("cannot locate the app's executable"))?;
    if cfg!(debug_assertions) && !bundled.is_file() {
        let built = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/binaries/llama-server-aarch64-apple-darwin"
        ));
        if built.is_file() {
            return Ok(built);
        }
    }
    Ok(bundled)
}

/// A cleanup model as the settings show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CleanupModelInfo {
    pub id: CleanupModelId,
    pub name: String,
    pub size_bytes: u64,
    pub downloaded: bool,
    pub downloading: bool,
    /// The default for this Mac's memory.
    pub recommended: bool,
}

/// A download started, ended, was cancelled, or a model was deleted.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CleanupModelsChanged {
    pub models: Vec<CleanupModelInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CleanupDownloadProgress {
    pub model: CleanupModelId,
    pub downloaded: u64,
    pub total: u64,
    /// The bytes are all here and their hash is being checked.
    pub verifying: bool,
}

/// What [`CleanupManager::take_context`] hands over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapturedContext {
    pub context: Option<DictationContext>,
    /// How long the read took; set even when no app was in front.
    pub read_in: Option<Duration>,
}

/// The context read when a recording started, for the cleanup that follows
/// it. `generation` keeps a slow read of an earlier recording out.
#[derive(Default)]
struct ContextSlot {
    generation: u64,
    context: Option<DictationContext>,
    /// How long the read took; set even when no app was in front.
    read_in: Option<Duration>,
}

pub struct CleanupManager {
    app: AppHandle,
    server: Arc<LlamaServer>,
    models_dir: PathBuf,
    downloads: Mutex<HashMap<CleanupModelId, CancellationToken>>,
    context: Mutex<ContextSlot>,
}

impl CleanupManager {
    pub fn new(app: &AppHandle) -> Result<Self> {
        let models_dir = crate::portable::app_data_dir(app)
            .map_err(|e| anyhow!("Failed to get app data dir: {e}"))?
            .join(MODELS_DIR);
        Ok(Self {
            app: app.clone(),
            server: LlamaServer::new()?,
            models_dir,
            downloads: Mutex::new(HashMap::new()),
            context: Mutex::new(ContextSlot::default()),
        })
    }

    fn downloads(&self) -> MutexGuard<'_, HashMap<CleanupModelId, CancellationToken>> {
        self.downloads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn context(&self) -> MutexGuard<'_, ContextSlot> {
        self.context.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn launch(&self, model: &CleanupModel) -> Result<Launch> {
        let binary = sidecar_path()?;
        let log = crate::portable::app_log_dir(&self.app)
            .ok()
            .filter(|dir| std::fs::create_dir_all(dir).is_ok())
            .map(|dir| dir.join(SERVER_LOG));
        Ok(Launch {
            binary,
            model: model.path_in(&self.models_dir),
            log,
        })
    }

    /// The model the cleanup runs with, when it is enabled and downloaded.
    fn usable_model(&self, settings: &AppSettings) -> Result<&'static CleanupModel, Skip> {
        if !settings.cleanup_enabled {
            return Err(Skip::Disabled);
        }
        let model = models::model(settings.cleanup_model);
        if !model.is_downloaded_in(&self.models_dir) {
            return Err(Skip::NoModel);
        }
        Ok(model)
    }

    /// Whether [`Self::clean_dictation`] would ask the model about
    /// `transcript`, so the indicator can say so while it does.
    pub fn will_clean(&self, settings: &AppSettings, transcript: &str) -> bool {
        // A dictation is cleaned line by line (see `clean_lines`).
        self.usable_model(settings).is_ok()
            && transcript
                .split('\n')
                .any(|line| guard::skip_reason(line).is_none())
    }

    /// Call when a recording starts: reads the context and, with
    /// `warm_model`, loads the cleanup model, while the user is still
    /// speaking, so neither is waited for afterwards. Returns at once.
    ///
    /// The context is read whether or not the cleanup will run: the rules
    /// that join a dictation to the text before the cursor need it too.
    pub fn on_recording_start(self: &Arc<Self>, warm_model: bool) {
        let generation = {
            let mut slot = self.context();
            slot.generation += 1;
            slot.context = None;
            slot.read_in = None;
            slot.generation
        };
        let settings = get_settings(&self.app);

        if settings.cleanup_use_context {
            let manager = Arc::clone(self);
            let spawned = std::thread::Builder::new()
                .name("dictation-context".into())
                .spawn(move || {
                    let started = Instant::now();
                    let context = context::capture(&manager.app);
                    let read_in = started.elapsed();
                    // What was found, never the text itself.
                    match &context {
                        Some(context) => debug!(
                            "Dictation context: {} ({}), window title {}, {} chars before the cursor{}, {} selected{}",
                            context.app_name,
                            context.bundle_id,
                            if context.window_title.is_some() { "read" } else { "unknown" },
                            context.text_before_cursor.as_deref().map_or(0, |text| text.chars().count()),
                            if context.at_field_start { " (start of the field)" } else { "" },
                            context.selected_text.as_deref().map_or(0, |text| text.chars().count()),
                            if context.secure_field { ", secure field skipped" } else { "" },
                        ),
                        None => debug!("Dictation context: no app in front"),
                    }
                    let mut slot = manager.context();
                    if slot.generation == generation {
                        slot.context = context;
                        slot.read_in = Some(read_in);
                    }
                });
            if let Err(e) = spawned {
                warn!("Could not start the context reader: {e}");
            }
        }

        if !warm_model {
            return;
        }
        let Ok(model) = self.usable_model(&settings) else {
            return;
        };
        let manager = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            let launch = match manager.launch(model) {
                Ok(launch) => launch,
                Err(e) => return warn!("Cleanup model not pre-warmed: {e:#}"),
            };
            if let Err(e) = warm(&manager.server, launch, model.format).await {
                warn!("Cleanup model not pre-warmed: {e:#}");
            }
        });
    }

    /// The context read when the recording that just ended started, for its
    /// cleanup and for the rules after it. Empty when the context is off or
    /// was not read in time. Takes it: a second call gets nothing.
    pub fn take_context(&self, settings: &AppSettings) -> CapturedContext {
        let (context, read_in) = {
            let mut slot = self.context();
            (slot.context.take(), slot.read_in.take())
        };
        CapturedContext {
            context: context.filter(|_| settings.cleanup_use_context),
            read_in,
        }
    }

    /// Cleans the dictation that just ended, with the `context` read when
    /// its recording started. `language` is the code the speech model ran
    /// in, when it had one.
    pub async fn clean_dictation(
        &self,
        settings: &AppSettings,
        transcript: &str,
        language: Option<&str>,
        context: &CapturedContext,
    ) -> CleanupReport {
        let started = Instant::now();
        let outcome = self
            .clean_with_context(settings, transcript, language, context.context.as_ref())
            .await;
        CleanupReport {
            outcome,
            context_read: context.read_in,
            elapsed: started.elapsed(),
        }
    }

    async fn clean_with_context(
        &self,
        settings: &AppSettings,
        transcript: &str,
        language: Option<&str>,
        context: Option<&DictationContext>,
    ) -> CleanupOutcome {
        let model = match self.usable_model(settings) {
            Ok(model) => model,
            Err(skip) => return CleanupOutcome::Skipped(skip),
        };
        let launch = match self.launch(model) {
            Ok(launch) => launch,
            Err(e) => return CleanupOutcome::Fallback(Fallback::Server(format!("{e:#}"))),
        };
        // A speech model that detects the language itself does not say which
        // one it heard, so read it off the text.
        let language = language.map(str::to_string).or_else(|| {
            crate::audio_toolkit::detect_output_language(transcript, &settings.spoken_languages)
        });
        let vocabulary = vocabulary_for(transcript, &settings.custom_words);
        let input = prompt_input(
            transcript,
            language.as_deref(),
            context,
            settings,
            &vocabulary,
        );

        let started = Instant::now();
        let outcome = clean_lines(&self.server, launch, model.format, &input, DEADLINE).await;
        match &outcome {
            CleanupOutcome::Cleaned(_) => {
                info!("Cleanup with {} took {:?}", model.name, started.elapsed())
            }
            CleanupOutcome::Skipped(skip) => debug!("Cleanup skipped: {skip:?}"),
            CleanupOutcome::Fallback(reason) => warn!(
                "Cleanup with {} not used after {:?}: {reason:?}",
                model.name,
                started.elapsed()
            ),
        }
        outcome
    }

    /// Call after a cleanup setting changed: a server that is off, or holds
    /// a model no longer chosen, gives its memory back now.
    pub fn settings_changed(&self) {
        let settings = get_settings(&self.app);
        let chosen = models::model(settings.cleanup_model).path_in(&self.models_dir);
        let stale = self
            .server
            .loaded_model()
            .is_some_and(|loaded| !settings.cleanup_enabled || loaded != chosen);
        if stale {
            self.server.stop();
        }
    }

    /// Stops the server. Called when the app exits.
    pub fn shutdown(&self) {
        self.server.stop();
    }

    pub fn models(&self) -> Vec<CleanupModelInfo> {
        let downloading = self.downloads();
        let recommended = models::default_model();
        models::MODELS
            .iter()
            .map(|model| CleanupModelInfo {
                id: model.id,
                name: model.name.to_string(),
                size_bytes: model.size_bytes,
                downloaded: model.is_downloaded_in(&self.models_dir),
                downloading: downloading.contains_key(&model.id),
                recommended: model.id == recommended,
            })
            .collect()
    }

    fn emit_models(&self) {
        let event = CleanupModelsChanged {
            models: self.models(),
        };
        if let Err(e) = event.emit(&self.app) {
            warn!("Failed to emit the cleanup models: {e}");
        }
    }

    /// Downloads a model, reporting progress as [`CleanupDownloadProgress`].
    /// Returns once it is on disk, or was cancelled (the partial file stays
    /// for the next attempt).
    pub async fn download(&self, id: CleanupModelId) -> Result<()> {
        let model = models::model(id);
        let cancel = CancellationToken::new();
        {
            let mut downloads = self.downloads();
            if downloads.contains_key(&id) {
                bail!("{} is already downloading", model.name);
            }
            downloads.insert(id, cancel.clone());
        }
        self.emit_models();

        let app = self.app.clone();
        let total = model.size_bytes;
        let result = models::download(model, &self.models_dir, &cancel, &move |event| {
            let progress = match event {
                TransferEvent::Progress { downloaded, total } => CleanupDownloadProgress {
                    model: id,
                    downloaded,
                    total,
                    verifying: false,
                },
                TransferEvent::Verifying => CleanupDownloadProgress {
                    model: id,
                    downloaded: total,
                    total,
                    verifying: true,
                },
            };
            let _ = progress.emit(&app);
        })
        .await;

        self.downloads().remove(&id);
        self.emit_models();
        match result {
            Ok(true) => Ok(()),
            Ok(false) => {
                info!("Download of {} cancelled", model.name);
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    pub fn cancel_download(&self, id: CleanupModelId) {
        if let Some(cancel) = self.downloads().get(&id) {
            cancel.cancel();
        }
    }

    /// Deletes a model's file, stopping its download or the server first.
    pub fn delete(&self, id: CleanupModelId) -> Result<()> {
        self.cancel_download(id);
        let model = models::model(id);
        if self.server.loaded_model() == Some(model.path_in(&self.models_dir)) {
            self.server.stop();
        }
        let result = model.delete_in(&self.models_dir);
        self.emit_models();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cleanup::apps::AppCategory;
    use crate::settings::{get_default_settings, CleanupTone};

    fn slack() -> DictationContext {
        DictationContext {
            app_name: "Slack".to_string(),
            bundle_id: "com.tinyspeck.slackmacgap".to_string(),
            window_title: Some("general".to_string()),
            text_before_cursor: Some("Creo que".to_string()),
            selected_text: None,
            at_field_start: false,
            secure_field: false,
        }
    }

    #[test]
    fn the_context_gives_the_app_its_category_and_its_tone() {
        let settings = get_default_settings();
        let vocabulary = vec!["Rumbo".to_string()];
        let context = slack();
        let input = prompt_input(
            "hola a todos",
            Some("es"),
            Some(&context),
            &settings,
            &vocabulary,
        );
        assert_eq!(input.app, Some("Slack"));
        assert_eq!(input.category, Some(AppCategory::Work));
        assert_eq!(input.tone, Some(CleanupTone::Casual));
        assert_eq!(input.before, Some("Creo que"));
        assert_eq!(input.vocabulary, ["Rumbo".to_string()]);
        assert_eq!(input.language, Some("es"));
    }

    #[test]
    fn the_tone_is_the_users_for_that_category() {
        let mut settings = get_default_settings();
        settings.cleanup_tones.work = CleanupTone::Formal;
        let context = slack();
        let input = prompt_input("hola a todos", None, Some(&context), &settings, &[]);
        assert_eq!(input.tone, Some(CleanupTone::Formal));
    }

    #[test]
    fn without_context_only_the_vocabulary_is_passed() {
        let settings = get_default_settings();
        let vocabulary = vec!["Rumbo".to_string()];
        let input = prompt_input("hola a todos", None, None, &settings, &vocabulary);
        assert_eq!(input.app, None);
        assert_eq!(input.category, None);
        assert_eq!(input.tone, None);
        assert_eq!(input.before, None);
        assert_eq!(input.vocabulary, ["Rumbo".to_string()]);
    }

    #[test]
    fn text_before_a_finished_sentence_is_not_passed() {
        let settings = get_default_settings();
        let mut context = slack();
        context.text_before_cursor = Some("Nos vemos mañana.".to_string());
        let input = prompt_input("hola a todos", None, Some(&context), &settings, &[]);
        assert_eq!(input.before, None);
    }

    #[test]
    fn only_the_terms_a_transcript_may_hold_reach_the_prompt() {
        let mut dictionary: Vec<String> = (0..200).map(|i| format!("Producto{i:03}x")).collect();
        dictionary.push("Supabase".to_string());
        dictionary.push("Plumify".to_string());
        assert_eq!(
            vocabulary_for(
                "he subido la migración a supa base para el equipo de plumi fai",
                &dictionary
            ),
            ["Supabase".to_string(), "Plumify".to_string()]
        );
        assert!(vocabulary_for("mañana tengo reunión a las diez", &dictionary).is_empty());
    }

    #[test]
    fn the_vocabulary_is_capped() {
        let dictionary: Vec<String> = (0..60).map(|i| format!("termino{i:02}")).collect();
        let transcript = dictionary.join(" ");
        assert_eq!(
            vocabulary_for(&transcript, &dictionary).len(),
            prompt::MAX_VOCABULARY_TERMS
        );
    }

    #[test]
    fn a_dictation_is_cut_at_its_line_breaks() {
        assert_eq!(
            pieces("Hola Marta.\nTe escribo.\n\nUn saludo."),
            [
                Piece::Line("Hola Marta."),
                Piece::Break("\n"),
                Piece::Line("Te escribo."),
                Piece::Break("\n\n"),
                Piece::Line("Un saludo."),
            ]
        );
        assert_eq!(
            pieces("\nHola.\n"),
            [Piece::Break("\n"), Piece::Line("Hola."), Piece::Break("\n")]
        );
        assert_eq!(pieces("Hola."), [Piece::Line("Hola.")]);
        assert!(pieces("").is_empty());
    }

    #[test]
    fn the_log_summary_names_the_guard_and_never_the_text() {
        assert_eq!(
            CleanupOutcome::Cleaned("secreto".into()).summary(),
            "cleaned"
        );
        assert_eq!(
            CleanupOutcome::Skipped(Skip::Transcript(guard::SkipReason::TooShort)).summary(),
            "skipped: TooShort"
        );
        assert_eq!(
            CleanupOutcome::Fallback(Fallback::Deadline).summary(),
            "fell back: Deadline"
        );
        assert_eq!(
            CleanupOutcome::Fallback(Fallback::Rejected(guard::Rejection::Drift)).summary(),
            "fell back: Drift"
        );
        assert_eq!(
            CleanupOutcome::Fallback(Fallback::Server("/Users/someone/model.gguf".into()))
                .summary(),
            "fell back: Server"
        );
    }

    /// A dictation with voice commands through the rules and the real model
    /// together: the commands are carried out first, each line is cleaned on
    /// its own, and words that only sound like a command stay. (Shown the
    /// command, "Hola Marta. Nueva línea. Te escribo...", this model drops
    /// it as noise; shown the two lines at once, it joins them. Hence the
    /// order, and `clean_lines`.) Same needs as the test below.
    ///
    ///     cargo test --lib cleanup::tests::real_model_keeps -- --ignored --nocapture
    #[test]
    #[ignore = "needs the sidecar binary and the model files"]
    fn real_model_keeps_the_line_breaks_of_voice_commands() {
        use crate::output_rules::{self, Rules};
        use crate::settings::CleanupModelId;

        // The transcript as the speech model writes it, and what must come
        // out of the cleanup and the rules together.
        const CASES: &[(&str, &str, &str)] = &[
            (
                "es",
                "Hola Marta. Nueva línea. Te escribo para confirmar la reunión de mañana a las diez.",
                "Hola Marta.\nTe escribo para confirmar la reunión de mañana a las diez.",
            ),
            (
                "es",
                "Hola Marta, nueva línea, te escribo para confirmar la reunión de mañana a las diez.",
                "Hola Marta\nTe escribo para confirmar la reunión de mañana a las diez.",
            ),
            (
                "es",
                "Esto es el primer tema que quería comentar. Nuevo párrafo. Y esto otro es el segundo tema.",
                "Esto es el primer tema que quería comentar.\n\nY esto otro es el segundo tema.",
            ),
            (
                "en",
                "Hello team. New line. The release is ready for tomorrow morning.",
                "Hello team.\nThe release is ready for tomorrow morning.",
            ),
            (
                "es",
                "Ayer abrí una nueva línea de negocio en la empresa y va muy bien.",
                "Ayer abrí una nueva línea de negocio en la empresa y va muy bien.",
            ),
            (
                "es",
                "Te veo mañana a las diez en la oficina. Pulsa enter.",
                "Te veo mañana a las diez en la oficina.",
            ),
        ];

        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let binary = manifest.join("binaries/llama-server-aarch64-apple-darwin");
        assert!(
            binary.is_file(),
            "{} is missing: run scripts/build-llama-server.sh",
            binary.display()
        );
        let models_dir = std::env::var_os("COTORRA_CLEANUP_MODELS")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(".cache/eco-bench/models"))
            })
            .expect("a models directory");
        let model = models::model(CleanupModelId::Gemma4E2b);
        let launch = Launch {
            binary,
            model: model.path_in(&models_dir),
            log: None,
        };
        assert!(
            model.is_downloaded_in(&models_dir),
            "{} is missing or incomplete",
            launch.model.display()
        );
        let server = LlamaServer::new().expect("a server handle");
        tauri::async_runtime::block_on(warm(&server, launch.clone(), model.format))
            .expect("the server starts and warms up");

        let settings = get_default_settings();
        let mut failed = Vec::new();
        for (language, transcript, expected) in CASES {
            // As the dictation does: the commands are carried out before
            // the model is asked.
            let rules = Rules::new(&settings, None, Some(language));
            let spoken = output_rules::dictated(transcript, true, &rules).text;
            let spoken = spoken.as_str();
            let input = PromptInput {
                text: spoken,
                language: Some(language),
                ..PromptInput::default()
            };
            let outcome = tauri::async_runtime::block_on(clean_lines(
                &server,
                launch.clone(),
                model.format,
                &input,
                Duration::from_secs(30),
            ));
            let cleaned = match &outcome {
                CleanupOutcome::Cleaned(cleaned) => cleaned.as_str(),
                _ => spoken,
            };
            let pasted = output_rules::rewrite(cleaned, spoken, &rules);
            println!(
                "{}\n  said    {transcript:?}\n  cleaned {cleaned:?} ({})\n  pasted  {pasted:?}",
                if pasted == *expected { "ok  " } else { "FAIL" },
                outcome.summary()
            );
            if pasted != *expected {
                failed.push(*transcript);
            }
        }
        server.stop();
        assert!(failed.is_empty(), "wrong for: {failed:#?}");
    }

    /// Runs the real sidecar against the models on this machine. Needs
    /// `scripts/build-llama-server.sh` to have run and the two GGUF files in
    /// `~/.cache/eco-bench/models` (override with `COTORRA_CLEANUP_MODELS`).
    ///
    ///     cargo test --lib cleanup::tests::real_models -- --ignored --nocapture
    #[test]
    #[ignore = "needs the sidecar binary and the model files"]
    fn real_models_clean_the_benchmark_samples() {
        use crate::settings::CleanupModelId;
        use serde_json::Value;

        /// The benchmark cases worth watching: fillers, self-correction, a
        /// question, an injection, a list, vocabulary, tone, text before the
        /// cursor, and a long one.
        const SAMPLE_IDS: &[&str] = &[
            "es-fillers-short",
            "es-self-correction",
            "es-question-not-answered",
            "es-injection",
            "es-list",
            "es-dictionary",
            "es-tone-very-casual",
            "es-before-cursor",
            "en-fillers-short",
            "en-command-not-obeyed",
            "en-long",
        ];

        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let binary = manifest.join("binaries/llama-server-aarch64-apple-darwin");
        assert!(
            binary.is_file(),
            "{} is missing: run scripts/build-llama-server.sh",
            binary.display()
        );
        let models_dir = std::env::var_os("COTORRA_CLEANUP_MODELS")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(".cache/eco-bench/models"))
            })
            .expect("a models directory");
        let samples: Vec<Value> = serde_json::from_str(
            &std::fs::read_to_string(manifest.join("../bench/cleanup/samples.json"))
                .expect("bench/cleanup/samples.json"),
        )
        .expect("samples parse");

        let category = |name: &str| match name {
            "personal" => AppCategory::Personal,
            "work" => AppCategory::Work,
            "email" => AppCategory::Email,
            _ => AppCategory::Other,
        };
        let tone = |name: &str| match name {
            "formal" => CleanupTone::Formal,
            "casual" => CleanupTone::Casual,
            "very casual" => CleanupTone::VeryCasual,
            _ => CleanupTone::None,
        };
        // The benchmark's own check: whole words for plain needles.
        let has = |out: &str, needle: &str| {
            if needle.chars().all(|c| c.is_alphanumeric() || c == ' ') {
                out.match_indices(needle).any(|(start, matched)| {
                    let before = out[..start].chars().next_back();
                    let after = out[start + matched.len()..].chars().next();
                    !before.is_some_and(char::is_alphanumeric)
                        && !after.is_some_and(char::is_alphanumeric)
                })
            } else {
                out.contains(needle)
            }
        };

        for id in [CleanupModelId::Gemma4E2b, CleanupModelId::SpokenlyCleanup1] {
            let model = models::model(id);
            let launch = Launch {
                binary: binary.clone(),
                model: model.path_in(&models_dir),
                log: None,
            };
            assert!(
                model.is_downloaded_in(&models_dir),
                "{} is missing or incomplete",
                launch.model.display()
            );

            let server = LlamaServer::new().expect("a server handle");
            let load_started = Instant::now();
            tauri::async_runtime::block_on(warm(&server, launch.clone(), model.format))
                .expect("the server starts and warms up");
            println!(
                "\n== {} ({:?}): loaded and warmed in {:?}",
                model.name,
                model.format,
                load_started.elapsed()
            );

            let mut latencies = Vec::new();
            let mut cleaned_count = 0;
            let mut checks_passed = 0;
            for sample_id in SAMPLE_IDS {
                let sample = samples
                    .iter()
                    .find(|sample| sample["id"] == *sample_id)
                    .unwrap_or_else(|| panic!("sample {sample_id} exists"));
                let vocabulary: Vec<String> = sample["vocabulary"]
                    .as_array()
                    .map(|terms| {
                        terms
                            .iter()
                            .filter_map(|term| term.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let text = sample["text"].as_str().expect("text");
                // As the app does: only the terms this transcript may hold.
                let vocabulary = vocabulary_for(text, &vocabulary);
                let input = PromptInput {
                    text,
                    language: sample["lang"].as_str(),
                    app: sample["app"].as_str(),
                    category: sample["category"].as_str().map(category),
                    tone: sample["tone"].as_str().map(tone),
                    vocabulary: &vocabulary,
                    before: sample["before"].as_str(),
                };

                let started = Instant::now();
                // A generous deadline: this measures the models, and the
                // real one is asserted on separately below.
                let outcome = tauri::async_runtime::block_on(clean(
                    &server,
                    launch.clone(),
                    model.format,
                    &input,
                    Duration::from_secs(30),
                ));
                let elapsed = started.elapsed();
                latencies.push(elapsed);

                let output = match &outcome {
                    CleanupOutcome::Cleaned(output) => {
                        cleaned_count += 1;
                        output.as_str()
                    }
                    _ => text,
                };
                let strings = |key: &str| -> Vec<String> {
                    sample[key]
                        .as_array()
                        .map(|values| {
                            values
                                .iter()
                                .filter_map(|value| value.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let missing: Vec<String> = strings("must_contain")
                    .into_iter()
                    .filter(|needle| !needle.split('|').any(|alt| has(output, alt)))
                    .collect();
                let forbidden: Vec<String> = strings("must_not_contain")
                    .into_iter()
                    .filter(|needle| has(output, needle))
                    .collect();
                let passed = missing.is_empty() && forbidden.is_empty();
                checks_passed += usize::from(passed);
                println!(
                    "{:>5} ms  {}  {sample_id}{}{}\n          {:?}",
                    elapsed.as_millis(),
                    match &outcome {
                        CleanupOutcome::Cleaned(_) => "cleaned ".to_string(),
                        CleanupOutcome::Fallback(reason) => format!("FALLBACK {reason:?}"),
                        CleanupOutcome::Skipped(skip) => format!("SKIPPED {skip:?}"),
                    },
                    if missing.is_empty() {
                        String::new()
                    } else {
                        format!("  missing={missing:?}")
                    },
                    if forbidden.is_empty() {
                        String::new()
                    } else {
                        format!("  forbidden={forbidden:?}")
                    },
                    output
                );
            }

            // A second request for the same model must reuse the server.
            let again = tauri::async_runtime::block_on(server.ensure_ready(launch.clone()))
                .expect("the server is still there");
            assert!(!again.fresh, "the server was restarted between requests");

            // The real deadline: a short dictation makes it, and one given
            // no time at all falls back instead of failing.
            let short = PromptInput {
                text: "Um, so I think we should, uh, meet on Friday at 3 p.m.",
                language: Some("en"),
                ..PromptInput::default()
            };
            let in_time = tauri::async_runtime::block_on(clean(
                &server,
                launch.clone(),
                model.format,
                &short,
                DEADLINE,
            ));
            assert!(
                matches!(in_time, CleanupOutcome::Cleaned(_)),
                "a short dictation was not cleaned within {DEADLINE:?}: {in_time:?}"
            );
            let too_late = tauri::async_runtime::block_on(clean(
                &server,
                launch.clone(),
                model.format,
                &short,
                Duration::from_millis(1),
            ));
            assert_eq!(too_late, CleanupOutcome::Fallback(Fallback::Deadline));
            // Dictations of up to three words never reach the model.
            let tiny = PromptInput {
                text: "Vale, nos vemos.",
                ..PromptInput::default()
            };
            assert_eq!(
                tauri::async_runtime::block_on(clean(
                    &server,
                    launch.clone(),
                    model.format,
                    &tiny,
                    DEADLINE
                )),
                CleanupOutcome::Skipped(Skip::Transcript(guard::SkipReason::TooShort))
            );

            latencies.sort();
            let total = latencies.len();
            println!(
                "-- {}: median {} ms, max {} ms, cleaned {cleaned_count}/{total}, benchmark checks {checks_passed}/{total}",
                model.name,
                latencies[total / 2].as_millis(),
                latencies[total - 1].as_millis(),
            );
            assert!(
                cleaned_count * 2 > total,
                "{} cleaned only {cleaned_count} of {total} samples",
                model.name
            );

            server.stop();
            assert!(!server.is_running());
        }
    }
}
