use super::*;
use sha2::{Digest, Sha256};
use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

// ── SHA256 verification tests ─────────────────────────────────────────────

/// Helper: write `data` to a temp file and return (TempDir, path).
/// TempDir must be kept alive for the duration of the test.
fn write_temp_file(data: &[u8]) -> (TempDir, std::path::PathBuf) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("model.partial");
    let mut f = File::create(&path).unwrap();
    f.write_all(data).unwrap();
    (dir, path)
}

#[test]
fn test_verify_sha256_skipped_when_none() {
    // Custom models have no expected hash — verification must be a no-op.
    let (_dir, path) = write_temp_file(b"anything");
    assert!(ModelManager::verify_sha256(&path, None, "custom").is_ok());
    assert!(
        path.exists(),
        "file must be untouched when verification is skipped"
    );
}

#[test]
fn test_verify_sha256_passes_on_correct_hash() {
    // Compute the real hash so the test is self-consistent.
    let (_dir, path) = write_temp_file(b"hello world");
    let actual = ModelManager::compute_sha256(&path).unwrap();
    assert!(
        ModelManager::verify_sha256(&path, Some(&actual), "test_model").is_ok(),
        "should pass when hash matches"
    );
    assert!(
        path.exists(),
        "file must be kept on successful verification"
    );
}

#[test]
fn test_verify_sha256_fails_and_deletes_partial_on_mismatch() {
    let (_dir, path) = write_temp_file(b"this is not the real model");
    let wrong_hash = "0000000000000000000000000000000000000000000000000000000000000000";

    let result = ModelManager::verify_sha256(&path, Some(wrong_hash), "bad_model");

    assert!(result.is_err(), "mismatch must return an error");
    assert!(
        result.unwrap_err().to_string().contains("corrupt"),
        "error message should mention corruption"
    );
    assert!(
        !path.exists(),
        "partial file must be deleted after hash mismatch"
    );
}

#[test]
fn test_verify_sha256_fails_and_deletes_partial_when_file_missing() {
    // Simulate a partial file that was already removed (e.g. disk full mid-download).
    let dir = TempDir::new().unwrap();
    let missing_path = dir.path().join("gone.partial");
    // Don't create the file — it should not exist.

    let result =
        ModelManager::verify_sha256(&missing_path, Some("anyexpectedhash"), "missing_model");

    assert!(result.is_err(), "missing file must return an error");
}

// ── Resumable HTTP downloader tests ───────────────────────────────────────
//
// Each test drives `download_http_resumable_with_events` against a scripted
// single-connection server on a local socket — no Tauri, no real network.
// Success means verified bytes are left in the partial (finalizing is the
// caller's job), so "no Completed on a bad hash" is the rename gate too.

