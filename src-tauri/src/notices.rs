//! Notices: how Handy reports a failure that happens in the background.
//! [`raise`] is the one way to do it; see "Error notices" in `AGENTS.md` for
//! how to add one.
//!
//! A dictation notice replaces the overlay, so a failure site calls [`raise`]
//! instead of hiding it. If another session owns the overlay by then, call
//! [`raise_without_overlay`].
//!
//! [`inform`] is the one exception to "notices are failures": something the
//! user may want to know about or undo, such as a word learned from their
//! correction. It is shown on the indicator's card only, never kept in the
//! store, the tray or the main window, and it may carry a [`NoticeAction`]
//! that the card offers as a button.

use crate::audio_feedback::SoundType;
use crate::overlay;
use crate::tray;
use crate::tray_i18n::TrayStrings;
use log::warn;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum NoticeLevel {
    /// Nothing came out, or Handy can't do its job.
    Error,
    /// The user got a result, but not the one they set up.
    Warning,
    /// Nothing went wrong; see [`inform`].
    Info,
}

/// Each source has one slot in the store. Only dictation notices use the
/// overlay: a file job finishes while the user is doing something else, and
/// `Model` is a switch the user made in Settings or the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum NoticeSource {
    Dictation,
    File,
    Model,
}

/// The frontend maps each code to its text in `src/lib/notices.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum NoticeCode {
    TranscriptionFailed,
    PasteFailed,
    NoMicrophone,
    MicrophoneSilent,
    MicPermissionDenied,
    RecordingFailed,
    ModelLoadFailed,
    NoModelSelected,
    PostProcessFailed,
    FileTranscriptionFailed,
    FilePostProcessFailed,
    /// The local cleanup model could not run; the transcript was pasted as
    /// it was heard.
    CleanupFailed,
    /// No text field had the focus, so the text was left on the clipboard.
    NoTextField,
    /// A word from the user's correction went into the dictionary; `detail`
    /// is the word.
    WordLearned,
    /// A recording was cancelled and kept in history in case it was a slip.
    DictationCancelled,
    /// The recording microphone changed without the user choosing it;
    /// `detail` is its name.
    MicrophoneChanged,
    /// A newer version is published; `detail` is its number.
    UpdateAvailable,
    /// The last dictation was copied from the indicator.
    LastDictationCopied,
    /// The indicator was asked for the last dictation and there is none.
    NoDictationToCopy,
    /// The user hid the indicator for a while from its own menu.
    IndicatorHidden,
}

impl NoticeCode {
    fn level(self) -> NoticeLevel {
        match self {
            Self::TranscriptionFailed
            | Self::PasteFailed
            | Self::NoMicrophone
            | Self::MicrophoneSilent
            | Self::MicPermissionDenied
            | Self::RecordingFailed
            | Self::ModelLoadFailed
            | Self::NoModelSelected
            | Self::FileTranscriptionFailed => NoticeLevel::Error,
            Self::PostProcessFailed
            | Self::FilePostProcessFailed
            | Self::CleanupFailed
            | Self::NoTextField => NoticeLevel::Warning,
            Self::WordLearned
            | Self::DictationCancelled
            | Self::MicrophoneChanged
            | Self::UpdateAvailable
            | Self::LastDictationCopied
            | Self::NoDictationToCopy
            | Self::IndicatorHidden => NoticeLevel::Info,
        }
    }

    /// The same `errors.*Title` string the frontend shows (see `build.rs`).
    pub fn tray_title(self, strings: &TrayStrings) -> &str {
        match self {
            Self::TranscriptionFailed => &strings.transcription_failed_title,
            Self::PasteFailed => &strings.paste_failed_title,
            Self::NoMicrophone => &strings.no_input_device_title,
            Self::MicrophoneSilent => &strings.microphone_silent_title,
            Self::MicPermissionDenied => &strings.mic_permission_denied_title,
            Self::RecordingFailed => &strings.recording_failed_title,
            Self::ModelLoadFailed => &strings.model_load_failed_title,
            Self::NoModelSelected => &strings.no_model_selected_title,
            Self::PostProcessFailed => &strings.post_process_failed_title,
            Self::FileTranscriptionFailed => &strings.file_transcription_failed_title,
            Self::FilePostProcessFailed => &strings.file_post_process_failed_title,
            Self::CleanupFailed => &strings.cleanup_failed_title,
            Self::NoTextField => &strings.no_text_field_title,
            Self::WordLearned => &strings.word_learned_title,
            Self::DictationCancelled => &strings.dictation_cancelled_title,
            Self::MicrophoneChanged => &strings.microphone_changed_title,
            Self::UpdateAvailable => &strings.update_available_title,
            Self::LastDictationCopied => &strings.last_dictation_copied_title,
            Self::NoDictationToCopy => &strings.no_dictation_to_copy_title,
            Self::IndicatorHidden => &strings.indicator_hidden_title,
        }
    }
}

