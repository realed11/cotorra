//! The cleanup models the app can download, and their files on disk.
//!
//! Both are Apache-2.0 GGUF files on Hugging Face, pinned by revision, size
//! and hash. They live in `cleanup-models/` under the app data directory.

use crate::managers::model::{download_resumable, TransferEvent};
use crate::settings::CleanupModelId;
use anyhow::{Context, Result};
use hf_hub::api::tokio::CancellationToken;
use log::{info, warn};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How a model is prompted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptFormat {
    /// A chat model: system prompt, example turns, then the dictation.
    Chat,
    /// Spokenly's fine-tune: a raw `key: value` prompt ending in `out:`.
    Spokenly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CleanupModel {
    pub id: CleanupModelId,
    pub name: &'static str,
    pub repo: &'static str,
    pub revision: &'static str,
    pub filename: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
    pub format: PromptFormat,
}

pub const MODELS: &[CleanupModel] = &[
    CleanupModel {
        id: CleanupModelId::Gemma4E2b,
        name: "Gemma 4 E2B",
        repo: "unsloth/gemma-4-E2B-it-GGUF",
        revision: "0314792d7f1f7e229411f620751375812bb9faf2",
        filename: "gemma-4-E2B-it-Q4_K_M.gguf",
        size_bytes: 3_106_738_272,
        sha256: "740185b21d22ceb83a11c3aa62ad5842ef32c70f6096d756bbee85a1e4ec34b8",
        format: PromptFormat::Chat,
    },
    CleanupModel {
        id: CleanupModelId::SpokenlyCleanup1,
        name: "Spokenly Cleanup 1",
        repo: "spokenly/cleanup-1-gguf",
        revision: "79936c95e5c0ea9162ae7a435e64cb3127020e36",
        filename: "cleanup-1-q8_0.gguf",
        size_bytes: 639_442_784,
        sha256: "66509e0fe1578d2ac4b0773c79a6c83e8d6f218618dfe11e4532beacd999b6e8",
        format: PromptFormat::Spokenly,
    },
];

pub fn model(id: CleanupModelId) -> &'static CleanupModel {
    MODELS
        .iter()
        .find(|model| model.id == id)
        .expect("every CleanupModelId has a registry entry")
}

impl CleanupModel {
    pub fn url(&self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.repo, self.revision, self.filename
        )
    }

    pub fn path_in(&self, dir: &Path) -> PathBuf {
        dir.join(self.filename)
    }

    fn partial_path_in(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.partial", self.filename))
    }

    /// On disk and whole. The size check keeps a file cut short by a full
    /// disk or a manual copy from being handed to the server.
    pub fn is_downloaded_in(&self, dir: &Path) -> bool {
        self.path_in(dir)
            .metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() == self.size_bytes)
    }

    /// Removes the model and any partial download. `Ok` if there was nothing.
    pub fn delete_in(&self, dir: &Path) -> Result<()> {
        for path in [self.path_in(dir), self.partial_path_in(dir)] {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e).with_context(|| format!("delete {}", path.display())),
            }
        }
        Ok(())
    }
}

/// Below this much memory the 3 GB model leaves too little for everything
/// else, speech model included.
const LARGE_MODEL_MIN_MEMORY: u64 = 16 * 1024 * 1024 * 1024;

/// The Mac's physical memory.
pub fn total_memory_bytes() -> Option<u64> {
    let mut bytes: u64 = 0;
    let mut size = std::mem::size_of::<u64>();
    // SAFETY: `hw.memsize` is a 64-bit integer; `bytes` and `size` describe a
    // buffer of exactly that size, and the name is NUL-terminated.
    let status = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut bytes as *mut u64).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0 && bytes > 0).then_some(bytes)
}

pub fn default_model_for_memory(bytes: Option<u64>) -> CleanupModelId {
    match bytes {
        Some(bytes) if bytes >= LARGE_MODEL_MIN_MEMORY => CleanupModelId::Gemma4E2b,
        // Unknown memory gets the model that fits anywhere.
        _ => CleanupModelId::SpokenlyCleanup1,
    }
}

/// The model a fresh install uses on this Mac.
pub fn default_model() -> CleanupModelId {
    default_model_for_memory(total_memory_bytes())
}

