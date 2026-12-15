//! Long-form chunked decoding, shared by a live recording and a batch clip:
//! both cut the same audio at the same pauses and decode it the same way.

use std::time::{Duration, Instant};

use log::{debug, info};
use transcribe_cpp::Transcript;

use super::policy::ChunkPlan;
use super::{agreed_language, finish_text_with, join_texts, PartialSink, PartialTranscript};
use super::{RunSetup, TranscriptionManager};
use crate::audio_toolkit::chunking::{Chunker, PauseCutter, AFTER_LONG_PAUSE};
use crate::engine_supervisor::{CancelMark, EngineError, LoadedInfo};
use crate::language_detection::Plan;
use crate::managers::audio::create_detector;
use crate::settings::{get_settings, AppSettings, VadBackend};

/// How a chunked decode's runs are set up: known up front (a whole clip), or
/// once the first chunk's audio can pick the language (a live recording).
pub(super) enum ChunkSetup {
    Ready(Box<RunSetup>),
    Pending(Box<PendingSetup>),
}

/// What a chunked decode's setup is resolved from.
pub(super) struct PendingSetup {
    pub plan: Plan,
    pub info: LoadedInfo,
    pub settings: AppSettings,
}

impl ChunkSetup {
    /// The setup, resolving a pending one with `audio`.
    fn resolve(&mut self, tm: &TranscriptionManager, audio: &[f32]) -> &RunSetup {
        if let Self::Pending(pending) = self {
            let setup = tm.setup_for(&pending.info, &pending.settings, &pending.plan, audio);
            *self = Self::Ready(Box::new(setup));
        }
        match self {
            Self::Ready(setup) => setup,
            Self::Pending(_) => unreachable!("resolved above"),
        }
    }
}

/// Where a chunked decode's cuts come from.
enum Cutter {
    LongForm(Chunker),
    Pauses(PauseCutter),
}

impl Cutter {
    fn push(&mut self, pcm: Vec<f32>) -> Vec<Vec<f32>> {
        match self {
            Self::LongForm(chunker) => chunker.push(pcm),
            Self::Pauses(cutter) => cutter.push(pcm),
        }
    }

    fn idle(&mut self) -> Vec<Vec<f32>> {
        match self {
            Self::LongForm(_) => Vec::new(),
            Self::Pauses(cutter) => cutter.idle(),
        }
    }

    fn long_pause(&mut self) -> Vec<Vec<f32>> {
        match self {
            Self::LongForm(_) => Vec::new(),
            Self::Pauses(cutter) => cutter.long_pause(),
        }
    }

    fn finish(&mut self) -> Vec<Vec<f32>> {
        match self {
            Self::LongForm(chunker) => chunker.finish(),
            Self::Pauses(cutter) => cutter.finish(),
        }
    }

    fn samples(&self) -> usize {
        match self {
            Self::LongForm(chunker) => chunker.samples(),
            Self::Pauses(cutter) => cutter.samples(),
        }
    }

    /// See [`PauseCutter::quiet_tail`].
    fn quiet_tail(&mut self) -> Option<(usize, Vec<f32>)> {
        match self {
            Self::LongForm(_) => None,
            Self::Pauses(cutter) => cutter.quiet_tail(),
        }
    }

    /// See [`PauseCutter::still_ends_at`].
    fn still_ends_at(&mut self, end: usize) -> bool {
        match self {
            Self::LongForm(_) => false,
            Self::Pauses(cutter) => cutter.still_ends_at(end),
        }
    }

    /// See [`PauseCutter::quiet_for`].
    fn quiet_for(&mut self) -> Option<usize> {
        match self {
            Self::LongForm(_) => None,
            Self::Pauses(cutter) => cutter.quiet_for(),
        }
    }

    /// Whether a silence now would close the pending chunk.
    fn long_enough_to_cut(&self) -> bool {
        match self {
            Self::LongForm(_) => false,
            Self::Pauses(cutter) => cutter.long_enough_to_cut(),
        }
    }

