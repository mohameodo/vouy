//! Flock: Vouy's low-token, multi-model, multi-provider, multi-CLI swarm engine.
//!
//! Coordinates a roster of specialized agents (Coordinator, Orchestrator, Workers,
//! Verifiers) over a compact shared message board (`#seq` posts with `@mentions`
//! and `[done]` signals). Each agent runs through either Vouy's local CLI bridge
//! (`claude-code`, `antigravity`, `opencode`) or a direct API provider (`anthropic`,
//! `openai`, `gemini`, `openrouter`, or any configured custom provider).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::cli_bridge::{AGY_PROVIDER, CLAUDE_DEFAULT_MODEL, CLAUDE_PROVIDER, OPENCODE_PROVIDER};

/// Maximum characters included from a single board post in a worker prompt.
const POST_CLIP: usize = 900;
/// Maximum unread posts sliced into a single worker turn.
const MAX_UNREAD_POSTS: usize = 12;

/// 20 distinct, wardrobe-valid character looks (`0..20`) matching `crew::faces`.
pub const CHARACTER_LOOKS: [&str; 20] = [
    "vouy",
    "scout",
    "maker",
    "critic",
    "tester",
    "writer",
    "keeper",
    "fur-gold+bowtie+monocle+tophat",
    "fur-teal+cape+wizard",
    "fur-pink+scarf+flower",
    "fur-cocoa+scarf+beanie",
    "fur-mint+medal+shoes+shades",
    "fur-violet+cape+crown",
    "fur-pink+party",
    "fur-gold+cape+crown",
    "fur-snow+shades",
    "fur-blue+boots+beanie",
    "fur-orange+goggles",
    "fur-red+beret",
    "fur-lime+antenna",
];

pub fn character_look(character_idx: usize) -> &'static str {
    CHARACTER_LOOKS[character_idx % CHARACTER_LOOKS.len()]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlockRole {
    Coordinator,
    Orchestrator,
    Worker,
    Verifier,
}

impl FlockRole {
    pub const ALL: [FlockRole; 4] = [
        FlockRole::Coordinator,
        FlockRole::Orchestrator,
        FlockRole::Worker,
        FlockRole::Verifier,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            FlockRole::Coordinator => "coordinator",
            FlockRole::Orchestrator => "orchestrator",
            FlockRole::Worker => "worker",
            FlockRole::Verifier => "verifier",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "coordinator" => FlockRole::Coordinator,
            "orchestrator" => FlockRole::Orchestrator,
            "verifier" => FlockRole::Verifier,
            _ => FlockRole::Worker,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FlockRole::Coordinator => "Coordinator",
            FlockRole::Orchestrator => "Orchestrator",
            FlockRole::Worker => "Worker",
            FlockRole::Verifier => "Verifier",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlockState {
    Working,
    Waiting,
    Done,
    Stopped,
    Error,
}

impl FlockState {
    pub fn as_str(self) -> &'static str {
        match self {
            FlockState::Working => "working",
            FlockState::Waiting => "waiting",
            FlockState::Done => "done",
            FlockState::Stopped => "stopped",
            FlockState::Error => "error",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "working" => FlockState::Working,
            "done" => FlockState::Done,
            "stopped" => FlockState::Stopped,
            "error" => FlockState::Error,
            _ => FlockState::Waiting,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FlockState::Working => "Working",
            FlockState::Waiting => "Waiting",
            FlockState::Done => "Done",
            FlockState::Stopped => "Stopped",
            FlockState::Error => "Error",
        }
    }

    /// Animation clip motion name for `crew::faces::Face::moving`.
    pub fn face_motion(self) -> &'static str {
        match self {
            FlockState::Working => "work",
            FlockState::Done => "happy",
            FlockState::Waiting | FlockState::Stopped | FlockState::Error => "idle",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlockStatus {
    Idle,
    Running,
    Paused,
    Done,
    Stopped,
    Error,
}

impl FlockStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            FlockStatus::Idle => "idle",
            FlockStatus::Running => "running",
            FlockStatus::Paused => "paused",
            FlockStatus::Done => "done",
            FlockStatus::Stopped => "stopped",
            FlockStatus::Error => "error",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "running" => FlockStatus::Running,
            "paused" => FlockStatus::Paused,
            "done" => FlockStatus::Done,
            "stopped" => FlockStatus::Stopped,
            "error" => FlockStatus::Error,
            _ => FlockStatus::Idle,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FlockStatus::Idle => "Idle",
            FlockStatus::Running => "Running",
            FlockStatus::Paused => "Paused",
            FlockStatus::Done => "Done",
            FlockStatus::Stopped => "Stopped",
            FlockStatus::Error => "Error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FlockProvider {
    ClaudeCode,
    Antigravity,
    OpenCode,
    Anthropic,
    OpenAi,
    Gemini,
    OpenRouter,
    Custom(String),
}

impl FlockProvider {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude-code" | "claude" => FlockProvider::ClaudeCode,
            "antigravity" | "agy" => FlockProvider::Antigravity,
            "opencode" => FlockProvider::OpenCode,
            "anthropic" => FlockProvider::Anthropic,
            "openai" => FlockProvider::OpenAi,
            "gemini" | "google" => FlockProvider::Gemini,
            "openrouter" => FlockProvider::OpenRouter,
            other => FlockProvider::Custom(other.to_string()),
        }
    }

    pub fn label(&self) -> String {
        match self {
            FlockProvider::ClaudeCode => "Claude Code".to_string(),
            FlockProvider::Antigravity => "Antigravity".to_string(),
            FlockProvider::OpenCode => "OpenCode".to_string(),
            FlockProvider::Anthropic => "Anthropic".to_string(),
            FlockProvider::OpenAi => "OpenAI".to_string(),
            FlockProvider::Gemini => "Gemini".to_string(),
            FlockProvider::OpenRouter => "OpenRouter".to_string(),
            FlockProvider::Custom(name) => match name.trim().to_ascii_lowercase().as_str() {
                "codex" => "ChatGPT".to_string(),
                "grok" => "Grok Build".to_string(),
                "xai" => "xAI".to_string(),
                _ => name.clone(),
            },
        }
    }

