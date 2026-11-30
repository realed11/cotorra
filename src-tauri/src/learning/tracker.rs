//! Following the text field a dictation was pasted into, through
//! Accessibility, to see what the user changed in it.
//!
//! The field is read in a sequential loop (read, wait, read again), never on
//! overlapping timers: a slow app then only slows this loop, not the next
//! paste. The paste is located once, right before the cursor, and pinned by
//! the text before and after it, so any later state of the field maps back to
//! the region that holds what was pasted, or proves the region is gone.

use crate::context::{copy_attribute, selected_range, string_attribute, MESSAGING_TIMEOUT};
use objc2_application_services::AXUIElement;
use objc2_core_foundation::{CFNumber, CFRetained};

/// Fields longer than this, in characters, are not followed: each read would
/// copy the whole document.
const MAX_FIELD_CHARS: i64 = 20_000;

/// One reading of the focused field.
pub struct Snapshot {
    pub element: CFRetained<AXUIElement>,
    pub value: String,
    /// The cursor, in UTF-16 units.
    pub cursor: usize,
}

/// Why a field could not be followed.
#[derive(Debug, PartialEq, Eq)]
pub enum Skip {
    NoFocusedElement,
    SecureField,
    TooLong,
    NoTextReadback,
    MissingCursor,
}

/// Reads the focused field of the app `pid`.
pub fn read(pid: i32) -> Result<Snapshot, Skip> {
    // SAFETY: creating an element for a pid is always valid; a pid that has
    // exited only makes the reads below fail.
    let app = unsafe { AXUIElement::new_application(pid) };
    // SAFETY: `app` is a valid element.
    unsafe { app.set_messaging_timeout(MESSAGING_TIMEOUT) };
    let element = copy_attribute(&app, "AXFocusedUIElement")
        .and_then(|value| value.downcast::<AXUIElement>().ok())
        .ok_or(Skip::NoFocusedElement)?;
    // SAFETY: `element` is a valid element.
    unsafe { element.set_messaging_timeout(MESSAGING_TIMEOUT) };

    if string_attribute(&element, "AXSubrole").as_deref() == Some("AXSecureTextField") {
        return Err(Skip::SecureField);
    }
    let length = copy_attribute(&element, "AXNumberOfCharacters")
        .and_then(|value| value.downcast_ref::<CFNumber>()?.as_i64());
    if length.is_some_and(|length| length > MAX_FIELD_CHARS) {
        return Err(Skip::TooLong);
    }
    let mut value = string_attribute(&element, "AXValue").ok_or(Skip::NoTextReadback)?;
    // Some fields report their placeholder as their value while empty.
    if string_attribute(&element, "AXPlaceholderValue").is_some_and(|p| !p.is_empty() && p == value)
    {
        value.clear();
    }
    let cursor = selected_range(&element).ok_or(Skip::MissingCursor)?;
    let cursor = (cursor.location + cursor.length).max(0) as usize;
    Ok(Snapshot {
        element,
        value,
        cursor,
    })
}

/// The byte offset of `units` UTF-16 units into `text`, clamped to its end.
fn byte_offset(text: &str, units: usize) -> usize {
    let mut counted = 0;
    for (offset, c) in text.char_indices() {
        if counted >= units {
            return offset;
        }
        counted += c.len_utf16();
    }
    text.len()
}

/// Where the paste sits in the field: the text before it and the text after
/// it, which pin it down in any later reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub before: String,
    pub after: String,
}

impl Anchor {
    /// Finds `pasted` ending at the cursor, or right before the whitespace
    /// the paste may have added. `None` when the field doesn't hold the paste
    /// there: the paste landed elsewhere, or the app changed it on the way.
    pub fn locate(value: &str, cursor_units: usize, pasted: &str) -> Option<Self> {
        let pasted = pasted.trim();
        if pasted.is_empty() {
            return None;
        }
        let cursor = byte_offset(value, cursor_units);
        let before_cursor = value[..cursor].trim_end();
        let start = before_cursor.strip_suffix(pasted).map(str::len)?;
        let end = start + pasted.len();
        Some(Self {
            before: value[..start].to_string(),
            after: value[end..].to_string(),
        })
    }

    /// The region between the anchors in a later reading of the field, or
    /// `None` when the text around it changed too.
    pub fn region<'a>(&self, value: &'a str) -> Option<&'a str> {
        let rest = value.strip_prefix(self.before.as_str())?;
        rest.strip_suffix(self.after.as_str())
    }

    /// Whether the text before the paste leaves a sentence open, so the
    /// paste's first word is mid-sentence.
    pub fn continues_sentence(&self) -> bool {
        crate::context::continuation(&self.before).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paste_into_an_empty_field_is_the_whole_field() {
        let anchor = Anchor::locate("Hola Marta", 10, "Hola Marta").unwrap();
        assert_eq!(anchor.before, "");
        assert_eq!(anchor.after, "");
        assert_eq!(anchor.region("Hola Marta!"), Some("Hola Marta!"));
    }

    #[test]
    fn an_appended_paste_with_a_trailing_space_is_found() {
        let value = "Dear team, thanks for coming. ";
        let anchor = Anchor::locate(value, value.len(), "thanks for coming.").unwrap();
        assert_eq!(anchor.before, "Dear team, ");
        assert_eq!(anchor.after, " ");
        assert!(anchor.continues_sentence());
        assert_eq!(
            anchor.region("Dear team, thanks for joining. "),
            Some("thanks for joining.")
        );
    }

    #[test]
    fn a_paste_over_a_selection_keeps_the_text_after_it() {
        let value = "Start here and then the end";
        // "here" was replaced by the paste; the cursor sits after it.
        let anchor = Anchor::locate(value, "Start here".len(), "here").unwrap();
        assert_eq!(anchor.after, " and then the end");
        assert_eq!(anchor.region("Start there and then the end"), Some("there"));
        assert_eq!(anchor.region("Something else entirely"), None);
    }

    #[test]
    fn a_paste_that_is_not_before_the_cursor_is_not_followed() {
        assert_eq!(Anchor::locate("Other text", 10, "Hola"), None);
        assert_eq!(Anchor::locate("Hola Marta", 4, "Hola Marta"), None);
        assert_eq!(Anchor::locate("", 0, ""), None);
    }

    #[test]
    fn the_cursor_counts_utf16_units() {
        let value = "😀 Hola";
        // The emoji is two UTF-16 units.
        let anchor = Anchor::locate(value, 7, "Hola").unwrap();
        assert_eq!(anchor.before, "😀 ");
    }
}
