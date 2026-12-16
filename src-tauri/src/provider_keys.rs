//! The post-processing providers' keys, in the macOS Keychain.
//!
//! Versions up to 0.1.8 wrote them in `settings_store.json` as plain text.
//! [`move_to_keychain`] takes each one out of there once it has been read
//! back from the Keychain, and not before: a key the Keychain refuses stays
//! where it was, still works, and is tried again on the next launch.
//!
//! The window is never told a key, only which providers have one
//! ([`saved`]): it is typed there, goes to [`change`], and is read here when
//! a request needs it.
//!
//! A key belongs to the copy of the app that wrote it: the Keychain service
//! carries the bundle's identifier, so a beta does not touch the app's, and
//! the data folder when it is another one (`COTORRA_DATA_DIR`), so a test run
//! does not either.

use crate::settings::{self, AppSettings};
use log::{info, warn};
use security_framework::item::{ItemClass, ItemSearchOptions};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25300;

/// Where keys are kept, one per provider id. Errors say what failed, never
/// the key.
trait KeyStore {
    fn read(&self, provider_id: &str) -> Result<Option<String>, String>;
    fn write(&self, provider_id: &str, key: &str) -> Result<(), String>;
    fn delete(&self, provider_id: &str) -> Result<(), String>;
    /// Whether there is a key, without reading it: the Keychain may ask the
    /// user before it gives one.
    fn has(&self, provider_id: &str) -> Result<bool, String>;
}

struct Keychain {
    service: String,
}

impl Keychain {
    fn of(app: &AppHandle) -> Self {
        let identifier = &app.config().identifier;
        let service = match crate::portable::data_dir() {
            Some(dir) => format!("{identifier} {}", dir.display()),
            None => identifier.clone(),
        };
        Self { service }
    }
}

fn found<T>(result: Result<T, security_framework::base::Error>) -> Result<Option<T>, String> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(format!("the Keychain answered {}: {e}", e.code())),
    }
}

impl KeyStore for Keychain {
    fn read(&self, provider_id: &str) -> Result<Option<String>, String> {
        found(get_generic_password(&self.service, provider_id))?
            .map(|key| String::from_utf8(key).map_err(|_| "the key is not text".to_string()))
            .transpose()
    }

    fn write(&self, provider_id: &str, key: &str) -> Result<(), String> {
        found(set_generic_password(
            &self.service,
            provider_id,
            key.as_bytes(),
        ))?
        .ok_or_else(|| "the Keychain did not take the key".to_string())
    }

    fn delete(&self, provider_id: &str) -> Result<(), String> {
        found(delete_generic_password(&self.service, provider_id)).map(|_| ())
    }

    fn has(&self, provider_id: &str) -> Result<bool, String> {
        let items = ItemSearchOptions::new()
            .class(ItemClass::generic_password())
            .service(&self.service)
            .account(provider_id)
            .load_attributes(true)
            .search();
        Ok(found(items)?.is_some_and(|items| !items.is_empty()))
    }
}

/// Writes a key and reads it back. When that fails the key there was before
/// is put back, so a replacement that goes wrong does not take it away.
fn write_checked(store: &dyn KeyStore, provider_id: &str, key: &str) -> Result<(), String> {
    let before = store.read(provider_id)?;
    let written = store
        .write(provider_id, key)
        .and_then(|()| match store.read(provider_id)? {
            Some(read) if read == key => Ok(()),
            _ => Err("the key read back is not the one written".to_string()),
        });
    written.map_err(|e| {
        let restored = match before {
            Some(before) => store.write(provider_id, &before),
            None => store.delete(provider_id),
        };
        match restored {
            Ok(()) => e,
            Err(restore) => format!("{e}; nor could what was there be put back: {restore}"),
        }
    })
}

/// One change of the keys at a time, whether the move at launch or an edit.
/// Holds, per provider, the turn of the last edit made.
static CHANGES: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

/// The turn of each edit, taken when the window asks for it: the threads that
/// make them may start in another order.
static TURNS: AtomicU64 = AtomicU64::new(1);

/// Runs `edit`, unless a later edit of the same provider is already made.
fn in_turn(
    made: &mut BTreeMap<String, u64>,
    provider_id: &str,
    turn: u64,
    edit: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if made.get(provider_id).is_some_and(|last| *last > turn) {
        return Ok(());
    }
    edit()?;
    made.insert(provider_id.to_string(), turn);
    Ok(())
}

fn changes() -> MutexGuard<'static, BTreeMap<String, u64>> {
    CHANGES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Puts the key `settings` hold for `provider_id` in `keys` and takes it out