fn sha_hex(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn http_response(status_line: &str, headers: &[String], body: &[u8]) -> Vec<u8> {
    let mut head = format!("HTTP/1.1 {}\r\nConnection: close\r\n", status_line);
    for h in headers {
        head.push_str(h);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    let mut bytes = head.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

async fn read_request_head(sock: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        if sock.read_exact(&mut byte).await.is_err() {
            break;
        }
        buf.push(byte[0]);
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// Serve exactly one connection: capture the request head, write
/// `response` verbatim, close. Returns the URL to fetch and a handle
/// yielding the captured request head (lowercased for header asserts).
async fn serve_once(response: Vec<u8>) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let head = read_request_head(&mut sock).await;
        // The client may hang up early (error tests); that's not a
        // server-side failure.
        let _ = sock.write_all(&response).await;
        let _ = sock.shutdown().await;
        head.to_lowercase()
    });
    (format!("http://{}/file", addr), handle)
}

async fn run_download(
    url: &str,
    partial: &Path,
    expected_size: Option<u64>,
    expected_sha256: Option<&str>,
    cancel: &CancellationToken,
) -> Result<HttpDownloadOutcome> {
    ModelManager::download_http_resumable_with_events(
        "test/model",
        url,
        partial,
        expected_size,
        expected_sha256,
        cancel,
        &|_| {},
    )
    .await
}

#[tokio::test]
async fn http_fresh_download_completes_and_verifies() {
    let body = b"hello world";
    let (url, server) = serve_once(http_response(
        "200 OK",
        &[format!("Content-Length: {}", body.len())],
        body,
    ))
    .await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");

    let out = run_download(
        &url,
        &partial,
        Some(body.len() as u64),
        Some(&sha_hex(body)),
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    assert!(matches!(out, HttpDownloadOutcome::Completed));
    assert_eq!(fs::read(&partial).unwrap(), body);
    let head = server.await.unwrap();
    assert!(
        !head.contains("range:"),
        "fresh download must not send a Range header"
    );
}

#[tokio::test]
async fn http_resume_appends_with_valid_content_range() {
    let full = b"helloworld";
    let (url, server) = serve_once(http_response(
        "206 Partial Content",
        &[
            "Content-Range: bytes 5-9/10".to_string(),
            "Content-Length: 5".to_string(),
        ],
        &full[5..],
    ))
    .await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");
    fs::write(&partial, &full[..5]).unwrap();

    let out = run_download(
        &url,
        &partial,
        Some(10),
        Some(&sha_hex(full)),
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    assert!(matches!(out, HttpDownloadOutcome::Completed));
    assert_eq!(fs::read(&partial).unwrap(), full);
    let head = server.await.unwrap();
    assert!(head.contains("range: bytes=5-"), "got request: {head}");
}

#[tokio::test]
async fn http_wrong_content_range_discards_partial() {
    // Server answers 206 but restarts the range at 0: appending would
    // corrupt, so the partial must be dropped and the call must fail.
    let full = b"helloworld";
    let (url, _server) = serve_once(http_response(
        "206 Partial Content",
        &[
            "Content-Range: bytes 0-9/10".to_string(),
            "Content-Length: 10".to_string(),
        ],
        full,
    ))
    .await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");
    fs::write(&partial, &full[..5]).unwrap();

    let err = run_download(
        &url,
        &partial,
        Some(10),
        Some(&sha_hex(full)),
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("Content-Range"), "{err}");
    assert!(!partial.exists(), "corrupt-prone partial must be deleted");
}

#[tokio::test]
async fn http_range_ignored_200_restarts_from_zero() {
    let body = b"helloworld!";
    let (url, _server) = serve_once(http_response(
        "200 OK",
        &[format!("Content-Length: {}", body.len())],
        body,
    ))
    .await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");
    fs::write(&partial, b"XXXXX").unwrap(); // stale bytes that must not survive

    let out = run_download(
        &url,
        &partial,
        Some(body.len() as u64),
        Some(&sha_hex(body)),
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    assert!(matches!(out, HttpDownloadOutcome::Completed));
    assert_eq!(fs::read(&partial).unwrap(), body);
}

#[tokio::test]
async fn http_416_with_hash_finalizes_complete_partial() {
    // URL-model shape: no catalog size, but a hash — the one case where a
    // 416 may bless the partial, because verification proves it.
    let body = b"the whole file";
    let (url, _server) = serve_once(http_response("416 Range Not Satisfiable", &[], b"")).await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");
    fs::write(&partial, body).unwrap();

    let out = run_download(
        &url,
        &partial,
        None,
        Some(&sha_hex(body)),
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    assert!(matches!(out, HttpDownloadOutcome::Completed));
    assert_eq!(fs::read(&partial).unwrap(), body);
}

#[tokio::test]
async fn http_416_with_wrong_hash_clears_partial() {
    let (url, _server) = serve_once(http_response("416 Range Not Satisfiable", &[], b"")).await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");
    fs::write(&partial, b"corrupted bytes").unwrap();

    let err = run_download(
        &url,
        &partial,
        None,
        Some(&sha_hex(b"the real file")),
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("corrupt"), "{err}");
    assert!(
        !partial.exists(),
        "failed verification must delete the partial"
    );
}

#[tokio::test]
async fn http_416_short_of_expected_size_clears_partial() {
    // Mirror shape: catalog size known, partial shorter, yet the server
    // says our offset is past EOF — its object is smaller than the catalog
    // expects. Never blessed, even with a hash on hand.
    let (url, _server) = serve_once(http_response("416 Range Not Satisfiable", &[], b"")).await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");
    fs::write(&partial, b"12345").unwrap();

    let err = run_download(
        &url,
        &partial,
        Some(10),
        Some(&sha_hex(b"1234567890")),
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("416"), "{err}");
    assert!(!partial.exists());
}

#[tokio::test]
async fn http_416_without_trust_signals_clears_partial() {
    // No size, no hash: nothing can prove the partial complete, so a 416
    // must restart clean instead of accepting unverified bytes.
    let (url, _server) = serve_once(http_response("416 Range Not Satisfiable", &[], b"")).await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");
    fs::write(&partial, b"whatever").unwrap();

    let err = run_download(&url, &partial, None, None, &CancellationToken::new())
        .await
        .unwrap_err();

    assert!(err.to_string().contains("416"), "{err}");
    assert!(!partial.exists());
}

#[tokio::test]
async fn http_full_size_partial_verified_without_network() {
    // Crash-between-completion-and-finalize recovery: the partial already
    // has every byte, so no request is issued at all (the URL points at a
    // dead port to prove it).
    let body = b"complete content";
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");
    fs::write(&partial, body).unwrap();

    let out = run_download(
        "http://127.0.0.1:9/unreachable",
        &partial,
        Some(body.len() as u64),
        Some(&sha_hex(body)),
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    assert!(matches!(out, HttpDownloadOutcome::Completed));
    assert_eq!(fs::read(&partial).unwrap(), body);
}

#[tokio::test]
async fn http_oversized_partial_restarts_clean() {
    let body = b"12345";
    let (url, server) = serve_once(http_response(
        "200 OK",
        &[format!("Content-Length: {}", body.len())],
        body,
    ))
    .await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");
    fs::write(&partial, b"garbage-beyond-expected").unwrap();

    let out = run_download(
        &url,
        &partial,
        Some(body.len() as u64),
        Some(&sha_hex(body)),
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    assert!(matches!(out, HttpDownloadOutcome::Completed));
    assert_eq!(fs::read(&partial).unwrap(), body);
    let head = server.await.unwrap();
    assert!(
        !head.contains("range:"),
        "oversized partial must restart, not resume: {head}"
    );
}

#[tokio::test]
async fn http_conflicting_content_length_rejected_before_writing() {
    let (url, _server) = serve_once(http_response(
        "200 OK",
        &["Content-Length: 10".to_string()],
        b"0123456789",
    ))
    .await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");

    let err = run_download(
        &url,
        &partial,
        Some(5),
        Some(&sha_hex(b"01234")),
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("advertises"), "{err}");
    assert!(
        !partial.exists(),
        "nothing may be written on an up-front size conflict"
    );
}

#[tokio::test]
async fn http_body_exceeding_expected_size_aborts_and_clears() {
    // Chunked response (no Content-Length to reject up-front) that keeps
    // sending past the expected size: the disk-fill guard must cut the
    // transfer at the first excess byte and clear the tainted partial.
    let (url, _server) = serve_once(http_response(
        "200 OK",
        &["Transfer-Encoding: chunked".to_string()],
        b"3\r\nabc\r\n5\r\ndefgh\r\n0\r\n\r\n",
    ))
    .await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");

    let err = run_download(
        &url,
        &partial,
        Some(5),
        Some(&sha_hex(b"abcde")),
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("more than"), "{err}");
    assert!(!partial.exists(), "tainted partial must be deleted");
}

#[tokio::test]
async fn http_wrong_hash_after_download_clears_partial() {
    let body = b"tampered bytes";
    let (url, _server) = serve_once(http_response(
        "200 OK",
        &[format!("Content-Length: {}", body.len())],
        body,
    ))
    .await;
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");

    let err = run_download(
        &url,
        &partial,
        Some(body.len() as u64),
        Some(&sha_hex(b"the expected bytes")),
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("corrupt"), "{err}");
    assert!(!partial.exists());
}

#[tokio::test]
async fn http_cancel_while_awaiting_headers() {
    // Server accepts and goes silent. Cancellation must win immediately —
    // not after the stall timeout, and certainly not never.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let _ = read_request_head(&mut sock).await;
        tokio::time::sleep(Duration::from_secs(600)).await;
    });
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");

    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        trigger.cancel();
    });

    let started = Instant::now();
    let out = run_download(
        &format!("http://{}/file", addr),
        &partial,
        Some(10),
        Some("00"),
        &cancel,
    )
    .await
    .unwrap();

    assert!(matches!(out, HttpDownloadOutcome::Cancelled));
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "cancel must not wait out the stall timeout"
    );
}

#[tokio::test]
async fn http_cancel_during_stalled_body_keeps_partial() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let _ = read_request_head(&mut sock).await;
        let _ = sock
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc")
            .await;
        tokio::time::sleep(Duration::from_secs(600)).await;
    });
    let dir = TempDir::new().unwrap();
    let partial = dir.path().join("m.partial");

    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        trigger.cancel();
    });

    let out = run_download(
        &format!("http://{}/file", addr),
        &partial,
        Some(100),
        Some("00"),
        &cancel,
    )
    .await
    .unwrap();

    assert!(matches!(out, HttpDownloadOutcome::Cancelled));
    assert_eq!(
        fs::read(&partial).unwrap(),
        b"abc",
        "bytes received before the cancel must be kept for resume"
    );
}

