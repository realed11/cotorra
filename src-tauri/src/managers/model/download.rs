//! Shared direct-HTTP model download transport.
//!
//! Catalog files (from Hugging Face or a mirror), legacy URL models and the
//! cleanup models all use this module. A catalog file is also put in place
//! here ([`ModelManager::fetch_verified`]); for the others, finalization
//! remains with the caller.

use super::{DownloadProgress, ModelManager, ProgressTarget};
use crate::catalog::RemoteFile;
use anyhow::Result;
use futures_util::StreamExt;
use hf_hub::api::tokio::CancellationToken;
use log::{info, warn};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::Emitter;

/// Bound on connection setup for direct HTTP downloads.
const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// No headers or body bytes for this long means the transfer is wedged, not
/// slow: the download errors out, keeping the partial for resume, so the
/// retries and the next source take over instead of hanging forever.
const DOWNLOAD_STALL_TIMEOUT: Duration = if cfg!(test) {
    // Short enough for a test to wait it out, long enough for the tests
    // that cancel a silent transfer after a fraction of a second.
    Duration::from_secs(2)
} else {
    Duration::from_secs(60)
};

/// Throttle for progress events while bytes are flowing.
const PROGRESS_THROTTLE: Duration = Duration::from_millis(100);

/// Re-emit interval with no bytes arriving, so the rate decays instead of freezing.
const PROGRESS_TICK: Duration = Duration::from_secs(1);

/// Rate window: smooths bursty chunks, still shows a slowdown.
const RATE_WINDOW: Duration = Duration::from_secs(5);

/// How many times a catalog file is asked of one source before the next one
/// is tried. A single transient fault (a dropped connection, a 429, a CDN
/// blip) must not fail the whole download, and each attempt resumes the
/// partial, so a retry only fetches what the failed attempt had not.
const ATTEMPTS_PER_SOURCE: u32 = 4;

/// The wait before the second attempt; it doubles before each later one.
const RETRY_DELAY: Duration = Duration::from_secs(2);

/// How many times one source may go silent for [`DOWNLOAD_STALL_TIMEOUT`]
/// before the next one is tried: a second silence means the source is wedged,
/// not slow, and each one costs the whole timeout.
const STALLS_PER_SOURCE: u32 = 2;

/// The error of a transfer that went silent for [`DOWNLOAD_STALL_TIMEOUT`],
/// told apart from the faults worth all of [`ATTEMPTS_PER_SOURCE`].
#[derive(Debug)]
struct Stalled(String);

impl std::fmt::Display for Stalled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Stalled {}

/// No rate until bytes have flowed this long; shorter samples are burst noise.
const RATE_MIN_SPAN: Duration = Duration::from_secs(1);

/// Transfer rate over a trailing window, excluding resumed bytes and timed from
/// the first byte received (so connecting doesn't drag it down).
struct RateMeter {
    start_bytes: u64,
    /// `(when, cumulative bytes)`; the front is the window's anchor. Empty
    /// until the first sample past `start_bytes`.
    samples: VecDeque<(Instant, u64)>,
}

impl RateMeter {
    fn new(start_bytes: u64) -> Self {
        Self {
            start_bytes,
            samples: VecDeque::new(),
        }
    }

    /// Records the cumulative byte count at `now` and returns the rate in
    /// bytes/sec, or `None` until bytes have flowed for [`RATE_MIN_SPAN`].
    fn sample(&mut self, bytes: u64, now: Instant) -> Option<f64> {
        if self.samples.is_empty() && bytes <= self.start_bytes {
            return None;
        }
        self.samples.push_back((now, bytes));
        // Keep one sample at or before the window start as the anchor.
        while self.samples.len() > 2
            && now.saturating_duration_since(self.samples[1].0) >= RATE_WINDOW
        {
            self.samples.pop_front();
        }
        let (anchor_at, anchor_bytes) = self.samples[0];
        let span = now.saturating_duration_since(anchor_at);
        if span < RATE_MIN_SPAN {
            return None;
        }
        Some(bytes.saturating_sub(anchor_bytes) as f64 / span.as_secs_f64())
    }
}

/// One lock per file being fetched into place, so that two downloads of the
/// same file never write the same partial: the second waits for the first,
/// then finds the file there.
#[derive(Default)]
pub(super) struct TransferLocks(Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>);

