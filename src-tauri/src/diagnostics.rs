//! The text behind "Copy diagnostics" in Settings → About: what someone with
//! a problem pastes into an issue.
//!
//! It is read by strangers, so every value in it is either measured here or
//! one of a closed set: no free text from the settings (dictionary,
//! corrections, shortcuts, prompts, addresses), and from the log only where
//! and when it has warnings and errors, never what they say. A message can
//! quote a path, an address or, in a debug build, the dictation itself.

use crate::settings::AppSettings;
use std::collections::BTreeMap;
use std::ffi::CStr;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use tauri::AppHandle;

/// How much of the end of the log is read. The logger starts a new file at
/// 500 KB, so this is the whole of it unless something else wrote there.
const LOG_TAIL_BYTES: u64 = 1024 * 1024;

/// How many places in the code the report lists, latest first.
const LOG_SOURCES: usize = 20;

/// What the report says, gathered. Every field is short and fixed in form.
#[derive(Debug, Default)]
struct Facts {
    version: String,
    macos: String,
    arch: String,
    chip: Option<String>,
    memory_bytes: Option<u64>,
    accessibility: bool,
    microphone: bool,
    speech_model: String,
    language: String,
    cleanup: String,
    cloud_post_processing: bool,
    paste: String,
    activation: String,
    /// `None` when the log could not be read.
    problems: Option<Vec<Source>>,
}

/// One place in the code and what it has logged at warning level or above.
#[derive(Debug, PartialEq, Eq)]
struct Source {
    module: String,
    warnings: usize,
    errors: usize,
    /// Date and time of the latest, as the logger wrote them (UTC).
    last: String,
}

/// The report for this Mac, as it is now. The two permissions come from the
/// window, which is where they are checked. Reads the log, so not for the
/// main thread.
pub fn collect(app: &AppHandle, accessibility: bool, microphone: bool) -> String {
    let settings = crate::settings::get_settings(app);
    let version = app.package_info().version.to_string();
    let log = crate::portable::app_log_dir(app)
        .ok()
        .and_then(|dir| log_tail(&dir.join("cotorra.log")));
    let facts = Facts {
        version: if cfg!(debug_assertions) {
            format!("{version} (debug build)")
        } else {
            version
        },
        macos: tauri_plugin_os::version().to_string(),
        arch: tauri_plugin_os::arch().to_string(),
        chip: sysctl_string(c"machdep.cpu.brand_string"),
        memory_bytes: crate::cleanup::models::total_memory_bytes(),
        accessibility,
        microphone,
        speech_model: speech_model(&settings),
        language: language(&settings),
        cleanup: cleanup(app, &settings),
        cloud_post_processing: settings.post_process_enabled,
        paste: format!("{:?}", settings.paste_method),
        activation: format!("{:?}", settings.shortcut_activation),
        problems: log.map(|log| problem_sources(&log, LOG_SOURCES)),
    };
    render(&facts)
}

/// The selected model's id when the catalog offers it. Any other id is a file
/// name the user chose, which is theirs to share or not.
fn speech_model(settings: &AppSettings) -> String {
    let id = &settings.selected_model;
    if id.is_empty() {
        "none".to_string()
    } else if id
        .rsplit_once('/')
        .is_some_and(|(repo, file)| crate::catalog::file_in_catalog(file, Some(repo)).is_some())
    {
        id.clone()
    } else {
        "one outside the catalog".to_string()
    }
}

/// The dictation language when it is one the picker offers. The setting is a
/// string, so a store edited by hand could hold anything.
fn language(settings: &AppSettings) -> String {
    let code = settings.selected_language.as_str();
    if code == "auto" {
        return "auto".to_string();
    }
    let identity = crate::catalog::language_identity(code);
    if crate::catalog::offers_language(&identity) {
        identity
    } else {
        "one the picker does not offer".to_string()
    }
}

fn cleanup(app: &AppHandle, settings: &AppSettings) -> String {
    if !settings.cleanup_enabled {
        return "off".to_string();
    }
    let model = crate::cleanup::models::model(settings.cleanup_model);
    let downloaded = crate::portable::app_data_dir(app)
        .is_ok_and(|dir| model.is_downloaded_in(&dir.join(crate::cleanup::MODELS_DIR)));
    format!(
        "on, {}, {}",
        model.name,
        if downloaded {
            "downloaded"
        } else {
            "not downloaded"
        }
    )
}

