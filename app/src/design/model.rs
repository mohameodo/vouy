
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::craft::text_size;
use super::extras::{More, Shape};
use gpui::{Hsla, Rgba};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const MAX_HISTORY: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Frame,
    Rect,
    Ellipse,
    Text,
    Vector,
    Line,
    Image,
}

impl NodeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Frame => "Frame",
            Self::Rect => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Text => "Text",
            Self::Vector => "Vector",
            Self::Line => "Line",
            Self::Image => "Image",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Frame => "design-frame",
            Self::Rect => "st-box",
            Self::Ellipse => "st-ellipse",
            Self::Text => "st-text",
            Self::Vector => "design-pen",
            Self::Line => "minus",
            Self::Image => "image",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Frame => "frame",
            Self::Rect => "rect",
            Self::Ellipse => "ellipse",
            Self::Text => "text",
            Self::Vector => "vector",
            Self::Line => "line",
            Self::Image => "image",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "frame" => Self::Frame,
            "rect" | "rectangle" => Self::Rect,
            "ellipse" | "circle" => Self::Ellipse,
            "text" => Self::Text,
            "vector" | "path" => Self::Vector,
            "line" => Self::Line,
            "image" | "img" => Self::Image,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ColorHex {
    pub rgb: u32,
    pub a: f32,
}

impl ColorHex {
    pub const fn rgb(rgb: u32) -> Self {
        Self { rgb: rgb & 0x00ff_ffff, a: 1.0 }
    }

