//! Engine model bootstrap and interactive setup wizard for Docker,
//! reverse-proxy, and bare-metal `vouy-server` deployments.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tokio_rustls::rustls::pki_types::CertificateDer;
use tokio_rustls::rustls::pki_types::pem::PemObject;

use crate::gate::{self, Gate};
use crate::org::{
    OrgStore, ProviderKeys, SetupSubmission, build_secrets_env, normalize_email,
    sanitize_public_url, write_private_atomic,
};

const CHAT: &str = "openai-chat-completions";

/// Name, address, protocol, variable, first model.
const KNOWN: [(&str, &str, &str, &str, &str); 11] = [
    ("anthropic", "https://api.anthropic.com/v1", "anthropic-messages", "ANTHROPIC_API_KEY", "claude-sonnet-5-6"),
    ("openrouter", "https://openrouter.ai/api/v1", CHAT, "OPENROUTER_API_KEY", "openrouter/auto"),
    ("openai", "https://api.openai.com/v1", "openai-responses", "OPENAI_API_KEY", ""),
    ("deepseek", "https://api.deepseek.com/v1", CHAT, "DEEPSEEK_API_KEY", "deepseek-flash"),
    ("gemini", "https://generativelanguage.googleapis.com/v1beta/openai", CHAT, "GEMINI_API_KEY", "gemini-3.8-flash"),
    ("xai", "https://api.x.ai/v1", CHAT, "XAI_API_KEY", "grok-3"),
    ("groq", "https://api.groq.com/openai/v1", CHAT, "GROQ_API_KEY", "llama-3.3-70b-versatile"),
    ("mistral", "https://api.mistral.ai/v1", CHAT, "MISTRAL_API_KEY", "mistral-large-latest"),
    ("together", "https://api.together.xyz/v1", CHAT, "TOGETHER_API_KEY", "meta-llama/Llama-3.3-70B-Instruct-Turbo"),
    ("fireworks", "https://api.fireworks.ai/inference/v1", CHAT, "FIREWORKS_API_KEY", "accounts/fireworks/models/llama-v3p3-70b-instruct"),
    ("perplexity", "https://api.perplexity.ai", CHAT, "PERPLEXITY_API_KEY", "sonar-pro"),
];

/// Adds what is missing and leaves what the owner set.
fn fill(settings: &mut Value, env: &dyn Fn(&str) -> Option<String>) {
    if !settings.is_object() {
        *settings = json!({});
    }
    if settings["permission_mode"].is_null() {
        settings["permission_mode"] = json!("ask");
    }
    let mut add = |name: &str, url: &str, protocol: &str, var: Option<&str>, model: &str| {
        if settings["providers"][name].is_null() {
            let auth = var.map_or(json!({"type": "none"}), |v| json!({"type": "bearer", "env": v}));
            settings["providers"][name] = json!({
                "protocol": protocol, "base_url": url, "auth": auth, "fetch_models": true,
                "model_defaults": {"context_window": 128000, "max_output_tokens": 16384, "supports_tool_use": true, "supports_vision": true}
            });
        }
        if settings["provider"].is_null() {
            settings["provider"] = json!(name);
            let model = env("VOUY_MODEL").unwrap_or_else(|| model.to_string());
            if !model.is_empty() {
                settings["models"][name] = json!(model);
            }
        }
    };
    if let Some(url) = env("VOUY_PROVIDER_URL") {
        add("custom", &url, CHAT, env("VOUY_PROVIDER_KEY").map(|_| "VOUY_PROVIDER_KEY"), "");
    }
    for (name, url, protocol, var, model) in KNOWN {
        if env(var).is_some() {
            add(name, url, protocol, Some(var), model);
        }
    }
}

/// Initializes the engine's `~/.vouy/settings.json` with environment variable
/// references (never writes raw API keys to the engine home directory).
pub fn init_engine(home: &Path) -> Result<(), String> {
    let path = home.join(".vouy/settings.json");
    std::fs::create_dir_all(home.join(".vouy")).map_err(|e| format!("{}: {e}", home.display()))?;
    let mut settings = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?,
        Err(_) => json!({}),
    };
    let before = settings.clone();
    fill(&mut settings, &|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()));
    if settings["provider"].is_null() {
        eprintln!("No model yet. Set a key such as ANTHROPIC_API_KEY and start again, or configure one in /admin.");
    }
    if settings == before {
        return Ok(());
    }
    std::fs::write(&path, serde_json::to_string_pretty(&settings).unwrap_or_default()).map_err(|e| e.to_string())
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct WizardOutcome {
    pub hosting_mode: String,
    pub public_url: String,
    pub callback_url: String,
    pub admin_url: String,
    pub connect_link: String,
    pub admin_token: String,
    pub env_path: PathBuf,
}

