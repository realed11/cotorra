//! What is on screen where a dictation is going to land.
//!
//! The cleanup model writes better when it knows the app, whether the
//! cursor sits in the middle of a sentence, and how the names around the
//! cursor are spelled. All of it comes from the macOS Accessibility API and
//! the clipboard, never from a screenshot. A password field skips both the
//! field and the clipboard. Only the identity is kept for excluded apps and
//! password managers ([`is_excluded`]): nothing is read from it at all.
//!
//! What is read is private. It goes into the cleanup's prompt and nowhere
//! else: never to a log (which counts what was found, never the text) and
//! never to disk. Of the window title, the text around the cursor, the
//! selection and the clipboard, only the names they hold are kept
//! ([`names_in`]); the cleanup tells the model only those a piece of the
//! dictation may have said, as it does with the dictionary.
//!
//! The reads are messages to the other app, so [`capture`] blocks for as long
//! as that app takes to answer (bounded by [`MESSAGING_TIMEOUT`] each): call
//! it off the main thread and off the path to the paste.

use crate::frontmost_app;
use crate::settings::ExcludedApp;
use log::debug;
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSPasteboard, NSPasteboardTypeString, NSWorkspace,
};
use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFBoolean, CFNumber, CFRange, CFRetained, CFString, CFType};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// How long one read waits for the other app. The system's default is six
/// seconds, which a hung app would spend in full on every attribute.
pub(crate) const MESSAGING_TIMEOUT: f32 = 0.3;

/// How long an app whose accessibility was just turned on is given to name
/// its focused element ([`wake`]). Chromium builds its tree in the
/// background: measured on an M4, T3 Code (Electron) and Brave both took
/// between 2 and 4 s.
const WAKE_WAIT: Duration = Duration::from_secs(5);

/// How often the focused element is asked for meanwhile.
const WAKE_POLL: Duration = Duration::from_millis(100);

/// Chromium browsers. They have no `AXManualAccessibility`, and turn their
/// accessibility on for `AXEnhancedUserInterface` instead, the switch
/// VoiceOver sets. Every AppKit app has that attribute and some change how
/// their windows behave under it, so it is set on these alone.
const CHROMIUM_BROWSERS: &[&str] = &[
    "com.google.Chrome",
    "com.google.Chrome.beta",
    "com.google.Chrome.dev",
    "com.google.Chrome.canary",
    "org.chromium.Chromium",
    "com.brave.Browser",
    "com.brave.Browser.beta",
    "com.brave.Browser.nightly",
    "com.microsoft.edgemac",
    "company.thebrowser.Browser",
    "company.thebrowser.dia",
    "com.vivaldi.Vivaldi",
    "com.operasoftware.Opera",
    "ai.perplexity.comet",
    "com.openai.atlas",
];

/// The apps already asked to turn their accessibility on, by pid, so each is
/// asked and waited for once. Electron's attribute reads false even while
/// it is on, so the app cannot be asked whether it was.
static WOKEN: Mutex<Vec<i32>> = Mutex::new(Vec::new());

/// More pids than apps a session wakes; the oldest is forgotten first.
const WOKEN_MAX: usize = 64;

/// How long to wait for the main thread to name the frontmost app.
const FRONTMOST_TIMEOUT: Duration = Duration::from_millis(500);

/// UTF-16 units read before the cursor: the few hundred characters the prompt
/// keeps, with room for what [`continuation`] trims.
const BEFORE_UNITS: isize = 600;

/// Longest selection kept, in characters.
const SELECTION_CHARS: usize = 2000;

/// A field's whole value is only fetched to find the text before the cursor
/// when the field cannot return a range, and only below this many characters.
const WHOLE_VALUE_MAX_CHARS: i64 = 50_000;

/// UTF-16 units read after the cursor, for the names there.
const AFTER_UNITS: isize = 600;

/// Longest clipboard text looked at for names, in characters.
const CLIPBOARD_CHARS: usize = 2000;

/// The most names kept from what is around the cursor. The cleanup offers a
/// piece only those it may have said, and caps the list it sends.
const MAX_NAMES: usize = 60;

/// Apps never read, whatever the settings say: password managers and
/// Keychain Access. Their windows hold secrets, not text worth a name.
const ALWAYS_EXCLUDED: &[&str] = &[
    "com.apple.keychainaccess",
    "com.apple.Passwords",
    "com.1password.1password",
    "com.agilebits.onepassword7",
    "com.agilebits.onepassword-osx",
    "com.bitwarden.desktop",
    "org.keepassxc.keepassxc",
    "com.lastpass.LastPass",
    "com.dashlane.dashlanephonefinal",
    "me.proton.pass.electron",
    "com.enpass.Enpass",
];

