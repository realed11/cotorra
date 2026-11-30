//! A live input level for the main window, outside a dictation.
//!
//! The first run shows it so the user sees that the microphone hears them
//! before their first dictation. It opens a recorder of its own instead of
//! borrowing the dictation's: that one hands out levels only while it records,
//! and a second user of its state and its detector is not worth a meter. The
//! two can run at once; a dictation started while the meter is up is
//! unaffected.
//!
//! Levels go out as `mic-level`, the event the indicator draws its waveform
//! from, but to the main window only.

use std::sync::Mutex;

use handy_recorder::{AudioChunk, Channels, Recorder, RecorderConfig, Sink};
use log::{debug, warn};
use tauri::{AppHandle, Emitter};

use crate::audio_toolkit::{audio::AudioVisualiser, constants};
use crate::settings::get_settings;

/// Same spectrum as a recording's (`audio_toolkit::audio::sink`), so the
/// meter and the indicator move alike.
const WINDOW: usize = 512;
const BUCKETS: usize = 16;

/// Turns audio into spectrum levels and hands them on. Keeps nothing.
struct LevelSink<F> {
    visualizer: AudioVisualiser,
    on_levels: F,
}

impl<F: FnMut(Vec<f32>) + Send + 'static> LevelSink<F> {
    fn new(on_levels: F) -> Self {
        Self {
            visualizer: AudioVisualiser::new(
                constants::WHISPER_SAMPLE_RATE,
                WINDOW,
                BUCKETS,
                400.0,
                4000.0,
            ),
            on_levels,
        }
    }
}

impl<F: FnMut(Vec<f32>) + Send + 'static> Sink for LevelSink<F> {
    fn process_chunk(&mut self, chunk: AudioChunk<'_>) {
        if let Some(levels) = self.visualizer.feed(&chunk.samples[..chunk.valid_frames]) {
            (self.on_levels)(levels);
        }
    }
}

type Monitor = Recorder<Box<dyn Sink>>;

/// The meter's microphone, open only while the window asks for it.
#[derive(Default)]
pub struct MicMonitor {
    recorder: Mutex<Option<Monitor>>,
}

impl MicMonitor {
    /// Opens the microphone a dictation would use and starts sending its
    /// levels to the main window. Returns the device's name, which the
    /// "system default" choice does not say. Restarts if already running, so
    /// a changed microphone setting takes effect.
    pub fn start(&self, app: &AppHandle) -> Result<String, String> {
        let mut slot = self.recorder.lock().unwrap();
        close(slot.take());

        let settings = get_settings(app);
        let device = settings.selected_microphone.and_then(|name| {
            // A selected microphone that is gone falls back to the default,
            // as a dictation does.
            handy_recorder::list_input_devices()
                .ok()?
                .into_iter()
                .find(|d| d.name == name)
                .map(|d| d.id)
        });
        let recorder: Monitor = Recorder::open(RecorderConfig {
            device,
            channels: Channels::MixToMono,
            take_headset: settings.airpods_mode,
            ..RecorderConfig::speech()
        })
        .map_err(|e| format!("Failed to open the microphone: {e}"))?;

        let app = app.clone();
        let sink: Box<dyn Sink> = Box::new(LevelSink::new(move |levels| {
            let _ = app.emit_to("main", "mic-level", levels);
        }));
        recorder
            .start(sink)
            .map_err(|e| format!("Failed to listen to the microphone: {}", e.error))?;

        let name = recorder.info().device.name.clone();
        debug!("Microphone meter listening to '{name}'");
        *slot = Some(recorder);
        Ok(name)
    }

    /// Closes the meter's microphone. Safe to call when it is not open.
    pub fn stop(&self) {
        close(self.recorder.lock().unwrap().take());
    }
}

fn close(recorder: Option<Monitor>) {
    if let Some(recorder) = recorder {
        if let Err(e) = recorder.close() {
            warn!("Closing the meter's microphone failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn chunk(samples: &[f32]) -> AudioChunk<'_> {
        AudioChunk {
            samples,
            sample_rate: constants::WHISPER_SAMPLE_RATE,
            channels: 1,
            valid_frames: samples.len(),
        }
    }

    #[test]
    fn a_window_of_audio_gives_one_set_of_levels() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut sink = LevelSink::new({
            let seen = Arc::clone(&seen);
            move |levels: Vec<f32>| seen.lock().unwrap().push(levels)
        });

        // Less than a window: nothing to show yet.
        sink.process_chunk(chunk(&[0.1; WINDOW / 2]));
        assert!(seen.lock().unwrap().is_empty());

        sink.process_chunk(chunk(&[0.1; WINDOW / 2]));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].len(), BUCKETS);
    }

    #[test]
    fn the_padding_of_a_last_chunk_is_not_measured() {
        let seen = Arc::new(Mutex::new(0usize));
        let mut sink = LevelSink::new({
            let seen = Arc::clone(&seen);
            move |_| *seen.lock().unwrap() += 1
        });

        // A full-size chunk whose real audio is half a window.
        let samples = [0.1; WINDOW];
        sink.process_chunk(AudioChunk {
            valid_frames: WINDOW / 2,
            ..chunk(&samples)
        });
        assert_eq!(*seen.lock().unwrap(), 0);
    }
}
