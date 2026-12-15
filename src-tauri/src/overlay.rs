use crate::audio_feedback::{Cue, SoundType};
use crate::input;
use crate::managers::audio::AudioRecordingManager;
use crate::notices::{self, Notice, NoticeAction, NoticeCode, NoticeLevel, NoticeSource};
use crate::settings;
use crate::settings::{OverlayAlign, OverlayPosition, OverlayStyle};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize};

use tauri::WebviewUrl;

use tauri_nspanel::{tauri_panel, CollectionBehavior, PanelBuilder, PanelLevel, StyleMask};

tauri_panel! {
    panel!(RecordingOverlayPanel {
        config: {
            can_become_key_window: false,
            is_floating_panel: true
        }
    })
}

// The 34 pt pill has 8 pt of air on each side. Its right-click menu
// is the widest it gets. A notice grows in a larger window on the same edge.
const OVERLAY_WIDTH: f64 = 266.0;
const OVERLAY_HEIGHT: f64 = 50.0;

// Actual is 394x118, just a little extra
const OVERLAY_STREAM_WIDTH: f64 = 400.0;
const OVERLAY_STREAM_HEIGHT: f64 = 120.0;

/// The pill with its buttons, while nothing is being dictated.
const IDLE_STATE: &str = "idle";
const NOTICE_STATE: &str = "notice";
const LIVE_NOTICE_STATE: &str = "live_notice";

/// The longest a notice stays up. The card itself dismisses it sooner, when
/// the countdown around its close button runs out (4 s, or 6 s with a
/// button), and holds it while the pointer is over the card; this only
/// clears a card whose countdown never finished.
const NOTICE_HOLD: Duration = Duration::from_secs(60);

fn is_live_state(state: &str) -> bool {
    state == "streaming" || state == LIVE_NOTICE_STATE
}

/// The notice form that matches the session it replaces, so the window never
/// changes size for one. A notice with no session gets the compact form.
fn notice_state(session_is_live: bool) -> &'static str {
    if session_is_live {
        LIVE_NOTICE_STATE
    } else {
        NOTICE_STATE
    }
}

// A notice is a card that rises from the screen edge: title, a line of
// explanation and a close button. Keep in sync with the stylesheet.
const NOTICE_WIDTH: f64 = 340.0;
const NOTICE_HEIGHT: f64 = 132.0;

/// Overlay window size (logical) for a given UI state.
fn overlay_dimensions(state: &str) -> (f64, f64) {
    if state == NOTICE_STATE || state == LIVE_NOTICE_STATE {
        (NOTICE_WIDTH, NOTICE_HEIGHT)
    } else if is_live_state(state) {
        (OVERLAY_STREAM_WIDTH, OVERLAY_STREAM_HEIGHT)
    } else {
        (OVERLAY_WIDTH, OVERLAY_HEIGHT)
    }
}

static LAST_MIC_LEVEL_EMIT: AtomicU64 = AtomicU64::new(0);
const EMIT_THROTTLE_MS: u64 = 33; // ~30 FPS

/// Gap between a left- or right-aligned indicator and the side of the screen.
const OVERLAY_SIDE_MARGIN: f64 = 12.0;

// Flush with the screen edge: the pill rises out of it, and the stylesheet
// leaves the gap below the pill once it has settled.
const OVERLAY_BOTTOM_OFFSET: f64 = 0.0;

fn get_monitor_with_cursor(app_handle: &AppHandle) -> Option<tauri::Monitor> {
    if let Some(mouse_location) = input::get_cursor_position(app_handle) {
        if let Ok(monitors) = app_handle.available_monitors() {
            for monitor in monitors {
                // enigo returns logical coords, so scale the bounds down.
                let scale = monitor.scale_factor();
                let pos = PhysicalPosition::new(
                    (monitor.position().x as f64 / scale) as i32,
                    (monitor.position().y as f64 / scale) as i32,
                );
                let size = PhysicalSize::new(
                    (monitor.size().width as f64 / scale) as u32,
                    (monitor.size().height as f64 / scale) as u32,
                );
                if is_mouse_within_monitor(mouse_location, &pos, &size) {
                    return Some(monitor);
                }
            }
        }
    }

    app_handle.primary_monitor().ok().flatten()
}

fn is_mouse_within_monitor(
    mouse_pos: (i32, i32),
    monitor_pos: &PhysicalPosition<i32>,
    monitor_size: &PhysicalSize<u32>,
) -> bool {
    let (mouse_x, mouse_y) = mouse_pos;
    let PhysicalPosition {
        x: monitor_x,
        y: monitor_y,
    } = *monitor_pos;
    let PhysicalSize {
        width: monitor_width,
        height: monitor_height,
    } = *monitor_size;

    mouse_x >= monitor_x
        && mouse_x < (monitor_x + monitor_width as i32)
        && mouse_y >= monitor_y
        && mouse_y < (monitor_y + monitor_height as i32)
}

