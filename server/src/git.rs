//! Sandboxed Git & GitHub repository management for `vouy-server`.
//!
//! Clones, pulls, pushes, switches branches, and lists Git repositories inside
//! `/work` as the sandboxed engine user (`vouy`), while passing GitHub tokens
//! via ephemeral `http.extraHeader` (never written into `.git/config` or args
//! when calling GitHub API via `curl -K -`).

use std::path::{Path, PathBuf};
use std::process::Stdio;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::Config;
use crate::org::{ApiError, now, random_token, write_private_atomic};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRepo {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub remote: String,
    pub dirty: usize,
    pub last_commit: String,
}

impl WorkRepo {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "path": self.path,
            "branch": self.branch,
            "remote": self.remote,
            "dirty": self.dirty,
            "last_commit": self.last_commit,
        })
    }
}

pub fn validate_repo_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty()
        || name.len() > 100
        || name.starts_with(['.', '-'])
        || name.contains(['/', '\\', ' '])
        || name.contains("..")
        || name.chars().any(char::is_control)
    {
        return Err(ApiError::new(
            400,
            "Repository folder name must not contain slashes, spaces, or leading dots/dashes.",
        ));
    }
    Ok(name.to_string())
}

pub fn validate_branch(raw: &str) -> Result<String, ApiError> {
    let b = raw.trim();
    if b.is_empty()
        || b.len() > 120
        || b.starts_with('-')
        || b.contains("..")
        || b.contains([' ', '\t', '\\'])
        || b.chars().any(char::is_control)
    {
        return Err(ApiError::new(400, "Invalid branch name."));
    }
    Ok(b.to_string())
}

/// Accepts `owner/repo` shorthand or an `https://` Git URL.
/// Returns `(clone_url, inferred_folder_name)`.
pub fn normalize_repo_url(raw: &str) -> Result<(String, String), ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(ApiError::new(
            400,
            "Enter a GitHub repo (owner/repo) or an https:// Git URL.",
        ));
    }

    let url = if let Some(rest) = trimmed.strip_prefix("https://") {
        if rest.is_empty() || rest.contains('@') {
            return Err(ApiError::new(
                400,
                "Use a clean https:// URL without embedded credentials.",
            ));
        }
        trimmed.to_string()
    } else if trimmed.contains("://") {
        return Err(ApiError::new(
            400,
            "Only https:// Git URLs or owner/repo shorthand are allowed.",
        ));
    } else {
        // Shorthand: owner/repo (optionally ending in .git)
        let clean = trimmed.trim_matches('/');
        let mut parts = clean.split('/');
        let owner = parts.next().unwrap_or_default();
        let repo = parts.next().unwrap_or_default();
        if owner.is_empty()
            || repo.is_empty()
            || parts.next().is_some()
            || owner.starts_with('.')
            || repo.starts_with('.')
            || !owner
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            || !repo
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(ApiError::new(
                400,
                "Use owner/repo (e.g. mohameodo/vouy) or an https:// Git URL.",
            ));
        }
        let repo_git = if repo.ends_with(".git") {
            repo.to_string()
        } else {
            format!("{repo}.git")
        };
        format!("https://github.com/{owner}/{repo_git}")
    };

    let last = url
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .trim_end_matches(".git");
    let folder = validate_repo_name(last)?;
    Ok((url, folder))
}

fn github_auth_header(token: &str) -> String {
    let creds = format!("x-access-token:{}", token.trim());
    let encoded = B64_STD.encode(creds.as_bytes());
    format!("http.https://github.com/.extraheader=AUTHORIZATION: basic {encoded}")
}

fn git_cmd(config: &Config, token: Option<&str>) -> Command {
    let mut cmd = config.command(Path::new("git"));
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    cmd.args(["-c", "core.fsmonitor=false"]);
    if let Some(tok) = token.map(str::trim).filter(|t| !t.is_empty()) {
        cmd.args(["-c", &github_auth_header(tok)]);
    }
    cmd
}

async fn run_git(mut cmd: Command) -> Result<String, ApiError> {
    let out = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| ApiError::new(500, format!("Failed to run git: {e}")))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() {
        let msg = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            "git command failed.".to_string()
        };
        return Err(ApiError::new(400, redact_secrets(&msg)));
    }
    Ok(stdout)
}

