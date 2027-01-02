
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use base64::Engine as _;
use gpui::{Context, ScrollHandle};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::model::DesignDocument;
use super::extract_design_commands;
use crate::app::{VouyApp, attachment_image_mime, local_file_uri, normalize_attachment_image};
use crate::engine::{Engine, Incoming};
use crate::session::{ConfigOption, Item, Permission, PlanEntry, Session, ToolCall};
use crate::ui::smooth_scroll::SmoothScroll;

const DESIGN_CHAT_VERSION: u32 = 1;

pub const DESIGN_SKILLS_PROMPT: &str = include_str!("agent.md");

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum PersistedMsg {
    User { text: String },
    Agent { text: String },
    Thought { text: String, secs: u64 },
    Notice { severity: String, title: String, detail: Option<String> },
    Error { text: String },
    Tool { name: String, title: String, tool: String, status: String, input: Value, output: String },
    Plan { entries: Vec<(String, String)> },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct DesignChatFile {
    version: u32,
    design_id: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    messages: Vec<PersistedMsg>,
}

pub fn chat_path_for(design_id: &str) -> PathBuf {
    let safe: String = design_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let stem = if safe.is_empty() { "untitled" } else { &safe };
    DesignDocument::storage_dir().join(format!("{stem}.chat.json"))
}

pub fn delete_chat_for(design_id: &str) {
    let _ = std::fs::remove_file(chat_path_for(design_id));
}

pub fn load_chat_from(path: &Path) -> (Vec<Item>, Option<String>) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return (Vec::new(), None);
    };
    let Ok(file) = serde_json::from_str::<DesignChatFile>(&raw) else {
        return (Vec::new(), None);
    };
    let mut steps = 0;
    let items = file
        .messages
        .into_iter()
        .map(|m| match m {
            PersistedMsg::User { text } => Item::User { text, mid: None },
            PersistedMsg::Agent { text } => Item::Agent { text, mid: None },
            PersistedMsg::Thought { text, secs } => Item::Thought {
                text,
                done: true,
                started: Instant::now(),
                secs,
            },
            PersistedMsg::Notice { severity, title, detail } => Item::Notice { severity, title, detail },
            PersistedMsg::Error { text } => Item::Error(text),
            PersistedMsg::Tool { name, title, tool, status, input, output } => {
                steps += 1;
                let status = if status == "completed" { status } else { "failed".into() };
                Item::Tool(ToolCall { id: format!("saved-{steps}"), name, title, kind: tool, status, input, output, diffs: vec![], locations: vec![] })
            }
            PersistedMsg::Plan { entries } => Item::Plan(entries.into_iter().map(|(content, status)| PlanEntry { content, status }).collect()),
        })
        .collect();
    (items, file.model)
}