/// Returns overlay position in logical coordinates (points).
///
/// Both anchors use the macOS work area (visibleFrame), so the overlay tracks
/// the menu bar and the Dock. This relies on tauri 2.11's
/// work_area.position.y fix (#14655).
///
/// We must use LogicalPosition (not PhysicalPosition) because Tauri/tao
/// converts PhysicalPosition using the scale factor of the monitor the window
/// is *currently* on, which is wrong when moving cross-monitor.
fn calculate_overlay_position(
    app_handle: &AppHandle,
    width: f64,
    height: f64,
    settings: &settings::AppSettings,
) -> Option<(f64, f64)> {
    let monitor = get_monitor_with_cursor(app_handle)?;
    let scale = monitor.scale_factor();
    let monitor_x = monitor.position().x as f64 / scale;
    let monitor_width = monitor.size().width as f64 / scale;

    let x = match settings.overlay_align {
        OverlayAlign::Left => monitor_x + OVERLAY_SIDE_MARGIN,
        OverlayAlign::Center => monitor_x + (monitor_width - width) / 2.0,
        OverlayAlign::Right => monitor_x + monitor_width - width - OVERLAY_SIDE_MARGIN,
    };
    // The work area excludes the menu bar and the Dock, so the indicator sits
    // flush under one or on top of the other. It shares monitor.position's
    // global coordinate space.
    let work_area = monitor.work_area();
    let y = match settings.overlay_position {
        OverlayPosition::Top => work_area.position.y as f64 / scale,
        OverlayPosition::Bottom => {
            let bottom = (work_area.position.y as f64 + work_area.size.height as f64) / scale;
            bottom - height - OVERLAY_BOTTOM_OFFSET
        }
    };

    Some((x, y))
}

/// Current overlay window size in logical units (points), for repositioning
/// without assuming a fixed size (compact vs. streaming).
fn current_overlay_logical_size(window: &tauri::webview::WebviewWindow) -> Option<(f64, f64)> {
    let size = window.inner_size().ok()?;
    let scale = window.scale_factor().ok()?;
    Some((size.width as f64 / scale, size.height as f64 / scale))
}

/// Creates the recording overlay panel and keeps it hidden by default
pub fn create_recording_overlay(app_handle: &AppHandle) {
    let settings = settings::get_settings(app_handle);
    if let Some((x, y)) =
        calculate_overlay_position(app_handle, OVERLAY_WIDTH, OVERLAY_HEIGHT, &settings)
    {
        // PanelBuilder creates a Tauri window then converts it to NSPanel.
        // The window remains registered, so get_webview_window() still works.
        match PanelBuilder::<_, RecordingOverlayPanel>::new(app_handle, "recording_overlay")
            .url(WebviewUrl::App("src/overlay/index.html".into()))
            .title("Recording")
            .position(tauri::Position::Logical(tauri::LogicalPosition { x, y }))
            .level(PanelLevel::Status)
            .size(tauri::Size::Logical(tauri::LogicalSize {
                width: OVERLAY_WIDTH,
                height: OVERLAY_HEIGHT,
            }))
            .has_shadow(false)
            .transparent(true)
            .no_activate(true)
            .corner_radius(0.0)
            .style_mask(StyleMask::empty().borderless().nonactivating_panel())
            .with_window(|w| w.decorations(false).transparent(true).focusable(false))
            .collection_behavior(
                CollectionBehavior::new()
                    .can_join_all_spaces()
                    .full_screen_auxiliary(),
            )
            .build()
        {
            Ok(panel) => {
                leave_the_keyboard_alone(panel.as_panel());
                panel.hide();
            }
            Err(e) => {
                log::error!("Failed to create recording overlay panel: {}", e);
            }
        }
    }
}

/// Tells the window server that a click on the panel does not activate
/// Cotorra. Together with the panel never becoming the key window (see
/// `RecordingOverlayPanel`), that leaves the keyboard with the app in front.
///
/// AppKit only passes that on when a panel is created non-activating, and this
/// one starts as a Tauri window and gets the style afterwards. Left as it
/// was, a click on the card kept the app in front active but took the
/// keyboard from it: typing went nowhere, and Undo on a cancelled dictation
/// pasted into nothing.
///
/// The method is AppKit's own and private, so it is only called if it is
/// there. Main thread only, like everything that changes a window.
fn leave_the_keyboard_alone(panel: &objc2_app_kit::NSPanel) {
    use objc2::{msg_send, sel};
    use objc2_foundation::NSObjectProtocol;

    let prevents_activation = sel!(_setPreventsActivation:);
    if panel.respondsToSelector(prevents_activation) {
        // SAFETY: the selector exists on this object, takes one BOOL and
        // returns nothing; the panel is built on the main thread, in setup.
        let _: () = unsafe { msg_send![panel, _setPreventsActivation: true] };
    } else {
        log::warn!("The indicator's panel may take keyboard focus when clicked");
    }
}

// Send the content and its anchor together. The first frame must already
// face the right edge, even on a cold webview or when a card replaces a pill.
#[derive(Clone, serde::Serialize)]
struct OverlayView<'a> {
    state: &'a str,
    position: OverlayPosition,
    align: OverlayAlign,
    notice: Option<&'a Notice>,
    generation: u64,
}

