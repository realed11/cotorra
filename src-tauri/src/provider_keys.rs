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
use std::collections::HashMap;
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

/// Writes a key and reads it back.
fn write_checked(store: &dyn KeyStore, provider_id: &str, key: &str) -> Result<(), String> {
    store.write(provider_id, key)?;
    match store.read(provider_id)? {
        Some(read) if read == key => Ok(()),
        _ => Err("the key read back is not the one written".to_string()),
    }
}

/// The keys of `stored` that are now in `keys`, as they were in the settings.
/// One already in `keys` is replaced: the settings only hold a key that has
/// not been moved, or that an older version saved after the move.
fn copy_keys(stored: &HashMap<String, String>, keys: &dyn KeyStore) -> HashMap<String, String> {
    stored
        .iter()
        .filter(|(_, key)| !key.trim().is_empty())
        .filter(
            |(provider_id, key)| match write_checked(keys, provider_id, key.trim()) {
                Ok(()) => true,
                Err(e) => {
                    warn!("The key of '{provider_id}' stays in the settings: {e}");
                    false
                }
            },
        )
        .map(|(provider_id, key)| (provider_id.clone(), key.clone()))
        .collect()
}

/// Takes `moved` out of the settings, except a key that has changed since.
fn forget(settings: &mut AppSettings, moved: &HashMap<String, String>) {
    settings
        .post_process_api_keys
        .retain(|provider_id, key| moved.get(provider_id) != Some(key));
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
            let stored = settings::get_settings(&app).post_process_api_keys.clone();
            let moved = copy_keys(&stored, &Keychain::of(&app));
            if moved.is_empty() {
                return;
            }
            let mut settings = settings::get_settings(&app);
            forget(&mut settings, &moved);
            match write_now(&app, settings) {
                Ok(()) => info!("Moved {} provider keys to the Keychain", moved.len()),
                Err(e) => warn!("Provider keys are in the Keychain, but {e}"),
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
    blocking(move || {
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
    use std::cell::RefCell;

    /// A Keychain in memory; `broken` refuses that provider's key, and
    /// `garbles` gives back another one.
    #[derive(Default)]
    struct Fake {
        keys: RefCell<HashMap<String, String>>,
        broken: Option<&'static str>,
        garbles: Option<&'static str>,
    }

    impl KeyStore for Fake {
        fn read(&self, id: &str) -> Result<Option<String>, String> {
            if self.garbles == Some(id) {
                return Ok(Some("otra".into()));
            }
            Ok(self.keys.borrow().get(id).cloned())
        }
        fn write(&self, id: &str, key: &str) -> Result<(), String> {
            if self.broken == Some(id) {
                return Err("refused".into());
            }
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
        let moved = copy_keys(&settings.post_process_api_keys, &keys);
        forget(&mut settings, &moved);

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
    fn a_key_changed_during_the_move_is_kept() {
        let keys = Fake::default();
        let stored = settings_with(&[("openai", "ficticia-1")]);
        let moved = copy_keys(&stored.post_process_api_keys, &keys);
        let mut settings = settings_with(&[("openai", "ficticia-nueva")]);
        forget(&mut settings, &moved);
        assert_eq!(
            unmoved(&settings, "openai").as_deref(),
            Some("ficticia-nueva")
        );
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
