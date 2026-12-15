//! Pieces of a dictation cleaned while it is still being spoken.
//!
//! The speech model transcribes a recording in chunks as the speaker pauses
//! (see `PauseCutter`), and each time it does, the transcript so far is
//! offered here. It is taken through the same steps the dictation takes once
//! the key is released (voice commands, the prompt's context, [`split`]), and
//! each of its pieces is sent to the model at once. Every piece but the last
//! is final (see [`split`]); the last one is final too when the speaker has
//! stopped, or when it was long enough that what they say next starts a
//! piece of its own. When it grows instead, its request is dropped and the
//! longer piece sent.
//!
//! What comes back is only ever a cache. When the key is released the
//! dictation is cleaned from the whole transcript: a piece whose prompt is
//! the same as one cleaned here (same text, language, app, tone, dictionary
//! terms and text before the cursor) takes that reply instead of asking
//! again, a last piece that grew after the speaker paused is cut at that
//! pause when it ends a sentence (see [`WorkAhead::cleaned_head`]), and the
//! rest is cut and cleaned as it would be without this. A request that
//! failed or was late is asked again, so nothing here can lose or change a
//! word, and with nothing cleaned ahead the dictation is cleaned exactly as
//! before.

use super::server::{Launch, LlamaServer};
use super::split::{self, Piece};
use super::{
    clean, dictation_language, guard, piece_inputs, piece_vocabularies, prompt_input,
    CleanupOutcome, ContextSlot, Fallback, PromptFormat, LOAD_WAIT, MAX_DEADLINE,
    MAX_DICTATION_CHARS,
};
use crate::cleanup::apps::AppCategory;
use crate::cleanup::prompt::PromptInput;
use crate::context::DictationContext;
use crate::managers::transcription::PartialTranscript;
use crate::output_rules::{self, Rules};
use crate::settings::{get_settings, CleanupTone};
use log::debug;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::async_runtime::JoinHandle;
use tauri::AppHandle;
use tokio::sync::watch;

/// A piece's prompt, owned, so its request can outlive the transcript it
/// came from.
struct OwnedInput {
    text: String,
    language: Option<String>,
    spoken_languages: Vec<String>,
    app: Option<String>,
    category: Option<AppCategory>,
    tone: Option<CleanupTone>,
    vocabulary: Vec<String>,
    before: Option<String>,
    names: Vec<String>,
}

impl OwnedInput {
    fn new(input: &PromptInput<'_>) -> Self {
        Self {
            text: input.text.to_string(),
            language: input.language.map(str::to_string),
            spoken_languages: input.spoken_languages.to_vec(),
            app: input.app.map(str::to_string),
            category: input.category,
            tone: input.tone,
            vocabulary: input.vocabulary.to_vec(),
            before: input.before.map(str::to_string),
            names: input.names.to_vec(),
        }
    }

    fn input(&self) -> PromptInput<'_> {
        PromptInput {
            text: &self.text,
            language: self.language.as_deref(),
            spoken_languages: &self.spoken_languages,
            app: self.app.as_deref(),
            category: self.category,
            tone: self.tone,
            vocabulary: &self.vocabulary,
            before: self.before.as_deref(),
            names: &self.names,
        }
    }
}

/// What identifies a piece's request: everything its prompt is made of.
fn key(input: &PromptInput<'_>) -> String {
    format!("{input:?}")
}

struct Request {
    /// The piece's text.
    text: String,
    outcome: watch::Receiver<Option<CleanupOutcome>>,
    task: JoinHandle<()>,
}

#[derive(Default)]
struct State {
    closed: bool,
    requests: HashMap<String, Request>,
}

impl State {
    /// Stops and forgets every request whose key is none of `wanted`.
    fn keep_only(&mut self, wanted: &[String]) {
        self.requests.retain(|key, request| {
            let keep = wanted.contains(key);
            if !keep {
                request.task.abort();
            }
            keep
        });
    }
}

/// One recording's pieces cleaned ahead. Made when the recording starts,
/// used once when it ends, and closed then or when it is cancelled.
pub struct WorkAhead {
    app: AppHandle,
    server: Arc<LlamaServer>,
    launch: Launch,
    format: PromptFormat,
    /// The context read for this recording, once it has been read.
    context: Arc<Mutex<ContextSlot>>,
    generation: u64,
    state: Mutex<State>,
}