    /// Whether every sample pushed is in a chunk already.
    fn all_cut(&self) -> bool {
        match self {
            Self::LongForm(_) => false,
            Self::Pauses(cutter) => cutter.pending() == 0,
        }
    }
}

/// How a recording's chunks were decoded: what was left for the release.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveDecodeStats {
    pub chunks: usize,
    /// Chunks whose transcript was ready when the recording stopped.
    pub while_recording: usize,
    /// Tentative reads made as the speaker went quiet.
    pub tail_reads: usize,
    /// The last chunk's transcript is one of those reads.
    pub tail_read_used: bool,
    /// How long the speaker had been quiet when the recording stopped, when
    /// a chunk was still pending then (see [`PauseCutter::quiet_for`]).
    pub quiet_ms: Option<u64>,
}

/// When the pending chunk is read ahead of a release, so that the release
/// finds its transcript done (`COTORRA_TAIL_READ`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TailRead {
    /// Never (`0`): a release decodes what is pending. To measure the rest.
    Off,
    /// Once the audio has stopped coming ([`READ_IDLE`]): the recording's
    /// voice detection sends it for 450 ms after a word, so this helps who
    /// lets go of the key half a second or more after finishing. What is
    /// read is the very audio a release or a pause would decode, so the
    /// text is the one they would have got.
    Stopped,
    /// As soon as the audio ends in 224 ms of quiet (`early`), with every
    /// chunk a silence closes ending there (`PauseCutter::ending_early`).
    /// Two in three releases come after that, against two in five after the
    /// audio has stopped; but a chunk without the rest of its silence reads
    /// differently (of 40 real dictations, 8 got another comma or capital
    /// and 4 another word), so it is not the default.
    Early,
}

impl TailRead {
    fn from_env() -> Self {
        match std::env::var("COTORRA_TAIL_READ").as_deref() {
            Ok("0") => Self::Off,
            Ok("early") => Self::Early,
            _ => Self::Stopped,
        }
    }
}

/// How long no audio must come for the pending chunk to be read
/// ([`TailRead::Stopped`]): over two of the recorder's deliveries, and well
/// under the 200 ms that make a pause.
const READ_IDLE: Duration = Duration::from_millis(80);

/// How long the speaker must have been quiet for the cleanup to be told an
/// early read's text ([`TailRead::Early`]). Such a read is made after 224 ms
/// of quiet and takes 100 to 200 ms, so this is about when it is done; most
/// pauses inside a sentence are over by then. Told of every read at once,
/// the cleanup model was asked for pieces that were withdrawn a moment
/// later, and its work on the GPU made the next reads take ten times as long
/// (0.5 to 1.9 s for 3 to 6 s of audio, on real recordings).
const SETTLED_QUIET_SAMPLES: usize = 384 * 16;

/// A tentative read of the pending chunk: see [`ChunkedDecode::tentative`].
#[derive(Clone, Copy)]
struct Tentative {
    /// The sample the chunk ended at when it was read.
    end: usize,
    /// Whether the partial sink has been told its text.
    told: bool,
}

/// What [`ChunkedDecode::finish`] hands back.
pub(super) struct Finished {
    pub transcripts: Vec<Transcript>,
    pub setup: RunSetup,
    pub decode: LiveDecodeStats,
}

/// Cuts audio at pauses as it arrives and decodes each chunk once its cut is
/// certain, so a recording has only its last chunk left when it stops.
pub(super) struct ChunkedDecode<'a> {
    tm: &'a TranscriptionManager,
    /// Every chunk's run stops with one cancel.
    mark: CancelMark,
    setup: ChunkSetup,
    model_id: String,
    cutter: Cutter,
    transcripts: Vec<Transcript>,
    /// The last transcript is a tentative read of the pending chunk, made
    /// when the speaker went quiet. It is the chunk's transcript if the
    /// chunk is still that audio when a release or a pause closes it, and
    /// is dropped when it is not: the chunk is then decoded whole, as ever.
    tentative: Option<Tentative>,
    /// When to read ahead.
    read_tails: TailRead,
    /// How the recording's decode went, for [`Finished`].
    tail_reads: usize,
    /// The first run that failed or was cancelled; nothing more is decoded
    /// after it.
    failure: Option<EngineError>,
    /// Told the transcript so far each time a chunk is decoded.
    on_partial: Option<PartialSink>,
    /// The speaker began again after a long pause that closed a chunk: the
    /// next chunk's text is marked, so it may start a paragraph.
    after_long_pause: bool,
}