fn redact_secrets(text: &str) -> String {
    // Strip any accidental basic auth or ghp_/github_pat_ tokens from error messages.
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        if word.starts_with("ghp_")
            || word.starts_with("github_pat_")
            || word.starts_with("gho_")
            || word.starts_with("ghs_")
            || word.contains("AUTHORIZATION:")
        {
            out.push_str("[redacted]");
        } else {
            out.push_str(word);
        }
    }
    out.chars().take(400).collect()
}

fn repo_path_in_work(work: &Path, name: &str) -> Result<PathBuf, ApiError> {
    let clean = validate_repo_name(name)?;
    let path = work.join(&clean);
    if !path.is_dir() || !path.join(".git").exists() {
        return Err(ApiError::new(
            404,
            format!("Git repository '{clean}' was not found in /work."),
        ));
    }
    Ok(path)
}

async fn inspect_repo(config: &Config, name: String, path: &Path) -> WorkRepo {
    let dir_str = path.to_string_lossy().to_string();

    let mut b_cmd = git_cmd(config, None);
    b_cmd.args(["-C", &dir_str, "rev-parse", "--abbrev-ref", "HEAD"]);
    let branch = run_git(b_cmd).await.unwrap_or_else(|_| "HEAD".to_string());

    let mut r_cmd = git_cmd(config, None);
    r_cmd.args(["-C", &dir_str, "remote", "get-url", "origin"]);
    let remote = run_git(r_cmd).await.unwrap_or_default();

    let mut s_cmd = git_cmd(config, None);
    s_cmd.args(["-C", &dir_str, "status", "--porcelain"]);
    let dirty = run_git(s_cmd)
        .await
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);

    let mut l_cmd = git_cmd(config, None);
    l_cmd.args(["-C", &dir_str, "log", "-1", "--pretty=format:%h %s"]);
    let last_commit = run_git(l_cmd).await.unwrap_or_default();

    WorkRepo {
        name,
        path: dir_str,
        branch,
        remote,
        dirty,
        last_commit,
    }
}

/// Lists all cloned Git repositories inside `config.work`.
pub async fn list_work_repos(config: &Config) -> Vec<WorkRepo> {
    let Ok(entries) = std::fs::read_dir(&config.work) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.is_dir() && p.join(".git").exists() {
                let name = e.file_name().to_string_lossy().to_string();
                if !name.starts_with('.') {
                    return Some((name, p));
                }
            }
            None
        })
        .collect();
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::with_capacity(dirs.len());
    for (name, path) in dirs {
        out.push(inspect_repo(config, name, &path).await);
    }
    out
}

/// Clones a GitHub or HTTPS Git repository into `/work/<folder>`.
pub async fn clone_repo(
    config: &Config,
    raw_repo: &str,
    custom_name: Option<&str>,
    branch: Option<&str>,
    token: Option<&str>,
    git_name: &str,
    git_email: &str,
) -> Result<WorkRepo, ApiError> {
    let (url, inferred) = normalize_repo_url(raw_repo)?;
    let folder = match custom_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => validate_repo_name(n)?,
        None => inferred,
    };
    let target = config.work.join(&folder);
    if target.exists() {
        return Err(ApiError::new(
            409,
            format!("Folder '{folder}' already exists in /work."),
        ));
    }

    let mut cmd = git_cmd(config, token);
    cmd.arg("clone");
    if let Some(b) = branch.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_b = validate_branch(b)?;
        cmd.args(["--branch", &valid_b]);
    }
    cmd.args(["--", &url, &target.to_string_lossy()]);
    run_git(cmd).await?;

    // Set local Git identity so the cloud agent can commit cleanly right away.
    let target_str = target.to_string_lossy().to_string();
    if !git_name.trim().is_empty() {
        let mut c = git_cmd(config, None);
        c.args(["-C", &target_str, "config", "user.name", git_name.trim()]);
        let _ = run_git(c).await;
    }
    if !git_email.trim().is_empty() {
        let mut c = git_cmd(config, None);
        c.args(["-C", &target_str, "config", "user.email", git_email.trim()]);
        let _ = run_git(c).await;
    }

    Ok(inspect_repo(config, folder, &target).await)
}