pub fn save_chat_to(path: &Path, design_id: &str, items: &[Item], model: Option<&str>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let messages: Vec<PersistedMsg> = items
        .iter()
        .filter_map(|it| match it {
            Item::User { text, .. } => Some(PersistedMsg::User { text: text.clone() }),
            Item::Agent { text, .. } => Some(PersistedMsg::Agent { text: text.clone() }),
            Item::Thought { text, secs, .. } if !text.trim().is_empty() => {
                Some(PersistedMsg::Thought { text: text.clone(), secs: *secs })
            }
            Item::Notice { severity, title, detail } => Some(PersistedMsg::Notice {
                severity: severity.clone(),
                title: title.clone(),
                detail: detail.clone(),
            }),
            Item::Error(text) => Some(PersistedMsg::Error { text: text.clone() }),
            Item::Tool(c) => Some(PersistedMsg::Tool {
                name: c.name.clone(),
                title: c.title.clone(),
                tool: c.kind.clone(),
                status: c.status.clone(),
                input: if c.input.to_string().len() < 4000 { c.input.clone() } else { json!({"note": c.input["note"]}) },
                output: truncate_chars(&c.output, 2000),
            }),
            Item::Plan(e) => Some(PersistedMsg::Plan { entries: e.iter().map(|e| (e.content.clone(), e.status.clone())).collect() }),
            _ => None,
        })
        .collect();
    let file = DesignChatFile {
        version: DESIGN_CHAT_VERSION,
        design_id: design_id.to_string(),
        model: model.map(str::to_string),
        messages,
    };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

pub struct DesignChatState {
    pub design_id: String,
    pub session: Session,
    pub attachments: Vec<String>,
    pub model: Option<String>,
    pub engine: Option<Arc<Engine>>,
    pub engine_session_id: Option<String>,
    pub engine_model_applied: Option<String>,
    pub scroll: SmoothScroll,
    pub stopped: bool,
    pub ai_applied: usize,
    pub ai_ids: Vec<String>,
    pub changed: bool,
    pub turn_seq: u64,
}

fn session_for(design_id: &str) -> Session {
    let cwd = DesignDocument::storage_dir().to_string_lossy().to_string();
    let mut s = Session::new(format!("{SESSION}{design_id}"), cwd, None, Engine::idle());
    s.loaded = true;
    s
}

pub const SESSION: &str = "design:";

impl Default for DesignChatState {
    fn default() -> Self {
        Self {
            design_id: String::new(),
            session: session_for(""),
            attachments: Vec::new(),
            model: None,
            engine: None,
            engine_session_id: None,
            engine_model_applied: None,
            scroll: SmoothScroll::new(ScrollHandle::new()),
            stopped: false,
            ai_applied: 0,
            ai_ids: Vec::new(),
            changed: false,
            turn_seq: 0,
        }
    }
}

impl DesignChatState {
    pub fn busy(&self) -> bool {
        self.session.running
    }

    pub fn persist(&self) {
        if !self.design_id.is_empty() {
            let _ = save_chat_to(&chat_path_for(&self.design_id), &self.design_id, &self.session.items, self.model.as_deref());
        }
    }

    fn halt(&mut self) {
        if let Some(p) = self.session.permission.take() {
            p.respond(json!({"outcome": {"outcome": "cancelled"}}));
        }
        if self.busy()
            && let (Some(eng), Some(sid)) = (&self.engine, &self.engine_session_id)
        {
            eng.notify("session/cancel", json!({"sessionId": sid}));
        }
        self.finish();
    }

    fn finish(&mut self) {
        let s = &mut self.session;
        if !s.running {
            return;
        }
        s.running = false;
        s.recovery = None;
        s.close_thoughts();
        for i in &mut s.items[s.turn_user..] {
            if let Item::Tool(c) = i && c.running() {
                c.status = "failed".into();
            }
        }
        if let Some(t) = s.started.take() {
            let secs = t.elapsed().as_secs().max(1);
            s.turn_secs.insert(s.turn_user, secs);
            let ord = s.items.iter().filter(|i| matches!(i, Item::User { .. })).count().saturating_sub(1);
            crate::session::save_turn_secs(&s.id, ord, secs);
        }
        self.persist();
    }

    pub fn switch_to(&mut self, new_design_id: &str) {
        if self.design_id == new_design_id && !new_design_id.is_empty() {
            return;
        }
        self.halt();
        self.persist();
        self.turn_seq = self.turn_seq.wrapping_add(1);
        self.design_id = new_design_id.to_string();
        self.attachments.clear();
        self.ai_applied = 0;
        self.ai_ids.clear();
        self.engine_session_id = None;
        self.engine_model_applied = None;
        let config = std::mem::take(&mut self.session.config);
        self.session = session_for(new_design_id);
        self.session.config = config;
        let (items, saved_model) = load_chat_from(&chat_path_for(new_design_id));
        self.session.items = items;
        if saved_model.is_some() {
            self.model = saved_model;
        }
        self.scroll = SmoothScroll::new(ScrollHandle::new());
        self.stopped = false;
        self.scroll.handle().scroll_to_bottom();
    }

    fn follow(&self) {
        let h = self.scroll.handle();
        if !crate::view_chat::above_latest(h.max_offset().y, h.offset().y) {
            h.scroll_to_bottom();
        }
    }

    fn current_turn_agent_text(&self) -> String {
        let mut out = String::new();
        for it in self.session.items.iter().skip(self.session.turn_user) {
            if let Item::Agent { text, .. } = it {
                out.push_str(text);
                out.push('\n');
            }
        }
        out
    }

    fn prior_context_summary(&self) -> Option<String> {
        if self.session.items.len() <= 1 {
            return None;
        }
        let mut lines = Vec::new();
        for it in self.session.items.iter().take(self.session.items.len().saturating_sub(1)).rev().take(8).rev() {
            match it {
                Item::User { text, .. } => {
                    let t = text.trim();
                    if !t.is_empty() {
                        lines.push(format!("User: {}", truncate_chars(t, 400)));
                    }
                }
                Item::Agent { text, .. } => {
                    let t = text.trim();
                    if !t.is_empty() {
                        lines.push(format!("Assistant: {}", truncate_chars(t, 500)));
                    }
                }
                _ => {}
            }
        }
        if lines.is_empty() {
            None
        } else {
            Some(format!("Previous conversation in this design:\n{}\n", lines.join("\n")))
        }
    }
}

fn layers_text(doc: &DesignDocument, ids: &[String], depth: usize, max: usize) -> String {
    (0..=depth).rev().map(|d| super::sketch::tell(doc, ids, d, true)).find(|t| t.len() <= max).unwrap_or_else(|| "Too much to show. Read single layers by id.".into())
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push('…');
        out
    }
}

pub(crate) fn without_fences(raw: &str) -> String {
    let (mut out, mut rest) = (String::new(), raw);
    while let Some((before, after)) = rest.split_once("```design") {
        out.push_str(before);
        rest = after.split_once('\n').and_then(|(_, body)| body.split_once("```")).map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    out.trim().to_string()
}

pub(crate) fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "canvas_read",
            "description": "Read layers of the open design with their ids, boxes, colors, text and layout. No ids reads the page. Also names layout problems.",
            "inputSchema": {"type": "object", "properties": {
                "ids": {"type": "array", "items": {"type": "string"}},
                "depth": {"type": "integer", "description": "Levels of children, 1 to 12. Default 6."},
                "code": {"type": "boolean", "description": "A short spec to build it in code: colors, type, layers and ready pictures."}
            }}
        }),
        json!({
            "name": "canvas_edit",
            "description": "Change the open design. Commands run in order as one undo step and show at once. Returns the new ids, what failed and why, and layout problems to fix.",
            "inputSchema": {"type": "object", "properties": {
                "note": {"type": "string", "description": "What this does in 2 to 5 words, like: pricing cards"},
                "draw": {"type": "string", "description": "A sketch: one layer a line, two spaces deeper for each level. The short way to make and change layers."},
                "commands": {"type": "array", "description": "For what a sketch cannot say. Runs after draw.", "items": {"type": "object", "properties": {"action": {"type": "string"}}, "required": ["action"]}}
            }, "required": ["note"]}
        }),
        json!({
            "name": "canvas_view",
            "description": "See a picture of a layer, or of the whole page without an id. Use it after building and before you say you are done.",
            "inputSchema": {"type": "object", "properties": {
                "id": {"type": "string"},
                "scale": {"type": "number", "description": "0.25 to 3. Default 1. More for small details."}
            }}
        }),
        json!({
            "name": "canvas_guide",
            "description": "How Vouy designs one kind of thing well. Read the one that fits before a big piece of work.",
            "inputSchema": {"type": "object", "properties": {
                "topic": {"type": "string", "enum": GUIDES.map(|g| g.0)}
            }, "required": ["topic"]}
        }),
        json!({
            "name": "picture_cutout",
            "description": "Remove the background of a picture layer and keep its subject.",
            "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}
        }),
    ]
}