fn prompt<R: BufRead, W: Write>(reader: &mut R, out: &mut W, label: &str, default: Option<&str>) -> Result<String, String> {
    match default {
        Some(d) if !d.is_empty() => write!(out, "{label} [{d}]: "),
        _ => write!(out, "{label}: "),
    }
    .map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(default.unwrap_or_default().to_string());
    }
    let trimmed = line.trim();
    if trimmed.is_empty() {
        Ok(default.unwrap_or_default().to_string())
    } else {
        Ok(trimmed.to_string())
    }
}

pub fn compute_public_url(hosting_mode: &str, raw_host: &str, port: &str) -> String {
    let host = raw_host.trim().trim_end_matches('/');
    if host.starts_with("https://") || host.starts_with("http://") {
        return sanitize_public_url(host);
    }
    let host = if host.is_empty() { "localhost" } else { host };
    if hosting_mode == "reverse-proxy" || port == "443" || host.contains(':') {
        format!("https://{host}")
    } else {
        format!("https://{host}:{port}")
    }
}

fn build_connect_link(gate: &Gate, hosting_mode: &str, public_url: &str, port: &str) -> Result<String, String> {
    let code = gate.new_code()?;
    let host_part = public_url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/');
    let host = if host_part.is_empty() { "YOUR-SERVER" } else { host_part };
    if hosting_mode == "reverse-proxy" {
        return Ok(format!("vouy://{host}/?code={code}"));
    }
    let host_with_port = if (host.starts_with('[') && host.ends_with(']')) || host.contains(':') {
        host.to_string()
    } else {
        format!("{host}:{port}")
    };
    let (cert, _) = gate.certificate()?;
    let cert = CertificateDer::from_pem_slice(cert.as_bytes())
        .map_err(|e| format!("The certificate can't be read: {e}"))?;
    Ok(format!("vouy://{host_with_port}/?code={code}&pin={}", gate::hash(&cert)))
}

/// Interactive CLI setup wizard using stdin/stdout.
pub fn run_wizard(data: &Path, default_listen: &str, env_out: Option<&Path>) -> Result<WizardOutcome, String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    run_wizard_with_io(data, default_listen, env_out, &mut reader, &mut writer)
}

