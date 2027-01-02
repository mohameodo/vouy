
mod arrange;
pub mod canvas;
pub mod chat;
mod craft;
mod figclip;
pub mod figma;
mod gallery;
mod live;
mod path;
mod pixels;
mod points;
mod sketch;
pub(crate) mod handoff;
mod small;
mod cutout;
mod inspector;
mod export;
mod extras;
mod fields;
mod hub;
mod kit;
mod layers;
pub mod looks;
pub mod model;
mod motion;
pub mod saver;
mod shader;
mod share;
mod snap;
mod solid;

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, ClipboardItem, Context, CursorStyle, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point, ScrollEvent, SharedString, Subscription, Window, canvas as gpui_canvas, div, prelude::*, px,
};
use serde_json::Value;

use crate::app::VouyApp;
use crate::i18n::tr;
use crate::studio::ui::tip;
use crate::theme::Theme;
use crate::ui::text_input::{InputEvent, TextInput};
use crate::ui::{button, icon, pill, title_button};
use canvas::{PaintState, ResizeCorner, Viewport};
use model::{ColorHex, DesignDocument, LayoutMode, MotionPreset, NodeKind, Rect2, StrokeStyle, TextAlignMode, VectorProps};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DesignTool {
    Select,
    Hand,
    Frame,
    Rect,
    Ellipse,
    Line,
    Polygon,
    Star,
    Arrow,
    Text,
    Vector,
    Eyedropper,
    Comment,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DesignSidebarTab {
    #[default]
    Layers,
    Assets,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DesignRightTab {
    #[default]
    Style,
    Agent,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RenameTarget {
    Title,
    Page(usize),
    Layer(String),
    OnPage(String),
    Hub(String),
}

const TOOLS: [(DesignTool, &str, &str, &str); 5] = [
    (DesignTool::Select, "st-select", "Select", "V"),
    (DesignTool::Hand, "hand", "Hand", "H"),
    (DesignTool::Frame, "design-frame", "Frame", "F"),
    (DesignTool::Text, "st-text", "Text", "T"),
    (DesignTool::Vector, "design-pen", "Pen", "P"),
];

const SHAPES: [(DesignTool, &str, &str, &str); 6] = [
    (DesignTool::Rect, "st-box", "Rectangle", "R"),
    (DesignTool::Ellipse, "st-ellipse", "Ellipse", "O"),
    (DesignTool::Polygon, "design-triangle", "Polygon", ""),
    (DesignTool::Star, "star", "Star", "S"),
    (DesignTool::Line, "design-line", "Line", "L"),
    (DesignTool::Arrow, "design-arrow", "Arrow", "⇧L"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CtxAction {
    Copy,
    Paste,
    CopyPicture,
    CopySvg,
    BuildWithCode,
    RenameLayersAi,
    AddMotion,
    EditPoints,
    Front,
    Back,
    Group,
    FrameSelection,
    Section,
    FitContent,
    Ungroup,
    Rename,
    AutoLayout,
    CreateComponent,
    ToggleMask,
    Hide,
    Lock,
    FlipH,
    FlipV,
    Delete,
    Instance,
    GoToMain,
    Detach,
    CopyLook,
    PasteLook,
    SelectSame,
    SpreadAcross,
    SpreadDown,
    Tidy,
    SameWidth,
    SameHeight,
    Join(arrange::Join),
    SelectAll,
    ShowAll,
    Phone,
    Desktop,
}

fn whole(p: [f32; 2], keys: gpui::Modifiers) -> [f32; 2] {
    if keys.control { p } else { p.map(f32::round) }
}

fn screen_room(w: f32, h: f32) -> f32 {
    let screen = if w <= 600.0 { w * 844.0 / 390.0 } else if w <= 1000.0 { w * 1194.0 / 834.0 } else { w * 0.625 };
    if h > screen * 1.15 { screen } else { h }
}

enum DragAction {
    Pan { last: Point<Pixels> },
    Orbit { id: String, last: Point<Pixels>, moved: bool },
    Move { start: [f32; 2], from: Vec<(String, [f32; 2])>, bounds: Rect2, moved: bool },
    Resize { id: String, corner: ResizeCorner, origin: Rect2, parent_origin: [f32; 2], before: Vec<model::DesignNode> },
    Point { id: String, index: usize, moved: bool },
    PenPull,
    Create { id: String, start_world: [f32; 2], parent_origin: [f32; 2] },
    DrawVector { id: String, parent_origin: [f32; 2], start: Point<Pixels>, free: bool },
    Line { id: String, start_world: [f32; 2], parent_origin: [f32; 2] },
    Marquee { start: [f32; 2], current: [f32; 2], kept: HashSet<String> },
}

pub struct DesignTab {
    pub open: bool,
    pub editing: bool,
    pub hub: Vec<(DesignDocument, std::time::SystemTime)>,
    pub hub_delete: Option<String>,
    pub rename: Option<RenameTarget>,
    pub rename_input: Entity<TextInput>,
    pub workspace: Entity<DesignWorkspace>,
    pub sidebar_tab: DesignSidebarTab,
    pub right_tab: DesignRightTab,
    pub pages_collapsed: bool,
    pub layers_collapsed: bool,
    pub layer_search: Entity<TextInput>,
    pub agent_input: Entity<TextInput>,
    search_open: bool,
    layers_scroll: gpui::ScrollHandle,
    layers_seen: std::cell::RefCell<Option<((String, usize, u64), Rc<DesignDocument>)>>,
    kit: Vec<Option<std::sync::Arc<gpui::RenderImage>>>,
    kit_asked: bool,
    num_input: Entity<TextInput>,
    folds: std::collections::HashMap<String, bool>,
    num_edit: Option<fields::NumEdit>,
    num_drag: Option<fields::NumDrag>,
    code_seen: std::cell::RefCell<Option<((u64, String, u8), SharedString)>>,
    pub panel_width: f32,
    hub_pics: std::collections::HashMap<String, (std::time::SystemTime, std::sync::Arc<gpui::RenderImage>)>,
    export_open: bool,
    shape_tool: DesignTool,
    shapes_open: bool,
    recolor: Option<(u32, Vec<(String, extras::Slot)>)>,
    tint: Option<fields::Tint>,
    hue: f32,
    sliding: Option<SharedString>,
    pub gallery: Option<gallery::Gallery>,
    of_chat: std::collections::HashMap<String, String>,
    picked: bool,
    gallery_search: Entity<TextInput>,
    look_open: Option<usize>,
    export_shut: Option<Instant>,
    export_hold: bool,
    pub chat: chat::DesignChatState,
    pub ai_was_open: bool,
    pub present_slide: Option<usize>,
    pub only_right: bool,
    pub tight: bool,
    pub toast: Option<(String, Instant)>,
    _subs: Vec<Subscription>,
}

impl DesignTab {
    pub fn new(cx: &mut Context<VouyApp>) -> Self {
        let workspace = cx.new(DesignWorkspace::new);
        let layer_search = cx.new(|cx| TextInput::new("Search layers", cx).translated());
        let agent_input = cx.new(|cx| TextInput::new("Ask Vouy to edit this design...", cx).translated().multiline());
        let rename_input = cx.new(|cx| TextInput::new("Name", cx));
        let sub_rename = cx.subscribe(&rename_input, |this, _, ev: &InputEvent, cx| {
            if let InputEvent::Submit(_) = ev {
                this.commit_design_rename(cx);
            }
        });
        let num_input = cx.new(|cx| TextInput::new("0", cx).submits_empty());
        let sub_num = cx.subscribe(&num_input, |this, _, ev: &InputEvent, cx| {
            if let InputEvent::Submit(_) = ev {
                this.commit_num(cx);
            }
        });
        let sub_ws = cx.observe(&workspace, |_, _, cx| cx.notify());
        let sub_search = cx.subscribe(&layer_search, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Changed | InputEvent::Submit(_)) {
                cx.notify();
            }
        });
        let gallery_search = cx.new(|cx| TextInput::new("Search effects", cx).translated());
        let sub_gallery = cx.subscribe(&gallery_search, |_, _, _: &InputEvent, cx| cx.notify());
        let sub_agent = cx.subscribe(&agent_input, |this, _, ev: &InputEvent, cx| {
            if let InputEvent::Submit(text) = ev {
                this.submit_design_agent_prompt(text.clone(), cx);
            }
        });
        Self {
            open: false,
            editing: false,
            hub: Vec::new(),
            hub_delete: None,
            rename: None,
            rename_input,
            workspace,
            sidebar_tab: DesignSidebarTab::Layers,
            right_tab: DesignRightTab::Style,
            pages_collapsed: false,
            layers_collapsed: false,
            layer_search,
            agent_input,
            search_open: false,
            layers_scroll: Default::default(),
            layers_seen: Default::default(),
            kit: vec![],
            kit_asked: false,
            num_input,
            folds: crate::db::pref("design_folds").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default(),
            num_edit: None,
            num_drag: None,
            code_seen: Default::default(),
            panel_width: 340.0,
            hub_pics: Default::default(),
            export_open: false,
            shape_tool: DesignTool::Rect,
            shapes_open: false,
            recolor: None,
            tint: None,
            hue: 0.0,
            sliding: None,
            gallery: None,
            of_chat: std::fs::read_to_string(chat_links()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
            picked: false,
            gallery_search,
            look_open: None,
            export_shut: None,
            export_hold: false,
            chat: chat::DesignChatState::default(),
            ai_was_open: false,
            present_slide: None,
            only_right: false,
            tight: false,
            toast: None,
            _subs: vec![sub_ws, sub_gallery, sub_search, sub_agent, sub_rename, sub_num],
        }
    }

    fn layers_doc(&self, doc: &DesignDocument) -> Rc<DesignDocument> {
        let key = (doc.id.clone(), doc.active_page, doc.rev());
        let mut seen = self.layers_seen.borrow_mut();
        match &*seen {
            Some((k, d)) if *k == key => d.clone(),
            _ => {
                let d = Rc::new(doc.light());
                *seen = Some((key, d.clone()));
                d
            }
        }
    }

    pub fn any_input_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.layer_search.focus_handle(cx).is_focused(window)
            || self.gallery_search.focus_handle(cx).is_focused(window)
            || self.num_input.focus_handle(cx).is_focused(window)
            || self.rename_input.focus_handle(cx).is_focused(window)
            || self.agent_input.focus_handle(cx).is_focused(window)
            || self.workspace.read(cx).any_input_focused(window, cx)
    }
}

pub struct DesignWorkspace {
    pub doc: DesignDocument,
    pub selected: HashSet<String>,
    hovered: Option<String>,
    hovered_since: Instant,
    hovered_corner: Option<ResizeCorner>,
    tool: DesignTool,
    vp: Viewport,
    placed: bool,
    fitted: Option<(canvas::Viewport, f32, f32)>,
    area: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<DragAction>,
    space_pan: bool,
    guides: Vec<canvas::Guide>,
    measure: bool,
    pub(super) collapsed_layers: HashSet<String>,
    editing_text: Option<String>,
    pub(crate) focus: FocusHandle,
    pub(super) name_input: Entity<TextInput>,
    pub(super) fill_input: Entity<TextInput>,
    pub(super) text_input: Entity<TextInput>,
    inline_input: Entity<TextInput>,
    shaping: Option<points::Shaping>,
    points_menu: Option<Point<Pixels>>,
    drop_frame: Option<String>,
    pub(super) rulers: bool,
    pub(super) motion_mode: bool,
    pub(super) playhead_ms: f32,
    overlay: Option<String>,
    pen: Option<String>,
    pen_tip: Option<[f32; 2]>,
    present: Option<String>,
    roll: f32,
    orbit: Option<String>,
    over_link: bool,
    go_to: Option<String>,
    pending_title: Option<String>,
    cutting: Option<String>,
    ghost: Option<DesignDocument>,
    look: Option<model::DesignNode>,
    pub(super) ctx_menu: Option<(String, Point<Pixels>, usize)>,
    ctx_seq: usize,
    pub(super) ai_open: bool,
    pub(super) ai_morph_seq: usize,
    pub(super) busy_since: Option<Instant>,
    born: std::collections::HashMap<String, Instant>,
    pub(super) motion_preview_since: Option<Instant>,
    pub(super) pending_figma_url: Option<figma::FigmaUrl>,
    pub(super) fetching: bool,
    pub(super) pending_toast: Option<String>,
    pub(super) pending_rename: Option<String>,
    drilled_frame: Option<String>,
    _subs: Vec<Subscription>,
}

impl Focusable for DesignWorkspace {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DesignWorkspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let doc = DesignDocument::empty("Untitled Design");
        let name_input = cx.new(|cx| TextInput::new("Layer name", cx));
        let fill_input = cx.new(|cx| TextInput::new("#1E1E1E", cx));
        let text_input = cx.new(|cx| TextInput::new("Text content", cx));
        let inline_input = cx.new(|cx| TextInput::new("Type text", cx));

        let mut subs = Vec::new();
        subs.push(cx.subscribe(&name_input, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Submit(_) | InputEvent::Changed) {
                this.apply_name_input(cx);
            }
        }));
        subs.push(cx.subscribe(&fill_input, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Submit(_) | InputEvent::Changed) {
                this.apply_fill_input(cx);
            }
        }));
        subs.push(cx.subscribe(&text_input, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Submit(_) | InputEvent::Changed) {
                this.apply_text_input(cx);
            }
        }));
        subs.push(cx.subscribe(&inline_input, |this, _, ev: &InputEvent, cx| {
            if let InputEvent::Submit(_) = ev {
                this.commit_inline_edit(cx);
            }
        }));

        Self {
            doc,
            selected: HashSet::new(),
            hovered: None,
            hovered_since: Instant::now(),
            hovered_corner: None,
            tool: DesignTool::Select,
            vp: Viewport::default(),
            placed: false,
            fitted: None,
            area: Rc::new(Cell::new(Bounds::default())),
            drag: None,
            space_pan: false,
            guides: vec![],
            measure: false,
            pen: None,
            pen_tip: None,
            present: None,
            roll: 0.0,
            orbit: None,
            over_link: false,
            go_to: None,
            pending_title: None,
            cutting: None,
            ghost: None,
            look: None,
            collapsed_layers: HashSet::new(),
            editing_text: None,
            focus: cx.focus_handle(),
            name_input,
            fill_input,
            text_input,
            inline_input,
            ctx_menu: None,
            ctx_seq: 0,
            ai_open: false,
            ai_morph_seq: 0,
            busy_since: None,
            born: Default::default(),
            motion_preview_since: None,
            pending_figma_url: None,
            fetching: false,
            pending_toast: None,
            shaping: None,
            points_menu: None,
            drop_frame: None,
            rulers: false,
            motion_mode: false,
            playhead_ms: 0.0,
            overlay: None,
            pending_rename: None,
            drilled_frame: None,
            _subs: subs,
        }
    }

    pub(crate) fn set_ai_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.ai_open != open {
            self.ai_open = open;
            self.ai_morph_seq = self.ai_morph_seq.wrapping_add(1);
            cx.notify();
        }
    }

    pub(super) fn toggle_motion_preview(&mut self, cx: &mut Context<Self>) {
        self.motion_preview_since = if self.motion_preview_since.is_some() {
            None
        } else {
            Some(Instant::now())
        };
        cx.notify();
    }

    pub fn any_input_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.name_input.focus_handle(cx).is_focused(window)
            || self.fill_input.focus_handle(cx).is_focused(window)
            || self.text_input.focus_handle(cx).is_focused(window)
            || self.inline_input.focus_handle(cx).is_focused(window)
    }

    pub fn run_agent_commands(&mut self, cmds: Vec<Value>, made: &mut Vec<String>, cx: &mut Context<Self>) -> Vec<Result<Value, String>> {
        let first = made.len();
        let before: HashSet<String> = self.doc.nodes.iter().map(|n| n.id.clone()).collect();
        let mut cmds = cmds;
        arrange::bring_home(&self.doc, &mut cmds, first);
        let out = self.doc.apply_batch(cmds, made);
        let now = Instant::now();
        self.born.retain(|_, at| now.saturating_duration_since(*at) < Duration::from_secs(2));
        {
            let gap = (700 / (made.len() - first).max(1) as u64).min(45);
            for (i, id) in made[first..].iter().enumerate().filter(|(_, id)| !id.is_empty() && !before.contains(*id)) {
                self.born.entry(id.clone()).or_insert(now + Duration::from_millis(gap * i as u64));
            }
        }
        self.selected.retain(|id| self.doc.node(id).is_some());
        self.persist();
        self.sync_inspector_inputs(cx);
        cx.notify();
        out
    }

    pub fn load_doc(&mut self, doc: DesignDocument, cx: &mut Context<Self>) {
        self.doc = doc;
        self.selected.clear();
        self.hovered = None;
        self.collapsed_layers.clear();
        self.editing_text = None;
        self.drag = None;
        (self.pen, self.pen_tip, self.present) = (None, None, None);
        self.born.clear();
        self.orbit = None;
        self.ghost = None;
        self.cutting = None;
        self.placed = false;
        cx.notify();
    }

    pub(super) fn show_all_if_lost(&mut self, cx: &mut Context<Self>) {
        let Some(all) = self.doc.content_bounds() else { return };
        let (area, z) = (self.area.get(), self.vp.zoom);
        let view = Rect2 { x: self.vp.pan[0], y: self.vp.pan[1], w: f32::from(area.size.width) / z, h: f32::from(area.size.height) / z };
        if all.x < view.x || all.y < view.y || all.right() > view.right() || all.bottom() > view.bottom() {
            self.fit_canvas(cx);
        }
    }

    pub(super) fn single_selected(&self) -> Option<String> {
        if self.selected.len() == 1 {
            self.selected.iter().next().cloned()
        } else {
            None
        }
    }

    pub(super) fn zoom_percent(&self) -> i32 {
        (self.vp.zoom * 100.0).round() as i32
    }

    pub(super) fn zoom_in(&mut self, cx: &mut Context<Self>) {
        let mid = self.area.get().center();
        self.vp.zoom_at(self.area.get(), 1.25, mid);
        cx.notify();
    }

    pub(super) fn zoom_out(&mut self, cx: &mut Context<Self>) {
        let mid = self.area.get().center();
        self.vp.zoom_at(self.area.get(), 0.8, mid);
        cx.notify();
    }

    pub(super) fn undo_action(&mut self, cx: &mut Context<Self>) {
        if self.doc.undo() {
            self.reread_points();
            self.persist();
            self.sync_inspector_inputs(cx);
            cx.notify();
        }
    }

    pub(super) fn redo_action(&mut self, cx: &mut Context<Self>) {
        if self.doc.redo() {
            self.reread_points();
            self.persist();
            self.sync_inspector_inputs(cx);
            cx.notify();
        }
    }

    pub(super) fn select_node(&mut self, id: String, additive: bool, cx: &mut Context<Self>) {
        if additive {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
        } else {
            self.selected.clear();
            self.selected.insert(id);
        }
        self.sync_inspector_inputs(cx);
        cx.notify();
    }

    pub(super) fn toggle_layer_collapsed(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.collapsed_layers.remove(id) {
            self.collapsed_layers.insert(id.to_string());
        }
        cx.notify();
    }

    fn after_page_change(&mut self, cx: &mut Context<Self>) {
        self.selected.clear();
        self.hovered = None;
        self.collapsed_layers.clear();
        self.placed = false;
        self.persist();
        cx.notify();
    }

    pub(super) fn switch_page(&mut self, i: usize, cx: &mut Context<Self>) {
        self.persist();
        if self.doc.switch_page(i) {
            self.after_page_change(cx);
        }
    }

    pub(super) fn add_page(&mut self, cx: &mut Context<Self>) -> usize {
        let i = self.doc.add_page();
        self.after_page_change(cx);
        i
    }

    pub(super) fn delete_page(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.doc.delete_page(i) {
            self.after_page_change(cx);
        }
    }

    pub(super) fn set_canvas_bg(&mut self, color: Option<ColorHex>, cx: &mut Context<Self>) {
        self.doc.canvas = color;
        self.persist();
        cx.notify();
    }

    pub(super) fn point_at_layer(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        let now = self.hovered.as_deref() == Some(id);
        if on != now {
            self.hovered = on.then(|| id.to_string());
            self.hovered_since = Instant::now();
            cx.notify();
        }
    }

    pub(super) fn persist(&mut self) {
        self.doc.sync_instances();
        saver::save(self.doc.light());
    }

    pub(super) fn sync_inspector_inputs(&mut self, cx: &mut Context<Self>) {
        if let Some(node) = self.single_selected().and_then(|id| self.doc.node(&id)).cloned() {
            let name = node.name.clone();
            let fill = node.fill.map(ColorHex::to_hex).unwrap_or_default();
            let text = node.text.as_ref().map(|t| t.content.clone()).unwrap_or_default();
            self.name_input.update(cx, |i, cx| {
                if i.text() != name {
                    i.set_text(name, cx);
                }
            });
            self.fill_input.update(cx, |i, cx| {
                if i.text() != fill {
                    i.set_text(fill, cx);
                }
            });
            self.text_input.update(cx, |i, cx| {
                if i.text() != text {
                    i.set_text(text, cx);
                }
            });
        }
    }

    fn apply_name_input(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.single_selected() else { return };
        let val = self.name_input.read(cx).text().to_string();
        if let Some(n) = self.doc.node_mut(&id)
            && n.name != val
        {
            n.name = val;
            self.persist();
            cx.notify();
        }
    }

    fn apply_fill_input(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.single_selected() else { return };
        let raw = self.fill_input.read(cx).text().to_string();
        if let Some(color) = ColorHex::parse(&raw)
            && let Some(n) = self.doc.node_mut(&id)
            && n.fill != Some(color)
        {
            n.fill = Some(color);
            self.persist();
            cx.notify();
        }
    }

    fn apply_text_input(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.single_selected() else { return };
        let val = self.text_input.read(cx).text().to_string();
        if let Some(n) = self.doc.node_mut(&id)
            && let Some(tp) = &mut n.text
            && tp.content != val
        {
            tp.content = val;
            inspector::reflow(n);
            if let Some(p) = n.parent.clone() {
                self.doc.apply_auto_layout(&p);
            }
            self.persist();
            cx.notify();
        }
    }

    fn start_inline_edit(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(content) = self.doc.node(&id).and_then(|n| n.text.as_ref()).map(|t| t.content.clone()) else {
            return;
        };
        self.editing_text = Some(id);
        self.inline_input.update(cx, |i, cx| i.set_text(content, cx));
        window.focus(&self.inline_input.focus_handle(cx), cx);
        cx.notify();
    }

    fn commit_inline_edit(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.editing_text.take() else { return };
        let val = self.inline_input.read(cx).text().to_string();
        if let Some(n) = self.doc.node_mut(&id)
            && let Some(tp) = &mut n.text
        {
            tp.content = val;
            inspector::reflow(n);
            if let Some(p) = n.parent.clone() {
                self.doc.apply_auto_layout(&p);
            }
        }
        self.sync_inspector_inputs(cx);
        self.persist();
        cx.notify();
    }

    pub(super) fn add_preset_frame(&mut self, cx: &mut Context<Self>) {
        self.add_frame_sized("Frame", 420.0, 560.0, cx);
    }

    pub(super) fn add_frame_sized(&mut self, label: &str, w: f32, h: f32, cx: &mut Context<Self>) {
        let next_x = self
            .doc
            .content_bounds()
            .map(|b| b.right() + 64.0)
            .unwrap_or(80.0);
        let id = self.doc.create_node(None, NodeKind::Frame, Some(label.to_string()), next_x, 80.0, w, h);
        self.selected.clear();
        self.selected.insert(id);
        self.sync_inspector_inputs(cx);
        self.persist();
        cx.notify();
    }

    fn set_status(&mut self, msg: String, cx: &mut Context<Self>) {
        self.pending_toast = Some(msg);
        cx.notify();
    }

    pub(super) fn toggle_node_visibility(&mut self, id: &str, cx: &mut Context<Self>) {
        self.doc.push_undo();
        if let Some(n) = self.doc.node_mut(id) {
            n.visible = !n.visible;
        }
        self.persist();
        cx.notify();
    }

    pub(super) fn toggle_node_lock(&mut self, id: &str, cx: &mut Context<Self>) {
        self.doc.push_undo();
        if let Some(n) = self.doc.node_mut(id) {
            n.locked = !n.locked;
        }
        self.persist();
        cx.notify();
    }

    pub(super) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if self.doc.delete_nodes(&self.selected) {
            self.selected.clear();
            self.persist();
            cx.notify();
        }
    }

    pub(super) fn duplicate_selected(&mut self, cx: &mut Context<Self>) {
        let created = self.doc.duplicate_nodes(&self.selected);
        if !created.is_empty() {
            self.selected = created.into_iter().collect();
            self.sync_inspector_inputs(cx);
            self.persist();
            cx.notify();
        }
    }

    pub(super) fn toggle_fill(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.single_selected() else { return };
        self.doc.push_undo();
        if let Some(n) = self.doc.node_mut(&id) {
            n.fill = if n.fill.is_some() { None } else { Some(ColorHex::rgb(0x262626)) };
        }
        self.sync_inspector_inputs(cx);
        self.persist();
        cx.notify();
    }

    pub(super) fn toggle_stroke(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.single_selected() else { return };
        self.doc.push_undo();
        if let Some(n) = self.doc.node_mut(&id) {
            n.stroke = if n.stroke.is_some() { None } else { Some(StrokeStyle { color: ColorHex::rgb(0x737373), width: 1.5 }) };
        }
        self.persist();
        cx.notify();
    }

    pub(super) fn set_frame_layout_mode(&mut self, mode: LayoutMode, cx: &mut Context<Self>) {
        let Some(id) = self.single_selected() else { return };
        self.doc.push_undo();
        if let Some(n) = self.doc.node_mut(&id) {
            n.layout.mode = mode;
        }
        self.doc.apply_auto_layout(&id);
        self.persist();
        cx.notify();
    }

    pub(super) fn set_text_align(&mut self, align: TextAlignMode, cx: &mut Context<Self>) {
        let Some(id) = self.single_selected() else { return };
        self.doc.push_undo();
        if let Some(n) = self.doc.node_mut(&id)
            && let Some(tp) = &mut n.text
        {
            tp.align = align;
        }
        self.persist();
        cx.notify();
    }

    pub(super) fn toggle_vector_closed(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.single_selected() else { return };
        self.doc.push_undo();
        if let Some(n) = self.doc.node_mut(&id)
            && let Some(vp) = &mut n.vector
        {
            vp.closed = !vp.closed;
        }
        self.persist();
        cx.notify();
    }

    pub(super) fn reorder_selected(&mut self, id: &str, dir: isize, cx: &mut Context<Self>) {
        if self.doc.reorder_sibling(id, dir) {
            self.persist();
            cx.notify();
        }
    }

    pub(super) fn fit_canvas(&mut self, cx: &mut Context<Self>) {
        if let Some(bounds) = self.doc.content_bounds() {
            self.vp.fit_rect(self.area.get(), bounds);
            let room = self.area.get().size;
            self.fitted = Some((self.vp, room.width.into(), room.height.into()));
            self.placed = true;
            cx.notify();
        }
    }

    pub(super) fn fit_selection(&mut self, cx: &mut Context<Self>) {
        let rects: Vec<Rect2> = self.selected.iter().filter_map(|id| self.doc.world_rect(id)).collect();
        let Some(first) = rects.first().copied() else {
            return self.fit_canvas(cx);
        };
        let bounds = rects.into_iter().fold(first, |a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect2 { x, y, w: a.right().max(b.right()) - x, h: a.bottom().max(b.bottom()) - y }
        });
        self.vp.fit_rect(self.area.get(), bounds);
        let room = self.area.get().size;
        self.fitted = Some((self.vp, room.width.into(), room.height.into()));
        self.placed = true;
        cx.notify();
    }

    fn on_canvas_mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.ctx_menu = None;
        self.commit_inline_edit(cx);
        window.focus(&self.focus, cx);

        if e.button == MouseButton::Middle || self.space_pan || self.tool == DesignTool::Hand {
            self.drag = Some(DragAction::Pan { last: e.position });
            cx.notify();
            return;
        }

        if self.shaping.is_some() {
            return self.points_down(e, cx);
        }

        let area = self.area.get();
        let world_pt = self.vp.screen_to_world(area, e.position);

        if let Some(roll) = self.rolled() {
            self.follow_link(self.under_roll(world_pt, roll), cx);
            return;
        }

        match self.tool {
            DesignTool::Select => {
                if let Some(id) = self.orbit.clone() {
                    if self.doc.world_rect(&id).is_some_and(|r| r.contains(world_pt)) {
                        self.drag = Some(DragAction::Orbit { id, last: e.position, moved: false });
                        return cx.notify();
                    }
                    self.orbit = None;
                }
                if let Some(id) = self.single_selected()
                    && let Some(index) = self.point_under(&id, e.position)
                {
                    self.doc.push_undo();
                    self.drag = Some(DragAction::Point { id, index, moved: false });
                    cx.notify();
                    return;
                }

                let title = canvas::title_under(e.position);
                if let Some(id) = self.single_selected().filter(|_| title.is_none())
                    && let Some(rect) = self.doc.world_rect(&id)
                    && let Some(corner) = canvas::hit_resize_corner(self.vp, area, rect, e.position)
                {
                    let parent_origin = self.doc.world_origin(self.doc.node(&id).and_then(|n| n.parent.as_deref()));
                    self.doc.push_undo();
                    let mut before = vec![];
                    self.doc.collect_subtree(&id, &mut before, 0);
                    self.drag = Some(DragAction::Resize { id, corner, origin: rect, parent_origin, before });
                    cx.notify();
                    return;
                }

                let pad_world = 8.0 / self.vp.zoom.max(0.1);
                let deep = e.modifiers.secondary(cx);
                if let Some(id) = title.clone().filter(|_| e.click_count == 2) {
                    self.selected = HashSet::from([id.clone()]);
                    self.pending_title = Some(id);
                    self.sync_inspector_inputs(cx);
                    return cx.notify();
                }
                let hit = title.or_else(|| self.doc.hit_test_smart(world_pt, pad_world, deep, self.drilled_frame.as_deref()));
                if let Some(hit_id) = hit {
                    if e.click_count == 2 {
                        if self.doc.node(&hit_id).is_some_and(|n| n.more.form.is_some()) {
                            self.selected = HashSet::from([hit_id.clone()]);
                            self.orbit = Some(hit_id);
                            self.sync_inspector_inputs(cx);
                            self.pending_toast = Some(tr("Drag to turn it. Press Escape when done."));
                            return cx.notify();
                        }
                        if self.doc.node(&hit_id).is_some_and(|n| n.kind == NodeKind::Text) {
                            self.selected.clear();
                            self.selected.insert(hit_id.clone());
                            self.sync_inspector_inputs(cx);
                            self.start_inline_edit(hit_id, window, cx);
                            return;
                        }
                        if self.open_points(&hit_id, cx) {
                            return;
                        }
                        if self.doc.node(&hit_id).is_some_and(|n| n.kind == NodeKind::Frame && !n.children.is_empty()) {
                            self.drilled_frame = Some(hit_id.clone());
                            let inner = self.doc.hit_test_smart(world_pt, pad_world, false, Some(&hit_id)).unwrap_or(hit_id);
                            self.selected.clear();
                            self.selected.insert(inner);
                            self.sync_inspector_inputs(cx);
                            cx.notify();
                            return;
                        }
                    }
                    if e.modifiers.shift {
                        if !self.selected.remove(&hit_id) {
                            self.selected.insert(hit_id);
                        }
                    } else if !self.selected.contains(&hit_id) {
                        self.selected.clear();
                        self.selected.insert(hit_id);
                    }
                    self.sync_inspector_inputs(cx);
                    self.start_move(world_pt, false);
                } else {
                    self.drilled_frame = None;
                    if !e.modifiers.shift {
                        self.selected.clear();
                    }
                    self.drag = Some(DragAction::Marquee {
                        start: world_pt,
                        current: world_pt,
                        kept: self.selected.clone(),
                    });
                }
            }
            DesignTool::Frame | DesignTool::Rect | DesignTool::Ellipse | DesignTool::Polygon | DesignTool::Star | DesignTool::Text => {
                let world_pt = whole(world_pt, e.modifiers);
                let kind = match self.tool {
                    DesignTool::Frame => NodeKind::Frame,
                    DesignTool::Rect => NodeKind::Rect,
                    DesignTool::Ellipse => NodeKind::Ellipse,
                    DesignTool::Text => NodeKind::Text,
                    DesignTool::Polygon | DesignTool::Star => NodeKind::Vector,
                    _ => unreachable!(),
                };
                let parent = if kind == NodeKind::Frame { None } else { self.doc.frame_at(world_pt, None) };
                let po = self.doc.world_origin(parent.as_deref());
                let (w, h) = if kind == NodeKind::Text { (180.0, 32.0) } else { (4.0, 4.0) };
                let id = self.doc.create_node(parent.as_deref(), kind, None, world_pt[0] - po[0], world_pt[1] - po[1], w, h);
                if kind == NodeKind::Text && parent.is_none() && let Some(n) = self.doc.node_mut(&id) {
                    n.fill = Some(ColorHex::rgb(0x737373));
                }
                if kind == NodeKind::Vector
                    && let Some(n) = self.doc.node_mut(&id)
                {
                    let star = self.tool == DesignTool::Star;
                    n.name = if star { "Star" } else { "Polygon" }.into();
                    n.more.shape = Some(extras::Shape { sides: if star { 5 } else { 3 }, inner: if star { 0.45 } else { 1.0 } });
                    (n.fill, n.stroke) = (Some(ColorHex::rgb(0x737373)), None);
                    n.redraw_shape();
                }
                self.selected.clear();
                self.selected.insert(id.clone());
                self.sync_inspector_inputs(cx);
                if kind == NodeKind::Text {
                    self.tool = DesignTool::Select;
                    self.persist();
                    self.start_inline_edit(id, window, cx);
                } else {
                    self.drag = Some(DragAction::Create { id, start_world: world_pt, parent_origin: po });
                }
            }
            DesignTool::Vector if self.pen.is_some() => self.pen_point(whole(world_pt, e.modifiers), e, cx),
            DesignTool::Vector => {
                let world_pt = whole(world_pt, e.modifiers);
                let parent = self.doc.frame_at(world_pt, None);
                let po = self.doc.world_origin(parent.as_deref());
                let id = self.doc.create_node(parent.as_deref(), NodeKind::Vector, None, world_pt[0] - po[0], world_pt[1] - po[1], 4.0, 4.0);
                if let Some(n) = self.doc.node_mut(&id) {
                    n.vector = Some(VectorProps { points: vec![[0.0, 0.0]], closed: false });
                    if parent.is_none() {
                        n.stroke = Some(StrokeStyle { color: ColorHex::rgb(0x737373), width: 2.0 });
                    }
                }
                self.selected.clear();
                self.selected.insert(id.clone());
                self.sync_inspector_inputs(cx);
                self.drag = Some(DragAction::DrawVector { id, parent_origin: po, start: e.position, free: false });
            }
            DesignTool::Line | DesignTool::Arrow => {
                let arrow = self.tool == DesignTool::Arrow;
                let world_pt = whole(world_pt, e.modifiers);
                let parent = self.doc.frame_at(world_pt, None);
                let po = self.doc.world_origin(parent.as_deref());
                let id = self.doc.create_node(parent.as_deref(), NodeKind::Vector, Some(if arrow { "Arrow" } else { "Line" }.into()), world_pt[0] - po[0], world_pt[1] - po[1], 4.0, 4.0);
                if let Some(n) = self.doc.node_mut(&id) {
                    n.vector = Some(VectorProps { points: vec![[0.0, 0.0], [0.0, 0.0]], closed: false });
                    n.fill = None;
                    n.stroke = Some(StrokeStyle { color: ColorHex::rgb(0x737373), width: 2.0 });
                    n.more.arrow = arrow;
                }
                self.selected.clear();
                self.selected.insert(id.clone());
                self.sync_inspector_inputs(cx);
                self.drag = Some(DragAction::Line { id, start_world: world_pt, parent_origin: po });
            }
            DesignTool::Hand => {}
            DesignTool::Eyedropper => {
                let hit = self.doc.hit_test_smart(world_pt, 0.0, true, None);
                let sampled = hit
                    .as_deref()
                    .and_then(|id| self.doc.node(id))
                    .and_then(|n| n.fill.or_else(|| n.gradient.map(|g| g.from)))
                    .or(self.doc.canvas);
                if let Some(color) = sampled {
                    if !self.selected.is_empty() {
                        self.doc.push_undo();
                        for id in &self.selected {
                            if let Some(n) = self.doc.node_mut(id) {
                                n.fill = Some(color);
                                n.gradient = None;
                            }
                        }
                        self.sync_inspector_inputs(cx);
                        self.persist();
                    }
                    self.pending_toast = Some(format!("{} {}", tr("Sampled"), color.to_hex()));
                }
                self.tool = DesignTool::Select;
                cx.notify();
                return;
            }
            DesignTool::Comment => {
                self.doc.push_undo();
                let n = self.doc.comments.len() + 1;
                self.doc.add_comment(world_pt[0], world_pt[1], format!("Comment {n}"));
                self.persist();
                self.pending_toast = Some(tr("Comment pinned"));
                self.tool = DesignTool::Select;
                cx.notify();
                return;
            }
        }
        cx.notify();
    }

    fn on_canvas_right_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.present.is_some() {
            return;
        }
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        if self.shaping.is_some() {
            return self.points_right(e.position, cx);
        }
        let world_pt = self.vp.screen_to_world(self.area.get(), e.position);
        let pad_world = 8.0 / self.vp.zoom.max(0.1);
        match self.doc.hit_test_smart(world_pt, pad_world, e.modifiers.secondary(cx), self.drilled_frame.as_deref()) {
            Some(id) => self.open_context_menu(id, e.position, cx),
            None => {
                self.selected.clear();
                self.sync_inspector_inputs(cx);
                self.ctx_seq = self.ctx_seq.wrapping_add(1);
                self.ctx_menu = Some((String::new(), e.position, self.ctx_seq));
                cx.notify();
            }
        }
    }

    pub(super) fn open_context_menu(&mut self, id: String, window_pos: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.selected.contains(&id) {
            self.selected.clear();
            self.selected.insert(id.clone());
            self.sync_inspector_inputs(cx);
        }
        self.ctx_seq = self.ctx_seq.wrapping_add(1);
        self.ctx_menu = Some((id, window_pos, self.ctx_seq));
        cx.notify();
    }

    fn menu_targets(&self, id: &str) -> HashSet<String> {
        if self.selected.contains(id) { self.selected.clone() } else { std::iter::once(id.to_string()).collect() }
    }

    pub(super) fn cycle_motion_selected(&mut self, targets: &HashSet<String>, cx: &mut Context<Self>) {
        if targets.is_empty() {
            return;
        }
        let first_preset = targets
            .iter()
            .next()
            .and_then(|id| self.doc.node(id))
            .map(|n| n.motion.preset)
            .unwrap_or(MotionPreset::None);
        let next = match first_preset {
            MotionPreset::ScaleSpring => MotionPreset::SlideUp,
            MotionPreset::SlideUp => MotionPreset::HoverLift,
            _ => MotionPreset::ScaleSpring,
        };
        self.doc.push_undo();
        for id in targets {
            if let Some(n) = self.doc.node_mut(id) {
                n.motion.preset = next;
                if next == MotionPreset::HoverLift {
                    n.motion.hover_scale = 1.03;
                    n.motion.hover_y = -4.0;
                }
            }
        }
        self.persist();
        self.pending_toast = Some(format!("Motion: {}", next.label()));
        cx.notify();
    }

    pub(super) fn ctx_action(&mut self, action: CtxAction, id: &str, cx: &mut Context<Self>) {
        self.ctx_menu = None;
        let targets = self.menu_targets(id);
        match action {
            CtxAction::Copy => {
                self.selected = targets;
                self.copy_selection_to_clipboard(cx);
            }
            CtxAction::Paste => {
                self.paste_from_clipboard(cx);
            }
            CtxAction::SelectAll => self.select_all(cx),
            CtxAction::ShowAll => self.fit_canvas(cx),
            CtxAction::Phone => self.add_frame_sized("Phone", 390.0, 844.0, cx),
            CtxAction::Desktop => self.add_frame_sized("Desktop", 1440.0, 900.0, cx),
            CtxAction::CopyPicture => self.copy_picture(cx),
            CtxAction::CopySvg => self.copy_svg(id, cx),
            CtxAction::AddMotion => self.cycle_motion_selected(&targets, cx),
            CtxAction::EditPoints => {
                self.open_points(id, cx);
            }
            CtxAction::Group => {
                if let Some(g) = self.doc.group_selected(&targets) {
                    self.selected.clear();
                    self.selected.insert(g);
                    self.sync_inspector_inputs(cx);
                    self.persist();
                }
            }
            CtxAction::FrameSelection => {
                if let Some(f) = self.doc.frame_selection(&targets) {
                    self.selected.clear();
                    self.selected.insert(f);
                    self.sync_inspector_inputs(cx);
                    self.persist();
                }
            }
            CtxAction::Section => {
                if let Some(s) = self.doc.wrap_in_section(&targets) {
                    self.selected.clear();
                    self.selected.insert(s);
                    self.sync_inspector_inputs(cx);
                    self.persist();
                }
            }
            CtxAction::FitContent => {
                if self.doc.resize_to_fit(id) {
                    self.sync_inspector_inputs(cx);
                    self.persist();
                }
            }
            CtxAction::Ungroup => {
                let moved = self.doc.ungroup_selected(&targets);
                if !moved.is_empty() {
                    self.selected = moved.into_iter().collect();
                    self.sync_inspector_inputs(cx);
                    self.persist();
                }
            }
            CtxAction::AutoLayout => {
                if let Some(fid) = self.doc.toggle_auto_layout(&targets) {
                    self.selected.clear();
                    self.selected.insert(fid);
                    self.sync_inspector_inputs(cx);
                    self.persist();
                }
            }
            CtxAction::CreateComponent => {
                if let Some(cid) = self.doc.create_component_from_selected(&targets) {
                    self.selected.clear();
                    self.selected.insert(cid);
                    self.sync_inspector_inputs(cx);
                    self.persist();
                    self.pending_toast = Some(tr("Component made. Its copies follow it."));
                }
            }
            CtxAction::ToggleMask => {
                if self.doc.toggle_mask_selected(&targets) {
                    self.persist();
                }
            }
            CtxAction::Front => {
                if self.doc.bring_to_front(&targets) {
                    self.persist();
                }
            }
            CtxAction::Back => {
                if self.doc.send_to_back(&targets) {
                    self.persist();
                }
            }
            CtxAction::Lock => {
                self.doc.push_undo();
                let lock = !self.doc.node(id).is_some_and(|n| n.locked);
                for t in &targets {
                    if let Some(n) = self.doc.node_mut(t) { n.locked = lock; }
                }
                self.persist();
            }
            CtxAction::Hide => {
                self.doc.push_undo();
                let hide = self.doc.node(id).is_some_and(|n| n.visible);
                for t in &targets {
                    if let Some(n) = self.doc.node_mut(t) { n.visible = !hide; }
                }
                self.persist();
            }
            CtxAction::FlipH => {
                if self.doc.flip_selected(&targets, true) {
                    self.persist();
                }
            }
            CtxAction::FlipV => {
                if self.doc.flip_selected(&targets, false) {
                    self.persist();
                }
            }
            CtxAction::Delete => {
                self.selected = targets;
                self.delete_selected(cx);
            }
            CtxAction::Instance => {
                let parent = self.doc.node(id).and_then(|n| n.parent.clone());
                if let Some(copy) = self.doc.create_instance(id, parent.as_deref(), None) {
                    self.selected = [copy].into();
                    self.persist();
                }
            }
            CtxAction::GoToMain => {
                if let Some((_, main)) = self.doc.instance_of(id) {
                    self.selected = [main.clone()].into();
                    if let Some(r) = self.doc.world_rect(&main) {
                        self.vp.fit_rect(self.area.get(), r.expand(80.0));
                    }
                }
            }
            CtxAction::Detach => {
                if self.doc.detach(id) {
                    self.persist();
                }
            }
            CtxAction::CopyLook => self.look = self.doc.node(id).cloned(),
            CtxAction::PasteLook => {
                if let Some(look) = self.look.clone() {
                    self.doc.push_undo();
                    for t in &targets {
                        if let Some(n) = self.doc.node_mut(t) {
                            arrange::paste_look(n, &look);
                        }
                    }
                    self.persist();
                }
            }
            CtxAction::SelectSame => {
                if let Some(a) = self.doc.node(id) {
                    let look = |n: &model::DesignNode| (n.kind, n.fill.map(|c| c.rgb), n.stroke.map(|s| s.color.rgb), n.text.as_ref().map(|t| (t.font_size.to_bits(), t.font_weight, n.more.font)));
                    let same = look(a);
                    self.selected = self.doc.nodes.iter().filter(|n| n.visible && look(n) == same).map(|n| n.id.clone()).collect();
                }
            }
            CtxAction::SpreadAcross | CtxAction::SpreadDown => {
                if self.doc.distribute(&targets, action == CtxAction::SpreadAcross) {
                    self.persist();
                }
            }
            CtxAction::Tidy => {
                if self.doc.tidy(&targets, 24.0) {
                    self.persist();
                }
            }
            CtxAction::SameWidth | CtxAction::SameHeight => {
                let wide = action == CtxAction::SameWidth;
                let most = targets.iter().filter_map(|i| self.doc.node(i)).map(|n| if wide { n.w } else { n.h }).fold(0.0, f32::max);
                self.doc.push_undo();
                for t in &targets {
                    let Some(n) = self.doc.node_mut(t) else { continue };
                    let old = [n.w, n.h];
                    if wide { n.w = most } else { n.h = most }
                    self.doc.after_resize(t, old);
                }
                self.persist();
            }
            CtxAction::Join(how) => match self.doc.join_shapes(&targets, how) {
                Ok(one) => {
                    self.selected = [one].into();
                    self.persist();
                }
                Err(e) if e.ends_with("closed shape.") => self.pending_toast = Some(tr("Only closed shapes can become one")),
                Err(e) => self.pending_toast = Some(tr(&e)),
            },
            CtxAction::Rename | CtxAction::BuildWithCode | CtxAction::RenameLayersAi => {}
        }
        cx.notify();
    }

    fn copy_svg(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(export::to_svg_whole(&self.doc, Some(id))));
        self.set_status(tr("Copied. Paste it in Figma, Framer or Illustrator."), cx);
    }

    fn on_canvas_mouse_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let area = self.area.get();
        let world_pt = self.vp.screen_to_world(area, e.position);
        if self.measure != e.modifiers.alt {
            self.measure = e.modifiers.alt;
            cx.notify();
        }

        if self.present.is_some() && self.drag.is_none() {
            let over = self.rolled().is_some_and(|r| self.link_at(self.under_roll(world_pt, r)).is_some());
            if over != self.over_link {
                self.over_link = over;
                cx.notify();
            }
            return;
        }
        if self.drag.is_none() {
            if self.shaping.is_some() {
                return self.points_move(e, cx);
            }
            if self.pen.is_some() {
                self.pen_tip = Some(world_pt);
                cx.notify();
                return;
            }
            let next_corner = if self.tool == DesignTool::Select {
                self.single_selected()
                    .and_then(|id| self.doc.world_rect(&id))
                    .and_then(|rect| canvas::hit_resize_corner(self.vp, area, rect, e.position))
            } else {
                None
            };
            let pad_world = 8.0 / self.vp.zoom.max(0.1);
            let title = canvas::title_under(e.position).filter(|_| self.tool == DesignTool::Select);
            let next_corner = next_corner.filter(|_| title.is_none());
            let next_hover = if self.tool == DesignTool::Select && next_corner.is_none() {
                title.or_else(|| self.doc.hit_test_smart(world_pt, pad_world, e.modifiers.secondary(cx), self.drilled_frame.as_deref()))
            } else {
                None
            };
            let mut changed = false;
            if next_corner != self.hovered_corner {
                self.hovered_corner = next_corner;
                changed = true;
            }
            if next_hover != self.hovered {
                self.hovered = next_hover;
                self.hovered_since = Instant::now();
                changed = true;
            }
            if changed {
                cx.notify();
            }
            return;
        }

        self.guides.clear();

        let mut dirty = true;
        match self.drag.as_mut() {
            Some(DragAction::Pan { last }) => {
                let d = e.position - *last;
                if f32::from(d.x).abs() < 0.01 && f32::from(d.y).abs() < 0.01 {
                    dirty = false;
                } else {
                    *last = e.position;
                    self.vp.pan[0] -= f32::from(d.x) / self.vp.zoom;
                    self.vp.pan[1] -= f32::from(d.y) / self.vp.zoom;
                }
            }
            Some(DragAction::Orbit { id, last, moved }) => {
                let d = e.position - *last;
                *last = e.position;
                if !*moved {
                    *moved = true;
                    self.doc.push_undo();
                    solid::QUICK.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if let Some(f) = self.doc.node_mut(id).and_then(|n| n.more.form.as_mut()) {
                    f.turn = (f.turn + f32::from(d.x) * 0.6 + 180.0).rem_euclid(360.0) - 180.0;
                    f.tilt = (f.tilt + f32::from(d.y) * 0.6).clamp(-90.0, 90.0);
                }
            }
            Some(DragAction::Move { start, from, bounds, moved }) => {
                let (mut dx, mut dy) = (world_pt[0] - start[0], world_pt[1] - start[1]);
                if !*moved && (dx.hypot(dy) * self.vp.zoom > 3.0) {
                    *moved = true;
                    let (start, copy) = (*start, e.modifiers.alt);
                    self.doc.push_undo();
                    if copy {
                        self.leave_copies();
                        self.start_move(start, true);
                    }
                    cx.notify();
                    return;
                }
                if !*moved {
                    dirty = false;
                } else {
                    if e.modifiers.shift {
                        if dx.abs() > dy.abs() { dy = 0.0 } else { dx = 0.0 }
                    }
                    let ids: HashSet<String> = from.iter().map(|(i, _)| i.clone()).collect();
                    let parent = from.first().and_then(|(i, _)| self.doc.node(i)).and_then(|n| n.parent.clone());
                    if !e.modifiers.control {
                        let at = Rect2 { x: bounds.x + dx, y: bounds.y + dy, ..*bounds };
                        let (by, guides) = self.doc.snap(at, &ids, parent.as_deref(), 6.0 / self.vp.zoom);
                        let land = |by: f32, d: f32, from: f32| if by != 0.0 { d + by } else { (from + d).round() - from };
                        (dx, dy) = (land(by[0], dx, bounds.x), land(by[1], dy, bounds.y));
                        self.guides = guides;
                    }
                    for (id, [x, y]) in from.iter() {
                        if let Some(n) = self.doc.node_mut(id) {
                            (n.x, n.y) = (x + dx, y + dy);
                        }
                    }
                    self.drop_frame = from.first().and_then(|(id, _)| self.doc.drop_target(id, world_pt));
                }
            }
            Some(DragAction::Point { id, index, moved }) => {
                let world_pt = whole(world_pt, e.modifiers);
                let o = self.doc.world_rect(id).map_or([0.0; 2], |r| [r.x, r.y]);
                *moved = true;
                if let Some(n) = self.doc.node_mut(id)
                    && let Some(p) = n.vector.as_mut().and_then(|v| v.points.get_mut(*index))
                {
                    *p = [world_pt[0] - o[0], world_pt[1] - o[1]];
                    arrange::fit_points(n);
                    n.more.curves.clear();
                }
            }
            Some(DragAction::PenPull) => {
                if let Some(id) = self.pen.clone()
                    && let Some(r) = self.doc.world_rect(&id)
                    && let Some(n) = self.doc.node_mut(&id)
                {
                    let mut rings = n.more.curves.clone();
                    if let Some(k) = rings.last_mut().and_then(|r| r.knots.last_mut()) {
                        let to = path::less([world_pt[0] - r.x, world_pt[1] - r.y], k.at);
                        if path::long(to) * self.vp.zoom > 4.0 {
                            (k.ahead, k.back) = (to, path::times(to, -1.0));
                            path::write(n, rings);
                        }
                    }
                }
            }
            Some(DragAction::Resize { id, corner, origin, parent_origin, before }) => {
                let mut world_pt = whole(world_pt, e.modifiers);
                if !e.modifiers.control {
                    let (west, north, east, south) = corner.sides();
                    let parent = self.doc.node(id).and_then(|n| n.parent.clone());
                    let (by, guides) = self.doc.snap(Rect2 { x: world_pt[0], y: world_pt[1], w: 0.0, h: 0.0 }, &HashSet::from([id.clone()]), parent.as_deref(), 6.0 / self.vp.zoom);
                    (world_pt[0], world_pt[1]) = (world_pt[0] + if west || east { by[0] } else { 0.0 }, world_pt[1] + if north || south { by[1] } else { 0.0 });
                    self.guides = guides.into_iter().filter(|g| if g.upright { west || east } else { north || south }).collect();
                }
                let (west, north, east, south) = corner.sides();
                let (mut l, mut t_y, mut r, mut b) = (origin.x, origin.y, origin.right(), origin.bottom());
                const LEAST: f32 = 2.0;
                if west { l = world_pt[0].min(r - LEAST) }
                if east { r = world_pt[0].max(l + LEAST) }
                if north { t_y = world_pt[1].min(b - LEAST) }
                if south { b = world_pt[1].max(t_y + LEAST) }
                if e.modifiers.shift && origin.h > 0.0 && origin.w > 0.0 {
                    let (kx, ky) = ((r - l) / origin.w, (b - t_y) / origin.h);
                    let k = if !(east || west) { ky } else if !(north || south) { kx } else { kx.max(ky) };
                    let (w, h) = (origin.w * k, origin.h * k);
                    if west { l = r - w } else { r = l + w }
                    if north { t_y = b - h } else { b = t_y + h }
                }
                if e.modifiers.alt {
                    let (dx, dy) = ((l - origin.x) - (r - origin.right()), (t_y - origin.y) - (b - origin.bottom()));
                    let c = origin.center();
                    let (w, h) = ((origin.w - dx.abs() * dx.signum() * 2.0).max(LEAST), (origin.h - dy.abs() * dy.signum() * 2.0).max(LEAST));
                    (l, r, t_y, b) = (c[0] - w * 0.5, c[0] + w * 0.5, c[1] - h * 0.5, c[1] + h * 0.5);
                }
                for was in before.iter() {
                    if let Some(n) = self.doc.node_mut(&was.id) {
                        *n = was.clone();
                    }
                }
                let mut old = [0.0; 2];
                if let Some(n) = self.doc.node_mut(id) {
                    old = [n.w, n.h];
                    if n.layout.hug {
                        n.layout.hug = false;
                    }
                    (n.x, n.y, n.w, n.h) = (l - parent_origin[0], t_y - parent_origin[1], r - l, b - t_y);
                }
                self.doc.after_resize(id, old);
            }
            Some(DragAction::Create { id, start_world, parent_origin }) => {
                let world_pt = whole(world_pt, e.modifiers);
                let mut end = world_pt;
                if e.modifiers.shift {
                    let s = (end[0] - start_world[0]).abs().max((end[1] - start_world[1]).abs());
                    end = [
                        start_world[0] + s.copysign(end[0] - start_world[0]),
                        start_world[1] + s.copysign(end[1] - start_world[1]),
                    ];
                }
                let r = Rect2::from_points(*start_world, end);
                if let Some(n) = self.doc.node_mut(id) {
                    n.x = r.x - parent_origin[0];
                    n.y = r.y - parent_origin[1];
                    n.w = r.w.max(1.0);
                    n.h = r.h.max(1.0);
                    n.redraw_shape();
                }
            }
            Some(DragAction::DrawVector { id, parent_origin, start, free }) => {
                dirty = false;
                *free |= (e.position - *start).magnitude() > 6.0;
                if *free && let Some(n) = self.doc.node_mut(id) {
                    let rel = [world_pt[0] - parent_origin[0] - n.x, world_pt[1] - parent_origin[1] - n.y];
                    if let Some(vp) = &mut n.vector {
                        let far = vp.points.last().is_none_or(|p| (p[0] - rel[0]).hypot(p[1] - rel[1]) >= 4.0 / self.vp.zoom);
                        if far && vp.points.len() < 4000 {
                            vp.points.push(rel);
                            dirty = true;
                        }
                    }
                }
            }
            Some(DragAction::Line { id, start_world, parent_origin }) => {
                let world_pt = whole(world_pt, e.modifiers);
                let mut end = world_pt;
                if e.modifiers.shift {
                    let (dx, dy) = (end[0] - start_world[0], end[1] - start_world[1]);
                    if dx.abs() > dy.abs() * 2.0 { end[1] = start_world[1]; } else if dy.abs() > dx.abs() * 2.0 { end[0] = start_world[0]; }
                }
                let (mx, my) = (start_world[0].min(end[0]), start_world[1].min(end[1]));
                if let Some(n) = self.doc.node_mut(id) {
                    n.x = mx - parent_origin[0];
                    n.y = my - parent_origin[1];
                    n.w = (start_world[0] - end[0]).abs().max(4.0);
                    n.h = (start_world[1] - end[1]).abs().max(4.0);
                    n.vector = Some(VectorProps { points: vec![[start_world[0] - mx, start_world[1] - my], [end[0] - mx, end[1] - my]], closed: false });
                }
            }
            Some(DragAction::Marquee { start, current, kept }) => {
                *current = world_pt;
                let rect = Rect2::from_points(*start, *current);
                self.selected = kept.clone();
                for id in self.doc.paint_order() {
                    if !self.doc.is_effectively_locked(&id)
                        && self.doc.world_rect(&id).is_some_and(|r| r.intersects(rect))
                    {
                        self.selected.insert(id);
                    }
                }
            }
            None => { dirty = false; }
        }
        if dirty {
            cx.notify();
        }
    }

    fn on_canvas_mouse_up(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.guides.clear();
        self.drop_frame = None;
        if self.shaping.is_some() && self.drag.is_none() {
            return self.points_up(cx);
        }
        let Some(action) = self.drag.take() else { return };
        match action {
            DragAction::Move { moved: true, from, .. } => {
                let at = self.vp.screen_to_world(self.area.get(), e.position);
                self.drop_layers(&from, at);
                self.persist();
            }
            DragAction::Resize { id, .. } => {
                self.doc.apply_auto_layout(&id);
                if let Some(p) = self.doc.node(&id).and_then(|n| n.parent.clone()) {
                    self.doc.apply_auto_layout(&p);
                }
                self.sync_inspector_inputs(cx);
                self.persist();
            }
            DragAction::Orbit { moved, .. } => {
                solid::QUICK.store(false, std::sync::atomic::Ordering::Relaxed);
                if moved {
                    self.sync_inspector_inputs(cx);
                    self.persist();
                }
            }
            DragAction::Point { moved, .. } => {
                if moved {
                    self.persist();
                }
            }
            DragAction::Create { id, .. } => {
                if let Some(n) = self.doc.node_mut(&id) {
                    if n.w < 12.0 && n.h < 12.0 {
                        match n.kind {
                            NodeKind::Frame => { n.w = 390.0; n.h = 560.0; }
                            NodeKind::Ellipse => { n.w = 96.0; n.h = 96.0; }
                            NodeKind::Vector => { n.w = 96.0; n.h = 96.0; }
                            _ => { n.w = 180.0; n.h = 110.0; }
                        }
                        n.redraw_shape();
                    }
                }
                self.tool = DesignTool::Select;
                self.persist();
            }
            DragAction::DrawVector { id, free: false, .. } => {
                self.pen = Some(id);
            }
            DragAction::DrawVector { id, .. } => {
                if let Some(n) = self.doc.node_mut(&id) {
                    arrange::fit_points(n);
                }
                self.tool = DesignTool::Select;
                self.persist();
            }
            DragAction::Line { .. } => {
                self.tool = DesignTool::Select;
                self.persist();
            }
            DragAction::Marquee { .. } => {
                self.sync_inspector_inputs(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn start_move(&mut self, start: [f32; 2], moved: bool) {
        let ids = self.doc.selection_roots(&self.selected);
        let held = |id: &str| self.doc.instance_of(id).is_some_and(|(top, _)| top != id);
        let from: Vec<(String, [f32; 2])> = ids.into_iter().filter(|i| !held(i)).filter_map(|i| self.doc.node(&i).map(|n| [n.x, n.y]).map(|at| (i, at))).collect();
        let all: Vec<Rect2> = from.iter().filter_map(|(i, _)| self.doc.world_rect(i)).collect();
        let Some(first) = all.first().copied() else { return };
        let bounds = all.into_iter().fold(first, |a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect2 { x, y, w: a.right().max(b.right()) - x, h: a.bottom().max(b.bottom()) - y }
        });
        self.drag = Some(DragAction::Move { start, from, bounds, moved });
    }

    fn leave_copies(&mut self) {
        let mut made = HashSet::new();
        for id in self.doc.selection_roots(&self.selected) {
            let (parent, main, at) = match self.doc.node(&id) {
                Some(n) => (n.parent.clone(), n.is_component, [n.x, n.y]),
                None => continue,
            };
            made.extend(if main { self.doc.create_instance(&id, parent.as_deref(), Some(at)) } else { self.doc.clone_subtree(&id, None, 0.0, 0.0) });
        }
        self.selected = made;
    }

    fn drop_layers(&mut self, from: &[(String, [f32; 2])], at: [f32; 2]) {
        for (id, _) in from {
            let Some(old) = self.doc.node(id).map(|n| n.parent.clone()) else { continue };
            let to = self.doc.drop_target(id, at);
            let slot = to.as_deref().and_then(|p| self.doc.slot_at(p, id, at));
            if to != old {
                self.doc.move_into(id, to.as_deref(), slot);
            } else if slot.is_some() {
                self.doc.move_into(id, to.as_deref(), slot);
            }
        }
    }

    fn point_under(&self, id: &str, at: Point<Pixels>) -> Option<usize> {
        let n = self.doc.node(id).filter(|n| n.more.shape.is_none() && n.rotation.abs() < 0.1)?;
        let (v, r) = (n.vector.as_ref().filter(|v| v.points.len() <= 24 && n.more.curves.iter().all(|r| r.knots.iter().all(path::Knot::is_sharp)))?, self.doc.world_rect(id)?);
        let far = |p: &[f32; 2]| (self.vp.world_to_screen(self.area.get(), [r.x + p[0], r.y + p[1]]) - at).magnitude();
        v.points.iter().enumerate().map(|(i, p)| (i, far(p))).filter(|(_, d)| *d < 7.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    fn pen_point(&mut self, at: [f32; 2], e: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(id) = self.pen.clone() else { return };
        let Some(r) = self.doc.world_rect(&id) else { return self.finish_pen(cx) };
        if e.click_count > 1 {
            return self.finish_pen(cx);
        }
        let near = 9.0 / self.vp.zoom;
        let mut done = false;
        if let Some(n) = self.doc.node_mut(&id) {
            let point = [at[0] - r.x, at[1] - r.y];
            let mut rings = match n.more.curves.is_empty() {
                true => vec![path::Ring { knots: n.vector.iter().flat_map(|v| &v.points).map(|p| path::Knot::sharp(*p)).collect(), ..path::Ring::default() }],
                false => n.more.curves.clone(),
            };
            if let Some(ring) = rings.last_mut() {
                if ring.knots.len() > 2 && path::long(path::less(ring.knots[0].at, point)) < near {
                    (ring.closed, done) = (true, true);
                } else {
                    ring.knots.push(path::Knot::sharp(point));
                }
            }
            path::write(n, rings);
        }
        if !done {
            self.drag = Some(DragAction::PenPull);
        }
        if done {
            self.finish_pen(cx);
        }
        cx.notify();
    }

    fn finish_pen(&mut self, cx: &mut Context<Self>) {
        self.pen_tip = None;
        let Some(id) = self.pen.take() else { return };
        if self.doc.node(&id).and_then(|n| n.vector.as_ref()).is_none_or(|v| v.points.len() < 2) {
            self.doc.delete_nodes(&[id.clone()].into());
            self.selected.remove(&id);
        }
        self.tool = DesignTool::Select;
        self.sync_inspector_inputs(cx);
        self.persist();
        cx.notify();
    }

    fn rolled(&self) -> Option<canvas::Roll> {
        let n = self.doc.node(self.present.as_deref()?)?;
        Some(canvas::Roll { at: self.roll, room: screen_room(n.w, n.h) })
    }

    fn under_roll(&self, at: [f32; 2], roll: canvas::Roll) -> [f32; 2] {
        let held = self.present.as_deref().and_then(|i| self.doc.node(i)).into_iter().flat_map(|n| n.children.iter().rev()).filter_map(|i| self.doc.node(i)).filter(|n| n.visible && n.more.fixed);
        for n in held {
            let moved = [at[0], at[1] + roll.at - roll.hold(&self.doc, n)];
            if self.doc.world_rect(&n.id).is_some_and(|r| r.contains(moved)) {
                return moved;
            }
        }
        [at[0], at[1] + roll.at]
    }

    fn follow_link(&mut self, at: [f32; 2], cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            self.overlay = None;
            return cx.notify();
        }
        let mut id = self.doc.hit_test_smart(at, 0.0, true, None);
        while let Some(n) = id.as_deref().and_then(|i| self.doc.node(i)) {
            if let Some(link) = n.more.link.clone() {
                if n.more.link_overlay && self.doc.node(&link).is_some() {
                    self.overlay = Some(link);
                } else {
                    self.go_to = Some(link);
                }
                return cx.notify();
            }
            id = n.parent.clone();
        }
    }

    fn link_at(&self, at: [f32; 2]) -> Option<String> {
        let mut id = self.doc.hit_test_smart(at, 0.0, true, None);
        while let Some(n) = id.as_deref().and_then(|i| self.doc.node(i)) {
            if n.more.link.is_some() {
                return n.more.link.clone();
            }
            id = n.parent.clone();
        }
        None
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let parent = self.selected.iter().next().and_then(|i| self.doc.node(i)).and_then(|n| n.parent.clone());
        let list = match parent.as_deref().and_then(|p| self.doc.node(p)) {
            Some(p) => p.children.clone(),
            None => self.doc.root_ids.clone(),
        };
        self.selected = list.into_iter().filter(|i| self.doc.node(i).is_some_and(|n| n.visible && !n.locked)).collect();
        cx.notify();
    }

    fn on_scroll(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(24.0));
        if let Some(roll) = self.rolled() {
            let most = self.present.as_deref().and_then(|i| self.doc.node(i)).map_or(0.0, |n| (n.h - roll.room).max(0.0));
            self.roll = (self.roll - f32::from(d.y) / self.vp.zoom).clamp(0.0, most);
            cx.stop_propagation();
            return cx.notify();
        }
        if e.modifiers.secondary(cx) || e.modifiers.control {
            self.vp.zoom_at(self.area.get(), (f32::from(d.y) * 0.004).exp(), e.position);
        } else {
            let (mut x, mut y) = (f32::from(d.x), f32::from(d.y));
            if e.modifiers.shift && x == 0.0 {
                std::mem::swap(&mut x, &mut y);
            }
            self.vp.pan[0] -= x / self.vp.zoom;
            self.vp.pan[1] -= y / self.vp.zoom;
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn on_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.any_input_focused(window, cx) || self.present.is_some() {
            return;
        }
        let m = e.keystroke.modifiers;
        let cmd = m.secondary(cx);
        let key = e.keystroke.key.as_str();

        if key == "space" {
            self.space_pan = true;
            cx.notify();
            return;
        }
        if self.shaping.is_some() && self.points_key(e, cx) {
            return;
        }
        if key == "enter" && !cmd && let Some(id) = self.single_selected() && self.open_points(&id, cx) {
            return;
        }
        if key == "escape" {
            if self.overlay.take().is_some() {
            } else if self.ctx_menu.take().is_some() {
            } else if self.editing_text.is_some() {
                self.commit_inline_edit(cx);
            } else if self.orbit.take().is_some() {
            } else if self.pen.is_some() {
                self.finish_pen(cx);
            } else if self.tool != DesignTool::Select {
                self.tool = DesignTool::Select;
            } else {
                self.selected.clear();
            }
            cx.notify();
            return;
        }
        if cmd {
            match key {
                "a" => self.select_all(cx),
                "x" => {
                    self.copy_selection_to_clipboard(cx);
                    self.delete_selected(cx);
                }
                "c" if m.alt => self.act(CtxAction::CopyLook, cx),
                "v" if m.alt => self.act(CtxAction::PasteLook, cx),
                "b" if m.alt => self.act(CtxAction::Detach, cx),
                "z" if m.shift => self.redo_action(cx),
                "z" => self.undo_action(cx),
                "d" => self.duplicate_selected(cx),
                "c" => self.copy_selection_to_clipboard(cx),
                "v" => self.paste_from_clipboard(cx),
                "g" if m.shift => {
                    let targets = self.selected.clone();
                    let moved = self.doc.ungroup_selected(&targets);
                    if !moved.is_empty() {
                        self.selected = moved.into_iter().collect();
                        self.sync_inspector_inputs(cx);
                        self.persist();
                        cx.notify();
                    }
                }
                "g" if m.alt => {
                    let targets = self.selected.clone();
                    if let Some(f) = self.doc.frame_selection(&targets) {
                        self.selected.clear();
                        self.selected.insert(f);
                        self.sync_inspector_inputs(cx);
                        self.persist();
                        cx.notify();
                    }
                }
                "g" => {
                    let targets = self.selected.clone();
                    if let Some(g) = self.doc.group_selected(&targets) {
                        self.selected.clear();
                        self.selected.insert(g);
                        self.sync_inspector_inputs(cx);
                        self.persist();
                        cx.notify();
                    }
                }
                "r" if m.shift && m.alt => {
                    if let Some(id) = self.single_selected() && self.doc.resize_to_fit(&id) {
                        self.sync_inspector_inputs(cx);
                        self.persist();
                        cx.notify();
                    }
                }
                "backspace" | "delete" => {
                    let targets = self.selected.clone();
                    let moved = self.doc.ungroup_selected(&targets);
                    if !moved.is_empty() {
                        self.selected = moved.into_iter().collect();
                        self.sync_inspector_inputs(cx);
                        self.persist();
                        cx.notify();
                    }
                }
                "r" if m.shift => {
                    if let Some(id) = self.single_selected() {
                        self.pending_rename = Some(id);
                        cx.notify();
                    }
                }
                "k" if m.alt => {
                    let targets = self.selected.clone();
                    if let Some(cid) = self.doc.create_component_from_selected(&targets) {
                        self.selected.clear();
                        self.selected.insert(cid);
                        self.sync_inspector_inputs(cx);
                        self.persist();
                        self.pending_toast = Some(tr("Component made. Its copies follow it."));
                        cx.notify();
                    }
                }
                "m" if m.control => {
                    let targets = self.selected.clone();
                    if self.doc.toggle_mask_selected(&targets) {
                        self.persist();
                        cx.notify();
                    }
                }
                "h" if m.shift => {
                    if let Some(first) = self.selected.iter().next().cloned() {
                        let hide = self.doc.node(&first).is_some_and(|n| n.visible);
                        self.doc.push_undo();
                        for id in &self.selected {
                            if let Some(n) = self.doc.node_mut(id) {
                                n.visible = !hide;
                            }
                        }
                        self.persist();
                        cx.notify();
                    }
                }
                "l" if m.shift => {
                    if let Some(first) = self.selected.iter().next().cloned() {
                        let lock = !self.doc.node(&first).is_some_and(|n| n.locked);
                        self.doc.push_undo();
                        for id in &self.selected {
                            if let Some(n) = self.doc.node_mut(id) {
                                n.locked = lock;
                            }
                        }
                        self.persist();
                        cx.notify();
                    }
                }
                "0" => {
                    let mid = self.area.get().center();
                    self.vp.zoom_at(self.area.get(), 1.0 / self.vp.zoom, mid);
                    cx.notify();
                }
                "1" => self.fit_canvas(cx),
                "=" | "+" => self.zoom_in(cx),
                "-" => self.zoom_out(cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }

        let step = if m.shift { 8.0 } else { 1.0 };
        match key {
            "s" if m.shift && !self.selected.is_empty() => {
                let targets = self.selected.clone();
                if let Some(s) = self.doc.wrap_in_section(&targets) {
                    self.selected.clear();
                    self.selected.insert(s);
                    self.sync_inspector_inputs(cx);
                    self.persist();
                }
            }
            "2" | "@" if m.shift => self.fit_selection(cx),
            "a" if m.shift => {
                let targets = self.selected.clone();
                if let Some(fid) = self.doc.toggle_auto_layout(&targets) {
                    self.selected.clear();
                    self.selected.insert(fid);
                    self.sync_inspector_inputs(cx);
                    self.persist();
                }
            }
            "h" if m.shift => {
                let targets = self.selected.clone();
                if self.doc.flip_selected(&targets, true) {
                    self.persist();
                }
            }
            "v" if m.shift => {
                let targets = self.selected.clone();
                if self.doc.flip_selected(&targets, false) {
                    self.persist();
                }
            }
            "]" => {
                let targets = self.selected.clone();
                if self.doc.bring_to_front(&targets) {
                    self.persist();
                }
            }
            "[" => {
                let targets = self.selected.clone();
                if self.doc.send_to_back(&targets) {
                    self.persist();
                }
            }
            "v" => self.tool = DesignTool::Select,
            "h" => self.tool = DesignTool::Hand,
            "f" => self.tool = DesignTool::Frame,
            "r" if m.shift => self.rulers = !self.rulers,
            "r" => self.tool = DesignTool::Rect,
            "i" => self.tool = DesignTool::Eyedropper,
            "c" => self.tool = DesignTool::Comment,
            "o" => self.tool = DesignTool::Ellipse,
            "l" if m.shift => self.tool = DesignTool::Arrow,
            "l" => self.tool = DesignTool::Line,
            "s" => self.tool = DesignTool::Star,
            "enter" if self.pen.is_some() => self.finish_pen(cx),
            "enter" if m.shift => {
                let up: HashSet<String> = self.selected.iter().filter_map(|i| self.doc.node(i)?.parent.clone()).collect();
                if !up.is_empty() {
                    self.selected = up;
                    self.sync_inspector_inputs(cx);
                }
            }
            "enter" => {
                let inside: HashSet<String> = self.selected.iter().filter_map(|i| self.doc.node(i)).flat_map(|n| n.children.clone()).collect();
                if !inside.is_empty() {
                    self.selected = inside;
                    self.sync_inspector_inputs(cx);
                }
            }
            "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if !self.selected.is_empty() => {
                let v = key.parse::<f32>().unwrap_or(0.0) / 10.0;
                self.doc.push_undo();
                for id in &self.selected {
                    if let Some(n) = self.doc.node_mut(id) {
                        n.opacity = if v == 0.0 { 1.0 } else { v };
                    }
                }
                self.persist();
            }
            "k" => {
                self.set_ai_open(!self.ai_open, cx);
                cx.stop_propagation();
                return;
            }
            "t" => self.tool = DesignTool::Text,
            "p" => self.tool = DesignTool::Vector,
            "backspace" | "delete" => self.delete_selected(cx),
            "left" => self.nudge_selected(-step, 0.0, cx),
            "right" => self.nudge_selected(step, 0.0, cx),
            "up" => self.nudge_selected(0.0, -step, cx),
            "down" => self.nudge_selected(0.0, step, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn act(&mut self, action: CtxAction, cx: &mut Context<Self>) {
        if let Some(id) = self.selected.iter().next().cloned() {
            self.ctx_action(action, &id, cx);
        }
    }

    fn nudge_selected(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        self.doc.push_undo();
        for id in &self.selected {
            if let Some(n) = self.doc.node_mut(id) {
                n.x += dx;
                n.y += dy;
            }
        }
        self.persist();
        cx.notify();
    }
}

impl gpui::Render for DesignWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        if self.editing_text.is_some() && !self.inline_input.focus_handle(cx).is_focused(window) {
            cx.defer_in(window, |this, window, cx| {
                if !this.inline_input.focus_handle(cx).is_focused(window) {
                    this.commit_inline_edit(cx);
                }
            });
        }

        let entity = cx.entity();
        let measured = entity.clone();
        let cursor = if matches!(self.drag, Some(DragAction::Pan { .. })) {
            CursorStyle::ClosedHand
        } else if self.present.is_some() {
            if self.over_link { CursorStyle::PointingHand } else { CursorStyle::Arrow }
        } else if matches!(self.drag, Some(DragAction::Orbit { .. })) {
            CursorStyle::ClosedHand
        } else if self.space_pan || self.tool == DesignTool::Hand || self.orbit.is_some() {
            CursorStyle::OpenHand
        } else if let Some(DragAction::Resize { corner, .. }) = self.drag {
            canvas::cursor_for_corner(corner)
        } else if let Some(tool) = self.points_tool() {
            if matches!(tool, points::PointTool::Move | points::PointTool::Bend) { CursorStyle::Arrow } else { CursorStyle::Crosshair }
        } else if self.tool == DesignTool::Select {
            self.hovered_corner.map(canvas::cursor_for_corner).unwrap_or(CursorStyle::Arrow)
        } else if self.tool == DesignTool::Text {
            CursorStyle::IBeam
        } else {
            CursorStyle::Crosshair
        };

        let bg = self.doc.canvas.map(|c| c.to_hsla(1.0)).unwrap_or(t.canvas);

        let inline_editor = self.editing_text.as_ref().and_then(|id| {
            let r = self.doc.world_rect(id)?;
            let area = self.area.get();
            let sb = self.vp.world_rect_to_screen(area, r);
            let x = f32::from(sb.origin.x - area.origin.x).clamp(8.0, (f32::from(area.size.width) - 180.0).max(8.0));
            let y = f32::from(sb.origin.y - area.origin.y).clamp(8.0, (f32::from(area.size.height) - 48.0).max(8.0));
            let w = f32::from(sb.size.width).clamp(160.0, 420.0);
            Some(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .p(px(6.0))
                    .rounded(px(10.0))
                    .bg(t.menu)
                    .occlude()
                    .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                        if e.keystroke.key == "escape" {
                            this.commit_inline_edit(cx);
                            window.focus(&this.focus, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(self.inline_input.clone()),
            )
        });

        div()
            .id("design-canvas")
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(bg)
            .cursor(cursor)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(|this, e: &KeyUpEvent, _, cx| {
                if e.keystroke.key == "space" {
                    this.space_pan = false;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_canvas_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_canvas_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_canvas_right_down))
            .on_mouse_move(cx.listener(Self::on_canvas_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_canvas_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_canvas_mouse_up))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_drop(cx.listener(|this, files: &gpui::ExternalPaths, window, cx| {
                let at = this.vp.screen_to_world(this.area.get(), window.mouse_position());
                this.place_files(files.paths(), Some(at), cx);
            }))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| {
                this.vp.zoom_at(this.area.get(), 1.0 + e.delta, e.position);
                cx.notify();
            }))
            .child(
                gpui_canvas(
                    move |b, _, cx| {
                        measured.update(cx, |v, _| {
                            v.area.set(b);
                            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                            let follows = v.fitted.is_some_and(|(vp, fw, fh)| vp == v.vp && (fw != w || fh != h));
                            if (!v.placed && v.ghost.is_none() || follows) && w > 40.0 {
                                if let Some(content) = v.ghost.as_ref().unwrap_or(&v.doc).content_bounds() {
                                    v.vp.fit_rect(b, content);
                                    v.fitted = Some((v.vp, w, h));
                                }
                                v.placed = true;
                            }
                        });
                    },
                    move |b, _, window, cx| {
                        let t = *Theme::get(cx);
                        entity.clone().update(cx, |v, cx| {
                            let marquee = match &v.drag {
                                Some(DragAction::Marquee { start, current, .. }) => Some((*start, *current)),
                                _ => None,
                            };
                            let dragging: HashSet<String> = match &v.drag {
                                Some(DragAction::Move { moved: true, from, .. }) => from.iter().map(|(id, _)| id.clone()).collect(),
                                _ => HashSet::new(),
                            };
                            let state = PaintState {
                                doc: v.ghost.as_ref().filter(|_| v.drag.is_none()).unwrap_or(&v.doc),
                                vp: v.vp,
                                selected: &v.selected,
                                hovered: v.hovered.as_deref(),
                                editing_id: v.editing_text.as_deref(),
                                marquee,
                                guides: &v.guides,
                                measure: v.measure && v.drag.is_none(),
                                busy: v.busy_since.map(|t0| t0.elapsed().as_secs_f32()),
                                motion_time: v.motion_preview_since.map(|t0| t0.elapsed().as_secs_f32()).or_else(|| (v.motion_mode && v.playhead_ms > 0.0).then_some(v.playhead_ms / 1000.0)),
                                born: &v.born,
                                pen: v.pen.as_deref().and_then(|i| v.doc.node(i)?.vector.as_ref()?.points.last().copied().zip(v.doc.world_rect(i))).map(|(p, r)| [r.x + p[0], r.y + p[1]]).zip(v.pen_tip),
                                only: v.present.as_deref(),
                                hover_elapsed: v.hovered_since.elapsed().as_secs_f32(),
                                roll: v.rolled(),
                                shaping: v.shaping.is_some(),
                                dragging: &dragging,
                                drop_frame: v.drop_frame.as_deref(),
                                rulers: v.rulers,
                                overlay: v.overlay.as_deref(),
                            };
                            canvas::paint_canvas(&state, b, &t, window, cx);
                            v.paint_points(b, &t, window);
                        });
                    },
                )
                .size_full(),
            )
            .children(inline_editor)
    }
}

fn chat_links() -> std::path::PathBuf {
    DesignDocument::storage_dir().join("chats").join("links.json")
}

impl DesignTab {
    pub(crate) fn link_chat(&mut self, chat: &str, design: String) {
        self.of_chat.insert(chat.to_string(), design);
        let path = chat_links();
        if let Some(dir) = path.parent()
            && std::fs::create_dir_all(dir).is_ok()
            && let Ok(text) = serde_json::to_string(&self.of_chat)
        {
            let _ = std::fs::write(path, text);
        }
    }
}

impl VouyApp {
    pub fn open_design(&mut self, cx: &mut Context<Self>) {
        self.remember_place();
        self.finish_dictation(false, cx);
        self.menu = None;
        self.settings_open = false;
        self.ext.open = false;
        self.attention_open = false;
        self.tides.open = false;
        self.crew.open = false;
        self.glide.open = false;
        self.design.open = true;
        self.design.editing = false;
        self.design.rename = None;
        self.design.hub_delete = None;
        self.design.present_slide = None;
        self.refresh_design_hub(cx);
        if self.ext.servers.is_empty() {
            self.ext_refresh(cx);
        }
        cx.notify();
    }

    pub fn refresh_design_hub(&mut self, cx: &mut Context<Self>) {
        saver::flush();
        self.design.hub = DesignDocument::list_saved();
        self.load_hub_pics(cx);
    }

    pub(crate) fn show_design(&mut self, doc: DesignDocument, cx: &mut Context<Self>) {
        let doc_id = doc.id.clone();
        self.design.workspace.update(cx, |w, cx| {
            w.persist();
            w.load_doc(doc, cx);
        });
        self.design.chat.switch_to(&doc_id);
        self.design.picked = true;
    }

    pub fn enter_design_editor(&mut self, doc: DesignDocument, cx: &mut Context<Self>) {
        self.show_design(doc, cx);
        self.design.editing = true;
        self.design.rename = None;
        self.design.sidebar_tab = DesignSidebarTab::Layers;
        if !self.right_panel {
            self.toggle_right_panel(cx);
        }
        cx.notify();
    }

    pub fn open_saved_design(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(doc) = DesignDocument::load(id) {
            self.enter_design_editor(doc, cx);
        }
    }

    pub fn new_design(&mut self, template: model::Template, cx: &mut Context<Self>) {
        let doc = DesignDocument::from_template(template);
        let _ = doc.save_to_disk();
        self.enter_design_editor(doc, cx);
    }

    pub fn design_back_to_hub(&mut self, cx: &mut Context<Self>) {
        self.design.rename = None;
        self.design.workspace.update(cx, |w, _| w.persist());
        self.design.chat.persist();
        self.design.editing = false;
        self.design.hub_delete = None;
        self.design.present_slide = None;
        self.refresh_design_hub(cx);
        cx.notify();
    }

    pub(crate) fn show_design_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.design.toast = Some((msg.into(), Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(4050)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn start_design_present(&mut self, cx: &mut Context<Self>) {
        let slides = figma::slide_frame_ids(&self.design.workspace.read(cx).doc);
        if slides.is_empty() {
            self.show_design_toast(tr("Add a frame to present"), cx);
            return;
        }
        self.design.present_slide = Some(0);
        self.focus_present_slide(0, cx);
        cx.notify();
    }

    fn follow_design_link(&mut self, to: &str, cx: &mut Context<Self>) {
        let doc = &self.design.workspace.read(cx).doc;
        if let Some(i) = figma::slide_frame_ids(doc).iter().position(|f| doc.within(to, f)) {
            self.design.present_slide = Some(i);
            self.focus_present_slide(i, cx);
        } else if to.starts_with("https://") || to.starts_with("http://") || to.starts_with("mailto:") {
            cx.open_url(to);
        }
    }

    fn focus_present_slide(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.design.workspace.update(cx, |w, cx| {
            let slides = figma::slide_frame_ids(&w.doc);
            let Some(fid) = slides.get(idx) else { return };
            let Some(r) = w.doc.world_rect(fid) else { return };
            let area = w.area.get();
            let aw = f32::from(area.size.width).max(320.0);
            let ah = f32::from(area.size.height).max(240.0);
            let pad = 64.0;
            let room = screen_room(r.w, r.h);
            let zoom = ((aw - pad * 2.0) / r.w.max(1.0)).min((ah - pad * 2.0) / room.max(1.0)).clamp(0.1, 4.0);
            w.roll = 0.0;
            w.vp.zoom = zoom;
            w.vp.pan = [r.x + r.w * 0.5 - aw * 0.5 / zoom, r.y + room * 0.5 - ah * 0.5 / zoom];
            w.selected.clear();
            cx.notify();
        });
    }

    pub(crate) fn import_figma_url(&mut self, url: figma::FigmaUrl, into_new_doc: bool, cx: &mut Context<Self>) {
        if let Some(token) = figma::figma_api_token() {
            let label = url.kind.label();
            self.show_design_toast(format!("Fetching {label}…"), cx);
            let task = cx.background_executor().spawn(async move { figma::fetch_figma_rest(&url, &token) });
            cx.spawn(async move |this, cx| {
                let res = task.await;
                let _ = this.update(cx, |app, cx| match res {
                    Ok(doc) => {
                        let name = doc.name.clone();
                        if into_new_doc || !app.design.editing {
                            let _ = doc.save_to_disk();
                            app.enter_design_editor(doc, cx);
                        } else {
                            app.design.workspace.update(cx, |w, cx| {
                                w.doc.push_undo();
                                let ids = w.doc.merge_document(doc);
                                w.selected = ids.into_iter().collect();
                                w.fit_canvas(cx);
                                w.persist();
                                cx.notify();
                            });
                        }
                        app.show_design_toast(format!("Imported {name} from Figma"), cx);
                    }
                    Err(e) => app.show_design_toast(e, cx),
                });
            })
            .detach();
            return;
        }

        if self.figma_mcp_connected() {
            if into_new_doc || !self.design.editing {
                let mut doc = DesignDocument::empty(url.kind.label());
                doc.id = DesignDocument::fresh_id();
                let _ = doc.save_to_disk();
                self.enter_design_editor(doc, cx);
            }
            self.design.right_tab = DesignRightTab::Agent;
            if !self.right_panel {
                self.toggle_right_panel(cx);
            }
            let prompt = figma::figma_mcp_prompt_for_url(&url);
            self.submit_design_agent_prompt(prompt, cx);
            self.show_design_toast(format!("Importing {} via Figma MCP…", url.kind.label()), cx);
        } else {
            self.show_design_toast(tr("Copy the layers in Figma, then paste them here"), cx);
        }
    }

    pub(crate) fn import_design_from_clipboard(&mut self, into_new_doc: bool, cx: &mut Context<Self>) {
        if let Some(html) = figclip::clipboard() {
            if into_new_doc || !self.design.editing {
                let mut doc = DesignDocument::empty("Figma");
                doc.id = DesignDocument::fresh_id();
                self.enter_design_editor(doc, cx);
            }
            return self.design.workspace.update(cx, |w, cx| w.paste_figma(html, cx));
        }
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else {
            self.show_design_toast(tr("Copy a Figma URL, SVG, or Figma JSON first"), cx);
            return;
        };
        let Some(payload) = figma::detect_clipboard(&text) else {
            self.show_design_toast(tr("Clipboard has no Figma URL, SVG, JSON, or Design XML"), cx);
            return;
        };
        match payload {
            figma::ClipboardDesign::FigmaUrl(url) => self.import_figma_url(url, into_new_doc, cx),
            figma::ClipboardDesign::VouyNodes(raw) => {
                if into_new_doc || !self.design.editing {
                    let mut doc = DesignDocument::empty("Pasted Design");
                    doc.id = DesignDocument::fresh_id();
                    if doc.paste_nodes_json(&raw, None, 80.0, 80.0).is_ok() {
                        let _ = doc.save_to_disk();
                        self.enter_design_editor(doc, cx);
                        self.show_design_toast(tr("Imported design from clipboard"), cx);
                    }
                } else {
                    self.design.workspace.update(cx, |w, cx| {
                        if let Ok(ids) = w.doc.paste_nodes_json(&raw, None, 24.0, 24.0) {
                            w.selected = ids.into_iter().collect();
                            w.persist();
                            cx.notify();
                        }
                    });
                    self.show_design_toast(tr("Pasted nodes onto canvas"), cx);
                }
            }
            figma::ClipboardDesign::DesignXml(xml) => match export::from_xml(&xml) {
                Ok(doc) => self.apply_imported_doc(doc, into_new_doc, "Imported Design XML", cx),
                Err(e) => self.show_design_toast(e, cx),
            },
            figma::ClipboardDesign::Svg(svg) => match figma::import_svg(&svg) {
                Ok(doc) => self.apply_imported_doc(doc, into_new_doc, "Imported SVG onto canvas", cx),
                Err(e) => self.show_design_toast(e, cx),
            },
            figma::ClipboardDesign::FigmaJson(json) => match figma::import_figma_json(&json) {
                Ok(doc) => self.apply_imported_doc(doc, into_new_doc, "Imported Figma JSON", cx),
                Err(e) => self.show_design_toast(e, cx),
            },
        }
    }

    fn apply_imported_doc(&mut self, doc: DesignDocument, into_new_doc: bool, msg: &str, cx: &mut Context<Self>) {
        if into_new_doc || !self.design.editing {
            let _ = doc.save_to_disk();
            self.enter_design_editor(doc, cx);
        } else {
            self.design.workspace.update(cx, |w, cx| {
                w.doc.push_undo();
                let ids = w.doc.merge_document(doc);
                w.selected = ids.into_iter().collect();
                w.fit_canvas(cx);
                w.persist();
                cx.notify();
            });
        }
        self.show_design_toast(msg, cx);
    }

    pub fn delete_saved_design(&mut self, id: &str, cx: &mut Context<Self>) {
        DesignDocument::delete_saved(id);
        self.design.hub_delete = None;
        self.refresh_design_hub(cx);
        cx.notify();
    }

    pub fn begin_design_rename(&mut self, target: RenameTarget, current: String, window: &mut Window, cx: &mut Context<Self>) {
        self.design.rename = Some(target);
        self.design.rename_input.update(cx, |i, cx| i.set_text(current, cx));
        window.focus(&self.design.rename_input.focus_handle(cx), cx);
        cx.notify();
    }

    pub fn cancel_design_rename(&mut self, cx: &mut Context<Self>) {
        if self.design.rename.take().is_some() {
            cx.notify();
        }
    }

    pub fn commit_design_rename(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.design.rename.take() else { return };
        let name = self.design.rename_input.read(cx).text().trim().to_string();
        if !name.is_empty() {
            match target {
                RenameTarget::Title => self.design.workspace.update(cx, |w, cx| {
                    w.doc.name = name;
                    w.persist();
                    cx.notify();
                }),
                RenameTarget::Page(i) => self.design.workspace.update(cx, |w, cx| {
                    w.doc.rename_page(i, &name);
                    w.persist();
                    cx.notify();
                }),
                RenameTarget::Layer(id) | RenameTarget::OnPage(id) => self.design.workspace.update(cx, |w, cx| {
                    if let Some(n) = w.doc.node_mut(&id) {
                        n.name = name;
                    }
                    w.sync_inspector_inputs(cx);
                    w.persist();
                    cx.notify();
                }),
                RenameTarget::Hub(id) => {
                    if let Some(mut doc) = DesignDocument::load(&id) {
                        doc.name = name;
                        let _ = doc.save_to_disk();
                    }
                    self.refresh_design_hub(cx);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn design_rename_field(&self, width: Option<f32>, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        div()
            .h(px(26.0))
            .when_some(width, |d, w| d.w(px(w)))
            .when(width.is_none(), |d| d.flex_1().min_w_0())
            .px(px(10.0))
            .flex()
            .items_center()
            .rounded_full()
            .bg(t.field)
            .text_size(px(12.5))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.commit_design_rename(cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    this.cancel_design_rename(cx);
                    let f = this.design.workspace.read(cx).focus.clone();
                    window.focus(&f, cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.design.rename_input.clone())
            .into_any_element()
    }

    pub(crate) fn design_make_room(&mut self, room: f32) {
        if self.design.open && self.design.editing && self.sidebar && self.right_panel && room - self.side.width - *self.right_width_mut() < 480.0 {
            if self.design.only_right { self.right_panel = false; self.right_anim = None } else { self.sidebar = false; self.sidebar_anim = None }
        }
        self.design.only_right = self.right_panel && !self.sidebar;
        let sides = if self.sidebar { self.side.width } else { 120.0 } + if self.right_panel { *self.right_width_mut() } else { 0.0 };
        self.design.tight = room - sides < 470.0;
    }

    pub(crate) fn render_design_center(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.design.editing {
            let toast_el = self.render_design_toast(cx);
            return div()
                .relative()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .child(self.render_design_hub(cx))
                .children(toast_el)
                .into_any_element();
        }
        self.sync_design_ai(window, cx);
        if let Some(at) = self.design.workspace.update(cx, |w, _| w.points_menu.take()) {
            let rows = self.points_rows(cx);
            self.open_right_menu(at, rows, window, cx);
        }
        let (pending_url, pending_toast, pending_rename) = self.design.workspace.update(cx, |w, _| {
            (w.pending_figma_url.take(), w.pending_toast.take(), w.pending_rename.take())
        });
        if let Some(msg) = pending_toast {
            self.show_design_toast(msg, cx);
        }
        if let Some(url) = pending_url {
            self.import_figma_url(url, false, cx);
        }
        let frame = self.design.present_slide.and_then(|i| figma::slide_frame_ids(&self.design.workspace.read(cx).doc).get(i).cloned());
        let go = self.design.workspace.update(cx, |w, _| {
            if w.present != frame {
                w.present = frame;
                w.hovered = None;
            }
            w.go_to.take()
        });
        if let Some(to) = go {
            self.follow_design_link(&to, cx);
        }
        if let Some(rid) = pending_rename {
            let current = self.design.workspace.read(cx).doc.node(&rid).map(|n| n.name.clone()).unwrap_or_default();
            self.begin_design_rename(RenameTarget::Layer(rid), current, window, cx);
        }
        if let Some(id) = self.design.workspace.update(cx, |w, _| w.pending_title.take()) {
            let now = self.design.workspace.read(cx).doc.node(&id).map(|n| n.name.clone()).unwrap_or_default();
            self.begin_design_rename(RenameTarget::OnPage(id), now, window, cx);
        }
        let title_field = match &self.design.rename {
            Some(RenameTarget::OnPage(id)) => {
                let w = self.design.workspace.read(cx);
                w.doc.world_rect(id).map(|r| w.vp.world_to_screen(w.area.get(), [r.x, r.y]) - w.area.get().origin)
            }
            _ => None,
        }
        .map(|at| div().absolute().left(at.x - px(10.0)).top(at.y - px(28.0)).occlude().child(self.design_rename_field(Some(200.0), cx)));
        let (menu, ai_open, morph_seq) = {
            let ws = self.design.workspace.read(cx);
            (ws.ctx_menu.clone(), ws.ai_open, ws.ai_morph_seq)
        };
        let presenting = self.design.present_slide;
        let bottom_pill = if let Some(idx) = presenting {
            self.render_design_present_bar(idx, cx)
        } else {
            self.render_design_bottom_pill(ai_open, morph_seq, cx)
        };
        let motion_bar = if presenting.is_none() && self.design.workspace.read(cx).motion_mode {
            Some(self.render_motion_timeline(cx))
        } else {
            None
        };
        let toast_el = self.render_design_toast(cx);
        let gallery = if presenting.is_some() { None } else { self.render_design_gallery(cx) };
        let menu_el = if presenting.is_some() { None } else { menu.map(|(id, pos, seq)| self.render_design_ctx_menu(id, pos, seq, window, cx)) };
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                let Some(idx) = this.design.present_slide else { return };
                let total = figma::slide_frame_ids(&this.design.workspace.read(cx).doc).len();
                match e.keystroke.key.as_str() {
                    "escape" => {
                        this.design.present_slide = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                    "right" | "space" | "down" if total > 0 => {
                        let next = (idx + 1).min(total.saturating_sub(1));
                        this.design.present_slide = Some(next);
                        this.focus_present_slide(next, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }
                    "left" | "up" if total > 0 => {
                        let prev = idx.saturating_sub(1);
                        this.design.present_slide = Some(prev);
                        this.focus_present_slide(prev, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }
                    _ => {}
                }
            }))
            .child(self.render_design_workspace())
            .child(crate::ui::fade(true, self.design_ground(cx), 12.0, 40.0))
            .children(title_field)
            .children(gallery)
            .children(motion_bar)
            .child(bottom_pill)
            .children(toast_el)
            .children(menu_el)
            .into_any_element()
    }

    fn render_design_toast(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (msg, at) = self.design.toast.clone()?;
        if at.elapsed() > Duration::from_secs(4) {
            self.design.toast = None;
            return None;
        }
        let t = *Theme::get(cx);
        Some(
            div()
                .absolute()
                .top(px(14.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("design-toast")
                        .h(px(30.0))
                        .px(px(14.0))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(t.composer)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text)
                        .child(msg),
                )
                .into_any_element(),
        )
    }

    fn render_design_present_bar(&self, idx: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let slides = figma::slide_frame_ids(&self.design.workspace.read(cx).doc);
        let total = slides.len().max(1);
        let clamped = idx.min(total - 1);
        let slide_name = slides
            .get(clamped)
            .and_then(|id| self.design.workspace.read(cx).doc.node(id))
            .map(|n| n.name.clone())
            .unwrap_or_else(|| format!("Slide {}", clamped + 1));

        let motion_open = self.design.workspace.read(cx).motion_mode;
        div()
            .absolute()
            .bottom(px(if motion_open { 212.0 } else { 16.0 }))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("design-present-bar")
                    .h(px(40.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded_full()
                    .bg(t.composer)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .id("dp-prev")
                            .h(px(28.0))
                            .px(px(10.0))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if clamped > 0 { t.text } else { t.faint })
                            .hover(|s| s.bg(t.hover))
                            .child(tr("Prev"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let prev = clamped.saturating_sub(1);
                                this.design.present_slide = Some(prev);
                                this.focus_present_slide(prev, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.soft)
                            .child(format!("{} / {} · {}", clamped + 1, total, slide_name)),
                    )
                    .child(
                        div()
                            .id("dp-next")
                            .h(px(28.0))
                            .px(px(10.0))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if clamped + 1 < total { t.text } else { t.faint })
                            .hover(|s| s.bg(t.hover))
                            .child(tr("Next"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let next = (clamped + 1).min(total - 1);
                                this.design.present_slide = Some(next);
                                this.focus_present_slide(next, cx);
                                cx.notify();
                            })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(2.0)).bg(t.line_strong))
                    .child(crate::ui::icon_button("dp-web", "external", 14.0, cx, cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.open_in_browser(cx)))).tooltip(tip(tr("Open in the browser"))))
                    .child(
                        div()
                            .id("dp-exit")
                            .h(px(28.0))
                            .px(px(10.0))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text)
                            .hover(|s| s.bg(t.hover))
                            .child(tr("Exit"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.design.present_slide = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_motion_timeline(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let (playing, now_ms, total_ms, tracks) = {
            let ws = self.design.workspace.read(cx);
            let total = (motion::round_time(&ws.doc) * 1000.0).max(2000.0);
            let playing = ws.motion_preview_since.is_some();
            let now = match ws.motion_preview_since {
                Some(t0) => (t0.elapsed().as_secs_f32() * 1000.0) % total,
                None => ws.playhead_ms.clamp(0.0, total),
            };
            let sel = ws.single_selected();
            let mut list: Vec<(String, String, MotionPreset, u32, u32, bool)> = ws
                .doc
                .nodes
                .iter()
                .filter(|n| n.motion.preset != MotionPreset::None || sel.as_deref() == Some(n.id.as_str()))
                .take(24)
                .map(|n| (n.id.clone(), n.name.clone(), n.motion.preset, n.motion.delay_ms, n.motion.duration_ms.max(100), ws.selected.contains(&n.id)))
                .collect();
            list.sort_by_key(|(_, _, p, d, _, _)| (usize::from(*p == MotionPreset::None), *d));
            (playing, now, total, list)
        };
        let frac = (now_ms / total_ms).clamp(0.0, 1.0);
        let ticks: Vec<u32> = (0..=8).map(|i| ((total_ms * i as f32 / 8.0) / 50.0).round() as u32 * 50).collect();

        div()
            .id("design-motion-timeline")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(196.0))
            .bg(t.composer)
            .border_t_1()
            .border_color(t.line_strong.opacity(0.5))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .h(px(34.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(t.line_strong.opacity(0.35))
                    .child(
                        div()
                            .w(px(210.0))
                            .flex_none()
                            .px(px(10.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                crate::ui::icon_button("mt-play", if playing { "pause" } else { "play" }, 13.0, cx, cx.listener(|this, _, _, cx| {
                                    this.design.workspace.update(cx, |w, cx| {
                                        if w.motion_preview_since.is_some() {
                                            if let Some(t0) = w.motion_preview_since.take() {
                                                let total = (motion::round_time(&w.doc) * 1000.0).max(2000.0);
                                                w.playhead_ms = (t0.elapsed().as_secs_f32() * 1000.0) % total;
                                            }
                                        } else {
                                            w.motion_preview_since = Some(std::time::Instant::now());
                                        }
                                        cx.notify();
                                    });
                                }))
                                .size(px(24.0))
                                .rounded(px(8.0))
                                .bg(if playing { t.selected } else { t.field }),
                            )
                            .child(
                                crate::ui::icon_button("mt-reset", "refresh", 12.0, cx, cx.listener(|this, _, _, cx| {
                                    this.design.workspace.update(cx, |w, cx| {
                                        w.motion_preview_since = None;
                                        w.playhead_ms = 0.0;
                                        cx.notify();
                                    });
                                }))
                                .size(px(24.0))
                                .rounded(px(8.0)),
                            )
                            .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(format!("{} ms", now_ms.round() as u32)))
                            .child(div().text_size(px(11.0)).text_color(t.muted).child(format!("/ {}", total_ms.round() as u32))),
                    )
                    .child(
                        self.design_drag("mt-scrub".into(), cx, move |this, [x, _], _, cx| {
                            this.design.workspace.update(cx, |w, cx| {
                                w.motion_preview_since = None;
                                w.playhead_ms = (x * total_ms).clamp(0.0, total_ms);
                                cx.notify();
                            });
                        })
                        .flex_1()
                        .h_full()
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .children(ticks.into_iter().map(|ms| div().text_size(px(10.0)).text_color(t.faint).child(format!("{ms}"))))
                        .child(div().absolute().top_0().bottom_0().left(gpui::relative(frac)).w(px(2.0)).bg(t.info)),
                    ),
            )
            .child(
                div()
                    .id("mt-tracks")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .when(tracks.is_empty(), |d| {
                        d.child(
                            div()
                                .p(px(16.0))
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .text_size(px(12.0))
                                .text_color(t.muted)
                                .child(tr("Select any layer and add a motion preset to sequence it on the timeline.")),
                        )
                    })
                    .children(tracks.into_iter().map(|(id, name, preset, delay, dur, is_sel)| {
                        let start = (delay as f32 / total_ms).clamp(0.0, 0.96);
                        let width = (dur as f32 / total_ms).clamp(0.04, 1.0 - start);
                        let id_click = id.clone();
                        let id_anim = id.clone();
                        div()
                            .id(SharedString::from(format!("mt-row-{id}")))
                            .h(px(30.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .border_b_1()
                            .border_color(t.line_strong.opacity(0.2))
                            .when(is_sel, |d| d.bg(t.selected.opacity(0.45)))
                            .child(
                                div()
                                    .id(SharedString::from(format!("mt-lbl-{id}")))
                                    .w(px(210.0))
                                    .flex_none()
                                    .h_full()
                                    .px(px(10.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .cursor_pointer()
                                    .border_r_1()
                                    .border_color(t.line_strong.opacity(0.25))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let nid = id_click.clone();
                                        this.design.workspace.update(cx, |w, cx| w.select_node(nid, false, cx));
                                    }))
                                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.0)).text_color(if is_sel { t.text } else { t.soft }).child(name))
                                    .child(if preset == MotionPreset::None {
                                        div()
                                            .id(SharedString::from(format!("mt-add-{id}")))
                                            .px(px(6.0))
                                            .h(px(20.0))
                                            .flex()
                                            .items_center()
                                            .rounded_full()
                                            .bg(t.field)
                                            .hover(|s| s.bg(t.hover))
                                            .text_size(px(10.5))
                                            .text_color(t.info)
                                            .child("+ Motion")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                let nid = id_anim.clone();
                                                this.design.workspace.update(cx, |w, cx| {
                                                    w.doc.push_undo();
                                                    if let Some(n) = w.doc.node_mut(&nid) {
                                                        n.motion.preset = MotionPreset::SlideUp;
                                                        n.motion.duration_ms = 600;
                                                    }
                                                    w.persist();
                                                    cx.notify();
                                                });
                                            }))
                                            .into_any_element()
                                    } else {
                                        div().text_size(px(10.5)).text_color(t.muted).child(preset.label()).into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .h_full()
                                    .when(preset != MotionPreset::None, |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .top(px(6.0))
                                                .bottom(px(6.0))
                                                .left(gpui::relative(start))
                                                .w(gpui::relative(width))
                                                .rounded(px(6.0))
                                                .bg(if is_sel { t.info } else { t.info.opacity(0.65) })
                                                .px(px(6.0))
                                                .flex()
                                                .items_center()
                                                .child(div().truncate().text_size(px(10.0)).font_weight(FontWeight::MEDIUM).text_color(gpui::white()).child(format!("{} · {}ms", preset.label(), dur))),
                                        )
                                    })
                                    .child(div().absolute().top_0().bottom_0().left(gpui::relative(frac)).w(px(1.5)).bg(t.info.opacity(0.85))),
                            )
                    })),
            )
            .into_any_element()
    }

    fn design_ground(&self, cx: &gpui::App) -> gpui::Hsla {
        self.design.workspace.read(cx).doc.canvas.map_or(Theme::get(cx).canvas, |c| c.to_hsla(1.0))
    }

    fn render_design_bottom_pill(&mut self, ai_open: bool, morph_seq: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let reduced = crate::config::reduced_motion_enabled();
        let ease_out_cubic = |p: f32| 1.0 - (1.0 - p).powi(3);

        let inner: AnyElement = if ai_open {
            let composer_box = div()
                .id("design-morph-composer")
                .w_full()
                .max_w(px(620.0))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(self.render_composer(cx));
            if reduced || morph_seq == 0 {
                composer_box.into_any_element()
            } else {
                composer_box
                    .with_animation(
                        SharedString::from(format!("design-pill-in-{morph_seq}")),
                        Animation::new(Duration::from_millis(180)).with_easing(ease_out_cubic),
                        |el, p| el.max_w(px(360.0 + 260.0 * p)).opacity(0.65 + 0.35 * p),
                    )
                    .into_any_element()
            }
        } else if let Some(tool) = self.design.workspace.read(cx).points_tool() {
            self.render_points_bar(tool, cx)
        } else {
            let active_tool = self.design.workspace.read(cx).tool;
            let dock = div()
                .id("design-bottom-dock")
                .h(px(44.0))
                .px(px(6.0))
                .flex()
                .items_center()
                .gap(px(2.0))
                .rounded_full()
                .bg(t.composer)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(TOOLS.iter().map(|(tool_kind, ic, label, shortcut)| {
                    let tool_kind = *tool_kind;
                    let active = active_tool == tool_kind;
                    div()
                        .id(SharedString::from(format!("dtool-{ic}")))
                        .size(px(32.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(16.0))
                        .cursor_pointer()
                        .when(active, |d| d.bg(t.selected))
                        .when(!active, |d| d.hover(|s| s.bg(t.hover)))
                        .tooltip(tip(format!("{}  {shortcut}", tr(label))))
                        .child(icon(&if active { format!("{ic}-active") } else { ic.to_string() }, 18.0, if active { t.text } else { t.soft }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.design.workspace.update(cx, |w, cx| {
                                w.tool = tool_kind;
                                window.focus(&w.focus, cx);
                                cx.notify();
                            });
                        }))
                }))
                .child(self.render_design_shapes(active_tool, cx))
                .child(
                    crate::ui::icon_button("dock-effects", if self.design.gallery.is_some() { "design-effects-active" } else { "design-effects" }, 18.0, cx, cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_design_gallery(cx);
                    }))
                    .size(px(32.0))
                    .rounded(px(16.0))
                    .when(self.design.gallery.is_some(), |d| d.bg(t.selected))
                    .tooltip(tip(tr("Effects"))),
                )
                .child(
                    crate::ui::icon_button("dock-present", "design-play", 18.0, cx, cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.start_design_present(cx);
                    }))
                    .size(px(32.0))
                    .rounded(px(16.0))
                    .tooltip(tip(tr("Present"))),
                )
                .child(div().w(px(1.0)).h(px(18.0)).mx(px(4.0)).bg(t.line_strong))
                .child({
                    let motion_on = self.design.workspace.read(cx).motion_mode;
                    div()
                        .h(px(32.0))
                        .p(px(2.0))
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .rounded_full()
                        .bg(t.field)
                        .child(
                            div()
                                .id("dock-mode-design")
                                .h(px(28.0))
                                .px(px(10.0))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if !motion_on { t.text } else { t.muted })
                                .when(!motion_on, |d| d.bg(t.selected))
                                .when(motion_on, |d| d.hover(|s| s.text_color(t.text)))
                                .child(tr("Design"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.design.workspace.update(cx, |w, cx| {
                                        w.motion_mode = false;
                                        w.motion_preview_since = None;
                                        w.playhead_ms = 0.0;
                                        cx.notify();
                                    });
                                })),
                        )
                        .child(
                            div()
                                .id("dock-mode-motion")
                                .h(px(28.0))
                                .px(px(10.0))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if motion_on { t.text } else { t.muted })
                                .when(motion_on, |d| d.bg(t.selected))
                                .when(!motion_on, |d| d.hover(|s| s.text_color(t.text)))
                                .child(tr("Motion"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.design.workspace.update(cx, |w, cx| {
                                        w.motion_mode = true;
                                        cx.notify();
                                    });
                                })),
                        )
                })
                .child(div().w(px(4.0)))
                .child(
                    div()
                        .id("dock-vouy-ai")
                        .h(px(32.0))
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .rounded(px(16.0))
                        .cursor_pointer()
                        .bg(t.hover)
                        .hover(|s| s.bg(t.selected))
                        .tooltip(tip(format!("{}  K", tr("Ask Vouy"))))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(t.text).child("Vouy"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.design.workspace.update(cx, |w, cx| w.set_ai_open(true, cx));
                        })),
                );
            if reduced || morph_seq == 0 {
                dock.into_any_element()
            } else {
                dock.with_animation(
                    SharedString::from(format!("design-pill-out-{morph_seq}")),
                    Animation::new(Duration::from_millis(180)).with_easing(ease_out_cubic),
                    |el, p| el.opacity(0.65 + 0.35 * p),
                )
                .into_any_element()
            }
        };

        let motion_open = self.design.workspace.read(cx).motion_mode;
        div()
            .absolute()
            .bottom(px(if motion_open { 212.0 } else { 16.0 }))
            .left_0()
            .right_0()
            .px(px(20.0))
            .flex()
            .justify_center()
            .child(inner)
            .into_any_element()
    }

    fn render_design_shapes(&mut self, active: DesignTool, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        if SHAPES.iter().any(|s| s.0 == active) {
            self.design.shape_tool = active;
        }
        let (tool, ic, label, _) = SHAPES.into_iter().find(|s| s.0 == self.design.shape_tool).unwrap_or(SHAPES[0]);
        let on = active == tool;
        let take = |this: &mut Self, tool: DesignTool, window: &mut Window, cx: &mut Context<Self>| {
            this.design.shape_tool = tool;
            this.design.shapes_open = false;
            this.design.workspace.update(cx, |w, cx| {
                w.tool = tool;
                window.focus(&w.focus, cx);
                cx.notify();
            });
        };
        let menu = self.design.shapes_open.then(|| {
            let mut list = div().id("dock-shapes").w(px(190.0)).p(px(5.0)).rounded(px(14.0)).bg(t.menu).occlude().on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.design.shapes_open = false;
                cx.notify();
            }));
            for (i, (tool, ic, label, key)) in SHAPES.into_iter().enumerate() {
                let key = (!key.is_empty()).then(|| key.into());
                list = list.child(crate::ui::popover_row(("dshape", i), ic, tr(label), None, key, cx).h(px(30.0)).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    take(this, tool, window, cx);
                })));
            }
            list = list.child(crate::ui::popover_row("dshape-3d", "cube", tr("3D shape"), None, None, cx).h(px(30.0)).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.design.shapes_open = false;
                this.design.workspace.update(cx, |w, cx| w.add_solid(cx));
                cx.notify();
            })));
            list = list.child(crate::ui::popover_row("dshape-pic", "image", tr("Picture"), None, None, cx).h(px(30.0)).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.design.shapes_open = false;
                this.design.workspace.update(cx, |w, cx| {
                    w.selected.clear();
                    w.choose_picture(cx);
                });
                cx.notify();
            })));
            div().absolute().bottom(px(42.0)).left(px(-8.0)).child(gpui::deferred(crate::ui::appear("dock-shapes-pop", list, 4.0)).priority(2))
        });
        div()
            .relative()
            .flex()
            .items_center()
            .child(
                div()
                    .id("dtool-shape")
                    .size(px(32.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(16.0))
                    .cursor_pointer()
                    .when(on, |d| d.bg(t.selected))
                    .when(!on, |d| d.hover(|s| s.bg(t.hover)))
                    .tooltip(tip(tr(label)))
                    .child(icon(&if on { format!("{ic}-active") } else { ic.to_string() }, 18.0, if on { t.text } else { t.soft }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        take(this, tool, window, cx);
                    })),
            )
            .child(
                div()
                    .id("dtool-shapes")
                    .w(px(18.0))
                    .h(px(32.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(16.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .tooltip(tip(tr("More shapes")))
                    .child(icon("chevron-up", 11.0, t.muted))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.design.shapes_open = !this.design.shapes_open;
                        cx.stop_propagation();
                        cx.notify();
                    })),
            )
            .children(menu)
            .into_any_element()
    }

    fn render_design_ctx_menu(&self, id: String, pos: Point<Pixels>, seq: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let (locked, visible, is_auto_layout, is_mask) = {
            let ws = self.design.workspace.read(cx);
            let n = ws.doc.node(&id);
            (
                n.is_some_and(|n| n.locked),
                n.is_none_or(|n| n.visible),
                n.is_some_and(|n| n.kind == NodeKind::Frame && n.layout.mode != LayoutMode::Free),
                n.is_some_and(|n| n.is_mask),
            )
        };
        let (main, copy, look, many, holds, can_points) = {
            let ws = self.design.workspace.read(cx);
            let n = ws.doc.node(&id);
            (
                n.is_some_and(|n| n.is_component),
                ws.doc.instance_of(&id).is_some(),
                ws.look.is_some(),
                ws.selected.len() > 1,
                n.is_some_and(|n| !n.children.is_empty()),
                n.is_some_and(points::shapeable),
            )
        };
        let items: Vec<(CtxAction, String, &'static str, bool)> = vec![
            (CtxAction::EditPoints, tr("Edit points"), "↵", false),
            (CtxAction::Copy, tr("Copy"), "⌘C", false),
            (CtxAction::Paste, tr("Paste"), "⌘V", false),
            (CtxAction::CopyLook, tr("Copy look"), "⌥⌘C", false),
            (CtxAction::PasteLook, tr("Paste look"), "⌥⌘V", false),
            (CtxAction::SelectSame, tr("Select alike"), "", false),
            (CtxAction::CopySvg, tr("Copy for Figma"), "", false),
            (CtxAction::CopyPicture, tr("Copy as picture"), "", false),
            (CtxAction::BuildWithCode, tr("Build with code"), "", true),
            (CtxAction::RenameLayersAi, tr("Rename layers (AI)"), "", false),
            (CtxAction::AddMotion, tr("Add motion"), "", false),
            (CtxAction::Front, tr("Bring to front"), "]", true),
            (CtxAction::Back, tr("Send to back"), "[", false),
            (CtxAction::Group, tr("Group selection"), "⌘G", true),
            (CtxAction::FrameSelection, tr("Frame selection"), "⌥⌘G", false),
            (CtxAction::Section, tr("Wrap in section"), "⇧S", false),
            (CtxAction::FitContent, tr("Resize to fit"), "⌥⇧⌘R", false),
            (CtxAction::Ungroup, tr("Ungroup"), "⇧⌘G", false),
            (CtxAction::Rename, tr("Rename"), "⇧⌘R", false),
            (CtxAction::AutoLayout, if is_auto_layout { tr("Remove auto layout") } else { tr("Add auto layout") }, "⇧A", true),
            (CtxAction::Tidy, tr("Tidy up"), "", false),
            (CtxAction::CreateComponent, tr("Create component"), "⌥⌘K", false),
            (CtxAction::Instance, tr("Add a copy that follows it"), "", false),
            (CtxAction::GoToMain, tr("Go to component"), "", false),
            (CtxAction::Detach, tr("Let it go its own way"), "⌥⌘B", false),
            (CtxAction::ToggleMask, if is_mask { tr("Remove mask") } else { tr("Use as mask") }, "⌃⌘M", false),
            (CtxAction::Hide, if visible { tr("Hide") } else { tr("Show") }, "⇧⌘H", true),
            (CtxAction::Lock, if locked { tr("Unlock") } else { tr("Lock") }, "⇧⌘L", false),
            (CtxAction::FlipH, tr("Flip horizontal"), "⇧H", false),
            (CtxAction::FlipV, tr("Flip vertical"), "⇧V", false),
            (CtxAction::Delete, tr("Delete"), "⌫", true),
            (CtxAction::SelectAll, tr("Select all"), "⌘A", false),
            (CtxAction::ShowAll, tr("Show everything"), "⇧1", false),
            (CtxAction::Phone, tr("New phone screen"), "", true),
            (CtxAction::Desktop, tr("New desktop page"), "", false),
        ]
        .into_iter()
        .filter(|(a, ..)| {
            let ground = matches!(a, CtxAction::SelectAll | CtxAction::ShowAll | CtxAction::Phone | CtxAction::Desktop);
            if id.is_empty() { ground || *a == CtxAction::Paste } else { !ground }
        })
        .filter(|(a, ..)| match a {
            CtxAction::EditPoints => can_points && !many,
            CtxAction::PasteLook => look,
            CtxAction::Tidy => many,
            CtxAction::Ungroup => holds,
            CtxAction::FitContent => holds && !many,
            CtxAction::AutoLayout => holds || many,
            CtxAction::Group | CtxAction::FrameSelection => many || !holds,
            CtxAction::CreateComponent => !main && !copy,
            CtxAction::Instance => main,
            CtxAction::GoToMain | CtxAction::Detach => copy,
            _ => true,
        })
        .collect();
        let high = 8.0 + items.iter().map(|i| if i.3 { 33.0 } else { 26.0 }).sum::<f32>();
        let high = high.min(f32::from(window.viewport_size().height) - 24.0);
        let clamped = Self::clamp_context_pos(pos, 236.0, high, window);
        let panel = div()
            .id("design-ctx-menu")
            .w(px(236.0))
            .max_h(px(high))
            .overflow_y_scroll()
            .p(px(4.0))
            .rounded(px(12.0))
            .bg(t.menu)
            .occlude()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.design.workspace.update(cx, |w, cx| {
                    w.ctx_menu = None;
                    cx.notify();
                });
            }))
            .children(items.into_iter().enumerate().map(|(i, (action, label, shortcut, sep))| {
                let id = id.clone();
                let danger = action == CtxAction::Delete;
                div()
                    .flex()
                    .flex_col()
                    .when(sep, |d| d.mt(px(3.0)).pt(px(3.0)).border_t_1().border_color(t.line_strong.opacity(0.45)))
                    .child(
                        div()
                            .id(("ctx-item", i))
                            .h(px(26.0))
                            .px(px(10.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if danger { t.text } else { t.soft })
                            .hover(|s| s.bg(t.hover).text_color(t.text))
                            .child(div().truncate().child(label))
                            .when(!shortcut.is_empty(), |d| {
                                d.child(div().flex_none().text_size(px(11.0)).font_weight(FontWeight::NORMAL).text_color(t.faint).child(shortcut))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                match action {
                                    CtxAction::Rename => {
                                        let name = this.design.workspace.read(cx).doc.node(&id).map(|n| n.name.clone()).unwrap_or_default();
                                        this.design.workspace.update(cx, |w, cx| {
                                            w.ctx_menu = None;
                                            cx.notify();
                                        });
                                        this.begin_design_rename(RenameTarget::Layer(id.clone()), name, window, cx);
                                    }
                                    CtxAction::BuildWithCode => {
                                        this.design.workspace.update(cx, |w, cx| {
                                            w.ctx_menu = None;
                                            cx.notify();
                                        });
                                        this.design.right_tab = DesignRightTab::Agent;
                                        if !this.right_panel {
                                            this.toggle_right_panel(cx);
                                        }
                                        this.submit_design_agent_prompt(
                                            "Build clean, production React + Tailwind + Framer Motion TSX code for the currently selected node(s).".into(),
                                            cx,
                                        );
                                    }
                                    CtxAction::RenameLayersAi => {
                                        this.design.workspace.update(cx, |w, cx| {
                                            w.ctx_menu = None;
                                            cx.notify();
                                        });
                                        this.design.right_tab = DesignRightTab::Agent;
                                        if !this.right_panel {
                                            this.toggle_right_panel(cx);
                                        }
                                        this.submit_design_agent_prompt(
"Give the selected layers and what is in them clear names, such as Hero, Main button or Top bar. Change nothing else.".into(),
                                            cx,
                                        );
                                    }
                                    _ => {
                                        this.design.workspace.update(cx, |w, cx| w.ctx_action(action, &id, cx));
                                    }
                                }
                            })),
                    )
            }));

        let animated: AnyElement = if crate::config::reduced_motion_enabled() {
            panel.into_any_element()
        } else {
            let ease_out_cubic = |p: f32| 1.0 - (1.0 - p).powi(3);
            panel
                .with_animation(
                    SharedString::from(format!("design-ctx-in-{seq}")),
                    Animation::new(Duration::from_millis(140)).with_easing(ease_out_cubic),
                    |el, p| el.opacity(p).relative().top(px((1.0 - p) * -4.0)),
                )
                .into_any_element()
        };

        gpui::deferred(
            gpui::anchored()
                .position(clamped)
                .snap_to_window_with_margin(px(8.0))
                .child(animated),
        )
        .priority(2)
        .into_any_element()
    }

    fn sync_design_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.design_agent_shown() && self.design.workspace.read(cx).ai_open {
            self.design.workspace.update(cx, |w, _| w.ai_open = false);
            window.focus(&self.design.agent_input.focus_handle(cx), cx);
        }
        let open = self.design.workspace.read(cx).ai_open;
        if open && !self.design.ai_was_open {
            let f = self.design.agent_input.focus_handle(cx);
            window.focus(&f, cx);
        }
        self.design.ai_was_open = open;
        self.follow_design_work(cx);
    }

    pub(crate) fn follow_design_work(&mut self, cx: &mut Context<Self>) {
        let doc = self.design.workspace.read(cx).doc.id.clone();
        let helped = self.sessions.iter().any(|(id, s)| s.running && self.design.of_chat.get(id) == Some(&doc));
        let busy = self.design.chat.busy() || helped;
        if busy != self.design.workspace.read(cx).busy_since.is_some() {
            self.design.workspace.update(cx, |w, cx| {
                w.busy_since = busy.then(std::time::Instant::now);
                w.ghost = None;
                cx.notify();
            });
        }
    }

    pub(crate) fn design_agent_shown(&self) -> bool {
        self.design.open && self.design.editing && self.right_panel && self.design.right_tab == DesignRightTab::Agent
    }

    pub(crate) fn render_design_workspace(&self) -> AnyElement {
        self.design.workspace.clone().into_any_element()
    }

    pub(crate) fn design_topbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let ws = self.design.workspace.read(cx);
        let doc_name = ws.doc.name.clone();
        let can_undo = ws.doc.can_undo();
        let can_redo = ws.doc.can_redo();
        let zoom_pct = format!("{}%", ws.zoom_percent());

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(6.0))
            .pl(px(6.0))
            .child(if self.design.rename == Some(RenameTarget::Title) {
                self.design_rename_field(Some(220.0), cx)
            } else {
                let current = doc_name.clone();
                if self.design.tight { div().into_any_element() } else { div()
                    .id("dt-title")
                    .when(cfg!(windows), |d| d.occlude())
                    .h(px(26.0))
                    .px(px(8.0))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .truncate()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text)
                    .hover(|s| s.bg(t.hover))
                    .tooltip(tip(tr("Rename")))
                    .child(doc_name)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.begin_design_rename(RenameTarget::Title, current.clone(), window, cx);
                    }))
                    .into_any_element() }
            })
            .when(!self.design.tight, |d| d.child(pill(None, tr("Beta"), cx)))
            .child(
                title_button("dt-undo", "st-undo", 15.0, cx, cx.listener(|this, _, _, cx| {
                    this.design.workspace.update(cx, |w, cx| w.undo_action(cx));
                }))
                .when(!can_undo, |d| d.opacity(0.35))
                .tooltip(tip(tr("Undo"))),
            )
            .child(
                title_button("dt-redo", "design-redo", 15.0, cx, cx.listener(|this, _, _, cx| {
                    this.design.workspace.update(cx, |w, cx| w.redo_action(cx));
                }))
                .when(!can_redo, |d| d.opacity(0.35))
                .tooltip(tip(tr("Redo"))),
            )
            .child(div().flex_1().h_full().map(crate::ui::titlebar_space))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .when(!self.design.tight, |d| d.child(title_button("dt-zout", "minus", 13.0, cx, cx.listener(|this, _, _, cx| {
                            this.design.workspace.update(cx, |w, cx| w.zoom_out(cx));
                        }))
                        .size(px(26.0))
                        .tooltip(tip(tr("Zoom out")))))
                    .child(
                        div()
                            .id("dt-zfit")
                            .when(cfg!(windows), |d| d.occlude())
                            .h(px(26.0))
                            .px(px(8.0))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.soft)
                            .hover(|s| s.bg(t.hover).text_color(t.text))
                            .tooltip(tip(tr("Fit to screen")))
                            .child(zoom_pct)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.design.workspace.update(cx, |w, cx| w.fit_canvas(cx));
                            })),
                    )
                    .when(!self.design.tight, |d| d.child(title_button("dt-zin", "plus", 13.0, cx, cx.listener(|this, _, _, cx| {
                            this.design.workspace.update(cx, |w, cx| w.zoom_in(cx));
                        }))
                        .size(px(26.0))
                        .tooltip(tip(tr("Zoom in"))))),
            )
            .child(
                div()
                    .relative()
                    .child(
                        button("dt-export", tr("Export"), false, cx)
                            .when(cfg!(windows), |d| d.occlude())
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| {
                                this.design.export_hold = this.design.export_shut.take().is_some_and(|at| at.elapsed() < Duration::from_millis(50));
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.design.export_open = !std::mem::take(&mut this.design.export_hold);
                                cx.notify();
                            })),
                    )
                    .when(self.design.export_open, |d| d.child(div().absolute().top(px(36.0)).right_0().child(self.render_export_menu(cx)))),
            )
            .into_any_element()
    }

    pub(crate) fn submit_design_agent_prompt(&mut self, prompt: String, cx: &mut Context<Self>) {
        self.send_design_prompt(prompt, cx);
    }
}

