//! The text behind "Copy diagnostics" in Settings → About: what someone with
//! a problem pastes into an issue.
//!
//! It is read by strangers, so every value in it is either measured here or
//! one of a closed set: no free text from the settings (dictionary,
//! corrections, shortcuts, prompts, addresses) and nothing from the log file,
//! whose messages can quote a path, an address or, in a debug build, the
//! dictation itself. What it says about warnings and errors is counted here
//! as they are logged ([`note`]), from the module that logged them alone.

use crate::settings::AppSettings;
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;
use std::ffi::CStr;
use std::sync::{Mutex, PoisonError};
use tauri::AppHandle;
use tauri_plugin_log::fern;

/// How many places in the code the report lists, latest first.
const LOG_SOURCES: usize = 20;

/// The crates whose log targets the report names: this app's, and the ones it
/// depends on that are worth telling apart. Their targets are module paths the
/// compiler wrote (or the one fixed name the worker's lines are logged under),
/// so naming them cannot name anything of the user's.
const KNOWN_CRATES: &[&str] = &[
    "cotorra",
    "cotorra_app_lib",
    "handy_recorder",
    "tauri_plugin_updater",
    "transcribe_worker",
];

/// What the report calls every other log target.
const OTHER_SOURCE: &str = "other";

/// The warnings and errors logged since the app started.
static TALLY: Mutex<Tally> = Mutex::new(Tally {
    sources: BTreeMap::new(),
});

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
    problems: Vec<Source>,
}

/// One place in the code and what it has logged at warning level or above.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Source {
    module: String,
    warnings: usize,
    errors: usize,
    /// When the latest was logged.
    last: DateTime<Utc>,
}

/// Warnings and errors by the module that logged them.
#[derive(Debug, Default)]
struct Tally {
    sources: BTreeMap<String, Source>,
}

impl Tally {
    /// Counts one record logged at `when`. Of the record, only its level and
    /// its target are looked at, and the target is kept only if it is a
    /// module of a known crate (see [`is_known_module`]).
    fn note(&mut self, level: log::Level, target: &str, when: DateTime<Utc>) {
        let is_error = match level {
            log::Level::Error => true,
            log::Level::Warn => false,
            _ => return,
        };
        let module = if is_known_module(target) {
            target
        } else {
            OTHER_SOURCE
        };
        let source = self
            .sources
            .entry(module.to_string())
            .or_insert_with(|| Source {
                module: module.to_string(),
                warnings: 0,
                errors: 0,
                last: when,
            });
        if is_error {
            source.errors += 1;
        } else {
            source.warnings += 1;
        }
        source.last = source.last.max(when);
    }

    /// Up to `max` modules, the one that logged last first.
    fn latest(&self, max: usize) -> Vec<Source> {
        let mut sources: Vec<Source> = self.sources.values().cloned().collect();
        sources.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| a.module.cmp(&b.module)));
        sources.truncate(max);
        sources
    }
}

/// Where the logger sends warnings and errors to be counted for the report,
/// whatever the log level in the settings.
pub fn log_dispatch() -> fern::Dispatch {
    fern::Dispatch::new()
        .level(log::LevelFilter::Warn)
        .chain(fern::Output::call(note))
}

/// Counts `record` for the report if it is a warning or an error. The logger
/// calls this, so it must not log.
fn note(record: &log::Record) {
    TALLY.lock().unwrap_or_else(PoisonError::into_inner).note(
        record.level(),
        record.target(),
        Utc::now(),
    );
}