fn show_overlay_state(app_handle: &AppHandle, state: &'static str) {
    if !OVERLAY_ENABLED.load(Ordering::Relaxed) || is_hidden_by_user() {
        return;
    }
    OVERLAY_SESSION_SHOWING.store(true, Ordering::SeqCst);
    OVERLAY_SESSION_LIVE.store(is_live_state(state), Ordering::SeqCst);

    // The rest queries monitors and the cursor and mutates window geometry, so
    // hop to the main thread to keep NSScreen access main-thread-correct.
    // run_on_main_thread runs the closure inline when already on the main
    // thread, so this never deadlocks.
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        // A cancellation from the main thread can run before this queued show.
        if is_session_showing() {
            show_overlay_state_on_main(&handle, state, None);
        }
    });
}

fn show_overlay_state_on_main(app_handle: &AppHandle, state: &str, notice: Option<&Notice>) {
    let settings = settings::get_settings(app_handle);
    // Size the overlay for this state (compact vs. streaming), then position it.
    let (width, height) = overlay_dimensions(state);
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        // Invalidate any delayed hide still in flight from a previous session
        // (see `hide_recording_overlay`).
        let generation = OVERLAY_SHOW_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;

        let size_started = std::time::Instant::now();
        let _ = overlay_window.set_size(tauri::Size::Logical(tauri::LogicalSize { width, height }));
        let size_elapsed = size_started.elapsed();

        let pos_started = std::time::Instant::now();
        let set_pos_elapsed = if let Some((x, y)) =
            calculate_overlay_position(app_handle, width, height, &settings)
        {
            let set_pos_started = std::time::Instant::now();
            let _ = overlay_window
                .set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
            set_pos_started.elapsed()
        } else {
            std::time::Duration::ZERO
        };
        let pos_calc_elapsed = pos_started.elapsed() - set_pos_elapsed;

        let show_started = std::time::Instant::now();
        let _ = overlay_window.show();
        let show_elapsed = show_started.elapsed();

        log::debug!(
            "overlay '{}': set_size={:?} pos_calc={:?} set_pos={:?} show={:?}",
            state,
            size_elapsed,
            pos_calc_elapsed,
            set_pos_elapsed,
            show_elapsed
        );

        *CARD_SOUND
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            notice.map(|n| (generation, n.sound()));
        let view = OverlayView {
            generation,
            state,
            position: settings.overlay_position,
            align: settings.overlay_align,
            notice,
        };
        let _ = app_handle.emit_to("recording_overlay", "show-overlay", view);
        // Rendering a new app icon can take several milliseconds. The dome
        // can already be rising while AppKit draws it.
        emit_target_app(app_handle, state);
    }
}

/// Tells the indicator which app the dictation will go into, at the start of
/// each recording. Later states of the session keep showing it.
fn emit_target_app(app: &AppHandle, state: &str) {
    if state == "recording" || state == "streaming" {
        let _ = app.emit_to(
            "recording_overlay",
            "overlay-app",
            crate::frontmost_app::current(),
        );
    }
}

/// Notify the visible recording overlay that the input stream has delivered its
/// first sample chunk. Audio feedback uses the same backend readiness signal,
/// but this targeted event is skipped when overlays are disabled.
pub fn emit_recording_ready(app_handle: &AppHandle, generation: u64) {
    if !OVERLAY_ENABLED.load(Ordering::Relaxed) {
        return;
    }

    // Showing the overlay is also queued onto the main thread. Queue readiness
    // there as well so a very fast always-on stream cannot overtake show-overlay
    // and then get reset back to the arming state by the frontend.
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        let rm = handle.state::<std::sync::Arc<AudioRecordingManager>>();
        if rm.is_recording_readiness_current(generation) {
            let _ = handle.emit_to("recording_overlay", "recording-ready", ());
        }
    });
}

/// Shows the recording overlay window with fade-in animation
pub fn show_recording_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "recording");
}

/// Shows the transcribing overlay window
pub fn show_transcribing_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "transcribing");
}

/// Shows the processing overlay window
pub fn show_processing_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "processing");
}

// Only the webview knows when Undo has finished waiting for the pill to
// fade. A replacement or a fast new recording can preempt that wait.
static CARD_SOUND: Mutex<Option<(u64, SoundType)>> = Mutex::new(None);

fn take_card_sound(
    pending: &mut Option<(u64, SoundType)>,
    generation: u64,
    shown: u64,
) -> Option<SoundType> {
    pending
        .take_if(|(id, _)| *id == generation && generation == shown)
        .map(|(_, sound)| sound)
}

// A hidden pill can have an open microphone. In that case even reserving
// a new cue would supersede the mic-ready cue and restore system audio.
fn can_sound_card(showing_session: bool, recording: bool) -> bool {
    !showing_session && !recording
}

#[tauri::command]
#[specta::specta]
pub fn overlay_notice_shown(app: AppHandle, generation: u64) {
    let sound = take_card_sound(
        &mut CARD_SOUND
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        generation,
        OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst),
    );
    let recording = app
        .try_state::<std::sync::Arc<AudioRecordingManager>>()
        .is_some_and(|rm| rm.is_recording());
    if let Some(sound) =
        sound.filter(|_| notices_enabled() && can_sound_card(is_session_showing(), recording))
    {
        Cue::next().finish(&app, Some(sound));
    }
}

pub(crate) fn notices_enabled() -> bool {
    OVERLAY_ENABLED.load(Ordering::Relaxed)
}