/// What the button on an informational notice does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NoticeAction {
    /// Undo learning these words: take them out of the dictionary again.
    ForgetWords { words: Vec<String> },
    /// Undo a cancel: transcribe the kept recording and paste it.
    RecoverDictation { entry_id: i64 },
    /// Not an undo: install the version the notice announces and restart.
    InstallUpdate,
    /// Not an undo: transcribe again the recording a failed dictation left
    /// in the history, and paste it.
    RetryDictation { entry_id: i64 },
    /// Not an undo: open the settings where the microphone is chosen.
    OpenMicrophoneSettings,
    /// Undo hiding the indicator from its menu.
    ShowIndicator,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Notice {
    pub code: NoticeCode,
    pub level: NoticeLevel,
    pub source: NoticeSource,
    /// What only Rust knows, such as a model name or a raw error.
    pub detail: Option<String>,
    /// The card's button, for an informational notice.
    pub action: Option<NoticeAction>,
}

impl Notice {
    pub fn sound(&self) -> SoundType {
        match self.code {
            NoticeCode::WordLearned | NoticeCode::LastDictationCopied => SoundType::Success,
            NoticeCode::DictationCancelled => SoundType::Cancel,
            NoticeCode::NoDictationToCopy => SoundType::Warning,
            _ => match self.level {
                NoticeLevel::Error => SoundType::Error,
                NoticeLevel::Warning => SoundType::Warning,
                NoticeLevel::Info => SoundType::Info,
            },
        }
    }

