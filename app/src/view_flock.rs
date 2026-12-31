//! Flock: Vouy's in-chat, side-panel multi-agent swarm interface.
//!
//! Styled after Antigravity's `/swarm` panel, using the active chat's model
//! selector as the Team Lead (`coordinator`) and running every member through
//! the real Vouy engine (`vouy ask --no-save --stream-events`) so every
//! connected provider works with real workspace tools.
//!
//! Strictly follows Vouy Section 7 design rules:
//! - Cardless, borderless neutral luminance layout (zero stacked boxes, zero shadows)
//! - Zero boxes behind icons
//! - Consistent `rounded_full()` pill buttons & inputs
//! - Crisp `Geist` typography (no monospace for metadata, tokens, or `#seq`)
//! - 4x4 kinetic dot-matrix loader (`ui::working_indicator`) ONLY when actively working
//! - Cute animated Vouy characters (`crew::faces::face`)

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    AnyElement, AppContext, Bounds, Context, Entity, FontWeight, Hsla, IntoElement, ParentElement,
    PathBuilder, Pixels, SharedString, Styled, Subscription, canvas, div, point, prelude::*, px,
};

use crate::app::{RightTab, VouyApp, provider_of};
use crate::crew::faces::{self, face};
use crate::flock::{
    self, FlockMember, FlockPost, FlockProviderInfo, FlockRole, FlockSession, FlockState,
    FlockStatus,
};
use crate::i18n::tr;
use crate::session::Item;
use crate::theme::Theme;
use crate::ui::text_input::{InputEvent, TextInput};
use crate::ui::{button, icon, working_indicator};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlockTab {
    Overview,
    Board,
    Team,
    Graph,
}

impl FlockTab {
    const ALL: [FlockTab; 4] = [
        FlockTab::Overview,
        FlockTab::Board,
        FlockTab::Team,
        FlockTab::Graph,
    ];

    fn label(self) -> &'static str {
        match self {
            FlockTab::Overview => "Overview",
            FlockTab::Board => "Board",
            FlockTab::Team => "Team",
            FlockTab::Graph => "Graph",
        }
    }

    fn id(self) -> &'static str {
        match self {
            FlockTab::Overview => "flock-tab-overview",
            FlockTab::Board => "flock-tab-board",
            FlockTab::Team => "flock-tab-team",
            FlockTab::Graph => "flock-tab-graph",
        }
    }
}

pub struct FlockUiState {
    pub tab: FlockTab,
    pub sessions: Vec<FlockSession>,
    pub active_id: Option<String>,
    pub providers: Vec<FlockProviderInfo>,
    pub board_filter: Option<String>,
    pub selected_node: Option<String>,
    pub creating_new: bool,
    pub adding_member: bool,
    pub new_member_role: FlockRole,
    pub new_member_custom_model: bool,
    pub new_member_provider_idx: usize,
    pub new_member_model_idx: usize,
    pub picker_member: Option<String>,
    pub session_menu_open: bool,
    pub goal_input: Entity<TextInput>,
    pub board_input: Entity<TextInput>,
    pub member_name_input: Entity<TextInput>,
    pub member_brief_input: Entity<TextInput>,
    pub notice: Option<String>,
    pub running_members: HashSet<String>,
    pub cancel_flags: HashMap<String, Arc<AtomicBool>>,
    loaded: bool,
}

impl FlockUiState {
    pub fn new(cx: &mut Context<VouyApp>) -> (Self, Vec<Subscription>) {
        let goal_input = cx.new(|cx| {
            TextInput::new("Describe a goal for the Flock...", cx).translated()
        });
        let board_input = cx.new(|cx| {
            TextInput::new("Message @member or @all...", cx).translated()
        });
        let member_name_input =
            cx.new(|cx| TextInput::new("Agent name (e.g. designer, auditor)", cx).translated());
        let member_brief_input = cx.new(|cx| {
            TextInput::new("What this agent owns and what done looks like...", cx).translated()
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe(&goal_input, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Submit(_)) {
                this.flock_launch_from_input(cx);
            }
            cx.notify();
        }));
        subs.push(cx.subscribe(&board_input, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Submit(_)) {
                this.flock_send_board_message(cx);
            }
            cx.notify();
        }));
        for inp in [&member_name_input, &member_brief_input] {
            subs.push(cx.subscribe(inp, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Submit(_)) && this.flock.adding_member {
                    this.flock_submit_new_member(cx);
                }
                cx.notify();
            }));
        }

        let state = Self {
            tab: FlockTab::Overview,
            sessions: Vec::new(),
            active_id: None,
            providers: Vec::new(),
            board_filter: None,
            selected_node: None,
            creating_new: false,
            adding_member: false,
            new_member_role: FlockRole::Worker,
            new_member_custom_model: false,
            new_member_provider_idx: 0,
            new_member_model_idx: 0,
            picker_member: None,
            session_menu_open: false,
            goal_input,
            board_input,
            member_name_input,
            member_brief_input,
            notice: None,
            running_members: HashSet::new(),
            cancel_flags: HashMap::new(),
            loaded: false,
        };
        (state, subs)
    }

    pub fn active_session(&self) -> Option<&FlockSession> {
        let id = self.active_id.as_deref()?;
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut FlockSession> {
        let id = self.active_id.clone()?;
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    /// Number of currently running Flocks (for subtle topbar/tab badges).
    pub fn active_running_count(&self) -> usize {
        self.sessions
            .iter()
            .filter(|s| s.status == FlockStatus::Running)
            .count()
    }
}

fn format_tokens(n: u64) -> String {
    match n {
        0..1_000 => format!("{n}"),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1_000.0),
        _ => format!("{:.2}M", n as f64 / 1_000_000.0),
    }
}

fn short_model(model: &str) -> String {
    let tail = model.rsplit('/').next().unwrap_or(model);
    if tail.chars().count() > 24 {
        let clipped: String = tail.chars().take(22).collect();
        format!("{clipped}..")
    } else {
        tail.to_string()
    }
}

fn status_color(status: FlockStatus, t: &Theme) -> Hsla {
    match status {
        FlockStatus::Running => t.accent,
        FlockStatus::Done => t.good,
        FlockStatus::Paused => t.info,
        FlockStatus::Error | FlockStatus::Stopped => t.danger,
        FlockStatus::Idle => t.muted,
    }
}

fn state_color(state: FlockState, t: &Theme) -> Hsla {
    match state {
        FlockState::Working => t.accent,
        FlockState::Done => t.good,
        FlockState::Error | FlockState::Stopped => t.danger,
        FlockState::Waiting => t.muted,
    }
}

fn session_counts(session: &FlockSession) -> (usize, usize, usize) {
    let mut working = 0usize;
    let mut done = 0usize;
    let mut errors = 0usize;
    for m in &session.members {
        match m.state {
            FlockState::Working => working += 1,
            FlockState::Done => done += 1,
            FlockState::Error => errors += 1,
            _ => {}
        }
    }
    (working, done, errors)
}

fn member_for_post<'a>(session: &'a FlockSession, from_id: &str) -> Option<&'a FlockMember> {
    session.members.iter().find(|m| m.id == from_id)
}