pub async fn pull_repo(
    config: &Config,
    name: &str,
    token: Option<&str>,
) -> Result<(WorkRepo, String), ApiError> {
    let path = repo_path_in_work(&config.work, name)?;
    let dir_str = path.to_string_lossy().to_string();
    let mut cmd = git_cmd(config, token);
    cmd.args(["-C", &dir_str, "pull", "--ff-only"]);
    let output = run_git(cmd).await?;
    let repo = inspect_repo(config, name.trim().to_string(), &path).await;
    Ok((repo, output))
}

pub async fn push_repo(
    config: &Config,
    name: &str,
    branch: Option<&str>,
    token: Option<&str>,
) -> Result<(WorkRepo, String), ApiError> {
    let path = repo_path_in_work(&config.work, name)?;
    let dir_str = path.to_string_lossy().to_string();
    let mut cmd = git_cmd(config, token);
    cmd.args(["-C", &dir_str, "push", "-u", "origin"]);
    if let Some(b) = branch.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_b = validate_branch(b)?;
        cmd.arg(valid_b);
    } else {
        cmd.arg("HEAD");
    }
    let output = run_git(cmd).await?;
    let repo = inspect_repo(config, name.trim().to_string(), &path).await;
    Ok((repo, output))
}

pub async fn checkout_branch(
    config: &Config,
    name: &str,
    branch: &str,
    create: bool,
) -> Result<WorkRepo, ApiError> {
    let path = repo_path_in_work(&config.work, name)?;
    let dir_str = path.to_string_lossy().to_string();
    let valid_b = validate_branch(branch)?;
    let mut cmd = git_cmd(config, None);
    cmd.args(["-C", &dir_str, "checkout"]);
    if create {
        cmd.arg("-b");
    }
    cmd.arg(&valid_b);
    run_git(cmd).await?;
    Ok(inspect_repo(config, name.trim().to_string(), &path).await)
}

pub async fn delete_repo(config: &Config, name: &str) -> Result<String, ApiError> {
    let clean = validate_repo_name(name)?;
    let path = repo_path_in_work(&config.work, &clean)?;
    std::fs::remove_dir_all(&path)
        .map_err(|e| ApiError::new(500, format!("Failed to remove repository: {e}")))?;
    Ok(clean)
}

async fn github_api_get(url: &str, token: &str) -> Result<Value, ApiError> {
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

    let mut child = cmd
        .spawn()
        .map_err(|e| ApiError::new(502, format!("Could not invoke curl: {e}")))?;
    let cfg = format!(
        "header = \"Authorization: Bearer {}\"\nheader = \"Accept: application/vnd.github+json\"\nheader = \"User-Agent: vouy-server\"\nheader = \"X-GitHub-Api-Version: 2022-11-28\"\n",
        token.trim().replace('"', "")
    );
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cfg.as_bytes()).await;
    }
    let out = child
        .wait_with_output()
        .await
        .map_err(|e| ApiError::new(502, format!("GitHub API request failed: {e}")))?;
    if !out.status.success() {
        return Err(ApiError::new(502, "GitHub API request failed."));
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|_| ApiError::new(502, "Invalid JSON returned by GitHub API."))
}