    pub const fn rgba(rgb: u32, a: f32) -> Self {
        Self { rgb: rgb & 0x00ff_ffff, a }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim();
        match s.to_ascii_lowercase().as_str() {
            "white" => return Some(Self::rgb(0xFFFFFF)),
            "black" => return Some(Self::rgb(0)),
            _ => {}
        }
        if let Some(inner) = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb(")).and_then(|s| s.strip_suffix(')')) {
            let v: Vec<f32> = inner.split([',', ' ', '/']).filter(|p| !p.is_empty()).map(|p| match p.strip_suffix('%') {
                Some(p) => p.parse::<f32>().map(|v| v / 100.0),
                None => p.parse(),
            }).collect::<Result<_, _>>().ok()?;
            let byte = |v: f32| v.clamp(0.0, 255.0).round() as u32;
            return match v[..] {
                [r, g, b] => Some(Self::rgb(byte(r) << 16 | byte(g) << 8 | byte(b))),
                [r, g, b, a] => Some(Self::rgba(byte(r) << 16 | byte(g) << 8 | byte(b), a.clamp(0.0, 1.0))),
                _ => None,
            };
        }
        let s = s.trim_start_matches('#');
        if !s.is_ascii() {
            return None;
        }
        match s.len() {
            3 => {
                let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
                Some(Self::rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32))
            }
            6 => {
                let rgb = u32::from_str_radix(s, 16).ok()?;
                Some(Self::rgb(rgb))
            }
            8 => {
                let rgb = u32::from_str_radix(&s[0..6], 16).ok()?;
                let a = u8::from_str_radix(&s[6..8], 16).ok()? as f32 / 255.0;
                Some(Self::rgba(rgb, a))
            }
            _ => None,
        }
    }

    pub fn to_hex(self) -> String {
        if self.a >= 0.995 {
            format!("#{:06X}", self.rgb & 0x00ff_ffff)
        } else {
            let a = (self.a.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!("#{:06X}{:02X}", self.rgb & 0x00ff_ffff, a)
        }
    }

    pub fn r(self) -> u8 {
        ((self.rgb >> 16) & 0xff) as u8
    }

    pub fn g(self) -> u8 {
        ((self.rgb >> 8) & 0xff) as u8
    }

    pub fn b(self) -> u8 {
        (self.rgb & 0xff) as u8
    }

    pub fn to_hsl(self) -> [f32; 3] {
        let (r, g, b) = (self.r() as f32 / 255.0, self.g() as f32 / 255.0, self.b() as f32 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) * 0.5;
        let d = max - min;
        if d < 1e-6 {
            return [0.0, 0.0, l];
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        } * 60.0;
        [h, s.clamp(0.0, 1.0), l]
    }

    pub fn from_hsl(h: f32, s: f32, l: f32) -> Self {
        let h = h.rem_euclid(360.0);
        let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = l - c * 0.5;
        let (r, g, b) = match (h / 60.0) as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let q = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u32;
        Self::rgb((q(r) << 16) | (q(g) << 8) | q(b))
    }

    pub fn css(self, alpha_mul: f32) -> String {
        let a = (self.a * alpha_mul).clamp(0.0, 1.0);
        if a >= 0.995 {
            format!("#{:06X}", self.rgb & 0x00ff_ffff)
        } else {
            let a = (a * 1000.0).round() / 1000.0;
            format!("rgba({},{},{},{})", self.r(), self.g(), self.b(), a)
        }
    }

    pub fn to_hsla(self, opacity_mul: f32) -> Hsla {
        let r = ((self.rgb >> 16) & 0xff) as f32 / 255.0;
        let g = ((self.rgb >> 8) & 0xff) as f32 / 255.0;
        let b = (self.rgb & 0xff) as f32 / 255.0;
        Rgba { r, g, b, a: (self.a * opacity_mul).clamp(0.0, 1.0) }.into()
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub color: ColorHex,
    pub width: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AlignTo {
    Left,
    HCenter,
    Right,
    Top,
    VMiddle,
    Bottom,
}

impl AlignTo {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "left" => Self::Left,
            "center" | "hcenter" | "horizontal_center" => Self::HCenter,
            "right" => Self::Right,
            "top" => Self::Top,
            "middle" | "vmiddle" | "vertical_center" => Self::VMiddle,
            "bottom" => Self::Bottom,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutMode {
    #[default]
    Free,
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct LayoutProps {
    pub mode: LayoutMode,
    pub gap: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub clip_content: bool,
    #[serde(default)]
    pub hug: bool,
    #[serde(default)]
    pub cross: CrossAlign,
}

impl Default for LayoutProps {
    fn default() -> Self {
        Self { mode: LayoutMode::Free, gap: 12.0, padding_x: 16.0, padding_y: 16.0, clip_content: true, hug: false, cross: CrossAlign::Start }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CrossAlign {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

impl CrossAlign {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Center => "Center",
            Self::End => "End",
            Self::Stretch => "Fill",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Center => "center",
            Self::End => "end",
            Self::Stretch => "stretch",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "start" | "left" | "top" | "flex-start" => Self::Start,
            "center" | "middle" => Self::Center,
            "end" | "right" | "bottom" | "flex-end" => Self::End,
            "stretch" | "fill" => Self::Stretch,
            _ => return None,
        })
    }

    pub fn css(self) -> &'static str {
        match self {
            Self::Start => "flex-start",
            Self::Center => "center",
            Self::End => "flex-end",
            Self::Stretch => "stretch",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutAlign {
    #[default]
    Start,
    Center,
    End,
    #[serde(alias = "space_between", alias = "space-between")]
    SpaceBetween,
}

impl LayoutAlign {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Center => "Center",
            Self::End => "End",
            Self::SpaceBetween => "Spread",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Center => "center",
            Self::End => "end",
            Self::SpaceBetween => "space-between",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "start" | "left" | "top" => Self::Start,
            "center" | "middle" => Self::Center,
            "end" | "right" | "bottom" => Self::End,
            "space-between" | "space_between" | "between" => Self::SpaceBetween,
            _ => return None,
        })
    }

    pub fn css_justify(self) -> &'static str {
        match self {
            Self::Start => "flex-start",
            Self::Center => "center",
            Self::End => "flex-end",
            Self::SpaceBetween => "space-between",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct GradientFill {
    pub angle: f32,
    pub from: ColorHex,
    pub to: ColorHex,
}

impl GradientFill {
    pub fn from_color(c: ColorHex) -> Self {
        let [h, s, l] = c.to_hsl();
        let to = ColorHex::from_hsl(h + 30.0, s, (l + if l > 0.5 { -0.25 } else { 0.25 }).clamp(0.0, 1.0));
        Self { angle: 135.0, from: c, to }
    }

    pub fn css(&self) -> String {
        format!("linear-gradient({}deg,{},{})", trim_f(self.angle), self.from.css(1.0), self.to.css(1.0))
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ShadowEffect {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub color: ColorHex,
    pub opacity: f32,
    #[serde(default)]
    pub spread: f32,
    #[serde(default)]
    pub inset: bool,
}

impl Default for ShadowEffect {
    fn default() -> Self {
        Self { x: 0.0, y: 8.0, blur: 24.0, color: ColorHex::rgb(0x000000), opacity: 0.25, spread: 0.0, inset: false }
    }
}

impl ShadowEffect {
    pub fn css(&self) -> String {
        let prefix = if self.inset { "inset " } else { "" };
        if self.spread.abs() > 0.01 {
            format!("{prefix}{}px {}px {}px {}px {}", trim_f(self.x), trim_f(self.y), trim_f(self.blur), trim_f(self.spread), self.color.css(self.opacity))
        } else {
            format!("{prefix}{}px {}px {}px {}", trim_f(self.x), trim_f(self.y), trim_f(self.blur), self.color.css(self.opacity))
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum MotionPreset {
    #[default]
    None,
    FadeIn,
    SlideUp,
    ScaleSpring,
    HoverLift,
    SlideDown,
    SlideLeft,
    SlideRight,
    Pop,
    ZoomOut,
    Float,
    Pulse,
    Sway,
}

impl MotionPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::FadeIn => "Fade",
            Self::SlideUp => "Slide Up",
            Self::ScaleSpring => "Spring",
            Self::HoverLift => "Hover Lift",
            Self::SlideDown => "Slide Down",
            Self::SlideLeft => "Slide Left",
            Self::SlideRight => "Slide Right",
            Self::Pop => "Pop",
            Self::ZoomOut => "Zoom Out",
            Self::Float => "Float",
            Self::Pulse => "Pulse",
            Self::Sway => "Sway",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::FadeIn => "fade_in",
            Self::SlideUp => "slide_up",
            Self::ScaleSpring => "scale_spring",
            Self::HoverLift => "hover_lift",
            Self::SlideDown => "slide_down",
            Self::SlideLeft => "slide_left",
            Self::SlideRight => "slide_right",
            Self::Pop => "pop",
            Self::ZoomOut => "zoom_out",
            Self::Float => "float",
            Self::Pulse => "pulse",
            Self::Sway => "sway",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
            "none" | "off" => Self::None,
            "fade_in" | "fade" | "fadein" => Self::FadeIn,
            "slide_up" | "slideup" => Self::SlideUp,
            "scale_spring" | "spring" | "scalespring" => Self::ScaleSpring,
            "hover_lift" | "hoverlift" | "lift" => Self::HoverLift,
            "slide_down" | "drop" => Self::SlideDown,
            "slide_left" => Self::SlideLeft,
            "slide_right" => Self::SlideRight,
            "pop" | "bounce" => Self::Pop,
            "zoom_out" | "settle" => Self::ZoomOut,
            "float" => Self::Float,
            "pulse" => Self::Pulse,
            "sway" | "swing" => Self::Sway,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MotionSpec {
    pub preset: MotionPreset,
    pub duration_ms: u32,
    pub stiffness: f32,
    pub damping: f32,
    pub hover_scale: f32,
    pub hover_y: f32,
    pub delay_ms: u32,
}

impl Default for MotionSpec {
    fn default() -> Self {
        Self { preset: MotionPreset::None, duration_ms: 400, stiffness: 300.0, damping: 24.0, hover_scale: 1.0, hover_y: 0.0, delay_ms: 0 }
    }
}

impl MotionSpec {
    pub fn effective_hover(&self) -> (f32, f32) {
        if self.preset == MotionPreset::HoverLift && (self.hover_scale - 1.0).abs() < 1e-4 && self.hover_y.abs() < 1e-4 {
            (1.03, -4.0)
        } else {
            (self.hover_scale, self.hover_y)
        }
    }
}

pub fn trim_f(v: f32) -> String {
    let r = (v * 100.0).round() / 100.0;
    if (r - r.round()).abs() < 1e-4 { format!("{}", r.round() as i64) } else { format!("{r}") }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAlignMode {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextProps {
    pub content: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub line_height: f32,
    pub align: TextAlignMode,
}

impl Default for TextProps {
    fn default() -> Self {
        Self {
            content: "Heading".to_string(),
            font_size: 16.0,
            font_weight: 500,
            line_height: 1.35,
            align: TextAlignMode::Left,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct VectorProps {
    pub points: Vec<[f32; 2]>,
    pub closed: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect2 {
    pub fn from_points(a: [f32; 2], b: [f32; 2]) -> Self {
        Self {
            x: a[0].min(b[0]),
            y: a[1].min(b[1]),
            w: (b[0] - a[0]).abs(),
            h: (b[1] - a[1]).abs(),
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn center(self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }

    pub fn contains(self, pt: [f32; 2]) -> bool {
        pt[0] >= self.x && pt[0] <= self.right() && pt[1] >= self.y && pt[1] <= self.bottom()
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x <= other.right() && self.right() >= other.x && self.y <= other.bottom() && self.bottom() >= other.y
    }

    pub fn corners(self) -> [[f32; 2]; 4] {
        [
            [self.x, self.y],
            [self.right(), self.y],
            [self.right(), self.bottom()],
            [self.x, self.bottom()],
        ]
    }

    pub fn intersection(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Self { x, y, w: (self.right().min(other.right()) - x).max(0.0), h: (self.bottom().min(other.bottom()) - y).max(0.0) }
    }

    pub fn expand(self, pad: f32) -> Self {
        Self { x: self.x - pad, y: self.y - pad, w: self.w + pad * 2.0, h: self.h + pad * 2.0 }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DesignNode {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub parent: Option<String>,
    pub children: Vec<String>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub opacity: f32,
    pub visible: bool,
    pub locked: bool,
    pub fill: Option<ColorHex>,
    pub stroke: Option<StrokeStyle>,
    pub radius: f32,
    pub layout: LayoutProps,
    pub text: Option<TextProps>,
    pub vector: Option<VectorProps>,
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "default_true")]
    pub clip_content: bool,
    #[serde(default)]
    pub padding: [f32; 4],
    #[serde(default)]
    pub align: LayoutAlign,
    #[serde(default)]
    pub gradient: Option<GradientFill>,
    #[serde(default)]
    pub shadow: Option<ShadowEffect>,
    #[serde(default)]
    pub blur: f32,
    #[serde(default)]
    pub motion: MotionSpec,
    #[serde(default)]
    pub image_src: Option<String>,
    #[serde(default)]
    pub is_component: bool,
    #[serde(default)]
    pub is_mask: bool,
    #[serde(default)]
    pub flip_x: bool,
    #[serde(default)]
    pub flip_y: bool,
    #[serde(default, skip_serializing_if = "More::is_plain")]
    pub more: More,
}

impl DesignNode {
    pub fn set_padding(&mut self, to: [f32; 4]) {
        self.padding = to;
        if to == [0.0; 4] {
            (self.layout.padding_x, self.layout.padding_y) = (0.0, 0.0);
        }
    }

    pub fn effective_padding(&self) -> [f32; 4] {
        if self.padding.iter().any(|p| *p > 0.0) {
            self.padding
        } else {
            [self.layout.padding_y, self.layout.padding_x, self.layout.padding_y, self.layout.padding_x]
        }
    }

    pub fn new(id: String, name: String, kind: NodeKind, x: f32, y: f32, w: f32, h: f32) -> Self {
        let (fill, stroke, radius, text, vector) = match kind {
            NodeKind::Frame => (Some(ColorHex::rgb(0x161616)), None, 16.0, None, None),
            NodeKind::Rect => (Some(ColorHex::rgb(0x262626)), None, 12.0, None, None),
            NodeKind::Ellipse => (Some(ColorHex::rgb(0x3B82F6)), None, 0.0, None, None),
            NodeKind::Text => (Some(ColorHex::rgb(0xF2F2F2)), None, 0.0, Some(TextProps::default()), None),
            NodeKind::Vector => (
                None,
                Some(StrokeStyle { color: ColorHex::rgb(0xF2F2F2), width: 2.0 }),
                0.0,
                None,
                Some(VectorProps::default()),
            ),
            NodeKind::Line => (None, Some(StrokeStyle { color: ColorHex::rgb(0xF2F2F2), width: 2.0 }), 0.0, None, None),
            NodeKind::Image => (Some(ColorHex::rgb(0x262626)), None, 8.0, None, None),
        };
        Self {
            id,
            name,
            kind,
            parent: None,
            children: Vec::new(),
            x,
            y,
            w: w.max(4.0),
            h: h.max(4.0),
            opacity: 1.0,
            visible: true,
            locked: false,
            fill,
            stroke,
            radius,
            layout: LayoutProps::default(),
            text,
            vector,
            rotation: 0.0,
            clip_content: true,
            padding: [0.0; 4],
            align: LayoutAlign::Start,
            gradient: None,
            shadow: None,
            blur: 0.0,
            motion: MotionSpec::default(),
            image_src: None,
            is_component: false,
            is_mask: false,
            flip_x: false,
            flip_y: false,
            more: More::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Snapshot {
    nodes: Vec<DesignNode>,
    root_ids: Vec<String>,
    next_id: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StoredPage {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub nodes: Vec<DesignNode>,
    #[serde(default)]
    pub root_ids: Vec<String>,
    #[serde(default)]
    pub next_id: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Template {
    Blank,
    Desktop,
    Mobile,
    UiKit,
    Presentation,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanvasComment {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub text: String,
    #[serde(default)]
    pub resolved: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VersionSnapshot {
    pub id: String,
    pub name: String,
    pub created_ms: u64,
    pub nodes: Vec<DesignNode>,
    pub root_ids: Vec<String>,
    pub next_id: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DesignDocument {
    pub id: String,
    pub name: String,
    pub nodes: Vec<DesignNode>,
    pub root_ids: Vec<String>,
    pub next_id: u64,
    #[serde(default)]
    pub pages: Vec<StoredPage>,
    #[serde(default)]
    pub active_page: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<super::looks::Effect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<ColorHex>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<CanvasComment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snapshots: Vec<VersionSnapshot>,
    #[serde(skip)]
    undo_stack: Vec<Snapshot>,
    #[serde(skip)]
    redo_stack: Vec<Snapshot>,
    #[serde(skip)]
    rev: u64,
    #[serde(skip)]
    one_step: bool,
    #[serde(skip)]
    places: Places,
}

#[derive(Debug, Default)]
struct Places {
    at: RefCell<HashMap<String, usize>>,
    len: Cell<usize>,
}

impl Clone for Places {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Default for DesignDocument {
    fn default() -> Self {
        Self::starter()
    }
}

impl DesignDocument {
    pub fn empty(name: impl Into<String>) -> Self {
        Self {
            id: "doc-1".into(),
            name: name.into(),
            nodes: Vec::new(),
            root_ids: Vec::new(),
            next_id: 1,
            pages: vec![StoredPage { id: "page-1".into(), name: "Page 1".into(), next_id: 1, ..Default::default() }],
            active_page: 0,
            undo_stack: Vec::new(),
            effects: Vec::new(),
            canvas: None,
            comments: Vec::new(),
            snapshots: Vec::new(),
            redo_stack: Vec::new(),
            rev: 0,
            one_step: false,
            places: Places::default(),
        }
    }

    pub fn fresh_id() -> String {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("d-{nanos:x}")
    }

    pub fn from_template(kind: Template) -> Self {
        let mut doc = match kind {
            Template::Blank => Self::empty("Untitled Design"),
            Template::Desktop => Self::starter(),
            Template::Mobile => {
                let mut d = Self::empty("Mobile App");
                let f = d.add_node_raw(None, NodeKind::Frame, "Mobile / Screen", 80.0, 80.0, 390.0, 844.0);
                if let Some(n) = d.node_mut(&f) {
                    n.fill = Some(ColorHex::rgb(0x141414));
                    n.radius = 32.0;
                }
                let bar = d.add_node_raw(Some(&f), NodeKind::Rect, "Header", 20.0, 56.0, 350.0, 48.0);
                if let Some(n) = d.node_mut(&bar) {
                    n.fill = Some(ColorHex::rgb(0x1E1E1E));
                    n.radius = 24.0;
                }
                let tab = d.add_node_raw(Some(&f), NodeKind::Rect, "Tab Bar", 20.0, 752.0, 350.0, 64.0);
                if let Some(n) = d.node_mut(&tab) {
                    n.fill = Some(ColorHex::rgb(0x1E1E1E));
                    n.radius = 32.0;
                }
                d
            }
            Template::UiKit => {
                let mut d = Self::empty("UI Kit");
                let f = d.add_node_raw(None, NodeKind::Frame, "Components", 80.0, 80.0, 720.0, 420.0);
                if let Some(n) = d.node_mut(&f) {
                    n.fill = Some(ColorHex::rgb(0x141414));
                    n.radius = 20.0;
                }
                for (i, (name, w, r)) in [("Button", 128.0, 20.0), ("Card", 260.0, 14.0), ("Avatar", 48.0, 24.0)].into_iter().enumerate() {
                    let row = d.add_node_raw(Some(&f), NodeKind::Rect, name, 32.0, 32.0 + i as f32 * 96.0, w, if name == "Card" { 72.0 } else { 48.0 });
                    if let Some(n) = d.node_mut(&row) {
                        n.fill = Some(ColorHex::rgb(0x262626));
                        n.radius = r;
                    }
                }
                d
            }
            Template::Presentation => super::figma::presentation_starter_deck(),
        };
        doc.id = Self::fresh_id();
        if kind == Template::Desktop {
            doc.name = "Desktop Landing".into();
        }
        doc
    }

    pub fn ensure_pages(&mut self) {
        if self.pages.is_empty() {
            self.pages.push(StoredPage { id: "page-1".into(), name: "Page 1".into(), next_id: self.next_id, ..Default::default() });
            self.active_page = 0;
        }
        self.active_page = self.active_page.min(self.pages.len() - 1);
    }

    fn park_active_page(&mut self) {
        let i = self.active_page;
        if let Some(p) = self.pages.get_mut(i) {
            p.nodes = std::mem::take(&mut self.nodes);
            p.root_ids = std::mem::take(&mut self.root_ids);
            p.next_id = self.next_id;
        }
    }

    fn load_page(&mut self, i: usize) {
        self.rev += 1;
        self.active_page = i;
        if let Some(p) = self.pages.get_mut(i) {
            self.nodes = std::mem::take(&mut p.nodes);
            self.root_ids = std::mem::take(&mut p.root_ids);
            self.next_id = p.next_id.max(1);
        }
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn switch_page(&mut self, i: usize) -> bool {
        if i == self.active_page || i >= self.pages.len() {
            return false;
        }
        self.park_active_page();
        self.load_page(i);
        true
    }

    pub fn add_page(&mut self) -> usize {
        self.park_active_page();
        let n = self.pages.iter().filter_map(|p| p.id.strip_prefix("page-")?.parse::<usize>().ok()).max().unwrap_or(0) + 1;
        self.pages.push(StoredPage { id: format!("page-{n}"), name: format!("Page {}", self.pages.len() + 1), next_id: 1, ..Default::default() });
        let i = self.pages.len() - 1;
        self.load_page(i);
        i
    }

    pub fn rename_page(&mut self, i: usize, name: &str) {
        self.rev += 1;
        if let Some(p) = self.pages.get_mut(i) {
            p.name = name.to_string();
        }
    }

    pub fn delete_page(&mut self, i: usize) -> bool {
        if self.pages.len() <= 1 || i >= self.pages.len() {
            return false;
        }
        if i == self.active_page {
            self.pages.remove(i);
            let next = i.min(self.pages.len() - 1);
            self.load_page(next);
        } else {
            self.park_active_page();
            self.pages.remove(i);
            let active = if i < self.active_page { self.active_page - 1 } else { self.active_page };
            self.load_page(active);
        }
        true
    }

    pub fn totals(&self) -> (usize, usize) {
        let mut frames = 0;
        let mut layers = 0;
        for (i, p) in self.pages.iter().enumerate() {
            let nodes = if i == self.active_page { &self.nodes } else { &p.nodes };
            layers += nodes.len();
            frames += nodes.iter().filter(|n| n.kind == NodeKind::Frame).count();
        }
        (frames, layers)
    }

    pub fn starter() -> Self {
        let mut doc = Self::empty("Untitled Design");

        let f1 = doc.add_node_raw(None, NodeKind::Frame, "Desktop / Hero", 80.0, 80.0, 640.0, 440.0);
        if let Some(n) = doc.node_mut(&f1) {
            n.fill = Some(ColorHex::rgb(0x141414));
            n.radius = 20.0;
        }

        let nav = doc.add_node_raw(Some(&f1), NodeKind::Rect, "Top Bar", 28.0, 24.0, 584.0, 44.0);
        if let Some(n) = doc.node_mut(&nav) {
            n.fill = Some(ColorHex::rgb(0x1E1E1E));
            n.radius = 12.0;
        }

        let brand = doc.add_node_raw(Some(&f1), NodeKind::Text, "Wordmark", 46.0, 36.0, 120.0, 22.0);
        if let Some(n) = doc.node_mut(&brand) {
            n.fill = Some(ColorHex::rgb(0xF5F5F5));
            n.text = Some(TextProps { content: "Vouy Studio".into(), font_size: 14.0, font_weight: 600, line_height: 1.3, align: TextAlignMode::Left });
        }

        let title = doc.add_node_raw(Some(&f1), NodeKind::Text, "Headline", 44.0, 114.0, 480.0, 86.0);
        if let Some(n) = doc.node_mut(&title) {
            n.fill = Some(ColorHex::rgb(0xF5F5F5));
            n.text = Some(TextProps {
                content: "Design directly\nwith Vouy".into(),
                font_size: 34.0,
                font_weight: 700,
                line_height: 1.15,
                align: TextAlignMode::Left,
            });
        }

        let sub = doc.add_node_raw(Some(&f1), NodeKind::Text, "Subtitle", 44.0, 212.0, 420.0, 44.0);
        if let Some(n) = doc.node_mut(&sub) {
            n.fill = Some(ColorHex::rgb(0xA3A3A3));
            n.text = Some(TextProps {
                content: "Inspect frames, edit properties, or ask Vouy to iterate live on the canvas.".into(),
                font_size: 14.0,
                font_weight: 400,
                line_height: 1.45,
                align: TextAlignMode::Left,
            });
        }

        let cta = doc.add_node_raw(Some(&f1), NodeKind::Rect, "Primary CTA", 44.0, 278.0, 148.0, 40.0);
        if let Some(n) = doc.node_mut(&cta) {
            n.fill = Some(ColorHex::rgb(0xF2F2F2));
            n.radius = 20.0;
        }
        let cta_lbl = doc.add_node_raw(Some(&f1), NodeKind::Text, "CTA Label", 44.0, 289.0, 148.0, 20.0);
        if let Some(n) = doc.node_mut(&cta_lbl) {
            n.fill = Some(ColorHex::rgb(0x0A0A0A));
            n.text = Some(TextProps { content: "Start designing".into(), font_size: 13.0, font_weight: 600, line_height: 1.3, align: TextAlignMode::Center });
        }

        let card = doc.add_node_raw(Some(&f1), NodeKind::Rect, "Preview Surface", 44.0, 340.0, 552.0, 72.0);
        if let Some(n) = doc.node_mut(&card) {
            n.fill = Some(ColorHex::rgb(0x1E1E1E));
            n.radius = 14.0;
        }

        let f2 = doc.add_node_raw(None, NodeKind::Frame, "Mobile / Card", 780.0, 80.0, 320.0, 440.0);
        if let Some(n) = doc.node_mut(&f2) {
            n.fill = Some(ColorHex::rgb(0x141414));
            n.radius = 24.0;
        }

        let avatar = doc.add_node_raw(Some(&f2), NodeKind::Ellipse, "Avatar", 28.0, 32.0, 48.0, 48.0);
        if let Some(n) = doc.node_mut(&avatar) {
            n.fill = Some(ColorHex::rgb(0x6CB2FF));
        }

        let m_title = doc.add_node_raw(Some(&f2), NodeKind::Text, "Card Title", 28.0, 98.0, 264.0, 32.0);
        if let Some(n) = doc.node_mut(&m_title) {
            n.fill = Some(ColorHex::rgb(0xF5F5F5));
            n.text = Some(TextProps { content: "Component Spec".into(), font_size: 20.0, font_weight: 600, line_height: 1.25, align: TextAlignMode::Left });
        }

        let wave = doc.add_node_raw(Some(&f2), NodeKind::Vector, "Accent Curve", 28.0, 152.0, 264.0, 72.0);
        if let Some(n) = doc.node_mut(&wave) {
            n.stroke = Some(StrokeStyle { color: ColorHex::rgb(0x6CB2FF), width: 2.5 });
            n.vector = Some(VectorProps {
                points: vec![[0.0, 56.0], [52.0, 18.0], [116.0, 46.0], [184.0, 12.0], [264.0, 34.0]],
                closed: false,
            });
        }

        let m_surface = doc.add_node_raw(Some(&f2), NodeKind::Rect, "Metric Tile", 28.0, 250.0, 264.0, 156.0);
        if let Some(n) = doc.node_mut(&m_surface) {
            n.fill = Some(ColorHex::rgb(0x1E1E1E));
            n.radius = 16.0;
        }

        doc
    }

    pub fn storage_dir() -> PathBuf {
        crate::config::dir().join("designs")
    }

    pub fn path_for(id: &str) -> PathBuf {
        let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        Self::storage_dir().join(format!("{safe}.json"))
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let mut doc = serde_json::from_str::<Self>(&std::fs::read_to_string(path).ok()?).ok()?;
        doc.ensure_pages();
        Some(doc)
    }

    pub fn load(id: &str) -> Option<Self> {
        super::saver::flush();
        Self::load_from(&Self::path_for(id))
    }

    pub fn list_saved() -> Vec<(Self, std::time::SystemTime)> {
        super::saver::flush();
        let legacy = crate::config::dir().join("design").join("workspace.json");
        if let Some(mut doc) = Self::load_from(&legacy).filter(|d| !d.nodes.is_empty()) {
            doc.id = Self::fresh_id();
            if doc.save_to_disk().is_ok() {
                let _ = std::fs::rename(&legacy, legacy.with_extension("json.imported"));
            }
        }
        let mut out: Vec<_> = std::fs::read_dir(Self::storage_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                name.ends_with(".json") && !name.ends_with(".chat.json")
            })
            .filter_map(|e| {
                let doc = Self::load_from(&e.path())?;
                let at = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                Some((doc, at))
            })
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1));
        out
    }

    pub fn delete_saved(id: &str) {
        super::saver::forget(id);
        let _ = std::fs::remove_file(Self::path_for(id));
        super::chat::delete_chat_for(id);
    }

    pub fn save_to_disk(&self) -> Result<(), String> {
        self.save_to(&Self::path_for(&self.id))
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        if std::fs::read(path).is_ok_and(|old| old == text.as_bytes()) {
            return Ok(());
        }
        let part = path.with_extension("json.part");
        std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, path)).map_err(|e| e.to_string())
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { nodes: self.nodes.clone(), root_ids: self.root_ids.clone(), next_id: self.next_id }
    }

    pub(super) fn forget_steps(&mut self) {
        self.undo_stack.clear();
    }

    pub fn push_undo(&mut self) {
        self.rev += 1;
        if self.one_step {
            return;
        }
        self.undo_stack.push(self.snapshot());
        if self.undo_stack.len() > MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else { return false };
        self.rev += 1;
        self.redo_stack.push(self.snapshot());
        self.nodes = prev.nodes;
        self.root_ids = prev.root_ids;
        self.next_id = prev.next_id;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else { return false };
        self.rev += 1;
        self.undo_stack.push(self.snapshot());
        self.nodes = next.nodes;
        self.root_ids = next.root_ids;
        self.next_id = next.next_id;
        true
    }

    pub fn node(&self, id: &str) -> Option<&DesignNode> {
        self.place(id).map(|i| &self.nodes[i])
    }

    fn place(&self, id: &str) -> Option<usize> {
        let known = self.places.at.borrow().get(id).copied();
        if let Some(i) = known.filter(|i| self.nodes.get(*i).is_some_and(|n| n.id == id)) {
            return Some(i);
        }
        if known.is_none() && self.places.len.get() == self.nodes.len() && !self.nodes.is_empty() {
            return self.nodes.iter().position(|n| n.id == id);
        }
        let mut at = self.places.at.borrow_mut();
        at.clear();
        at.extend(self.nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), i)));
        self.places.len.set(self.nodes.len());
        at.get(id).copied()
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn light(&self) -> Self {
        Self {
            id: self.id.clone(),
            name: self.name.clone(),
            nodes: self.nodes.clone(),
            root_ids: self.root_ids.clone(),
            next_id: self.next_id,
            pages: self.pages.clone(),
            active_page: self.active_page,
            undo_stack: Vec::new(),
            effects: self.effects.clone(),
            canvas: self.canvas,
            comments: self.comments.clone(),
            snapshots: Vec::new(),
            redo_stack: Vec::new(),
            rev: self.rev,
            one_step: false,
            places: Places::default(),
        }
    }

    pub fn apply_batch(&mut self, cmds: Vec<Value>, made: &mut Vec<String>) -> Vec<Result<Value, String>> {
        self.push_undo();
        let outer = std::mem::replace(&mut self.one_step, true);
        let out: Vec<_> = cmds
            .into_iter()
            .map(|mut cmd| {
                let res = super::resolve_backrefs(&mut cmd, made).and_then(|_| self.apply_agent_command(&cmd));
                made.push(res.as_ref().ok().and_then(|v| v["id"].as_str().or(v["ids"][0].as_str())).unwrap_or_default().to_string());
                res
            })
            .collect();
        self.one_step = outer;
        if out.iter().all(Result::is_err) && !outer {
            self.undo_stack.pop();
        }
        out
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut DesignNode> {
        self.rev += 1;
        let i = self.place(id)?;
        self.nodes.get_mut(i)
    }

    fn alloc_id(&mut self, kind: NodeKind) -> String {
        let prefix = match kind {
            NodeKind::Frame => "frame",
            NodeKind::Rect => "rect",
            NodeKind::Ellipse => "ellipse",
            NodeKind::Text => "text",
            NodeKind::Vector => "vector",
            NodeKind::Line => "line",
            NodeKind::Image => "image",
        };
        let id = format!("{prefix}-{}", self.next_id);
        self.next_id += 1;
        id
    }

    fn add_node_raw(&mut self, parent: Option<&str>, kind: NodeKind, name: &str, x: f32, y: f32, w: f32, h: f32) -> String {
        let id = self.alloc_id(kind);
        let mut node = DesignNode::new(id.clone(), name.to_string(), kind, x, y, w, h);
        if let Some(pid) = parent.filter(|pid| self.node(pid).is_some()) {
            node.parent = Some(pid.to_string());
            self.nodes.push(node);
            if let Some(p) = self.node_mut(pid) {
                p.children.push(id.clone());
            }
        } else {
            self.nodes.push(node);
            self.root_ids.push(id.clone());
        }
        id
    }

    fn ink_on(&self, parent: Option<&str>) -> ColorHex {
        let mut at = parent;
        for _ in 0..64 {
            let Some(n) = at.and_then(|p| self.node(p)) else { break };
            if let Some(c) = n.gradient.map(|g| g.from).or(n.fill) {
                return ColorHex::rgb(if super::craft::contrast(c.rgb, 0xF2F2F2) < 3.0 { 0x1A1A1A } else { 0xF2F2F2 });
            }
            at = n.parent.as_deref();
        }
        ColorHex::rgb(0xF2F2F2)
    }

    pub fn create_node(&mut self, parent: Option<&str>, kind: NodeKind, name: Option<String>, x: f32, y: f32, w: f32, h: f32) -> String {
        self.push_undo();
        let label = name.unwrap_or_else(|| format!("{} {}", kind.label(), self.next_id));
        let id = self.add_node_raw(parent, kind, &label, x, y, w, h);
        let ink = self.ink_on(parent);
        if let Some(n) = self.node_mut(&id) {
            match (kind, n.stroke.as_mut()) {
                (NodeKind::Text, _) => n.fill = Some(ink),
                (NodeKind::Vector | NodeKind::Line, Some(s)) => s.color = ink,
                _ => {}
            }
        }
        if let Some(pid) = parent {
            self.apply_auto_layout(pid);
        }
        id
    }

    pub fn world_rect(&self, id: &str) -> Option<Rect2> {
        let node = self.node(id)?;
        let (mut ox, mut oy) = (node.x, node.y);
        let mut cur = node.parent.as_deref();
        let mut guard = 0;
        while let Some(pid) = cur {
            if guard > 64 {
                break;
            }
            guard += 1;
            let Some(p) = self.node(pid) else { break };
            ox += p.x;
            oy += p.y;
            cur = p.parent.as_deref();
        }
        Some(Rect2 { x: ox, y: oy, w: node.w, h: node.h })
    }

    pub fn world_origin(&self, parent_id: Option<&str>) -> [f32; 2] {
        parent_id
            .and_then(|pid| self.world_rect(pid))
            .map(|r| [r.x, r.y])
            .unwrap_or([0.0, 0.0])
    }

    pub fn is_effectively_visible(&self, id: &str) -> bool {
        let mut cur = Some(id);
        let mut guard = 0;
        while let Some(nid) = cur {
            if guard > 64 {
                break;
            }
            guard += 1;
            let Some(n) = self.node(nid) else { return false };
            if !n.visible {
                return false;
            }
            cur = n.parent.as_deref();
        }
        true
    }

    pub fn is_effectively_locked(&self, id: &str) -> bool {
        let mut cur = Some(id);
        let mut guard = 0;
        while let Some(nid) = cur {
            if guard > 64 {
                break;
            }
            guard += 1;
            let Some(n) = self.node(nid) else { return false };
            if n.locked {
                return true;
            }
            cur = n.parent.as_deref();
        }
        false
    }

    pub fn paint_order(&self) -> Vec<String> {
        fn walk(doc: &DesignDocument, ids: &[String], out: &mut Vec<String>, depth: usize) {
            if depth > 64 {
                return;
            }
            for id in ids {
                let Some(n) = doc.node(id) else { continue };
                if !n.visible {
                    continue;
                }
                out.push(id.clone());
                walk(doc, &n.children, out, depth + 1);
            }
        }
        let mut out = Vec::with_capacity(self.nodes.len());
        walk(self, &self.root_ids, &mut out, 0);
        out
    }

    pub fn hit_test_smart(&self, world_pt: [f32; 2], pad_world: f32, deep: bool, scope_parent: Option<&str>) -> Option<String> {
        let order = self.paint_order();
        let mut hit = None;
        for id in order.into_iter().rev() {
            if self.is_effectively_locked(&id) {
                continue;
            }
            let Some(n) = self.node(&id) else { continue };
            let Some(r) = self.world_rect(&id) else { continue };
            let padded = if pad_world > 0.0
                && (matches!(n.kind, NodeKind::Line | NodeKind::Vector) || r.w < 24.0 || r.h < 24.0)
            {
                r.expand(pad_world)
            } else {
                r
            };
            if padded.contains(world_pt) {
                hit = Some(id);
                break;
            }
        }
        let mut id = hit?;
        if deep {
            return Some(id);
        }
        let mut guard = 0;
        while guard < 64 {
            guard += 1;
            let Some(parent_id) = self.node(&id).and_then(|n| n.parent.clone()) else {
                break;
            };
            if scope_parent == Some(parent_id.as_str()) {
                break;
            }
            let parent_is_root = self.node(&parent_id).is_some_and(|p| p.parent.is_none() || p.name == "Section");
            if parent_is_root {
                let parent_is_group = self.node(&parent_id).is_some_and(|p| p.is_component || p.name == "Group");
                if !parent_is_group {
                    break;
                }
            }
            id = parent_id;
        }
        Some(id)
    }

    pub fn frame_at(&self, world_pt: [f32; 2], exclude: Option<&str>) -> Option<String> {
        let order = self.paint_order();
        for id in order.into_iter().rev() {
            if exclude == Some(id.as_str()) {
                continue;
            }
            let Some(n) = self.node(&id) else { continue };
            if n.kind != NodeKind::Frame {
                continue;
            }
            if let Some(r) = self.world_rect(&id)
                && r.contains(world_pt)
            {
                return Some(id);
            }
        }
        None
    }

    pub fn content_bounds(&self) -> Option<Rect2> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut next = self.root_ids.clone();
        while let Some(id) = next.pop() {
            let Some(n) = self.node(&id).filter(|n| n.visible) else { continue };
            if !n.clip_content {
                next.extend(n.children.iter().cloned());
            }
            let Some(r) = self.world_rect(&id) else { continue };
            min_x = min_x.min(r.x);
            min_y = min_y.min(r.y);
            max_x = max_x.max(r.right());
            max_y = max_y.max(r.bottom());
        }
        if min_x.is_finite() {
            Some(Rect2 { x: min_x, y: min_y, w: (max_x - min_x).max(1.0), h: (max_y - min_y).max(1.0) })
        } else {
            None
        }
    }

    pub fn delete_nodes(&mut self, ids: &HashSet<String>) -> bool {
        if ids.is_empty() {
            return false;
        }
        let (hide, ids): (HashSet<String>, HashSet<String>) = ids.iter().cloned().partition(|id| self.instance_of(id).is_some_and(|(top, _)| top != *id && self.node(id).is_some_and(|n| n.more.source.is_some())));
        if !hide.is_empty() {
            self.push_undo();
            for id in &hide {
                if let Some(n) = self.node_mut(id) {
                    n.visible = false;
                }
            }
            if ids.is_empty() {
                return true;
            }
        }
        let ids = &ids;
        let mut to_remove = HashSet::new();
        fn collect(doc: &DesignDocument, id: &str, out: &mut HashSet<String>) {
            if !out.insert(id.to_string()) {
                return;
            }
            if let Some(n) = doc.node(id) {
                for ch in &n.children {
                    collect(doc, ch, out);
                }
            }
        }
        for id in ids {
            if self.node(id).is_some() {
                collect(self, id, &mut to_remove);
            }
        }
        if to_remove.is_empty() {
            return false;
        }
        self.push_undo();
        self.root_ids.retain(|id| !to_remove.contains(id));
        for n in &mut self.nodes {
            n.children.retain(|id| !to_remove.contains(id));
        }
        self.nodes.retain(|n| !to_remove.contains(&n.id));
        true
    }

    pub fn duplicate_nodes(&mut self, ids: &HashSet<String>) -> Vec<String> {
        let roots: Vec<String> = self
            .paint_order()
            .into_iter()
            .filter(|id| {
                ids.contains(id)
                    && self
                        .node(id)
                        .and_then(|n| n.parent.as_ref())
                        .is_none_or(|p| !ids.contains(p))
            })
            .collect();
        if roots.is_empty() {
            return Vec::new();
        }
        self.push_undo();
        let mut created = Vec::new();
        for id in roots {
            let made = if self.node(&id).is_some_and(|n| n.is_component) { self.create_instance(&id, self.node(&id).and_then(|n| n.parent.clone()).as_deref(), None) } else { self.clone_subtree(&id, None, 24.0, 24.0) };
            created.extend(made);
        }
        created
    }

    pub(super) fn clone_subtree(&mut self, src_id: &str, parent_override: Option<Option<String>>, dx: f32, dy: f32) -> Option<String> {
        let src = self.node(src_id)?.clone();
        let new_id = self.alloc_id(src.kind);
        let given = parent_override.is_some();
        let target_parent = parent_override.unwrap_or_else(|| src.parent.clone());
        let mut cloned = src.clone();
        cloned.id = new_id.clone();
        if !given {
            cloned.name = format!("{} copy", src.name);
        }
        cloned.parent = target_parent.clone();
        cloned.children = Vec::new();
        cloned.x += dx;
        cloned.y += dy;
        self.nodes.push(cloned);
        if let Some(pid) = target_parent.as_deref() {
            if let Some(p) = self.node_mut(pid) {
                p.children.push(new_id.clone());
            }
        } else {
            self.root_ids.push(new_id.clone());
        }
        for child_id in src.children {
            self.clone_subtree(&child_id, Some(Some(new_id.clone())), 0.0, 0.0);
        }
        Some(new_id)
    }

    pub fn reorder_sibling(&mut self, id: &str, delta: isize) -> bool {
        let Some(parent) = self.node(id).map(|n| n.parent.clone()) else { return false };
        let list = match parent.as_deref() {
            Some(pid) => match self.node(pid) {
                Some(p) => p.children.clone(),
                None => return false,
            },
            None => self.root_ids.clone(),
        };
        let Some(pos) = list.iter().position(|x| x == id) else { return false };
        let next = pos as isize + delta;
        if next < 0 || next as usize >= list.len() {
            return false;
        }
        self.push_undo();
        match parent.as_deref() {
            Some(pid) => {
                if let Some(p) = self.node_mut(pid) {
                    p.children.swap(pos, next as usize);
                }
                self.apply_auto_layout(pid);
            }
            None => self.root_ids.swap(pos, next as usize),
        }
        true
    }

    pub fn apply_auto_layout(&mut self, frame_id: &str) {
        let mut id = frame_id.to_string();
        for _ in 0..64 {
            let Some(n) = self.node(&id) else { return };
            let (before, parent) = ([n.w, n.h], n.parent.clone());
            let held = parent.as_deref().and_then(|p| self.node(p)).map_or([false; 2], |p| {
                let (row, grow, stretch) = (p.layout.mode == LayoutMode::Horizontal, n.more.grow && !p.layout.hug && !p.more.wrap, p.layout.cross == CrossAlign::Stretch);
                match p.layout.mode {
                    LayoutMode::Free => [false; 2],
                    _ if row => [grow, stretch],
                    _ => [stretch, grow],
                }
            });
            self.lay_in(&id, 0, held);
            let Some(n) = self.node(&id) else { return };
            if (n.w - before[0]).abs() < 0.01 && (n.h - before[1]).abs() < 0.01 {
                return;
            }
            let Some(p) = parent.filter(|p| self.node(p).is_some_and(|p| p.layout.mode != LayoutMode::Free)) else { return };
            id = p;
        }
    }

    pub fn save_version(&mut self, name: impl Into<String>) -> String {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let id = format!("ver-{now:x}");
        self.snapshots.insert(0, VersionSnapshot {
            id: id.clone(),
            name: name.into(),
            created_ms: now,
            nodes: self.nodes.clone(),
            root_ids: self.root_ids.clone(),
            next_id: self.next_id,
        });
        self.snapshots.truncate(24);
        id
    }

    pub fn restore_version(&mut self, id: &str) -> bool {
        let Some(snap) = self.snapshots.iter().find(|s| s.id == id).cloned() else { return false };
        self.push_undo();
        self.nodes = snap.nodes;
        self.root_ids = snap.root_ids;
        self.next_id = snap.next_id;
        true
    }

    pub fn add_comment(&mut self, x: f32, y: f32, text: impl Into<String>) -> String {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let id = format!("cmt-{now:x}");
        self.comments.push(CanvasComment { id: id.clone(), x, y, text: text.into(), resolved: false });
        id
    }

    pub(super) fn lay_in(&mut self, frame_id: &str, depth: usize, held: [bool; 2]) {
        let Some(f) = self.node(frame_id).filter(|f| f.kind == NodeKind::Frame && f.layout.mode != LayoutMode::Free).cloned() else { return };
        let kids: Vec<String> = f.children.iter().filter(|c| self.node(c).is_some_and(|c| c.visible && !c.more.absolute)).cloned().collect();
        if depth > 32 || kids.is_empty() {
            return;
        }
        let row = f.layout.mode == LayoutMode::Horizontal;
        let (main, cross) = if row { (0, 1) } else { (1, 0) };
        let p = f.effective_padding();
        let pads = [p[1] + p[3], p[0] + p[2]];
        let own = [f.w, f.h];
        let hug = [f.layout.hug && !held[0], f.layout.hug && !held[1]];
        let gaps = f.layout.gap * (kids.len() - 1) as f32;
        let wrap = row && f.more.wrap && !hug[main];
        let size = |d: &Self, id: &str| d.node(id).map_or([0.0; 2], |n| [n.w, n.h]);
        let grows: Vec<bool> = kids.iter().map(|k| !hug[main] && !wrap && self.node(k).is_some_and(|n| n.more.grow)).collect();
        let stretch = f.layout.cross == CrossAlign::Stretch && !wrap;

        for axis in [0, 1] {
            let to: Vec<Option<f32>> = if axis == main {
                let many = grows.iter().filter(|g| **g).count();
                let fixed: f32 = kids.iter().zip(&grows).filter(|(_, g)| !**g).map(|(k, _)| size(self, k)[main]).sum();
                let each = ((own[main] - pads[main] - gaps - fixed) / many.max(1) as f32).max(8.0);
                grows.iter().map(|g| g.then_some(each)).collect()
            } else if stretch {
                let all = if hug[cross] { kids.iter().map(|k| size(self, k)[cross]).fold(0.0, f32::max) } else { own[cross] - pads[cross] };
                vec![(all > 4.0).then_some(all); kids.len()]
            } else {
                continue;
            };
            for ((k, to), grow) in kids.iter().zip(to).zip(&grows) {
                let old = size(self, k);
                let Some(to) = to.filter(|t| (t - old[axis]).abs() > 0.01) else { continue };
                if let Some(n) = self.node_mut(k) {
                    let clamped = if axis == 0 {
                        let lo = n.more.min_w;
                        let hi = if n.more.max_w > 0.0 { n.more.max_w } else { f32::INFINITY };
                        to.clamp(lo, hi)
                    } else {
                        let lo = n.more.min_h;
                        let hi = if n.more.max_h > 0.0 { n.more.max_h } else { f32::INFINITY };
                        to.clamp(lo, hi)
                    };
                    if axis == 0 { n.w = clamped } else { n.h = clamped }
                }
                let held = if row { [*grow, stretch] } else { [stretch, *grow] };
                if self.node(k).is_some_and(|n| n.layout.mode != LayoutMode::Free && n.kind == NodeKind::Frame) {
                    self.lay_in(k, depth + 1, held);
                } else {
                    self.after_resize(k, old);
                }
            }
        }

        let room = own[main] - pads[main];
        let mut lines: Vec<Vec<(String, [f32; 2])>> = vec![vec![]];
        let mut used = 0.0;
        for k in &kids {
            let s = size(self, k);
            if wrap && !lines[lines.len() - 1].is_empty() && used + s[main] > room + 0.5 {
                lines.push(vec![]);
                used = 0.0;
            }
            used += s[main] + f.layout.gap;
            if let Some(l) = lines.last_mut() {
                l.push((k.clone(), s));
            }
        }
        let long = |l: &[(String, [f32; 2])]| l.iter().map(|(_, s)| s[main]).sum::<f32>() + f.layout.gap * l.len().saturating_sub(1) as f32;
        let deep = |l: &[(String, [f32; 2])]| l.iter().map(|(_, s)| s[cross]).fold(0.0, f32::max);
        let all_deep = lines.iter().map(|l| deep(l)).sum::<f32>() + f.layout.gap * (lines.len() - 1) as f32;
        let mut new = own;
        if hug[main] {
            new[main] = lines.iter().map(|l| long(l)).fold(0.0, f32::max) + pads[main];
        }
        if hug[cross] || (wrap && !held[cross]) {
            new[cross] = all_deep + pads[cross];
        }
        let mut side = if row { p[0] } else { p[3] };
        for l in &lines {
            let room = new[main] - pads[main];
            let left = room - long(l);
            let mut gap = f.layout.gap;
            let mut at = if row { p[3] } else { p[0] };
            match f.align {
                LayoutAlign::Start => {}
                LayoutAlign::Center => at += (left * 0.5).max(0.0),
                LayoutAlign::End => at += left.max(0.0),
                LayoutAlign::SpaceBetween if l.len() > 1 => gap += (left / (l.len() - 1) as f32).max(0.0),
                LayoutAlign::SpaceBetween => {}
            }
            let across = if wrap { deep(l) } else { new[cross] - pads[cross] };
            for (k, s) in l {
                let off = side
                    + match f.layout.cross {
                        CrossAlign::Start | CrossAlign::Stretch => 0.0,
                        CrossAlign::Center => ((across - s[cross]) * 0.5).max(0.0),
                        CrossAlign::End => (across - s[cross]).max(0.0),
                    };
                let to = if row { [at, off] } else { [off, at] };
                if self.node(k).is_some_and(|n| n.x != to[0] || n.y != to[1])
                    && let Some(n) = self.node_mut(k)
                {
                    (n.x, n.y) = (to[0], to[1]);
                }
                at += s[main] + gap;
            }
            side += deep(l) + f.layout.gap;
        }
        if ((new[0] - own[0]).abs() > 0.01 || (new[1] - own[1]).abs() > 0.01)
            && let Some(n) = self.node_mut(frame_id)
        {
            (n.w, n.h) = (new[0], new[1]);
        }
    }


    pub(super) fn selection_roots(&self, ids: &HashSet<String>) -> Vec<String> {
        self.paint_order()
            .into_iter()
            .chain(self.nodes.iter().filter(|n| !n.visible).map(|n| n.id.clone()))
            .filter(|id| ids.contains(id) && self.node(id).and_then(|n| n.parent.as_ref()).is_none_or(|p| !ids.contains(p)))
            .collect()
    }

    fn sibling_list_mut(&mut self, parent: Option<&str>) -> Option<&mut Vec<String>> {
        match parent {
            Some(pid) => self.node_mut(pid).map(|p| &mut p.children),
            None => Some(&mut self.root_ids),
        }
    }

    pub fn group_selected(&mut self, ids: &HashSet<String>) -> Option<String> {
        let roots = self.selection_roots(ids);
        let first_parent = self.node(roots.first()?)?.parent.clone();
        let roots: Vec<String> = roots.into_iter().filter(|id| self.node(id).is_some_and(|n| n.parent == first_parent)).collect();
        if roots.is_empty() {
            return None;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for id in &roots {
            let n = self.node(id)?;
            x0 = x0.min(n.x);
            y0 = y0.min(n.y);
            x1 = x1.max(n.x + n.w);
            y1 = y1.max(n.y + n.h);
        }
        self.push_undo();
        let gid = self.alloc_id(NodeKind::Frame);
        let mut g = DesignNode::new(gid.clone(), "Group".into(), NodeKind::Frame, x0, y0, (x1 - x0).max(4.0), (y1 - y0).max(4.0));
        g.fill = None;
        g.radius = 0.0;
        g.clip_content = false;
        g.layout.clip_content = false;
        g.parent = first_parent.clone();
        g.children = roots.clone();
        let index = {
            let list = self.sibling_list_mut(first_parent.as_deref())?;
            let idx = list.iter().position(|i| roots.contains(i)).unwrap_or(list.len());
            list.retain(|i| !roots.contains(i));
            list.insert(idx.min(list.len()), gid.clone());
            idx
        };
        let _ = index;
        self.nodes.push(g);
        for id in &roots {
            if let Some(n) = self.node_mut(id) {
                n.parent = Some(gid.clone());
                n.x -= x0;
                n.y -= y0;
            }
        }
        Some(gid)
    }

    pub fn frame_selection(&mut self, ids: &HashSet<String>) -> Option<String> {
        let gid = self.group_selected(ids)?;
        if let Some(n) = self.node_mut(&gid) {
            n.name = "Frame".into();
            n.fill = Some(ColorHex::rgb(0x161616));
            n.radius = 12.0;
            n.clip_content = true;
            n.layout.clip_content = true;
        }
        Some(gid)
    }

    pub fn wrap_in_section(&mut self, ids: &HashSet<String>) -> Option<String> {
        let pad = 48.0_f32;
        let gid = self.group_selected(ids)?;
        let kids = self.node(&gid).map(|n| n.children.clone()).unwrap_or_default();
        if let Some(n) = self.node_mut(&gid) {
            n.name = "Section".into();
            n.x -= pad;
            n.y -= pad;
            n.w += pad * 2.0;
            n.h += pad * 2.0;
            n.fill = Some(ColorHex::rgba(0x888888, 0.08));
            n.stroke = Some(StrokeStyle { color: ColorHex::rgba(0x888888, 0.25), width: 1.0 });
            n.radius = 16.0;
            n.clip_content = false;
            n.layout.clip_content = false;
        }
        for id in kids {
            if let Some(c) = self.node_mut(&id) {
                c.x += pad;
                c.y += pad;
            }
        }
        Some(gid)
    }

    pub fn resize_to_fit(&mut self, id: &str) -> bool {
        let Some(frame) = self.node(id).filter(|n| n.kind == NodeKind::Frame && !n.children.is_empty()).cloned() else {
            return false;
        };
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for cid in &frame.children {
            let Some(c) = self.node(cid) else { continue };
            x0 = x0.min(c.x);
            y0 = y0.min(c.y);
            x1 = x1.max(c.x + c.w);
            y1 = y1.max(c.y + c.h);
        }
        if !x0.is_finite() {
            return false;
        }
        let (px, py) = if frame.layout.mode != LayoutMode::Free {
            (frame.layout.padding_x, frame.layout.padding_y)
        } else {
            (0.0, 0.0)
        };
        self.push_undo();
        let dx = x0 - px;
        let dy = y0 - py;
        for cid in &frame.children {
            if let Some(c) = self.node_mut(cid) {
                c.x -= dx;
                c.y -= dy;
            }
        }
        if let Some(f) = self.node_mut(id) {
            f.x += dx;
            f.y += dy;
            f.w = (x1 - x0 + px * 2.0).max(8.0);
            f.h = (y1 - y0 + py * 2.0).max(8.0);
        }
        true
    }

    pub fn toggle_auto_layout(&mut self, ids: &HashSet<String>) -> Option<String> {
        let roots = self.selection_roots(ids);
        if roots.is_empty() {
            return None;
        }
        if roots.len() == 1
            && let Some(n) = self.node(&roots[0])
            && n.kind == NodeKind::Frame
        {
            let id = roots[0].clone();
            self.push_undo();
            if let Some(f) = self.node_mut(&id) {
                f.layout.mode = if f.layout.mode == LayoutMode::Free {
                    LayoutMode::Vertical
                } else {
                    LayoutMode::Free
                };
            }
            self.apply_auto_layout(&id);
            return Some(id);
        }
        let rects: Vec<Rect2> = roots.iter().filter_map(|id| self.world_rect(id)).collect();
        let horizontal = if rects.len() > 1 {
            let x0 = rects.iter().map(|r| r.x).fold(f32::INFINITY, f32::min);
            let y0 = rects.iter().map(|r| r.y).fold(f32::INFINITY, f32::min);
            let x1 = rects.iter().map(|r| r.right()).fold(f32::NEG_INFINITY, f32::max);
            let y1 = rects.iter().map(|r| r.bottom()).fold(f32::NEG_INFINITY, f32::max);
            (x1 - x0) > (y1 - y0)
        } else {
            false
        };
        let fid = self.group_selected(ids)?;
        if let Some(f) = self.node_mut(&fid) {
            f.name = "Auto Layout".into();
            f.layout.mode = if horizontal { LayoutMode::Horizontal } else { LayoutMode::Vertical };
            f.layout.gap = 12.0;
            f.padding = [16.0; 4];
            f.w += 32.0;
            f.h += 32.0;
        }
        self.apply_auto_layout(&fid);
        Some(fid)
    }

    pub fn flip_selected(&mut self, ids: &HashSet<String>, horizontal: bool) -> bool {
        let rects: Vec<(String, Rect2)> = self.selection_roots(ids).into_iter().filter_map(|id| self.world_rect(&id).map(|r| (id, r))).collect();
        if rects.is_empty() {
            return false;
        }
        let side = |f: fn(&Rect2) -> f32, pick: fn(f32, f32) -> f32, from: f32| rects.iter().map(|(_, r)| f(r)).fold(from, pick);
        let (x0, x1) = (side(|r| r.x, f32::min, f32::INFINITY), side(|r| r.right(), f32::max, f32::NEG_INFINITY));
        let (y0, y1) = (side(|r| r.y, f32::min, f32::INFINITY), side(|r| r.bottom(), f32::max, f32::NEG_INFINITY));
        self.push_undo();
        for (id, r) in &rects {
            self.mirror(id, horizontal, 0);
            if let Some(n) = self.node_mut(id) {
                if horizontal { n.x += x0 + x1 - r.right() - r.x } else { n.y += y0 + y1 - r.bottom() - r.y }
            }
        }
        true
    }

    fn mirror(&mut self, id: &str, horizontal: bool, depth: usize) {
        let Some((w, h, free, kids)) = self.node(id).map(|n| (n.w, n.h, n.layout.mode == LayoutMode::Free, n.children.clone())) else { return };
        if depth > 64 {
            return;
        }
        for c in &kids {
            self.mirror(c, horizontal, depth + 1);
            if let Some(c) = self.node_mut(c) {
                if horizontal { c.x = w - c.x - c.w } else { c.y = h - c.y - c.h }
            }
        }
        let Some(n) = self.node_mut(id) else { return };
        n.rotation = -n.rotation;
        if horizontal { n.flip_x = !n.flip_x } else { n.flip_y = !n.flip_y }
        for p in n.vector.iter_mut().flat_map(|v| &mut v.points) {
            if horizontal { p[0] = w - p[0] } else { p[1] = h - p[1] }
        }
        if let Some(g) = n.gradient.as_mut() {
            g.angle = if horizontal { -g.angle } else { 180.0 - g.angle }.rem_euclid(360.0);
        }
        if let Some([a, b, c, d]) = n.more.corners {
            n.more.corners = Some(if horizontal { [b, a, d, c] } else { [d, c, b, a] });
        }
        let along = if horizontal { LayoutMode::Horizontal } else { LayoutMode::Vertical };
        if !free && n.layout.mode == along {
            n.children.reverse();
            n.align = match n.align {
                LayoutAlign::Start => LayoutAlign::End,
                LayoutAlign::End => LayoutAlign::Start,
                a => a,
            };
        }
    }

    pub fn create_component_from_selected(&mut self, ids: &HashSet<String>) -> Option<String> {
        let roots = self.selection_roots(ids);
        if roots.is_empty() {
            return None;
        }
        if roots.len() == 1
            && let Some(n) = self.node(&roots[0])
            && n.kind == NodeKind::Frame
        {
            let id = roots[0].clone();
            self.push_undo();
            if let Some(f) = self.node_mut(&id) {
                f.is_component = true;
            }
            return Some(id);
        }
        let cid = self.frame_selection(ids)?;
        if let Some(f) = self.node_mut(&cid) {
            f.name = "Component".into();
            f.is_component = true;
        }
        Some(cid)
    }

    pub fn toggle_mask_selected(&mut self, ids: &HashSet<String>) -> bool {
        let roots = self.selection_roots(ids);
        if roots.is_empty() {
            return false;
        }
        let next = !self.node(&roots[0]).is_some_and(|n| n.is_mask);
        self.push_undo();
        for id in &roots {
            if let Some(n) = self.node_mut(id) {
                n.is_mask = next;
            }
        }
        true
    }

    pub fn ungroup_selected(&mut self, ids: &HashSet<String>) -> Vec<String> {
        let frames: Vec<String> = self
            .selection_roots(ids)
            .into_iter()
            .filter(|id| self.node(id).is_some_and(|n| n.kind == NodeKind::Frame && !n.children.is_empty()))
            .collect();
        if frames.is_empty() {
            return Vec::new();
        }
        self.push_undo();
        let mut moved = Vec::new();
        for fid in frames {
            let Some(frame) = self.node(&fid).cloned() else { continue };
            let parent = frame.parent.clone();
            for cid in &frame.children {
                if let Some(c) = self.node_mut(cid) {
                    c.parent = parent.clone();
                    c.x += frame.x;
                    c.y += frame.y;
                }
            }
            if let Some(list) = self.sibling_list_mut(parent.as_deref()) {
                let idx = list.iter().position(|i| *i == fid).unwrap_or(list.len());
                list.retain(|i| *i != fid);
                for (k, cid) in frame.children.iter().enumerate() {
                    list.insert((idx + k).min(list.len()), cid.clone());
                }
            }
            self.nodes.retain(|n| n.id != fid);
            moved.extend(frame.children);
        }
        moved
    }

    pub fn align_selected(&mut self, ids: &HashSet<String>, to: AlignTo) -> bool {
        let roots = self.selection_roots(ids);
        if roots.is_empty() {
            return false;
        }
        let rects: Vec<(String, Rect2)> = roots.iter().filter_map(|id| self.world_rect(id).map(|r| (id.clone(), r))).collect();
        let bounds = if rects.len() == 1 {
            let parent = self.node(&rects[0].0).and_then(|n| n.parent.clone());
            parent.and_then(|p| self.world_rect(&p)).unwrap_or(rects[0].1)
        } else {
            let x0 = rects.iter().map(|(_, r)| r.x).fold(f32::INFINITY, f32::min);
            let y0 = rects.iter().map(|(_, r)| r.y).fold(f32::INFINITY, f32::min);
            let x1 = rects.iter().map(|(_, r)| r.right()).fold(f32::NEG_INFINITY, f32::max);
            let y1 = rects.iter().map(|(_, r)| r.bottom()).fold(f32::NEG_INFINITY, f32::max);
            Rect2 { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
        };
        self.push_undo();
        for (id, r) in rects {
            let (dx, dy) = match to {
                AlignTo::Left => (bounds.x - r.x, 0.0),
                AlignTo::HCenter => (bounds.center()[0] - r.center()[0], 0.0),
                AlignTo::Right => (bounds.right() - r.right(), 0.0),
                AlignTo::Top => (0.0, bounds.y - r.y),
                AlignTo::VMiddle => (0.0, bounds.center()[1] - r.center()[1]),
                AlignTo::Bottom => (0.0, bounds.bottom() - r.bottom()),
            };
            if let Some(n) = self.node_mut(&id) {
                n.x += dx;
                n.y += dy;
            }
        }
        true
    }

    fn restack(&mut self, ids: &HashSet<String>, front: bool) -> bool {
        let roots = self.selection_roots(ids);
        if roots.is_empty() {
            return false;
        }
        self.push_undo();
        for id in roots.iter().rev() {
            let parent = self.node(id).and_then(|n| n.parent.clone());
            if let Some(list) = self.sibling_list_mut(parent.as_deref()) {
                list.retain(|i| i != id);
                if front { list.push(id.clone()) } else { list.insert(0, id.clone()) }
            }
            if let Some(pid) = parent {
                self.apply_auto_layout(&pid);
            }
        }
        true
    }

    pub fn bring_to_front(&mut self, ids: &HashSet<String>) -> bool {
        self.restack(ids, true)
    }

    pub fn send_to_back(&mut self, ids: &HashSet<String>) -> bool {
        self.restack(ids, false)
    }

    pub(super) fn collect_subtree(&self, id: &str, out: &mut Vec<DesignNode>, depth: usize) {
        if depth > 64 {
            return;
        }
        if let Some(n) = self.node(id) {
            out.push(n.clone());
            for c in &n.children {
                self.collect_subtree(c, out, depth + 1);
            }
        }
    }

    pub fn copy_selected_json(&self, ids: &HashSet<String>) -> Option<String> {
        let roots = self.selection_roots(ids);
        if roots.is_empty() {
            return None;
        }
        let mut nodes = Vec::new();
        for r in &roots {
            self.collect_subtree(r, &mut nodes, 0);
        }
        serde_json::to_string(&json!({"vouy_design_nodes": 1, "doc": self.id, "roots": roots, "nodes": nodes})).ok()
    }

    pub fn paste_nodes_json(&mut self, raw: &str, parent: Option<&str>, dx: f32, dy: f32) -> Result<Vec<String>, String> {
        let v: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        if v["vouy_design_nodes"].is_null() {
            return Err("clipboard does not contain Vouy design nodes".into());
        }
        let roots: Vec<String> = serde_json::from_value(v["roots"].clone()).map_err(|e| e.to_string())?;
        let nodes: Vec<DesignNode> = serde_json::from_value(v["nodes"].clone()).map_err(|e| e.to_string())?;
        let parent = parent.filter(|p| self.node(p).is_some());
        self.push_undo();
        let mut map: HashMap<String, String> = HashMap::new();
        for n in &nodes {
            map.insert(n.id.clone(), self.alloc_id(n.kind));
        }
        let mut created = Vec::new();
        for n in nodes {
            let mut c = n.clone();
            c.id = map[&n.id].clone();
            if v["doc"] != json!(self.id) || n.more.source.as_deref().is_none_or(|s| self.node(s).is_none()) {
                (c.more.source, c.more.seen) = (None, None);
            }
            c.children = n.children.iter().filter_map(|k| map.get(k).cloned()).collect();
            let is_root = roots.contains(&n.id);
            if is_root {
                c.parent = parent.map(str::to_string);
                c.x += dx;
                c.y += dy;
                created.push(c.id.clone());
            } else {
                c.parent = n.parent.as_ref().and_then(|p| map.get(p).cloned());
            }
            self.nodes.push(c.clone());
            if is_root {
                match parent {
                    Some(pid) => {
                        if let Some(p) = self.node_mut(pid) {
                            p.children.push(c.id.clone());
                        }
                    }
                    None => self.root_ids.push(c.id.clone()),
                }
            }
        }
        if let Some(pid) = parent {
            self.apply_auto_layout(pid);
        }
        Ok(created)
    }

    pub fn inspect_tree(&self) -> Value {
        fn build(doc: &DesignDocument, id: &str, depth: usize) -> Value {
            if depth > 64 {
                return Value::Null;
            }
            let Some(n) = doc.node(id) else { return Value::Null };
            let children: Vec<Value> = n.children.iter().map(|c| build(doc, c, depth + 1)).collect();
            json!({
                "id": n.id,
                "name": n.name,
                "kind": n.kind,
                "x": n.x,
                "y": n.y,
                "w": n.w,
                "h": n.h,
                "radius": n.radius,
                "opacity": n.opacity,
                "visible": n.visible,
                "locked": n.locked,
                "fill": n.fill.map(ColorHex::to_hex),
                "stroke": n.stroke.map(|s| json!({"color": s.color.to_hex(), "width": s.width})),
                "layout": n.layout,
                "rotation": n.rotation,
                "clip_content": n.clip_content,
                "padding": n.padding,
                "align": n.align.key(),
                "gradient": n.gradient,
                "shadow": n.shadow,
                "blur": n.blur,
                "motion": n.motion,
                "image_src": n.image_src,
                "is_component": n.is_component,
                "is_mask": n.is_mask,
                "flip_x": n.flip_x,
                "flip_y": n.flip_y,
                "text": n.text,
                "vector": n.vector,
                "children": children,
            })
        }
        json!({
            "id": self.id,
            "name": self.name,
            "node_count": self.nodes.len(),
            "roots": self.root_ids.iter().map(|id| build(self, id, 0)).collect::<Vec<_>>(),
        })
    }

    pub fn apply_agent_command(&mut self, cmd: &Value) -> Result<Value, String> {
        let mut cmd = cmd.clone();
        let action = cmd["action"].as_str().ok_or("missing action")?.to_string();
        let action = action.as_str();
        let mut unknown = vec![];
        if matches!(action, "create" | "update") {
            super::extras::tidy_fields(&mut cmd, &mut unknown);
        }
        let cmd = &cmd;
        let said = |mut v: Value| {
            if !unknown.is_empty() {
                v["ignored"] = json!(unknown);
            }
            v
        };
        match action {
            "inspect" | "tree" => Ok(self.inspect_tree()),
            "create" => {
                let named = cmd["kind"].as_str().unwrap_or("rect");
                let shape = match named {
                    "polygon" | "star" | "triangle" | "hexagon" => Some(Shape {
                        sides: cmd["sides"].as_u64().unwrap_or(match named { "star" => 5, "hexagon" => 6, _ => 3 }).clamp(3, 60) as u8,
                        inner: cmd["inner"].as_f64().unwrap_or(if named == "star" { 0.45 } else { 1.0 }) as f32,
                    }),
                    _ => None,
                };
                let kind = match named {
                    _ if shape.is_some() => NodeKind::Vector,
                    "frame" => NodeKind::Frame,
                    "rect" | "rectangle" => NodeKind::Rect,
                    "ellipse" | "circle" => NodeKind::Ellipse,
                    "text" => NodeKind::Text,
                    "vector" | "path" => NodeKind::Vector,
                    "line" => NodeKind::Line,
                    "image" => NodeKind::Image,
                    "solid" | "3d" => NodeKind::Rect,
                    other => return Err(format!("unknown node kind: {other}")),
                };
                let parent = cmd["parent"].as_str();
                if let Some(p) = parent
                    && self.node(p).is_none()
                {
                    return Err(format!("parent not found: {p}"));
                }
                let words = || cmd["text"].as_str().filter(|_| kind == NodeKind::Text).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(28).collect::<String>()).filter(|t| !t.is_empty());
                let solid = || cmd["solid"]["shape"].as_str().filter(|s| !s.is_empty()).map(|s| s[..1].to_uppercase() + &s[1..]).or_else(|| matches!(cmd["kind"].as_str(), Some("solid" | "3d")).then(|| "3D shape".to_string()));
                let name = cmd["name"].as_str().map(str::to_string).or_else(words).or_else(solid);
                let x = cmd["x"].as_f64().unwrap_or(80.0) as f32;
                let y = cmd["y"].as_f64().unwrap_or(80.0) as f32;
                let w = cmd["w"].as_f64().unwrap_or(match kind {
                    NodeKind::Frame => 390.0,
                    NodeKind::Text => 180.0,
                    _ => 160.0,
                }) as f32;
                let fitted = (kind == NodeKind::Text && (cmd["w"].is_null() || cmd["h"].is_null()))
                    .then(|| {
                        let mut n = DesignNode::new(String::new(), String::new(), kind, 0.0, 0.0, 4.0, 4.0);
                        n.more.patch(cmd)?;
                        let t = n.text.get_or_insert_with(TextProps::default);
                        t.content = cmd["text"].as_str().unwrap_or("Heading").to_string();
                        t.font_size = cmd["font_size"].as_f64().map_or(t.font_size, |v| (v as f32).clamp(6.0, 480.0));
                        t.font_weight = cmd["font_weight"].as_u64().map_or(t.font_weight, |v| v as u16);
                        t.line_height = cmd["line_height"].as_f64().map_or(t.line_height, |v| (v as f32).clamp(0.7, 3.0));
                        let face = n.face().ok_or("no words")?;
                        Ok::<_, String>(text_size(&n.words(), &face, cmd["w"].as_f64().map(|w| w as f32)))
                    })
                    .transpose()?;
                let (w, fit_h) = match fitted {
                    Some([fw, fh]) => (if cmd["w"].is_null() { fw } else { w }, Some(fh as f64)),
                    None => (w, None),
                };
                let h = cmd["h"].as_f64().or(fit_h).unwrap_or(match kind {
                    NodeKind::Frame => 640.0,
                    NodeKind::Text => 32.0,
                    NodeKind::Line => 4.0,
                    _ => 100.0,
                }) as f32;
                let name = name.or_else(|| shape.map(|_| { let mut c = named.chars(); c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default() }));
                let id = self.create_node(parent, kind, name, x, y, w, h);
                if let (Some(shape), Some(n)) = (shape, self.node_mut(&id)) {
                    n.more.shape = Some(shape);
                    (n.fill, n.stroke) = (Some(ColorHex::rgb(0x737373)), None);
                }
                if let Some(n) = self.node_mut(&id).filter(|_| kind == NodeKind::Rect) {
                    n.radius = 0.0;
                }
                if matches!(named, "solid" | "3d")
                    && let Some(n) = self.node_mut(&id)
                {
                    (n.more.form, n.stroke) = (Some(Default::default()), None);
                }
                if let Err(e) = self.patch_node_fields(&id, cmd) {
                    self.delete_nodes(&HashSet::from([id]));
                    return Err(e);
                }
                let mut inside = vec![];
                for child in cmd["children"].as_array().into_iter().flatten().filter(|c| c.is_object()) {
                    let mut child = child.clone();
                    child["action"] = json!("create");
                    child["parent"] = json!(id);
                    let res = self.apply_agent_command(&child).map_err(|e| format!("{e} (inside {id}, which was made)"))?;
                    inside.push(if res["children"].is_array() { json!({"id": res["id"], "children": res["children"]}) } else { res["id"].clone() });
                }
                self.apply_auto_layout(&id);
                if let Some(pid) = parent {
                    self.apply_auto_layout(pid);
                }
                Ok(said(if inside.is_empty() { json!({"ok": true, "id": id}) } else { json!({"ok": true, "id": id, "children": inside}) }))
            }
            "update" => {
                let id = cmd["id"].as_str().ok_or("missing id")?;
                if self.node(id).is_none() {
                    return Err(format!("node not found: {id}"));
                }
                self.push_undo();
                let Some(was) = self.node(id).cloned() else { return Err(format!("node not found: {id}")) };
                if let Err(e) = self.patch_node_fields(id, cmd) {
                    if let Some(n) = self.node_mut(id) {
                        *n = was;
                    }
                    return Err(e);
                }
                if cmd["points"].is_null() {
                    self.after_resize(id, [was.w, was.h]);
                }
                let reflow = ["text", "font_size", "font_weight", "w", "line_height", "font", "tracking", "uppercase"].iter().any(|k| !cmd[*k].is_null()) && cmd["h"].is_null();
                if reflow && let Some(n) = self.node_mut(id) {
                    let natural = |n: &DesignNode| n.face().map(|f| text_size(&n.words(), &f, None)[0]);
                    if cmd["w"].is_null()
                        && n.kind == NodeKind::Text
                        && let (Some(before), Some(now)) = (natural(&was), natural(n))
                        && (before - was.w).abs() < 2.0
                    {
                        n.w = now;
                    }
                    if let Some(h) = n.words_height() {
                        n.h = h;
                    }
                }
                let parent = self.node(id).and_then(|n| n.parent.clone());
                self.apply_auto_layout(id);
                if let Some(pid) = parent {
                    self.apply_auto_layout(&pid);
                }
                Ok(said(json!({"ok": true, "id": id})))
            }
            "effect" => {
                let made = super::looks::make(cmd)?;
                let name = made.name.clone();
                self.effects.retain(|e| !super::looks::same(&e.name, &name));
                self.effects.push(made.clone());
                #[cfg(not(test))]
                super::looks::keep(made)?;
                Ok(json!({"ok": true, "effect": name}))
            }
            "animate" => {
                let ids: Vec<String> = match (cmd["ids"].as_array(), cmd["id"].as_str()) {
                    (Some(a), _) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
                    (None, Some(id)) => vec![id.to_string()],
                    _ => self.root_ids.clone(),
                };
                let preset = match cmd["preset"].as_str().or(cmd["motion"].as_str()) {
                    Some(s) => MotionPreset::parse(s).ok_or_else(|| format!("unknown motion {s:?}"))?,
                    None => MotionPreset::SlideUp,
                };
                self.push_undo();
                Ok(json!({"ok": true, "animated": self.animate(&ids, preset)}))
            }
            "delete" => {
                let id = cmd["id"].as_str().ok_or("missing id")?;
                let mut set = HashSet::new();
                set.insert(id.to_string());
                if !self.delete_nodes(&set) {
                    return Err(format!("node not found: {id}"));
                }
                Ok(json!({"ok": true, "deleted": id}))
            }
            "group" | "ungroup" | "frame_selection" | "align" | "bring_to_front" | "send_to_back" | "copy" | "flip" | "create_component" | "toggle_mask" => {
                let ids: HashSet<String> = match (cmd["ids"].as_array(), cmd["id"].as_str()) {
                    (Some(a), _) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
                    (None, Some(id)) => HashSet::from([id.to_string()]),
                    _ => return Err("missing id or ids".into()),
                };
                match action {
                    "group" => self.group_selected(&ids).map(|id| json!({"ok": true, "id": id})).ok_or_else(|| "nothing to group".into()),
                    "frame_selection" => self.frame_selection(&ids).map(|id| json!({"ok": true, "id": id})).ok_or_else(|| "nothing to frame".into()),
                    "ungroup" => Ok(json!({"ok": true, "ids": self.ungroup_selected(&ids)})),
                    "align" => {
                        let to = cmd["to"].as_str().and_then(AlignTo::parse).ok_or("align needs `to`: left|center|right|top|middle|bottom")?;
                        Ok(json!({"ok": self.align_selected(&ids, to)}))
                    }
                    "bring_to_front" => Ok(json!({"ok": self.bring_to_front(&ids)})),
                    "send_to_back" => Ok(json!({"ok": self.send_to_back(&ids)})),
                    "flip" => {
                        let horiz = cmd["axis"].as_str().unwrap_or("horizontal") != "vertical";
                        Ok(json!({"ok": self.flip_selected(&ids, horiz)}))
                    }
                    "create_component" => self.create_component_from_selected(&ids).map(|id| json!({"ok": true, "id": id})).ok_or_else(|| "nothing to convert".into()),
                    "toggle_mask" => Ok(json!({"ok": self.toggle_mask_selected(&ids)})),
                    _ => self.copy_selected_json(&ids).map(|j| json!({"ok": true, "json": j})).ok_or_else(|| "nothing to copy".into()),
                }
            }
            "duplicate" => {
                let id = cmd["id"].as_str().filter(|i| self.node(i).is_some()).ok_or("duplicate needs the `id` of a layer")?.to_string();
                let count = cmd["count"].as_u64().unwrap_or(1).clamp(1, 200);
                let (dx, dy) = (cmd["dx"].as_f64().unwrap_or(24.0) as f32, cmd["dy"].as_f64().unwrap_or(24.0) as f32);
                self.push_undo();
                let parent = match cmd.get("parent") {
                    Some(p) => {
                        let p = p.as_str().map(str::to_string);
                        if p.as_ref().is_some_and(|p| self.node(p).is_none_or(|n| n.kind != NodeKind::Frame) || self.within(p, &id)) {
                            return Err("that `parent` cannot hold it".into());
                        }
                        Some(p)
                    }
                    None => None,
                };
                let name = self.node(&id).map(|n| n.name.clone()).unwrap_or_default();
                let mut made = vec![];
                for i in 1..=count {
                    let Some(new) = self.clone_subtree(&id, parent.clone(), dx * i as f32, dy * i as f32) else { break };
                    if let Some(n) = self.node_mut(&new) {
                        n.name = name.clone();
                        if let Some(x) = cmd["x"].as_f64() { n.x = x as f32 + dx * (i - 1) as f32 * if count > 1 { 1.0 } else { 0.0 } }
                        if let Some(y) = cmd["y"].as_f64() { n.y = y as f32 + dy * (i - 1) as f32 * if count > 1 { 1.0 } else { 0.0 } }
                    }
                    made.push(new);
                }
                if let Some(p) = self.node(&id).and_then(|n| n.parent.clone()) {
                    self.apply_auto_layout(&p);
                }
                if let Some(Some(p)) = parent {
                    self.apply_auto_layout(&p);
                }
                let kids: Vec<Value> = made.iter().map(|m| self.id_tree(m)).collect();
                Ok(json!({"ok": true, "id": made.first(), "ids": made, "made": kids}))
            }
            "move" => {
                let id = cmd["id"].as_str().filter(|i| self.node(i).is_some()).ok_or("move needs the `id` of a layer")?;
                self.push_undo();
                if !self.move_into(id, cmd["parent"].as_str(), cmd["index"].as_u64().map(|i| i as usize)) {
                    return Err("that `parent` cannot hold it: use the id of a frame that is not inside it, or null for the page".into());
                }
                if let Some(n) = self.node_mut(id) {
                    if let Some(x) = cmd["x"].as_f64() { n.x = x as f32 }
                    if let Some(y) = cmd["y"].as_f64() { n.y = y as f32 }
                }
                if let Some(p) = cmd["parent"].as_str() {
                    self.apply_auto_layout(p);
                }
                Ok(json!({"ok": true, "id": id}))
            }
            "distribute" | "tidy" => {
                let ids: HashSet<String> = cmd["ids"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
                let ok = if action == "tidy" { self.tidy(&ids, cmd["gap"].as_f64().unwrap_or(24.0) as f32) } else { self.distribute(&ids, !cmd["axis"].as_str().unwrap_or("horizontal").starts_with('v')) };
                if ok { Ok(json!({"ok": true})) } else { Err(format!("{action} needs `ids` of at least {} layers", if action == "tidy" { 2 } else { 3 })) }
            }
            "recolor" => {
                let pick = |k: &str| cmd[k].as_str().and_then(ColorHex::parse).ok_or_else(|| format!("recolor needs a color in `{k}`"));
                let (from, to) = (pick("from")?, pick("to")?);
                let uses = self.uses_of(from.rgb);
                if uses.is_empty() {
                    return Err(format!("{} is not used on this page", from.to_hex()));
                }
                self.push_undo();
                self.paint_uses(&uses, to.rgb);
                Ok(json!({"ok": true, "changed": uses.len()}))
            }
            "instance" => {
                let id = cmd["id"].as_str().filter(|i| self.node(i).is_some_and(|n| n.is_component)).ok_or("instance needs the `id` of a component. Make one with create_component.")?;
                let parent = cmd["parent"].as_str();
                if parent.is_some_and(|p| self.node(p).is_none_or(|n| n.kind != NodeKind::Frame)) {
                    return Err("parent not found".into());
                }
                let at = cmd["x"].as_f64().zip(cmd["y"].as_f64()).map(|(x, y)| [x as f32, y as f32]).or(parent.map(|_| [0.0, 0.0]));
                let new = self.create_instance(id, parent, at).ok_or("a component cannot hold its own copy")?;
                Ok(json!({"ok": true, "id": new, "children": self.id_tree(&new)["children"]}))
            }
            "combine" => {
                let ids: HashSet<String> = cmd["ids"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
                let how = cmd["mode"].as_str().and_then(super::arrange::Join::parse).ok_or("combine needs `mode`: union, subtract, intersect or exclude")?;
                let id = self.join_shapes(&ids, how)?;
                Ok(json!({"ok": true, "id": id}))
            }
            "detach" => {
                let id = cmd["id"].as_str().unwrap_or_default();
                if self.detach(id) { Ok(json!({"ok": true, "id": id})) } else { Err(format!("{id:?} is not a copy of a component")) }
            }
            "auto_layout" => {
                let ids: HashSet<String> = match (cmd["ids"].as_array(), cmd["id"].as_str()) {
                    (Some(a), _) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
                    (None, Some(id)) => HashSet::from([id.to_string()]),
                    _ => return Err("missing id or ids".into()),
                };
                if let Some(id) = cmd["id"].as_str()
                    && self.node(id).is_some_and(|n| n.kind == NodeKind::Frame)
                    && (cmd.get("mode").is_some() || cmd.get("layout_mode").is_some() || cmd.get("gap").is_some() || cmd.get("padding").is_some() || cmd.get("align").is_some())
                {
                    self.push_undo();
                    let mut patch = cmd.clone();
                    if let Some(m) = cmd["mode"].as_str() {
                        patch["layout_mode"] = Value::String(m.to_string());
                    }
                    self.patch_node_fields(id, &patch)?;
                    self.apply_auto_layout(id);
                    Ok(json!({"ok": true, "id": id}))
                } else {
                    self.toggle_auto_layout(&ids).map(|id| json!({"ok": true, "id": id})).ok_or_else(|| "nothing to lay out".into())
                }
            }
            "motion" | "gradient" | "shadow" => {
                let ids: Vec<String> = match (cmd["ids"].as_array(), cmd["id"].as_str()) {
                    (Some(a), _) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
                    (None, Some(id)) => vec![id.to_string()],
                    _ => return Err("missing id or ids".into()),
                };
                if ids.is_empty() {
                    return Err("missing id or ids".into());
                }
                self.push_undo();
                let payload = if cmd.get(action).is_some() {
                    cmd.clone()
                } else {
                    json!({ action: cmd })
                };
                for id in &ids {
                    if self.node(id).is_some() {
                        self.patch_node_fields(id, &payload)?;
                    }
                }
                Ok(json!({"ok": true, "ids": ids}))
            }
            "rename_layers" => {
                let mut pairs: Vec<(String, String)> = Vec::new();
                if let Some(map) = cmd["names"].as_object() {
                    for (k, v) in map {
                        if let Some(name) = v.as_str() {
                            pairs.push((k.clone(), name.to_string()));
                        }
                    }
                } else if let Some(arr) = cmd["updates"].as_array() {
                    for item in arr {
                        if let (Some(id), Some(name)) = (item["id"].as_str(), item["name"].as_str()) {
                            pairs.push((id.to_string(), name.to_string()));
                        }
                    }
                }
                if pairs.is_empty() {
                    return Err("rename_layers needs `names` map or `updates` array".into());
                }
                self.push_undo();
                let mut count = 0usize;
                for (id, name) in pairs {
                    if let Some(n) = self.node_mut(&id) {
                        n.name = name;
                        count += 1;
                    }
                }
                Ok(json!({"ok": true, "renamed": count}))
            }
            "paste" => {
                let raw = cmd["json"].as_str().ok_or("missing json")?;
                let dx = cmd["dx"].as_f64().unwrap_or(24.0) as f32;
                let dy = cmd["dy"].as_f64().unwrap_or(24.0) as f32;
                let ids = self.paste_nodes_json(raw, cmd["parent"].as_str(), dx, dy)?;
                Ok(json!({"ok": true, "ids": ids}))
            }
            "export" => {
                let id = cmd["id"].as_str();
                let code = match cmd["format"].as_str().unwrap_or("svg") {
                    "svg" => super::export::to_svg(self, id),
                    "xml" => super::export::to_xml(self, id),
                    "tsx" | "framer" | "motion" => super::export::to_framer_motion_tsx(self, id),
                    "html" | "css" => super::export::to_html_css(self, id),
                    other => return Err(format!("unknown export format: {other}")),
                };
                Ok(json!({"ok": true, "code": code}))
            }
            "import_xml" => {
                let xml = cmd["xml"].as_str().ok_or("missing xml")?;
                let imported = super::export::from_xml(xml)?;
                self.push_undo();
                let ids = self.merge_document(imported);
                Ok(json!({"ok": true, "ids": ids}))
            }
            other => Err(format!("unknown action: {other}")),
        }
    }

    fn id_tree(&self, id: &str) -> Value {
        let Some(n) = self.node(id) else { return Value::Null };
        if n.children.is_empty() {
            return json!({"id": id, "name": n.name});
        }
        json!({"id": id, "name": n.name, "children": n.children.iter().map(|c| self.id_tree(c)).collect::<Vec<_>>()})
    }

    pub(super) fn same_step<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.one_step, true);
        let out = f(self);
        self.one_step = outer;
        out
    }

    pub fn merge_document(&mut self, other: DesignDocument) -> Vec<String> {
        let roots = other.root_ids.clone();
        let payload = json!({"vouy_design_nodes": 1, "roots": roots, "nodes": other.nodes});
        self.paste_nodes_json_no_undo(&payload.to_string())
    }

    fn paste_nodes_json_no_undo(&mut self, raw: &str) -> Vec<String> {
        let depth = self.undo_stack.len();
        let ids = self.paste_nodes_json(raw, None, 0.0, 0.0).unwrap_or_default();
        if self.undo_stack.len() > depth {
            self.undo_stack.pop();
        }
        ids
    }

    pub fn carry_effects(&mut self, looks: &[super::looks::Look]) {
        for l in looks {
            if let Some(e) = super::looks::find(self, &l.effect).filter(|e| e.own && !self.effects.iter().any(|o| super::looks::same(&o.name, &e.name))) {
                self.effects.push(e);
            }
        }
    }

    pub fn outline(&self, ids: &[String], depth: usize) -> Value {
        fn build(doc: &DesignDocument, id: &str, left: usize) -> Value {
            let Some(n) = doc.node(id) else { return Value::Null };
            let mut o = json!({"id": n.id, "name": n.name, "kind": n.kind, "x": n.x.round(), "y": n.y.round(), "w": n.w.round(), "h": n.h.round()});
            let mut put = |k: &str, v: Value| o[k] = v;
            if let Some(c) = n.fill { put("fill", json!(c.to_hex())) }
            if let Some(s) = n.stroke { put("stroke", json!(format!("{} {}", s.color.to_hex(), trim_f(s.width)))) }
            if n.radius > 0.0 { put("radius", json!(n.radius)) }
            if n.opacity < 1.0 { put("opacity", json!(n.opacity)) }
            if !n.visible { put("visible", json!(false)) }
            if n.locked { put("locked", json!(true)) }
            if n.rotation != 0.0 { put("rotation", json!(n.rotation)) }
            if let Some(g) = n.gradient { put("gradient", json!({"angle": g.angle, "from": g.from.to_hex(), "to": g.to.to_hex()})) }
            if let Some(s) = n.shadow { put("shadow", json!(s)) }
            if n.motion.preset != MotionPreset::None { put("motion", json!(n.motion.preset.key())) }
            if let Some(src) = &n.image_src { put("image_src", json!(src.chars().take(160).collect::<String>())) }
            if let Some(t) = n.text.as_ref().filter(|_| n.kind == NodeKind::Text) {
                put("text", json!(t.content));
                put("type", json!(format!("{} {} line {}", trim_f(t.font_size), t.font_weight, trim_f(t.line_height))));
            }
            if n.is_component { put("is_component", json!(true)) }
            if n.is_mask { put("is_mask", json!(true)) }
            if let Value::Object(more) = json!(n.more) {
                for (k, v) in more.into_iter().filter(|(k, _)| k != "seen" && k != "looks") {
                    put(match k.as_str() { "source" => "copy_of", "form" => "solid", k => k }, v);
                }
            }
            if !n.more.looks.is_empty() { put("effects", n.more.looks.iter().map(|l| super::looks::told(l, doc)).collect()) }
            if n.kind == NodeKind::Frame && n.layout.mode != LayoutMode::Free {
                put("layout", json!({"mode": n.layout.mode, "gap": n.layout.gap, "padding": n.effective_padding(), "align": n.align.key(), "cross": n.layout.cross.key(), "hug": n.layout.hug}));
            }
            if !n.children.is_empty() {
                if left == 0 { put("more_children", json!(n.children.len())) } else { put("children", n.children.iter().map(|c| build(doc, c, left - 1)).collect()) }
            }
            o
        }
        Value::Array(ids.iter().map(|i| build(self, i, depth)).filter(|v| !v.is_null()).collect())
    }

    fn patch_node_fields(&mut self, id: &str, cmd: &Value) -> Result<(), String> {
        if let Some(v) = cmd.get("effects") {
            let looks = super::looks::read_looks(v, self)?;
            self.carry_effects(&looks);
            if let Some(n) = self.node_mut(id) {
                n.more.looks = looks;
            }
        }
        if let Some(v) = cmd.get("solid")
            && let Some(n) = self.node_mut(id)
        {
            n.more.form = if v.is_null() {
                None
            } else {
                let mut f = n.more.form.unwrap_or_default();
                f.patch(v)?;
                Some(f)
            };
        }
        let Some(node) = self.node_mut(id) else { return Err(format!("node not found: {id}")) };
        if let Some(v) = cmd["name"].as_str() {
            node.name = v.to_string();
        }
        if let Some(v) = cmd["x"].as_f64() {
            node.x = v as f32;
        }
        if let Some(v) = cmd["y"].as_f64() {
            node.y = v as f32;
        }
        if let Some(v) = cmd["w"].as_f64() {
            node.w = (v as f32).max(4.0);
        }
        if let Some(v) = cmd["h"].as_f64() {
            node.h = (v as f32).max(4.0);
        }
        if let Some(v) = cmd["radius"].as_f64() {
            node.radius = (v as f32).max(0.0);
        }
        if let Some(v) = cmd["opacity"].as_f64() {
            node.opacity = (v as f32).clamp(0.0, 1.0);
        }
        if let Some(v) = cmd["visible"].as_bool() {
            node.visible = v;
        }
        if let Some(v) = cmd["locked"].as_bool() {
            node.locked = v;
        }
        if let Some(v) = cmd["is_component"].as_bool() {
            node.is_component = v;
        }
        if let Some(v) = cmd["is_mask"].as_bool() {
            node.is_mask = v;
        }
        if let Some(v) = cmd["flip_x"].as_bool() {
            node.flip_x = v;
        }
        if let Some(v) = cmd["flip_y"].as_bool() {
            node.flip_y = v;
        }
        if let Some(fill) = cmd.get("fill") {
            if fill.is_null() {
                node.fill = None;
            } else if let Some(s) = fill.as_str() {
                node.fill = color_or_none(s)?;
            }
        }
        if cmd.get("stroke").is_some_and(Value::is_null) {
            node.stroke = None;
        }
        if let Some(s) = cmd["stroke"].as_str() {
            let width = node.stroke.map_or(1.5, |s| s.width);
            node.stroke = color_or_none(s)?.map(|color| StrokeStyle { color, width });
        }
        if let (Some(w), Some(s)) = (cmd["stroke_width"].as_f64(), node.stroke.as_mut()) {
            s.width = (w as f32).max(0.5);
        }
        if let Some(txt) = cmd["text"].as_str() {
            let entry = node.text.get_or_insert_with(TextProps::default);
            entry.content = txt.to_string();
        }
        if let Some(sz) = cmd["font_size"].as_f64() {
            let entry = node.text.get_or_insert_with(TextProps::default);
            entry.font_size = (sz as f32).clamp(6.0, 480.0);
        }
        if let Some(wt) = cmd["font_weight"].as_u64() {
            let entry = node.text.get_or_insert_with(TextProps::default);
            entry.font_weight = wt as u16;
        }
        if let Some(v) = cmd["line_height"].as_f64() {
            let entry = node.text.get_or_insert_with(TextProps::default);
            entry.line_height = (v as f32).clamp(0.7, 3.0);
        }
        if let Some(a) = cmd["text_align"].as_str() {
            let entry = node.text.get_or_insert_with(TextProps::default);
            entry.align = match a {
                "center" => TextAlignMode::Center,
                "right" | "end" => TextAlignMode::Right,
                _ => TextAlignMode::Left,
            };
        }
        if let Some(v) = cmd["hug"].as_bool() {
            node.layout.hug = v;
        }
        if let Some(v) = cmd["cross"].as_str().and_then(CrossAlign::parse) {
            node.layout.cross = v;
        }
        if let Some(mode) = cmd["layout_mode"].as_str() {
            node.layout.mode = match mode {
                "horizontal" | "row" => LayoutMode::Horizontal,
                "vertical" | "col" | "column" => LayoutMode::Vertical,
                _ => LayoutMode::Free,
            };
        }
        if let Some(g) = cmd["gap"].as_f64() {
            node.layout.gap = (g as f32).max(0.0);
        }
        if let Some(px) = cmd["padding_x"].as_f64() {
            node.layout.padding_x = (px as f32).max(0.0);
        }
        if let Some(py) = cmd["padding_y"].as_f64() {
            node.layout.padding_y = (py as f32).max(0.0);
        }
        if let Some(v) = cmd["rotation"].as_f64() {
            node.rotation = v as f32;
        }
        if let Some(v) = cmd["clip_content"].as_bool() {
            node.clip_content = v;
            node.layout.clip_content = v;
        }
        if let Some(v) = cmd["blur"].as_f64() {
            node.blur = (v as f32).max(0.0);
        }
        if let Some(v) = cmd["align"].as_str().and_then(LayoutAlign::parse) {
            node.align = v;
        }
        if let Some(v) = cmd["padding"].as_f64() {
            let p = (v as f32).max(0.0);
            node.set_padding([p; 4]);
        } else if let Some(a) = cmd["padding"].as_array() {
            let vals: Vec<f32> = a.iter().filter_map(|v| v.as_f64()).map(|v| (v as f32).max(0.0)).collect();
            let to = match vals.as_slice() {
                [a] => [*a; 4],
                [v, h] => [*v, *h, *v, *h],
                [t, r, b, l] => [*t, *r, *b, *l],
                _ => node.effective_padding(),
            };
            node.set_padding(to);
        }
        if let Some(src) = cmd["image_src"].as_str() {
            node.image_src = Some(src.to_string());
        }
        if let Some(g) = cmd.get("gradient") {
            if g.is_null() {
                node.gradient = None;
            } else {
                let base = node.gradient.unwrap_or_else(|| GradientFill::from_color(node.fill.unwrap_or(ColorHex::rgb(0x262626))));
                node.gradient = Some(GradientFill {
                    angle: g["angle"].as_f64().map(|v| v as f32).unwrap_or(base.angle),
                    from: g["from"].as_str().and_then(ColorHex::parse).unwrap_or(base.from),
                    to: g["to"].as_str().and_then(ColorHex::parse).unwrap_or(base.to),
                });
            }
        }
        if let Some(sh) = cmd.get("shadow") {
            if sh.is_null() {
                node.shadow = None;
            } else {
                let base = node.shadow.unwrap_or_default();
                node.shadow = Some(ShadowEffect {
                    x: sh["x"].as_f64().map(|v| v as f32).unwrap_or(base.x),
                    y: sh["y"].as_f64().map(|v| v as f32).unwrap_or(base.y),
                    blur: sh["blur"].as_f64().map(|v| (v as f32).max(0.0)).unwrap_or(base.blur),
                    color: sh["color"].as_str().and_then(ColorHex::parse).unwrap_or(base.color),
                    opacity: sh["opacity"].as_f64().map(|v| (v as f32).clamp(0.0, 1.0)).unwrap_or(base.opacity),
                    spread: sh["spread"].as_f64().map(|v| v as f32).unwrap_or(base.spread),
                    inset: sh["inset"].as_bool().unwrap_or(base.inset),
                });
            }
        }
        if let Some(m) = cmd.get("motion") {
            if m.is_null() {
                node.motion = MotionSpec::default();
            } else {
                let base = node.motion;
                node.motion = MotionSpec {
                    delay_ms: m["delay_ms"].as_u64().map(|v| v.min(20_000) as u32).unwrap_or(base.delay_ms),
                    preset: m.as_str().or(m["preset"].as_str()).and_then(MotionPreset::parse).unwrap_or(base.preset),
                    duration_ms: m["duration_ms"].as_u64().map(|v| v as u32).unwrap_or(base.duration_ms),
                    stiffness: m["stiffness"].as_f64().map(|v| v as f32).unwrap_or(base.stiffness),
                    damping: m["damping"].as_f64().map(|v| v as f32).unwrap_or(base.damping),
                    hover_scale: m["hover_scale"].as_f64().map(|v| v as f32).unwrap_or(base.hover_scale),
                    hover_y: m["hover_y"].as_f64().map(|v| v as f32).unwrap_or(base.hover_y),
                };
            }
        }
        if let Some(pts) = cmd["points"].as_array() {
            let parsed: Vec<[f32; 2]> = pts
                .iter()
                .filter_map(|p| {
                    let a = p.as_array()?;
                    Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32])
                })
                .collect();
            if !parsed.is_empty() {
                let entry = node.vector.get_or_insert_with(VectorProps::default);
                entry.points = parsed;
            }
        }
        if let (Some(v), Some(p)) = (cmd["closed"].as_bool(), node.vector.as_mut()) {
            p.closed = v;
        }
        node.more.patch(cmd)?;
        node.redraw_shape();
        Ok(())
    }

}

fn color_or_none(s: &str) -> Result<Option<ColorHex>, String> {
    if matches!(s.trim().to_ascii_lowercase().as_str(), "none" | "transparent" | "") {
        return Ok(None);
    }
    ColorHex::parse(s).map(Some).ok_or_else(|| format!("{s:?} is not a color. Use #RRGGBB, #RRGGBBAA or null."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_crud_and_undo_redo() {
        let mut doc = DesignDocument::empty("Spec");
        let res = doc.apply_agent_command(&json!({
            "action": "create",
            "kind": "frame",
            "name": "Card",
            "x": 100,
            "y": 100,
            "w": 320,
            "h": 200,
            "layout_mode": "vertical",
            "gap": 10,
            "padding_x": 16,
            "padding_y": 16
        })).unwrap();
        let frame_id = res["id"].as_str().unwrap().to_string();

        let c1 = doc.apply_agent_command(&json!({
            "action": "create",
            "kind": "rect",
            "parent": frame_id,
            "w": 288,
            "h": 40,
            "fill": "#262626"
        })).unwrap()["id"].as_str().unwrap().to_string();
        let c2 = doc.apply_agent_command(&json!({
            "action": "create",
            "kind": "text",
            "parent": frame_id,
            "w": 288,
            "h": 24,
            "text": "Hello Vouy"
        })).unwrap()["id"].as_str().unwrap().to_string();

        assert_eq!(doc.node(&c1).unwrap().y, 16.0);
        assert_eq!(doc.node(&c2).unwrap().y, 66.0);
        assert_eq!(doc.world_rect(&c2).unwrap().y, 166.0);

        assert_eq!(doc.hit_test_smart([120.0, 175.0], 0.0, true, None).as_deref(), Some(c2.as_str()));

        assert!(doc.undo());
        assert!(doc.node(&c2).is_none());
        assert!(doc.redo());
        assert!(doc.node(&c2).is_some());

        let svg = crate::design::export::to_svg(&doc, None);
        assert!(svg.starts_with("<svg ") && svg.contains(&c1) && svg.contains("Hello Vouy"));
    }

    #[test]
    fn no_padding_means_none() {
        let mut doc = DesignDocument::empty("Pad");
        let id = doc.apply_agent_command(&json!({"action": "create", "kind": "frame", "layout_mode": "vertical", "padding": 0, "children": [{"kind": "rect", "w": 40, "h": 40}]})).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(doc.node(&id).unwrap().effective_padding(), [0.0; 4]);
        let child = doc.node(&id).unwrap().children[0].clone();
        assert_eq!(doc.node(&child).map(|c| (c.x, c.y)), Some((0.0, 0.0)));
    }

    #[test]
    fn a_card_comes_whole_with_what_is_in_it() {
        let mut doc = DesignDocument::empty("Card");
        let made = doc
            .apply_agent_command(&json!({"action": "create", "kind": "frame", "layout_mode": "vertical", "padding": 10, "gap": 6, "hug": true, "children": [
                {"kind": "rect", "w": 100, "h": 50},
                {"kind": "frame", "layout_mode": "horizontal", "padding": 0, "hug": true, "children": [{"kind": "rect", "w": 30, "h": 30}]},
            ]}))
            .unwrap();
        let card = doc.node(made["id"].as_str().unwrap()).unwrap();
        assert_eq!((card.w, card.h), (120.0, 106.0));
        assert_eq!(made["children"][1]["children"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn color_hex_parsing() {
        assert_eq!(ColorHex::parse("#fff").unwrap().to_hex(), "#FFFFFF");
        assert_eq!(ColorHex::parse("0a0a0a").unwrap().to_hex(), "#0A0A0A");
        assert_eq!(ColorHex::parse("#3b82f680").unwrap().to_hex(), "#3B82F680");
        assert!(ColorHex::parse("nope").is_none());
    }

    fn two_rects() -> (DesignDocument, String, String) {
        let mut doc = DesignDocument::empty("Ops");
        let a = doc.create_node(None, NodeKind::Rect, None, 10.0, 10.0, 40.0, 20.0);
        let b = doc.create_node(None, NodeKind::Rect, None, 100.0, 60.0, 60.0, 40.0);
        (doc, a, b)
    }

    #[test]
    fn hsl_roundtrip() {
        for rgb in [0x3B82F6u32, 0xF59E0B, 0x808080, 0x000000, 0xFFFFFF] {
            let c = ColorHex::rgb(rgb);
            let [h, s, l] = c.to_hsl();
            let back = ColorHex::from_hsl(h, s, l);
            for (x, y) in [(c.r(), back.r()), (c.g(), back.g()), (c.b(), back.b())] {
                assert!((x as i32 - y as i32).abs() <= 1, "{rgb:06X}");
            }
        }
    }

    #[test]
    fn old_json_without_new_fields_loads() {
        let old = r##"{"id":"n","name":"N","kind":"rect","parent":null,"children":[],"x":1,"y":2,"w":3,"h":4,"opacity":1,"visible":true,"locked":false,"fill":{"rgb":2500134,"a":1},"stroke":null,"radius":4,"layout":{"mode":"free","gap":12,"padding_x":16,"padding_y":16,"clip_content":true},"text":null,"vector":null}"##;
        let n: DesignNode = serde_json::from_str(old).unwrap();
        assert_eq!(n.rotation, 0.0);
        assert!(n.clip_content && n.gradient.is_none() && n.motion.preset == MotionPreset::None);
    }

    #[test]
    fn group_ungroup_align_and_stack() {
        let (mut doc, a, b) = two_rects();
        let ids: HashSet<String> = [a.clone(), b.clone()].into();
        let g = doc.group_selected(&ids).unwrap();
        let gn = doc.node(&g).unwrap();
        assert_eq!((gn.x, gn.y, gn.w, gn.h), (10.0, 10.0, 150.0, 90.0));
        assert_eq!(doc.node(&b).unwrap().x, 90.0);
        assert_eq!(doc.root_ids, vec![g.clone()]);
        let back = doc.ungroup_selected(&HashSet::from([g.clone()]));
        assert_eq!(back.len(), 2);
        assert_eq!(doc.node(&b).unwrap().x, 100.0);
        assert!(doc.node(&g).is_none());

        assert!(doc.align_selected(&ids, AlignTo::Left));
        assert_eq!(doc.node(&b).unwrap().x, 10.0);
        assert!(doc.align_selected(&ids, AlignTo::Bottom));
        assert_eq!(doc.world_rect(&a).unwrap().bottom(), doc.world_rect(&b).unwrap().bottom());

        doc.send_to_back(&HashSet::from([b.clone()]));
        assert_eq!(doc.root_ids.first(), Some(&b));
        doc.bring_to_front(&HashSet::from([b.clone()]));
        assert_eq!(doc.root_ids.last(), Some(&b));
        assert!(doc.undo());
    }

    #[test]
    fn copy_paste_remaps_ids() {
        let (mut doc, a, _b) = two_rects();
        let f = doc.create_node(None, NodeKind::Frame, None, 0.0, 0.0, 200.0, 200.0);
        let c = doc.create_node(Some(&f), NodeKind::Text, None, 5.0, 5.0, 50.0, 20.0);
        let json = doc.copy_selected_json(&HashSet::from([f.clone(), a])).unwrap();
        let before = doc.nodes.len();
        let created = doc.paste_nodes_json(&json, None, 30.0, 30.0).unwrap();
        assert_eq!(created.len(), 2);
        assert_eq!(doc.nodes.len(), before + 3);
        let nf = doc.node(&created[0]).or_else(|| doc.node(&created[1])).unwrap();
        assert!(nf.id != f && nf.children.iter().all(|k| *k != c));
        assert!(doc.paste_nodes_json("{}", None, 0.0, 0.0).is_err());
    }

    #[test]
    fn agent_sets_rich_properties() {
        let mut doc = DesignDocument::empty("Rich");
        let id = doc.apply_agent_command(&json!({"action":"create","kind":"frame","w":200,"h":100,
            "gradient":{"angle":45,"from":"#111","to":"#EEE"},"shadow":{"y":4,"blur":12,"opacity":0.5},
            "blur":3,"rotation":12,"padding":[1,2,3,4],"align":"space-between","motion":{"preset":"scale_spring","stiffness":200}})).unwrap()["id"].as_str().unwrap().to_string();
        let n = doc.node(&id).unwrap();
        assert_eq!(n.gradient.unwrap().angle, 45.0);
        assert_eq!(n.shadow.unwrap().blur, 12.0);
        assert_eq!((n.blur, n.rotation, n.padding, n.align), (3.0, 12.0, [1.0, 2.0, 3.0, 4.0], LayoutAlign::SpaceBetween));
        assert_eq!((n.motion.preset, n.motion.stiffness), (MotionPreset::ScaleSpring, 200.0));
        doc.apply_agent_command(&json!({"action":"update","id":id,"gradient":null,"shadow":null})).unwrap();
        assert!(doc.node(&id).unwrap().gradient.is_none());
        let out = doc.apply_agent_command(&json!({"action":"export","format":"xml"})).unwrap();
        assert!(out["code"].as_str().unwrap().contains("<frame "));
    }
}
