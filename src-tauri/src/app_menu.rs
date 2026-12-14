//! What Cotorra adds to the application menu macOS gives every app: "Check
//! for Updates..." under About, and Settings with Cmd+,. Both are in the
//! tray menu too, but a Mac user looks for them here first, and the tray
//! icon can be hidden.

use log::warn;
use tauri::menu::{MenuItem, MenuItemKind, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::settings;
use crate::tray_i18n::get_tray_translations;

const SETTINGS: &str = "app_settings";
const CHECK_UPDATES: &str = "app_check_updates";

/// The event that opens the settings over the main window, at a section
/// (`"general"`) or where they were left.
pub const OPEN_SETTINGS: &str = "open-settings";

struct Items {
    settings: MenuItem<Wry>,
    check_updates: MenuItem<Wry>,
}

/// Adds the two items after About. Call once, on the main thread, at setup.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let first = app
        .menu()
        .and_then(|menu| menu.items().ok())
        .and_then(|items| items.into_iter().next());
    let Some(MenuItemKind::Submenu(app_menu)) = first else {
        warn!("The application menu has no first submenu; its items are not added");
        return Ok(());
    };
    let current = settings::get_settings(app);
    let strings = get_tray_translations(Some(current.app_language.clone()));
    let check_updates = MenuItem::with_id(
        app,
        CHECK_UPDATES,
        &strings.check_updates,
        settings::update_checks_effectively_enabled(&current),
        None::<&str>,
    )?;
    let settings_item = MenuItem::with_id(app, SETTINGS, &strings.settings, true, Some("Cmd+,"))?;
    app_menu.insert_items(
        &[
            &check_updates,
            &PredefinedMenuItem::separator(app)?,
            &settings_item,
        ],
        1,
    )?;
    app.manage(Items {
        settings: settings_item,
        check_updates,
    });
    Ok(())
}

/// Brings the items in step with the interface language and the update
/// setting. The tray calls it whenever its own menu is rebuilt.
pub fn refresh(app: &AppHandle, locale: &str, update_checks_enabled: bool) {
    let Some(items) = app.try_state::<Items>() else {
        return;
    };
    let strings = get_tray_translations(Some(locale.to_string()));
    let done = items
        .settings
        .set_text(&strings.settings)
        .and_then(|()| items.check_updates.set_text(&strings.check_updates))
        .and_then(|()| items.check_updates.set_enabled(update_checks_enabled));
    if let Err(e) = done {
        warn!("Could not update the application menu: {e}");
    }
}

/// Carries out one of the two items; any other id is not ours.
pub fn handle(app: &AppHandle, id: &str) {
    match id {
        SETTINGS => open_settings(app, None),
        CHECK_UPDATES => crate::check_for_updates(app),
        _ => {}
    }
}

/// Shows the main window with the settings open over it.
/// The event that opens the vocabulary page with its field ready for a term.
pub const ADD_TERM: &str = "add-term";

/// Brings the main window to the front.
pub fn open_window(app: &AppHandle) {
    crate::show_main_window(app);
}

/// Opens the vocabulary page, ready for a term to be typed.
pub fn add_term(app: &AppHandle) {
    crate::show_main_window(app);
    if let Err(e) = app.emit(ADD_TERM, ()) {
        warn!("Could not ask the window for its vocabulary page: {e}");
    }
}

pub fn open_settings(app: &AppHandle, section: Option<&str>) {
    crate::show_main_window(app);
    if let Err(e) = app.emit(OPEN_SETTINGS, section) {
        warn!("Could not ask the window to open its settings: {e}");
    }
}