// --- A catalog file, from its sources into place --------------------------

/// Serve one scripted response per connection, in order, then stop
/// listening. Returns the URL and a handle yielding the request heads
/// (lowercased), one per connection served.
async fn serve_each(responses: Vec<Vec<u8>>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let mut heads = Vec::new();
        for response in responses {
            let (mut sock, _) = listener.accept().await.unwrap();
            heads.push(read_request_head(&mut sock).await.to_lowercase());
            let _ = sock.write_all(&response).await;
            let _ = sock.shutdown().await;
        }
        heads
    });
    (format!("http://{}/file", addr), handle)
}

fn source(url: &str, body: &[u8]) -> RemoteFile {
    RemoteFile {
        url: url.to_string(),
        sha256: sha_hex(body),
        size_bytes: body.len() as u64,
    }
}

async fn run_fetch(sources: &[RemoteFile], dir: &Path, cancel: &CancellationToken) -> Result<bool> {
    run_fetch_watched(sources, dir, cancel, &|_| {}).await
}

/// [`run_fetch`], with `on_event` told what the downloader reports.
async fn run_fetch_watched(
    sources: &[RemoteFile],
    dir: &Path,
    cancel: &CancellationToken,
    on_event: &(dyn Fn(HttpDownloadEvent<'_>) + Send + Sync),
) -> Result<bool> {
    ModelManager::fetch_verified_with_events(
        "test/model",
        sources,
        dir,
        "m.gguf",
        &TransferLocks::default(),
        cancel,
        Duration::from_millis(1),
        on_event,
    )
    .await
}

fn ok_response(body: &[u8]) -> Vec<u8> {
    http_response("200 OK", &[format!("Content-Length: {}", body.len())], body)
}

#[tokio::test]
async fn fetch_puts_a_verified_file_in_place() {
    let body = b"the model's bytes";
    let (url, server) = serve_each(vec![ok_response(body)]).await;
    let dir = TempDir::new().unwrap();

    let fetched = run_fetch(&[source(&url, body)], dir.path(), &CancellationToken::new())
        .await
        .unwrap();

    assert!(fetched);
    assert_eq!(fs::read(dir.path().join("m.gguf")).unwrap(), body);
    assert!(!dir.path().join("m.gguf.partial").exists());
    assert_eq!(server.await.unwrap().len(), 1);
}

#[tokio::test]
async fn fetch_never_puts_other_bytes_in_place() {
    // A server that sends bytes of the right size and the wrong content,
    // every time it is asked: each attempt starts again from nothing, and
    // the file is never under the name the app loads, not even while its
    // bytes are being checked.
    let expected = b"the bytes of the catalog";
    let tampered = b"bytes someone else wrote";
    assert_eq!(expected.len(), tampered.len());
    let (url, server) = serve_each(vec![ok_response(tampered); ATTEMPTS_PER_SOURCE as usize]).await;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("m.gguf");
    let started = AtomicUsize::new(0);
    let ended = AtomicUsize::new(0);
    let in_place = AtomicBool::new(false);

    let err = run_fetch_watched(
        &[source(&url, expected)],
        dir.path(),
        &CancellationToken::new(),
        &|event| match event {
            HttpDownloadEvent::VerificationStarted => {
                started.fetch_add(1, Ordering::SeqCst);
                in_place.fetch_or(path.exists(), Ordering::SeqCst);
            }
            HttpDownloadEvent::VerificationCompleted => {
                ended.fetch_add(1, Ordering::SeqCst);
            }
            HttpDownloadEvent::Progress(_) => {}
        },
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("corrupt"), "{err}");
    assert!(!in_place.load(Ordering::SeqCst));
    assert!(!path.exists());
    assert!(!dir.path().join("m.gguf.partial").exists());
    // Every check that starts is reported as ended, though it failed: the
    // window stops saying "checking" while the next attempt downloads.
    assert_eq!(started.load(Ordering::SeqCst), ATTEMPTS_PER_SOURCE as usize);
    assert_eq!(ended.load(Ordering::SeqCst), ATTEMPTS_PER_SOURCE as usize);
    let heads = server.await.unwrap();
    assert_eq!(heads.len(), ATTEMPTS_PER_SOURCE as usize);
    assert!(
        heads.iter().all(|head| !head.contains("range:")),
        "an attempt after a bad hash must not resume the bad bytes"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn fetch_does_not_write_through_a_link_left_as_the_partial() {
    // A link under the partial's name, pointing at the file's own name:
    // writing through it would put the bytes in place before any check.
    let expected = b"the bytes of the catalog";
    let tampered = b"bytes someone else wrote";
    let (url, _server) =
        serve_each(vec![ok_response(tampered); ATTEMPTS_PER_SOURCE as usize]).await;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("m.gguf");
    std::os::unix::fs::symlink(&path, dir.path().join("m.gguf.partial")).unwrap();
    let in_place = AtomicBool::new(false);

    let fetched = run_fetch_watched(
        &[source(&url, expected)],
        dir.path(),
        &CancellationToken::new(),
        &|event| {
            if matches!(event, HttpDownloadEvent::VerificationStarted) {
                in_place.fetch_or(path.exists(), Ordering::SeqCst);
            }
        },
    )
    .await;

    assert!(fetched.is_err());
    assert!(!in_place.load(Ordering::SeqCst));
    assert!(!path.exists());
}

#[tokio::test]
async fn fetch_cancelled_while_checking_leaves_the_checked_partial() {
    // The cancel arrives when the bytes are all here and being hashed: the
    // file does not appear, and the next download finds the partial
    // complete, checks it and puts it in place without asking the server.
    let body = b"the model's bytes";
    let (url, server) = serve_each(vec![ok_response(body)]).await;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("m.gguf");
    let cancel = CancellationToken::new();

    let fetched = run_fetch_watched(&[source(&url, body)], dir.path(), &cancel, &|event| {
        if matches!(event, HttpDownloadEvent::VerificationStarted) {
            cancel.cancel();
        }
    })
    .await
    .unwrap();

    assert!(!fetched);
    assert!(!path.exists());
    assert_eq!(fs::read(dir.path().join("m.gguf.partial")).unwrap(), body);

    let again = run_fetch(&[source(&url, body)], dir.path(), &CancellationToken::new())
        .await
        .unwrap();
    assert!(again);
    assert_eq!(fs::read(&path).unwrap(), body);
    assert_eq!(server.await.unwrap().len(), 1);
}

#[tokio::test]
async fn fetch_gives_up_on_a_source_that_goes_silent_twice() {
    // A server that takes every connection and never answers: each attempt
    // costs the whole stall timeout, so the source gets two, not four.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let asked = Arc::new(AtomicUsize::new(0));
    tokio::spawn({
        let asked = asked.clone();
        async move {
            let mut held = Vec::new();
            loop {
                let (sock, _) = listener.accept().await.unwrap();
                asked.fetch_add(1, Ordering::SeqCst);
                held.push(sock);
            }
        }
    });
    let dir = TempDir::new().unwrap();

    let started = Instant::now();
    let err = run_fetch(
        &[source(&format!("http://{}/file", addr), b"x")],
        dir.path(),
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("no response within"), "{err}");
    assert_eq!(asked.load(Ordering::SeqCst), STALLS_PER_SOURCE as usize);
    assert!(started.elapsed() >= DOWNLOAD_STALL_TIMEOUT * STALLS_PER_SOURCE);
    assert!(!dir.path().join("m.gguf").exists());
}

#[tokio::test]
async fn fetch_resumes_after_a_dropped_connection() {
    // The first connection dies mid-body; the second attempt asks only for
    // the rest and the two halves make the verified file.
    let body = b"first half, second half";
    let (first, rest) = body.split_at(11);
    let cut_short = http_response(
        "200 OK",
        &[format!("Content-Length: {}", body.len())],
        first,
    );
    let the_rest = http_response(
        "206 Partial Content",
        &[
            format!("Content-Length: {}", rest.len()),
            format!(
                "Content-Range: bytes {}-{}/{}",
                first.len(),
                body.len() - 1,
                body.len()
            ),
        ],
        rest,
    );
    let (url, server) = serve_each(vec![cut_short, the_rest]).await;
    let dir = TempDir::new().unwrap();

    let fetched = run_fetch(&[source(&url, body)], dir.path(), &CancellationToken::new())
        .await
        .unwrap();

    assert!(fetched);
    assert_eq!(fs::read(dir.path().join("m.gguf")).unwrap(), body);
    let heads = server.await.unwrap();
    assert!(!heads[0].contains("range:"));
    assert!(heads[1].contains("range: bytes=11-"), "{}", heads[1]);
}

#[tokio::test]
async fn fetch_falls_back_to_the_next_source() {
    let body = b"the model's bytes";
    let not_found = http_response("404 Not Found", &["Content-Length: 0".to_string()], b"");
    let (down, down_server) = serve_each(vec![not_found; ATTEMPTS_PER_SOURCE as usize]).await;
    let (up, _up_server) = serve_each(vec![ok_response(body)]).await;
    let dir = TempDir::new().unwrap();

    let fetched = run_fetch(
        &[source(&down, body), source(&up, body)],
        dir.path(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    assert!(fetched);
    assert_eq!(fs::read(dir.path().join("m.gguf")).unwrap(), body);
    assert_eq!(
        down_server.await.unwrap().len(),
        ATTEMPTS_PER_SOURCE as usize
    );
}

#[tokio::test]
async fn fetch_cancelled_keeps_the_partial_and_leaves_no_file() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let _ = read_request_head(&mut sock).await;
        let _ = sock
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc")
            .await;
        tokio::time::sleep(Duration::from_secs(600)).await;
    });
    let dir = TempDir::new().unwrap();
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        trigger.cancel();
    });
    let file = RemoteFile {
        url: format!("http://{}/file", addr),
        sha256: "00".to_string(),
        size_bytes: 100,
    };

    let fetched = run_fetch(&[file], dir.path(), &cancel).await.unwrap();

    assert!(!fetched);
    assert!(!dir.path().join("m.gguf").exists());
    assert_eq!(fs::read(dir.path().join("m.gguf.partial")).unwrap(), b"abc");
}

#[tokio::test]
async fn fetch_cancelled_between_attempts_stops_asking() {
    let not_found = http_response("404 Not Found", &["Content-Length: 0".to_string()], b"");
    let (url, _server) = serve_each(vec![not_found]).await;
    let dir = TempDir::new().unwrap();
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        trigger.cancel();
    });

    // A long wait between attempts: only the cancel can end it this soon.
    let started = Instant::now();
    let fetched = ModelManager::fetch_verified_with_events(
        "test/model",
        &[source(&url, b"x")],
        dir.path(),
        "m.gguf",
        &TransferLocks::default(),
        &cancel,
        Duration::from_secs(600),
        &|_| {},
    )
    .await
    .unwrap();

    assert!(!fetched);
    assert!(started.elapsed() < Duration::from_secs(30));
}