impl WorkAhead {
    pub(super) fn new(
        app: AppHandle,
        server: Arc<LlamaServer>,
        launch: Launch,
        format: PromptFormat,
        context: Arc<Mutex<ContextSlot>>,
        generation: u64,
    ) -> Self {
        Self {
            app,
            server,
            launch,
            format,
            context,
            generation,
            state: Mutex::new(State::default()),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The context the dictation will be cleaned with: `None` while it is
    /// still being read (nothing is sent before it is known), `Some(None)`
    /// when there is none.
    fn context(&self, use_context: bool) -> Option<Option<DictationContext>> {
        if !use_context {
            return Some(None);
        }
        let slot = self.context.lock().unwrap_or_else(PoisonError::into_inner);
        (slot.generation == self.generation && slot.read_in.is_some()).then(|| slot.context.clone())
    }

    /// The transcript so far: sends each of its pieces to the model, and
    /// drops the requests for pieces that no longer exist (the last piece of
    /// an earlier transcript, which has grown since). Called on the speech
    /// model's thread; returns at once.
    pub fn offer(&self, partial: PartialTranscript) {
        if self.state().closed {
            return;
        }
        let settings = get_settings(&self.app);
        let Some(context) = self.context(settings.cleanup_use_context) else {
            return;
        };
        // What the dictation does with the transcript once the key is up.
        let rules = Rules::new(&settings, context.as_ref(), partial.language.as_deref());
        let spoken = output_rules::dictated(&partial.text, settings.voice_press_enter, &rules).text;
        if spoken.chars().count() > MAX_DICTATION_CHARS {
            return;
        }
        let language = dictation_language(&settings, &spoken, partial.language.as_deref());
        let spoken = super::prepare(
            &spoken,
            &settings,
            super::context_names(context.as_ref()),
            language.as_deref(),
        );
        let input = prompt_input(
            &spoken,
            language.as_deref(),
            context.as_ref(),
            &settings.custom_words,
            &settings.spoken_languages,
        );
        let pieces = split::pieces(&spoken);
        let vocabularies = piece_vocabularies(&pieces, &input);
        let mut inputs = piece_inputs(&input, &pieces, &vocabularies);
        inputs.retain(|piece| guard::skip_reason(piece.text).is_none());

        let mut state = self.state();
        if state.closed {
            return;
        }
        let wanted: Vec<String> = inputs.iter().map(key).collect();
        state.keep_only(&wanted);
        for (key, input) in wanted.into_iter().zip(&inputs) {
            state
                .requests
                .entry(key)
                .or_insert_with(|| self.send(OwnedInput::new(input)));
        }
        debug!(
            "Cleanup ahead: {} of {} pieces sent{}",
            state.requests.len(),
            pieces
                .iter()
                .filter(|piece| matches!(piece, Piece::Text(_)))
                .count(),
            if partial.settled {
                " (the speaker paused)"
            } else {
                ""
            }
        );
    }

    fn send(&self, input: OwnedInput) -> Request {
        let (tx, outcome) = watch::channel(None);
        let text = input.text.clone();
        let server = Arc::clone(&self.server);
        let launch = self.launch.clone();
        let format = self.format;
        let task = tauri::async_runtime::spawn(async move {
            // Nothing waits for it yet, so it gets the longest deadline;
            // the dictation applies its own when it does wait.
            let outcome = tokio::time::timeout(
                LOAD_WAIT + MAX_DEADLINE,
                clean(&server, launch, format, &input.input(), MAX_DEADLINE),
            )
            .await
            .unwrap_or(CleanupOutcome::Fallback(Fallback::Deadline));
            let _ = tx.send(Some(outcome));
        });
        Request {
            text,
            outcome,
            task,
        }
    }

    /// The reply for this piece cleaned ahead, waiting for it up to
    /// `deadline`. `None` when there is none to use: never asked, dropped, or
    /// failed in a way the dictation should try again itself.
    pub(super) async fn take(
        &self,
        input: &PromptInput<'_>,
        deadline: Duration,
    ) -> Option<CleanupOutcome> {
        let mut outcome = self.state().requests.get(&key(input))?.outcome.clone();
        let outcome = match tokio::time::timeout(deadline, outcome.wait_for(Option::is_some)).await
        {
            Ok(Ok(outcome)) => outcome.clone()?,
            // The request was dropped.
            Ok(Err(_)) => return None,
            Err(_) => return Some(CleanupOutcome::Fallback(Fallback::Deadline)),
        };
        match outcome {
            // A reply that may come out differently now is asked for again,
            // as the dictation would have.
            CleanupOutcome::Fallback(
                Fallback::Deadline | Fallback::Server(_) | Fallback::Loading,
            ) => None,
            outcome => Some(outcome),
        }
    }

    /// Stops every request whose prompt is none of `inputs`: once the key is
    /// up, a piece that grew since it was sent can no longer be used, and
    /// left running it would share the server's passes with the pieces the
    /// dictation is waiting for.
    pub(super) fn keep_only(&self, inputs: &[PromptInput<'_>]) {
        let wanted: Vec<String> = inputs.iter().map(key).collect();
        self.state().keep_only(&wanted);
    }

    pub(super) fn has_requests(&self) -> bool {
        !self.state().requests.is_empty()
    }

    /// Whether this piece was sent ahead, with this very prompt.
    pub(super) fn has(&self, input: &PromptInput<'_>) -> bool {
        self.state().requests.contains_key(&key(input))
    }

    /// The longest text cleaned ahead that `piece` starts with, other than
    /// all of it: what the speaker said before their last pause, when the
    /// piece grew after it.
    pub(super) fn cleaned_head(&self, piece: &str) -> Option<usize> {
        self.state()
            .requests
            .values()
            .map(|request| request.text.as_str())
            .filter(|text| text.len() < piece.len() && piece.starts_with(text))
            .map(str::len)
            .max()
    }

    /// Stops every request still running; later offers do nothing.
    pub fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        for (_, request) in state.requests.drain() {
            request.task.abort();
        }
    }
}

impl Drop for WorkAhead {
    fn drop(&mut self) {
        self.close();
    }
}