impl<'a> ChunkedDecode<'a> {
    /// `first_min` is the shortest the first chunk may be (pause plan only).
    pub(super) fn new(
        tm: &'a TranscriptionManager,
        mark: CancelMark,
        setup: ChunkSetup,
        model_id: &str,
        backend: VadBackend,
        plan: ChunkPlan,
        first_min: usize,
    ) -> Self {
        let read_tails = TailRead::from_env();
        // The VAD is only loaded if the audio turns out long enough to cut.
        let app_handle = tm.app_handle.clone();
        let make_scorer = Box::new(move || create_detector(backend, &app_handle));
        Self {
            tm,
            mark,
            setup,
            model_id: model_id.to_string(),
            cutter: match plan {
                ChunkPlan::LongForm => Cutter::LongForm(Chunker::new(make_scorer)),
                ChunkPlan::Pauses => Cutter::Pauses(
                    PauseCutter::new(make_scorer, first_min)
                        .ending_early(read_tails == TailRead::Early),
                ),
            },
            transcripts: Vec::new(),
            tentative: None,
            read_tails,
            tail_reads: 0,
            failure: None,
            on_partial: None,
            after_long_pause: false,
        }
    }

    /// Tells `sink` the transcript so far whenever a chunk is decoded.
    pub(super) fn with_partials(mut self, sink: Option<PartialSink>) -> Self {
        self.on_partial = sink;
        self
    }

    /// A whole clip's chunks, decoded in order, and the setup they ran with.
    pub(super) fn decode_clip(
        tm: &'a TranscriptionManager,
        mark: CancelMark,
        setup: ChunkSetup,
        audio: Vec<f32>,
        model_id: &str,
        backend: VadBackend,
    ) -> Result<(Vec<Transcript>, RunSetup), EngineError> {
        let mut decode = Self::new(tm, mark, setup, model_id, backend, ChunkPlan::LongForm, 0);
        decode.push(audio);
        let finished = decode.finish()?;
        Ok((finished.transcripts, finished.setup))
    }

    /// Samples pushed so far.
    pub(super) fn samples(&self) -> usize {
        self.cutter.samples()
    }

    /// Whether a failure already ended the decode; [`finish`](Self::finish)
    /// reports it.
    pub(super) fn failed(&self) -> bool {
        self.failure.is_some()
    }

    /// Adds audio, decoding each chunk it makes certain. With
    /// [`TailRead::Early`], what is pending is read ahead of a release when
    /// the speaker has just gone quiet.
    pub(super) fn push(&mut self, pcm: Vec<f32>) {
        if self.failure.is_some() || pcm.is_empty() {
            return;
        }
        let chunks = self.cutter.push(pcm);
        // A cut, or the speaker going on, ends the tentative read: the
        // chunk it stood for is no longer what was pending then.
        let retract = !(chunks.is_empty() && self.tentative_holds()) && self.drop_tentative();
        let decoded = self.transcripts.len();
        self.decode(chunks);
        if retract && self.transcripts.len() == decoded {
            // Nothing took its place: the text it added is said no more.
            self.publish();
        }
        if self.read_tails == TailRead::Early {
            self.read_tail();
            self.tell_tentative(SETTLED_QUIET_SAMPLES);
        }
    }

    /// How long no audio must come before [`Self::audio_stopped`] has
    /// something to read.
    pub(super) fn read_timeout(&self) -> Option<Duration> {
        (self.read_tails == TailRead::Stopped
            && self.failure.is_none()
            && self.tentative.is_none()
            && !self.cutter.all_cut())
        .then_some(READ_IDLE)
    }

