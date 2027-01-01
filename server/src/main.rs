//! Vouy on your own server. It runs the engine and passes its messages to the
//! app over one encrypted connection, while also serving Google OAuth, a
//! 10-seat-max Admin Panel, one-time Web Setup Wizard, and realtime WebSocket
//! org/policy sync on the same port. The engine and all it starts run as
//! another user, who can't read this program's keys.

mod gate;
mod git;
mod org;
mod setup;

use std::collections::{HashMap, HashSet};
use std::io::IsTerminal;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use gate::Gate;
use org::{
    ApiError, AuthenticatedUser, OrgBroadcast, OrgStore, ProviderKeys, SetupSubmission,
    exchange_github_code, exchange_google_code, github_auth_url, google_auth_url, parse_query,
    render_admin_html, render_desktop_token_html, render_error_html, render_setup_html, url_encode,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::sync::broadcast;
use tokio::time::{Instant, timeout};
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::{TlsAcceptor, rustls};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode};
use tokio_tungstenite::tungstenite::{Bytes, Message};

const HELLO: Duration = Duration::from_secs(10);
const PING: Duration = Duration::from_secs(20);
/// Two missed pings and the app counts as gone.
const SILENT: Duration = Duration::from_secs(50);
/// Work goes on without the app, but not forever.
const ALONE: Duration = Duration::from_secs(12 * 60 * 60);
const CONNECTIONS: usize = 128;
const MESSAGE: usize = 64 << 20;
const MAX_HTTP_HEAD: usize = 32 * 1024;
const MAX_HTTP_HEADERS: usize = 128;
const MAX_HTTP_BODY: usize = 1024 * 1024;

struct Config {
    listen: String,
    data: PathBuf,
    work: PathBuf,
    engine: PathBuf,
    /// The user the engine runs as, when this program started as root.
    user: Option<u32>,
    host: Option<String>,
    /// Another program in front does the encryption.
    proxied: bool,
}

struct Server {
    config: Config,
    gate: Gate,
    org: OrgStore,
    org_tx: broadcast::Sender<OrgBroadcast>,
    active_ws: AtomicUsize,
    /// Tasks that go on after their app left.
    alone: Mutex<HashSet<String>>,
}

struct WsCounterGuard {
    server: Arc<Server>,
}

impl WsCounterGuard {
    fn new(server: Arc<Server>) -> Self {
        server.active_ws.fetch_add(1, Ordering::Relaxed);
        Self { server }
    }
}

