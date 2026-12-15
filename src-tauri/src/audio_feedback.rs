//! Dictation cues. A slow output device must never hold up capture or paste,
//! or start playing a previous cue over the next recording.

use crate::audio_toolkit::audio::output_device_name;
use crate::managers::audio::AudioRecordingManager;
use crate::settings::{self, AppSettings, SoundTheme};
use log::{debug, error, warn};
use rodio::cpal::traits::HostTrait;
use rodio::{Decoder, DeviceSinkBuilder, Player, Source};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundType {
    Start,
    Stop,
    Cancel,
    Lock,
    Success,
    Info,
    Warning,
    Error,
}

// Other themes and user-provided files are pairs. Don't mix in sounds from
// another theme on a cancellation or failure.
fn sound_path(settings: &AppSettings, sound: SoundType) -> Option<String> {
    if !settings.audio_feedback || settings.audio_feedback_volume <= 0.0 {
        return None;
    }
    Some(match (settings.sound_theme, sound) {
        (SoundTheme::Custom, SoundType::Start) => "custom_start.wav".into(),
        (SoundTheme::Custom, SoundType::Stop) => "custom_stop.wav".into(),
        (theme, SoundType::Start) => theme.to_start_path(),
        (theme, SoundType::Stop) => theme.to_stop_path(),
        (SoundTheme::Cotorra, SoundType::Cancel) => "resources/cotorra_cancel.wav".into(),
        (SoundTheme::Cotorra, SoundType::Lock) => "resources/cotorra_lock.wav".into(),
        (SoundTheme::Cotorra, SoundType::Success) => "resources/cotorra_success.wav".into(),
        (SoundTheme::Cotorra, SoundType::Info) => "resources/cotorra_info.wav".into(),
        (SoundTheme::Cotorra, SoundType::Warning) => "resources/cotorra_warning.wav".into(),
        (SoundTheme::Cotorra, SoundType::Error) => "resources/cotorra_error.wav".into(),
        _ => return None,
    })
}

fn resolve_sound_path(
    app: &AppHandle,
    settings: &AppSettings,
    sound: SoundType,
) -> Option<PathBuf> {
    let path = sound_path(settings, sound)?;
    if settings.sound_theme == SoundTheme::Custom {
        crate::portable::resolve_app_data(app, &path).ok()
    } else {
        app.path()
            .resolve(path, tauri::path::BaseDirectory::Resource)
            .ok()
    }
}

// Reserve a cue at the transition, before handing work to another thread.
// A later transition supersedes it even if the threads run out of order.
static LATEST: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
pub struct Cue(u64);

impl Cue {
    pub fn next() -> Self {
        Self(LATEST.fetch_add(1, Ordering::AcqRel) + 1)
    }

    /// The lock is a second note in the current recording. It must not
    /// invalidate the mic-ready cue, change system mute, or outlive release.
    pub fn locked(app: &AppHandle) {
        let cue = Self(LATEST.load(Ordering::Acquire));
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if cue.current() && app.state::<Arc<AudioRecordingManager>>().is_recording() {
                cue.play_sound(&app, SoundType::Lock);
            }
        });
    }

    fn current(self) -> bool {
        LATEST.load(Ordering::Acquire) == self.0
    }

    fn interruptible(self, source: impl Source) -> impl Source {
        source
            .stoppable()
            .periodic_access(Duration::from_millis(5), move |source| {
                if !self.current() {
                    source.stop();
                }
            })
    }

    /// Runs on the first-sample worker. Mute follows the audible cue, even
    /// when the sound itself is disabled or the device could not open.
    pub fn ready(self, app: &AppHandle, generation: u64) {
        self.play(app, Some(SoundType::Start));
        if self.current() {
            app.state::<Arc<AudioRecordingManager>>()
                .apply_mute(generation);
        }
    }

    /// Restoring system mute runs AppleScript. Keep that and opening the
    /// output device off the shortcut, capture and paste threads.
    pub fn finish(self, app: &AppHandle, sound: Option<SoundType>) {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || self.play(&app, sound));
    }

    fn play(self, app: &AppHandle, sound: Option<SoundType>) {
        // A new start can overtake a previous stop. In that case the new
        // worker restores the previous mute before sounding its own cue.
        if let Some(rm) = app.try_state::<Arc<AudioRecordingManager>>() {
            rm.remove_mute_if(|| self.current());
        }
        if let Some(sound) = sound.filter(|_| self.current()) {
            self.play_sound(app, sound);
        }
    }

    fn play_sound(self, app: &AppHandle, sound: SoundType) {
        let settings = settings::get_settings(app);
        let Some(path) = resolve_sound_path(app, &settings, sound) else {
            return;
        };
        if let Err(e) = play_audio_file(
            &path,
            settings.selected_output_device,
            settings.audio_feedback_volume,
            self,
        ) {
            error!("Failed to play sound '{}': {}", path.display(), e);
        }
    }
}