/// Shows `notice` in place of the session's overlay and fades it after
/// [`NOTICE_HOLD`] unless something newer has shown. With the overlay off, it
/// still hides the session's overlay in case the setting changed mid-session.
pub fn show_overlay_notice(app_handle: &AppHandle, notice: &Notice) {
    // A failure about the session outranks what was waiting for it to end.
    if notice.level != NoticeLevel::Info {
        OVERLAY_SESSION_SHOWING.store(false, Ordering::SeqCst);
        take_pending_info();
    }
    if !notices_enabled() {
        // Keep the existing audible error when visuals have been turned off.
        if notice.level == NoticeLevel::Error {
            Cue::next().finish(app_handle, Some(SoundType::Error));
        }
        hide_recording_overlay(app_handle);
        return;
    }
    let state = notice_state(OVERLAY_SESSION_LIVE.load(Ordering::SeqCst));
    let handle = app_handle.clone();
    let notice = notice.clone();
    // On the main thread for the same reason as show_overlay_state.
    let _ = app_handle.run_on_main_thread(move || {
        // A recording may have started while this was on its way to AppKit.
        if notice.level == NoticeLevel::Info && defer_info(&notice) {
            return;
        }
        show_overlay_state_on_main(&handle, state, Some(&notice));

        let generation = OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst);
        OVERLAY_NOTICE_GENERATION.store(generation, Ordering::SeqCst);
        std::thread::spawn(move || {
            std::thread::sleep(NOTICE_HOLD);
            let app = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                if OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst) == generation {
                    dismiss_overlay_notice(&app);
                }
            });
        });
    });
}

/// An informational notice that waits for the session on the indicator to
/// end; see [`show_info_notice`].
static PENDING_INFO: Mutex<Option<Notice>> = Mutex::new(None);

fn take_pending_info() -> Option<Notice> {
    PENDING_INFO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
}

// Read the session flag under the same lock as take_pending_info. Otherwise
// a recording can finish between checking the flag and storing the notice,
// leaving a learned word waiting for the end of the *next* dictation.
fn defer_info(notice: &Notice) -> bool {
    let mut pending = PENDING_INFO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !is_session_showing() {
        return false;
    }
    *pending = Some(notice.clone());
    true
}

/// Never cover the waveform while the speaker is still talking.
pub fn show_info_notice(app_handle: &AppHandle, notice: Notice) {
    if !defer_info(&notice) {
        show_overlay_notice(app_handle, &notice);
    }
}

/// Hides the notice early, unless a new session has replaced it.
pub fn dismiss_overlay_notice(app_handle: &AppHandle) {
    let shown = OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst);
    if !is_session_showing() && OVERLAY_NOTICE_GENERATION.load(Ordering::SeqCst) == shown {
        hide_recording_overlay(app_handle);
    }
}

pub fn is_session_showing() -> bool {
    OVERLAY_SESSION_SHOWING.load(Ordering::SeqCst)
}

/// Updates the overlay window position based on current settings
pub fn update_overlay_position(app_handle: &AppHandle) {
    // Positioning queries monitors/cursor and moves the window, so it must run
    // on the main thread — see show_overlay_state.
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || update_overlay_position_on_main(&handle));
}

fn update_overlay_position_on_main(app_handle: &AppHandle) {
    let settings = settings::get_settings(app_handle);
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        // Use the window's current size so centering stays correct whether the
        // overlay is in compact or streaming layout.
        let (width, height) = current_overlay_logical_size(&overlay_window)
            .unwrap_or((OVERLAY_WIDTH, OVERLAY_HEIGHT));
        if let Some((x, y)) = calculate_overlay_position(app_handle, width, height, &settings) {
            let _ = overlay_window
                .set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
            let _ = overlay_window.emit(
                "overlay-placement",
                (settings.overlay_position, settings.overlay_align),
            );
            if idle_on_screen() {
                pointer().shown_at = Some(Rect::new(x, y, width, height));
            }
        }
    }
}

/// The indicator was dragged and let go: adopt the nearest of the six anchors
/// (top or bottom, by left, centre or right), remember it and settle there.
pub fn snap_to_nearest_anchor(app_handle: &AppHandle) {
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        let Some(window) = handle.get_webview_window("recording_overlay") else {
            return;
        };
        let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
            return;
        };
        let centre_x = position.x as f64 + size.width as f64 / 2.0;
        let centre_y = position.y as f64 + size.height as f64 / 2.0;
        // Physical coordinates throughout: monitors report theirs the same way.
        let monitor = handle.available_monitors().ok().and_then(|monitors| {
            monitors.into_iter().find(|monitor| {
                let origin = monitor.position();
                let extent = monitor.size();
                centre_x >= origin.x as f64
                    && centre_x < origin.x as f64 + extent.width as f64
                    && centre_y >= origin.y as f64
                    && centre_y < origin.y as f64 + extent.height as f64
            })
        });
        let Some(monitor) = monitor else {
            update_overlay_position_on_main(&handle);
            return;
        };
        let across = (centre_x - monitor.position().x as f64) / monitor.size().width as f64;
        let down = (centre_y - monitor.position().y as f64) / monitor.size().height as f64;

        let mut settings = settings::get_settings(&handle);
        settings.overlay_align = nearest_align(across);
        settings.overlay_position = if down < 0.5 {
            OverlayPosition::Top
        } else {
            OverlayPosition::Bottom
        };
        settings::write_settings(&handle, settings);
        update_overlay_position_on_main(&handle);
    });
}