/// Testable setup wizard implementation over arbitrary buffered I/O streams.
pub fn run_wizard_with_io<R: BufRead, W: Write>(
    data: &Path,
    default_listen: &str,
    env_out: Option<&Path>,
    reader: &mut R,
    out: &mut W,
) -> Result<WizardOutcome, String> {
    let default_port = default_listen.rsplit(':').next().unwrap_or("7332");
    writeln!(out, "\nVouy Server Setup Wizard (max 10 seats per organization)\n").map_err(|e| e.to_string())?;

    writeln!(out, "1) Hosting mode:").map_err(|e| e.to_string())?;
    writeln!(out, "   1. docker         (container image ghcr.io/mohameodo/vouy-server:beta)").map_err(|e| e.to_string())?;
    writeln!(out, "   2. reverse-proxy  (behind Caddy, Nginx, Traefik, or Cloudflare Tunnel)").map_err(|e| e.to_string())?;
    writeln!(out, "   3. bare           (direct server with built-in TLS)").map_err(|e| e.to_string())?;
    let mode_raw = prompt(reader, out, "Choose hosting mode (docker / reverse-proxy / bare)", Some("docker"))?;
    let hosting_mode = match mode_raw.to_ascii_lowercase().as_str() {
        "2" | "reverse-proxy" | "proxy" => "reverse-proxy".to_string(),
        "3" | "bare" | "direct" => "bare".to_string(),
        _ => "docker".to_string(),
    };

    let host = prompt(reader, out, "\n2) Public host or domain (e.g. vouy.example.com or 192.168.1.20)", Some("localhost"))?;
    let port = prompt(reader, out, "   Listen port", Some(default_port))?;
    let public_url = compute_public_url(&hosting_mode, &host, &port);
    let callback_url = format!("{public_url}/auth/google/callback");

    let org_name = prompt(reader, out, "\n3) Organization name", Some("Vouy Organization"))?;
    let admin_email = loop {
        let candidate = prompt(reader, out, "   Admin email", None)?;
        if let Some(valid) = normalize_email(&candidate) {
            break valid;
        }
        writeln!(out, "   Please enter a valid email address (for example: admin@company.com).").map_err(|e| e.to_string())?;
    };
    let default_admin_name = admin_email.split('@').next().unwrap_or("Admin").to_string();
    let admin_name = prompt(reader, out, "   Admin display name", Some(&default_admin_name))?;

    writeln!(out, "\n4) Google OAuth 2.0 (press Enter to skip and configure later in /admin)").map_err(|e| e.to_string())?;
    writeln!(out, "   Authorized redirect URI: {callback_url}").map_err(|e| e.to_string())?;
    let google_client_id = prompt(reader, out, "   GOOGLE_CLIENT_ID", None)?;
    let google_client_secret = if google_client_id.is_empty() {
        String::new()
    } else {
        prompt(reader, out, "   GOOGLE_CLIENT_SECRET", None)?
    };

    writeln!(out, "\n5) Provider API keys (all optional — press Enter to skip)").map_err(|e| e.to_string())?;
    let anthropic = prompt(reader, out, "   ANTHROPIC_API_KEY", None)?;
    let openai = prompt(reader, out, "   OPENAI_API_KEY", None)?;
    let gemini = prompt(reader, out, "   GEMINI_API_KEY", None)?;
    let openrouter = prompt(reader, out, "   OPENROUTER_API_KEY", None)?;

    let org = OrgStore::open(data)?;
    let gate = Gate::open(data)?;
    let (admin_token, _) = org
        .apply_setup(
            SetupSubmission {
                hosting_mode: hosting_mode.clone(),
                public_url: public_url.clone(),
                org_name,
                admin_email,
                admin_name,
                open_join: false,
                google_client_id,
                google_client_secret,
                github_client_id: String::new(),
                github_client_secret: String::new(),
                provider_keys: ProviderKeys {
                    anthropic,
                    openai,
                    gemini,
                    openrouter,
                    ..ProviderKeys::default()
                },
            },
            true,
        )
        .map_err(|e| e.message)?;

    let env_text = build_secrets_env(&org.snapshot());
    let env_path = if let Some(p) = env_out {
        write_private_atomic(p, &env_text)?;
        p.to_path_buf()
    } else {
        let default_env = org.dir().join("secrets.env");
        write_private_atomic(&default_env, &env_text)?;
        default_env
    };

    let connect_link = build_connect_link(&gate, &hosting_mode, &public_url, &port)?;
    let admin_url = format!("{public_url}/admin");

    writeln!(out, "\nSetup complete. Private 0600 configuration saved to:").map_err(|e| e.to_string())?;
    writeln!(out, "  Org config:   {}", org.dir().join("org.json").display()).map_err(|e| e.to_string())?;
    writeln!(out, "  Secrets env:  {}\n", env_path.display()).map_err(|e| e.to_string())?;

    writeln!(out, "Run your server:").map_err(|e| e.to_string())?;
    match hosting_mode.as_str() {
        "docker" => {
            writeln!(out, "  docker compose --env-file {} up -d", env_path.display()).map_err(|e| e.to_string())?;
            writeln!(
                out,
                "  # Or directly:\n  docker run -d --name vouy-server --restart unless-stopped -p {port}:{port} --env-file {} -v vouy-data:/data -v vouy-work:/work ghcr.io/mohameodo/vouy-server:beta",
                env_path.display()
            )
            .map_err(|e| e.to_string())?;
        }
        "reverse-proxy" => {
            writeln!(
                out,
                "  VOUY_PROXIED=1 VOUY_LISTEN=127.0.0.1:{port} VOUY_DATA={} vouy-server serve",
                data.display()
            )
            .map_err(|e| e.to_string())?;
            writeln!(out, "  # Point Caddy/Nginx HTTPS reverse_proxy to http://127.0.0.1:{port}").map_err(|e| e.to_string())?;
        }
        _ => {
            writeln!(
                out,
                "  VOUY_LISTEN=0.0.0.0:{port} VOUY_DATA={} vouy-server serve",
                data.display()
            )
            .map_err(|e| e.to_string())?;
        }
    }

    writeln!(out, "\nAdmin Panel URL:     {admin_url}").map_err(|e| e.to_string())?;
    writeln!(out, "OAuth Callback URL:  {callback_url}").map_err(|e| e.to_string())?;
    writeln!(out, "Desktop Connect:     {connect_link}").map_err(|e| e.to_string())?;
    writeln!(out, "Admin Session Token: {admin_token}\n").map_err(|e| e.to_string())?;

    Ok(WizardOutcome {
        hosting_mode,
        public_url,
        callback_url,
        admin_url,
        connect_link,
        admin_token,
        env_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::org::random_token;

    #[test]
    fn the_first_key_picks_the_model_and_is_not_saved() {
        let mut s = json!({});
        fill(&mut s, &|n| (n == "ANTHROPIC_API_KEY" || n == "OPENAI_API_KEY").then(|| "sk-secret".into()));
        assert_eq!((&s["provider"], &s["permission_mode"]), (&json!("anthropic"), &json!("ask")));
        assert!(s["providers"]["openai"].is_object() && !s.to_string().contains("sk-secret"));
    }

    #[test]
    fn what_the_owner_set_stays() {
        let mut s = json!({"provider": "mine", "permission_mode": "auto", "providers": {"openai": {"base_url": "https://proxy.test"}}});
        fill(&mut s, &|n| (n == "OPENAI_API_KEY").then(|| "k".into()));
        assert_eq!((&s["provider"], &s["permission_mode"], &s["providers"]["openai"]["base_url"]), (&json!("mine"), &json!("auto"), &json!("https://proxy.test")));
    }

    #[test]
    fn interactive_wizard_saves_private_config_and_outputs_commands() {
        let dir = std::env::temp_dir().join(format!("vouy-wiz-{}", random_token(8).unwrap()));
        let env_file = dir.join(".env");
        let input = concat!(
            "reverse-proxy\n",
            "vouy.acme.dev\n",
            "7332\n",
            "Acme Labs\n",
            "founder@acme.dev\n",
            "Founder\n",
            "google-cid-123\n",
            "google-secret-456\n",
            "sk-ant-test-key\n",
            "\n",
            "\n",
            "\n"
        );
        let mut reader = io::Cursor::new(input.as_bytes());
        let mut out = Vec::new();
        let res = run_wizard_with_io(&dir, "0.0.0.0:7332", Some(&env_file), &mut reader, &mut out).unwrap();

        assert_eq!(res.hosting_mode, "reverse-proxy");
        assert_eq!(res.public_url, "https://vouy.acme.dev");
        assert_eq!(res.callback_url, "https://vouy.acme.dev/auth/google/callback");
        assert_eq!(res.admin_url, "https://vouy.acme.dev/admin");
        assert!(res.connect_link.starts_with("vouy://vouy.acme.dev/?code="));

        let printed = String::from_utf8(out).unwrap();
        assert!(printed.contains("VOUY_PROXIED=1"));
        assert!(printed.contains("https://vouy.acme.dev/auth/google/callback"));

        // Verify persisted org & valid admin token & 0o600 permissions.
        let reloaded = OrgStore::open(&dir).unwrap();
        assert!(reloaded.is_configured());
        let user = reloaded.verify_session_token(&res.admin_token).unwrap();
        assert_eq!(user.email, "founder@acme.dev");
        assert_eq!(user.role, "admin");
        let snap = reloaded.snapshot();
        assert_eq!(snap.name, "Acme Labs");
        assert_eq!(snap.google_oauth.client_id, "google-cid-123");
        assert_eq!(snap.provider_keys.anthropic, "sk-ant-test-key");

        let env_saved = std::fs::read_to_string(&env_file).unwrap();
        assert!(env_saved.contains("VOUY_PROXIED=1"));
        assert!(env_saved.contains("GOOGLE_CLIENT_ID=google-cid-123"));
        assert!(env_saved.contains("ANTHROPIC_API_KEY=sk-ant-test-key"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&env_file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = std::fs::remove_dir_all(dir);
    }
}