impl TransferLocks {
    fn of(&self, path: &Path) -> Arc<tokio::sync::Mutex<()>> {
        self.0
            .lock()
            .unwrap()
            .entry(path.to_path_buf())
            .or_default()
            .clone()
    }
}

/// Start offset of a `Content-Range: bytes <start>-<end>/<total>` header.
fn content_range_start(value: &str) -> Option<u64> {
    let range = value.trim().strip_prefix("bytes")?.trim_start();
    range.split('-').next()?.trim().parse().ok()
}

/// How a [`ModelManager::download_http_resumable`] call ended, cancellation
/// being an outcome (partial kept, no error surfaced) rather than a failure.
#[derive(Debug)]
pub(super) enum HttpDownloadOutcome {
    Completed,
    Cancelled,
}

/// Side-channel notifications from the resumable HTTP downloader, decoupled
/// from Tauri (the production wrapper maps them onto app events) so the
/// transport logic is testable without an `AppHandle`.
enum HttpDownloadEvent<'a> {
    Progress(&'a DownloadProgress),
    VerificationStarted,
    VerificationCompleted,
}

/// What a caller outside the speech-model manager hears about a transfer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TransferEvent {
    Progress {
        downloaded: u64,
        total: u64,
    },
    /// The bytes are all here and their hash is being checked.
    Verifying,
}

/// The resumable downloader for files that are not speech models (the
/// cleanup models), with a pinned size and hash. The verified bytes are left
/// in `partial_path`; moving them into place is the caller's job. `Ok(false)`
/// when cancelled, with the partial kept for the next attempt.
pub(crate) async fn download_resumable(
    label: &str,
    url: &str,
    partial_path: &Path,
    expected_size: u64,
    expected_sha256: &str,
    cancel_token: &CancellationToken,
    on_event: &(dyn Fn(TransferEvent) + Send + Sync),
) -> Result<bool> {
    let outcome = ModelManager::download_http_resumable_with_events(
        label,
        url,
        partial_path,
        Some(expected_size),
        Some(expected_sha256),
        cancel_token,
        &|event| match event {
            HttpDownloadEvent::Progress(progress) => on_event(TransferEvent::Progress {
                downloaded: progress.downloaded,
                total: progress.total,
            }),
            HttpDownloadEvent::VerificationStarted => on_event(TransferEvent::Verifying),
            HttpDownloadEvent::VerificationCompleted => {}
        },
    )
    .await?;
    Ok(matches!(outcome, HttpDownloadOutcome::Completed))
}

impl ModelManager {
    /// Verifies the SHA256 of `path` against `expected_sha256` (if provided).
    /// On mismatch or read error the partial file is deleted and an error is returned,
    /// so the next download attempt always starts from a clean state.
    /// When `expected_sha256` is `None` (custom user models) verification is skipped.
    fn verify_sha256(path: &Path, expected_sha256: Option<&str>, model_id: &str) -> Result<()> {
        let Some(expected) = expected_sha256 else {
            return Ok(());
        };
        match Self::compute_sha256(path) {
            Ok(actual) if actual == expected => {
                info!("SHA256 verified for model {}", model_id);
                Ok(())
            }
            Ok(actual) => {
                warn!(
                    "SHA256 mismatch for model {}: expected {}, got {}",
                    model_id, expected, actual
                );
                let _ = fs::remove_file(path);
                Err(anyhow::anyhow!(
                    "Download verification failed for model {}: file is corrupt. Please retry.",
                    model_id
                ))
            }
            Err(e) => {
                let _ = fs::remove_file(path);
                Err(anyhow::anyhow!(
                    "Failed to verify download for model {}: {}. Please retry.",
                    model_id,
                    e
                ))
            }
        }
    }