/// Pasteboard types that mark a copy as private or as no one's text: a
/// password manager's, or one written by an app for itself (Cotorra's own
/// paste carries them too).
pub(crate) const PRIVATE_PASTEBOARD_TYPES: &[&str] = &[
    "org.nspasteboard.ConcealedType",
    "org.nspasteboard.TransientType",
    "org.nspasteboard.AutoGeneratedType",
    "com.agilebits.onepassword",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DictationContext {
    pub app_name: String,
    pub bundle_id: String,
    pub window_title: Option<String>,
    /// The end of the text before the cursor, or before the selection the
    /// dictation will replace.
    pub text_before_cursor: Option<String>,
    /// The start of the text after the cursor, or after the selection the
    /// dictation will replace.
    pub text_after_cursor: Option<String>,
    pub selected_text: Option<String>,
    /// Nothing comes before the cursor: it sits at the very start of the
    /// field, or the field shows only its placeholder.
    pub at_field_start: bool,
    /// The focused field hides its text (a password field); nothing was read
    /// from it.
    pub secure_field: bool,
    /// Names and terms written around the cursor: in the window title, the
    /// text before and after it, the selection and the clipboard. Closest to
    /// the cursor first. See [`names_in`].
    pub names: Vec<String>,
    /// The app is one whose content is never read ([`is_excluded`]): only
    /// its name and bundle id are here.
    pub excluded: bool,
}

/// Whether nothing may be read from the app `bundle_id`: the user excluded
/// it, or it is a password manager.
pub fn is_excluded(bundle_id: &str, excluded: &[ExcludedApp]) -> bool {
    ALWAYS_EXCLUDED
        .iter()
        .any(|id| id.eq_ignore_ascii_case(bundle_id))
        || excluded
            .iter()
            .any(|app| app.bundle_id.eq_ignore_ascii_case(bundle_id))
}

/// The context of the app the user is dictating into, or `None` when no
/// other app is in front. Without the Accessibility permission, or in an app
/// that exposes nothing, only the app's name and bundle id are filled in.
///
/// Call only while the setting that lets the cleanup use the app's context is
/// on; an excluded app ([`is_excluded`]) is not read even then.
///
/// An Electron app or a Chromium browser names no focused element until an
/// assistive app turns its accessibility on. The first read of such an app
/// does ([`wake`]), and with `wait_for_wake` waits up to [`WAKE_WAIT`] for
/// the field to appear: pass it where the caller is not holding anything up
/// (the read as a recording starts runs on its own thread).
pub fn capture(app: &AppHandle, wait_for_wake: bool) -> Option<DictationContext> {
    let identity = frontmost_identity(app)?;
    let settings = crate::settings::get_settings(app);
    if !settings.cleanup_use_context {
        return None;
    }
    if is_excluded(&identity.bundle_id, &settings.context_excluded_apps) {
        return Some(DictationContext {
            app_name: identity.name,
            bundle_id: identity.bundle_id,
            excluded: true,
            ..DictationContext::default()
        });
    }

    let focus = read_focus(identity.pid, &identity.bundle_id, wait_for_wake);
    // Beside a password field the clipboard may hold that password.
    let clipboard = if focus.secure_field {
        None
    } else {
        read_clipboard(app)
    };
    let names = if focus.secure_field {
        Vec::new()
    } else {
        names_near(&focus, clipboard.as_deref())
    };
    Some(DictationContext {
        app_name: identity.name,
        bundle_id: identity.bundle_id,
        window_title: focus.window_title,
        text_before_cursor: focus.text_before_cursor,
        text_after_cursor: focus.text_after_cursor,
        selected_text: focus.selected_text,
        at_field_start: focus.at_field_start,
        secure_field: focus.secure_field,
        names,
        excluded: false,
    })
}

/// The names around the cursor, closest first: before it (from the cursor
/// back), after it, the selection, the window title, the clipboard.
fn names_near(focus: &Focus, clipboard: Option<&str>) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(before) = &focus.text_before_cursor {
        let mut found = names_in(before);
        found.reverse();
        names.extend(found);
    }
    for text in [
        focus.text_after_cursor.as_deref(),
        focus.selected_text.as_deref(),
        focus.window_title.as_deref(),
        clipboard,
    ]
    .into_iter()
    .flatten()
    {
        names.extend(names_in(text));
    }
    let mut seen = std::collections::HashSet::new();
    names.retain(|name| seen.insert(name.clone()));
    names.truncate(MAX_NAMES);
    names
}

/// The clipboard's text, unless it is marked private or there is none.
/// AppKit's pasteboard is read on the main thread, so this waits for it.
fn read_clipboard(app: &AppHandle) -> Option<String> {
    let (sender, receiver) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = sender.send(clipboard_text());
    })
    .ok()?;
    receiver.recv_timeout(FRONTMOST_TIMEOUT).ok()?
}

fn clipboard_text() -> Option<String> {
    let pasteboard = NSPasteboard::generalPasteboard();
    read_public_copy(
        || pasteboard.changeCount(),
        || {
            Some(
                pasteboard
                    .types()?
                    .iter()
                    .map(|kind| kind.to_string())
                    .collect(),
            )
        },
        || {
            // SAFETY: NSPasteboardTypeString is a read-only framework static.
            let text = pasteboard.stringForType(unsafe { NSPasteboardTypeString })?;
            Some(text.to_string().chars().take(CLIPBOARD_CHARS).collect())
        },
    )
}

// A password manager can replace a public copy between reading its types
// and reading its text. Never use text whose marks we could not verify.
fn read_public_copy(
    revision: impl Fn() -> isize,
    types: impl FnOnce() -> Option<Vec<String>>,
    read: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let before = revision();
    if is_private_copy(&types()?) || before != revision() {
        return None;
    }
    let text = read()?;
    (before == revision()).then_some(text)
}

/// Whether a copy with these pasteboard types is one never to read.
fn is_private_copy(types: &[String]) -> bool {
    types
        .iter()
        .any(|kind| PRIVATE_PASTEBOARD_TYPES.contains(&kind.as_str()))
}

