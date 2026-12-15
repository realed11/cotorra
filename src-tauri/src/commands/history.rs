use crate::managers::{
    history::{HistoryEntry, HistoryManager, PaginatedHistory},
    transcription_jobs::TranscriptionJobManager,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
#[specta::specta]
pub async fn get_history_entries(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    cursor: Option<i64>,
    limit: Option<usize>,
) -> Result<PaginatedHistory, String> {
    history_manager
        .get_history_entries(cursor, limit)
        .await
        .map_err(|e| e.to_string())
}

/// How much of what was pasted in the last `days` days the user changed
/// afterwards, in word counts.
#[tauri::command]
#[specta::specta]
pub fn get_edit_summary(
    history_manager: State<'_, Arc<HistoryManager>>,
    days: u32,
) -> Result<crate::managers::history::EditSummary, String> {
    let since = chrono::Utc::now().timestamp() - i64::from(days) * 86_400;
    history_manager
        .edit_summary(since)
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn get_dictation_stats(
    history_manager: State<'_, Arc<HistoryManager>>,
) -> Result<crate::managers::history::DictationStats, String> {
    history_manager.dictation_stats().map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn toggle_history_entry_saved(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    id: i64,
) -> Result<(), String> {
    history_manager
        .toggle_saved_status(id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn get_audio_file_path(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    file_name: String,
) -> Result<String, String> {
    let path = history_manager
        .get_audio_file_path(&file_name)
        .map_err(|e| e.to_string())?;
    path.to_str()
        .ok_or_else(|| "Invalid file path".to_string())
        .map(|s| s.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn delete_history_entry(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    jobs: State<'_, Arc<TranscriptionJobManager>>,
    id: i64,
) -> Result<(), String> {
    jobs.cancel(id);
    history_manager
        .delete_entry(id)
        .await
        .map_err(|e| e.to_string())
}

/// Deletes every dictation, transcribed file and recording.
#[tauri::command]
#[specta::specta]
pub async fn delete_all_history(
    history_manager: State<'_, Arc<HistoryManager>>,
    jobs: State<'_, Arc<TranscriptionJobManager>>,
) -> Result<(), String> {
    for id in history_manager.all_ids().map_err(|e| e.to_string())? {
        jobs.cancel(id);
    }
    history_manager
        .delete_all()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Puts a dictation's text on the clipboard: the "Copy" button of the
/// Dictations page. Done here because the window is not allowed to write the
/// clipboard, and so the text does not travel to the window and back.
#[tauri::command]
#[specta::specta]
pub async fn copy_history_entry(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    id: i64,
) -> Result<(), String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let entry = history_manager
        .get_entry_by_id(id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no dictation with id {id}"))?;
    let text = shown_text(
        &entry.transcription_text,
        entry.post_processed_text.as_deref(),
    );
    // The page offers no "Copy" for a dictation without text; neither does
    // this replace what is on the clipboard with nothing.
    if text.is_empty() {
        return Err(format!("dictation {id} has no text"));
    }
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}

/// What a dictation reads as on the Dictations page (`textOf` in
/// useDictations.ts): the cleaned text when there is one, else what was heard.
fn shown_text<'a>(transcription: &'a str, cleaned: Option<&'a str>) -> &'a str {
    match cleaned.map(str::trim) {
        Some(cleaned) if !cleaned.is_empty() => cleaned,
        _ => transcription.trim(),
    }
}

/// Queues the entry to be transcribed again with the current model. Its
/// progress and outcome arrive as `TranscriptionJob` events.
#[tauri::command]
#[specta::specta]
pub fn retry_history_entry_transcription(jobs: State<'_, Arc<TranscriptionJobManager>>, id: i64) {
    jobs.retry(id);
}

/// Transcribes and cleans a dictation the user cancelled, making it an
/// ordinary entry; the entry arrives updated as a `HistoryUpdatePayload`.
#[tauri::command]
#[specta::specta]
pub async fn recover_cancelled_dictation(app: AppHandle, id: i64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::recovery::recover(&app, id, false))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

/// Stops the entry's background transcription: a queued one is dropped, a
/// running one stops after the chunk it is on. The entry keeps the text it
/// had before.
#[tauri::command]
#[specta::specta]
pub fn cancel_history_entry_transcription(jobs: State<'_, Arc<TranscriptionJobManager>>, id: i64) {
    jobs.cancel(id);
}

/// Adds an audio or video file to History and queues its transcription.
/// Fails without adding anything if the file has no audio Handy can read.
#[tauri::command]
#[specta::specta]
pub async fn transcribe_file(
    jobs: State<'_, Arc<TranscriptionJobManager>>,
    path: String,
) -> Result<HistoryEntry, String> {
    let jobs = Arc::clone(&jobs);
    tauri::async_runtime::spawn_blocking(move || jobs.transcribe_file(PathBuf::from(path)))
        .await
        .map_err(|e| format!("Failed to read the file: {}", e))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn update_history_limit(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    limit: usize,
) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.history_limit = limit;
    crate::settings::write_settings(&app, settings);

    history_manager
        .cleanup_old_entries()
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn update_recording_retention_period(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    period: String,
) -> Result<(), String> {
    use crate::settings::RecordingRetentionPeriod;

    let retention_period = match period.as_str() {
        "never" => RecordingRetentionPeriod::Never,
        "preserve_limit" => RecordingRetentionPeriod::PreserveLimit,
        "days3" => RecordingRetentionPeriod::Days3,
        "weeks2" => RecordingRetentionPeriod::Weeks2,
        "months3" => RecordingRetentionPeriod::Months3,
        _ => return Err(format!("Invalid retention period: {}", period)),
    };

    let mut settings = crate::settings::get_settings(&app);
    settings.recording_retention_period = retention_period;
    crate::settings::write_settings(&app, settings);

    history_manager
        .cleanup_old_entries()
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::shown_text;

    #[test]
    fn a_dictation_is_copied_as_the_page_shows_it() {
        assert_eq!(shown_text(" heard ", Some(" Cleaned. ")), "Cleaned.");
        assert_eq!(shown_text(" heard ", Some("  ")), "heard");
        assert_eq!(shown_text(" heard ", Some("")), "heard");
        assert_eq!(shown_text(" heard ", None), "heard");
    }
}