    /// Computes the SHA256 hex digest of a file, reading in 64KB chunks to handle large models.
    fn compute_sha256(path: &Path) -> Result<String> {
        let mut file = File::open(path)?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 65536];
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }
        Ok(format!("{:x}", hasher.finalize()))
    }

    /// Emit verification events around a blocking sha256 check of `path`:
    /// the second one whenever the check ends, pass or fail, so that whoever
    /// shows "checking" stops showing it.
    /// On mismatch `verify_sha256` deletes the file, so the next attempt (or
    /// next source) starts clean. A `None` hash skips checking (custom models).
    async fn verify_file_with_events(
        model_id: &str,
        path: &Path,
        expected_sha256: Option<&str>,
        emit: &(dyn Fn(HttpDownloadEvent<'_>) + Send + Sync),
    ) -> Result<()> {
        emit(HttpDownloadEvent::VerificationStarted);
        let path = path.to_path_buf();
        let expected = expected_sha256.map(str::to_string);
        let id = model_id.to_string();
        let checked = tokio::task::spawn_blocking(move || {
            Self::verify_sha256(&path, expected.as_deref(), &id)
        })
        .await;
        emit(HttpDownloadEvent::VerificationCompleted);
        checked.map_err(|e| anyhow::anyhow!("SHA256 task panicked: {}", e))?
    }

    /// The downloader's notifications as the app's events, reported under
    /// `target`.
    fn app_events<'a>(
        &self,
        target: &'a ProgressTarget,
    ) -> impl Fn(HttpDownloadEvent<'_>) + Send + Sync + 'a {
        let app_handle = self.app_handle.clone();
        move |event| {
            let _ = match event {
                HttpDownloadEvent::Progress(progress) => app_handle.emit(
                    "model-download-progress",
                    target.progress(progress.downloaded, progress.total, progress.bytes_per_sec),
                ),
                HttpDownloadEvent::VerificationStarted => {
                    app_handle.emit("model-verification-started", &target.model_id)
                }
                HttpDownloadEvent::VerificationCompleted => {
                    app_handle.emit("model-verification-completed", &target.model_id)
                }
            };
        }
    }

    /// [`Self::download_http_resumable_with_events`] wired to the Tauri event
    /// bus — the production entry point for a URL model.
    pub(super) async fn download_http_resumable(
        &self,
        target: &ProgressTarget,
        url: &str,
        partial_path: &Path,
        expected_size: Option<u64>,
        expected_sha256: Option<&str>,
        cancel_token: &CancellationToken,
    ) -> Result<HttpDownloadOutcome> {
        Self::download_http_resumable_with_events(
            &target.model_id,
            url,
            partial_path,
            expected_size,
            expected_sha256,
            cancel_token,
            &self.app_events(target),
        )
        .await
    }

    /// [`Self::fetch_verified_with_events`] into the models dir, wired to the
    /// Tauri event bus — the production entry point for a catalog file.
    pub(super) async fn fetch_verified(
        &self,
        target: &ProgressTarget,
        label: &str,
        sources: &[RemoteFile],
        filename: &str,
        cancel_token: &CancellationToken,
    ) -> Result<bool> {
        Self::fetch_verified_with_events(
            label,
            sources,
            &self.models_dir,
            filename,
            &self.transfers,
            cancel_token,
            RETRY_DELAY,
            &self.app_events(target),
        )
        .await
    }

    /// Download a catalog file into `dir` as `filename`, from the first of
    /// `sources` that delivers it. The bytes gather in `<filename>.partial`
    /// and take the file's name only once their size and sha256 match the
    /// catalog's: a file under that name is always a checked one, whichever
    /// server sent it and whenever the download is interrupted.
    ///
    /// Each source gets [`ATTEMPTS_PER_SOURCE`] attempts, `retry_delay` apart
    /// and doubling, or fewer if it goes silent [`STALLS_PER_SOURCE`] times.
    /// A failed attempt keeps the partial for the next one to
    /// resume, except where the downloader found it wrong (bad hash, bad
    /// size, a misbehaving server) and deleted it, so that the next attempt
    /// starts from nothing. `label` is what the logs call the file.
    ///
    /// One transfer of a file at a time, by `locks`: a second caller waits,
    /// then finds the file there.
    ///
    /// `Ok(true)` once the file is in place, `Ok(false)` if cancelled (partial
    /// kept).
    #[allow(clippy::too_many_arguments)]
    async fn fetch_verified_with_events(
        label: &str,
        sources: &[RemoteFile],
        dir: &Path,
        filename: &str,
        locks: &TransferLocks,
        cancel_token: &CancellationToken,
        retry_delay: Duration,
        emit: &(dyn Fn(HttpDownloadEvent<'_>) + Send + Sync),
    ) -> Result<bool> {
        fs::create_dir_all(dir)?;
        let path = dir.join(filename);
        let partial_path = dir.join(format!("{}.partial", filename));
        let lock = locks.of(&path);
        let _single = tokio::select! {
            guard = lock.lock() => guard,
            _ = cancel_token.cancelled() => return Ok(false),
        };
        if path.exists() {
            return Ok(true);
        }

        let mut last_error = None;
        for source in sources {
            let mut stalls = 0;
            for attempt in 1..=ATTEMPTS_PER_SOURCE {
                let outcome = Self::download_http_resumable_with_events(
                    label,
                    &source.url,
                    &partial_path,
                    Some(source.size_bytes),
                    Some(&source.sha256),
                    cancel_token,
                    emit,
                )
                .await;
                match outcome {
                    Ok(HttpDownloadOutcome::Completed) => {
                        // A cancel that came while the bytes were being
                        // hashed wins: the checked partial stays, for the
                        // next download to check again and put in place.
                        if cancel_token.is_cancelled() {
                            info!("Download cancelled for: {}", label);
                            return Ok(false);
                        }
                        fs::rename(&partial_path, &path)?;
                        info!("Download of {} completed and verified ({:?})", label, path);
                        return Ok(true);
                    }
                    Ok(HttpDownloadOutcome::Cancelled) => {
                        info!("Download cancelled for: {}", label);
                        return Ok(false);
                    }
                    Err(e) => {
                        // {:?} keeps the error source chain (reset vs TLS vs
                        // timeout); Display cuts it to "error sending request".
                        warn!(
                            "Download attempt {}/{} failed for {} from {}: {:?}",
                            attempt, ATTEMPTS_PER_SOURCE, label, source.url, e
                        );
                        if e.is::<Stalled>() {
                            stalls += 1;
                        }
                        last_error = Some(e);
                    }
                }
                if stalls >= STALLS_PER_SOURCE {
                    // A cancel that came with the last silence is a cancel,
                    // not a failed download.
                    if cancel_token.is_cancelled() {
                        info!("Download cancelled for: {}", label);
                        return Ok(false);
                    }
                    break;
                }
                if attempt < ATTEMPTS_PER_SOURCE {
                    tokio::select! {
                        _ = tokio::time::sleep(retry_delay * 2u32.pow(attempt - 1)) => {}
                        _ = cancel_token.cancelled() => {
                            info!("Download cancelled for: {}", label);
                            return Ok(false);
                        }
                    }
                }
            }
        }

        Err(match last_error {
            Some(e) => anyhow::anyhow!(
                "Download of {} failed from {} source(s); the last error: {:?}",
                label,
                sources.len(),
                e
            ),
            None => anyhow::anyhow!(
                "{} is not in the catalog, so there is nothing to check its download against",
                label
            ),
        })
    }

    /// The one resumable HTTP downloader, shared by catalog files, URL-sourced
    /// models and the cleanup models: fetch `url` into `partial_path`, resuming what's
    /// already there, and leave verified bytes in `partial_path` on success —
    /// finalizing (rename / extract) is the caller's job. Takes progress and
    /// verification notifications as a callback instead of touching Tauri, so
    /// the failure-mode behavior below is exercised by tests against a local
    /// socket server.
    ///
    /// Robustness properties, in the order the failure modes appear:
    /// - a partial already at the expected size (crash between completion and
    ///   finalize) is verified and accepted instead of asking the server for
    ///   `Range: bytes=<EOF>-` and looping on 416 forever; an oversized one is
    ///   deleted; a live 416 finishes the partial only when a hash can prove
    ///   it, and otherwise clears it
    /// - connection setup and every body chunk are bounded by
    ///   [`HTTP_CONNECT_TIMEOUT`] / [`DOWNLOAD_STALL_TIMEOUT`] and race the
    ///   cancel token, so a wedged transfer can neither hang the download
    ///   forever nor ignore a cancel
    /// - a 200 to a Range request (server ignored it) restarts from zero
    ///   rather than appending the whole file to the partial; a 206 must start
    ///   exactly at our offset or the partial is discarded
    /// - a server claiming or sending more than the expected size is cut off
    ///   at the first excess byte, not trusted until it closes the stream
    /// - the final bytes are checked against `expected_size` (catalog, or
    ///   content-length when unknown) and `expected_sha256` before returning
    async fn download_http_resumable_with_events(
        model_id: &str,
        url: &str,
        partial_path: &Path,
        expected_size: Option<u64>,
        expected_sha256: Option<&str>,
        cancel_token: &CancellationToken,
        emit: &(dyn Fn(HttpDownloadEvent<'_>) + Send + Sync),
    ) -> Result<HttpDownloadOutcome> {
        // Bytes are only ever gathered in a plain file of this name: anything
        // else found there (a link to another path, above all) is not a
        // download to resume, and writing through it would put unchecked
        // bytes somewhere else.
        if fs::symlink_metadata(partial_path).is_ok_and(|m| !m.is_file()) {
            warn!("{:?} is not a regular file; removing it", partial_path);
            fs::remove_file(partial_path)?;
        }
        let mut resume_from = partial_path.metadata().map(|m| m.len()).unwrap_or(0);

        if let Some(expected) = expected_size {
            if resume_from > expected {
                let _ = fs::remove_file(partial_path);
                resume_from = 0;
            } else if resume_from == expected && expected > 0 {
                info!(
                    "Partial download of {} is already full-size; verifying",
                    model_id
                );
                Self::verify_file_with_events(model_id, partial_path, expected_sha256, emit)
                    .await?;
                return Ok(HttpDownloadOutcome::Completed);
            }
        }

        if resume_from > 0 {
            info!(
                "Resuming download of {} from byte {}",
                model_id, resume_from
            );
        } else {
            info!("Starting fresh download of {} from {}", model_id, url);
        }

        let client = reqwest::Client::builder()
            .connect_timeout(HTTP_CONNECT_TIMEOUT)
            .build()?;
        let mut request = client.get(url);
        if resume_from > 0 {
            request = request.header("Range", format!("bytes={}-", resume_from));
        }
        let response = tokio::select! {
            r = tokio::time::timeout(DOWNLOAD_STALL_TIMEOUT, request.send()) => r
                .map_err(|_| Stalled(format!(
                    "no response within {}s from {}",
                    DOWNLOAD_STALL_TIMEOUT.as_secs(), url
                )))??,
            _ = cancel_token.cancelled() => return Ok(HttpDownloadOutcome::Cancelled),
        };

        // 416 to our Range request means its start is at or past the object's
        // end. With a catalog size in hand that can only mean the server's
        // object is *smaller* than expected (a full-size partial never issues
        // a request — handled above), and with no hash there is no trusted
        // signal to bless the partial: both restart clean. Only a hash can
        // genuinely finish a partial here. Without a Range in flight a 416 is
        // just a broken server, which the generic status check below rejects.
        if resume_from > 0 && response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            if expected_size.is_some() || expected_sha256.is_none() {
                let _ = fs::remove_file(partial_path);
                return Err(anyhow::anyhow!(
                    "server object ends before the expected size (HTTP 416)"
                ));
            }
            Self::verify_file_with_events(model_id, partial_path, expected_sha256, emit).await?;
            return Ok(HttpDownloadOutcome::Completed);
        }
        // A 200 to a Range request means the server ignored it and is sending
        // the whole file; appending it to the partial would corrupt the model.
        if resume_from > 0 && response.status() == reqwest::StatusCode::OK {
            let _ = fs::remove_file(partial_path);
            resume_from = 0;
        }
        if !response.status().is_success() {
            return Err(anyhow::anyhow!(
                "server returned HTTP {}",
                response.status()
            ));
        }
        // On a 206, trust but verify the offset: a reply starting anywhere but
        // exactly our partial's end would silently corrupt the file on append.
        if resume_from > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            let starts_at = response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(content_range_start);
            if starts_at != Some(resume_from) {
                let _ = fs::remove_file(partial_path);
                return Err(anyhow::anyhow!(
                    "server returned Content-Range starting at {:?}, expected {}",
                    starts_at,
                    resume_from
                ));
            }
        }
        // When the catalog pins the size, a server advertising a different
        // total is already misbehaving — reject before writing anything.
        if let (Some(expected), Some(len)) = (expected_size, response.content_length()) {
            if resume_from + len != expected {
                return Err(anyhow::anyhow!(
                    "server advertises {} bytes, expected {}",
                    resume_from + len,
                    expected
                ));
            }
        }

        let known_total =
            expected_size.or_else(|| response.content_length().map(|l| resume_from + l));
        let total_size = known_total.unwrap_or(0);
        let mut downloaded = resume_from;
        let mut file = if resume_from > 0 {
            std::fs::OpenOptions::new()
                .append(true)
                .open(partial_path)?
        } else {
            std::fs::File::create(partial_path)?
        };

        let emit_progress = |downloaded: u64, bytes_per_sec: Option<f64>| {
            emit(HttpDownloadEvent::Progress(&DownloadProgress {
                model_id: model_id.to_string(),
                downloaded,
                total: total_size,
                percentage: if total_size > 0 {
                    (downloaded as f64 / total_size as f64) * 100.0
                } else {
                    0.0
                },
                bytes_per_sec,
            }));
        };
        // Seeded at the resume offset (after any 200-restart reset above), so
        // only bytes from this response count toward the rate.
        let mut rate = RateMeter::new(downloaded);
        emit_progress(downloaded, None);

        let mut last_emit = Instant::now();
        // A deadline rather than a per-poll timeout: the tick arm below
        // restarts the select every second, which must not reset the clock.
        let mut stall_deadline = tokio::time::Instant::now() + DOWNLOAD_STALL_TIMEOUT;
        let mut tick =
            tokio::time::interval_at(tokio::time::Instant::now() + PROGRESS_TICK, PROGRESS_TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut stream = response.bytes_stream();
        loop {
            let chunk = tokio::select! {
                c = tokio::time::timeout_at(stall_deadline, stream.next()) => match c {
                    // Stalled mid-body: keep the partial for resume.
                    Err(_) => return Err(Stalled(format!(
                        "transfer stalled: no data for {}s",
                        DOWNLOAD_STALL_TIMEOUT.as_secs()
                    )).into()),
                    Ok(None) => break,
                    Ok(Some(chunk)) => chunk?,
                },
                _ = cancel_token.cancelled() => {
                    // Keep the partial for resume; caller handles state cleanup.
                    return Ok(HttpDownloadOutcome::Cancelled);
                }
                _ = tick.tick() => {
                    if last_emit.elapsed() >= PROGRESS_TICK {
                        let now = Instant::now();
                        emit_progress(downloaded, rate.sample(downloaded, now));
                        last_emit = now;
                    }
                    continue;
                }
            };
            stall_deadline = tokio::time::Instant::now() + DOWNLOAD_STALL_TIMEOUT;
            // An untrusted server must not be able to fill the disk: cut the
            // transfer at the first byte past the known total instead of
            // trusting it to eventually close the stream. Everything written
            // so far is tainted by a provably-misbehaving server — clear it.
            if let Some(cap) = known_total {
                if downloaded + chunk.len() as u64 > cap {
                    drop(file);
                    let _ = fs::remove_file(partial_path);
                    return Err(anyhow::anyhow!(
                        "server sent more than the expected {} bytes",
                        cap
                    ));
                }
            }
            file.write_all(&chunk)?;
            downloaded += chunk.len() as u64;
            if last_emit.elapsed() >= PROGRESS_THROTTLE {
                let now = Instant::now();
                emit_progress(downloaded, rate.sample(downloaded, now));
                last_emit = now;
            }
        }
        file.flush()?;
        drop(file);
        emit_progress(downloaded, rate.sample(downloaded, Instant::now()));

        if let Some(expected) = known_total {
            let actual = partial_path.metadata()?.len();
            if actual != expected {
                let _ = fs::remove_file(partial_path);
                return Err(anyhow::anyhow!(
                    "download incomplete: expected {} bytes, got {}",
                    expected,
                    actual
                ));
            }
        }

        // The catalog hash is the trust anchor: this verification is what
        // makes any host, Hugging Face or a mirror, safe to download from.
        Self::verify_file_with_events(model_id, partial_path, expected_sha256, emit).await?;
        Ok(HttpDownloadOutcome::Completed)
    }
}

#[cfg(test)]
mod tests;