/// Which third of the screen a point falls in, given its fraction across it.
fn nearest_align(across: f64) -> OverlayAlign {
    if across < 1.0 / 3.0 {
        OverlayAlign::Left
    } else if across > 2.0 / 3.0 {
        OverlayAlign::Right
    } else {
        OverlayAlign::Center
    }
}

/// Generation counter bumped every time the overlay is shown or dismissed. The delayed
/// `hide()` below only unmaps the window if no show happened after it was
/// scheduled, so a hide left over from a finished transcription can never
/// take down the overlay of a session that started in the meantime — e.g. a
/// press the coordinator remembered while the pipeline was busy and started
/// the instant it drained, well inside the 300 ms hide delay.
static OVERLAY_SHOW_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The show generation of the latest notice; it's on screen while this matches
/// `OVERLAY_SHOW_GENERATION`.
static OVERLAY_NOTICE_GENERATION: AtomicU64 = AtomicU64::new(u64::MAX);

/// Set while the overlay shows a recording or transcribing session.
static OVERLAY_SESSION_SHOWING: AtomicBool = AtomicBool::new(false);

/// Whether the overlay's current session uses the Live window. The style alone
/// can't say: a model that doesn't stream gets the compact pill under Live too.
static OVERLAY_SESSION_LIVE: AtomicBool = AtomicBool::new(false);

/// Hides the recording overlay window with fade-out animation
pub fn hide_recording_overlay(app_handle: &AppHandle) {
    hide_overlay(app_handle, false);
}

/// A deliberate cancel fades a little longer, before the Undo card rises.
pub fn hide_cancelled_overlay(app_handle: &AppHandle) {
    hide_overlay(app_handle, true);
}

fn hide_overlay(app_handle: &AppHandle, cancelled: bool) {
    let session_ended = OVERLAY_SESSION_SHOWING.swap(false, Ordering::SeqCst);
    if session_ended {
        if let Some(notice) = take_pending_info() {
            OVERLAY_SESSION_LIVE.store(false, Ordering::SeqCst);
            show_overlay_notice(app_handle, &notice);
            return;
        }
    }
    OVERLAY_SESSION_LIVE.store(false, Ordering::SeqCst);
    // A very quick cancel may arrive before the queued show. Order both on
    // the same thread, including the final generation check and native hide.
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        let Some(window) = handle.get_webview_window("recording_overlay") else {
            return;
        };
        let scheduled_at = OVERLAY_SHOW_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = window.emit("hide-overlay", cancelled);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let _ = handle.run_on_main_thread(move || {
                if OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst) == scheduled_at {
                    let _ = window.hide();
                }
            });
        });
    });
}

// ---------- The pill while nothing is dictated ----------
//
// Nothing is shown while idle, so the pill's buttons need a way in: the
// pointer resting on the strip of screen edge the pill rises from. A thread
// reads the pointer a few times a second and does the rest on the main
// thread, and only when the pointer is by that strip or the pill is up.

/// How often the pointer is read.
const POINTER_TICK: Duration = Duration::from_millis(150);
/// How long the pointer rests on the strip before the pill comes up: long
/// enough that a pointer crossing it on its way to the Dock brings nothing.
const IDLE_DWELL: Duration = Duration::from_millis(350);
/// How long the pill stays once the pointer has left it.
const IDLE_LEAVE: Duration = Duration::from_millis(700);
/// Centre the hover target on the pill at its configured anchor.
const STRIP_WIDTH: f64 = 140.0;
// Include the resting position of the pill itself, not just the gap
// between it and the Dock. Dwell still filters out a passing pointer.
const STRIP_DEPTH: f64 = 42.0;
/// The pointer may be this far outside the pill's window and still hold it.
const IDLE_SLACK: f64 = 8.0;
/// Half the idle pill with its margin, for an indicator kept to a side.
const IDLE_PILL_HALF: f64 = 64.0;
/// The strip is worked out again after this long, in case the screens, the
/// Dock or the pill's anchor changed.
const STRIP_AGE: Duration = Duration::from_secs(2);

/// The show generation of the idle pill; it's on screen while this matches
/// `OVERLAY_SHOW_GENERATION`, and reset once it is told to hide.
static OVERLAY_IDLE_GENERATION: AtomicU64 = AtomicU64::new(u64::MAX);

fn idle_on_screen() -> bool {
    OVERLAY_IDLE_GENERATION.load(Ordering::SeqCst) == OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst)
}

/// A rectangle in logical points, in the screens' shared top-left space.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Rect {
    fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn contains(&self, (px, py): (i32, i32)) -> bool {
        let (px, py) = (px as f64, py as f64);
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }

    fn grown(&self, by: f64) -> Self {
        Self::new(
            self.x - by,
            self.y - by,
            self.width + 2.0 * by,
            self.height + 2.0 * by,
        )
    }
}

/// Where the strip is on the screen the pointer was on when it was worked
/// out.
struct Strip {
    at: Instant,
    screen: Rect,
    strip: Rect,
}