/// of them. Whether it did; a key that could not be moved stays. One already
/// in `keys` is replaced: the settings only hold a key that has not been
/// moved, or that an older version saved after the move.
fn move_key(settings: &mut AppSettings, provider_id: &str, keys: &dyn KeyStore) -> bool {
    let Some(key) = unmoved(settings, provider_id) else {
        return false;
    };
    match write_checked(keys, provider_id, &key) {
        Ok(()) => settings.post_process_api_keys.remove(provider_id).is_some(),
        Err(e) => {
            warn!("The key of '{provider_id}' stays in the settings: {e}");
            false
        }
    }
}

/// Writes the settings to disk now, so that a key taken out of them is not
/// left in the file until the store gets round to it.
fn write_now(app: &AppHandle, settings: AppSettings) -> Result<(), String> {
    settings::write_settings(app, settings);
    app.store(crate::portable::store_path(settings::SETTINGS_STORE_PATH))
        .and_then(|store| store.save())
        .map_err(|e| format!("the settings could not be saved: {e}"))
}

/// Moves the keys an older version left in the settings, on a thread of its
/// own: a locked Keychain asks for its password and waits for the answer.
pub fn move_to_keychain(app: &AppHandle) {
    if settings::get_settings(app)
        .post_process_api_keys
        .values()
        .all(|key| key.trim().is_empty())
    {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("provider-keys".into())
        .spawn(move || {
            let keys = Keychain::of(&app);
            let stored = settings::get_settings(&app).post_process_api_keys.clone();
            for provider_id in stored.keys() {
                // Read again with the turn taken: an edit may have gone first,
                // and then there is nothing left to move.
                let _changes = changes();
                let mut moved = settings::get_settings(&app);
                if !move_key(&mut moved, provider_id, &keys) {
                    continue;
                }
                // What was written while the Keychain answered is kept.
                let mut settings = settings::get_settings(&app);
                settings.post_process_api_keys = moved.post_process_api_keys;
                match write_now(&app, settings) {
                    Ok(()) => info!("Moved the key of '{provider_id}' to the Keychain"),
                    Err(e) => warn!("The key of '{provider_id}' is in the Keychain, but {e}"),
                }
            }
        });
    if let Err(e) = spawned {
        warn!("Could not start moving the provider keys: {e}");
    }
}

/// The key left in the settings, if it has not been moved.
fn unmoved(settings: &AppSettings, provider_id: &str) -> Option<String> {
    settings
        .post_process_api_keys
        .get(provider_id)
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| format!("the Keychain could not be asked: {e}"))?
}

/// The key of `provider_id` for a request; empty when it has none.
pub async fn read(
    app: &AppHandle,
    settings: &AppSettings,
    provider_id: &str,
) -> Result<String, String> {
    if let Some(key) = unmoved(settings, provider_id) {
        return Ok(key);
    }
    let keys = Keychain::of(app);
    let provider_id = provider_id.to_string();
    blocking(move || Ok(keys.read(&provider_id)?.unwrap_or_default())).await
}

/// Keeps `key` for `provider_id`, or deletes the one there is when it is
/// empty. A key the Keychain does not take is not kept anywhere.
pub async fn change(app: &AppHandle, provider_id: String, key: String) -> Result<(), String> {
    let app = app.clone();
    let turn = TURNS.fetch_add(1, Ordering::SeqCst);
    blocking(move || {
        in_turn(&mut changes(), &provider_id, turn, || {
            let keys = Keychain::of(&app);
            match key.trim() {
                "" => keys.delete(&provider_id)?,
                key => write_checked(&keys, &provider_id, key)?,
            }
            let mut settings = settings::get_settings(&app);
            if settings
                .post_process_api_keys
                .remove(&provider_id)
                .is_some()
            {
                write_now(&app, settings)?;
            }
            Ok(())
        })
    })
    .await
}

