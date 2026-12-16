//! The `llama-server` process that runs the cleanup model.
//!
//! llama.cpp runs as a sidecar, not inside the app: the app already links
//! transcribe-cpp's own ggml, and two copies in one binary clash. The server
//! is started on demand, listens on loopback behind a random key, serves
//! [`SLOTS`] requests at a time, and is stopped once it has gone unused for
//! its idle limit ([`IDLE_TIMEOUT`] unless the owner gives another). A server
//! that died is noticed the next time it is needed and started again.

use super::prompt::ChatMessage;
use anyhow::{anyhow, bail, Context, Result};
use log::{debug, info, warn};
use serde::Deserialize;
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How many requests the server runs at once. A long dictation is cleaned in
/// pieces (see `cleanup::split`), and on an M4 four requests each generate
/// at about 35 tokens a second against 52 for one alone: about 2.7 times the
/// text in the same time. Each slot keeps its own copy of the fixed prompt,
/// which costs about 150 MB in all with Gemma 4 E2B.
pub const SLOTS: usize = 4;

/// One pool shared by the slots (`--kv-unified`): room for every slot's
/// fixed prompt (about 900 tokens) and piece, or for a single request with a
/// transcript of [`super::guard::MAX_TRANSCRIPT_CHARS`] and its reply.
const CONTEXT_TOKENS: &str = "8192";

/// Speculative decoding from the request's own tokens (`ngram-simple`): the
/// two tokens just written are looked up in the prompt and the reply, and up
/// to fifteen tokens that followed them are drafted. Measured on an M4 with
/// Gemma 4 E2B, a 12 s dictation's reply (57 tokens) took 350 ms instead of
/// 1,160 ms with drafts of eight, and every reply was the same.
///
/// A pass of the model costs by steps of its batch, the draft and one token
/// more: about 30 ms up to 8 tokens, 40 up to 16, over 50 beyond. So only a
/// draft of 7 or 15 fills what it pays for. On 60 real dictations in pieces,
/// with the same text in all, 8 took 23.7 s in all, 7 20.4 s and 15 19.3 s;
/// 20 and more did no better. On `long-samples.json`, where several long
/// pieces run at once, 15 costs 2 to 10 % more than 8; in the app most of
/// those are cleaned while the user speaks. Looking up one token or three or
/// more was slower, also with a shorter draft behind it. To compare settings,
/// count the passes in the "Cleanup reply" log line (tokens generated less
/// drafted ones accepted): they do not depend on how busy the Mac is.
const SPECULATION: &[&str] = &[
    "--spec-type",
    "ngram-simple",
    "--spec-ngram-simple-size-n",
    "2",
    "--spec-ngram-simple-size-m",
    "15",
    "--spec-draft-n-max",
    "15",
];

/// A cold load of the largest model from a slow disk fits well inside this.
const LOAD_TIMEOUT: Duration = Duration::from_secs(120);

const HEALTH_POLL: Duration = Duration::from_millis(50);

/// How long an unused server keeps its model in memory, at the least: one
/// that stopped sooner could stop between a recording's start, which warms it,
/// and the release that needs it.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How long the server may go unused right now; `None` is for as long as the
/// app runs. Asked again at every check, so it follows the settings and the
/// system's memory.
type IdleLimit = Box<dyn Fn() -> Option<Duration> + Send + Sync>;

const IDLE_CHECK: Duration = Duration::from_secs(15);

/// Gemma ends a turn with either token, depending on the build of the file.
const CHAT_STOP: &[&str] = &["<turn|>", "<eos>"];

/// Kills the server when the app goes away without stopping it (a crash, a
/// force quit): the shell blocks reading a pipe only the app holds open, and
/// wakes when that closes. It checks the name first, in case the server died
/// earlier and its pid now belongs to something else.
const WATCHDOG_SCRIPT: &str = r#"read -r _
case "$(ps -o comm= -p "$1" 2>/dev/null)" in
  *llama-server*) kill "$1" 2>/dev/null ;;
esac"#;

/// What to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub binary: PathBuf,
    pub model: PathBuf,
}