/// Words a careful typist would copy letter by letter from around the
/// cursor rather than spell from the sound: proper names ("Ainhoa", "García",
/// "Londres"), words with capitals inside ("GitHub", "iPhone", "API") and
/// code identifiers ("auth_token", "Next.js", "index.ts").
///
/// A capitalised word counts inside a sentence or on a line of its own
/// (a chat sender). A sentence opener otherwise needs capitals inside.
/// Words of fewer than three letters never count.
pub fn names_in(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let multiline = text.contains(['\n', '\r']);
    for line in text.split(['\n', '\r']) {
        let tokens = line.split_whitespace();
        let sender = multiline
            && tokens.clone().take(4).count() <= 3
            && tokens.clone().all(|word| {
                word.starts_with(char::is_uppercase) && word.chars().all(char::is_alphabetic)
            });
        let mut sentence_start = !sender;
        for raw in tokens {
            let word = raw
                .trim_matches(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.' || c == '-'));
            let word = word
                .trim_end_matches(['.', '-'])
                .trim_start_matches(['.', '-']);
            let letters = word.chars().filter(|c| c.is_alphabetic()).count();
            let starts_upper = word.chars().next().is_some_and(char::is_uppercase);
            let inner_upper = word.chars().skip(1).any(char::is_uppercase);
            let identifier = word.contains(['_', '.'])
                && word
                    .split(['_', '.'])
                    .all(|part| !part.is_empty() && part.chars().all(char::is_alphanumeric));
            let name =
                letters >= 3 && (inner_upper || identifier || (starts_upper && !sentence_start));
            if name && !word.chars().all(|c| c.is_ascii_digit()) {
                names.push(word.to_string());
            }
            sentence_start = raw
                .trim_end_matches(['"', '\'', '”', '»', ')'])
                .ends_with(['.', '?', '!', '…', ':']);
        }
    }
    names
}

/// The app in front, unless it is this one. AppKit names it, and AppKit
/// belongs to the main thread, so this waits for the main thread: call it from
/// a worker.
pub fn frontmost_identity(app: &AppHandle) -> Option<frontmost_app::AppIdentity> {
    let (sender, receiver) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = sender.send(frontmost_app::identity());
    })
    .ok()?;
    receiver.recv_timeout(FRONTMOST_TIMEOUT).ok()?
}

/// The apps open now that the user may exclude: those with a window and a
/// bundle id, other than this one, by name. AppKit: call on the main thread.
pub fn running_apps() -> Vec<ExcludedApp> {
    let own = std::process::id() as i32;
    let mut apps: Vec<ExcludedApp> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| {
            app.activationPolicy() == NSApplicationActivationPolicy::Regular
                && app.processIdentifier() != own
        })
        .filter_map(|app| {
            let bundle_id = app.bundleIdentifier()?.to_string();
            let name = app
                .localizedName()
                .map_or_else(|| bundle_id.clone(), |name| name.to_string());
            Some(ExcludedApp { bundle_id, name })
        })
        .collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps.dedup_by(|a, b| a.bundle_id == b.bundle_id);
    apps
}

/// Whether the focused element of an app can take a paste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteTarget {
    /// A text field, or something inside one.
    Editable,
    /// The focus is on something that holds no text for certain: a file
    /// list, a button. Or the app has no window at all.
    NotEditable,
    /// Accessibility could not tell. A paste goes ahead: holding back a
    /// dictation the user aimed at a field is worse than a paste into
    /// nothing.
    Unknown,
}

/// Text-editing roles. Anything else counts as editable only if it reports a
/// text selection.
const TEXT_ROLES: &[&str] = &["AXTextField", "AXTextArea", "AXComboBox"];

/// Roles that hold no text, the only ones a paste is held back for. A role
/// missing here (a group, a scroll area, a table, the window itself) says
/// nothing: apps that draw their own text report one of those with the
/// cursor in a field, and a spreadsheet takes a paste on a selected cell.
const NON_TEXT_ROLES: &[&str] = &[
    "AXOutline",
    "AXList",
    "AXBrowser",
    "AXButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXPopUpButton",
    "AXMenuButton",
    "AXDisclosureTriangle",
    "AXSlider",
    "AXImage",
];

/// How many parents of the focused element are asked, for a focus that lands
/// on a part of a text field rather than the field itself.
const EDITABLE_ANCESTORS: usize = 8;

/// What one element says about itself, on the way up from the focused one.
struct Link {
    role: Option<String>,
    has_selection: bool,
}

/// Where a paste would land, from the focused element (first) and its
/// parents. Only [`NON_TEXT_ROLES`] on the focused element itself, outside
/// web content, means there is no field.
fn judge(links: impl IntoIterator<Item = Link>) -> PasteTarget {
    let mut focused_role = None;
    for (depth, link) in links.into_iter().take(EDITABLE_ANCESTORS + 1).enumerate() {
        if depth == 0 {
            focused_role.clone_from(&link.role);
        }
        let role = link.role.as_deref();
        // Past the field's own window nothing is a field any more, and an
        // application element may answer for its whole UI (Finder reports a
        // text selection on itself while a file list has the focus).
        if matches!(role, Some("AXWindow" | "AXApplication")) {
            break;
        }
        if role.is_some_and(|role| TEXT_ROLES.contains(&role)) || link.has_selection {
            return PasteTarget::Editable;
        }
        // A page may take text where its accessibility tree shows none.
        if role == Some("AXWebArea") {
            return PasteTarget::Unknown;
        }
    }
    match focused_role {
        Some(role) if NON_TEXT_ROLES.contains(&role.as_str()) => PasteTarget::NotEditable,
        _ => PasteTarget::Unknown,
    }
}

