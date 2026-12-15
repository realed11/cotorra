use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug, Clone, Default)]
#[command(name = "cotorra", about = "Cotorra - voice dictation")]
pub struct CliArgs {
    /// Start with the main window hidden
    #[arg(long)]
    pub start_hidden: bool,

    /// Disable the system tray icon
    #[arg(long)]
    pub no_tray: bool,

    /// Toggle transcription on/off (sent to the running instance, or starts
    /// recording once Handy has launched)
    #[arg(long)]
    pub toggle_transcription: bool,

    /// Toggle transcription with post-processing on/off (sent to the running
    /// instance, or starts recording once Handy has launched)
    #[arg(long)]
    pub toggle_post_process: bool,

    /// Cancel the current operation (sent to the running instance; does
    /// nothing if Handy isn't running yet)
    #[arg(long)]
    pub cancel: bool,

    /// Enable debug mode with verbose logging
    #[arg(long)]
    pub debug: bool,

    /// Transcribe this WAV (16 kHz mono) headlessly and exit. Runs the same
    /// batch transcription path as the app — no mic, no silence removal, no
    /// download (the model must already be installed). Long audio is still
    /// chunked at pauses, as in the app.
    #[arg(short = 'f', long, value_name = "WAV")]
    pub transcribe_file: Option<PathBuf>,

    /// Model id to load for --transcribe-file (default: the selected model).
    #[arg(long)]
    pub model: Option<String>,

    /// Hard-select the compute device for --transcribe-file by its registry
    /// index (see --list-devices). Omit to use the persisted accelerator
    /// setting. transcribe-cpp (whisper-family) models only.
    #[arg(long, value_name = "N")]
    pub device_index: Option<usize>,

    /// List the transcribe-cpp compute devices (with indices) and exit.
    #[arg(long)]
    pub list_devices: bool,

    /// List the available models (with ids) and exit. Pass an id to --model.
    /// Honors --json for machine-readable output.
    #[arg(long)]
    pub list_models: bool,

    /// Repeat the transcription N times (best_ms reports the fastest run).
    #[arg(long, value_name = "N")]
    pub repeat: Option<usize>,

    /// Debug builds: clean the transcript in this text file as a dictation
    /// would (voice commands, the local cleanup model with its real
    /// deadlines, the output rules), print what would be pasted and how long
    /// the cleanup took, and exit. Runs its own llama-server with the
    /// default model; never reads or writes the app's settings. Honors
    /// --repeat and --speak-ms.
    #[arg(long, value_name = "FILE")]
    pub clean_text: Option<PathBuf>,

    /// For --clean-text: how long the recording lasts, in milliseconds. The
    /// model starts loading when it begins, as in the app (default 0).
    #[arg(long, value_name = "MS")]
    pub speak_ms: Option<u64>,

    /// For --clean-text: cut the text as a dictation is cut while it is
    /// spoken (pieces of about 25 words, each cleaned on its own), instead of
    /// as it is cut after the release.
    #[arg(long)]
    pub pieces: bool,

    /// For --clean-text: the cleanup model to run (`gemma-4-e2b` or
    /// `spokenly-cleanup-1`; default: the default for this Mac).
    #[arg(long, value_name = "ID")]
    pub cleanup_model: Option<String>,

    /// Debug builds: dictate this WAV (16 kHz mono) as if it were being
    /// spoken: its audio goes through the recording's voice detection at
    /// real-time pace, then the key is released and the dictation runs as in
    /// the app (transcription, voice commands, cleanup, output rules). Prints
    /// what would be pasted and how long each stage took after the release.
    /// No microphone, no paste, no Accessibility context. Set
    /// `COTORRA_DATA_DIR` so the app's own settings are never touched.
    /// A folder dictates every `.wav` in it. Honors --repeat, --tail-ms,
    /// --single-pass, --no-tail-read, --early-tail-read, --fast and --json.
    #[arg(long, value_name = "WAV")]
    pub dictate_file: Option<PathBuf>,

    /// For --dictate-file: how long the key stays down after the audio ends,
    /// in milliseconds (default 0: released with the last word).
    #[arg(long, value_name = "MS")]
    pub tail_ms: Option<u64>,

    /// For --dictate-file: do nothing until the key is released, then
    /// transcribe and clean the whole recording in one pass, as the app did
    /// before it worked ahead. For comparisons.
    #[arg(long)]
    pub single_pass: bool,

    /// For --dictate-file: feed the audio without waiting for real time.
    /// The times then mean nothing; for comparing the texts of many files.
    #[arg(long)]
    pub fast: bool,

    /// For --dictate-file: do not read ahead what is pending once the audio
    /// has stopped, so the last chunk is always decoded at the release. For
    /// comparisons; the text is the same.
    #[arg(long)]
    pub no_tail_read: bool,

    /// For --dictate-file: read what is pending as soon as the speaker goes
    /// quiet, and end there every chunk a silence closes
    /// (`COTORRA_TAIL_READ=early`). Sooner, but not the same text.
    #[arg(long, conflicts_with = "no_tail_read")]
    pub early_tail_read: bool,

    /// Print how long the dictations made on this Mac waited between the key
    /// release and the paste, and in which stage, then exit. The figures are
    /// kept in the app's data folder and never leave it. Honors --days and
    /// --json (one line per dictation).
    #[arg(long)]
    pub timings: bool,

    /// For --timings: only the dictations of the last N days.
    #[arg(long, value_name = "N")]
    pub days: Option<u64>,

    /// Emit --transcribe-file, --dictate-file and --timings results as JSON.
    #[arg(long)]
    pub json: bool,
}