pub(super) fn extract_design_commands(text: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("```design") {
        let after = &rest[i + "```design".len()..];
        let Some(nl) = after.find('\n') else { break };
        let body = &after[nl + 1..];
        let Some(end) = body.find("```") else { break };
        match serde_json::from_str::<Value>(body[..end].trim()) {
            Ok(Value::Array(list)) => out.extend(list),
            Ok(v @ Value::Object(_)) => out.push(v),
            _ => {}
        }
        rest = &body[end + 3..];
    }
    out
}

pub(super) fn resolve_backrefs(cmd: &mut Value, ids: &[String]) -> Result<(), String> {
    let real = |v: &mut Value| -> Result<(), String> {
        let Some(n) = v.as_str().and_then(|s| s.strip_prefix('$')).and_then(|n| n.parse::<usize>().ok()) else { return Ok(()) };
        let id = ids.get(n).filter(|i| !i.is_empty()).ok_or_else(|| format!("${n} made nothing, so this command was skipped."))?;
        *v = Value::String(id.clone());
        Ok(())
    };
    for key in ["parent", "id", "link"] {
        if let Some(v) = cmd.get_mut(key) {
            real(v)?;
        }
    }
    cmd.get_mut("ids").and_then(Value::as_array_mut).into_iter().flatten().try_for_each(real)
}