impl Drop for WsCounterGuard {
    fn drop(&mut self) {
        self.server.active_ws.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Replays already-read HTTP upgrade header bytes before delegating to the
/// underlying TCP/TLS stream so `tokio-tungstenite` can complete the handshake.
struct PrefixedStream<S> {
    prefix: Vec<u8>,
    pos: usize,
    inner: S,
}

impl<S> PrefixedStream<S> {
    fn new(prefix: Vec<u8>, inner: S) -> Self {
        Self { prefix, pos: 0, inner }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for PrefixedStream<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        if self.pos < self.prefix.len() {
            let rem = &self.prefix[self.pos..];
            let n = rem.len().min(buf.remaining());
            buf.put_slice(&rem[..n]);
            self.pos += n;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for PrefixedStream<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, data: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

struct HttpRequest {
    method: String,
    path: String,
    query: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

enum Incoming {
    WebSocket {
        path: String,
        query: String,
        headers: HashMap<String, String>,
        raw_head: Vec<u8>,
    },
    Http(HttpRequest),
    BadRequest(u16, &'static str),
}

struct HttpResponse {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    extra_headers: Vec<(String, String)>,
}

impl HttpResponse {
    fn json(status: u16, value: Value) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            body: value.to_string().into_bytes(),
            extra_headers: Vec::new(),
        }
    }

    fn html(status: u16, html: String) -> Self {
        Self {
            status,
            content_type: "text/html; charset=utf-8",
            body: html.into_bytes(),
            extra_headers: Vec::new(),
        }
    }

    fn redirect(location: &str) -> Self {
        let safe_loc = location.replace(['\r', '\n'], "");
        Self {
            status: 302,
            content_type: "text/plain; charset=utf-8",
            body: Vec::new(),
            extra_headers: vec![("Location".into(), safe_loc)],
        }
    }

    fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra_headers.push((name.into(), value.into()));
        self
    }

    fn from_api_err(err: ApiError) -> Self {
        Self::json(err.status, json!({"ok": false, "error": err.message}))
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn is_root() -> bool {
    #[cfg(target_os = "linux")]
    return std::fs::metadata("/proc/self").is_ok_and(|m| std::os::unix::fs::MetadataExt::uid(&m) == 0);
    #[cfg(not(target_os = "linux"))]
    false
}

impl Config {
    fn read() -> Self {
        let data = PathBuf::from(env("VOUY_DATA").unwrap_or_else(|| "/data".into()));
        Self {
            listen: env("VOUY_LISTEN").unwrap_or_else(|| "0.0.0.0:7332".into()),
            work: PathBuf::from(env("VOUY_WORK").unwrap_or_else(|| "/work".into())),
            engine: PathBuf::from(env("VOUY_ENGINE").unwrap_or_else(|| "vouy".into())),
            user: is_root().then(|| env("VOUY_USER").and_then(|u| u.parse().ok()).unwrap_or(10001)),
            host: env("VOUY_HOST"),
            proxied: env("VOUY_PROXIED").is_some_and(|v| v == "1" || v == "true"),
            data,
        }
    }

    fn home(&self) -> PathBuf {
        self.data.join("home")
    }

    /// A program that runs as the engine's user, in the engine's home.
    fn command(&self, program: &Path) -> Command {
        let mut c = Command::new(program);
        c.env("HOME", self.home()).current_dir(&self.work).stdin(Stdio::null());
        #[cfg(unix)]
        if let Some(user) = self.user {
            c.uid(user).gid(user);
        }
        c
    }

    async fn as_engine_user(&self, args: &[&str]) -> Result<(), String> {
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut c = self.command(&me);
        let out = c.args(args).stdout(Stdio::inherit()).stderr(Stdio::piped()).output().await.map_err(|e| e.to_string())?;
        let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if !out.status.success() {
            return Err(said);
        }
        if !said.is_empty() {
            println!("{said}");
        }
        Ok(())
    }

    fn port(&self) -> &str {
        self.listen.rsplit(':').next().unwrap_or("7332")
    }
}

fn link(config: &Config, gate: &Gate) -> Result<String, String> {
    let code = gate.new_code()?;
    let host = config.host.clone().unwrap_or_else(|| "YOUR-SERVER".into());
    if config.proxied {
        return Ok(format!("vouy://{host}/?code={code}"));
    }
    let host = if (host.starts_with('[') && host.ends_with(']')) || !host.contains(':') {
        format!("{host}:{}", config.port())
    } else {
        host
    };
    let (cert, _) = gate.certificate()?;
    let cert = CertificateDer::from_pem_slice(cert.as_bytes()).map_err(|e| format!("The certificate can't be read: {e}"))?;
    Ok(format!("vouy://{host}/?code={code}&pin={}", gate::hash(&cert)))
}

fn show_link(config: &Config, gate: &Gate) -> Result<(), String> {
    println!("\nConnect the Vouy app: Settings, General, Your servers. Paste this link. It works once, for one hour.\n\n  {}\n", link(config, gate)?);
    if config.host.is_none() {
        println!("Put your server's address in place of YOUR-SERVER, or set VOUY_HOST to it.\n");
    }
    Ok(())
}

async fn ready(config: &Config) -> Result<(), String> {
    for dir in [&config.work, &config.home()] {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        #[cfg(unix)]
        if let Some(user) = config.user
            && std::fs::metadata(dir).is_ok_and(|m| std::os::unix::fs::MetadataExt::uid(&m) != user)
        {
            std::os::unix::fs::chown(dir, Some(user), Some(user)).map_err(|e| format!("Can't hand {} to the engine: {e}", dir.display()))?;
        }
    }
    config.as_engine_user(&["init-engine"]).await
}

#[allow(deprecated)]
fn tls(gate: &Gate) -> Result<TlsAcceptor, String> {
    let (cert, key) = gate.certificate()?;
    let cert = CertificateDer::from_pem_slice(cert.as_bytes()).map_err(|e| e.to_string())?;
    let key = PrivateKeyDer::from_pem_slice(key.as_bytes()).map_err(|e| e.to_string())?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_no_client_auth().with_single_cert(vec![cert], key))
        .map_err(|e| e.to_string())?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

async fn serve(config: Config) -> Result<(), String> {
    let gate = Gate::open(&config.data)?;
    let org = OrgStore::open(&config.data)?;
    if !org.is_configured()
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && env("VOUY_NO_WIZARD").is_none()
        && env("VOUY_SETUP_REQUIRED").is_none()
    {
        let _ = setup::run_wizard(&config.data, &config.listen, None)?;
    }
    let org = OrgStore::open(&config.data)?;
    ready(&config).await?;
    let acceptor = if config.proxied { None } else { Some(tls(&gate)?) };
    let listener = TcpListener::bind(&config.listen).await.map_err(|e| format!("Can't listen on {}: {e}", config.listen))?;
    println!("Vouy server {} on {}", env!("CARGO_PKG_VERSION"), config.listen);
    if config.proxied {
        println!("VOUY_PROXIED is on: this port is not encrypted. Only your proxy may reach it.");
    }
    if org.setup_allowed() {
        let scheme = if config.proxied { "http" } else { "https" };
        let host = config.host.as_deref().unwrap_or("localhost");
        println!("Web Setup Wizard available at {scheme}://{host}:{}/setup", config.port());
    }
    if gate.devices().is_empty() {
        show_link(&config, &gate)?;
    }
    let (org_tx, _) = broadcast::channel(64);
    let server = Arc::new(Server {
        config,
        gate,
        org,
        org_tx,
        active_ws: AtomicUsize::new(0),
        alone: Mutex::default(),
    });
    let free = Arc::new(tokio::sync::Semaphore::new(CONNECTIONS));
    let mut stop = std::pin::pin!(stopped());
    loop {
        let (tcp, from) = tokio::select! {
            _ = &mut stop => return Ok(()),
            got = listener.accept() => match got {
                Ok(got) => got,
                Err(_) => { tokio::time::sleep(Duration::from_millis(100)).await; continue }
            },
        };
        let Ok(permit) = free.clone().try_acquire_owned() else { continue };
        let (server, acceptor) = (server.clone(), acceptor.clone());
        tokio::spawn(async move {
            let _permit = permit;
            let _ = tcp.set_nodelay(true);
            match acceptor {
                Some(tls) => {
                    if let Ok(Ok(stream)) = timeout(HELLO, tls.accept(tcp)).await {
                        dispatch_connection(server, stream, from).await;
                    }
                }
                None => dispatch_connection(server, tcp, from).await,
            }
        });
    }
}

async fn stopped() {
    #[cfg(unix)]
    {
        if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

async fn dispatch_connection<S: AsyncRead + AsyncWrite + Unpin>(server: Arc<Server>, mut stream: S, from: SocketAddr) {
    let incoming = match timeout(HELLO, read_incoming(&mut stream)).await {
        Ok(Ok(inc)) => inc,
        _ => return,
    };
    match incoming {
        Incoming::WebSocket { path, query, headers, raw_head } => {
            let prefixed = PrefixedStream::new(raw_head, stream);
            handle_ws(server, prefixed, from, path, query, headers).await;
        }
        Incoming::Http(req) => {
            let origin = req.headers.get("origin").cloned();
            let snap = server.org.snapshot();
            let resp = handle_http(server, req).await;
            let _ = write_http_response(&mut stream, resp, origin.as_deref(), &snap.public_url, &snap.allowed_origins).await;
        }
        Incoming::BadRequest(status, msg) => {
            let resp = HttpResponse::json(status, json!({"ok": false, "error": msg}));
            let _ = write_http_response(&mut stream, resp, None, "", &[]).await;
        }
    }
}

async fn read_incoming<S: AsyncRead + Unpin>(stream: &mut S) -> Result<Incoming, String> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HTTP_HEAD {
            return Ok(Incoming::BadRequest(431, "Request headers too large."));
        }
        let n = stream.read(&mut chunk).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("EOF".into());
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let head_bytes = &buf[..head_end];
    let head_str = match std::str::from_utf8(head_bytes) {
        Ok(s) => s,
        Err(_) => return Ok(Incoming::BadRequest(400, "Invalid UTF-8 in HTTP headers.")),
    };
    let mut lines = head_str.split("\r\n");
    let req_line = lines.next().unwrap_or_default();
    let mut req_parts = req_line.split_whitespace();
    let method = req_parts.next().unwrap_or_default().to_string();
    let target = req_parts.next().unwrap_or_default();
    let version = req_parts.next().unwrap_or_default();
    if method.is_empty() || target.is_empty() || !version.starts_with("HTTP/1.") {
        return Ok(Incoming::BadRequest(400, "Malformed HTTP request line."));
    }

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.to_string(), String::new()),
    };

    let mut headers: HashMap<String, String> = HashMap::new();
    let mut count = 0usize;
    let mut content_length: Option<usize> = None;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        count += 1;
        if count > MAX_HTTP_HEADERS {
            return Ok(Incoming::BadRequest(431, "Too many HTTP headers."));
        }
        let Some((name, val)) = line.split_once(':') else {
            return Ok(Incoming::BadRequest(400, "Malformed HTTP header."));
        };
        let key = name.trim().to_ascii_lowercase();
        let val = val.trim().to_string();
        if key == "transfer-encoding" {
            return Ok(Incoming::BadRequest(400, "Chunked transfer-encoding is not supported."));
        }
        if key == "content-length" {
            if content_length.is_some() {
                return Ok(Incoming::BadRequest(400, "Duplicate Content-Length header."));
            }
            let Ok(len) = val.parse::<usize>() else {
                return Ok(Incoming::BadRequest(400, "Invalid Content-Length header."));
            };
            if len > MAX_HTTP_BODY {
                return Ok(Incoming::BadRequest(413, "Request body exceeds 1 MB limit."));
            }
            content_length = Some(len);
        }
        if key == "cookie" {
            headers
                .entry(key)
                .and_modify(|e| {
                    e.push_str("; ");
                    e.push_str(&val);
                })
                .or_insert(val);
        } else {
            headers.insert(key, val);
        }
    }

    let is_ws = headers
        .get("upgrade")
        .is_some_and(|v| v.to_ascii_lowercase().contains("websocket"))
        && headers
            .get("connection")
            .is_some_and(|v| v.to_ascii_lowercase().contains("upgrade"));

    if is_ws {
        return Ok(Incoming::WebSocket {
            path,
            query,
            headers,
            raw_head: buf,
        });
    }

    let body_start = head_end + 4;
    let target_len = content_length.unwrap_or(0);
    let mut body = Vec::with_capacity(target_len);
    if buf.len() > body_start {
        let take = (buf.len() - body_start).min(target_len);
        body.extend_from_slice(&buf[body_start..body_start + take]);
    }
    while body.len() < target_len {
        let need = (target_len - body.len()).min(chunk.len());
        let n = stream.read(&mut chunk[..need]).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(Incoming::BadRequest(400, "Incomplete request body."));
        }
        body.extend_from_slice(&chunk[..n]);
    }

    Ok(Incoming::Http(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    }))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn status_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

fn origin_of(url: &str) -> Option<String> {
    let u = url.trim();
    let rest = if let Some(r) = u.strip_prefix("https://") {
        ("https://", r)
    } else if let Some(r) = u.strip_prefix("http://") {
        ("http://", r)
    } else {
        return None;
    };
    let authority = rest.1.split('/').next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') || authority.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    Some(format!("{}{}", rest.0, authority.to_ascii_lowercase()))
}

fn is_loopback_origin(lower_origin: &str) -> bool {
    let host_port = lower_origin
        .strip_prefix("https://")
        .or_else(|| lower_origin.strip_prefix("http://"))
        .unwrap_or_default();
    for host in ["localhost", "127.0.0.1"] {
        if host_port == host {
            return true;
        }
        if let Some(port) = host_port.strip_prefix(&format!("{host}:"))
            && !port.is_empty()
            && port.len() <= 5
            && port.bytes().all(|b| b.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

/// Strictly allowlists CORS origins to `public_url`, `https://vo.uy`, and
/// `http(s)://localhost|127.0.0.1(:port)`. Never reflects arbitrary origins
/// and never emits `Access-Control-Allow-Credentials: true`.
fn allowed_cors_origin(origin: &str, public_url: &str, org_allowed_origins: &[String]) -> bool {
    let o = origin.trim();
    if o.len() > 256 || o.chars().any(|c| c.is_control() || c.is_whitespace()) || o.ends_with('/') {
        return false;
    }
    let Some(norm_origin) = origin_of(o) else {
        return false;
    };
    if norm_origin != o.to_ascii_lowercase() {
        return false;
    }
    if norm_origin == "https://vo.uy"
        || norm_origin == "https://web.vo.uy"
        || is_loopback_origin(&norm_origin)
    {
        return true;
    }
    if org::extra_allowed_origins()
        .iter()
        .chain(org_allowed_origins.iter())
        .any(|o| o == &norm_origin)
    {
        return true;
    }
    origin_of(public_url).is_some_and(|pub_o| pub_o == norm_origin)
}

async fn write_http_response<S: AsyncWrite + Unpin>(
    stream: &mut S,
    resp: HttpResponse,
    origin: Option<&str>,
    public_url: &str,
    org_allowed_origins: &[String],
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\n",
        resp.status,
        status_reason(resp.status),
        resp.content_type,
        resp.body.len(),
    );
    if let Some(o) = origin.filter(|o| allowed_cors_origin(o, public_url, org_allowed_origins)) {
        head.push_str(&format!(
            "Access-Control-Allow-Origin: {o}\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nAccess-Control-Allow-Methods: GET, POST, PATCH, DELETE, OPTIONS\r\nVary: Origin\r\n"
        ));
    }
    for (k, v) in &resp.extra_headers {
        let safe_k = k.replace(['\r', '\n', ':'], "");
        let safe_v = v.replace(['\r', '\n'], "");
        head.push_str(&format!("{safe_k}: {safe_v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    if !resp.body.is_empty() {
        stream.write_all(&resp.body).await?;
    }
    stream.flush().await
}

fn cookie_value(headers: &HashMap<String, String>, name: &str) -> Option<String> {
    let raw = headers.get("cookie")?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == name
        {
            let val = v.trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn extract_bearer_or_cookie(headers: &HashMap<String, String>, query: &str, allow_query: bool) -> Option<(String, bool)> {
    if let Some(auth) = headers.get("authorization") {
        let mut parts = auth.splitn(2, ' ');
        if parts.next().is_some_and(|p| p.eq_ignore_ascii_case("bearer"))
            && let Some(tok) = parts.next().map(str::trim).filter(|s| !s.is_empty())
        {
            return Some((tok.to_string(), false));
        }
    }
    if allow_query
        && !query.is_empty()
        && let Some(tok) = parse_query(query).remove("token").filter(|s| !s.is_empty())
    {
        return Some((tok, false));
    }
    if let Some(tok) = cookie_value(headers, "vouy_session") {
        return Some((tok, true));
    }
    None
}

fn request_origin(config: &Config, headers: &HashMap<String, String>) -> String {
    let scheme = if let Some(proto) = headers.get("x-forwarded-proto") {
        if proto.eq_ignore_ascii_case("http") { "http" } else { "https" }
    } else if config.proxied {
        "http"
    } else {
        "https"
    };
    let host = headers
        .get("host")
        .map(String::as_str)
        .filter(|h| !h.is_empty() && !h.chars().any(char::is_control))
        .unwrap_or("localhost:7332");
    format!("{scheme}://{host}")
}

fn session_cookie_header(config: &Config, headers: &HashMap<String, String>, token: &str, max_age: u64) -> String {
    let is_https = !config.proxied
        || headers
            .get("x-forwarded-proto")
            .is_some_and(|v| v.eq_ignore_ascii_case("https"));
    let secure = if is_https { "; Secure" } else { "" };
    format!("vouy_session={token}; HttpOnly; SameSite=Lax; Max-Age={max_age}; Path=/{secure}")
}

fn oauth_nonce_cookie_header(config: &Config, headers: &HashMap<String, String>, nonce: &str, max_age: u64) -> String {
    let is_https = !config.proxied
        || headers
            .get("x-forwarded-proto")
            .is_some_and(|v| v.eq_ignore_ascii_case("https"));
    let secure = if is_https { "; Secure" } else { "" };
    format!("vouy_oauth_nonce={nonce}; HttpOnly; SameSite=Lax; Max-Age={max_age}; Path=/{secure}")
}

fn check_cookie_csrf(server: &Server, req: &HttpRequest, via_cookie: bool) -> Result<(), ApiError> {
    if !via_cookie || matches!(req.method.as_str(), "GET" | "HEAD" | "OPTIONS") {
        return Ok(());
    }
    let Some(origin) = req.headers.get("origin") else {
        return Ok(());
    };
    let expected = request_origin(&server.config, &req.headers);
    let public = server.org.snapshot().public_url;
    let same_host = origin.eq_ignore_ascii_case(&expected)
        || (!public.is_empty() && origin.eq_ignore_ascii_case(&public));
    if !same_host {
        return Err(ApiError::new(403, "Cross-origin cookie mutation blocked. Use Authorization: Bearer."));
    }
    Ok(())
}

fn require_admin(server: &Server, req: &HttpRequest) -> Result<AuthenticatedUser, ApiError> {
    let Some((token, via_cookie)) = extract_bearer_or_cookie(&req.headers, &req.query, false) else {
        return Err(ApiError::new(401, "Admin sign-in required."));
    };
    check_cookie_csrf(server, req, via_cookie)?;
    let user = server.org.verify_session_token(&token)?;
    if user.role != "admin" {
        return Err(ApiError::new(403, "Admin role required."));
    }
    Ok(user)
}

fn current_org_user(server: &Server, req: &HttpRequest) -> Option<AuthenticatedUser> {
    let (token, _) = extract_bearer_or_cookie(&req.headers, &req.query, false)?;
    if !token.starts_with("vs1.") {
        return None;
    }
    server.org.verify_session_token(&token).ok()
}

/// Resolves the best GitHub token for `/api/git/*`:
/// 1) Logged-in member's own GitHub token,
/// 2) GitHub App installation token (if GitHub App is configured),
/// 3) Org-level `github_token` / `GITHUB_TOKEN`.
async fn resolve_git_token(server: &Server, req: &HttpRequest) -> Option<String> {
    if let Some(user) = current_org_user(server, req)
        && let Some(user_tok) = server.org.member_github_token(&user.id)
    {
        return Some(user_tok);
    }
    let snap = server.org.snapshot();
    if snap.git.github_app.is_configured() {
        let aid = snap.git.github_app.effective_app_id();
        let iid = snap.git.github_app.effective_installation_id();
        let pem = snap.git.github_app.effective_private_key_pem();
        if let Ok(tok) = git::mint_github_app_installation_token(&aid, &iid, &pem).await {
            return Some(tok);
        }
    }
    snap.git.effective_github_token()
}

fn require_auth(server: &Server, req: &HttpRequest) -> Result<(), ApiError> {
    let Some((token, via_cookie)) = extract_bearer_or_cookie(&req.headers, &req.query, false) else {
        return Err(ApiError::new(401, "Authentication required."));
    };
    check_cookie_csrf(server, req, via_cookie)?;
    if token.starts_with("vs1.") {
        server.org.verify_session_token(&token)?;
        return Ok(());
    }
    if server.gate.knows(&token) {
        return Ok(());
    }
    Err(ApiError::new(401, "Invalid authentication token."))
}

fn parse_json_body(body: &[u8]) -> Result<Value, ApiError> {
    serde_json::from_slice(body).map_err(|_| ApiError::new(400, "Invalid JSON request body."))
}

async fn handle_http(server: Arc<Server>, req: HttpRequest) -> HttpResponse {
    if req.method == "OPTIONS" {
        return HttpResponse {
            status: 204,
            content_type: "text/plain; charset=utf-8",
            body: Vec::new(),
            extra_headers: Vec::new(),
        };
    }

    let origin = request_origin(&server.config, &req.headers);
    let path = req.path.as_str();
    let method = req.method.as_str();

    match (method, path) {
        ("GET", "/health") => HttpResponse::json(
            200,
            json!({
                "ok": true,
                "version": env!("CARGO_PKG_VERSION"),
                "configured": server.org.is_configured(),
            }),
        ),
        ("GET", "/") => {
            if server.org.setup_allowed() && !server.org.is_configured() {
                HttpResponse::redirect("/setup")
            } else {
                HttpResponse::redirect("/admin")
            }
        }
        ("GET", "/setup") => {
            if !server.org.setup_allowed() {
                return HttpResponse::redirect("/admin");
            }
            let snap = server.org.snapshot();
            let default_url = if snap.public_url.is_empty() { origin } else { snap.public_url };
            HttpResponse::html(200, render_setup_html(&default_url))
        }
        ("GET", "/api/setup/status") => {
            let snap = server.org.snapshot();
            HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "configured": snap.configured,
                    "setup_required": server.org.setup_allowed(),
                    "hosting_mode": snap.hosting_mode,
                    "public_url": snap.public_url,
                    "callback_url": snap.callback_url(Some(&origin)),
                    "github_callback_url": snap.github_callback_url(Some(&origin)),
                }),
            )
        }
        ("POST", "/api/setup") => {
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            let pk = &body["provider_keys"];
            let sub = SetupSubmission {
                hosting_mode: body["hosting_mode"].as_str().unwrap_or("docker").to_string(),
                public_url: body["public_url"].as_str().unwrap_or(&origin).to_string(),
                org_name: body["org_name"].as_str().unwrap_or("Vouy Organization").to_string(),
                admin_email: body["admin_email"].as_str().unwrap_or_default().to_string(),
                admin_name: body["admin_name"].as_str().unwrap_or_default().to_string(),
                open_join: body["open_join"].as_bool().unwrap_or(false),
                google_client_id: body["google_client_id"].as_str().unwrap_or_default().to_string(),
                google_client_secret: body["google_client_secret"].as_str().unwrap_or_default().to_string(),
                github_client_id: body["github_client_id"].as_str().unwrap_or_default().to_string(),
                github_client_secret: body["github_client_secret"].as_str().unwrap_or_default().to_string(),
                provider_keys: ProviderKeys {
                    anthropic: pk["anthropic"].as_str().unwrap_or_default().to_string(),
                    openai: pk["openai"].as_str().unwrap_or_default().to_string(),
                    gemini: pk["gemini"].as_str().unwrap_or_default().to_string(),
                    openrouter: pk["openrouter"].as_str().unwrap_or_default().to_string(),
                    deepseek: pk["deepseek"].as_str().unwrap_or_default().to_string(),
                    xai: pk["xai"].as_str().unwrap_or_default().to_string(),
                    groq: pk["groq"].as_str().unwrap_or_default().to_string(),
                    mistral: pk["mistral"].as_str().unwrap_or_default().to_string(),
                    together: pk["together"].as_str().unwrap_or_default().to_string(),
                    fireworks: pk["fireworks"].as_str().unwrap_or_default().to_string(),
                    perplexity: pk["perplexity"].as_str().unwrap_or_default().to_string(),
                    ollama: pk["ollama"].as_str().unwrap_or_default().to_string(),
                },
            };
            match server.org.apply_setup(sub, false) {
                Ok((token, broadcast)) => {
                    let _ = server.org_tx.send(broadcast.clone());
                    let connect_link = link(&server.config, &server.gate).unwrap_or_default();
                    let snap = server.org.snapshot();
                    let admin_base = if snap.public_url.is_empty() { origin.clone() } else { snap.public_url.clone() };
                    let cookie = session_cookie_header(&server.config, &req.headers, &token, org::SESSION_TTL_SECS);
                    HttpResponse::json(
                        200,
                        json!({
                            "ok": true,
                            "token": token,
                            "admin_url": format!("{admin_base}/admin"),
                            "connect_link": connect_link,
                            "org": broadcast.org,
                        }),
                    )
                    .with_header("Set-Cookie", cookie)
                }
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("GET", "/auth/google") => {
            let snap = server.org.snapshot();
            if !snap.google_oauth.is_configured() {
                let wants_json = req
                    .headers
                    .get("accept")
                    .is_some_and(|a| a.contains("application/json"));
                let msg = "Google OAuth is not configured on this server yet. Set GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET in /admin or setup.";
                return if wants_json {
                    HttpResponse::json(503, json!({"ok": false, "error": msg}))
                } else {
                    HttpResponse::html(503, render_error_html("Google OAuth Not Configured", msg))
                };
            }
            let q = parse_query(&req.query);
            let next = q.get("next").map(String::as_str);
            let client = q.get("client").map(String::as_str);
            match server.org.create_oauth_state(next, client) {
                Ok((state, nonce)) => {
                    let cb = snap.callback_url(Some(&origin));
                    let redirect = google_auth_url(&snap.google_oauth.effective_client_id(), &cb, &state);
                    let cookie = oauth_nonce_cookie_header(&server.config, &req.headers, &nonce, org::OAUTH_STATE_TTL_SECS);
                    HttpResponse::redirect(&redirect).with_header("Set-Cookie", cookie)
                }
                Err(e) => HttpResponse::html(e.status, render_error_html("Sign-In Error", &e.message)),
            }
        }
        ("GET", "/auth/google/callback") => {
            let q = parse_query(&req.query);
            if let Some(err) = q.get("error") {
                return HttpResponse::html(400, render_error_html("Google Sign-In Cancelled", err));
            }
            let Some(code) = q.get("code").filter(|c| !c.is_empty()) else {
                return HttpResponse::html(400, render_error_html("Missing Code", "Google did not return an authorization code."));
            };
            let Some(state) = q.get("state").filter(|s| !s.is_empty()) else {
                return HttpResponse::html(400, render_error_html("Missing State", "Missing OAuth CSRF state parameter."));
            };
            let cookie_nonce = cookie_value(&req.headers, "vouy_oauth_nonce");
            let claims = match server.org.verify_oauth_state(state, cookie_nonce.as_deref()) {
                Ok(c) => c,
                Err(e) => return HttpResponse::html(e.status, render_error_html("Invalid OAuth State", &e.message)),
            };
            let snap = server.org.snapshot();
            if !snap.google_oauth.is_configured() {
                return HttpResponse::html(503, render_error_html("OAuth Not Configured", "Google OAuth credentials are missing."));
            }
            let cb = snap.callback_url(Some(&origin));
            let (email, name, picture) = match exchange_google_code(
                code,
                &snap.google_oauth.effective_client_id(),
                &snap.google_oauth.effective_client_secret(),
                &cb,
            )
            .await
            {
                Ok(v) => v,
                Err(e) => return HttpResponse::html(e.status, render_error_html("Google Sign-In Failed", &e.message)),
            };
            let (user, token, opt_broadcast) = match server.org.resolve_google_login(&email, &name, (!picture.is_empty()).then_some(picture.as_str())) {
                Ok(v) => v,
                Err(e) => return HttpResponse::html(e.status, render_error_html("Access Denied", &e.message)),
            };
            if let Some(b) = opt_broadcast {
                let _ = server.org_tx.send(b);
            }
            let clear_nonce = oauth_nonce_cookie_header(&server.config, &req.headers, "", 0);
            let set_session = session_cookie_header(&server.config, &req.headers, &token, org::SESSION_TTL_SECS);
            if claims.client == "desktop" {
                if claims.next.starts_with("http://127.0.0.1:") || claims.next.starts_with("http://localhost:") {
                    let sep = if claims.next.contains('?') { '&' } else { '?' };
                    let target = format!("{}{}token={}", claims.next, sep, url_encode(&token));
                    HttpResponse::redirect(&target)
                        .with_header("Set-Cookie", clear_nonce)
                        .with_header("Set-Cookie", set_session)
                } else {
                    HttpResponse::html(200, render_desktop_token_html(&user.email, &snap.name, &token))
                        .with_header("Set-Cookie", clear_nonce)
                        .with_header("Set-Cookie", set_session)
                }
            } else {
                let target = if claims.next.starts_with("http://")
                    || claims.next.starts_with("https://")
                    || claims.next.starts_with("/beta")
                {
                    format!("{}#token={}", claims.next, url_encode(&token))
                } else {
                    claims.next
                };
                HttpResponse::redirect(&target)
                    .with_header("Set-Cookie", clear_nonce)
                    .with_header("Set-Cookie", set_session)
            }
        }
        ("GET", "/auth/github") => {
            let snap = server.org.snapshot();
            if !snap.github_oauth.is_configured() {
                let wants_json = req
                    .headers
                    .get("accept")
                    .is_some_and(|a| a.contains("application/json"));
                let msg = "GitHub OAuth is not configured on this server yet. Set GITHUB_CLIENT_ID and GITHUB_CLIENT_SECRET in /admin or setup.";
                return if wants_json {
                    HttpResponse::json(503, json!({"ok": false, "error": msg}))
                } else {
                    HttpResponse::html(503, render_error_html("GitHub OAuth Not Configured", msg))
                };
            }
            let q = parse_query(&req.query);
            let next = q.get("next").map(String::as_str);
            let client = q.get("client").map(String::as_str);
            match server.org.create_oauth_state(next, client) {
                Ok((state, nonce)) => {
                    let cb = snap.github_callback_url(Some(&origin));
                    let redirect = github_auth_url(&snap.github_oauth.effective_client_id(), &cb, &state);
                    let cookie = oauth_nonce_cookie_header(&server.config, &req.headers, &nonce, org::OAUTH_STATE_TTL_SECS);
                    HttpResponse::redirect(&redirect).with_header("Set-Cookie", cookie)
                }
                Err(e) => HttpResponse::html(e.status, render_error_html("Sign-In Error", &e.message)),
            }
        }
        ("GET", "/auth/github/callback") => {
            let q = parse_query(&req.query);
            if let Some(err) = q.get("error") {
                return HttpResponse::html(400, render_error_html("GitHub Sign-In Cancelled", err));
            }
            let Some(code) = q.get("code").filter(|c| !c.is_empty()) else {
                return HttpResponse::html(400, render_error_html("Missing Code", "GitHub did not return an authorization code."));
            };
            let Some(state) = q.get("state").filter(|s| !s.is_empty()) else {
                return HttpResponse::html(400, render_error_html("Missing State", "Missing OAuth CSRF state parameter."));
            };
            let cookie_nonce = cookie_value(&req.headers, "vouy_oauth_nonce");
            let claims = match server.org.verify_oauth_state(state, cookie_nonce.as_deref()) {
                Ok(c) => c,
                Err(e) => return HttpResponse::html(e.status, render_error_html("Invalid OAuth State", &e.message)),
            };
            let snap = server.org.snapshot();
            if !snap.github_oauth.is_configured() {
                return HttpResponse::html(503, render_error_html("OAuth Not Configured", "GitHub OAuth credentials are missing."));
            }
            let cb = snap.github_callback_url(Some(&origin));
            let (email, name, gh_login, gh_access_token, gh_avatar_url) = match exchange_github_code(
                code,
                &snap.github_oauth.effective_client_id(),
                &snap.github_oauth.effective_client_secret(),
                &cb,
            )
            .await
            {
                Ok(v) => v,
                Err(e) => return HttpResponse::html(e.status, render_error_html("GitHub Sign-In Failed", &e.message)),
            };
            let (user, token, opt_broadcast) = match server.org.resolve_oauth_login(&email, &name, (!gh_avatar_url.is_empty()).then_some(gh_avatar_url.as_str())) {
                Ok(v) => v,
                Err(e) => return HttpResponse::html(e.status, render_error_html("Access Denied", &e.message)),
            };
            // Save the user's personal GitHub OAuth access token & login so their repos work immediately.
            let _ = server
                .org
                .set_member_github(&user.id, Some(&gh_access_token), Some(&gh_login));
            if let Some(b) = opt_broadcast {
                let _ = server.org_tx.send(b);
            }
            let clear_nonce = oauth_nonce_cookie_header(&server.config, &req.headers, "", 0);
            let set_session = session_cookie_header(&server.config, &req.headers, &token, org::SESSION_TTL_SECS);
            if claims.client == "desktop" {
                if claims.next.starts_with("http://127.0.0.1:") || claims.next.starts_with("http://localhost:") {
                    let sep = if claims.next.contains('?') { '&' } else { '?' };
                    let target = format!("{}{}token={}", claims.next, sep, url_encode(&token));
                    HttpResponse::redirect(&target)
                        .with_header("Set-Cookie", clear_nonce)
                        .with_header("Set-Cookie", set_session)
                } else {
                    HttpResponse::html(200, render_desktop_token_html(&user.email, &snap.name, &token))
                        .with_header("Set-Cookie", clear_nonce)
                        .with_header("Set-Cookie", set_session)
                }
            } else {
                let target = if claims.next.starts_with("http://")
                    || claims.next.starts_with("https://")
                    || claims.next.starts_with("/beta")
                {
                    format!("{}#token={}", claims.next, url_encode(&token))
                } else {
                    claims.next
                };
                HttpResponse::redirect(&target)
                    .with_header("Set-Cookie", clear_nonce)
                    .with_header("Set-Cookie", set_session)
            }
        }
        ("POST", "/auth/logout") => {
            let clear = session_cookie_header(&server.config, &req.headers, "", 0);
            HttpResponse::json(200, json!({"ok": true})).with_header("Set-Cookie", clear)
        }
        ("GET", "/api/me") => {
            let Some((token, _)) = extract_bearer_or_cookie(&req.headers, &req.query, true) else {
                return HttpResponse::json(401, json!({"ok": false, "error": "Not authenticated."}));
            };
            let snap = server.org.snapshot();
            if token.starts_with("vs1.") {
                match server.org.verify_session_token(&token) {
                    Ok(user) => HttpResponse::json(
                        200,
                        json!({
                            "ok": true,
                            "user": user.to_json(),
                            "org": snap.public_summary_json(),
                        }),
                    ),
                    Err(e) => HttpResponse::from_api_err(e),
                }
            } else if server.gate.knows(&token) {
                let dev_name = server.gate.device_name(&token).unwrap_or_else(|| "Vouy app".into());
                HttpResponse::json(
                    200,
                    json!({
                        "ok": true,
                        "user": {
                            "id": "device",
                            "email": "",
                            "name": dev_name,
                            "role": "member",
                            "enabled": true,
                            "avatar_url": "",
                            "daily_token_limit": null,
                            "daily_message_limit": null,
                            "allowed_models": [],
                            "github_connected": false,
                            "github_login": "",
                        },
                        "org": snap.public_summary_json(),
                    }),
                )
            } else {
                HttpResponse::json(401, json!({"ok": false, "error": "Invalid token."}))
            }
        }
        ("POST", "/api/me/github") => {
            let Some((token, via_cookie)) = extract_bearer_or_cookie(&req.headers, &req.query, false) else {
                return HttpResponse::json(401, json!({"ok": false, "error": "Authentication required."}));
            };
            if let Err(e) = check_cookie_csrf(&server, &req, via_cookie) {
                return HttpResponse::from_api_err(e);
            }
            let user = match server.org.verify_session_token(&token) {
                Ok(u) => u,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            if body["disconnect"].as_bool() == Some(true) {
                return match server.org.set_member_github(&user.id, None, None) {
                    Ok((connected, login, broadcast)) => {
                        let _ = server.org_tx.send(broadcast);
                        HttpResponse::json(200, json!({"ok": true, "github_connected": connected, "github_login": login}))
                    }
                    Err(e) => HttpResponse::from_api_err(e),
                };
            }
            let gh_tok = body["github_token"].as_str().unwrap_or_default().trim();
            if gh_tok.is_empty() {
                return HttpResponse::from_api_err(ApiError::new(
                    400,
                    "Provide a github_token or set disconnect: true.",
                ));
            }
            let provided_login = body["github_login"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let resolved_login = match provided_login {
                Some(l) => l,
                None => git::fetch_github_login(gh_tok).await.unwrap_or_default(),
            };
            match server
                .org
                .set_member_github(&user.id, Some(gh_tok), Some(&resolved_login))
            {
                Ok((connected, login, broadcast)) => {
                    let _ = server.org_tx.send(broadcast);
                    HttpResponse::json(
                        200,
                        json!({"ok": true, "github_connected": connected, "github_login": login}),
                    )
                }
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("POST", "/api/me/avatar") => {
            let Some((token, via_cookie)) = extract_bearer_or_cookie(&req.headers, &req.query, false) else {
                return HttpResponse::json(401, json!({"ok": false, "error": "Authentication required."}));
            };
            if let Err(e) = check_cookie_csrf(&server, &req, via_cookie) {
                return HttpResponse::from_api_err(e);
            }
            let user = match server.org.verify_session_token(&token) {
                Ok(u) => u,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            let data_url = body["data_url"].as_str().unwrap_or_default();
            match server.org.save_member_avatar(&user.id, data_url) {
                Ok((avatar_url, broadcast)) => {
                    let _ = server.org_tx.send(broadcast);
                    HttpResponse::json(200, json!({"ok": true, "avatar_url": avatar_url}))
                }
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("GET", p) if p.starts_with("/api/avatars/") => {
            let file = org::url_decode(&p["/api/avatars/".len()..]);
            match server.org.read_avatar_file(&file) {
                Ok((bytes, content_type)) => HttpResponse {
                    status: 200,
                    content_type,
                    body: bytes,
                    extra_headers: Vec::new(),
                },
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("GET", "/admin") => {
            if !server.org.is_configured() && server.org.setup_allowed() {
                return HttpResponse::redirect("/setup");
            }
            HttpResponse::html(200, render_admin_html().to_string())
        }
        ("GET", "/api/admin/state") => {
            if let Err(e) = require_admin(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let devices = server.gate.devices().into_iter().map(|(_, n)| n).collect();
            let ws_count = server.active_ws.load(Ordering::Relaxed);
            HttpResponse::json(200, server.org.admin_state_json(ws_count, devices, Some(&origin)))
        }
        ("POST", "/api/admin/members") => {
            if let Err(e) = require_admin(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            let email = body["email"].as_str().unwrap_or_default();
            let name = body["name"].as_str();
            let role = body["role"].as_str();
            match server.org.add_member(email, name, role) {
                Ok((member, broadcast)) => {
                    let _ = server.org_tx.send(broadcast.clone());
                    HttpResponse::json(
                        201,
                        json!({"ok": true, "member": member.to_json(), "org": broadcast.org}),
                    )
                }
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("PATCH", p) if p.starts_with("/api/admin/members/") => {
            if let Err(e) = require_admin(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let id = org::url_decode(&p["/api/admin/members/".len()..]);
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            match server.org.patch_member(&id, &body) {
                Ok((member, broadcast)) => {
                    let _ = server.org_tx.send(broadcast.clone());
                    HttpResponse::json(
                        200,
                        json!({"ok": true, "member": member.to_json(), "org": broadcast.org}),
                    )
                }
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("DELETE", p) if p.starts_with("/api/admin/members/") => {
            if let Err(e) = require_admin(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let id = org::url_decode(&p["/api/admin/members/".len()..]);
            match server.org.delete_member(&id) {
                Ok((removed_email, broadcast)) => {
                    let _ = server.org_tx.send(broadcast.clone());
                    HttpResponse::json(
                        200,
                        json!({"ok": true, "removed_email": removed_email, "org": broadcast.org}),
                    )
                }
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("PATCH", "/api/admin/settings") => {
            if let Err(e) = require_admin(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            match server.org.update_settings(&body) {
                Ok(broadcast) => {
                    let _ = server.org_tx.send(broadcast.clone());
                    HttpResponse::json(200, json!({"ok": true, "org": broadcast.org}))
                }
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("GET", "/api/admin/env") => {
            if let Err(e) = require_admin(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let snap = server.org.snapshot();
            HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "env_text": org::build_secrets_env(&snap),
                    "allowed_origins": snap.allowed_origins,
                    "env_overrides": snap.env_overrides,
                    "public_url": snap.public_url,
                    "hosting_mode": snap.hosting_mode,
                }),
            )
        }
        ("POST", "/api/admin/link") => {
            if let Err(e) = require_admin(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            match link(&server.config, &server.gate) {
                Ok(url) => HttpResponse::json(200, json!({"ok": true, "link": url})),
                Err(e) => HttpResponse::json(500, json!({"ok": false, "error": e})),
            }
        }
        ("GET", "/api/git/repos") => {
            if let Err(e) = require_auth(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let snap = server.org.snapshot();
            let user_has_gh = current_org_user(&server, &req)
                .and_then(|u| server.org.member_github_token(&u.id))
                .is_some();
            let repos = git::list_work_repos(&server.config).await;
            HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "git_connected": user_has_gh || snap.git.is_configured(),
                    "repos": repos.iter().map(git::WorkRepo::to_json).collect::<Vec<_>>(),
                }),
            )
        }
        ("GET", "/api/git/github") => {
            if let Err(e) = require_auth(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let Some(tok) = resolve_git_token(&server, &req).await else {
                return HttpResponse::from_api_err(ApiError::new(
                    400,
                    "GitHub is not connected. Connect your GitHub account, configure a GitHub App, or add a token in Admin -> Git & GitHub.",
                ));
            };
            let q = parse_query(&req.query);
            match git::fetch_github_repos(&tok, q.get("q").map(String::as_str)).await {
                Ok(val) => HttpResponse::json(200, val),
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("POST", "/api/git/clone") => {
            if let Err(e) = require_auth(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            let raw_repo = body["repo"]
                .as_str()
                .or_else(|| body["url"].as_str())
                .unwrap_or_default();
            let custom_name = body["name"].as_str();
            let branch = body["branch"].as_str();
            let snap = server.org.snapshot();
            let tok = resolve_git_token(&server, &req).await;
            let git_name = snap.git.effective_user_name();
            let git_email = snap.git.effective_user_email();
            match git::clone_repo(
                &server.config,
                raw_repo,
                custom_name,
                branch,
                tok.as_deref(),
                &git_name,
                &git_email,
            )
            .await
            {
                Ok(repo) => HttpResponse::json(201, json!({"ok": true, "repo": repo.to_json()})),
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("POST", "/api/git/pull") => {
            if let Err(e) = require_auth(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            let name = body["name"].as_str().unwrap_or_default();
            let tok = resolve_git_token(&server, &req).await;
            match git::pull_repo(&server.config, name, tok.as_deref()).await {
                Ok((repo, output)) => {
                    HttpResponse::json(200, json!({"ok": true, "repo": repo.to_json(), "output": output}))
                }
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("POST", "/api/git/push") => {
            if let Err(e) = require_auth(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            let name = body["name"].as_str().unwrap_or_default();
            let branch = body["branch"].as_str();
            let tok = resolve_git_token(&server, &req).await;
            match git::push_repo(&server.config, name, branch, tok.as_deref()).await {
                Ok((repo, output)) => {
                    HttpResponse::json(200, json!({"ok": true, "repo": repo.to_json(), "output": output}))
                }
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("POST", "/api/git/checkout") => {
            if let Err(e) = require_auth(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let body = match parse_json_body(&req.body) {
                Ok(v) => v,
                Err(e) => return HttpResponse::from_api_err(e),
            };
            let name = body["name"].as_str().unwrap_or_default();
            let branch = body["branch"].as_str().unwrap_or_default();
            let create = body["create"].as_bool().unwrap_or(false);
            match git::checkout_branch(&server.config, name, branch, create).await {
                Ok(repo) => HttpResponse::json(200, json!({"ok": true, "repo": repo.to_json()})),
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        ("DELETE", p) if p.starts_with("/api/git/repos/") => {
            if let Err(e) = require_admin(&server, &req) {
                return HttpResponse::from_api_err(e);
            }
            let name = org::url_decode(&p["/api/git/repos/".len()..]);
            match git::delete_repo(&server.config, &name).await {
                Ok(removed) => HttpResponse::json(200, json!({"ok": true, "removed": removed})),
                Err(e) => HttpResponse::from_api_err(e),
            }
        }
        _ => HttpResponse::json(404, json!({"ok": false, "error": "Not found."})),
    }
}

#[derive(Clone)]
enum WsIdentity {
    GateKey(String),
    OrgUser(AuthenticatedUser),
}

impl WsIdentity {
    fn email(&self) -> Option<&str> {
        match self {
            Self::GateKey(_) => None,
            Self::OrgUser(u) => Some(&u.email),
        }
    }

    fn is_revoked_by(&self, server: &Server, broadcast: &OrgBroadcast) -> bool {
        match self {
            Self::GateKey(k) => !server.gate.knows(k),
            Self::OrgUser(u) => {
                if broadcast.revoked_emails.iter().any(|e| e.eq_ignore_ascii_case(&u.email)) {
                    return true;
                }
                let snap = server.org.snapshot();
                !snap.members.iter().any(|m| m.id == u.id && m.enabled)
            }
        }
    }

    fn still_valid(&self, server: &Server) -> bool {
        match self {
            Self::GateKey(k) => server.gate.knows(k),
            Self::OrgUser(u) => server
                .org
                .snapshot()
                .members
                .iter()
                .any(|m| m.id == u.id && m.enabled),
        }
    }
}

fn authenticate_ws_credential(server: &Server, cred: &str) -> Result<WsIdentity, String> {
    let cred = cred.trim();
    if cred.is_empty() {
        return Err("Missing authentication token.".into());
    }
    if cred.starts_with("vs1.") {
        let user = server.org.verify_session_token(cred).map_err(|e| e.message)?;
        Ok(WsIdentity::OrgUser(user))
    } else if server.gate.knows(cred) {
        Ok(WsIdentity::GateKey(cred.to_string()))
    } else {
        Err("This server doesn't know your app. Connect again with a new link or sign in with Google.".into())
    }
}

async fn handle_ws<S: AsyncRead + AsyncWrite + Unpin>(
    server: Arc<Server>,
    stream: S,
    from: SocketAddr,
    path: String,
    query: String,
    headers: HashMap<String, String>,
) {
    let limits = WebSocketConfig::default().max_message_size(Some(MESSAGE)).max_frame_size(Some(MESSAGE));
    let Ok(Ok(mut ws)) = timeout(HELLO, tokio_tungstenite::accept_async_with_config(stream, Some(limits))).await else {
        return;
    };
    let _ws_guard = WsCounterGuard::new(server.clone());

    // Dedicated realtime org-sync WebSocket endpoint (`/ws`).
    if path == "/ws" {
        let identity = if let Some((tok, _)) = extract_bearer_or_cookie(&headers, &query, true) {
            authenticate_ws_credential(&server, &tok)
        } else {
            let Ok(Some(Ok(Message::Text(first)))) = timeout(HELLO, ws.next()).await else {
                return;
            };
            let ask: Value = serde_json::from_str(&first).unwrap_or_default();
            let tok = ask["token"]
                .as_str()
                .or_else(|| ask["key"].as_str())
                .unwrap_or_default();
            authenticate_ws_credential(&server, tok)
        };
        match identity {
            Ok(id) => org_subscribe_loop(server, &mut ws, id).await,
            Err(e) => {
                let _ = ws.send(Message::text(json!({"type": "error", "ok": false, "error": e}).to_string())).await;
                let _ = ws.close(Some(CloseFrame { code: CloseCode::Policy, reason: "Unauthorized".into() })).await;
            }
        }
        return;
    }

    // Standard Vouy protocol on `/` (100% backward compatible with `smoke.ts` and desktop app).
    let Ok(Some(Ok(Message::Text(first)))) = timeout(HELLO, ws.next()).await else { return };
    let ask: Value = serde_json::from_str(&first).unwrap_or_default();
    let word = |k: &str| ask[k].as_str().unwrap_or_default();
    let cred: String = {
        let tok = word("token");
        if !tok.is_empty() {
            tok.to_string()
        } else {
            let k = word("key");
            if !k.is_empty() {
                k.to_string()
            } else {
                extract_bearer_or_cookie(&headers, &query, true)
                    .map(|(t, _)| t)
                    .unwrap_or_default()
            }
        }
    };
    let action = word("do");

    if action == "pair" {
        let answer = server.gate.pair(word("code"), word("name")).map(|key| {
            println!("Connected: {}", word("name").chars().filter(|c| !c.is_control()).take(60).collect::<String>());
            json!({"key": key})
        });
        let _ = ws.send(said(answer)).await;
        let _ = ws.close(None).await;
        return;
    }

    let identity = match authenticate_ws_credential(&server, &cred) {
        Ok(id) => id,
        Err(e) => {
            println!("Refused {}", from.ip());
            let _ = ws.send(said(Err(e))).await;
            let _ = ws.close(None).await;
            return;
        }
    };

    if action == "org_subscribe" {
        org_subscribe_loop(server, &mut ws, identity).await;
        return;
    }

    let answer = match action {
        "folders" => Ok(folders(&server.config.work)),
        "new_folder" => new_folder(&server.config, word("name")).await,
        "engine" => {
            if matches!(identity, WsIdentity::OrgUser(_)) && !server.org.snapshot().features.allow_desktop_app {
                Err("Desktop App access is disabled by your organization admin.".into())
            } else {
                match engine(server.clone(), &mut ws, &identity).await {
                    Ok(()) => return,
                    Err(e) => Err(e),
                }
            }
        }
        _ => Err("This server is older or newer than your app. Update both.".into()),
    };
    let _ = ws.send(said(answer)).await;
    let _ = ws.close(None).await;
}

async fn org_subscribe_loop<S: AsyncRead + AsyncWrite + Unpin>(
    server: Arc<Server>,
    ws: &mut WebSocketStream<S>,
    identity: WsIdentity,
) {
    let mut rx = server.org_tx.subscribe();
    let snap = server.org.snapshot();
    let user_val = match &identity {
        WsIdentity::OrgUser(u) => u.to_json(),
        WsIdentity::GateKey(_) => Value::Null,
    };
    let init_msg = json!({
        "type": "org_update",
        "org": snap.public_summary_json(),
        "user": user_val,
        "revoked_emails": [],
        "active_ws_clients": server.active_ws.load(Ordering::Relaxed),
    });
    if ws.send(Message::text(init_msg.to_string())).await.is_err() {
        return;
    }

    let mut heard = Instant::now();
    let mut ping = tokio::time::interval_at(Instant::now() + PING, PING);
    loop {
        tokio::select! {
            got = ws.next() => match got {
                Some(Ok(Message::Text(txt))) => {
                    heard = Instant::now();
                    if let Ok(v) = serde_json::from_str::<Value>(&txt)
                        && v["type"].as_str() == Some("ping")
                    {
                        let _ = ws.send(Message::text(json!({"type": "pong"}).to_string())).await;
                    }
                }
                Some(Ok(Message::Ping(p))) => {
                    heard = Instant::now();
                    if ws.send(Message::Pong(p)).await.is_err() { break; }
                }
                Some(Ok(Message::Pong(_))) => {
                    heard = Instant::now();
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => heard = Instant::now(),
            },
            ev = rx.recv() => match ev {
                Ok(broadcast) => {
                    if identity.is_revoked_by(&server, &broadcast) {
                        let _ = ws.send(Message::text(json!({
                            "type": "disabled",
                            "reason": "Account disabled or removed by organization admin.",
                            "revoked_emails": broadcast.revoked_emails,
                        }).to_string())).await;
                        let _ = ws.close(Some(CloseFrame {
                            code: CloseCode::Policy,
                            reason: "Account disabled".into(),
                        })).await;
                        break;
                    }
                    let count = server.active_ws.load(Ordering::Relaxed);
                    let payload = broadcast.to_ws_json(count).to_string();
                    if ws.send(Message::text(payload)).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    if !identity.still_valid(&server) {
                        let _ = ws.send(Message::text(json!({
                            "type": "disabled",
                            "reason": "Account disabled or removed by organization admin.",
                            "revoked_emails": identity.email().map(|e| vec![e]).unwrap_or_default(),
                        }).to_string())).await;
                        let _ = ws.close(Some(CloseFrame {
                            code: CloseCode::Policy,
                            reason: "Account disabled".into(),
                        })).await;
                        break;
                    }
                    let b = OrgBroadcast {
                        org: server.org.snapshot().public_summary_json(),
                        revoked_emails: Vec::new(),
                    };
                    let count = server.active_ws.load(Ordering::Relaxed);
                    if ws.send(Message::text(b.to_ws_json(count).to_string())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            _ = ping.tick() => {
                if !identity.still_valid(&server) {
                    let _ = ws.close(Some(CloseFrame { code: CloseCode::Policy, reason: "Revoked".into() })).await;
                    break;
                }
                if heard.elapsed() >= SILENT || ws.send(Message::Ping(Bytes::new())).await.is_err() {
                    break;
                }
            }
        }
    }
}

fn said(answer: Result<Value, String>) -> Message {
    let v = match answer {
        Ok(mut v) => { v["ok"] = json!(true); v }
        Err(e) => json!({"ok": false, "error": e}),
    };
    Message::text(v.to_string())
}

fn folders(work: &Path) -> Value {
    let mut names: Vec<String> = std::fs::read_dir(work).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && n != "lost+found")
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    json!({"work": work, "folders": names})
}

async fn new_folder(config: &Config, name: &str) -> Result<Value, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 100 || name.starts_with(['.', '-']) || name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return Err("Pick a name without slashes.".into());
    }
    let path = config.work.join(name);
    config.as_engine_user(&["mkdir", &path.to_string_lossy()]).await?;
    Ok(json!({"path": path}))
}

/// What is known about the messages that went by.
#[derive(Default)]
struct Seen {
    /// Turns the engine still works on: the request's id and its task.
    turns: HashMap<String, String>,
}

impl Seen {
    /// What to answer at once instead of asking the engine.
    fn heard_app(&mut self, line: &str, alone: &Mutex<HashSet<String>>) -> Option<Value> {
        let v: Value = serde_json::from_str(line).ok()?;
        let task = v["params"]["sessionId"].as_str().unwrap_or_default();
        match v["method"].as_str()? {
            "session/prompt" => {
                self.turns.insert(v["id"].to_string(), task.to_string());
                None
            }
            "session/load" | "session/resume" if alone.lock().ok().is_some_and(|g| g.contains(task)) => Some(json!({
                "jsonrpc": "2.0", "id": v["id"],
                "error": {"code": -32000, "message": "Your server is still working on this task. Open it again in a moment"}
            })),
            _ => None,
        }
    }

    /// The answer for an engine that asks something while no app is there.
    fn heard_engine(&mut self, line: &str) -> Option<Value> {
        let v: Value = serde_json::from_str(line).ok()?;
        let id = v.get("id").filter(|i| !i.is_null())?;
        match v["method"].as_str() {
            None => { self.turns.remove(&id.to_string()); None }
            Some("session/request_permission") => Some(json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": {"outcome": "cancelled"}}})),
            Some(_) => Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "No app is connected"}})),
        }
    }
}

async fn engine<S: AsyncRead + AsyncWrite + Unpin>(
    server: Arc<Server>,
    ws: &mut WebSocketStream<S>,
    identity: &WsIdentity,
) -> Result<(), String> {
    let mut command = server.config.command(&server.config.engine);
    for (k, v) in server.org.effective_provider_env() {
        command.env(k, v);
    }
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.arg("acp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("The engine didn't start: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let mut lines = BufReader::new(child.stdout.take().ok_or("no stdout")?).split(b'\n');
    let mut stderr = child.stderr.take().ok_or("no stderr")?;
    let last_words = Arc::new(Mutex::new(Vec::<u8>::new()));
    let words = last_words.clone();
    tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = stderr.read(&mut buf).await {
            if let Ok(mut w) = words.lock() {
                w.extend_from_slice(&buf[..n]);
                let extra = w.len().saturating_sub(4000);
                w.drain(..extra);
            }
        }
    });
    let mut seen = Seen::default();
    let mut org_rx = server.org_tx.subscribe();
    let mut here = ws.send(said(Ok(json!({})))).await.is_ok();
    let mut heard = Instant::now();
    let mut ping = tokio::time::interval_at(Instant::now() + PING, PING);
    let mut ended = false;
    while here {
        tokio::select! {
            got = ws.next() => match got {
                Some(Ok(Message::Text(line))) => {
                    heard = Instant::now();
                    if let Some(answer) = seen.heard_app(&line, &server.alone) {
                        here = ws.send(Message::text(answer.to_string())).await.is_ok();
                    } else if stdin.write_all(line.trim_end().as_bytes()).await.is_err() || stdin.write_all(b"\n").await.is_err() {
                        ended = true;
                        break;
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => here = false,
                Some(Ok(_)) => heard = Instant::now(),
            },
            line = lines.next_segment() => match line {
                Ok(Some(line)) => {
                    let text = String::from_utf8_lossy(&line);
                    seen.heard_engine(&text);
                    here = matches!(timeout(SILENT, ws.send(Message::text(text.into_owned()))).await, Ok(Ok(())));
                }
                _ => { ended = true; break }
            },
            ev = org_rx.recv() => if let Ok(broadcast) = ev {
                let desktop_blocked = matches!(identity, WsIdentity::OrgUser(_))
                    && !server.org.snapshot().features.allow_desktop_app;
                if identity.is_revoked_by(&server, &broadcast) || desktop_blocked {
                    let reason = if desktop_blocked {
                        "Desktop App access disabled by organization admin."
                    } else {
                        "Account disabled or removed by organization admin."
                    };
                    let _ = ws.send(Message::text(json!({
                        "type": "disabled",
                        "reason": reason,
                        "org": broadcast.org,
                        "revoked_emails": broadcast.revoked_emails,
                    }).to_string())).await;
                    let _ = ws.close(Some(CloseFrame { code: CloseCode::Policy, reason: reason.into() })).await;
                    seen.turns.clear();
                    break;
                }
                let count = server.active_ws.load(Ordering::Relaxed);
                let _ = ws.send(Message::text(broadcast.to_ws_json(count).to_string())).await;
            },
            _ = ping.tick() => {
                // A removed device or disabled member is cut off, even mid-task.
                if !identity.still_valid(&server) {
                    seen.turns.clear();
                    break;
                }
                here = heard.elapsed() < SILENT && ws.send(Message::Ping(Bytes::new())).await.is_ok();
            }
        }
    }
    if ended {
        let text = last_words.lock().map(|g| g.clone()).unwrap_or_default();
        let tail = String::from_utf8_lossy(&text).lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default().chars().take(40).collect::<String>();
        let _ = ws.close(Some(CloseFrame { code: CloseCode::Normal, reason: tail.into() })).await;
    } else if !here && !seen.turns.is_empty() {
        let tasks: Vec<String> = seen.turns.values().cloned().collect();
        if let Ok(mut g) = server.alone.lock() {
            g.extend(tasks.iter().cloned());
        }
        let _ = timeout(ALONE, async {
            while !seen.turns.is_empty() {
                let Ok(Some(line)) = lines.next_segment().await else { break };
                if let Some(answer) = seen.heard_engine(&String::from_utf8_lossy(&line))
                    && stdin.write_all(format!("{answer}\n").as_bytes()).await.is_err()
                {
                    break;
                }
            }
        })
        .await;
        close(child, stdin, lines).await;
        if let Ok(mut g) = server.alone.lock() {
            g.retain(|t| !tasks.contains(t));
        }
        return Ok(());
    } else {
        let _ = timeout(Duration::from_secs(2), ws.close(None)).await;
    }
    close(child, stdin, lines).await;
    Ok(())
}

/// Closing its input lets the engine save first.
async fn close(mut child: tokio::process::Child, stdin: tokio::process::ChildStdin, mut lines: tokio::io::Split<BufReader<tokio::process::ChildStdout>>) {
    drop(stdin);
    let saved = timeout(Duration::from_secs(10), async {
        while let Ok(Some(_)) = lines.next_segment().await {}
        child.wait().await
    })
    .await;
    if saved.is_err() {
        let _ = child.kill().await;
    }
}

const HELP: &str = "vouy-server          Run the server (interactive setup on first TTY run)
vouy-server setup    Run the interactive setup wizard (Docker / reverse-proxy / bare)
vouy-server link     Make a new link for the Vouy app
vouy-server admin-token
                     Print a signed admin session token
vouy-server devices  List the apps that can connect
vouy-server remove NAME
                     Cut an app off";

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let config = Config::read();
    let done = match args[..] {
        [] | ["serve"] => serve(config).await,
        ["setup"] | ["--setup"] => setup::run_wizard(&config.data, &config.listen, None).map(drop),
        ["init-engine"] => setup::init_engine(&config.home()),
        ["link"] => Gate::open(&config.data).and_then(|g| show_link(&config, &g)),
        ["admin-token"] => OrgStore::open(&config.data).and_then(|o| {
            o.mint_first_admin_token().map_err(|e| e.message).map(|(email, tok)| {
                println!("Admin ({email}) session token:\n\n  {tok}\n");
            })
        }),
        ["devices"] => Gate::open(&config.data).map(|g| g.devices().iter().for_each(|(_, name)| println!("{name}"))),
        ["remove", name] => Gate::open(&config.data).and_then(|g| match g.remove(name) {
            0 => Err(format!("No app is called {name}.")),
            n => { println!("Removed {n}. It is cut off within {} seconds.", PING.as_secs()); Ok(()) }
        }),
        ["health"] => TcpStream::connect(format!("127.0.0.1:{}", config.port())).await.map(drop).map_err(|e| e.to_string()),
        ["mkdir", path] => std::fs::create_dir(path).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { "There is a project with this name already.".into() } else { e.to_string() }),
        _ => { println!("{HELP}"); Ok(()) }
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn spawn_test_server(name: &str) -> (SocketAddr, Arc<Server>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vouy-srv-{name}-{}", org::random_token(8).unwrap()));
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let config = Config {
            listen: addr.to_string(),
            data: dir.clone(),
            work,
            engine: PathBuf::from("vouy"),
            user: None,
            host: Some(format!("127.0.0.1:{}", addr.port())),
            proxied: true,
        };
        let gate = Gate::open(&dir).unwrap();
        let org = OrgStore::open(&dir).unwrap();
        let (org_tx, _) = broadcast::channel(64);
        let server = Arc::new(Server {
            config,
            gate,
            org,
            org_tx,
            active_ws: AtomicUsize::new(0),
            alone: Mutex::default(),
        });
        let srv_clone = server.clone();
        tokio::spawn(async move {
            while let Ok((tcp, from)) = listener.accept().await {
                let s = srv_clone.clone();
                tokio::spawn(async move {
                    dispatch_connection(s, tcp, from).await;
                });
            }
        });
        (addr, server, dir)
    }

    async fn http_req(
        addr: SocketAddr,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (u16, String) {
        let mut s = TcpStream::connect(addr).await.unwrap();
        let body_bytes = body.map(|v| v.to_string().into_bytes()).unwrap_or_default();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
            addr.port(),
            body_bytes.len()
        );
        if let Some(t) = token {
            req.push_str(&format!("Authorization: Bearer {t}\r\n"));
        }
        req.push_str("\r\n");
        s.write_all(req.as_bytes()).await.unwrap();
        if !body_bytes.is_empty() {
            s.write_all(&body_bytes).await.unwrap();
        }
        let mut resp = Vec::new();
        s.read_to_end(&mut resp).await.unwrap();
        let text = String::from_utf8_lossy(&resp).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .unwrap_or(0);
        let body_str = text.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
        (status, body_str)
    }

    #[tokio::test]
    async fn full_setup_admin_10_seat_cap_and_realtime_ws_revocation() {
        let (addr, server, dir) = spawn_test_server("e2e").await;

        // 1. One-time web setup succeeds once and returns admin token.
        let (st, body) = http_req(
            addr,
            "POST",
            "/api/setup",
            None,
            Some(json!({
                "hosting_mode": "reverse-proxy",
                "public_url": format!("http://127.0.0.1:{}", addr.port()),
                "org_name": "Test Org",
                "admin_email": "boss@test.io",
                "admin_name": "Boss",
                "provider_keys": { "anthropic": "sk-ant-hidden-1234" }
            })),
        )
        .await;
        assert_eq!(st, 200);
        let setup_json: Value = serde_json::from_str(&body).unwrap();
        let admin_token = setup_json["token"].as_str().unwrap().to_string();

        // Second setup call blocked with 403.
        let (st2, _) = http_req(
            addr,
            "POST",
            "/api/setup",
            None,
            Some(json!({"admin_email": "attacker@evil.io"})),
        )
        .await;
        assert_eq!(st2, 403);

        // 2. Unauthenticated admin access -> 401.
        let (st, _) = http_req(addr, "GET", "/api/admin/state", None, None).await;
        assert_eq!(st, 401);

        // 3. Add a regular member -> member cannot call /api/admin/* (403).
        let (st, m_body) = http_req(
            addr,
            "POST",
            "/api/admin/members",
            Some(&admin_token),
            Some(json!({"email": "dev@test.io", "name": "Dev", "role": "member"})),
        )
        .await;
        assert_eq!(st, 201);
        let m_json: Value = serde_json::from_str(&m_body).unwrap();
        let dev_id = m_json["member"]["id"].as_str().unwrap().to_string();
        let dev_member = server.org.snapshot().members.into_iter().find(|m| m.id == dev_id).unwrap();
        let dev_token = server.org.mint_session_token(&dev_member).unwrap();

        let (st, _) = http_req(addr, "GET", "/api/admin/state", Some(&dev_token), None).await;
        assert_eq!(st, 403);

        // /api/me works for the member and includes org summary.
        let (st, me_body) = http_req(addr, "GET", "/api/me", Some(&dev_token), None).await;
        assert_eq!(st, 200);
        let me_json: Value = serde_json::from_str(&me_body).unwrap();
        assert_eq!(me_json["user"]["email"], json!("dev@test.io"));
        assert_eq!(me_json["org"]["max_seats"], json!(10));
        assert_eq!(me_json["org"]["seat_count"], json!(2));

        // 4. Connect member to realtime WS `/ws?token=...`.
        let ws_url = format!("ws://127.0.0.1:{}/ws?token={}", addr.port(), url_encode(&dev_token));
        let tcp = TcpStream::connect(addr).await.unwrap();
        let (mut ws, _) = tokio_tungstenite::client_async(&ws_url, tcp).await.unwrap();
        let first = ws.next().await.unwrap().unwrap().into_text().unwrap();
        let first_json: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(first_json["type"], json!("org_update"));
        assert_eq!(first_json["org"]["features"]["allow_terminal"], json!(true));

        // Admin toggles feature -> WS client receives realtime org_update immediately!
        let (st, _) = http_req(
            addr,
            "PATCH",
            "/api/admin/settings",
            Some(&admin_token),
            Some(json!({"features": {"allow_terminal": false}})),
        )
        .await;
        assert_eq!(st, 200);
        let update = timeout(Duration::from_secs(2), ws.next()).await.unwrap().unwrap().unwrap().into_text().unwrap();
        let update_json: Value = serde_json::from_str(&update).unwrap();
        assert_eq!(update_json["type"], json!("org_update"));
        assert_eq!(update_json["org"]["features"]["allow_terminal"], json!(false));

        // Admin disables member -> WS client receives `disabled` and is disconnected!
        let (st, _) = http_req(
            addr,
            "PATCH",
            &format!("/api/admin/members/{dev_id}"),
            Some(&admin_token),
            Some(json!({"enabled": false})),
        )
        .await;
        assert_eq!(st, 200);
        let kicked = timeout(Duration::from_secs(2), ws.next()).await.unwrap().unwrap().unwrap().into_text().unwrap();
        let kicked_json: Value = serde_json::from_str(&kicked).unwrap();
        assert_eq!(kicked_json["type"], json!("disabled"));
        let closed = timeout(Duration::from_secs(2), ws.next()).await.unwrap();
        assert!(matches!(closed, None | Some(Ok(Message::Close(_))) | Some(Err(_))));

        // 5. Fill remaining seats to 10/10, then 11th returns 403.
        for i in 3..=10 {
            let (st, _) = http_req(
                addr,
                "POST",
                "/api/admin/members",
                Some(&admin_token),
                Some(json!({"email": format!("m{i}@test.io")})),
            )
            .await;
            assert_eq!(st, 201);
        }
        let (st, over_body) = http_req(
            addr,
            "POST",
            "/api/admin/members",
            Some(&admin_token),
            Some(json!({"email": "m11@test.io"})),
        )
        .await;
        assert_eq!(st, 403);
        assert!(over_body.contains("10/10"));

        // 6. Admin state never leaks raw provider keys.
        let (st, state_body) = http_req(addr, "GET", "/api/admin/state", Some(&admin_token), None).await;
        assert_eq!(st, 200);
        assert!(!state_body.contains("sk-ant-hidden-1234"));

        // 7. Built-in /admin HTML page serves cleanly.
        let (st, admin_html) = http_req(addr, "GET", "/admin", None, None).await;
        assert_eq!(st, 200);
        assert!(admin_html.contains("#0A0A0A"));
        assert!(admin_html.contains("Vouy Server Admin"));

        // 8. Google & GitHub OAuth redirects generate signed CSRF state when configured.
        let (st, _) = http_req(
            addr,
            "PATCH",
            "/api/admin/settings",
            Some(&admin_token),
            Some(json!({
                "google_oauth": {"client_id": "cid-abc", "client_secret": "csec-xyz"},
                "github_oauth": {"client_id": "gh-cid-abc", "client_secret": "gh-csec-xyz"}
            })),
        )
        .await;
        assert_eq!(st, 200);
        let (st, _) = http_req(addr, "GET", "/auth/google?next=/beta", None, None).await;
        assert_eq!(st, 302);
        let (st, _) = http_req(addr, "GET", "/auth/github?next=/admin", None, None).await;
        assert_eq!(st, 302);

        // 8a. Admin env endpoint returns generated .env with allowed_origins & custom env_overrides.
        let (st, _) = http_req(
            addr,
            "PATCH",
            "/api/admin/settings",
            Some(&admin_token),
            Some(json!({
                "allowed_origins": "https://portal.test.io,https://team.test.io",
                "env_upsert": {"EXA_API_KEY": "exa-test-123"}
            })),
        )
        .await;
        assert_eq!(st, 200);
        let (st, env_body) = http_req(addr, "GET", "/api/admin/env", Some(&admin_token), None).await;
        assert_eq!(st, 200);
        let env_json: Value = serde_json::from_str(&env_body).unwrap();
        let env_text = env_json["env_text"].as_str().unwrap_or_default();
        assert!(env_text.contains("VOUY_ALLOWED_ORIGINS=https://portal.test.io,https://team.test.io"));
        assert!(env_text.contains("EXA_API_KEY=exa-test-123"));

        // 8b. Avatar upload + fetch + path traversal protection + per-member limits.
        let png_1x1 = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
        let (st, av_body) = http_req(
            addr,
            "POST",
            "/api/me/avatar",
            Some(&admin_token),
            Some(json!({"data_url": png_1x1})),
        )
        .await;
        assert_eq!(st, 200);
        let av_json: Value = serde_json::from_str(&av_body).unwrap();
        let av_url = av_json["avatar_url"].as_str().unwrap();
        let av_path = av_url.split('?').next().unwrap();
        let (st, _) = http_req(addr, "GET", av_path, None, None).await;
        assert_eq!(st, 200);
        let (st, _) = http_req(addr, "GET", "/api/avatars/..%2Forg.json", None, None).await;
        assert_eq!(st, 400);

        let (st, lim_body) = http_req(
            addr,
            "PATCH",
            &format!("/api/admin/members/{dev_id}"),
            Some(&admin_token),
            Some(json!({"daily_token_limit": 50000, "daily_message_limit": 25, "allowed_models": ["claude-sonnet-5-6"]})),
        )
        .await;
        assert_eq!(st, 200);
        let lim_json: Value = serde_json::from_str(&lim_body).unwrap();
        assert_eq!(lim_json["member"]["daily_token_limit"], json!(50000));
        assert_eq!(lim_json["member"]["daily_message_limit"], json!(25));

        // 8c. Per-user GitHub token via POST /api/me/github + redaction check.
        let (st, gh_body) = http_req(
            addr,
            "POST",
            "/api/me/github",
            Some(&admin_token),
            Some(json!({"github_token": "ghp_user_secret_1234", "github_login": "boss-gh"})),
        )
        .await;
        assert_eq!(st, 200);
        let gh_json: Value = serde_json::from_str(&gh_body).unwrap();
        assert_eq!(gh_json["github_connected"], json!(true));
        assert_eq!(gh_json["github_login"], json!("boss-gh"));
        let (st, me_body2) = http_req(addr, "GET", "/api/me", Some(&admin_token), None).await;
        assert_eq!(st, 200);
        assert!(!me_body2.contains("ghp_user_secret_1234"));
        assert!(me_body2.contains("boss-gh"));
        let (st, _) = http_req(
            addr,
            "POST",
            "/api/me/github",
            Some(&admin_token),
            Some(json!({"disconnect": true})),
        )
        .await;
        assert_eq!(st, 200);

        // 9. Backward compatibility: legacy `gate.rs` pair + folders over WS `/`.
        let code = server.gate.new_code().unwrap();
        let tcp1 = TcpStream::connect(addr).await.unwrap();
        let (mut pws, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{}/", addr.port()), tcp1).await.unwrap();
        pws.send(Message::text(json!({"do": "pair", "code": code, "name": "LegacyMac"}).to_string())).await.unwrap();
        let paired: Value = serde_json::from_str(&pws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
        assert_eq!(paired["ok"], json!(true));
        let key = paired["key"].as_str().unwrap().to_string();

        let tcp2 = TcpStream::connect(addr).await.unwrap();
        let (mut fws, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{}/", addr.port()), tcp2).await.unwrap();
        fws.send(Message::text(json!({"do": "folders", "key": key}).to_string())).await.unwrap();
        let fresp: Value = serde_json::from_str(&fws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
        assert_eq!(fresp["ok"], json!(true));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn cors_strictly_allowlists_origins_and_never_sends_allow_credentials() {
        assert!(allowed_cors_origin("https://vo.uy", "", &[]));
        assert!(allowed_cors_origin("http://localhost:3107", "", &[]));
        assert!(allowed_cors_origin("https://127.0.0.1:7332", "", &[]));
        assert!(allowed_cors_origin("https://vouy.acme.dev", "https://vouy.acme.dev/app", &[]));
        assert!(allowed_cors_origin("https://custom.acme.dev", "", &["https://custom.acme.dev".into()]));
        assert!(!allowed_cors_origin("https://evil.example", "https://vouy.acme.dev", &[]));
        assert!(!allowed_cors_origin("https://sub.vouy.acme.dev", "https://vouy.acme.dev", &[]));
        assert!(!allowed_cors_origin("http://localhost.evil.com", "", &[]));

        let prev_origins = std::env::var("VOUY_ALLOWED_ORIGINS").ok();
        // SAFETY: unit test restores previous env value after assertions.
        unsafe {
            std::env::set_var("VOUY_ALLOWED_ORIGINS", "https://app.example.com/");
        }
        assert!(allowed_cors_origin("https://app.example.com", "https://vouy.acme.dev", &[]));
        assert!(!allowed_cors_origin("https://app.example.com.evil.com", "https://vouy.acme.dev", &[]));
        unsafe {
            match prev_origins {
                Some(v) => std::env::set_var("VOUY_ALLOWED_ORIGINS", v),
                None => std::env::remove_var("VOUY_ALLOWED_ORIGINS"),
            }
        }

        let (addr, _server, dir) = spawn_test_server("cors").await;
        // Disallowed Origin receives NO Access-Control-Allow-Origin header.
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(
            format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: https://evil.example\r\n\r\n", addr.port())
                .as_bytes(),
        )
        .await
        .unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).await.unwrap();
        let resp_evil = String::from_utf8_lossy(&raw);
        assert!(!resp_evil.contains("Access-Control-Allow-Origin"));
        assert!(!resp_evil.contains("Access-Control-Allow-Credentials"));

        // Allowed Origin (https://vo.uy) gets Access-Control-Allow-Origin without Allow-Credentials.
        let mut s2 = TcpStream::connect(addr).await.unwrap();
        s2.write_all(
            format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: https://vo.uy\r\n\r\n", addr.port())
                .as_bytes(),
        )
        .await
        .unwrap();
        let mut raw2 = Vec::new();
        s2.read_to_end(&mut raw2).await.unwrap();
        let resp_ok = String::from_utf8_lossy(&raw2);
        assert!(resp_ok.contains("Access-Control-Allow-Origin: https://vo.uy\r\n"));
        assert!(!resp_ok.contains("Access-Control-Allow-Credentials"));

        let _ = std::fs::remove_dir_all(dir);
    }
}
