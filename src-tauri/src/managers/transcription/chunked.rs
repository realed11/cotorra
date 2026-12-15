//! Long-form chunked decoding, shared by a live recording and a batch clip:
//! both cut the same audio at the same pauses and decode it the same way.

use std::time::Instant;

use log::info;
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

    /// Whether every sample pushed is in a chunk already.
    fn all_cut(&self) -> bool {
        match self {
            Self::LongForm(_) => false,
            Self::Pauses(cutter) => cutter.pending() == 0,
        }
    }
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
    /// The only transcript is a tentative read of the uncut first chunk.
    /// It is final on release and discarded on the very next audio frame.
    previewed: bool,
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
                ChunkPlan::Pauses => Cutter::Pauses(PauseCutter::new(make_scorer, first_min)),
            },
            transcripts: Vec::new(),
            previewed: false,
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
        decode.finish()
    }

    /// Samples pushed so far.
    pub(super) fn samples(&self) -> usize {
        self.cutter.samples()
    }

    /// Chunks decoded so far.
    pub(super) fn decoded(&self) -> usize {
        self.transcripts.len()
    }

    /// Whether a failure already ended the decode; [`finish`](Self::finish)
    /// reports it.
    pub(super) fn failed(&self) -> bool {
        self.failure.is_some()
    }

    /// Adds audio, decoding each chunk it makes certain.
    pub(super) fn push(&mut self, pcm: Vec<f32>) {
        if self.failure.is_some() || pcm.is_empty() {
            return;
        }
        if std::mem::take(&mut self.previewed) {
            debug_assert_eq!(self.transcripts.len(), 1);
            self.transcripts.clear();
        }
        let chunks = self.cutter.push(pcm);
        self.decode(chunks);
    }

    /// A language detector must still get its full window. Speculate only
    /// when the setup is independent of audio.
    pub(super) fn can_preview(&self) -> bool {
        matches!(&self.cutter, Cutter::Pauses(cutter) if cutter.can_preview())
            && !matches!(&self.setup, ChunkSetup::Pending(p) if p.plan.detects())
    }

    /// No audio has come for a while: the speaker paused. With the pause
    /// plan, what came before is decoded now.
    pub(super) fn idle(&mut self) {
        if self.failure.is_some() || self.previewed {
            return;
        }
        if self.can_preview() {
            if let Cutter::Pauses(cutter) = &mut self.cutter {
                if let Some(audio) = cutter.early_preview() {
                    self.previewed = true;
                    self.decode(vec![audio]);
                }
            }
            return;
        }
        let chunks = self.cutter.idle();
        self.decode(chunks);
    }

    /// The speaker is talking again after a long pause. When that pause
    /// closed a chunk, and the user asked for it, what comes next may start
    /// a paragraph (see `chunking::join_transcripts`).
    pub(super) fn long_pause(&mut self) {
        if self.failure.is_some() || !get_settings(&self.tm.app_handle).paragraph_on_pause {
            return;
        }
        let chunks = self.cutter.long_pause();
        self.decode(chunks);
        if self.cutter.all_cut() && !self.transcripts.is_empty() && self.failure.is_none() {
            self.after_long_pause = true;
        }
    }

    /// Decodes what is left. Every chunk's transcript in order and the setup
    /// they ran with, or the run that failed or was cancelled.
    pub(super) fn finish(mut self) -> Result<(Vec<Transcript>, RunSetup), EngineError> {
        if self.failure.is_none() && !self.previewed {
            let chunks = self.cutter.finish();
            self.decode(chunks);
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
        Ok((self.transcripts, *setup))
    }

    fn decode(&mut self, chunks: Vec<Vec<f32>>) {
        let decoded = self.transcripts.len();
        self.decode_each(chunks);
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
            settled: self.previewed || self.cutter.all_cut(),
        });
    }

    fn decode_each(&mut self, chunks: Vec<Vec<f32>>) {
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
                    if std::mem::take(&mut self.after_long_pause) {
                        transcript.text.insert(0, AFTER_LONG_PAUSE);
                    }
                    self.transcripts.push(transcript);
                    // Real-time factor: audio seconds decoded per second of
                    // wall clock. Floored so a near-instant decode reports a
                    // large factor instead of infinity.
                    let elapsed_secs = started.elapsed().as_secs_f64().max(1e-6);
                    info!(
                        "Decoded long-form chunk {} ({:.1}s of audio) in {:.2}s ({:.0}x real time)",
                        self.transcripts.len(),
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
