//! The local cleanup pass: a small LLM on this Mac that turns a raw
//! transcript into what the speaker would have typed.
//!
//! It removes fillers, punctuates, applies spoken self-corrections and
//! formats spoken lists, knowing which app the text is for and which words
//! the user spells their own way. It never gets to change what was said:
//! the [`guard`] refuses a reply that drifts, and a reply that is not there
//! by its deadline ([`deadline_for`], after at most [`LOAD_WAIT`] for a model
//! still loading) is not waited for. Either way the raw transcript is pasted,
//! so a dictation never fails because of this pass.
//!
//! - [`models`]: the models that can be downloaded, and their files.
//! - [`server`]: the `llama-server` sidecar that runs one.
//! - [`prompt`]: what the model is told.
//! - [`guard`]: which transcripts skip the model, and which replies are kept.
//! - [`split`]: where a dictation is cut to be cleaned in pieces.
//! - [`ahead`]: pieces cleaned while the speaker is still talking.
//! - [`apps`]: which kind of writing an app is for.

pub mod ahead;
pub mod apps;
pub mod cli;
pub mod guard;
pub mod models;
mod names;
pub mod plain;
pub mod prompt;
pub mod server;
pub mod split;
pub mod takeback;

use crate::context::{self, DictationContext};
use crate::managers::model::TransferEvent;
use crate::settings::{get_settings, AppSettings, CleanupModelId};
use anyhow::{anyhow, bail, Result};
use futures_util::future::join_all;
use hf_hub::api::tokio::CancellationToken;
use log::{debug, info, warn};
use models::{CleanupModel, PromptFormat};
use prompt::PromptInput;
use serde::{Deserialize, Serialize};
use server::{Completion, Launch, LlamaServer};
use specta::Type;
use split::Piece;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri_specta::Event;

/// How long a dictation of a sentence waits for its cleanup once the model
/// is loaded: a sentence is cleaned in 0.3 to 1.2 s. Past it the raw
/// transcript is pasted. A longer text gets more (see [`deadline_for`]).
pub const BASE_DEADLINE: Duration = Duration::from_secs(2);

/// What each character of the text adds to [`BASE_DEADLINE`].
const DEADLINE_PER_CHAR: Duration = Duration::from_millis(2);

/// The longest a cleanup is waited for once the model is loaded, however
/// long the text.
pub const MAX_DEADLINE: Duration = Duration::from_secs(12);

/// How long a dictation waits for a model that is still loading, before its
/// own deadline starts. The model is loaded when a recording starts; it
/// takes 1 to 3 s from the disk cache and up to about 7 s from a cold disk,
/// so after an idle unload a short dictation would otherwise end before it.
pub const LOAD_WAIT: Duration = Duration::from_secs(8);

/// Longer dictations are pasted as they are, at once: their pieces would not
/// be cleaned by [`MAX_DEADLINE`]. About 1,000 words.
pub const MAX_DICTATION_CHARS: usize = 6000;

/// The sidecar's file name next to the app's executable: Tauri drops the
/// target triple when it bundles an `externalBin`.
const SIDECAR_NAME: &str = "llama-server";

pub(crate) const MODELS_DIR: &str = "cleanup-models";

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
    /// The model was still loading after [`LOAD_WAIT`].
    Loading,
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
            Self::Fallback(Fallback::Loading) => "fell back: Loading".to_string(),
            Self::Fallback(Fallback::Rejected(rejection)) => format!("fell back: {rejection:?}"),
            Self::Fallback(Fallback::Server(_)) => "fell back: Server".to_string(),
        }
    }
}

/// What a cleanup did with a dictation's pieces: how much of it was ready,
/// or needed no model, when the key came up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PieceStats {
    /// Pieces the cleanup worked on.
    pub pieces: usize,
    /// Pieces whose reply had been asked for while the speaker talked.
    pub ahead: usize,
    /// Pieces the rules cleaned without the model.
    pub by_rules: usize,
    /// How long the dictation waited for the model to load.
    pub load_wait: Duration,
}

/// One dictation's cleanup and how long its stages took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupReport {
    pub outcome: CleanupOutcome,
    pub pieces: PieceStats,
    /// Corrections already made before the model. A skipped, late or
    /// rejected reply must not undo those, or conceal a server error.
    prepared: Option<String>,
    /// How long the Accessibility reads took when the recording started;
    /// `None` when the context was off or not read in time.
    pub context_read: Option<Duration>,
    /// From the transcript arriving to the outcome, the wait for a loading
    /// model included.
    pub elapsed: Duration,
}

impl CleanupReport {
    /// What to paste instead of the original text, and any server error
    /// the caller should surface even when the rules made a correction.
    pub fn into_text_and_error(self) -> (Option<String>, Option<String>) {
        match self.outcome {
            CleanupOutcome::Cleaned(text) => (Some(text), None),
            CleanupOutcome::Fallback(Fallback::Server(error)) => (self.prepared, Some(error)),
            CleanupOutcome::Fallback(_) | CleanupOutcome::Skipped(_) => (self.prepared, None),
        }
    }
}

/// Run only on the local path, before splitting, so the preview, the
/// final pass and its fallback all start from the same words.
fn prepare<'a>(
    text: &'a str,
    settings: &AppSettings,
    screen: &[String],
    language: Option<&str>,
) -> Cow<'a, str> {
    if text.chars().count() > MAX_DICTATION_CHARS {
        return Cow::Borrowed(text);
    }
    let mut said = takeback::without_restated(text);
    if matches!(said, Cow::Owned(_)) {
        debug!("Cleanup: a spoken correction was applied before splitting");
        // A retraction can leave only "A las cinco." and make the
        // entire piece too short for the usual formatting pass.
        if guard::skip_reason(&said) == Some(guard::SkipReason::TooShort) {
            said = Cow::Owned(crate::output_rules::numbers::in_figures(&said, language));
        }
    }
    // A pause the speech model wrote as an ellipsis and a capital would
    // otherwise be where the dictation is cut ("pues... Vamos con eso").
    let closed = crate::output_rules::pauses::close(&said, language);
    if closed != *said {
        said = Cow::Owned(closed);
    }
    match names::restore(&said, settings, screen, language) {
        Cow::Owned(spelled) => Cow::Owned(spelled),
        Cow::Borrowed(_) => said,
    }
}

fn context_names(context: Option<&DictationContext>) -> &[String] {
    context
        .filter(|c| !c.secure_field && !c.excluded)
        .map_or(&[], |c| c.names.as_slice())
}

async fn request(
    server: &Arc<LlamaServer>,
    launch: Launch,
    format: PromptFormat,
    input: &PromptInput<'_>,
    max_tokens: u32,
    slot: Option<usize>,
) -> Result<Completion> {
    let ready = server.ensure_ready(launch).await?;
    match format {
        PromptFormat::Chat => {
            server
                .chat(
                    &ready.endpoint,
                    &prompt::chat_messages(input),
                    max_tokens,
                    slot,
                )
                .await
        }
        PromptFormat::Spokenly => {
            server
                .complete(
                    &ready.endpoint,
                    &prompt::spokenly_prompt(input),
                    max_tokens,
                    slot,
                )
                .await
        }
    }
}

