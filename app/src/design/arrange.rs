
use std::collections::HashSet;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;

use super::canvas::Guide;
use super::extras::{curve, rings};
use super::model::{DesignDocument, DesignNode, NodeKind, Rect2, VectorProps};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Join {
    Unite,
    Cut,
    Overlap,
    Exclude,
}

impl Join {
    pub const ALL: [Join; 4] = [Join::Unite, Join::Cut, Join::Overlap, Join::Exclude];

    pub fn label(self) -> &'static str {
        match self {
            Self::Unite => "Unite",
            Self::Cut => "Cut out",
            Self::Overlap => "Overlap",
            Self::Exclude => "Exclude",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "union" | "unite" => Self::Unite,
            "subtract" | "cut" | "difference" => Self::Cut,
            "intersect" | "overlap" => Self::Overlap,
            "exclude" | "xor" => Self::Exclude,
            _ => return None,
        })
    }
}

fn outlines(n: &DesignNode, r: Rect2) -> Option<Vec<Vec<[f32; 2]>>> {
    let mut all = match n.kind {
        NodeKind::Ellipse => vec![
            (0..96)
                .map(|i| {
                    let a = i as f32 / 96.0 * std::f32::consts::TAU;
                    [n.w * 0.5 * (1.0 + a.cos()), n.h * 0.5 * (1.0 + a.sin())]
                })
                .collect(),
        ],
        NodeKind::Rect | NodeKind::Frame if n.children.is_empty() => {
            let radii = n.corner_radii();
            let mut pts = vec![];
            for (k, from) in [(1, -90.0_f32), (2, 0.0), (3, 90.0), (0, 180.0)] {
                let r = radii[k];
                let (cx, cy) = (if k == 1 || k == 2 { n.w - r } else { r }, if k < 2 { r } else { n.h - r });
                let steps = if r > 0.5 { 16 } else { 0 };
                pts.extend((0..=steps).map(|i| {
                    let a = (from + 90.0 * i as f32 / steps.max(1) as f32).to_radians();
                    [cx + a.cos() * r, cy + a.sin() * r]
                }));
            }
            vec![pts]
        }
        NodeKind::Vector => {
            let v = n.vector.as_ref().filter(|v| v.closed && v.points.len() > 2)?;
            rings(&v.points, &n.more.breaks)
                .into_iter()
                .map(|ring| {
                    if !n.more.smooth {
                        return ring;
                    }
                    let mut from = ring[0];
                    let mut out = vec![];
                    for [a, b, to] in curve(&ring, true) {
                        out.extend((1..=12).map(|i| {
                            let t = i as f32 / 12.0;
                            let u = 1.0 - t;
                            [0, 1].map(|k| u * u * u * from[k] + 3.0 * u * u * t * a[k] + 3.0 * u * t * t * b[k] + t * t * t * to[k])
                        }));
                        from = to;
                    }
                    out
                })
                .collect()
        }
        _ => return None,
    };
    let (sin, cos) = n.rotation.to_radians().sin_cos();
    for p in all.iter_mut().flatten() {
        let (dx, dy) = (p[0] - n.w * 0.5, p[1] - n.h * 0.5);
        *p = [r.x + n.w * 0.5 + dx * cos - dy * sin, r.y + n.h * 0.5 + dx * sin + dy * cos];
    }
    Some(all)
}