pub(crate) const GUIDES: [(&str, &str); 15] = [
    ("direction", include_str!("guides/direction.md")),
    ("match", include_str!("guides/match.md")),
    ("styles", include_str!("guides/styles.md")),
    ("phone", include_str!("guides/phone.md")),
    ("vectors", include_str!("guides/vectors.md")),
    ("build", include_str!("guides/build.md")),
    ("website", include_str!("guides/website.md")),
    ("app", include_str!("guides/app.md")),
    ("poster", include_str!("guides/poster.md")),
    ("slides", include_str!("guides/slides.md")),
    ("brand", include_str!("guides/brand.md")),
    ("motion", include_str!("guides/motion.md")),
    ("effects", include_str!("guides/effects.md")),
    ("pictures", include_str!("guides/pictures.md")),
    ("3d", include_str!("guides/3d.md")),
];

fn guide(topic: &str) -> Result<String, String> {
    let topic = topic.trim().to_lowercase();
    if topic == "commands" {
        return DESIGN_SKILLS_PROMPT.split_once("# Sketch").map(|(_, r)| format!("# Sketch{r}")).ok_or_else(String::new);
    }
    let text = GUIDES.iter().find(|g| g.0 == topic).map(|g| g.1).ok_or_else(|| format!("Topics: commands, {}", GUIDES.map(|g| g.0).join(", ")))?;
    if !text.contains("{{LIST}}") {
        return Ok(text.into());
    }
    let mut groups: Vec<(&str, Vec<String>)> = vec![];
    for e in super::looks::built_in() {
        let knobs = e.controls.iter().map(|c| if c.color { c.name.clone() } else { format!("{} {}..{}", c.name, c.min, c.max) }).collect::<Vec<_>>().join(", ");
        let line = if knobs.is_empty() { e.name.clone() } else { format!("{} ({knobs})", e.name) };
        match groups.iter_mut().find(|g| g.0 == e.group) {
            Some(g) => g.1.push(line),
            None => groups.push((&e.group, vec![line])),
        }
    }
    let mut list: Vec<String> = groups.into_iter().map(|(g, all)| format!("- {g}: {}", all.join("; "))).collect();
    let own = super::looks::own();
    if !own.is_empty() {
        list.push(format!("- The person's own: {}", own.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join("; ")));
    }
    Ok(text.replace("{{LIST}}", &list.join("\n")))
}

pub(crate) const CANVAS_TOOLS: [&str; 5] = ["canvas_read", "canvas_edit", "canvas_view", "canvas_guide", "picture_cutout"];

fn edit_report(doc: &DesignDocument, made: &[String], results: &[Result<Value, String>]) -> String {
    let ids: serde_json::Map<String, Value> = results
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let r = r.as_ref().ok()?;
            let id = made.get(i).filter(|id| !id.is_empty())?;
            Some((format!("${i}"), if r["made"].is_array() { r["made"].clone() } else if r["children"].is_array() { json!({"id": id, "children": r["children"]}) } else { json!(id) }))
        })
        .collect();
    let failed: Vec<String> = results.iter().enumerate().filter_map(|(i, r)| r.as_ref().err().map(|e| format!("command {i}: {e}"))).collect();
    let mut out = json!({"done": results.len() - failed.len(), "ids": ids});
    if !failed.is_empty() {
        out["failed"] = json!(failed);
    }
    let mut odd: Vec<&str> = results.iter().flatten().flat_map(|r| r["ignored"].as_array().into_iter().flatten()).filter_map(Value::as_str).collect();
    odd.sort_unstable();
    odd.dedup();
    if !odd.is_empty() {
        out["ignored"] = json!(odd);
    }
    let problems = super::craft::audit(doc);
    if !problems.is_empty() {
        out["problems"] = json!(problems);
    }
    out.to_string()
}

fn view_report(doc: &DesignDocument, id: Option<&str>, scale: f32) -> Result<Value, String> {
    if let Some(id) = id && doc.node(id).is_none() {
        return Err(format!("node not found: {id}"));
    }
    if doc.nodes.is_empty() {
        return Err("The page is empty.".into());
    }
    let img = super::craft::picture(doc, id, scale, 1568.0)?;
    let png = super::craft::encode(&img, image::ImageFormat::Png)?;
    let text = format!("{} x {} px picture of {}.", img.width(), img.height(), id.unwrap_or("the page"));
    let picture = json!({"type": "image", "data": base64::engine::general_purpose::STANDARD.encode(png), "mimeType": "image/png"});
    Ok(json!({"contentType": "rich", "content": json!({"text": text, "images": [picture]}).to_string()}))
}

impl VouyApp {
    pub(crate) fn design_model_config(&self) -> Option<ConfigOption> {
        let mut opt = self
            .design
            .chat
            .session
            .config
            .iter()
            .find(|c| c.category == "model")
            .cloned()
            .or_else(|| self.config("model").cloned())?;
        if let Some(chosen) = self.design.chat.model.as_ref()
            && !chosen.is_empty()
        {
            opt.current = chosen.clone();
        }
        Some(opt)
    }