/// Starts the server if it is not running and, for a fresh one, runs the
/// fixed part of the prompt through each of its slots, so a real request only
/// pays for its own last turn. The first slot is primed alone: a dictation
/// that arrives meanwhile finds it ready while the others fill.
///
/// A server already running gets one token through the first slot instead:
/// its GPU buffers stay wired only for a few minutes after their last use,
/// and bringing them back would otherwise cost the dictation's first
/// request a few hundred milliseconds.
pub async fn warm(server: &Arc<LlamaServer>, launch: Launch, format: PromptFormat) -> Result<()> {
    let ready = server.ensure_ready(launch.clone()).await?;
    let started = Instant::now();
    let input = PromptInput {
        text: "Hello, this is a test.",
        language: Some("en"),
        ..PromptInput::default()
    };
    if !ready.fresh {
        request(server, launch, format, &input, 1, Some(0)).await?;
        debug!("Cleanup model warmed up in {:?}", started.elapsed());
        return Ok(());
    }
    request(server, launch.clone(), format, &input, 1, Some(0)).await?;
    debug!("Cleanup prompt cache primed in {:?}", started.elapsed());
    let others = (1..server::SLOTS)
        .map(|slot| request(server, launch.clone(), format, &input, 1, Some(slot)));
    for result in join_all(others).await {
        result?;
    }
    debug!(
        "Cleanup prompt cache primed in all {} slots in {:?}",
        server::SLOTS,
        started.elapsed()
    );
    Ok(())
}

/// Cleans one piece after [`prepare`]. A long dictation goes through
/// [`clean_text`] instead.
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
    // Nothing for the model to mend: the rules alone, and no wait.
    match plain::judged(input) {
        Ok(text) => {
            debug!("Cleanup: nothing to mend, the model was not asked");
            return CleanupOutcome::Cleaned(text);
        }
        // Which sign, never the text.
        Err(sign) => debug!("Cleanup: the model is asked ({sign:?})"),
    }
    let max_tokens = prompt::max_tokens_for(input.text);
    // Dropping the request at the deadline closes its connection, which
    // makes the server stop generating.
    let completion = match tokio::time::timeout(
        deadline,
        request(server, launch, format, input, max_tokens, None),
    )
    .await
    {
        Err(_) => return CleanupOutcome::Fallback(Fallback::Deadline),
        Ok(Err(e)) => return CleanupOutcome::Fallback(Fallback::Server(format!("{e:#}"))),
        Ok(Ok(completion)) => completion,
    };
    let timings = &completion.timings;
    debug!(
        "Cleanup reply: {} prompt tokens ({} cached) in {:.0} ms, {} generated in {:.0} ms ({:.0} tok/s), {} of {} drafted accepted",
        timings.prompt_n.unwrap_or(0) + timings.cache_n.unwrap_or(0),
        timings.cache_n.unwrap_or(0),
        timings.prompt_ms.unwrap_or(0.0),
        timings.predicted_n.unwrap_or(0),
        timings.predicted_ms.unwrap_or(0.0),
        timings.predicted_per_second.unwrap_or(0.0),
        timings.draft_n_accepted.unwrap_or(0),
        timings.draft_n.unwrap_or(0),
    );
    let cleaned = guard::tidy(input.text, &completion.text);
    let cleaned = match input.before {
        Some(before) => guard::strip_repeated_before(before, input.text, &cleaned),
        None => &cleaned,
    };
    let restored = guard::restore_dropped_words(input.text, cleaned);
    if restored.len() != cleaned.len() {
        // That it happened, never the word.
        debug!("Cleanup: a word the model dropped was put back");
    }
    let without = guard::drop_words_for_sounds(input.text, &restored, input.language);
    if without.len() != restored.len() {
        debug!("Cleanup: a word the model wrote for a hesitation sound was dropped");
    }
    let cleaned = &without;
    match guard::rejection(input.text, cleaned, input.vocabulary) {
        Some(rejection) => {
            // Which guard, never the text.
            debug!("Cleanup reply refused: {rejection:?}");
            CleanupOutcome::Fallback(Fallback::Rejected(rejection))
        }
        None => CleanupOutcome::Cleaned(crate::output_rules::cleaned(cleaned, input.language)),
    }
}

/// The language a dictation is cleaned in: the one it was transcribed in,
/// or else the one its text reads as.
pub(crate) fn dictation_language(
    settings: &AppSettings,
    transcript: &str,
    language: Option<&str>,
) -> Option<String> {
    language.map(str::to_string).or_else(|| {
        crate::audio_toolkit::detect_output_language(transcript, &settings.spoken_languages)
    })
}

/// Says in the log where the term came from that sends `piece` to the model
/// as one spelt otherwise: the dictionary of `input`, or the names on
/// screen. Its length, never the term.
fn log_term_source(input: &PromptInput<'_>, piece: &PromptInput<'_>) {
    let Some(term) = plain::term_spelt_otherwise(piece) else {
        return;
    };
    let source = if input.vocabulary.contains(term) {
        "the dictionary"
    } else {
        "the screen"
    };
    debug!(
        "Cleanup: a term of {} letters from {source} may be spelt otherwise",
        term.chars().count()
    );
}

/// For each [`Piece::Text`] of `pieces`, the words worth telling the model
/// about: the terms of `input.vocabulary` (the user's dictionary) it may
/// hold (see [`vocabulary_for`]), then the names seen around the cursor that
/// it may have said and spelled otherwise (see [`names_for`]). A piece is
/// told only about its own words, and never more than the prompt's cap.
fn piece_vocabularies(pieces: &[Piece<'_>], input: &PromptInput<'_>) -> Vec<Vec<String>> {
    pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Text(text) => {
                let mut terms = vocabulary_for(text, input.vocabulary);
                for name in names_for(text, input.names) {
                    if terms.len() == prompt::MAX_VOCABULARY_TERMS {
                        break;
                    }
                    if !names::already_offered(&name, &terms) {
                        terms.push(name);
                    }
                }
                Some(terms)
            }
            Piece::Gap(_) => None,
        })
        .collect()
}

/// The prompt of each [`Piece::Text`] of `pieces`, cut from `input`: its own
/// text and words (`vocabularies`, from [`piece_vocabularies`]), and the
/// text before the cursor for the first piece only, which is the one that
/// continues it.
fn piece_inputs<'a>(
    input: &PromptInput<'a>,
    pieces: &[Piece<'a>],
    vocabularies: &'a [Vec<String>],
) -> Vec<PromptInput<'a>> {
    pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Text(text) => Some(*text),
            Piece::Gap(_) => None,
        })
        .zip(vocabularies)
        .enumerate()
        .map(|(i, (text, vocabulary))| PromptInput {
            text,
            before: input.before.filter(|_| i == 0),
            vocabulary,
            names: &[],
            ..input.clone()
        })
        .collect()
}

