//! Long-form chunking: long audio is decoded in chunks cut at pauses, because
//! most models' accuracy degrades past 30-40 s of audio in one run.
//!
//! Cuts come from per-frame voice activity probabilities. Every duration here
//! is in samples of 16 kHz audio, never in frames, so any detector's frame size
//! works with the same rules. The thresholds are Silero's.
//!
//! Ported from pi-voice's `chunking.ts`. The cut plan is the same; the Rust
//! version returns chunks for the caller to decode rather than decoding them.

use std::ops::Range;

use anyhow::Result;
use log::{debug, warn};
use once_cell::sync::Lazy;
use regex::Regex;

use super::constants;
use super::vad::SpeechScorer;

const RATE: usize = constants::WHISPER_SAMPLE_RATE as usize;

const TARGET_SECONDS: f64 = 30.0;
/// Audio up to this many samples is decoded in one piece; longer audio is cut.
const MAX_CHUNK_SAMPLES: usize = 40 * RATE;
const MIN_CHUNK_SAMPLES: usize = 5 * RATE;
/// Live, a cut is only final once this much audio past its window is scored:
/// then no cut it allows can leave a short rest, so live cuts match the plan
/// for the whole clip.
const LOOKAHEAD_SAMPLES: usize = MIN_CHUNK_SAMPLES;

// Silero's `get_speech_timestamps` defaults, as `VadSession::run` applies them.
const THRESHOLD: f32 = 0.5;
const NEG_THRESHOLD: f32 = THRESHOLD - 0.15;
const MIN_SPEECH_SAMPLES: usize = 250 * RATE / 1000;
const MIN_SILENCE_SAMPLES: usize = 100 * RATE / 1000;
const SPEECH_PAD_SAMPLES: usize = 30 * RATE / 1000;

/// Speech segments, in samples, from per-frame speech probabilities: Silero's
/// `get_speech_timestamps` without a maximum speech length. `samples` is the
/// length of the audio the probabilities score.
fn speech_segments(probs: &[f32], frame_samples: usize, samples: usize) -> Vec<Range<usize>> {
    let mut segments: Vec<Range<usize>> = Vec::new();
    let mut triggered = false;
    let mut start = 0;
    let mut temp_end: Option<usize> = None;
    for (i, &prob) in probs.iter().enumerate() {
        let at = i * frame_samples;
        if prob >= THRESHOLD {
            temp_end = None;
            if !triggered {
                triggered = true;
                start = at;
            }
            continue;
        }
        if prob < NEG_THRESHOLD && triggered {
            let end = *temp_end.get_or_insert(at);
            if at - end < MIN_SILENCE_SAMPLES {
                continue;
            }
            if end - start > MIN_SPEECH_SAMPLES {
                segments.push(start..end);
            }
            triggered = false;
            temp_end = None;
        }
    }
    if triggered && samples.saturating_sub(start) > MIN_SPEECH_SAMPLES {
        segments.push(start..samples);
    }

    for i in 0..segments.len() {
        if i == 0 {
            segments[0].start = segments[0].start.saturating_sub(SPEECH_PAD_SAMPLES);
        }
        if i + 1 == segments.len() {
            segments[i].end = (segments[i].end + SPEECH_PAD_SAMPLES).min(samples);
            continue;
        }
        let silence = segments[i + 1].start - segments[i].end;
        let pad = if silence < 2 * SPEECH_PAD_SAMPLES {
            silence / 2
        } else {
            SPEECH_PAD_SAMPLES
        };
        segments[i].end = (segments[i].end + pad).min(samples);
        segments[i + 1].start = segments[i + 1].start.saturating_sub(pad);
    }
    segments
}

/// A place a chunk may end: the middle of a pause.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CutCandidate {
    cut: usize,
    gap_seconds: f64,
}

/// One candidate in the middle of each pause, lead-in and tail included.
fn cut_candidates(segments: &[Range<usize>], samples: usize) -> Vec<CutCandidate> {
    let mut candidates = Vec::new();
    let mut silence_start = 0;
    for segment in segments
        .iter()
        .cloned()
        .chain(std::iter::once(samples..samples))
    {
        if segment.start > silence_start {
            candidates.push(CutCandidate {
                cut: (silence_start + segment.start) / 2,
                gap_seconds: (segment.start - silence_start) as f64 / RATE as f64,
            });
        }
        silence_start = silence_start.max(segment.end);
    }
    candidates
}

/// Greedy, left to right from `from`: each cut is the best-scoring pause
/// 5-40 s after the previous one, preferring long pauses near 30 s and ones
/// that leave at least 5 s after them. With no pause, it is a hard cut at 40 s,
/// or halfway when that would leave under 5 s. Audio of 40 s or less is never
/// cut. `candidates` must be in order.
fn plan_cuts(candidates: &[CutCandidate], samples: usize, from: usize) -> Vec<usize> {
    let mut cuts = Vec::new();
    let mut start = from;
    // Each window starts after the last, so earlier candidates never return.
    let mut first = 0;
    while samples - start > MAX_CHUNK_SAMPLES {
        while first < candidates.len() && candidates[first].cut < start + MIN_CHUNK_SAMPLES {
            first += 1;
        }
        // A pause that leaves under 5 s is only used when no other pause will do.
        let mut best: Option<(usize, f64)> = None;
        let mut fallback: Option<(usize, f64)> = None;
        for candidate in candidates[first..]
            .iter()
            .take_while(|candidate| candidate.cut <= start + MAX_CHUNK_SAMPLES)
        {
            let position = (candidate.cut - start) as f64 / RATE as f64;
            let off_target = if position > TARGET_SECONDS {
                0.1 * (position - TARGET_SECONDS)
            } else {
                0.05 * (TARGET_SECONDS - position)
            };
            let score = candidate.gap_seconds.min(1.0) - off_target;
            if samples - candidate.cut >= MIN_CHUNK_SAMPLES
                && best.is_none_or(|(_, best)| score > best)
            {
                best = Some((candidate.cut, score));
            }
            if fallback.is_none_or(|(_, fallback)| score > fallback) {
                fallback = Some((candidate.cut, score));
            }
        }
        let hard_cut = if samples - start < MAX_CHUNK_SAMPLES + MIN_CHUNK_SAMPLES {
            start + (samples - start) / 2
        } else {
            start + MAX_CHUNK_SAMPLES
        };
        start = best.or(fallback).map_or(hard_cut, |(cut, _)| cut);
        cuts.push(start);
    }
    cuts
}