/// The providers with a key, for the window.
pub async fn saved(app: &AppHandle) -> Result<Vec<String>, String> {
    let app = app.clone();
    blocking(move || {
        let keys = Keychain::of(&app);
        let settings = settings::get_settings(&app);
        settings
            .post_process_providers
            .iter()
            .map(|provider| provider.id.clone())
            .filter_map(|id| match unmoved(&settings, &id) {
                Some(_) => Some(Ok(id)),
                None => keys.has(&id).map(|has| has.then_some(id)).transpose(),
            })
            .collect()
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    /// A Keychain in memory; `broken` refuses that provider's key, and
    /// `garbles` gives back another one once, after it is written.
    #[derive(Default)]
    struct Fake {
        keys: RefCell<HashMap<String, String>>,
        broken: Option<&'static str>,
        garbles: Option<&'static str>,
        garbled: Cell<bool>,
    }

    impl KeyStore for Fake {
        fn read(&self, id: &str) -> Result<Option<String>, String> {
            if self.garbled.take() {
                return Ok(Some("otra".into()));
            }
            Ok(self.keys.borrow().get(id).cloned())
        }
        fn write(&self, id: &str, key: &str) -> Result<(), String> {
            if self.broken == Some(id) {
                return Err("refused".into());
            }
            self.garbled.set(self.garbles == Some(id));
            self.keys.borrow_mut().insert(id.into(), key.into());
            Ok(())
        }
        fn delete(&self, id: &str) -> Result<(), String> {
            self.keys.borrow_mut().remove(id);
            Ok(())
        }
        fn has(&self, id: &str) -> Result<bool, String> {
            Ok(self.keys.borrow().contains_key(id))
        }
    }

    fn settings_with(keys: &[(&str, &str)]) -> AppSettings {
        let mut settings = AppSettings::default();
        for (id, key) in keys {
            settings
                .post_process_api_keys
                .insert(id.to_string(), key.to_string());
        }
        settings
    }

    #[test]
    fn a_key_leaves_the_settings_only_once_it_reads_back() {
        let keys = Fake {
            broken: Some("groq"),
            garbles: Some("custom"),
            ..Fake::default()
        };
        let mut settings = settings_with(&[
            ("openai", " ficticia-1 "),
            ("anthropic", ""),
            ("groq", "ficticia-2"),
            ("custom", "ficticia-3"),
        ]);
        for id in ["openai", "anthropic", "groq", "custom"] {
            assert_eq!(move_key(&mut settings, id, &keys), id == "openai");
        }

        assert_eq!(keys.read("openai").unwrap().as_deref(), Some("ficticia-1"));
        assert_eq!(unmoved(&settings, "openai"), None);
        // The refused one and the one that came back different still work.
        assert_eq!(unmoved(&settings, "groq").as_deref(), Some("ficticia-2"));
        assert_eq!(unmoved(&settings, "custom").as_deref(), Some("ficticia-3"));
        assert!(!keys.has("anthropic").unwrap());
        // What is left on disk holds the key that moved nowhere.
        let stored = serde_json::to_string(&settings).unwrap();
        assert!(!stored.contains("ficticia-1"));
    }

    #[test]
    fn a_key_edited_before_its_move_is_not_written_back() {
        // An edit takes the old key out of the settings, so the move, which
        // reads them again, has nothing to write over the new one.
        let keys = Fake::default();
        keys.write("openai", "ficticia-nueva").unwrap();
        let mut settings = settings_with(&[]);
        assert!(!move_key(&mut settings, "openai", &keys));
        assert_eq!(
            keys.read("openai").unwrap().as_deref(),
            Some("ficticia-nueva")
        );
    }

    #[test]
    fn a_replacement_that_fails_leaves_the_key_there_was() {
        let keys = Fake {
            garbles: Some("openai"),
            ..Fake::default()
        };
        keys.keys
            .borrow_mut()
            .insert("openai".into(), "ficticia-1".into());
        let error = write_checked(&keys, "openai", "ficticia-2").unwrap_err();
        assert!(!error.contains("ficticia"));
        assert_eq!(
            keys.keys.borrow().get("openai").map(String::as_str),
            Some("ficticia-1")
        );
        // And nothing where there was nothing.
        let keys = Fake {
            garbles: Some("groq"),
            ..Fake::default()
        };
        assert!(write_checked(&keys, "groq", "ficticia-2").is_err());
        assert!(!keys.has("groq").unwrap());
    }

    #[test]
    fn the_last_edit_asked_for_wins() {
        let mut made = BTreeMap::new();
        let done = RefCell::new(Vec::new());
        let mut edit = |id: &str, turn| {
            in_turn(&mut made, id, turn, || {
                done.borrow_mut().push(turn);
                Ok(())
            })
        };
        edit("openai", 2).unwrap();
        edit("openai", 1).unwrap();
        edit("groq", 1).unwrap();
        edit("openai", 3).unwrap();
        assert_eq!(*done.borrow(), [2, 1, 3]);
    }

    #[test]
    fn the_settings_a_window_gets_hold_no_key() {
        let settings = settings_with(&[("openai", "ficticia-1")]).for_window();
        assert!(!serde_json::to_string(&settings)
            .unwrap()
            .contains("ficticia-1"));
    }

    /// With made-up keys, under a service of its own that it empties.
    #[test]
    #[ignore = "writes to the login Keychain"]
    fn the_real_keychain_keeps_and_deletes_a_key() {
        let keys = Keychain {
            service: format!("dev.cotorra.test.{}", std::process::id()),
        };
        assert_eq!(keys.read("openai"), Ok(None));
        assert_eq!(keys.has("openai"), Ok(false));
        assert_eq!(keys.delete("openai"), Ok(()));
        assert_eq!(write_checked(&keys, "openai", "ficticia-1"), Ok(()));
        assert_eq!(write_checked(&keys, "openai", "ficticia-ñ-2"), Ok(()));
        assert_eq!(keys.has("openai"), Ok(true));
        assert_eq!(keys.has("anthropic"), Ok(false));
        assert_eq!(keys.delete("openai"), Ok(()));
        assert_eq!(keys.read("openai"), Ok(None));
    }
}
