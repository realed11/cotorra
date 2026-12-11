use crate::cleanup::apps::AppCategory;
use crate::cleanup::{CleanupManager, CleanupModelInfo};
use crate::settings::{get_settings, write_settings, CleanupModelId, CleanupTone, ExcludedApp};
use log::error;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
#[specta::specta]
pub fn get_cleanup_models(cleanup: State<'_, Arc<CleanupManager>>) -> Vec<CleanupModelInfo> {
    cleanup.models()
}

/// Resolves once the model is on disk or the download was cancelled;
/// progress arrives as `CleanupDownloadProgress` events.
#[tauri::command]
#[specta::specta]
pub async fn download_cleanup_model(
    cleanup: State<'_, Arc<CleanupManager>>,
    model: CleanupModelId,
) -> Result<(), String> {
    cleanup.download(model).await.map_err(|e| {
        error!("Cleanup model download failed for {model:?}: {e:#}");
        format!("{e:#}")
    })
}

#[tauri::command]
#[specta::specta]
pub fn cancel_cleanup_model_download(
    cleanup: State<'_, Arc<CleanupManager>>,
    model: CleanupModelId,
) {
    cleanup.cancel_download(model);
}

#[tauri::command]
#[specta::specta]
pub fn delete_cleanup_model(
    cleanup: State<'_, Arc<CleanupManager>>,
    model: CleanupModelId,
) -> Result<(), String> {
    cleanup.delete(model).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
#[specta::specta]
pub fn change_cleanup_enabled_setting(
    app: AppHandle,
    cleanup: State<'_, Arc<CleanupManager>>,
    enabled: bool,
) -> Result<(), String> {
    let mut settings = get_settings(&app);
    settings.cleanup_enabled = enabled;
    write_settings(&app, settings);
    cleanup.settings_changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_cleanup_model_setting(
    app: AppHandle,
    cleanup: State<'_, Arc<CleanupManager>>,
    model: CleanupModelId,
) -> Result<(), String> {
    let mut settings = get_settings(&app);
    settings.cleanup_model = model;
    write_settings(&app, settings);
    cleanup.settings_changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_cleanup_use_context_setting(
    app: AppHandle,
    cleanup: State<'_, Arc<CleanupManager>>,
    enabled: bool,
) -> Result<(), String> {
    let mut settings = get_settings(&app);
    settings.cleanup_use_context = enabled;
    write_settings(&app, settings);
    crate::learning::stop_following();
    cleanup.discard_context();
    Ok(())
}

/// The apps whose content the context never reads.
#[tauri::command]
#[specta::specta]
pub fn change_context_excluded_apps_setting(
    app: AppHandle,
    cleanup: State<'_, Arc<CleanupManager>>,
    apps: Vec<ExcludedApp>,
) -> Result<(), String> {
    let mut settings = get_settings(&app);
    let mut apps = apps;
    apps.dedup_by(|a, b| a.bundle_id.eq_ignore_ascii_case(&b.bundle_id));
    settings.context_excluded_apps = apps;
    write_settings(&app, settings);
    crate::learning::stop_following();
    cleanup.discard_context();
    Ok(())
}

/// The apps open now, for the user to pick one to exclude from the context.
#[tauri::command]
#[specta::specta]
pub async fn get_running_apps(app: AppHandle) -> Result<Vec<ExcludedApp>, String> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = sender.send(crate::context::running_apps());
    })
    .map_err(|e| e.to_string())?;
    receiver.await.map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn change_learn_from_corrections_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = get_settings(&app);
    settings.learn_from_corrections = enabled;
    write_settings(&app, settings);
    crate::learning::stop_following();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_cleanup_tone_setting(
    app: AppHandle,
    category: AppCategory,
    tone: CleanupTone,
) -> Result<(), String> {
    let mut settings = get_settings(&app);
    match category {
        AppCategory::Personal => settings.cleanup_tones.personal = tone,
        AppCategory::Work => settings.cleanup_tones.work = tone,
        AppCategory::Email => settings.cleanup_tones.email = tone,
        AppCategory::Other => settings.cleanup_tones.other = tone,
    }
    write_settings(&app, settings);
    Ok(())
}