struct PointerWatch {
    last: Option<(i32, i32)>,
    strip: Option<Strip>,
    /// Since when the pointer rests on the strip.
    entered_at: Option<Instant>,
    /// Since when the pointer is off the idle pill.
    left_at: Option<Instant>,
    /// The idle pill's window.
    shown_at: Option<Rect>,
    /// The pointer has been off the strip since the pill last came up: one
    /// left resting there after a button was pressed brings nothing back.
    armed: bool,
}

static POINTER: Mutex<PointerWatch> = Mutex::new(PointerWatch {
    last: None,
    strip: None,
    entered_at: None,
    left_at: None,
    shown_at: None,
    armed: true,
});

fn pointer() -> std::sync::MutexGuard<'static, PointerWatch> {
    POINTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The strip of `window` (the compact overlay window at its anchor) that the
/// pointer rests on to bring the pill up.
fn strip_of(window: Rect, position: OverlayPosition, align: OverlayAlign) -> Rect {
    let centre = match align {
        OverlayAlign::Left => window.x + IDLE_PILL_HALF,
        OverlayAlign::Center => window.x + window.width / 2.0,
        OverlayAlign::Right => window.x + window.width - IDLE_PILL_HALF,
    };
    let y = match position {
        OverlayPosition::Top => window.y,
        OverlayPosition::Bottom => window.y + window.height - STRIP_DEPTH,
    };
    Rect::new(centre - STRIP_WIDTH / 2.0, y, STRIP_WIDTH, STRIP_DEPTH)
}

/// Starts watching the pointer for the idle pill. Call once, at setup.
pub fn watch_pointer(app_handle: &AppHandle) {
    let app = app_handle.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(POINTER_TICK);
        if !OVERLAY_ENABLED.load(Ordering::Relaxed) {
            continue;
        }
        let Some(at) = input::cursor_position_if_free(&app) else {
            continue;
        };
        // Most ticks end here: the pointer is nowhere near the strip.
        let worth_a_look = {
            let mut watch = pointer();
            let moved = watch.last.replace(at) != Some(at);
            let by_the_strip = match &watch.strip {
                Some(strip) if strip.at.elapsed() < STRIP_AGE && strip.screen.contains(at) => {
                    let on_strip = strip.strip.contains(at);
                    if !on_strip {
                        watch.armed = true;
                    }
                    on_strip
                }
                // Not known for this screen, or stale: work it out, but only
                // for a pointer that moves.
                _ => moved,
            };
            by_the_strip || watch.entered_at.is_some() || idle_on_screen()
        };
        if worth_a_look {
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || pointer_tick(&handle, at));
        }
    });
}

/// One look at the pointer, on the main thread: brings the idle pill up when
/// the pointer has rested on the strip, and takes it away once it has left.
fn pointer_tick(app_handle: &AppHandle, at: (i32, i32)) {
    let pressed = objc2_app_kit::NSEvent::pressedMouseButtons() != 0;

    if idle_on_screen() {
        let mut watch = pointer();
        let over = watch
            .shown_at
            .is_some_and(|window| window.grown(IDLE_SLACK).contains(at));
        // A pressed button is a drag of the pill, which moves its window.
        if over || pressed {
            watch.left_at = None;
            return;
        }
        let left = *watch.left_at.get_or_insert_with(Instant::now);
        if left.elapsed() >= IDLE_LEAVE {
            drop(watch);
            hide_idle(app_handle);
        }
        return;
    }

    let free = !pressed
        && !OVERLAY_SESSION_SHOWING.load(Ordering::SeqCst)
        && !is_hidden_by_user()
        && app_handle
            .get_webview_window("recording_overlay")
            .is_some_and(|window| !window.is_visible().unwrap_or(true));
    if !free {
        let mut watch = pointer();
        watch.entered_at = None;
        watch.left_at = None;
        return;
    }

    let stale = pointer()
        .strip
        .as_ref()
        .is_none_or(|strip| strip.at.elapsed() >= STRIP_AGE || !strip.screen.contains(at));
    if stale {
        let strip = current_strip(app_handle);
        pointer().strip = strip;
    }

    let mut watch = pointer();
    let on_strip = watch
        .strip
        .as_ref()
        .is_some_and(|strip| strip.strip.contains(at));
    if !on_strip {
        watch.entered_at = None;
        watch.armed = true;
        return;
    }
    if !watch.armed {
        return;
    }
    let entered = *watch.entered_at.get_or_insert_with(Instant::now);
    if entered.elapsed() >= IDLE_DWELL {
        watch.entered_at = None;
        drop(watch);
        show_idle_on_main(app_handle);
    }
}

/// The strip on the screen the pointer is on, or none while the setting is
/// off (an empty strip is kept, so the settings are not read on every tick).
fn current_strip(app_handle: &AppHandle) -> Option<Strip> {
    let monitor = get_monitor_with_cursor(app_handle)?;
    let scale = monitor.scale_factor();
    let screen = Rect::new(
        monitor.position().x as f64 / scale,
        monitor.position().y as f64 / scale,
        monitor.size().width as f64 / scale,
        monitor.size().height as f64 / scale,
    );
    let settings = settings::get_settings(app_handle);
    let strip = if settings.overlay_hover_actions && settings.overlay_style != OverlayStyle::None {
        let (x, y) =
            calculate_overlay_position(app_handle, OVERLAY_WIDTH, OVERLAY_HEIGHT, &settings)?;
        strip_of(
            Rect::new(x, y, OVERLAY_WIDTH, OVERLAY_HEIGHT),
            settings.overlay_position,
            settings.overlay_align,
        )
    } else {
        Rect::new(0.0, 0.0, 0.0, 0.0)
    };
    Some(Strip {
        at: Instant::now(),
        screen,
        strip,
    })
}