/// How long the cleanup of `text` may take once the model is loaded. Two
/// seconds, as for a sentence, plus time for the length: the model writes
/// about 50 tokens a second on one request and about 140 on four at once,
/// and a Spanish word is about 1.3 tokens. 400 words (2,300 characters)
/// were cleaned in 4.5 s on an M4 and get 6.6 s; nothing gets more than
/// [`MAX_DEADLINE`].
pub fn deadline_for(text: &str) -> Duration {
    let chars = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    BASE_DEADLINE
        .saturating_add(DEADLINE_PER_CHAR.saturating_mul(chars))
        .min(MAX_DEADLINE)
}

/// Whether [`clean_text`] would ask the model about `text` at all.
pub fn needs_model(text: &str) -> bool {
    text.chars().count() <= MAX_DICTATION_CHARS
        && split::pieces(text).iter().any(|piece| match piece {
            Piece::Text(text) => guard::skip_reason(text).is_none(),
            Piece::Gap(_) => false,
        })
}

/// Cleans a dictation of any length: cut into pieces (see [`split`]), all
/// cleaned at once by the server's slots, and joined back together.
/// `input.vocabulary` is the user's whole dictionary: each piece is told
/// only the terms it may hold. A piece already cleaned by `ahead` with the
/// same prompt takes that reply.
///
/// The wait is bounded twice. A model still loading (the first dictation
/// after the server went idle) is waited for up to [`LOAD_WAIT`]; then the
/// pieces share one deadline, [`deadline_for`] the whole text. A piece that
/// is skipped, late or refused stays as it was said; when no piece was
/// cleaned the outcome says why the first one was not.
///
/// Works on any text, so a partial transcript can be cleaned the same way.
pub async fn clean_text(
    server: &Arc<LlamaServer>,
    launch: Launch,
    format: PromptFormat,
    input: &PromptInput<'_>,
    ahead: Option<&ahead::WorkAhead>,
) -> CleanupOutcome {
    clean_text_counted(server, launch, format, input, ahead)
        .await
        .0
}

/// [`clean_text`], with what it did with the pieces.
async fn clean_text_counted(
    server: &Arc<LlamaServer>,
    launch: Launch,
    format: PromptFormat,
    input: &PromptInput<'_>,
    ahead: Option<&ahead::WorkAhead>,
) -> (CleanupOutcome, PieceStats) {
    if input.text.chars().count() > MAX_DICTATION_CHARS {
        return (
            CleanupOutcome::Skipped(Skip::Transcript(guard::SkipReason::TooLong)),
            PieceStats::default(),
        );
    }
    let pieces = release_pieces(input, ahead);
    clean_pieces_counted(server, launch, format, input, pieces, ahead).await
}

/// [`clean_text`] with the cut already made: `pieces` joined back together
/// are `input.text`. The benchmark (`--clean-text` on a samples file) cuts a
/// dictation as it would be cut while it is spoken, through this.
pub(crate) async fn clean_pieces(
    server: &Arc<LlamaServer>,
    launch: Launch,
    format: PromptFormat,
    input: &PromptInput<'_>,
    pieces: Vec<Piece<'_>>,
    ahead: Option<&ahead::WorkAhead>,
) -> CleanupOutcome {
    clean_pieces_counted(server, launch, format, input, pieces, ahead)
        .await
        .0
}

async fn clean_pieces_counted(
    server: &Arc<LlamaServer>,
    launch: Launch,
    format: PromptFormat,
    input: &PromptInput<'_>,
    pieces: Vec<Piece<'_>>,
    ahead: Option<&ahead::WorkAhead>,
) -> (CleanupOutcome, PieceStats) {
    let mut stats = PieceStats::default();
    let asked = pieces
        .iter()
        .filter(|piece| matches!(piece, Piece::Text(text) if guard::skip_reason(text).is_none()))
        .count();
    if asked == 0 {
        // Nothing for the model; say why, as one request would.
        let reason = guard::skip_reason(input.text).unwrap_or(guard::SkipReason::TooShort);
        return (CleanupOutcome::Skipped(Skip::Transcript(reason)), stats);
    }
    stats.pieces = asked;

    let vocabularies = piece_vocabularies(&pieces, input);
    let piece_inputs = piece_inputs(input, &pieces, &vocabularies);
    // A dictation with nothing for the model never waits for it to load.
    let judgments: Vec<_> = piece_inputs.iter().map(plain::judged).collect();
    let for_the_model = piece_inputs
        .iter()
        .zip(&judgments)
        .filter(|(piece, result)| result.is_err() && guard::skip_reason(piece.text).is_none())
        .count();
    stats.by_rules = asked.saturating_sub(for_the_model);
    if for_the_model > 0 {
        let waited = Instant::now();
        let ready = tokio::time::timeout(LOAD_WAIT, server.ensure_ready(launch.clone())).await;
        let waited = waited.elapsed();
        if waited > Duration::from_millis(50) {
            debug!("Cleanup waited {waited:?} for the model to load");
            stats.load_wait = waited;
        }
        match ready {
            Err(_) => return (CleanupOutcome::Fallback(Fallback::Loading), stats),
            Ok(Err(e)) => {
                return (
                    CleanupOutcome::Fallback(Fallback::Server(format!("{e:#}"))),
                    stats,
                )
            }
            Ok(Ok(_)) => {}
        }
    }

    let deadline = deadline_for(input.text);
    if pieces.len() > 1 {
        debug!("Cleanup in {} pieces, deadline {deadline:?}", asked);
    }
    if let Some(ahead) = ahead {
        ahead.keep_only(&piece_inputs);
    }
    let ahead_hits = std::sync::atomic::AtomicUsize::new(0);
    let requests = piece_inputs
        .into_iter()
        .zip(judgments)
        .map(|(piece_input, judgment)| {
            let launch = launch.clone();
            let ahead_hits = &ahead_hits;
            async move {
                match judgment {
                    Ok(text) => return CleanupOutcome::Cleaned(text),
                    Err(plain::Sign::TermSpeltOtherwise) => log_term_source(input, &piece_input),
                    Err(_) => {}
                }
                if let Some(ahead) = ahead {
                    if let Some(outcome) = ahead.take(&piece_input, deadline).await {
                        ahead_hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        return outcome;
                    }
                }
                clean(server, launch, format, &piece_input, deadline).await
            }
        });
    let outcomes = join_all(requests).await;
    stats.ahead = ahead_hits.into_inner();
    if ahead.is_some() {
        debug!(
            "Cleanup: {} of {} pieces were cleaned while the speaker talked",
            stats.ahead, asked
        );
    }
    (assemble(&pieces, outcomes), stats)
}