fn cancel_key(session_id: &str, member_id: &str) -> String {
    format!("{session_id}:{member_id}")
}

fn post_text_elements(text: &str, t: &Theme) -> gpui::Div {
    let mut row = div().flex().flex_wrap().items_baseline().gap_x(px(4.));
    for word in text.split_whitespace() {
        let is_mention = word.starts_with('@')
            && word.len() > 1
            && word
                .chars()
                .nth(1)
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let is_done = word.eq_ignore_ascii_case("[done]")
            || word.eq_ignore_ascii_case("[done]!");
        let is_seq = word.starts_with('#')
            && word.len() > 1
            && word[1..].chars().all(|c| c.is_ascii_digit());
        let color = if is_done {
            t.good
        } else if is_mention {
            t.accent
        } else if is_seq {
            t.info
        } else {
            t.soft
        };
        let weight = if is_mention || is_done || is_seq {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        };
        row = row.child(
            div()
                .text_size(px(12.5))
                .line_height(px(18.))
                .font_weight(weight)
                .text_color(color)
                .child(word.to_string()),
        );
    }
    row
}

impl VouyApp {
    pub fn ensure_flock_loaded(&mut self) {
        self.flock.providers = flock::available_providers();
        if !self.flock.loaded {
            self.flock.sessions = flock::load();
            self.flock.loaded = true;
            if self.flock.active_id.is_none() {
                self.flock.active_id = self.flock.sessions.first().map(|s| s.id.clone());
            }
        }
    }

    fn default_flock_provider_model(&self) -> (String, String) {
        if let Some(p) = self.flock.providers.iter().find(|p| p.connected) {
            return (p.id.clone(), p.default_model.clone());
        }
        if let Some(p) = self.flock.providers.first() {
            return (p.id.clone(), p.default_model.clone());
        }
        ("claude-code".to_string(), "claude-sonnet-4-5".to_string())
    }

    /// Reads the real connected model choices grouped by provider from the active
    /// chat's `ConfigOption` (including `codex`, `antigravity`, `grok`, `claude-code`,
    /// `xai`, `openai`, `anthropic`, `gemini`, `openrouter`, and custom providers).
    /// Falls back to `self.flock.providers` only if `self.config("model")` is empty.
    fn available_flock_model_groups(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        if let Some(opt) = self.config("model")
            && !opt.options.is_empty()
        {
            let mut order: Vec<String> = Vec::new();
            let mut map: HashMap<String, Vec<(String, String)>> = HashMap::new();
            for choice in &opt.options {
                let raw_prov = provider_of(&choice.value);
                let (prov, model) = if !raw_prov.is_empty() {
                    let tail = choice
                        .value
                        .split_once('/')
                        .map(|(_, m)| m)
                        .unwrap_or(&choice.value);
                    (raw_prov.to_string(), tail.to_string())
                } else {
                    ("".to_string(), choice.value.clone())
                };
                if !map.contains_key(&prov) {
                    order.push(prov.clone());
                }
                let display = if choice.name.trim().is_empty() {
                    short_model(&model)
                } else {
                    choice.name.clone()
                };
                map.entry(prov).or_default().push((model, display));
            }
            return order
                .into_iter()
                .filter_map(|p| {
                    let models = map.remove(&p)?;
                    let label = if p.is_empty() {
                        tr("Connected models")
                    } else {
                        flock::provider_label(&p)
                    };
                    Some((p, label, models))
                })
                .collect();
        }

        self.flock
            .providers
            .iter()
            .filter(|p| !p.models.is_empty())
            .map(|p| {
                let models = p
                    .models
                    .iter()
                    .map(|m| (m.clone(), short_model(m)))
                    .collect();
                (p.id.clone(), p.label.clone(), models)
            })
            .collect()
    }

    /// Reads the active chat's model selector as `(provider, model)` so the user's
    /// chosen model acts as the Flock Team Lead / Orchestrator.
    pub fn selected_flock_provider_model(&self) -> (String, String) {
        if let Some(raw) = self.config("model").map(|m| m.current.as_str())
            && let Some(parsed) = flock::parse_chat_model(raw)
        {
            return parsed;
        }
        self.default_flock_provider_model()
    }

    /// Returns the Flock linked to the currently open chat session, if any.
    pub fn active_chat_flock(&self) -> Option<&FlockSession> {
        let chat_id = self.active.as_deref()?;
        self.flock
            .sessions
            .iter()
            .find(|s| s.chat_session_id.as_deref() == Some(chat_id))
    }

    /// Syncs the active chat's Flock Team Lead (and currently selected Flock)
    /// whenever the user changes the model selector in chat.
    pub fn sync_active_flock_lead_model(&mut self, raw_model: &str) {
        let Some((provider, model)) = flock::parse_chat_model(raw_model) else {
            return;
        };
        let chat_id = self.active.clone();
        let active_id = self.flock.active_id.clone();
        let mut changed = false;
        for session in &mut self.flock.sessions {
            let matches_chat = chat_id
                .as_deref()
                .is_some_and(|cid| session.chat_session_id.as_deref() == Some(cid));
            let matches_panel = active_id.as_deref() == Some(session.id.as_str());
            if matches_chat || matches_panel {
                changed |= flock::sync_lead_model(session, &provider, &model);
            }
        }
        if changed {
            self.save_flocks();
        }
    }

    /// Creates and launches a new Flock directly inside the current chat,
    /// using the chat's selected model as Team Lead, and opens `RightTab::Flock`.
    pub fn launch_flock_with_goal(&mut self, goal: String, cx: &mut Context<Self>) {
        let trimmed = goal.trim().to_string();
        self.ensure_flock_loaded();
        self.open_right_tab(RightTab::Flock, cx);

        if trimmed.is_empty() {
            if let Some(linked_id) = self.active_chat_flock().map(|s| s.id.clone()) {
                self.flock.active_id = Some(linked_id);
                self.flock.creating_new = false;
            } else {
                self.flock.creating_new = true;
            }
            self.flock.tab = FlockTab::Overview;
            cx.notify();
            return;
        }

        let (provider, model) = self.selected_flock_provider_model();
        let mut session = flock::create_flock(&trimmed, &provider, &model);
        session.chat_session_id = self.active.clone();
        let session_id = session.id.clone();

        // Record the Flock launch right in the active chat transcript.
        if let Some(chat_id) = self.active.clone()
            && let Some(chat) = self.sessions.get_mut(&chat_id)
        {
            chat.items.push(Item::User {
                text: format!("/flock {trimmed}"),
                mid: None,
            });
            self.scroll.scroll_to_bottom();
        }

        self.flock.sessions.insert(0, session);
        self.flock.active_id = Some(session_id.clone());
        self.flock.creating_new = false;
        self.flock.board_filter = None;
        self.flock.selected_node = None;
        self.flock.session_menu_open = false;
        self.flock.notice = None;
        self.flock.tab = FlockTab::Overview;
        self.save_flocks();
        self.pump_flock_turns(session_id, cx);
        cx.notify();
    }

    fn save_flocks(&mut self) {
        if let Err(err) = flock::save(&self.flock.sessions) {
            self.flock.notice = Some(err);
        }
    }