/// Fetches the GitHub username (`login`) for a personal access or OAuth token.
pub async fn fetch_github_login(token: &str) -> Option<String> {
    let tok = token.trim();
    if tok.is_empty() {
        return None;
    }
    let val = github_api_get("https://api.github.com/user", tok).await.ok()?;
    val["login"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

/// Mints a short-lived GitHub App installation access token using an RS256 JWT
/// signed via `openssl dgst -sha256 -sign` (zero extra crypto crates).
pub async fn mint_github_app_installation_token(
    app_id: &str,
    installation_id: &str,
    private_key_pem: &str,
) -> Result<String, ApiError> {
    let aid = app_id.trim();
    let iid = installation_id.trim();
    let pem = private_key_pem.trim();
    if aid.is_empty()
        || iid.is_empty()
        || pem.is_empty()
        || !aid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || !iid.chars().all(|c| c.is_ascii_digit())
    {
        return Err(ApiError::new(
            400,
            "Invalid GitHub App configuration (check App ID, Installation ID, and Private Key PEM).",
        ));
    }

    let issued = now();
    let header_b64 = B64_URL.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let payload_json = json!({
        "iat": issued.saturating_sub(60),
        "exp": issued.saturating_add(9 * 60),
        "iss": aid,
    })
    .to_string();
    let payload_b64 = B64_URL.encode(payload_json.as_bytes());
    let signing_input = format!("{header_b64}.{payload_b64}");

    let suffix = random_token(10).map_err(|e| ApiError::new(500, e))?;
    let key_path = std::env::temp_dir().join(format!("vouy-ghapp-{suffix}.pem"));
    write_private_atomic(&key_path, pem).map_err(|e| ApiError::new(500, e))?;

    let sign_res = async {
        let mut child = Command::new("openssl")
            .args(["dgst", "-sha256", "-sign"])
            .arg(&key_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| ApiError::new(500, format!("Could not invoke openssl to sign GitHub App JWT: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(signing_input.as_bytes()).await;
        }
        let out = child
            .wait_with_output()
            .await
            .map_err(|e| ApiError::new(500, format!("openssl signing failed: {e}")))?;
        if !out.status.success() || out.stdout.is_empty() {
            return Err(ApiError::new(
                400,
                "Failed to sign GitHub App JWT. Verify that Private Key PEM is a valid RSA key.",
            ));
        }
        Ok(out.stdout)
    }
    .await;
    let _ = std::fs::remove_file(&key_path);
    let sig_bytes = sign_res?;
    let jwt = format!("{signing_input}.{}", B64_URL.encode(&sig_bytes));

    let url = format!("https://api.github.com/app/installations/{iid}/access_tokens");
    let mut child = Command::new("curl")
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
            "-K",
            "-",
            &url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ApiError::new(502, format!("Could not invoke curl: {e}")))?;
    let cfg = format!(
        "header = \"Authorization: Bearer {jwt}\"\nheader = \"Accept: application/vnd.github+json\"\nheader = \"User-Agent: vouy-server\"\nheader = \"X-GitHub-Api-Version: 2022-11-28\"\n"
    );
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cfg.as_bytes()).await;
    }
    let out = child
        .wait_with_output()
        .await
        .map_err(|e| ApiError::new(502, format!("GitHub App token exchange failed: {e}")))?;
    if !out.status.success() {
        return Err(ApiError::new(502, "GitHub App installation token exchange failed."));
    }
    let json_val: Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| ApiError::new(502, "Invalid JSON returned by GitHub App token endpoint."))?;
    let tok = json_val["token"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            let msg = json_val["message"]
                .as_str()
                .unwrap_or("GitHub App did not return an installation access token.");
            ApiError::new(401, format!("GitHub App auth failed: {msg}"))
        })?;
    Ok(tok.to_string())
}