/// Makes a fresh scorer for one clip.
pub type MakeScorer = Box<dyn Fn() -> Result<Box<dyn SpeechScorer>> + Send>;

/// Cuts audio into chunks at pauses as it arrives, and hands each back once
/// its cut is certain, so it can be decoded while the user is still
/// speaking. Pushed all at once, a clip is cut exactly as it is live: the
/// same scores and the same plan.
///
/// If the audio can't be scored (the VAD fails to load or to run), nothing
/// more is cut and the rest is one chunk: chunking only places cuts, so the
/// audio is still decoded, as it would be without chunking.
pub struct Chunker {
    make_scorer: MakeScorer,
    /// Made the first time audio has to be scored, so a clip short enough to
    /// be one chunk never loads a VAD.
    scorer: Option<Box<dyn SpeechScorer>>,
    /// The scorer's frame size, once it is made.
    frame_samples: usize,
    /// Set when scoring fails: no more cuts.
    uncut: bool,
    /// Audio from `start` on; everything before it is already in a chunk.
    pending: Vec<f32>,
    /// One speech probability per whole frame from the beginning. Audio is
    /// only scored once a cut has to be planned, so a clip short enough to
    /// be one chunk is never scored.
    probs: Vec<f32>,
    start: usize,
    len: usize,
}

impl Chunker {
    /// `make_scorer` must make a fresh scorer: scores carry on from what it
    /// saw before.
    pub fn new(make_scorer: MakeScorer) -> Self {
        Self {
            make_scorer,
            scorer: None,
            frame_samples: 0,
            uncut: false,
            pending: Vec::new(),
            probs: Vec::new(),
            start: 0,
            len: 0,
        }
    }

    /// Samples pushed so far, chunked or not. A caller checks this against
    /// the whole recording before trusting the chunks.
    pub fn samples(&self) -> usize {
        self.len
    }

    /// Adds audio. Returns the chunks whose cuts this made certain, in order.
    /// A whole clip pushed at once is moved in, not copied.
    pub fn push(&mut self, pcm: impl Into<Vec<f32>>) -> Vec<Vec<f32>> {
        let pcm = pcm.into();
        self.len += pcm.len();
        if self.pending.is_empty() {
            self.pending = pcm;
        } else {
            self.pending.extend_from_slice(&pcm);
        }
        if self.uncut || self.len - self.start <= MAX_CHUNK_SAMPLES + LOOKAHEAD_SAMPLES {
            return Vec::new();
        }
        // Plan over whole frames only; a partial one waits for the rest.
        let scored = match self.score(false) {
            Ok(scored) => scored,
            Err(e) => {
                self.stop_cutting(e);
                return Vec::new();
            }
        };
        let segments = speech_segments(&self.probs, self.frame_samples, scored);
        // A pause still open at the end moves its midpoint as it grows: wait
        // for speech.
        if segments.last().map(|segment| segment.end) != Some(scored) {
            return Vec::new();
        }
        // One plan, committed while each cut's whole window plus the lookahead
        // is scored.
        let cuts = plan_cuts(&cut_candidates(&segments, scored), scored, self.start);
        let mut chunks = Vec::new();
        for cut in cuts {
            if scored - self.start <= MAX_CHUNK_SAMPLES + LOOKAHEAD_SAMPLES {
                break;
            }
            chunks.push(self.take_until(cut));
        }
        chunks
    }

    /// Cuts what is left and returns the remaining chunks, in order. Nothing
    /// more is pushed after.
    pub fn finish(&mut self) -> Vec<Vec<f32>> {
        let mut chunks = Vec::new();
        if !self.uncut && self.len - self.start > MAX_CHUNK_SAMPLES {
            match self.score(true) {
                Ok(_) => {
                    let segments = speech_segments(&self.probs, self.frame_samples, self.len);
                    let cuts =
                        plan_cuts(&cut_candidates(&segments, self.len), self.len, self.start);
                    for cut in cuts {
                        chunks.push(self.take_until(cut));
                    }
                }
                Err(e) => self.stop_cutting(e),
            }
        }
        if self.len > self.start {
            chunks.push(self.take_until(self.len));
        }
        chunks
    }

    /// Scores every frame not yet scored, making the scorer first if this is
    /// the first time: whole frames only, or with `pad_last` the partial last
    /// frame too, zero padded. Returns how many samples are scored.
    fn score(&mut self, pad_last: bool) -> Result<usize> {
        if self.scorer.is_none() {
            // Nothing is cut before the first score, so a fresh scorer starts
            // at the first sample, as it must.
            debug_assert!(self.start == 0 && self.probs.is_empty());
            let scorer = (self.make_scorer)()?;
            self.frame_samples = scorer.frame_samples();
            assert!(self.frame_samples > 0, "VAD frame size must be non-zero");
            self.scorer = Some(scorer);
        }
        let scorer = self.scorer.as_mut().expect("the scorer was made above");
        let frame = self.frame_samples;
        let scored = self.probs.len() * frame;
        // Cuts only fall in scored audio, so its unscored rest is pending.
        let from = scored - self.start;
        let whole = (self.len - scored) / frame * frame;
        if whole > 0 {
            self.probs
                .extend(scorer.score(&self.pending[from..from + whole])?);
        }
        if pad_last && self.len > scored + whole {
            let mut tail = self.pending[from + whole..].to_vec();
            tail.resize(frame, 0.0);
            self.probs.extend(scorer.score(&tail)?);
            return Ok(self.len);
        }
        Ok(scored + whole)
    }