/// A string the kernel keeps under `name`, such as the chip's.
fn sysctl_string(name: &CStr) -> Option<String> {
    let mut buffer = [0u8; 128];
    let mut size = buffer.len();
    // SAFETY: `name` is NUL-terminated, and `buffer` and `size` describe a
    // buffer of `size` bytes that outlives the call.
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 {
        return None;
    }
    let text = CStr::from_bytes_until_nul(&buffer[..size.min(buffer.len())]).ok()?;
    let text = text.to_str().ok()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The end of the log at `path`, or `None` if it cannot be read. Bytes that
/// are not UTF-8, such as a character cut by the tail's start, are replaced.
fn log_tail(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(LOG_TAIL_BYTES)))
        .ok()?;
    let mut bytes = Vec::new();
    file.take(LOG_TAIL_BYTES).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Where `log` has warnings and errors: up to `max` modules, the one that
/// logged last first. Only a line's opening fields are read (see
/// [`entry_header`]); the message is never kept.
fn problem_sources(log: &str, max: usize) -> Vec<Source> {
    let mut sources: BTreeMap<&str, Source> = BTreeMap::new();
    for line in log.lines() {
        let Some(header) = entry_header(line) else {
            continue;
        };
        let is_error = match header.level {
            "ERROR" => true,
            "WARN" => false,
            _ => continue,
        };
        let source = sources.entry(header.module).or_insert_with(|| Source {
            module: header.module.to_string(),
            warnings: 0,
            errors: 0,
            last: String::new(),
        });
        if is_error {
            source.errors += 1;
        } else {
            source.warnings += 1;
        }
        let when = format!("{} {}", header.date, header.time);
        if when > source.last {
            source.last = when;
        }
    }
    let mut sources: Vec<Source> = sources.into_values().collect();
    sources.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| a.module.cmp(&b.module)));
    sources.truncate(max);
    sources
}

struct EntryHeader<'a> {
    date: &'a str,
    time: &'a str,
    module: &'a str,
    level: &'a str,
}

/// The fields the logger opens an entry with,
/// `[2026-12-04][08:11:51][module::path][LEVEL]`, or `None` for any other
/// line. Each field has to have the logger's exact shape, so that text inside
/// a message is not taken for an entry and nothing but a date, a time, a Rust
/// path and a level can come out.
fn entry_header(line: &str) -> Option<EntryHeader<'_>> {
    let mut rest = line;
    let mut fields = [""; 4];
    for field in &mut fields {
        rest = rest.strip_prefix('[')?;
        let end = rest.find(']')?;
        *field = &rest[..end];
        rest = &rest[end + 1..];
    }
    let [date, time, module, level] = fields;
    let shaped = |text: &str, shape: &str| {
        text.len() == shape.len()
            && text.bytes().zip(shape.bytes()).all(|(byte, expected)| {
                if expected == b'0' {
                    byte.is_ascii_digit()
                } else {
                    byte == expected
                }
            })
    };
    let is_path = is_module_path(module);
    let is_level = matches!(level, "TRACE" | "DEBUG" | "INFO" | "WARN" | "ERROR");
    (shaped(date, "0000-00-00") && shaped(time, "00:00:00") && is_path && is_level).then_some(
        EntryHeader {
            date,
            time,
            module,
            level,
        },
    )
}