/// `focused` and its parents as [`Link`]s, each read only when asked for.
fn links(focused: CFRetained<AXUIElement>) -> impl Iterator<Item = Link> {
    let mut element = Some(focused);
    let mut first = true;
    std::iter::from_fn(move || {
        if !std::mem::take(&mut first) {
            element = element
                .take()
                .and_then(|child| element_attribute(&child, "AXParent"));
        }
        let element = element.as_ref()?;
        // SAFETY: `element` is a valid element.
        unsafe { element.set_messaging_timeout(MESSAGING_TIMEOUT) };
        let role = string_attribute(element, "AXRole");
        let settled = role.as_deref().is_some_and(|role| {
            TEXT_ROLES.contains(&role) || matches!(role, "AXWindow" | "AXApplication")
        });
        Some(Link {
            has_selection: !settled && selected_range(element).is_some(),
            role,
        })
    })
}

/// Where a paste into the app `pid` would land. Never reads the text itself.
pub fn paste_target(pid: i32) -> PasteTarget {
    // SAFETY: as in `read_focus`.
    let app = unsafe { AXUIElement::new_application(pid) };
    // SAFETY: `app` is a valid element.
    unsafe { app.set_messaging_timeout(MESSAGING_TIMEOUT) };
    let target = match copy_attribute_or_error(&app, "AXFocusedUIElement") {
        Ok(value) => match value.downcast::<AXUIElement>() {
            Ok(element) => judge(links(element)),
            Err(_) => PasteTarget::Unknown,
        },
        // Chromium and Electron apps name no focused element until an
        // assistive app has turned their accessibility on, cursor in a field
        // or not. Only an app with no window either has nothing to paste
        // into.
        Err(AXError::NoValue) => {
            if element_attribute(&app, "AXFocusedWindow").is_some() {
                PasteTarget::Unknown
            } else {
                PasteTarget::NotEditable
            }
        }
        Err(_) => PasteTarget::Unknown,
    };
    if target == PasteTarget::NotEditable {
        if let Some(panel) = panel_target(pid) {
            return panel;
        }
    }
    target
}

/// Where a paste would land when the keyboard belongs to another app than
/// the one in front: Spotlight and launchers type into a panel that never
/// becomes the frontmost app. `None` when the focus is in `frontmost` or
/// nobody says where it is.
fn panel_target(frontmost: i32) -> Option<PasteTarget> {
    // SAFETY: creating the system-wide element is always valid.
    let system = unsafe { AXUIElement::new_system_wide() };
    // SAFETY: `system` is a valid element.
    unsafe { system.set_messaging_timeout(MESSAGING_TIMEOUT) };
    let focused = element_attribute(&system, "AXFocusedUIElement")?;
    let mut pid = 0;
    // SAFETY: `pid` is a valid place for the result.
    let read = unsafe { focused.pid(NonNull::from(&mut pid)) };
    (read == AXError::Success && pid != frontmost).then(|| judge(links(focused)))
}

#[derive(Default)]
struct Focus {
    window_title: Option<String>,
    text_before_cursor: Option<String>,
    /// Only for the names in it; never kept.
    text_after_cursor: Option<String>,
    selected_text: Option<String>,
    at_field_start: bool,
    secure_field: bool,
}

fn read_focus(pid: i32, bundle_id: &str, wait_for_wake: bool) -> Focus {
    // SAFETY: creating an element for a pid is always valid; a pid that has
    // exited only makes the reads below fail.
    let app = unsafe { AXUIElement::new_application(pid) };
    // SAFETY: `app` is a valid element.
    unsafe { app.set_messaging_timeout(MESSAGING_TIMEOUT) };

    let mut focus = Focus {
        window_title: element_attribute(&app, "AXFocusedWindow")
            .and_then(|window| string_attribute(&window, "AXTitle"))
            .filter(|title| !title.trim().is_empty()),
        ..Focus::default()
    };

    let field = match copy_attribute_or_error(&app, "AXFocusedUIElement") {
        Ok(value) => value.downcast::<AXUIElement>().ok(),
        Err(AXError::NoValue) if wake(&app, pid, bundle_id) && wait_for_wake => {
            let started = Instant::now();
            let field = focus_after_wake(&app);
            debug!(
                "{bundle_id} {} its focused element {:?} after its accessibility was turned on",
                if field.is_some() {
                    "named"
                } else {
                    "had not named"
                },
                started.elapsed()
            );
            field
        }
        Err(_) => None,
    };
    let Some(field) = field else {
        return focus;
    };
    // SAFETY: `field` is a valid element.
    unsafe { field.set_messaging_timeout(MESSAGING_TIMEOUT) };

    if string_attribute(&field, "AXSubrole").as_deref() == Some("AXSecureTextField") {
        focus.secure_field = true;
        return focus;
    }

    // Some apps (Superhuman is one) put the placeholder in the value. Read
    // as text before the cursor, "Write a message" would make the dictation
    // continue it: a leading space and a lowercase first letter.
    let placeholder = string_attribute(&field, "AXPlaceholderValue");
    if placeholder.as_deref().is_some_and(|text| !text.is_empty())
        && is_placeholder(
            placeholder.as_deref(),
            string_attribute(&field, "AXValue").as_deref(),
        )
    {
        focus.at_field_start = true;
        return focus;
    }

    focus.selected_text = string_attribute(&field, "AXSelectedText")
        .filter(|text| !text.is_empty())
        .map(|text| text.chars().take(SELECTION_CHARS).collect());
    match text_before_cursor(&field) {
        Before::Text(text) => focus.text_before_cursor = Some(text),
        Before::Start => focus.at_field_start = true,
        Before::Unknown => {}
    }
    focus.text_after_cursor = text_after_cursor(&field);
    focus
}

