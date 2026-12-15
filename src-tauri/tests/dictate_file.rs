//! A dictation of synthetic speech through the whole pipeline, as the app
//! runs it when the key is released (`cotorra --dictate-file`), once in a
//! single pass after the release and once worked ahead while it is spoken.
//! Both must clean it, the worked-ahead one must transcribe the same words
//! and be ready sooner. A last chunk read once the audio has stopped must be
//! the text a release would have decoded.
//!
//! Needs macOS `say` with the Spanish voice Mónica, the Parakeet Ultra model
//! in the Hugging Face cache, the llama-server sidecar
//! (`scripts/build-llama-server.sh`) and Gemma 4 E2B in
//! `~/.cache/eco-bench/models` (override with `COTORRA_CLEANUP_MODELS`).
//! It runs in a data folder of its own, so the app's settings are never
//! touched.
//!
//!     heavy cargo test --test dictate_file -- --ignored --nocapture --test-threads=1

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const SPEECH_MODEL: &str = "handy-computer/parakeet-ultra-gguf/parakeet-ultra-Q8_0.gguf";
const CLEANUP_MODEL: &str = "gemma-4-E2B-it-Q4_K_M.gguf";

/// About 45 s of speech: pauses, fillers, a self-correction and a spoken
/// list that the cleanup must keep together.
const SPEECH: &str = "Buenos días a todos. [[slnc 700]] Os cuento cómo va el proyecto de la nueva web. [[slnc 600]] Eh, esta semana hemos terminado el diseño de la página principal [[slnc 300]] y ya está en revisión con el cliente. [[slnc 700]] Pues, la reunión de seguimiento será el martes, [[slnc 400]] no, perdón, [[slnc 200]] el miércoles a las diez y media. [[slnc 800]] Para esa reunión necesito tres cosas. [[slnc 500]] Primero, el informe de tráfico del último mes. [[slnc 500]] Segundo, la lista de errores que quedan abiertos. [[slnc 500]] Y tercero, una estimación de lo que falta para la versión móvil. [[slnc 800]] O sea, si alguien no puede tenerlo a tiempo, [[slnc 300]] que me avise antes del lunes, [[slnc 300]] por favor. [[slnc 700]] Ah, y el viernes cerramos la oficina a las tres, [[slnc 300]] así que organizad bien la semana. [[slnc 600]] Gracias.";

const MUST_CONTAIN: &[&str] = &["miércoles", "informe de tráfico", "versión móvil", "lunes"];

fn run(command: &mut Command) -> String {
    let output = command.output().expect("the command starts");
    assert!(
        output.status.success(),
        "{command:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A WAV of `text` spoken by macOS, as the recorder delivers it.
fn speak(text: &str, dir: &Path) -> PathBuf {
    let aiff = dir.join("speech.aiff");
    let wav = dir.join("speech.wav");
    run(Command::new("say")
        .args(["-v", "Mónica", "-o"])
        .arg(&aiff)
        .arg(text));
    run(Command::new("afconvert")
        .args(["-f", "WAVE", "-d", "LEI16@16000", "-c", "1"])
        .arg(&aiff)
        .arg(&wav));
    wav
}

/// A data folder with the settings the dictation runs with, and the cleanup
/// model linked in.
fn data_dir(dir: &Path) -> PathBuf {
    let data = dir.join("data");
    let models = data.join("cleanup-models");
    std::fs::create_dir_all(&models).expect("the data folder");
    let source = std::env::var_os("COTORRA_CLEANUP_MODELS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".cache/eco-bench/models")
        })
        .join(CLEANUP_MODEL);
    assert!(source.is_file(), "{} is missing", source.display());
    let link = models.join(CLEANUP_MODEL);
    if !link.exists() {
        std::os::unix::fs::symlink(&source, &link).expect("the model link");
    }
    let settings = serde_json::json!({
        "settings": {
            "selected_model": SPEECH_MODEL,
            "cleanup_enabled": true,
            "cleanup_model": "gemma-4-e2b",
            "cleanup_use_context": false,
        }
    });
    std::fs::write(data.join("settings_store.json"), settings.to_string()).expect("the settings");
    data
}

/// The dictation's result, from `--json`.
fn dictate(wav: &Path, data: &Path, single_pass: bool, tail_ms: u32) -> Value {
    dictate_with(
        wav,
        data,
        tail_ms,
        if single_pass { &["--single-pass"] } else { &[] },
    )
}

/// [`dictate`] with more of `--dictate-file`'s flags.
fn dictate_with(wav: &Path, data: &Path, tail_ms: u32, flags: &[&str]) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cotorra"));
    command
        .env("COTORRA_DATA_DIR", data)
        .arg("--dictate-file")
        .arg(wav)
        .arg("--tail-ms")
        .arg(tail_ms.to_string())
        .args(["--repeat", "2", "--json"])
        .args(flags);
    let stdout = run(&mut command);
    // The second run, on models already loaded.
    let line = stdout.lines().last().expect("a result");
    serde_json::from_str(line).expect("a JSON result")
}