/// Fetches the authenticated GitHub user (or GitHub App installation) and their accessible repositories.
pub async fn fetch_github_repos(token: &str, query: Option<&str>) -> Result<Value, ApiError> {
    let tok = token.trim();
    if tok.is_empty() {
        return Err(ApiError::new(
            400,
            "GitHub is not connected. Connect your GitHub account, configure a GitHub App, or add a token in Admin -> Git & GitHub.",
        ));
    }

    let (login, arr_val) = if tok.starts_with("ghs_") {
        let inst_val = github_api_get("https://api.github.com/installation/repositories?per_page=60", tok).await?;
        let Some(arr) = inst_val["repositories"].as_array() else {
            let msg = inst_val["message"]
                .as_str()
                .unwrap_or("Could not list GitHub App installation repositories.");
            return Err(ApiError::new(502, msg));
        };
        ("github-app".to_string(), arr.clone())
    } else {
        let user_val = github_api_get("https://api.github.com/user", tok).await?;
        if let Some(msg) = user_val["message"].as_str()
            && user_val["login"].is_null()
        {
            return Err(ApiError::new(401, format!("GitHub authentication failed: {msg}")));
        }
        let login = user_val["login"].as_str().unwrap_or_default().to_string();

        let repos_val = github_api_get(
            "https://api.github.com/user/repos?sort=updated&per_page=60&affiliation=owner,collaborator,organization_member",
            tok,
        )
        .await?;
        let Some(arr) = repos_val.as_array() else {
            let msg = repos_val["message"]
                .as_str()
                .unwrap_or("Could not list GitHub repositories.");
            return Err(ApiError::new(502, msg));
        };
        (login, arr.clone())
    };

    let needle = query.unwrap_or_default().trim().to_ascii_lowercase();
    let repos: Vec<Value> = arr_val
        .iter()
        .filter_map(|r| {
            let full_name = r["full_name"].as_str()?;
            let name = r["name"].as_str().unwrap_or(full_name);
            let desc = r["description"].as_str().unwrap_or_default();
            if !needle.is_empty()
                && !full_name.to_ascii_lowercase().contains(&needle)
                && !desc.to_ascii_lowercase().contains(&needle)
            {
                return None;
            }
            Some(json!({
                "full_name": full_name,
                "name": name,
                "private": r["private"].as_bool().unwrap_or(false),
                "default_branch": r["default_branch"].as_str().unwrap_or("main"),
                "clone_url": r["clone_url"].as_str().unwrap_or_default(),
                "html_url": r["html_url"].as_str().unwrap_or_default(),
                "description": desc,
                "updated_at": r["updated_at"].as_str().unwrap_or_default(),
            }))
        })
        .collect();

    Ok(json!({
        "ok": true,
        "user": login,
        "repos": repos,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_repo_shorthand_and_rejects_unsafe_urls() {
        assert_eq!(
            normalize_repo_url("mohameodo/vouy").unwrap(),
            ("https://github.com/mohameodo/vouy.git".to_string(), "vouy".to_string())
        );
        assert_eq!(
            normalize_repo_url("https://github.com/mohameodo/vouy.git").unwrap(),
            ("https://github.com/mohameodo/vouy.git".to_string(), "vouy".to_string())
        );
        assert!(normalize_repo_url("file:///etc/passwd").is_err());
        assert!(normalize_repo_url("https://user:pass@github.com/a/b").is_err());
        assert!(normalize_repo_url("--upload-pack=evil").is_err());
        assert!(validate_repo_name("../escape").is_err());
        assert!(validate_repo_name(".hidden").is_err());
        assert!(validate_branch("-flag").is_err());
        assert!(validate_branch("feat/git-support").is_ok());
    }

    #[tokio::test]
    async fn lists_and_checks_out_local_work_repo() {
        let root = std::env::temp_dir().join(format!(
            "vouy-srv-git-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let work = root.join("work");
        let data = root.join("data");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(data.join("home")).unwrap();

        let cfg = Config {
            listen: "127.0.0.1:0".into(),
            data: data.clone(),
            work: work.clone(),
            engine: PathBuf::from("vouy"),
            user: None,
            host: None,
            proxied: true,
        };

        let repo_dir = work.join("demo");
        std::fs::create_dir_all(&repo_dir).unwrap();
        let dir_s = repo_dir.to_string_lossy().to_string();
        run_git({
            let mut c = git_cmd(&cfg, None);
            c.args(["-C", &dir_s, "init", "-b", "main"]);
            c
        })
        .await
        .unwrap();
        run_git({
            let mut c = git_cmd(&cfg, None);
            c.args(["-C", &dir_s, "config", "user.name", "Test"]);
            c
        })
        .await
        .unwrap();
        run_git({
            let mut c = git_cmd(&cfg, None);
            c.args(["-C", &dir_s, "config", "user.email", "test@example.com"]);
            c
        })
        .await
        .unwrap();
        std::fs::write(repo_dir.join("README.md"), "# demo\n").unwrap();
        run_git({
            let mut c = git_cmd(&cfg, None);
            c.args(["-C", &dir_s, "add", "README.md"]);
            c
        })
        .await
        .unwrap();
        run_git({
            let mut c = git_cmd(&cfg, None);
            c.args(["-C", &dir_s, "commit", "-m", "init"]);
            c
        })
        .await
        .unwrap();

        let repos = list_work_repos(&cfg).await;
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].name, "demo");
        assert_eq!(repos[0].branch, "main");
        assert_eq!(repos[0].dirty, 0);

        let switched = checkout_branch(&cfg, "demo", "feat/cloud", true).await.unwrap();
        assert_eq!(switched.branch, "feat/cloud");

        delete_repo(&cfg, "demo").await.unwrap();
        assert!(list_work_repos(&cfg).await.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }
}