/// Asks an app that names no focused element to turn its accessibility on,
/// once per process. Returns whether it was asked just now, so the field
/// may appear shortly.
///
/// Chromium keeps its accessibility tree off until an assistive app asks,
/// and until then an Electron app or a Chromium browser answers "no value"
/// for the focused element, cursor in a field or not: no text around the
/// cursor, no names, no join with what is written. Electron takes
/// `AXManualAccessibility`, which exists for this and touches nothing else;
/// the browsers in [`CHROMIUM_BROWSERS`] take `AXEnhancedUserInterface`.
/// The tree costs that app some work while it runs, and it stays on until
/// the app quits.
///
/// Code editors are left alone: VS Code and its forks take the switch for a
/// screen reader and change how the editor behaves.
fn wake(app: &AXUIElement, pid: i32, bundle_id: &str) -> bool {
    if crate::cleanup::apps::is_code_app(bundle_id) {
        return false;
    }
    let Some(switch) = wake_switch(
        bundle_id,
        bool_attribute(app, "AXManualAccessibility"),
        || bool_attribute(app, "AXEnhancedUserInterface"),
    ) else {
        return false;
    };
    {
        let mut woken = WOKEN.lock().unwrap_or_else(|e| e.into_inner());
        if woken.contains(&pid) {
            return false;
        }
        if woken.len() == WOKEN_MAX {
            woken.remove(0);
        }
        woken.push(pid);
    }
    let attribute = CFString::from_static_str(switch);
    // SAFETY: `app` is a valid element and the value a CFBoolean, the type
    // both attributes take. Chromium answers an error to some of these
    // writes and turns its accessibility on all the same, so the answer says
    // nothing.
    let _ = unsafe { app.set_attribute_value(&attribute, CFBoolean::new(true)) };
    debug!("Asked {bundle_id} to turn its accessibility on ({switch})");
    true
}

/// The attribute that turns on the accessibility of an app, from what the
/// app answers for `AXManualAccessibility` and `AXEnhancedUserInterface`, or
/// `None` when there is nothing to turn on.
fn wake_switch(
    bundle_id: &str,
    manual: Result<bool, AXError>,
    enhanced: impl FnOnce() -> Result<bool, AXError>,
) -> Option<&'static str> {
    match manual {
        // Only Electron has it, and it reads false even while it is on.
        Ok(_) => Some("AXManualAccessibility"),
        // This one reads true while it is on: VoiceOver or another dictation
        // app set it, and the focus is truly nowhere.
        Err(AXError::AttributeUnsupported) if is_chromium_browser(bundle_id) => {
            (enhanced() == Ok(false)).then_some("AXEnhancedUserInterface")
        }
        Err(_) => None,
    }
}

fn is_chromium_browser(bundle_id: &str) -> bool {
    CHROMIUM_BROWSERS
        .iter()
        .any(|id| id.eq_ignore_ascii_case(bundle_id))
}

/// The focused element of an app just woken, as soon as it names one, or
/// `None` after [`WAKE_WAIT`].
fn focus_after_wake(app: &AXUIElement) -> Option<CFRetained<AXUIElement>> {
    let started = Instant::now();
    while started.elapsed() < WAKE_WAIT {
        std::thread::sleep(WAKE_POLL);
        if let Some(field) = element_attribute(app, "AXFocusedUIElement") {
            return Some(field);
        }
    }
    None
}

/// A boolean attribute, which apps hand back as a CFBoolean or a number.
fn bool_attribute(element: &AXUIElement, name: &'static str) -> Result<bool, AXError> {
    let value = copy_attribute_or_error(element, name)?;
    if let Some(flag) = value.downcast_ref::<CFBoolean>() {
        return Ok(flag.as_bool());
    }
    value
        .downcast_ref::<CFNumber>()
        .and_then(CFNumber::as_i64)
        .map(|number| number != 0)
        .ok_or(AXError::NoValue)
}

/// Up to [`AFTER_UNITS`] of the text after the cursor (or the selection).
fn text_after_cursor(field: &AXUIElement) -> Option<String> {
    let selection = selected_range(field)?;
    let start = selection.location + selection.length;
    let total = copy_attribute(field, "AXNumberOfCharacters").and_then(|value| {
        value
            .downcast_ref::<objc2_core_foundation::CFNumber>()?
            .as_i64()
    })?;
    let length = (total as isize - start).clamp(0, AFTER_UNITS);
    if length == 0 {
        return None;
    }
    string_for_range(
        field,
        CFRange {
            location: start,
            length,
        },
    )
    .filter(|text| !text.is_empty())
}

/// Whether a field whose value is `value` shows nothing but its placeholder.
fn is_placeholder(placeholder: Option<&str>, value: Option<&str>) -> bool {
    match (placeholder, value) {
        (Some(placeholder), Some(value)) => {
            !placeholder.trim().is_empty() && placeholder.trim() == value.trim()
        }
        _ => false,
    }
}

pub(crate) fn copy_attribute(
    element: &AXUIElement,
    name: &'static str,
) -> Option<CFRetained<CFType>> {
    copy_attribute_or_error(element, name).ok()
}