/// The pieces a dictation is cleaned in once the key is up: those cleaned
/// ahead as they were, and the text between them cut into few pieces of
/// similar length ([`split::balanced`]), which keep more context and fit the
/// server's slots. Without `ahead`, every line is cut as [`split::balanced`]
/// cuts it.
fn release_pieces<'a>(input: &PromptInput<'a>, ahead: Option<&ahead::WorkAhead>) -> Vec<Piece<'a>> {
    // With no earlier request there is no split to preserve. In particular
    // don't match the whole dictionary twice for a short dictation.
    match ahead.filter(|ahead| ahead.has_requests()) {
        Some(ahead) => around_cleaned(
            input,
            |piece| ahead.cleaned_head(piece),
            |piece| ahead.has(piece),
        ),
        None => split::balanced(input.text),
    }
}

/// [`release_pieces`] around what was cleaned ahead: `cleaned_head` is
/// [`ahead::WorkAhead::cleaned_head`], `was_cleaned` whether a piece's prompt
/// was sent ahead.
fn around_cleaned<'a>(
    input: &PromptInput<'a>,
    cleaned_head: impl Fn(&str) -> Option<usize>,
    was_cleaned: impl Fn(&PromptInput<'_>) -> bool,
) -> Vec<Piece<'a>> {
    let text = input.text;
    let pieces = with_cleaned_heads(split::pieces(text), cleaned_head);
    let vocabularies = piece_vocabularies(&pieces, input);
    let cleaned_ahead: Vec<bool> = piece_inputs(input, &pieces, &vocabularies)
        .iter()
        .map(&was_cleaned)
        .collect();
    // Where `part`, a slice of `text`, starts in it.
    let offset = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;

    let mut found = Vec::new();
    // The text not cleaned ahead since the last piece that was, and the
    // sentence gap that may separate it from the next piece cleaned ahead.
    let mut run: Option<(usize, usize)> = None;
    let mut gap_after_run: Option<&'a str> = None;
    let flush = |run: &mut Option<(usize, usize)>, found: &mut Vec<Piece<'a>>| {
        if let Some((start, end)) = run.take() {
            found.extend(split::balanced(&text[start..end]));
        }
    };
    let mut texts = 0;
    for piece in pieces {
        match piece {
            Piece::Text(part) => {
                let was_cleaned = cleaned_ahead[texts];
                texts += 1;
                let (start, end) = (offset(part), offset(part) + part.len());
                if was_cleaned {
                    flush(&mut run, &mut found);
                    found.extend(gap_after_run.take().map(Piece::Gap));
                    found.push(piece);
                } else {
                    gap_after_run = None;
                    run = Some((run.map_or(start, |(start, _)| start), end));
                }
            }
            Piece::Gap(gap) if run.is_some() && !gap.contains('\n') => {
                gap_after_run = Some(gap);
            }
            gap => {
                flush(&mut run, &mut found);
                found.extend(gap_after_run.take().map(Piece::Gap));
                found.push(gap);
            }
        }
    }
    flush(&mut run, &mut found);
    found.extend(gap_after_run.map(Piece::Gap));
    found
}

/// `pieces`, with a piece that grew after a part of it was cleaned ahead
/// cut where that part ends, if it ends a sentence: the speaker paused
/// there, and only what they said after is left to clean.
fn with_cleaned_heads<'a>(
    pieces: Vec<Piece<'a>>,
    cleaned_head: impl Fn(&str) -> Option<usize>,
) -> Vec<Piece<'a>> {
    let mut cut = Vec::with_capacity(pieces.len());
    for piece in pieces {
        match piece {
            Piece::Text(text) => {
                match cleaned_head(text).and_then(|head| split::cut_after(text, head)) {
                    Some(parts) => cut.extend(parts),
                    None => cut.push(piece),
                }
            }
            gap => cut.push(gap),
        }
    }
    cut
}