fn show_idle_on_main(app_handle: &AppHandle) {
    let settings = settings::get_settings(app_handle);
    let (width, height) = overlay_dimensions(IDLE_STATE);
    let Some((x, y)) = calculate_overlay_position(app_handle, width, height, &settings) else {
        return;
    };
    show_overlay_state_on_main(app_handle, IDLE_STATE, None);
    OVERLAY_IDLE_GENERATION.store(
        OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst),
        Ordering::SeqCst,
    );
    let mut watch = pointer();
    watch.shown_at = Some(Rect::new(x, y, width, height));
    watch.left_at = None;
    watch.armed = false;
}

/// Takes the idle pill away, unless something else has the indicator by now.
fn hide_idle(app_handle: &AppHandle) {
    if idle_on_screen() {
        OVERLAY_IDLE_GENERATION.store(u64::MAX, Ordering::SeqCst);
        hide_recording_overlay(app_handle);
    }
}

// ---------- Hidden for a while ----------

/// How long the user asked the pill to stay away, from its own menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum HideFor {
    TenMinutes,
    Hour,
    /// Until Cotorra is next started.
    Session,
}

#[derive(Clone, Copy)]
enum Hidden {
    Until(Instant),
    Session,
}

static HIDDEN: Mutex<Option<Hidden>> = Mutex::new(None);

/// Whether the user has the pill hidden right now. Notices still show: the
/// user hid the pill, not what goes wrong.
pub fn is_hidden_by_user() -> bool {
    let mut hidden = HIDDEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if matches!(*hidden, Some(Hidden::Until(until)) if Instant::now() >= until) {
        *hidden = None;
    }
    hidden.is_some()
}

fn set_hidden(to: Option<Hidden>) {
    *HIDDEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = to;
}

/// Hides the pill, dictating or not, and says so on a card that can undo it.
/// The tray menu gets a line that brings it back, too.
pub fn hide_for(app_handle: &AppHandle, period: HideFor) {
    let length = match period {
        HideFor::TenMinutes => Some(Duration::from_secs(10 * 60)),
        HideFor::Hour => Some(Duration::from_secs(60 * 60)),
        HideFor::Session => None,
    };
    set_hidden(Some(match length {
        Some(length) => Hidden::Until(Instant::now() + length),
        None => Hidden::Session,
    }));
    OVERLAY_IDLE_GENERATION.store(u64::MAX, Ordering::SeqCst);
    hide_recording_overlay(app_handle);
    crate::tray::update_tray_menu(app_handle);
    notices::inform(
        app_handle,
        Notice::new(NoticeCode::IndicatorHidden, NoticeSource::Dictation)
            .with_action(NoticeAction::ShowIndicator),
    );

    // The tray's line goes when the time is up.
    if let Some(length) = length {
        let handle = app_handle.clone();
        std::thread::spawn(move || {
            std::thread::sleep(length + Duration::from_secs(1));
            if !is_hidden_by_user() {
                crate::tray::update_tray_menu(&handle);
            }
        });
    }
}

/// Undoes [`hide_for`].
pub fn show_again(app_handle: &AppHandle) {
    set_hidden(None);
    crate::tray::update_tray_menu(app_handle);
}

/// The pill's own menu: hide it for a while.
#[tauri::command]
#[specta::specta]
pub fn hide_overlay_for(app: AppHandle, period: HideFor) {
    hide_for(&app, period);
}

/// The idle pill's copy button: the last dictation goes to the clipboard and
/// a card says so.
#[tauri::command]
#[specta::specta]
pub fn copy_last_dictation_from_overlay(app: AppHandle) {
    let code = if crate::tray::copy_last_transcript(&app) {
        NoticeCode::LastDictationCopied
    } else {
        NoticeCode::NoDictationToCopy
    };
    notices::inform(&app, Notice::new(code, NoticeSource::Dictation));
}

/// The idle pill's other two buttons: the main window, or its vocabulary
/// page ready for a term.
#[tauri::command]
#[specta::specta]
pub fn open_app_from_overlay(app: AppHandle, add_term: bool) {
    hide_idle(&app);
    if add_term {
        crate::app_menu::add_term(&app);
    } else {
        crate::app_menu::open_window(&app);
    }
}

// Cached "overlay is enabled" flag, kept in sync with overlay_style. Avoids
// reading the Tauri store on every audio callback (~24 Hz during recording).
// Defaults to false so the audio path doesn't emit until lib.rs::setup
// populates the cache from initial settings.
static OVERLAY_ENABLED: AtomicBool = AtomicBool::new(false);

