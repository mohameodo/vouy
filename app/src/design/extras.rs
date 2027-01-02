
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::craft::{Face, text_size};
use super::model::{ColorHex, DesignDocument, DesignNode, LayoutMode, NodeKind, Rect2, VectorProps};

fn plain<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Font {
    #[default]
    Sans,
    Inter,
    Serif,
    Display,
    Script,
    Mono,
}

impl Font {
    pub const ALL: [Font; 6] = [Font::Sans, Font::Inter, Font::Serif, Font::Display, Font::Script, Font::Mono];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sans => "Sans",
            Self::Inter => "Inter",
            Self::Serif => "Serif",
            Self::Display => "Display",
            Self::Script => "Script",
            Self::Mono => "Mono",
        }
    }

    pub fn family(self) -> &'static str {
        match self {
            Self::Sans => "Geist",
            Self::Inter => "Inter",
            Self::Serif => "Instrument Serif",
            Self::Display => "Syne",
            Self::Script => "Lobster",
            Self::Mono => "Geist Mono",
        }
    }

    pub fn css(self) -> &'static str {
        match self {
            Self::Sans => "Geist, system-ui, sans-serif",
            Self::Inter => "Inter, system-ui, sans-serif",
            Self::Serif => "'Instrument Serif', Georgia, serif",
            Self::Display => "Syne, system-ui, sans-serif",
            Self::Script => "Lobster, cursive",
            Self::Mono => "'Geist Mono', ui-monospace, monospace",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.to_ascii_lowercase();
        Some(if s.contains("mono") || s.contains("code") {
            Self::Mono
        } else if s.contains("inter") && !s.contains("international") {
            Self::Inter
        } else if s.contains("sans") || s.contains("geist") {
            Self::Sans
        } else if s.contains("serif") {
            Self::Serif
        } else if s.contains("display") || s.contains("syne") {
            Self::Display
        } else if s.contains("script") || s.contains("lobster") || s.contains("cursive") {
            Self::Script
        } else {
            return None;
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pin {
    #[default]
    Start,
    End,
    Both,
    Center,
    Scale,
}

impl Pin {
    pub const ALL: [Pin; 5] = [Pin::Start, Pin::End, Pin::Both, Pin::Center, Pin::Scale];

    pub fn label(self, across: bool) -> &'static str {
        match (self, across) {
            (Self::Start, true) => "Left",
            (Self::Start, false) => "Top",
            (Self::End, true) => "Right",
            (Self::End, false) => "Bottom",
            (Self::Both, _) => "Both",
            (Self::Center, _) => "Center",
            (Self::Scale, _) => "Scale",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "start" | "left" | "top" | "min" => Self::Start,
            "end" | "right" | "bottom" | "max" => Self::End,
            "both" | "stretch" | "left_right" | "top_bottom" => Self::Both,
            "center" | "middle" => Self::Center,
            "scale" => Self::Scale,
            _ => return None,
        })
    }

    fn apply(self, at: f32, size: f32, old: f32, new: f32) -> (f32, f32) {
        let d = new - old;
        match self {
            Self::Start => (at, size),
            Self::End => (at + d, size),
            Self::Both => (at, (size + d).max(1.0)),
            Self::Center => (at + d * 0.5, size),
            Self::Scale => (at * new / old.max(1.0), (size * new / old.max(1.0)).max(1.0)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Shape {
    pub sides: u8,
    pub inner: f32,
}

impl Shape {
    pub fn points(self, w: f32, h: f32) -> Vec<[f32; 2]> {
        let (n, star) = (self.sides.clamp(3, 60) as usize, self.inner < 0.995);
        let count = if star { n * 2 } else { n };
        let raw: Vec<[f32; 2]> = (0..count)
            .map(|i| {
                let a = i as f32 / count as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let r = if star && i % 2 == 1 { self.inner.clamp(0.05, 1.0) } else { 1.0 };
                [a.cos() * r, a.sin() * r]
            })
            .collect();
        let low = |k: usize| raw.iter().map(|p| p[k]).fold(f32::INFINITY, f32::min);
        let high = |k: usize| raw.iter().map(|p| p[k]).fold(f32::NEG_INFINITY, f32::max);
        let (x0, y0, x1, y1) = (low(0), low(1), high(0), high(1));
        raw.iter().map(|p| [(p[0] - x0) / (x1 - x0) * w, (p[1] - y0) / (y1 - y0) * h]).collect()
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    text: Option<String>,
    fill: Option<ColorHex>,
    image: Option<String>,
    hidden: bool,
    w: f32,
    h: f32,
}

impl Seen {
    fn of(n: &DesignNode) -> Self {
        Self { text: n.text.as_ref().map(|t| t.content.clone()), fill: n.fill, image: n.image_src.clone(), hidden: !n.visible, w: n.w, h: n.h }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokeAlign {
    #[default]
    Inside,
    Center,
    Outside,
}

impl StrokeAlign {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "inside" | "inner" => Self::Inside,
            "center" | "middle" => Self::Center,
            "outside" | "outer" => Self::Outside,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum FillLayer {
    Solid { color: super::model::ColorHex },
    Gradient { gradient: super::model::GradientFill },
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct LayoutGrid {
    pub columns: u8,
    pub gutter: f32,
    pub margin: f32,
    pub color: super::model::ColorHex,
}

impl Default for LayoutGrid {
    fn default() -> Self {
        Self { columns: 12, gutter: 20.0, margin: 64.0, color: super::model::ColorHex::rgba(0xFF2D55, 0.12) }
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct More {
    #[serde(skip_serializing_if = "plain")]
    pub font: Font,
    #[serde(skip_serializing_if = "plain")]
    pub font_family: Option<String>,
    #[serde(skip_serializing_if = "plain")]
    pub tracking: f32,
    #[serde(skip_serializing_if = "plain")]
    pub paragraph_spacing: f32,
    #[serde(skip_serializing_if = "plain")]
    pub uppercase: bool,
    #[serde(skip_serializing_if = "plain")]
    pub underline: bool,
    #[serde(skip_serializing_if = "plain")]
    pub italic: bool,
    #[serde(skip_serializing_if = "plain")]
    pub strike: bool,
    #[serde(skip_serializing_if = "plain")]
    pub corners: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "plain")]
    pub borders: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "plain")]
    pub stroke_align: StrokeAlign,
    #[serde(skip_serializing_if = "plain")]
    pub fills: Vec<FillLayer>,
    #[serde(skip_serializing_if = "plain")]
    pub shadows: Vec<super::model::ShadowEffect>,
    #[serde(skip_serializing_if = "plain")]
    pub dash: f32,
    #[serde(skip_serializing_if = "plain")]
    pub arrow: bool,
    #[serde(skip_serializing_if = "plain")]
    pub smooth: bool,
    #[serde(skip_serializing_if = "plain")]
    pub radial: bool,
    #[serde(skip_serializing_if = "plain")]
    pub breaks: Vec<usize>,
    #[serde(skip_serializing_if = "plain")]
    pub curves: Vec<super::path::Ring>,
    #[serde(skip_serializing_if = "plain")]
    pub contain: bool,
    #[serde(skip_serializing_if = "plain")]
    pub image_zoom: f32,
    #[serde(skip_serializing_if = "plain")]
    pub image_pos: [f32; 2],
    #[serde(skip_serializing_if = "plain")]
    pub grow: bool,
    #[serde(skip_serializing_if = "plain")]
    pub absolute: bool,
    #[serde(skip_serializing_if = "plain")]
    pub min_w: f32,
    #[serde(skip_serializing_if = "plain")]
    pub max_w: f32,
    #[serde(skip_serializing_if = "plain")]
    pub min_h: f32,
    #[serde(skip_serializing_if = "plain")]
    pub max_h: f32,
    #[serde(skip_serializing_if = "plain")]
    pub wrap: bool,
    #[serde(skip_serializing_if = "plain")]
    pub grid: Option<LayoutGrid>,
    #[serde(skip_serializing_if = "plain")]
    pub pin_x: Pin,
    #[serde(skip_serializing_if = "plain")]
    pub pin_y: Pin,
    #[serde(skip_serializing_if = "plain")]
    pub fixed: bool,
    #[serde(skip_serializing_if = "plain")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "plain")]
    pub link_overlay: bool,
    #[serde(skip_serializing_if = "plain")]
    pub hover_fill: Option<super::model::ColorHex>,
    #[serde(skip_serializing_if = "plain")]
    pub shape: Option<Shape>,
    #[serde(skip_serializing_if = "plain")]
    pub form: Option<super::looks::Form>,
    #[serde(skip_serializing_if = "plain")]
    pub looks: Vec<super::looks::Look>,
    #[serde(skip_serializing_if = "plain")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "plain")]
    pub seen: Option<Box<Seen>>,
}

impl More {
    pub fn is_plain(&self) -> bool {
        plain(self)
    }

    pub fn patch(&mut self, cmd: &Value) -> Result<(), String> {
        for (key, to) in [
            ("uppercase", &mut self.uppercase),
            ("italic", &mut self.italic),
            ("underline", &mut self.underline),
            ("strike", &mut self.strike),
            ("arrow", &mut self.arrow),
            ("smooth", &mut self.smooth),
            ("contain", &mut self.contain),
            ("radial", &mut self.radial),
            ("grow", &mut self.grow),
            ("absolute", &mut self.absolute),
            ("fixed", &mut self.fixed),
            ("link_overlay", &mut self.link_overlay),
            ("wrap", &mut self.wrap),
        ] {
            if let Some(v) = cmd[key].as_bool() {
                *to = v;
            }
        }
        if let Some(s) = cmd["font"].as_str() {
            if let Some(built) = Font::parse(s) {
                self.font = built;
                self.font_family = None;
            } else if !s.trim().is_empty() {
                self.font_family = Some(s.trim().to_string());
            }
        }
        if let Some(s) = cmd["font_family"].as_str() {
            self.font_family = (!s.trim().is_empty()).then(|| s.trim().to_string());
        }
        if let Some(s) = cmd["stroke_align"].as_str()
            && let Some(a) = StrokeAlign::parse(s)
        {
            self.stroke_align = a;
        }
        if let Some(v) = cmd["paragraph_spacing"].as_f64() {
            self.paragraph_spacing = (v as f32).clamp(0.0, 200.0);
        }
        if let Some(v) = cmd["image_zoom"].as_f64() {
            self.image_zoom = (v as f32).clamp(0.5, 8.0);
        }
        if let Some(arr) = cmd["image_pos"].as_array()
            && arr.len() == 2
            && let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64())
        {
            self.image_pos = [(x as f32).clamp(-1.0, 1.0), (y as f32).clamp(-1.0, 1.0)];
        }
        for (k, to) in [("min_w", &mut self.min_w), ("max_w", &mut self.max_w), ("min_h", &mut self.min_h), ("max_h", &mut self.max_h)] {
            if let Some(v) = cmd[k].as_f64() {
                *to = (v as f32).max(0.0);
            }
        }
        if let Some(s) = cmd["hover_fill"].as_str() {
            self.hover_fill = super::model::ColorHex::parse(s);
        } else if cmd.get("hover_fill").is_some_and(Value::is_null) {
            self.hover_fill = None;
        }
        if let Some(v) = cmd["tracking"].as_f64() {
            self.tracking = (v as f32).clamp(-20.0, 100.0);
        }
        if let Some(v) = cmd["dash"].as_f64() {
            self.dash = (v as f32).clamp(0.0, 200.0);
        }
        if let Some(v) = cmd.get("corners") {
            let all: Vec<f32> = v.as_array().into_iter().flatten().filter_map(Value::as_f64).map(|v| (v as f32).max(0.0)).collect();
            self.corners = <[f32; 4]>::try_from(all).ok();
            if self.corners.is_none() && !v.is_null() {
                return Err("`corners` needs four numbers: top left, top right, bottom right, bottom left".into());
            }
        } else if cmd["radius"].is_number() {
            self.corners = None;
        }
        if let Some(v) = cmd.get("borders") {
            let all: Vec<f32> = v.as_array().into_iter().flatten().filter_map(Value::as_f64).map(|v| (v as f32).max(0.0)).collect();
            self.borders = <[f32; 4]>::try_from(all).ok();
            if self.borders.is_none() && !v.is_null() {
                return Err("`borders` needs four numbers: top, right, bottom, left".into());
            }
        }
        for (key, to) in [("pin_x", &mut self.pin_x), ("pin_y", &mut self.pin_y)] {
            if let Some(s) = cmd[key].as_str() {
                *to = Pin::parse(s).ok_or_else(|| format!("unknown {key} {s:?}: use start, end, both, center or scale"))?;
            }
        }
        if let Some(v) = cmd.get("link") {
            self.link = v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
        }
        if let Some(v) = cmd["sides"].as_u64() {
            self.shape = Some(Shape { sides: v.clamp(3, 60) as u8, inner: self.shape.map_or(1.0, |s| s.inner) });
        }
        if let (Some(v), Some(s)) = (cmd["inner"].as_f64(), self.shape.as_mut()) {
            s.inner = (v as f32).clamp(0.05, 1.0);
        }
        Ok(())
    }
}

impl DesignNode {
    pub fn corner_radii(&self) -> [f32; 4] {
        let most = self.w.min(self.h) * 0.5;
        self.more.corners.unwrap_or([self.radius; 4]).map(|r| r.clamp(0.0, most))
    }

    pub fn icon(&self) -> &'static str {
        match self.more.shape {
            _ if self.is_component || self.more.source.is_some() && self.kind == NodeKind::Frame => "cube",
            Some(s) if s.inner < 1.0 => "star",
            Some(_) => "design-triangle",
            None => self.kind.icon(),
        }
    }

    pub fn weight(&self) -> u16 {
        match self.more.font {
            Font::Sans | Font::Inter | Font::Mono => self.text.as_ref().map_or(400, |t| t.font_weight),
            _ => 400,
        }
    }

    pub fn face(&self) -> Option<Face> {
        let t = self.text.as_ref()?;
        Some(Face { font: self.more.font, size: t.font_size, weight: self.weight(), line: t.line_height, track: self.more.tracking })
    }

    pub fn words(&self) -> String {
        let s = self.text.as_ref().map(|t| t.content.as_str()).unwrap_or_default();
        if self.more.uppercase { s.to_uppercase() } else { s.to_string() }
    }

    pub fn words_height(&self) -> Option<f32> {
        Some(text_size(&self.words(), &self.face()?, Some(self.w))[1].max(4.0))
    }

    pub fn redraw_shape(&mut self) {
        if let Some(s) = self.more.shape {
            let mut points = s.points(self.w, self.h);
            for p in &mut points {
                *p = [if self.flip_x { self.w - p[0] } else { p[0] }, if self.flip_y { self.h - p[1] } else { p[1] }];
            }
            self.vector = Some(VectorProps { points, closed: true });
        }
    }
}

pub fn curve(p: &[[f32; 2]], closed: bool) -> Vec<[[f32; 2]; 3]> {
    let n = p.len();
    if n < 2 {
        return vec![];
    }
    let at = |i: isize| if closed { p[i.rem_euclid(n as isize) as usize] } else { p[i.clamp(0, n as isize - 1) as usize] };
    (0..if closed { n } else { n - 1 } as isize)
        .map(|i| {
            let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
            [[b[0] + (c[0] - a[0]) / 6.0, b[1] + (c[1] - a[1]) / 6.0], [c[0] - (d[0] - b[0]) / 6.0, c[1] - (d[1] - b[1]) / 6.0], c]
        })
        .collect()
}

pub fn rings(points: &[[f32; 2]], breaks: &[usize]) -> Vec<Vec<[f32; 2]>> {
    let mut out = vec![];
    let mut from = 0;
    for to in breaks.iter().copied().filter(|b| *b < points.len()).chain([points.len()]) {
        if to > from {
            out.push(points[from..to].to_vec());
            from = to;
        }
    }
    out
}

pub fn path_data(n: &DesignNode, f: impl Fn(f32) -> String) -> String {
    let Some(v) = &n.vector else { return String::new() };
    let mut d = String::new();
    if let Some(rings) = super::path::kept(n) {
        for ring in rings.iter().filter(|r| !r.full && !r.knots.is_empty()) {
            let [x, y] = ring.knots[0].at;
            d.push_str(&format!("M{} {} ", f(x), f(y)));
            for i in 0..ring.sides() {
                let c = ring.side(i);
                if ring.is_line(i) {
                    d.push_str(&format!("L{} {} ", f(c[3][0]), f(c[3][1])));
                } else {
                    d.push_str(&format!("C{} ", c[1..].iter().flatten().map(|v| f(*v)).collect::<Vec<_>>().join(" ")));
                }
            }
            if v.closed {
                d.push_str("Z ");
            }
        }
        return d.trim_end().to_string();
    }
    for ring in rings(&v.points, &n.more.breaks) {
        d.push_str(&format!("M{} {} ", f(ring[0][0]), f(ring[0][1])));
        if n.more.smooth && ring.len() > 2 {
            for c in curve(&ring, v.closed) {
                d.push_str(&format!("C{} ", c.iter().flatten().map(|v| f(*v)).collect::<Vec<_>>().join(" ")));
            }
        } else {
            ring[1..].iter().for_each(|p| d.push_str(&format!("L{} {} ", f(p[0]), f(p[1]))));
        }
        if v.closed {
            d.push_str("Z ");
        }
    }
    d.trim().to_string()
}

pub fn arrow_head(from: [f32; 2], to: [f32; 2], width: f32) -> Option<[[f32; 2]; 3]> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len = dx.hypot(dy);
    if len < 0.5 {
        return None;
    }
    let (ux, uy, s) = (dx / len, dy / len, 5.0 + width * 2.2);
    let wing = |k: f32| [to[0] - (ux + uy * k) * s, to[1] - (uy - ux * k) * s];
    Some([wing(0.8), to, wing(-0.8)])
}

fn snake(k: &str) -> String {
    let mut out = String::with_capacity(k.len() + 4);
    for c in k.chars() {
        match c {
            '-' => out.push('_'),
            c if c.is_ascii_uppercase() => {
                if !out.is_empty() {
                    out.push('_');
                }
                out.push(c.to_ascii_lowercase());
            }
            c => out.push(c),
        }
    }
    out
}

const FIELDS: &str = " action kind type id ids parent name x y w h children radius opacity visible locked is_component is_mask flip_x flip_y fill stroke stroke_width text font_size font_weight line_height text_align hug cross layout_mode gap padding_x padding_y rotation clip_content blur align padding image_src gradient shadow motion points closed font font_family tracking paragraph_spacing uppercase italic underline strike corners borders stroke_align fills shadows dash arrow smooth contain image_zoom image_pos grow absolute min_w max_w min_h max_h wrap grid pin_x pin_y fixed link link_overlay hover_fill sides inner radial effects solid ";

pub fn tidy_fields(cmd: &mut Value, unknown: &mut Vec<String>) {
    let Some(map) = cmd.as_object_mut() else { return };
    let old = std::mem::take(map);
    for (k, mut v) in old {
        let key = snake(&k);
        let key = match key.as_str() {
            "width" => "w",
            "height" => "h",
            "type" if !map.contains_key("kind") => "kind",
            "corner_radius" | "border_radius" | "rounded" => "radius",
            "background" | "background_color" | "color" | "fill_color" => "fill",
            "stroke_color" | "border_color" => "stroke",
            "border_width" => "stroke_width",
            "content" | "characters" if v.is_string() => "text",
            "font_family" => "font",
            "letter_spacing" => {
                if let Some(n) = v.as_f64().filter(|n| n.abs() < 1.0) {
                    v = serde_json::json!(n * 100.0);
                }
                "tracking"
            }
            "src" | "image" | "image_url" if v.is_string() => "image_src",
            "parent_id" => "parent",
            "spacing" | "item_spacing" => "gap",
            "layout" | "direction" | "flex_direction" if v.is_string() => "layout_mode",
            "justify_content" | "justify" => "align",
            "align_items" => "cross",
            "rotate" | "angle" => "rotation",
            "clip" | "clips_content" => "clip_content",
            "href" | "url" => "link",
            "sticky" | "scroll_fixed" if v.is_boolean() => "fixed",
            other => other,
        }
        .to_string();
        if !FIELDS.contains(&format!(" {key} ")) && !unknown.contains(&k) {
            unknown.push(k);
        }
        map.entry(key).or_insert(v);
    }
    for child in cmd["children"].as_array_mut().into_iter().flatten() {
        tidy_fields(child, unknown);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slot {
    Fill,
    Stroke,
    From,
    To,
}

impl DesignDocument {
    pub fn within(&self, id: &str, of: &str) -> bool {
        let mut cur = Some(id.to_string());
        for _ in 0..64 {
            match cur {
                Some(c) if c == of => return true,
                Some(c) => cur = self.node(&c).and_then(|n| n.parent.clone()),
                None => return false,
            }
        }
        false
    }

    pub fn after_resize(&mut self, id: &str, old: [f32; 2]) {
        self.carry_size(id, old, 0);
    }

    fn carry_size(&mut self, id: &str, [ow, oh]: [f32; 2], depth: usize) {
        let Some(n) = self.node(id).cloned() else { return };
        if depth > 32 || ((n.w - ow).abs() < 0.01 && (n.h - oh).abs() < 0.01) {
            return;
        }
        match n.kind {
            NodeKind::Vector => {
                if let Some(n) = self.node_mut(id) {
                    if n.more.shape.is_some() {
                        n.redraw_shape();
                    } else if let Some(v) = &mut n.vector {
                        let (kx, ky) = (n.w / ow.max(1.0), n.h / oh.max(1.0));
                        v.points.iter_mut().for_each(|p| *p = [p[0] * kx, p[1] * ky]);
                    }
                }
            }
            NodeKind::Text if (n.w - ow).abs() > 0.01 => {
                if let Some(h) = n.words_height()
                    && let Some(n) = self.node_mut(id)
                {
                    n.h = h;
                }
            }
            NodeKind::Frame if n.layout.mode == LayoutMode::Free => {
                for c in &n.children {
                    let Some(k) = self.node(c) else { continue };
                    let (x, w) = k.more.pin_x.apply(k.x, k.w, ow, n.w);
                    let (y, h) = k.more.pin_y.apply(k.y, k.h, oh, n.h);
                    let before = [k.w, k.h];
                    if (x, y, w, h) == (k.x, k.y, k.w, k.h) {
                        continue;
                    }
                    if let Some(k) = self.node_mut(c) {
                        (k.x, k.y, k.w, k.h) = (x, y, w, h);
                    }
                    self.carry_size(c, before, depth + 1);
                }
            }
            NodeKind::Frame => self.lay_in(id, depth + 1, [true; 2]),
            _ => {}
        }
    }

    pub fn move_into(&mut self, id: &str, parent: Option<&str>, index: Option<usize>) -> bool {
        if parent.is_some_and(|p| self.within(p, id) || self.node(p).is_none_or(|n| n.kind != NodeKind::Frame)) {
            return false;
        }
        let Some(r) = self.world_rect(id) else { return false };
        let old = self.node(id).and_then(|n| n.parent.clone());
        let o = self.world_origin(parent);
        match old.as_deref().and_then(|p| self.node_mut(p)) {
            Some(p) => p.children.retain(|c| c != id),
            None => self.root_ids.retain(|c| c != id),
        }
        if let Some(n) = self.node_mut(id) {
            n.parent = parent.map(str::to_string);
            (n.x, n.y) = (r.x - o[0], r.y - o[1]);
        }
        let list = match parent.and_then(|p| self.node_mut(p)) {
            Some(p) => &mut p.children,
            None => &mut self.root_ids,
        };
        list.insert(index.unwrap_or(list.len()).min(list.len()), id.to_string());
        for p in old.iter().map(String::as_str).chain(parent) {
            self.apply_auto_layout(p);
        }
        true
    }

    pub fn slot_at(&self, parent: &str, moving: &str, at: [f32; 2]) -> Option<usize> {
        let p = self.node(parent).filter(|p| p.layout.mode != LayoutMode::Free)?;
        let row = p.layout.mode == LayoutMode::Horizontal;
        let rest: Vec<Rect2> = p.children.iter().filter(|c| *c != moving).filter_map(|c| self.world_rect(c)).collect();
        Some(rest.iter().filter(|r| {
            let c = r.center();
            if row && p.more.wrap { r.bottom() < at[1] || (r.y <= at[1] && c[0] < at[0]) } else if row { c[0] < at[0] } else { c[1] < at[1] }
        }).count())
    }

    fn rects_of(&self, ids: &HashSet<String>) -> Vec<(String, Rect2)> {
        self.selection_roots(ids).into_iter().filter_map(|id| self.world_rect(&id).map(|r| (id, r))).collect()
    }

    fn shift(&mut self, id: &str, dx: f32, dy: f32) {
        if let Some(n) = self.node_mut(id) {
            n.x += dx;
            n.y += dy;
        }
    }

    pub fn distribute(&mut self, ids: &HashSet<String>, across: bool) -> bool {
        let mut all = self.rects_of(ids);
        if all.len() < 3 {
            return false;
        }
        let (at, len) = (|r: &Rect2| if across { r.x } else { r.y }, |r: &Rect2| if across { r.w } else { r.h });
        all.sort_by(|a, b| at(&a.1).total_cmp(&at(&b.1)));
        self.push_undo();
        let first = at(&all[0].1);
        let end = all.iter().map(|(_, r)| at(r) + len(r)).fold(f32::NEG_INFINITY, f32::max);
        let gap = (end - first - all.iter().map(|(_, r)| len(r)).sum::<f32>()) / (all.len() - 1) as f32;
        let mut cursor = first;
        for (id, r) in &all {
            let d = cursor - at(r);
            if across { self.shift(id, d, 0.0) } else { self.shift(id, 0.0, d) }
            cursor += len(r) + gap;
        }
        true
    }

    pub fn tidy(&mut self, ids: &HashSet<String>, gap: f32) -> bool {
        let mut all = self.rects_of(ids);
        if all.len() < 2 {
            return false;
        }
        all.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        let mut rows: Vec<Vec<(String, Rect2)>> = vec![];
        for (id, r) in all {
            match rows.last_mut().filter(|row| {
                let f = row[0].1;
                f.bottom().min(r.bottom()) - f.y.max(r.y) > f.h.min(r.h) * 0.5
            }) {
                Some(row) => row.push((id, r)),
                None => rows.push(vec![(id, r)]),
            }
        }
        rows.iter_mut().for_each(|row| row.sort_by(|a, b| a.1.x.total_cmp(&b.1.x)));
        let wide: Vec<f32> = (0..rows.iter().map(Vec::len).max().unwrap_or(0)).map(|i| rows.iter().filter_map(|r| r.get(i)).map(|(_, r)| r.w).fold(0.0, f32::max)).collect();
        let left = rows.iter().flatten().map(|(_, r)| r.x).fold(f32::INFINITY, f32::min);
        let mut y = rows[0].iter().map(|(_, r)| r.y).fold(f32::INFINITY, f32::min);
        self.push_undo();
        for row in &rows {
            let mut x = left;
            for (i, (id, r)) in row.iter().enumerate() {
                self.shift(id, x - r.x, y - r.y);
                x += wide[i] + gap;
            }
            y += row.iter().map(|(_, r)| r.h).fold(0.0, f32::max) + gap;
        }
        true
    }

    pub fn uses_of(&self, rgb: u32) -> Vec<(String, Slot)> {
        let is = |c: Option<ColorHex>| c.is_some_and(|c| c.rgb == rgb);
        let mut out = vec![];
        for n in &self.nodes {
            for (slot, c) in [(Slot::Fill, n.fill), (Slot::Stroke, n.stroke.map(|s| s.color)), (Slot::From, n.gradient.map(|g| g.from)), (Slot::To, n.gradient.map(|g| g.to))] {
                if is(c) {
                    out.push((n.id.clone(), slot));
                }
            }
        }
        out
    }

    pub fn paint_uses(&mut self, uses: &[(String, Slot)], rgb: u32) {
        for (id, slot) in uses {
            let Some(n) = self.node_mut(id) else { continue };
            let to = match slot {
                Slot::Fill => n.fill.as_mut(),
                Slot::Stroke => n.stroke.as_mut().map(|s| &mut s.color),
                Slot::From => n.gradient.as_mut().map(|g| &mut g.from),
                Slot::To => n.gradient.as_mut().map(|g| &mut g.to),
            };
            if let Some(c) = to {
                c.rgb = rgb;
            }
        }
    }


    pub fn create_instance(&mut self, main: &str, parent: Option<&str>, at: Option<[f32; 2]>) -> Option<String> {
        let m = self.node(main).filter(|n| n.is_component)?.clone();
        if parent.is_some_and(|p| self.within(p, main)) {
            return None;
        }
        let r = self.world_rect(main)?;
        self.push_undo();
        let id = self.clone_subtree(main, Some(parent.map(str::to_string)), 0.0, 0.0)?;
        self.follow(&id, main);
        let [x, y] = at.unwrap_or([r.right() + 40.0, r.y]);
        if let Some(n) = self.node_mut(&id) {
            n.is_component = false;
            n.name = m.name;
            (n.x, n.y) = (x, y);
        }
        if let Some(p) = parent {
            self.apply_auto_layout(p);
        }
        Some(id)
    }

    fn follow(&mut self, copy: &str, main: &str) {
        let Some(m) = self.node(main).cloned() else { return };
        let Some(n) = self.node_mut(copy) else { return };
        n.more.source = Some(main.to_string());
        n.more.seen = Some(Box::new(Seen::of(&m)));
        let kids = n.children.clone();
        for (c, k) in kids.iter().zip(&m.children) {
            self.follow(c, k);
        }
    }

    pub fn instance_of(&self, id: &str) -> Option<(String, String)> {
        let mut cur = id.to_string();
        for _ in 0..64 {
            let n = self.node(&cur)?;
            if let Some(m) = n.more.source.as_ref().filter(|m| self.node(m).is_some_and(|m| m.is_component)) {
                return Some((cur.clone(), m.clone()));
            }
            cur = n.parent.clone()?;
        }
        None
    }

    pub fn detach(&mut self, id: &str) -> bool {
        let Some((top, _)) = self.instance_of(id) else { return false };
        self.push_undo();
        let mut todo = vec![top];
        while let Some(id) = todo.pop() {
            if let Some(n) = self.node_mut(&id) {
                (n.more.source, n.more.seen) = (None, None);
                todo.extend(n.children.iter().cloned());
            }
        }
        true
    }

    pub fn sync_instances(&mut self) {
        let all: Vec<(String, String)> = self
            .nodes
            .iter()
            .filter_map(|n| Some((n.id.clone(), n.more.source.clone()?)))
            .filter(|(i, m)| self.node(m).is_some_and(|m| m.is_component) && !self.within(i, m) && !self.within(m, i))
            .collect();
        for _ in 0..if all.len() > 1 { 2 } else { 1 } {
            for (copy, main) in &all {
                if self.node(copy).is_some() && self.sync_layer(copy, main, true, 0) {
                    self.apply_auto_layout(copy);
                }
            }
        }
    }

    fn sync_layer(&mut self, copy: &str, main: &str, top: bool, depth: usize) -> bool {
        let (Some(m), Some(c)) = (self.node(main).cloned(), self.node(copy).cloned()) else { return false };
        if depth > 32 {
            return false;
        }
        let mut want = DesignNode { id: c.id.clone(), parent: c.parent.clone(), is_component: false, ..m.clone() };
        want.more.source = c.more.source.clone();
        want.more.seen = Some(Box::new(Seen::of(&m)));
        want.more.link = c.more.link.clone().or(m.more.link.clone());
        if top {
            (want.x, want.y, want.name, want.visible, want.locked, want.rotation) = (c.x, c.y, c.name.clone(), c.visible, c.locked, c.rotation);
            (want.more.pin_x, want.more.pin_y, want.more.grow) = (c.more.pin_x, c.more.pin_y, c.more.grow);
        }
        if let Some(seen) = &c.more.seen {
            if c.fill != seen.fill {
                want.fill = c.fill;
            }
            if !c.visible != seen.hidden {
                want.visible = c.visible;
            }
            if c.image_src != seen.image {
                want.image_src = c.image_src.clone();
            }
            if let (Some(ours), Some(t)) = (c.text.as_ref().filter(|t| Some(&t.content) != seen.text.as_ref()), want.text.as_mut()) {
                t.content = ours.content.clone();
                let natural = |n: &DesignNode| n.face().map(|f| text_size(&n.words(), &f, None)[0]);
                if natural(&m).is_some_and(|w| (w - m.w).abs() < 2.0)
                    && let Some(w) = natural(&want)
                {
                    want.w = w;
                }
                want.h = want.words_height().unwrap_or(want.h);
            }
            if top && !m.layout.hug && ((c.w - seen.w).abs() > 0.01 || (c.h - seen.h).abs() > 0.01) {
                (want.w, want.h) = (c.w, c.h);
            }
        }
        let mut pairs = vec![];
        for k in &m.children {
            let have = c.children.iter().find(|i| self.node(i).is_some_and(|n| n.more.source.as_deref() == Some(k)));
            let id = match have {
                Some(i) => i.clone(),
                None => {
                    let Some(new) = self.clone_subtree(k, Some(Some(copy.to_string())), 0.0, 0.0) else { continue };
                    self.follow(&new, k);
                    new
                }
            };
            pairs.push((id, k.clone()));
        }
        want.children = pairs.iter().map(|(i, _)| i.clone()).collect();
        for gone in c.children.iter().filter(|i| !want.children.contains(i)) {
            self.drop_subtree(gone);
        }
        let mut changed = self.node(copy) != Some(&want);
        if changed && let Some(n) = self.node_mut(copy) {
            *n = want;
        }
        for (i, k) in &pairs {
            changed |= self.sync_layer(i, k, false, depth + 1);
        }
        if top && changed && let Some(n) = self.node(copy).filter(|n| (n.w - m.w).abs() > 0.01 || (n.h - m.h).abs() > 0.01) {
            let _ = n;
            self.after_resize(copy, [m.w, m.h]);
        }
        changed
    }

    fn drop_subtree(&mut self, id: &str) {
        let mut all = vec![];
        self.collect_subtree(id, &mut all, 0);
        let gone: HashSet<String> = all.into_iter().map(|n| n.id).collect();
        self.nodes.retain(|n| !gone.contains(&n.id));
        self.root_ids.retain(|i| !gone.contains(i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(d: &mut DesignDocument, c: Value) -> Value {
        d.apply_agent_command(&c).unwrap_or_else(|e| panic!("{c}: {e}"))
    }

    fn make(d: &mut DesignDocument, c: Value) -> String {
        run(d, c)["id"].as_str().unwrap().to_string()
    }

    fn set(all: &[&str]) -> HashSet<String> {
        all.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn copies_follow_their_component_and_keep_what_was_changed_on_them() {
        let mut d = DesignDocument::empty("t");
        let main = make(&mut d, json!({"action":"create","kind":"frame","layout_mode":"horizontal","padding":[10,20],"hug":true,"fill":"#111111","children":[{"kind":"text","text":"Buy","font_size":16,"fill":"#FFFFFF"}]}));
        run(&mut d, json!({"action":"create_component","id":main}));
        let copy = make(&mut d, json!({"action":"instance","id":main,"x":400,"y":0}));
        let word = d.node(&copy).unwrap().children[0].clone();
        run(&mut d, json!({"action":"update","id":word,"text":"Book a table for two"}));
        d.sync_instances();
        let wide = d.node(&copy).unwrap().w;
        assert!(wide > d.node(&main).unwrap().w + 40.0, "the copy grows with its own words");

        run(&mut d, json!({"action":"update","id":main,"fill":"#2255FF","radius":9}));
        run(&mut d, json!({"action":"create","kind":"rect","parent":main,"w":8,"h":8}));
        d.sync_instances();
        let c = d.node(&copy).unwrap().clone();
        assert_eq!((c.fill.unwrap().rgb, c.radius, c.children.len()), (0x2255FF, 9.0, 2));
        assert_eq!((c.x, c.y), (400.0, 0.0));
        assert_eq!(d.node(&word).unwrap().text.as_ref().unwrap().content, "Book a table for two");

        let (rev, size) = (d.nodes.clone(), d.nodes.len());
        d.sync_instances();
        assert_eq!(d.nodes.len(), size);
        assert!(d.nodes == rev, "nothing moves when nothing changed");

        let gone = d.node(&main).unwrap().children[1].clone();
        run(&mut d, json!({"action":"delete","id":gone}));
        d.sync_instances();
        assert_eq!(d.node(&copy).unwrap().children.len(), 1);

        run(&mut d, json!({"action":"detach","id":word}));
        run(&mut d, json!({"action":"update","id":main,"fill":"#000000"}));
        d.sync_instances();
        assert_eq!(d.node(&copy).unwrap().fill.unwrap().rgb, 0x2255FF);
    }

    #[test]
    fn a_component_cannot_hold_its_own_copy() {
        let mut d = DesignDocument::empty("t");
        let main = make(&mut d, json!({"action":"create","kind":"frame","w":100,"h":100,"is_component":true}));
        assert!(d.apply_agent_command(&json!({"action":"instance","id":main,"parent":main})).is_err());
        let copy = make(&mut d, json!({"action":"instance","id":main}));
        assert!(d.move_into(&copy, Some(&main), None));
        d.sync_instances();
        assert!(d.nodes.len() < 10);
    }

    #[test]
    fn pins_hold_when_a_frame_changes_size() {
        let mut d = DesignDocument::empty("t");
        let f = make(&mut d, json!({"action":"create","kind":"frame","w":400,"h":200,"children":[
            {"kind":"rect","x":20,"y":20,"w":360,"h":40,"pin_x":"both"},
            {"kind":"rect","x":340,"y":140,"w":40,"h":40,"pin_x":"end","pin_y":"end"},
            {"kind":"polygon","x":100,"y":50,"w":100,"h":50,"pin_x":"scale","pin_y":"center"}]}));
        run(&mut d, json!({"action":"update","id":f,"w":800,"h":300}));
        let k: Vec<DesignNode> = d.node(&f).unwrap().children.iter().map(|c| d.node(c).unwrap().clone()).collect();
        assert_eq!((k[0].x, k[0].w), (20.0, 760.0));
        assert_eq!((k[1].x, k[1].y), (740.0, 240.0));
        assert_eq!((k[2].x, k[2].w, k[2].y), (200.0, 200.0, 100.0));
        let far = k[2].vector.as_ref().unwrap().points.iter().map(|p| p[0]).fold(0.0, f32::max);
        assert!((far - 200.0).abs() < 0.1, "the curve follows its box");
    }

    #[test]
    fn rows_fill_and_wrap() {
        let mut d = DesignDocument::empty("t");
        let f = make(&mut d, json!({"action":"create","kind":"frame","layout_mode":"horizontal","w":500,"h":100,"padding":10,"gap":10,"cross":"stretch","children":[
            {"kind":"rect","w":100,"h":20}, {"kind":"rect","w":5,"h":20,"grow":true}, {"kind":"text","text":"Some words that need more than one line here","font_size":16,"w":5,"grow":true}]}));
        let k = d.node(&f).unwrap().children.clone();
        assert_eq!(d.node(&k[1]).unwrap().w, 180.0);
        assert_eq!(d.node(&k[1]).unwrap().h, 80.0);
        assert_eq!(d.node(&k[2]).unwrap().x, 310.0);

        let w = make(&mut d, json!({"action":"create","kind":"frame","layout_mode":"horizontal","wrap":true,"w":230,"h":50,"padding":10,"gap":10,"children":
            (0..5).map(|_| json!({"kind":"rect","w":100,"h":30})).collect::<Vec<_>>()}));
        let at: Vec<(f32, f32)> = d.node(&w).unwrap().children.iter().map(|c| d.node(c).map(|n| (n.x, n.y)).unwrap()).collect();
        assert_eq!(at, [(10.0, 10.0), (120.0, 10.0), (10.0, 50.0), (120.0, 50.0), (10.0, 90.0)]);
        assert_eq!(d.node(&w).unwrap().h, 130.0);
    }

    #[test]
    fn nested_frames_that_fit_and_stretch_settle() {
        let mut d = DesignDocument::empty("t");
        let mut inner = json!({"kind":"text","text":"Deep","font_size":14});
        for _ in 0..12 {
            inner = json!({"kind":"frame","layout_mode":"vertical","hug":true,"cross":"stretch","padding":4,"children":[inner.clone(), {"kind":"rect","w":30,"h":10}]});
        }
        inner["action"] = json!("create");
        let began = std::time::Instant::now();
        let id = make(&mut d, inner);
        assert!(began.elapsed().as_secs() < 2);
        let before = d.nodes.clone();
        d.apply_auto_layout(&id);
        assert!(d.nodes == before);
    }

    #[test]
    fn layers_spread_tidy_move_and_change_color() {
        let mut d = DesignDocument::empty("t");
        let r: Vec<String> = [0.0, 30.0, 300.0].iter().map(|x| make(&mut d, json!({"action":"create","kind":"rect","x":x,"y":x / 20.0,"w":50,"h":50,"fill":"#AA0000"}))).collect();
        let ids = set(&[&r[0], &r[1], &r[2]]);
        assert!(d.distribute(&ids, true));
        assert_eq!(d.node(&r[1]).unwrap().x, 150.0);
        assert!(d.tidy(&ids, 20.0));
        assert_eq!(r.iter().map(|i| d.node(i).map(|n| (n.x, n.y)).unwrap()).collect::<Vec<_>>(), [(0.0, 0.0), (70.0, 0.0), (140.0, 0.0)]);

        run(&mut d, json!({"action":"recolor","from":"#AA0000","to":"#00AA00"}));
        assert!(r.iter().all(|i| d.node(i).unwrap().fill.unwrap().rgb == 0x00AA00));

        let f = make(&mut d, json!({"action":"create","kind":"frame","x":100,"y":100,"w":200,"h":200}));
        run(&mut d, json!({"action":"move","id":r[0],"parent":f}));
        assert_eq!((d.node(&r[0]).unwrap().x, d.world_rect(&r[0]).unwrap().x), (-100.0, 0.0));
        assert!(d.apply_agent_command(&json!({"action":"move","id":f,"parent":f})).is_err());

        let many = run(&mut d, json!({"action":"duplicate","id":r[1],"count":3,"dx":60,"dy":0}));
        let many: Vec<&str> = many["ids"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(many.iter().map(|i| d.node(i).unwrap().x).collect::<Vec<_>>(), [130.0, 190.0, 250.0]);
    }

    #[test]
    fn names_from_other_tools_are_understood_and_wrong_ones_are_named() {
        let mut d = DesignDocument::empty("t");
        let out = run(&mut d, json!({"action":"create","type":"text","content":"Hi","fontSize":30,"fontFamily":"Instrument Serif","letterSpacing":-0.02,"color":"rgb(255, 0, 0)","sparkle":1}));
        let n = d.node(out["id"].as_str().unwrap()).unwrap();
        assert_eq!((n.text.as_ref().unwrap().font_size, n.more.font, n.fill.unwrap().rgb), (30.0, Font::Serif, 0xFF0000));
        assert!((n.more.tracking + 2.0).abs() < 0.01);
        assert_eq!(out["ignored"], json!(["sparkle"]));
        let id = n.id.clone();
        assert!(d.apply_agent_command(&json!({"action":"update","id":id,"fill":"reddish"})).unwrap_err().contains("reddish"));
        assert_eq!(d.node(&id).unwrap().fill.unwrap().rgb, 0xFF0000, "a wrong color changes nothing");
    }

    #[test]
    fn extras_survive_saving_and_xml() {
        let mut d = DesignDocument::empty("t");
        make(&mut d, json!({"action":"create","kind":"star","w":80,"h":80,"corners":[1,2,3,4],"dash":4,"link":"https://example.com","pin_x":"both"}));
        let text = serde_json::to_string(&d).unwrap();
        let back: DesignDocument = serde_json::from_str(&text).unwrap();
        assert_eq!(back.nodes[0].more, d.nodes[0].more);
        let xml = super::super::export::from_xml(&super::super::export::to_xml(&d, None)).unwrap();
        assert_eq!(xml.nodes[0].more, d.nodes[0].more);
    }
}
