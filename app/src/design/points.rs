use std::collections::HashSet;

use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Context, KeyDownEvent, MouseDownEvent, MouseMoveEvent, PathBuilder, Pixels, Point, Window, div, fill, point, px, size};

use super::canvas::Viewport;
use super::model::{ColorHex, DesignNode, Rect2, StrokeStyle};
use super::path::{self, Knot, Ring, less, long, on_curve, plus, times};
use super::{DesignTool, DesignWorkspace};
use crate::app::VouyApp;
use crate::i18n::tr;
use crate::right_menu::{Row, row};
use crate::studio::ui::tip;
use crate::theme::Theme;
use crate::ui::icon;

type P = [f32; 2];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PointTool {
    #[default]
    Move,
    Lasso,
    Paint,
    Bend,
    Cut,
    Erase,
}

const TOOLS: [(PointTool, &str, &str, &str); 6] = [
    (PointTool::Move, "pt-move", "Move", "V"),
    (PointTool::Lasso, "pt-lasso", "Lasso", "Q"),
    (PointTool::Paint, "pt-paint", "Paint", "P"),
    (PointTool::Bend, "pt-bend", "Bend", "B"),
    (PointTool::Cut, "pt-cut", "Cut", "X"),
    (PointTool::Erase, "pt-erase", "Erase", "E"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Knot(usize, usize),
    Arm(usize, usize, bool),
    Middle(usize, usize),
    Side(usize, usize, f32),
    Fill(usize),
}

enum Pull {
    Knots { start: P },
    Arm { ring: usize, knot: usize, ahead: bool },
    Bend { ring: usize, side: usize, t: f32 },
    Curl { ring: usize, knot: usize },
    Rope { trail: Vec<P>, kept: HashSet<(usize, usize)> },
    Box { start: P, now: P, kept: HashSet<(usize, usize)> },
    Slice { start: P, now: P },
    Rub,
}

struct Held {
    pull: Pull,
    before: Box<DesignNode>,
    rings: Vec<Ring>,
    moved: bool,
    down: Point<Pixels>,
}

pub struct Shaping {
    pub id: String,
    rings: Vec<Ring>,
    tool: PointTool,
    picked: HashSet<(usize, usize)>,
    hover: Option<Spot>,
    held: Option<Held>,
    at: P,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PointAct {
    All,
    Round,
    Sharpen,
    Loop,
    Delete,
    Done,
}

struct Place {
    mid: P,
    half: P,
    turn: f32,
}

impl Place {
    fn of(r: Rect2, turn: f32) -> Self {
        Self { mid: [r.x + r.w * 0.5, r.y + r.h * 0.5], half: [r.w * 0.5, r.h * 0.5], turn: turn.to_radians() }
    }

    fn out(&self, p: P) -> P {
        let (sin, cos) = self.turn.sin_cos();
        let d = less(p, self.half);
        [self.mid[0] + d[0] * cos - d[1] * sin, self.mid[1] + d[0] * sin + d[1] * cos]
    }

    fn back(&self, p: P) -> P {
        let (sin, cos) = self.turn.sin_cos();
        let d = less(p, self.mid);
        [self.half[0] + d[0] * cos + d[1] * sin, self.half[1] - d[0] * sin + d[1] * cos]
    }
}

pub fn shapeable(n: &DesignNode) -> bool {
    !n.locked && n.more.form.is_none() && match n.kind {
        super::NodeKind::Rect | super::NodeKind::Ellipse => true,
        super::NodeKind::Vector => n.vector.as_ref().is_some_and(|v| v.points.len() > 1),
        _ => false,
    }
}

fn find(rings: &[Ring], picked: &HashSet<(usize, usize)>, tool: PointTool, p: P, near: f32) -> Option<Spot> {
    if tool == PointTool::Paint {
        return path::under(rings, p).map(Spot::Fill);
    }
    let close = |all: &mut dyn Iterator<Item = (Spot, P)>, near: f32| all.map(|(s, q)| (s, long(less(p, q)))).filter(|(_, d)| *d < near).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(s, _)| s);
    let knots = || rings.iter().enumerate().flat_map(|(r, ring)| ring.knots.iter().enumerate().map(move |(i, k)| (r, i, k)));
    if matches!(tool, PointTool::Move | PointTool::Bend) {
        let mut arms = knots().filter(|(r, i, _)| arms_show(rings, picked, *r, *i)).flat_map(|(r, i, k)| [(Spot::Arm(r, i, true), k.ahead, k.at), (Spot::Arm(r, i, false), k.back, k.at)]).filter(|(_, a, _)| long(*a) > near * 0.6).map(|(s, a, at)| (s, plus(at, a)));
        if let Some(s) = close(&mut arms, near) {
            return Some(s);
        }
    }
    if let Some(s) = close(&mut knots().map(|(r, i, k)| (Spot::Knot(r, i), k.at)), near * 1.2) {
        return Some(s);
    }
    if tool == PointTool::Move {
        let mut mids = rings.iter().enumerate().flat_map(|(r, ring)| (0..ring.sides()).map(move |i| (Spot::Middle(r, i), ring.side(i)))).filter(|(_, c)| long(less(c[3], c[0])) > near * 5.0).map(|(s, c)| (s, on_curve(c, 0.5)));
        if let Some(s) = close(&mut mids, near) {
            return Some(s);
        }
    }
    let side = rings.iter().enumerate().filter_map(|(r, ring)| ring.nearest(p).map(|(i, t, d)| (Spot::Side(r, i, t), d))).filter(|(_, d)| *d < near).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(s, _)| s);
    side.or_else(|| path::under(rings, p).filter(|_| matches!(tool, PointTool::Move | PointTool::Bend)).map(Spot::Fill))
}