    pub fn is_cli(&self) -> bool {
        matches!(
            self,
            FlockProvider::ClaudeCode | FlockProvider::Antigravity | FlockProvider::OpenCode
        )
    }

    pub fn default_model(&self) -> String {
        match self {
            FlockProvider::ClaudeCode => CLAUDE_DEFAULT_MODEL.to_string(),
            FlockProvider::Antigravity => "gemini-2.5-pro".to_string(),
            FlockProvider::OpenCode => "anthropic/claude-sonnet-4-5".to_string(),
            FlockProvider::Anthropic => "claude-sonnet-4-5".to_string(),
            FlockProvider::OpenAi => "gpt-4.1".to_string(),
            FlockProvider::Gemini => "gemini-2.5-pro".to_string(),
            FlockProvider::OpenRouter => "anthropic/claude-sonnet-4.5".to_string(),
            FlockProvider::Custom(_) => "default".to_string(),
        }
    }
}

pub fn provider_label(provider: &str) -> String {
    FlockProvider::from_str(provider).label()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockProviderInfo {
    pub id: String,
    pub label: String,
    pub is_cli: bool,
    pub connected: bool,
    pub default_model: String,
    pub models: Vec<String>,
}

/// Lists CLI bridge providers, direct API providers, and any custom providers configured in Vouy.
pub fn available_providers() -> Vec<FlockProviderInfo> {
    let (_, configured) = crate::config::providers();
    let keys = crate::config::keys();
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    // 1. CLI bridge providers
    let cli_specs: [(&str, &str, &str, Vec<String>); 3] = [
        (
            CLAUDE_PROVIDER,
            "Claude Code",
            CLAUDE_DEFAULT_MODEL,
            crate::cli_bridge::claude_models()
                .into_iter()
                .map(|(id, _)| id)
                .collect(),
        ),
        (
            AGY_PROVIDER,
            "Antigravity",
            "gemini-2.5-pro",
            vec![
                "gemini-2.5-pro".to_string(),
                "gemini-2.5-flash".to_string(),
                "claude-sonnet-4-5".to_string(),
            ],
        ),
        (
            OPENCODE_PROVIDER,
            "OpenCode",
            "anthropic/claude-sonnet-4-5",
            vec![
                "anthropic/claude-sonnet-4-5".to_string(),
                "openai/gpt-4.1".to_string(),
            ],
        ),
    ];

    for (id, label, default_model, models) in cli_specs {
        seen.insert(id.to_string());
        let connected = crate::cli_bridge::base_url_for(id).is_some()
            || configured.iter().any(|p| p.name == id && p.connected);
        out.push(FlockProviderInfo {
            id: id.to_string(),
            label: label.to_string(),
            is_cli: true,
            connected,
            default_model: default_model.to_string(),
            models,
        });
    }

    // 2. Direct API providers
    let api_specs: [(&str, &str, &str, &[&str]); 4] = [
        (
            "anthropic",
            "Anthropic",
            "claude-sonnet-4-5",
            &["claude-opus-4-5", "claude-sonnet-4-5", "claude-haiku-4-5"],
        ),
        (
            "openai",
            "OpenAI",
            "gpt-4.1",
            &["gpt-4.1", "gpt-4.1-mini", "o3", "o4-mini"],
        ),
        (
            "gemini",
            "Gemini",
            "gemini-2.5-pro",
            &["gemini-2.5-pro", "gemini-2.5-flash"],
        ),
        (
            "openrouter",
            "OpenRouter",
            "anthropic/claude-sonnet-4.5",
            &[
                "anthropic/claude-sonnet-4.5",
                "openai/gpt-4.1",
                "google/gemini-2.5-pro",
            ],
        ),
    ];

    for (id, label, default_model, fallback_models) in api_specs {
        seen.insert(id.to_string());
        let cfg = configured.iter().find(|p| p.name == id);
        let connected = cfg.is_some_and(|p| p.connected) || keys.contains_key(id);
        let models = cfg
            .filter(|p| !p.models.is_empty())
            .map(|p| p.models.clone())
            .unwrap_or_else(|| fallback_models.iter().map(|s| (*s).to_string()).collect());
        let def_model = cfg
            .and_then(|p| p.model.clone())
            .unwrap_or_else(|| default_model.to_string());
        out.push(FlockProviderInfo {
            id: id.to_string(),
            label: label.to_string(),
            is_cli: false,
            connected,
            default_model: def_model,
            models,
        });
    }

    // 3. Any additional configured custom providers
    for p in configured {
        if seen.contains(&p.name) || p.name == "apple" {
            continue;
        }
        seen.insert(p.name.clone());
        let def_model = p
            .model
            .clone()
            .or_else(|| p.models.first().cloned())
            .unwrap_or_else(|| "default".to_string());
        out.push(FlockProviderInfo {
            id: p.name,
            label: p.label,
            is_cli: false,
            connected: p.connected,
            default_model: def_model,
            models: p.models,
        });
    }

    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockMember {
    pub id: String,
    pub name: String,
    pub role: FlockRole,
    pub provider: String,
    pub model: String,
    pub character_idx: usize,
    pub state: FlockState,
    pub brief: String,
    pub tokens_used: u64,
    pub last_seq: u64,
    pub current_task: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockPost {
    pub seq: u64,
    pub from_id: String,
    pub from_name: String,
    pub mentions: Vec<String>,
    pub text: String,
    pub is_done: bool,
    pub timestamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockThread {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub member_ids: Vec<String>,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockSession {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub status: FlockStatus,
    pub members: Vec<FlockMember>,
    pub board: Vec<FlockPost>,
    pub threads: Vec<FlockThread>,
    pub total_tokens: u64,
    pub created_at: String,
    pub chat_session_id: Option<String>,
}

/// Splits a chat model selector value (`"provider/model"`) into `(provider, model)`.
pub fn parse_chat_model(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    let (provider, model) = trimmed.split_once('/')?;
    let p = provider.trim();
    let m = model.trim();
    if p.is_empty() || m.is_empty() {
        return None;
    }
    Some((p.to_string(), m.to_string()))
}

/// Syncs coordinator/orchestrator (Team Lead) members to the active chat's selected model
/// when they are not currently running a turn.
pub fn sync_lead_model(session: &mut FlockSession, provider: &str, model: &str) -> bool {
    let p = provider.trim();
    let m = model.trim();
    if p.is_empty() || m.is_empty() {
        return false;
    }
    let mut changed = false;
    for member in &mut session.members {
        if matches!(member.role, FlockRole::Coordinator | FlockRole::Orchestrator)
            && member.state != FlockState::Working
            && (member.provider != p || member.model != m)
        {
            member.provider = p.to_string();
            member.model = m.to_string();
            changed = true;
        }
    }
    changed
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnOutcome {
    pub member_id: String,
    pub post: FlockPost,
    pub tokens_used: u64,
    pub next_member_ids: Vec<String>,
}

static ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_id(prefix: &str) -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{ts:x}-{seq}")
}

fn now_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if (c == '-' || c == '_' || c.is_whitespace())
            && !out.is_empty()
            && !out.ends_with('-')
        {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "agent".to_string()
    } else {
        trimmed.chars().take(24).collect()
    }
}

fn clip(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => format!("{}...", &s[..idx]),
        None => s.to_string(),
    }
}

/// Parses unique lowercase `@mentions` from a board post (ignoring emails like `a@b.com`).
pub fn parse_mentions(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let valid_before = i == 0
                || !bytes[i - 1].is_ascii_alphanumeric()
                    && !matches!(bytes[i - 1], b'_' | b'.' | b'-');
            if valid_before {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'-' | b'_'))
                {
                    end += 1;
                }
                if end > start {
                    let mention = text[start..end].to_ascii_lowercase();
                    if !out.contains(&mention) {
                        out.push(mention);
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Returns true if a board post contains a `[done]` completion marker (case-insensitive).
pub fn is_done_post(text: &str) -> bool {
    text.to_ascii_lowercase().contains("[done]")
}

fn post_mentions_member(post: &FlockPost, member: &FlockMember) -> bool {
    let id_low = member.id.to_ascii_lowercase();
    let name_low = member.name.to_ascii_lowercase();
    let slug_low = slugify(&member.name);
    post.mentions
        .iter()
        .any(|m| m == "all" || m == &id_low || m == &name_low || m == &slug_low)
}

/// Returns unread posts (`seq > member.last_seq`) that mention this member or `@all`
/// (excluding the member's own posts).
pub fn unread_posts_for<'a>(session: &'a FlockSession, member: &FlockMember) -> Vec<&'a FlockPost> {
    let mut matched: Vec<&FlockPost> = session
        .board
        .iter()
        .filter(|p| {
            p.seq > member.last_seq && p.from_id != member.id && post_mentions_member(p, member)
        })
        .collect();
    if matched.len() > MAX_UNREAD_POSTS {
        let drop_n = matched.len() - MAX_UNREAD_POSTS;
        matched.drain(..drop_n);
    }
    matched
}

/// Builds a lean, low-token prompt containing only the Flock goal, this member's brief,
/// peer roster handles, and unread board `#seq` posts mentioning this member or `@all`.
pub fn build_worker_prompt(session: &FlockSession, member: &FlockMember) -> String {
    let peers: Vec<String> = session
        .members
        .iter()
        .filter(|m| m.id != member.id)
        .map(|m| format!("@{} ({})", m.id, m.role.label()))
        .collect();

    let unread = unread_posts_for(session, member);
    let mut board_slice = String::new();
    if unread.is_empty() {
        board_slice.push_str("(no unread mentions)\n");
    } else {
        for post in unread {
            let done_tag = if post.is_done { " [done]" } else { "" };
            board_slice.push_str(&format!(
                "#{} @{}{}: {}\n",
                post.seq,
                post.from_id,
                done_tag,
                clip(post.text.trim(), POST_CLIP)
            ));
        }
    }

    let role_rules = match member.role {
        FlockRole::Coordinator | FlockRole::Orchestrator => {
            "You are the Team Lead coordinating real work in this project. \
             Inspect the codebase if needed, break the goal into concrete slices, \
             and delegate specific tasks using @scout, @builder, and @verifier (reference earlier posts by #seq). \
             Once work is verified or complete, post a clear final summary starting with @all [done]."
        }
        FlockRole::Verifier => {
            "Run targeted checks/tests on the actual project files, report concrete defects or verify success, \
             and hand off to @coordinator with [done] when your verification is complete."
        }
        FlockRole::Worker => {
            "Execute your slice directly on the project files using your tools. \
             Keep your board update concise, reference earlier posts by #seq, tag only the next peer with @handle, \
             and include [done] when your part is complete."
        }
    };

    format!(
        "You are @{id} ({name}, {role}) in a low-token Flock.\n\
         Goal: {goal}\n\
         Brief: {brief}\n\
         Peers: {peers}\n\
         Unread board posts:\n\
         {board}\
         Instructions: {role_rules}",
        id = member.id,
        name = member.name,
        role = member.role.label(),
        goal = clip(session.goal.trim(), 600),
        brief = clip(member.brief.trim(), 400),
        peers = if peers.is_empty() {
            "none".to_string()
        } else {
            peers.join(", ")
        },
        board = board_slice,
        role_rules = role_rules,
    )
}

fn title_from_goal(goal: &str) -> String {
    let clean: String = goal.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        "New Flock".to_string()
    } else {
        clip(&clean, 64)
    }
}

/// Creates a smart default Flock with 1 Coordinator, 2 specialized Workers, and 1 Verifier,
/// each assigned a distinct cute character index (`0..20`).
pub fn create_flock(goal: &str, default_provider: &str, default_model: &str) -> FlockSession {
    let provider = if default_provider.trim().is_empty() {
        CLAUDE_PROVIDER.to_string()
    } else {
        default_provider.trim().to_string()
    };
    let model = if default_model.trim().is_empty() {
        FlockProvider::from_str(&provider).default_model()
    } else {
        default_model.trim().to_string()
    };
    let clean_goal = goal.trim().to_string();
    let title = title_from_goal(&clean_goal);

    let members = vec![
        FlockMember {
            id: "coordinator".to_string(),
            name: "Team Lead".to_string(),
            role: FlockRole::Coordinator,
            provider: provider.clone(),
            model: model.clone(),
            character_idx: 0,
            state: FlockState::Waiting,
            brief: "Break the goal into crisp parallel slices, assign @builder and @scout, and synthesize the final answer.".to_string(),
            tokens_used: 0,
            last_seq: 0,
            current_task: "Planning slices".to_string(),
        },
        FlockMember {
            id: "scout".to_string(),
            name: "Scout".to_string(),
            role: FlockRole::Worker,
            provider: provider.clone(),
            model: model.clone(),
            character_idx: 1,
            state: FlockState::Waiting,
            brief: "Inspect relevant files, APIs, and constraints; post concise findings and hand off to @builder.".to_string(),
            tokens_used: 0,
            last_seq: 0,
            current_task: String::new(),
        },
        FlockMember {
            id: "builder".to_string(),
            name: "Builder".to_string(),
            role: FlockRole::Worker,
            provider: provider.clone(),
            model: model.clone(),
            character_idx: 2,
            state: FlockState::Waiting,
            brief: "Implement the requested changes cleanly and hand off to @verifier when ready.".to_string(),
            tokens_used: 0,
            last_seq: 0,
            current_task: String::new(),
        },
        FlockMember {
            id: "verifier".to_string(),
            name: "Verifier".to_string(),
            role: FlockRole::Verifier,
            provider,
            model,
            character_idx: 4,
            state: FlockState::Waiting,
            brief: "Run targeted checks, verify edge cases, and report @coordinator [done] or concrete defects.".to_string(),
            tokens_used: 0,
            last_seq: 0,
            current_task: String::new(),
        },
    ];

    let threads = Vec::new();

    let mut session = FlockSession {
        id: next_id("flock"),
        title,
        goal: clean_goal.clone(),
        status: if clean_goal.is_empty() {
            FlockStatus::Idle
        } else {
            FlockStatus::Running
        },
        members,
        board: Vec::new(),
        threads,
        total_tokens: 0,
        created_at: now_timestamp(),
        chat_session_id: None,
    };

    if !clean_goal.is_empty() {
        post_message(
            &mut session,
            "user",
            "You",
            &format!("@coordinator {clean_goal}"),
        );
    }

    session
}

/// Adds a new member to the Flock with a unique ID and distinct character index.
pub fn add_member(
    session: &mut FlockSession,
    name: &str,
    role: FlockRole,
    provider: &str,
    model: &str,
    brief: &str,
) -> FlockMember {
    let base_id = slugify(name);
    let mut id = base_id.clone();
    let mut suffix = 2usize;
    while session.members.iter().any(|m| m.id == id) {
        id = format!("{base_id}-{suffix}");
        suffix += 1;
    }

    let used_chars: HashSet<usize> = session.members.iter().map(|m| m.character_idx).collect();
    let character_idx = (0..CHARACTER_LOOKS.len())
        .find(|idx| !used_chars.contains(idx))
        .unwrap_or(session.members.len() % CHARACTER_LOOKS.len());

    let prov = if provider.trim().is_empty() {
        CLAUDE_PROVIDER.to_string()
    } else {
        provider.trim().to_string()
    };
    let mdl = if model.trim().is_empty() {
        FlockProvider::from_str(&prov).default_model()
    } else {
        model.trim().to_string()
    };

    let member = FlockMember {
        id,
        name: if name.trim().is_empty() {
            role.label().to_string()
        } else {
            name.trim().to_string()
        },
        role,
        provider: prov,
        model: mdl,
        character_idx,
        state: FlockState::Waiting,
        brief: brief.trim().to_string(),
        tokens_used: 0,
        last_seq: session.board.last().map(|p| p.seq).unwrap_or(0),
        current_task: String::new(),
    };
    session.members.push(member.clone());
    member
}

/// Removes a member by ID and strips them from work threads.
pub fn remove_member(session: &mut FlockSession, member_id: &str) -> bool {
    let before = session.members.len();
    session.members.retain(|m| m.id != member_id);
    if session.members.len() == before {
        return false;
    }
    for thread in &mut session.threads {
        thread.member_ids.retain(|id| id != member_id);
    }
    true
}

/// Switches a member's provider and model in place, keeping its history and board cursor.
pub fn set_member_model(
    session: &mut FlockSession,
    member_id: &str,
    provider: &str,
    model: &str,
) -> bool {
    let Some(member) = session.members.iter_mut().find(|m| m.id == member_id) else {
        return false;
    };
    let prov = provider.trim();
    if !prov.is_empty() {
        member.provider = prov.to_string();
    }
    let mdl = model.trim();
    member.model = if mdl.is_empty() {
        FlockProvider::from_str(&member.provider).default_model()
    } else {
        mdl.to_string()
    };
    true
}

/// Appends a post to the shared message board with parsed `@mentions` and `[done]` detection.
pub fn post_message(
    session: &mut FlockSession,
    from_id: &str,
    from_name: &str,
    text: &str,
) -> FlockPost {
    let seq = session.board.last().map(|p| p.seq + 1).unwrap_or(1);
    let mentions = parse_mentions(text);
    let is_done = is_done_post(text);
    let post = FlockPost {
        seq,
        from_id: from_id.to_string(),
        from_name: from_name.to_string(),
        mentions,
        text: text.trim().to_string(),
        is_done,
        timestamp: now_timestamp(),
    };
    session.board.push(post.clone());

    if is_done {
        if let Some(m) = session.members.iter_mut().find(|m| m.id == from_id) {
            m.state = FlockState::Done;
            m.current_task.clear();
        }
        // Mark any thread whose members are all Done as complete.
        for thread in &mut session.threads {
            if !thread.member_ids.is_empty()
                && thread.member_ids.iter().all(|id| {
                    session
                        .members
                        .iter()
                        .find(|m| m.id == *id)
                        .is_some_and(|m| m.state == FlockState::Done)
                })
            {
                thread.done = true;
            }
        }
    }

    post
}

pub fn pause(session: &mut FlockSession) {
    session.status = FlockStatus::Paused;
    for m in &mut session.members {
        if m.state == FlockState::Working {
            m.state = FlockState::Waiting;
        }
    }
}

pub fn resume(session: &mut FlockSession) {
    session.status = FlockStatus::Running;
    for m in &mut session.members {
        if m.state == FlockState::Stopped {
            m.state = FlockState::Waiting;
        }
    }
}

pub fn stop(session: &mut FlockSession) {
    session.status = FlockStatus::Stopped;
    for m in &mut session.members {
        if matches!(m.state, FlockState::Working | FlockState::Waiting) {
            m.state = FlockState::Stopped;
            m.current_task.clear();
        }
    }
}

/// Returns member IDs that have unread mentions and are eligible to run a turn.
pub fn next_pending_members(session: &FlockSession) -> Vec<String> {
    if matches!(session.status, FlockStatus::Paused | FlockStatus::Stopped) {
        return Vec::new();
    }
    session
        .members
        .iter()
        .filter(|m| {
            !matches!(m.state, FlockState::Working | FlockState::Stopped)
                && !unread_posts_for(session, m).is_empty()
        })
        .map(|m| m.id.clone())
        .collect()
}

// ---------------------------------------------------------------------------
// JSON Serialization & Persistence (`~/.vouy/flocks.json` via write_private)
// ---------------------------------------------------------------------------

fn flocks_path() -> PathBuf {
    crate::config::dir().join("flocks.json")
}

fn member_to_value(m: &FlockMember) -> Value {
    json!({
        "id": m.id,
        "name": m.name,
        "role": m.role.as_str(),
        "provider": m.provider,
        "model": m.model,
        "character_idx": m.character_idx % CHARACTER_LOOKS.len(),
        "state": m.state.as_str(),
        "brief": m.brief,
        "tokens_used": m.tokens_used,
        "last_seq": m.last_seq,
        "current_task": m.current_task,
    })
}

fn member_from_value(v: &Value) -> Option<FlockMember> {
    let id = v["id"].as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    Some(FlockMember {
        id: id.to_string(),
        name: v["name"].as_str().unwrap_or(id).to_string(),
        role: FlockRole::from_str(v["role"].as_str().unwrap_or("worker")),
        provider: v["provider"].as_str().unwrap_or(CLAUDE_PROVIDER).to_string(),
        model: v["model"].as_str().unwrap_or(CLAUDE_DEFAULT_MODEL).to_string(),
        character_idx: (v["character_idx"].as_u64().unwrap_or(0) as usize) % CHARACTER_LOOKS.len(),
        state: FlockState::from_str(v["state"].as_str().unwrap_or("waiting")),
        brief: v["brief"].as_str().unwrap_or("").to_string(),
        tokens_used: v["tokens_used"].as_u64().unwrap_or(0),
        last_seq: v["last_seq"].as_u64().unwrap_or(0),
        current_task: v["current_task"].as_str().unwrap_or("").to_string(),
    })
}

fn post_to_value(p: &FlockPost) -> Value {
    json!({
        "seq": p.seq,
        "from_id": p.from_id,
        "from_name": p.from_name,
        "mentions": p.mentions,
        "text": p.text,
        "is_done": p.is_done,
        "timestamp": p.timestamp,
    })
}

fn post_from_value(v: &Value) -> Option<FlockPost> {
    let seq = v["seq"].as_u64()?;
    let text = v["text"].as_str().unwrap_or("").to_string();
    let mentions = v["mentions"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_else(|| parse_mentions(&text));
    Some(FlockPost {
        seq,
        from_id: v["from_id"].as_str().unwrap_or("user").to_string(),
        from_name: v["from_name"].as_str().unwrap_or("You").to_string(),
        mentions,
        is_done: v["is_done"].as_bool().unwrap_or_else(|| is_done_post(&text)),
        text,
        timestamp: v["timestamp"].as_str().unwrap_or("").to_string(),
    })
}

fn thread_to_value(t: &FlockThread) -> Value {
    json!({
        "id": t.id,
        "title": t.title,
        "goal": t.goal,
        "member_ids": t.member_ids,
        "done": t.done,
    })
}

fn thread_from_value(v: &Value) -> Option<FlockThread> {
    let id = v["id"].as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    Some(FlockThread {
        id: id.to_string(),
        title: v["title"].as_str().unwrap_or("Thread").to_string(),
        goal: v["goal"].as_str().unwrap_or("").to_string(),
        member_ids: v["member_ids"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        done: v["done"].as_bool().unwrap_or(false),
    })
}

pub fn session_to_value(s: &FlockSession) -> Value {
    json!({
        "id": s.id,
        "title": s.title,
        "goal": s.goal,
        "status": s.status.as_str(),
        "members": s.members.iter().map(member_to_value).collect::<Vec<_>>(),
        "board": s.board.iter().map(post_to_value).collect::<Vec<_>>(),
        "threads": s.threads.iter().map(thread_to_value).collect::<Vec<_>>(),
        "total_tokens": s.total_tokens,
        "created_at": s.created_at,
        "chat_session_id": s.chat_session_id,
    })
}

pub fn session_from_value(v: &Value) -> Option<FlockSession> {
    let id = v["id"].as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    Some(FlockSession {
        id: id.to_string(),
        title: v["title"].as_str().unwrap_or("Flock").to_string(),
        goal: v["goal"].as_str().unwrap_or("").to_string(),
        status: FlockStatus::from_str(v["status"].as_str().unwrap_or("idle")),
        members: v["members"]
            .as_array()
            .map(|a| a.iter().filter_map(member_from_value).collect())
            .unwrap_or_default(),
        board: v["board"]
            .as_array()
            .map(|a| a.iter().filter_map(post_from_value).collect())
            .unwrap_or_default(),
        threads: v["threads"]
            .as_array()
            .map(|a| a.iter().filter_map(thread_from_value).collect())
            .unwrap_or_default(),
        total_tokens: v["total_tokens"].as_u64().unwrap_or(0),
        created_at: v["created_at"].as_str().unwrap_or("").to_string(),
        chat_session_id: v["chat_session_id"].as_str().map(str::to_string),
    })
}

pub fn save_to(path: &Path, sessions: &[FlockSession]) -> Result<(), String> {
    let payload = json!({
        "version": 1,
        "sessions": sessions.iter().map(session_to_value).collect::<Vec<_>>(),
    });
    crate::config::write_private(path, &payload)
}

pub fn load_from(path: &Path) -> Vec<FlockSession> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    val["sessions"]
        .as_array()
        .or_else(|| val.as_array())
        .map(|arr| arr.iter().filter_map(session_from_value).collect())
        .unwrap_or_default()
}

pub fn save(sessions: &[FlockSession]) -> Result<(), String> {
    save_to(&flocks_path(), sessions)
}

pub fn load() -> Vec<FlockSession> {
    load_from(&flocks_path())
}

// ---------------------------------------------------------------------------
// Live Multi-Provider / Multi-CLI Turn Execution (via Vouy Engine)
// ---------------------------------------------------------------------------

fn estimate_tokens(text: &str) -> u64 {
    ((text.len() as u64) / 4).max(1)
}

fn is_read_only_member(member: &FlockMember) -> bool {
    matches!(member.role, FlockRole::Coordinator | FlockRole::Orchestrator)
        || member.id == "scout"
}

/// Builds a `vouy ask --no-save --stream-events` command for any connected Vouy
/// provider (including `codex`, `antigravity`, `grok`, `claude-code`, `opencode`,
/// `xai`, `anthropic`, `openai`, `gemini`, `openrouter`, and custom providers).
fn build_engine_command(
    member: &FlockMember,
    prompt: &str,
    cwd: Option<&str>,
) -> std::process::Command {
    let read_only = is_read_only_member(member);
    let mut cmd = crate::engine::command();
    cmd.args(["ask", "--no-save", "--stream-events"]);
    if read_only {
        cmd.arg("--ask")
            .env("VOUY_READ_ONLY", "1")
            .env("VOUY_MAX_AGENT_STEPS", "12");
    } else {
        cmd.env("VOUY_MAX_AGENT_STEPS", "25");
    }

    let prov = member.provider.trim();
    let model = member.model.trim();
    if !prov.is_empty() && !model.is_empty() {
        cmd.args(["--provider", prov, "--model", model]);
    } else if !model.is_empty() {
        match model.split_once('/') {
            Some((p, m)) if !p.is_empty() && !m.is_empty() => {
                cmd.args(["--provider", p, "--model", m]);
            }
            _ => {
                cmd.args(["--model", model]);
            }
        }
    }

    let workdir = cwd
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(crate::crew::empty_desk);

    cmd.arg("--")
        .arg(prompt)
        .current_dir(workdir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);

    cmd
}

/// Parses NDJSON events emitted by `vouy ask --stream-events` (with a plain-text
/// fallback for non-JSON stdout). Used in unit tests.
#[cfg(test)]
pub fn parse_engine_events(raw: &str) -> Result<(String, u64), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty response from engine.".to_string());
    }

    let mut saw_json = false;
    let mut last_result: Option<(String, u64, Option<String>)> = None;

    for line in trimmed.lines() {
        let l = line.trim();
        if !l.starts_with('{') {
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(l) else {
            continue;
        };
        saw_json = true;
        if ev["type"].as_str() == Some("result") {
            let text = ev["final_output"]
                .as_str()
                .filter(|t| !t.trim().is_empty())
                .or_else(|| ev["output"].as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let tokens = ev["usage"]["input_tokens"].as_u64().unwrap_or(0)
                + ev["usage"]["output_tokens"].as_u64().unwrap_or(0);
            let failed = ev["exit_code"].as_i64().unwrap_or(0) != 0 || ev["error"].is_string();
            let err = failed.then(|| {
                if !ev["auth_failure"].is_null() {
                    "The model provider refused the sign-in. Check it in Settings -> Providers."
                        .to_string()
                } else {
                    ev["error"]
                        .as_str()
                        .unwrap_or("The engine reported an error.")
                        .to_string()
                }
            });
            last_result = Some((text, tokens, err));
        }
    }

    if let Some((text, tokens, err)) = last_result {
        if let Some(msg) = err {
            return Err(msg);
        }
        if text.is_empty() {
            return Err("The model returned an empty reply.".to_string());
        }
        let tok = if tokens > 0 {
            tokens
        } else {
            estimate_tokens(&text)
        };
        return Ok((text, tok));
    }

    if saw_json {
        return Err("The engine exited before returning a result.".to_string());
    }

    Ok((trimmed.to_string(), estimate_tokens(trimmed)))
}

fn invoke_engine(
    member: &FlockMember,
    prompt: &str,
    cwd: Option<&str>,
    cancel: Arc<AtomicBool>,
) -> Result<(String, u64), String> {
    let read_only = is_read_only_member(member);
    let cmd = build_engine_command(member, prompt, cwd);
    let run = crate::crew::run_engine(cmd, read_only, cancel, |_| {});
    if run.cancelled {
        return Err("Stopped by user.".to_string());
    }
    if let Some(err) = run.error {
        return Err(err);
    }
    let text = run.text.trim().to_string();
    if text.is_empty() {
        return Err("The model returned an empty reply.".to_string());
    }
    let tokens = (run.tokens_in + run.tokens_out).max(estimate_tokens(&text));
    Ok((text, tokens))
}

/// Executes a single member's turn via the Vouy engine, posts the result back to
/// the shared board with real token counts, and updates `session.status` so errors
/// never leave the Flock stuck on `Running`.
pub fn run_member_turn(
    session: &mut FlockSession,
    member_id: &str,
    cwd: Option<&str>,
    cancel: Arc<AtomicBool>,
) -> Result<TurnOutcome, String> {
    let member_snapshot = session
        .members
        .iter()
        .find(|m| m.id == member_id)
        .cloned()
        .ok_or_else(|| format!("Flock member '{member_id}' not found."))?;

    let prompt = build_worker_prompt(session, &member_snapshot);
    let prompt_tokens_est = estimate_tokens(&prompt);
    let latest_seq_before = session.board.last().map(|p| p.seq).unwrap_or(0);

    if let Some(m) = session.members.iter_mut().find(|m| m.id == member_id) {
        m.state = FlockState::Working;
        m.current_task = format!("Running on {}", provider_label(&m.provider));
    }
    session.status = FlockStatus::Running;

    let result = invoke_engine(&member_snapshot, &prompt, cwd, cancel);

    match result {
        Ok((reply, reported_tokens)) => {
            let tokens_used = reported_tokens.max(prompt_tokens_est);
            let post = post_message(
                session,
                &member_snapshot.id,
                &member_snapshot.name,
                &reply,
            );
            if let Some(m) = session.members.iter_mut().find(|m| m.id == member_id) {
                m.tokens_used = m.tokens_used.saturating_add(tokens_used);
                m.last_seq = post.seq.max(latest_seq_before);
                m.state = if post.is_done {
                    FlockState::Done
                } else {
                    FlockState::Waiting
                };
                m.current_task.clear();
            }
            session.total_tokens = session.total_tokens.saturating_add(tokens_used);

            let next_member_ids: Vec<String> = session
                .members
                .iter()
                .filter(|m| {
                    m.id != member_id
                        && !matches!(m.state, FlockState::Stopped)
                        && post_mentions_member(&post, m)
                })
                .map(|m| m.id.clone())
                .collect();

            if next_member_ids.is_empty()
                && session
                    .members
                    .iter()
                    .all(|m| matches!(m.state, FlockState::Done | FlockState::Stopped))
            {
                session.status = FlockStatus::Done;
            }

            Ok(TurnOutcome {
                member_id: member_id.to_string(),
                post,
                tokens_used,
                next_member_ids,
            })
        }
        Err(err) => {
            let cancelled = err == "Stopped by user.";
            if let Some(m) = session.members.iter_mut().find(|m| m.id == member_id) {
                m.state = if cancelled {
                    FlockState::Stopped
                } else {
                    FlockState::Error
                };
                m.current_task = if cancelled {
                    String::new()
                } else {
                    clip(&err, 120)
                };
            }
            let any_working = session
                .members
                .iter()
                .any(|m| m.state == FlockState::Working);
            let pending = next_pending_members(session)
                .into_iter()
                .any(|id| {
                    session
                        .members
                        .iter()
                        .find(|m| m.id == id)
                        .is_some_and(|m| m.state != FlockState::Error)
                });
            if !any_working && !pending {
                session.status = if cancelled {
                    FlockStatus::Stopped
                } else {
                    FlockStatus::Error
                };
            }
            Err(err)
        }
    }
}

/// Dispatches `run_member_turn` on a background thread so the UI never blocks.
pub fn dispatch_flock_turn(
    mut session: FlockSession,
    member_id: String,
    cwd: Option<String>,
    cancel: Arc<AtomicBool>,
    on_done: impl FnOnce(Result<(FlockSession, TurnOutcome), (FlockSession, String)>) + Send + 'static,
) {
    std::thread::spawn(move || {
        match run_member_turn(&mut session, &member_id, cwd.as_deref(), cancel) {
            Ok(outcome) => on_done(Ok((session, outcome))),
            Err(err) => on_done(Err((session, err))),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mentions_and_ignores_emails() {
        assert_eq!(
            parse_mentions("@builder please check #2 and ask @Verifier, cc test@example.com"),
            vec!["builder", "verifier"]
        );
        assert_eq!(
            parse_mentions("@all [done] @all shipped"),
            vec!["all"]
        );
        assert!(parse_mentions("email me at dev@vouy.app").is_empty());
        assert!(is_done_post("@coordinator [done] finished tests"));
        assert!(is_done_post("All set [DONE]!"));
        assert!(!is_done_post("Still working on it"));
    }

    #[test]
    fn creates_default_flock_with_distinct_characters() {
        let s = create_flock("Build the auth flow", CLAUDE_PROVIDER, "sonnet");
        assert_eq!(s.members.len(), 4);
        assert_eq!(s.members[0].role, FlockRole::Coordinator);
        assert_eq!(s.members[1].role, FlockRole::Worker);
        assert_eq!(s.members[2].role, FlockRole::Worker);
        assert_eq!(s.members[3].role, FlockRole::Verifier);
        assert_eq!(s.status, FlockStatus::Running);
        assert_eq!(s.board.len(), 1);
        assert_eq!(s.board[0].mentions, vec!["coordinator"]);

        let unique_chars: HashSet<usize> = s.members.iter().map(|m| m.character_idx).collect();
        assert_eq!(unique_chars.len(), 4);
        for look in CHARACTER_LOOKS {
            assert!(crate::wardrobe::valid(look), "invalid look {look}");
        }
    }

    #[test]
    fn low_token_prompt_slices_only_unread_mentions() {
        let mut s = create_flock("Ship Flock", CLAUDE_PROVIDER, "sonnet");
        // #1 is @coordinator Ship Flock
        post_message(&mut s, "coordinator", "Coordinator", "@scout inspect cli_bridge.rs");
        post_message(&mut s, "scout", "Scout", "@builder found base_url_for in cli_bridge.rs");
        post_message(&mut s, "coordinator", "Coordinator", "@all keep replies under 3 lines");

        let builder = s.members.iter().find(|m| m.id == "builder").cloned().unwrap();
        let prompt = build_worker_prompt(&s, &builder);
        assert!(!prompt.contains("#1"), "should not include coordinator-only #1");
        assert!(!prompt.contains("#2"), "should not include scout-only #2");
        assert!(prompt.contains("#3 @scout"), "should include @builder post #3");
        assert!(prompt.contains("#4 @coordinator"), "should include @all post #4");

        // Advance builder's cursor past #3; now only #4 is unread.
        let builder_mut = s.members.iter_mut().find(|m| m.id == "builder").unwrap();
        builder_mut.last_seq = 3;
        let builder_after = builder_mut.clone();
        let prompt2 = build_worker_prompt(&s, &builder_after);
        assert!(!prompt2.contains("#3 @scout"));
        assert!(prompt2.contains("#4 @coordinator"));
    }

    #[test]
    fn member_add_switch_model_and_remove() {
        let mut s = create_flock("Test roster", CLAUDE_PROVIDER, "sonnet");
        let added = add_member(
            &mut s,
            "Designer",
            FlockRole::Orchestrator,
            AGY_PROVIDER,
            "gemini-2.5-pro",
            "Own visual hierarchy",
        );
        assert_eq!(added.id, "designer");
        assert_eq!(added.provider, AGY_PROVIDER);
        assert_eq!(s.members.len(), 5);

        assert!(set_member_model(&mut s, "designer", "openai", "gpt-4.1"));
        let updated = s.members.iter().find(|m| m.id == "designer").unwrap();
        assert_eq!(updated.provider, "openai");
        assert_eq!(updated.model, "gpt-4.1");

        assert!(remove_member(&mut s, "designer"));
        assert!(!remove_member(&mut s, "designer"));
        assert_eq!(s.members.len(), 4);
    }

    #[test]
    fn persistence_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("vouy-flock-test-{}.json", next_id("rt")));
        let mut s = create_flock("Persist me", OPENCODE_PROVIDER, "anthropic/claude-sonnet-4-5");
        post_message(&mut s, "coordinator", "Coordinator", "@verifier [done] ready");
        s.total_tokens = 1234;

        save_to(&tmp, std::slice::from_ref(&s)).expect("save_to failed");
        let loaded = load_from(&tmp);
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0], s);
    }

    #[test]
    fn parse_chat_model_and_sync_lead() {
        assert_eq!(
            parse_chat_model("anthropic/claude-sonnet-4-5"),
            Some(("anthropic".to_string(), "claude-sonnet-4-5".to_string()))
        );
        assert_eq!(
            parse_chat_model("openrouter/anthropic/claude-sonnet-4.5"),
            Some(("openrouter".to_string(), "anthropic/claude-sonnet-4.5".to_string()))
        );
        assert_eq!(parse_chat_model("no-slash"), None);
        assert_eq!(parse_chat_model("/model"), None);
        assert_eq!(parse_chat_model("provider/"), None);

        let mut s = create_flock("Lead sync", "anthropic", "claude-sonnet-4-5");
        s.chat_session_id = Some("chat-123".to_string());
        assert_eq!(s.members[0].name, "Team Lead");
        assert!(sync_lead_model(&mut s, "antigravity", "gemini-2.5-pro"));
        assert_eq!(s.members[0].provider, "antigravity");
        assert_eq!(s.members[0].model, "gemini-2.5-pro");
        // Workers keep their original model
        assert_eq!(s.members[1].provider, "anthropic");

        // Working lead is not mutated mid-turn
        s.members[0].state = FlockState::Working;
        assert!(!sync_lead_model(&mut s, "openai", "gpt-4.1"));
        assert_eq!(s.members[0].provider, "antigravity");

        // Round-trip chat_session_id through JSON
        let val = session_to_value(&s);
        let back = session_from_value(&val).unwrap();
        assert_eq!(back.chat_session_id.as_deref(), Some("chat-123"));
        // Missing chat_session_id stays backward compatible
        let mut legacy = val;
        legacy.as_object_mut().unwrap().remove("chat_session_id");
        assert_eq!(session_from_value(&legacy).unwrap().chat_session_id, None);
    }

    #[test]
    fn parses_engine_events_and_status_error_roundtrip() {
        let ok_ndjson = concat!(
            "{\"type\":\"tool_start\",\"call_id\":\"1\",\"name\":\"read\",\"target\":\"a.rs\"}\n",
            "{\"type\":\"result\",\"final_output\":\"@scout check a.rs\",\"usage\":{\"input_tokens\":100,\"output_tokens\":25},\"exit_code\":0}\n"
        );
        assert_eq!(
            parse_engine_events(ok_ndjson).unwrap(),
            ("@scout check a.rs".to_string(), 125)
        );

        let err_ndjson = "{\"type\":\"result\",\"exit_code\":1,\"error\":\"model unavailable\"}\n";
        assert_eq!(
            parse_engine_events(err_ndjson).unwrap_err(),
            "model unavailable"
        );

        let auth_ndjson = "{\"type\":\"result\",\"exit_code\":1,\"auth_failure\":\"401\"}\n";
        assert!(parse_engine_events(auth_ndjson).unwrap_err().contains("sign-in"));

        assert_eq!(
            parse_engine_events("plain reply from model").unwrap().0,
            "plain reply from model"
        );

        assert_eq!(FlockStatus::from_str("error"), FlockStatus::Error);
        assert_eq!(FlockStatus::Error.as_str(), "error");
        assert_eq!(FlockStatus::Error.label(), "Error");

        let s = create_flock("No fake threads", "codex", "gpt-6-luna");
        assert!(s.threads.is_empty());
        assert_eq!(provider_label("codex"), "ChatGPT");
        assert_eq!(provider_label("grok"), "Grok Build");
        assert_eq!(provider_label("xai"), "xAI");
    }
}