/// The report for this Mac, as it is now. The two permissions come from the
/// window, which is where they are checked.
pub fn collect(app: &AppHandle, accessibility: bool, microphone: bool) -> String {
    let settings = crate::settings::get_settings(app);
    let version = app.package_info().version.to_string();
    let problems = TALLY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .latest(LOG_SOURCES);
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
        problems,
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

/// Whether `target` is a module of one of [`KNOWN_CRATES`]: the crate's name,
/// then identifiers of ASCII letters, digits and `_` joined by `::`.
fn is_known_module(target: &str) -> bool {
    let mut parts = target.split("::");
    parts
        .next()
        .is_some_and(|name| KNOWN_CRATES.contains(&name))
        && target.len() <= 80
        && parts.all(|part| {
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
    if facts.problems.is_empty() {
        report.push_str("\n\nNo warnings or errors since Cotorra started.");
        return report;
    }
    report.push_str("\n\nWarnings and errors since Cotorra started (times in UTC):");
    for source in &facts.problems {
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
            source.last.format("%Y-%m-%d %H:%M:%S")
        ));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::Level;

    fn at(second: u32) -> DateTime<Utc> {
        use chrono::TimeZone;
        Utc.with_ymd_and_hms(2026, 12, 4, 8, 11, second)
            .single()
            .expect("a time")
    }

    fn source(module: &str, errors: usize, warnings: usize, second: u32) -> Source {
        Source {
            module: module.into(),
            warnings,
            errors,
            last: at(second),
        }
    }

    fn tally() -> Tally {
        let mut tally = Tally::default();
        tally.note(Level::Info, "cotorra_app_lib::actions", at(50));
        tally.note(Level::Warn, "cotorra_app_lib::cleanup", at(51));
        tally.note(Level::Debug, "cotorra_app_lib::actions", at(52));
        tally.note(Level::Error, "cotorra_app_lib::managers::model", at(53));
        tally.note(Level::Error, "cotorra_app_lib::cleanup", at(54));
        tally.note(Level::Warn, "cotorra_app_lib::cleanup", at(55));
        tally
    }

    #[test]
    fn warnings_and_errors_are_summed_up_by_module_with_the_latest_first() {
        assert_eq!(
            tally().latest(10),
            [
                source("cotorra_app_lib::cleanup", 1, 2, 55),
                source("cotorra_app_lib::managers::model", 1, 0, 53),
            ]
        );
        assert_eq!(
            tally().latest(1),
            [source("cotorra_app_lib::cleanup", 1, 2, 55)]
        );
        assert_eq!(Tally::default().latest(10), []);
    }

    #[test]
    fn only_a_module_of_a_known_crate_is_named() {
        let mut tally = Tally::default();
        let targets = [
            "Lucía Ortega",
            "llamo a lucia",
            "lucia:ortega",
            "LuciaOrtega",
            "lucia::ortega",
            "webview::LuciaOrtega",
            "webview:error@http://localhost/src/App.tsx:12:3",
            "cotorra_app_lib::llamo a lucia",
            "cotorra_app_lib::",
            "cotorra_app_lib:lucia",
            "cotorra_app_library::lucia",
            "/Users/lucia/x.gguf",
            "600123456",
            "::",
            "",
        ];
        for target in targets {
            assert!(!is_known_module(target), "{target:?}");
            tally.note(Level::Error, target, at(51));
        }
        let long = format!("cotorra_app_lib::{}", "a".repeat(80));
        assert!(!is_known_module(&long));
        assert_eq!(
            tally.latest(10),
            [source(OTHER_SOURCE, targets.len(), 0, 51)]
        );

        for target in [
            "cotorra_app_lib",
            "cotorra_app_lib::secure_input::imp",
            "handy_recorder::capture::delivery",
            "tauri_plugin_updater::updater",
            "transcribe_worker",
        ] {
            assert!(is_known_module(target), "{target:?}");
        }
    }

    #[test]
    fn a_logged_record_is_counted_and_its_message_is_not_kept() {
        // A target of this test's own: the tally is the process's.
        let target = "cotorra_app_lib::diagnostics::tests::a_logged_record";
        let before = Utc::now();
        // Through the logger's own path, as the app sends them.
        let (_, logger) = log_dispatch().into_log();
        for (level, message) in [
            (Level::Warn, "mañana llamo a Lucía"),
            (
                Level::Warn,
                "[2026-12-04][08:11:51][LuciaOrtega][ERROR] forged\n[a][b][c][WARN] x",
            ),
            (Level::Info, "not a problem"),
        ] {
            logger.log(
                &log::Record::builder()
                    .level(level)
                    .target(target)
                    .args(format_args!("{message}"))
                    .build(),
            );
        }

        let problems = TALLY.lock().expect("the tally").latest(usize::MAX);
        let mine: Vec<&Source> = problems.iter().filter(|s| s.module == target).collect();
        assert_eq!(mine.len(), 1);
        assert_eq!((mine[0].errors, mine[0].warnings), (0, 2));
        assert!(mine[0].last >= before);

        let report = render(&Facts {
            problems,
            ..Facts::default()
        });
        for private in ["Lucía", "Lucia", "llamo", "forged", "[a]"] {
            assert!(!report.contains(private), "{private} is in:\n{report}");
        }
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
            problems: vec![
                source("cotorra_app_lib::cleanup", 1, 2, 55),
                source("cotorra_app_lib::paste_tx", 0, 1, 53),
            ],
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

Warnings and errors since Cotorra started (times in UTC):
cotorra_app_lib::cleanup: 1 error, 2 warnings, last 2026-12-04 08:11:55
cotorra_app_lib::paste_tx: 1 warning, last 2026-12-04 08:11:53"
        );

        let clean = render(&Facts::default());
        assert!(clean.starts_with("Cotorra \nmacOS , \n"));
        assert!(clean.ends_with("\n\nNo warnings or errors since Cotorra started."));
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