    pub(crate) fn set_design_model(&mut self, model: String, cx: &mut Context<Self>) {
        self.design.chat.model = Some(model.clone());
        self.design.chat.persist();
        if let (Some(engine), Some(sid)) = (
            self.design.chat.engine.clone(),
            self.design.chat.engine_session_id.clone(),
        ) {
            let config_id = self
                .design
                .chat
                .session
                .config
                .iter()
                .find(|c| c.category == "model")
                .map(|c| c.id.clone())
                .unwrap_or_else(|| "model".to_string());
            let model_for_apply = model.clone();
            let reply = engine.call(
                "session/set_config_option",
                json!({"sessionId": sid, "configId": config_id, "value": model}),
            );
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(v)) = reply.await {
                    let _ = this.update(cx, |app, cx| {
                        if let Some(list) = v["configOptions"].as_array().filter(|l| !l.is_empty()) {
                            app.design.chat.session.config = list.iter().map(ConfigOption::parse).collect();
                        }
                        app.design.chat.engine_model_applied = Some(model_for_apply);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        cx.notify();
    }

    pub(crate) fn design_incoming(&mut self, key: u64, msg: &Incoming, cx: &mut Context<Self>) -> bool {
        let is_design = self.design.chat.engine.as_ref().is_some_and(|e| e.key == key);
        if !is_design {
            return false;
        }
        match msg {
            Incoming::Notification { method, params } => {
                if method == "libvouy/tool_input" && self.design.chat.busy() && params["sessionId"].as_str() == self.design.chat.engine_session_id.as_deref() {
                    self.design_draft(params["name"].as_str().unwrap_or_default(), params["arguments"].as_str().unwrap_or_default(), cx);
                }
                if method == "session/update" {
                    let expected_sid = self.design.chat.engine_session_id.as_deref();
                    if params["sessionId"].as_str().is_none_or(|id| Some(id) == expected_sid) {
                        let u = &params["update"];
                        let kind = u["sessionUpdate"].as_str().unwrap_or_default();
                        if kind != "user_message_chunk" {
                            self.design.chat.session.apply(u);
                        }
                        if kind == "agent_message_chunk" {
                            self.apply_pending_design_commands(cx);
                        }
                        self.design.chat.follow();
                        cx.notify();
                    }
                }
            }
            Incoming::Request { id, method, params } => self.design_request(id.clone(), method, params, cx),
            Incoming::Exited(tail) => {
                self.design.chat.engine = None;
                self.design.chat.engine_session_id = None;
                self.design.chat.engine_model_applied = None;
                if self.design.chat.busy() {
                    let msg = if tail.is_empty() { crate::i18n::tr("Design session disconnected. Send again to reconnect.") } else { tail.clone() };
                    self.design.chat.session.items.push(Item::Error(msg));
                    self.design.chat.finish();
                    self.design.workspace.update(cx, |w, cx| {
                        w.busy_since = None;
                        cx.notify();
                    });
                }
                cx.notify();
            }
        }
        true
    }

    fn design_request(&mut self, id: Value, method: &str, params: &Value, cx: &mut Context<Self>) {
        let Some(engine) = self.design.chat.engine.clone() else { return };
        if method == "session/request_permission" {
            if self.design.chat.session.permission.is_some() || !self.design.chat.busy() {
                return engine.respond(id, json!({"outcome": {"outcome": "cancelled"}}));
            }
            self.design.chat.session.permission = Some(Permission::new(id, engine, &params["toolCall"], &params["options"]));
            self.answer_input.update(cx, |i, cx| i.clear(cx));
            self.design.right_tab = super::DesignRightTab::Agent;
            if !self.right_panel {
                self.toggle_right_panel(cx);
            }
            self.design.chat.scroll.handle().scroll_to_bottom();
            return cx.notify();
        }
        if method != "libvouy/tool_call" || !self.design.chat.busy() {
            return engine.respond_error(id);
        }
        let name = params["name"].as_str().unwrap_or_default();
        if name == "canvas_edit" {
            self.design.chat.changed = true;
        }
        let input = &params["input"];
        match name {
            _ if CANVAS_TOOLS.contains(&name) => self.canvas_tool(engine, id, name, input, cx),
            "media_generate" => {
                let (input, cwd) = (input.clone(), self.design.chat.session.cwd.clone());
                cx.background_executor()
                    .spawn(async move {
                        let out = match crate::multimodal::run_media_tool(&input, &cwd) {
                            Ok(text) => json!({"content": text}),
                            Err(e) => json!({"content": e, "isError": true}),
                        };
                        engine.respond(id, out);
                    })
                    .detach();
            }
            _ => engine.respond_error(id),
        }
    }

    pub(crate) fn canvas_tool(&mut self, engine: Arc<Engine>, id: Value, name: &str, input: &Value, cx: &mut Context<Self>) {
        let ws = self.design.workspace.clone();
        let told = |w: &super::DesignWorkspace| format!("Design {:?} ({}), page {:?}\n", w.doc.name, w.doc.id, w.doc.pages.get(w.doc.active_page).map_or("Page 1", |p| p.name.as_str()));
        match name {
            "canvas_read" if input["code"] == true => {
                let doc = ws.read(cx).doc.light();
                let ids: Vec<String> = input["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(str::to_string)).filter(|i| doc.node(i).is_some()).collect();
                cx.background_executor()
                    .spawn(async move {
                        let out = match super::handoff::save(&doc, &ids) {
                            Ok((path, text)) => json!({"content": format!("Design {:?}, id {}. The same text is in {}\n{text}", doc.name, doc.id, path.display())}),
                            Err(e) => json!({"content": e, "isError": true}),
                        };
                        engine.respond(id, out);
                    })
                    .detach();
            }
            "canvas_read" => {
                let w = ws.read(cx);
                let ids: Vec<String> = input["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(str::to_string)).collect();
                let lost: Vec<&String> = ids.iter().filter(|i| w.doc.node(i).is_none()).collect();
                let depth = input["depth"].as_u64().unwrap_or(6).clamp(1, 12) as usize;
                let mut text = layers_text(&w.doc, if ids.is_empty() { &w.doc.root_ids } else { &ids }, depth, 60_000);
                if !lost.is_empty() {
                    text.push_str(&format!("\nNot on this page: {lost:?}"));
                }
                let problems = super::craft::audit(&w.doc);
                if !problems.is_empty() {
                    text.push_str(&format!("\nProblems:\n- {}", problems.join("\n- ")));
                }
                engine.respond(id, json!({"content": format!("{}{text}", told(ws.read(cx)))}));
            }
            "canvas_edit" => {
                let given = match &input["commands"] {
                    Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
                    v => v.clone(),
                };
                let drawn = input["draw"].as_str().map_or(Ok(vec![]), super::sketch::commands);
                let cmds = match (drawn, given) {
                    (Err(e), _) => return engine.respond(id, json!({"content": format!("Nothing was drawn. {e}"), "isError": true})),
                    (Ok(mut all), Value::Array(more)) => {
                        all.extend(more);
                        all
                    }
                    (Ok(all), Value::Null) if !all.is_empty() => all,
                    _ => return engine.respond(id, json!({"content": "Give `draw`, a sketch, or `commands`, a list.", "isError": true})),
                };
                let text = ws.update(cx, |w, cx| {
                    w.stop_ahead(cx);
                    let mut made = vec![];
                    let results = w.run_agent_commands(cmds, &mut made, cx);
                    edit_report(&w.doc, &made, &results)
                });
                engine.respond(id, json!({"content": text}));
            }
            "canvas_view" => {
                let doc = ws.read(cx).doc.light();
                let of = input["id"].as_str().filter(|i| !i.is_empty()).map(str::to_string);
                let scale = (input["scale"].as_f64().unwrap_or(1.0) as f32).clamp(0.25, 3.0);
                cx.background_executor()
                    .spawn(async move {
                        let out = view_report(&doc, of.as_deref(), scale).unwrap_or_else(|e| json!({"content": e, "isError": true}));
                        engine.respond(id, out);
                    })
                    .detach();
            }
            "canvas_guide" => {
                let out = guide(input["topic"].as_str().unwrap_or_default());
                engine.respond(id, json!({"isError": out.is_err(), "content": out.unwrap_or_else(|e| e)}));
            }
            "picture_cutout" => {
                let layer = input["id"].as_str().unwrap_or_default().to_string();
                let Some(src) = ws.read(cx).doc.node(&layer).and_then(|n| n.image_src.clone()) else {
                    return engine.respond(id, json!({"content": format!("{layer} is not a picture on this page."), "isError": true}));
                };
                ws.update(cx, |w, cx| w.hold_cut(Some(layer.clone()), cx));
                cx.spawn(async move |this, cx| {
                    let out = cx.background_executor().spawn(async move { super::cutout::cut(&src) }).await;
                    let _ = this.update(cx, |_, cx| {
                        ws.update(cx, |w, cx| {
                            w.hold_cut(None, cx);
                            if let Ok(path) = &out {
                                w.run_agent_commands(vec![json!({"action": "update", "id": layer, "image_src": path})], &mut vec![], cx);
                            }
                        })
                    });
                    engine.respond(id, json!({"isError": out.is_err(), "content": out.map(|_| "The background is gone.".to_string()).unwrap_or_else(|e| e)}));
                })
                .detach();
            }
            _ => engine.respond_error(id),
        }
    }

    pub(crate) fn main_canvas_tool(&mut self, sid: &str, engine: Arc<Engine>, id: Value, name: &str, input: &Value, cx: &mut Context<Self>) {
        if name != "canvas_guide"
            && let Err(e) = self.aim_design(sid, input["design"].as_str(), input["note"].as_str(), cx)
        {
            return engine.respond(id, json!({"content": e, "isError": true}));
        }
        self.canvas_tool(engine, id, name, input, cx);
    }

    pub(crate) fn main_canvas_draft(&mut self, sid: &str, name: &str, arguments: &str, cx: &mut Context<Self>) {
        let Some((commands, head)) = super::live::so_far(name, arguments).filter(|c| !c.is_empty()).map(|c| (c, super::live::head(name, arguments))) else { return };
        if self.aim_design(sid, head["design"].as_str(), head["note"].as_str(), cx).is_ok() {
            self.design.workspace.update(cx, |w, cx| w.draw_ahead(commands, cx));
        }
    }

    fn aim_design(&mut self, sid: &str, asked: Option<&str>, note: Option<&str>, cx: &mut Context<Self>) -> Result<(), String> {
        let (now, blank) = {
            let doc = &self.design.workspace.read(cx).doc;
            (doc.id.clone(), doc.nodes.is_empty())
        };
        let own = self.design.of_chat.get(sid).filter(|d| **d == now || DesignDocument::path_for(d).exists()).cloned();
        let watched = self.active.as_deref() == Some(sid) && self.design.picked && self.right_panel && self.right_tab == crate::app::RightTab::Canvas && !self.design.open;
        let want = match asked.map(str::trim).filter(|d| !d.is_empty()) {
            Some("new") => own.clone().filter(|o| *o == now && blank),
            Some(d) => Some(d.to_string()),
            None => own.clone().or_else(|| watched.then(|| now.clone())),
        };
        if want.as_deref() != Some(now.as_str()) {
            if self.design.chat.busy() {
                return Err("Vouy is drawing on another design right now. Try again when it is done.".into());
            }
            let doc = match &want {
                Some(d) => DesignDocument::load(d).ok_or_else(|| {
                    let all: Vec<String> = DesignDocument::list_saved().into_iter().take(12).map(|(d, _)| format!("{} ({})", d.id, d.name)).collect();
                    format!("There is no design {d:?}. Use \"new\", or one of: {}", all.join(", "))
                })?,
                None => {
                    let mut doc = DesignDocument::empty(note.map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Untitled Design"));
                    doc.id = DesignDocument::fresh_id();
                    let _ = doc.save_to_disk();
                    doc
                }
            };
            self.show_design(doc, cx);
        }
        let open = self.design.workspace.read(cx).doc.id.clone();
        if own.as_ref() != Some(&open) {
            self.design.link_chat(sid, open);
            if self.active.as_deref() == Some(sid) && !self.design.open {
                self.open_right_tab(crate::app::RightTab::Canvas, cx);
            }
        }
        self.follow_design_work(cx);
        Ok(())
    }

    pub(crate) fn answer_design(&mut self, option: Option<String>, cx: &mut Context<Self>) {
        if let Some(p) = self.design.chat.session.permission.take() {
            p.respond(match option {
                Some(id) => json!({"outcome": {"outcome": "selected", "optionId": id}}),
                None => json!({"outcome": {"outcome": "cancelled"}}),
            });
        }
        cx.notify();
    }

    fn apply_pending_design_commands(&mut self, cx: &mut Context<Self>) {
        let text = self.design.chat.current_turn_agent_text();
        if !text.contains("```design") {
            return;
        }
        let fresh: Vec<Value> = extract_design_commands(&text).into_iter().skip(self.design.chat.ai_applied).collect();
        if fresh.is_empty() {
            return;
        }
        let mut ids = std::mem::take(&mut self.design.chat.ai_ids);
        self.design.chat.ai_applied += fresh.len();
        self.design.chat.changed = true;
        self.design.workspace.update(cx, |w, cx| w.run_agent_commands(fresh, &mut ids, cx));
        self.design.chat.ai_ids = ids;
    }

    pub(crate) fn cancel_design_prompt(&mut self, cx: &mut Context<Self>) {
        self.design.chat.turn_seq = self.design.chat.turn_seq.wrapping_add(1);
        self.design.chat.session.queue.clear();
        self.design.chat.stopped = self.design.chat.busy();
        self.design.chat.halt();
        self.design.workspace.update(cx, |w, cx| {
            w.busy_since = None;
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn send_design_prompt(&mut self, raw_text: String, cx: &mut Context<Self>) {
        let text = raw_text.trim().to_string();
        if text.is_empty() && self.design.chat.attachments.is_empty() {
            return;
        }
        if !crate::config::has_connected_provider() && self.design_model_config().is_none() {
            self.show_settings(crate::view_settings::Section::Providers, cx);
            cx.notify();
            return;
        }
        if self.design.chat.busy() {
            self.design.agent_input.update(cx, |i, cx| i.clear(cx));
            self.design.chat.session.queue.push_back((text, Value::Null));
            return cx.notify();
        }

        self.design.chat.stopped = false;
        let doc_id = self.design.workspace.read(cx).doc.id.clone();
        if self.design.chat.design_id != doc_id {
            self.design.chat.switch_to(&doc_id);
        }

        let (page_summary, selected_json, selected_subtree_json, tree_json) = {
            let ws = self.design.workspace.read(cx);
            let page_name = ws
                .doc
                .pages
                .get(ws.doc.active_page)
                .map(|p| p.name.as_str())
                .unwrap_or("Page 1");
            let frame_count = ws.doc.nodes.iter().filter(|n| n.kind == super::model::NodeKind::Frame).count();
            let summary = format!(
                "Document \"{}\" · Active page \"{}\" ({} frames, {} layers)",
                ws.doc.name,
                page_name,
                frame_count,
                ws.doc.nodes.len()
            );
            let mut sel: Vec<String> = ws.selected.iter().cloned().collect();
            sel.sort();
            let sel_json = serde_json::to_string(&sel).unwrap_or_default();
            let sub_json = layers_text(&ws.doc, &sel, 5, 12_000);
            let tree = layers_text(&ws.doc, &ws.doc.root_ids, 2, 12_000);
            (summary, sel_json, sub_json, tree)
        };

        let mut prompt: Vec<Value> = Vec::new();
        let need_fresh_session = self.design.chat.engine.is_none() || self.design.chat.engine_session_id.is_none();
        let prior = if need_fresh_session {
            self.design.chat.prior_context_summary()
        } else {
            None
        };

        let mut context_block = String::new();
        if let Some(p) = prior {
            context_block.push_str(&p);
            context_block.push('\n');
        }
        context_block.push_str(&format!(
            "Active page: {page_summary}\nSelected node ids: {selected_json}\nSelected layers:\n{selected_subtree_json}\nPage, two levels deep:\n{tree_json}\n\nRequest: {text}"
        ));
        prompt.push(json!({"type": "text", "text": context_block}));

        let mut shown = text.clone();
        let attachments = self.design.chat.attachments.clone();
        for path in &attachments {
            let file = Path::new(path);
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            if attachment_image_mime(file).is_some() {
                let source = match std::fs::read(file) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        self.show_design_toast(format!("Could not read {name}: {e}"), cx);
                        cx.notify();
                        return;
                    }
                };
                let bytes = match normalize_attachment_image(&source) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        self.show_design_toast(format!("Could not decode image {name}: {e}"), cx);
                        cx.notify();
                        return;
                    }
                };
                if bytes.len() > 5 * 1024 * 1024 {
                    self.show_design_toast(format!("{name} is too large to send as an image (5 MiB limit)."), cx);
                    cx.notify();
                    return;
                }
                prompt.push(json!({
                    "type": "image",
                    "mimeType": "image/png",
                    "data": base64::engine::general_purpose::STANDARD.encode(bytes)
                }));
                if !shown.is_empty() {
                    shown.push('\n');
                }
                shown.push_str(&format!("![Image]({})", local_file_uri(file)));
            } else {
                let inline = std::fs::metadata(file)
                    .ok()
                    .filter(|m| m.len() <= 256 * 1024)
                    .and_then(|_| std::fs::read_to_string(file).ok());
                if let Some(content) = inline {
                    prompt.push(json!({
                        "type": "text",
                        "text": format!("Attached design file `{name}`:\n```\n{content}\n```")
                    }));
                } else {
                    prompt.push(json!({
                        "type": "resource",
                        "resource": {
                            "uri": local_file_uri(file),
                            "text": format!("Attached file: {name}")
                        }
                    }));
                }
                if !shown.is_empty() {
                    shown.push('\n');
                }
                shown.push_str(&format!("📎 {name}"));
            }
        }

        self.design.agent_input.update(cx, |i, cx| i.clear(cx));
        self.design.chat.attachments.clear();
        self.design.chat.session.add_user(shown);
        self.design.chat.session.turn_user = self.design.chat.session.items.len() - 1;
        self.design.chat.session.running = true;
        self.design.chat.session.started = Some(Instant::now());
        self.design.chat.changed = false;
        self.design.chat.ai_applied = 0;
        self.design.chat.ai_ids.clear();
        self.design.chat.turn_seq = self.design.chat.turn_seq.wrapping_add(1);
        self.design.chat.persist();
        self.design.chat.scroll.handle().scroll_to_bottom();
        self.design.workspace.update(cx, |w, cx| {
            w.busy_since = Some(Instant::now());
            cx.notify();
        });

        let seq = self.design.chat.turn_seq;
        let tx = self.tx.clone();
        let existing_engine = self.design.chat.engine.clone();
        let existing_sid = self.design.chat.engine_session_id.clone();
        let desired_model = self
            .design
            .chat
            .model
            .clone()
            .or_else(|| self.config("model").map(|c| c.current.clone()));
        let applied_model = self.design.chat.engine_model_applied.clone();
        let design_dir = DesignDocument::storage_dir().to_string_lossy().to_string();

        cx.spawn(async move |this, cx| {
            let setup: Result<(Arc<Engine>, String, Vec<ConfigOption>, Option<String>), String> = async {
                let engine = match existing_engine {
                    Some(e) => e,
                    None => {
                        let tx_bg = tx.clone();
                        let e = cx
                            .background_executor()
                            .spawn(async move {
                                let eng = Engine::spawn(tx_bg)?;
                                eng.initialize_design(DESIGN_SKILLS_PROMPT).await?;
                                Ok::<_, String>(eng)
                            })
                            .await?;
                        e
                    }
                };
                let fresh = existing_sid.is_none();
                let (sid, mut config) = match existing_sid {
                    Some(sid) => (sid, Vec::new()),
                    None => {
                        let v = engine
                            .request("session/new", json!({"cwd": design_dir, "mcpServers": []}))
                            .await?;
                        let sid = v["sessionId"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| "Could not start Design Agent session".to_string())?
                            .to_string();
                        let cfg: Vec<ConfigOption> = v["configOptions"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(ConfigOption::parse)
                            .collect();
                        (sid, cfg)
                    }
                };
                let mut now_model = applied_model;
                if let Some(ref m) = desired_model
                    && !m.is_empty()
                    && now_model.as_deref() != Some(m.as_str())
                {
                    let cid = config
                        .iter()
                        .find(|c| c.category == "model")
                        .map(|c| c.id.clone())
                        .unwrap_or_else(|| "model".to_string());
                    if let Ok(reply) = engine
                        .request(
                            "session/set_config_option",
                            json!({"sessionId": sid, "configId": cid, "value": m}),
                        )
                        .await
                    {
                        if let Some(opts) = reply["configOptions"].as_array().filter(|l| !l.is_empty()) {
                            config = opts.iter().map(ConfigOption::parse).collect();
                        }
                        now_model = Some(m.clone());
                    }
                }
                let quick = config.iter().find(|c| fresh && c.category == "thought_level").and_then(|c| Some((c.id.clone(), crate::app::pick_choice(&c.options, "low")?)).filter(|(_, v)| *v != c.current));
                if let Some((id, value)) = quick
                    && let Ok(reply) = engine.request("session/set_config_option", json!({"sessionId": sid, "configId": id, "value": value})).await
                    && let Some(opts) = reply["configOptions"].as_array().filter(|l| !l.is_empty())
                {
                    config = opts.iter().map(ConfigOption::parse).collect();
                }
                Ok((engine, sid, config, now_model))
            }
            .await;

            let (engine, sid) = match setup {
                Ok((engine, sid, config, now_model)) => {
                    let ok = this
                        .update(cx, |app, cx| {
                            if app.design.chat.turn_seq != seq {
                                return false;
                            }
                            app.design.chat.engine = Some(engine.clone());
                            app.design.chat.engine_session_id = Some(sid.clone());
                            if !config.is_empty() {
                                app.design.chat.session.config = config;
                            }
                            if now_model.is_some() {
                                app.design.chat.engine_model_applied = now_model;
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if !ok {
                        return;
                    }
                    (engine, sid)
                }
                Err(err) => {
                    let _ = this.update(cx, |app, cx| {
                        if app.design.chat.turn_seq != seq {
                            return;
                        }
                        app.design.chat.session.items.push(Item::Error(err));
                        app.design.chat.finish();
                        app.design.workspace.update(cx, |w, cx| {
                            w.busy_since = None;
                            cx.notify();
                        });
                        cx.notify();
                    });
                    return;
                }
            };

            let res = engine
                .request("session/prompt", json!({"sessionId": sid, "prompt": prompt}))
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.design.chat.turn_seq != seq {
                    return;
                }
                app.apply_pending_design_commands(cx);
                if let Err(err) = res {
                    app.design.chat.session.items.push(Item::Error(err));
                }
                app.design.chat.finish();
                let changed = app.design.chat.changed;
                app.design.workspace.update(cx, |w, cx| {
                    w.busy_since = None;
                    if changed {
                        w.show_all_if_lost(cx);
                    }
                    cx.notify();
                });
                app.design.chat.follow();
                if let Some((next, _)) = app.design.chat.session.queue.pop_front() {
                    app.send_design_prompt(next, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_blocks_never_reach_the_chat() {
        assert_eq!(without_fences("Here it is.\n```design\n[{\"action\":\"create\"}]\n```\nDone."), "Here it is.\n\nDone.");
        assert_eq!(without_fences("Still writing\n```design\n[{"), "Still writing");
        assert_eq!(without_fences("Plain ```rust\nfn a() {}\n``` stays"), "Plain ```rust\nfn a() {}\n``` stays");
    }

    #[test]
    fn the_agent_hears_what_was_made_and_what_failed() {
        let mut doc = DesignDocument::empty("Report");
        let ok = doc.apply_agent_command(&json!({"action": "create", "kind": "rect"}));
        let id = ok.as_ref().unwrap()["id"].as_str().unwrap().to_string();
        let bad = doc.apply_agent_command(&json!({"action": "update", "id": "nope"}));
        let said = edit_report(&doc, &[id.clone(), String::new()], &[ok, bad]);
        assert!(said.contains(&id) && said.contains("node not found: nope"), "{said}");
    }

    #[test]
    fn design_chat_persistence_is_isolated_per_design_id() {
        let dir = std::env::temp_dir().join(format!("vouy-design-chat-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let path_a = dir.join("design-alpha.chat.json");
        let path_b = dir.join("design-beta.chat.json");

        let items_a = vec![
            Item::User { text: "Create a hero frame".into(), mid: None },
            Item::Agent { text: "Created hero frame.\n```design\n[]\n```".into(), mid: None },
        ];
        let items_b = vec![
            Item::User { text: "Make a dark pricing card".into(), mid: None },
        ];

        save_chat_to(&path_a, "design-alpha", &items_a, Some("openai/gpt-5")).unwrap();
        save_chat_to(&path_b, "design-beta", &items_b, Some("anthropic/claude-sonnet-4")).unwrap();

        let (loaded_a, model_a) = load_chat_from(&path_a);
        let (loaded_b, model_b) = load_chat_from(&path_b);
        let (loaded_missing, model_missing) = load_chat_from(&dir.join("design-new.chat.json"));

        assert_eq!(loaded_a.len(), 2);
        assert_eq!(model_a.as_deref(), Some("openai/gpt-5"));
        assert!(matches!(&loaded_a[0], Item::User { text, .. } if text == "Create a hero frame"));
        assert!(matches!(&loaded_a[1], Item::Agent { text, .. } if text.contains("Created hero frame")));

        assert_eq!(loaded_b.len(), 1);
        assert_eq!(model_b.as_deref(), Some("anthropic/claude-sonnet-4"));
        assert!(matches!(&loaded_b[0], Item::User { text, .. } if text == "Make a dark pricing card"));

        assert!(loaded_missing.is_empty());
        assert!(model_missing.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod guide_tests {
    use super::*;

    #[test]
    fn every_guide_opens_and_its_examples_run() {
        for (topic, _) in GUIDES {
            let text = guide(topic).unwrap();
            assert!(text.len() > 400 && !text.contains("{{"), "{topic}");
            let mut doc = DesignDocument::empty("Guide");
            for sketch in text.split("```sketch\n").skip(1).filter_map(|s| s.split("```").next()) {
                let out = doc.apply_batch(super::super::sketch::commands(sketch).unwrap_or_else(|e| panic!("{topic}: {e}")), &mut vec![]);
                assert!(out.iter().all(|o| o.as_ref().is_ok_and(|v| v.get("ignored").is_none())), "{topic}: {out:?}");
            }
            for code in text.split('`').skip(1).step_by(2).filter(|c| c.starts_with("{\"action\"") && !c.contains("<page>")) {
                let cmd: Value = serde_json::from_str(code).unwrap_or_else(|e| panic!("{topic}: {e}: {code}"));
                if cmd["action"] == "effect" {
                    super::super::looks::make(&cmd).unwrap();
                } else {
                    doc.apply_agent_command(&cmd).unwrap();
                }
            }
        }
        assert!(guide("commands").unwrap().starts_with("# Sketch"));
        assert!(guide("nothing").unwrap_err().contains("poster"));
    }

    #[test]
    fn effects_named_in_the_guides_exist() {
        let doc = DesignDocument::empty("Guide");
        for name in ["Grain", "Halftone", "Print dots", "Torn edge", "Foil", "Liquid glass", "Aurora", "Mesh gradient", "Smoke", "Ripple distort", "Glass", "Frosted glass", "Fading blur", "Lens glass", "Prism glass", "Ribbed pane", "Wet glass", "Light rays", "Water light", "Adjust", "Two colors", "Black and white", "Warm film", "Cold night"] {
            assert!(super::super::looks::find(&doc, name).is_some(), "{name}");
        }
    }
}