/// Puts the cleaned pieces back together with the gaps between them.
/// `outcomes` holds one outcome per [`Piece::Text`], in order.
fn assemble(pieces: &[Piece<'_>], outcomes: Vec<CleanupOutcome>) -> CleanupOutcome {
    let mut outcomes = outcomes.into_iter();
    let mut text = String::new();
    let mut cleaned_any = false;
    let mut not_cleaned = None;
    let mut previous_raw = "";
    for piece in pieces {
        match *piece {
            Piece::Gap(gap) => {
                if gap.contains('\n') {
                    text.push_str(gap);
                } else if split::ends_in_list_item(&text) {
                    // A list the model made ends the piece; the next
                    // sentence starts below it, as it would in one reply.
                    text.push('\n');
                } else {
                    // A tone that drops the final period would run two
                    // pieces together; give back the one that was said.
                    if text.ends_with(char::is_alphanumeric) {
                        if let Some(end) = previous_raw
                            .trim_end()
                            .chars()
                            .next_back()
                            .filter(|c| ".?!…".contains(*c))
                        {
                            text.push(end);
                        }
                    }
                    text.push_str(gap);
                }
            }
            Piece::Text(raw) => {
                previous_raw = raw;
                match outcomes.next() {
                    Some(CleanupOutcome::Cleaned(cleaned)) => {
                        text.push_str(&cleaned);
                        cleaned_any = true;
                    }
                    other => {
                        text.push_str(raw);
                        if let Some(outcome) = other {
                            not_cleaned.get_or_insert(outcome);
                        }
                    }
                }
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

/// How close a run of transcript words must be to a name seen around the
/// cursor for the name to be offered. Stricter than for the dictionary,
/// which the user chose: the screen holds many names, and a loose match
/// would offer "Martín" for a "Marta" that was said.
const NAMES_MATCH_THRESHOLD: f64 = 0.25;

/// The names of `names` that `transcript` may have said and spelled
/// otherwise. A name it already holds as written needs no help.
pub fn names_for(transcript: &str, names: &[String]) -> Vec<String> {
    let said: Vec<&str> = transcript
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .map(|word| word.trim_matches('.'))
        .collect();
    crate::audio_toolkit::custom_words_in(
        transcript,
        names,
        NAMES_MATCH_THRESHOLD,
        prompt::MAX_VOCABULARY_TERMS,
    )
    .into_iter()
    .filter(|name| names::useful_hint(&said, name))
    .collect()
}

/// What the model is told about one dictation: the app when the context is
/// known, `vocabulary` (see [`vocabulary_for`]) and the names
/// around the cursor (see [`names_for`]).
pub fn prompt_input<'a>(
    transcript: &'a str,
    language: Option<&'a str>,
    context: Option<&'a DictationContext>,
    vocabulary: &'a [String],
    spoken_languages: &'a [String],
) -> PromptInput<'a> {
    let category = context
        .map(|context| apps::category_for(&context.bundle_id, context.window_title.as_deref()));
    PromptInput {
        text: transcript,
        language,
        spoken_languages,
        app: context.map(|context| context.app_name.as_str()),
        category,
        // The tone is written in code on the text to paste
        // (`output_rules::tone`): the model did not hold to it.
        tone: None,
        vocabulary,
        before: context
            .and_then(|context| context.text_before_cursor.as_deref())
            .and_then(context::continuation),
        names: context_names(context),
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
pub(crate) struct ContextSlot {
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
    context: Arc<Mutex<ContextSlot>>,
    /// The current recording's pieces cleaned ahead.
    ahead: Mutex<Option<Arc<ahead::WorkAhead>>>,
}

impl CleanupManager {
    pub fn new(app: &AppHandle) -> Result<Self> {
        let models_dir = crate::portable::app_data_dir(app)
            .map_err(|e| anyhow!("Failed to get app data dir: {e}"))?
            .join(MODELS_DIR);
        // The cleanup model stays loaded as long as the speech model does.
        let settings_app = app.clone();
        let server = LlamaServer::with_idle_limit(move || {
            get_settings(&settings_app)
                .model_unload_timeout
                .idle_limit(crate::memory::is_tight())
                .map(|limit| limit.max(server::IDLE_TIMEOUT))
        })?;
        Ok(Self {
            app: app.clone(),
            server,
            models_dir,
            downloads: Mutex::new(HashMap::new()),
            context: Arc::new(Mutex::new(ContextSlot::default())),
            ahead: Mutex::new(None),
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

    fn ahead(&self) -> MutexGuard<'_, Option<Arc<ahead::WorkAhead>>> {
        self.ahead.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn launch(&self, model: &CleanupModel) -> Result<Launch> {
        let binary = sidecar_path()?;
        Ok(Launch {
            binary,
            model: model.path_in(&self.models_dir),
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
        self.usable_model(settings).is_ok() && needs_model(transcript)
    }

    /// Also invalidate any reader still waiting for Accessibility, so it
    /// cannot put the old context back after a privacy setting changes.
    pub fn discard_context(&self) -> u64 {
        let generation = {
            let mut slot = self.context();
            slot.generation += 1;
            slot.context = None;
            slot.read_in = None;
            slot.generation
        };
        self.discard_work_ahead();
        generation
    }

    /// Call when a recording starts: reads the context and, with
    /// `warm_model`, loads the cleanup model and gets ready to clean pieces
    /// of the dictation while the user is still speaking (see
    /// [`Self::work_ahead`]), so none of it is waited for afterwards.
    /// Returns at once.
    ///
    /// The context is read whether or not the cleanup will run: the rules
    /// that join a dictation to the text before the cursor need it too.
    pub fn on_recording_start(self: &Arc<Self>, warm_model: bool) {
        let generation = self.discard_context();
        let settings = get_settings(&self.app);

        if settings.cleanup_use_context {
            let manager = Arc::clone(self);
            let spawned = std::thread::Builder::new()
                .name("dictation-context".into())
                .spawn(move || {
                    let started = Instant::now();
                    let context = context::capture(&manager.app, true);
                    let read_in = started.elapsed();
                    // What was found, never the text itself.
                    match &context {
                        Some(context) if context.excluded => debug!(
                            "Dictation context: {} ({}), excluded: nothing read",
                            context.app_name,
                            context.bundle_id,
                        ),
                        Some(context) => debug!(
                            "Dictation context: {} ({}), window title {}, {} chars before the cursor{}, {} selected, {} names{}",
                            context.app_name,
                            context.bundle_id,
                            if context.window_title.is_some() { "read" } else { "unknown" },
                            context.text_before_cursor.as_deref().map_or(0, |text| text.chars().count()),
                            if context.at_field_start { " (start of the field)" } else { "" },
                            context.selected_text.as_deref().map_or(0, |text| text.chars().count()),
                            context.names.len(),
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

        if warm_model {
            self.warm_model(&settings);
            if let Ok(model) = self.usable_model(&settings) {
                match self.launch(model) {
                    Ok(launch) => {
                        *self.ahead() = Some(Arc::new(ahead::WorkAhead::new(
                            self.app.clone(),
                            Arc::clone(&self.server),
                            launch,
                            model.format,
                            Arc::clone(&self.context),
                            generation,
                        )))
                    }
                    Err(e) => warn!("Cleanup will not work ahead: {e:#}"),
                }
            }
        }
    }

    /// The recording's pieces cleaned ahead, to offer it the transcript as
    /// it grows. `None` when the cleanup will not run for it.
    pub fn work_ahead(&self) -> Option<Arc<ahead::WorkAhead>> {
        self.ahead().clone()
    }

    /// The recording's pieces cleaned ahead, for its cleanup once it ended.
    /// Takes them: a second call gets nothing.
    pub fn take_work_ahead(&self) -> Option<Arc<ahead::WorkAhead>> {
        self.ahead().take()
    }

    /// Drops whatever was cleaned ahead for the recording: it was cancelled.
    pub fn discard_work_ahead(&self) {
        if let Some(ahead) = self.ahead().take() {
            ahead.close();
        }
    }

    /// The model the cleanup would run with and whether its server has it
    /// loaded right now; `None` when the cleanup is off or has no model.
    pub fn model_state(&self, settings: &AppSettings) -> Option<(&'static str, bool)> {
        let model = self.usable_model(settings).ok()?;
        let loaded = self.server.is_ready_with(&model.path_in(&self.models_dir));
        Some((model.name, loaded))
    }

    /// Loads the cleanup model in the background, when it is enabled and
    /// downloaded. Returns at once.
    pub fn warm_model(self: &Arc<Self>, settings: &AppSettings) {
        let Ok(model) = self.usable_model(settings) else {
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
    /// in, when it had one. `ahead` holds its pieces cleaned while it was
    /// spoken, and is closed once done.
    pub async fn clean_dictation(
        &self,
        settings: &AppSettings,
        transcript: &str,
        language: Option<&str>,
        context: &CapturedContext,
        ahead: Option<&ahead::WorkAhead>,
    ) -> CleanupReport {
        let started = Instant::now();
        let mut prepared = None;
        let (outcome, pieces) = match self.usable_model(settings) {
            Err(skip) => (CleanupOutcome::Skipped(skip), PieceStats::default()),
            Ok(model) => {
                let context = context
                    .context
                    .as_ref()
                    .filter(|_| settings.cleanup_use_context);
                let language = dictation_language(settings, transcript, language);
                let spoken = prepare(
                    transcript,
                    settings,
                    context_names(context),
                    language.as_deref(),
                );
                let input = prompt_input(
                    &spoken,
                    language.as_deref(),
                    context,
                    &settings.custom_words,
                    &settings.spoken_languages,
                );
                let result = self.clean_with_context(model, &input, ahead).await;
                if let Cow::Owned(text) = spoken {
                    prepared = Some(text);
                }
                result
            }
        };
        if let Some(ahead) = ahead {
            ahead.close();
        }
        CleanupReport {
            outcome,
            pieces,
            prepared,
            context_read: context.read_in,
            elapsed: started.elapsed(),
        }
    }

    async fn clean_with_context(
        &self,
        model: &CleanupModel,
        input: &PromptInput<'_>,
        ahead: Option<&ahead::WorkAhead>,
    ) -> (CleanupOutcome, PieceStats) {
        let launch = match self.launch(model) {
            Ok(launch) => launch,
            Err(e) => {
                return (
                    CleanupOutcome::Fallback(Fallback::Server(format!("{e:#}"))),
                    PieceStats::default(),
                )
            }
        };
        let started = Instant::now();
        let (outcome, pieces) =
            clean_text_counted(&self.server, launch, model.format, input, ahead).await;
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
        (outcome, pieces)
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
            text_after_cursor: None,
            selected_text: None,
            at_field_start: false,
            secure_field: false,
            names: vec!["Ainhoa".to_string()],
            excluded: false,
        }
    }

    #[test]
    fn the_context_gives_the_app_its_category_and_its_tone() {
        let vocabulary = vec!["Rumbo".to_string()];
        let context = slack();
        let input = prompt_input("hola a todos", Some("es"), Some(&context), &vocabulary, &[]);
        assert_eq!(input.app, Some("Slack"));
        assert_eq!(input.category, Some(AppCategory::Work));
        assert_eq!(input.tone, None, "the tone is not the model's to write");
        assert_eq!(input.before, Some("Creo que"));
        assert_eq!(input.vocabulary, ["Rumbo".to_string()]);
        assert_eq!(input.language, Some("es"));
    }

    #[test]
    fn a_name_seen_around_the_cursor_reaches_only_the_piece_that_said_it() {
        let names: Vec<String> = ["Ainhoa", "Londres", "García", "GitHub", "Martín"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        let dictionary = vec!["Plumify".to_string()];
        let text = "Le he pasado a aina hoa el informe de plumi fai. Mañana lo subo a git hub y se lo mando a Marta.";
        let input = PromptInput {
            text,
            vocabulary: &dictionary,
            names: &names,
            ..PromptInput::default()
        };
        let cut = text.find(". ").expect("two sentences") + 1;
        let pieces = [
            Piece::Text(&text[..cut]),
            Piece::Gap(" "),
            Piece::Text(&text[cut + 1..]),
        ];
        let vocabularies = piece_vocabularies(&pieces, &input);
        // The dictionary first; a name said as it is written needs no help,
        // and "Marta" does not bring "Martín".
        assert_eq!(
            vocabularies[0],
            ["Plumify".to_string(), "Ainhoa".to_string()]
        );
        assert_eq!(vocabularies[1], ["GitHub".to_string()]);
        let inputs = piece_inputs(&input, &pieces, &vocabularies);
        assert!(inputs.iter().all(|input| input.names.is_empty()));
    }

    #[test]
    fn names_already_written_as_said_are_not_offered() {
        let names = vec!["Londres".to_string(), "Ainhoa".to_string()];
        assert!(names_for("Vamos a abrir una oficina en Londres.", &names).is_empty());
        assert!(names_for("Nos vemos mañana a las diez.", &names).is_empty());
        assert_eq!(
            names_for("Elena viene mañana.", &["Helena".into()]),
            ["Helena"]
        );
        let names = ["Customer".into(), "Bruna".into(), "Maialen".into()];
        assert!(names_for("The customer spoke to Bruno.", &names).is_empty());
        assert!(names_for("Invita a Gabriel.", &["Gabriela".into()]).is_empty());
        assert!(names_for("Please invite Stanley.", &["Stanly".into()]).is_empty());
        assert_eq!(
            names_for("El informe era para maialene.", &names),
            ["Maialen"]
        );
    }

    #[test]
    fn a_screen_hint_never_displaces_a_dictionary_name_at_the_start() {
        let input = PromptInput {
            text: "Elena viene mañana.",
            vocabulary: &["Elena".into()],
            names: &["Helena".into()],
            ..PromptInput::default()
        };
        let terms = piece_vocabularies(&[Piece::Text(input.text)], &input);
        assert_eq!(terms[0], ["Elena"]);
    }

    #[test]
    fn a_private_field_cannot_supply_a_spelling() {
        let mut context = slack();
        context.secure_field = true;
        assert!(context_names(Some(&context)).is_empty());
        context.secure_field = false;
        context.excluded = true;
        assert!(context_names(Some(&context)).is_empty());
    }

    #[test]
    fn the_context_names_reach_the_prompt_input() {
        let context = slack();
        let input = prompt_input("hola a todos", None, Some(&context), &[], &[]);
        assert_eq!(input.names, ["Ainhoa".to_string()]);
        assert!(prompt_input("hola", None, None, &[], &[]).names.is_empty());
    }

    #[test]
    fn without_context_only_the_vocabulary_is_passed() {
        let vocabulary = vec!["Rumbo".to_string()];
        let input = prompt_input("hola a todos", None, None, &vocabulary, &[]);
        assert_eq!(input.app, None);
        assert_eq!(input.category, None);
        assert_eq!(input.tone, None);
        assert_eq!(input.before, None);
        assert_eq!(input.vocabulary, ["Rumbo".to_string()]);
    }

    #[test]
    fn text_before_a_finished_sentence_is_not_passed() {
        let mut context = slack();
        context.text_before_cursor = Some("Nos vemos mañana.".to_string());
        let input = prompt_input("hola a todos", None, Some(&context), &[], &[]);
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
    fn each_piece_is_told_only_its_own_terms_and_only_the_first_what_is_before() {
        let dictionary = vec!["Supabase".to_string(), "Plumify".to_string()];
        let text = "Hoy he subido la migración a supa base y la he probado con calma en local. Mañana se lo enseño al equipo de plumi fai para que lo revisen.";
        let input = PromptInput {
            text,
            language: Some("es"),
            vocabulary: &dictionary,
            before: Some("Hola"),
            ..PromptInput::default()
        };
        let pieces = [
            Piece::Text(&text[..75]),
            Piece::Gap(" "),
            Piece::Text(&text[76..]),
        ];
        let vocabularies = piece_vocabularies(&pieces, &input);
        let inputs = piece_inputs(&input, &pieces, &vocabularies);
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[0].vocabulary, ["Supabase".to_string()]);
        assert_eq!(inputs[1].vocabulary, ["Plumify".to_string()]);
        assert_eq!(inputs[0].before, Some("Hola"));
        assert_eq!(inputs[1].before, None);
        assert!(inputs.iter().all(|input| input.language == Some("es")));
    }

    #[test]
    fn after_the_release_what_was_not_cleaned_ahead_is_cut_into_few_pieces() {
        let sentence = |n: usize| {
            let mut words = vec!["palabra"; n];
            words[0] = "Esta";
            format!("{}.", words.join(" "))
        };
        // Four pieces of 30 words as it was spoken.
        let text = [sentence(30), sentence(31), sentence(32), sentence(33)].join(" ");
        let input = PromptInput {
            text: &text,
            ..PromptInput::default()
        };
        let sizes = |pieces: &[Piece]| -> Vec<usize> {
            pieces
                .iter()
                .filter_map(|piece| match piece {
                    Piece::Text(text) => Some(text.split_whitespace().count()),
                    Piece::Gap(_) => None,
                })
                .collect()
        };
        let joined = |pieces: &[Piece]| -> String {
            pieces
                .iter()
                .map(|piece| match piece {
                    Piece::Text(text) | Piece::Gap(text) => *text,
                })
                .collect()
        };
        // Nothing cleaned ahead: as without working ahead.
        assert_eq!(
            around_cleaned(&input, |_| None, |_| false),
            split::balanced(&text)
        );
        // The first two were: the other two are one piece.
        let cleaned = [sentence(30), sentence(31)];
        let found = around_cleaned(
            &input,
            |_| None,
            |piece| cleaned.iter().any(|text| text == piece.text),
        );
        assert_eq!(joined(&found), text);
        assert_eq!(sizes(&found), [30, 31, 65]);
        // The middle two were.
        let cleaned = [sentence(31), sentence(32)];
        let found = around_cleaned(
            &input,
            |_| None,
            |piece| cleaned.iter().any(|text| text == piece.text),
        );
        assert_eq!(joined(&found), text);
        assert_eq!(sizes(&found), [30, 31, 32, 33]);
    }

    fn cleaned(text: &str) -> CleanupOutcome {
        CleanupOutcome::Cleaned(text.to_string())
    }

    #[test]
    fn cleaned_pieces_are_joined_with_the_gaps_that_were_said() {
        let pieces = [
            Piece::Text("eh hola marta"),
            Piece::Gap("\n"),
            Piece::Text("o sea te escribo"),
        ];
        assert_eq!(
            assemble(
                &pieces,
                vec![cleaned("Hola, Marta."), cleaned("Te escribo.")]
            ),
            cleaned("Hola, Marta.\nTe escribo.")
        );
    }

    #[test]
    fn a_retracted_time_still_gets_figures_when_only_three_words_remain() {
        let settings = crate::settings::get_default_settings();
        let text = prepare(
            "A las cuatro, perdón, a las cinco.",
            &settings,
            &[],
            Some("es"),
        );
        assert_eq!(text, "A las 5.");
        assert!(!needs_model(&text));
    }

    #[test]
    fn a_late_or_rejected_reply_does_not_undo_the_speakers_correction() {
        let settings = crate::settings::get_default_settings();
        let text = prepare(
            "He quedado con Jose el lunes, digo, el viernes.",
            &settings,
            &["José".to_string()],
            Some("es"),
        );
        let report = |outcome| CleanupReport {
            outcome,
            pieces: PieceStats::default(),
            prepared: Some(text.to_string()),
            context_read: None,
            elapsed: Duration::ZERO,
        };
        let corrected = Some("He quedado con José el viernes.".to_string());
        for reason in [
            Fallback::Deadline,
            Fallback::Loading,
            Fallback::Rejected(guard::Rejection::Invented),
        ] {
            assert_eq!(
                report(CleanupOutcome::Fallback(reason)).into_text_and_error(),
                (corrected.clone(), None)
            );
        }
        let down = CleanupOutcome::Fallback(Fallback::Server("offline".to_string()));
        assert_eq!(
            report(down).into_text_and_error(),
            (corrected, Some("offline".to_string()))
        );
    }

    #[test]
    fn a_piece_not_cleaned_stays_as_it_was_said() {
        let pieces = [
            Piece::Text("Eh, mañana voy."),
            Piece::Gap(" "),
            Piece::Text("Cuánto cuesta el billete."),
        ];
        // The second reply answered the question and the guard refused it.
        let outcome = assemble(
            &pieces,
            vec![
                cleaned("Mañana voy."),
                CleanupOutcome::Fallback(Fallback::Rejected(guard::Rejection::Drift)),
            ],
        );
        assert_eq!(outcome, cleaned("Mañana voy. Cuánto cuesta el billete."));
    }

    #[test]
    fn with_no_piece_cleaned_the_first_reason_is_given() {
        let pieces = [
            Piece::Text("uno dos tres cuatro"),
            Piece::Gap(" "),
            Piece::Text("cinco seis siete ocho"),
        ];
        assert_eq!(
            assemble(
                &pieces,
                vec![
                    CleanupOutcome::Fallback(Fallback::Deadline),
                    CleanupOutcome::Fallback(Fallback::Rejected(guard::Rejection::Drift)),
                ],
            ),
            CleanupOutcome::Fallback(Fallback::Deadline)
        );
    }

    #[test]
    fn a_sentence_after_a_list_starts_on_its_own_line() {
        let pieces = [
            Piece::Text("hay que comprar primero pan segundo leche."),
            Piece::Gap(" "),
            Piece::Text("Y luego vamos a casa."),
        ];
        assert_eq!(
            assemble(
                &pieces,
                vec![
                    cleaned("Hay que comprar:\n1. Pan\n2. Leche"),
                    cleaned("Luego vamos a casa."),
                ],
            ),
            cleaned("Hay que comprar:\n1. Pan\n2. Leche\nLuego vamos a casa.")
        );
    }

    #[test]
    fn a_dropped_final_period_is_given_back_between_pieces() {
        let pieces = [
            Piece::Text("Vale, nos vemos luego."),
            Piece::Gap(" "),
            Piece::Text("Y trae la cena, eh."),
        ];
        assert_eq!(
            assemble(
                &pieces,
                vec![cleaned("vale, nos vemos luego"), cleaned("y trae la cena")],
            ),
            cleaned("vale, nos vemos luego. y trae la cena")
        );
    }

    #[test]
    fn the_deadline_grows_with_the_text_up_to_a_limit() {
        assert_eq!(deadline_for(""), BASE_DEADLINE);
        // A sentence keeps about the deadline it always had.
        assert!(deadline_for(&"a".repeat(100)) <= Duration::from_millis(2200));
        // 400 words.
        assert_eq!(deadline_for(&"a".repeat(2300)), Duration::from_millis(6600));
        assert_eq!(deadline_for(&"a".repeat(100_000)), MAX_DEADLINE);
    }

    #[test]
    fn only_dictations_with_something_to_clean_need_the_model() {
        assert!(needs_model("Eh, bueno, pues nos vemos mañana."));
        assert!(!needs_model("Vale.\nNos vemos."));
        assert!(needs_model("Vale.\nEh, nos vemos mañana a las diez."));
        assert!(!needs_model(
            &"palabra ".repeat(MAX_DICTATION_CHARS / 8 + 1)
        ));
    }

    #[test]
    fn short_ids_and_exact_learned_names_need_no_running_model() {
        let server = LlamaServer::new().expect("a server handle");
        let settings = AppSettings {
            custom_words: vec!["macOS".into()],
            learned_words: vec!["macOS".into()],
            spoken_languages: vec!["es".into(), "en".into()],
            ..Default::default()
        };
        for (text, language, expected) in [
            ("Mi NIF es 12.345.678 Z.", None, "Mi NIF es 12.345.678 Z."),
            (
                "I updated Mac OS this morning.",
                Some("en"),
                "I updated macOS this morning.",
            ),
        ] {
            let rules = crate::output_rules::Rules::new(&settings, None, language);
            let spoken = crate::output_rules::dictated(text, false, &rules);
            let input = prompt_input(
                &spoken.text,
                language,
                None,
                &settings.custom_words,
                &settings.spoken_languages,
            );
            let launch = Launch {
                binary: PathBuf::from("/nonexistent/llama-server"),
                model: PathBuf::from("/nonexistent/model.gguf"),
            };
            assert_eq!(
                tauri::async_runtime::block_on(clean_text(
                    &server,
                    launch,
                    PromptFormat::Chat,
                    &input,
                    None,
                )),
                CleanupOutcome::Cleaned(expected.into())
            );
        }
        assert!(!server.is_running());
    }

    #[test]
    fn a_server_that_cannot_start_leaves_the_transcript_as_it_was() {
        let server = LlamaServer::new().expect("a server handle");
        let launch = Launch {
            binary: PathBuf::from("/nonexistent/llama-server"),
            model: PathBuf::from("/nonexistent/model.gguf"),
        };
        let input = PromptInput {
            text: "Eh, bueno, nos vemos mañana a las diez en la oficina.",
            ..PromptInput::default()
        };
        let outcome = tauri::async_runtime::block_on(clean_text(
            &server,
            launch,
            PromptFormat::Chat,
            &input,
            None,
        ));
        assert!(
            matches!(outcome, CleanupOutcome::Fallback(Fallback::Server(_))),
            "{outcome:?}"
        );
    }

    #[test]
    fn a_dictation_too_long_to_clean_in_time_is_not_waited_for() {
        let server = LlamaServer::new().expect("a server handle");
        let launch = Launch {
            binary: PathBuf::from("/nonexistent/llama-server"),
            model: PathBuf::from("/nonexistent/model.gguf"),
        };
        let text = "Esta es una frase de prueba. ".repeat(MAX_DICTATION_CHARS / 20);
        let input = PromptInput {
            text: &text,
            ..PromptInput::default()
        };
        assert_eq!(
            tauri::async_runtime::block_on(clean_text(
                &server,
                launch,
                PromptFormat::Chat,
                &input,
                None
            )),
            CleanupOutcome::Skipped(Skip::Transcript(guard::SkipReason::TooLong))
        );
        // Nothing was started for it.
        assert!(!server.is_running());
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
            CleanupOutcome::Fallback(Fallback::Loading).summary(),
            "fell back: Loading"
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
    /// order, and `split`.) Same needs as the test below.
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
                "Hola Marta.\nTe escribo para confirmar la reunión de mañana a las 10.",
            ),
            (
                "es",
                "Hola Marta, nueva línea, te escribo para confirmar la reunión de mañana a las diez.",
                "Hola Marta\nTe escribo para confirmar la reunión de mañana a las 10.",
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
                "Te veo mañana a las 10 en la oficina.",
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
            let dictated = output_rules::dictated(transcript, true, &rules);
            assert_eq!(dictated.press_enter, transcript.ends_with("Pulsa enter."));
            let prepared = prepare(&dictated.text, &settings, &[], Some(language));
            let spoken = prepared.as_ref();
            let input = PromptInput {
                text: spoken,
                language: Some(language),
                ..PromptInput::default()
            };
            // With the real deadline: the lines are cleaned at once.
            let outcome = tauri::async_runtime::block_on(clean_text(
                &server,
                launch.clone(),
                model.format,
                &input,
                None,
            ));
            let cleaned = match &outcome {
                CleanupOutcome::Cleaned(cleaned) => cleaned.as_str(),
                _ => spoken,
            };
            let pasted = output_rules::rewrite(cleaned, &dictated.text, &rules);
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

    /// Long dictations and one of five lines, through the voice commands,
    /// the cleanup with its real deadlines and the output rules, as a
    /// dictation runs them. Each must come back cleaned in time, fillers and
    /// corrected words gone, nothing dropped. Same needs as the test below.
    ///
    ///     cargo test --lib cleanup::tests::real_model_cleans_long -- --ignored --nocapture
    #[test]
    #[ignore = "needs the sidecar binary and the model files"]
    fn real_model_cleans_long_dictations() {
        use crate::output_rules::{self, Rules};
        use crate::settings::CleanupModelId;
        use serde_json::Value;

        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let binary = manifest.join("binaries/llama-server-aarch64-apple-darwin");
        assert!(binary.is_file(), "{} is missing", binary.display());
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
        };
        assert!(model.is_downloaded_in(&models_dir));
        let samples: Vec<Value> = serde_json::from_str(
            &std::fs::read_to_string(manifest.join("../bench/cleanup/long-samples.json"))
                .expect("bench/cleanup/long-samples.json"),
        )
        .expect("samples parse");

        let server = LlamaServer::new().expect("a server handle");
        tauri::async_runtime::block_on(warm(&server, launch.clone(), model.format))
            .expect("the server starts and warms up");
        let settings = get_default_settings();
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
        let strings = |sample: &Value, key: &str| -> Vec<String> {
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

        let mut failed = Vec::new();
        for sample in &samples {
            let id = sample["id"].as_str().expect("id");
            let language = sample["lang"].as_str();
            let rules = Rules::new(&settings, None, language);
            let spoken =
                output_rules::dictated(sample["text"].as_str().expect("text"), true, &rules).text;
            let prepared = prepare(&spoken, &settings, &[], language);
            let input = PromptInput {
                text: &prepared,
                language,
                ..PromptInput::default()
            };
            let started = Instant::now();
            let outcome = tauri::async_runtime::block_on(clean_text(
                &server,
                launch.clone(),
                model.format,
                &input,
                None,
            ));
            let took = started.elapsed();
            let cleaned = match &outcome {
                CleanupOutcome::Cleaned(cleaned) => cleaned.as_str(),
                _ => spoken.as_str(),
            };
            let pasted = output_rules::rewrite(cleaned, &spoken, &rules);
            let missing: Vec<String> = strings(sample, "must_contain")
                .into_iter()
                .filter(|needle| !needle.split('|').any(|alt| has(&pasted, alt)))
                .collect();
            let forbidden: Vec<String> = strings(sample, "must_not_contain")
                .into_iter()
                .filter(|needle| has(&pasted, needle))
                .collect();
            let lines_ok = sample["lines"]
                .as_u64()
                .is_none_or(|lines| pasted.lines().count() as u64 == lines);
            let ok = matches!(outcome, CleanupOutcome::Cleaned(_))
                && missing.is_empty()
                && forbidden.is_empty()
                && lines_ok;
            println!(
                "{} {id}: {} in {} ms (deadline {:?}){}{}\n{pasted}\n",
                if ok { "ok  " } else { "FAIL" },
                outcome.summary(),
                took.as_millis(),
                deadline_for(&spoken),
                if missing.is_empty() {
                    String::new()
                } else {
                    format!(" missing={missing:?}")
                },
                if forbidden.is_empty() {
                    String::new()
                } else {
                    format!(" forbidden={forbidden:?}")
                },
            );
            if !ok {
                failed.push(id.to_string());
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
                    names: &[],
                    spoken_languages: &[],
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
                BASE_DEADLINE,
            ));
            assert!(
                matches!(in_time, CleanupOutcome::Cleaned(_)),
                "a short dictation was not cleaned within {BASE_DEADLINE:?}: {in_time:?}"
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
                    BASE_DEADLINE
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
