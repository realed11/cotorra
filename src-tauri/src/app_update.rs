//! Looking for a newer version and installing it, for the window's update
//! button. The window names no server, proxy or header: every request goes to
//! the address in `tauri.conf.json`, and the window has no permission for the
//! updater plugin's own commands (`window_permissions.rs`).

use crate::settings::{get_settings, update_checks_effectively_enabled};
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Carries how much of the update has been downloaded, from 0 to 100.
const DOWNLOAD_PROGRESS: &str = "update-download-progress";

/// Whether a newer version is published.
#[tauri::command]
#[specta::specta]
pub async fn update_available(app: AppHandle) -> Result<bool, String> {
    Ok(newest(&app).await?.is_some())
}

/// Downloads the newest version and puts it in place of this one, which keeps
/// running until the app restarts. False when nothing newer was found.
#[tauri::command]
#[specta::specta]
pub async fn install_update(app: AppHandle) -> Result<bool, String> {
    let Some(update) = newest(&app).await? else {
        return Ok(false);
    };
    let mut received = 0;
    let mut reported = None;
    update
        .download_and_install(
            |chunk, total| {
                received += chunk as u64;
                let done = percent(received, total);
                if reported != Some(done) {
                    reported = Some(done);
                    let _ = app.emit(DOWNLOAD_PROGRESS, done);
                }
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    Ok(true)
}

async fn newest(app: &AppHandle) -> Result<Option<Update>, String> {
    if !update_checks_effectively_enabled(&get_settings(app)) {
        return Ok(None);
    }
    let updater = app.updater().map_err(|e| e.to_string())?;
    updater.check().await.map_err(|e| e.to_string())
}

/// The share of `total` in `received`, 0 while the server gives no size.
fn percent(received: u64, total: Option<u64>) -> u8 {
    match total {
        Some(total) if total > 0 => (received.saturating_mul(100) / total).min(100) as u8,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::percent;

    #[test]
    fn progress_is_the_share_downloaded_and_reaches_100_only_at_the_end() {
        assert_eq!(percent(0, Some(200)), 0);
        assert_eq!(percent(50, Some(200)), 25);
        assert_eq!(percent(199, Some(200)), 99);
        assert_eq!(percent(200, Some(200)), 100);
    }

    #[test]
    fn progress_stays_within_bounds_when_the_size_is_wrong_or_missing() {
        assert_eq!(percent(300, Some(200)), 100);
        assert_eq!(percent(50, Some(0)), 0);
        assert_eq!(percent(50, None), 0);
    }
}