pub fn fit_points(n: &mut DesignNode) {
    let Some(v) = n.vector.as_mut().filter(|v| !v.points.is_empty()) else { return };
    let low = |k: usize| v.points.iter().map(|p| p[k]).fold(f32::INFINITY, f32::min);
    let high = |k: usize| v.points.iter().map(|p| p[k]).fold(f32::NEG_INFINITY, f32::max);
    let (x0, y0, x1, y1) = (low(0), low(1), high(0), high(1));
    v.points.iter_mut().for_each(|p| *p = [p[0] - x0, p[1] - y0]);
    n.x += x0;
    n.y += y0;
    (n.w, n.h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
}

pub fn paste_look(n: &mut DesignNode, from: &DesignNode) {
    (n.fill, n.stroke, n.gradient, n.shadow) = (from.fill, from.stroke, from.gradient, from.shadow);
    (n.blur, n.opacity) = (from.blur, from.opacity);
    (n.more.radial, n.more.dash) = (from.more.radial, from.more.dash);
    if from.kind != NodeKind::Text && n.kind != NodeKind::Text {
        (n.radius, n.more.corners) = (from.radius, from.more.corners);
    }
    if let (Some(a), Some(b)) = (n.text.as_mut(), from.text.as_ref()) {
        (a.font_size, a.font_weight, a.line_height, a.align) = (b.font_size, b.font_weight, b.line_height, b.align);
        (n.more.font, n.more.tracking, n.more.uppercase, n.more.underline, n.more.strike) = (from.more.font, from.more.tracking, from.more.uppercase, from.more.underline, from.more.strike);
        n.h = n.words_height().unwrap_or(n.h);
    }
}

pub fn bring_home(doc: &DesignDocument, cmds: &mut [serde_json::Value], first: usize) {
    use serde_json::{Value, json};
    let root = |id: &str| {
        let mut id = id.to_string();
        while let Some(p) = doc.node(&id)?.parent.clone() {
            id = p;
        }
        doc.node(&id).filter(|n| n.kind == NodeKind::Frame && n.w >= 240.0 && n.h >= 240.0).map(|n| n.id.clone())
    };
    let held_by = |id: &str| root(id).and_then(|i| doc.node(&i)).map(|n| (n.id.clone(), Rect2 { x: n.x, y: n.y, w: n.w, h: n.h }));
    let boards: Vec<_> = doc.root_ids.iter().filter_map(|i| held_by(i)).collect();
    let mut board = if let [one] = &boards[..] { Some(one.clone()) } else { None };
    for (i, c) in cmds.iter_mut().enumerate() {
        if let Some(whole) = c["action"].as_str().filter(|a| a.contains("','")).and_then(mended) {
            *c = whole;
        }
        match c["action"].as_str() {
            Some("update") => board = c["id"].as_str().and_then(held_by).or(board),
            Some("create") if c["parent"].is_null() => {
                let num = |k: &str| c[k].as_f64().map(|v| v as f32);
                let (Some(x), Some(y)) = (num("x"), num("y")) else { continue };
                let r = Rect2 { x, y, w: num("w").or(num("width")).unwrap_or(0.0), h: num("h").or(num("height")).unwrap_or(0.0) };
                let screen = c["kind"] == "frame" && r.w >= 320.0 && r.h >= 500.0;
                let at = board.as_ref().filter(|(_, b)| r.w < b.w * 0.98 || r.h < b.h * 0.98).and_then(|(id, b)| {
                    let held = |r: &Rect2| r.x >= -1.0 && r.y >= -1.0 && r.right() <= b.w + 1.0 && r.bottom() <= b.h + 1.0;
                    let seen = Rect2 { x: x - b.x, y: y - b.y, ..r };
                    Some(seen).filter(held).or(Some(r).filter(|r| !screen && held(r))).map(|at| (id.clone(), at))
                });
                if let Some((id, at)) = at {
                    (c["parent"], c["x"], c["y"]) = (json!(id), json!(at.x), json!(at.y));
                } else if c["kind"] == "frame" && r.w >= 240.0 && r.h >= 240.0 {
                    board = Some((format!("${}", first + i), r));
                }
            }
            _ => {}
        }
    }
    fn mended(action: &str) -> Option<Value> {
        let text = format!("{{\"action\":\"{}", action.replace('\'', "\""));
        text.match_indices('}').map(|(i, _)| i).find_map(|i| serde_json::from_str(&text[..=i]).ok()).or_else(|| serde_json::from_str(&format!("{text}}}")).ok()).or_else(|| serde_json::from_str(&format!("{text}\"}}")).ok())
    }
}

impl DesignDocument {
    pub fn join_shapes(&mut self, ids: &HashSet<String>, how: Join) -> Result<String, String> {
        let roots = self.selection_roots(ids);
        let all: Vec<String> = self.paint_order().into_iter().filter(|i| roots.contains(i)).collect();
        if all.len() < 2 {
            return Err("Pick two shapes or more.".into());
        }
        let mut shapes = vec![];
        for id in &all {
            let found = self.node(id).zip(self.world_rect(id)).and_then(|(n, r)| outlines(n, r));
            shapes.push(found.ok_or_else(|| format!("\"{}\" is not a closed shape.", self.node(id).map_or("", |n| &n.name)))?);
        }
        let rule = match how {
            Join::Unite => OverlayRule::Union,
            Join::Cut => OverlayRule::Difference,
            Join::Overlap => OverlayRule::Intersect,
            Join::Exclude => OverlayRule::Xor,
        };
        let mut made = shapes.remove(0);
        for next in &shapes {
            made = made.overlay(next, rule, FillRule::EvenOdd).into_iter().flatten().collect();
        }
        if made.is_empty() {
            return Err("Nothing would be left.".into());
        }
        let first = all[0].clone();
        let Some(base) = self.node(&first).cloned() else { return Err("The layer is gone.".into()) };
        let o = self.world_origin(base.parent.as_deref());
        self.push_undo();
        let mut breaks = vec![];
        let mut points: Vec<[f32; 2]> = vec![];
        for ring in made {
            if !points.is_empty() {
                breaks.push(points.len());
            }
            points.extend(ring);
        }
        self.same_step(|d| d.delete_nodes(&all[1..].iter().cloned().collect()));
        if let Some(n) = self.node_mut(&first) {
            n.kind = NodeKind::Vector;
            n.name = how.label().into();
            (n.x, n.y, n.rotation) = (-o[0], -o[1], 0.0);
            n.vector = Some(VectorProps { points, closed: true });
            (n.more.breaks, n.more.shape, n.more.smooth, n.more.corners) = (breaks, None, false, None);
            n.more.curves.clear();
            fit_points(n);
        }
        if let Some(p) = base.parent {
            self.apply_auto_layout(&p);
        }
        Ok(first)
    }

    pub fn snap(&self, r: Rect2, moving: &HashSet<String>, parent: Option<&str>, near: f32) -> ([f32; 2], Vec<Guide>) {
        let list = match parent.and_then(|p| self.node(p)) {
            Some(p) => &p.children,
            None => &self.root_ids,
        };
        let mut around: Vec<Rect2> = list.iter().filter(|i| !moving.contains(*i) && self.node(i).is_some_and(|n| n.visible)).filter_map(|i| self.world_rect(i)).collect();
        around.extend(parent.and_then(|p| self.world_rect(p)));
        let marks = |r: &Rect2, upright: bool| if upright { [r.x, r.x + r.w * 0.5, r.right()] } else { [r.y, r.y + r.h * 0.5, r.bottom()] };
        let best = |upright: bool| {
            around
                .iter()
                .flat_map(|a| marks(a, upright))
                .flat_map(|to| marks(&r, upright).map(|m| to - m))
                .filter(|d| d.abs() <= near)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        };
        let even = |upright: bool| {
            let span = |r: &Rect2| if upright { (r.x, r.right(), r.y, r.bottom()) } else { (r.y, r.bottom(), r.x, r.right()) };
            let me = span(&r);
            if me.1 - me.0 < 1.0 {
                return None;
            }
            let parent = parent.and_then(|p| self.world_rect(p)).map(|p| span(&p));
            let mut row: Vec<_> = around.iter().map(span).filter(|s| Some(*s) != parent && s.2 < me.3 && s.3 > me.2).collect();
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut all: Vec<(f32, [(f32, f32); 2])> = vec![];
            for (i, a) in row.iter().enumerate() {
                for b in row[i + 1..].iter().filter(|b| b.0 >= a.1) {
                    let gap = b.0 - a.1;
                    all.push((b.1 + gap - me.0, [(a.1, b.0), (b.1, b.1 + gap)]));
                    all.push((a.0 - gap - me.1, [(a.1, b.0), (a.0 - gap, a.0)]));
                    let half = (gap - (me.1 - me.0)) * 0.5;
                    if half > 0.0 {
                        all.push((a.1 + half - me.0, [(a.1, a.1 + half), (b.0 - half, b.0)]));
                    }
                }
            }
            for p in parent {
                for s in around.iter().map(span).filter(|s| *s != p && s.0 >= p.0 && s.1 <= p.1) {
                    let (near_side, far_side) = (s.0 - p.0, p.1 - s.1);
                    all.push((p.1 - near_side - me.1, [(p.0, s.0), (p.1 - near_side, p.1)]));
                    all.push((p.0 + far_side - me.0, [(s.1, p.1), (p.0, p.0 + far_side)]));
                }
            }
            all.into_iter().filter(|(d, _)| d.abs() <= near).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
        };
        let evens = [even(true), even(false)];
        let edges = [best(true), best(false)];
        let by: [Option<f32>; 2] = std::array::from_fn(|i| edges[i].or(evens[i].map(|e| e.0)));
        let moved = Rect2 { x: r.x + by[0].unwrap_or(0.0), y: r.y + by[1].unwrap_or(0.0), ..r };
        let mut guides: Vec<Guide> = vec![];
        for (i, upright) in [(0, true), (1, false)] {
            if let Some((_, gaps)) = evens[i].filter(|e| by[i] == Some(e.0)) {
                let mid = if upright { r.y + by[1].unwrap_or(0.0) + r.h * 0.5 } else { r.x + by[0].unwrap_or(0.0) + r.w * 0.5 };
                guides.extend(gaps.map(|(from, to)| Guide { upright: !upright, at: mid, from, to }));
            }
        }
        for (upright, by) in [(true, by[0]), (false, by[1])] {
            if by.is_none() {
                continue;
            }
            for at in marks(&moved, upright) {
                let on: Vec<&Rect2> = around.iter().filter(|a| marks(a, upright).iter().any(|m| (m - at).abs() < 0.05)).collect();
                if on.is_empty() {
                    continue;
                }
                let ends = |r: &Rect2| if upright { (r.y, r.bottom()) } else { (r.x, r.right()) };
                let (from, to) = on.iter().map(|r| ends(r)).fold(ends(&moved), |a, b| (a.0.min(b.0), a.1.max(b.1)));
                guides.push(Guide { upright, at, from, to });
            }
        }
        (by.map(|b| b.unwrap_or(0.0)), guides)
    }

    pub fn drop_target(&self, id: &str, at: [f32; 2]) -> Option<String> {
        let size = self.node(id).map_or(0.0, |n| n.w * n.h);
        let open = |f: &DesignNode| f.visible && !self.is_effectively_locked(&f.id) && self.instance_of(&f.id).is_none();
        self.paint_order().into_iter().rev().find(|f| {
            self.node(f).is_some_and(|n| n.kind == NodeKind::Frame && open(n) && (n.w * n.h > size * 1.05 || n.name == "Section"))
                && !self.within(f, id)
                && self.world_rect(f).is_some_and(|r| r.contains(at))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make(d: &mut DesignDocument, c: serde_json::Value) -> String {
        d.apply_agent_command(&c).unwrap()["id"].as_str().unwrap().to_string()
    }

    fn area(n: &DesignNode) -> f32 {
        let v = n.vector.as_ref().unwrap();
        rings(&v.points, &n.more.breaks).iter().map(|r| (0..r.len()).map(|i| { let (a, b) = (r[i], r[(i + 1) % r.len()]); a[0] * b[1] - b[0] * a[1] }).sum::<f32>() * 0.5).sum::<f32>().abs()
    }

    #[test]
    fn stray_layers_go_into_their_screen() {
        let mut d = DesignDocument::empty("Home");
        let run = |d: &mut DesignDocument, text: &str| {
            let mut cmds = super::super::sketch::commands(text).unwrap();
            bring_home(d, &mut cmds, 0);
            let out = d.apply_batch(cmds, &mut vec![]);
            assert!(out.iter().all(Result::is_ok), "{out:?}");
        };
        run(&mut d, "frame 'Phone' 390x844 @100,40\nframe 'Top bar' 350x52 @20,62\nframe 'Desk' 1440x900 @610,40");
        let (phone, desk) = (d.root_ids[0].clone(), d.root_ids[1].clone());
        assert_eq!(d.root_ids.len(), 2);
        run(&mut d, &format!("frame#{phone} r=40\nframe 'Tab' 350x60 @120,780\nrect 'Far' 50x50 @3000,0"));
        let of = |name: &str| d.nodes.iter().find(|n| n.name == name).unwrap();
        assert_eq!((of("Top bar").parent.as_ref(), of("Top bar").x), (Some(&phone), 20.0));
        assert_eq!((of("Tab").parent.as_ref(), of("Tab").x, of("Tab").y), (Some(&phone), 20.0, 740.0));
        assert!(of("Far").parent.is_none() && d.node(&desk).unwrap().children.is_empty());
    }

    #[test]
    fn a_broken_move_is_mended() {
        let mut cmds = vec![json!({"action": "move','id':'frame-46','parent':'frame-24','x':20,'y':296},{"})];
        bring_home(&DesignDocument::empty("Mend"), &mut cmds, 0);
        assert_eq!(cmds[0], json!({"action": "move", "id": "frame-46", "parent": "frame-24", "x": 20, "y": 296}));
    }

    #[test]
    fn a_layer_finds_the_same_gap() {
        let mut d = DesignDocument::empty("Gaps");
        for x in [0, 120] {
            make(&mut d, json!({"action": "create", "kind": "rect", "x": x, "y": 0, "w": 100, "h": 300}));
        }
        let (by, guides) = d.snap(Rect2 { x: 243.0, y: 77.0, w: 90.0, h: 31.0 }, &HashSet::new(), None, 6.0);
        assert_eq!(by, [-3.0, 0.0]);
        assert!(!guides.is_empty());
    }

    #[test]
    fn shapes_join_in_every_way() {
        for (how, want) in [(Join::Unite, 17500.0), (Join::Cut, 7500.0), (Join::Overlap, 2500.0), (Join::Exclude, 15000.0)] {
            let mut d = DesignDocument::empty("t");
            let a = make(&mut d, json!({"action":"create","kind":"rect","x":10,"y":10,"w":100,"h":100}));
            let b = make(&mut d, json!({"action":"create","kind":"rect","x":60,"y":60,"w":100,"h":100}));
            let id = d.join_shapes(&[a, b].into(), how).unwrap();
            assert_eq!(d.nodes.len(), 1);
            assert!((area(d.node(&id).unwrap()) - want).abs() < 5.0, "{how:?} {}", area(d.node(&id).unwrap()));
            assert!(d.undo());
            assert_eq!(d.nodes.len(), 2, "one step back");
        }
    }

    #[test]
    fn a_hole_stays_a_hole() {
        let mut d = DesignDocument::empty("t");
        let a = make(&mut d, json!({"action":"create","kind":"rect","x":0,"y":0,"w":100,"h":100}));
        let b = make(&mut d, json!({"action":"create","kind":"ellipse","x":30,"y":30,"w":40,"h":40}));
        let id = make(&mut d, json!({"action":"combine","ids":[a, b],"mode":"subtract"}));
        let n = d.node(&id).unwrap();
        assert_eq!(n.more.breaks.len(), 1, "{n:?}");
        assert!((area(n) - (10000.0 - std::f32::consts::PI * 400.0)).abs() < 15.0);
        let img = super::super::craft::picture(&d, None, 1.0, 400.0).unwrap();
        assert_eq!(img.get_pixel(74, 74).0[3], 0, "the middle is open");
        assert!(img.get_pixel(34, 34).0[3] > 200);
    }

    #[test]
    fn a_dragged_layer_lines_up() {
        let mut d = DesignDocument::empty("t");
        make(&mut d, json!({"action":"create","kind":"rect","x":100,"y":0,"w":50,"h":50}));
        let b = make(&mut d, json!({"action":"create","kind":"rect","x":103,"y":200,"w":50,"h":50}));
        let (by, guides) = d.snap(d.world_rect(&b).unwrap(), &[b.clone()].into(), None, 5.0);
        assert_eq!(by, [-3.0, 0.0]);
        assert!(guides.contains(&Guide { upright: true, at: 100.0, from: 0.0, to: 250.0 }));
        assert!(d.snap(d.world_rect(&b).unwrap(), &[b].into(), None, 2.0).1.is_empty());
    }
}