pub fn play_test_sound(app: &AppHandle, sound: SoundType) {
    Cue(LATEST.load(Ordering::Acquire)).play_sound(app, sound);
}

fn play_audio_file(
    path: &Path,
    selected_device: Option<String>,
    volume: f32,
    cue: Cue,
) -> Result<(), Box<dyn std::error::Error>> {
    let source = Decoder::new(BufReader::new(File::open(path)?))?;
    let sink_builder = if let Some(device_name) = selected_device {
        if device_name.eq_ignore_ascii_case("default") {
            debug!("Using default device");
            DeviceSinkBuilder::from_default_device()?
        } else {
            let host = crate::audio_toolkit::get_cpal_host();
            let found_device = host
                .output_devices()?
                .find(|device| output_device_name(device).as_deref() == Some(&device_name));

            match found_device {
                Some(device) => DeviceSinkBuilder::from_device(device)?,
                None => {
                    warn!("Device '{}' not found, using default device", device_name);
                    DeviceSinkBuilder::from_default_device()?
                }
            }
        }
    } else {
        debug!("Using default device");
        DeviceSinkBuilder::from_default_device()?
    };

    // rodio defaults to a fixed 2048-frame buffer, which some Bluetooth
    // outputs reject (#2524).
    let device_sink = sink_builder
        .with_buffer_size(rodio::cpal::BufferSize::Default)
        .open_stream()?;
    if !cue.current() {
        return Ok(());
    }

    // Set gain before the first sample. The audio callback only checks an
    // atomic, including for long custom files interrupted by a quick release.
    let player = Player::connect_new(device_sink.mixer());
    player.set_volume(volume);
    player.append(cue.interruptible(source));
    player.sleep_until_end();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    #[test]
    fn only_the_current_cue_may_sound() {
        let first = Cue::next();
        let tone = || rodio::source::SineWave::new(330.0);
        let mut playing = first.interruptible(tone());
        assert!(playing.next().is_some());
        let stopped = Cue::next();
        // An open stream cuts off within one check. One which was still
        // opening delivers no samples at all.
        assert!(playing.take(300).count() < 300);
        assert!(first.interruptible(tone()).next().is_none());
        let failed = Cue::next();
        let next = Cue::next();
        assert!(!first.current());
        assert!(!stopped.current());
        assert!(!failed.current());
        assert!(next.current());
    }

    #[test]
    fn silent_feedback_and_other_themes_stay_silent_on_cancel_and_error() {
        let mut settings = get_default_settings();
        for sound in [
            SoundType::Start,
            SoundType::Stop,
            SoundType::Cancel,
            SoundType::Lock,
            SoundType::Success,
            SoundType::Info,
            SoundType::Warning,
            SoundType::Error,
        ] {
            settings.audio_feedback = false;
            settings.audio_feedback_volume = 1.0;
            assert_eq!(sound_path(&settings, sound), None);
            settings.audio_feedback = true;
            settings.audio_feedback_volume = 0.0;
            assert_eq!(sound_path(&settings, sound), None);
        }
        settings.audio_feedback_volume = 0.4;
        for theme in [SoundTheme::Custom, SoundTheme::Pop, SoundTheme::Marimba] {
            settings.sound_theme = theme;
            for sound in [
                SoundType::Cancel,
                SoundType::Lock,
                SoundType::Success,
                SoundType::Info,
                SoundType::Warning,
                SoundType::Error,
            ] {
                assert_eq!(sound_path(&settings, sound), None);
            }
            assert!(sound_path(&settings, SoundType::Start).is_some());
            assert!(sound_path(&settings, SoundType::Stop).is_some());
        }
    }

    #[test]
    fn cotorra_cues_are_short_soft_and_decode_without_an_output_device() {
        let settings = get_default_settings();
        for sound in [
            SoundType::Start,
            SoundType::Stop,
            SoundType::Cancel,
            SoundType::Lock,
            SoundType::Success,
            SoundType::Info,
            SoundType::Warning,
            SoundType::Error,
        ] {
            let path = sound_path(&settings, sound).expect("bundled cue");
            let file =
                File::open(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).expect("cue file");
            let samples: Vec<_> = Decoder::new(BufReader::new(file))
                .expect("decodable cue")
                .collect();
            assert!((7_900..=13_000).contains(&samples.len()));
            assert_eq!(samples.first(), Some(&0.0));
            assert_eq!(samples.last(), Some(&0.0));
            // A knock on wood is over in a few hundredths of a second, so it
            // peaks higher than the tones it replaced (-11 dB) to be as loud
            // to the ear. Never above -6 dB.
            let peak = samples.into_iter().map(f32::abs).fold(0.0, f32::max);
            assert!((0.28..0.51).contains(&peak));
        }
    }
}