/// A dropped connection or a CDN blip should not cost the user a 3 GB
/// download: each attempt resumes the partial file.
const DOWNLOAD_ATTEMPTS: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_secs(2);

/// Downloads `model` into `dir`, resuming a partial file. `Ok(false)` when
/// cancelled, with the partial kept.
pub async fn download(
    model: &CleanupModel,
    dir: &Path,
    cancel: &CancellationToken,
    on_event: &(dyn Fn(TransferEvent) + Send + Sync),
) -> Result<bool> {
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    if model.is_downloaded_in(dir) {
        return Ok(true);
    }
    let partial = model.partial_path_in(dir);
    let url = model.url();

    let mut attempt = 1;
    loop {
        let result = download_resumable(
            model.name,
            &url,
            &partial,
            model.size_bytes,
            model.sha256,
            cancel,
            on_event,
        )
        .await;
        match result {
            Ok(true) => break,
            Ok(false) => return Ok(false),
            Err(e) if attempt < DOWNLOAD_ATTEMPTS && !cancel.is_cancelled() => {
                warn!(
                    "Download of {} failed (attempt {attempt} of {DOWNLOAD_ATTEMPTS}): {e:#}",
                    model.name
                );
                attempt += 1;
                tokio::select! {
                    _ = tokio::time::sleep(RETRY_DELAY) => {}
                    _ = cancel.cancelled() => return Ok(false),
                }
            }
            Err(e) => return Err(e),
        }
    }

    let path = model.path_in(dir);
    std::fs::rename(&partial, &path)
        .with_context(|| format!("move the download to {}", path.display()))?;
    info!("Downloaded {} to {}", model.name, path.display());
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_id_is_in_the_registry() {
        for id in [CleanupModelId::Gemma4E2b, CleanupModelId::SpokenlyCleanup1] {
            assert_eq!(model(id).id, id);
        }
        assert_eq!(MODELS.len(), 2);
    }

    #[test]
    fn urls_are_pinned_to_a_revision() {
        assert_eq!(
            model(CleanupModelId::SpokenlyCleanup1).url(),
            "https://huggingface.co/spokenly/cleanup-1-gguf/resolve/79936c95e5c0ea9162ae7a435e64cb3127020e36/cleanup-1-q8_0.gguf"
        );
        for model in MODELS {
            assert_eq!(model.revision.len(), 40);
            assert_eq!(model.sha256.len(), 64);
        }
    }

    #[test]
    fn the_default_follows_the_memory() {
        const GB: u64 = 1024 * 1024 * 1024;
        assert_eq!(
            default_model_for_memory(Some(8 * GB)),
            CleanupModelId::SpokenlyCleanup1
        );
        assert_eq!(
            default_model_for_memory(Some(16 * GB)),
            CleanupModelId::Gemma4E2b
        );
        assert_eq!(
            default_model_for_memory(Some(64 * GB)),
            CleanupModelId::Gemma4E2b
        );
        assert_eq!(
            default_model_for_memory(None),
            CleanupModelId::SpokenlyCleanup1
        );
    }

    #[test]
    fn this_mac_reports_its_memory() {
        assert!(total_memory_bytes().is_some_and(|bytes| bytes >= 1024 * 1024 * 1024));
    }

    #[test]
    fn a_model_is_downloaded_only_at_its_full_size() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let model = CleanupModel {
            size_bytes: 4,
            ..*model(CleanupModelId::SpokenlyCleanup1)
        };
        assert!(!model.is_downloaded_in(dir.path()));
        std::fs::write(model.path_in(dir.path()), b"ab").expect("write");
        assert!(!model.is_downloaded_in(dir.path()));
        std::fs::write(model.path_in(dir.path()), b"abcd").expect("write");
        assert!(model.is_downloaded_in(dir.path()));
    }

    #[test]
    fn deleting_removes_the_model_and_its_partial() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let model = model(CleanupModelId::SpokenlyCleanup1);
        // Nothing there is fine.
        model.delete_in(dir.path()).expect("delete nothing");
        std::fs::write(model.path_in(dir.path()), b"x").expect("write");
        std::fs::write(model.partial_path_in(dir.path()), b"x").expect("write");
        model.delete_in(dir.path()).expect("delete");
        assert!(!model.path_in(dir.path()).exists());
        assert!(!model.partial_path_in(dir.path()).exists());
    }
}