/// Update the cached overlay-enabled flag. Called from `lib.rs` at
/// startup after settings load, and from `change_overlay_style_setting`
/// whenever the user changes whether the overlay is shown.
pub fn update_overlay_enabled_cache(enabled: bool) {
    OVERLAY_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn emit_levels(app_handle: &AppHandle, levels: &[f32]) {
    // Skip emission when the overlay is disabled. The recording_overlay
    // window is created at boot regardless of overlay_style, so without this
    // guard a hidden overlay's WebKit subprocess still
    // processes every event. Each event drives some kind of WebKit
    // C++ allocation that accumulates without bound (mechanism not
    // directly characterized; see issue #1279 for the investigation).
    // For users with `overlay_style: none` this skip eliminates the upstream
    // driver of that accumulation.
    if !OVERLAY_ENABLED.load(Ordering::Relaxed) {
        return;
    }

    // Throttle to ~30 FPS. Even with the overlay enabled, the raw audio
    // callback fires far faster than the UI needs; capping emission rate
    // cuts the per-frame `eval_script`/IPC volume that drives the wry
    // memory growth in issue #1279 (upstream tauri-apps/wry#1489).
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let last = LAST_MIC_LEVEL_EMIT.load(Ordering::Relaxed);
    if now.saturating_sub(last) < EMIT_THROTTLE_MS {
        return;
    }
    LAST_MIC_LEVEL_EMIT.store(now, Ordering::Relaxed);

    // Target only the overlay window. In Tauri 2 both `AppHandle::emit`
    // and `WebviewWindow::emit` broadcast to all webviews; Tauri's
    // listener filter then skips webviews with no registered listener
    // for the event, so the settings webview never received `mic-level`.
    // But the previous dual-call pattern still produced two `eval_script`
    // calls to the overlay per audio callback (one from each .emit()).
    // `emit_to` with the overlay's window label produces a single
    // eval_script call per callback, cutting the per-callback WebKit
    // dispatch work in half.
    let _ = app_handle.emit_to("recording_overlay", "mic-level", levels);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_gets_the_card_size_whatever_session_it_replaces() {
        for session in ["streaming", "recording"] {
            assert_eq!(
                overlay_dimensions(notice_state(is_live_state(session))),
                (NOTICE_WIDTH, NOTICE_HEIGHT)
            );
        }
        assert_eq!(
            overlay_dimensions("recording"),
            (OVERLAY_WIDTH, OVERLAY_HEIGHT)
        );
    }

    #[test]
    fn hiding_the_pill_mid_recording_does_not_allow_a_notice_to_unmute() {
        assert!(!can_sound_card(false, true));
        assert!(!can_sound_card(true, true));
        assert!(!can_sound_card(true, false));
        assert!(can_sound_card(false, false));
    }

    #[test]
    fn only_the_visible_card_can_play_and_only_once() {
        let mut pending = Some((2, SoundType::Success));
        assert_eq!(take_card_sound(&mut pending, 1, 2), None);
        assert_eq!(
            take_card_sound(&mut pending, 2, 2),
            Some(SoundType::Success)
        );
        assert_eq!(take_card_sound(&mut pending, 2, 2), None);
        let mut hidden = Some((3, SoundType::Cancel));
        assert_eq!(take_card_sound(&mut hidden, 3, 4), None);
    }

    #[test]
    fn the_strip_hugs_the_edge_under_the_pill() {
        let window = Rect::new(100.0, 800.0, OVERLAY_WIDTH, OVERLAY_HEIGHT);
        let bottom = strip_of(window, OverlayPosition::Bottom, OverlayAlign::Center);
        // The last points before the edge, centred on the window.
        assert!(bottom.contains((233, 849)));
        assert!(bottom.contains((233, 825)));
        assert!(!bottom.contains((233, 805)));
        assert!(!bottom.contains((120, 849)));

        let top_left = strip_of(window, OverlayPosition::Top, OverlayAlign::Left);
        assert!(top_left.contains((120, 800)));
        assert!(top_left.contains((120, 825)));
        assert!(!top_left.contains((120, 845)));
        assert!(!top_left.contains((300, 800)));
    }

    #[test]
    fn the_pill_can_be_hidden_and_brought_back() {
        set_hidden(Some(Hidden::Session));
        assert!(is_hidden_by_user());
        set_hidden(Some(Hidden::Until(Instant::now() - Duration::from_secs(1))));
        assert!(!is_hidden_by_user(), "a hide whose time is up is over");
        set_hidden(Some(Hidden::Until(
            Instant::now() + Duration::from_secs(60),
        )));
        assert!(is_hidden_by_user());
        set_hidden(None);
        assert!(!is_hidden_by_user());
    }

    #[test]
    fn a_dragged_indicator_snaps_to_the_third_it_was_dropped_in() {
        assert_eq!(nearest_align(0.05), OverlayAlign::Left);
        assert_eq!(nearest_align(0.5), OverlayAlign::Center);
        assert_eq!(nearest_align(0.9), OverlayAlign::Right);
    }

    #[test]
    fn monitor_hit_test_uses_half_open_physical_bounds() {
        let position = PhysicalPosition::new(-2560, -200);
        let size = PhysicalSize::new(2560, 1440);

        assert!(is_mouse_within_monitor((-2560, -200), &position, &size));
        assert!(is_mouse_within_monitor((-1, 1239), &position, &size));
        assert!(!is_mouse_within_monitor((0, 0), &position, &size));
        assert!(!is_mouse_within_monitor((-1, 1240), &position, &size));
    }
}