    fn flock_launch_from_input(&mut self, cx: &mut Context<Self>) {
        let goal = self.flock.goal_input.read(cx).text().trim().to_string();
        if goal.is_empty() {
            return;
        }
        self.flock.goal_input.update(cx, |i, cx| i.clear(cx));
        self.launch_flock_with_goal(goal, cx);
    }

    fn flock_send_board_message(&mut self, cx: &mut Context<Self>) {
        let text = self.flock.board_input.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(session_id) = self.flock.active_id.clone() else {
            return;
        };
        if let Some(session) = self.flock.active_session_mut() {
            flock::post_message(session, "user", "You", &text);
            if matches!(
                session.status,
                FlockStatus::Idle | FlockStatus::Done | FlockStatus::Error
            ) {
                session.status = FlockStatus::Running;
            }
        }
        self.flock.board_input.update(cx, |i, cx| i.clear(cx));
        self.flock.notice = None;
        self.save_flocks();
        self.pump_flock_turns(session_id, cx);
        cx.notify();
    }

    fn cancel_session_turns(&mut self, session_id: &str) {
        let prefix = format!("{session_id}:");
        let keys: Vec<String> = self
            .flock
            .cancel_flags
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        for key in keys {
            if let Some(flag) = self.flock.cancel_flags.remove(&key) {
                flag.store(true, Ordering::Relaxed);
            }
            if let Some(mid) = key.strip_prefix(&prefix) {
                self.flock.running_members.remove(mid);
            }
        }
    }

    fn flock_toggle_pause(&mut self, cx: &mut Context<Self>) {
        let Some(session_id) = self.flock.active_id.clone() else {
            return;
        };
        let was_running = self
            .flock
            .active_session()
            .is_some_and(|s| s.status == FlockStatus::Running);
        if was_running {
            self.cancel_session_turns(&session_id);
        }
        if let Some(session) = self.flock.active_session_mut() {
            if was_running {
                flock::pause(session);
            } else {
                flock::resume(session);
            }
        }
        self.save_flocks();
        if !was_running {
            self.pump_flock_turns(session_id, cx);
        }
        cx.notify();
    }

    fn flock_stop(&mut self, cx: &mut Context<Self>) {
        let Some(session_id) = self.flock.active_id.clone() else {
            return;
        };
        self.cancel_session_turns(&session_id);
        if let Some(session) = self.flock.active_session_mut() {
            flock::stop(session);
        }
        self.save_flocks();
        cx.notify();
    }

    fn flock_retry(&mut self, cx: &mut Context<Self>) {
        let Some(session_id) = self.flock.active_id.clone() else {
            return;
        };
        self.cancel_session_turns(&session_id);
        if let Some(session) = self.flock.active_session_mut() {
            for m in &mut session.members {
                if matches!(m.state, FlockState::Error | FlockState::Stopped) {
                    m.state = FlockState::Waiting;
                    m.current_task.clear();
                }
            }
            session.status = FlockStatus::Running;
        }
        self.flock.notice = None;
        self.save_flocks();
        self.pump_flock_turns(session_id, cx);
        cx.notify();
    }

    fn flock_submit_new_member(&mut self, cx: &mut Context<Self>) {
        let name = self.flock.member_name_input.read(cx).text().trim().to_string();
        if name.is_empty() {
            self.flock.notice = Some(tr("Enter an agent name first."));
            cx.notify();
            return;
        }
        let brief = self.flock.member_brief_input.read(cx).text().trim().to_string();
        let role = self.flock.new_member_role;
        let groups = self.available_flock_model_groups();
        let (provider, model) = if self.flock.new_member_custom_model {
            groups
                .get(self.flock.new_member_provider_idx)
                .map(|(pid, _, models)| {
                    let m = models
                        .get(self.flock.new_member_model_idx)
                        .map(|(id, _)| id.clone())
                        .unwrap_or_default();
                    (pid.clone(), m)
                })
                .unwrap_or_else(|| self.selected_flock_provider_model())
        } else {
            self.selected_flock_provider_model()
        };

        if let Some(session) = self.flock.active_session_mut() {
            flock::add_member(session, &name, role, &provider, &model, &brief);
        }
        self.flock.member_name_input.update(cx, |i, cx| i.clear(cx));
        self.flock.member_brief_input.update(cx, |i, cx| i.clear(cx));
        self.flock.adding_member = false;
        self.flock.new_member_custom_model = false;
        self.flock.notice = None;
        self.save_flocks();
        cx.notify();
    }

    fn flock_remove_member(&mut self, member_id: String, cx: &mut Context<Self>) {
        if let Some(sid) = self.flock.active_id.clone() {
            let key = cancel_key(&sid, &member_id);
            if let Some(flag) = self.flock.cancel_flags.remove(&key) {
                flag.store(true, Ordering::Relaxed);
            }
        }
        if let Some(session) = self.flock.active_session_mut() {
            flock::remove_member(session, &member_id);
        }
        self.flock.running_members.remove(&member_id);
        if self.flock.selected_node.as_deref() == Some(member_id.as_str()) {
            self.flock.selected_node = None;
        }
        if self.flock.board_filter.as_deref() == Some(member_id.as_str()) {
            self.flock.board_filter = None;
        }
        self.save_flocks();
        cx.notify();
    }

    fn flock_set_member_model(
        &mut self,
        member_id: String,
        provider: String,
        model: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.flock.active_session_mut() {
            flock::set_member_model(session, &member_id, &provider, &model);
        }
        self.flock.picker_member = None;
        self.save_flocks();
        cx.notify();
    }