fn arms_show(rings: &[Ring], picked: &HashSet<(usize, usize)>, r: usize, i: usize) -> bool {
    let n = rings[r].knots.len();
    picked.contains(&(r, i)) || picked.contains(&(r, (i + 1) % n)) || picked.contains(&(r, (i + n - 1) % n))
}

fn finish(n: &mut DesignNode, rings: Vec<Ring>) {
    path::write(n, rings);
    if n.stroke.is_none() && n.vector.as_ref().is_some_and(|v| !v.closed) {
        n.stroke = Some(StrokeStyle { color: n.fill.unwrap_or(ColorHex::rgb(0x737373)), width: 2.0 });
    }
}

impl DesignWorkspace {
    pub(super) fn open_points(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(rings) = self.doc.node(id).filter(|n| shapeable(n)).and_then(path::read) else { return false };
        self.selected = HashSet::from([id.to_string()]);
        self.tool = DesignTool::Select;
        self.hovered = None;
        self.hovered_corner = None;
        self.shaping = Some(Shaping { id: id.into(), rings, tool: PointTool::Move, picked: HashSet::new(), hover: None, held: None, at: [0.0; 2] });
        self.sync_inspector_inputs(cx);
        cx.notify();
        true
    }

    pub(super) fn close_points(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.shaping.take() {
            self.drag = None;
            if self.doc.node(&s.id).is_some() {
                self.sync_inspector_inputs(cx);
            }
            cx.notify();
        }
    }

    pub(super) fn reread_points(&mut self) {
        let Some(s) = self.shaping.as_mut() else { return };
        s.held = None;
        s.hover = None;
        match self.doc.node(&s.id).and_then(path::read) {
            Some(rings) => {
                s.picked.retain(|(r, i)| rings.get(*r).is_some_and(|ring| *i < ring.knots.len()));
                s.rings = rings;
            }
            None => self.shaping = None,
        }
    }

    pub(super) fn points_tool(&self) -> Option<PointTool> {
        self.shaping.as_ref().map(|s| s.tool)
    }

    pub(super) fn pick_points_tool(&mut self, tool: PointTool, cx: &mut Context<Self>) {
        if let Some(s) = self.shaping.as_mut() {
            (s.tool, s.hover) = (tool, None);
            cx.notify();
        }
    }

    fn place_of(&self, n: &DesignNode) -> Place {
        let o = self.doc.world_origin(n.parent.as_deref());
        Place::of(Rect2 { x: n.x + o[0], y: n.y + o[1], w: n.w, h: n.h }, n.rotation)
    }

    fn set_points(&mut self, before: &DesignNode, rings: Vec<Ring>) {
        let Some(s) = self.shaping.as_mut() else { return };
        let mut made = before.clone();
        finish(&mut made, rings);
        s.rings = made.more.curves.clone();
        if let Some(n) = self.doc.node_mut(&s.id) {
            *n = made;
        }
    }

