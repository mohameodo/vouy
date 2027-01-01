//! Projects on the person's own Vouy server. A folder there is written
//! `vouy:/<server>/<path>`, so nothing on this computer opens it by mistake. The
//! engine runs on the server and its messages come over one encrypted connection.
//! See `server/` for the other end.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{self, DigitallySignedStruct, SignatureScheme};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Bytes, Message};

use crate::i18n::tr;
use crate::remote_server::RemoteInstance;

const MARK: &str = "vouy:/";
const WAIT: Duration = Duration::from_secs(12);
const ORG_WAIT: Duration = Duration::from_secs(4);
const PING: Duration = Duration::from_secs(15);
const SILENT: Duration = Duration::from_secs(50);
const MESSAGE: usize = 64 << 20;

type Line = WebSocketStream<TlsStream<TcpStream>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgSummary {
    pub name: String,
    pub seat_count: usize,
    pub max_seats: usize,
    pub user_email: Option<String>,
    pub allow_desktop_app: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ControlAction {
    PassThrough,
    OrgUpdated(OrgSummary),
    Disconnect(String),
}

static ORG_CACHE: OnceLock<Mutex<HashMap<String, OrgSummary>>> = OnceLock::new();
static ORG_FETCHED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn org_cache() -> &'static Mutex<HashMap<String, OrgSummary>> {
    ORG_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn org_fetched() -> &'static Mutex<HashSet<String>> {
    ORG_FETCHED.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn org_info(id: &str) -> Option<OrgSummary> {
    org_cache().lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
}

pub fn clear_org_info(id: &str) {
    org_cache().lock().unwrap_or_else(|e| e.into_inner()).remove(id);
    org_fetched().lock().unwrap_or_else(|e| e.into_inner()).remove(id);
}

pub fn claim_org_fetch(id: &str) -> bool {
    org_fetched().lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string())
}

fn set_org_info(id: &str, summary: OrgSummary) {
    org_cache().lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), summary);
}

fn parse_org_summary(v: &Value, existing_email: Option<&str>) -> Option<OrgSummary> {
    let org = v.get("org").filter(|o| o.is_object()).unwrap_or(v);
    let name = org["name"].as_str().map(str::trim).filter(|s| !s.is_empty())?.to_string();
    let max_seats = org["max_seats"].as_u64().filter(|&n| n > 0).unwrap_or(10) as usize;
    let seat_count = org["seat_count"]
        .as_u64()
        .or_else(|| v["seat_count"].as_u64())
        .or_else(|| org["members"].as_array().map(|a| a.len() as u64))
        .or_else(|| v["members"].as_array().map(|a| a.len() as u64))
        .unwrap_or(1) as usize;
    let user_email = v["user"]["email"]
        .as_str()
        .or_else(|| org["user"]["email"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| existing_email.map(str::to_string));
    let features = org.get("features").or_else(|| v.get("features"));
    let allow_desktop_app = features
        .and_then(|f| f["allow_desktop_app"].as_bool())
        .unwrap_or(true);
    Some(OrgSummary {
        name,
        seat_count,
        max_seats,
        user_email,
        allow_desktop_app,
    })
}

/// Converts a `vouy://`, `https://`, `http://`, or bare `host[:port]` input into an HTTP(S) base URL.
pub fn web_base_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        ("http", r)
    } else if let Some(r) = trimmed.strip_prefix("vouy://") {
        ("https", r)
    } else {
        let lower = trimmed.to_ascii_lowercase();
        let is_local = lower.starts_with("localhost")
            || lower.starts_with("127.0.0.1")
            || lower.starts_with("[::1]");
        (if is_local { "http" } else { "https" }, trimmed)
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default().trim();
    if authority.is_empty() || authority.contains(['@', ' ']) || authority == "pair" {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':').filter(|(h, _)| !h.contains(':') || h.ends_with(']')) {
        Some((h, p)) => (h, Some(p.parse::<u16>().ok()?)),
        None => (authority, None),
    };
    let clean_host = host.trim_start_matches('[').trim_end_matches(']');
    if clean_host.is_empty() || clean_host.eq_ignore_ascii_case("YOUR-SERVER") {
        return None;
    }
    let formatted_host = if clean_host.contains(':') { format!("[{clean_host}]") } else { clean_host.to_string() };
    let port_suffix = match (scheme, port) {
        ("https", Some(443)) | ("http", Some(80)) | (_, None) => String::new(),
        (_, Some(p)) => format!(":{p}"),
    };
    Some(format!("{scheme}://{formatted_host}{port_suffix}"))
}

