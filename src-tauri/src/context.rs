//! What is on screen where a dictation is going to land.
//!
//! The cleanup model writes better when it knows the app, and whether the
//! cursor sits in the middle of a sentence. All of it comes from the macOS
//! Accessibility API, never from a screenshot, and a password field gives
//! nothing but the app's name.
//!
//! The reads are messages to the other app, so [`capture`] blocks for as long
//! as that app takes to answer (bounded by [`MESSAGING_TIMEOUT`] each): call
//! it off the main thread and off the path to the paste.

use crate::frontmost_app;
use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFRange, CFRetained, CFString, CFType};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Duration;
use tauri::AppHandle;

/// How long one read waits for the other app. The system's default is six
/// seconds, which a hung app would spend in full on every attribute.
const MESSAGING_TIMEOUT: f32 = 0.3;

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DictationContext {
    pub app_name: String,
    pub bundle_id: String,
    pub window_title: Option<String>,
    /// The end of the text before the cursor, or before the selection the
    /// dictation will replace.
    pub text_before_cursor: Option<String>,
    pub selected_text: Option<String>,
    /// The focused field hides its text (a password field); nothing was read
    /// from it.
    pub secure_field: bool,
}

/// The context of the app the user is dictating into, or `None` when no
/// other app is in front. Without the Accessibility permission, or in an app
/// that exposes nothing, only the app's name and bundle id are filled in.
pub fn capture(app: &AppHandle) -> Option<DictationContext> {
    // AppKit names the frontmost app, and AppKit belongs to the main thread.
    let (sender, receiver) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = sender.send(frontmost_app::identity());
    })
    .ok()?;
    let identity = receiver.recv_timeout(FRONTMOST_TIMEOUT).ok()??;

    let focus = read_focus(identity.pid);
    Some(DictationContext {
        app_name: identity.name,
        bundle_id: identity.bundle_id,
        window_title: focus.window_title,
        text_before_cursor: focus.text_before_cursor,
        selected_text: focus.selected_text,
        secure_field: focus.secure_field,
    })
}

#[derive(Default)]
struct Focus {
    window_title: Option<String>,
    text_before_cursor: Option<String>,
    selected_text: Option<String>,
    secure_field: bool,
}

fn read_focus(pid: i32) -> Focus {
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

    let Some(field) = element_attribute(&app, "AXFocusedUIElement") else {
        return focus;
    };
    // SAFETY: `field` is a valid element.
    unsafe { field.set_messaging_timeout(MESSAGING_TIMEOUT) };

    if string_attribute(&field, "AXSubrole").as_deref() == Some("AXSecureTextField") {
        focus.secure_field = true;
        return focus;
    }

    focus.selected_text = string_attribute(&field, "AXSelectedText")
        .filter(|text| !text.is_empty())
        .map(|text| text.chars().take(SELECTION_CHARS).collect());
    focus.text_before_cursor = text_before_cursor(&field).filter(|text| !text.is_empty());
    focus
}

fn copy_attribute(element: &AXUIElement, name: &'static str) -> Option<CFRetained<CFType>> {
    let attribute = CFString::from_static_str(name);
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` is a valid place for the result, and on success the
    // function hands back a retained object ("copy" rule).
    let error = unsafe { element.copy_attribute_value(&attribute, NonNull::from(&mut value)) };
    if error != AXError::Success {
        return None;
    }
    // SAFETY: on success `value` is a +1 reference this function now owns.
    NonNull::new(value.cast_mut()).map(|value| unsafe { CFRetained::from_raw(value) })
}

fn string_attribute(element: &AXUIElement, name: &'static str) -> Option<String> {
    let value = copy_attribute(element, name)?;
    value
        .downcast_ref::<CFString>()
        .map(|text| text.to_string())
}

fn element_attribute(element: &AXUIElement, name: &'static str) -> Option<CFRetained<AXUIElement>> {
    copy_attribute(element, name)?
        .downcast::<AXUIElement>()
        .ok()
}

/// The selection as UTF-16 offsets into the field's text; a bare cursor is an
/// empty range.
fn selected_range(field: &AXUIElement) -> Option<CFRange> {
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

fn text_before_cursor(field: &AXUIElement) -> Option<String> {
    let selection = selected_range(field)?;
    if selection.location == 0 {
        return None;
    }
    let start = (selection.location - BEFORE_UNITS).max(0);
    let before = CFRange {
        location: start,
        length: selection.location - start,
    };
    string_for_range(field, before).or_else(|| whole_value_range(field, before))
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
    if matches!(last, '.' | '!' | '?' | '…' | '。' | '！' | '？') {
        return None;
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn utf16_ranges_are_clamped_and_count_surrogates() {
        assert_eq!(utf16_range("hola mundo", 5, 5), "mundo");
        assert_eq!(utf16_range("hola", 2, 100), "la");
        assert_eq!(utf16_range("hola", 10, 5), "");
        assert_eq!(utf16_range("hola", -3, 2), "ho");
        // The emoji is two UTF-16 units.
        assert_eq!(utf16_range("a😀b", 3, 1), "b");
    }

    #[test]
    fn an_app_that_is_gone_gives_an_empty_focus() {
        // No process has this pid, so every read fails and nothing panics.
        let focus = read_focus(i32::MAX - 1);
        assert_eq!(focus.window_title, None);
        assert_eq!(focus.text_before_cursor, None);
        assert_eq!(focus.selected_text, None);
        assert!(!focus.secure_field);
    }
}