    fn change_points(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Vec<Ring>, &mut HashSet<(usize, usize)>)) {
        let Some(s) = self.shaping.as_mut() else { return };
        let Some(before) = self.doc.node(&s.id).cloned() else { return };
        let mut rings = s.rings.clone();
        f(&mut rings, &mut s.picked);
        if rings == s.rings {
            return cx.notify();
        }
        self.doc.push_undo();
        if rings.iter().all(|r| r.full || r.knots.len() < 2) {
            let id = before.id.clone();
            self.shaping = None;
            self.doc.same_step(|d| d.delete_nodes(&HashSet::from([id.clone()])));
            self.selected.remove(&id);
        } else {
            self.set_points(&before, rings);
        }
        self.settle_points(cx);
    }

    fn settle_points(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.shaping.as_ref().and_then(|s| self.doc.node(&s.id)).and_then(|n| n.parent.clone()) {
            self.doc.apply_auto_layout(&p);
        }
        self.sync_inspector_inputs(cx);
        self.persist();
        cx.notify();
    }

    pub(super) fn points_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        let world = self.vp.screen_to_world(self.area.get(), e.position);
        let near = 7.0 / self.vp.zoom;
        let Some(node) = self.shaping.as_ref().and_then(|s| self.doc.node(&s.id)).cloned() else { return self.close_points(cx) };
        let p = self.place_of(&node).back(world);
        let Some(s) = self.shaping.as_mut() else { return };
        let bending = s.tool == PointTool::Bend || s.tool == PointTool::Move && e.modifiers.secondary(cx);
        let spot = find(&s.rings, &s.picked, s.tool, p, near);
        s.hover = None;
        let add = e.modifiers.shift;
        let kept = if add { s.picked.clone() } else { HashSet::new() };
        let mut rings = s.rings.clone();
        let pull = match (s.tool, spot) {
            (PointTool::Paint, Some(Spot::Fill(r))) => return self.paint_region(r, cx),
            (PointTool::Paint, _) => return,
            (PointTool::Lasso, _) => Pull::Rope { trail: vec![p], kept },
            (PointTool::Erase, _) => Pull::Rub,
            (PointTool::Cut, Some(Spot::Knot(r, i))) => return self.change_points(cx, |rings, picked| {
                picked.clear();
                path::open_at(rings, r, i);
            }),
            (PointTool::Cut, Some(Spot::Side(r, i, t))) => return self.change_points(cx, |rings, picked| {
                picked.clear();
                let k = rings[r].split(i, t.clamp(0.02, 0.98));
                path::open_at(rings, r, k);
            }),
            (PointTool::Cut, _) => Pull::Slice { start: p, now: p },
            (_, Some(Spot::Arm(ring, knot, ahead))) => Pull::Arm { ring, knot, ahead },
            (_, Some(Spot::Knot(ring, knot))) if bending => {
                s.picked = HashSet::from([(ring, knot)]);
                Pull::Curl { ring, knot }
            }
            (_, Some(Spot::Side(ring, side, t))) if bending => {
                let n = rings[ring].knots.len();
                s.picked = HashSet::from([(ring, side), (ring, (side + 1) % n)]);
                Pull::Bend { ring, side, t }
            }
            (_, Some(Spot::Middle(ring, side))) if bending => Pull::Bend { ring, side, t: 0.5 },
            (_, Some(Spot::Knot(r, i))) if e.click_count == 2 => return self.change_points(cx, |rings, _| {
                if rings[r].knots[i].is_sharp() { rings[r].round(i) } else { rings[r].knots[i] = Knot::sharp(rings[r].knots[i].at) }
            }),
            (_, Some(Spot::Knot(r, i))) => {
                if add && !s.picked.insert((r, i)) {
                    s.picked.remove(&(r, i));
                } else if !s.picked.contains(&(r, i)) {
                    s.picked = HashSet::from([(r, i)]);
                }
                Pull::Knots { start: p }
            }
            (_, Some(Spot::Middle(r, i))) => {
                let k = rings[r].split(i, 0.5);
                s.picked = HashSet::from([(r, k)]);
                Pull::Knots { start: p }
            }
            (_, Some(Spot::Side(r, i, t))) if e.click_count == 2 => {
                let k = rings[r].split(i, t);
                s.picked = HashSet::from([(r, k)]);
                Pull::Knots { start: p }
            }
            (_, Some(Spot::Side(r, i, _))) => {
                let n = rings[r].knots.len();
                let ends = [(r, i), (r, (i + 1) % n)];
                if !ends.iter().all(|k| s.picked.contains(k)) {
                    s.picked = kept.into_iter().chain(ends).collect();
                }
                Pull::Knots { start: p }
            }
            (_, None) if e.click_count == 2 => return self.close_points(cx),
            _ => {
                s.picked = kept.clone();
                Pull::Box { start: p, now: p, kept }
            }
        };
        let fresh = rings != s.rings;
        s.held = Some(Held { pull, before: Box::new(node.clone()), rings: rings.clone(), moved: fresh, down: e.position });
        if fresh {
            self.doc.push_undo();
            self.set_points(&node, rings);
        }
        cx.notify();
    }

    pub(super) fn points_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let world = self.vp.screen_to_world(self.area.get(), e.position);
        let near = 7.0 / self.vp.zoom;
        let Some(mut held) = self.shaping.as_mut().and_then(|s| s.held.take()) else {
            let Some(p) = self.shaping.as_ref().and_then(|s| self.doc.node(&s.id)).map(|n| self.place_of(n).back(world)) else { return };
            if let Some(s) = self.shaping.as_mut() {
                let hover = find(&s.rings, &s.picked, s.tool, p, near);
                if hover != s.hover {
                    s.hover = hover;
                    cx.notify();
                }
            }
            return;
        };
        let p = self.place_of(&held.before).back(world);
        let Some(s) = self.shaping.as_mut() else { return };
        s.at = p;
        if !held.moved && (e.position - held.down).magnitude() < 3.0 {
            s.held = Some(held);
            return;
        }
        let first = !std::mem::replace(&mut held.moved, true);
        let mut rings = held.rings.clone();
        let inside = |rings: &[Ring], kept: &HashSet<(usize, usize)>, on: &dyn Fn(P) -> bool| -> HashSet<(usize, usize)> {
            let here = rings.iter().enumerate().flat_map(|(r, ring)| ring.knots.iter().enumerate().filter(|(_, k)| on(k.at)).map(move |(i, _)| (r, i)));
            kept.iter().copied().chain(here).collect()
        };
        let changed = match &mut held.pull {
            Pull::Knots { start } => {
                let mut by = less(p, *start);
                if e.modifiers.shift {
                    by = if by[0].abs() > by[1].abs() { [by[0], 0.0] } else { [0.0, by[1]] };
                }
                if let [(r, i)] = s.picked.iter().copied().collect::<Vec<_>>()[..]
                    && !e.modifiers.control
                    && let Some(k) = rings.get(r).and_then(|g| g.knots.get(i))
                {
                    let to = plus(k.at, by);
                    for (axis, move_by) in by.iter_mut().enumerate() {
                        let others = rings.iter().enumerate().flat_map(|(r2, g)| g.knots.iter().enumerate().filter(move |(i2, _)| (r2, *i2) != (r, i)).map(|(_, q)| q.at[axis]));
                        if let Some(line) = others.filter(|v| (v - to[axis]).abs() < near * 0.6).min_by(|a, b| (a - to[axis]).abs().total_cmp(&(b - to[axis]).abs())) {
                            *move_by = line - k.at[axis];
                        }
                    }
                }
                for (r, i) in &s.picked {
                    if let Some(k) = rings.get_mut(*r).and_then(|g| g.knots.get_mut(*i)) {
                        k.at = plus(k.at, by);
                    }
                }
                true
            }
            Pull::Arm { ring, knot, ahead } => {
                let k = &mut rings[*ring].knots[*knot];
                let to = less(p, k.at);
                k.pull(*ahead, to, e.modifiers.alt);
                true
            }
            Pull::Curl { ring, knot } => {
                let k = &mut rings[*ring].knots[*knot];
                let to = less(p, k.at);
                (k.ahead, k.back) = (to, times(to, -1.0));
                true
            }
            Pull::Bend { ring, side, t } => {
                rings[*ring].bend(*side, *t, p);
                true
            }
            Pull::Rope { trail, kept } => {
                trail.push(p);
                s.picked = inside(&rings, kept, &|q| path::holds(trail, q));
                false
            }
            Pull::Box { start, now, kept } => {
                *now = p;
                let r = Rect2::from_points(*start, p);
                s.picked = inside(&rings, kept, &|q| r.contains(q));
                false
            }
            Pull::Slice { now, .. } => {
                *now = p;
                false
            }
            Pull::Rub => {
                let hit = rings.iter().enumerate().find_map(|(r, g)| g.nearest(p).filter(|n| n.2 < near * 1.2).map(|n| (r, n.0)));
                if let Some((r, i)) = hit {
                    path::drop_side(&mut rings, r, i);
                    s.picked.clear();
                }
                hit.is_some()
            }
        };
        if changed {
            let rub = matches!(held.pull, Pull::Rub);
            if if rub { std::mem::replace(&mut held.down, e.position) == held.down || held.rings == s.rings } else { first } {
                self.doc.push_undo();
            }
            if rub && rings.is_empty() {
                let id = held.before.id.clone();
                self.doc.same_step(|d| d.delete_nodes(&HashSet::from([id.clone()])));
                self.selected.remove(&id);
                self.shaping = None;
                return self.settle_points(cx);
            }
            self.set_points(&held.before, rings);
            if rub && let Some(n) = self.doc.node(&held.before.id).cloned() {
                held.rings = n.more.curves.clone();
                held.before = Box::new(n);
            }
        }
        if let Some(s) = self.shaping.as_mut() {
            s.held = Some(held);
        }
        cx.notify();
    }

    pub(super) fn points_up(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.shaping.as_mut() else { return };
        let Some(held) = s.held.take() else { return };
        match held.pull {
            Pull::Curl { ring, knot } if !held.moved => self.change_points(cx, |rings, _| {
                let g = &mut rings[ring];
                if g.knots[knot].is_sharp() { g.round(knot) } else { g.knots[knot] = Knot::sharp(g.knots[knot].at) }
            }),
            Pull::Rub if !held.moved => {
                if let Some(Spot::Side(r, i, _)) = self.spot_at(held.down) {
                    self.change_points(cx, |rings, picked| {
                        picked.clear();
                        path::drop_side(rings, r, i);
                    });
                } else if let Some(Spot::Knot(r, i)) = self.spot_at(held.down) {
                    self.change_points(cx, |rings, picked| {
                        picked.clear();
                        path::lift(rings, &HashSet::from([(r, i)]));
                    });
                }
            }
            Pull::Slice { start, now } if held.moved => self.change_points(cx, |rings, picked| {
                if let Some(made) = path::slice(rings, start, now) {
                    picked.clear();
                    *rings = made;
                }
            }),
            Pull::Rope { .. } | Pull::Box { .. } | Pull::Slice { .. } => cx.notify(),
            _ if held.moved => self.settle_points(cx),
            _ => cx.notify(),
        }
    }

    fn spot_at(&self, at: Point<Pixels>) -> Option<Spot> {
        let s = self.shaping.as_ref()?;
        let p = self.place_of(self.doc.node(&s.id)?).back(self.vp.screen_to_world(self.area.get(), at));
        find(&s.rings, &s.picked, s.tool, p, 7.0 / self.vp.zoom)
    }

    fn paint_region(&mut self, r: usize, cx: &mut Context<Self>) {
        let Some(s) = self.shaping.as_ref() else { return };
        if !path::outermost(&s.rings, r) {
            return self.change_points(cx, |rings, _| rings[r].full = !rings[r].full);
        }
        let id = s.id.clone();
        self.doc.push_undo();
        if let Some(n) = self.doc.node_mut(&id) {
            if n.fill.is_some() || n.gradient.is_some() {
                let old = n.fill.take();
                n.gradient = None;
                n.stroke = n.stroke.or(Some(StrokeStyle { color: old.unwrap_or(ColorHex::rgb(0x737373)), width: 2.0 }));
            } else {
                n.fill = Some(n.stroke.map_or(ColorHex::rgb(0x737373), |s| s.color));
            }
        }
        self.settle_points(cx);
    }

    pub(super) fn point_act(&mut self, act: PointAct, cx: &mut Context<Self>) {
        let all = |rings: &[Ring]| -> HashSet<(usize, usize)> { rings.iter().enumerate().flat_map(|(r, g)| (0..g.knots.len()).map(move |i| (r, i))).collect() };
        match act {
            PointAct::Done => self.close_points(cx),
            PointAct::All => {
                if let Some(s) = self.shaping.as_mut() {
                    s.picked = all(&s.rings);
                    cx.notify();
                }
            }
            PointAct::Delete => self.change_points(cx, |rings, picked| {
                path::lift(rings, picked);
                picked.clear();
            }),
            PointAct::Loop => self.change_points(cx, |rings, _| {
                let to = !rings.iter().any(|r| r.closed);
                rings.iter_mut().for_each(|r| r.closed = to);
            }),
            PointAct::Round | PointAct::Sharpen => self.change_points(cx, |rings, picked| {
                let on = if picked.is_empty() { all(rings) } else { picked.clone() };
                for (r, i) in on {
                    if act == PointAct::Round { rings[r].round(i) } else { rings[r].knots[i] = Knot::sharp(rings[r].knots[i].at) }
                }
            }),
        }
    }

    pub(super) fn points_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        if m.secondary(cx) {
            if key == "a" {
                self.point_act(PointAct::All, cx);
            }
            return matches!(key, "a" | "x" | "c" | "v" | "d" | "g");
        }
        let step = if m.shift { 10.0 } else { 1.0 };
        let by = match key {
            "left" => [-step, 0.0],
            "right" => [step, 0.0],
            "up" => [0.0, -step],
            "down" => [0.0, step],
            _ => [0.0; 2],
        };
        if by != [0.0; 2] {
            self.change_points(cx, |rings, picked| {
                for (r, i) in picked.iter() {
                    rings[*r].knots[*i].at = plus(rings[*r].knots[*i].at, by);
                }
            });
            return true;
        }
        match key {
            "enter" => self.close_points(cx),
            "escape" => match self.shaping.as_mut().filter(|s| !s.picked.is_empty()) {
                Some(s) => {
                    s.picked.clear();
                    cx.notify();
                }
                None => self.close_points(cx),
            },
            "backspace" | "delete" => self.point_act(PointAct::Delete, cx),
            _ => match TOOLS.iter().find(|t| t.3.eq_ignore_ascii_case(key)) {
                Some(t) => self.pick_points_tool(t.0, cx),
                None => return !matches!(key, "+" | "=" | "-" | "0" | "1"),
            },
        }
        true
    }

    pub(super) fn points_right(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let spot = self.spot_at(at);
        if let Some(s) = self.shaping.as_mut() {
            if let Some(Spot::Knot(r, i)) = spot && !s.picked.contains(&(r, i)) {
                s.picked = HashSet::from([(r, i)]);
            }
            self.points_menu = Some(at);
            cx.notify();
        }
    }

    pub(super) fn paint_points(&self, area: Bounds<Pixels>, t: &Theme, window: &mut Window) {
        let Some(s) = self.shaping.as_ref() else { return };
        let Some(n) = self.doc.node(&s.id) else { return };
        let place = self.place_of(n);
        let vp: Viewport = self.vp;
        let spot = |p: P| vp.world_to_screen(area, place.out(p));
        let hot = s.held.is_none().then_some(s.hover).flatten();

        if let Some(Spot::Fill(r)) = hot {
            let lines: Vec<Vec<P>> = match s.tool {
                PointTool::Paint if !path::outermost(&s.rings, r) => vec![s.rings[r].line()],
                _ => s.rings.iter().filter(|r| r.closed && !r.full).map(Ring::line).collect(),
            };
            let lines: Vec<Vec<Point<Pixels>>> = lines.into_iter().map(|l| l.into_iter().map(spot).collect()).collect();
            hatch(&lines, area, t.info.opacity(0.75), window);
        }

        let mut pen = PathBuilder::stroke(px(1.0));
        for g in &s.rings {
            let Some(first) = g.knots.first() else { continue };
            pen.move_to(spot(first.at));
            for i in 0..g.sides() {
                let c = g.side(i).map(spot);
                if g.is_line(i) { pen.line_to(c[3]) } else { pen.cubic_bezier_to(c[3], c[1], c[2]) }
            }
        }
        if let Ok(path) = pen.build() {
            window.paint_path(path, t.info);
        }

        let lit = |side: (usize, usize), window: &mut Window| {
            let c = s.rings[side.0].side(side.1).map(spot);
            let mut pen = PathBuilder::stroke(px(2.5));
            pen.move_to(c[0]);
            pen.cubic_bezier_to(c[3], c[1], c[2]);
            if let Ok(path) = pen.build() {
                window.paint_path(path, t.info);
            }
        };
        if let Some(Spot::Side(r, i, _) | Spot::Middle(r, i)) = hot {
            lit((r, i), window);
        }

        let dot = |at: Point<Pixels>, r: f32, on: bool, window: &mut Window| {
            let b = Bounds::new(at - point(px(r), px(r)), size(px(r * 2.0), px(r * 2.0)));
            let (inner, edge) = if on { (t.info, gpui::white()) } else { (gpui::white(), t.info) };
            window.paint_quad(fill(b, inner).corner_radii(px(r)).border_widths(px(1.25)).border_color(edge));
        };
        let gem = |at: Point<Pixels>, r: f32, window: &mut Window| {
            for (r, color) in [(r, t.info), (r - 1.4, gpui::white())] {
                let mut pen = PathBuilder::fill();
                pen.move_to(at - point(px(0.0), px(r)));
                pen.line_to(at + point(px(r), px(0.0)));
                pen.line_to(at + point(px(0.0), px(r)));
                pen.line_to(at - point(px(r), px(0.0)));
                pen.close();
                if let Ok(path) = pen.build() {
                    window.paint_path(path, color);
                }
            }
        };
        for (r, g) in s.rings.iter().enumerate() {
            for (i, k) in g.knots.iter().enumerate().filter(|(i, _)| arms_show(&s.rings, &s.picked, r, *i)) {
                for (ahead, arm) in [(true, k.ahead), (false, k.back)] {
                    if long(arm) * vp.zoom < 3.0 {
                        continue;
                    }
                    let (a, b) = (spot(k.at), spot(plus(k.at, arm)));
                    let mut pen = PathBuilder::stroke(px(1.0));
                    pen.move_to(a);
                    pen.line_to(b);
                    if let Ok(path) = pen.build() {
                        window.paint_path(path, t.info.opacity(0.7));
                    }
                    gem(b, if hot == Some(Spot::Arm(r, i, ahead)) { 6.0 } else { 4.6 }, window);
                }
            }
        }
        if let Some(Spot::Middle(r, i)) = hot {
            dot(spot(on_curve(s.rings[r].side(i), 0.5)), 3.0, false, window);
        }
        if let (PointTool::Cut, Some(Spot::Side(r, i, at))) = (s.tool, hot) {
            dot(spot(on_curve(s.rings[r].side(i), at)), 3.5, true, window);
        }
        for (r, g) in s.rings.iter().enumerate() {
            for (i, k) in g.knots.iter().enumerate() {
                let over = hot == Some(Spot::Knot(r, i));
                dot(spot(k.at), if over { 5.0 } else { 3.8 }, s.picked.contains(&(r, i)), window);
            }
        }

        let trail: Vec<Point<Pixels>> = match s.held.as_ref().filter(|h| h.moved).map(|h| &h.pull) {
            Some(Pull::Rope { trail, .. }) => trail.iter().map(|p| spot(*p)).collect(),
            Some(Pull::Box { start, now, .. }) => [*start, [now[0], start[1]], *now, [start[0], now[1]], *start].map(spot).to_vec(),
            Some(Pull::Slice { start, now }) => vec![spot(*start), spot(*now)],
            _ => vec![],
        };
        if let Some((first, rest)) = trail.split_first() {
            let slice = trail.len() == 2;
            for (pen, color) in [(PathBuilder::fill(), t.info.opacity(0.08)), (PathBuilder::stroke(px(1.25)), t.info)].into_iter().skip(usize::from(slice)) {
                let mut pen = pen;
                pen.move_to(*first);
                rest.iter().for_each(|p| pen.line_to(*p));
                if let Ok(path) = pen.build() {
                    window.paint_path(path, color);
                }
            }
        }
    }
}

