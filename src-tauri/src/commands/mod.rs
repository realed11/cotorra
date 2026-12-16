pub mod audio;
pub mod cleanup;
pub mod history;
pub mod models;
pub mod transcription;

use crate::settings::{
    get_settings, update_checks_forced_disabled, write_settings, AppSettings, LogLevel,
};
use crate::utils::cancel_current_operation;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
#[specta::specta]
pub fn cancel_operation(app: AppHandle) {
    cancel_current_operation(&app);
}

/// Writes an uncaught frontend error to the app log, where a blank window
/// would otherwise leave no trace.
#[tauri::command]
#[specta::specta]
pub fn report_frontend_error(message: String) {
    log::error!("[frontend] {message}");
}

/// Replaces the user's text shortcuts, tidied (see `text_shortcuts::sanitize`).
#[tauri::command]
#[specta::specta]
pub fn change_text_shortcuts_setting(
    app: AppHandle,
    shortcuts: Vec<crate::text_shortcuts::TextShortcut>,
) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.text_shortcuts = crate::text_shortcuts::sanitize(shortcuts);
    crate::settings::write_settings(&app, settings);
    Ok(())
}

/// Replaces the dictionary's corrections, tidied (see
/// `output_rules::corrections::sanitize`).
#[tauri::command]
#[specta::specta]
pub fn change_dictionary_corrections_setting(
    app: AppHandle,
    corrections: Vec<crate::output_rules::corrections::DictionaryCorrection>,
) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.dictionary_corrections = crate::output_rules::corrections::sanitize(corrections);
    crate::settings::write_settings(&app, settings);
    Ok(())
}

/// Whether a dictation that ends with "press enter" presses the key.
#[tauri::command]
#[specta::specta]
pub fn change_voice_press_enter_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.voice_press_enter = enabled;
    crate::settings::write_settings(&app, settings);
    Ok(())
}

/// Whether marks said by name ("coma", "punto") are written as marks.
#[tauri::command]
#[specta::specta]
pub fn change_spoken_punctuation_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.spoken_punctuation = enabled;
    crate::settings::write_settings(&app, settings);
    Ok(())
}

/// Whether a dictation into an email app is laid out as an email.
#[tauri::command]
#[specta::specta]
pub fn change_email_layout_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.email_layout = enabled;
    crate::settings::write_settings(&app, settings);
    Ok(())
}

/// Whether a long pause starts a new paragraph.
#[tauri::command]
#[specta::specta]
pub fn change_paragraph_on_pause_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.paragraph_on_pause = enabled;
    crate::settings::write_settings(&app, settings);
    Ok(())
}

/// Whether the indicator comes up when the pointer rests on its edge.
#[tauri::command]
#[specta::specta]
pub fn change_overlay_hover_actions_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.overlay_hover_actions = enabled;
    crate::settings::write_settings(&app, settings);
    Ok(())
}

/// The installed apps among `bundle_ids`, with their names and icons as PNG
/// data URLs, for the home screen. AppKit wants the main thread.
#[tauri::command]
#[specta::specta]
pub async fn get_installed_apps(
    app: AppHandle,
    bundle_ids: Vec<String>,
) -> Result<Vec<InstalledApp>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let found = crate::frontmost_app::installed(&bundle_ids)
            .into_iter()
            .map(|found| InstalledApp {
                bundle_id: found.bundle_id,
                name: found.name,
                icon: found.icon,
            })
            .collect::<Vec<_>>();
        let _ = tx.send(found);
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())
}

#[derive(serde::Serialize, specta::Type)]
pub struct InstalledApp {
    pub bundle_id: String,
    pub name: String,
    /// PNG data URL.
    pub icon: Option<String>,
}

#[tauri::command]
#[specta::specta]
pub fn is_update_checks_locked() -> bool {
    update_checks_forced_disabled()
}

#[tauri::command]
#[specta::specta]
pub fn get_app_dir_path(app: AppHandle) -> Result<String, String> {
    let app_data_dir = crate::portable::app_data_dir(&app)
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    Ok(app_data_dir.to_string_lossy().to_string())
}

#[tauri::command]
#[specta::specta]
pub fn get_app_settings(app: AppHandle) -> Result<AppSettings, String> {
    Ok(get_settings(&app).for_window())
}

#[tauri::command]
#[specta::specta]
pub fn get_default_settings() -> Result<AppSettings, String> {
    Ok(crate::settings::get_default_settings())
}

#[tauri::command]
#[specta::specta]
pub fn get_log_dir_path(app: AppHandle) -> Result<String, String> {
    let log_dir = crate::portable::app_log_dir(&app)
        .map_err(|e| format!("Failed to get log directory: {}", e))?;

    Ok(log_dir.to_string_lossy().to_string())
}

