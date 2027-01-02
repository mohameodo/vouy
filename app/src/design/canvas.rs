
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, Background, Bounds, ContentMask, Corners, CursorStyle, FontWeight, Hsla, PathBuilder, Pixels, Point, SharedString, TextAlign, TextRun, Window, fill, point, px, size,
};

use super::model::{DesignDocument, DesignNode, MotionPreset, NodeKind, Rect2, TextAlignMode};
use crate::theme::Theme;

pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 4.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResizeCorner {
    NorthWest,
    NorthEast,
    SouthEast,
    SouthWest,
    North,
    East,
    South,
    West,
}

impl ResizeCorner {
    pub fn sides(self) -> (bool, bool, bool, bool) {
        use ResizeCorner::*;
        (matches!(self, West | NorthWest | SouthWest), matches!(self, North | NorthWest | NorthEast), matches!(self, East | NorthEast | SouthEast), matches!(self, South | SouthEast | SouthWest))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub pan: [f32; 2],
    pub zoom: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self { pan: [-40.0, -40.0], zoom: 0.9 }
    }
}

impl Viewport {
    pub fn world_to_screen(self, area: Bounds<Pixels>, pt: [f32; 2]) -> Point<Pixels> {
        area.origin + point(px((pt[0] - self.pan[0]) * self.zoom), px((pt[1] - self.pan[1]) * self.zoom))
    }

    pub fn screen_to_world(self, area: Bounds<Pixels>, pt: Point<Pixels>) -> [f32; 2] {
        let local = pt - area.origin;
        [
            f32::from(local.x) / self.zoom + self.pan[0],
            f32::from(local.y) / self.zoom + self.pan[1],
        ]
    }

    pub fn world_rect_to_screen(self, area: Bounds<Pixels>, r: Rect2) -> Bounds<Pixels> {
        Bounds::new(
            self.world_to_screen(area, [r.x, r.y]),
            size(px(r.w * self.zoom), px(r.h * self.zoom)),
        )
    }

    pub fn zoom_at(&mut self, area: Bounds<Pixels>, factor: f32, cursor: Point<Pixels>) {
        let before = self.screen_to_world(area, cursor);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.screen_to_world(area, cursor);
        self.pan[0] += before[0] - after[0];
        self.pan[1] += before[1] - after[1];
    }