fn stripes(rings: &[Vec<P>], gap: f32) -> Vec<(P, P)> {
    let all = || rings.iter().flatten();
    let low = all().map(|p| p[0] + p[1]).fold(f32::INFINITY, f32::min);
    let high = all().map(|p| p[0] + p[1]).fold(f32::NEG_INFINITY, f32::max);
    let mut out = vec![];
    let mut at = (low / gap).ceil() * gap;
    while at < high {
        let mut hits = vec![];
        for r in rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                let (da, db) = (a[0] + a[1] - at, b[0] + b[1] - at);
                if (da > 0.0) != (db > 0.0) {
                    hits.push(a[0] + (b[0] - a[0]) * da / (da - db));
                }
            }
        }
        hits.sort_by(f32::total_cmp);
        out.extend(hits.chunks_exact(2).map(|h| ([h[0], at - h[0]], [h[1], at - h[1]])));
        at += gap;
    }
    out
}

fn hatch(rings: &[Vec<Point<Pixels>>], area: Bounds<Pixels>, color: gpui::Hsla, window: &mut Window) {
    let flat: Vec<Vec<P>> = rings.iter().map(|r| r.iter().map(|p| [f32::from(p.x), f32::from(p.y)]).collect()).collect();
    let seen = Rect2 { x: f32::from(area.left()), y: f32::from(area.top()), w: f32::from(area.size.width), h: f32::from(area.size.height) };
    let mut pen = PathBuilder::stroke(px(1.0));
    let mut any = false;
    for (a, b) in stripes(&flat, 11.0).into_iter().filter(|(a, b)| Rect2::from_points(*a, *b).intersects(seen)).take(1500) {
        pen.move_to(point(px(a[0]), px(a[1])));
        pen.line_to(point(px(b[0]), px(b[1])));
        any = true;
    }
    if any && let Ok(path) = pen.build() {
        window.paint_path(path, color);
    }
}