    pub fn new(code: NoticeCode, source: NoticeSource) -> Self {
        Self {
            code,
            level: code.level(),
            source,
            detail: None,
            action: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<Option<String>>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn with_action(mut self, action: NoticeAction) -> Self {
        self.action = Some(action);
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct NoticesChanged {
    /// Every active notice, newest first.
    pub notices: Vec<Notice>,
    /// `None` when a notice was cleared.
    pub raised: Option<Notice>,
}

/// The active notices, newest first.
#[derive(Default)]
pub struct NoticeStore(Mutex<Vec<Notice>>);

impl NoticeStore {
    fn lock(&self) -> MutexGuard<'_, Vec<Notice>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn insert(active: &mut Vec<Notice>, notice: Notice) {
    remove(active, notice.source, None);
    active.insert(0, notice);
}

/// Removes the source's notice, if it has `code` when one is given. Returns
/// whether one was removed.
fn remove(active: &mut Vec<Notice>, source: NoticeSource, code: Option<NoticeCode>) -> bool {
    let before = active.len();
    active.retain(|notice| notice.source != source || code.is_some_and(|code| notice.code != code));
    active.len() != before
}

/// The notice the tray shows: the newest at the highest level. Informational
/// notices are never stored, so they never get here.
fn headline(active: &[Notice]) -> Option<&Notice> {
    active
        .iter()
        .find(|notice| notice.level == NoticeLevel::Error)
        .or(active.first())
}

/// Sent under the store's lock, so the last event always matches the store.
fn publish(app: &AppHandle, active: &[Notice], raised: Option<Notice>) {
    let event = NoticesChanged {
        notices: active.to_vec(),
        raised,
    };
    if let Err(e) = event.emit(app) {
        warn!("Failed to emit notices-changed: {e}");
    }
}

/// Replaces the source's previous notice. A dictation notice also replaces the
/// overlay.
pub fn raise(app: &AppHandle, notice: Notice) {
    if notice.source == NoticeSource::Dictation {
        overlay::show_overlay_notice(app, &notice);
    }
    raise_without_overlay(app, notice);
}

/// [`raise`] for a failure that isn't the session on the overlay, such as a
/// late paste from an earlier one.
pub fn raise_without_overlay(app: &AppHandle, notice: Notice) {
    {
        let store = app.state::<NoticeStore>();
        let mut active = store.lock();
        insert(&mut active, notice.clone());
        publish(app, &active, Some(notice));
    }
    tray::refresh_tray_icon(app);
}

/// Shows an informational notice on the indicator's card, and nowhere else.
/// While a dictation owns the indicator it waits for that dictation to end.
pub fn inform(app: &AppHandle, notice: Notice) {
    debug_assert_eq!(notice.level, NoticeLevel::Info);
    overlay::show_info_notice(app, notice);
}

/// Call when `source` next succeeds, before raising anything about that run.
pub fn clear(app: &AppHandle, source: NoticeSource) {
    clear_matching(app, source, None);
}

/// Clears the source's notice, but only if it has `code` when one is given.
pub fn clear_matching(app: &AppHandle, source: NoticeSource, code: Option<NoticeCode>) {
    let cleared = {
        let store = app.state::<NoticeStore>();
        let mut active = store.lock();
        let cleared = remove(&mut active, source, code);
        if cleared {
            publish(app, &active, None);
        }
        cleared
    };
    if cleared {
        tray::refresh_tray_icon(app);
    }
}

pub fn tray_headline(app: &AppHandle) -> Option<Notice> {
    let store = app.state::<NoticeStore>();
    let active = store.lock();
    headline(&active).cloned()
}

#[tauri::command]
#[specta::specta]
pub fn get_active_notices(store: State<'_, NoticeStore>) -> Vec<Notice> {
    store.lock().clone()
}

/// The user is done with a notice. Matching the code leaves alone a newer
/// notice that replaced it after the user's view was drawn.
#[tauri::command]
#[specta::specta]
pub fn dismiss_notice(app: AppHandle, source: NoticeSource, code: NoticeCode) {
    clear_matching(&app, source, Some(code));
}

/// Hides the overlay notice; it stays active in the tray and footer.
#[tauri::command]
#[specta::specta]
pub fn dismiss_overlay_notice(app: AppHandle) {
    overlay::dismiss_overlay_notice(&app);
}

/// The button on an informational notice's card was pressed.
#[tauri::command]
#[specta::specta]
pub fn run_notice_action(app: AppHandle, action: NoticeAction) {
    overlay::dismiss_overlay_notice(&app);
    match action {
        NoticeAction::ForgetWords { words } => crate::learning::forget(&app, &words),
        NoticeAction::RecoverDictation { entry_id } => {
            crate::recovery::recover_in_background(&app, entry_id)
        }
        NoticeAction::InstallUpdate => crate::app_update::install_in_background(&app),
        NoticeAction::RetryDictation { entry_id } => {
            crate::recovery::recover_in_background(&app, entry_id)
        }
        NoticeAction::OpenMicrophoneSettings => {
            crate::app_menu::open_settings(&app, Some("general"))
        }
        NoticeAction::ShowIndicator => overlay::show_again(&app),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictation(code: NoticeCode) -> Notice {
        Notice::new(code, NoticeSource::Dictation)
    }

    fn file(code: NoticeCode) -> Notice {
        Notice::new(code, NoticeSource::File)
    }

    #[test]
    fn a_card_sounds_like_its_outcome() {
        use NoticeCode::*;
        for (code, expected) in [
            (WordLearned, SoundType::Success),
            (LastDictationCopied, SoundType::Success),
            (DictationCancelled, SoundType::Cancel),
            (MicrophoneChanged, SoundType::Info),
            (NoDictationToCopy, SoundType::Warning),
            (NoTextField, SoundType::Warning),
            (MicrophoneSilent, SoundType::Error),
        ] {
            assert_eq!(dictation(code).sound(), expected);
        }
    }

    #[test]
    fn each_source_keeps_only_its_newest_notice_newest_first() {
        let mut active = Vec::new();
        insert(&mut active, dictation(NoticeCode::PasteFailed));
        insert(&mut active, file(NoticeCode::FileTranscriptionFailed));
        insert(&mut active, dictation(NoticeCode::PostProcessFailed));

        assert_eq!(
            active,
            vec![
                dictation(NoticeCode::PostProcessFailed),
                file(NoticeCode::FileTranscriptionFailed),
            ]
        );
    }

    #[test]
    fn no_model_selected_is_an_error() {
        assert_eq!(NoticeCode::NoModelSelected.level(), NoticeLevel::Error);
    }

    #[test]
    fn clearing_removes_only_that_source() {
        let mut active = vec![file(NoticeCode::FileTranscriptionFailed)];

        assert!(!remove(&mut active, NoticeSource::Dictation, None));
        assert!(remove(&mut active, NoticeSource::File, None));
        assert!(active.is_empty());
    }

    #[test]
    fn dismissing_spares_a_newer_notice_from_the_same_source() {
        let mut active = vec![dictation(NoticeCode::PasteFailed)];

        let stale = Some(NoticeCode::PostProcessFailed);
        assert!(!remove(&mut active, NoticeSource::Dictation, stale));
        assert_eq!(active, vec![dictation(NoticeCode::PasteFailed)]);

        let shown = Some(NoticeCode::PasteFailed);
        assert!(remove(&mut active, NoticeSource::Dictation, shown));
        assert!(active.is_empty());
    }

    #[test]
    fn headline_prefers_an_older_error_to_a_newer_warning() {
        let mut active = Vec::new();
        assert_eq!(headline(&active), None);

        insert(&mut active, file(NoticeCode::FileTranscriptionFailed));
        insert(&mut active, dictation(NoticeCode::PostProcessFailed));
        assert_eq!(
            headline(&active),
            Some(&file(NoticeCode::FileTranscriptionFailed))
        );
    }
}