    /// Scoring failed: nothing more is cut, so the rest is one chunk.
    fn stop_cutting(&mut self, e: anyhow::Error) {
        warn!(
            "Voice activity detection failed at {:.1}s; decoding the rest in one piece: {:#}",
            seconds(self.len),
            e
        );
        self.uncut = true;
    }

    fn take_until(&mut self, cut: usize) -> Vec<f32> {
        debug!(
            "Long-form chunk: {:.1}-{:.1}s",
            seconds(self.start),
            seconds(cut)
        );
        let chunk = self.pending.drain(..cut - self.start).collect();
        self.start = cut;
        chunk
    }
}

/// The shortest chunk a long pause closes: a short sentence.
const MIN_LONG_PAUSE_CHUNK_SAMPLES: usize = RATE;

/// A live chunk may be cut at a pause in its audio once it is this long.
const PAUSE_CUT_SAMPLES: usize = 8 * RATE;
/// The shortest pause a chunk is cut at before it reaches
/// [`MAX_LIVE_CHUNK_SAMPLES`]: a pause between sentences. At shorter ones
/// (a comma, "el martes, no, perdón") the model was seen to drop the first
/// word after the cut.
const MIN_CUT_PAUSE_SAMPLES: usize = 600 * RATE / 1000;
/// A speaker who rarely stops can otherwise leave nearly 20 s to decode
/// at release. Once 12 s have arrived, use a clear breath with at least
/// 2 s of speech after it. Never introduce an earlier cut through a word.
const BREATH_LOOKBACK: usize = 12 * RATE;
const BREATH_SAMPLES: usize = 350 * RATE / 1000;
/// A live chunk without such a pause is cut at its longest pause once it is
/// this long, or here when it has none at all.
const MAX_LIVE_CHUNK_SAMPLES: usize = 20 * RATE;
/// The shortest chunk the speaker's silence closes: shorter ones wait to be
/// decoded with what follows, which gives the model more to go on.
const MIN_IDLE_CHUNK_SAMPLES: usize = 2 * RATE;
/// How much silence must end a chunk the speaker's silence closes. Audio
/// stops coming while they pause, and also when the machine is too busy to
/// deliver it in time; only the first ends in silence.
const MIN_IDLE_SILENCE_SAMPLES: usize = 200 * RATE / 1000;

/// Cuts a recording into chunks while it is being made, so the speech model
/// can transcribe most of it before the key is released and only the last
/// chunk is left then. Unlike [`Chunker`], which reproduces the plan for the
/// whole clip, it cuts as soon as it can, because every second it holds back
/// is a second to transcribe after the release:
///
/// - when the speaker falls silent ([`PauseCutter::idle`]): the recording's
///   own voice detection stops sending audio during a pause, so everything
///   so far is a chunk that ends in silence;
/// - at the first pause of [`MIN_CUT_PAUSE_SAMPLES`] once the chunk is
///   [`PAUSE_CUT_SAMPLES`] long, when the audio did not stop for it (the
///   voice detection's hangover is shorter than the pause);
/// - at the longest pause in the chunk once it is
///   [`MAX_LIVE_CHUNK_SAMPLES`] long, or there when it has none.
///
/// A cut is only ever made in a pause, so a word is never split, except by
/// the last rule in audio without any pause. The first chunk is at least
/// `first_min` samples long, so whatever picks the language from the start
/// of the recording hears as much as it would of the whole one.
pub struct PauseCutter {
    make_scorer: MakeScorer,
    scorer: Option<Box<dyn SpeechScorer>>,
    frame_samples: usize,
    /// Set when scoring fails: only silences cut from then on.
    unscored: bool,
    /// Audio from `start` on; everything before it is already in a chunk.
    pending: Vec<f32>,
    /// One speech probability per whole frame from `probs_from` on.
    probs: Vec<f32>,
    probs_from: usize,
    start: usize,
    len: usize,
    /// The shortest the next chunk may be; the first one's is the caller's.
    min_chunk: usize,
}

impl PauseCutter {
    /// `make_scorer` must make a fresh scorer. The VAD is only loaded once a
    /// chunk gets long enough to look for a pause in it.
    pub fn new(make_scorer: MakeScorer, first_min: usize) -> Self {
        Self {
            make_scorer,
            scorer: None,
            frame_samples: 0,
            unscored: false,
            pending: Vec::new(),
            probs: Vec::new(),
            probs_from: 0,
            start: 0,
            len: 0,
            min_chunk: first_min.max(MIN_IDLE_CHUNK_SAMPLES),
        }
    }

    /// Samples pushed so far, chunked or not.
    pub fn samples(&self) -> usize {
        self.len
    }

    /// Samples pushed and not yet in a chunk.
    pub fn pending(&self) -> usize {
        self.len - self.start
    }

    /// Adds audio. Returns the chunks it closed, in order.
    pub fn push(&mut self, pcm: impl Into<Vec<f32>>) -> Vec<Vec<f32>> {
        let pcm = pcm.into();
        self.len += pcm.len();
        self.pending.extend_from_slice(&pcm);
        let mut chunks = Vec::new();
        while !self.unscored && self.pending() >= PAUSE_CUT_SAMPLES.max(self.min_chunk) {
            let scored = match self.score() {
                Ok(scored) => scored,
                Err(e) => {
                    warn!(
                        "Voice activity detection failed at {:.1}s; cutting only at silences: {:#}",
                        seconds(self.len),
                        e
                    );
                    self.unscored = true;
                    break;
                }
            };
            match self.next_cut(scored) {
                Some(cut) => chunks.push(self.take_until(cut)),
                None => break,
            }
        }
        chunks
    }

    pub(crate) fn can_preview(&self) -> bool {
        self.start == 0 && (MIN_IDLE_CHUNK_SAMPLES..self.min_chunk).contains(&self.pending())
    }

    /// What a release now would decode, when a pause came too soon to cut
    /// the first chunk. Keep every sample here in case the speaker goes on.
    pub(crate) fn early_preview(&mut self) -> Option<Vec<f32>> {
        (self.can_preview() && self.ends_in_silence() && !self.unscored)
            .then(|| self.pending.clone())
    }

