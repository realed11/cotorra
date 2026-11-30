//! How audio is decoded: the one place the model's traits and the settings
//! choose between streaming, long-form chunking and a single run.

use crate::engine_supervisor::LoadedInfo;

/// What a model can do that decides how its audio is decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelTraits {
    /// Decodes audio incrementally as it is recorded.
    pub streaming: bool,
    /// Keeps its accuracy on audio longer than its native window in one run
    /// (whisper today).
    pub long_form: bool,
    /// Transcribes a recording cut at its pauses as well as in one run, so
    /// most of it can be transcribed while the user is still speaking
    /// ([`ChunkPlan::Pauses`]). Measured on Parakeet only.
    pub work_ahead: bool,
}

impl ModelTraits {
    /// The loaded model's own traits: the authority once a model is loaded.
    pub fn of(info: &LoadedInfo) -> Self {
        Self {
            streaming: info.capabilities.supports_streaming,
            long_form: info.supports_long_form,
            work_ahead: info.arch == "parakeet",
        }
    }
}

/// How a recording is decoded while it is still going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveDecode {
    /// The model decodes the audio as it arrives.
    Stream,
    /// The audio is cut into chunks, each decoded once its cut is certain.
    Chunked(ChunkPlan),
    /// Nothing until the recording stops; then it is decoded in batch.
    None,
}

/// Where a live recording is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkPlan {
    /// Long audio only, at pauses near 30 s, exactly as the whole clip
    /// would be cut ([`crate::audio_toolkit::chunking::Chunker`]).
    LongForm,
    /// At every pause it can, so that only the last few seconds are left to
    /// transcribe when the key is released
    /// ([`crate::audio_toolkit::chunking::PauseCutter`]).
    Pauses,
}

/// How a whole clip is decoded: a recording without a live result, a
/// re-transcribed history entry, or a file from the CLI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchDecode {
    /// Cut at pauses into chunks of about 30 s, each decoded in turn; a clip
    /// of 40 s or less is one chunk.
    Chunked,
    /// One run.
    Whole,
}

/// Streaming wins: a streaming model handles long audio itself. Otherwise,
/// with chunking on, a model that transcribes pieces as well as the whole is
/// worked ahead at every pause, and long audio is chunked for one that loses
/// accuracy on it. With chunking off the recording is decoded in one run.
pub fn live_decode(model: ModelTraits, long_form_chunking: bool) -> LiveDecode {
    if model.streaming {
        LiveDecode::Stream
    } else if !long_form_chunking {
        LiveDecode::None
    } else if model.work_ahead {
        LiveDecode::Chunked(ChunkPlan::Pauses)
    } else if !model.long_form {
        LiveDecode::Chunked(ChunkPlan::LongForm)
    } else {
        LiveDecode::None
    }
}

/// As live, except that a streaming model takes a whole clip in one run, as
/// it did before long-form chunking existed.
pub fn batch_decode(model: ModelTraits, long_form_chunking: bool) -> BatchDecode {
    if long_form_chunking && !model.long_form && !model.streaming {
        BatchDecode::Chunked
    } else {
        BatchDecode::Whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(streaming: bool, long_form: bool, work_ahead: bool) -> ModelTraits {
        ModelTraits {
            streaming,
            long_form,
            work_ahead,
        }
    }

    #[test]
    fn a_model_that_transcribes_pieces_well_is_worked_ahead() {
        assert_eq!(
            live_decode(model(false, true, true), true),
            LiveDecode::Chunked(ChunkPlan::Pauses)
        );
        // Chunking off: one run of the whole recording, as before.
        assert_eq!(
            live_decode(model(false, true, true), false),
            LiveDecode::None
        );
        // A streaming model streams.
        assert_eq!(
            live_decode(model(true, false, true), true),
            LiveDecode::Stream
        );
    }

    #[test]
    fn other_models_are_chunked_only_for_long_audio() {
        assert_eq!(
            live_decode(model(false, false, false), true),
            LiveDecode::Chunked(ChunkPlan::LongForm)
        );
        assert_eq!(
            live_decode(model(false, true, false), true),
            LiveDecode::None
        );
    }
}