impl VouyApp {
    pub(super) fn points_rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let w = self.design.workspace.read(cx);
        let Some(s) = w.shaping.as_ref() else { return vec![] };
        let act = |icon, label: &str, act: PointAct| row(icon, label, move |this: &mut VouyApp, _, cx| this.design.workspace.update(cx, |w, cx| w.point_act(act, cx)));
        let closed = s.rings.iter().any(|r| r.closed);
        let mut rows = vec![
            act("pt-bend", "Round the points", PointAct::Round),
            act("design-pen", "Make them corners", PointAct::Sharpen),
            act("pt-lasso", if closed { "Open the path" } else { "Close the path" }, PointAct::Loop),
            act("pt-move", "Select all points", PointAct::All),
        ];
        if !s.picked.is_empty() {
            rows.push(act("trash", "Delete the points", PointAct::Delete).danger());
        }
        rows
    }

    pub(super) fn render_points_bar(&self, tool: PointTool, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let wide = f32::from(self.design.workspace.read(cx).area.get().size.width) > 640.0;
        div()
            .id("points-bar")
            .h(px(44.0))
            .px(px(6.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .rounded_full()
            .bg(t.composer)
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(TOOLS.iter().map(|(kind, ic, label, key)| {
                let (kind, on) = (*kind, *kind == tool);
                div()
                    .id(*ic)
                    .h(px(32.0))
                    .px(px(if wide { 11.0 } else { 7.0 }))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(16.0))
                    .cursor_pointer()
                    .when(on, |d| d.bg(t.selected))
                    .when(!on, |d| d.hover(|s| s.bg(t.hover)))
                    .when(kind == PointTool::Paint, |d| d.ml(px(8.0)))
                    .tooltip(tip(format!("{}  {key}", tr(label))))
                    .child(icon(ic, 18.0, if on { t.text } else { t.soft }))
                    .when(wide, |d| d.child(div().text_size(px(13.0)).text_color(if on { t.text } else { t.soft }).child(tr(label))))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.design.workspace.update(cx, |w, cx| {
                            w.pick_points_tool(kind, cx);
                            window.focus(&w.focus, cx);
                        });
                    }))
            }))
            .child(
                crate::ui::icon_button("points-more", "more", 18.0, cx, cx.listener(|this, e: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    let rows = this.points_rows(cx);
                    this.open_right_menu(e.position(), rows, window, cx);
                }))
                .size(px(32.0))
                .rounded(px(16.0))
                .ml(px(8.0))
                .tooltip(tip(tr("More"))),
            )
            .child(
                crate::ui::icon_button("points-done", "close", 18.0, cx, cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.design.workspace.update(cx, |w, cx| w.point_act(PointAct::Done, cx));
                }))
                .size(px(32.0))
                .rounded(px(16.0))
                .tooltip(tip(format!("{}  Esc", tr("Done")))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<Ring> {
        vec![Ring { knots: [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]].map(Knot::sharp).to_vec(), closed: true, full: false }]
    }

    #[test]
    fn the_pointer_finds_points_then_lines_then_the_inside() {
        let (rings, none) = (square(), HashSet::new());
        let at = |p| find(&rings, &none, PointTool::Move, p, 5.0);
        assert_eq!(at([2.0, 1.0]), Some(Spot::Knot(0, 0)));
        assert_eq!(at([50.0, 1.0]), Some(Spot::Middle(0, 0)));
        assert!(matches!(at([25.0, 1.0]), Some(Spot::Side(0, 0, _))));
        assert_eq!(at([40.0, 40.0]), Some(Spot::Fill(0)));
        assert_eq!(at([150.0, 40.0]), None);
    }

    #[test]
    fn stripes_stay_inside_and_out_of_holes() {
        let hole = vec![[30.0, 30.0], [70.0, 30.0], [70.0, 70.0], [30.0, 70.0]];
        let rings = vec![square()[0].line(), hole.clone()];
        let all = stripes(&rings, 10.0);
        assert!(all.len() > 15);
        assert!(all.iter().all(|(a, b)| !path::holds(&hole, times(plus(*a, *b), 0.5))));
    }

    #[test]
    fn a_turned_layer_maps_the_pointer_both_ways() {
        let place = Place::of(Rect2 { x: 10.0, y: 20.0, w: 100.0, h: 40.0 }, 33.0);
        let p = place.back(place.out([12.0, 7.0]));
        assert!(long(less(p, [12.0, 7.0])) < 0.001);
    }
}