    /// The speaker is silent: no audio has come for a while. Everything so
    /// far is a chunk if it is long enough.
    pub fn idle(&mut self) -> Vec<Vec<f32>> {
        if self.pending() < self.min_chunk || !self.ends_in_silence() {
            return Vec::new();
        }
        let chunk = self.take_until(self.len);
        // The next chunk starts after a gap in the audio: score it afresh.
        if let Some(scorer) = self.scorer.as_mut() {
            scorer.reset();
        }
        self.probs.clear();
        self.probs_from = self.len;
        vec![chunk]
    }

    /// The speaker was silent for long, and is about to go on: what was said
    /// before the pause is a chunk, also when it is shorter than a silence
    /// alone would cut ([`MIN_LONG_PAUSE_CHUNK_SAMPLES`]), so that what comes
    /// after can start a paragraph. The first chunk keeps its own minimum:
    /// the language is picked from it.
    pub fn long_pause(&mut self) -> Vec<Vec<f32>> {
        let min = if self.start == 0 {
            self.min_chunk
        } else {
            MIN_LONG_PAUSE_CHUNK_SAMPLES
        };
        if self.pending() < min {
            return Vec::new();
        }
        self.min_chunk = self.min_chunk.min(min);
        self.idle()
    }

    /// Whether the audio pushed so far ends in silence. Without a VAD, it is
    /// taken to.
    fn ends_in_silence(&mut self) -> bool {
        if self.unscored {
            return true;
        }
        match self.score() {
            Ok(scored) => {
                let segments =
                    speech_segments(&self.probs, self.frame_samples, scored - self.probs_from);
                let speech_end = segments
                    .last()
                    .map_or(self.probs_from, |segment| self.probs_from + segment.end);
                scored >= speech_end + MIN_IDLE_SILENCE_SAMPLES
            }
            Err(e) => {
                warn!(
                    "Voice activity detection failed at {:.1}s; cutting only at silences: {:#}",
                    seconds(self.len),
                    e
                );
                self.unscored = true;
                true
            }
        }
    }

    /// What is left, as the last chunk. Nothing more is pushed after.
    pub fn finish(&mut self) -> Vec<Vec<f32>> {
        if self.pending() == 0 {
            return Vec::new();
        }
        vec![self.take_until(self.len)]
    }

    /// Scores every whole frame not yet scored; returns the end of the
    /// scored audio.
    fn score(&mut self) -> Result<usize> {
        if self.scorer.is_none() {
            let scorer = (self.make_scorer)()?;
            self.frame_samples = scorer.frame_samples();
            assert!(self.frame_samples > 0, "VAD frame size must be non-zero");
            self.scorer = Some(scorer);
        }
        let scorer = self.scorer.as_mut().expect("the scorer was made above");
        let frame = self.frame_samples;
        let scored = self.probs_from + self.probs.len() * frame;
        let from = scored - self.start;
        let whole = (self.len - scored) / frame * frame;
        if whole > 0 {
            self.probs
                .extend(scorer.score(&self.pending[from..from + whole])?);
        }
        Ok(scored + whole)
    }

    /// Where the pending chunk ends, if its audio up to `scored` says.
    fn next_cut(&self, scored: usize) -> Option<usize> {
        let segments = speech_segments(&self.probs, self.frame_samples, scored - self.probs_from);
        // The pauses between two stretches of speech: (midpoint, length).
        let pauses: Vec<(usize, usize)> = segments
            .windows(2)
            .map(|pair| {
                let (end, next) = (pair[0].end, pair[1].start);
                (self.probs_from + (end + next) / 2, next - end)
            })
            .filter(|&(cut, _)| cut >= self.start + self.min_chunk.min(PAUSE_CUT_SAMPLES))
            .collect();
        if let Some(&(cut, _)) = pauses.iter().find(|&&(cut, gap)| {
            gap >= MIN_CUT_PAUSE_SAMPLES
                && cut >= self.start + PAUSE_CUT_SAMPLES.max(self.min_chunk)
        }) {
            return Some(cut);
        }
        if scored >= self.start + BREATH_LOOKBACK {
            if let Some(&(cut, _)) = pauses.iter().rev().find(|&&(cut, gap)| {
                gap >= BREATH_SAMPLES
                    && cut >= self.start + PAUSE_CUT_SAMPLES.max(self.min_chunk)
                    && cut + MIN_IDLE_CHUNK_SAMPLES <= scored
                    && cut <= self.start + MAX_LIVE_CHUNK_SAMPLES
            }) {
                return Some(cut);
            }
        }
        if scored < self.start + MAX_LIVE_CHUNK_SAMPLES {
            return None;
        }
        let limit = self.start + MAX_LIVE_CHUNK_SAMPLES;
        Some(
            pauses
                .iter()
                .filter(|&&(cut, _)| cut <= limit)
                .max_by_key(|&&(_, gap)| gap)
                .map_or(limit, |&(cut, _)| cut),
        )
    }

    fn take_until(&mut self, cut: usize) -> Vec<f32> {
        debug!(
            "Live chunk: {:.1}-{:.1}s",
            seconds(self.start),
            seconds(cut)
        );
        let chunk: Vec<f32> = self.pending.drain(..cut - self.start).collect();
        self.start = cut;
        self.min_chunk = MIN_IDLE_CHUNK_SAMPLES;
        // Scores before the cut are no longer needed.
        if self.frame_samples > 0 && cut > self.probs_from {
            let drop = ((cut - self.probs_from) / self.frame_samples).min(self.probs.len());
            self.probs.drain(..drop);
            self.probs_from += drop * self.frame_samples;
        }
        chunk
    }
}

/// Scripts written without spaces between words, and CJK punctuation.
static UNSPACED: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"[\p{Han}\p{Hiragana}\p{Katakana}\p{Bopomofo}\p{Thai}\p{Lao}\p{Khmer}\p{Myanmar}\x{3000}-\x{303f}\x{ff00}-\x{ffef}]",
    )
    .unwrap()
});