#[specta::specta]
#[tauri::command]
pub fn set_log_level(app: AppHandle, level: LogLevel) -> Result<(), String> {
    let tauri_log_level: tauri_plugin_log::LogLevel = level.into();
    let log_level: log::Level = tauri_log_level.into();
    // Update the file log level atomic so the filter picks up the new level
    crate::FILE_LOG_LEVEL.store(
        log_level.to_level_filter() as u8,
        std::sync::atomic::Ordering::Relaxed,
    );

    let mut settings = get_settings(&app);
    settings.log_level = level;
    write_settings(&app, settings);

    Ok(())
}

#[specta::specta]
#[tauri::command]
pub fn open_recordings_folder(app: AppHandle) -> Result<(), String> {
    let app_data_dir = crate::portable::app_data_dir(&app)
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    let recordings_dir = app_data_dir.join("recordings");

    let path = recordings_dir.to_string_lossy().as_ref().to_string();
    app.opener()
        .open_path(path, None::<String>)
        .map_err(|e| format!("Failed to open recordings folder: {}", e))?;

    Ok(())
}

#[specta::specta]
#[tauri::command]
pub fn open_log_dir(app: AppHandle) -> Result<(), String> {
    let log_dir = crate::portable::app_log_dir(&app)
        .map_err(|e| format!("Failed to get log directory: {}", e))?;

    let path = log_dir.to_string_lossy().as_ref().to_string();
    app.opener()
        .open_path(path, None::<String>)
        .map_err(|e| format!("Failed to open log directory: {}", e))?;

    Ok(())
}

/// "Copy diagnostics": puts the report on the clipboard (see `diagnostics`).
/// The window passes the two permissions, which it is the one to check. The
/// clipboard is written here because the window is not allowed to.
#[specta::specta]
#[tauri::command]
pub fn copy_diagnostics(
    app: AppHandle,
    accessibility: bool,
    microphone: bool,
) -> Result<(), String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let report = crate::diagnostics::collect(&app, accessibility, microphone);
    app.clipboard()
        .write_text(report)
        .map_err(|error| error.to_string())
}

#[specta::specta]
#[tauri::command]
pub fn open_app_data_dir(app: AppHandle) -> Result<(), String> {
    let app_data_dir = crate::portable::app_data_dir(&app)
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    let path = app_data_dir.to_string_lossy().as_ref().to_string();
    app.opener()
        .open_path(path, None::<String>)
        .map_err(|e| format!("Failed to open app data directory: {}", e))?;

    Ok(())
}

/// Try to initialize Enigo (keyboard/mouse simulation).
/// On macOS, this will return an error if accessibility permissions are not granted.
#[specta::specta]
#[tauri::command]
pub fn initialize_enigo(app: AppHandle) -> Result<(), String> {
    use crate::input::EnigoState;

    // Check if already initialized
    if app.try_state::<EnigoState>().is_some() {
        log::debug!("Enigo already initialized");
        return Ok(());
    }

    // Try to initialize
    match EnigoState::new() {
        Ok(enigo_state) => {
            app.manage(enigo_state);
            log::info!("Enigo initialized successfully after permission grant");
            Ok(())
        }
        Err(e) => {
            log::warn!(
                "Failed to initialize Enigo: {} (accessibility permissions may not be granted)",
                e
            );
            Err(format!("Failed to initialize input system: {}", e))
        }
    }
}

/// Marker state to track if shortcuts have been initialized.
pub struct ShortcutsInitialized;

/// Initialize keyboard shortcuts.
/// On macOS, this should be called after accessibility permissions are granted.
/// This is idempotent - calling it multiple times is safe.
#[specta::specta]
#[tauri::command]
pub fn initialize_shortcuts(app: AppHandle) -> Result<(), String> {
    // Check if already initialized
    if app.try_state::<ShortcutsInitialized>().is_some() {
        log::debug!("Shortcuts already initialized");
        return Ok(());
    }

    // Initialize shortcuts
    crate::shortcut::init_shortcuts(&app);

    // Mark as initialized before reconciling the macOS Secure Input fallback.
    app.manage(ShortcutsInitialized);
    crate::secure_input::reconcile_fallback(&app);

    // Give the speech worker the time between launch and the first Fn.
    // Only the interactive app reaches this point, after permission checks.
    let settings = get_settings(&app);
    if settings.onboarding_completed
        && matches!(
            settings.model_unload_timeout,
            crate::settings::ModelUnloadTimeout::Hour1 | crate::settings::ModelUnloadTimeout::Never
        )
        && !crate::memory::is_tight()
    {
        let tm =
            app.state::<std::sync::Arc<crate::managers::transcription::TranscriptionManager>>();
        tm.preload_downloaded_model(&settings.selected_model);
    }
    log::info!("Shortcuts initialized successfully");
    Ok(())
}

/// Mark onboarding as finished; called when its last screen closes, so quitting
/// midway resumes the flow.
#[specta::specta]
#[tauri::command]
pub fn complete_onboarding(app: AppHandle) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.onboarding_completed = true;
    crate::settings::write_settings(&app, settings);
    Ok(())
}
