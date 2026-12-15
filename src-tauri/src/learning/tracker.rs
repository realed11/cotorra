//! Following the text field a dictation was pasted into, through
//! Accessibility, to see what the user changed in it.
//!
//! The field is read in a sequential loop (read, wait, read again), never on
//! overlapping timers: a slow app then only slows this loop, not the next
//! paste. The paste is located once, at the cursor, and pinned by
//! the text before and after it, so any later state of the field maps back to
//! the region that holds what was pasted, or proves the region is gone.

use crate::context::{copy_attribute, selected_range, string_attribute, MESSAGING_TIMEOUT};
use objc2_application_services::AXUIElement;
use objc2_core_foundation::{CFNumber, CFRetained};

/// Fields longer than this, in characters, are not followed: each read would
/// copy the whole document.
const MAX_FIELD_CHARS: usize = 20_000;

/// Why a field could not be followed.
#[derive(Debug, PartialEq, Eq)]
pub enum Skip {
    NoFocusedElement,
    ElementChanged,
    SecureField,
    TooLong,
    NoTextReadback,
    MissingCursor,
}

/// The field's identity is checked before reading its text, including on
/// the last read when the user has already started another dictation.
pub struct Field(CFRetained<AXUIElement>);

pub fn focused(pid: i32) -> Result<Field, Skip> {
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
    Ok(Field(element))
}

impl Field {
    /// Only the first read needs a cursor. A selection can disappear while
    /// the user edits or submits a message.
    pub fn locate(&self, pasted: &str) -> Result<Option<Anchor>, Skip> {
        let value = self.value()?;
        let cursor = selected_range(&self.0).ok_or(Skip::MissingCursor)?;
        let cursor = (cursor.location + cursor.length).max(0) as usize;
        Ok(Anchor::locate(&value, cursor, pasted))
    }

    pub fn refocused(&self, pid: i32) -> Result<Field, Skip> {
        let current = focused(pid)?;
        if current.0 != self.0 {
            return Err(Skip::ElementChanged);
        }
        Ok(current)
    }

    pub fn value(&self) -> Result<String, Skip> {
        let element = &self.0;
        if string_attribute(element, "AXSubrole").as_deref() == Some("AXSecureTextField") {
            return Err(Skip::SecureField);
        }
        let length = copy_attribute(element, "AXNumberOfCharacters")
            .and_then(|value| value.downcast_ref::<CFNumber>()?.as_i64());
        if length.is_some_and(|length| length > MAX_FIELD_CHARS as i64) {
            return Err(Skip::TooLong);
        }
        let mut value = string_attribute(element, "AXValue").ok_or(Skip::NoTextReadback)?;
        if value.len() > MAX_FIELD_CHARS && value.encode_utf16().nth(MAX_FIELD_CHARS).is_some() {
            return Err(Skip::TooLong);
        }
        // Some fields report their placeholder as their value while empty.
        if string_attribute(element, "AXPlaceholderValue")
            .is_some_and(|p| !p.is_empty() && p == value)
        {
            value.clear();
        }
        Ok(value)
    }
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
    /// Whitespace Cotorra adds before the cursor belongs to the paste. A
    /// backspace over it must not invalidate the anchor for the next edit.
    pub fn locate(value: &str, cursor_units: usize, pasted: &str) -> Option<Self> {
        let pasted = pasted.trim();
        if pasted.is_empty() {
            return None;
        }
        let cursor = byte_offset(value, cursor_units);
        let before_cursor = value[..cursor].trim_end();
        let (start, end) = if let Some(before) = before_cursor.strip_suffix(pasted) {
            // A dictated final line break is already there. Keep it out
            // of the edit, or the first read would look like Enter.
            let end = if value[before_cursor.len()..cursor].contains('\n') {
                before_cursor.len()
            } else {
                cursor
            };
            (before.len(), end)
        } else {
            // A quick click or selection can move the cursor into the paste
            // before the first read. Require one whole, unambiguous copy.
            let mut copies = value.match_indices(pasted);
            let (start, _) = copies.next()?;
            let end = start + pasted.len();
            if copies.next().is_some()
                || !(start..end).contains(&cursor)
                || value[..start].ends_with(char::is_alphanumeric)
                || value[end..].starts_with(char::is_alphanumeric)
            {
                return None;
            }
            // The cursor no longer tells us about a trailing space. It
            // can be edited away when it is all that follows the paste.
            let end = if value[end..].trim_matches([' ', '\t', '\u{a0}']).is_empty() {
                value.len()
            } else {
                end
            };
            (start, end)
        };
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
        assert_eq!(anchor.after, "");
        assert!(anchor.continues_sentence());
        assert_eq!(
            anchor.region("Dear team, thanks for joining. "),
            Some("thanks for joining. ")
        );
        // Backspacing over the space Cotorra added, then correcting the name.
        assert_eq!(
            anchor.region("Dear team, thanks for coming."),
            Some("thanks for coming.")
        );
        assert_eq!(
            anchor.region("Dear team, thanks for Cotorra."),
            Some("thanks for Cotorra.")
        );
    }

    #[test]
    fn a_space_before_the_cursor_is_not_part_of_the_suffix_after_it() {
        let value = "Con post hoc y Ana";
        let anchor = Anchor::locate(value, "Con post hoc ".len(), "post hoc").unwrap();
        assert_eq!(anchor.region("Con PostHog y Ana"), Some("PostHog "));
        assert_eq!(anchor.region("Con PostHog y María"), None);
    }

    #[test]
    fn the_user_can_already_have_moved_into_the_paste_to_edit_it() {
        let value = "😀 Mira post hoc mañana. ";
        let anchor = Anchor::locate(value, 9, "Mira post hoc mañana.").unwrap();
        assert_eq!(
            anchor.region("😀 Mira PostHog mañana."),
            Some("Mira PostHog mañana.")
        );
        // Never pick a copy elsewhere in the document or a partial word.
        assert_eq!(
            Anchor::locate("Hola Marta. Otra frase", 16, "Hola Marta."),
            None
        );
        assert_eq!(Anchor::locate("Hola Martana.", 7, "Marta"), None);
        assert_eq!(
            Anchor::locate("Hola Marta. Hola Marta.", 7, "Hola Marta."),
            None
        );
    }

    #[test]
    fn a_dictated_line_break_is_not_a_new_enter() {
        let value = "Hola Marta.\n";
        let anchor = Anchor::locate(value, value.len(), value).unwrap();
        assert_eq!(anchor.region("Hola Martha.\n"), Some("Hola Martha."));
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
        assert_eq!(Anchor::locate("Hola Marta", 4, "Marta"), None);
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