fn is_unspaced(c: char) -> bool {
    UNSPACED.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Words a sentence never ends on, in Spanish and English: articles,
/// conjunctions, possessives and the prepositions that are nothing else. A
/// chunk that ends on one was cut in the middle of a sentence, whatever stop
/// the model wrote after it. Words that can close a sentence in another
/// sense are left out ("sobre", "para", "to", "in").
pub(crate) const NEVER_LAST: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "de", "del", "al", "a", "en", "con",
    "por", "sin", "desde", "hasta", "hacia", "y", "e", "o", "u", "pero", "porque", "ni", "sino",
    "aunque", "que", "mi", "tu", "su", "mis", "tus", "sus", "muy", "tan", "the", "an", "of", "and",
    "or", "but", "because", "my", "your", "their", "our", "from", "if", "than", "very",
];

/// Abbreviations whose stop is their own, not a sentence's.
pub(crate) const ABBREVIATIONS: &[&str] = &[
    "etc", "ej", "sr", "sra", "dr", "dra", "vs", "aprox", "núm", "pág", "tel", "ud", "uds", "mr",
    "mrs", "ms", "st", "inc", "ltd", "approx",
];

/// What a joint between two chunks does to the sentence the cut fell in.
#[derive(Debug, PartialEq, Eq)]
enum Joint {
    /// Nothing: the first chunk ended where a sentence did, as far as the
    /// texts tell.
    Leave,
    /// The first chunk's final stop goes: the sentence carries on.
    DropStop,
    /// The stop goes, and the capital the model gave the next chunk too.
    DropStopAndCapital,
}

/// Whether the stop that ends `before` is the model's answer to the audio
/// ending there, and not the end of a sentence. A chunk is cut at a pause,
/// and people pause in the middle of sentences; the model closes each chunk
/// with a stop all the same ("que no tenga luego." + "que vaya lento").
/// There are two certain signs: the model began the next chunk in lower
/// case, as it does when it hears a sentence go on, or the chunk ends on a
/// word no sentence ends on. Question and exclamation marks are the
/// speaker's and stay.
fn joint(before: &str, after: &str) -> Joint {
    let Some(sentence) = before.strip_suffix('.') else {
        return Joint::Leave;
    };
    // An ellipsis is a hesitation the model heard, not a closed chunk.
    if sentence.ends_with(['.', '…']) {
        return Joint::Leave;
    }
    let last_word = sentence
        .rsplit(|c: char| c.is_whitespace())
        .next()
        .unwrap_or_default()
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    // "a.m." and "etc." keep their stop; a figure's is left alone too.
    let ends_in_a_word = last_word.chars().all(char::is_alphabetic) && !last_word.is_empty();
    if !ends_in_a_word || ABBREVIATIONS.contains(&last_word.as_str()) {
        return Joint::Leave;
    }
    let mut next_word = after
        .split(|c: char| c.is_whitespace())
        .next()
        .unwrap_or_default()
        .chars();
    let Some(first) = next_word.next() else {
        return Joint::Leave;
    };
    if first.is_lowercase() {
        return Joint::DropStop;
    }
    if !NEVER_LAST.contains(&last_word.as_str()) {
        return Joint::Leave;
    }
    // "API" and "iPhone" are written that way anywhere in a sentence.
    if first.is_uppercase() && next_word.all(|c| c.is_lowercase() || !c.is_alphanumeric()) {
        Joint::DropStopAndCapital
    } else {
        Joint::DropStop
    }
}

/// Opens the text of a chunk the speaker began after a long pause (the
/// "new paragraph after a long pause" setting). [`join_transcripts`] takes
/// it out, and starts a paragraph there when a sentence ended before it.
pub const AFTER_LONG_PAUSE: char = '\u{2029}';

/// Chunk texts in order: a space between two chunks unless either side is
/// unspaced script. A stop the model put where a chunk was cut in the middle
/// of a sentence is taken out (see [`joint`]). A chunk marked
/// [`AFTER_LONG_PAUSE`] starts a paragraph when the text before it ends a
/// sentence by the same signs: a pause to think in the middle of one is not
/// a new paragraph.
pub fn join_transcripts<S: AsRef<str>>(texts: &[S]) -> String {
    let mut joined = String::new();
    let mut last: Option<char> = None;
    for text in texts {
        // The mark is white space to `trim`: look for it first.
        let after_long_pause = text.as_ref().starts_with(AFTER_LONG_PAUSE);
        let text = text.as_ref().trim();
        let Some(first) = text.chars().next() else {
            continue;
        };
        let mut lowered = None;
        if last.is_some_and(|last| !is_unspaced(last) && !is_unspaced(first)) {
            let joint = joint(&joined, text);
            if joint != Joint::Leave {
                joined.pop();
            }
            if joint == Joint::DropStopAndCapital {
                lowered = Some(first.to_lowercase().chain(text.chars().skip(1)).collect());
            }
            if after_long_pause && joint == Joint::Leave && joined.ends_with(['.', '?', '!']) {
                joined.push_str("\n\n");
            } else {
                joined.push(' ');
            }
        }
        let text: &str = lowered.as_ref().map_or(text, |lowered: &String| lowered);
        joined.push_str(text);
        last = text.chars().last();
    }
    joined
}