/// Where a running server answers.
#[derive(Clone, Debug)]
pub struct Endpoint {
    base_url: String,
    api_key: String,
}

pub struct Ready {
    pub endpoint: Endpoint,
    /// This call started the server, so its prompt cache is empty.
    pub fresh: bool,
}

/// What the server reports about one request.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Timings {
    /// Prompt tokens taken from the cache.
    pub cache_n: Option<u64>,
    /// Prompt tokens it had to evaluate.
    pub prompt_n: Option<u64>,
    pub prompt_ms: Option<f64>,
    pub predicted_n: Option<u64>,
    pub predicted_ms: Option<f64>,
    pub predicted_per_second: Option<f64>,
    /// Reply tokens drafted from the prompt (see [`SPECULATION`]), and how
    /// many of them the model would have written too.
    pub draft_n: Option<u64>,
    pub draft_n_accepted: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Completion {
    pub text: String,
    pub timings: Timings,
}

struct Running {
    server: Child,
    watchdog: Option<Child>,
    endpoint: Endpoint,
    model: PathBuf,
    /// The model is loaded and the server answers.
    ready: bool,
    generation: u64,
}

impl Drop for Running {
    fn drop(&mut self) {
        // The watchdog first, so it never acts on a pid that is about to be
        // free.
        if let Some(mut watchdog) = self.watchdog.take() {
            let _ = watchdog.kill();
            let _ = watchdog.wait();
        }
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

pub struct LlamaServer {
    client: reqwest::Client,
    /// Held for a whole start, so two callers never launch two servers.
    starting: tokio::sync::Mutex<()>,
    running: Mutex<Option<Running>>,
    last_used: Mutex<Instant>,
    generation: AtomicU64,
    idle_limit: IdleLimit,
}

impl LlamaServer {
    pub fn new() -> Result<Arc<Self>> {
        Self::with_idle_limit(|| Some(IDLE_TIMEOUT))
    }

    pub fn with_idle_limit(
        idle_limit: impl Fn() -> Option<Duration> + Send + Sync + 'static,
    ) -> Result<Arc<Self>> {
        let client = reqwest::Client::builder()
            // The local prompt must never leave loopback, even on a redirect.
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(1))
            .build()
            .context("build the HTTP client for llama-server")?;
        Ok(Arc::new(Self {
            client,
            starting: tokio::sync::Mutex::new(()),
            running: Mutex::new(None),
            last_used: Mutex::new(Instant::now()),
            generation: AtomicU64::new(0),
            idle_limit: Box::new(idle_limit),
        }))
    }

    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn touch(&self) {
        *self
            .last_used
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn idle_for(&self) -> Duration {
        self.last_used
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
    }

    /// The endpoint of a live, loaded server for `model`. A server that has
    /// exited is cleared here, which is how a crash is noticed.
    fn ready_endpoint(&self, model: &Path) -> Option<Endpoint> {
        let mut running = self.running();
        let state = running.as_mut()?;
        match state.server.try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => {
                warn!("llama-server exited by itself ({status}); it starts again when needed");
                *running = None;
                return None;
            }
            Err(e) => {
                warn!("Could not check on llama-server ({e}); starting it again");
                *running = None;
                return None;
            }
        }
        (state.ready && state.model == model).then(|| state.endpoint.clone())
    }

    /// Whether a server is running with `model` loaded, ready to answer.
    pub fn is_ready_with(&self, model: &Path) -> bool {
        self.ready_endpoint(model).is_some()
    }

    /// Whether a server is running, loaded or still loading.
    #[cfg(test)]
    pub fn is_running(&self) -> bool {
        self.running().is_some()
    }

    /// The model file the running server has, if any.
    pub fn loaded_model(&self) -> Option<PathBuf> {
        self.running().as_ref().map(|state| state.model.clone())
    }

    /// Stops the server, if any. Safe to call from any thread.
    pub fn stop(&self) {
        if self.running().take().is_some() {
            info!("Stopped llama-server");
        }
    }

    fn stop_generation(&self, generation: u64) {
        let mut running = self.running();
        if running
            .as_ref()
            .is_some_and(|state| state.generation == generation)
        {
            *running = None;
        }
    }

    /// A server with `launch.model` loaded, starting one if needed. Waits for
    /// the load; a caller with a deadline wraps this in a timeout, and giving
    /// up does not interrupt the start.
    pub async fn ensure_ready(self: &Arc<Self>, launch: Launch) -> Result<Ready> {
        self.touch();
        if let Some(endpoint) = self.ready_endpoint(&launch.model) {
            return Ok(Ready {
                endpoint,
                fresh: false,
            });
        }
        // Detached: were this future dropped half way, a spawned server would
        // be left running with nobody holding it.
        let server = Arc::clone(self);
        tauri::async_runtime::spawn(async move { server.start(launch).await })
            .await
            .map_err(|e| anyhow!("the llama-server start task failed: {e}"))?
    }

    async fn start(self: &Arc<Self>, launch: Launch) -> Result<Ready> {
        let _starting = self.starting.lock().await;
        // Another caller may have finished the same start while this waited.
        if let Some(endpoint) = self.ready_endpoint(&launch.model) {
            return Ok(Ready {
                endpoint,
                fresh: false,
            });
        }
        // A different model, or a server that never got ready.
        self.stop();

        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let started = Instant::now();
        let state = spawn(&launch, generation)?;
        let endpoint = state.endpoint.clone();
        *self.running() = Some(state);

        if let Err(e) = self.wait_until_healthy(&endpoint, generation).await {
            self.stop_generation(generation);
            return Err(e);
        }
        {
            let mut running = self.running();
            match running.as_mut() {
                Some(state) if state.generation == generation => state.ready = true,
                _ => bail!("llama-server was stopped while it loaded"),
            }
        }
        info!(
            "llama-server loaded {} in {:?}",
            launch
                .model
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            started.elapsed()
        );
        self.touch();
        self.watch_idle(generation);
        Ok(Ready {
            endpoint,
            fresh: true,
        })
    }

    async fn wait_until_healthy(&self, endpoint: &Endpoint, generation: u64) -> Result<()> {
        let deadline = Instant::now() + LOAD_TIMEOUT;
        let url = format!("{}/health", endpoint.base_url);
        loop {
            {
                let mut running = self.running();
                let Some(state) = running
                    .as_mut()
                    .filter(|state| state.generation == generation)
                else {
                    bail!("llama-server was stopped while it loaded");
                };
                if let Ok(Some(status)) = state.server.try_wait() {
                    bail!("llama-server exited while loading the model ({status})");
                }
            }
            // 503 while the model loads, 200 once it can answer.
            let healthy = self
                .client
                .get(&url)
                .timeout(Duration::from_millis(500))
                .send()
                .await
                .is_ok_and(|response| response.status().is_success());
            if healthy {
                return Ok(());
            }
            if Instant::now() >= deadline {
                bail!("llama-server did not load the model within {LOAD_TIMEOUT:?}");
            }
            tokio::time::sleep(HEALTH_POLL).await;
        }
    }

    /// Stops this generation's server once it has gone unused for the idle
    /// timeout. Ends by itself when the server is replaced or stopped.
    fn watch_idle(self: &Arc<Self>, generation: u64) {
        let server = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(IDLE_CHECK).await;
                let Some(server) = server.upgrade() else {
                    return;
                };
                let current = server
                    .running()
                    .as_ref()
                    .is_some_and(|state| state.generation == generation);
                if !current {
                    return;
                }
                let Some(limit) = (server.idle_limit)() else {
                    continue;
                };
                if server.idle_for() >= limit {
                    debug!("llama-server unused for {:?}", limit);
                    server.stop_generation(generation);
                    info!("Stopped llama-server after being idle");
                    return;
                }
            }
        });
    }

    async fn post<T: for<'de> Deserialize<'de>>(
        &self,
        endpoint: &Endpoint,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<T> {
        self.touch();
        let response = self
            .client
            .post(format!("{}{path}", endpoint.base_url))
            .bearer_auth(&endpoint.api_key)
            .json(body)
            .send()
            .await
            .with_context(|| format!("llama-server did not answer {path}"))?;
        let status = response.status();
        if !status.is_success() {
            let detail = response.text().await.unwrap_or_default();
            bail!(
                "llama-server answered {path} with HTTP {status}: {}",
                crate::utils::redact_error_body(&detail)
            );
        }
        let parsed = response
            .json::<T>()
            .await
            .map_err(|e| unreadable_reply(path, e))?;
        self.touch();
        Ok(parsed)
    }

    /// One reply from a chat model, with its template applied by the server
    /// and thinking turned off. `slot` pins the request to one of the
    /// server's [`SLOTS`]; without it the server picks the idle slot whose
    /// cache matches best.
    pub async fn chat(
        &self,
        endpoint: &Endpoint,
        messages: &[ChatMessage],
        max_tokens: u32,
        slot: Option<usize>,
    ) -> Result<Completion> {
        #[derive(Deserialize)]
        struct Reply {
            choices: Vec<Choice>,
            #[serde(default)]
            timings: Timings,
        }
        #[derive(Deserialize)]
        struct Choice {
            message: Message,
        }
        #[derive(Deserialize)]
        struct Message {
            content: Option<String>,
        }

        let mut body = serde_json::json!({
            "messages": messages,
            "temperature": 0,
            "max_tokens": max_tokens,
            "cache_prompt": true,
            "stream": false,
            "stop": CHAT_STOP,
            "chat_template_kwargs": { "enable_thinking": false },
        });
        pin_to_slot(&mut body, slot);
        let reply: Reply = self.post(endpoint, "/v1/chat/completions", &body).await?;
        let text = reply
            .choices
            .into_iter()
            .next()
            .and_then(|choice| choice.message.content)
            .unwrap_or_default();
        Ok(Completion {
            text,
            timings: reply.timings,
        })
    }

    /// The continuation of a raw prompt, decoded greedily. `slot` as in
    /// [`Self::chat`].
    pub async fn complete(
        &self,
        endpoint: &Endpoint,
        prompt: &str,
        max_tokens: u32,
        slot: Option<usize>,
    ) -> Result<Completion> {
        #[derive(Deserialize)]
        struct Reply {
            #[serde(default)]
            content: String,
            #[serde(default)]
            timings: Timings,
        }

        let mut body = serde_json::json!({
            "prompt": prompt,
            "temperature": 0,
            "n_predict": max_tokens,
            "cache_prompt": true,
            "stream": false,
        });
        pin_to_slot(&mut body, slot);
        let reply: Reply = self.post(endpoint, "/completion", &body).await?;
        Ok(Completion {
            text: reply.content,
            timings: reply.timings,
        })
    }
}