/// Whether `module` reads as a Rust path, `crate::module::item`: identifiers
/// of ASCII letters, digits and `_`, joined by `::`. Short, so that a line of
/// someone's text between brackets does not pass for one.
fn is_module_path(module: &str) -> bool {
    module.len() <= 80
        && module.split("::").all(|part| {
            !part.is_empty()
                && !part.starts_with(|first: char| first.is_ascii_digit())
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn render(facts: &Facts) -> String {
    let granted = |granted: bool| if granted { "granted" } else { "not granted" };
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let mut mac = format!("macOS {}, {}", facts.macos, facts.arch);
    if let Some(chip) = &facts.chip {
        mac.push_str(&format!(", {chip}"));
    }
    if let Some(bytes) = facts.memory_bytes {
        mac.push_str(&format!(", {} GB", bytes.div_ceil(1024 * 1024 * 1024)));
    }
    let mut report = [
        format!("Cotorra {}", facts.version),
        mac,
        format!(
            "Permissions: accessibility {}, microphone {}",
            granted(facts.accessibility),
            granted(facts.microphone)
        ),
        format!("Speech model: {}", facts.speech_model),
        format!("Language: {}", facts.language),
        format!("Cleanup: {}", facts.cleanup),
        format!(
            "Cloud post-processing: {}",
            if facts.cloud_post_processing {
                "on"
            } else {
                "off"
            }
        ),
        format!("Paste: {}, shortcut: {}", facts.paste, facts.activation),
    ]
    .join("\n");
    report.push_str("\n\n");
    match facts.problems.as_deref() {
        None => report.push_str("The log could not be read."),
        Some([]) => report.push_str("No warnings or errors in the log."),
        Some(sources) => {
            report.push_str("Where the log has warnings and errors (times in UTC):");
            for source in sources {
                let mut counts = Vec::new();
                if source.errors > 0 {
                    counts.push(count(source.errors, "error"));
                }
                if source.warnings > 0 {
                    counts.push(count(source.warnings, "warning"));
                }
                report.push_str(&format!(
                    "\n{}: {}, last {}",
                    source.module,
                    counts.join(", "),
                    source.last
                ));
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
[2026-12-04][08:11:50][cotorra_app_lib::actions][INFO] Recording started
[2026-12-04][08:11:51][cotorra_app_lib::cleanup][WARN] Cleanup not used: mañana llamo a Lucía
[2026-12-04][08:11:52][cotorra_app_lib::actions][DEBUG] 12 chunks
[2026-12-04][08:11:53][cotorra_app_lib::managers::model][ERROR] Could not read /Users/lucia/x.gguf
  caused by: No such file
[2026-12-04][08:11:54][cotorra_app_lib::cleanup][ERROR] https://lucia.example/v1 did not answer
[2026-12-04][08:11:55][cotorra_app_lib::cleanup][WARN] Cleanup not used: Deadline";

    fn source(module: &str, errors: usize, warnings: usize, last: &str) -> Source {
        Source {
            module: module.into(),
            warnings,
            errors,
            last: last.into(),
        }
    }

    #[test]
    fn the_log_is_summed_up_by_module_with_the_latest_first() {
        assert_eq!(
            problem_sources(LOG, 10),
            [
                source("cotorra_app_lib::cleanup", 1, 2, "2026-12-04 08:11:55"),
                source(
                    "cotorra_app_lib::managers::model",
                    1,
                    0,
                    "2026-12-04 08:11:53"
                ),
            ]
        );
        assert_eq!(
            problem_sources(LOG, 1),
            [source(
                "cotorra_app_lib::cleanup",
                1,
                2,
                "2026-12-04 08:11:55"
            )]
        );
        assert_eq!(problem_sources("", 10), []);
    }

    #[test]
    fn nothing_a_log_message_says_reaches_the_report() {
        let facts = Facts {
            problems: Some(problem_sources(LOG, 10)),
            ..Facts::default()
        };
        let report = render(&facts);
        for private in ["Lucía", "lucia", "llamo", "x.gguf", "example", "Deadline"] {
            assert!(!report.contains(private), "{private} is in:\n{report}");
        }
    }

    #[test]
    fn a_line_is_an_entry_only_with_the_loggers_exact_opening() {
        let header = entry_header("[2026-12-04][08:11:51][cotorra_app_lib::x][WARN] text")
            .expect("an entry");
        assert_eq!(
            (header.date, header.time, header.module, header.level),
            ("2026-12-04", "08:11:51", "cotorra_app_lib::x", "WARN")
        );
        for line in [
            "",
            "[WARN] x",
            "  caused by: [2026-12-04][08:11:51][m][ERROR]",
            "[2026-12-04][08:11:51][m] [WARN] x",
            "[a][b][c][ERROR] private text",
            "[2026-12-04][08:11:51][Lucía Ortega][ERROR] x",
            "[2026-12-04][08:11:51][llamo a lucia][ERROR] x",
            "[2026-12-04][08:11:51][lucia:ortega][ERROR] x",
            "[2026-12-04][08:11:51][::][ERROR] x",
            "[2026-12-04][08:11:51][][ERROR] x",
            "[2026-12-04][08:11:51][600123456][ERROR] x",
            "[2026-12-04][8:11:51][m][ERROR] x",
            "[04-12-2026][08:11:51][m][ERROR] x",
            "[2026-12-04][08:11:51][m][NOTICE] x",
        ] {
            assert!(entry_header(line).is_none(), "{line:?}");
        }
        let long = format!("[2026-12-04][08:11:51][{}][ERROR] x", "a".repeat(81));
        assert!(entry_header(&long).is_none());
    }

    #[test]
    fn text_shaped_like_an_entry_inside_a_message_is_not_counted() {
        let log = "\
[2026-12-04][08:11:50][cotorra_app_lib::actions][INFO] Heard:
[a][b][c][ERROR] private text
[2026-12-04][08:11:51][dictated words][ERROR] more";
        assert_eq!(problem_sources(log, 10), []);
    }

    #[test]
    fn the_end_of_the_log_is_read_and_a_missing_log_is_not_an_empty_one() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("cotorra.log");
        assert_eq!(log_tail(&path), None);

        std::fs::write(&path, "").expect("write");
        assert_eq!(log_tail(&path).as_deref(), Some(""));

        // Longer than the tail, with a two-byte character across its start
        // and an entry that falls before it.
        let mut log = b"[2026-12-04][08:11:50][old][ERROR] x\n".to_vec();
        log.extend_from_slice("ñ".repeat(LOG_TAIL_BYTES as usize).as_bytes());
        log.extend_from_slice(b"a\n[2026-12-04][08:11:51][m][ERROR] x\n\xff\n");
        std::fs::write(&path, &log).expect("write");
        let tail = log_tail(&path).expect("a tail");
        assert!(tail.len() as u64 <= LOG_TAIL_BYTES + 8);
        assert_eq!(
            problem_sources(&tail, 10),
            [source("m", 1, 0, "2026-12-04 08:11:51")]
        );
    }

    #[test]
    fn the_report_reads_as_a_few_plain_lines() {
        let facts = Facts {
            version: "0.1.0".into(),
            macos: "26.2.0".into(),
            arch: "aarch64".into(),
            chip: Some("Apple M3 Pro".into()),
            memory_bytes: Some(36 * 1024 * 1024 * 1024),
            accessibility: true,
            microphone: false,
            speech_model: "handy-computer/model-gguf/model-Q8_0.gguf".into(),
            language: "auto".into(),
            cleanup: "on, Gemma 4 E2B, downloaded".into(),
            cloud_post_processing: false,
            paste: "CtrlV".into(),
            activation: "Toggle".into(),
            problems: Some(vec![
                source("cotorra_app_lib::cleanup", 1, 2, "2026-12-04 08:11:55"),
                source("cotorra_app_lib::paste_tx", 0, 1, "2026-12-04 08:11:53"),
            ]),
        };
        assert_eq!(
            render(&facts),
            "\
Cotorra 0.1.0
macOS 26.2.0, aarch64, Apple M3 Pro, 36 GB
Permissions: accessibility granted, microphone not granted
Speech model: handy-computer/model-gguf/model-Q8_0.gguf
Language: auto
Cleanup: on, Gemma 4 E2B, downloaded
Cloud post-processing: off
Paste: CtrlV, shortcut: Toggle

Where the log has warnings and errors (times in UTC):
cotorra_app_lib::cleanup: 1 error, 2 warnings, last 2026-12-04 08:11:55
cotorra_app_lib::paste_tx: 1 warning, last 2026-12-04 08:11:53"
        );

        let unread = render(&Facts::default());
        assert!(unread.starts_with("Cotorra \nmacOS , \n"));
        assert!(unread.ends_with("\n\nThe log could not be read."));
        let clean = render(&Facts {
            problems: Some(Vec::new()),
            ..Facts::default()
        });
        assert!(clean.ends_with("\n\nNo warnings or errors in the log."));
    }

    #[test]
    fn only_a_catalog_model_and_an_offered_language_are_named() {
        let mut settings = crate::settings::get_default_settings();
        let offered = crate::catalog::CATALOG.first().expect("a catalog model");
        settings.selected_model = offered.id.clone();
        assert_eq!(speech_model(&settings), offered.id);
        for id in ["dictado-de-lucia.gguf", "someone/private-repo/model.gguf"] {
            settings.selected_model = id.into();
            assert_eq!(speech_model(&settings), "one outside the catalog");
        }
        settings.selected_model = String::new();
        assert_eq!(speech_model(&settings), "none");

        settings.selected_language = "auto".into();
        assert_eq!(language(&settings), "auto");
        settings.selected_language = "es".into();
        assert_eq!(language(&settings), "es");
        settings.selected_language = "Lucía's private preset".into();
        assert_eq!(language(&settings), "one the picker does not offer");
    }

    #[test]
    fn this_mac_names_its_chip() {
        assert!(sysctl_string(c"machdep.cpu.brand_string").is_some());
        assert_eq!(sysctl_string(c"cotorra.no.such.key"), None);
    }
}
