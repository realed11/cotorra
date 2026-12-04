//! The text behind "Copy diagnostics" in Settings → About: what someone with
//! a problem pastes into an issue.
//!
//! It is read by strangers, so it holds no free text from the settings (no
//! dictionary, corrections, shortcuts, prompts or addresses) and, from the
//! log, only warnings and errors, with the home folder written as `~`.

use crate::settings::AppSettings;
use std::ffi::CStr;
use tauri::{AppHandle, Manager};

/// How many of the log's latest warnings and errors go in the report.
const LOG_ENTRIES: usize = 40;

/// Longer lines are cut: one runaway message should not fill the clipboard.
const LOG_LINE_CHARS: usize = 400;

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
    problems: Vec<String>,
}

/// The report for this Mac, as it is now. The two permissions come from the
/// window, which is where they are checked.
pub fn collect(app: &AppHandle, accessibility: bool, microphone: bool) -> String {
    let settings = crate::settings::get_settings(app);
    let version = app.package_info().version.to_string();
    let home = app.path().home_dir().ok();
    let log = crate::portable::app_log_dir(app)
        .ok()
        .and_then(|dir| std::fs::read_to_string(dir.join("cotorra.log")).ok())
        .unwrap_or_default();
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
        language: settings.selected_language.clone(),
        cleanup: cleanup(app, &settings),
        cloud_post_processing: settings.post_process_enabled,
        paste: format!("{:?}", settings.paste_method),
        activation: format!("{:?}", settings.shortcut_activation),
        problems: recent_problems(
            &log,
            home.as_deref().and_then(|home| home.to_str()),
            LOG_ENTRIES,
        ),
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

/// The last `max` warnings and errors in `log`, oldest first. An entry is a
/// line that opens with the logger's `[date][time][module][LEVEL]` and the
/// lines after it that do not. `home`, wherever it shows, becomes `~`: it
/// ends in the account's name.
fn recent_problems(log: &str, home: Option<&str>, max: usize) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();
    let mut keeping = false;
    for line in log.lines() {
        match level_of(line) {
            Some(level) => {
                keeping = matches!(level, "WARN" | "ERROR");
                if keeping {
                    entries.push(line.to_string());
                }
            }
            None if keeping => {
                if let Some(entry) = entries.last_mut() {
                    entry.push('\n');
                    entry.push_str(line);
                }
            }
            None => {}
        }
    }
    let skip = entries.len().saturating_sub(max);
    entries
        .into_iter()
        .skip(skip)
        .map(|entry| {
            let entry = match home {
                Some(home) if !home.is_empty() => entry.replace(home, "~"),
                _ => entry,
            };
            match entry.char_indices().nth(LOG_LINE_CHARS) {
                Some((cut, _)) => format!("{}…", &entry[..cut]),
                None => entry,
            }
        })
        .collect()
}

/// The level of a line that opens a log entry: the fourth bracketed field.
fn level_of(line: &str) -> Option<&str> {
    let mut rest = line;
    let mut field = "";
    for _ in 0..4 {
        rest = rest.strip_prefix('[')?;
        let end = rest.find(']')?;
        field = &rest[..end];
        rest = &rest[end + 1..];
    }
    matches!(field, "TRACE" | "DEBUG" | "INFO" | "WARN" | "ERROR").then_some(field)
}

fn render(facts: &Facts) -> String {
    let granted = |granted: bool| if granted { "granted" } else { "not granted" };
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
        report.push_str("\n\nNo warnings or errors in the log.");
    } else {
        report.push_str(&format!(
            "\n\nLatest warnings and errors in the log ({}):\n{}",
            facts.problems.len(),
            facts.problems.join("\n")
        ));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
[2026-12-04][08:11:50][cotorra_app_lib::actions][INFO] Recording started
[2026-12-04][08:11:51][cotorra_app_lib::cleanup][WARN] Cleanup not used: Deadline
[2026-12-04][08:11:52][cotorra_app_lib::actions][DEBUG] 12 chunks
[2026-12-04][08:11:53][cotorra_app_lib::managers::model][ERROR] Could not read /Users/lucia/Library/x.gguf
  caused by: No such file
[2026-12-04][08:11:54][cotorra_app_lib::actions][INFO] Pasted
  in 12 ms
[2026-12-04][08:11:55][cotorra_app_lib::paste_tx][WARN] Paste took long";

    #[test]
    fn only_warnings_and_errors_come_out_of_the_log_with_their_extra_lines() {
        assert_eq!(
            recent_problems(LOG, None, 10),
            [
                "[2026-12-04][08:11:51][cotorra_app_lib::cleanup][WARN] Cleanup not used: Deadline",
                "[2026-12-04][08:11:53][cotorra_app_lib::managers::model][ERROR] Could not read /Users/lucia/Library/x.gguf\n  caused by: No such file",
                "[2026-12-04][08:11:55][cotorra_app_lib::paste_tx][WARN] Paste took long",
            ]
        );
    }

    #[test]
    fn the_latest_entries_are_kept_and_the_home_folder_is_not_named() {
        assert_eq!(
            recent_problems(LOG, Some("/Users/lucia"), 2),
            [
                "[2026-12-04][08:11:53][cotorra_app_lib::managers::model][ERROR] Could not read ~/Library/x.gguf\n  caused by: No such file",
                "[2026-12-04][08:11:55][cotorra_app_lib::paste_tx][WARN] Paste took long",
            ]
        );
    }

    #[test]
    fn a_runaway_log_line_is_cut() {
        let log = format!("[2026-12-04][08:11:51][m][ERROR] {}", "ñ".repeat(1000));
        let problems = recent_problems(&log, None, 10);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].chars().count(), LOG_LINE_CHARS + 1);
        assert!(problems[0].ends_with('…'));
    }

    #[test]
    fn a_line_opens_an_entry_only_with_the_loggers_four_fields() {
        assert_eq!(level_of("[2026-12-04][08:11:51][m][WARN] x"), Some("WARN"));
        assert_eq!(level_of("[2026-12-04][08:11:51][m] [WARN] x"), None);
        assert_eq!(level_of("[WARN] x"), None);
        assert_eq!(level_of("  caused by: [a][b][c][ERROR]"), None);
        assert_eq!(level_of(""), None);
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
            problems: vec!["[2026-12-04][08:11:55][m][WARN] Paste took long".into()],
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

Latest warnings and errors in the log (1):
[2026-12-04][08:11:55][m][WARN] Paste took long"
        );

        let bare = render(&Facts::default());
        assert!(bare.starts_with("Cotorra \nmacOS , \n"));
        assert!(bare.ends_with("\n\nNo warnings or errors in the log."));
    }

    #[test]
    fn only_a_catalog_model_is_named() {
        let mut settings = crate::settings::get_default_settings();
        let offered = crate::catalog::CATALOG.first().expect("a catalog model");
        settings.selected_model = offered.id.clone();
        assert_eq!(speech_model(&settings), offered.id);

        settings.selected_model = "dictado-de-lucia.gguf".into();
        assert_eq!(speech_model(&settings), "one outside the catalog");
        settings.selected_model = "someone/private-repo/model.gguf".into();
        assert_eq!(speech_model(&settings), "one outside the catalog");
        settings.selected_model = String::new();
        assert_eq!(speech_model(&settings), "none");
    }

    #[test]
    fn this_mac_names_its_chip() {
        assert!(sysctl_string(c"machdep.cpu.brand_string").is_some());
        assert_eq!(sysctl_string(c"cotorra.no.such.key"), None);
    }
}