fn pin_to_slot(body: &mut serde_json::Value, slot: Option<usize>) {
    if let (Some(slot), Some(body)) = (slot, body.as_object_mut()) {
        body.insert("id_slot".to_string(), slot.into());
    }
}

/// A port nothing listens on right now. The server binds it a moment later;
/// if something else takes it first the server exits and the next use
/// starts over.
fn free_port() -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("find a free loopback port")?;
    Ok(listener.local_addr()?.port())
}

/// A key only this app knows, so no other local process (or web page) can
/// use the server.
fn random_key() -> Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .context("read random bytes for the llama-server key")?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn spawn(launch: &Launch, generation: u64) -> Result<Running> {
    if !launch.binary.is_file() {
        bail!(
            "the llama-server sidecar is missing at {}",
            launch.binary.display()
        );
    }
    let port = free_port()?;
    let api_key = random_key()?;

    let mut command = Command::new(&launch.binary);
    command
        .arg("--model")
        .arg(&launch.model)
        .args(["--host", "127.0.0.1"])
        .args(["--port", &port.to_string()])
        .args(["--parallel", &SLOTS.to_string()])
        .args(["--ctx-size", CONTEXT_TOKENS])
        // With a shared pool the server would otherwise clear an idle slot
        // when another one starts, and the next request on it would pay for
        // the fixed prompt again.
        .args(["--kv-unified", "--no-cache-idle-slots"])
        .args(["--n-gpu-layers", "99"])
        // The reply is mostly the transcript again, which is in the prompt:
        // each step drafts the tokens that followed the last two in the
        // prompt or the reply so far, and the model checks the whole draft in
        // one pass. Greedy decoding keeps exactly the tokens it would have
        // written one by one, so the text is the same, three to four times
        // sooner on a sentence (see `SPECULATION`).
        .args(SPECULATION)
        .args(["--jinja", "--reasoning-budget", "0"])
        .args(["--no-webui", "--no-slots", "--offline"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        // The sidecar can echo input on failures. Only keep diagnostics
        // produced by Cotorra, where errors can be redacted.
        .stderr(Stdio::null());
    // llama-server reads its flags from LLAMA_ARG_* too; an inherited one
    // must not change how it runs.
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("LLAMA_") {
            command.env_remove(name);
        }
    }
    // In the environment, not on the command line, where `ps` would show it.
    command.env("LLAMA_API_KEY", &api_key);

    let server = command
        .spawn()
        .with_context(|| format!("start {}", launch.binary.display()))?;
    let watchdog = Command::new("/bin/sh")
        .args(["-c", WATCHDOG_SCRIPT, "cotorra-llama-watchdog"])
        .arg(server.id().to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| warn!("llama-server runs without its watchdog ({e})"))
        .ok();
    debug!("Started llama-server (pid {}) on port {port}", server.id());

    Ok(Running {
        server,
        watchdog,
        endpoint: Endpoint {
            base_url: format!("http://127.0.0.1:{port}"),
            api_key,
        },
        model: launch.model.clone(),
        ready: false,
        generation,
    })
}

/// The error for a reply that could not be read. For a reply that did not
/// parse it says only where and how: the parse error's text can quote the
/// reply, which holds the dictation.
fn unreadable_reply(path: &str, error: reqwest::Error) -> anyhow::Error {
    let unreadable = format!("llama-server sent an unreadable reply to {path}");
    if !error.is_decode() {
        return anyhow::Error::new(error).context(unreadable);
    }
    let parse_error = std::error::Error::source(&error)
        .and_then(|source| source.downcast_ref::<serde_json::Error>());
    match parse_error {
        Some(json) => anyhow!(
            "{unreadable} ({:?} error at line {} column {})",
            json.classify(),
            json.line(),
            json.column()
        ),
        None => anyhow!(unreadable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_random_hex() {
        let first = random_key().expect("a key");
        let second = random_key().expect("a key");
        assert_eq!(first.len(), 32);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn a_missing_sidecar_is_an_error_not_a_panic() {
        let launch = Launch {
            binary: PathBuf::from("/nonexistent/llama-server"),
            model: PathBuf::from("/nonexistent/model.gguf"),
        };
        let error = spawn(&launch, 1).err().expect("no server to start");
        assert!(error.to_string().contains("sidecar is missing"));
    }

    #[test]
    fn nothing_is_running_until_a_server_is_started() {
        let server = LlamaServer::new().expect("a server handle");
        assert!(!server.is_running());
        assert_eq!(server.loaded_model(), None);
        // Stopping with nothing running is a no-op.
        server.stop();
    }

    #[tokio::test]
    async fn an_unparsable_reply_is_reported_without_its_text() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let reply = r#"{"content":["mañana llamo a Lucía"]}"#;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let address = listener.local_addr().expect("an address");
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("a request");
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request).await;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
            stream
                .write_all(response.as_bytes())
                .await
                .expect("an answer");
        });

        #[derive(Debug, serde::Deserialize)]
        struct Reply {
            #[allow(dead_code)]
            content: String,
        }
        // No proxy, as the real client: a system proxy would take the request.
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("a client");
        let error = client
            .get(format!("http://{address}"))
            .send()
            .await
            .expect("an answer")
            .json::<Reply>()
            .await
            .expect_err("a list is not a string");

        assert_eq!(
            format!("{:#}", unreadable_reply("/completion", error)),
            "llama-server sent an unreadable reply to /completion (Data error at line 1 column 11)"
        );
    }
}