    fn pump_flock_turns(&mut self, session_id: String, cx: &mut Context<Self>) {
        let pending = {
            let Some(session) = self.flock.sessions.iter().find(|s| s.id == session_id) else {
                return;
            };
            if session.status != FlockStatus::Running {
                return;
            }
            flock::next_pending_members(session)
        };

        let cwd = Some(self.active_cwd()).filter(|c| !c.is_empty());

        for member_id in pending {
            if self.flock.running_members.contains(&member_id) {
                continue;
            }
            let Some(session_clone) = self
                .flock
                .sessions
                .iter_mut()
                .find(|s| s.id == session_id)
                .map(|s| {
                    if let Some(m) = s.members.iter_mut().find(|m| m.id == member_id) {
                        m.state = FlockState::Working;
                        m.current_task = format!("Working on {}", short_model(&m.model));
                    }
                    s.clone()
                })
            else {
                continue;
            };

            let cancel = Arc::new(AtomicBool::new(false));
            let ckey = cancel_key(&session_id, &member_id);
            self.flock.cancel_flags.insert(ckey.clone(), cancel.clone());
            self.flock.running_members.insert(member_id.clone());

            let (tx, rx) = futures::channel::oneshot::channel();
            let mid_for_dispatch = member_id.clone();
            flock::dispatch_flock_turn(
                session_clone,
                mid_for_dispatch,
                cwd.clone(),
                cancel,
                move |res| {
                    let _ = tx.send(res);
                },
            );

            let sid = session_id.clone();
            let mid = member_id.clone();
            cx.spawn(async move |this, cx| {
                let Ok(result) = rx.await else { return };
                let _ = this.update(cx, |app, cx| {
                    app.flock.running_members.remove(&mid);
                    app.flock.cancel_flags.remove(&ckey);
                    match result {
                        Ok((updated_session, outcome)) => {
                            let is_lead_post = outcome.member_id == "coordinator";
                            let is_done = updated_session.status == FlockStatus::Done;
                            let linked_chat = updated_session.chat_session_id.clone();
                            let reply_text = outcome.post.text.clone();

                            if let Some(slot) = app.flock.sessions.iter_mut().find(|s| s.id == sid)
                            {
                                let user_stopped = matches!(
                                    slot.status,
                                    FlockStatus::Paused | FlockStatus::Stopped
                                );
                                *slot = updated_session;
                                if user_stopped {
                                    slot.status = FlockStatus::Paused;
                                }
                            }

                            // Surface Team Lead replies and completion right inside the chat.
                            if (is_lead_post || is_done)
                                && let Some(chat_id) = linked_chat
                                && let Some(chat) = app.sessions.get_mut(&chat_id)
                            {
                                chat.items.push(Item::Agent {
                                    text: reply_text,
                                    mid: None,
                                });
                                if app.active.as_deref() == Some(chat_id.as_str()) {
                                    app.scroll.scroll_to_bottom();
                                }
                            }

                            app.save_flocks();
                            app.pump_flock_turns(sid.clone(), cx);
                        }
                        Err((updated_session, err)) => {
                            let linked_chat = updated_session.chat_session_id.clone();
                            let failed_name = updated_session
                                .members
                                .iter()
                                .find(|m| m.id == mid)
                                .map(|m| m.name.clone())
                                .unwrap_or_else(|| mid.clone());
                            let ended_in_error = updated_session.status == FlockStatus::Error;

                            if let Some(slot) = app.flock.sessions.iter_mut().find(|s| s.id == sid)
                            {
                                let user_stopped = matches!(
                                    slot.status,
                                    FlockStatus::Paused | FlockStatus::Stopped
                                );
                                *slot = updated_session;
                                if user_stopped {
                                    slot.status = FlockStatus::Stopped;
                                }
                            }

                            if err != "Stopped by user." {
                                app.flock.notice = Some(err.clone());
                                if ended_in_error
                                    && let Some(chat_id) = linked_chat
                                    && let Some(chat) = app.sessions.get_mut(&chat_id)
                                {
                                    chat.items.push(Item::Error(format!(
                                        "Flock ({failed_name}): {err}"
                                    )));
                                    if app.active.as_deref() == Some(chat_id.as_str()) {
                                        app.scroll.scroll_to_bottom();
                                    }
                                }
                            }
                            app.save_flocks();
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    // -------------------------------------------------------------------------
    // Compact Inline Chat Strip (hidden whenever the Flock side panel is open)
    // -------------------------------------------------------------------------
    pub fn render_flock_chat_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.right_panel && self.right_tab == RightTab::Flock {
            return None;
        }
        let session = self.active_chat_flock()?;
        let t = *Theme::get(cx);
        let (working, done, errors) = session_counts(session);
        let st_col = status_color(session.status, &t);

        let status_label = if working > 0 {
            format!("{working} working")
        } else if session.status == FlockStatus::Error || errors > 0 {
            tr("Error")
        } else if session.status == FlockStatus::Done {
            format!("{done}/{} done", session.members.len())
        } else {
            session.status.label().to_string()
        };

        let sid = session.id.clone();
        let strip = div()
            .id("flock-chat-strip")
            .w_full()
            .h(px(34.))
            .px(px(12.))
            .rounded_full()
            .bg(t.composer)
            .font_family("Geist")
            .flex()
            .items_center()
            .gap(px(10.))
            .child(if working > 0 {
                working_indicator("flock-strip-work", tr("Working"), cx).into_any_element()
            } else {
                icon(
                    match session.status {
                        FlockStatus::Done => "check",
                        FlockStatus::Error => "alert",
                        _ => "crew",
                    },
                    13.5,
                    st_col,
                )
                .into_any_element()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text)
                    .child(session.title.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if working > 0 { t.muted } else { st_col })
                    .child(status_label),
            )
            .child(
                button("flock-strip-open", tr("Open Flock"), true, cx)
                    .h(px(24.))
                    .px(px(11.))
                    .text_size(px(11.5))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.flock.active_id = Some(sid.clone());
                        this.flock.creating_new = false;
                        this.open_right_tab(RightTab::Flock, cx);
                    })),
            );

        Some(strip.into_any_element())
    }

    // -------------------------------------------------------------------------
    // Right Side Panel (`RightTab::Flock`)
    // -------------------------------------------------------------------------
    pub fn render_flock_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let session = if self.flock.creating_new {
            None
        } else {
            self.flock.active_session().cloned()
        };
        let tab = self.flock.tab;

        let body: AnyElement = match session.as_ref() {
            None => self.render_flock_empty(cx),
            Some(s) => match tab {
                FlockTab::Overview => self.render_flock_overview(s, cx),
                FlockTab::Board => self.render_flock_board(s, cx),
                FlockTab::Team => self.render_flock_team(s, cx),
                FlockTab::Graph => self.render_flock_graph(s, cx),
            },
        };

        div()
            .id("flock-panel-root")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .font_family("Geist")
            .child(self.render_flock_panel_header(session.as_ref(), cx))
            .child(div().flex_1().min_h_0().w_full().flex().flex_col().child(body))
            .into_any_element()
    }

    fn render_flock_panel_header(
        &self,
        session: Option<&FlockSession>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *Theme::get(cx);
        let title = session
            .map(|s| s.title.clone())
            .unwrap_or_else(|| tr("New Flock"));
        let tokens = session.map(|s| s.total_tokens).unwrap_or(0);
        let working = session.map(|s| session_counts(s).0).unwrap_or(0);
        let is_running = session.is_some_and(|s| s.status == FlockStatus::Running);
        let is_paused = session.is_some_and(|s| s.status == FlockStatus::Paused);
        let is_error = session.is_some_and(|s| s.status == FlockStatus::Error);
        let has_sessions = !self.flock.sessions.is_empty();

        // Row 1: Subtle borderless session title dropdown + right-aligned actions
        let row1 = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("flock-selector")
                            .h(px(28.))
                            .px(px(6.))
                            .max_w_full()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text)
                                    .child(title),
                            )
                            .when(has_sessions, |d| d.child(icon("chevron-down", 11., t.muted)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.flock.sessions.is_empty() {
                                    this.flock.session_menu_open = !this.flock.session_menu_open;
                                    cx.notify();
                                }
                            })),
                    )
                    .when(self.flock.session_menu_open && has_sessions, |d| {
                        d.child(
                            gpui::deferred(
                                gpui::anchored().snap_to_window_with_margin(px(8.)).child(
                                    div()
                                        .id("flock-session-menu")
                                        .mt(px(32.))
                                        .w(px(268.))
                                        .max_h(px(320.))
                                        .overflow_y_scroll()
                                        .p(px(5.))
                                        .rounded(px(12.))
                                        .bg(t.menu)
                                        .occlude()
                                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                            this.flock.session_menu_open = false;
                                            cx.notify();
                                        }))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .children(self.flock.sessions.iter().enumerate().map(|(idx, s)| {
                                            let sid = s.id.clone();
                                            let selected = !self.flock.creating_new
                                                && self.flock.active_id.as_deref() == Some(s.id.as_str());
                                            let st_col = status_color(s.status, &t);
                                            div()
                                                .id(("flock-pick", idx))
                                                .h(px(32.))
                                                .px(px(10.))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.))
                                                .rounded(px(8.))
                                                .cursor_pointer()
                                                .when(selected, |x| x.bg(t.selected))
                                                .hover(|x| x.bg(t.hover))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .truncate()
                                                        .text_size(px(12.5))
                                                        .text_color(if selected { t.text } else { t.soft })
                                                        .child(s.title.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .text_color(st_col)
                                                        .child(s.status.label()),
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.flock.active_id = Some(sid.clone());
                                                    this.flock.creating_new = false;
                                                    this.flock.session_menu_open = false;
                                                    this.flock.board_filter = None;
                                                    this.flock.selected_node = None;
                                                    cx.notify();
                                                }))
                                        })),
                                ),
                            )
                            .priority(1),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .when(is_error, |d| {
                        d.child(
                            button("flock-hdr-retry", tr("Retry"), true, cx)
                                .h(px(26.))
                                .px(px(10.))
                                .text_size(px(11.5))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.flock_retry(cx);
                                })),
                        )
                    })
                    .when(is_running || is_paused, |d| {
                        d.child(
                            button(
                                "flock-pause-btn",
                                tr(if is_running { "Pause" } else { "Resume" }),
                                false,
                                cx,
                            )
                            .h(px(26.))
                            .px(px(10.))
                            .text_size(px(11.5))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.flock_toggle_pause(cx);
                            })),
                        )
                    })
                    .when(working > 0, |d| {
                        d.child(
                            button("flock-stop-btn", tr("Stop"), false, cx)
                                .h(px(26.))
                                .px(px(10.))
                                .text_size(px(11.5))
                                .text_color(t.danger)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.flock_stop(cx);
                                })),
                        )
                    })
                    .child(
                        div()
                            .id("flock-new-btn")
                            .size(px(26.))
                            .rounded_full()
                            .hover(|s| s.bg(t.hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("plus", 13., t.soft))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.flock.creating_new = true;
                                this.flock.session_menu_open = false;
                                this.flock.tab = FlockTab::Overview;
                                window.focus(
                                    &gpui::Focusable::focus_handle(
                                        this.flock.goal_input.read(cx),
                                        cx,
                                    ),
                                    cx,
                                );
                                cx.notify();
                            })),
                    ),
            );

        // Row 2: Clean 4-tab bar + subtle token count + working_indicator ONLY when working > 0
        let row2 = session.map(|_| {
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .children(FlockTab::ALL.into_iter().map(|tab| {
                            let active = self.flock.tab == tab;
                            div()
                                .id(tab.id())
                                .h(px(26.))
                                .px(px(9.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .cursor_pointer()
                                .text_size(px(12.))
                                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                .text_color(if active { t.text } else { t.muted })
                                .when(active, |d| d.bg(t.selected))
                                .when(!active, |d| d.hover(|s| s.bg(t.hover).text_color(t.text)))
                                .child(tr(tab.label()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.flock.tab = tab;
                                    this.flock.session_menu_open = false;
                                    cx.notify();
                                }))
                        })),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .when(working > 0, |d| {
                            d.child(working_indicator("flock-hdr-working", "", cx))
                        })
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.muted)
                                .child(format!("{} tok", format_tokens(tokens))),
                        ),
                )
        });

        div()
            .w_full()
            .px(px(12.))
            .pt(px(2.))
            .pb(px(10.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(row1)
            .children(row2)
    }

    // -------------------------------------------------------------------------
    // Open Cardless Empty / New Flock State
    // -------------------------------------------------------------------------
    fn render_flock_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let (_, sel_model) = self.selected_flock_provider_model();
        let has_existing = !self.flock.sessions.is_empty();

        div()
            .id("flock-empty-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.))
            .pt(px(36.))
            .pb(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(face(flock::character_look(0), 36.).moving("flock-e-0", "idle"))
                    .child(face(flock::character_look(1), 36.).moving("flock-e-1", "happy"))
                    .child(face(flock::character_look(2), 36.).moving("flock-e-2", "work")),
            )
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .child(tr("Start a Flock")),
            )
            .child(
                div()
                    .max_w(px(260.))
                    .text_center()
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(t.muted)
                    .child(tr("Parallel agents led by your selected model.")),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(t.muted)
                    .child(format!("{} {}", tr("Team Lead:"), short_model(&sel_model))),
            )
            .child(
                div()
                    .w_full()
                    .mt(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .w_full()
                            .h(px(36.))
                            .px(px(14.))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(t.field)
                            .text_size(px(13.))
                            .child(self.flock.goal_input.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(8.))
                            .child(
                                button("flock-launch-go", tr("Launch"), true, cx)
                                    .h(px(32.))
                                    .px(px(18.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.flock_launch_from_input(cx);
                                    })),
                            )
                            .when(has_existing && self.flock.active_session().is_some(), |d| {
                                d.child(
                                    button("flock-cancel-new", tr("Back"), false, cx)
                                        .h(px(32.))
                                        .px(px(14.))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.flock.creating_new = false;
                                            cx.notify();
                                        })),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    // -------------------------------------------------------------------------
    // Tab 1: Overview (clean, cardless typography directly on panel canvas)
    // -------------------------------------------------------------------------
    fn render_flock_overview(
        &self,
        session: &FlockSession,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);
        let dark = t.is_dark();
        let (working, done, errors) = session_counts(session);
        let st_col = status_color(session.status, &t);

        let lead = session
            .members
            .iter()
            .find(|m| matches!(m.role, FlockRole::Coordinator | FlockRole::Orchestrator))
            .or_else(|| session.members.first());
        let lead_summary = lead
            .map(|m| format!("Team Lead · {} ({})", short_model(&m.model), flock::provider_label(&m.provider)))
            .unwrap_or_default();

        // Cardless goal section directly on panel canvas
        let goal_section = div()
            .px(px(6.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .when(!session.goal.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(t.text)
                        .child(session.goal.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(st_col)
                            .child(session.status.label()),
                    )
                    .child(div().text_color(t.faint).child("·"))
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(lead_summary),
                    )
                    .when(working > 0 || done > 0 || errors > 0, |d| {
                        let summary = if working > 0 {
                            format!("{working} working · {done} done")
                        } else if errors > 0 {
                            format!("{errors} error · {done} done")
                        } else {
                            format!("{done}/{} done", session.members.len())
                        };
                        d.child(div().text_color(t.faint).child("·"))
                            .child(div().text_color(t.muted).child(summary))
                    }),
            );

        // Inline error row (with Retry + Dismiss) only when an error exists
        let err_row = self.flock.notice.as_ref().map(|msg| {
            div()
                .mx(px(4.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(10.))
                .bg(t.danger.opacity(0.10))
                .flex()
                .items_start()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(t.danger)
                        .child(msg.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .id("flock-err-retry")
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.danger)
                                .hover(|s| s.opacity(0.75))
                                .child(tr("Retry"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.flock_retry(cx);
                                })),
                        )
                        .child(
                            div()
                                .id("flock-notice-close")
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .text_color(t.muted)
                                .hover(|s| s.text_color(t.text))
                                .child(tr("Dismiss"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.flock.notice = None;
                                    cx.notify();
                                })),
                        ),
                )
        });

        // Cardless Team rows (no white box per row!)
        let roster_section = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .px(px(6.))
                    .pb(px(4.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.muted)
                            .child(format!("{} ({})", tr("Team"), session.members.len())),
                    )
                    .child(
                        div()
                            .id("flock-ov-manage-team")
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(t.muted)
                            .hover(|s| s.text_color(t.text))
                            .child(tr("Manage"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.flock.tab = FlockTab::Team;
                                cx.notify();
                            })),
                    ),
            )
            .children(session.members.iter().enumerate().map(|(idx, m)| {
                let look = flock::character_look(m.character_idx);
                let name_tint = faces::ink(look, dark);
                let st_col = state_color(m.state, &t);
                let mid = m.id.clone();
                let sub = if !m.current_task.is_empty() {
                    m.current_task.clone()
                } else {
                    m.role.label().to_string()
                };
                div()
                    .id(("flock-ov-m", idx))
                    .w_full()
                    .px(px(8.))
                    .py(px(7.))
                    .rounded(px(10.))
                    .hover(|s| s.bg(t.hover))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        face(look, 24.).moving(
                            SharedString::from(format!("fov-m-{}-{idx}", session.id)),
                            m.state.face_motion(),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(name_tint)
                                            .child(m.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(t.muted)
                                            .child(short_model(&m.model)),
                                    ),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(if m.state == FlockState::Error { t.danger } else { t.muted })
                                    .child(sub),
                            ),
                    )
                    .child(if m.state == FlockState::Working {
                        working_indicator(
                            SharedString::from(format!("fov-w-{idx}")),
                            tr("Working"),
                            cx,
                        )
                        .into_any_element()
                    } else {
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(st_col)
                            .child(m.state.label())
                            .into_any_element()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.flock.board_filter = Some(mid.clone());
                        this.flock.tab = FlockTab::Board;
                        cx.notify();
                    }))
            }));

        // Cardless Latest 4 Board Updates
        let recent: Vec<&FlockPost> = session.board.iter().rev().take(4).collect();
        let updates_section = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .px(px(6.))
                    .pb(px(4.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.muted)
                            .child(tr("Latest updates")),
                    )
                    .child(
                        div()
                            .id("flock-ov-open-board")
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(t.muted)
                            .hover(|s| s.text_color(t.text))
                            .child(tr("Open Board"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.flock.board_filter = None;
                                this.flock.tab = FlockTab::Board;
                                cx.notify();
                            })),
                    ),
            )
            .when(recent.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(8.))
                        .text_size(px(12.))
                        .text_color(t.faint)
                        .child(tr("No board posts yet.")),
                )
            })
            .children(recent.into_iter().map(|post| {
                let look = member_for_post(session, &post.from_id)
                    .map(|m| flock::character_look(m.character_idx));
                div()
                    .w_full()
                    .px(px(8.))
                    .py(px(7.))
                    .rounded(px(10.))
                    .hover(|s| s.bg(t.hover))
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .children(look.map(|l| face(l, 20.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text)
                                            .child(format!("@{}", post.from_id)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(t.faint)
                                            .child(format!("#{}", post.seq)),
                                    )
                                    .when(post.is_done, |d| {
                                        d.child(
                                            div()
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.good)
                                                .child(tr("done")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(t.soft)
                                    .child(post.text.clone()),
                            ),
                    )
            }));

        div()
            .id("flock-overview-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(goal_section)
            .children(err_row)
            .child(roster_section)
            .child(updates_section)
            .into_any_element()
    }

    // -------------------------------------------------------------------------
    // Tab 2: Board (Shared `#seq` Message Board)
    // -------------------------------------------------------------------------
    fn render_flock_board(&self, session: &FlockSession, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let dark = t.is_dark();

        let filter_bar = div()
            .px(px(12.))
            .pb(px(8.))
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(5.))
            .child({
                let active = self.flock.board_filter.is_none();
                div()
                    .id("flock-bf-all")
                    .h(px(26.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if active { t.selected } else { t.field })
                    .hover(|s| s.bg(t.hover))
                    .text_size(px(11.5))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active { t.text } else { t.muted })
                    .child(format!("All ({})", session.board.len()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.flock.board_filter = None;
                        cx.notify();
                    }))
            })
            .children(session.members.iter().enumerate().map(|(idx, m)| {
                let mid = m.id.clone();
                let active = self.flock.board_filter.as_deref() == Some(m.id.as_str());
                let look = flock::character_look(m.character_idx);
                div()
                    .id(("flock-bf", idx))
                    .h(px(26.))
                    .pl(px(4.))
                    .pr(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if active { t.selected } else { t.field })
                    .hover(|s| s.bg(t.hover))
                    .text_size(px(11.5))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active { t.text } else { t.soft })
                    .child(face(look, 18.))
                    .child(format!("@{}", m.id))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.flock.board_filter =
                            if this.flock.board_filter.as_deref() == Some(mid.as_str()) {
                                None
                            } else {
                                Some(mid.clone())
                            };
                        cx.notify();
                    }))
            }));

        let filtered: Vec<&FlockPost> = session
            .board
            .iter()
            .filter(|p| match self.flock.board_filter.as_deref() {
                None => true,
                Some(mid) => {
                    p.from_id == mid || p.mentions.iter().any(|x| x == "all" || x == mid)
                }
            })
            .collect();

        let feed = div()
            .id("flock-board-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .when(filtered.is_empty(), |d| {
                d.child(
                    div()
                        .pt(px(28.))
                        .text_center()
                        .text_size(px(12.5))
                        .text_color(t.muted)
                        .child(tr("No matching board posts.")),
                )
            })
            .children(filtered.into_iter().map(|post| {
                let member = member_for_post(session, &post.from_id);
                let look = member.map(|m| flock::character_look(m.character_idx));
                let name_tint = look.map(|l| faces::ink(l, dark)).unwrap_or(t.text);
                let is_user = post.from_id == "user";

                div()
                    .w_full()
                    .px(px(10.))
                    .py(px(9.))
                    .rounded(px(12.))
                    .when(is_user, |d| d.bg(t.composer))
                    .flex()
                    .items_start()
                    .gap(px(9.))
                    .child(if let Some(l) = look {
                        face(l, 22.).into_any_element()
                    } else {
                        div()
                            .size(px(22.))
                            .rounded_full()
                            .bg(t.field)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.soft)
                            .child("Y")
                            .into_any_element()
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(name_tint)
                                            .child(if is_user {
                                                tr("You")
                                            } else {
                                                format!("@{}", post.from_id)
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(t.faint)
                                            .child(format!("#{}", post.seq)),
                                    )
                                    .when(post.is_done, |d| {
                                        d.child(
                                            div()
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.good)
                                                .child(tr("done")),
                                        )
                                    }),
                            )
                            .child(post_text_elements(&post.text, &t)),
                    )
            }));

        let composer = div()
            .flex_none()
            .px(px(12.))
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(36.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(t.field)
                    .text_size(px(12.5))
                    .child(self.flock.board_input.clone()),
            )
            .child(
                div()
                    .id("flock-board-send")
                    .size(px(34.))
                    .flex_none()
                    .rounded_full()
                    .bg(t.accent)
                    .hover(|s| s.opacity(0.88))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("send", 14., t.on_accent))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.flock_send_board_message(cx);
                    })),
            );

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(filter_bar)
            .child(feed)
            .child(composer)
            .into_any_element()
    }

    // -------------------------------------------------------------------------
    // Tab 3: Team (Cardless Roster & Real Connected Model Picker)
    // -------------------------------------------------------------------------
    fn render_flock_team(&self, session: &FlockSession, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let dark = t.is_dark();
        let (_, sel_model) = self.selected_flock_provider_model();
        let model_groups = self.available_flock_model_groups();
        let active_models = model_groups
            .get(self.flock.new_member_provider_idx)
            .map(|(_, _, models)| models.clone())
            .unwrap_or_default();

        let add_header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(6.))
            .pb(px(4.))
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.muted)
                    .child(format!("{} ({})", tr("Team"), session.members.len())),
            )
            .child(
                button(
                    "flock-add-toggle",
                    tr(if self.flock.adding_member {
                        "Cancel"
                    } else {
                        "+ Add member"
                    }),
                    !self.flock.adding_member,
                    cx,
                )
                .h(px(26.))
                .px(px(10.))
                .text_size(px(11.5))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.flock.adding_member = !this.flock.adding_member;
                    this.flock.picker_member = None;
                    cx.notify();
                })),
            );

        let add_form = self.flock.adding_member.then(|| {
            div()
                .w_full()
                .p(px(10.))
                .rounded(px(12.))
                .bg(t.composer)
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .w_full()
                        .h(px(34.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(t.field)
                        .text_size(px(12.5))
                        .child(self.flock.member_name_input.clone()),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(34.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(t.field)
                        .text_size(px(12.5))
                        .child(self.flock.member_brief_input.clone()),
                )
                .child(
                    div().flex().items_center().flex_wrap().gap(px(5.)).children(
                        FlockRole::ALL.into_iter().map(|role| {
                            let active = self.flock.new_member_role == role;
                            div()
                                .id(SharedString::from(format!("flock-nr-{}", role.as_str())))
                                .h(px(24.))
                                .px(px(9.))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .cursor_pointer()
                                .bg(if active { t.selected } else { t.field })
                                .hover(|s| s.bg(t.hover))
                                .text_size(px(11.5))
                                .text_color(if active { t.text } else { t.muted })
                                .child(role.label())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.flock.new_member_role = role;
                                    cx.notify();
                                }))
                        }),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            div()
                                .id("flock-nm-custom-toggle")
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .text_color(t.muted)
                                .hover(|s| s.text_color(t.text))
                                .child(if self.flock.new_member_custom_model {
                                    tr("Use selected chat model")
                                } else {
                                    format!("{} {}", tr("Model:"), short_model(&sel_model))
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.flock.new_member_custom_model =
                                        !this.flock.new_member_custom_model;
                                    cx.notify();
                                })),
                        )
                        .when(!self.flock.new_member_custom_model, |d| {
                            d.child(
                                div()
                                    .id("flock-nm-override-btn")
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .text_color(t.accent)
                                    .child(tr("Override"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.flock.new_member_custom_model = true;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .when(self.flock.new_member_custom_model, |d| {
                    d.child(
                        div().flex().items_center().flex_wrap().gap(px(5.)).children(
                            model_groups.iter().enumerate().map(|(idx, (_, label, _))| {
                                let active = self.flock.new_member_provider_idx == idx;
                                div()
                                    .id(("flock-np", idx))
                                    .h(px(24.))
                                    .px(px(9.))
                                    .flex()
                                    .items_center()
                                    .rounded_full()
                                    .cursor_pointer()
                                    .bg(if active { t.selected } else { t.field })
                                    .hover(|s| s.bg(t.hover))
                                    .text_size(px(11.5))
                                    .text_color(if active { t.text } else { t.muted })
                                    .child(label.clone())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.flock.new_member_provider_idx = idx;
                                        this.flock.new_member_model_idx = 0;
                                        cx.notify();
                                    }))
                            }),
                        ),
                    )
                    .child(
                        div().flex().items_center().flex_wrap().gap(px(5.)).children(
                            active_models.iter().enumerate().map(|(idx, (_, display))| {
                                let active = self.flock.new_member_model_idx == idx;
                                div()
                                    .id(("flock-nm", idx))
                                    .h(px(22.))
                                    .px(px(8.))
                                    .flex()
                                    .items_center()
                                    .rounded_full()
                                    .cursor_pointer()
                                    .bg(if active { t.selected } else { t.hover })
                                    .text_size(px(11.))
                                    .text_color(if active { t.text } else { t.muted })
                                    .child(display.clone())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.flock.new_member_model_idx = idx;
                                        cx.notify();
                                    }))
                            }),
                        ),
                    )
                })
                .child(
                    div().flex().justify_end().child(
                        button("flock-add-agent-save", tr("Add member"), true, cx)
                            .h(px(28.))
                            .px(px(14.))
                            .text_size(px(12.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.flock_submit_new_member(cx);
                            })),
                    ),
                )
        });

        let rows = session.members.iter().enumerate().map(|(idx, m)| {
            let look = flock::character_look(m.character_idx);
            let name_tint = faces::ink(look, dark);
            let st_col = state_color(m.state, &t);
            let is_lead = matches!(m.role, FlockRole::Coordinator | FlockRole::Orchestrator);
            let picker_open = self.flock.picker_member.as_deref() == Some(m.id.as_str());
            let mid_picker = m.id.clone();
            let mid_rm = m.id.clone();

            div()
                .w_full()
                .px(px(8.))
                .py(px(8.))
                .rounded(px(10.))
                .hover(|s| s.bg(t.hover))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            face(look, 26.).moving(
                                SharedString::from(format!("fteam-{}-{idx}", session.id)),
                                m.state.face_motion(),
                            ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(name_tint)
                                                .child(m.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(t.muted)
                                                .child(m.role.label()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(px(11.))
                                        .child(if m.state == FlockState::Working {
                                            working_indicator(
                                                SharedString::from(format!("ft-w-{idx}")),
                                                tr("Working"),
                                                cx,
                                            )
                                            .into_any_element()
                                        } else {
                                            div()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(st_col)
                                                .child(m.state.label())
                                                .into_any_element()
                                        })
                                        .child(div().text_color(t.faint).child("·"))
                                        .child(div().text_color(t.muted).child(format!(
                                            "{} tok",
                                            format_tokens(m.tokens_used)
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .id(("flock-model-pill", idx))
                                .h(px(24.))
                                .px(px(9.))
                                .rounded_full()
                                .bg(if picker_open { t.selected } else { t.field })
                                .hover(|s| s.bg(t.selected))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(11.))
                                .text_color(t.soft)
                                .child(div().truncate().max_w(px(130.)).child(short_model(&m.model)))
                                .child(icon("chevron-down", 9.5, t.muted))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.flock.picker_member = if this
                                        .flock
                                        .picker_member
                                        .as_deref()
                                        == Some(mid_picker.as_str())
                                    {
                                        None
                                    } else {
                                        Some(mid_picker.clone())
                                    };
                                    cx.notify();
                                })),
                        )
                        .when(!is_lead, |d| {
                            d.child(
                                div()
                                    .id(("flock-rm-m", idx))
                                    .size(px(22.))
                                    .rounded_full()
                                    .hover(|s| s.bg(t.danger.opacity(0.14)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon("close", 10.5, t.muted))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.flock_remove_member(mid_rm.clone(), cx);
                                    })),
                            )
                        }),
                )
                .when(picker_open, |d| {
                    let mid_pick = m.id.clone();
                    d.child(
                        div()
                            .w_full()
                            .p(px(8.))
                            .rounded(px(10.))
                            .bg(t.composer)
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .children(model_groups.iter().enumerate().map(|(pi, (pid, label, models))| {
                                let mid_p = mid_pick.clone();
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.muted)
                                            .child(label.clone()),
                                    )
                                    .child(div().flex().flex_wrap().gap(px(4.)).children(
                                        models.iter().enumerate().map(|(mi, (mdl, display))| {
                                            let cur = m.provider == *pid && m.model == *mdl;
                                            let pid_c = pid.clone();
                                            let mdl_c = mdl.clone();
                                            let mid_c = mid_p.clone();
                                            div()
                                                .id(SharedString::from(format!("fp-{idx}-{pi}-{mi}")))
                                                .h(px(22.))
                                                .px(px(8.))
                                                .rounded_full()
                                                .cursor_pointer()
                                                .bg(if cur { t.selected } else { t.field })
                                                .hover(|s| s.bg(t.hover))
                                                .flex()
                                                .items_center()
                                                .text_size(px(11.))
                                                .text_color(if cur { t.text } else { t.soft })
                                                .child(display.clone())
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.flock_set_member_model(
                                                        mid_c.clone(),
                                                        pid_c.clone(),
                                                        mdl_c.clone(),
                                                        cx,
                                                    );
                                                }))
                                        }),
                                    ))
                            })),
                    )
                })
        });

        div()
            .id("flock-team-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(add_header)
            .children(add_form)
            .children(rows)
            .into_any_element()
    }

    // -------------------------------------------------------------------------
    // Tab 4: Graph (Live Coordination Topology)
    // -------------------------------------------------------------------------
    fn render_flock_graph(&self, session: &FlockSession, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let dark = t.is_dark();

        let hubs: Vec<&FlockMember> = session
            .members
            .iter()
            .filter(|m| matches!(m.role, FlockRole::Coordinator | FlockRole::Orchestrator))
            .collect();
        let spokes: Vec<&FlockMember> = session
            .members
            .iter()
            .filter(|m| !matches!(m.role, FlockRole::Coordinator | FlockRole::Orchestrator))
            .collect();

        let hub_count = hubs.len().max(1);
        let spoke_count = spokes.len().max(1);
        let mut edges: Vec<((f32, f32), (f32, f32), bool)> = Vec::new();
        for (hi, hub) in hubs.iter().enumerate() {
            let hx = (hi as f32 + 0.5) / hub_count as f32;
            let hy = 0.25_f32;
            for (si, spoke) in spokes.iter().enumerate() {
                let sx = (si as f32 + 0.5) / spoke_count as f32;
                let sy = 0.74_f32;
                let active = hub.state == FlockState::Working || spoke.state == FlockState::Working;
                edges.push(((hx, hy), (sx, sy), active));
            }
        }

        let line_idle = t.line_strong;
        let line_active = t.accent;
        let graph_lines = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, _| {
                let w = f32::from(bounds.size.width).max(1.0);
                let h = f32::from(bounds.size.height).max(1.0);
                for &((x1, y1), (x2, y2), active) in &edges {
                    let p1 = point(bounds.left() + px(x1 * w), bounds.top() + px(y1 * h));
                    let p2 = point(bounds.left() + px(x2 * w), bounds.top() + px(y2 * h));
                    let mid_y = (f32::from(p1.y) + f32::from(p2.y)) * 0.5;
                    let mut path = PathBuilder::stroke(px(if active { 2.0 } else { 1.25 }));
                    path.move_to(p1);
                    path.curve_to(p2, point(p1.x, px(mid_y)));
                    if let Ok(built) = path.build() {
                        window.paint_path(
                            built,
                            if active {
                                line_active.opacity(0.85)
                            } else {
                                line_idle.opacity(0.55)
                            },
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let selected_id = self
            .flock
            .selected_node
            .as_deref()
            .or_else(|| session.members.first().map(|m| m.id.as_str()));

        let render_node = |m: &FlockMember, idx: usize, cx: &mut Context<Self>| {
            let look = flock::character_look(m.character_idx);
            let sel = selected_id == Some(m.id.as_str());
            let mid = m.id.clone();
            div()
                .id(SharedString::from(format!("fgn-{idx}-{}", m.id)))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(10.))
                .when(sel, |d| d.bg(t.selected))
                .hover(|s| s.bg(t.hover))
                .cursor_pointer()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.))
                .child(face(look, 26.).moving(
                    SharedString::from(format!("fgn-f-{idx}")),
                    m.state.face_motion(),
                ))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(faces::ink(look, dark))
                        .child(m.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(state_color(m.state, &t))
                        .child(m.state.label()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.flock.selected_node = Some(mid.clone());
                    cx.notify();
                }))
        };

        let graph_box = div()
            .relative()
            .w_full()
            .h(px(220.))
            .rounded(px(12.))
            .bg(t.composer)
            .overflow_hidden()
            .child(graph_lines)
            .child(
                div()
                    .relative()
                    .size_full()
                    .py(px(16.))
                    .px(px(8.))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_around()
                            .children(hubs.iter().enumerate().map(|(i, m)| render_node(m, i, cx))),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_around()
                            .children(
                                spokes
                                    .iter()
                                    .enumerate()
                                    .map(|(i, m)| render_node(m, 100 + i, cx)),
                            ),
                    ),
            );

        let inspector = selected_id
            .and_then(|id| session.members.iter().find(|m| m.id == id))
            .map(|m| {
                let mid = m.id.clone();
                div()
                    .w_full()
                    .px(px(8.))
                    .py(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(face(flock::character_look(m.character_idx), 24.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(t.text)
                                                    .child(m.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(t.muted)
                                                    .child(format!(
                                                        "{} · {}",
                                                        m.role.label(),
                                                        short_model(&m.model)
                                                    )),
                                            ),
                                    ),
                            )
                            .child(
                                button("flock-graph-filter", tr("View posts"), false, cx)
                                    .h(px(26.))
                                    .px(px(10.))
                                    .text_size(px(11.5))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.flock.board_filter = Some(mid.clone());
                                        this.flock.tab = FlockTab::Board;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(!m.brief.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(t.soft)
                                .child(m.brief.clone()),
                        )
                    })
            });

        div()
            .id("flock-graph-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(12.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(graph_box)
            .children(inspector)
            .into_any_element()
    }
}
