//! Organization configuration, 10-seat member cap, Google OAuth 2.0,
//! HMAC-SHA256 signed session tokens, feature/provider toggles, and built-in
//! zero-dependency Admin Panel HTML.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const MAX_ORG_MEMBERS: usize = 10;
pub const SESSION_TTL_SECS: u64 = 7 * 24 * 60 * 60;
pub const OAUTH_STATE_TTL_SECS: u64 = 10 * 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub email: String,
    pub name: String,
    pub role: String, // "admin" | "member"
    pub enabled: bool,
    pub created_at: u64,
    pub last_seen: u64,
}

impl Member {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "email": self.email,
            "name": self.name,
            "role": self.role,
            "enabled": self.enabled,
            "created_at": self.created_at,
            "last_seen": self.last_seen,
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        let email = normalize_email(v["email"].as_str()?)?;
        let id = v["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("mem_{}", random_token(9).unwrap_or_else(|_| "fallback".into())));
        let role = match v["role"].as_str() {
            Some("admin") => "admin".to_string(),
            _ => "member".to_string(),
        };
        Some(Self {
            id,
            email,
            name: sanitize_label(v["name"].as_str().unwrap_or_default()),
            role,
            enabled: v["enabled"].as_bool().unwrap_or(true),
            created_at: v["created_at"].as_u64().unwrap_or_else(now),
            last_seen: v["last_seen"].as_u64().unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgFeatures {
    pub allow_web_beta: bool,
    pub allow_desktop_app: bool,
    pub allow_terminal: bool,
    pub allow_browser_preview: bool,
    pub allow_glide: bool,
}

impl Default for OrgFeatures {
    fn default() -> Self {
        Self {
            allow_web_beta: true,
            allow_desktop_app: true,
            allow_terminal: true,
            allow_browser_preview: true,
            allow_glide: true,
        }
    }
}

impl OrgFeatures {
    pub fn to_json(&self) -> Value {
        json!({
            "allow_web_beta": self.allow_web_beta,
            "allow_desktop_app": self.allow_desktop_app,
            "allow_terminal": self.allow_terminal,
            "allow_browser_preview": self.allow_browser_preview,
            "allow_glide": self.allow_glide,
        })
    }

    fn from_json(v: &Value) -> Self {
        let d = Self::default();
        Self {
            allow_web_beta: v["allow_web_beta"].as_bool().unwrap_or(d.allow_web_beta),
            allow_desktop_app: v["allow_desktop_app"].as_bool().unwrap_or(d.allow_desktop_app),
            allow_terminal: v["allow_terminal"].as_bool().unwrap_or(d.allow_terminal),
            allow_browser_preview: v["allow_browser_preview"].as_bool().unwrap_or(d.allow_browser_preview),
            allow_glide: v["allow_glide"].as_bool().unwrap_or(d.allow_glide),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderToggles {
    pub anthropic: bool,
    pub openai: bool,
    pub gemini: bool,
    pub openrouter: bool,
    pub deepseek: bool,
}

impl Default for ProviderToggles {
    fn default() -> Self {
        Self {
            anthropic: true,
            openai: true,
            gemini: true,
            openrouter: true,
            deepseek: true,
        }
    }
}

impl ProviderToggles {
    pub fn to_json(&self) -> Value {
        json!({
            "anthropic": self.anthropic,
            "openai": self.openai,
            "gemini": self.gemini,
            "openrouter": self.openrouter,
            "deepseek": self.deepseek,
        })
    }

    fn from_json(v: &Value) -> Self {
        let d = Self::default();
        Self {
            anthropic: v["anthropic"].as_bool().unwrap_or(d.anthropic),
            openai: v["openai"].as_bool().unwrap_or(d.openai),
            gemini: v["gemini"].as_bool().unwrap_or(d.gemini),
            openrouter: v["openrouter"].as_bool().unwrap_or(d.openrouter),
            deepseek: v["deepseek"].as_bool().unwrap_or(d.deepseek),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderKeys {
    pub anthropic: String,
    pub openai: String,
    pub gemini: String,
    pub openrouter: String,
    pub deepseek: String,
}

impl ProviderKeys {
    fn to_storage_json(&self) -> Value {
        json!({
            "anthropic": self.anthropic,
            "openai": self.openai,
            "gemini": self.gemini,
            "openrouter": self.openrouter,
            "deepseek": self.deepseek,
        })
    }

    fn from_json(v: &Value) -> Self {
        Self {
            anthropic: v["anthropic"].as_str().unwrap_or_default().trim().to_string(),
            openai: v["openai"].as_str().unwrap_or_default().trim().to_string(),
            gemini: v["gemini"].as_str().unwrap_or_default().trim().to_string(),
            openrouter: v["openrouter"].as_str().unwrap_or_default().trim().to_string(),
            deepseek: v["deepseek"].as_str().unwrap_or_default().trim().to_string(),
        }
    }

    pub fn effective_key(&self, provider: &str) -> Option<String> {
        let (stored, env_name) = match provider {
            "anthropic" => (&self.anthropic, "ANTHROPIC_API_KEY"),
            "openai" => (&self.openai, "OPENAI_API_KEY"),
            "gemini" => (&self.gemini, "GEMINI_API_KEY"),
            "openrouter" => (&self.openrouter, "OPENROUTER_API_KEY"),
            "deepseek" => (&self.deepseek, "DEEPSEEK_API_KEY"),
            _ => return None,
        };
        if !stored.trim().is_empty() {
            return Some(stored.trim().to_string());
        }
        std::env::var(env_name)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    pub fn configured_json(&self) -> Value {
        json!({
            "anthropic": self.effective_key("anthropic").is_some(),
            "openai": self.effective_key("openai").is_some(),
            "gemini": self.effective_key("gemini").is_some(),
            "openrouter": self.effective_key("openrouter").is_some(),
            "deepseek": self.effective_key("deepseek").is_some(),
        })
    }

    pub fn masked_json(&self) -> Value {
        json!({
            "anthropic": mask_secret(self.effective_key("anthropic").as_deref()),
            "openai": mask_secret(self.effective_key("openai").as_deref()),
            "gemini": mask_secret(self.effective_key("gemini").as_deref()),
            "openrouter": mask_secret(self.effective_key("openrouter").as_deref()),
            "deepseek": mask_secret(self.effective_key("deepseek").as_deref()),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoogleOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
}

impl GoogleOAuthConfig {
    pub fn effective_client_id(&self) -> String {
        if !self.client_id.trim().is_empty() {
            self.client_id.trim().to_string()
        } else {
            std::env::var("GOOGLE_CLIENT_ID")
                .ok()
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        }
    }

    pub fn effective_client_secret(&self) -> String {
        if !self.client_secret.trim().is_empty() {
            self.client_secret.trim().to_string()
        } else {
            std::env::var("GOOGLE_CLIENT_SECRET")
                .ok()
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        }
    }

    pub fn is_configured(&self) -> bool {
        !self.effective_client_id().is_empty() && !self.effective_client_secret().is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitConfig {
    pub github_token: String,
    pub user_name: String,
    pub user_email: String,
}

impl GitConfig {
    pub fn effective_github_token(&self) -> Option<String> {
        if !self.github_token.trim().is_empty() {
            return Some(self.github_token.trim().to_string());
        }
        std::env::var("GITHUB_TOKEN")
            .ok()
            .or_else(|| std::env::var("GH_TOKEN").ok())
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    pub fn effective_user_name(&self) -> String {
        if !self.user_name.trim().is_empty() {
            return self.user_name.trim().to_string();
        }
        std::env::var("GIT_AUTHOR_NAME")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "Vouy Agent".to_string())
    }

    pub fn effective_user_email(&self) -> String {
        if !self.user_email.trim().is_empty() {
            return self.user_email.trim().to_string();
        }
        std::env::var("GIT_AUTHOR_EMAIL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "vouy@localhost".to_string())
    }

    pub fn is_configured(&self) -> bool {
        self.effective_github_token().is_some()
    }
}

#[derive(Clone, Debug)]
pub struct OrgConfig {
    pub configured: bool,
    pub name: String,
    pub hosting_mode: String,
    pub public_url: String,
    pub open_join: bool,
    pub members: Vec<Member>,
    pub features: OrgFeatures,
    pub providers: ProviderToggles,
    pub provider_keys: ProviderKeys,
    pub google_oauth: GoogleOAuthConfig,
    pub git: GitConfig,
}

impl Default for OrgConfig {
    fn default() -> Self {
        Self {
            configured: false,
            name: "Vouy Organization".to_string(),
            hosting_mode: "docker".to_string(),
            public_url: String::new(),
            open_join: false,
            members: Vec::new(),
            features: OrgFeatures::default(),
            providers: ProviderToggles::default(),
            provider_keys: ProviderKeys::default(),
            google_oauth: GoogleOAuthConfig::default(),
            git: GitConfig::default(),
        }
    }
}

impl OrgConfig {
    pub fn callback_url(&self, fallback_origin: Option<&str>) -> String {
        let base = if !self.public_url.trim().is_empty() {
            self.public_url.trim().trim_end_matches('/')
        } else if let Some(origin) = fallback_origin {
            origin.trim().trim_end_matches('/')
        } else {
            "https://localhost:7332"
        };
        format!("{base}/auth/google/callback")
    }

    pub fn public_summary_json(&self) -> Value {
        json!({
            "name": self.name,
            "max_seats": MAX_ORG_MEMBERS,
            "seat_count": self.members.len(),
            "open_join": self.open_join,
            "features": self.features.to_json(),
            "providers": self.providers.to_json(),
            "providers_configured": self.provider_keys.configured_json(),
            "git_connected": self.git.is_configured(),
        })
    }

    pub fn admin_summary_json(&self, fallback_origin: Option<&str>) -> Value {
        json!({
            "configured": self.configured,
            "name": self.name,
            "hosting_mode": self.hosting_mode,
            "public_url": self.public_url,
            "open_join": self.open_join,
            "max_seats": MAX_ORG_MEMBERS,
            "seat_count": self.members.len(),
            "features": self.features.to_json(),
            "providers": self.providers.to_json(),
            "providers_configured": self.provider_keys.configured_json(),
            "providers_masked": self.provider_keys.masked_json(),
            "google_oauth": {
                "configured": self.google_oauth.is_configured(),
                "client_id": self.google_oauth.effective_client_id(),
                "has_client_secret": !self.google_oauth.effective_client_secret().is_empty(),
                "callback_url": self.callback_url(fallback_origin),
            },
            "git": {
                "configured": self.git.is_configured(),
                "token_masked": mask_secret(self.git.effective_github_token().as_deref()),
                "user_name": self.git.effective_user_name(),
                "user_email": self.git.effective_user_email(),
            }
        })
    }

    fn to_storage_json(&self) -> Value {
        json!({
            "configured": self.configured,
            "name": self.name,
            "hosting_mode": self.hosting_mode,
            "public_url": self.public_url,
            "open_join": self.open_join,
            "members": self.members.iter().map(Member::to_json).collect::<Vec<_>>(),
            "features": self.features.to_json(),
            "providers": self.providers.to_json(),
            "provider_keys": self.provider_keys.to_storage_json(),
            "google_oauth": {
                "client_id": self.google_oauth.client_id,
                "client_secret": self.google_oauth.client_secret,
            },
            "git": {
                "github_token": self.git.github_token,
                "user_name": self.git.user_name,
                "user_email": self.git.user_email,
            }
        })
    }

    fn from_storage_json(v: &Value) -> Self {
        let mut cfg = Self::default();
        cfg.configured = v["configured"].as_bool().unwrap_or(false);
        if let Some(name) = v["name"].as_str().map(sanitize_label).filter(|s| !s.is_empty()) {
            cfg.name = name;
        }
        if let Some(mode) = v["hosting_mode"].as_str().filter(|m| matches!(*m, "docker" | "reverse-proxy" | "bare")) {
            cfg.hosting_mode = mode.to_string();
        }
        if let Some(url) = v["public_url"].as_str() {
            cfg.public_url = sanitize_public_url(url);
        }
        cfg.open_join = v["open_join"].as_bool().unwrap_or(false);
        if let Some(arr) = v["members"].as_array() {
            let mut seen_emails = HashSet::new();
            for item in arr {
                if cfg.members.len() >= MAX_ORG_MEMBERS {
                    break;
                }
                if let Some(m) = Member::from_json(item)
                    && seen_emails.insert(m.email.clone())
                {
                    cfg.members.push(m);
                }
            }
        }
        if v["features"].is_object() {
            cfg.features = OrgFeatures::from_json(&v["features"]);
        }
        if v["providers"].is_object() {
            cfg.providers = ProviderToggles::from_json(&v["providers"]);
        }
        if v["provider_keys"].is_object() {
            cfg.provider_keys = ProviderKeys::from_json(&v["provider_keys"]);
        }
        if v["google_oauth"].is_object() {
            cfg.google_oauth = GoogleOAuthConfig {
                client_id: v["google_oauth"]["client_id"].as_str().unwrap_or_default().trim().to_string(),
                client_secret: v["google_oauth"]["client_secret"].as_str().unwrap_or_default().trim().to_string(),
            };
        }
        if v["git"].is_object() {
            cfg.git = GitConfig {
                github_token: v["git"]["github_token"].as_str().unwrap_or_default().trim().to_string(),
                user_name: sanitize_label(v["git"]["user_name"].as_str().unwrap_or_default()),
                user_email: v["git"]["user_email"].as_str().unwrap_or_default().trim().to_string(),
            };
        }
        cfg
    }
}

#[derive(Clone, Debug)]
pub struct AuthenticatedUser {
    pub id: String,
    pub email: String,
    pub name: String,
    pub role: String,
    pub enabled: bool,
}

impl AuthenticatedUser {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "email": self.email,
            "name": self.name,
            "role": self.role,
            "enabled": self.enabled,
        })
    }
}

#[derive(Clone, Debug)]
pub struct OAuthStateClaims {
    pub next: String,
    pub client: String, // "web" | "desktop"
}

#[derive(Clone, Debug)]
pub struct OrgBroadcast {
    pub org: Value,
    pub revoked_emails: Vec<String>,
}

impl OrgBroadcast {
    pub fn to_ws_json(&self, active_ws_clients: usize) -> Value {
        json!({
            "type": "org_update",
            "org": self.org,
            "revoked_emails": self.revoked_emails,
            "active_ws_clients": active_ws_clients,
        })
    }
}

#[derive(Clone, Debug)]
pub struct SetupSubmission {
    pub hosting_mode: String,
    pub public_url: String,
    pub org_name: String,
    pub admin_email: String,
    pub admin_name: String,
    pub open_join: bool,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub provider_keys: ProviderKeys,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
}

impl ApiError {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

pub struct OrgStore {
    dir: PathBuf,
    hmac_key: [u8; 32],
    state: Mutex<OrgConfig>,
    pending_oauth_nonces: Mutex<HashMap<String, u64>>,
    setup_required_override: Mutex<bool>,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn random_token(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| e.to_string())?;
    Ok(B64.encode(buf))
}

/// Constant-time byte slice equality using `std::hint::black_box` to avoid
/// early-exit timing leaks when verifying HMAC signatures or secrets.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let len_diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    let mut diff = len_diff;
    for i in 0..max_len {
        let ab = *a.get(i).unwrap_or(&0);
        let bb = *b.get(i).unwrap_or(&0);
        diff |= usize::from(std::hint::black_box(ab ^ bb));
    }
    std::hint::black_box(diff) == 0
}

/// Pure RFC 2104 HMAC-SHA256 using `sha2::Sha256`.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut k_pad = [0u8; BLOCK];
    if key.len() > BLOCK {
        let digest = Sha256::digest(key);
        k_pad[..32].copy_from_slice(&digest);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }
    let mut i_pad = [0x36u8; BLOCK];
    let mut o_pad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        i_pad[i] ^= k_pad[i];
        o_pad[i] ^= k_pad[i];
    }
    let mut inner = Sha256::new();
    inner.update(i_pad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(o_pad);
    outer.update(inner_hash);
    let out = outer.finalize();
    let mut result = [0u8; 32];
    result.copy_from_slice(&out);
    result
}

pub fn write_private_atomic(path: &Path, content: &str) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| "invalid target path".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    #[cfg(unix)]
    {
        let _ = std::fs::set_permissions(parent, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    }
    let suffix = random_token(8)?;
    let tmp = parent.join(format!(".tmp-{suffix}"));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let write_res = open.open(&tmp).and_then(|mut f| {
        f.write_all(content.as_bytes())?;
        f.sync_all()
    });
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{}: {e}", path.display()));
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

pub fn normalize_email(raw: &str) -> Option<String> {
    let email = raw.trim().to_ascii_lowercase();
    if email.is_empty() || email.len() > 254 || email.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let mut parts = email.split('@');
    let local = parts.next()?;
    let domain = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if local.is_empty() || domain.len() < 3 || !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.') {
        return None;
    }
    Some(email)
}

pub fn sanitize_label(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(80)
        .collect()
}

pub fn sanitize_public_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return String::new();
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

pub fn mask_secret(secret: Option<&str>) -> Value {
    let Some(s) = secret.map(str::trim).filter(|s| !s.is_empty()) else {
        return Value::Null;
    };
    let chars: Vec<char> = s.chars().collect();
    if chars.len() >= 8 {
        let tail: String = chars[chars.len() - 4..].iter().collect();
        json!(format!("••••{tail}"))
    } else {
        json!("••••")
    }
}

/// Reads optional comma-separated extra allowed origins from `VOUY_ALLOWED_ORIGINS`.
pub fn extra_allowed_origins() -> Vec<String> {
    let Ok(raw) = std::env::var("VOUY_ALLOWED_ORIGINS") else {
        return Vec::new();
    };
    raw.split(',')
        .filter_map(|item| {
            let trimmed = item.trim().trim_end_matches('/');
            if trimmed.is_empty()
                || trimmed.len() > 256
                || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
            {
                return None;
            }
            let lower = trimmed.to_ascii_lowercase();
            let rest = lower
                .strip_prefix("https://")
                .or_else(|| lower.strip_prefix("http://"))?;
            if rest.is_empty() || rest.contains('/') || rest.contains('?') || rest.contains('#') {
                return None;
            }
            Some(lower)
        })
        .collect()
}

pub fn validate_next_url(raw: Option<&str>, public_url: &str) -> String {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return "/admin".to_string();
    };
    if raw.len() > 512 || raw.chars().any(|c| c.is_control() || c.is_whitespace()) || raw.contains('\\') {
        return "/admin".to_string();
    }
    if raw.starts_with('/') && !raw.starts_with("//") {
        return raw.to_string();
    }
    let lower = raw.to_ascii_lowercase();
    let allowed_public = !public_url.is_empty() && lower.starts_with(&public_url.to_ascii_lowercase());
    let allowed_extra = extra_allowed_origins()
        .iter()
        .any(|o| lower == *o || lower.starts_with(&format!("{o}/")));
    let allowed_beta = lower.starts_with("https://vo.uy/")
        || lower == "https://vo.uy"
        || lower.starts_with("https://web.vo.uy/")
        || lower == "https://web.vo.uy"
        || lower.starts_with("http://localhost:")
        || lower.starts_with("http://127.0.0.1:")
        || lower.starts_with("https://localhost:")
        || lower.starts_with("https://127.0.0.1:");
    if allowed_public || allowed_extra || allowed_beta {
        raw.to_string()
    } else {
        "/admin".to_string()
    }
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = &input[i + 1..i + 3];
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let mut parts = pair.splitn(2, '=');
        let k = url_decode(parts.next().unwrap_or_default());
        let v = url_decode(parts.next().unwrap_or_default());
        if !k.is_empty() {
            map.insert(k, v);
        }
    }
    map
}

impl OrgStore {
    pub fn open(data: &Path) -> Result<Self, String> {
        let dir = data.join("org");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        #[cfg(unix)]
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .map_err(|e| format!("{}: {e}", dir.display()))?;

        let hmac_key = Self::load_or_create_hmac_key(&dir.join("hmac.key"))?;
        let config_path = dir.join("org.json");
        let mut config = match std::fs::read_to_string(&config_path) {
            Ok(text) => {
                let v: Value = serde_json::from_str(&text)
                    .map_err(|e| format!("{} is not valid JSON: {e}", config_path.display()))?;
                OrgConfig::from_storage_json(&v)
            }
            Err(_) => OrgConfig::default(),
        };

        // Optional bootstrap from env vars when org.json is not yet configured.
        let env_seeded = Self::seed_from_env(&mut config);
        if env_seeded {
            write_private_atomic(
                &config_path,
                &serde_json::to_string_pretty(&config.to_storage_json()).unwrap_or_default(),
            )?;
        }

        let setup_required = std::env::var("VOUY_SETUP_REQUIRED")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

        Ok(Self {
            dir,
            hmac_key,
            state: Mutex::new(config),
            pending_oauth_nonces: Mutex::new(HashMap::new()),
            setup_required_override: Mutex::new(setup_required),
        })
    }

    fn seed_from_env(config: &mut OrgConfig) -> bool {
        if config.configured {
            return false;
        }
        let Some(admin_email) = std::env::var("VOUY_ADMIN_EMAIL")
            .ok()
            .and_then(|e| normalize_email(&e))
        else {
            return false;
        };
        if let Ok(name) = std::env::var("VOUY_ORG_NAME") {
            let s = sanitize_label(&name);
            if !s.is_empty() {
                config.name = s;
            }
        }
        if let Ok(host) = std::env::var("VOUY_HOST")
            && !host.trim().is_empty()
        {
            config.public_url = sanitize_public_url(&host);
        }
        if let Ok(cid) = std::env::var("GOOGLE_CLIENT_ID") {
            config.google_oauth.client_id = cid.trim().to_string();
        }
        if let Ok(sec) = std::env::var("GOOGLE_CLIENT_SECRET") {
            config.google_oauth.client_secret = sec.trim().to_string();
        }
        if !config.members.iter().any(|m| m.email == admin_email) && config.members.len() < MAX_ORG_MEMBERS {
            let id = format!("mem_{}", random_token(9).unwrap_or_else(|_| "admin".into()));
            config.members.push(Member {
                id,
                email: admin_email.clone(),
                name: admin_email.split('@').next().unwrap_or("Admin").to_string(),
                role: "admin".to_string(),
                enabled: true,
                created_at: now(),
                last_seen: 0,
            });
        }
        config.configured = true;
        true
    }

    fn load_or_create_hmac_key(path: &Path) -> Result<[u8; 32], String> {
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(bytes) = B64.decode(text.trim())
            && bytes.len() == 32
        {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Ok(key);
        }
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|e| e.to_string())?;
        write_private_atomic(path, &B64.encode(key))?;
        Ok(key)
    }

    fn persist_locked(&self, cfg: &OrgConfig) -> Result<(), String> {
        let json_str = serde_json::to_string_pretty(&cfg.to_storage_json()).map_err(|e| e.to_string())?;
        write_private_atomic(&self.dir.join("org.json"), &json_str)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn is_configured(&self) -> bool {
        self.state.lock().map(|g| g.configured).unwrap_or(false)
    }

    pub fn setup_allowed(&self) -> bool {
        let configured = self.is_configured();
        let forced = self.setup_required_override.lock().map(|g| *g).unwrap_or(false);
        !configured || forced
    }

    pub fn snapshot(&self) -> OrgConfig {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn effective_provider_env(&self) -> Vec<(String, String)> {
        let cfg = self.snapshot();
        let mut out = Vec::new();
        let pairs = [
            ("anthropic", cfg.providers.anthropic, "ANTHROPIC_API_KEY"),
            ("openai", cfg.providers.openai, "OPENAI_API_KEY"),
            ("gemini", cfg.providers.gemini, "GEMINI_API_KEY"),
            ("openrouter", cfg.providers.openrouter, "OPENROUTER_API_KEY"),
            ("deepseek", cfg.providers.deepseek, "DEEPSEEK_API_KEY"),
        ];
        for (name, enabled, env_var) in pairs {
            if enabled && let Some(val) = cfg.provider_keys.effective_key(name) {
                out.push((env_var.to_string(), val));
            }
        }
        let git_name = cfg.git.effective_user_name();
        let git_email = cfg.git.effective_user_email();
        out.push(("GIT_AUTHOR_NAME".to_string(), git_name.clone()));
        out.push(("GIT_COMMITTER_NAME".to_string(), git_name));
        out.push(("GIT_AUTHOR_EMAIL".to_string(), git_email.clone()));
        out.push(("GIT_COMMITTER_EMAIL".to_string(), git_email));
        if let Some(tok) = cfg.git.effective_github_token() {
            out.push(("GITHUB_TOKEN".to_string(), tok.clone()));
            out.push(("GH_TOKEN".to_string(), tok));
        }
        out
    }

    /// Saves initial setup configuration (CLI wizard or one-time Web `/setup`)
    /// and returns `(admin_session_token, org_broadcast)`.
    pub fn apply_setup(&self, sub: SetupSubmission, force: bool) -> Result<(String, OrgBroadcast), ApiError> {
        if !force && !self.setup_allowed() {
            return Err(ApiError::new(403, "Setup has already been completed."));
        }
        let email = normalize_email(&sub.admin_email)
            .ok_or_else(|| ApiError::new(400, "Please enter a valid admin email address."))?;
        let mode = match sub.hosting_mode.trim() {
            "docker" | "reverse-proxy" | "bare" => sub.hosting_mode.trim().to_string(),
            _ => "docker".to_string(),
        };
        let org_name = {
            let s = sanitize_label(&sub.org_name);
            if s.is_empty() { "Vouy Organization".to_string() } else { s }
        };
        let admin_name = {
            let s = sanitize_label(&sub.admin_name);
            if s.is_empty() {
                email.split('@').next().unwrap_or("Admin").to_string()
            } else {
                s
            }
        };

        let mut guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;
        guard.configured = true;
        guard.hosting_mode = mode;
        guard.public_url = sanitize_public_url(&sub.public_url);
        guard.name = org_name;
        guard.open_join = sub.open_join;
        if !sub.google_client_id.trim().is_empty() {
            guard.google_oauth.client_id = sub.google_client_id.trim().to_string();
        }
        if !sub.google_client_secret.trim().is_empty() {
            guard.google_oauth.client_secret = sub.google_client_secret.trim().to_string();
        }
        if !sub.provider_keys.anthropic.trim().is_empty() {
            guard.provider_keys.anthropic = sub.provider_keys.anthropic.trim().to_string();
        }
        if !sub.provider_keys.openai.trim().is_empty() {
            guard.provider_keys.openai = sub.provider_keys.openai.trim().to_string();
        }
        if !sub.provider_keys.gemini.trim().is_empty() {
            guard.provider_keys.gemini = sub.provider_keys.gemini.trim().to_string();
        }
        if !sub.provider_keys.openrouter.trim().is_empty() {
            guard.provider_keys.openrouter = sub.provider_keys.openrouter.trim().to_string();
        }

        let admin_member = if let Some(existing) = guard.members.iter_mut().find(|m| m.email == email) {
            existing.role = "admin".to_string();
            existing.enabled = true;
            if existing.name.is_empty() {
                existing.name = admin_name;
            }
            existing.clone()
        } else {
            if guard.members.len() >= MAX_ORG_MEMBERS {
                return Err(ApiError::new(403, format!("Org seat limit reached ({MAX_ORG_MEMBERS}/{MAX_ORG_MEMBERS})")));
            }
            let id = format!(
                "mem_{}",
                random_token(9).map_err(|e| ApiError::new(500, e))?
            );
            let m = Member {
                id,
                email,
                name: admin_name,
                role: "admin".to_string(),
                enabled: true,
                created_at: now(),
                last_seen: now(),
            };
            guard.members.push(m.clone());
            m
        };

        self.persist_locked(&guard).map_err(|e| ApiError::new(500, e))?;
        let env_text = build_secrets_env(&guard);
        let _ = write_private_atomic(&self.dir.join("secrets.env"), &env_text);
        let broadcast = OrgBroadcast {
            org: guard.public_summary_json(),
            revoked_emails: Vec::new(),
        };
        drop(guard);

        if let Ok(mut req) = self.setup_required_override.lock() {
            *req = false;
        }

        let token = self
            .mint_session_token(&admin_member)
            .map_err(|e| ApiError::new(500, e))?;
        Ok((token, broadcast))
    }

    /// Mints an HMAC-SHA256 signed session token (`vs1.<payload>.<sig>`).
    pub fn mint_session_token(&self, member: &Member) -> Result<String, String> {
        let issued = now();
        let jti = random_token(12)?;
        let payload = json!({
            "sub": member.id,
            "email": member.email,
            "role": member.role,
            "iat": issued,
            "exp": issued.saturating_add(SESSION_TTL_SECS),
            "jti": jti,
        });
        let payload_b64 = B64.encode(payload.to_string().as_bytes());
        let signing_input = format!("vs1.{payload_b64}");
        let sig = hmac_sha256(&self.hmac_key, signing_input.as_bytes());
        Ok(format!("{signing_input}.{}", B64.encode(sig)))
    }

    /// Verifies signature (constant-time), expiration, and live member status.
    pub fn verify_session_token(&self, token: &str) -> Result<AuthenticatedUser, ApiError> {
        let token = token.trim();
        let mut parts = token.split('.');
        let prefix = parts.next().unwrap_or_default();
        let payload_b64 = parts.next().unwrap_or_default();
        let sig_b64 = parts.next().unwrap_or_default();
        if prefix != "vs1" || payload_b64.is_empty() || sig_b64.is_empty() || parts.next().is_some() {
            return Err(ApiError::new(401, "Invalid session token."));
        }
        let provided_sig = B64
            .decode(sig_b64)
            .map_err(|_| ApiError::new(401, "Invalid session signature."))?;
        let signing_input = format!("vs1.{payload_b64}");
        let expected_sig = hmac_sha256(&self.hmac_key, signing_input.as_bytes());
        if !ct_eq(&provided_sig, &expected_sig) {
            return Err(ApiError::new(401, "Invalid session signature."));
        }
        let payload_bytes = B64
            .decode(payload_b64)
            .map_err(|_| ApiError::new(401, "Malformed session payload."))?;
        let payload: Value = serde_json::from_slice(&payload_bytes)
            .map_err(|_| ApiError::new(401, "Malformed session payload."))?;
        let exp = payload["exp"].as_u64().unwrap_or(0);
        if now() >= exp {
            return Err(ApiError::new(401, "Session expired. Sign in again."));
        }
        let sub = payload["sub"].as_str().unwrap_or_default();
        let email = payload["email"].as_str().unwrap_or_default();
        if sub.is_empty() || email.is_empty() {
            return Err(ApiError::new(401, "Malformed session claims."));
        }

        let guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;
        let member = guard
            .members
            .iter()
            .find(|m| m.id == sub && m.email == email)
            .ok_or_else(|| ApiError::new(401, "Member no longer exists in this organization."))?;

        if !member.enabled {
            return Err(ApiError::new(403, "Account disabled by organization admin."));
        }

        Ok(AuthenticatedUser {
            id: member.id.clone(),
            email: member.email.clone(),
            name: member.name.clone(),
            role: member.role.clone(),
            enabled: member.enabled,
        })
    }

    /// Mints a signed admin token for the first active admin (used by CLI helper).
    pub fn mint_first_admin_token(&self) -> Result<(String, String), ApiError> {
        let guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;
        let admin = guard
            .members
            .iter()
            .find(|m| m.role == "admin" && m.enabled)
            .cloned()
            .ok_or_else(|| ApiError::new(404, "No active admin configured. Run `vouy-server setup` first."))?;
        drop(guard);
        let token = self.mint_session_token(&admin).map_err(|e| ApiError::new(500, e))?;
        Ok((admin.email, token))
    }

    /// Generates an HMAC-SHA256 signed single-use CSRF `state` token for Google OAuth.
    pub fn create_oauth_state(&self, next: Option<&str>, client: Option<&str>) -> Result<(String, String), ApiError> {
        let cfg = self.snapshot();
        let safe_next = validate_next_url(next, &cfg.public_url);
        let safe_client = if client == Some("desktop") { "desktop" } else { "web" };
        let nonce = random_token(18).map_err(|e| ApiError::new(500, e))?;
        let exp = now().saturating_add(OAUTH_STATE_TTL_SECS);
        let payload = json!({
            "nonce": nonce,
            "next": safe_next,
            "client": safe_client,
            "exp": exp,
        });
        let payload_b64 = B64.encode(payload.to_string().as_bytes());
        let signing_input = format!("st1.{payload_b64}");
        let sig = hmac_sha256(&self.hmac_key, signing_input.as_bytes());
        let state = format!("{signing_input}.{}", B64.encode(sig));

        if let Ok(mut pending) = self.pending_oauth_nonces.lock() {
            let current = now();
            pending.retain(|_, e| *e > current);
            pending.insert(nonce.clone(), exp);
        }

        Ok((state, nonce))
    }

    /// Verifies and consumes an OAuth CSRF `state` token.
    pub fn verify_oauth_state(&self, state: &str, cookie_nonce: Option<&str>) -> Result<OAuthStateClaims, ApiError> {
        let mut parts = state.trim().split('.');
        let prefix = parts.next().unwrap_or_default();
        let payload_b64 = parts.next().unwrap_or_default();
        let sig_b64 = parts.next().unwrap_or_default();
        if prefix != "st1" || payload_b64.is_empty() || sig_b64.is_empty() || parts.next().is_some() {
            return Err(ApiError::new(400, "Invalid OAuth state parameter."));
        }
        let provided_sig = B64
            .decode(sig_b64)
            .map_err(|_| ApiError::new(400, "Invalid OAuth state signature."))?;
        let signing_input = format!("st1.{payload_b64}");
        let expected_sig = hmac_sha256(&self.hmac_key, signing_input.as_bytes());
        if !ct_eq(&provided_sig, &expected_sig) {
            return Err(ApiError::new(400, "Invalid OAuth state signature."));
        }
        let payload_bytes = B64
            .decode(payload_b64)
            .map_err(|_| ApiError::new(400, "Malformed OAuth state."))?;
        let payload: Value = serde_json::from_slice(&payload_bytes)
            .map_err(|_| ApiError::new(400, "Malformed OAuth state."))?;
        let exp = payload["exp"].as_u64().unwrap_or(0);
        if now() >= exp {
            return Err(ApiError::new(400, "OAuth sign-in expired. Please try again."));
        }
        let nonce = payload["nonce"].as_str().unwrap_or_default().to_string();
        if nonce.is_empty() {
            return Err(ApiError::new(400, "Missing OAuth state nonce."));
        }

        // Strict double-submit cookie check prevents login-CSRF.
        let cn = cookie_nonce
            .filter(|c| !c.is_empty())
            .ok_or_else(|| ApiError::new(400, "Missing OAuth state cookie."))?;
        if !ct_eq(cn.as_bytes(), nonce.as_bytes()) {
            return Err(ApiError::new(400, "OAuth state cookie mismatch."));
        }

        // Single-use nonce check prevents replay attacks.
        let mut pending = self
            .pending_oauth_nonces
            .lock()
            .map_err(|_| ApiError::new(500, "State lock error"))?;
        let current = now();
        pending.retain(|_, e| *e > current);
        if pending.remove(&nonce).is_none() {
            return Err(ApiError::new(400, "OAuth state was already used or expired."));
        }
        drop(pending);

        let cfg = self.snapshot();
        let next = validate_next_url(payload["next"].as_str(), &cfg.public_url);
        let client = if payload["client"].as_str() == Some("desktop") {
            "desktop".to_string()
        } else {
            "web".to_string()
        };

        Ok(OAuthStateClaims { next, client })
    }

    /// Resolves a verified Google login against org membership, enabled flag,
    /// and the hard 10-seat cap, returning `(user, signed_session_token, optional_broadcast)`.
    pub fn resolve_google_login(
        &self,
        raw_email: &str,
        raw_name: &str,
    ) -> Result<(AuthenticatedUser, String, Option<OrgBroadcast>), ApiError> {
        let email = normalize_email(raw_email)
            .ok_or_else(|| ApiError::new(400, "Google account did not return a valid email address."))?;
        let clean_name = sanitize_label(raw_name);
        let ts = now();

        let mut guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;
        if !guard.configured || guard.members.is_empty() {
            return Err(ApiError::new(
                403,
                "Server setup is not complete yet. Complete /setup or run vouy-server setup first.",
            ));
        }
        let mut changed_org = false;

        let member = if let Some(existing) = guard.members.iter_mut().find(|m| m.email == email) {
            if !existing.enabled {
                return Err(ApiError::new(403, "Account disabled by organization admin."));
            }
            existing.last_seen = ts;
            if !clean_name.is_empty() {
                existing.name = clean_name;
            }
            existing.clone()
        } else {
            if guard.members.len() >= MAX_ORG_MEMBERS {
                return Err(ApiError::new(
                    403,
                    format!("Org seat limit reached ({MAX_ORG_MEMBERS}/{MAX_ORG_MEMBERS})"),
                ));
            }
            if !guard.open_join {
                return Err(ApiError::new(
                    403,
                    "You are not invited to this organization. Ask an admin to add your email.",
                ));
            }
            let id = format!("mem_{}", random_token(9).map_err(|e| ApiError::new(500, e))?);
            let name = if clean_name.is_empty() {
                email.split('@').next().unwrap_or("Member").to_string()
            } else {
                clean_name
            };
            let m = Member {
                id,
                email,
                name,
                role: "member".to_string(),
                enabled: true,
                created_at: ts,
                last_seen: ts,
            };
            guard.members.push(m.clone());
            changed_org = true;
            m
        };

        self.persist_locked(&guard).map_err(|e| ApiError::new(500, e))?;
        let broadcast = changed_org.then(|| OrgBroadcast {
            org: guard.public_summary_json(),
            revoked_emails: Vec::new(),
        });
        drop(guard);

        let token = self.mint_session_token(&member).map_err(|e| ApiError::new(500, e))?;
        let user = AuthenticatedUser {
            id: member.id,
            email: member.email,
            name: member.name,
            role: member.role,
            enabled: member.enabled,
        };
        Ok((user, token, broadcast))
    }

    pub fn add_member(
        &self,
        raw_email: &str,
        raw_name: Option<&str>,
        raw_role: Option<&str>,
    ) -> Result<(Member, OrgBroadcast), ApiError> {
        let email = normalize_email(raw_email)
            .ok_or_else(|| ApiError::new(400, "Enter a valid email address."))?;
        let role = match raw_role.unwrap_or("member").trim() {
            "admin" => "admin".to_string(),
            "member" | "" => "member".to_string(),
            _ => return Err(ApiError::new(400, "Role must be 'admin' or 'member'.")),
        };

        let mut guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;
        if guard.members.iter().any(|m| m.email == email) {
            return Err(ApiError::new(409, "A member with this email already exists."));
        }
        if guard.members.len() >= MAX_ORG_MEMBERS {
            return Err(ApiError::new(
                403,
                format!("Org seat limit reached ({MAX_ORG_MEMBERS}/{MAX_ORG_MEMBERS})"),
            ));
        }

        let clean_name = raw_name.map(sanitize_label).unwrap_or_default();
        let name = if clean_name.is_empty() {
            email.split('@').next().unwrap_or("Member").to_string()
        } else {
            clean_name
        };
        let id = format!("mem_{}", random_token(9).map_err(|e| ApiError::new(500, e))?);
        let member = Member {
            id,
            email,
            name,
            role,
            enabled: true,
            created_at: now(),
            last_seen: 0,
        };
        guard.members.push(member.clone());
        guard.configured = true;
        self.persist_locked(&guard).map_err(|e| ApiError::new(500, e))?;
        let broadcast = OrgBroadcast {
            org: guard.public_summary_json(),
            revoked_emails: Vec::new(),
        };
        Ok((member, broadcast))
    }

    pub fn update_member(
        &self,
        id: &str,
        enabled: Option<bool>,
        role: Option<&str>,
        name: Option<&str>,
    ) -> Result<(Member, OrgBroadcast), ApiError> {
        let mut guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;
        let idx = guard
            .members
            .iter()
            .position(|m| m.id == id)
            .ok_or_else(|| ApiError::new(404, "Member not found."))?;

        let new_role = match role {
            Some("admin") => Some("admin".to_string()),
            Some("member") => Some("member".to_string()),
            Some(_) => return Err(ApiError::new(400, "Role must be 'admin' or 'member'.")),
            None => None,
        };

        let active_admins = guard
            .members
            .iter()
            .filter(|m| m.role == "admin" && m.enabled)
            .count();
        let target = &guard.members[idx];
        let is_active_admin = target.role == "admin" && target.enabled;
        let would_disable = enabled == Some(false);
        let would_demote = new_role.as_deref() == Some("member");
        if is_active_admin && active_admins <= 1 && (would_disable || would_demote) {
            return Err(ApiError::new(400, "Cannot disable or demote the last active admin."));
        }

        let was_enabled = guard.members[idx].enabled;
        if let Some(en) = enabled {
            guard.members[idx].enabled = en;
        }
        if let Some(r) = new_role {
            guard.members[idx].role = r;
        }
        if let Some(n) = name {
            let clean = sanitize_label(n);
            if !clean.is_empty() {
                guard.members[idx].name = clean;
            }
        }
        let updated = guard.members[idx].clone();
        let revoked_emails = if was_enabled && !updated.enabled {
            vec![updated.email.clone()]
        } else {
            Vec::new()
        };

        self.persist_locked(&guard).map_err(|e| ApiError::new(500, e))?;
        let broadcast = OrgBroadcast {
            org: guard.public_summary_json(),
            revoked_emails,
        };
        Ok((updated, broadcast))
    }

    pub fn delete_member(&self, id: &str) -> Result<(String, OrgBroadcast), ApiError> {
        let mut guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;
        let idx = guard
            .members
            .iter()
            .position(|m| m.id == id)
            .ok_or_else(|| ApiError::new(404, "Member not found."))?;

        let active_admins = guard
            .members
            .iter()
            .filter(|m| m.role == "admin" && m.enabled)
            .count();
        let target = &guard.members[idx];
        if target.role == "admin" && target.enabled && active_admins <= 1 {
            return Err(ApiError::new(400, "Cannot remove the last active admin."));
        }

        let removed = guard.members.remove(idx);
        self.persist_locked(&guard).map_err(|e| ApiError::new(500, e))?;
        let broadcast = OrgBroadcast {
            org: guard.public_summary_json(),
            revoked_emails: vec![removed.email.clone()],
        };
        Ok((removed.email, broadcast))
    }

    pub fn update_settings(&self, patch: &Value) -> Result<OrgBroadcast, ApiError> {
        let mut guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;

        if let Some(name) = patch["name"].as_str() {
            let clean = sanitize_label(name);
            if !clean.is_empty() {
                guard.name = clean;
            }
        }
        if let Some(url) = patch["public_url"].as_str() {
            guard.public_url = sanitize_public_url(url);
        }
        if let Some(mode) = patch["hosting_mode"].as_str()
            && matches!(mode, "docker" | "reverse-proxy" | "bare")
        {
            guard.hosting_mode = mode.to_string();
        }
        if let Some(open_join) = patch["open_join"].as_bool() {
            guard.open_join = open_join;
        }
        if let Some(f) = patch.get("features").and_then(Value::as_object) {
            if let Some(v) = f.get("allow_web_beta").and_then(Value::as_bool) {
                guard.features.allow_web_beta = v;
            }
            if let Some(v) = f.get("allow_desktop_app").and_then(Value::as_bool) {
                guard.features.allow_desktop_app = v;
            }
            if let Some(v) = f.get("allow_terminal").and_then(Value::as_bool) {
                guard.features.allow_terminal = v;
            }
            if let Some(v) = f.get("allow_browser_preview").and_then(Value::as_bool) {
                guard.features.allow_browser_preview = v;
            }
            if let Some(v) = f.get("allow_glide").and_then(Value::as_bool) {
                guard.features.allow_glide = v;
            }
        }
        if let Some(p) = patch.get("providers").and_then(Value::as_object) {
            if let Some(v) = p.get("anthropic").and_then(Value::as_bool) {
                guard.providers.anthropic = v;
            }
            if let Some(v) = p.get("openai").and_then(Value::as_bool) {
                guard.providers.openai = v;
            }
            if let Some(v) = p.get("gemini").and_then(Value::as_bool) {
                guard.providers.gemini = v;
            }
            if let Some(v) = p.get("openrouter").and_then(Value::as_bool) {
                guard.providers.openrouter = v;
            }
            if let Some(v) = p.get("deepseek").and_then(Value::as_bool) {
                guard.providers.deepseek = v;
            }
        }
        if let Some(keys) = patch.get("provider_keys").and_then(Value::as_object) {
            if let Some(v) = keys.get("anthropic").and_then(Value::as_str) {
                guard.provider_keys.anthropic = v.trim().to_string();
            }
            if let Some(v) = keys.get("openai").and_then(Value::as_str) {
                guard.provider_keys.openai = v.trim().to_string();
            }
            if let Some(v) = keys.get("gemini").and_then(Value::as_str) {
                guard.provider_keys.gemini = v.trim().to_string();
            }
            if let Some(v) = keys.get("openrouter").and_then(Value::as_str) {
                guard.provider_keys.openrouter = v.trim().to_string();
            }
            if let Some(v) = keys.get("deepseek").and_then(Value::as_str) {
                guard.provider_keys.deepseek = v.trim().to_string();
            }
        }
        if let Some(g) = patch.get("google_oauth").and_then(Value::as_object) {
            if let Some(v) = g.get("client_id").and_then(Value::as_str) {
                guard.google_oauth.client_id = v.trim().to_string();
            }
            if let Some(v) = g.get("client_secret").and_then(Value::as_str) {
                guard.google_oauth.client_secret = v.trim().to_string();
            }
        }
        if let Some(git) = patch.get("git").and_then(Value::as_object) {
            if let Some(v) = git.get("github_token").and_then(Value::as_str) {
                guard.git.github_token = v.trim().to_string();
            }
            if let Some(v) = git.get("user_name").and_then(Value::as_str) {
                guard.git.user_name = sanitize_label(v);
            }
            if let Some(v) = git.get("user_email").and_then(Value::as_str) {
                guard.git.user_email = v.trim().to_string();
            }
        }

        self.persist_locked(&guard).map_err(|e| ApiError::new(500, e))?;
        let env_text = build_secrets_env(&guard);
        let _ = write_private_atomic(&self.dir.join("secrets.env"), &env_text);

        Ok(OrgBroadcast {
            org: guard.public_summary_json(),
            revoked_emails: Vec::new(),
        })
    }

    pub fn admin_state_json(&self, active_ws_clients: usize, devices: Vec<String>, fallback_origin: Option<&str>) -> Value {
        let cfg = self.snapshot();
        json!({
            "ok": true,
            "org": cfg.admin_summary_json(fallback_origin),
            "members": cfg.members.iter().map(Member::to_json).collect::<Vec<_>>(),
            "active_ws_clients": active_ws_clients,
            "devices": devices,
        })
    }
}

pub fn build_secrets_env(cfg: &OrgConfig) -> String {
    let mut lines = Vec::new();
    lines.push("# Generated by vouy-server setup (0600 private)".to_string());
    let host = cfg
        .public_url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/');
    if !host.is_empty() {
        lines.push(format!("VOUY_HOST={host}"));
    }
    if cfg.hosting_mode == "reverse-proxy" {
        lines.push("VOUY_PROXIED=1".to_string());
    }
    lines.push(format!("VOUY_ORG_NAME={}", cfg.name.replace('\n', " ")));
    if let Some(admin) = cfg.members.iter().find(|m| m.role == "admin") {
        lines.push(format!("VOUY_ADMIN_EMAIL={}", admin.email));
    }
    if !cfg.google_oauth.client_id.is_empty() {
        lines.push(format!("GOOGLE_CLIENT_ID={}", cfg.google_oauth.client_id));
    }
    if !cfg.google_oauth.client_secret.is_empty() {
        lines.push(format!("GOOGLE_CLIENT_SECRET={}", cfg.google_oauth.client_secret));
    }
    if !cfg.provider_keys.anthropic.is_empty() {
        lines.push(format!("ANTHROPIC_API_KEY={}", cfg.provider_keys.anthropic));
    }
    if !cfg.provider_keys.openai.is_empty() {
        lines.push(format!("OPENAI_API_KEY={}", cfg.provider_keys.openai));
    }
    if !cfg.provider_keys.gemini.is_empty() {
        lines.push(format!("GEMINI_API_KEY={}", cfg.provider_keys.gemini));
    }
    if !cfg.provider_keys.openrouter.is_empty() {
        lines.push(format!("OPENROUTER_API_KEY={}", cfg.provider_keys.openrouter));
    }
    if !cfg.provider_keys.deepseek.is_empty() {
        lines.push(format!("DEEPSEEK_API_KEY={}", cfg.provider_keys.deepseek));
    }
    if !cfg.git.github_token.is_empty() {
        lines.push(format!("GITHUB_TOKEN={}", cfg.git.github_token));
    }
    if !cfg.git.user_name.is_empty() {
        lines.push(format!("GIT_AUTHOR_NAME={}", cfg.git.user_name));
    }
    if !cfg.git.user_email.is_empty() {
        lines.push(format!("GIT_AUTHOR_EMAIL={}", cfg.git.user_email));
    }
    lines.push(String::new());
    lines.join("\n")
}

/// Builds the Google OAuth 2.0 authorization redirect URL.
pub fn google_auth_url(client_id: &str, callback_url: &str, state: &str) -> String {
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&state={}&access_type=online&prompt=select_account",
        url_encode(client_id),
        url_encode(callback_url),
        url_encode("openid email profile"),
        url_encode(state),
    )
}

/// Exchanges an authorization code with Google over strict HTTPS (`curl --proto =https`),
/// passing secrets via stdin so they never appear in process arguments.
pub async fn exchange_google_code(
    code: &str,
    client_id: &str,
    client_secret: &str,
    callback_url: &str,
) -> Result<(String, String), ApiError> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    use tokio::process::Command;

    let body = format!(
        "code={}&client_id={}&client_secret={}&redirect_uri={}&grant_type=authorization_code",
        url_encode(code),
        url_encode(client_id),
        url_encode(client_secret),
        url_encode(callback_url),
    );

    let mut token_cmd = Command::new("curl");
    token_cmd
        .args([
            "-sS",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "0",
            "--connect-timeout",
            "10",
            "--max-time",
            "15",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/x-www-form-urlencoded",
            "--data-binary",
            "@-",
            "https://oauth2.googleapis.com/token",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = token_cmd
        .spawn()
        .map_err(|e| ApiError::new(502, format!("Could not invoke HTTPS client: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(body.as_bytes()).await;
    }
    let output = child
        .wait_with_output()
        .await
        .map_err(|e| ApiError::new(502, format!("Google token exchange failed: {e}")))?;
    if !output.status.success() {
        return Err(ApiError::new(502, "Google token exchange request failed."));
    }
    let token_json: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| ApiError::new(502, "Invalid JSON returned by Google token endpoint."))?;
    let access_token = token_json["access_token"]
        .as_str()
        .filter(|s| !s.is_empty() && !s.chars().any(|c| c.is_control() || c == '"'))
        .ok_or_else(|| ApiError::new(401, "Google did not issue an access token."))?;

    let mut info_cmd = Command::new("curl");
    info_cmd
        .args([
            "-sS",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "0",
            "--connect-timeout",
            "10",
            "--max-time",
            "15",
            "-K",
            "-",
            "https://openidconnect.googleapis.com/v1/userinfo",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut info_child = info_cmd
        .spawn()
        .map_err(|e| ApiError::new(502, format!("Could not invoke HTTPS client: {e}")))?;
    if let Some(mut stdin) = info_child.stdin.take() {
        let cfg_line = format!("header = \"Authorization: Bearer {access_token}\"\n");
        let _ = stdin.write_all(cfg_line.as_bytes()).await;
    }
    let info_out = info_child
        .wait_with_output()
        .await
        .map_err(|e| ApiError::new(502, format!("Google userinfo request failed: {e}")))?;
    if !info_out.status.success() {
        return Err(ApiError::new(502, "Google userinfo request failed."));
    }
    let info_json: Value = serde_json::from_slice(&info_out.stdout)
        .map_err(|_| ApiError::new(502, "Invalid JSON returned by Google userinfo."))?;

    let email_verified = info_json["email_verified"].as_bool().unwrap_or(false);
    if !email_verified {
        return Err(ApiError::new(403, "Google account email is not verified."));
    }
    let email = info_json["email"]
        .as_str()
        .and_then(normalize_email)
        .ok_or_else(|| ApiError::new(400, "Google account did not return a valid email."))?;
    let name = sanitize_label(info_json["name"].as_str().unwrap_or_default());
    Ok((email, name))
}

fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn render_desktop_token_html(email: &str, org_name: &str, token: &str) -> String {
    let email_e = html_escape(email);
    let org_e = html_escape(org_name);
    let token_e = html_escape(token);
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Vouy Desktop Connected</title>
<style>
*{{box-sizing:border-box}}
body{{margin:0;background:#0A0A0A;color:#FFFFFF;font-family:Geist,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px}}
.wrap{{width:100%;max-width:480px;background:#141414;border-radius:16px;padding:28px}}
h1{{margin:0 0 8px;font-size:22px;font-weight:700;letter-spacing:-0.02em}}
p{{margin:0 0 18px;color:#A1A1AA;font-size:14px;line-height:1.5}}
.tok{{width:100%;background:#0A0A0A;color:#FFFFFF;border:none;border-radius:12px;padding:12px 14px;font-family:inherit;font-size:13px;word-break:break-all;resize:none;outline:none}}
.row{{display:flex;gap:10px;margin-top:16px;flex-wrap:wrap}}
button,a.btn{{appearance:none;border:none;border-radius:9999px;padding:10px 18px;font-size:13px;font-weight:600;cursor:pointer;text-decoration:none;display:inline-flex;align-items:center;justify-content:center}}
.pri{{background:#FFFFFF;color:#0A0A0A}}
.sec{{background:#1E1E1E;color:#FFFFFF}}
</style>
</head>
<body>
<main class="wrap">
<h1>Signed in to {org_e}</h1>
<p>Authenticated as <strong>{email_e}</strong>. Copy this session token into the Vouy desktop app under Settings, Servers.</p>
<textarea id="tok" class="tok" rows="3" readonly>{token_e}</textarea>
<div class="row">
  <button class="pri" id="copy">Copy token</button>
  <a class="sec btn" href="/admin">Open Admin Panel</a>
</div>
</main>
<script>
document.getElementById('copy').onclick=function(){{
  var el=document.getElementById('tok');
  el.select();
  navigator.clipboard&&navigator.clipboard.writeText(el.value);
  this.textContent='Copied';
  setTimeout(()=>this.textContent='Copy token',1600);
}};
</script>
</body>
</html>"#
    )
}

pub fn render_error_html(title: &str, message: &str) -> String {
    let t = html_escape(title);
    let m = html_escape(message);
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{t}</title>
<style>
body{{margin:0;background:#0A0A0A;color:#FFFFFF;font-family:Geist,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px}}
.wrap{{width:100%;max-width:440px;background:#141414;border-radius:16px;padding:28px}}
h1{{margin:0 0 8px;font-size:20px;font-weight:700}}
p{{margin:0 0 18px;color:#A1A1AA;font-size:14px;line-height:1.5}}
a{{display:inline-block;background:#FFFFFF;color:#0A0A0A;border-radius:9999px;padding:10px 18px;font-size:13px;font-weight:600;text-decoration:none}}
</style>
</head>
<body><main class="wrap"><h1>{t}</h1><p>{m}</p><a href="/admin">Back to Admin</a></main></body>
</html>"#
    )
}

pub fn render_setup_html(default_origin: &str) -> String {
    let origin_e = html_escape(default_origin);
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Vouy Server Setup</title>
<style>
*{{box-sizing:border-box}}
body{{margin:0;background:#0A0A0A;color:#FFFFFF;font-family:Geist,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;font-variant-numeric:tabular-nums;min-height:100vh;padding:32px 20px}}
.wrap{{max-width:640px;margin:0 auto}}
h1{{margin:0 0 8px;font-size:28px;font-weight:700;letter-spacing:-0.03em}}
.sub{{margin:0 0 28px;color:#A1A1AA;font-size:14px}}
.sec{{background:#141414;border-radius:16px;padding:22px;margin-bottom:14px}}
.sec h2{{margin:0 0 14px;font-size:15px;font-weight:600}}
.grid{{display:grid;grid-template-columns:1fr 1fr;gap:12px}}
@media(max-width:600px){{.grid{{grid-template-columns:1fr}}}}
label{{display:block;font-size:12px;font-weight:500;color:#A1A1AA;margin:0 0 6px}}
input{{width:100%;background:#1E1E1E;color:#FFFFFF;border:none;border-radius:9999px;padding:11px 16px;font-family:inherit;font-size:14px;outline:none;margin-bottom:12px}}
input:focus{{background:#262626}}
.modes{{display:flex;gap:8px;flex-wrap:wrap;margin-bottom:14px}}
.mode{{border:none;border-radius:9999px;padding:9px 16px;font-size:13px;font-weight:600;cursor:pointer;background:#1E1E1E;color:#A1A1AA}}
.mode.on{{background:#FFFFFF;color:#0A0A0A}}
.hint{{font-size:12px;color:#A1A1AA;background:#0A0A0A;border-radius:12px;padding:10px 14px;margin:-4px 0 14px;word-break:break-all}}
.btn{{border:none;border-radius:9999px;padding:12px 24px;font-size:14px;font-weight:600;cursor:pointer;background:#FFFFFF;color:#0A0A0A}}
.btn:disabled{{opacity:.45;cursor:not-allowed}}
.err{{color:#F87171;font-size:13px;margin:10px 0 0}}
.ok{{background:#141414;border-radius:16px;padding:24px;display:none}}
.code{{background:#0A0A0A;border-radius:12px;padding:12px 14px;font-size:13px;word-break:break-all;margin:8px 0 16px}}
a.btn{{display:inline-block;text-decoration:none}}
</style>
</head>
<body>
<main class="wrap">
<h1>Vouy Server Setup</h1>
<p class="sub">Configure hosting, organization admin, Google OAuth, and optional provider keys. Max 10 seats per org.</p>
<form id="f">
  <section class="sec">
    <h2>1. Hosting</h2>
    <div class="modes">
      <button type="button" class="mode on" data-m="docker">Docker</button>
      <button type="button" class="mode" data-m="reverse-proxy">Reverse Proxy</button>
      <button type="button" class="mode" data-m="bare">Bare Server</button>
    </div>
    <label for="public_url">Public URL (domain or IP with port)</label>
    <input id="public_url" value="{origin_e}" placeholder="https://vouy.example.com" required>
  </section>
  <section class="sec">
    <h2>2. Organization &amp; Admin</h2>
    <div class="grid">
      <div><label for="org_name">Organization name</label><input id="org_name" value="Vouy Organization" required></div>
      <div><label for="admin_name">Admin display name</label><input id="admin_name" placeholder="Founder"></div>
    </div>
    <label for="admin_email">Admin email</label>
    <input id="admin_email" type="email" placeholder="you@company.com" required>
  </section>
  <section class="sec">
    <h2>3. Google OAuth (optional)</h2>
    <div class="hint">Authorized redirect URI: <strong id="cb">{origin_e}/auth/google/callback</strong></div>
    <div class="grid">
      <div><label for="gid">GOOGLE_CLIENT_ID</label><input id="gid" placeholder="Optional"></div>
      <div><label for="gsec">GOOGLE_CLIENT_SECRET</label><input id="gsec" type="password" placeholder="Optional"></div>
    </div>
  </section>
  <section class="sec">
    <h2>4. Provider API Keys (optional)</h2>
    <div class="grid">
      <div><label for="ka">ANTHROPIC_API_KEY</label><input id="ka" type="password" placeholder="Optional"></div>
      <div><label for="ko">OPENAI_API_KEY</label><input id="ko" type="password" placeholder="Optional"></div>
      <div><label for="kg">GEMINI_API_KEY</label><input id="kg" type="password" placeholder="Optional"></div>
      <div><label for="kr">OPENROUTER_API_KEY</label><input id="kr" type="password" placeholder="Optional"></div>
    </div>
  </section>
  <button class="btn" id="sub" type="submit">Complete Setup</button>
  <div class="err" id="err"></div>
</form>
<section class="ok" id="done">
  <h2>Server Ready</h2>
  <p class="sub">Saved privately with 0600 permissions.</p>
  <label>Desktop Connect Link</label>
  <div class="code" id="dlink"></div>
  <label>Admin Session Token (save if Google OAuth is not configured yet)</label>
  <div class="code" id="dtok"></div>
  <a class="btn" href="/admin">Open Admin Panel</a>
</section>
</main>
<script>
let mode='docker';
const pub=document.getElementById('public_url');
const cb=document.getElementById('cb');
function syncCb(){{const v=(pub.value||location.origin).replace(/\/+$/,'');cb.textContent=v+'/auth/google/callback';}}
pub.addEventListener('input',syncCb);
syncCb();
document.querySelectorAll('.mode').forEach(b=>b.onclick=()=>{{
  mode=b.dataset.m;
  document.querySelectorAll('.mode').forEach(x=>x.classList.toggle('on',x===b));
}});
document.getElementById('f').onsubmit=async e=>{{
  e.preventDefault();
  const err=document.getElementById('err');
  err.textContent='';
  const sub=document.getElementById('sub');
  sub.disabled=true;
  try{{
    const res=await fetch('/api/setup',{{
      method:'POST',
      headers:{{'Content-Type':'application/json'}},
      body:JSON.stringify({{
        hosting_mode:mode,
        public_url:pub.value.trim(),
        org_name:document.getElementById('org_name').value.trim(),
        admin_name:document.getElementById('admin_name').value.trim(),
        admin_email:document.getElementById('admin_email').value.trim(),
        google_client_id:document.getElementById('gid').value.trim(),
        google_client_secret:document.getElementById('gsec').value.trim(),
        provider_keys:{{
          anthropic:document.getElementById('ka').value.trim(),
          openai:document.getElementById('ko').value.trim(),
          gemini:document.getElementById('kg').value.trim(),
          openrouter:document.getElementById('kr').value.trim()
        }}
      }})
    }});
    const data=await res.json();
    if(!res.ok||!data.ok)throw new Error(data.error||'Setup failed');
    document.getElementById('f').style.display='none';
    document.getElementById('done').style.display='block';
    document.getElementById('dlink').textContent=data.connect_link||'Run vouy-server link';
    document.getElementById('dtok').textContent=data.token||'';
  }}catch(ex){{
    err.textContent=ex.message;
    sub.disabled=false;
  }}
}};
</script>
</body>
</html>"#
    )
}

pub fn render_admin_html() -> &'static str {
    r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Vouy Admin Panel</title>
<style>
*{box-sizing:border-box}
body{margin:0;background:#0A0A0A;color:#FFFFFF;font-family:Geist,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;font-variant-numeric:tabular-nums;min-height:100vh;padding:28px 20px}
.wrap{max-width:960px;margin:0 auto}
.top{display:flex;justify-content:space-between;align-items:center;gap:16px;flex-wrap:wrap;margin-bottom:24px}
h1{margin:0;font-size:26px;font-weight:700;letter-spacing:-0.03em}
.meta{color:#A1A1AA;font-size:13px;display:flex;gap:14px;align-items:center;flex-wrap:wrap}
.pill{display:inline-flex;align-items:center;background:#1C1C1C;color:#FFFFFF;border-radius:9999px;padding:5px 12px;font-size:12px;font-weight:500}
.pill.ok{background:#18261C;color:#86EFAC}
.pill.off{background:#2A1616;color:#FCA5A5}
.sec{background:#141414;border-radius:16px;padding:22px;margin-bottom:14px}
.sec h2{margin:0 0 14px;font-size:15px;font-weight:600;display:flex;justify-content:space-between;align-items:center}
.row{display:flex;gap:10px;flex-wrap:wrap;align-items:center}
input,button{font-family:inherit;outline:none;border:none}
input{background:#1E1E1E;color:#FFFFFF;border-radius:9999px;padding:10px 15px;font-size:13px}
input:focus{background:#262626}
.btn{border-radius:9999px;padding:9px 16px;font-size:13px;font-weight:600;cursor:pointer;background:#1E1E1E;color:#FFFFFF;text-decoration:none;display:inline-flex;align-items:center}
.btn.pri{background:#FFFFFF;color:#0A0A0A}
.btn.dan{background:#2A1616;color:#FCA5A5}
.btn:disabled{opacity:.4;cursor:not-allowed}
.list{display:flex;flex-direction:column;gap:8px;margin-top:14px}
.item{background:#0F0F0F;border-radius:12px;padding:12px 14px;display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap}
.item-info{display:flex;flex-direction:column;gap:2px}
.item-name{font-size:14px;font-weight:600}
.item-sub{font-size:12px;color:#A1A1AA}
.toggles{display:grid;grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:10px}
.tog{background:#0F0F0F;border-radius:12px;padding:12px 14px;display:flex;justify-content:space-between;align-items:center;cursor:pointer}
.tog span{font-size:13px;font-weight:500}
.auth{max-width:420px;margin:72px auto;background:#141414;border-radius:16px;padding:28px}
.auth h1{font-size:22px;margin-bottom:8px}
.auth p{color:#A1A1AA;font-size:14px;margin:0 0 18px}
.err{color:#FCA5A5;font-size:13px;margin-top:10px}
.note{color:#A1A1AA;font-size:12px;margin-top:8px}
.hidden{display:none}
.grid2{display:grid;grid-template-columns:1fr 1fr;gap:10px}
@media(max-width:640px){.grid2{grid-template-columns:1fr}}
</style>
</head>
<body>
<main class="wrap">
  <section id="login" class="auth hidden">
    <h1>Vouy Server Admin</h1>
    <p>Sign in with your organization admin Google account or paste an admin session token.</p>
    <div class="row" style="margin-bottom:16px">
      <a class="btn pri" href="/auth/google?next=/admin">Connect with Google</a>
    </div>
    <div class="row">
      <input id="tokIn" type="password" placeholder="Paste admin session token" style="flex:1">
      <button class="btn" id="tokBtn">Sign in</button>
    </div>
    <div class="err" id="loginErr"></div>
  </section>

  <div id="app" class="hidden">
    <header class="top">
      <div>
        <h1 id="orgTitle">Organization</h1>
        <div class="meta">
          <span class="pill" id="seatCount">0 / 10 seats</span>
          <span class="pill" id="wsBadge">Connecting</span>
          <span id="wsClients">0 active sessions</span>
        </div>
      </div>
      <div class="row">
        <button class="btn" id="mkLink">New desktop link</button>
        <button class="btn" id="logout">Disconnect</button>
      </div>
    </header>

    <div id="linkBox" class="sec hidden">
      <h2>One-time desktop connect link</h2>
      <div class="item-sub" id="linkVal" style="word-break:break-all;color:#FFFFFF"></div>
    </div>

    <div class="err" id="appErr" style="margin-bottom:12px"></div>

    <section class="sec">
      <h2><span>Members</span><span class="note" id="seatNote">Max 10 seats</span></h2>
      <form id="addForm" class="row">
        <input id="mEmail" type="email" placeholder="member@company.com" required style="flex:2;min-width:180px">
        <input id="mName" placeholder="Name" style="flex:1;min-width:120px">
        <button class="btn" type="button" id="mRoleBtn" data-role="member">Role: member</button>
        <button class="btn pri" id="addBtn" type="submit">Add member</button>
      </form>
      <div class="list" id="members"></div>
    </section>

    <section class="sec">
      <h2>Features &amp; Access</h2>
      <div class="toggles" id="features"></div>
    </section>

    <section class="sec">
      <h2>Web &amp; App General Settings</h2>
      <div class="note" style="margin:0 0 12px">https://web.vo.uy and https://vo.uy are allowed automatically for CORS &amp; Google OAuth.</div>
      <div class="grid2">
        <input id="orgNameIn" placeholder="Organization name">
        <input id="pubUrlIn" placeholder="Public URL (e.g. https://vouy.woozlit.com)">
      </div>
      <div class="row" style="margin-top:12px">
        <button class="btn pri" id="saveGen">Save General Settings</button>
      </div>
    </section>

    <section class="sec">
      <h2>Model Providers</h2>
      <div class="toggles" id="providers" style="margin-bottom:14px"></div>
      <div class="grid2" id="providerKeys"></div>
      <div class="row" style="margin-top:12px">
        <button class="btn pri" id="saveKeys">Save provider keys</button>
      </div>
    </section>

    <section class="sec">
      <h2>Google OAuth</h2>
      <div class="note" id="cbInfo" style="margin:0 0 12px"></div>
      <div class="grid2">
        <input id="gCid" placeholder="GOOGLE_CLIENT_ID">
        <input id="gSec" type="password" placeholder="GOOGLE_CLIENT_SECRET (leave blank to keep)">
      </div>
      <div class="row" style="margin-top:12px">
        <button class="btn pri" id="saveOAuth">Save Google OAuth</button>
      </div>
    </section>

    <section class="sec">
      <h2>Git &amp; GitHub Repositories</h2>
      <div class="note" id="gitInfo" style="margin:0 0 12px">Connect a GitHub token so cloud agents and the web app can clone, commit, and push repos in /work.</div>
      <div class="grid2">
        <input id="ghTok" type="password" placeholder="GitHub token (ghp_... or github_pat_...)">
        <input id="gitName" placeholder="Git author name (e.g. Vouy Agent)">
      </div>
      <div class="row" style="margin-top:10px">
        <input id="gitEmail" placeholder="Git author email (e.g. you@example.com)">
        <button class="btn pri" id="saveGit">Save Git &amp; GitHub</button>
        <button class="btn" id="loadGhBtn">Browse GitHub</button>
      </div>
      <form class="row" id="cloneForm" style="margin-top:14px">
        <input id="cloneUrl" placeholder="owner/repo or https://github.com/owner/repo.git" required>
        <input id="cloneBranch" placeholder="Branch (optional)" style="max-width:160px">
        <button class="btn pri" type="submit">Clone to /work</button>
      </form>
      <div class="list" id="workRepos" style="margin-top:12px"></div>
      <div class="list hidden" id="ghRepos" style="margin-top:12px"></div>
    </section>
  </div>
</main>
<script>
let memToken=null,state=null,ws=null,addRole='member';
const FEATS=[
  ['allow_web_beta','Web Beta'],
  ['allow_desktop_app','Desktop App'],
  ['allow_terminal','Terminal'],
  ['allow_browser_preview','Browser Preview'],
  ['allow_glide','Glide'],
  ['open_join','Open Join (<10)']
];
const PROVS=[['anthropic','Anthropic'],['openai','OpenAI'],['gemini','Gemini'],['openrouter','OpenRouter'],['deepseek','DeepSeek']];

function hdrs(){const h={'Content-Type':'application/json'};if(memToken)h['Authorization']='Bearer '+memToken;return h;}
async function api(path,opts={}){
  const r=await fetch(path,{credentials:'same-origin',...opts,headers:{...hdrs(),...(opts.headers||{})}});
  const d=await r.json().catch(()=>({ok:false,error:'Unexpected response'}));
  if(!r.ok||d.ok===false)throw Object.assign(new Error(d.error||('HTTP '+r.status)),{status:r.status});
  return d;
}
function showErr(msg){document.getElementById('appErr').textContent=msg||'';}

function render(){
  if(!state)return;
  const o=state.org;
  document.getElementById('orgTitle').textContent=o.name||'Organization';
  document.getElementById('seatCount').textContent=`${o.seat_count} / ${o.max_seats} seats`;
  document.getElementById('wsClients').textContent=`${state.active_ws_clients} active sessions`;
  const full=o.seat_count>=o.max_seats;
  document.getElementById('addBtn').disabled=full;
  document.getElementById('seatNote').textContent=full?'Org seat limit reached (10/10)':'Up to 10 seats';

  const ml=document.getElementById('members');
  ml.innerHTML='';
  for(const m of state.members){
    const row=document.createElement('div');row.className='item';
    const info=document.createElement('div');info.className='item-info';
    const n=document.createElement('div');n.className='item-name';n.textContent=m.name||m.email;
    const s=document.createElement('div');s.className='item-sub';s.textContent=`${m.email} · ${m.role}`;
    info.append(n,s);
    const act=document.createElement('div');act.className='row';
    const st=document.createElement('span');st.className='pill '+(m.enabled?'ok':'off');st.textContent=m.enabled?'Active':'Disabled';
    const rb=document.createElement('button');rb.className='btn';rb.textContent=m.role==='admin'?'Make member':'Make admin';
    rb.onclick=()=>patchMember(m.id,{role:m.role==='admin'?'member':'admin'});
    const eb=document.createElement('button');eb.className='btn';eb.textContent=m.enabled?'Disable':'Enable';
    eb.onclick=()=>patchMember(m.id,{enabled:!m.enabled});
    const db=document.createElement('button');db.className='btn dan';db.textContent='Remove';
    db.onclick=()=>delMember(m.id);
    act.append(st,rb,eb,db);
    row.append(info,act);
    ml.append(row);
  }

  const fg=document.getElementById('features');fg.innerHTML='';
  for(const [k,label] of FEATS){
    const on=k==='open_join'?!!o.open_join:!!o.features[k];
    const el=document.createElement('div');el.className='tog';
    el.innerHTML=`<span>${label}</span><span class="pill ${on?'ok':'off'}">${on?'On':'Off'}</span>`;
    el.onclick=()=>saveSettings(k==='open_join'?{open_join:!on}:{features:{[k]:!on}});
    fg.append(el);
  }

  const pg=document.getElementById('providers');pg.innerHTML='';
  for(const [k,label] of PROVS){
    const on=!!o.providers[k];
    const cfg=!!o.providers_configured[k];
    const el=document.createElement('div');el.className='tog';
    el.innerHTML=`<span>${label}${cfg?' · Key set':''}</span><span class="pill ${on?'ok':'off'}">${on?'On':'Off'}</span>`;
    el.onclick=()=>saveSettings({providers:{[k]:!on}});
    pg.append(el);
  }

  const pk=document.getElementById('providerKeys');
  if(!pk.children.length){
    for(const [k,label] of PROVS){
      const inp=document.createElement('input');
      inp.type='password';inp.id='pk_'+k;
      inp.placeholder=`${label} API key (${o.providers_masked[k]||'not set'})`;
      pk.append(inp);
    }
  } else {
    for(const [k,label] of PROVS){
      const inp=document.getElementById('pk_'+k);
      if(inp)inp.placeholder=`${label} API key (${o.providers_masked[k]||'not set'})`;
    }
  }

  document.getElementById('cbInfo').textContent=`Callback URL: ${o.google_oauth.callback_url} · Status: ${o.google_oauth.configured?'Configured':'Not configured'}`;
  const gCid=document.getElementById('gCid');
  if(document.activeElement!==gCid)gCid.value=o.google_oauth.client_id||'';
  const onIn=document.getElementById('orgNameIn'),puIn=document.getElementById('pubUrlIn');
  if(onIn&&document.activeElement!==onIn)onIn.value=o.name||'';
  if(puIn&&document.activeElement!==puIn)puIn.value=o.public_url||'';

  if(o.git){
    document.getElementById('gitInfo').textContent=`GitHub: ${o.git.configured?('Connected ('+o.git.token_masked+')'):'Not connected'} · Commits as ${o.git.user_name} <${o.git.user_email}>`;
    const gn=document.getElementById('gitName'),ge=document.getElementById('gitEmail');
    if(document.activeElement!==gn)gn.value=o.git.user_name||'';
    if(document.activeElement!==ge)ge.value=o.git.user_email||'';
  }
}

async function loadWorkRepos(){
  try{
    const d=await api('/api/git/repos');
    const el=document.getElementById('workRepos');el.innerHTML='';
    if(!d.repos||!d.repos.length){
      const empty=document.createElement('div');empty.className='note';empty.textContent='No Git repositories cloned in /work yet.';
      el.append(empty);return;
    }
    for(const r of d.repos){
      const row=document.createElement('div');row.className='item';
      const info=document.createElement('div');info.className='item-info';
      const n=document.createElement('div');n.className='item-name';n.textContent=`${r.name} (${r.branch})`;
      const s=document.createElement('div');s.className='item-sub';s.textContent=`${r.path}${r.dirty?(' · '+r.dirty+' changed'):''}${r.last_commit?(' · '+r.last_commit):''}`;
      info.append(n,s);
      const act=document.createElement('div');act.className='row';
      const pl=document.createElement('button');pl.className='btn';pl.textContent='Pull';
      pl.onclick=async()=>{try{await api('/api/git/pull',{method:'POST',body:JSON.stringify({name:r.name})});await loadWorkRepos();}catch(e){showErr(e.message);}};
      const ps=document.createElement('button');ps.className='btn';ps.textContent='Push';
      ps.onclick=async()=>{try{await api('/api/git/push',{method:'POST',body:JSON.stringify({name:r.name})});await loadWorkRepos();}catch(e){showErr(e.message);}};
      const rm=document.createElement('button');rm.className='btn dan';rm.textContent='Delete';
      rm.onclick=async()=>{try{await api('/api/git/repos/'+encodeURIComponent(r.name),{method:'DELETE'});await loadWorkRepos();}catch(e){showErr(e.message);}};
      act.append(pl,ps,rm);
      row.append(info,act);
      el.append(row);
    }
  }catch(e){showErr(e.message);}
}

async function load(){
  try{
    state=await api('/api/admin/state');
    document.getElementById('login').classList.add('hidden');
    document.getElementById('app').classList.remove('hidden');
    showErr('');
    render();
    loadWorkRepos();
    connectWs();
  }catch(e){
    document.getElementById('app').classList.add('hidden');
    document.getElementById('login').classList.remove('hidden');
    if(e.status!==401)document.getElementById('loginErr').textContent=e.message;
  }
}
function connectWs(){
  if(ws&&(ws.readyState===0||ws.readyState===1))return;
  const proto=location.protocol==='https:'?'wss:':'ws:';
  const q=memToken?('?token='+encodeURIComponent(memToken)):'';
  ws=new WebSocket(`${proto}//${location.host}/ws${q}`);
  const badge=document.getElementById('wsBadge');
  ws.onopen=()=>{badge.textContent='WS Connected';badge.className='pill ok';};
  ws.onmessage=ev=>{
    const m=JSON.parse(ev.data);
    if(m.type==='org_update'){load();}
    if(m.type==='disabled'){memToken=null;location.reload();}
  };
  ws.onclose=()=>{badge.textContent='Reconnecting';badge.className='pill off';setTimeout(connectWs,2500);};
}
async function patchMember(id,body){try{await api('/api/admin/members/'+encodeURIComponent(id),{method:'PATCH',body:JSON.stringify(body)});await load();}catch(e){showErr(e.message);}}
async function delMember(id){try{await api('/api/admin/members/'+encodeURIComponent(id),{method:'DELETE'});await load();}catch(e){showErr(e.message);}}
async function saveSettings(body){try{await api('/api/admin/settings',{method:'PATCH',body:JSON.stringify(body)});await load();}catch(e){showErr(e.message);}}

document.getElementById('mRoleBtn').onclick=function(){addRole=addRole==='member'?'admin':'member';this.textContent='Role: '+addRole;};
document.getElementById('addForm').onsubmit=async e=>{
  e.preventDefault();
  try{
    await api('/api/admin/members',{method:'POST',body:JSON.stringify({
      email:document.getElementById('mEmail').value.trim(),
      name:document.getElementById('mName').value.trim(),
      role:addRole
    })});
    document.getElementById('mEmail').value='';
    document.getElementById('mName').value='';
    await load();
  }catch(ex){showErr(ex.message);}
};
document.getElementById('saveGen').onclick=async()=>{
  const body={};
  const n=document.getElementById('orgNameIn').value.trim();
  const u=document.getElementById('pubUrlIn').value.trim();
  if(n)body.name=n;
  if(u)body.public_url=u;
  if(Object.keys(body).length)await saveSettings(body);
};
document.getElementById('saveKeys').onclick=async()=>{
  const keys={};
  for(const [k] of PROVS){
    const v=document.getElementById('pk_'+k).value.trim();
    if(v){keys[k]=v;document.getElementById('pk_'+k).value='';}
  }
  if(Object.keys(keys).length)await saveSettings({provider_keys:keys});
};
document.getElementById('saveOAuth').onclick=async()=>{
  const g={client_id:document.getElementById('gCid').value.trim()};
  const s=document.getElementById('gSec').value.trim();
  if(s){g.client_secret=s;document.getElementById('gSec').value='';}
  await saveSettings({google_oauth:g});
};
document.getElementById('saveGit').onclick=async()=>{
  const git={
    user_name:document.getElementById('gitName').value.trim(),
    user_email:document.getElementById('gitEmail').value.trim()
  };
  const tok=document.getElementById('ghTok').value.trim();
  if(tok){git.github_token=tok;document.getElementById('ghTok').value='';}
  await saveSettings({git});
};
document.getElementById('cloneForm').onsubmit=async e=>{
  e.preventDefault();
  try{
    showErr('');
    await api('/api/git/clone',{method:'POST',body:JSON.stringify({
      repo:document.getElementById('cloneUrl').value.trim(),
      branch:document.getElementById('cloneBranch').value.trim()
    })});
    document.getElementById('cloneUrl').value='';
    document.getElementById('cloneBranch').value='';
    await loadWorkRepos();
  }catch(ex){showErr(ex.message);}
};
document.getElementById('loadGhBtn').onclick=async()=>{
  try{
    showErr('');
    const d=await api('/api/git/github');
    const el=document.getElementById('ghRepos');
    el.classList.remove('hidden');el.innerHTML='';
    for(const r of (d.repos||[])){
      const row=document.createElement('div');row.className='item';
      const info=document.createElement('div');info.className='item-info';
      const n=document.createElement('div');n.className='item-name';n.textContent=`${r.full_name}${r.private?' · private':''}`;
      const s=document.createElement('div');s.className='item-sub';s.textContent=r.description||r.default_branch;
      info.append(n,s);
      const cb=document.createElement('button');cb.className='btn pri';cb.textContent='Clone';
      cb.onclick=async()=>{try{cb.disabled=true;cb.textContent='Cloning...';await api('/api/git/clone',{method:'POST',body:JSON.stringify({repo:r.full_name})});await loadWorkRepos();cb.textContent='Cloned';}catch(ex){showErr(ex.message);cb.disabled=false;cb.textContent='Clone';}};
      row.append(info,cb);el.append(row);
    }
  }catch(e){showErr(e.message);}
};
document.getElementById('mkLink').onclick=async()=>{
  try{
    const r=await api('/api/admin/link',{method:'POST'});
    document.getElementById('linkBox').classList.remove('hidden');
    document.getElementById('linkVal').textContent=r.link;
  }catch(e){showErr(e.message);}
};
document.getElementById('logout').onclick=async()=>{memToken=null;await fetch('/auth/logout',{method:'POST',credentials:'same-origin'});location.reload();};
document.getElementById('tokBtn').onclick=()=>{memToken=document.getElementById('tokIn').value.trim();load();};
if(location.hash.startsWith('#token=')){memToken=decodeURIComponent(location.hash.slice(7));history.replaceState(null,'',location.pathname);}
load();
</script>
</body>
</html>"#
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> (OrgStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vouy-org-{name}-{}", random_token(8).unwrap()));
        let store = OrgStore::open(&dir).unwrap();
        (store, dir)
    }

    #[test]
    fn enforces_hard_10_seat_cap_on_add_and_google_login() {
        let (store, dir) = temp_store("cap10");
        store
            .apply_setup(
                SetupSubmission {
                    hosting_mode: "docker".into(),
                    public_url: "https://vouy.example.com".into(),
                    org_name: "Acme".into(),
                    admin_email: "admin@acme.com".into(),
                    admin_name: "Admin".into(),
                    open_join: true,
                    google_client_id: String::new(),
                    google_client_secret: String::new(),
                    provider_keys: ProviderKeys::default(),
                },
                false,
            )
            .unwrap();

        // Add 9 more members -> reaches 10/10.
        for i in 1..10 {
            store
                .add_member(&format!("user{i}@acme.com"), Some(&format!("User {i}")), Some("member"))
                .unwrap();
        }
        assert_eq!(store.snapshot().members.len(), 10);

        // 11th via admin API fails with 403.
        let err = store
            .add_member("user10@acme.com", Some("User 10"), Some("member"))
            .unwrap_err();
        assert_eq!(err.status, 403);
        assert!(err.message.contains("10/10"));

        // 11th via Google OAuth open_join ALSO fails with 403.
        let err = store
            .resolve_google_login("newcomer@acme.com", "Newcomer")
            .unwrap_err();
        assert_eq!(err.status, 403);
        assert!(err.message.contains("10/10"));

        // Existing enabled member can still log in.
        let (user, tok, _) = store.resolve_google_login("user1@acme.com", "User One").unwrap();
        assert_eq!(user.email, "user1@acme.com");
        assert_eq!(store.verify_session_token(&tok).unwrap().email, "user1@acme.com");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn protects_last_active_admin_and_disabling_revokes_session() {
        let (store, dir) = temp_store("last-admin");
        let (admin_tok, _) = store
            .apply_setup(
                SetupSubmission {
                    hosting_mode: "bare".into(),
                    public_url: "https://vouy.local:7332".into(),
                    org_name: "Studio".into(),
                    admin_email: "owner@studio.io".into(),
                    admin_name: "Owner".into(),
                    open_join: false,
                    google_client_id: String::new(),
                    google_client_secret: String::new(),
                    provider_keys: ProviderKeys::default(),
                },
                false,
            )
            .unwrap();

        let admin_id = store.snapshot().members[0].id.clone();

        // Cannot disable, demote, or delete the only active admin.
        assert_eq!(store.update_member(&admin_id, Some(false), None, None).unwrap_err().status, 400);
        assert_eq!(store.update_member(&admin_id, None, Some("member"), None).unwrap_err().status, 400);
        assert_eq!(store.delete_member(&admin_id).unwrap_err().status, 400);

        // Add a member, issue a token, then disable -> token immediately rejected & broadcast has revoked_emails.
        let (member, _) = store
            .add_member("dev@studio.io", Some("Dev"), Some("member"))
            .unwrap();
        let member_tok = store.mint_session_token(&member).unwrap();
        assert!(store.verify_session_token(&member_tok).is_ok());

        let (updated, broadcast) = store.update_member(&member.id, Some(false), None, None).unwrap();
        assert!(!updated.enabled);
        assert_eq!(broadcast.revoked_emails, vec!["dev@studio.io".to_string()]);
        assert_eq!(store.verify_session_token(&member_tok).unwrap_err().status, 403);
        assert_eq!(store.resolve_google_login("dev@studio.io", "Dev").unwrap_err().status, 403);

        // Admin token still valid.
        assert_eq!(store.verify_session_token(&admin_tok).unwrap().role, "admin");

        // Promote a second admin, then deleting the first admin is allowed.
        let (admin2, _) = store
            .add_member("co@studio.io", Some("Co"), Some("admin"))
            .unwrap();
        let (removed_email, del_broadcast) = store.delete_member(&admin_id).unwrap();
        assert_eq!(removed_email, "owner@studio.io");
        assert_eq!(del_broadcast.revoked_emails, vec!["owner@studio.io".to_string()]);
        assert_eq!(store.verify_session_token(&admin_tok).unwrap_err().status, 401);
        assert_eq!(store.delete_member(&admin2.id).unwrap_err().status, 400);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn hmac_session_and_oauth_state_reject_tampering_and_replay() {
        let (store, dir) = temp_store("hmac");
        let (tok, _) = store
            .apply_setup(
                SetupSubmission {
                    hosting_mode: "docker".into(),
                    public_url: "https://vouy.example.com".into(),
                    org_name: "Sec".into(),
                    admin_email: "sec@example.com".into(),
                    admin_name: "Sec".into(),
                    open_join: false,
                    google_client_id: "cid".into(),
                    google_client_secret: "csec".into(),
                    provider_keys: ProviderKeys::default(),
                },
                false,
            )
            .unwrap();

        assert!(store.verify_session_token(&tok).is_ok());

        // Flip one character in signature -> rejected.
        let mut tampered = tok.clone();
        let last = tampered.pop().unwrap();
        tampered.push(if last == 'A' { 'B' } else { 'A' });
        assert_eq!(store.verify_session_token(&tampered).unwrap_err().status, 401);

        // OAuth state requires cookie match, works once, and rejects missing/wrong cookie & replay.
        let (state, nonce) = store.create_oauth_state(Some("https://vo.uy/beta"), Some("web")).unwrap();
        assert_eq!(store.verify_oauth_state(&state, None).unwrap_err().status, 400);
        assert_eq!(store.verify_oauth_state(&state, Some("")).unwrap_err().status, 400);
        assert_eq!(store.verify_oauth_state(&state, Some("wrong-nonce")).unwrap_err().status, 400);
        // Valid cookie still succeeds once, then replay fails.
        let claims0 = store.verify_oauth_state(&state, Some(&nonce)).unwrap();
        assert_eq!(claims0.next, "https://vo.uy/beta");
        assert!(store.verify_oauth_state(&state, Some(&nonce)).is_err());

        let (state2, nonce2) = store.create_oauth_state(Some("/admin"), Some("desktop")).unwrap();
        let claims = store.verify_oauth_state(&state2, Some(&nonce2)).unwrap();
        assert_eq!(claims.next, "/admin");
        assert_eq!(claims.client, "desktop");
        // Replay fails.
        assert!(store.verify_oauth_state(&state2, Some(&nonce2)).is_err());

        // Open-redirect attempt sanitized back to /admin.
        assert_eq!(validate_next_url(Some("https://evil.example/steal"), "https://vouy.example.com"), "/admin");
        assert_eq!(validate_next_url(Some("//evil.example"), "https://vouy.example.com"), "/admin");
        assert_eq!(validate_next_url(Some("https://vo.uy/beta"), "https://vouy.example.com"), "https://vo.uy/beta");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn blocks_first_login_admin_takeover_and_revived_tokens() {
        // 1. Unconfigured / empty org rejects Google login (no first-login admin takeover).
        let (empty_store, empty_dir) = temp_store("no-takeover");
        let err = empty_store.resolve_google_login("attacker@evil.io", "Attacker").unwrap_err();
        assert_eq!(err.status, 403);
        assert!(empty_store.snapshot().members.is_empty());
        let _ = std::fs::remove_dir_all(empty_dir);

        // 2. Removing a member and re-adding the same email must NOT revive their old token.
        let (store, dir) = temp_store("no-revive");
        store
            .apply_setup(
                SetupSubmission {
                    hosting_mode: "docker".into(),
                    public_url: "https://vouy.example.com".into(),
                    org_name: "Org".into(),
                    admin_email: "admin@org.io".into(),
                    admin_name: "Admin".into(),
                    open_join: false,
                    google_client_id: String::new(),
                    google_client_secret: String::new(),
                    provider_keys: ProviderKeys::default(),
                },
                false,
            )
            .unwrap();
        let (m1, _) = store.add_member("bob@org.io", Some("Bob"), Some("member")).unwrap();
        let old_token = store.mint_session_token(&m1).unwrap();
        assert!(store.verify_session_token(&old_token).is_ok());

        store.delete_member(&m1.id).unwrap();
        let (m2, _) = store.add_member("bob@org.io", Some("Bob New"), Some("member")).unwrap();
        assert_ne!(m1.id, m2.id);
        // Old token stays rejected even after email is re-added.
        assert_eq!(store.verify_session_token(&old_token).unwrap_err().status, 401);
        // Fresh token for the new member ID works.
        let new_token = store.mint_session_token(&m2).unwrap();
        assert_eq!(store.verify_session_token(&new_token).unwrap().id, m2.id);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn feature_and_provider_toggles_persist_and_never_expose_raw_keys() {
        let (store, dir) = temp_store("toggles");
        store
            .apply_setup(
                SetupSubmission {
                    hosting_mode: "reverse-proxy".into(),
                    public_url: "https://vouy.example.com".into(),
                    org_name: "Org".into(),
                    admin_email: "a@org.io".into(),
                    admin_name: "A".into(),
                    open_join: false,
                    google_client_id: "gid-123".into(),
                    google_client_secret: "super-secret-oauth".into(),
                    provider_keys: ProviderKeys {
                        anthropic: "sk-ant-secret-9999".into(),
                        openai: String::new(),
                        gemini: String::new(),
                        openrouter: String::new(),
                        deepseek: String::new(),
                    },
                },
                false,
            )
            .unwrap();

        let b = store
            .update_settings(&json!({
                "features": { "allow_terminal": false, "allow_glide": false },
                "providers": { "openai": false },
                "provider_keys": { "gemini": "AIzaSySecretKey5678" }
            }))
            .unwrap();
        assert_eq!(b.org["features"]["allow_terminal"], json!(false));
        assert_eq!(b.org["features"]["allow_glide"], json!(false));
        assert_eq!(b.org["features"]["allow_web_beta"], json!(true));
        assert_eq!(b.org["providers"]["openai"], json!(false));
        assert_eq!(b.org["providers_configured"]["anthropic"], json!(true));
        assert_eq!(b.org["providers_configured"]["gemini"], json!(true));

        let admin_json = store.admin_state_json(3, vec!["Mac".into()], None).to_string();
        assert!(!admin_json.contains("sk-ant-secret-9999"));
        assert!(!admin_json.contains("AIzaSySecretKey5678"));
        assert!(!admin_json.contains("super-secret-oauth"));

        // Reload from disk and verify persistence + 0o600 permissions.
        let reloaded = OrgStore::open(&dir).unwrap();
        let snap = reloaded.snapshot();
        assert!(!snap.features.allow_terminal);
        assert!(!snap.features.allow_glide);
        assert!(!snap.providers.openai);
        assert_eq!(snap.provider_keys.anthropic, "sk-ant-secret-9999");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("org/org.json")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
            let key_mode = std::fs::metadata(dir.join("org/hmac.key")).unwrap().permissions().mode() & 0o777;
            assert_eq!(key_mode, 0o600);
        }

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validate_next_url_respects_extra_allowed_origins() {
        let prev = std::env::var("VOUY_ALLOWED_ORIGINS").ok();
        // SAFETY: unit test restores previous env value after assertions.
        unsafe {
            std::env::set_var("VOUY_ALLOWED_ORIGINS", "https://app.example.com/, https://team.example.org");
        }
        assert_eq!(
            validate_next_url(Some("https://app.example.com/"), ""),
            "https://app.example.com/"
        );
        assert_eq!(
            validate_next_url(Some("https://team.example.org/workspace"), ""),
            "https://team.example.org/workspace"
        );
        assert_eq!(
            validate_next_url(Some("https://app.example.com.evil.test/"), ""),
            "/admin"
        );
        assert_eq!(
            validate_next_url(Some("//evil.test/path"), ""),
            "/admin"
        );
        assert_eq!(
            validate_next_url(Some("https://unknown.example.net/"), ""),
            "/admin"
        );
        unsafe {
            match prev {
                Some(v) => std::env::set_var("VOUY_ALLOWED_ORIGINS", v),
                None => std::env::remove_var("VOUY_ALLOWED_ORIGINS"),
            }
        }
    }
}