#[tokio::test]
async fn two_fetches_of_one_file_download_it_once() {
    // The server answers one connection and no more: the second fetch must
    // wait for the first and find the file, not write the same partial.
    let body = b"the model's bytes";
    let (url, server) = serve_each(vec![ok_response(body)]).await;
    let dir = TempDir::new().unwrap();
    let locks = TransferLocks::default();
    let sources = [source(&url, body)];
    let cancel = CancellationToken::new();
    let fetch = || {
        ModelManager::fetch_verified_with_events(
            "test/model",
            &sources,
            dir.path(),
            "m.gguf",
            &locks,
            &cancel,
            Duration::from_millis(1),
            &|_| {},
        )
    };

    let (first, second) = tokio::join!(fetch(), fetch());

    assert!(first.unwrap() && second.unwrap());
    assert_eq!(fs::read(dir.path().join("m.gguf")).unwrap(), body);
    assert_eq!(server.await.unwrap().len(), 1);
}

#[tokio::test]
async fn fetch_without_a_source_fails_closed() {
    let dir = TempDir::new().unwrap();
    let err = run_fetch(&[], dir.path(), &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("not in the catalog"), "{err}");
    assert!(!dir.path().join("m.gguf").exists());
}

/// The real thing, off by default: download the language detector from
/// Hugging Face at its pinned revision and check it against the catalog.
/// `cargo test --lib real_language_detector -- --ignored --nocapture`
#[tokio::test]
#[ignore = "downloads about 45 MB from Hugging Face"]
async fn real_language_detector_downloads_and_matches_the_catalog() {
    let detector = crate::catalog::LANGUAGE_DETECTOR.as_ref().unwrap();
    let sources = crate::catalog::language_detector_sources();
    let dir = TempDir::new().unwrap();

    let fetched = ModelManager::fetch_verified_with_events(
        "the language detector",
        &sources,
        dir.path(),
        &detector.filename,
        &TransferLocks::default(),
        &CancellationToken::new(),
        Duration::from_secs(2),
        &|_| {},
    )
    .await
    .unwrap();

    assert!(fetched);
    let path = dir.path().join(&detector.filename);
    assert_eq!(path.metadata().unwrap().len(), detector.size_bytes);
    println!(
        "{} -> {} bytes, sha256 {}",
        sources[0].url,
        detector.size_bytes,
        ModelManager::compute_sha256(&path).unwrap()
    );
}
