//! A data folder of its own for debug builds.
//!
//! With `COTORRA_DATA_DIR` set, a debug build keeps all user data (settings,
//! models, recordings, database, logs) in that folder instead of the app's
//! data directory, so a measurement or a test run never touches the installed
//! app's. Release builds always use the app's data directory.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::Manager;

static PORTABLE_DATA_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
static PREVIOUS_HF_HOME: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Read `COTORRA_DATA_DIR` (debug builds only). Must be called once at startup
/// before Tauri initializes.
pub fn init() {
    let previous_hf_home = std::env::var_os("HF_HOME").map(PathBuf::from);
    let _ = PREVIOUS_HF_HOME.set(previous_hf_home);

    PORTABLE_DATA_DIR.get_or_init(|| {
        // Debug builds: `COTORRA_DATA_DIR` puts all data in that folder, so a
        // measurement (`--dictate-file`) or a test run never reads or writes
        // the installed app's settings, history or logs.
        if cfg!(debug_assertions) {
            if let Some(data_dir) = std::env::var_os("COTORRA_DATA_DIR").map(PathBuf::from) {
                // Going on with the app's own data, or its keys, is what
                // whoever set it meant to avoid.
                // Absolute: a relative one would be taken from the app's.
                let usable =
                    std::fs::create_dir_all(&data_dir).and_then(|()| data_dir.canonicalize());
                let data_dir = usable.unwrap_or_else(|e| {
                    eprintln!(
                        "[portable] COTORRA_DATA_DIR cannot be used ({}): {e}",
                        data_dir.display()
                    );
                    std::process::exit(1);
                });
                let hf_home = hugging_face_home(&data_dir);
                std::env::set_var("HF_HOME", &hf_home);
                eprintln!(
                    "[portable] data dir from COTORRA_DATA_DIR: {}",
                    data_dir.display()
                );
                return Some(data_dir);
            }
        }
        None
    });
}

/// Return the Hugging Face home configured before the data folder redirected it.
///
/// The model manager also looks for models there (or in hf-hub's default
/// cache when it is `None`), so a run with its own data folder finds the
/// models already downloaded without copying multi-gigabyte files. New
/// downloads never go here, but deleting a model removes its copies here too,
/// even though the cache may be shared with other applications.
pub fn previous_hf_home() -> Option<&'static PathBuf> {
    PREVIOUS_HF_HOME.get().and_then(|path| path.as_ref())
}

/// Keep hf-hub downloads inside the data folder. hf-hub appends
/// its own `hub` component to `HF_HOME` for model snapshots and blobs.
fn hugging_face_home(data_dir: &Path) -> PathBuf {
    data_dir.join("huggingface")
}

/// Returns `true` if a data folder of its own is in use.
pub fn is_portable() -> bool {
    PORTABLE_DATA_DIR.get().and_then(|v| v.as_ref()).is_some()
}

/// Get the data folder of its own (if any). Does not require an AppHandle.
pub fn data_dir() -> Option<&'static PathBuf> {
    PORTABLE_DATA_DIR.get().and_then(|v| v.as_ref())
}

/// Replacement for `app.path().app_data_dir()` that honours the data folder.
pub fn app_data_dir(app: &tauri::AppHandle) -> Result<PathBuf, tauri::Error> {
    if let Some(dir) = data_dir() {
        Ok(dir.clone())
    } else {
        app.path().app_data_dir()
    }
}

/// Replacement for `app.path().app_log_dir()` that honours the data folder.
pub fn app_log_dir(app: &tauri::AppHandle) -> Result<PathBuf, tauri::Error> {
    if let Some(dir) = data_dir() {
        Ok(dir.join("logs"))
    } else {
        app.path().app_log_dir()
    }
}

/// Resolve a relative path against the app data directory.
/// Replaces `app.path().resolve(path, BaseDirectory::AppData)`.
pub fn resolve_app_data(app: &tauri::AppHandle, relative: &str) -> Result<PathBuf, tauri::Error> {
    Ok(app_data_dir(app)?.join(relative))
}

/// Get the path to use with `tauri-plugin-store`.
/// Returns an absolute path in the data folder of its own (so the store plugin
/// writes there) or the original relative path otherwise.
pub fn store_path(relative: &str) -> PathBuf {
    if let Some(dir) = data_dir() {
        dir.join(relative)
    } else {
        PathBuf::from(relative)
    }
}

/// Only for directories owned by Cotorra. Open the directory itself before
/// changing its mode, refusing a symbolic link in its place.
pub(crate) fn private_directory(path: &Path) -> std::io::Result<()> {
    use std::fs::{DirBuilder, OpenOptions, Permissions};
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

    DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?;
    dir.set_permissions(Permissions::from_mode(0o700))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_directories_restrict_access_without_following_links() -> std::io::Result<()> {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = tempfile::tempdir()?;
        let path = root.path().join("recordings");
        private_directory(&path)?;
        assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o700);
        let link = root.path().join("linked");
        symlink(&path, &link)?;
        assert!(private_directory(&link).is_err());
        Ok(())
    }

    #[test]
    fn test_hugging_face_home_is_inside_portable_data() {
        let data_dir = Path::new("portable-root").join("Data");

        assert_eq!(hugging_face_home(&data_dir), data_dir.join("huggingface"));
    }
}