    /// No audio has come for [`READ_IDLE`]: the recording's voice detection
    /// has stopped sending it, so what is pending is what a release now
    /// would decode. It is read ([`TailRead::Stopped`]), and the partial
    /// sink told: the speaker has been quiet for half a second.
    pub(super) fn audio_stopped(&mut self) {
        if self.read_tails != TailRead::Stopped {
            return;
        }
        self.read_tail();
        self.tell_tentative(0);
    }

    /// Whether the tentative read is still all the speaker said.
    fn tentative_holds(&mut self) -> bool {
        match self.tentative {
            Some(read) => self.cutter.still_ends_at(read.end),
            None => false,
        }
    }

    /// Forgets the tentative read, if there is one. Whether the partial
    /// sink had been told its text, and so must hear that it is gone.
    fn drop_tentative(&mut self) -> bool {
        match self.tentative.take() {
            Some(read) => {
                self.transcripts.pop();
                read.told
            }
            None => false,
        }
    }

    /// Tells the partial sink the tentative read's text, once: when it
    /// still holds and the speaker has been quiet for `quiet` samples.
    fn tell_tentative(&mut self, quiet: usize) {
        if !matches!(self.tentative, Some(read) if !read.told) || self.failure.is_some() {
            return;
        }
        if self
            .cutter
            .quiet_for()
            .is_some_and(|silent| silent >= quiet)
            && self.tentative_holds()
        {
            if let Some(read) = self.tentative.as_mut() {
                read.told = true;
            }
            self.publish();
        }
    }

    /// Decodes the pending chunk when the speaker has gone quiet, without
    /// cutting it: a release finds it done, and so does a pause that closes
    /// the chunk.
    ///
    /// A language detector must still get its full window: the first chunk
    /// is read only once it holds one, unless the setup is independent of
    /// the audio.
    fn read_tail(&mut self) {
        if self.failure.is_some() || self.tentative.is_some() {
            return;
        }
        let waits_for_language =
            matches!(&self.setup, ChunkSetup::Pending(pending) if pending.plan.detects());
        if waits_for_language && !self.cutter.long_enough_to_cut() {
            return;
        }
        let Some((end, audio)) = self.cutter.quiet_tail() else {
            return;
        };
        let decoded = self.transcripts.len();
        self.decode_each(vec![audio], true);
        if self.transcripts.len() > decoded && self.failure.is_none() {
            self.tentative = Some(Tentative { end, told: false });
            self.tail_reads += 1;
        }
    }

    /// No audio has come for a while: the speaker paused. With the pause
    /// plan, what came before is a chunk now.
    pub(super) fn idle(&mut self) {
        if self.failure.is_some() {
            return;
        }
        self.close_at_silence(false);
    }

    /// The speaker is talking again after a long pause. When that pause
    /// closed a chunk, and the user asked for it, what comes next may start
    /// a paragraph (see `chunking::join_transcripts`).
    pub(super) fn long_pause(&mut self) {
        if self.failure.is_some() || !get_settings(&self.tm.app_handle).paragraph_on_pause {
            return;
        }
        self.close_at_silence(true);
        if self.cutter.all_cut() && !self.transcripts.is_empty() && self.failure.is_none() {
            self.after_long_pause = true;
        }
    }

    /// Closes the pending chunk at the speaker's silence, if the cutter
    /// does. A tentative read that still holds is that chunk's transcript:
    /// it is not decoded again.
    fn close_at_silence(&mut self, long_pause: bool) {
        // Asked before the cut, which forgets the scores it is read from.
        let holds = self.tentative_holds();
        let chunks = if long_pause {
            self.cutter.long_pause()
        } else {
            self.cutter.idle()
        };
        if chunks.is_empty() {
            if holds {
                // No audio comes any more: the silence has lasted.
                self.tell_tentative(0);
            } else if self.drop_tentative() {
                self.publish();
            }
            return;
        }
        if holds && chunks.len() == 1 {
            if !self.keep_tentative() {
                self.publish();
            }
        } else {
            self.drop_tentative();
            self.decode(chunks);
        }
    }

    /// The tentative read is its chunk's transcript from now on. Whether
    /// the partial sink had been told its text.
    fn keep_tentative(&mut self) -> bool {
        // Its text carries the mark already.
        self.after_long_pause = false;
        self.tentative.take().is_some_and(|read| read.told)
    }