/// Words, lowercased and without punctuation.
fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| {
            word.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|word| !word.is_empty())
        .collect()
}

/// Word-level edit distance.
fn distance(a: &[String], b: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let substitution = previous + usize::from(x != y);
            previous = row[j + 1];
            row[j + 1] = substitution.min(row[j] + 1).min(row[j + 1] + 1);
        }
    }
    row[b.len()]
}

#[test]
#[ignore = "needs the speech and cleanup models, the sidecar and macOS say"]
fn a_dictation_worked_ahead_is_the_same_and_ready_sooner() {
    let dir = std::env::temp_dir().join(format!("cotorra-dictate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    let wav = speak(SPEECH, &dir);
    let data = data_dir(&dir);

    let single = dictate(&wav, &data, true, 0);
    let ahead = dictate(&wav, &data, false, 0);
    for (name, result) in [("single pass", &single), ("worked ahead", &ahead)] {
        println!(
            "{name}: release to ready {} ms (transcription {} ms, cleanup {} ms)\n{}\n",
            result["release_to_ready_ms"],
            result["transcription_ms"],
            result["cleanup_ms"],
            result["pasted"].as_str().unwrap_or_default()
        );
        assert_eq!(result["cleanup"], "cleaned", "{name}");
        let pasted = result["pasted"].as_str().expect("pasted text");
        for needle in MUST_CONTAIN {
            assert!(pasted.contains(needle), "{name} lost {needle:?}");
        }
    }

    // Transcribed in chunks, the words are those of one run over the whole
    // recording but for a filler or a number written differently.
    let whole = words(single["transcript"].as_str().expect("a transcript"));
    let chunked = words(ahead["transcript"].as_str().expect("a transcript"));
    let differ = distance(&whole, &chunked);
    assert!(
        differ * 20 <= whole.len(),
        "{differ} of {} words differ",
        whole.len()
    );
    assert!(
        ahead["release_to_ready_ms"].as_u64() < single["release_to_ready_ms"].as_u64(),
        "working ahead was not faster"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs the speech and cleanup models, the sidecar and macOS say"]
fn an_early_pause_can_end_the_dictation_or_be_followed_by_a_correction() {
    let dir = std::env::temp_dir().join(format!("cotorra-pause-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    let data = data_dir(&dir);
    let wav = speak("Me puedes enviar el correo el martes.", &dir);
    let single = dictate(&wav, &data, true, 1200);
    let ahead = dictate(&wav, &data, false, 1200);
    assert!(ahead["recorded_secs"].as_f64().is_some_and(|s| s < 6.0));
    assert_eq!(ahead["transcript"], single["transcript"]);
    assert_eq!(ahead["pasted"], single["pasted"]);
    assert!(ahead["pasted"]
        .as_str()
        .is_some_and(|s| s.contains("martes")));
    println!(
        "Short dictation: single {} ms, ahead {} ms",
        single["release_to_ready_ms"], ahead["release_to_ready_ms"]
    );
    assert!(ahead["transcription_ms"].as_u64() < single["transcription_ms"].as_u64());

    let resumed = dir.join("resumed");
    std::fs::create_dir_all(&resumed).expect("a second clip");
    let wav = speak("Me puedes enviar el correo el martes. [[slnc 1200]] Quería decir, el miércoles por la mañana.", &resumed);
    let single = dictate(&wav, &data, true, 0);
    let ahead = dictate(&wav, &data, false, 0);
    assert_eq!(ahead["transcript"], single["transcript"]);
    assert_eq!(ahead["pasted"], single["pasted"]);
    let pasted = ahead["pasted"].as_str().expect("pasted text");
    assert!(
        pasted.contains("el correo el miércoles por la mañana"),
        "{pasted}"
    );
    assert!(!pasted.contains("martes"), "{pasted}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs the speech and cleanup models, the sidecar and macOS say"]
fn the_last_chunk_is_read_once_the_audio_stops_and_reads_the_same() {
    let dir = std::env::temp_dir().join(format!("cotorra-tail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    let data = data_dir(&dir);
    let wav = speak(
        "Eh, esta semana hemos terminado el diseño de la página principal y ya está en revisión con el cliente.",
        &dir,
    );
    // Released a second and a half after the last word: the recording's
    // voice detection stopped sending audio a second before, and what was
    // pending was read then. It is the audio a release decodes.
    let at_release = dictate_with(&wav, &data, 1500, &["--no-tail-read"]);
    let read_ahead = dictate_with(&wav, &data, 1500, &[]);
    println!(
        "Released 1500 ms after the last word: transcription {} ms at the release, {} ms read ahead",
        at_release["transcription_ms"], read_ahead["transcription_ms"]
    );
    assert_eq!(at_release["tail_reads"], 0);
    assert_eq!(read_ahead["transcript"], at_release["transcript"]);
    assert_eq!(read_ahead["pasted"], at_release["pasted"]);
    assert_eq!(read_ahead["chunks_ahead"], read_ahead["chunks"]);
    assert_eq!(read_ahead["tail_read_used"], true);
    assert!(
        read_ahead["transcription_ms"].as_u64() < at_release["transcription_ms"].as_u64(),
        "reading ahead was not faster"
    );

    // Released 300 ms after it, while that audio still comes: nothing can
    // be read that a release would not decode otherwise.
    let at_release = dictate_with(&wav, &data, 300, &["--no-tail-read"]);
    let soon = dictate_with(&wav, &data, 300, &[]);
    assert_eq!(soon["tail_read_used"], false);
    assert_eq!(soon["transcript"], at_release["transcript"]);
    assert_eq!(soon["pasted"], at_release["pasted"]);
    // Unless every chunk ends 224 ms after its last word, which is another
    // chunk to the speech model: nearly the same words, sooner.
    let early = dictate_with(&wav, &data, 300, &["--early-tail-read"]);
    println!(
        "Released 300 ms after the last word: transcription {} ms, {} ms read early",
        soon["transcription_ms"], early["transcription_ms"]
    );
    assert_eq!(early["tail_read_used"], true);
    assert_eq!(early["chunks_ahead"], early["chunks"]);
    assert!(early["transcription_ms"].as_u64() < soon["transcription_ms"].as_u64());
    let whole = words(soon["transcript"].as_str().expect("a transcript"));
    let trimmed = words(early["transcript"].as_str().expect("a transcript"));
    assert!(distance(&whole, &trimmed) * 10 <= whole.len());

    // The speaker goes on after a pause: the read is dropped, and the phrase
    // is transcribed whole, as without it.
    let resumed = dir.join("resumed");
    std::fs::create_dir_all(&resumed).expect("a second clip");
    let wav = speak(
        "Esta semana hemos terminado el diseño [[slnc 900]] de la página principal del cliente.",
        &resumed,
    );
    let at_release = dictate_with(&wav, &data, 0, &["--no-tail-read"]);
    for flags in [&[][..], &["--early-tail-read"]] {
        let read_ahead = dictate_with(&wav, &data, 0, flags);
        assert!(read_ahead["tail_reads"]
            .as_u64()
            .is_some_and(|reads| reads >= 1));
        if flags.is_empty() {
            assert_eq!(read_ahead["transcript"], at_release["transcript"]);
            assert_eq!(read_ahead["pasted"], at_release["pasted"]);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