pub(crate) fn copy_attribute_or_error(
    element: &AXUIElement,
    name: &'static str,
) -> Result<CFRetained<CFType>, AXError> {
    let attribute = CFString::from_static_str(name);
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` is a valid place for the result, and on success the
    // function hands back a retained object ("copy" rule).
    let error = unsafe { element.copy_attribute_value(&attribute, NonNull::from(&mut value)) };
    if error != AXError::Success {
        return Err(error);
    }
    // SAFETY: on success `value` is a +1 reference this function now owns.
    NonNull::new(value.cast_mut())
        .map(|value| unsafe { CFRetained::from_raw(value) })
        .ok_or(AXError::NoValue)
}

pub(crate) fn string_attribute(element: &AXUIElement, name: &'static str) -> Option<String> {
    let value = copy_attribute(element, name)?;
    value
        .downcast_ref::<CFString>()
        .map(|text| text.to_string())
}

pub(crate) fn element_attribute(
    element: &AXUIElement,
    name: &'static str,
) -> Option<CFRetained<AXUIElement>> {
    copy_attribute(element, name)?
        .downcast::<AXUIElement>()
        .ok()
}

/// The selection as UTF-16 offsets into the field's text; a bare cursor is an
/// empty range.
pub(crate) fn selected_range(field: &AXUIElement) -> Option<CFRange> {
    let value = copy_attribute(field, "AXSelectedTextRange")?;
    let value = value.downcast_ref::<AXValue>()?;
    let mut range = CFRange {
        location: 0,
        length: 0,
    };
    // SAFETY: `range` is a CFRange, the type asked for.
    let read = unsafe {
        value.value(
            AXValueType::CFRange,
            NonNull::from(&mut range).cast::<c_void>(),
        )
    };
    (read && range.location >= 0 && range.length >= 0).then_some(range)
}

/// What a field says about the text before its cursor.
enum Before {
    /// The field does not say where its cursor is, or would not give the text.
    Unknown,
    /// The cursor is at the very start.
    Start,
    Text(String),
}

fn text_before_cursor(field: &AXUIElement) -> Before {
    let Some(selection) = selected_range(field) else {
        return Before::Unknown;
    };
    if selection.location == 0 {
        return Before::Start;
    }
    let start = (selection.location - BEFORE_UNITS).max(0);
    let before = CFRange {
        location: start,
        length: selection.location - start,
    };
    match string_for_range(field, before).or_else(|| whole_value_range(field, before)) {
        Some(text) if !text.is_empty() => Before::Text(text),
        _ => Before::Unknown,
    }
}

/// Asks the field for one range of its text, which costs the same however
/// long the document is.
fn string_for_range(field: &AXUIElement, mut range: CFRange) -> Option<String> {
    // SAFETY: `range` is a CFRange, the type named.
    let parameter = unsafe {
        AXValue::new(
            AXValueType::CFRange,
            NonNull::from(&mut range).cast::<c_void>(),
        )
    }?;
    let attribute = CFString::from_static_str("AXStringForRange");
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: as in `copy_attribute`.
    let error = unsafe {
        field.copy_parameterized_attribute_value(&attribute, &parameter, NonNull::from(&mut value))
    };
    if error != AXError::Success {
        return None;
    }
    // SAFETY: on success `value` is a +1 reference this function now owns.
    let value =
        NonNull::new(value.cast_mut()).map(|value| unsafe { CFRetained::from_raw(value) })?;
    value
        .downcast_ref::<CFString>()
        .map(|text| text.to_string())
}

/// For fields without `AXStringForRange`: the same range cut from the whole
/// value, when that is small enough to fetch.
fn whole_value_range(field: &AXUIElement, range: CFRange) -> Option<String> {
    let length = copy_attribute(field, "AXNumberOfCharacters").and_then(|value| {
        value
            .downcast_ref::<objc2_core_foundation::CFNumber>()?
            .as_i64()
    });
    if length.is_some_and(|length| length > WHOLE_VALUE_MAX_CHARS) {
        return None;
    }
    let value = string_attribute(field, "AXValue")?;
    Some(utf16_range(&value, range.location, range.length))
}

/// `length` UTF-16 units of `text` from `start`, clamped to the text.
fn utf16_range(text: &str, start: isize, length: isize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let start = (start.max(0) as usize).min(units.len());
    let end = start
        .saturating_add(length.max(0) as usize)
        .min(units.len());
    String::from_utf16_lossy(&units[start..end])
}

/// The part of the text before the cursor that a dictation continues: the
/// current line, when it stops in the middle of a sentence. After a full
/// stop, or on a new line, the dictation starts a sentence of its own and
/// the model needs nothing.
pub fn continuation(before: &str) -> Option<&str> {
    let line = before.rsplit(['\n', '\r']).next()?.trim();
    let last = line.chars().next_back()?;
    if ends_sentence(last) {
        return None;
    }
    Some(line)
}

/// Whether `c` closes a sentence. The cleanup prompt and the join rules in
/// `output_rules::join` both go by this, so they agree on when a dictation
/// opens a sentence of its own.
pub fn ends_sentence(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prints where a paste into running apps would land, to check the rules
    /// against real apps: `COTORRA_PASTE_PIDS=123,456 cargo test --lib
    /// paste_target_of_running_apps -- --ignored --nocapture`. The process
    /// needs the Accessibility permission.
    #[test]
    #[ignore = "reads other apps through Accessibility"]
    fn paste_target_of_running_apps() {
        let pids = std::env::var("COTORRA_PASTE_PIDS").unwrap_or_default();
        for pid in pids.split(',').filter_map(|pid| pid.trim().parse().ok()) {
            println!("{pid}: {:?}", paste_target(pid));
        }
    }

    /// Prints what is read around the cursor of running apps, as counts and
    /// never the text, and how long it took: `COTORRA_CONTEXT_APPS=
    /// 123:com.example.app,456:com.other.app cargo test --lib
    /// context_of_running_apps -- --ignored --nocapture`. The first read of
    /// an Electron app or a Chromium browser turns its accessibility on and
    /// waits for it. The process needs the Accessibility permission.
    #[test]
    #[ignore = "reads other apps through Accessibility, and turns it on in Chromium apps"]
    fn context_of_running_apps() {
        let apps = std::env::var("COTORRA_CONTEXT_APPS").unwrap_or_default();
        for app in apps.split(',') {
            let Some((pid, bundle_id)) = app.trim().split_once(':') else {
                continue;
            };
            let Ok(pid) = pid.parse() else { continue };
            for read in ["first", "second"] {
                let started = Instant::now();
                let focus = read_focus(pid, bundle_id, true);
                println!(
                    "{bundle_id} {read} read in {:?}: title {}, {} chars before, {} after, {} selected, at start {}, secure {}, {} names",
                    started.elapsed(),
                    focus.window_title.is_some(),
                    focus.text_before_cursor.as_deref().map_or(0, |text| text.chars().count()),
                    focus.text_after_cursor.as_deref().map_or(0, |text| text.chars().count()),
                    focus.selected_text.as_deref().map_or(0, |text| text.chars().count()),
                    focus.at_field_start,
                    focus.secure_field,
                    names_near(&focus, None).len(),
                );
            }
        }
    }

    #[test]
    fn an_electron_app_takes_the_manual_switch_whatever_it_reads() {
        let unread = || -> Result<bool, AXError> { panic!("not asked") };
        for read in [false, true] {
            assert_eq!(
                wake_switch("com.tinyspeck.slackmacgap", Ok(read), unread),
                Some("AXManualAccessibility")
            );
        }
    }

    #[test]
    fn a_chromium_browser_takes_the_enhanced_interface_switch_while_it_is_off() {
        let unsupported = Err(AXError::AttributeUnsupported);
        assert_eq!(
            wake_switch("com.brave.Browser", unsupported, || Ok(false)),
            Some("AXEnhancedUserInterface")
        );
        assert_eq!(
            wake_switch("com.brave.Browser", unsupported, || Ok(true)),
            None
        );
        assert_eq!(
            wake_switch("com.brave.Browser", unsupported, || Err(
                AXError::CannotComplete
            )),
            None
        );
    }

    #[test]
    fn other_apps_are_left_as_they_are() {
        let unread = || -> Result<bool, AXError> { panic!("not asked") };
        for bundle_id in ["com.apple.Safari", "org.mozilla.firefox", "com.apple.Notes"] {
            assert_eq!(
                wake_switch(bundle_id, Err(AXError::AttributeUnsupported), unread),
                None
            );
        }
        // An app that does not answer is not a browser to wake either.
        assert_eq!(
            wake_switch("com.brave.Browser", Err(AXError::CannotComplete), unread),
            None
        );
    }

    fn link(role: &str, has_selection: bool) -> Link {
        Link {
            role: Some(role.to_string()),
            has_selection,
        }
    }

    #[test]
    fn a_text_field_or_anything_inside_one_takes_a_paste() {
        assert_eq!(judge([link("AXTextArea", false)]), PasteTarget::Editable);
        assert_eq!(
            judge([
                link("AXStaticText", false),
                link("AXGroup", false),
                link("AXTextField", false),
            ]),
            PasteTarget::Editable
        );
        // A custom view that reports a cursor.
        assert_eq!(judge([link("AXGroup", true)]), PasteTarget::Editable);
    }

    #[test]
    fn a_file_list_or_a_button_takes_none() {
        // Finder with a file list focused: the application element reports a
        // selection, which must not count.
        assert_eq!(
            judge([
                link("AXOutline", false),
                link("AXScrollArea", false),
                link("AXSplitGroup", false),
                link("AXWindow", false),
                link("AXApplication", true),
            ]),
            PasteTarget::NotEditable
        );
        assert_eq!(
            judge([link("AXButton", false), link("AXWindow", false)]),
            PasteTarget::NotEditable
        );
    }

    #[test]
    fn a_role_that_says_nothing_lets_the_paste_go_ahead() {
        // A Catalyst app (WhatsApp) and apps that draw their own text.
        assert_eq!(
            judge([link("AXGroup", false), link("AXWindow", false)]),
            PasteTarget::Unknown
        );
        assert_eq!(judge([link("AXWindow", false)]), PasteTarget::Unknown);
        assert_eq!(judge([link("AXScrollArea", false)]), PasteTarget::Unknown);
        assert_eq!(
            judge([Link {
                role: None,
                has_selection: false
            }]),
            PasteTarget::Unknown
        );
        assert_eq!(judge([]), PasteTarget::Unknown);
    }

    #[test]
    fn web_content_is_never_ruled_out() {
        assert_eq!(
            judge([
                link("AXButton", false),
                link("AXGroup", false),
                link("AXWebArea", false),
                link("AXWindow", false),
            ]),
            PasteTarget::Unknown
        );
    }

    #[test]
    fn a_sentence_left_open_is_continued() {
        assert_eq!(
            continuation("Creo que lo mejor sería"),
            Some("Creo que lo mejor sería")
        );
        assert_eq!(
            continuation("Hola Marta,\nte escribo para "),
            Some("te escribo para")
        );
        assert_eq!(continuation("First, second,"), Some("First, second,"));
    }

    #[test]
    fn a_finished_sentence_is_not_continued() {
        assert_eq!(continuation("Nos vemos mañana."), None);
        assert_eq!(continuation("¿Te va bien? "), None);
        assert_eq!(continuation("Wait…"), None);
    }

    #[test]
    fn a_new_line_starts_afresh() {
        assert_eq!(continuation("Hola Marta,\n"), None);
        assert_eq!(continuation("Hola Marta,\r\n"), None);
        assert_eq!(continuation(""), None);
        assert_eq!(continuation("   "), None);
    }

    #[test]
    fn a_value_equal_to_the_placeholder_is_an_empty_field() {
        assert!(is_placeholder(
            Some("Write a message"),
            Some("Write a message")
        ));
        assert!(is_placeholder(Some("Say hello"), Some("Say hello\n")));
        assert!(!is_placeholder(Some("Write a message"), Some("Hola")));
        assert!(!is_placeholder(Some("Write a message"), Some("")));
        assert!(!is_placeholder(Some("Write a message"), None));
        assert!(!is_placeholder(None, Some("Hola")));
        // An empty placeholder says nothing about an empty value.
        assert!(!is_placeholder(Some(""), Some("")));
    }

    #[test]
    fn utf16_ranges_are_clamped_and_count_surrogates() {
        assert_eq!(utf16_range("hola mundo", 5, 5), "mundo");
        assert_eq!(utf16_range("hola", 2, 100), "la");
        assert_eq!(utf16_range("hola", 10, 5), "");
        assert_eq!(utf16_range("hola", -3, 2), "ho");
        // The emoji is two UTF-16 units.
        assert_eq!(utf16_range("a😀b", 3, 1), "b");
    }

    #[test]
    fn names_are_proper_nouns_terms_and_identifiers() {
        assert_eq!(
            names_in(
                "Hola Ainhoa, te reenvío lo que dijo García sobre la oficina de Londres. Gracias."
            ),
            ["Ainhoa", "García", "Londres"]
        );
        assert_eq!(
            names_in("Pushed the fix to GitHub, see auth_token in index.ts and the Next.js docs."),
            ["GitHub", "auth_token", "index.ts", "Next.js"]
        );
        assert_eq!(
            names_in("The API and the CI run on iPhone."),
            ["API", "iPhone"]
        );
    }

    #[test]
    fn sentence_openers_and_short_words_are_not_names() {
        assert!(names_in("Gracias. Nos vemos mañana. Yo voy.").is_empty());
        assert!(names_in("I think so. OK, it is 2024.").is_empty());
        assert!(names_in("").is_empty());
        // A colon ends a heading: "Asunto: Presupuesto".
        assert!(names_in("Asunto: Presupuesto").is_empty());
        assert_eq!(
            names_in("Ainhoa García\nGracias por avisar\n  Te escribe Ana \r\nRevisa GitHub."),
            ["Ainhoa", "García", "Ana", "GitHub"]
        );
        assert_eq!(names_in("Hola.\nAinhoa\nRevisa el informe."), ["Ainhoa"]);
    }

    #[test]
    fn names_closest_to_the_cursor_come_first_once_each() {
        let focus = Focus {
            window_title: Some("Re: Presupuesto de Ainhoa".to_string()),
            text_before_cursor: Some("Hablé con Marta y con Luis".to_string()),
            text_after_cursor: Some(" y luego con Marta y Pablo.".to_string()),
            selected_text: None,
            ..Focus::default()
        };
        assert_eq!(
            names_near(&focus, Some("Copiado de Rumbo")),
            // "Presupuesto" opens the subject after "Re:".
            ["Luis", "Marta", "Pablo", "Ainhoa", "Rumbo"]
        );
    }

    #[test]
    fn excluded_apps_and_password_managers_are_never_read() {
        let excluded = vec![ExcludedApp {
            bundle_id: "com.example.Diary".to_string(),
            name: "Diary".to_string(),
        }];
        assert!(is_excluded("com.example.diary", &excluded));
        assert!(is_excluded("com.1password.1password", &[]));
        assert!(is_excluded("com.apple.keychainaccess", &excluded));
        assert!(!is_excluded("com.apple.mail", &excluded));
    }

    #[test]
    fn only_a_stable_public_copy_can_supply_names() {
        let version = std::cell::Cell::new(1);
        let revision = || version.get();
        let public = || Some(vec!["public.utf8-plain-text".into()]);
        let never = || panic!("must not read the text");
        assert_eq!(read_public_copy(revision, || None, never), None);
        for mark in PRIVATE_PASTEBOARD_TYPES {
            assert_eq!(
                read_public_copy(revision, || Some(vec![mark.to_string()]), never),
                None
            );
        }
        assert_eq!(
            read_public_copy(
                revision,
                || {
                    version.set(2);
                    public()
                },
                never
            ),
            None
        );
        assert_eq!(
            read_public_copy(revision, public, || {
                version.set(3);
                Some("private".into())
            }),
            None
        );
        assert_eq!(
            read_public_copy(revision, public, || Some("Alex".into())).as_deref(),
            Some("Alex")
        );
    }

    #[test]
    fn a_copy_marked_private_is_not_read() {
        let kinds = |list: &[&str]| list.iter().map(|kind| kind.to_string()).collect::<Vec<_>>();
        assert!(is_private_copy(&kinds(&[
            "public.utf8-plain-text",
            "org.nspasteboard.ConcealedType"
        ])));
        assert!(is_private_copy(&kinds(&["org.nspasteboard.TransientType"])));
        assert!(!is_private_copy(&kinds(&["public.utf8-plain-text"])));
    }

    #[test]
    fn an_app_that_is_gone_gives_an_empty_focus() {
        // No process has this pid, so every read fails and nothing panics.
        let focus = read_focus(i32::MAX - 1, "com.example.gone", true);
        assert_eq!(focus.window_title, None);
        assert_eq!(focus.text_before_cursor, None);
        assert_eq!(focus.selected_text, None);
        assert!(!focus.at_field_start);
        assert!(!focus.secure_field);
    }
}