    pub fn fit_rect(&mut self, area: Bounds<Pixels>, content: Rect2) {
        let aw = f32::from(area.size.width).max(120.0);
        let ah = f32::from(area.size.height).max(120.0);
        let (pad_x, pad_top, pad_bottom) = (56.0, 56.0, 92.0);
        let zx = ((aw - pad_x * 2.0) / content.w.max(1.0)).clamp(MIN_ZOOM, 1.25);
        let zy = ((ah - pad_top - pad_bottom) / content.h.max(1.0)).clamp(MIN_ZOOM, 1.25);
        self.zoom = zx.min(zy);
        let cx = content.x + content.w * 0.5;
        let cy = content.y + content.h * 0.5;
        let center_y = pad_top + (ah - pad_top - pad_bottom) * 0.5;
        self.pan = [cx - aw / (2.0 * self.zoom), cy - center_y / self.zoom];
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Guide {
    pub upright: bool,
    pub at: f32,
    pub from: f32,
    pub to: f32,
}

pub struct PaintState<'a> {
    pub doc: &'a DesignDocument,
    pub vp: Viewport,
    pub selected: &'a HashSet<String>,
    pub hovered: Option<&'a str>,
    pub editing_id: Option<&'a str>,
    pub marquee: Option<([f32; 2], [f32; 2])>,
    pub guides: &'a [Guide],
    pub measure: bool,
    pub busy: Option<f32>,
    pub motion_time: Option<f32>,
    pub pen: Option<([f32; 2], [f32; 2])>,
    pub only: Option<&'a str>,
    pub born: &'a HashMap<String, Instant>,
    pub hover_elapsed: f32,
    pub roll: Option<Roll>,
    pub shaping: bool,
    pub dragging: &'a HashSet<String>,
    pub drop_frame: Option<&'a str>,
    pub rulers: bool,
    pub overlay: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roll {
    pub at: f32,
    pub room: f32,
}

impl Roll {
    pub fn hold(&self, doc: &DesignDocument, n: &DesignNode) -> f32 {
        let tall = n.parent.as_deref().and_then(|p| doc.node(p)).map_or(self.room, |p| p.h);
        if n.more.pin_y == super::extras::Pin::End { self.at + self.room - tall } else { self.at }
    }
}

pub fn cursor_for_corner(corner: ResizeCorner) -> CursorStyle {
    match corner {
        ResizeCorner::NorthWest | ResizeCorner::SouthEast => CursorStyle::ResizeUpLeftDownRight,
        ResizeCorner::NorthEast | ResizeCorner::SouthWest => CursorStyle::ResizeUpRightDownLeft,
        ResizeCorner::North | ResizeCorner::South => CursorStyle::ResizeUpDown,
        ResizeCorner::East | ResizeCorner::West => CursorStyle::ResizeLeftRight,
    }
}

fn eval_node_motion(node: &DesignNode, is_hovered: bool, hover_elapsed: f32, animate: bool) -> (f32, f32, f32, bool) {
    if !animate {
        return (1.0, 0.0, 1.0, false);
    }
    let m = node.motion;
    let opacity_mul = 1.0_f32;
    let mut y_offset = 0.0_f32;
    let mut scale = 1.0_f32;
    let mut needs_frame = false;

    if is_hovered {
        let (hs, hy) = m.effective_hover();
        if m.preset == MotionPreset::HoverLift || (hs - 1.0).abs() > 1e-4 || hy.abs() > 1e-4 {
            let p = (hover_elapsed / 0.18).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - p).powi(3);
            scale *= 1.0 + (hs - 1.0) * ease;
            y_offset += hy * ease;
            if p < 1.0 {
                needs_frame = true;
            }
        }
    }

    (opacity_mul, y_offset, scale, needs_frame)
}

pub fn hit_resize_corner(vp: Viewport, area: Bounds<Pixels>, rect: Rect2, screen_pt: Point<Pixels>) -> Option<ResizeCorner> {
    let corners = [
        (ResizeCorner::NorthWest, [rect.x, rect.y]),
        (ResizeCorner::NorthEast, [rect.right(), rect.y]),
        (ResizeCorner::SouthEast, [rect.right(), rect.bottom()]),
        (ResizeCorner::SouthWest, [rect.x, rect.bottom()]),
    ];
    for (corner, world_c) in corners {
        let sc = vp.world_to_screen(area, world_c);
        let dx = f32::from(screen_pt.x - sc.x);
        let dy = f32::from(screen_pt.y - sc.y);
        if dx * dx + dy * dy <= 144.0 {
            return Some(corner);
        }
    }
    let b = vp.world_rect_to_screen(area, rect);
    let (x, y) = (f32::from(screen_pt.x), f32::from(screen_pt.y));
    let (l, t, r, d) = (f32::from(b.left()), f32::from(b.top()), f32::from(b.right()), f32::from(b.bottom()));
    let (inside_x, inside_y) = (x > l && x < r, y > t && y < d);
    let on = |at: f32, side: f32, long: f32| (at - side).abs() <= if long > 40.0 { 5.0 } else { 2.0 };
    match () {
        _ if inside_y && on(x, l, r - l) => Some(ResizeCorner::West),
        _ if inside_y && on(x, r, r - l) => Some(ResizeCorner::East),
        _ if inside_x && on(y, t, d - t) => Some(ResizeCorner::North),
        _ if inside_x && on(y, d, d - t) => Some(ResizeCorner::South),
        _ => None,
    }
}

fn map_weight(weight: u16) -> FontWeight {
    match weight {
        0..=449 => FontWeight::NORMAL,
        450..=549 => FontWeight::MEDIUM,
        550..=649 => FontWeight::SEMIBOLD,
        _ => FontWeight::BOLD,
    }
}

pub fn paint_canvas(state: &PaintState<'_>, area: Bounds<Pixels>, t: &Theme, window: &mut Window, cx: &mut App) {
    let moved = state.motion_time.filter(|_| !crate::config::reduced_motion_enabled()).map(|time| super::motion::frozen(state.doc, time % super::motion::round_time(state.doc)));
    TITLES.with_borrow_mut(Vec::clear);
    let now = PaintState { doc: moved.as_ref().unwrap_or(state.doc), ..*state };
    let state = &now;
    if moved.is_some() {
        window.request_animation_frame();
    }
    let vp = state.vp;
    let z = vp.zoom;
    let (aw, ah) = (f32::from(area.size.width), f32::from(area.size.height));
    let visible_world = Rect2 { x: vp.pan[0], y: vp.pan[1], w: aw / z, h: ah / z };

    let mut step = 24.0_f32;
    while step * z < 18.0 {
        step *= 2.0;
    }
    let mut dot_color = t.line_strong;
    dot_color.a *= 0.65;
    let wave = state.busy.filter(|_| !crate::config::reduced_motion_enabled()).map(|time| {
        let center = worked_on(state)
            .and_then(|id| state.doc.world_rect(&id))
            .map_or_else(|| area.center(), |r| vp.world_rect_to_screen(area, r).center());
        (center, time)
    });
    let mut y = (visible_world.y / step).floor() * step;
    let x0 = (visible_world.x / step).floor() * step;
    while state.only.is_none() && y <= visible_world.bottom() + step {
        let mut x = x0;
        while x <= visible_world.right() + step {
            let p = vp.world_to_screen(area, [x, y]);
            let (mut color, mut wide) = (dot_color, 1.5);
            if let Some((mid, time)) = wave {
                let far = f32::from(p.x - mid.x).hypot(f32::from(p.y - mid.y));
                let k = (0.5 + 0.5 * (far * 0.016 - time * 2.6).sin()).powi(3) * (-far / 520.0).exp() * (time / 0.8).min(1.0);
                color = dot_color.blend(t.info.opacity(k * 0.9));
                wide += k * 1.9;
            }
            let p = p - point(px((wide - 1.5) * 0.5), px((wide - 1.5) * 0.5));
            window.paint_quad(fill(Bounds::new(p, size(px(wide), px(wide))), color).corner_radii(px(wide * 0.5)));
            x += step;
        }
        y += step;
    }

    let base_font = window.text_style().font();
    let animate = !crate::config::reduced_motion_enabled();

    let mut pass = Pass { state, area, visible: visible_world, base_font, t, animate, more: false, floating: false };
    match state.only.and_then(|id| state.doc.node(id)) {
        Some(n) => {
            let mut o = state.doc.world_origin(n.parent.as_deref());
            if let Some(roll) = state.roll && let Some(r) = state.doc.world_rect(&n.id) {
                o[1] -= roll.at;
                let bounds = vp.world_rect_to_screen(area, Rect2 { h: roll.room.min(r.h), ..r });
                window.with_content_mask(Some(ContentMask { bounds }), |window| pass.layer(&n.id, o, 1.0, None, 0, window, cx));
                return if pass.more { window.request_animation_frame() };
            }
            pass.layer(&n.id, o, 1.0, None, 0, window, cx);
            return if pass.more { window.request_animation_frame() };
        }
        None => {
            pass.kids(&state.doc.root_ids, [0.0, 0.0], 1.0, None, 0, window, cx);
            if !state.dragging.is_empty() {
                pass.floating = true;
                for id in state.dragging {
                    if let Some(n) = state.doc.node(id) {
                        let o = state.doc.world_origin(n.parent.as_deref());
                        pass.layer(id, o, 1.0, None, 0, window, cx);
                    }
                }
                pass.floating = false;
            }
        }
    }
    let Pass { base_font, more: needs_motion_frame, .. } = pass;
    if let Some((a, b)) = state.pen {
        let mut line = PathBuilder::stroke(px(1.0));
        line.move_to(vp.world_to_screen(area, a));
        line.line_to(vp.world_to_screen(area, b));
        if let Ok(path) = line.build() {
            window.paint_path(path, t.info);
        }
    }

    for g in state.guides {
        let (a, b) = if g.upright { ([g.at, g.from], [g.at, g.to]) } else { ([g.from, g.at], [g.to, g.at]) };
        let (a, b) = (vp.world_to_screen(area, a), vp.world_to_screen(area, b));
        let long = if g.upright { size(px(1.0), b.y - a.y) } else { size(b.x - a.x, px(1.0)) };
        window.paint_quad(fill(Bounds::new(a, long), t.info));
    }

    if let Some(fid) = state.drop_frame
        && let Some(r) = state.doc.world_rect(fid)
    {
        let sb = vp.world_rect_to_screen(area, r);
        window.paint_quad(fill(sb, t.info.opacity(0.05)));
        window.paint_quad(gpui::outline(sb, t.info, gpui::BorderStyle::Solid).border_widths(px(2.0)));
    }

    if let Some(hid) = state.hovered
        && !state.selected.contains(hid)
        && let Some(r) = state.doc.world_rect(hid)
    {
        window.paint_quad(gpui::outline(vp.world_rect_to_screen(area, r), t.info.opacity(0.35), gpui::BorderStyle::Solid).border_widths(px(1.0)));
    }

    let single = state.selected.len() == 1 && !state.shaping;
    for id in state.selected {
        let Some(r) = state.doc.world_rect(id) else { continue };
        let sb = vp.world_rect_to_screen(area, r);
        window.paint_quad(gpui::outline(sb, t.info, gpui::BorderStyle::Solid).border_widths(px(1.25)));

        if single {
            for corner in r.corners() {
                let sc = vp.world_to_screen(area, corner);
                window.paint_quad(
                    fill(Bounds::new(sc - point(px(4.0), px(4.0)), size(px(8.0), px(8.0))), t.canvas)
                        .corner_radii(px(2.5))
                        .border_widths(px(1.5))
                            .border_color(t.info),
                );
            }
            let label: SharedString = format!("{} × {}", r.w.round() as i32, r.h.round() as i32).into();
            let run = TextRun { len: label.len(), font: base_font.clone(), color: t.canvas, background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(label, px(11.0), &[run], None);
            let lw = f32::from(line.width) + 12.0;
            let lh = 18.0;
            let bx = sb.center().x - px(lw * 0.5);
            let by = sb.bottom() + px(8.0);
            window.paint_quad(fill(Bounds::new(point(bx, by), size(px(lw), px(lh))), t.text).corner_radii(px(9.0)));
            let _ = line.paint(point(bx + px(6.0), by + px(2.0)), px(14.0), TextAlign::Left, None, window, cx);
        }
    }

    if state.measure
        && let (Some(a), Some(b)) = (state.selected.iter().next().and_then(|i| state.doc.world_rect(i)), state.hovered.filter(|h| !state.selected.contains(*h)).and_then(|i| state.doc.world_rect(i)))
    {
        paint_distances(vp, area, a, b, &base_font, t, window, cx);
    }

    if let Some((a, b)) = state.marquee {
        let mr = Rect2::from_points(a, b);
        let sb = vp.world_rect_to_screen(area, mr);
        window.paint_quad(fill(sb, t.info.opacity(0.06)).corner_radii(px(2.0)));
        window.paint_quad(gpui::outline(sb, t.info.opacity(0.6), gpui::BorderStyle::Solid).border_widths(px(1.0)).corner_radii(px(2.0)));
    }

    if let Some(oid) = state.overlay
        && let Some(n) = state.doc.node(oid)
        && state.only.is_some()
    {
        window.paint_quad(fill(area, gpui::black().opacity(0.45)));
        let cx_w = f32::from(area.size.width) * 0.5 / z + vp.pan[0];
        let cy_w = f32::from(area.size.height) * 0.5 / z + vp.pan[1];
        let o = [cx_w - n.w * 0.5 - n.x, cy_w - n.h * 0.5 - n.y];
        let mut opass = Pass { state, area, visible: visible_world, base_font: base_font.clone(), t, animate, more: false, floating: false };
        opass.layer(oid, o, 1.0, None, 0, window, cx);
    }

    if state.only.is_none() {
        for n in &state.doc.nodes {
            let Some(target_id) = n.more.link.as_deref() else { continue };
            let (Some(src), Some(dst)) = (state.doc.world_rect(&n.id), state.doc.world_rect(target_id)) else { continue };
            let active = state.selected.contains(&n.id) || state.selected.contains(target_id) || state.hovered == Some(n.id.as_str());
            let col = if active { t.info } else { t.info.opacity(0.45) };
            let a = vp.world_to_screen(area, [src.right(), src.y + src.h * 0.5]);
            let b = vp.world_to_screen(area, [dst.x, dst.y + dst.h * 0.5]);
            let span = (f32::from(b.x - a.x).abs() * 0.45).clamp(48.0, 220.0);
            let c1 = point(a.x + px(span), a.y);
            let c2 = point(b.x - px(span), b.y);
            let mut pen = PathBuilder::stroke(px(if active { 2.0 } else { 1.4 }));
            pen.move_to(a);
            pen.cubic_bezier_to(b, c1, c2);
            if let Ok(path) = pen.build() {
                window.paint_path(path, col);
            }
            // Start anchor dot
            window.paint_quad(
                fill(Bounds::new(a - point(px(4.5), px(4.5)), size(px(9.0), px(9.0))), gpui::white())
                    .corner_radii(px(4.5))
                    .border_widths(px(1.75))
                    .border_color(col),
            );
            // Arrowhead at destination
            let mut arrow = PathBuilder::fill();
            arrow.move_to(b);
            arrow.line_to(b + point(px(-8.0), px(-4.5)));
            arrow.line_to(b + point(px(-8.0), px(4.5)));
            arrow.close();
            if let Ok(path) = arrow.build() {
                window.paint_path(path, col);
            }
        }
        for (idx, cmt) in state.doc.comments.iter().filter(|c| !c.resolved).enumerate() {
            let p = vp.world_to_screen(area, [cmt.x, cmt.y]);
            let pin = Bounds::new(p - point(px(12.0), px(24.0)), size(px(24.0), px(24.0)));
            window.paint_quad(fill(pin, t.info).corner_radii(Corners { top_left: px(12.0), top_right: px(12.0), bottom_right: px(12.0), bottom_left: px(2.0) }).border_widths(px(1.5)).border_color(gpui::white()));
            let num: SharedString = format!("{}", idx + 1).into();
            let run = TextRun { len: num.len(), font: base_font.clone(), color: gpui::white(), background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(num, px(11.0), &[run], None);
            let _ = line.paint(point(pin.center().x - line.width * 0.5, pin.origin.y + px(5.0)), px(14.0), TextAlign::Left, None, window, cx);
        }
    }

    if state.rulers && state.only.is_none() {
        paint_rulers(vp, area, &base_font, t, window, cx);
    }

    if let Some(time) = state.busy {
        paint_working_light(state, area, t, time, window);
    }

    if needs_motion_frame {
        window.request_animation_frame();
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_distances(vp: Viewport, area: Bounds<Pixels>, a: Rect2, b: Rect2, font: &gpui::Font, t: &Theme, window: &mut Window, cx: &mut App) {
    let c = a.center();
    let mut lines: Vec<([f32; 2], [f32; 2])> = vec![];
    for (x0, x1, l, r, upright) in [(a.x, a.right(), b.x, b.right(), false), (a.y, a.bottom(), b.y, b.bottom(), true)] {
        let mut add = |from: f32, to: f32| {
            if (to - from).abs() >= 0.5 {
                let (from, to) = (from.min(to), from.max(to));
                lines.push(if upright { ([c[0], from], [c[0], to]) } else { ([from, c[1]], [to, c[1]]) });
            }
        };
        if x1 <= l {
            add(x1, l);
        } else if x0 >= r {
            add(r, x0);
        } else {
            add(l, x0);
            add(x1, r);
        }
    }
    for (from, to) in lines {
        let (p, q) = (vp.world_to_screen(area, from), vp.world_to_screen(area, to));
        window.paint_quad(fill(Bounds::new(p, size((q.x - p.x).max(px(1.0)), (q.y - p.y).max(px(1.0)))), t.info));
        let label: SharedString = ((to[0] - from[0]) + (to[1] - from[1])).round().to_string().into();
        let run = TextRun { len: label.len(), font: font.clone(), color: t.canvas, background_color: None, underline: None, strikethrough: None };
        let line = window.text_system().shape_line(label, px(11.0), &[run], None);
        let w = line.width + px(10.0);
        let at = point((p.x + q.x - w) * 0.5, (p.y + q.y - px(16.0)) * 0.5);
        window.paint_quad(fill(Bounds::new(at, size(w, px(16.0))), t.info).corner_radii(px(8.0)));
        let _ = line.paint(at + point(px(5.0), px(1.0)), px(14.0), TextAlign::Left, None, window, cx);
    }
}

const APPEAR: f32 = 0.28;
const RISE: f32 = 10.0;

thread_local!(static TITLES: std::cell::RefCell<Vec<(String, Bounds<Pixels>)>> = Default::default());

pub fn title_under(at: Point<Pixels>) -> Option<String> {
    TITLES.with_borrow(|all| all.iter().rev().find(|(_, b)| b.contains(&at)).map(|(id, _)| id.clone()))
}

struct Cut {
    rect: Rect2,
    radii: [f32; 4],
    edge: Vec<[f32; 2]>,
}

type Round = Option<std::rc::Rc<Cut>>;

fn rounded(r: Rect2, radii: [f32; 4]) -> Vec<[f32; 2]> {
    let most = r.w.min(r.h) * 0.5;
    let mut out = vec![];
    for (k, from) in [(0, 180.0_f32), (1, 270.0), (2, 0.0), (3, 90.0)] {
        let q = radii[k].clamp(0.0, most);
        let (cx, cy) = (if k == 1 || k == 2 { r.right() - q } else { r.x + q }, if k < 2 { r.y + q } else { r.bottom() - q });
        let steps = if q > 0.5 { 12 } else { 0 };
        for i in 0..=steps {
            let a = (from + 90.0 * i as f32 / steps.max(1) as f32).to_radians();
            out.push([cx + a.cos() * q, cy + a.sin() * q]);
        }
    }
    out
}

fn oval(r: Rect2) -> Vec<[f32; 2]> {
    let m = r.center();
    (0..72).map(|i| (i as f32 / 72.0 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| [m[0] + c * r.w * 0.5, m[1] + s * r.h * 0.5]).collect()
}

fn side(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-4)
}

fn edges(all: &[[f32; 2]]) -> impl Iterator<Item = ([f32; 2], [f32; 2])> + '_ {
    (0..all.len()).map(|i| (all[i], all[(i + 1) % all.len()])).filter(|(a, b)| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() > 1e-3)
}

fn trimmed(mut shape: Vec<[f32; 2]>, by: &[[f32; 2]]) -> Vec<[f32; 2]> {
    for (a, b) in edges(by) {
        let mut next = Vec::with_capacity(shape.len() + 2);
        for (i, p) in shape.iter().enumerate() {
            let q = shape[(i + 1) % shape.len()];
            let (dp, dq) = (side(a, b, *p), side(a, b, q));
            if dp >= 0.0 {
                next.push(*p);
            }
            if (dp >= 0.0) != (dq >= 0.0) {
                let k = dp / (dp - dq);
                next.push([p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k]);
            }
        }
        shape = next;
        if shape.is_empty() {
            break;
        }
    }
    shape
}

fn row_of(shape: &[[f32; 2]], y: f32) -> Option<(f32, f32)> {
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for (a, b) in edges(shape) {
        if (a[1] - y) * (b[1] - y) <= 0.0 && (a[1] - b[1]).abs() > 1e-4 {
            let x = a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]);
            (lo, hi) = (lo.min(x), hi.max(x));
        }
    }
    (hi > lo).then_some((lo, hi))
}

struct Pass<'a> {
    state: &'a PaintState<'a>,
    area: Bounds<Pixels>,
    visible: Rect2,
    base_font: gpui::Font,
    t: &'a Theme,
    animate: bool,
    more: bool,
    floating: bool,
}

fn coat_of(node: &DesignNode, opacity: f32) -> Option<Background> {
    match (node.gradient, node.fill) {
        (Some(g), _) => Some(gpui::linear_gradient(g.angle, gpui::linear_color_stop(g.from.to_hsla(opacity), 0.), gpui::linear_color_stop(g.to.to_hsla(opacity), 1.))),
        (None, c) => c.map(|c| c.to_hsla(opacity).into()),
    }
}

impl Pass<'_> {
    #[allow(clippy::too_many_arguments)]
    fn kids(&mut self, ids: &[String], at: [f32; 2], opacity: f32, round: Round, depth: usize, window: &mut Window, cx: &mut App) {
        let held = |id: &String| self.state.doc.node(id).is_some_and(|n| n.more.fixed);
        let sorted: Vec<String>;
        let ids = if self.state.roll.is_some() && depth == 1 && ids.iter().any(held) && !ids.iter().any(|i| self.state.doc.node(i).is_some_and(|n| n.is_mask)) {
            let (on_top, under): (Vec<String>, Vec<String>) = ids.iter().cloned().partition(held);
            sorted = [under, on_top].concat();
            &sorted
        } else {
            ids
        };
        for (i, id) in ids.iter().enumerate() {
            match self.state.doc.node(id).filter(|n| n.is_mask && n.visible) {
                Some(m) => {
                    let world = Rect2 { x: at[0] + m.x, y: at[1] + m.y, w: m.w, h: m.h };
                    let (radii, mut edge) = if m.kind == NodeKind::Ellipse { ([m.w.min(m.h) * 0.5; 4], oval(world)) } else { (m.corner_radii(), rounded(world, m.corner_radii())) };
                    if let Some(out) = &round {
                        edge = trimmed(edge, &out.edge);
                    }
                    let cut = Some(std::rc::Rc::new(Cut { rect: world, radii, edge }));
                    let mask = ContentMask { bounds: self.state.vp.world_rect_to_screen(self.area, world) };
                    return window.with_content_mask(Some(mask), |window| self.kids(&ids[i + 1..], at, opacity, cut, depth, window, cx));
                }
                None => self.layer(id, at, opacity, round.clone(), depth, window, cx),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layer(&mut self, id: &str, at: [f32; 2], opacity: f32, round: Round, depth: usize, window: &mut Window, cx: &mut App) {
        let state = self.state;
        if !self.floating && state.dragging.contains(id) {
            return;
        }
        let Some(node) = state.doc.node(id).filter(|n| n.visible && depth < 64) else { return };
        let mut home = Rect2 { x: at[0] + node.x, y: at[1] + node.y, w: node.w, h: node.h };
        if depth == 1 && node.more.fixed && let Some(roll) = state.roll {
            home.y += roll.hold(state.doc, node);
        }
        let clips = node.kind == NodeKind::Frame && node.clip_content;
        if !home.expand(64.0).intersects(self.visible) && (clips || node.children.is_empty()) {
            return;
        }
        let (mut opacity_mul, mut y_off, scale, more) =
            eval_node_motion(node, state.hovered == Some(id) && state.motion_time.is_none(), state.hover_elapsed, self.animate);
        self.more |= more;
        if self.animate && let Some(born) = state.born.get(id) {
            let p = (born.elapsed().as_secs_f32() / APPEAR).min(1.0);
            let ease = 1.0 - (1.0 - p).powi(3);
            opacity_mul *= ease;
            y_off += RISE * (1.0 - ease);
            self.more |= p < 1.0;
        }
        let mut world = home;
        world.w *= scale;
        world.h *= scale;
        world.x += (home.w - world.w) * 0.5;
        world.y += (home.h - world.h) * 0.5 + y_off;
        let opacity = opacity * opacity_mul * node.opacity;
        if opacity <= 0.005 {
            return;
        }
        let turned_frame = node.kind == NodeKind::Frame && node.rotation.abs() > 0.1 && !node.children.is_empty();
        let whole = (super::looks::has(node) || turned_frame) && !state.editing_id.is_some_and(|e| state.doc.within(e, id)) && !super::looks::under(state.doc, node);
        if world.expand(64.0).intersects(self.visible) {
            self.within(node, world, opacity, &round, window, cx);
            if self.animate && state.busy.is_some() && node.more.form.is_none() && node.kind != NodeKind::Text && let Some(born) = state.born.get(id) {
                let age = born.elapsed().as_secs_f32();
                self.more |= age < 0.9;
                paint_arrival(state.vp.world_rect_to_screen(self.area, world), node.corner_radii()[0] * state.vp.zoom, age, self.t, window);
            }
        }
        if node.children.is_empty() || whole {
            return;
        }
        let inner = if clips {
            let own = rounded(world, node.corner_radii());
            let edge = match &round {
                Some(out) => trimmed(own, &out.edge),
                None => own,
            };
            Some(std::rc::Rc::new(Cut { rect: world, radii: self.cut(node, world, &round).1, edge }))
        } else {
            round.clone()
        };
        let mask = clips.then(|| ContentMask { bounds: state.vp.world_rect_to_screen(self.area, world) });
        window.with_content_mask(mask, |window| self.kids(&node.children, [world.x, world.y], opacity, inner, depth + 1, window, cx));
        if node.kind == NodeKind::Frame && self.state.only.is_none() && let Some(grid) = node.more.grid {
            let cols = grid.columns.clamp(1, 24) as f32;
            let usable = (world.w - grid.margin * 2.0 - grid.gutter * (cols - 1.0)).max(1.0);
            let col_w = usable / cols;
            let col_color = grid.color.to_hsla(opacity);
            for i in 0..grid.columns {
                let gx = world.x + grid.margin + i as f32 * (col_w + grid.gutter);
                let gb = state.vp.world_rect_to_screen(self.area, Rect2 { x: gx, y: world.y, w: col_w, h: world.h });
                window.paint_quad(fill(gb, col_color));
            }
        }
        if node.kind == NodeKind::Frame && node.stroke.is_some() && !whole && node.rotation.abs() <= 0.1 {
            self.paint_box_stroke(node, world, opacity, &round, window);
        }
    }

    fn paint_box_stroke(&self, node: &DesignNode, world: Rect2, opacity: f32, round: &Round, window: &mut Window) {
        let Some(st) = node.stroke else { return };
        let (vp, area) = (self.state.vp, self.area);
        let z = vp.zoom;
        let (_, radii) = self.cut(node, world, round);
        let grow = match node.more.stroke_align {
            super::extras::StrokeAlign::Inside => 0.0,
            super::extras::StrokeAlign::Center => st.width * 0.5,
            super::extras::StrokeAlign::Outside => st.width,
        };
        let world = if grow > 0.0 { world.expand(grow) } else { world };
        let sb = vp.world_rect_to_screen(area, world);
        let corners = Corners { top_left: px((radii[0] + grow) * z), top_right: px((radii[1] + grow) * z), bottom_right: px((radii[2] + grow) * z), bottom_left: px((radii[3] + grow) * z) };
        if node.more.dash > 0.0 {
            let mut pts = vec![];
            let by = st.width * 0.5;
            let (l, top, right, b) = (world.x + by, world.y + by, world.right() - by, world.bottom() - by);
            for (k, from) in [(1, -90.0_f32), (2, 0.0), (3, 90.0), (0, 180.0)] {
                let r = (radii[k] - by).max(0.0);
                let (cx_, cy_) = (if k == 1 || k == 2 { right - r } else { l + r }, if k < 2 { top + r } else { b - r });
                let steps = if r > 0.5 { 10 } else { 0 };
                for i in 0..=steps {
                    let a = (from + 90.0 * i as f32 / steps.max(1) as f32).to_radians();
                    pts.push(vp.world_to_screen(area, [cx_ + a.cos() * r, cy_ + a.sin() * r]));
                }
            }
            let dash = px((node.more.dash * z).max(1.0));
            let mut pb = PathBuilder::stroke(px((st.width * z).max(1.0))).dash_array(&[dash, dash]);
            for (i, p) in pts.iter().enumerate() {
                if i == 0 { pb.move_to(*p) } else { pb.line_to(*p) }
            }
            pb.close();
            if let Ok(path) = pb.build() {
                window.paint_path(path, st.color.to_hsla(opacity));
            }
        } else {
            let widths = match node.more.borders {
                Some([t, r, b, l]) => gpui::Edges {
                    top: px(if t > 0.0 { (t * z).max(1.0) } else { 0.0 }),
                    right: px(if r > 0.0 { (r * z).max(1.0) } else { 0.0 }),
                    bottom: px(if b > 0.0 { (b * z).max(1.0) } else { 0.0 }),
                    left: px(if l > 0.0 { (l * z).max(1.0) } else { 0.0 }),
                },
                None => gpui::Edges::all(px((st.width * z).max(1.0))),
            };
            window.paint_quad(
                gpui::outline(sb, st.color.to_hsla(opacity), gpui::BorderStyle::Solid)
                    .corner_radii(corners)
                    .border_widths(widths),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn within(&mut self, node: &DesignNode, world: Rect2, opacity: f32, round: &Round, window: &mut Window, cx: &mut App) {
        let z = self.state.vp.zoom;
        let out = round.as_ref().filter(|c| {
            let (shown, radii) = self.cut(node, world, round);
            let box_ = if node.rotation.abs() > 0.1 || matches!(node.kind, NodeKind::Ellipse | NodeKind::Vector | NodeKind::Line | NodeKind::Text) { [0.0; 4] } else { radii };
            shown.w > 0.0 && shown.h > 0.0 && rounded(shown, box_).iter().any(|p| edges(&c.edge).any(|(a, b)| side(a, b, *p) < -0.7 / z))
        });
        let Some(cut) = out else { return self.node(node, world, opacity, round, window, cx) };
        let plain = node.stroke.is_none() && node.shadow.is_none() && node.rotation.abs() < 0.1 && node.image_src.is_none() && !super::looks::has(node) && !super::snap::needed(node);
        let (vp, area) = (self.state.vp, self.area);
        if plain && matches!(node.kind, NodeKind::Frame | NodeKind::Rect | NodeKind::Ellipse) {
            let own = if node.kind == NodeKind::Ellipse { oval(world) } else { rounded(world, node.corner_radii()) };
            let Some(paint) = coat_of(node, opacity) else { return };
            let mut line = PathBuilder::fill();
            for (i, p) in trimmed(own, &cut.edge).into_iter().enumerate() {
                let p = vp.world_to_screen(area, p);
                if i == 0 { line.move_to(p) } else { line.line_to(p) }
            }
            line.close();
            if let Ok(path) = line.build() {
                window.paint_path(path, paint);
            }
            return;
        }
        let edge: Vec<[f32; 2]> = cut.edge.iter().map(|p| vp.world_to_screen(area, *p)).map(|p| [f32::from(p.x), f32::from(p.y)]).collect();
        let seen = vp.world_rect_to_screen(area, cut.rect.intersection(world.expand(48.0))).intersect(&area);
        let (top, end) = (f32::from(seen.top()).floor(), f32::from(seen.bottom()).ceil());
        let step = (cut.radii.iter().copied().fold(0.0, f32::max) * z / 40.0).max(1.0);
        let mut bands: Vec<(f32, f32, (f32, f32))> = vec![];
        let mut y = top;
        while y < end {
            let to = (y + step).min(end);
            if let Some(row) = row_of(&edge, (y + to) * 0.5) {
                match bands.last_mut() {
                    Some(b) if b.1 == y && (b.2.0 - row.0).abs() < 0.3 && (b.2.1 - row.1).abs() < 0.3 => b.1 = to,
                    _ => bands.push((y, to, row)),
                }
            }
            y = to;
        }
        for (y, to, (l, r)) in bands {
            let bounds = Bounds::from_corners(point(px(l), px(y)), point(px(r), px(to)));
            window.with_content_mask(Some(ContentMask { bounds }), |window| self.node(node, world, opacity, round, window, cx));
        }
    }

    fn cut(&self, node: &DesignNode, world: Rect2, round: &Round) -> (Rect2, [f32; 4]) {
        let own = node.corner_radii();
        let Some((b, r)) = round.as_ref().map(|c| (c.rect, c.radii)) else { return (world, own) };
        let (x, y) = (world.x.max(b.x), world.y.max(b.y));
        let shown = Rect2 { x, y, w: (world.right().min(b.right()) - x).max(0.0), h: (world.bottom().min(b.bottom()) - y).max(0.0) };
        let (s, w, b) = (shown.corners(), world.corners(), b.corners());
        let same = |p: [f32; 2], q: [f32; 2]| (p[0] - q[0]).abs() < 1.0 && (p[1] - q[1]).abs() < 1.0;
        (shown, std::array::from_fn(|i| (if same(s[i], w[i]) { own[i] } else { 0.0 }).max(if same(s[i], b[i]) { r[i] } else { 0.0 })))
    }

    fn node(&mut self, node: &DesignNode, world: Rect2, opacity: f32, round: &Round, window: &mut Window, cx: &mut App) {
        let (vp, area, t) = (self.state.vp, self.area, self.t);
        let z = vp.zoom;
        let sb = vp.world_rect_to_screen(area, world);
        let selected = self.state.selected.contains(&node.id);
        let paint = coat_of(node, opacity);
        let (sin, cos) = node.rotation.to_radians().sin_cos();
        let mid = world.center();
        let spot = |x: f32, y: f32| {
            let (dx, dy) = (x - mid[0], y - mid[1]);
            vp.world_to_screen(area, [mid[0] + dx * cos - dy * sin, mid[1] + dx * sin + dy * cos])
        };
        let line = |pts: &[Point<Pixels>], closed: bool, mut pb: PathBuilder| {
            for (i, p) in pts.iter().enumerate() {
                if i == 0 { pb.move_to(*p) } else { pb.line_to(*p) }
            }
            if closed {
                pb.close();
            }
            pb.build().ok()
        };
        let pen = |width: f32| {
            let pen = PathBuilder::stroke(px((width * z).max(1.0)));
            let dash = px((node.more.dash * z).max(1.0));
            if node.more.dash > 0.0 { pen.dash_array(&[dash, dash]) } else { pen }
        };
        let shape = |pts: &[Point<Pixels>], closed: bool, window: &mut Window| {
            if closed && let Some(c) = paint && let Some(path) = line(pts, true, PathBuilder::fill()) {
                window.paint_path(path, c);
            }
            if let Some(st) = node.stroke && let Some(path) = line(pts, closed, pen(st.width)) {
                window.paint_path(path, st.color.to_hsla(opacity));
            }
        };
        let head = |from: [f32; 2], to: [f32; 2], width: f32, color: Hsla, window: &mut Window| {
            if node.more.arrow
                && let Some(h) = super::extras::arrow_head(from, to, width)
                && let Some(path) = line(&h.map(|p| spot(p[0], p[1])), false, PathBuilder::stroke(px((width * z).max(1.0))))
            {
                window.paint_path(path, color);
            }
        };

        if node.kind == NodeKind::Frame && (node.parent.is_none() || (node.is_component || node.more.source.is_some()) && self.state.selected.contains(&node.id)) && z >= 0.25 && self.state.only.is_none() {
            let prefix = if node.is_component { "◆ " } else if node.more.source.is_some() { "◇ " } else { "" };
            let label: SharedString = format!("{prefix}{}", node.name.replace('\n', " ")).into();
            let mut font = self.base_font.clone();
            font.weight = FontWeight::MEDIUM;
            let run = TextRun { len: label.len(), font, color: if selected { t.info } else if self.state.hovered == Some(node.id.as_str()) { t.text } else { t.muted }, background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(label, px(11.5), &[run], None);
            TITLES.with_borrow_mut(|all| all.push((node.id.clone(), Bounds::new(point(sb.origin.x - px(3.0), sb.origin.y - px(21.0)), size(line.width + px(6.0), px(16.0))))));
            let _ = line.paint(point(sb.origin.x, sb.origin.y - px(18.0)), px(14.0), TextAlign::Left, None, window, cx);
        }
        let turned_frame = node.kind == NodeKind::Frame && node.rotation.abs() > 0.1 && !node.children.is_empty();
        if (super::looks::has(node) || turned_frame) && !self.state.editing_id.is_some_and(|e| self.state.doc.within(e, &node.id)) {
            return super::snap::paint_look(self.state.doc, node, world, opacity, vp, area, self.state.motion_time, window, cx);
        }
        if super::snap::needed(node) && self.state.editing_id != Some(node.id.as_str()) {
            return super::snap::paint(node, world, opacity, vp, area, window, cx);
        }

        match node.kind {
            NodeKind::Frame | NodeKind::Rect | NodeKind::Image => {
                let (shown, radii) = self.cut(node, world, round);
                let whole = node.stroke.is_some() || node.gradient.is_some();
                let (world, full_box) = (if whole { world } else { shown }, sb);
                let sb = vp.world_rect_to_screen(area, world);
                let corners = Corners { top_left: px(radii[0] * z), top_right: px(radii[1] * z), bottom_right: px(radii[2] * z), bottom_left: px(radii[3] * z) };
                let mut all_shadows = Vec::new();
                for sh in node.shadow.iter().chain(node.more.shadows.iter()) {
                    all_shadows.push(gpui::BoxShadow {
                        color: sh.color.to_hsla(sh.opacity * opacity),
                        offset: point(px(sh.x * z), px(sh.y * z)),
                        blur_radius: px(sh.blur * z),
                        spread_radius: px(sh.spread * z),
                        inset: sh.inset,
                    });
                }
                if !all_shadows.is_empty() {
                    window.paint_drop_shadows(sb, corners, &all_shadows);
                }
                let edge = |by: f32| {
                    let mut pts = vec![];
                    let (l, top, right, b) = (world.x + by, world.y + by, world.right() - by, world.bottom() - by);
                    for (k, from) in [(1, -90.0_f32), (2, 0.0), (3, 90.0), (0, 180.0)] {
                        let r = (radii[k] - by).max(0.0);
                        let (cx_, cy_) = (if k == 1 || k == 2 { right - r } else { l + r }, if k < 2 { top + r } else { b - r });
                        let steps = if r > 0.5 { 10 } else { 0 };
                        for i in 0..=steps {
                            let a = (from + 90.0 * i as f32 / steps.max(1) as f32).to_radians();
                            pts.push(spot(cx_ + a.cos() * r, cy_ + a.sin() * r));
                        }
                    }
                    pts
                };
                if node.rotation.abs() > 0.1 {
                    shape(&edge(0.0), true, window);
                    return;
                }
                if node.kind == NodeKind::Image {
                    match node.image_src.as_deref().and_then(|src| load(src, window, cx)) {
                        Some(img) => {
                            let s = img.size(0);
                            let (iw, ih) = (s.width.0 as f32, s.height.0 as f32);
                            let img = flipped(img, node.flip_x, node.flip_y);
                            let (bw, bh) = (f32::from(full_box.size.width), f32::from(full_box.size.height));
                            let (kx, ky) = (bw / iw.max(1.0), bh / ih.max(1.0));
                            let zoom = if node.more.image_zoom > 0.1 { node.more.image_zoom } else { 1.0 };
                            let k = (if node.more.contain { kx.min(ky) } else { kx.max(ky) }) * zoom;
                            let pan_x = px(node.more.image_pos[0] * bw * 0.5);
                            let pan_y = px(node.more.image_pos[1] * bh * 0.5);
                            let full = Bounds::new(full_box.center() - point(px(iw * k * 0.5) - pan_x, px(ih * k * 0.5) - pan_y), size(px(iw * k), px(ih * k)));
                            let (sb, corners) = if node.more.contain { (full.intersect(&sb), Corners::default()) } else { (sb, corners) };
                            let _ = window.paint_image(sb, full, corners, img, 0, false);
                            if opacity < 0.995 {
                                window.paint_quad(fill(sb, t.canvas.opacity(1.0 - opacity)).corner_radii(corners));
                            }
                        }
                        None => {
                            window.paint_quad(fill(sb, paint.unwrap_or_else(|| t.hover.opacity(opacity).into())).corner_radii(corners));
                            let side = px((f32::from(sb.size.width).min(f32::from(sb.size.height)) * 0.3).clamp(0.0, 28.0));
                            if side > px(8.0) {
                                let at = Bounds::new(sb.center() - point(side * 0.5, side * 0.5), size(side, side));
                                let _ = window.paint_svg(at, "icons/image.svg".into(), None, gpui::TransformationMatrix::unit(), t.muted.opacity(opacity), cx);
                            }
                        }
                    }
                } else if let Some(hf) = node.more.hover_fill.filter(|_| self.state.hovered == Some(node.id.as_str())) {
                    window.paint_quad(fill(sb, hf.to_hsla(opacity)).corner_radii(corners));
                } else if let Some(c) = paint {
                    window.paint_quad(fill(sb, c).corner_radii(corners));
                }
                for extra_fill in &node.more.fills {
                    let bg: Background = match extra_fill {
                        super::extras::FillLayer::Solid { color } => color.to_hsla(opacity).into(),
                        super::extras::FillLayer::Gradient { gradient: g } => gpui::linear_gradient(
                            g.angle,
                            gpui::linear_color_stop(g.from.to_hsla(opacity), 0.0),
                            gpui::linear_color_stop(g.to.to_hsla(opacity), 1.0),
                        ),
                    };
                    window.paint_quad(fill(sb, bg).corner_radii(corners));
                }
                let defer_frame_stroke = node.kind == NodeKind::Frame && !node.children.is_empty();
                if !defer_frame_stroke {
                    if let Some(st) = node.stroke.filter(|_| node.more.dash > 0.0) {
                        if let Some(path) = line(&edge(st.width * 0.5), true, pen(st.width)) {
                            window.paint_path(path, st.color.to_hsla(opacity));
                        }
                    } else if let Some(st) = node.stroke {
                        let widths = match node.more.borders {
                            Some([t, r, b, l]) => gpui::Edges {
                                top: px(if t > 0.0 { (t * z).max(1.0) } else { 0.0 }),
                                right: px(if r > 0.0 { (r * z).max(1.0) } else { 0.0 }),
                                bottom: px(if b > 0.0 { (b * z).max(1.0) } else { 0.0 }),
                                left: px(if l > 0.0 { (l * z).max(1.0) } else { 0.0 }),
                            },
                            None => gpui::Edges::all(px((st.width * z).max(1.0))),
                        };
                        window.paint_quad(
                            gpui::outline(sb, st.color.to_hsla(opacity), gpui::BorderStyle::Solid)
                                .corner_radii(corners)
                                .border_widths(widths),
                        );
                    }
                }
            }
            NodeKind::Ellipse => {
                let ring: Vec<Point<Pixels>> = (0..72)
                    .map(|i| {
                        let a = i as f32 / 72.0 * std::f32::consts::TAU;
                        spot(mid[0] + a.cos() * world.w * 0.5, mid[1] + a.sin() * world.h * 0.5)
                    })
                    .collect();
                shape(&ring, true, window);
            }
            NodeKind::Text => {
                let Some(tp) = node.text.as_ref().filter(|_| self.state.editing_id != Some(node.id.as_str())) else { return };
                let size_ = tp.font_size * z;
                if tp.content.is_empty() {
                    return;
                }
                let color: Hsla = node.fill.map(|c| c.to_hsla(opacity)).unwrap_or_else(|| t.text.opacity(opacity));
                let line_h = px(tp.font_size * tp.line_height * z);
                if size_ < 3.5 {
                    let rows = (f32::from(sb.size.height) / f32::from(line_h).max(0.5)).round().clamp(1.0, 40.0) as usize;
                    for i in 0..rows {
                        let w = sb.size.width * if i + 1 == rows && rows > 1 { 0.6 } else { 1.0 };
                        let y = sb.origin.y + line_h * (i as f32 + 0.3);
                        window.paint_quad(fill(Bounds::new(point(sb.origin.x, y), size(w, line_h * 0.4)), color.opacity(0.35)));
                    }
                    return;
                }
                let mut font = self.base_font.clone();
                font.family = node.more.font_family.as_deref().unwrap_or_else(|| node.more.font.family()).into();
                font.weight = map_weight(tp.font_weight);
                if node.more.italic {
                    font.style = gpui::FontStyle::Italic;
                }
                if node.more.tracking != 0.0 {
                    font.features = gpui::FontFeatures(std::sync::Arc::new(["liga", "clig", "calt"].map(|f| (f.to_string(), 0)).to_vec()));
                }
                let words: String = node.words().chars().take(4000).collect();
                let thick = px((size_ / 16.0).max(1.0));
                let run = |len: usize| TextRun {
                    len,
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: node.more.underline.then(|| gpui::UnderlineStyle { thickness: thick, color: Some(color), wavy: false }),
                    strikethrough: node.more.strike.then(|| gpui::StrikethroughStyle { thickness: thick, color: Some(color) }),
                };
                if node.more.tracking != 0.0
                    && let Some(face) = node.face()
                {
                    let gap = px(size_ * node.more.tracking / 100.0);
                    let mut y = sb.origin.y;
                    for text in super::craft::wrap(&words, &face, Some(world.w)) {
                        let whole = window.text_system().shape_line(text.clone().into(), px(size_), &[run(text.len())], None);
                        let wide = whole.width + gap * text.chars().count().saturating_sub(1) as f32;
                        let x = sb.origin.x
                            + match tp.align {
                                TextAlignMode::Left => px(0.0),
                                TextAlignMode::Center => (sb.size.width - wide) * 0.5,
                                TextAlignMode::Right => sb.size.width - wide,
                            };
                        for (k, (i, c)) in text.char_indices().enumerate() {
                            let one = window.text_system().shape_line(c.to_string().into(), px(size_), &[run(c.len_utf8())], None);
                            let _ = one.paint(point(x + whole.x_for_index(i) + gap * k as f32, y), line_h, TextAlign::Left, None, window, cx);
                        }
                        y += line_h;
                    }
                    return;
                }
                let text: SharedString = words.into();
                let wrap = px((world.w * z).max(12.0) + 1.0);
                let align = match tp.align {
                    TextAlignMode::Left => TextAlign::Left,
                    TextAlignMode::Center => TextAlign::Center,
                    TextAlignMode::Right => TextAlign::Right,
                };
                if let Some(sh) = node.shadow {
                    let sh_color = sh.color.to_hsla(sh.opacity * opacity);
                    let sh_run = TextRun {
                        len: text.len(),
                        font: font.clone(),
                        color: sh_color,
                        background_color: None,
                        underline: node.more.underline.then(|| gpui::UnderlineStyle { thickness: thick, color: Some(sh_color), wavy: false }),
                        strikethrough: node.more.strike.then(|| gpui::StrikethroughStyle { thickness: thick, color: Some(sh_color) }),
                    };
                    if let Ok(sh_lines) = window.text_system().shape_text(text.clone(), px(size_), &[sh_run], Some(wrap), None) {
                        let mut sy = sb.origin.y + px(sh.y * z);
                        for line in &sh_lines {
                            let _ = line.paint(point(sb.origin.x + px(sh.x * z), sy), line_h, align, None, window, cx);
                            sy += line.size(line_h).height;
                        }
                    }
                }
                if let Some(st) = node.stroke {
                    let st_color = st.color.to_hsla(opacity);
                    let st_run = TextRun {
                        len: text.len(),
                        font: font.clone(),
                        color: st_color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    if let Ok(st_lines) = window.text_system().shape_text(text.clone(), px(size_), &[st_run], Some(wrap), None) {
                        let d = (st.width * z * 0.6).max(1.0);
                        for (ox, oy) in [(-d, 0.0), (d, 0.0), (0.0, -d), (0.0, d), (-d * 0.7, -d * 0.7), (d * 0.7, -d * 0.7), (-d * 0.7, d * 0.7), (d * 0.7, d * 0.7)] {
                            let mut sy = sb.origin.y + px(oy);
                            for line in &st_lines {
                                let _ = line.paint(point(sb.origin.x + px(ox), sy), line_h, align, None, window, cx);
                                sy += line.size(line_h).height;
                            }
                        }
                    }
                }
                let run = run(text.len());
                let Ok(lines) = window.text_system().shape_text(text, px(size_), &[run], Some(wrap), None) else { return };
                let mut y = sb.origin.y;
                for line in &lines {
                    let _ = line.paint(point(sb.origin.x, y), line_h, align, Some(sb), window, cx);
                    y += line.size(line_h).height;
                }
            }
            NodeKind::Line => {
                let y = world.y + world.h * 0.5;
                let color = node.stroke.map(|s| s.color.to_hsla(opacity)).unwrap_or_else(|| t.text.opacity(opacity));
                let w = node.stroke.map(|s| s.width).unwrap_or(2.0);
                if let Some(path) = line(&[spot(world.x, y), spot(world.right(), y)], false, pen(w)) {
                    window.paint_path(path, color);
                }
                head([world.x, y], [world.right(), y], w, color, window);
            }
            NodeKind::Vector => {
                let Some(v) = node.vector.as_ref().filter(|v| !v.points.is_empty()) else { return };
                let pts: Vec<Point<Pixels>> = v.points.iter().map(|p| spot(world.x + p[0], world.y + p[1])).collect();
                let dot = |p: Point<Pixels>, r: f32| Bounds::new(p - point(px(r), px(r)), size(px(r * 2.0), px(r * 2.0)));
                if pts.len() == 1 {
                    let r = (node.stroke.map(|s| s.width).unwrap_or(2.0) * z).max(2.0);
                    let color = node.stroke.map(|s| s.color.to_hsla(opacity)).unwrap_or_else(|| t.text.opacity(opacity));
                    window.paint_quad(fill(dot(pts[0], r), color).corner_radii(px(r)));
                    return;
                }
                let real: Vec<[f32; 2]> = v.points.iter().map(|p| [world.x + p[0], world.y + p[1]]).collect();
                let rings = super::extras::rings(&real, &node.more.breaks);
                let draw = |mut pb: PathBuilder| {
                    for ring in &rings {
                        pb.move_to(spot(ring[0][0], ring[0][1]));
                        if node.more.smooth && ring.len() > 2 {
                            for [a, b, to] in super::extras::curve(ring, v.closed) {
                                pb.cubic_bezier_to(spot(to[0], to[1]), spot(a[0], a[1]), spot(b[0], b[1]));
                            }
                        } else {
                            ring[1..].iter().for_each(|p| pb.line_to(spot(p[0], p[1])));
                        }
                        if v.closed {
                            pb.close();
                        }
                    }
                    pb.build().ok()
                };
                if v.closed && let Some(c) = paint && let Some(path) = draw(PathBuilder::fill()) {
                    window.paint_path(path, c);
                }
                if let Some(st) = node.stroke && let Some(path) = draw(pen(st.width)) {
                    window.paint_path(path, st.color.to_hsla(opacity));
                }
                if let (Some(st), false, [.., a, b]) = (node.stroke, v.closed, &real[..]) {
                    let from = if node.more.smooth { super::extras::curve(&real, false).last().map_or(*a, |c| c[1]) } else { *a };
                    head(from, *b, st.width, st.color.to_hsla(opacity), window);
                }
                if selected && !self.state.shaping && node.more.shape.is_none() && pts.len() <= 24 && node.more.curves.iter().all(|r| r.knots.iter().all(super::path::Knot::is_sharp)) {
                    for p in pts {
                        window.paint_quad(fill(dot(p, 3.0), t.canvas).corner_radii(px(3.0)).border_widths(px(1.25)).border_color(t.info));
                    }
                }
            }
        }
    }
}

fn flipped(img: Arc<gpui::RenderImage>, x: bool, y: bool) -> Arc<gpui::RenderImage> {
    type Turned = HashMap<(gpui::ImageId, bool, bool), Arc<gpui::RenderImage>>;
    thread_local!(static TURNED: std::cell::RefCell<Turned> = Default::default());
    if !x && !y {
        return img;
    }
    TURNED.with_borrow_mut(|all| {
        if all.len() > 24 {
            all.clear();
        }
        all.entry((img.id, x, y))
            .or_insert_with(|| {
                let s = img.size(0);
                let Some(mut pic) = img.as_bytes(0).and_then(|b| image::RgbaImage::from_raw(s.width.0 as u32, s.height.0 as u32, b.to_vec())) else { return img.clone() };
                if x {
                    image::imageops::flip_horizontal_in_place(&mut pic);
                }
                if y {
                    image::imageops::flip_vertical_in_place(&mut pic);
                }
                Arc::new(gpui::RenderImage::new([image::Frame::new(pic)]))
            })
            .clone()
    })
}

pub(super) fn load(src: &str, window: &mut Window, cx: &mut App) -> Option<Arc<gpui::RenderImage>> {
    let from: gpui::Resource = if src.starts_with("http") {
        gpui::Resource::Uri(src.to_string().into())
    } else if Path::new(src).is_absolute() {
        gpui::Resource::Path(Path::new(src).into())
    } else {
        return None;
    };
    window.use_asset::<gpui::ImgResourceLoader>(&from, cx)?.ok()
}

fn paint_rulers(vp: Viewport, area: Bounds<Pixels>, font: &gpui::Font, t: &Theme, window: &mut Window, cx: &mut App) {
    let thick = px(20.0);
    let bg = t.composer.opacity(0.92);
    let top_bar = Bounds::new(area.origin, size(area.size.width, thick));
    let left_bar = Bounds::new(point(area.origin.x, area.origin.y + thick), size(thick, area.size.height - thick));
    window.paint_quad(fill(top_bar, bg));
    window.paint_quad(fill(left_bar, bg));
    window.paint_quad(fill(Bounds::new(point(area.origin.x, area.origin.y + thick), size(area.size.width, px(1.0))), t.line_strong));
    window.paint_quad(fill(Bounds::new(point(area.origin.x + thick, area.origin.y), size(px(1.0), area.size.height)), t.line_strong));

    let step = {
        let mut s = 10.0_f32;
        while s * vp.zoom < 48.0 {
            s *= if s == 10.0 || s == 100.0 || s == 1000.0 { 2.5 } else { 2.0 };
        }
        s.round().max(10.0)
    };
    let x0 = (vp.pan[0] / step).floor() * step;
    let x1 = vp.pan[0] + f32::from(area.size.width) / vp.zoom;
    let mut x = x0;
    while x <= x1 {
        let sx = vp.world_to_screen(area, [x, 0.0]).x;
        if sx >= area.origin.x + thick && sx <= area.right() {
            window.paint_quad(fill(Bounds::new(point(sx, area.origin.y + px(13.0)), size(px(1.0), px(7.0))), t.muted));
            let label: SharedString = format!("{}", x.round() as i32).into();
            let run = TextRun { len: label.len(), font: font.clone(), color: t.muted, background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(label, px(9.5), &[run], None);
            let _ = line.paint(point(sx + px(3.0), area.origin.y + px(3.0)), px(12.0), TextAlign::Left, None, window, cx);
        }
        x += step;
    }
    let y0 = (vp.pan[1] / step).floor() * step;
    let y1 = vp.pan[1] + f32::from(area.size.height) / vp.zoom;
    let mut y = y0;
    while y <= y1 {
        let sy = vp.world_to_screen(area, [0.0, y]).y;
        if sy >= area.origin.y + thick && sy <= area.bottom() {
            window.paint_quad(fill(Bounds::new(point(area.origin.x + px(13.0), sy), size(px(7.0), px(1.0))), t.muted));
            let label: SharedString = format!("{}", y.round() as i32).into();
            let run = TextRun { len: label.len(), font: font.clone(), color: t.muted, background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(label, px(9.0), &[run], None);
            let _ = line.paint(point(area.origin.x + px(2.0), sy + px(2.0)), px(11.0), TextAlign::Left, None, window, cx);
        }
        y += step;
    }
}

fn root_of(doc: &DesignDocument, id: &str) -> String {
    let mut id = id.to_string();
    while let Some(p) = doc.node(&id).and_then(|n| n.parent.clone()) {
        id = p;
    }
    id
}

fn worked_on(state: &PaintState<'_>) -> Option<String> {
    let now = Instant::now();
    let newest = state.born.iter().filter(|(id, at)| **at <= now && state.doc.node(id).is_some()).max_by_key(|(_, at)| **at).map(|(id, _)| id);
    newest.or(state.selected.iter().next()).map(|id| root_of(state.doc, id)).or_else(|| state.doc.root_ids.last().cloned())
}

const BEAM_SPEED: f32 = 460.0;

fn paint_beam(edge: &[[f32; 2]], clip: Bounds<Pixels>, mid: f32, half: f32, color: Hsla, strong: f32, window: &mut Window) {
    const STEP: f32 = 3.0;
    let scale = window.scale_factor();
    let snap = |v: f32| (v * scale).round() / scale;
    let turned: Vec<[f32; 2]> = edge.iter().map(|p| [p[1], p[0]]).collect();
    let (from, to) = ((mid - half).max(f32::from(clip.left())), (mid + half).min(f32::from(clip.right())));
    let mut x = (from / STEP).floor() * STEP;
    while x < to {
        let off = ((x + STEP * 0.5 - mid) / half).clamp(-1.0, 1.0);
        let near = (0.5 + 0.5 * (off * std::f32::consts::PI).cos()).powf(1.5);
        if near > 0.01 && let Some((top, low)) = row_of(&turned, x + STEP * 0.5) {
            let bounds = Bounds::from_corners(point(px(snap(x)), px(top)), point(px(snap(x + STEP)), px(low))).intersect(&clip);
            window.paint_quad(fill(bounds, color.opacity(near * strong)));
        }
        x += STEP;
    }
}

fn on_screen(state: &PaintState<'_>, area: Bounds<Pixels>, edge: Vec<[f32; 2]>, by: f32) -> Vec<[f32; 2]> {
    edge.into_iter().map(|p| state.vp.world_to_screen(area, p)).map(|p| [f32::from(p.x), f32::from(p.y) + by]).collect()
}

fn paint_arrival(b: Bounds<Pixels>, round: f32, age: f32, t: &Theme, window: &mut Window) {
    const TIME: f32 = 0.9;
    let p = age / TIME;
    if !(0.0..1.0).contains(&p) || crate::config::reduced_motion_enabled() {
        return;
    }
    let (x, y, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let half = (w * 0.45).clamp(24.0, 260.0);
    let mid = x - half + (w + half * 2.0) * (1.0 - (1.0 - p).powi(2));
    paint_beam(&rounded(Rect2 { x, y, w, h }, [round; 4]), b, mid, half, t.info, 0.3 * (p * std::f32::consts::PI).sin(), window);
}

fn paint_working_light(state: &PaintState<'_>, area: Bounds<Pixels>, t: &Theme, time: f32, window: &mut Window) {
    let still = crate::config::reduced_motion_enabled();
    let edge = match worked_on(state).and_then(|id| Some((state.doc.node(&id)?, state.doc.world_rect(&id)?))) {
        Some((n, r)) => on_screen(state, area, rounded(r, n.corner_radii()), 0.0),
        None => {
            let (w, h) = (f32::from(area.size.width), f32::from(area.size.height));
            let tall = (h * 0.46).clamp(120.0, 420.0);
            let wide = (tall * 0.72).min(w * 0.6);
            let mid = area.center();
            let r = Rect2 { x: f32::from(mid.x) - wide * 0.5, y: f32::from(mid.y) - tall * 0.5 - 20.0, w: wide, h: tall };
            let b = Bounds::new(point(px(r.x), px(r.y)), size(px(r.w), px(r.h)));
            window.paint_quad(fill(b, t.composer.opacity((time / 0.5).min(1.0))).corner_radii(px(24.0)));
            rounded(r, [24.0; 4])
        }
    };
    let (x0, x1) = edge.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| (a.min(p[0]), b.max(p[0])));
    if still {
        return;
    }
    let half = ((x1 - x0) * 0.45).clamp(70.0, 420.0);
    let turn = ((x1 - x0 + half * 2.0) / 300.0).ceil() * 300.0 + 300.0;
    let mid = x0 - half + (time * BEAM_SPEED) % turn;
    let fade = (time / 0.4).min(1.0);
    paint_beam(&edge, area, mid, half, t.text, 0.1 * fade, window);
    paint_beam(&edge, area, mid + half * 0.3, half * 0.5, t.info, 0.16 * fade, window);
    window.request_animation_frame();
}

#[cfg(test)]
mod cut_tests {
    use super::*;

    #[test]
    fn a_child_never_sticks_out_of_a_round_corner() {
        let phone = rounded(Rect2 { x: 0.0, y: 0.0, w: 390.0, h: 844.0 }, [44.0; 4]);
        let sheet = trimmed(rounded(Rect2 { x: 0.0, y: 400.0, w: 390.0, h: 420.0 }, [28.0, 28.0, 0.0, 0.0]), &phone);
        assert!(sheet.iter().all(|p| edges(&phone).all(|(a, b)| side(a, b, *p) > -0.05)));
        assert!(!sheet.iter().any(|p| p[0] < 4.0 && p[1] > 819.0));
        assert!(sheet.iter().any(|p| p[0] < 0.1 && p[1] < 500.0));
        let (l, r) = row_of(&phone, 1.0).unwrap();
        assert!(l > 30.0 && r < 360.0);
        assert!(trimmed(oval(Rect2 { x: 500.0, y: 0.0, w: 40.0, h: 40.0 }), &phone).is_empty());
    }

    #[test]
    fn what_is_held_keeps_its_place() {
        let mut doc = DesignDocument::empty("Roll");
        let page = doc.create_node(None, NodeKind::Frame, None, 0.0, 0.0, 390.0, 2000.0);
        let bar = doc.create_node(Some(&page), NodeKind::Rect, None, 20.0, 1900.0, 350.0, 60.0);
        let roll = Roll { at: 300.0, room: 844.0 };
        assert_eq!(roll.hold(&doc, doc.node(&bar).unwrap()), 300.0);
        doc.node_mut(&bar).unwrap().more.pin_y = super::super::extras::Pin::End;
        assert_eq!(1900.0 + roll.hold(&doc, doc.node(&bar).unwrap()) - roll.at, 744.0);
    }
}
