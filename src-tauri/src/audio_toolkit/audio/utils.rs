use anyhow::Result;
use hound::{WavReader, WavSpec, WavWriter};
use std::path::Path;
use tempfile::TempPath;

/// Read a WAV file and return normalised f32 samples.
pub fn read_wav_samples<P: AsRef<Path>>(file_path: P) -> Result<Vec<f32>> {
    let reader = WavReader::open(file_path.as_ref())?;
    let samples = reader
        .into_samples::<i16>()
        .map(|s| s.map(|v| v as f32 / i16::MAX as f32))
        .collect::<Result<Vec<f32>, _>>()?;
    Ok(samples)
}

/// Verify a WAV file by reading it back and checking the sample count.
fn verify_wav_file<P: AsRef<Path>>(file_path: P, expected_samples: usize) -> Result<()> {
    let reader = WavReader::open(file_path.as_ref())?;
    let actual_samples = reader.len() as usize;
    if actual_samples != expected_samples {
        anyhow::bail!(
            "WAV sample count mismatch: expected {}, got {}",
            expected_samples,
            actual_samples
        );
    }
    Ok(())
}

/// Only a committed history entry keeps the recording. Dropping the path
/// on cancellation, a write error or a failed insert discards it.
pub fn save_wav_file(directory: &Path, samples: &[f32]) -> Result<TempPath> {
    let (file, partial) = tempfile::Builder::new()
        .prefix("cotorra-")
        .suffix(".wav.partial")
        .tempfile_in(directory)?
        .into_parts();
    let spec = WavSpec {
        channels: 1,
        sample_rate: 16000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };

    let mut writer = WavWriter::new(std::io::BufWriter::new(file), spec)?;

    // Convert f32 samples to i16 for WAV
    for sample in samples {
        let sample_i16 = (sample * i16::MAX as f32) as i16;
        writer.write_sample(sample_i16)?;
    }

    writer.finalize()?;
    verify_wav_file(&partial, samples.len())?;
    let path = partial.with_extension("");
    partial.persist_noclobber(&path)?;
    Ok(TempPath::from_path(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn concurrent_recordings_are_private_and_discarded_until_claimed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let first = save_wav_file(dir.path(), &[0.25, 0.5])?;
        let mut second = save_wav_file(dir.path(), &[0.75])?;
        assert_ne!(*first, *second);
        assert_eq!(first.metadata()?.permissions().mode() & 0o777, 0o600);
        assert_eq!(read_wav_samples(&first)?.len(), 2);
        let path = second.to_path_buf();
        second.disable_cleanup(true);
        drop(second);
        drop(first);
        assert_eq!(dir.path().read_dir()?.count(), 1);
        assert_eq!(read_wav_samples(path)?.len(), 1);
        Ok(())
    }
}