    /// Decodes what is left, unless a tentative read holds: then nothing
    /// is. Every chunk's transcript in order and the setup they ran with,
    /// or the run that failed or was cancelled.
    pub(super) fn finish(mut self) -> Result<Finished, EngineError> {
        let mut after_release = 0;
        let mut tail_read_used = false;
        let quiet_ms = self
            .cutter
            .quiet_for()
            .map(|quiet| (quiet * 1000 / 16_000) as u64);
        if self.failure.is_none() {
            if self.tentative_holds() {
                self.keep_tentative();
                tail_read_used = true;
                debug!("The last chunk was read before the release");
            } else {
                self.drop_tentative();
                let chunks = self.cutter.finish();
                after_release = chunks.len();
                self.decode(chunks);
            }
        }
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        if self.transcripts.len() > 1 {
            info!(
                "Decoded {:.1}s of audio in {} chunks",
                self.samples() as f64 / 16_000.0,
                self.transcripts.len()
            );
        }
        // No chunk at all (no audio) still needs a setup to finish with.
        self.setup.resolve(self.tm, &[]);
        let ChunkSetup::Ready(setup) = self.setup else {
            unreachable!("resolved above")
        };
        Ok(Finished {
            decode: LiveDecodeStats {
                chunks: self.transcripts.len(),
                while_recording: self.transcripts.len() - after_release,
                tail_reads: self.tail_reads,
                tail_read_used,
                quiet_ms,
            },
            transcripts: self.transcripts,
            setup: *setup,
        })
    }

    fn decode(&mut self, chunks: Vec<Vec<f32>>) {
        let decoded = self.transcripts.len();
        self.decode_each(chunks, false);
        if self.transcripts.len() > decoded && self.failure.is_none() {
            self.publish();
        }
    }

    /// Tells the partial sink the transcript so far, finished as the whole
    /// recording's would be.
    fn publish(&self) {
        let (Some(sink), ChunkSetup::Ready(setup)) = (&self.on_partial, &self.setup) else {
            return;
        };
        let settings = get_settings(&self.tm.app_handle);
        let detected = agreed_language(&self.transcripts);
        let text = finish_text_with(
            setup,
            join_texts(&self.transcripts),
            detected.clone(),
            &settings,
        );
        sink(PartialTranscript {
            text,
            language: setup.spoken_language(detected.as_deref()).language,
            settled: self.tentative.is_some() || self.cutter.all_cut(),
        });
    }

    /// Decodes `chunks` in order. A `tentative` one leaves the long-pause
    /// mark for the chunk that is finally decoded there.
    fn decode_each(&mut self, chunks: Vec<Vec<f32>>, tentative: bool) {
        for chunk in chunks {
            if self.failure.is_some() {
                return;
            }
            // The first chunk picks the language for every chunk.
            let run_options = self.setup.resolve(self.tm, &chunk).run_options.clone();
            let audio_secs = chunk.len() as f64 / 16_000.0;
            let started = Instant::now();
            match self
                .tm
                .run_batch(self.mark, chunk, &run_options, &self.model_id)
            {
                Ok(mut transcript) => {
                    if self.after_long_pause {
                        transcript.text.insert(0, AFTER_LONG_PAUSE);
                        self.after_long_pause = tentative;
                    }
                    self.transcripts.push(transcript);
                    // Real-time factor: audio seconds decoded per second of
                    // wall clock. Floored so a near-instant decode reports a
                    // large factor instead of infinity.
                    let elapsed_secs = started.elapsed().as_secs_f64().max(1e-6);
                    info!(
                        "Decoded long-form chunk {}{} ({:.1}s of audio) in {:.2}s ({:.0}x real time)",
                        self.transcripts.len(),
                        if tentative { " ahead of a release" } else { "" },
                        audio_secs,
                        elapsed_secs,
                        audio_secs / elapsed_secs
                    );
                }
                Err(e) => {
                    info!("Chunk decoding stopped: {}", e);
                    self.failure = Some(e);
                }
            }
        }
    }
}
