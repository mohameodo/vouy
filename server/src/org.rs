//! Organization configuration, 10-seat member cap, Google OAuth 2.0,
//! HMAC-SHA256 signed session tokens, feature/provider toggles, and built-in
//! zero-dependency Admin Panel HTML.

use std::collections::{BTreeMap, HashMap, HashSet};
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
    pub avatar_url: String,
    pub daily_token_limit: Option<u64>,
    pub daily_message_limit: Option<u64>,
    pub allowed_models: Vec<String>,
    pub github_token: String,
    pub github_login: String,
    pub created_at: u64,
    pub last_seen: u64,
}

impl Member {
    /// Sanitized JSON for API responses — NEVER includes `github_token`.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "email": self.email,
            "name": self.name,
            "role": self.role,
            "enabled": self.enabled,
            "avatar_url": self.avatar_url,
            "daily_token_limit": self.daily_token_limit,
            "daily_message_limit": self.daily_message_limit,
            "allowed_models": self.allowed_models,
            "github_connected": !self.github_token.trim().is_empty(),
            "github_login": self.github_login,
            "created_at": self.created_at,
            "last_seen": self.last_seen,
        })
    }

    /// Private storage JSON for `0600` `org.json` only.
    fn to_storage_json(&self) -> Value {
        json!({
            "id": self.id,
            "email": self.email,
            "name": self.name,
            "role": self.role,
            "enabled": self.enabled,
            "avatar_url": self.avatar_url,
            "daily_token_limit": self.daily_token_limit,
            "daily_message_limit": self.daily_message_limit,
            "allowed_models": self.allowed_models,
            "github_token": self.github_token,
            "github_login": self.github_login,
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
        let allowed_models = v["allowed_models"]
            .as_array()
            .map(|arr| sanitize_string_list(arr))
            .unwrap_or_default();
        Some(Self {
            id,
            email,
            name: sanitize_label(v["name"].as_str().unwrap_or_default()),
            role,
            enabled: v["enabled"].as_bool().unwrap_or(true),
            avatar_url: sanitize_url_field(v["avatar_url"].as_str().unwrap_or_default()),
            daily_token_limit: v["daily_token_limit"].as_u64(),
            daily_message_limit: v["daily_message_limit"].as_u64(),
            allowed_models,
            github_token: v["github_token"].as_str().unwrap_or_default().trim().to_string(),
            github_login: sanitize_label(v["github_login"].as_str().unwrap_or_default()),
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
    pub xai: bool,
    pub groq: bool,
    pub mistral: bool,
    pub together: bool,
    pub fireworks: bool,
    pub perplexity: bool,
    pub ollama: bool,
    pub custom: bool,
}

impl Default for ProviderToggles {
    fn default() -> Self {
        Self {
            anthropic: true,
            openai: true,
            gemini: true,
            openrouter: true,
            deepseek: true,
            xai: true,
            groq: true,
            mistral: true,
            together: true,
            fireworks: true,
            perplexity: true,
            ollama: true,
            custom: true,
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
            "xai": self.xai,
            "groq": self.groq,
            "mistral": self.mistral,
            "together": self.together,
            "fireworks": self.fireworks,
            "perplexity": self.perplexity,
            "ollama": self.ollama,
            "custom": self.custom,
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
            xai: v["xai"].as_bool().unwrap_or(d.xai),
            groq: v["groq"].as_bool().unwrap_or(d.groq),
            mistral: v["mistral"].as_bool().unwrap_or(d.mistral),
            together: v["together"].as_bool().unwrap_or(d.together),
            fireworks: v["fireworks"].as_bool().unwrap_or(d.fireworks),
            perplexity: v["perplexity"].as_bool().unwrap_or(d.perplexity),
            ollama: v["ollama"].as_bool().unwrap_or(d.ollama),
            custom: v["custom"].as_bool().unwrap_or(d.custom),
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
    pub xai: String,
    pub groq: String,
    pub mistral: String,
    pub together: String,
    pub fireworks: String,
    pub perplexity: String,
    pub ollama: String,
}

impl ProviderKeys {
    fn to_storage_json(&self) -> Value {
        json!({
            "anthropic": self.anthropic,
            "openai": self.openai,
            "gemini": self.gemini,
            "openrouter": self.openrouter,
            "deepseek": self.deepseek,
            "xai": self.xai,
            "groq": self.groq,
            "mistral": self.mistral,
            "together": self.together,
            "fireworks": self.fireworks,
            "perplexity": self.perplexity,
            "ollama": self.ollama,
        })
    }

    fn from_json(v: &Value) -> Self {
        Self {
            anthropic: v["anthropic"].as_str().unwrap_or_default().trim().to_string(),
            openai: v["openai"].as_str().unwrap_or_default().trim().to_string(),
            gemini: v["gemini"].as_str().unwrap_or_default().trim().to_string(),
            openrouter: v["openrouter"].as_str().unwrap_or_default().trim().to_string(),
            deepseek: v["deepseek"].as_str().unwrap_or_default().trim().to_string(),
            xai: v["xai"].as_str().unwrap_or_default().trim().to_string(),
            groq: v["groq"].as_str().unwrap_or_default().trim().to_string(),
            mistral: v["mistral"].as_str().unwrap_or_default().trim().to_string(),
            together: v["together"].as_str().unwrap_or_default().trim().to_string(),
            fireworks: v["fireworks"].as_str().unwrap_or_default().trim().to_string(),
            perplexity: v["perplexity"].as_str().unwrap_or_default().trim().to_string(),
            ollama: v["ollama"].as_str().unwrap_or_default().trim().to_string(),
        }
    }

    pub fn effective_key(&self, provider: &str) -> Option<String> {
        let (stored, env_name) = match provider {
            "anthropic" => (&self.anthropic, "ANTHROPIC_API_KEY"),
            "openai" => (&self.openai, "OPENAI_API_KEY"),
            "gemini" => (&self.gemini, "GEMINI_API_KEY"),
            "openrouter" => (&self.openrouter, "OPENROUTER_API_KEY"),
            "deepseek" => (&self.deepseek, "DEEPSEEK_API_KEY"),
            "xai" => (&self.xai, "XAI_API_KEY"),
            "groq" => (&self.groq, "GROQ_API_KEY"),
            "mistral" => (&self.mistral, "MISTRAL_API_KEY"),
            "together" => (&self.together, "TOGETHER_API_KEY"),
            "fireworks" => (&self.fireworks, "FIREWORKS_API_KEY"),
            "perplexity" => (&self.perplexity, "PERPLEXITY_API_KEY"),
            "ollama" => (&self.ollama, "OLLAMA_HOST"),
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

    pub fn configured_json(&self, custom: &CustomProviderConfig) -> Value {
        json!({
            "anthropic": self.effective_key("anthropic").is_some(),
            "openai": self.effective_key("openai").is_some(),
            "gemini": self.effective_key("gemini").is_some(),
            "openrouter": self.effective_key("openrouter").is_some(),
            "deepseek": self.effective_key("deepseek").is_some(),
            "xai": self.effective_key("xai").is_some(),
            "groq": self.effective_key("groq").is_some(),
            "mistral": self.effective_key("mistral").is_some(),
            "together": self.effective_key("together").is_some(),
            "fireworks": self.effective_key("fireworks").is_some(),
            "perplexity": self.effective_key("perplexity").is_some(),
            "ollama": self.effective_key("ollama").is_some(),
            "custom": custom.is_configured(),
        })
    }

    pub fn masked_json(&self, custom: &CustomProviderConfig) -> Value {
        json!({
            "anthropic": mask_secret(self.effective_key("anthropic").as_deref()),
            "openai": mask_secret(self.effective_key("openai").as_deref()),
            "gemini": mask_secret(self.effective_key("gemini").as_deref()),
            "openrouter": mask_secret(self.effective_key("openrouter").as_deref()),
            "deepseek": mask_secret(self.effective_key("deepseek").as_deref()),
            "xai": mask_secret(self.effective_key("xai").as_deref()),
            "groq": mask_secret(self.effective_key("groq").as_deref()),
            "mistral": mask_secret(self.effective_key("mistral").as_deref()),
            "together": mask_secret(self.effective_key("together").as_deref()),
            "fireworks": mask_secret(self.effective_key("fireworks").as_deref()),
            "perplexity": mask_secret(self.effective_key("perplexity").as_deref()),
            "ollama": self.effective_key("ollama").map(|h| json!(h)).unwrap_or(Value::Null),
            "custom": mask_secret(custom.effective_api_key().as_deref()),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomProviderConfig {
    pub url: String,
    pub api_key: String,
    pub model: String,
}

impl CustomProviderConfig {
    pub fn effective_url(&self) -> String {
        if !self.url.trim().is_empty() {
            self.url.trim().to_string()
        } else {
            std::env::var("VOUY_PROVIDER_URL")
                .ok()
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        }
    }

    pub fn effective_api_key(&self) -> Option<String> {
        if !self.api_key.trim().is_empty() {
            return Some(self.api_key.trim().to_string());
        }
        std::env::var("VOUY_PROVIDER_KEY")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    pub fn effective_model(&self) -> String {
        if !self.model.trim().is_empty() {
            self.model.trim().to_string()
        } else {
            std::env::var("VOUY_MODEL")
                .ok()
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        }
    }

    pub fn is_configured(&self) -> bool {
        !self.effective_url().is_empty()
    }

    pub fn to_public_json(&self) -> Value {
        json!({
            "url": self.effective_url(),
            "model": self.effective_model(),
            "configured": self.is_configured(),
            "key_masked": mask_secret(self.effective_api_key().as_deref()),
        })
    }

    fn to_storage_json(&self) -> Value {
        json!({
            "url": self.url,
            "api_key": self.api_key,
            "model": self.model,
        })
    }

    fn from_json(v: &Value) -> Self {
        Self {
            url: sanitize_url_field(v["url"].as_str().unwrap_or_default()),
            api_key: v["api_key"].as_str().unwrap_or_default().trim().to_string(),
            model: sanitize_label(v["model"].as_str().unwrap_or_default()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorConfig {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub enabled: bool,
    pub url: String,
    pub token: String,
    pub command: String,
}

impl ConnectorConfig {
    pub fn to_public_json(&self) -> Value {
        let has_token = !self.token.trim().is_empty();
        json!({
            "id": self.id,
            "name": self.name,
            "kind": self.kind,
            "enabled": self.enabled,
            "url": self.url,
            "command": self.command,
            "configured": has_token || !self.url.trim().is_empty() || !self.command.trim().is_empty(),
            "token_masked": mask_secret(if has_token { Some(self.token.as_str()) } else { None }),
        })
    }

    fn to_storage_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "kind": self.kind,
            "enabled": self.enabled,
            "url": self.url,
            "token": self.token,
            "command": self.command,
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        let id = sanitize_connector_id(v["id"].as_str()?)?;
        let name = {
            let n = sanitize_label(v["name"].as_str().unwrap_or_default());
            if n.is_empty() { id.clone() } else { n }
        };
        let kind = match v["kind"].as_str().unwrap_or("mcp").trim() {
            "mcp" | "http" | "oauth" | "database" | "stdio" => v["kind"].as_str().unwrap_or("mcp").trim().to_string(),
            _ => "mcp".to_string(),
        };
        Some(Self {
            id,
            name,
            kind,
            enabled: v["enabled"].as_bool().unwrap_or(false),
            url: sanitize_url_field(v["url"].as_str().unwrap_or_default()),
            token: v["token"].as_str().unwrap_or_default().trim().to_string(),
            command: sanitize_command_field(v["command"].as_str().unwrap_or_default()),
        })
    }
}

pub fn default_connectors() -> Vec<ConnectorConfig> {
    let presets = [
        ("github", "GitHub", "oauth", "https://api.github.com", ""),
        ("linear", "Linear", "mcp", "https://mcp.linear.app/sse", ""),
        ("slack", "Slack", "http", "https://slack.com/api", ""),
        ("notion", "Notion", "mcp", "https://mcp.notion.com/mcp", ""),
        ("figma", "Figma", "mcp", "https://mcp.figma.com/mcp", ""),
        ("vercel", "Vercel", "mcp", "https://mcp.vercel.com", ""),
        ("cloudflare", "Cloudflare", "mcp", "https://docs.mcp.cloudflare.com/sse", ""),
        ("supabase", "Supabase", "mcp", "https://mcp.supabase.com/mcp", ""),
        ("stripe", "Stripe", "mcp", "https://mcp.stripe.com", ""),
        ("postgres", "Postgres", "database", "", "npx -y @modelcontextprotocol/server-postgres"),
    ];
    presets
        .into_iter()
        .map(|(id, name, kind, url, command)| ConnectorConfig {
            id: id.to_string(),
            name: name.to_string(),
            kind: kind.to_string(),
            enabled: false,
            url: url.to_string(),
            token: String::new(),
            command: command.to_string(),
        })
        .collect()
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
pub struct GitHubOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
}

impl GitHubOAuthConfig {
    pub fn effective_client_id(&self) -> String {
        if !self.client_id.trim().is_empty() {
            self.client_id.trim().to_string()
        } else {
            std::env::var("GITHUB_CLIENT_ID")
                .ok()
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        }
    }

    pub fn effective_client_secret(&self) -> String {
        if !self.client_secret.trim().is_empty() {
            self.client_secret.trim().to_string()
        } else {
            std::env::var("GITHUB_CLIENT_SECRET")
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
pub struct GitHubAppConfig {
    pub app_id: String,
    pub installation_id: String,
    pub app_slug: String,
    pub private_key_pem: String,
}

impl GitHubAppConfig {
    pub fn effective_app_id(&self) -> String {
        if !self.app_id.trim().is_empty() {
            self.app_id.trim().to_string()
        } else {
            std::env::var("GITHUB_APP_ID")
                .ok()
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        }
    }

    pub fn effective_installation_id(&self) -> String {
        if !self.installation_id.trim().is_empty() {
            self.installation_id.trim().to_string()
        } else {
            std::env::var("GITHUB_APP_INSTALLATION_ID")
                .ok()
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        }
    }

    pub fn effective_app_slug(&self) -> String {
        if !self.app_slug.trim().is_empty() {
            self.app_slug.trim().to_string()
        } else {
            std::env::var("GITHUB_APP_SLUG")
                .ok()
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        }
    }

    pub fn effective_private_key_pem(&self) -> String {
        let raw = if !self.private_key_pem.trim().is_empty() {
            self.private_key_pem.trim().to_string()
        } else {
            std::env::var("GITHUB_APP_PRIVATE_KEY")
                .ok()
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        };
        if !raw.contains('\n') && raw.contains("\\n") {
            raw.replace("\\n", "\n")
        } else {
            raw
        }
    }

    pub fn is_configured(&self) -> bool {
        !self.effective_app_id().is_empty()
            && !self.effective_installation_id().is_empty()
            && !self.effective_private_key_pem().is_empty()
    }

    pub fn install_url(&self) -> String {
        let slug = self.effective_app_slug();
        if slug.is_empty() {
            String::new()
        } else {
            format!("https://github.com/apps/{}/installations/new", url_encode(&slug))
        }
    }

    pub fn to_public_json(&self) -> Value {
        json!({
            "configured": self.is_configured(),
            "app_slug": self.effective_app_slug(),
            "install_url": self.install_url(),
        })
    }

    pub fn to_admin_json(&self) -> Value {
        json!({
            "configured": self.is_configured(),
            "app_id": self.effective_app_id(),
            "installation_id": self.effective_installation_id(),
            "app_slug": self.effective_app_slug(),
            "has_private_key": !self.effective_private_key_pem().is_empty(),
            "install_url": self.install_url(),
        })
    }

    fn to_storage_json(&self) -> Value {
        json!({
            "app_id": self.app_id,
            "installation_id": self.installation_id,
            "app_slug": self.app_slug,
            "private_key_pem": self.private_key_pem,
        })
    }

    fn from_json(v: &Value) -> Self {
        Self {
            app_id: sanitize_label(v["app_id"].as_str().unwrap_or_default()),
            installation_id: sanitize_label(v["installation_id"].as_str().unwrap_or_default()),
            app_slug: sanitize_label(v["app_slug"].as_str().unwrap_or_default()),
            private_key_pem: v["private_key_pem"].as_str().unwrap_or_default().trim().to_string(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitConfig {
    pub github_token: String,
    pub user_name: String,
    pub user_email: String,
    pub github_app: GitHubAppConfig,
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
        self.effective_github_token().is_some() || self.github_app.is_configured()
    }
}

#[derive(Clone, Debug)]
pub struct OrgConfig {
    pub configured: bool,
    pub name: String,
    pub hosting_mode: String,
    pub public_url: String,
    pub allowed_origins: Vec<String>,
    pub env_overrides: BTreeMap<String, String>,
    pub open_join: bool,
    pub members: Vec<Member>,
    pub features: OrgFeatures,
    pub providers: ProviderToggles,
    pub provider_keys: ProviderKeys,
    pub custom_provider: CustomProviderConfig,
    pub connectors: Vec<ConnectorConfig>,
    pub google_oauth: GoogleOAuthConfig,
    pub github_oauth: GitHubOAuthConfig,
    pub git: GitConfig,
}

impl Default for OrgConfig {
    fn default() -> Self {
        Self {
            configured: false,
            name: "Vouy Organization".to_string(),
            hosting_mode: "docker".to_string(),
            public_url: String::new(),
            allowed_origins: Vec::new(),
            env_overrides: BTreeMap::new(),
            open_join: false,
            members: Vec::new(),
            features: OrgFeatures::default(),
            providers: ProviderToggles::default(),
            provider_keys: ProviderKeys::default(),
            custom_provider: CustomProviderConfig::default(),
            connectors: default_connectors(),
            google_oauth: GoogleOAuthConfig::default(),
            github_oauth: GitHubOAuthConfig::default(),
            git: GitConfig::default(),
        }
    }
}

impl OrgConfig {
    fn base_origin<'a>(&'a self, fallback_origin: Option<&'a str>) -> &'a str {
        if !self.public_url.trim().is_empty() {
            self.public_url.trim().trim_end_matches('/')
        } else if let Some(origin) = fallback_origin {
            origin.trim().trim_end_matches('/')
        } else {
            "https://localhost:7332"
        }
    }

    pub fn callback_url(&self, fallback_origin: Option<&str>) -> String {
        let base = self.base_origin(fallback_origin);
        format!("{base}/auth/google/callback")
    }

    pub fn github_callback_url(&self, fallback_origin: Option<&str>) -> String {
        let base = self.base_origin(fallback_origin);
        format!("{base}/auth/github/callback")
    }

    pub fn public_summary_json(&self) -> Value {
        json!({
            "name": self.name,
            "max_seats": MAX_ORG_MEMBERS,
            "seat_count": self.members.len(),
            "open_join": self.open_join,
            "features": self.features.to_json(),
            "providers": self.providers.to_json(),
            "providers_configured": self.provider_keys.configured_json(&self.custom_provider),
            "custom_provider": self.custom_provider.to_public_json(),
            "connectors": self.connectors.iter().map(ConnectorConfig::to_public_json).collect::<Vec<_>>(),
            "oauth": {
                "google": self.google_oauth.is_configured(),
                "github": self.github_oauth.is_configured(),
            },
            "github_app": self.git.github_app.to_public_json(),
            "git_connected": self.git.is_configured(),
        })
    }

    pub fn admin_summary_json(&self, fallback_origin: Option<&str>) -> Value {
        json!({
            "configured": self.configured,
            "name": self.name,
            "hosting_mode": self.hosting_mode,
            "public_url": self.public_url,
            "allowed_origins": self.allowed_origins,
            "env_overrides": self.env_overrides,
            "open_join": self.open_join,
            "max_seats": MAX_ORG_MEMBERS,
            "seat_count": self.members.len(),
            "features": self.features.to_json(),
            "providers": self.providers.to_json(),
            "providers_configured": self.provider_keys.configured_json(&self.custom_provider),
            "providers_masked": self.provider_keys.masked_json(&self.custom_provider),
            "custom_provider": self.custom_provider.to_public_json(),
            "connectors": self.connectors.iter().map(ConnectorConfig::to_public_json).collect::<Vec<_>>(),
            "google_oauth": {
                "configured": self.google_oauth.is_configured(),
                "client_id": self.google_oauth.effective_client_id(),
                "has_client_secret": !self.google_oauth.effective_client_secret().is_empty(),
                "callback_url": self.callback_url(fallback_origin),
            },
            "github_oauth": {
                "configured": self.github_oauth.is_configured(),
                "client_id": self.github_oauth.effective_client_id(),
                "has_client_secret": !self.github_oauth.effective_client_secret().is_empty(),
                "callback_url": self.github_callback_url(fallback_origin),
            },
            "github_app": self.git.github_app.to_admin_json(),
            "git": {
                "configured": self.git.is_configured(),
                "token_masked": mask_secret(self.git.effective_github_token().as_deref()),
                "user_name": self.git.effective_user_name(),
                "user_email": self.git.effective_user_email(),
                "github_app": self.git.github_app.to_admin_json(),
            }
        })
    }

    fn to_storage_json(&self) -> Value {
        json!({
            "configured": self.configured,
            "name": self.name,
            "hosting_mode": self.hosting_mode,
            "public_url": self.public_url,
            "allowed_origins": self.allowed_origins,
            "env_overrides": self.env_overrides,
            "open_join": self.open_join,
            "members": self.members.iter().map(Member::to_storage_json).collect::<Vec<_>>(),
            "features": self.features.to_json(),
            "providers": self.providers.to_json(),
            "provider_keys": self.provider_keys.to_storage_json(),
            "custom_provider": self.custom_provider.to_storage_json(),
            "connectors": self.connectors.iter().map(ConnectorConfig::to_storage_json).collect::<Vec<_>>(),
            "google_oauth": {
                "client_id": self.google_oauth.client_id,
                "client_secret": self.google_oauth.client_secret,
            },
            "github_oauth": {
                "client_id": self.github_oauth.client_id,
                "client_secret": self.github_oauth.client_secret,
            },
            "git": {
                "github_token": self.git.github_token,
                "user_name": self.git.user_name,
                "user_email": self.git.user_email,
                "github_app": self.git.github_app.to_storage_json(),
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
        if let Some(arr) = v["allowed_origins"].as_array() {
            cfg.allowed_origins = sanitize_origins_list(arr);
        }
        if let Some(map) = v["env_overrides"].as_object() {
            for (k, val) in map {
                if let Some(s) = val.as_str()
                    && is_safe_env_key(k)
                    && !s.contains('\0')
                    && s.len() <= 4096
                {
                    cfg.env_overrides.insert(k.clone(), s.to_string());
                }
            }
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
        if v["custom_provider"].is_object() {
            cfg.custom_provider = CustomProviderConfig::from_json(&v["custom_provider"]);
        }
        if let Some(arr) = v["connectors"].as_array() {
            let mut seen_ids = HashSet::new();
            let mut loaded = Vec::new();
            for item in arr {
                if loaded.len() >= 50 {
                    break;
                }
                if let Some(c) = ConnectorConfig::from_json(item)
                    && seen_ids.insert(c.id.clone())
                {
                    loaded.push(c);
                }
            }
            cfg.connectors = loaded;
        }
        if v["google_oauth"].is_object() {
            cfg.google_oauth = GoogleOAuthConfig {
                client_id: v["google_oauth"]["client_id"].as_str().unwrap_or_default().trim().to_string(),
                client_secret: v["google_oauth"]["client_secret"].as_str().unwrap_or_default().trim().to_string(),
            };
        }
        if v["github_oauth"].is_object() {
            cfg.github_oauth = GitHubOAuthConfig {
                client_id: v["github_oauth"]["client_id"].as_str().unwrap_or_default().trim().to_string(),
                client_secret: v["github_oauth"]["client_secret"].as_str().unwrap_or_default().trim().to_string(),
            };
        }
        if v["git"].is_object() {
            let github_app = if v["git"]["github_app"].is_object() {
                GitHubAppConfig::from_json(&v["git"]["github_app"])
            } else if v["github_app"].is_object() {
                GitHubAppConfig::from_json(&v["github_app"])
            } else {
                GitHubAppConfig::default()
            };
            cfg.git = GitConfig {
                github_token: v["git"]["github_token"].as_str().unwrap_or_default().trim().to_string(),
                user_name: sanitize_label(v["git"]["user_name"].as_str().unwrap_or_default()),
                user_email: v["git"]["user_email"].as_str().unwrap_or_default().trim().to_string(),
                github_app,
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
    pub avatar_url: String,
    pub daily_token_limit: Option<u64>,
    pub daily_message_limit: Option<u64>,
    pub allowed_models: Vec<String>,
    pub github_connected: bool,
    pub github_login: String,
}

impl AuthenticatedUser {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "email": self.email,
            "name": self.name,
            "role": self.role,
            "enabled": self.enabled,
            "avatar_url": self.avatar_url,
            "daily_token_limit": self.daily_token_limit,
            "daily_message_limit": self.daily_message_limit,
            "allowed_models": self.allowed_models,
            "github_connected": self.github_connected,
            "github_login": self.github_login,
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
    pub github_client_id: String,
    pub github_client_secret: String,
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
    write_private_bytes_atomic(path, content.as_bytes())
}

pub fn write_private_bytes_atomic(path: &Path, content: &[u8]) -> Result<(), String> {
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
        f.write_all(content)?;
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

pub fn sanitize_url_field(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect::<String>()
        .chars()
        .take(512)
        .collect()
}

pub fn sanitize_command_field(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(256)
        .collect()
}

pub fn sanitize_connector_id(raw: &str) -> Option<String> {
    let clean: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '-' | '_'))
        .take(48)
        .collect();
    if clean.is_empty() { None } else { Some(clean) }
}

pub fn sanitize_string_list(arr: &[Value]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in arr {
        if out.len() >= 50 {
            break;
        }
        if let Some(s) = item.as_str() {
            let clean = sanitize_label(s);
            if !clean.is_empty() && seen.insert(clean.clone()) {
                out.push(clean);
            }
        }
    }
    out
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

pub fn is_safe_env_key(key: &str) -> bool {
    let k = key.trim();
    if k.is_empty() || k.len() > 64 {
        return false;
    }
    let first = k.as_bytes()[0];
    if !(first.is_ascii_uppercase() || first == b'_') {
        return false;
    }
    if !k.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
        return false;
    }
    if k.starts_with("DYLD_") || k.starts_with("LD_") {
        return false;
    }
    !matches!(
        k,
        "PATH" | "HOME" | "USER" | "SHELL" | "PWD" | "TMPDIR" | "IFS" | "ENV" | "BASH_ENV"
    )
}

fn sanitize_origins_list(arr: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for item in arr {
        let Some(raw) = item.as_str() else { continue };
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.is_empty()
            || trimmed.len() > 256
            || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let Some(rest) = lower
            .strip_prefix("https://")
            .or_else(|| lower.strip_prefix("http://"))
        else {
            continue;
        };
        if rest.is_empty() || rest.contains('/') || rest.contains('?') || rest.contains('#') {
            continue;
        }
        if !out.contains(&lower) && out.len() < 32 {
            out.push(lower);
        }
    }
    out
}

pub fn validate_next_url(raw: Option<&str>, public_url: &str) -> String {
    validate_next_url_with_origins(raw, public_url, &[])
}

pub fn validate_next_url_with_origins(
    raw: Option<&str>,
    public_url: &str,
    extra_org_origins: &[String],
) -> String {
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
        .chain(extra_org_origins.iter())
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
        if let Ok(cid) = std::env::var("GITHUB_CLIENT_ID") {
            config.github_oauth.client_id = cid.trim().to_string();
        }
        if let Ok(sec) = std::env::var("GITHUB_CLIENT_SECRET") {
            config.github_oauth.client_secret = sec.trim().to_string();
        }
        if !config.members.iter().any(|m| m.email == admin_email) && config.members.len() < MAX_ORG_MEMBERS {
            let id = format!("mem_{}", random_token(9).unwrap_or_else(|_| "admin".into()));
            config.members.push(Member {
                id,
                email: admin_email.clone(),
                name: admin_email.split('@').next().unwrap_or("Admin").to_string(),
                role: "admin".to_string(),
                enabled: true,
                avatar_url: String::new(),
                daily_token_limit: None,
                daily_message_limit: None,
                allowed_models: Vec::new(),
                github_token: String::new(),
                github_login: String::new(),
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
            ("xai", cfg.providers.xai, "XAI_API_KEY"),
            ("groq", cfg.providers.groq, "GROQ_API_KEY"),
            ("mistral", cfg.providers.mistral, "MISTRAL_API_KEY"),
            ("together", cfg.providers.together, "TOGETHER_API_KEY"),
            ("fireworks", cfg.providers.fireworks, "FIREWORKS_API_KEY"),
            ("perplexity", cfg.providers.perplexity, "PERPLEXITY_API_KEY"),
            ("ollama", cfg.providers.ollama, "OLLAMA_HOST"),
        ];
        for (name, enabled, env_var) in pairs {
            if enabled && let Some(val) = cfg.provider_keys.effective_key(name) {
                out.push((env_var.to_string(), val));
            }
        }
        if cfg.providers.custom {
            let custom_url = cfg.custom_provider.effective_url();
            if !custom_url.is_empty() {
                out.push(("VOUY_PROVIDER_URL".to_string(), custom_url));
            }
            if let Some(custom_key) = cfg.custom_provider.effective_api_key() {
                out.push(("VOUY_PROVIDER_KEY".to_string(), custom_key));
            }
        }
        let custom_model = cfg.custom_provider.effective_model();
        if !custom_model.is_empty() {
            out.push(("VOUY_MODEL".to_string(), custom_model));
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
        for (k, v) in &cfg.env_overrides {
            if is_safe_env_key(k) && !v.is_empty() {
                out.push((k.clone(), v.clone()));
            }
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
        if !sub.github_client_id.trim().is_empty() {
            guard.github_oauth.client_id = sub.github_client_id.trim().to_string();
        }
        if !sub.github_client_secret.trim().is_empty() {
            guard.github_oauth.client_secret = sub.github_client_secret.trim().to_string();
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
        if !sub.provider_keys.deepseek.trim().is_empty() {
            guard.provider_keys.deepseek = sub.provider_keys.deepseek.trim().to_string();
        }
        if !sub.provider_keys.xai.trim().is_empty() {
            guard.provider_keys.xai = sub.provider_keys.xai.trim().to_string();
        }
        if !sub.provider_keys.groq.trim().is_empty() {
            guard.provider_keys.groq = sub.provider_keys.groq.trim().to_string();
        }
        if !sub.provider_keys.mistral.trim().is_empty() {
            guard.provider_keys.mistral = sub.provider_keys.mistral.trim().to_string();
        }
        if !sub.provider_keys.together.trim().is_empty() {
            guard.provider_keys.together = sub.provider_keys.together.trim().to_string();
        }
        if !sub.provider_keys.fireworks.trim().is_empty() {
            guard.provider_keys.fireworks = sub.provider_keys.fireworks.trim().to_string();
        }
        if !sub.provider_keys.perplexity.trim().is_empty() {
            guard.provider_keys.perplexity = sub.provider_keys.perplexity.trim().to_string();
        }
        if !sub.provider_keys.ollama.trim().is_empty() {
            guard.provider_keys.ollama = sub.provider_keys.ollama.trim().to_string();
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
                avatar_url: String::new(),
                daily_token_limit: None,
                daily_message_limit: None,
                allowed_models: Vec::new(),
                github_token: String::new(),
                github_login: String::new(),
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
            avatar_url: member.avatar_url.clone(),
            daily_token_limit: member.daily_token_limit,
            daily_message_limit: member.daily_message_limit,
            allowed_models: member.allowed_models.clone(),
            github_connected: !member.github_token.trim().is_empty(),
            github_login: member.github_login.clone(),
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
        let next = validate_next_url_with_origins(payload["next"].as_str(), &cfg.public_url, &cfg.allowed_origins);
        let client = if payload["client"].as_str() == Some("desktop") {
            "desktop".to_string()
        } else {
            "web".to_string()
        };

        Ok(OAuthStateClaims { next, client })
    }

    /// Resolves a verified OAuth login (Google or GitHub) against org membership,
    /// enabled flag, and the hard 10-seat cap, returning `(user, signed_session_token, optional_broadcast)`.
    pub fn resolve_oauth_login(
        &self,
        raw_email: &str,
        raw_name: &str,
        raw_avatar_url: Option<&str>,
    ) -> Result<(AuthenticatedUser, String, Option<OrgBroadcast>), ApiError> {
        let email = normalize_email(raw_email)
            .ok_or_else(|| ApiError::new(400, "OAuth provider did not return a valid email address."))?;
        let clean_name = sanitize_label(raw_name);
        let clean_avatar = raw_avatar_url
            .map(str::trim)
            .filter(|u| u.starts_with("https://") && u.len() <= 512 && !u.chars().any(char::is_control))
            .unwrap_or_default()
            .to_string();
        let email_prefix = email.split('@').next().unwrap_or("Member").to_string();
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
            if !clean_name.is_empty()
                && (existing.name.trim().is_empty() || existing.name.eq_ignore_ascii_case(&email_prefix))
            {
                existing.name = clean_name;
            }
            if existing.avatar_url.trim().is_empty() && !clean_avatar.is_empty() {
                existing.avatar_url = clean_avatar;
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
                email_prefix
            } else {
                clean_name
            };
            let m = Member {
                id,
                email,
                name,
                role: "member".to_string(),
                enabled: true,
                avatar_url: clean_avatar,
                daily_token_limit: None,
                daily_message_limit: None,
                allowed_models: Vec::new(),
                github_token: String::new(),
                github_login: String::new(),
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
            avatar_url: member.avatar_url,
            daily_token_limit: member.daily_token_limit,
            daily_message_limit: member.daily_message_limit,
            allowed_models: member.allowed_models,
            github_connected: !member.github_token.trim().is_empty(),
            github_login: member.github_login,
        };
        Ok((user, token, broadcast))
    }

    pub fn resolve_google_login(
        &self,
        raw_email: &str,
        raw_name: &str,
        raw_avatar_url: Option<&str>,
    ) -> Result<(AuthenticatedUser, String, Option<OrgBroadcast>), ApiError> {
        self.resolve_oauth_login(raw_email, raw_name, raw_avatar_url)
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
            avatar_url: String::new(),
            daily_token_limit: None,
            daily_message_limit: None,
            allowed_models: Vec::new(),
            github_token: String::new(),
            github_login: String::new(),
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
        let mut obj = serde_json::Map::new();
        if let Some(en) = enabled {
            obj.insert("enabled".into(), json!(en));
        }
        if let Some(r) = role {
            obj.insert("role".into(), json!(r));
        }
        if let Some(n) = name {
            obj.insert("name".into(), json!(n));
        }
        self.patch_member(id, &Value::Object(obj))
    }

    pub fn patch_member(&self, id: &str, patch: &Value) -> Result<(Member, OrgBroadcast), ApiError> {
        let enabled = patch.get("enabled").and_then(Value::as_bool);
        let role = patch.get("role").and_then(Value::as_str);
        let name = patch.get("name").and_then(Value::as_str);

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
        if let Some(av) = patch.get("avatar_url") {
            if av.is_null() {
                guard.members[idx].avatar_url.clear();
            } else if let Some(s) = av.as_str() {
                guard.members[idx].avatar_url = sanitize_url_field(s);
            }
        }
        if let Some(tok_lim) = patch.get("daily_token_limit") {
            if tok_lim.is_null() {
                guard.members[idx].daily_token_limit = None;
            } else if let Some(v) = tok_lim.as_u64() {
                guard.members[idx].daily_token_limit = Some(v);
            } else {
                return Err(ApiError::new(400, "daily_token_limit must be a non-negative integer or null."));
            }
        }
        if let Some(msg_lim) = patch.get("daily_message_limit") {
            if msg_lim.is_null() {
                guard.members[idx].daily_message_limit = None;
            } else if let Some(v) = msg_lim.as_u64() {
                guard.members[idx].daily_message_limit = Some(v);
            } else {
                return Err(ApiError::new(400, "daily_message_limit must be a non-negative integer or null."));
            }
        }
        if let Some(models) = patch.get("allowed_models") {
            if models.is_null() {
                guard.members[idx].allowed_models.clear();
            } else if let Some(arr) = models.as_array() {
                guard.members[idx].allowed_models = sanitize_string_list(arr);
            } else {
                return Err(ApiError::new(400, "allowed_models must be an array of model names."));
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

    /// Validates and saves a profile picture from a base64 data URL (PNG/JPEG/WebP, max 512KB).
    pub fn save_member_avatar(
        &self,
        member_id: &str,
        data_url: &str,
    ) -> Result<(String, OrgBroadcast), ApiError> {
        use base64::engine::general_purpose::STANDARD as B64_STD;

        if !is_safe_member_id(member_id) {
            return Err(ApiError::new(400, "Invalid member ID."));
        }
        let raw = data_url.trim();
        let Some((header, b64_part)) = raw.split_once(',') else {
            return Err(ApiError::new(400, "Expected data:image/<type>;base64,... URL."));
        };
        let header_lower = header.to_ascii_lowercase();
        if !header_lower.starts_with("data:image/") || !header_lower.ends_with(";base64") {
            return Err(ApiError::new(400, "Only base64 PNG, JPEG, or WebP images are supported."));
        }
        let clean_b64: String = b64_part.chars().filter(|c| !c.is_whitespace()).collect();
        if clean_b64.len() > 750_000 {
            return Err(ApiError::new(413, "Avatar image exceeds 512KB limit."));
        }
        let bytes = B64_STD
            .decode(&clean_b64)
            .map_err(|_| ApiError::new(400, "Invalid base64 image payload."))?;
        if bytes.is_empty() || bytes.len() > 512 * 1024 {
            return Err(ApiError::new(413, "Avatar image must be between 1 byte and 512KB."));
        }
        let ext = detect_image_ext(&bytes)
            .ok_or_else(|| ApiError::new(400, "Unsupported image format. Upload a valid PNG, JPEG, or WebP image."))?;

        let avatars_dir = self.dir.join("avatars");
        std::fs::create_dir_all(&avatars_dir)
            .map_err(|e| ApiError::new(500, format!("Could not create avatars directory: {e}")))?;

        let file_name = format!("{member_id}.{ext}");
        let target_path = avatars_dir.join(&file_name);
        write_private_bytes_atomic(&target_path, &bytes).map_err(|e| ApiError::new(500, e))?;

        // Clean up any stale avatar files for this member with other extensions.
        for other_ext in ["png", "jpg", "webp"] {
            if other_ext != ext {
                let _ = std::fs::remove_file(avatars_dir.join(format!("{member_id}.{other_ext}")));
            }
        }

        let avatar_url = format!("/api/avatars/{file_name}?v={}", now());
        let mut guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;
        let member = guard
            .members
            .iter_mut()
            .find(|m| m.id == member_id)
            .ok_or_else(|| ApiError::new(404, "Member not found."))?;
        member.avatar_url = avatar_url.clone();
        self.persist_locked(&guard).map_err(|e| ApiError::new(500, e))?;
        let broadcast = OrgBroadcast {
            org: guard.public_summary_json(),
            revoked_emails: Vec::new(),
        };
        Ok((avatar_url, broadcast))
    }

    /// Returns a member's personal GitHub token (if set) for server-side Git/GitHub operations.
    pub fn member_github_token(&self, member_id: &str) -> Option<String> {
        let guard = self.state.lock().ok()?;
        guard
            .members
            .iter()
            .find(|m| m.id == member_id && m.enabled)
            .map(|m| m.github_token.trim().to_string())
            .filter(|t| !t.is_empty())
    }

    /// Saves or clears a member's personal GitHub token & login.
    pub fn set_member_github(
        &self,
        member_id: &str,
        token: Option<&str>,
        login: Option<&str>,
    ) -> Result<(bool, String, OrgBroadcast), ApiError> {
        let mut guard = self.state.lock().map_err(|_| ApiError::new(500, "State lock error"))?;
        let member = guard
            .members
            .iter_mut()
            .find(|m| m.id == member_id)
            .ok_or_else(|| ApiError::new(404, "Member not found."))?;

        match token {
            Some(tok) => {
                let clean_tok = tok.trim();
                if clean_tok.is_empty() {
                    member.github_token.clear();
                    member.github_login.clear();
                } else {
                    member.github_token = clean_tok.to_string();
                    if let Some(l) = login {
                        member.github_login = sanitize_label(l);
                    }
                }
            }
            None => {
                member.github_token.clear();
                member.github_login.clear();
            }
        }
        let connected = !member.github_token.is_empty();
        let gh_login = member.github_login.clone();
        self.persist_locked(&guard).map_err(|e| ApiError::new(500, e))?;
        let broadcast = OrgBroadcast {
            org: guard.public_summary_json(),
            revoked_emails: Vec::new(),
        };
        Ok((connected, gh_login, broadcast))
    }

    /// Reads an avatar file from `<org_dir>/avatars/<file>` with strict path-traversal validation.
    pub fn read_avatar_file(&self, file_name: &str) -> Result<(Vec<u8>, &'static str), ApiError> {
        let name = file_name.trim();
        if name.is_empty()
            || name.len() > 96
            || name.contains(['/', '\\', '\0'])
            || name.contains("..")
            || name.starts_with('.')
            || name.chars().any(char::is_control)
        {
            return Err(ApiError::new(400, "Invalid avatar filename."));
        }
        let Some((stem, ext)) = name.rsplit_once('.') else {
            return Err(ApiError::new(400, "Invalid avatar filename."));
        };
        if !is_safe_member_id(stem) {
            return Err(ApiError::new(400, "Invalid avatar filename."));
        }
        let content_type = match ext {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            _ => return Err(ApiError::new(400, "Unsupported avatar file extension.")),
        };
        let path = self.dir.join("avatars").join(name);
        let bytes = std::fs::read(&path).map_err(|_| ApiError::new(404, "Avatar not found."))?;
        Ok((bytes, content_type))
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
        if let Some(arr) = patch.get("allowed_origins").and_then(Value::as_array) {
            guard.allowed_origins = sanitize_origins_list(arr);
        }
        if let Some(raw_origins) = patch.get("allowed_origins").and_then(Value::as_str) {
            let items: Vec<Value> = raw_origins
                .split(',')
                .map(|s| Value::String(s.trim().to_string()))
                .collect();
            guard.allowed_origins = sanitize_origins_list(&items);
        }
        if let Some(map) = patch.get("env_overrides").and_then(Value::as_object) {
            let mut next = BTreeMap::new();
            for (k, val) in map {
                let clean_k = k.trim().to_ascii_uppercase();
                if let Some(s) = val.as_str() {
                    let v = s.trim();
                    if is_safe_env_key(&clean_k) && !v.is_empty() && !v.contains('\0') && v.len() <= 4096 {
                        next.insert(clean_k, v.to_string());
                    }
                }
            }
            guard.env_overrides = next;
        }
        if let Some(set_map) = patch.get("env_upsert").and_then(Value::as_object) {
            for (k, val) in set_map {
                let clean_k = k.trim().to_ascii_uppercase();
                if !is_safe_env_key(&clean_k) {
                    return Err(ApiError::new(400, format!("Invalid or reserved env key: {clean_k}")));
                }
                if let Some(s) = val.as_str() {
                    let v = s.trim();
                    if v.is_empty() {
                        guard.env_overrides.remove(&clean_k);
                    } else if !v.contains('\0') && v.len() <= 4096 {
                        guard.env_overrides.insert(clean_k, v.to_string());
                    }
                } else if val.is_null() {
                    guard.env_overrides.remove(&clean_k);
                }
            }
        }
        if let Some(del_k) = patch.get("env_delete").and_then(Value::as_str) {
            guard.env_overrides.remove(&del_k.trim().to_ascii_uppercase());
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
            if let Some(v) = p.get("xai").and_then(Value::as_bool) {
                guard.providers.xai = v;
            }
            if let Some(v) = p.get("groq").and_then(Value::as_bool) {
                guard.providers.groq = v;
            }
            if let Some(v) = p.get("mistral").and_then(Value::as_bool) {
                guard.providers.mistral = v;
            }
            if let Some(v) = p.get("together").and_then(Value::as_bool) {
                guard.providers.together = v;
            }
            if let Some(v) = p.get("fireworks").and_then(Value::as_bool) {
                guard.providers.fireworks = v;
            }
            if let Some(v) = p.get("perplexity").and_then(Value::as_bool) {
                guard.providers.perplexity = v;
            }
            if let Some(v) = p.get("ollama").and_then(Value::as_bool) {
                guard.providers.ollama = v;
            }
            if let Some(v) = p.get("custom").and_then(Value::as_bool) {
                guard.providers.custom = v;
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
            if let Some(v) = keys.get("xai").and_then(Value::as_str) {
                guard.provider_keys.xai = v.trim().to_string();
            }
            if let Some(v) = keys.get("groq").and_then(Value::as_str) {
                guard.provider_keys.groq = v.trim().to_string();
            }
            if let Some(v) = keys.get("mistral").and_then(Value::as_str) {
                guard.provider_keys.mistral = v.trim().to_string();
            }
            if let Some(v) = keys.get("together").and_then(Value::as_str) {
                guard.provider_keys.together = v.trim().to_string();
            }
            if let Some(v) = keys.get("fireworks").and_then(Value::as_str) {
                guard.provider_keys.fireworks = v.trim().to_string();
            }
            if let Some(v) = keys.get("perplexity").and_then(Value::as_str) {
                guard.provider_keys.perplexity = v.trim().to_string();
            }
            if let Some(v) = keys.get("ollama").and_then(Value::as_str) {
                guard.provider_keys.ollama = v.trim().to_string();
            }
        }
        if let Some(cp) = patch.get("custom_provider").and_then(Value::as_object) {
            if let Some(v) = cp.get("url").and_then(Value::as_str) {
                guard.custom_provider.url = sanitize_url_field(v);
            }
            if let Some(v) = cp.get("api_key").and_then(Value::as_str) {
                guard.custom_provider.api_key = v.trim().to_string();
            }
            if let Some(v) = cp.get("model").and_then(Value::as_str) {
                guard.custom_provider.model = sanitize_label(v);
            }
        }
        if let Some(arr) = patch.get("connectors").and_then(Value::as_array) {
            let existing: HashMap<String, ConnectorConfig> = guard
                .connectors
                .iter()
                .map(|c| (c.id.clone(), c.clone()))
                .collect();
            let mut seen = HashSet::new();
            let mut updated = Vec::new();
            for item in arr {
                if updated.len() >= 50 {
                    break;
                }
                if let Some(mut c) = ConnectorConfig::from_json(item)
                    && seen.insert(c.id.clone())
                {
                    let clear_tok = item.get("clear_token").and_then(Value::as_bool).unwrap_or(false);
                    if c.token.is_empty() && !clear_tok
                        && let Some(prev) = existing.get(&c.id)
                    {
                        c.token = prev.token.clone();
                    }
                    updated.push(c);
                }
            }
            guard.connectors = updated;
        }
        if let Some(item) = patch.get("connector_upsert").filter(|v| v.is_object()) {
            let mut c = ConnectorConfig::from_json(item)
                .ok_or_else(|| ApiError::new(400, "Connector requires a valid alphanumeric id."))?;
            let clear_tok = item.get("clear_token").and_then(Value::as_bool).unwrap_or(false);
            if let Some(existing) = guard.connectors.iter_mut().find(|x| x.id == c.id) {
                if c.token.is_empty() && !clear_tok {
                    c.token = existing.token.clone();
                }
                *existing = c;
            } else {
                if guard.connectors.len() >= 50 {
                    return Err(ApiError::new(400, "Connector limit reached (50 max)."));
                }
                guard.connectors.push(c);
            }
        }
        if let Some(del_id) = patch.get("connector_delete").and_then(Value::as_str) {
            if let Some(clean_id) = sanitize_connector_id(del_id) {
                guard.connectors.retain(|c| c.id != clean_id);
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
        if let Some(gh) = patch.get("github_oauth").and_then(Value::as_object) {
            if let Some(v) = gh.get("client_id").and_then(Value::as_str) {
                guard.github_oauth.client_id = v.trim().to_string();
            }
            if let Some(v) = gh.get("client_secret").and_then(Value::as_str) {
                guard.github_oauth.client_secret = v.trim().to_string();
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
            if let Some(app) = git.get("github_app").and_then(Value::as_object) {
                apply_github_app_patch(&mut guard.git.github_app, app);
            }
        }
        if let Some(app) = patch.get("github_app").and_then(Value::as_object) {
            apply_github_app_patch(&mut guard.git.github_app, app);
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
    if !cfg.github_oauth.client_id.is_empty() {
        lines.push(format!("GITHUB_CLIENT_ID={}", cfg.github_oauth.client_id));
    }
    if !cfg.github_oauth.client_secret.is_empty() {
        lines.push(format!("GITHUB_CLIENT_SECRET={}", cfg.github_oauth.client_secret));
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
    if !cfg.provider_keys.xai.is_empty() {
        lines.push(format!("XAI_API_KEY={}", cfg.provider_keys.xai));
    }
    if !cfg.provider_keys.groq.is_empty() {
        lines.push(format!("GROQ_API_KEY={}", cfg.provider_keys.groq));
    }
    if !cfg.provider_keys.mistral.is_empty() {
        lines.push(format!("MISTRAL_API_KEY={}", cfg.provider_keys.mistral));
    }
    if !cfg.provider_keys.together.is_empty() {
        lines.push(format!("TOGETHER_API_KEY={}", cfg.provider_keys.together));
    }
    if !cfg.provider_keys.fireworks.is_empty() {
        lines.push(format!("FIREWORKS_API_KEY={}", cfg.provider_keys.fireworks));
    }
    if !cfg.provider_keys.perplexity.is_empty() {
        lines.push(format!("PERPLEXITY_API_KEY={}", cfg.provider_keys.perplexity));
    }
    if !cfg.provider_keys.ollama.is_empty() {
        lines.push(format!("OLLAMA_HOST={}", cfg.provider_keys.ollama));
    }
    if !cfg.custom_provider.url.is_empty() {
        lines.push(format!("VOUY_PROVIDER_URL={}", cfg.custom_provider.url));
    }
    if !cfg.custom_provider.api_key.is_empty() {
        lines.push(format!("VOUY_PROVIDER_KEY={}", cfg.custom_provider.api_key));
    }
    if !cfg.custom_provider.model.is_empty() {
        lines.push(format!("VOUY_MODEL={}", cfg.custom_provider.model));
    }
    if !cfg.git.github_token.is_empty() {
        lines.push(format!("GITHUB_TOKEN={}", cfg.git.github_token));
    }
    if !cfg.git.github_app.app_id.is_empty() {
        lines.push(format!("GITHUB_APP_ID={}", cfg.git.github_app.app_id));
    }
    if !cfg.git.github_app.installation_id.is_empty() {
        lines.push(format!("GITHUB_APP_INSTALLATION_ID={}", cfg.git.github_app.installation_id));
    }
    if !cfg.git.github_app.app_slug.is_empty() {
        lines.push(format!("GITHUB_APP_SLUG={}", cfg.git.github_app.app_slug));
    }
    if !cfg.git.github_app.private_key_pem.is_empty() {
        let escaped = cfg.git.github_app.private_key_pem.replace('\n', "\\n");
        lines.push(format!("GITHUB_APP_PRIVATE_KEY={escaped}"));
    }
    if !cfg.git.user_name.is_empty() {
        lines.push(format!("GIT_AUTHOR_NAME={}", cfg.git.user_name));
    }
    if !cfg.allowed_origins.is_empty() {
        lines.push(format!("VOUY_ALLOWED_ORIGINS={}", cfg.allowed_origins.join(",")));
    }
    if !cfg.git.user_email.is_empty() {
        lines.push(format!("GIT_AUTHOR_EMAIL={}", cfg.git.user_email));
    }
    for (k, v) in &cfg.env_overrides {
        let escaped = v.replace('\n', "\\n");
        lines.push(format!("{k}={escaped}"));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn is_safe_member_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

fn detect_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        Some("png")
    } else if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some("jpg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

fn apply_github_app_patch(app: &mut GitHubAppConfig, patch: &serde_json::Map<String, Value>) {
    if let Some(v) = patch.get("app_id").and_then(Value::as_str) {
        app.app_id = sanitize_label(v);
    }
    if let Some(v) = patch.get("installation_id").and_then(Value::as_str) {
        app.installation_id = sanitize_label(v);
    }
    if let Some(v) = patch.get("app_slug").and_then(Value::as_str) {
        app.app_slug = sanitize_label(v);
    }
    if let Some(v) = patch.get("private_key_pem").and_then(Value::as_str) {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            app.private_key_pem = trimmed.to_string();
        }
    }
    if patch.get("clear_private_key").and_then(Value::as_bool) == Some(true) {
        app.private_key_pem.clear();
    }
}

/// Builds the GitHub OAuth 2.0 authorization redirect URL.
pub fn github_auth_url(client_id: &str, callback_url: &str, state: &str) -> String {
    format!(
        "https://github.com/login/oauth/authorize?client_id={}&redirect_uri={}&scope={}&state={}",
        url_encode(client_id),
        url_encode(callback_url),
        url_encode("read:user user:email repo"),
        url_encode(state),
    )
}

/// Exchanges a GitHub OAuth authorization code over strict HTTPS (`curl --proto =https`),
/// passing credentials via stdin so they never appear in process arguments.
/// Returns `(email, display_name, github_login, access_token)`.
pub async fn exchange_github_code(
    code: &str,
    client_id: &str,
    client_secret: &str,
    callback_url: &str,
) -> Result<(String, String, String, String, String), ApiError> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    use tokio::process::Command;

    let body = format!(
        "client_id={}&client_secret={}&code={}&redirect_uri={}",
        url_encode(client_id),
        url_encode(client_secret),
        url_encode(code),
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
            "Accept: application/json",
            "-H",
            "Content-Type: application/x-www-form-urlencoded",
            "--data-binary",
            "@-",
            "https://github.com/login/oauth/access_token",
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
        .map_err(|e| ApiError::new(502, format!("GitHub token exchange failed: {e}")))?;
    if !output.status.success() {
        return Err(ApiError::new(502, "GitHub token exchange request failed."));
    }
    let token_json: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| ApiError::new(502, "Invalid JSON returned by GitHub token endpoint."))?;
    let access_token = token_json["access_token"]
        .as_str()
        .filter(|s| !s.is_empty() && !s.chars().any(|c| c.is_control() || c == '"'))
        .ok_or_else(|| {
            let desc = token_json["error_description"]
                .as_str()
                .unwrap_or("GitHub did not issue an access token.");
            ApiError::new(401, desc)
        })?;

    let gh_get = |url: &'static str, tok: String| async move {
        let mut cmd = Command::new("curl");
        cmd.args([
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
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        let mut c = cmd
            .spawn()
            .map_err(|e| ApiError::new(502, format!("Could not invoke HTTPS client: {e}")))?;
        if let Some(mut stdin) = c.stdin.take() {
            let cfg = format!(
                "header = \"Authorization: Bearer {tok}\"\nheader = \"Accept: application/vnd.github+json\"\nheader = \"User-Agent: vouy-server\"\n"
            );
            let _ = stdin.write_all(cfg.as_bytes()).await;
        }
        let out = c
            .wait_with_output()
            .await
            .map_err(|e| ApiError::new(502, format!("GitHub API request failed: {e}")))?;
        if !out.status.success() {
            return Err(ApiError::new(502, "GitHub API request failed."));
        }
        serde_json::from_slice::<Value>(&out.stdout)
            .map_err(|_| ApiError::new(502, "Invalid JSON returned by GitHub API."))
    };

    let user_json = gh_get("https://api.github.com/user", access_token.to_string()).await?;
    let emails_json = gh_get("https://api.github.com/user/emails", access_token.to_string()).await?;

    let mut chosen_email: Option<String> = None;
    if let Some(arr) = emails_json.as_array() {
        // Prefer primary + verified email.
        chosen_email = arr
            .iter()
            .find(|e| e["primary"].as_bool() == Some(true) && e["verified"].as_bool() == Some(true))
            .and_then(|e| e["email"].as_str())
            .and_then(normalize_email);
        // Fallback to any verified email.
        if chosen_email.is_none() {
            chosen_email = arr
                .iter()
                .find(|e| e["verified"].as_bool() == Some(true))
                .and_then(|e| e["email"].as_str())
                .and_then(normalize_email);
        }
    }
    let email = chosen_email.ok_or_else(|| {
        ApiError::new(403, "GitHub account does not have a verified email address.")
    })?;
    let raw_name = user_json["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| user_json["login"].as_str())
        .unwrap_or_default();
    let name = sanitize_label(raw_name);
    let login = sanitize_label(user_json["login"].as_str().unwrap_or_default());
    let avatar_url = user_json["avatar_url"]
        .as_str()
        .map(str::trim)
        .filter(|u| u.starts_with("https://") && u.len() <= 512)
        .unwrap_or_default()
        .to_string();
    Ok((email, name, login, access_token.to_string(), avatar_url))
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
) -> Result<(String, String, String), ApiError> {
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
    let picture = info_json["picture"]
        .as_str()
        .map(str::trim)
        .filter(|u| u.starts_with("https://") && u.len() <= 512)
        .unwrap_or_default()
        .to_string();
    Ok((email, name, picture))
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
<html lang="en" data-theme="dark">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Vouy Server Setup</title>
<style>
:root,[data-theme="dark"]{{--bg:#0A0A0A;--surf:#141414;--field:#1C1C1C;--field-f:#242424;--pill:#262626;--text:#F2F2F2;--muted:#8E8E8E;--pri:#FFFFFF;--on-pri:#0A0A0A;--danger:#E5534B}}
[data-theme="light"]{{--bg:#FFFFFF;--surf:#F5F5F5;--field:#ECECEC;--field-f:#E2E2E2;--pill:#EAEAEA;--text:#111111;--muted:#666666;--pri:#111111;--on-pri:#FFFFFF;--danger:#C93B34}}
*{{box-sizing:border-box}}
body{{margin:0;background:var(--bg);color:var(--text);font-family:Geist,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;font-variant-numeric:tabular-nums;min-height:100vh;padding:32px 20px}}
.wrap{{max-width:660px;margin:0 auto}}
.head{{display:flex;justify-content:space-between;align-items:flex-start;gap:12px;margin-bottom:24px}}
h1{{margin:0 0 6px;font-size:26px;font-weight:700;letter-spacing:-0.03em}}
.sub{{margin:0;color:var(--muted);font-size:14px;line-height:1.5}}
.sec{{background:var(--surf);border-radius:16px;padding:22px;margin-bottom:14px}}
.sec h2{{margin:0 0 14px;font-size:14px;font-weight:600;letter-spacing:-0.01em}}
.grid{{display:grid;grid-template-columns:1fr 1fr;gap:10px}}
@media(max-width:600px){{.grid{{grid-template-columns:1fr}}}}
label{{display:block;font-size:12px;font-weight:500;color:var(--muted);margin:0 0 6px}}
input{{width:100%;background:var(--field);color:var(--text);border:none;border-radius:9999px;padding:10px 16px;font-family:inherit;font-size:13px;outline:none;margin-bottom:12px}}
input:focus{{background:var(--field-f)}}
.modes{{display:flex;gap:8px;flex-wrap:wrap;margin-bottom:14px}}
.mode{{border:none;border-radius:9999px;padding:8px 16px;font-size:13px;font-weight:500;cursor:pointer;background:var(--field);color:var(--muted)}}
.mode.on{{background:var(--pri);color:var(--on-pri);font-weight:600}}
.hint{{font-size:12px;color:var(--muted);background:var(--bg);border-radius:12px;padding:10px 14px;margin:-4px 0 14px;word-break:break-all}}
.btn{{border:none;border-radius:9999px;padding:10px 20px;font-size:13px;font-weight:600;cursor:pointer;background:var(--pri);color:var(--on-pri);text-decoration:none;display:inline-flex;align-items:center;justify-content:center}}
.btn.sec-b{{background:var(--field);color:var(--text)}}
.btn:disabled{{opacity:.45;cursor:not-allowed}}
.err{{color:var(--danger);font-size:13px;margin:10px 0 0}}
.ok{{background:var(--surf);border-radius:16px;padding:24px;display:none}}
.code{{background:var(--bg);border-radius:12px;padding:12px 14px;font-size:13px;word-break:break-all;margin:6px 0 16px}}
</style>
</head>
<body>
<main class="wrap">
<div class="head">
  <div>
    <h1>Vouy Server Setup</h1>
    <p class="sub">Configure hosting, organization admin, OAuth login, and optional model provider keys. Max 10 seats per org.</p>
  </div>
  <button type="button" class="btn sec-b" id="themeBtn">Light</button>
</div>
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
    <h2>3. OAuth Login (optional)</h2>
    <div class="hint">Google callback: <strong id="cb">{origin_e}/auth/google/callback</strong><br>GitHub callback: <strong id="ghcb">{origin_e}/auth/github/callback</strong></div>
    <div class="grid">
      <div><label for="gid">GOOGLE_CLIENT_ID</label><input id="gid" placeholder="Optional"></div>
      <div><label for="gsec">GOOGLE_CLIENT_SECRET</label><input id="gsec" type="password" placeholder="Optional"></div>
      <div><label for="ghid">GITHUB_CLIENT_ID</label><input id="ghid" placeholder="Optional"></div>
      <div><label for="ghsec">GITHUB_CLIENT_SECRET</label><input id="ghsec" type="password" placeholder="Optional"></div>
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
  <h2 style="margin:0 0 6px;font-size:18px;font-weight:700">Server Ready</h2>
  <p class="sub" style="margin-bottom:16px">Saved privately with 0600 permissions.</p>
  <label>Desktop Connect Link</label>
  <div class="code" id="dlink"></div>
  <label>Admin Session Token (save if OAuth is not configured yet)</label>
  <div class="code" id="dtok"></div>
  <a class="btn" href="/admin">Open Admin Panel</a>
</section>
</main>
<script>
let mode='docker';
const pub=document.getElementById('public_url');
const cb=document.getElementById('cb');
const ghcb=document.getElementById('ghcb');
function applyTheme(t){{document.documentElement.setAttribute('data-theme',t);localStorage.setItem('vouy_theme',t);document.getElementById('themeBtn').textContent=t==='dark'?'Light':'Dark';}}
applyTheme(localStorage.getItem('vouy_theme')||'dark');
document.getElementById('themeBtn').onclick=()=>applyTheme(document.documentElement.getAttribute('data-theme')==='dark'?'light':'dark');
function syncCb(){{const v=(pub.value||location.origin).replace(/\/+$/,'');cb.textContent=v+'/auth/google/callback';ghcb.textContent=v+'/auth/github/callback';}}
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
        github_client_id:document.getElementById('ghid').value.trim(),
        github_client_secret:document.getElementById('ghsec').value.trim(),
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
<html lang="en" data-theme="dark">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Vouy Server Admin</title>
<style>
:root,[data-theme="dark"]{--bg:#0A0A0A;--surf:#141414;--row:#101010;--field:#1C1C1C;--field-f:#262626;--pill:#262626;--pill-dim:#1A1A1A;--text:#F2F2F2;--muted:#8E8E8E;--pri:#FFFFFF;--on-pri:#0A0A0A;--danger:#E5534B;--danger-bg:#241414}
[data-theme="light"]{--bg:#FFFFFF;--surf:#F5F5F5;--row:#EFEFEF;--field:#EAEAEA;--field-f:#DFDFDF;--pill:#E2E2E2;--pill-dim:#EFEFEF;--text:#111111;--muted:#666666;--pri:#111111;--on-pri:#FFFFFF;--danger:#C93B34;--danger-bg:#F8E7E6}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--text);font-family:Geist,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;font-variant-numeric:tabular-nums;min-height:100vh}
input,button,select,textarea{font-family:inherit;outline:none;border:none}
input{background:var(--field);color:var(--text);border-radius:9999px;padding:10px 15px;font-size:13px;width:100%}
textarea{background:var(--field);color:var(--text);border-radius:12px;padding:10px 14px;font-size:12px;width:100%;resize:vertical}
input:focus,textarea:focus{background:var(--field-f)}
input::placeholder,textarea::placeholder{color:var(--muted)}
.btn{border-radius:9999px;padding:9px 16px;font-size:13px;font-weight:500;cursor:pointer;background:var(--field);color:var(--text);text-decoration:none;display:inline-flex;align-items:center;justify-content:center;gap:6px;white-space:nowrap}
.btn:hover{background:var(--field-f)}
.btn.pri{background:var(--pri);color:var(--on-pri);font-weight:600}
.btn.pri:hover{opacity:.9}
.btn.dan{background:var(--danger-bg);color:var(--danger)}
.btn:disabled{opacity:.4;cursor:not-allowed}
.pill{display:inline-flex;align-items:center;border-radius:9999px;padding:4px 11px;font-size:12px;font-weight:500;background:var(--pill-dim);color:var(--muted)}
.pill.on{background:var(--pill);color:var(--text)}
.pill.dan{background:var(--danger-bg);color:var(--danger)}
.hidden{display:none!important}
.shell{display:grid;grid-template-columns:240px 1fr;min-height:100vh}
.side{background:var(--surf);padding:20px 14px;display:flex;flex-direction:column;gap:4px;position:sticky;top:0;height:100vh;overflow-y:auto}
.brand{padding:6px 12px 16px}
.brand-title{font-size:16px;font-weight:700;letter-spacing:-0.02em;margin:0}
.brand-sub{font-size:12px;color:var(--muted);margin-top:3px}
.nav-item{width:100%;text-align:left;background:transparent;color:var(--muted);border-radius:9999px;padding:9px 14px;font-size:13px;font-weight:500;cursor:pointer;display:flex;align-items:center;justify-content:space-between}
.nav-item:hover{background:var(--field);color:var(--text)}
.nav-item.active{background:var(--pill);color:var(--text);font-weight:600}
.side-foot{margin-top:auto;padding-top:14px;display:flex;flex-direction:column;gap:8px}
.main{padding:32px 36px;max-width:920px;width:100%}
.page-head{display:flex;justify-content:space-between;align-items:center;gap:16px;flex-wrap:wrap;margin-bottom:22px}
.page-head h1{margin:0;font-size:24px;font-weight:700;letter-spacing:-0.03em}
.page-head p{margin:4px 0 0;font-size:13px;color:var(--muted)}
.sec{background:var(--surf);border-radius:16px;padding:20px;margin-bottom:14px}
.sec h2{margin:0 0 12px;font-size:14px;font-weight:600;display:flex;justify-content:space-between;align-items:center;gap:10px}
.row{display:flex;gap:8px;flex-wrap:wrap;align-items:center}
.grid2{display:grid;grid-template-columns:1fr 1fr;gap:10px}
.grid3{display:grid;grid-template-columns:repeat(3,1fr);gap:10px}
.stats{display:flex;gap:24px;flex-wrap:wrap;padding:6px 0 2px}
.stat-v{font-size:22px;font-weight:700;letter-spacing:-0.02em}
.stat-k{font-size:12px;color:var(--muted);margin-top:2px}
.list{display:flex;flex-direction:column;gap:8px;margin-top:12px}
.item{background:var(--row);border-radius:12px;padding:12px 14px;display:flex;flex-direction:column;gap:10px}
.item-top{display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap}
.item-info{display:flex;align-items:center;gap:10px;min-width:0}
.item-name{font-size:13px;font-weight:600}
.item-sub{font-size:12px;color:var(--muted);word-break:break-all}
.avatar{width:34px;height:34px;border-radius:9999px;background:var(--pill);color:var(--text);font-size:13px;font-weight:600;display:inline-flex;align-items:center;justify-content:center;overflow:hidden;flex-shrink:0}
.avatar img{width:100%;height:100%;object-fit:cover;display:block}
.avatar.lg{width:64px;height:64px;font-size:20px}
.toggles{display:grid;grid-template-columns:repeat(auto-fill,minmax(195px,1fr));gap:8px}
.tog{background:var(--row);border-radius:12px;padding:11px 14px;display:flex;justify-content:space-between;align-items:center;gap:8px;cursor:pointer}
.tog:hover{background:var(--field)}
.tog span{font-size:13px;font-weight:500}
.lbl{display:block;font-size:12px;font-weight:500;color:var(--muted);margin:0 0 6px}
.note{color:var(--muted);font-size:12px;line-height:1.5}
.toast{background:var(--pill);color:var(--text);border-radius:9999px;padding:7px 14px;font-size:12px;font-weight:500;display:inline-flex;align-items:center;margin-bottom:14px}
.err{color:var(--danger);font-size:13px;margin:0 0 12px}
.auth-wrap{min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px}
.auth{width:100%;max-width:420px;background:var(--surf);border-radius:16px;padding:28px}
.auth h1{font-size:22px;font-weight:700;letter-spacing:-0.02em;margin:0 0 6px}
.auth p{color:var(--muted);font-size:13px;margin:0 0 20px;line-height:1.5}
.stack{display:flex;flex-direction:column;gap:8px}
.code-box{background:var(--bg);border-radius:12px;padding:10px 14px;font-size:12px;color:var(--text);word-break:break-all;margin:8px 0}
@media(max-width:820px){
  .shell{grid-template-columns:1fr}
  .side{position:static;height:auto;flex-direction:row;flex-wrap:wrap;align-items:center;padding:14px}
  .brand{padding:0 8px 0 0;width:100%}
  .nav-item{width:auto;padding:7px 12px}
  .side-foot{margin-top:0;flex-direction:row;width:100%;padding-top:8px}
  .main{padding:20px 16px}
  .grid2,.grid3{grid-template-columns:1fr}
}
</style>
</head>
<body>
<div id="login" class="auth-wrap hidden">
  <section class="auth">
    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px">
      <h1>Vouy Server Admin</h1>
      <button type="button" class="btn" id="loginThemeBtn">Light</button>
    </div>
    <p>Sign in with an organization admin account or paste an admin session token.</p>
    <div class="stack" style="margin-bottom:16px">
      <a class="btn pri" href="/auth/google?next=/admin">Continue with Google</a>
      <a class="btn" href="/auth/github?next=/admin">Continue with GitHub</a>
    </div>
    <div class="row">
      <input id="tokIn" type="password" placeholder="Paste admin session token" style="flex:1">
      <button class="btn" id="tokBtn">Connect</button>
    </div>
    <div class="err" id="loginErr" style="margin-top:10px"></div>
  </section>
</div>

<div id="app" class="shell hidden">
  <aside class="side">
    <div class="brand">
      <div class="brand-title" id="orgTitle">Vouy Organization</div>
      <div class="brand-sub" id="orgMeta">0 / 10 seats · Connecting</div>
    </div>
    <button class="nav-item active" data-tab="overview">Overview &amp; General</button>
    <button class="nav-item" data-tab="members">Members &amp; Limits</button>
    <button class="nav-item" data-tab="providers">Providers &amp; Models</button>
    <button class="nav-item" data-tab="connectors">Connectors</button>
    <button class="nav-item" data-tab="git">Git &amp; GitHub</button>
    <button class="nav-item" data-tab="oauth">Auth &amp; OAuth</button>
    <button class="nav-item" data-tab="env">Environment &amp; .env</button>
    <button class="nav-item" data-tab="profile">Profile</button>
    <div class="side-foot">
      <button class="btn" id="themeBtn" style="width:100%">Light mode</button>
      <button class="btn" id="logout" style="width:100%">Disconnect</button>
    </div>
  </aside>

  <main class="main">
    <div id="appStatus" class="toast hidden"></div>
    <div id="appErr" class="err hidden"></div>

    <!-- 1. Overview & General -->
    <div class="panel" id="tab-overview">
      <div class="page-head">
        <div><h1>Overview &amp; General</h1><p>Organization workspace, access controls, and desktop pairing.</p></div>
        <button class="btn pri" id="mkLink">New desktop link</button>
      </div>
      <div id="linkBox" class="sec hidden">
        <h2>One-time desktop connect link</h2>
        <div class="code-box" id="linkVal"></div>
      </div>
      <section class="sec">
        <div class="stats">
          <div><div class="stat-v" id="statSeats">0 / 10</div><div class="stat-k">Organization seats</div></div>
          <div><div class="stat-v" id="statWs">0</div><div class="stat-k">Active sessions</div></div>
          <div><div class="stat-v" id="statConn">Connecting</div><div class="stat-k">Realtime sync</div></div>
          <div><div class="stat-v" id="statDevs">0</div><div class="stat-k">Paired devices</div></div>
        </div>
      </section>
      <section class="sec">
        <h2>General Settings</h2>
        <div class="grid2" style="margin-bottom:10px">
          <div><label class="lbl" for="orgNameIn">Organization name</label><input id="orgNameIn" placeholder="Organization name"></div>
          <div><label class="lbl" for="pubUrlIn">Public URL</label><input id="pubUrlIn" placeholder="https://vouy.example.com"></div>
        </div>
        <div class="row" style="justify-content:space-between;margin-top:8px">
          <div class="row" id="hostingModes">
            <button type="button" class="btn" data-hm="docker">Docker</button>
            <button type="button" class="btn" data-hm="reverse-proxy">Reverse Proxy</button>
            <button type="button" class="btn" data-hm="bare">Bare</button>
          </div>
          <button class="btn pri" id="saveGen">Save general</button>
        </div>
      </section>
      <section class="sec">
        <h2>Features &amp; Access</h2>
        <div class="toggles" id="features"></div>
      </section>
    </div>

    <!-- 2. Members & Limits -->
    <div class="panel hidden" id="tab-members">
      <div class="page-head">
        <div><h1>Members &amp; Limits</h1><p id="seatNote">Up to 10 seats per organization. Set per-member daily limits and allowed models.</p></div>
      </div>
      <section class="sec">
        <h2>Invite Member</h2>
        <form id="addForm" class="row">
          <input id="mEmail" type="email" placeholder="member@company.com" required style="flex:2;min-width:180px">
          <input id="mName" placeholder="Display name" style="flex:1;min-width:120px">
          <button class="btn" type="button" id="mRoleBtn" data-role="member">Role: member</button>
          <button class="btn pri" id="addBtn" type="submit">Add member</button>
        </form>
      </section>
      <section class="sec">
        <h2>Organization Members</h2>
        <div class="list" id="members"></div>
      </section>
    </div>

    <!-- 3. Providers & Models -->
    <div class="panel hidden" id="tab-providers">
      <div class="page-head">
        <div><h1>Providers &amp; Models</h1><p>Toggle model providers and configure encrypted API keys or custom OpenAI-compatible endpoints.</p></div>
        <button class="btn pri" id="saveKeys">Save keys</button>
      </div>
      <section class="sec">
        <h2>Enabled Providers</h2>
        <div class="toggles" id="providers"></div>
      </section>
      <section class="sec">
        <h2>Provider API Keys &amp; Hosts</h2>
        <div class="grid2" id="providerKeys"></div>
      </section>
      <section class="sec">
        <h2>Custom Endpoint &amp; Default Model</h2>
        <div class="grid3">
          <div><label class="lbl" for="cpUrl">VOUY_PROVIDER_URL</label><input id="cpUrl" placeholder="https://api.example.com/v1"></div>
          <div><label class="lbl" for="cpKey">VOUY_PROVIDER_KEY</label><input id="cpKey" type="password" placeholder="Optional API key"></div>
          <div><label class="lbl" for="cpModel">VOUY_MODEL</label><input id="cpModel" placeholder="Default model ID"></div>
        </div>
        <div class="row" style="margin-top:12px">
          <button class="btn pri" id="saveCustomProv">Save custom endpoint</button>
        </div>
      </section>
    </div>

    <!-- 4. Connectors -->
    <div class="panel hidden" id="tab-connectors">
      <div class="page-head">
        <div><h1>Connectors</h1><p>Sync MCP servers and integrations across all connected web and desktop clients.</p></div>
      </div>
      <section class="sec">
        <h2>Add Custom Connector</h2>
        <form id="addConnForm" class="grid2">
          <input id="cId" placeholder="ID (e.g. jira)" required>
          <input id="cName" placeholder="Display name (e.g. Jira)" required>
          <input id="cUrl" placeholder="Endpoint URL (optional)">
          <input id="cCmd" placeholder="Command (optional, for stdio/mcp)">
          <input id="cTok" type="password" placeholder="Token / Secret (optional)">
          <div class="row">
            <button type="button" class="btn" id="cKindBtn">Kind: mcp</button>
            <button type="submit" class="btn pri">Add connector</button>
          </div>
        </form>
      </section>
      <section class="sec">
        <h2>Configured Connectors</h2>
        <div class="list" id="connectorsList"></div>
      </section>
    </div>

    <!-- 5. Git & GitHub -->
    <div class="panel hidden" id="tab-git">
      <div class="page-head">
        <div><h1>Git &amp; GitHub</h1><p id="gitInfo">Connect a GitHub App or token to clone, pull, push, and manage repositories in /work.</p></div>
      </div>
      <section class="sec">
        <h2><span>GitHub App</span><span class="pill" id="ghAppPill">Not configured</span></h2>
        <div class="grid3" style="margin-bottom:10px">
          <div><label class="lbl" for="ghAppId">App ID</label><input id="ghAppId" placeholder="123456"></div>
          <div><label class="lbl" for="ghInstId">Installation ID</label><input id="ghInstId" placeholder="98765432"></div>
          <div><label class="lbl" for="ghAppSlug">App Slug</label><input id="ghAppSlug" placeholder="my-vouy-app"></div>
        </div>
        <label class="lbl" for="ghAppPem">Private Key PEM (leave blank to keep existing)</label>
        <textarea id="ghAppPem" rows="4" placeholder="-----BEGIN RSA PRIVATE KEY-----"></textarea>
        <div class="row" style="margin-top:12px">
          <button class="btn pri" id="saveGhApp">Save GitHub App</button>
          <a class="btn hidden" id="installGhAppLink" target="_blank" rel="noreferrer">Install GitHub App</a>
        </div>
      </section>
      <section class="sec">
        <h2><span>GitHub OAuth (Sign in &amp; Repo Access)</span><span class="pill" id="ghOAuthMirrorPill">Not configured</span></h2>
        <div class="note" id="ghCbMirrorInfo" style="margin-bottom:12px"></div>
        <div class="grid2">
          <div><label class="lbl" for="ghCid2">GITHUB_CLIENT_ID</label><input id="ghCid2" placeholder="GITHUB_CLIENT_ID"></div>
          <div><label class="lbl" for="ghSec2">GITHUB_CLIENT_SECRET</label><input id="ghSec2" type="password" placeholder="GITHUB_CLIENT_SECRET (leave blank to keep)"></div>
        </div>
        <div class="row" style="margin-top:12px">
          <button class="btn pri" id="saveGhOAuth2">Save GitHub OAuth</button>
        </div>
      </section>
      <section class="sec">
        <h2>Org Git Credentials &amp; Identity</h2>
        <div class="grid2" style="margin-bottom:10px">
          <div><label class="lbl" for="ghTok">Org GitHub Token (PAT fallback)</label><input id="ghTok" type="password" placeholder="ghp_... or github_pat_..."></div>
          <div><label class="lbl" for="gitName">Author Name</label><input id="gitName" placeholder="Vouy Agent"></div>
        </div>
        <div class="row">
          <input id="gitEmail" placeholder="Author Email (you@example.com)" style="flex:1;min-width:200px">
          <button class="btn pri" id="saveGit">Save Git &amp; GitHub</button>
          <button class="btn" id="loadGhBtn">Browse GitHub</button>
        </div>
      </section>
      <section class="sec">
        <h2>Clone to /work</h2>
        <form class="row" id="cloneForm">
          <input id="cloneUrl" placeholder="owner/repo or https://github.com/owner/repo.git" required style="flex:2;min-width:220px">
          <input id="cloneBranch" placeholder="Branch (optional)" style="flex:1;max-width:180px">
          <button class="btn pri" type="submit">Clone</button>
        </form>
        <div class="list" id="workRepos"></div>
        <div class="list hidden" id="ghRepos"></div>
      </section>
    </div>

    <!-- 6. Auth & OAuth -->
    <div class="panel hidden" id="tab-oauth">
      <div class="page-head">
        <div><h1>Auth &amp; OAuth</h1><p>Configure Google and GitHub OAuth for web and desktop sign-in.</p></div>
      </div>
      <section class="sec">
        <h2><span>Google OAuth 2.0</span><span class="pill" id="gOAuthPill">Not configured</span></h2>
        <div class="note" id="cbInfo" style="margin-bottom:12px"></div>
        <div class="grid2">
          <input id="gCid" placeholder="GOOGLE_CLIENT_ID">
          <input id="gSec" type="password" placeholder="GOOGLE_CLIENT_SECRET (leave blank to keep)">
        </div>
        <div class="row" style="margin-top:12px">
          <button class="btn pri" id="saveOAuth">Save Google OAuth</button>
        </div>
      </section>
      <section class="sec">
        <h2><span>GitHub OAuth</span><span class="pill" id="ghOAuthPill">Not configured</span></h2>
        <div class="note" id="ghCbInfo" style="margin-bottom:12px"></div>
        <div class="grid2">
          <input id="ghCid" placeholder="GITHUB_CLIENT_ID">
          <input id="ghSec" type="password" placeholder="GITHUB_CLIENT_SECRET (leave blank to keep)">
        </div>
        <div class="row" style="margin-top:12px">
          <button class="btn pri" id="saveGhOAuth">Save GitHub OAuth</button>
        </div>
      </section>
    </div>

    <!-- 7. Environment & .env -->
    <div class="panel hidden" id="tab-env">
      <div class="page-head">
        <div><h1>Environment &amp; .env</h1><p>Edit server origins, GitHub/provider settings, custom environment variables, and export your .env file.</p></div>
        <div class="row">
          <button class="btn" id="refreshEnvBtn">Refresh .env</button>
          <button class="btn pri" id="copyEnvBtn">Copy .env</button>
        </div>
      </div>
      <section class="sec">
        <h2>Server &amp; CORS</h2>
        <div class="grid2" style="margin-bottom:10px">
          <div><label class="lbl" for="envPubUrl">Public URL (VOUY_HOST)</label><input id="envPubUrl" placeholder="https://vouy.woozlit.com"></div>
          <div><label class="lbl" for="envOrigins">VOUY_ALLOWED_ORIGINS (comma-separated)</label><input id="envOrigins" placeholder="https://web.vo.uy,https://app.example.com"></div>
        </div>
        <div class="grid3" style="margin-bottom:10px">
          <div><label class="lbl" for="envProvUrl">VOUY_PROVIDER_URL</label><input id="envProvUrl" placeholder="https://api.example.com/v1"></div>
          <div><label class="lbl" for="envProvKey">VOUY_PROVIDER_KEY</label><input id="envProvKey" type="password" placeholder="Leave blank to keep"></div>
          <div><label class="lbl" for="envModel">VOUY_MODEL</label><input id="envModel" placeholder="Default model ID"></div>
        </div>
        <div class="row" style="margin-top:8px;justify-content:space-between">
          <span class="note">https://vo.uy and https://web.vo.uy are allowed automatically.</span>
          <button class="btn pri" id="saveEnvServer">Save server env</button>
        </div>
      </section>
      <section class="sec">
        <h2>Custom Environment Variables</h2>
        <form id="addEnvForm" class="row" style="margin-bottom:12px">
          <input id="envKeyIn" placeholder="KEY (e.g. EXA_API_KEY)" style="flex:1;min-width:160px" required>
          <input id="envValIn" placeholder="Value" style="flex:2;min-width:200px" required>
          <button type="submit" class="btn pri">Save variable</button>
        </form>
        <div class="list" id="envOverridesList"></div>
      </section>
      <section class="sec">
        <h2>Generated .env Preview</h2>
        <pre class="code-box" id="envPreview" style="white-space:pre-wrap;word-break:break-all;margin:0;min-height:120px">Click "Refresh .env" to load current server configuration.</pre>
      </section>
    </div>

    <!-- 8. Profile -->
    <div class="panel hidden" id="tab-profile">
      <div class="page-head">
        <div><h1>Profile</h1><p>Manage your admin profile picture and session.</p></div>
      </div>
      <section class="sec">
        <h2>Profile Picture</h2>
        <div class="row" style="gap:16px">
          <div class="avatar lg" id="meAvatar">A</div>
          <div style="flex:1;min-width:200px">
            <div class="item-name" id="meName">Admin</div>
            <div class="item-sub" id="meEmail" style="margin-bottom:10px"></div>
            <div class="row">
              <input id="avatarFile" type="file" accept="image/png,image/jpeg,image/webp" class="hidden">
              <button class="btn pri" id="uploadAvatarBtn">Upload photo</button>
              <span class="note">PNG, JPEG, or WebP up to 512KB</span>
            </div>
          </div>
        </div>
      </section>
    </div>
  </main>
</div>

<script>
let memToken=null,state=null,meUser=null,ws=null,addRole='member',connKind='mcp',curTab='overview';
const FEATS=[
  ['allow_web_beta','Web Beta'],
  ['allow_desktop_app','Desktop App'],
  ['allow_terminal','Terminal'],
  ['allow_browser_preview','Browser Preview'],
  ['allow_glide','Glide'],
  ['open_join','Open Join (<10)']
];
const PROVS=[
  ['anthropic','Anthropic'],
  ['openai','OpenAI'],
  ['gemini','Gemini'],
  ['openrouter','OpenRouter'],
  ['deepseek','DeepSeek'],
  ['xai','xAI (Grok)'],
  ['groq','Groq'],
  ['mistral','Mistral'],
  ['together','Together'],
  ['fireworks','Fireworks'],
  ['perplexity','Perplexity'],
  ['ollama','Ollama Host'],
  ['custom','Custom Endpoint']
];
const KINDS=['mcp','http','oauth','database','stdio'];

function applyTheme(t){
  document.documentElement.setAttribute('data-theme',t);
  localStorage.setItem('vouy_theme',t);
  document.getElementById('themeBtn').textContent=t==='dark'?'Light mode':'Dark mode';
  document.getElementById('loginThemeBtn').textContent=t==='dark'?'Light':'Dark';
}
applyTheme(localStorage.getItem('vouy_theme')||'dark');
document.getElementById('themeBtn').onclick=()=>applyTheme(document.documentElement.getAttribute('data-theme')==='dark'?'light':'dark');
document.getElementById('loginThemeBtn').onclick=()=>applyTheme(document.documentElement.getAttribute('data-theme')==='dark'?'light':'dark');

function setTab(tab){
  curTab=tab;
  document.querySelectorAll('.nav-item').forEach(b=>b.classList.toggle('active',b.dataset.tab===tab));
  document.querySelectorAll('.panel').forEach(p=>p.classList.toggle('hidden',p.id!=='tab-'+tab));
  if(tab==='env')loadEnvPreview();
}
document.querySelectorAll('.nav-item').forEach(b=>b.onclick=()=>setTab(b.dataset.tab));

function hdrs(){const h={'Content-Type':'application/json'};if(memToken)h['Authorization']='Bearer '+memToken;return h;}
async function api(path,opts={}){
  const r=await fetch(path,{credentials:'same-origin',...opts,headers:{...hdrs(),...(opts.headers||{})}});
  const d=await r.json().catch(()=>({ok:false,error:'Unexpected response'}));
  if(!r.ok||d.ok===false)throw Object.assign(new Error(d.error||('HTTP '+r.status)),{status:r.status});
  return d;
}
function showErr(msg){
  const el=document.getElementById('appErr');
  el.textContent=msg||'';
  el.classList.toggle('hidden',!msg);
}
let toastTimer=null;
function showToast(msg){
  const el=document.getElementById('appStatus');
  el.textContent=msg;
  el.classList.remove('hidden');
  clearTimeout(toastTimer);
  toastTimer=setTimeout(()=>el.classList.add('hidden'),2400);
}
function avatarEl(name,url,lg){
  const d=document.createElement('div');
  d.className='avatar'+(lg?' lg':'');
  if(url){const img=document.createElement('img');img.src=url;img.alt=name||'';d.append(img);}
  else{d.textContent=((name||'?').trim()[0]||'?').toUpperCase();}
  return d;
}

function render(){
  if(!state)return;
  const o=state.org;
  document.getElementById('orgTitle').textContent=o.name||'Vouy Organization';
  document.getElementById('statSeats').textContent=`${o.seat_count} / ${o.max_seats}`;
  document.getElementById('statWs').textContent=String(state.active_ws_clients||0);
  document.getElementById('statDevs').textContent=String((state.devices||[]).length);
  const wsStatus=document.getElementById('statConn').textContent;
  document.getElementById('orgMeta').textContent=`${o.seat_count} / ${o.max_seats} seats · ${wsStatus}`;
  const full=o.seat_count>=o.max_seats;
  document.getElementById('addBtn').disabled=full;
  document.getElementById('seatNote').textContent=full?'Org seat limit reached (10/10)':'Up to 10 seats per organization. Set per-member daily limits and allowed models.';

  const onIn=document.getElementById('orgNameIn'),puIn=document.getElementById('pubUrlIn');
  if(document.activeElement!==onIn)onIn.value=o.name||'';
  if(document.activeElement!==puIn)puIn.value=o.public_url||'';
  document.querySelectorAll('#hostingModes button').forEach(b=>b.classList.toggle('pri',b.dataset.hm===o.hosting_mode));

  const fg=document.getElementById('features');fg.innerHTML='';
  for(const [k,label] of FEATS){
    const on=k==='open_join'?!!o.open_join:!!o.features[k];
    const el=document.createElement('div');el.className='tog';
    el.innerHTML=`<span>${label}</span><span class="pill ${on?'on':''}">${on?'On':'Off'}</span>`;
    el.onclick=()=>saveSettings(k==='open_join'?{open_join:!on}:{features:{[k]:!on}});
    fg.append(el);
  }

  const ml=document.getElementById('members');ml.innerHTML='';
  for(const m of state.members){
    const row=document.createElement('div');row.className='item';
    const top=document.createElement('div');top.className='item-top';
    const info=document.createElement('div');info.className='item-info';
    const meta=document.createElement('div');
    const n=document.createElement('div');n.className='item-name';n.textContent=m.name||m.email;
    const limTxt=[
      m.daily_token_limit!=null?`${m.daily_token_limit} tok/d`:'Unlimited tok',
      m.daily_message_limit!=null?`${m.daily_message_limit} msg/d`:'Unlimited msg',
      (m.allowed_models&&m.allowed_models.length)?`${m.allowed_models.length} models`:'All models'
    ].join(' · ');
    const s=document.createElement('div');s.className='item-sub';s.textContent=`${m.email} · ${m.role} · ${limTxt}`;
    meta.append(n,s);
    info.append(avatarEl(m.name||m.email,m.avatar_url,false),meta);

    const act=document.createElement('div');act.className='row';
    const st=document.createElement('span');st.className='pill '+(m.enabled?'on':'dan');st.textContent=m.enabled?'Active':'Disabled';
    const rb=document.createElement('button');rb.className='btn';rb.textContent=m.role==='admin'?'Make member':'Make admin';
    rb.onclick=()=>patchMember(m.id,{role:m.role==='admin'?'member':'admin'});
    const eb=document.createElement('button');eb.className='btn';eb.textContent=m.enabled?'Disable':'Enable';
    eb.onclick=()=>patchMember(m.id,{enabled:!m.enabled});
    const lb=document.createElement('button');lb.className='btn';lb.textContent='Limits';
    const db=document.createElement('button');db.className='btn dan';db.textContent='Remove';
    db.onclick=()=>delMember(m.id);
    act.append(st,lb,rb,eb,db);
    top.append(info,act);

    const limBox=document.createElement('div');limBox.className='grid3 hidden';
    const tIn=document.createElement('input');tIn.type='number';tIn.min='0';tIn.placeholder='Daily token limit (blank=unlimited)';tIn.value=m.daily_token_limit!=null?String(m.daily_token_limit):'';
    const mIn=document.createElement('input');mIn.type='number';mIn.min='0';mIn.placeholder='Daily msg limit (blank=unlimited)';mIn.value=m.daily_message_limit!=null?String(m.daily_message_limit):'';
    const modIn=document.createElement('input');modIn.placeholder='Allowed models (comma-sep)';modIn.value=(m.allowed_models||[]).join(', ');
    const saveL=document.createElement('button');saveL.className='btn pri';saveL.textContent='Save limits';
    saveL.onclick=()=>{
      const tl=tIn.value.trim()===''?null:parseInt(tIn.value,10);
      const mlv=mIn.value.trim()===''?null:parseInt(mIn.value,10);
      const mods=modIn.value.split(',').map(x=>x.trim()).filter(Boolean);
      patchMember(m.id,{daily_token_limit:tl,daily_message_limit:mlv,allowed_models:mods});
    };
    const lWrap=document.createElement('div');lWrap.className='row';lWrap.append(saveL);
    limBox.append(tIn,mIn,modIn,lWrap);
    lb.onclick=()=>limBox.classList.toggle('hidden');

    row.append(top,limBox);
    ml.append(row);
  }

  const pg=document.getElementById('providers');pg.innerHTML='';
  for(const [k,label] of PROVS){
    const on=!!o.providers[k];
    const cfg=!!o.providers_configured[k];
    const el=document.createElement('div');el.className='tog';
    el.innerHTML=`<span>${label}${cfg?' · Set':''}</span><span class="pill ${on?'on':''}">${on?'On':'Off'}</span>`;
    el.onclick=()=>saveSettings({providers:{[k]:!on}});
    pg.append(el);
  }

  const pk=document.getElementById('providerKeys');
  const keyProvs=PROVS.filter(([k])=>k!=='custom');
  if(!pk.children.length){
    for(const [k,label] of keyProvs){
      const inp=document.createElement('input');
      inp.type=k==='ollama'?'text':'password';
      inp.id='pk_'+k;
      inp.placeholder=`${label} (${o.providers_masked[k]||'not set'})`;
      pk.append(inp);
    }
  } else {
    for(const [k,label] of keyProvs){
      const inp=document.getElementById('pk_'+k);
      if(inp)inp.placeholder=`${label} (${o.providers_masked[k]||'not set'})`;
    }
  }
  if(o.custom_provider){
    const cpUrl=document.getElementById('cpUrl'),cpModel=document.getElementById('cpModel'),cpKey=document.getElementById('cpKey');
    if(document.activeElement!==cpUrl)cpUrl.value=o.custom_provider.url||'';
    if(document.activeElement!==cpModel)cpModel.value=o.custom_provider.model||'';
    cpKey.placeholder=`Custom API key (${o.custom_provider.key_masked||'not set'})`;
  }

  const cl=document.getElementById('connectorsList');cl.innerHTML='';
  for(const c of (o.connectors||[])){
    const row=document.createElement('div');row.className='item';
    const top=document.createElement('div');top.className='item-top';
    const info=document.createElement('div');
    const n=document.createElement('div');n.className='item-name';n.textContent=`${c.name} (${c.kind})`;
    const s=document.createElement('div');s.className='item-sub';s.textContent=[c.url||c.command||'No endpoint',c.token_masked?('Token '+c.token_masked):null].filter(Boolean).join(' · ');
    info.append(n,s);
    const act=document.createElement('div');act.className='row';
    const tog=document.createElement('button');tog.className='btn '+(c.enabled?'pri':'');tog.textContent=c.enabled?'Enabled':'Disabled';
    tog.onclick=()=>saveSettings({connector_upsert:{id:c.id,name:c.name,kind:c.kind,enabled:!c.enabled,url:c.url,command:c.command}});
    const cfgB=document.createElement('button');cfgB.className='btn';cfgB.textContent='Configure';
    const rmB=document.createElement('button');rmB.className='btn dan';rmB.textContent='Delete';
    rmB.onclick=()=>saveSettings({connector_delete:c.id});
    act.append(tog,cfgB,rmB);
    top.append(info,act);

    const ed=document.createElement('div');ed.className='grid3 hidden';
    const uIn=document.createElement('input');uIn.placeholder='URL';uIn.value=c.url||'';
    const cmdIn=document.createElement('input');cmdIn.placeholder='Command';cmdIn.value=c.command||'';
    const tkIn=document.createElement('input');tkIn.type='password';tkIn.placeholder=`Token (${c.token_masked||'leave blank to keep'})`;
    const sv=document.createElement('button');sv.className='btn pri';sv.textContent='Save connector';
    sv.onclick=()=>{
      const payload={id:c.id,name:c.name,kind:c.kind,enabled:c.enabled,url:uIn.value.trim(),command:cmdIn.value.trim()};
      if(tkIn.value.trim())payload.token=tkIn.value.trim();
      saveSettings({connector_upsert:payload});
    };
    const w=document.createElement('div');w.className='row';w.append(sv);
    ed.append(uIn,cmdIn,tkIn,w);
    cfgB.onclick=()=>ed.classList.toggle('hidden');

    row.append(top,ed);
    cl.append(row);
  }

  document.getElementById('cbInfo').textContent=`Callback URL: ${o.google_oauth.callback_url}`;
  const gp=document.getElementById('gOAuthPill');
  gp.textContent=o.google_oauth.configured?'Configured':'Not configured';
  gp.className='pill '+(o.google_oauth.configured?'on':'');
  const gCid=document.getElementById('gCid');
  if(document.activeElement!==gCid)gCid.value=o.google_oauth.client_id||'';

  if(o.github_oauth){
    const cbTxt=`Callback URL: ${o.github_oauth.callback_url} · Wildcard: OFF · Device Flow: OFF · Expire tokens: OFF`;
    document.getElementById('ghCbInfo').textContent=cbTxt;
    document.getElementById('ghCbMirrorInfo').textContent=cbTxt;
    const ghp=document.getElementById('ghOAuthPill');
    ghp.textContent=o.github_oauth.configured?'Configured':'Not configured';
    ghp.className='pill '+(o.github_oauth.configured?'on':'');
    const ghpm=document.getElementById('ghOAuthMirrorPill');
    ghpm.textContent=ghp.textContent;
    ghpm.className=ghp.className;
    const ghCid=document.getElementById('ghCid');
    if(document.activeElement!==ghCid)ghCid.value=o.github_oauth.client_id||'';
    const ghCid2=document.getElementById('ghCid2');
    if(document.activeElement!==ghCid2)ghCid2.value=o.github_oauth.client_id||'';
  }
  const epu=document.getElementById('envPubUrl');
  if(epu&&document.activeElement!==epu)epu.value=o.public_url||'';
  const eor=document.getElementById('envOrigins');
  if(eor&&document.activeElement!==eor)eor.value=(o.allowed_origins||[]).join(',');
  if(o.custom_provider){
    const epvu=document.getElementById('envProvUrl'),epvm=document.getElementById('envModel');
    if(epvu&&document.activeElement!==epvu)epvu.value=o.custom_provider.url||'';
    if(epvm&&document.activeElement!==epvm)epvm.value=o.custom_provider.model||'';
  }
  const eol=document.getElementById('envOverridesList');
  if(eol){
    eol.innerHTML='';
    const entries=Object.entries(o.env_overrides||{});
    if(!entries.length){
      const empty=document.createElement('div');empty.className='note';empty.textContent='No custom environment variables yet.';
      eol.append(empty);
    }else{
      for(const [k,v] of entries){
        const row=document.createElement('div');row.className='item';
        const top=document.createElement('div');top.className='item-top';
        const info=document.createElement('div');
        const n=document.createElement('div');n.className='item-name';n.textContent=k;
        const s=document.createElement('div');s.className='item-sub';s.textContent=String(v).length>6?(String(v).slice(0,3)+'•••'+String(v).slice(-2)):'••••';
        info.append(n,s);
        const del=document.createElement('button');del.className='btn dan';del.textContent='Remove';
        del.onclick=()=>saveSettings({env_delete:k}).then(()=>loadEnvPreview());
        top.append(info,del);row.append(top);eol.append(row);
      }
    }
  }

  if(o.git){
    const ghApp=o.github_app||o.git.github_app;
    const statusParts=[];
    if(ghApp&&ghApp.configured)statusParts.push('GitHub App configured');
    if(o.git.token_masked)statusParts.push('PAT '+o.git.token_masked);
    document.getElementById('gitInfo').textContent=`GitHub: ${statusParts.length?statusParts.join(' · '):'Not connected'} · Commits as ${o.git.user_name} <${o.git.user_email}>`;
    const gn=document.getElementById('gitName'),ge=document.getElementById('gitEmail');
    if(document.activeElement!==gn)gn.value=o.git.user_name||'';
    if(document.activeElement!==ge)ge.value=o.git.user_email||'';
    if(ghApp){
      const ap=document.getElementById('ghAppPill');
      ap.textContent=ghApp.configured?'Configured':'Not configured';
      ap.className='pill '+(ghApp.configured?'on':'');
      const aid=document.getElementById('ghAppId'),iid=document.getElementById('ghInstId'),sl=document.getElementById('ghAppSlug');
      if(document.activeElement!==aid)aid.value=ghApp.app_id||'';
      if(document.activeElement!==iid)iid.value=ghApp.installation_id||'';
      if(document.activeElement!==sl)sl.value=ghApp.app_slug||'';
      const pem=document.getElementById('ghAppPem');
      pem.placeholder=ghApp.has_private_key?'Private key saved (paste new PEM to replace)':'-----BEGIN RSA PRIVATE KEY-----';
      const il=document.getElementById('installGhAppLink');
      if(ghApp.install_url){il.href=ghApp.install_url;il.classList.remove('hidden');}
      else{il.classList.add('hidden');}
    }
  }

  if(meUser){
    document.getElementById('meName').textContent=meUser.name||meUser.email;
    document.getElementById('meEmail').textContent=`${meUser.email} · ${meUser.role}`;
    const av=document.getElementById('meAvatar');
    av.innerHTML='';
    if(meUser.avatar_url){const img=document.createElement('img');img.src=meUser.avatar_url;img.alt='';av.append(img);}
    else{av.textContent=((meUser.name||meUser.email||'A').trim()[0]||'A').toUpperCase();}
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
      const top=document.createElement('div');top.className='item-top';
      const info=document.createElement('div');
      const n=document.createElement('div');n.className='item-name';n.textContent=`${r.name} (${r.branch})`;
      const s=document.createElement('div');s.className='item-sub';s.textContent=`${r.path}${r.dirty?(' · '+r.dirty+' changed'):''}${r.last_commit?(' · '+r.last_commit):''}`;
      info.append(n,s);
      const act=document.createElement('div');act.className='row';
      const pl=document.createElement('button');pl.className='btn';pl.textContent='Pull';
      pl.onclick=async()=>{try{await api('/api/git/pull',{method:'POST',body:JSON.stringify({name:r.name})});showToast('Pulled '+r.name);await loadWorkRepos();}catch(e){showErr(e.message);}};
      const ps=document.createElement('button');ps.className='btn';ps.textContent='Push';
      ps.onclick=async()=>{try{await api('/api/git/push',{method:'POST',body:JSON.stringify({name:r.name})});showToast('Pushed '+r.name);await loadWorkRepos();}catch(e){showErr(e.message);}};
      const rm=document.createElement('button');rm.className='btn dan';rm.textContent='Delete';
      rm.onclick=async()=>{try{await api('/api/git/repos/'+encodeURIComponent(r.name),{method:'DELETE'});showToast('Deleted '+r.name);await loadWorkRepos();}catch(e){showErr(e.message);}};
      act.append(pl,ps,rm);
      top.append(info,act);
      row.append(top);
      el.append(row);
    }
  }catch(e){showErr(e.message);}
}

async function load(){
  try{
    const [st,me]=await Promise.all([api('/api/admin/state'),api('/api/me').catch(()=>null)]);
    state=st;
    if(me&&me.user)meUser=me.user;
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
  const st=document.getElementById('statConn');
  ws.onopen=()=>{st.textContent='Connected';if(state)document.getElementById('orgMeta').textContent=`${state.org.seat_count} / ${state.org.max_seats} seats · Connected`;};
  ws.onmessage=ev=>{
    const m=JSON.parse(ev.data);
    if(m.type==='org_update'){load();}
    if(m.type==='disabled'){memToken=null;location.reload();}
  };
  ws.onclose=()=>{st.textContent='Reconnecting';setTimeout(connectWs,2500);};
}
async function patchMember(id,body){try{showErr('');await api('/api/admin/members/'+encodeURIComponent(id),{method:'PATCH',body:JSON.stringify(body)});showToast('Member updated');await load();}catch(e){showErr(e.message);}}
async function delMember(id){try{showErr('');await api('/api/admin/members/'+encodeURIComponent(id),{method:'DELETE'});showToast('Member removed');await load();}catch(e){showErr(e.message);}}
async function saveSettings(body){try{showErr('');await api('/api/admin/settings',{method:'PATCH',body:JSON.stringify(body)});showToast('Saved');await load();}catch(e){showErr(e.message);}}

document.querySelectorAll('#hostingModes button').forEach(b=>b.onclick=()=>saveSettings({hosting_mode:b.dataset.hm}));
document.getElementById('mRoleBtn').onclick=function(){addRole=addRole==='member'?'admin':'member';this.textContent='Role: '+addRole;};
document.getElementById('cKindBtn').onclick=function(){connKind=KINDS[(KINDS.indexOf(connKind)+1)%KINDS.length];this.textContent='Kind: '+connKind;};
document.getElementById('addForm').onsubmit=async e=>{
  e.preventDefault();
  try{
    showErr('');
    await api('/api/admin/members',{method:'POST',body:JSON.stringify({
      email:document.getElementById('mEmail').value.trim(),
      name:document.getElementById('mName').value.trim(),
      role:addRole
    })});
    document.getElementById('mEmail').value='';
    document.getElementById('mName').value='';
    showToast('Member added');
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
    if(k==='custom')continue;
    const el=document.getElementById('pk_'+k);
    if(el&&el.value.trim()){keys[k]=el.value.trim();el.value='';}
  }
  if(Object.keys(keys).length)await saveSettings({provider_keys:keys});
};
document.getElementById('saveCustomProv').onclick=async()=>{
  const cp={
    url:document.getElementById('cpUrl').value.trim(),
    model:document.getElementById('cpModel').value.trim()
  };
  const k=document.getElementById('cpKey').value.trim();
  if(k){cp.api_key=k;document.getElementById('cpKey').value='';}
  await saveSettings({custom_provider:cp});
};
document.getElementById('addConnForm').onsubmit=async e=>{
  e.preventDefault();
  const payload={
    id:document.getElementById('cId').value.trim(),
    name:document.getElementById('cName').value.trim(),
    kind:connKind,
    enabled:true,
    url:document.getElementById('cUrl').value.trim(),
    command:document.getElementById('cCmd').value.trim(),
    token:document.getElementById('cTok').value.trim()
  };
  await saveSettings({connector_upsert:payload});
  ['cId','cName','cUrl','cCmd','cTok'].forEach(id=>document.getElementById(id).value='');
};
document.getElementById('saveOAuth').onclick=async()=>{
  const g={client_id:document.getElementById('gCid').value.trim()};
  const s=document.getElementById('gSec').value.trim();
  if(s){g.client_secret=s;document.getElementById('gSec').value='';}
  await saveSettings({google_oauth:g});
};
document.getElementById('saveGhOAuth').onclick=async()=>{
  const gh={client_id:document.getElementById('ghCid').value.trim()};
  const s=document.getElementById('ghSec').value.trim();
  if(s){gh.client_secret=s;document.getElementById('ghSec').value='';}
  await saveSettings({github_oauth:gh});
};
document.getElementById('saveGhOAuth2').onclick=async()=>{
  const gh={client_id:document.getElementById('ghCid2').value.trim()};
  const s=document.getElementById('ghSec2').value.trim();
  if(s){gh.client_secret=s;document.getElementById('ghSec2').value='';}
  await saveSettings({github_oauth:gh});
};
async function loadEnvPreview(){
  try{
    const d=await api('/api/admin/env');
    document.getElementById('envPreview').textContent=d.env_text||'# Empty';
  }catch(e){showErr(e.message);}
}
document.getElementById('refreshEnvBtn').onclick=loadEnvPreview;
document.getElementById('copyEnvBtn').onclick=async()=>{
  try{
    const txt=document.getElementById('envPreview').textContent||'';
    await navigator.clipboard.writeText(txt);
    showToast('Copied .env');
  }catch(e){showErr('Clipboard copy failed');}
};
document.getElementById('saveEnvServer').onclick=async()=>{
  const body={
    public_url:document.getElementById('envPubUrl').value.trim(),
    allowed_origins:document.getElementById('envOrigins').value.trim(),
    custom_provider:{
      url:document.getElementById('envProvUrl').value.trim(),
      model:document.getElementById('envModel').value.trim()
    }
  };
  const k=document.getElementById('envProvKey').value.trim();
  if(k){body.custom_provider.api_key=k;document.getElementById('envProvKey').value='';}
  await saveSettings(body);
  await loadEnvPreview();
};
document.getElementById('addEnvForm').onsubmit=async e=>{
  e.preventDefault();
  const k=document.getElementById('envKeyIn').value.trim().toUpperCase();
  const v=document.getElementById('envValIn').value.trim();
  if(!k||!v)return;
  await saveSettings({env_upsert:{[k]:v}});
  document.getElementById('envKeyIn').value='';
  document.getElementById('envValIn').value='';
  await loadEnvPreview();
};
document.getElementById('saveGhApp').onclick=async()=>{
  const app={
    app_id:document.getElementById('ghAppId').value.trim(),
    installation_id:document.getElementById('ghInstId').value.trim(),
    app_slug:document.getElementById('ghAppSlug').value.trim()
  };
  const pem=document.getElementById('ghAppPem').value.trim();
  if(pem){app.private_key_pem=pem;document.getElementById('ghAppPem').value='';}
  await saveSettings({github_app:app});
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
    showToast('Repository cloned');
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
      const top=document.createElement('div');top.className='item-top';
      const info=document.createElement('div');
      const n=document.createElement('div');n.className='item-name';n.textContent=`${r.full_name}${r.private?' · private':''}`;
      const s=document.createElement('div');s.className='item-sub';s.textContent=r.description||r.default_branch;
      info.append(n,s);
      const cb=document.createElement('button');cb.className='btn pri';cb.textContent='Clone';
      cb.onclick=async()=>{try{cb.disabled=true;cb.textContent='Cloning...';await api('/api/git/clone',{method:'POST',body:JSON.stringify({repo:r.full_name})});await loadWorkRepos();cb.textContent='Cloned';}catch(ex){showErr(ex.message);cb.disabled=false;cb.textContent='Clone';}};
      top.append(info,cb);row.append(top);el.append(row);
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
document.getElementById('uploadAvatarBtn').onclick=()=>document.getElementById('avatarFile').click();
document.getElementById('avatarFile').onchange=async e=>{
  const file=e.target.files&&e.target.files[0];
  if(!file)return;
  if(file.size>512*1024){showErr('Image must be 512KB or smaller.');return;}
  const reader=new FileReader();
  reader.onload=async()=>{
    try{
      showErr('');
      await api('/api/me/avatar',{method:'POST',body:JSON.stringify({data_url:reader.result})});
      showToast('Profile photo updated');
      await load();
    }catch(ex){showErr(ex.message);}
  };
  reader.readAsDataURL(file);
  e.target.value='';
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
                    github_client_id: String::new(),
                    github_client_secret: String::new(),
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
            .resolve_google_login("newcomer@acme.com", "Newcomer", None)
            .unwrap_err();
        assert_eq!(err.status, 403);
        assert!(err.message.contains("10/10"));

        // Existing enabled member can still log in and sync avatar.
        let (user, tok, _) = store
            .resolve_google_login("user1@acme.com", "User One", Some("https://lh3.googleusercontent.com/a/test"))
            .unwrap();
        assert_eq!(user.email, "user1@acme.com");
        assert_eq!(user.avatar_url, "https://lh3.googleusercontent.com/a/test");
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
                    github_client_id: String::new(),
                    github_client_secret: String::new(),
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
        assert_eq!(store.resolve_google_login("dev@studio.io", "Dev", None).unwrap_err().status, 403);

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
                    github_client_id: String::new(),
                    github_client_secret: String::new(),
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
        let err = empty_store.resolve_google_login("attacker@evil.io", "Attacker", None).unwrap_err();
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
                    github_client_id: String::new(),
                    github_client_secret: String::new(),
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
                    github_client_id: "gh-cid-123".into(),
                    github_client_secret: "gh-secret-oauth".into(),
                    provider_keys: ProviderKeys {
                        anthropic: "sk-ant-secret-9999".into(),
                        ..ProviderKeys::default()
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

    #[test]
    fn member_limits_avatar_connectors_and_expanded_providers_work() {
        let (store, dir) = temp_store("features-v2");
        store
            .apply_setup(
                SetupSubmission {
                    hosting_mode: "docker".into(),
                    public_url: "https://vouy.example.com".into(),
                    org_name: "Vouy Labs".into(),
                    admin_email: "admin@labs.io".into(),
                    admin_name: "Admin".into(),
                    open_join: false,
                    google_client_id: String::new(),
                    google_client_secret: String::new(),
                    github_client_id: "gh-id-1".into(),
                    github_client_secret: "gh-sec-1".into(),
                    provider_keys: ProviderKeys {
                        xai: "xai-secret-1234".into(),
                        groq: "gsk-secret-5678".into(),
                        ollama: "http://127.0.0.1:11434".into(),
                        ..ProviderKeys::default()
                    },
                },
                false,
            )
            .unwrap();

        let snap = store.snapshot();
        assert_eq!(snap.github_callback_url(None), "https://vouy.example.com/auth/github/callback");
        assert!(snap.github_oauth.is_configured());
        assert_eq!(snap.connectors.len(), 10);

        // Update member limits and allowed models.
        let admin_id = snap.members[0].id.clone();
        let (updated, _) = store
            .patch_member(
                &admin_id,
                &json!({
                    "daily_token_limit": 250000,
                    "daily_message_limit": 100,
                    "allowed_models": ["claude-sonnet-5-6", "gpt-5.4"]
                }),
            )
            .unwrap();
        assert_eq!(updated.daily_token_limit, Some(250000));
        assert_eq!(updated.daily_message_limit, Some(100));
        assert_eq!(updated.allowed_models, vec!["claude-sonnet-5-6", "gpt-5.4"]);

        // Save valid PNG avatar (1x1 transparent PNG) and read it back.
        let png_1x1_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
        let (avatar_url, _) = store
            .save_member_avatar(&admin_id, &format!("data:image/png;base64,{png_1x1_b64}"))
            .unwrap();
        assert!(avatar_url.starts_with(&format!("/api/avatars/{admin_id}.png?v=")));
        let (bytes, ct) = store.read_avatar_file(&format!("{admin_id}.png")).unwrap();
        assert_eq!(ct, "image/png");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        // Reject invalid magic bytes and path traversal.
        assert_eq!(
            store
                .save_member_avatar(&admin_id, "data:image/png;base64,bm90LWEtcG5n")
                .unwrap_err()
                .status,
            400
        );
        assert_eq!(store.read_avatar_file("../org.json").unwrap_err().status, 400);
        assert_eq!(store.read_avatar_file("foo/bar.png").unwrap_err().status, 400);

        // Connectors upsert & secret masking + custom provider env.
        store
            .update_settings(&json!({
                "connector_upsert": {
                    "id": "linear",
                    "name": "Linear",
                    "kind": "mcp",
                    "enabled": true,
                    "url": "https://mcp.linear.app/sse",
                    "token": "lin_api_supersecret_9999"
                },
                "custom_provider": {
                    "url": "https://llm.internal/v1",
                    "api_key": "cust-secret-7777",
                    "model": "llama-3.3-70b"
                }
            }))
            .unwrap();

        let pub_json = store.snapshot().public_summary_json().to_string();
        assert!(!pub_json.contains("lin_api_supersecret_9999"));
        assert!(!pub_json.contains("cust-secret-7777"));
        assert!(pub_json.contains("••••9999"));
        assert!(pub_json.contains("https://llm.internal/v1"));

        let env_map: HashMap<String, String> = store.effective_provider_env().into_iter().collect();
        assert_eq!(env_map.get("XAI_API_KEY").map(String::as_str), Some("xai-secret-1234"));
        assert_eq!(env_map.get("GROQ_API_KEY").map(String::as_str), Some("gsk-secret-5678"));
        assert_eq!(env_map.get("OLLAMA_HOST").map(String::as_str), Some("http://127.0.0.1:11434"));
        assert_eq!(env_map.get("VOUY_PROVIDER_URL").map(String::as_str), Some("https://llm.internal/v1"));
        assert_eq!(env_map.get("VOUY_PROVIDER_KEY").map(String::as_str), Some("cust-secret-7777"));
        assert_eq!(env_map.get("VOUY_MODEL").map(String::as_str), Some("llama-3.3-70b"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn github_app_config_persists_and_per_user_github_token_never_leaks() {
        let (store, dir) = temp_store("gh-app-user");
        let (admin_tok, _) = store
            .apply_setup(
                SetupSubmission {
                    hosting_mode: "docker".into(),
                    public_url: "https://vouy.example.com".into(),
                    org_name: "Git Org".into(),
                    admin_email: "admin@git.io".into(),
                    admin_name: "Admin".into(),
                    open_join: false,
                    google_client_id: String::new(),
                    google_client_secret: String::new(),
                    github_client_id: String::new(),
                    github_client_secret: String::new(),
                    provider_keys: ProviderKeys::default(),
                },
                false,
            )
            .unwrap();

        let admin_id = store.snapshot().members[0].id.clone();

        // Save GitHub App config via update_settings.
        store
            .update_settings(&json!({
                "github_app": {
                    "app_id": "123456",
                    "installation_id": "987654",
                    "app_slug": "vouy-cloud-bot",
                    "private_key_pem": "-----BEGIN RSA PRIVATE KEY-----\nSUPER_SECRET_PEM_BODY\n-----END RSA PRIVATE KEY-----"
                }
            }))
            .unwrap();

        // Save per-user GitHub token.
        let (connected, login, _) = store
            .set_member_github(&admin_id, Some("gho_personal_secret_token_999"), Some("octocat"))
            .unwrap();
        assert!(connected);
        assert_eq!(login, "octocat");
        assert_eq!(
            store.member_github_token(&admin_id).as_deref(),
            Some("gho_personal_secret_token_999")
        );

        // Verify neither private key PEM nor user's GitHub token leaks in public or admin JSON.
        let pub_str = store.snapshot().public_summary_json().to_string();
        let adm_str = store.admin_state_json(1, vec![], None).to_string();
        let me_user = store.verify_session_token(&admin_tok).unwrap();
        let me_str = me_user.to_json().to_string();
        for s in [&pub_str, &adm_str, &me_str] {
            assert!(!s.contains("SUPER_SECRET_PEM_BODY"));
            assert!(!s.contains("gho_personal_secret_token_999"));
        }
        assert!(me_user.github_connected);
        assert_eq!(me_user.github_login, "octocat");
        assert!(pub_str.contains("https://github.com/apps/vouy-cloud-bot/installations/new"));

        // Reload from disk and confirm persistence.
        let reloaded = OrgStore::open(&dir).unwrap();
        let snap = reloaded.snapshot();
        assert!(snap.git.github_app.is_configured());
        assert_eq!(snap.git.github_app.app_id, "123456");
        assert_eq!(snap.git.github_app.installation_id, "987654");
        assert_eq!(snap.git.github_app.app_slug, "vouy-cloud-bot");
        assert_eq!(
            reloaded.member_github_token(&admin_id).as_deref(),
            Some("gho_personal_secret_token_999")
        );

        // Disconnect clears token and login.
        let (connected2, login2, _) = reloaded.set_member_github(&admin_id, None, None).unwrap();
        assert!(!connected2);
        assert!(login2.is_empty());
        assert!(reloaded.member_github_token(&admin_id).is_none());

        let _ = std::fs::remove_dir_all(dir);
    }
}
