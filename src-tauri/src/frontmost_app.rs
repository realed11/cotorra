//! The app the user is dictating into.
//!
//! The indicator shows its icon, so a glance confirms where the text will go.
//! Everything here touches AppKit and must run on the main thread.

use base64::Engine;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSRunningApplication, NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSFileManager, NSPoint, NSRect, NSSize, NSString};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;

/// Icon size in points; the indicator draws it at 16pt, so a Retina screen
/// gets a 64px bitmap with room to spare.
const ICON_POINTS: f64 = 32.0;

#[derive(Clone, Debug, Serialize)]
pub struct FrontmostApp {
    pub name: String,
    pub bundle_id: String,
    /// PNG data URL, or `None` when the icon could not be rendered.
    pub icon: Option<String>,
}

/// Encoded icons by bundle id: rendering one takes a few milliseconds and the
/// same handful of apps come up all day.
static ICON_CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

/// Who the frontmost app is, without its icon: what the cleanup's context
/// needs to read that app through Accessibility.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppIdentity {
    pub name: String,
    pub bundle_id: String,
    pub pid: i32,
}

fn frontmost() -> Option<(Retained<NSRunningApplication>, AppIdentity)> {
    let workspace = NSWorkspace::sharedWorkspace();
    let app = workspace.frontmostApplication()?;
    let bundle_id = app.bundleIdentifier()?.to_string();
    let pid = app.processIdentifier();
    if pid == std::process::id() as i32 {
        return None;
    }
    let name = app
        .localizedName()
        .map(|name| name.to_string())
        .unwrap_or_default();
    Some((
        app,
        AppIdentity {
            name,
            bundle_id,
            pid,
        },
    ))
}

/// The frontmost app's name, bundle id and pid, or `None` when there is none
/// or it is this app.
pub fn identity() -> Option<AppIdentity> {
    frontmost().map(|(_, identity)| identity)
}

/// The frontmost app, or `None` when there is none or it is this app.
pub fn current() -> Option<FrontmostApp> {
    let (
        app,
        AppIdentity {
            name, bundle_id, ..
        },
    ) = frontmost()?;

    let cached = ICON_CACHE
        .lock()
        .ok()
        .and_then(|cache| cache.as_ref().and_then(|map| map.get(&bundle_id).cloned()));
    let icon = match cached {
        Some(icon) => icon,
        None => {
            let icon = app.icon().and_then(|image| png_data_url(&image));
            if let Ok(mut cache) = ICON_CACHE.lock() {
                cache
                    .get_or_insert_with(HashMap::new)
                    .insert(bundle_id.clone(), icon.clone());
            }
            icon
        }
    };

    Some(FrontmostApp {
        name,
        bundle_id,
        icon,
    })
}

/// The apps among `bundle_ids` that are installed on this Mac, in the order
/// given, with their names and icons. The home screen shows them as "dictate
/// in Mail, Gmail, ...", so it only ever names apps the user actually has.
pub fn installed(bundle_ids: &[String]) -> Vec<FrontmostApp> {
    let workspace = NSWorkspace::sharedWorkspace();
    let files = NSFileManager::defaultManager();
    bundle_ids
        .iter()
        .filter_map(|bundle_id| {
            let url =
                workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
            let path = url.path()?;
            let name = files
                .displayNameAtPath(&path)
                .to_string()
                .trim_end_matches(".app")
                .to_string();
            let icon = png_data_url(&workspace.iconForFile(&path));
            Some(FrontmostApp {
                name,
                bundle_id: bundle_id.clone(),
                icon,
            })
        })
        .collect()
}

/// Draws `image` into a small bitmap and returns it as a PNG data URL.
fn png_data_url(image: &NSImage) -> Option<String> {
    let size = NSSize::new(ICON_POINTS, ICON_POINTS);
    let small: Retained<NSImage> = NSImage::initWithSize(NSImage::alloc(), size);
    #[allow(deprecated)]
    small.lockFocus();
    image.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), size));
    #[allow(deprecated)]
    small.unlockFocus();

    let tiff = small.TIFFRepresentation()?;
    let bitmap = NSBitmapImageRep::imageRepWithData(&tiff)?;
    let png = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(png.to_vec());
    Some(format!("data:image/png;base64,{encoded}"))
}