fn seconds(samples: usize) -> f64 {
    samples as f64 / RATE as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_toolkit::vad::{VadFrame, VoiceActivityDetector};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const FRAME: usize = 512;

    #[test]
    fn a_chunk_after_a_long_pause_starts_a_paragraph_after_a_sentence() {
        let marked = |text: &str| format!("{AFTER_LONG_PAUSE}{text}");
        assert_eq!(
            join_transcripts(&["Eso es todo.".to_string(), marked("Otra cosa.")]),
            "Eso es todo.\n\nOtra cosa."
        );
        // The pause was in the middle of a sentence: the next chunk goes on
        // in lower case, or the one before ends on a word no sentence ends on.
        assert_eq!(
            join_transcripts(&["Creo que.".to_string(), marked("mañana llueve.")]),
            "Creo que mañana llueve."
        );
        // Without the mark, a chunk is joined as before.
        assert_eq!(
            join_transcripts(&["Eso es todo.", "Otra cosa."]),
            "Eso es todo. Otra cosa."
        );
    }

    fn s(seconds: f64) -> usize {
        (seconds * RATE as f64).round() as usize
    }

    /// Frame probabilities: speech everywhere except the given pauses, in seconds.
    fn probs_with_pauses(seconds: f64, pauses: &[(f64, f64)]) -> Vec<f32> {
        (0..s(seconds) / FRAME)
            .map(|i| {
                let at = (i * FRAME) as f64 / RATE as f64;
                if pauses.iter().any(|&(start, end)| at >= start && at < end) {
                    0.0
                } else {
                    1.0
                }
            })
            .collect()
    }

    /// Cut positions, in tenths of a second.
    fn plan(seconds: f64, pauses: &[(f64, f64)]) -> Vec<f64> {
        let samples = s(seconds);
        let segments = speech_segments(&probs_with_pauses(seconds, pauses), FRAME, samples);
        plan_cuts(&cut_candidates(&segments, samples), samples, 0)
            .into_iter()
            .map(|cut| (cut as f64 / RATE as f64 * 10.0).round() / 10.0)
            .collect()
    }

    fn lengths(chunks: &[Vec<f32>]) -> Vec<usize> {
        chunks.iter().map(Vec::len).collect()
    }

    /// Where chunks end, except the last, in tenths of a second.
    fn cuts(chunks: &[Vec<f32>]) -> Vec<f64> {
        let mut end = 0;
        chunks[..chunks.len().saturating_sub(1)]
            .iter()
            .map(|chunk| {
                end += chunk.len();
                (end as f64 / RATE as f64 * 10.0).round() / 10.0
            })
            .collect()
    }

    #[test]
    fn cuts_prefer_long_pauses_near_30s() {
        assert!(
            plan(40.0, &[(20.0, 21.0)]).is_empty(),
            "40 s or less is never cut"
        );
        // A 1 s pause at 28-29 s beats a short one right at 30 s; 41.5 s
        // remain, so cut again.
        assert_eq!(
            plan(70.0, &[(28.0, 29.0), (30.0, 30.2), (55.0, 56.0)]),
            vec![28.5, 55.5]
        );
        // Without any pause, cuts are hard 40 s ones.
        assert_eq!(plan(100.0, &[]), vec![40.0, 80.0]);
        // A pause under 5 s in is never used.
        assert_eq!(plan(60.0, &[(2.0, 3.0)]), vec![40.0]);
    }

    #[test]
    fn cuts_avoid_leaving_a_short_last_chunk() {
        // The pause at 38 s would leave 4 s, so the weaker one at 10 s wins.
        assert_eq!(plan(42.0, &[(9.8, 10.2), (37.5, 38.5)]), vec![10.0]);
        // Without a pause, a short rest is split evenly instead of cut at 40 s.
        assert_eq!(plan(84.0, &[]), vec![40.0, 62.0]);
        // A pause that leaves a short rest still beats cutting mid-speech.
        assert_eq!(plan(40.5, &[(38.8, 39.2)]), vec![39.0]);
    }

    #[test]
    fn joins_put_spaces_only_between_spaced_scripts() {
        assert_eq!(
            join_transcripts(&[" Hello there. ", "", "General Kenobi."]),
            "Hello there. General Kenobi."
        );
        assert_eq!(
            join_transcripts(&["今天天气很好。", "我们去公园吧。"]),
            "今天天气很好。我们去公园吧。"
        );
        assert_eq!(join_transcripts(&["I said", "你好"]), "I said你好");
        assert_eq!(
            join_transcripts(&["안녕하세요.", "반갑습니다."]),
            "안녕하세요. 반갑습니다."
        );
        // CJK Extension B, outside the Basic Multilingual Plane.
        assert_eq!(join_transcripts(&["你好𠀀", "我们"]), "你好𠀀我们");
    }

    #[test]
    fn a_chunk_cut_inside_a_sentence_loses_its_stop() {
        // The model began the next chunk in lower case: the sentence goes on.
        assert_eq!(
            join_transcripts(&["Y que el producto no tenga luego.", "que vaya lento."]),
            "Y que el producto no tenga luego que vaya lento."
        );
        // No sentence ends on an article, so the capital goes with the stop.
        assert_eq!(
            join_transcripts(&["Sigue a retomarlo porque las.", "Transcripciones lentas."]),
            "Sigue a retomarlo porque las transcripciones lentas."
        );
        assert_eq!(
            join_transcripts(&["I think the.", "Problem is here."]),
            "I think the problem is here."
        );
        // A name written with inner capitals keeps them.
        assert_eq!(
            join_transcripts(&["Lo subimos a.", "GitHub mañana."]),
            "Lo subimos a GitHub mañana."
        );
        // Three chunks: each joint is judged on its own.
        assert_eq!(
            join_transcripts(&["Solo en caso.", "de que sean.", "Muchos más."]),
            "Solo en caso de que sean. Muchos más."
        );
    }

    #[test]
    fn a_chunk_that_ends_a_sentence_keeps_its_stop() {
        assert_eq!(
            join_transcripts(&["No se ven.", "Entonces me imagino el caso."]),
            "No se ven. Entonces me imagino el caso."
        );
        // The speaker's own marks stay, whatever follows.
        assert_eq!(
            join_transcripts(&["Hola, ¿qué tal?", "esto es una prueba."]),
            "Hola, ¿qué tal? esto es una prueba."
        );
        assert_eq!(
            join_transcripts(&["No sé...", "igual mañana."]),
            "No sé... igual mañana."
        );
        // An abbreviation's stop and a figure's are not the chunk's.
        assert_eq!(
            join_transcripts(&["Trae pan, leche, etc.", "y luego vuelve."]),
            "Trae pan, leche, etc. y luego vuelve."
        );
        assert_eq!(
            join_transcripts(&["Quedamos a las 10 a.m.", "o a las 11."]),
            "Quedamos a las 10 a.m. o a las 11."
        );
        assert_eq!(
            join_transcripts(&["Sube a la versión 2.", "que ya salió."]),
            "Sube a la versión 2. que ya salió."
        );
        // A script without case gives no sign either way.
        assert_eq!(
            join_transcripts(&["قال مرحبا.", "ثم ذهب."]),
            "قال مرحبا. ثم ذهب."
        );
    }

    /// Scores each frame with its first sample, so a test clip carries its
    /// own probabilities. Counts the frames it scores, and fails on the
    /// `fail_on`th call (from 0).
    struct ScriptedScorer {
        scored: Arc<AtomicUsize>,
        calls: usize,
        fail_on: Option<usize>,
    }

    impl VoiceActivityDetector for ScriptedScorer {
        fn push_frame<'a>(&'a mut self, _frame: &'a [f32]) -> Result<VadFrame<'a>> {
            unreachable!("chunking only scores")
        }

        fn frame_samples(&self) -> usize {
            FRAME
        }
    }

    impl SpeechScorer for ScriptedScorer {
        fn score(&mut self, frames: &[f32]) -> Result<Vec<f32>> {
            assert!(frames.len().is_multiple_of(FRAME), "whole frames only");
            self.calls += 1;
            if self.fail_on == Some(self.calls - 1) {
                anyhow::bail!("scripted VAD failure");
            }
            self.scored
                .fetch_add(frames.len() / FRAME, Ordering::Relaxed);
            Ok(frames.chunks(FRAME).map(|frame| frame[0]).collect())
        }
    }

    /// How many scorers a chunker made, and how many frames they scored.
    #[derive(Clone, Default)]
    struct Counts {
        made: Arc<AtomicUsize>,
        scored: Arc<AtomicUsize>,
    }

    fn scripted(fail_on: Option<usize>) -> (Chunker, Counts) {
        let counts = Counts::default();
        let make = {
            let counts = counts.clone();
            move || {
                counts.made.fetch_add(1, Ordering::Relaxed);
                let scorer = ScriptedScorer {
                    scored: Arc::clone(&counts.scored),
                    calls: 0,
                    fail_on,
                };
                Ok(Box::new(scorer) as Box<dyn SpeechScorer>)
            }
        };
        (Chunker::new(Box::new(make)), counts)
    }

    fn chunker() -> (Chunker, Counts) {
        scripted(None)
    }

    /// Audio whose every frame holds its own probability.
    fn clip(probs: &[f32]) -> Vec<f32> {
        probs.iter().flat_map(|&p| [p; FRAME]).collect()
    }

    /// 100 s of audio, with pauses at 29-30 s and 58-59 s.
    fn long_clip() -> Vec<f32> {
        clip(&probs_with_pauses(100.0, &[(29.0, 30.0), (58.0, 59.0)]))
    }

    #[test]
    fn live_chunks_arrive_before_the_end_at_the_same_cuts() {
        // A partial last frame, scored padded.
        let mut pcm = long_clip();
        pcm.extend([1.0; 100]);
        let (mut once, _) = chunker();
        let mut offline = once.push(&pcm[..]);
        offline.extend(once.finish());
        // The pauses' midpoints, then the 41.5 s left split evenly.
        assert_eq!(cuts(&offline), vec![29.5, 58.5, 79.3]);

        // Pieces that split frames, as the recorder's do.
        let (mut chunker, counts) = chunker();
        let mut live = Vec::new();
        for piece in pcm.chunks(FRAME * 3 + 7) {
            live.extend(chunker.push(piece));
        }
        // A cut is made whenever more than 45 s is waiting: 2 of the 4 chunks
        // before the end.
        assert_eq!(live.len(), 2, "chunks are ready while audio still arrives");
        live.extend(chunker.finish());
        assert_eq!(lengths(&live), lengths(&offline));
        assert_eq!(live.concat(), pcm, "every sample once, in order");

        // One stateful scorer for the clip, scoring each frame once.
        assert_eq!(counts.made.load(Ordering::Relaxed), 1);
        assert_eq!(
            counts.scored.load(Ordering::Relaxed),
            pcm.len().div_ceil(FRAME)
        );
    }

    #[test]
    fn live_cuts_wait_for_a_pause_to_end() {
        // At 45 s the pause so far is 34-45 s, a cut at 39.5 s; the whole
        // pause's midpoint, 42 s, is out of reach, so the plan cuts at 40 s.
        let pcm = clip(&probs_with_pauses(90.0, &[(34.0, 50.0)]));
        let planned = vec![s(40.0), s(40.0), pcm.len() - s(80.0)];

        let (mut chunker, _) = chunker();
        let mut live = Vec::new();
        for piece in pcm.chunks(16 * FRAME) {
            live.extend(chunker.push(piece));
        }
        live.extend(chunker.finish());
        assert_eq!(lengths(&live), planned);
    }

    #[test]
    fn audio_that_is_one_chunk_never_loads_a_vad() {
        let probs = probs_with_pauses(40.0, &[(20.0, 21.0)]);
        let pcm = clip(&probs);
        let (mut chunker, counts) = chunker();
        for frame in pcm.chunks(FRAME) {
            assert!(chunker.push(frame).is_empty());
        }
        assert_eq!(lengths(&chunker.finish()), vec![pcm.len()]);
        assert_eq!(counts.made.load(Ordering::Relaxed), 0);
    }

    fn pause_cutter(first_min: f64, fail_on: Option<usize>) -> PauseCutter {
        let make = move || {
            let scorer = ScriptedScorer {
                scored: Arc::new(AtomicUsize::new(0)),
                calls: 0,
                fail_on,
            };
            Ok(Box::new(scorer) as Box<dyn SpeechScorer>)
        };
        PauseCutter::new(Box::new(make), s(first_min))
    }

    /// Pushes `pcm` frame by frame, as the recorder delivers it.
    fn push_frames(cutter: &mut PauseCutter, pcm: &[f32]) -> Vec<Vec<f32>> {
        pcm.chunks(FRAME)
            .flat_map(|frame| cutter.push(frame))
            .collect()
    }

    fn speech(seconds: f64) -> Vec<f32> {
        clip(&probs_with_pauses(seconds, &[]))
    }

    /// `seconds` of speech, then half a second of silence.
    fn said(seconds: f64) -> Vec<f32> {
        let mut pcm = speech(seconds);
        pcm.extend(clip(&[0.0; 16]));
        pcm
    }

    #[test]
    fn a_silence_closes_a_chunk_that_is_long_enough() {
        let mut cutter = pause_cutter(6.0, None);
        // The first chunk waits for enough speech to pick the language.
        assert!(push_frames(&mut cutter, &said(3.0)).is_empty());
        assert!(cutter.idle().is_empty());
        push_frames(&mut cutter, &said(4.0));
        let first = cutter.idle();
        assert_eq!(lengths(&first), vec![said(3.0).len() + said(4.0).len()]);
        // Later ones need two seconds.
        push_frames(&mut cutter, &said(1.0));
        assert!(cutter.idle().is_empty());
        push_frames(&mut cutter, &said(2.0));
        assert_eq!(
            lengths(&cutter.idle()),
            vec![said(1.0).len() + said(2.0).len()]
        );
        assert!(cutter.finish().is_empty(), "nothing is left");
    }

    #[test]
    fn a_short_preview_never_cuts_the_first_phrase_in_two() {
        let mut cutter = pause_cutter(6.0, None);
        push_frames(&mut cutter, &speech(2.5));
        assert!(cutter.early_preview().is_none(), "still speaking");
        let gap = clip(&[0.0; 16]);
        push_frames(&mut cutter, &gap);
        let first = [speech(2.5), gap].concat();
        assert_eq!(cutter.early_preview(), Some(first.clone()));
        assert!(cutter.idle().is_empty());
        assert!(cutter.long_pause().is_empty());
        let rest = said(4.0);
        push_frames(&mut cutter, &rest);
        assert!(cutter.early_preview().is_none());
        assert_eq!(cutter.idle(), vec![[first, rest].concat()]);
        push_frames(&mut cutter, &said(2.1));
        assert!(cutter.early_preview().is_none(), "only the first chunk");
    }

    #[test]
    fn an_early_preview_is_exactly_what_release_would_decode() {
        let mut cutter = pause_cutter(6.0, None);
        push_frames(&mut cutter, &said(0.7));
        assert!(cutter.early_preview().is_none(), "too short to speculate");
        push_frames(&mut cutter, &said(2.0));
        let preview = cutter.early_preview().expect("a short utterance");
        assert_eq!(cutter.finish(), vec![preview]);
    }

    #[test]
    fn audio_that_stops_mid_word_is_not_a_silence() {
        // The machine was too busy to deliver the audio in time.
        let mut cutter = pause_cutter(0.0, None);
        push_frames(&mut cutter, &speech(5.0));
        assert!(cutter.idle().is_empty());
        push_frames(&mut cutter, &said(1.0));
        assert_eq!(cutter.idle().len(), 1);
    }

    #[test]
    fn a_breath_closes_a_chunk_once_it_is_long() {
        // A pause at 3 s is too early to cut, one of 0.4 s too short; the
        // one at 10 s is neither.
        let pcm = clip(&probs_with_pauses(
            15.0,
            &[(3.0, 3.8), (8.5, 8.9), (10.0, 10.8)],
        ));
        let mut cutter = pause_cutter(0.0, None);
        let mut chunks = push_frames(&mut cutter, &pcm);
        assert_eq!(chunks.len(), 1);
        let cut = cuts(&[chunks[0].clone(), Vec::new()])[0];
        assert!((10.0..10.8).contains(&cut), "cut at {cut}");
        chunks.extend(cutter.finish());
        assert_eq!(chunks.concat(), pcm, "every sample once, in order");
    }

    #[test]
    fn a_long_dictation_can_decode_at_a_breath_before_release() {
        let pcm = clip(&probs_with_pauses(18.7, &[(9.0, 9.48)]));
        let mut cutter = pause_cutter(6.0, None);
        let mut chunks = push_frames(&mut cutter, &pcm);
        assert_eq!(chunks.len(), 1);
        chunks.extend(cutter.finish());
        assert!((9.0..9.48).contains(&cuts(&chunks)[0]));
        assert_eq!(chunks.concat(), pcm);
    }

    #[test]
    fn a_long_chunk_is_cut_at_its_longest_pause() {
        // Two short pauses, the one at 12 s the longer: at 20 s it is cut.
        let pcm = clip(&probs_with_pauses(30.0, &[(5.0, 5.15), (12.0, 12.25)]));
        let mut cutter = pause_cutter(0.0, None);
        let mut chunks = push_frames(&mut cutter, &pcm);
        assert_eq!(chunks.len(), 1);
        chunks.extend(cutter.finish());
        let cut = cuts(&chunks)[0];
        assert!((12.0..12.25).contains(&cut), "cut at {cut}");
        assert_eq!(chunks.concat(), pcm);

        // Without a pause, at 20 s.
        let pcm = speech(25.0);
        let mut cutter = pause_cutter(0.0, None);
        let mut chunks = push_frames(&mut cutter, &pcm);
        chunks.extend(cutter.finish());
        assert_eq!(cuts(&chunks), vec![20.0]);
    }

    #[test]
    fn without_a_vad_only_silences_cut() {
        let pcm = clip(&probs_with_pauses(25.0, &[(9.0, 9.5)]));
        let mut cutter = pause_cutter(0.0, Some(0));
        assert!(push_frames(&mut cutter, &pcm).is_empty());
        assert_eq!(lengths(&cutter.idle()), vec![pcm.len()]);
    }

    #[test]
    fn a_vad_failure_leaves_the_rest_in_one_piece() {
        // The VAD fails on its second score, after the first chunk is out.
        let pcm = long_clip();
        let (mut chunker, _) = scripted(Some(1));
        let mut chunks = Vec::new();
        for frame in pcm.chunks(FRAME) {
            chunks.extend(chunker.push(frame));
        }
        assert_eq!(chunks.len(), 1);
        chunks.extend(chunker.finish());
        assert_eq!(cuts(&chunks), vec![29.5]);
        assert_eq!(chunks.concat(), pcm, "no audio lost");
    }
}