pub fn google_auth_url(raw: &str) -> Result<String, String> {
    let base = web_base_url(raw).ok_or_else(|| tr("Enter a valid server address first (e.g. https://vouy.example.com)."))?;
    Ok(format!("{base}/auth/google?client=desktop"))
}

pub fn github_auth_url(raw: &str) -> Result<String, String> {
    let base = web_base_url(raw).ok_or_else(|| tr("Enter a valid server address first (e.g. https://vouy.example.com)."))?;
    Ok(format!("{base}/auth/github?client=desktop"))
}

pub fn admin_panel_url(raw: &str) -> Result<String, String> {
    let base = web_base_url(raw).ok_or_else(|| tr("This server does not have a valid web address."))?;
    Ok(format!("{base}/admin"))
}

/// Inspects an incoming WebSocket text frame for org/policy control events before forwarding to ACP.
pub(crate) fn inspect_control_message(text: &str, user_email: Option<&str>) -> ControlAction {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return ControlAction::PassThrough;
    };
    let Some(kind) = v["type"].as_str() else {
        return ControlAction::PassThrough;
    };
    match kind {
        "disabled" | "revoked" => {
            let reason = v["reason"]
                .as_str()
                .or_else(|| v["error"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| tr("Your access was disabled by an organization admin."));
            ControlAction::Disconnect(reason)
        }
        "org_update" => {
            if let Some(email) = user_email {
                let revoked = v["revoked_emails"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .any(|e| e.eq_ignore_ascii_case(email));
                if revoked {
                    return ControlAction::Disconnect(tr("Your access was disabled by an organization admin."));
                }
                let member_disabled = v["members"]
                    .as_array()
                    .or_else(|| v["org"]["members"].as_array())
                    .into_iter()
                    .flatten()
                    .any(|m| {
                        m["email"].as_str().is_some_and(|e| e.eq_ignore_ascii_case(email))
                            && m["enabled"].as_bool() == Some(false)
                    });
                if member_disabled {
                    return ControlAction::Disconnect(tr("Your account was disabled by an organization admin."));
                }
            }
            let allow_desktop = v["org"]["features"]["allow_desktop_app"]
                .as_bool()
                .or_else(|| v["features"]["allow_desktop_app"].as_bool())
                .unwrap_or(true);
            if !allow_desktop {
                return ControlAction::Disconnect(tr("Desktop App access was disabled by your organization admin."));
            }
            if let Some(summary) = parse_org_summary(&v, user_email) {
                ControlAction::OrgUpdated(summary)
            } else {
                ControlAction::PassThrough
            }
        }
        _ => ControlAction::PassThrough,
    }
}

/// The server and the folder on it, for a project that is not on this computer.
pub fn split(cwd: &str) -> Option<(&str, &str)> {
    let rest = cwd.strip_prefix(MARK)?;
    let at = rest.find('/')?;
    (at > 0).then(|| rest.split_at(at))
}

pub fn is_remote(cwd: &str) -> bool {
    split(cwd).is_some()
}

pub fn folder(server: &str, path: &str) -> String {
    format!("{MARK}{server}{path}")
}

pub fn servers() -> Vec<RemoteInstance> {
    let mut list: Vec<RemoteInstance> = crate::remote_server::instances()
        .into_iter()
        .filter(|i| i.url.starts_with("vouy://"))
        .collect();
    if let Some(inst) = crate::config::instance()
        && let Some((to, token)) = parse_instance_url_and_token(&inst.url, &inst.token)
    {
        let already = list
            .iter()
            .any(|s| read_link(&s.url).is_ok_and(|a| a.host.eq_ignore_ascii_case(&to.host) && a.port == to.port));
        if !already {
            let label = (!inst.org_name.trim().is_empty()).then_some(inst.org_name.as_str());
            if let Ok(made) = save_connected_server_in(&list, &to, &token, label) {
                list.push(made);
            }
        }
    }
    list
}

fn parse_instance_url_and_token(url: &str, token: &str) -> Option<(Address, String)> {
    let tok = token.trim();
    if tok.is_empty() {
        return None;
    }
    let trimmed = url.trim().trim_end_matches('/');
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        ("http", r)
    } else if let Some(r) = trimmed.strip_prefix("vouy://") {
        ("vouy", r)
    } else {
        ("https", trimmed)
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default().trim();
    let default_port = if scheme == "http" { 80 } else { 443 };
    let (host, port) = match authority.rsplit_once(':').filter(|(h, _)| !h.contains(':') || h.ends_with(']')) {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (authority, default_port),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(['/', '@', ' ']) || host.eq_ignore_ascii_case("YOUR-SERVER") {
        return None;
    }
    Some((Address { host: host.into(), port, pin: None, code: None, token: None }, tok.to_string()))
}

/// Ensures a connected `InstanceConfig` is saved in `~/.vouy/remote.json` so it
/// always appears in the `Local ▾` menu regardless of whether a WS handshake succeeded yet.
pub fn ensure_instance_server(url: &str, token: &str, display_name: Option<&str>) -> Result<RemoteInstance, String> {
    let (to, tok) = parse_instance_url_and_token(url, token)
        .ok_or_else(|| tr("Enter a valid server URL and token."))?;
    let existing: Vec<RemoteInstance> = crate::remote_server::instances()
        .into_iter()
        .filter(|i| i.url.starts_with("vouy://"))
        .collect();
    save_connected_server_in(&existing, &to, &tok, display_name)
}

pub fn server(id: &str) -> Option<RemoteInstance> {
    servers().into_iter().find(|i| i.id == id)
}

/// Where a server is, and the certificate it must show. Without a pin it needs
/// a certificate the web trusts, as any website does.
#[derive(Clone, Debug, PartialEq)]
struct Address {
    host: String,
    port: u16,
    pin: Option<String>,
    code: Option<String>,
    token: Option<String>,
}

fn read_link(link: &str) -> Result<Address, String> {
    let bad = || tr("This is not a link from a Vouy server.");
    let rest = link.trim().strip_prefix("vouy://").ok_or_else(bad)?;
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let place = place.trim_end_matches('/');
    let (mut pin, mut code, mut token) = (None, None, None);
    for (k, v) in query.split('&').filter_map(|p| p.split_once('=')) {
        match k {
            "pin" => pin = Some(v.to_string()),
            "code" => code = Some(v.to_string()),
            "token" => token = Some(v.to_string()),
            _ => {}
        }
    }
    let (host, port) = match place.rsplit_once(':').filter(|(h, _)| !h.contains(':') || h.ends_with(']')) {
        Some((h, p)) => (h, p.parse().map_err(|_| bad())?),
        None => (place, if pin.is_some() { 7332 } else { 443 }),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(['/', '@', ' ']) || host == "pair" {
        return Err(bad());
    }
    if host == "YOUR-SERVER" {
        return Err(tr("Put your server's address in the link first, in place of YOUR-SERVER."));
    }
    Ok(Address { host: host.into(), port, pin, code, token })
}

/// Reads a desktop Google OAuth session link such as `vouy://host/?token=...` or `https://host/#token=...`.
fn parse_bearer_link(link: &str) -> Option<(Address, String)> {
    let trimmed = link.trim();
    if let Ok(addr) = read_link(trimmed)
        && let Some(tok) = addr.token.clone().filter(|t| !t.is_empty())
    {
        return Some((Address { code: None, token: None, ..addr }, tok));
    }
    let rest = trimmed.strip_prefix("https://")?;
    let (before_hash, hash) = rest.split_once('#').unwrap_or((rest, ""));
    let (before_query, query) = before_hash.split_once('?').unwrap_or((before_hash, ""));
    let authority = before_query.split('/').next().unwrap_or_default().trim();
    let mut token = None;
    let mut pin = None;
    for part in [query, hash] {
        for (k, v) in part.split('&').filter_map(|p| p.split_once('=')) {
            match k {
                "token" if !v.is_empty() => token = Some(v.to_string()),
                "pin" if !v.is_empty() => pin = Some(v.to_string()),
                _ => {}
            }
        }
    }
    let tok = token?;
    let (host, port) = match authority.rsplit_once(':').filter(|(h, _)| !h.contains(':') || h.ends_with(']')) {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (authority, 443),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(['/', '@', ' ']) || host.eq_ignore_ascii_case("YOUR-SERVER") {
        return None;
    }
    Some((Address { host: host.into(), port, pin, code: None, token: None }, tok))
}

impl Address {
    fn url(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        format!("vouy://{host}:{}/{}", self.port, self.pin.as_ref().map(|p| format!("?pin={p}")).unwrap_or_default())
    }
}

/// Trusts one certificate and no other, whoever signed it.
#[derive(Debug)]
struct Pinned {
    pin: String,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(&self, cert: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        if URL_SAFE_NO_PAD.encode(Sha256::digest(cert.as_ref())) == self.pin {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[allow(deprecated)]
fn tls(pin: Option<&str>) -> Result<tokio_rustls::TlsConnector, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().map_err(|e| e.to_string())?;
    let config = match pin {
        Some(pin) => config.dangerous().with_custom_certificate_verifier(Arc::new(Pinned { pin: pin.into(), provider })).with_no_client_auth(),
        None => config.with_root_certificates(rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())).with_no_client_auth(),
    };
    Ok(tokio_rustls::TlsConnector::from(Arc::new(config)))
}

/// Opens a connection, asks one thing and waits for its answer.
async fn open(to: &Address, ask: Value) -> Result<(Line, Value), String> {
    let gone = || crate::tf!("{server} can't be reached. Is your server running?", server = to.host);
    let work = async {
        let tcp = TcpStream::connect((to.host.as_str(), to.port)).await.map_err(|_| gone())?;
        let _ = tcp.set_nodelay(true);
        let name = ServerName::try_from(to.host.clone()).map_err(|_| gone())?;
        let stream = tls(to.pin.as_deref())?.connect(name, tcp).await.map_err(|e| {
            if e.to_string().contains("certificate") { tr("This server shows another certificate than before, so Vouy did not connect. If you set the server up again, connect with a new link.") } else { gone() }
        })?;
        let limits = WebSocketConfig::default().max_message_size(Some(MESSAGE)).max_frame_size(Some(MESSAGE));
        let host = if to.host.contains(':') { format!("[{}]", to.host) } else { to.host.clone() };
        let ws_url = if to.port == 443 { format!("wss://{host}/") } else { format!("wss://{host}:{}/", to.port) };
        let mut req = ws_url.into_client_request().map_err(|_| gone())?;
        if let Some(bearer) = ask["token"]
            .as_str()
            .or_else(|| ask["key"].as_str())
            .filter(|t| !t.is_empty())
            && let Ok(val) = HeaderValue::from_str(&format!("Bearer {bearer}"))
        {
            req.headers_mut().insert("Authorization", val);
        }
        let (mut ws, _) = tokio_tungstenite::client_async_with_config(req, stream, Some(limits)).await.map_err(|_| gone())?;
        ws.send(Message::text(ask.to_string())).await.map_err(|_| gone())?;
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap_or_default();
                    return if v["ok"] == true { Ok((ws, v)) } else { Err(v["error"].as_str().map_or_else(gone, str::to_string)) };
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                _ => return Err(gone()),
            }
        }
    };
    timeout(WAIT, work).await.unwrap_or_else(|_| Err(gone()))
}

fn run<T>(work: impl Future<Output = T>) -> Result<T, String> {
    Ok(tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?.block_on(work))
}

fn ask(id: &str, mut what: Value) -> Result<Value, String> {
    let s = server(id).ok_or_else(|| tr("This project's server was removed. Connect to it again in Settings."))?;
    what["key"] = json!(s.token);
    what["token"] = json!(s.token);
    let reply = run(open(&read_link(&s.url)?, what))??.1;
    if let Some(summary) = parse_org_summary(&reply, org_info(id).and_then(|o| o.user_email).as_deref()) {
        set_org_info(id, summary);
    }
    Ok(reply)
}

/// Performs a small authenticated HTTP GET over TLS (respecting any certificate pin) against a connected server.
fn http_get_json(id: &str, api_path: &str) -> Option<Value> {
    let s = server(id)?;
    let to = read_link(&s.url).ok()?;
    let token = s.token.clone();
    let path = api_path.to_string();
    if to.pin.is_none() {
        let host_part = if to.host.contains(':') { format!("[{}]", to.host) } else { to.host.clone() };
        let url = if to.port == 443 {
            format!("https://{host_part}{path}")
        } else {
            format!("https://{host_part}:{}{path}", to.port)
        };
        let out = crate::engine::silent_cmd("curl")
            .args([
                "-q",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "-sS",
                "--max-time",
                "8",
                "-H",
                &format!("Authorization: Bearer {token}"),
                "-H",
                "Accept: application/json",
                &url,
            ])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        return serde_json::from_slice::<Value>(&out.stdout).ok();
    }
    run(async move {
        let work = async {
            let tcp = TcpStream::connect((to.host.as_str(), to.port)).await.ok()?;
            let _ = tcp.set_nodelay(true);
            let name = ServerName::try_from(to.host.clone()).ok()?;
            let mut stream = tls(to.pin.as_deref()).ok()?.connect(name, tcp).await.ok()?;
            let host_hdr = if to.host.contains(':') { format!("[{}]:{}", to.host, to.port) } else { format!("{}:{}", to.host, to.port) };
            let req = format!(
                "GET {path} HTTP/1.1\r\nHost: {host_hdr}\r\nAuthorization: Bearer {token}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(req.as_bytes()).await.ok()?;
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                match stream.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&buf[..n]);
                        if raw.len() > 512 * 1024 {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let text = String::from_utf8_lossy(&raw);
            let (head, body) = text.split_once("\r\n\r\n")?;
            if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
                return None;
            }
            serde_json::from_str::<Value>(body.trim()).ok()
        };
        timeout(ORG_WAIT, work).await.ok().flatten()
    })
    .ok()
    .flatten()
}

/// Fetches `/api/me` from a connected server over TLS (respecting any certificate pin) and caches org summary.
pub fn fetch_org_info(id: &str) -> Option<OrgSummary> {
    let reply = http_get_json(id, "/api/me")?;
    let summary = parse_org_summary(&reply, None)?;
    set_org_info(id, summary.clone());
    Some(summary)
}

fn save_connected_server_in(
    existing: &[RemoteInstance],
    to: &Address,
    key: &str,
    display_name: Option<&str>,
) -> Result<RemoteInstance, String> {
    let url = to.url();
    // The same server again keeps its place, so its projects still open.
    let id = existing
        .iter()
        .find(|s| read_link(&s.url).is_ok_and(|a| a.host.eq_ignore_ascii_case(&to.host) && a.port == to.port))
        .map(|s| s.id.clone());
    let id = match id {
        Some(id) => id,
        None => {
            let mut b = [0u8; 6];
            getrandom::fill(&mut b).map_err(|e| e.to_string())?;
            b.iter().map(|b| format!("{b:02x}")).collect()
        }
    };
    let name = display_name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| to.host.clone());
    let made = RemoteInstance { id, name, url, token: key.into(), active: false };
    crate::remote_server::save_instance(made.clone())?;
    Ok(made)
}

fn save_connected_server(to: &Address, key: &str) -> Result<RemoteInstance, String> {
    let existing: Vec<RemoteInstance> = crate::remote_server::instances()
        .into_iter()
        .filter(|i| i.url.starts_with("vouy://"))
        .collect();
    save_connected_server_in(&existing, to, key, None)
}

/// Trades the code in a link for a key of this app's own and keeps the server,
/// or saves a verified Google session bearer token link.
pub fn pair(link: &str) -> Result<RemoteInstance, String> {
    if let Some((to, token)) = parse_bearer_link(link) {
        let (_, v) = run(open(&to, json!({"do": "folders", "key": token, "token": token})))??;
        let made = save_connected_server(&to, &token)?;
        if let Some(summary) = parse_org_summary(&v, None) {
            set_org_info(&made.id, summary);
        } else {
            let _ = fetch_org_info(&made.id);
        }
        return Ok(made);
    }
    let to = read_link(link)?;
    let code = to.code.clone().ok_or_else(|| tr("This is not a link from a Vouy server."))?;
    let (_, v) = run(open(&to, json!({"do": "pair", "code": code, "name": this_computer()})))??;
    let key = v["key"].as_str().filter(|k| !k.is_empty()).ok_or_else(|| tr("This is not a link from a Vouy server."))?;
    let made = save_connected_server(&to, key)?;
    if let Some(summary) = parse_org_summary(&v, None) {
        set_org_info(&made.id, summary);
    }
    Ok(made)
}

fn this_computer() -> String {
    let name = crate::engine::silent_cmd("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_end_matches(".local").to_string()).unwrap_or_default();
    if name.is_empty() { "Vouy app".into() } else { name }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRepo {
    pub name: String,
    pub path: String,
    pub branch: Option<String>,
    pub dirty: usize,
}

/// The projects on a server, as folders this app can open.
pub fn folders(id: &str) -> Result<Vec<String>, String> {
    let v = ask(id, json!({"do": "folders"}))?;
    let work = v["work"].as_str().unwrap_or("/work").trim_end_matches('/');
    Ok(v["folders"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|n| folder(id, &format!("{work}/{n}"))).collect())
}

/// Lists cloned `/work` Git repositories (with branch name & dirty count via `/api/git/repos`)
/// merged with any other `/work` folders from `folders(id)` as a seamless fallback.
pub fn repos(id: &str) -> Result<Vec<RemoteRepo>, String> {
    let git_meta: HashMap<String, (String, Option<String>, usize)> = http_get_json(id, "/api/git/repos")
        .and_then(|v| v["repos"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            let name = r["name"].as_str()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let raw_path = r["path"].as_str().map(str::trim).filter(|p| p.starts_with('/')).map(str::to_string).unwrap_or_else(|| format!("/work/{name}"));
            let branch = r["branch"].as_str().map(str::trim).filter(|b| !b.is_empty()).map(str::to_string);
            let dirty = r["dirty"].as_u64().unwrap_or(0) as usize;
            Some((name, (folder(id, &raw_path), branch, dirty)))
        })
        .collect();

    match folders(id) {
        Ok(folder_paths) => {
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for path in folder_paths {
                let name = path.rsplit('/').next().unwrap_or_default().to_string();
                let (branch, dirty) = git_meta
                    .get(&name)
                    .map(|(_, b, d)| (b.clone(), *d))
                    .unwrap_or((None, 0));
                seen.insert(name.clone());
                out.push(RemoteRepo { name, path, branch, dirty });
            }
            for (name, (path, branch, dirty)) in git_meta {
                if seen.insert(name.clone()) {
                    out.push(RemoteRepo { name, path, branch, dirty });
                }
            }
            out.sort_by(|a, b| b.branch.is_some().cmp(&a.branch.is_some()).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
            Ok(out)
        }
        Err(err) => {
            if !git_meta.is_empty() {
                let mut out: Vec<RemoteRepo> = git_meta
                    .into_iter()
                    .map(|(name, (path, branch, dirty))| RemoteRepo { name, path, branch, dirty })
                    .collect();
                out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
                Ok(out)
            } else {
                Err(err)
            }
        }
    }
}

pub fn new_folder(id: &str, name: &str) -> Result<String, String> {
    let v = ask(id, json!({"do": "new_folder", "name": name}))?;
    v["path"].as_str().map(|p| folder(id, p)).ok_or_else(|| tr("This server is older or newer than your app. Update both."))
}

/// Starts an engine on the server. What it says can be read from `out`.
pub fn start(id: &str, lines: Receiver<Vec<u8>>, mut out: std::io::PipeWriter, last: Arc<std::sync::Mutex<String>>) -> Result<(), String> {
    let s = server(id).ok_or_else(|| tr("This project's server was removed. Connect to it again in Settings."))?;
    let to = read_link(&s.url)?;
    let server_id = id.to_string();
    let (ready, opened) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("vouy-server-line".into()).spawn(move || {
        let _ = run(async move {
            let mut ws = match open(&to, json!({"do": "engine", "key": s.token, "token": s.token})).await {
                Ok((ws, hello)) => {
                    if let Some(summary) = parse_org_summary(&hello, org_info(&server_id).and_then(|o| o.user_email).as_deref()) {
                        set_org_info(&server_id, summary);
                    }
                    ws
                }
                Err(e) => { let _ = ready.send(Err(e)); return }
            };
            let _ = ready.send(Ok(()));
            if let Some(why) = carry(&server_id, &mut ws, forward(lines), &mut out).await {
                *last.lock().unwrap_or_else(|e| e.into_inner()) = why;
            }
            let _ = timeout(Duration::from_secs(1), ws.close(None)).await;
        });
    }).map_err(|e| e.to_string())?;
    opened.recv().unwrap_or_else(|_| Err(tr("Session disconnected")))
}

/// The app sends from any thread, without an async runtime.
fn forward(lines: Receiver<Vec<u8>>) -> tokio::sync::mpsc::UnboundedReceiver<Vec<u8>> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in lines {
            if tx.send(line).is_err() { break }
        }
    });
    rx
}

async fn carry(server_id: &str, ws: &mut Line, mut lines: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>, out: &mut std::io::PipeWriter) -> Option<String> {
    let mut heard = Instant::now();
    let mut ping = tokio::time::interval(PING);
    let lost = || Some(tr("The connection to your server was lost. It finishes what it was doing. Open the task again to see it."));
    loop {
        tokio::select! {
            line = lines.recv() => {
                let line = line?;
                if ws.send(Message::text(String::from_utf8_lossy(&line).trim_end().to_string())).await.is_err() { return lost() }
            }
            got = ws.next() => match got {
                Some(Ok(Message::Text(t))) => {
                    heard = Instant::now();
                    let user_email = org_info(server_id).and_then(|o| o.user_email);
                    match inspect_control_message(&t, user_email.as_deref()) {
                        ControlAction::Disconnect(reason) => return Some(reason),
                        ControlAction::OrgUpdated(summary) => {
                            set_org_info(server_id, summary);
                        }
                        ControlAction::PassThrough => {
                            if out.write_all(t.as_bytes()).and_then(|()| out.write_all(b"\n")).is_err() { return None }
                        }
                    }
                }
                Some(Ok(Message::Close(why))) => return why.map(|w| w.reason.to_string()).filter(|w| !w.is_empty()).or_else(lost),
                Some(Ok(_)) => heard = Instant::now(),
                Some(Err(_)) | None => return lost(),
            },
            _ = ping.tick() => {
                if heard.elapsed() > SILENT || ws.send(Message::Ping(Bytes::new())).await.is_err() { return lost() }
            }
        }
    }
}

/// Kept for the thread that hands lines to a server.
pub fn line() -> (Sender<Vec<u8>>, Receiver<Vec<u8>>) {
    std::sync::mpsc::channel()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_names_its_server() {
        let f = folder("a1b2", "/work/site");
        assert_eq!(split(&f), Some(("a1b2", "/work/site")));
        assert_eq!(split(&crate::threads::norm_path(&f)), Some(("a1b2", "/work/site")));
        for local in ["/work/site", "C:\\vouy", "vouy:", "vouy://x", "vouy:/a", ""] {
            assert!(!is_remote(local), "{local}");
        }
        assert!(!std::path::Path::new(&f).exists());
    }

    #[test]
    fn links_are_read_and_others_refused() {
        let a = read_link(" vouy://box.example:7332/?code=c1&pin=p1\n").unwrap();
        assert_eq!((a.host.as_str(), a.port, a.pin.as_deref(), a.code.as_deref()), ("box.example", 7332, Some("p1"), Some("c1")));
        assert_eq!(read_link(&a.url()).unwrap(), Address { code: None, token: None, ..a });
        let six = read_link("vouy://[::1]:9/?pin=p").unwrap();
        assert_eq!((six.host.as_str(), six.port, six.url().as_str()), ("::1", 9, "vouy://[::1]:9/?pin=p"));
        assert_eq!(read_link("vouy://vouy.example.com/?code=c").unwrap().port, 443);
        for bad in ["https://x.y", "vouy://", "vouy://pair?url=http://1.2.3.4&token=t", "vouy://a@b/", "vouy://YOUR-SERVER:7332/?code=c&pin=p"] {
            assert!(read_link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn google_auth_and_admin_urls_are_resolved() {
        assert_eq!(google_auth_url("https://vouy.example.com/").unwrap(), "https://vouy.example.com/auth/google?client=desktop");
        assert_eq!(google_auth_url("vouy://box.example:7332/?pin=abc").unwrap(), "https://box.example:7332/auth/google?client=desktop");
        assert_eq!(google_auth_url("localhost:7332").unwrap(), "http://localhost:7332/auth/google?client=desktop");
        assert_eq!(github_auth_url("https://vouy.example.com/").unwrap(), "https://vouy.example.com/auth/github?client=desktop");
        assert_eq!(github_auth_url("vouy://box.example:7332/?pin=abc").unwrap(), "https://box.example:7332/auth/github?client=desktop");
        assert_eq!(admin_panel_url("vouy://box.example:443/?pin=abc").unwrap(), "https://box.example/admin");
        assert!(google_auth_url("").is_err());
        assert!(github_auth_url("").is_err());
        assert!(google_auth_url("vouy://YOUR-SERVER:7332/").is_err());
    }

    #[test]
    fn bearer_session_links_are_parsed() {
        let (addr, tok) = parse_bearer_link("https://vouy.example.com/#token=sess_123").unwrap();
        assert_eq!((addr.host.as_str(), addr.port, tok.as_str()), ("vouy.example.com", 443, "sess_123"));
        let (addr2, tok2) = parse_bearer_link("vouy://box.example:7332/?token=sess_456&pin=p1").unwrap();
        assert_eq!((addr2.host.as_str(), addr2.port, addr2.pin.as_deref(), tok2.as_str()), ("box.example", 7332, Some("p1"), "sess_456"));
    }

    #[test]
    fn control_messages_handle_org_updates_and_revocations() {
        assert_eq!(inspect_control_message(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#, None), ControlAction::PassThrough);
        assert_eq!(
            inspect_control_message(
                r#"{"type":"org_update","org":{"name":"Acme","seat_count":4,"max_seats":10,"features":{"allow_desktop_app":true}}}"#,
                Some("dev@acme.com"),
            ),
            ControlAction::OrgUpdated(OrgSummary {
                name: "Acme".into(),
                seat_count: 4,
                max_seats: 10,
                user_email: Some("dev@acme.com".into()),
                allow_desktop_app: true,
            })
        );
        assert!(matches!(
            inspect_control_message(
                r#"{"type":"org_update","org":{"name":"Acme","features":{"allow_desktop_app":false}}}"#,
                Some("dev@acme.com"),
            ),
            ControlAction::Disconnect(msg) if msg.contains("Desktop App")
        ));
        assert!(matches!(
            inspect_control_message(
                r#"{"type":"org_update","revoked_emails":["dev@acme.com"]}"#,
                Some("DEV@acme.com"),
            ),
            ControlAction::Disconnect(msg) if msg.contains("disabled")
        ));
        assert!(matches!(
            inspect_control_message(r#"{"type":"disabled","reason":"Seat revoked by admin"}"#, None),
            ControlAction::Disconnect(msg) if msg == "Seat revoked by admin"
        ));
    }
}

/// Against a real server: `HOME=<empty folder> VOUY_LINK=<its link> cargo test live_server -- --ignored`
#[cfg(test)]
mod live {
    use super::*;
    use crate::engine::{Engine, Incoming};

    type Heard = futures::channel::mpsc::UnboundedReceiver<(u64, Incoming)>;

    async fn turn(e: &Arc<Engine>, rx: &mut Heard, sid: &str, text: &str) -> (Result<Value, String>, String, usize) {
        let (mut said, mut asked) = (String::new(), 0);
        let work = e.request("session/prompt", json!({"sessionId": sid, "prompt": [{"type": "text", "text": text}]}));
        futures::pin_mut!(work);
        loop {
            match futures::future::select(&mut work, rx.next()).await {
                futures::future::Either::Left((r, _)) => return (r, said, asked),
                futures::future::Either::Right((Some((_, Incoming::Request { id, method, params })), _)) => {
                    assert_eq!(method, "session/request_permission", "a server may ask for nothing else");
                    asked += 1;
                    let yes = params["options"].as_array().unwrap().iter().find(|o| o["kind"] == "allow_once").unwrap()["optionId"].clone();
                    e.respond(id, json!({"outcome": {"outcome": "selected", "optionId": yes}}));
                }
                futures::future::Either::Right((Some((_, Incoming::Notification { params, .. })), _)) => said.push_str(params["update"]["content"]["text"].as_str().unwrap_or_default()),
                futures::future::Either::Right((Some((_, Incoming::Exited(why))), _)) => return (Err(why), said, asked),
                futures::future::Either::Right((None, _)) => return (Err("gone".into()), said, asked),
            }
        }
    }

    #[test]
    #[ignore]
    fn live_server() {
        let link = std::env::var("VOUY_LINK").unwrap();
        let wrong = link.split("&pin=").next().unwrap().to_string() + "&pin=AAAA";
        assert!(pair(&wrong).unwrap_err().contains("another certificate"));
        let s = pair(&link).unwrap();
        assert!(pair(&link).is_err(), "a link works once");
        assert!(run(open(&read_link(&s.url).unwrap(), json!({"do": "folders", "key": "guess"}))).unwrap().is_err());
        let name = format!("site {}", std::process::id());
        let cwd = new_folder(&s.id, &name).unwrap();
        assert!(new_folder(&s.id, &name).is_err() && new_folder(&s.id, "../x").is_err());
        assert!(folders(&s.id).unwrap().contains(&cwd));
        futures::executor::block_on(async {
            let (tx, mut rx) = futures::channel::mpsc::unbounded();
            let e = Engine::spawn_for(&cwd, tx).unwrap();
            assert!(e.remote());
            e.initialize(&cwd).await.unwrap();
            let v = e.request("session/new", json!({"cwd": cwd, "mcpServers": []})).await.unwrap();
            let sid = v["sessionId"].as_str().unwrap().to_string();
            let (r, said, asked) = turn(&e, &mut rx, &sid, "RUN:touch made.txt; pwd; id -u; echo $HOME; cat /data/gate/key.pem 2>&1 | head -c 60:END").await;
            println!("TURN {r:?} asked={asked}\n{said}");
            r.unwrap();
            // The app goes away in the middle of a turn. The server finishes it.
            let slow = e.call("session/prompt", json!({"sessionId": sid, "prompt": [{"type": "text", "text": "SLOW"}]}));
            std::thread::sleep(Duration::from_secs(1));
            e.stop();
            drop(slow);
            let (tx, mut rx) = futures::channel::mpsc::unbounded();
            let e = Engine::spawn_for(&cwd, tx).unwrap();
            e.initialize(&cwd).await.unwrap();
            let load = || e.request("session/load", json!({"sessionId": sid, "cwd": cwd, "mcpServers": []}));
            assert!(load().await.unwrap_err().contains("still working"));
            std::thread::sleep(Duration::from_secs(8));
            load().await.unwrap();
            let mut replay = String::new();
            while let Ok(m) = rx.try_recv() {
                if let (_, Incoming::Notification { params, .. }) = m { replay.push_str(params["update"]["content"]["text"].as_str().unwrap_or_default()); }
            }
            println!("REPLAY {replay}");
            assert!(replay.contains("SLOW") && replay.contains("hello"), "the finished turn is there");
        });
    }
}
