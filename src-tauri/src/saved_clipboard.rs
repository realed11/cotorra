//! What the clipboard held before a paste borrowed it, and how it goes back.
//!
//! A paste puts the dictation on the clipboard, presses Cmd+V and then
//! restores what was there. A password manager marks what it copies so that
//! clipboard managers, and Cotorra's own context reader, leave it alone
//! ([`PRIVATE_PASTEBOARD_TYPES`]). Those marks go back with the text: without
//! them the restored password would pass for an ordinary copy.

use crate::context::PRIVATE_PASTEBOARD_TYPES;
use log::info;
use objc2::Message;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{NSArray, NSString};
use tauri::image::Image;
use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;

pub struct SavedClipboard {
    text: Option<String>,
    image: Option<Image<'static>>,
    /// The marks that said the copy was private, to put back with its text.
    private_marks: Vec<String>,
}

impl SavedClipboard {
    /// Reads the clipboard as it is now.
    pub fn take(app: &AppHandle) -> Self {
        let pasteboard = NSPasteboard::generalPasteboard();
        // The text and its marks are two reads. A copy made between them would
        // pair one copy's text with the other's marks, so read again if the
        // clipboard changed meanwhile.
        for _ in 0..3 {
            let change_count = pasteboard.changeCount();
            let saved = Self::read(app, &pasteboard);
            if pasteboard.changeCount() == change_count {
                return saved;
            }
        }
        // It kept changing: no read can be trusted to be one copy, so nothing
        // is saved and the restore only takes the dictation away.
        Self {
            text: None,
            image: None,
            private_marks: Vec::new(),
        }
    }

    fn read(app: &AppHandle, pasteboard: &NSPasteboard) -> Self {
        let clipboard = app.clipboard();
        let text = clipboard.read_text().ok().filter(|text| !text.is_empty());
        // Only probe for an image when there is no text to restore. Text is by
        // far the common case, and reading an image decodes the full bitmap.
        let image = if text.is_none() {
            clipboard.read_image().ok().map(|image| image.to_owned())
        } else {
            None
        };
        Self {
            text,
            image,
            private_marks: private_marks(pasteboard),
        }
    }

    /// Puts it back. With nothing saved the clipboard is cleared, so the
    /// dictation is not left behind.
    pub fn restore(&self, app: &AppHandle) {
        let clipboard = app.clipboard();
        match (&self.text, &self.image) {
            (Some(text), _) if !self.private_marks.is_empty() => {
                // Never as plain text. The pasteboard only refuses the write
                // when a newer copy has taken it, and that copy stays.
                write_private_text(
                    &NSPasteboard::generalPasteboard(),
                    text,
                    &self.private_marks,
                );
            }
            (Some(text), _) => {
                let _ = clipboard.write_text(text);
            }
            (None, Some(image)) => {
                info!("Restoring image to clipboard");
                let _ = clipboard.write_image(image);
            }
            (None, None) => {
                let _ = clipboard.clear();
            }
        }
    }
}

/// The marks on this pasteboard that say its copy is private.
fn private_marks(pasteboard: &NSPasteboard) -> Vec<String> {
    pasteboard
        .types()
        .map(|types| {
            types
                .iter()
                .map(|kind| kind.to_string())
                .filter(|kind| PRIVATE_PASTEBOARD_TYPES.contains(&kind.as_str()))
                .collect()
        })
        .unwrap_or_default()
}

/// Writes `text` with its private marks. The text and the marks are declared
/// together, so the text is never on the pasteboard without them. False when
/// the pasteboard did not take the text.
fn write_private_text(pasteboard: &NSPasteboard, text: &str, marks: &[String]) -> bool {
    // SAFETY: NSPasteboardTypeString is a read-only framework static.
    let text_type = unsafe { NSPasteboardTypeString };
    let mark_types: Vec<_> = marks.iter().map(|mark| NSString::from_str(mark)).collect();
    let mut types = vec![text_type.retain()];
    types.extend(mark_types.iter().cloned());
    // SAFETY: the types are strings and there is no owner to keep alive.
    unsafe { pasteboard.declareTypes_owner(&NSArray::from_retained_slice(&types), None) };
    let written = pasteboard.setString_forType(&NSString::from_str(text), text_type);
    // A mark is its type being there: it carries no data.
    for mark in &mark_types {
        pasteboard.setString_forType(&NSString::new(), mark);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pasteboard of the test's own: the user's clipboard is not touched.
    fn scratch_pasteboard() -> objc2::rc::Retained<NSPasteboard> {
        NSPasteboard::pasteboardWithUniqueName()
    }

    /// Frees a scratch pasteboard, which otherwise outlives the test.
    fn discard(pasteboard: &NSPasteboard) {
        // SAFETY: releaseGlobally takes no arguments and returns nothing.
        let _: () = unsafe { objc2::msg_send![pasteboard, releaseGlobally] };
    }

    /// An ordinary copy, as an app or a dictation's paste makes it.
    fn copy(pasteboard: &NSPasteboard, text: &str) {
        pasteboard.clearContents();
        // SAFETY: NSPasteboardTypeString is a read-only framework static.
        let text_type = unsafe { NSPasteboardTypeString };
        assert!(pasteboard.setString_forType(&NSString::from_str(text), text_type));
    }

    fn text_on(pasteboard: &NSPasteboard) -> String {
        // SAFETY: NSPasteboardTypeString is a read-only framework static.
        let text = pasteboard.stringForType(unsafe { NSPasteboardTypeString });
        text.unwrap().to_string()
    }

    #[test]
    fn a_private_copy_goes_back_with_its_marks() {
        let pasteboard = scratch_pasteboard();
        let marks = vec![
            "org.nspasteboard.ConcealedType".to_string(),
            "org.nspasteboard.TransientType".to_string(),
        ];
        assert!(write_private_text(
            &pasteboard,
            "an invented secret",
            &marks
        ));

        // What a paste does: note the marks, borrow the pasteboard for the
        // dictation, then put the copy back.
        let saved_marks = private_marks(&pasteboard);
        copy(&pasteboard, "a dictation");
        assert!(private_marks(&pasteboard).is_empty());
        assert!(write_private_text(
            &pasteboard,
            "an invented secret",
            &saved_marks
        ));

        assert_eq!(text_on(&pasteboard), "an invented secret");
        assert_eq!(private_marks(&pasteboard), marks);
        discard(&pasteboard);
    }

    #[test]
    fn an_ordinary_copy_has_no_marks() {
        let pasteboard = scratch_pasteboard();
        copy(&pasteboard, "an ordinary copy");

        assert!(private_marks(&pasteboard).is_empty());
        discard(&pasteboard);
    }
}
