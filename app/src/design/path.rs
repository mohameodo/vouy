use serde::{Deserialize, Serialize};

use super::arrange::fit_points;
use super::model::{DesignNode, NodeKind, VectorProps};

type P = [f32; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Knot {
    pub at: P,
    #[serde(skip_serializing_if = "still")]
    pub back: P,
    #[serde(skip_serializing_if = "still")]
    pub ahead: P,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ring {
    pub knots: Vec<Knot>,
    pub closed: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub full: bool,
}

const STEPS: usize = 16;

fn still(p: &P) -> bool {
    *p == [0.0; 2]
}

pub fn plus(a: P, b: P) -> P { [a[0] + b[0], a[1] + b[1]] }
pub fn less(a: P, b: P) -> P { [a[0] - b[0], a[1] - b[1]] }
pub fn times(a: P, k: f32) -> P { [a[0] * k, a[1] * k] }
fn dot(a: P, b: P) -> f32 { a[0] * b[0] + a[1] * b[1] }
pub fn long(a: P) -> f32 { a[0].hypot(a[1]) }
fn unit(a: P) -> P { times(a, 1.0 / long(a).max(1e-6)) }

pub fn on_curve(c: [P; 4], t: f32) -> P {
    let u = 1.0 - t;
    std::array::from_fn(|k| u * u * u * c[0][k] + 3.0 * u * u * t * c[1][k] + 3.0 * u * t * t * c[2][k] + t * t * t * c[3][k])
}

impl Knot {
    pub fn sharp(at: P) -> Self {
        Self { at, ..Self::default() }
    }

    pub fn is_sharp(&self) -> bool {
        still(&self.back) && still(&self.ahead)
    }

    pub fn pull(&mut self, ahead: bool, to: P, alone: bool) {
        let (this, other) = if ahead { (&mut self.ahead, &mut self.back) } else { (&mut self.back, &mut self.ahead) };
        let aligned = !still(other) && dot(unit(*this), unit(*other)) < -0.985;
        *this = to;
        if aligned && !alone {
            *other = times(unit(to), -long(*other));
        }
    }
}

impl Ring {
    pub fn sides(&self) -> usize {
        if self.closed { self.knots.len() } else { self.knots.len().saturating_sub(1) }
    }

    pub fn side(&self, i: usize) -> [P; 4] {
        let (a, b) = (self.knots[i], self.knots[(i + 1) % self.knots.len()]);
        [a.at, plus(a.at, a.ahead), plus(b.at, b.back), b.at]
    }

    pub fn is_line(&self, i: usize) -> bool {
        still(&self.knots[i].ahead) && still(&self.knots[(i + 1) % self.knots.len()].back)
    }

    pub fn line(&self) -> Vec<P> {
        let Some(first) = self.knots.first() else { return vec![] };
        let mut out = vec![first.at];
        for i in 0..self.sides() {
            if self.is_line(i) {
                out.push(self.side(i)[3]);
            } else {
                let c = self.side(i);
                out.extend((1..=STEPS).map(|s| on_curve(c, s as f32 / STEPS as f32)));
            }
        }
        if self.closed && out.len() > 1 {
            out.pop();
        }
        out
    }

    pub fn nearest(&self, p: P) -> Option<(usize, f32, f32)> {
        (0..self.sides())
            .flat_map(|i| {
                let c = self.side(i);
                (0..24).map(move |s| {
                    let (a, b) = (on_curve(c, s as f32 / 24.0), on_curve(c, (s + 1) as f32 / 24.0));
                    let ab = less(b, a);
                    let k = (dot(less(p, a), ab) / dot(ab, ab).max(1e-9)).clamp(0.0, 1.0);
                    (i, (s as f32 + k) / 24.0, long(less(p, plus(a, times(ab, k)))))
                })
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
    }

    pub fn split(&mut self, i: usize, t: f32) -> usize {
        let [a, b, c, d] = self.side(i);
        let mid = |p: P, q: P| plus(p, times(less(q, p), t));
        let (ab, bc, cd) = (mid(a, b), mid(b, c), mid(c, d));
        let (abc, bcd) = (mid(ab, bc), mid(bc, cd));
        let at = mid(abc, bcd);
        let line = self.is_line(i);
        let next = (i + 1) % self.knots.len();
        let fresh = if line {
            Knot::sharp(at)
        } else {
            self.knots[i].ahead = less(ab, a);
            self.knots[next].back = less(cd, d);
            Knot { at, back: less(abc, at), ahead: less(bcd, at) }
        };
        self.knots.insert(i + 1, fresh);
        i + 1
    }

    pub fn bend(&mut self, i: usize, t: f32, to: P) {
        let c = self.side(i);
        let t = t.clamp(0.12, 0.88);
        let by = less(to, on_curve(c, t));
        let next = (i + 1) % self.knots.len();
        if self.is_line(i) {
            let third = times(less(c[3], c[0]), 1.0 / 3.0);
            (self.knots[i].ahead, self.knots[next].back) = (third, times(third, -1.0));
        }
        let (w1, w2) = (3.0 * (1.0 - t) * (1.0 - t) * t, 3.0 * (1.0 - t) * t * t);
        let (k1, k2) = ((1.0 - t).powi(2), t * t);
        let all = w1 * k1 + w2 * k2;
        self.knots[i].ahead = plus(self.knots[i].ahead, times(by, k1 / all));
        self.knots[next].back = plus(self.knots[next].back, times(by, k2 / all));
    }

    pub fn round(&mut self, i: usize) {
        let n = self.knots.len();
        if n < 2 {
            return;
        }
        let here = self.knots[i].at;
        let before = (self.closed || i > 0).then(|| self.knots[(i + n - 1) % n].at);
        let after = (self.closed || i + 1 < n).then(|| self.knots[(i + 1) % n].at);
        let way = unit(less(after.unwrap_or(here), before.unwrap_or(here)));
        let reach = |p: Option<P>| p.map_or(0.0, |p| long(less(p, here)) / 3.0);
        self.knots[i].back = times(way, -reach(before));
        self.knots[i].ahead = times(way, reach(after));
    }
}

fn span(all: &[P]) -> Option<(P, P)> {
    let first = *all.first()?;
    Some(all.iter().fold((first, first), |(a, b), p| ([a[0].min(p[0]), a[1].min(p[1])], [b[0].max(p[0]), b[1].max(p[1])])))
}

fn flat(rings: &[Ring]) -> (Vec<P>, Vec<usize>, bool) {
    let closed = rings.iter().any(|r| !r.full && r.closed);
    let (mut points, mut breaks) = (vec![], vec![]);
    for r in rings.iter().filter(|r| !r.full && !r.knots.is_empty()) {
        if !points.is_empty() {
            breaks.push(points.len());
        }
        points.extend(r.line());
    }
    (points, breaks, closed)
}

pub fn kept(n: &DesignNode) -> Option<Vec<Ring>> {
    let v = n.vector.as_ref().filter(|v| !v.points.is_empty() && !n.more.curves.is_empty() && !n.more.smooth && n.more.shape.is_none())?;
    let (points, breaks, closed) = flat(&n.more.curves);
    if points.len() != v.points.len() || breaks != n.more.breaks || closed != v.closed {
        return None;
    }
    let ((a0, a1), (b0, b1)) = (span(&points)?, span(&v.points)?);
    let k: P = std::array::from_fn(|i| if a1[i] - a0[i] > 0.01 { (b1[i] - b0[i]) / (a1[i] - a0[i]) } else { 1.0 });
    let near = long(less(b1, b0)).max(1.0) * 0.004 + 0.02;
    let checks: Vec<usize> = (0..6).map(|i| i * (points.len() - 1) / 5).collect();
    for (fx, fy) in [(false, false), (true, false), (false, true), (true, true)] {
        let flip = [fx, fy];
        let place = |p: P| -> P { std::array::from_fn(|i| if flip[i] { b1[i] - (p[i] - a0[i]) * k[i] } else { b0[i] + (p[i] - a0[i]) * k[i] }) };
        if checks.iter().all(|i| long(less(place(points[*i]), v.points[*i])) < near) {
            let arm = |p: P| -> P { std::array::from_fn(|i| p[i] * k[i] * if flip[i] { -1.0 } else { 1.0 }) };
            return Some(n.more.curves.iter().map(|r| Ring { knots: r.knots.iter().map(|q| Knot { at: place(q.at), back: arm(q.back), ahead: arm(q.ahead) }).collect(), ..r.clone() }).collect());
        }
    }
    None
}

pub fn read(n: &DesignNode) -> Option<Vec<Ring>> {
    let ring = |knots| vec![Ring { knots, closed: true, full: false }];
    match n.kind {
        NodeKind::Ellipse => {
            let (rx, ry) = (n.w * 0.5, n.h * 0.5);
            let k = 0.552_284_8;
            Some(ring([(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)].map(|(x, y)| {
                let arm = [-y * rx * k, x * ry * k];
                Knot { at: [rx + x * rx, ry + y * ry], back: times(arm, -1.0), ahead: arm }
            }).to_vec()))
        }
        NodeKind::Rect => {
            let most = n.w.min(n.h) * 0.5;
            let r = n.more.corners.unwrap_or([n.radius; 4]).map(|r| r.clamp(0.0, most));
            let k = 0.552_284_8;
            let mut knots = vec![];
            for (i, (x, y, from, to)) in [(0.0, 0.0, [0.0, 1.0], [1.0, 0.0]), (n.w, 0.0, [-1.0, 0.0], [0.0, 1.0]), (n.w, n.h, [0.0, -1.0], [-1.0, 0.0]), (0.0, n.h, [1.0, 0.0], [0.0, -1.0])].into_iter().enumerate() {
                if r[i] < 0.1 {
                    knots.push(Knot::sharp([x, y]));
                } else {
                    knots.push(Knot { at: plus([x, y], times(from, r[i])), ahead: times(from, -r[i] * k), back: [0.0; 2] });
                    knots.push(Knot { at: plus([x, y], times(to, r[i])), back: times(to, -r[i] * k), ahead: [0.0; 2] });
                }
            }
            Some(ring(knots))
        }
        NodeKind::Vector => kept(n).or_else(|| {
            let v = n.vector.as_ref().filter(|v| v.points.len() > 1)?;
            let near = (n.w.max(n.h) * 0.0012).clamp(0.05, 0.6);
            let all = super::extras::rings(&v.points, &n.more.breaks);
            let out: Vec<Ring> = all
                .iter()
                .map(|r| {
                    if !n.more.smooth && r.len() <= 12 {
                        Ring { knots: r.iter().map(|p| Knot::sharp(*p)).collect(), closed: v.closed, full: false }
                    } else if n.more.smooth && r.len() > 2 {
                        let c = super::extras::curve(r, v.closed);
                        let mut knots: Vec<Knot> = r.iter().map(|p| Knot::sharp(*p)).collect();
                        for (i, [a, b, to]) in c.into_iter().enumerate() {
                            knots[i].ahead = less(a, r[i]);
                            let next = (i + 1) % r.len();
                            knots[next].back = less(b, to);
                        }
                        Ring { knots, closed: v.closed, full: false }
                    } else {
                        fit(r, v.closed, near)
                    }
                })
                .filter(|r| r.knots.len() > 1)
                .collect();
            (!out.is_empty()).then_some(out)
        }),
        _ => None,
    }
}

pub fn write(n: &mut DesignNode, rings: Vec<Ring>) {
    let (sin, cos) = n.rotation.to_radians().sin_cos();
    let (mid, at) = ([n.w * 0.5, n.h * 0.5], [n.x + n.w * 0.5, n.y + n.h * 0.5]);
    let (points, breaks, closed) = flat(&rings);
    let Some((a, b)) = span(&points) else { return };
    let off = less(times(plus(a, b), 0.5), mid);
    let now = [at[0] + off[0] * cos - off[1] * sin, at[1] + off[0] * sin + off[1] * cos];
    n.kind = NodeKind::Vector;
    (n.more.breaks, n.more.shape, n.more.smooth, n.more.corners) = (breaks, None, false, None);
    n.vector = Some(VectorProps { points, closed });
    n.more.curves = rings.into_iter().map(|r| Ring { knots: r.knots.into_iter().map(|k| Knot { at: less(k.at, a), ..k }).collect(), ..r }).collect();
    fit_points(n);
    (n.x, n.y) = (now[0] - n.w * 0.5, now[1] - n.h * 0.5);
}

pub fn lift(rings: &mut Vec<Ring>, picked: &std::collections::HashSet<(usize, usize)>) {
    for (r, ring) in rings.iter_mut().enumerate() {
        let mut i = 0;
        ring.knots.retain(|_| {
            i += 1;
            !picked.contains(&(r, i - 1))
        });
    }
    rings.retain(|r| r.knots.len() > if r.closed { 2 } else { 1 });
}

pub fn open_at(rings: &mut Vec<Ring>, r: usize, i: usize) {
    let ring = &mut rings[r];
    if ring.closed {
        ring.knots.rotate_left(i);
        let mut last = ring.knots[0];
        last.ahead = [0.0; 2];
        ring.knots[0].back = [0.0; 2];
        ring.knots.push(last);
        ring.closed = false;
    } else if i > 0 && i + 1 < ring.knots.len() {
        let mut rest = ring.knots.split_off(i);
        let mut end = rest[0];
        (end.ahead, rest[0].back) = ([0.0; 2], [0.0; 2]);
        ring.knots.push(end);
        rings.insert(r + 1, Ring { knots: rest, closed: false, full: false });
    }
}

pub fn drop_side(rings: &mut Vec<Ring>, r: usize, i: usize) {
    let ring = &mut rings[r];
    if ring.closed {
        let n = ring.knots.len();
        ring.knots.rotate_left((i + 1) % n);
        ring.closed = false;
    } else {
        let rest = ring.knots.split_off(i + 1);
        rings.insert(r + 1, Ring { knots: rest, closed: false, full: false });
    }
    for ring in rings.iter_mut().filter(|r| !r.closed) {
        if let Some(k) = ring.knots.first_mut() {
            k.back = [0.0; 2];
        }
        if let Some(k) = ring.knots.last_mut() {
            k.ahead = [0.0; 2];
        }
    }
    rings.retain(|r| r.knots.len() > 1);
}

fn crossing(a: P, b: P, c: P, d: P) -> Option<f32> {
    let (r, s, q) = (less(b, a), less(d, c), less(c, a));
    let under = r[0] * s[1] - r[1] * s[0];
    if under.abs() < 1e-9 {
        return None;
    }
    let (t, u) = ((q[0] * s[1] - q[1] * s[0]) / under, (q[0] * r[1] - q[1] * r[0]) / under);
    ((0.0..1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

pub fn slice(rings: &[Ring], from: P, to: P) -> Option<Vec<Ring>> {
    let mut out = vec![];
    let mut done = false;
    for ring in rings {
        let mut ring = ring.clone();
        let mut cuts = vec![];
        for i in (0..ring.sides()).rev() {
            let c = ring.side(i);
            let n = if ring.is_line(i) { 1 } else { 48 };
            let mut hits: Vec<f32> = (0..n).filter_map(|s| {
                let (a, b) = (s as f32 / n as f32, (s + 1) as f32 / n as f32);
                crossing(on_curve(c, a), on_curve(c, b), from, to).map(|k| a + (b - a) * k)
            }).collect();
            hits.sort_by(|a, b| b.total_cmp(a));
            let mut top = 1.0;
            for t in hits {
                ring.split(i, t / top);
                cuts.iter_mut().for_each(|c| *c += 1);
                cuts.push(i + 1);
                top = t;
            }
        }
        cuts.sort();
        if cuts.is_empty() || ring.closed && cuts.len() % 2 == 1 {
            out.push(ring);
            continue;
        }
        done = true;
        let n = ring.knots.len();
        let ends: Vec<(usize, usize)> = if ring.closed {
            (0..cuts.len()).map(|k| (cuts[k], if k + 1 < cuts.len() { cuts[k + 1] } else { cuts[0] + n })).collect()
        } else {
            let all: Vec<usize> = [0].into_iter().chain(cuts).chain([n - 1]).collect();
            all.windows(2).map(|w| (w[0], w[1])).collect()
        };
        for (a, b) in ends {
            let mut knots: Vec<Knot> = (a..=b).map(|i| ring.knots[i % n]).collect();
            let last = knots.len() - 1;
            (knots[0].back, knots[last].ahead) = ([0.0; 2], [0.0; 2]);
            if knots.len() > 1 {
                out.push(Ring { knots, closed: ring.closed, full: ring.full });
            }
        }
    }
    done.then_some(out)
}

pub fn under(rings: &[Ring], p: P) -> Option<usize> {
    let size = |r: &[P]| span(r).map_or(0.0, |(a, b)| (b[0] - a[0]) * (b[1] - a[1]));
    rings.iter().enumerate().filter(|(_, r)| r.closed).map(|(i, r)| (i, r.line())).filter(|(_, l)| holds(l, p)).min_by(|a, b| size(&a.1).total_cmp(&size(&b.1))).map(|(i, _)| i)
}

pub fn outermost(rings: &[Ring], r: usize) -> bool {
    let Some(p) = rings[r].knots.first().map(|k| k.at) else { return true };
    !rings.iter().enumerate().any(|(i, o)| i != r && o.closed && holds(&o.line(), p))
}

pub fn inside(rings: &[Vec<P>], p: P) -> bool {
    rings.iter().filter(|r| holds(r, p)).count() % 2 == 1
}

pub fn holds(r: &[P], p: P) -> bool {
    (0..r.len()).fold(false, |on, i| {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        on ^ ((a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0])
    })
}

pub fn fit(points: &[P], closed: bool, near: f32) -> Ring {
    let mut pts: Vec<P> = vec![];
    for p in points {
        if pts.last().is_none_or(|q| long(less(*p, *q)) > 0.01) {
            pts.push(*p);
        }
    }
    if closed && pts.len() > 2 && long(less(pts[0], pts[pts.len() - 1])) <= 0.01 {
        pts.pop();
    }
    let n = pts.len();
    if n < 3 {
        return Ring { knots: pts.into_iter().map(Knot::sharp).collect(), closed: false, full: false };
    }
    let size = span(&pts).map_or(1.0, |(a, b)| long(less(b, a)));
    let turn = |i: usize| {
        let (a, b) = (unit(less(pts[i], pts[(i + n - 1) % n])), unit(less(pts[(i + 1) % n], pts[i])));
        dot(a, b).clamp(-1.0, 1.0).acos().to_degrees()
    };
    let gap = |i: usize| long(less(pts[(i + 1) % n], pts[i]));
    let straight = |i: usize| gap(i) > size * 0.02 && gap(i) > 2.5 * gap((i + 1) % n).min(gap((i + n - 1) % n)) || gap(i) > size * 0.12;
    let whole = if closed { n } else { n - 1 };
    let lines: Vec<bool> = (0..n).map(|i| i < whole && straight(i)).collect();
    let corner: Vec<bool> = (0..n).map(|i| (!closed && (i == 0 || i == n - 1)) || turn(i) > 28.0).collect();
    let mut stops: Vec<usize> = (0..n).filter(|i| corner[*i] || lines[*i] || lines[(*i + n - 1) % n]).collect();
    if closed && stops.len() < 2 {
        let side = |k: usize, s: f32| (0..n).max_by(|a, b| (pts[*a][k] * s).total_cmp(&(pts[*b][k] * s))).unwrap_or(0);
        stops.extend([side(1, -1.0), side(0, 1.0), side(1, 1.0), side(0, -1.0)]);
        stops.sort();
        stops.dedup();
    }
    let way = |i: usize, ahead: bool| -> P {
        let (b, a) = ((i + n - 1) % n, (i + 1) % n);
        if corner[i] {
            return if ahead { unit(less(pts[a], pts[i])) } else { unit(less(pts[b], pts[i])) };
        }
        let d = if lines[i] { unit(less(pts[a], pts[i])) } else if lines[b] { unit(less(pts[i], pts[b])) } else { unit(less(pts[a], pts[b])) };
        if ahead { d } else { times(d, -1.0) }
    };
    let mut knots = vec![Knot::sharp(pts[stops[0]])];
    let count = if closed { stops.len() } else { stops.len() - 1 };
    for s in 0..count {
        let (from, to) = (stops[s], stops[(s + 1) % stops.len()]);
        let run: Vec<P> = (0..=(to + n - from - 1) % n + 1).map(|k| pts[(from + k) % n]).collect();
        if run.len() == 2 {
            knots.push(Knot::sharp(run[1]));
        } else {
            smooth_run(&run, way(from, true), way(to, false), near, 0, &mut knots);
        }
    }
    if closed && let Some(last) = knots.pop() {
        knots[0].back = last.back;
    }
    Ring { knots, closed, full: false }
}

fn smooth_run(run: &[P], from: P, to: P, near: f32, deep: usize, out: &mut Vec<Knot>) {
    let (first, last) = (run[0], run[run.len() - 1]);
    let mut at = vec![0.0f32];
    for w in run.windows(2) {
        at.push(at[at.len() - 1] + long(less(w[1], w[0])));
    }
    let total = at[at.len() - 1].max(1e-6);
    at.iter_mut().for_each(|t| *t /= total);
    let (mut best, mut worst) = (([0.0; 2], [0.0; 2]), (f32::INFINITY, run.len() / 2));
    for _ in 0..5 {
        let c = best_curve(run, &at, from, to);
        let bad = run.iter().zip(&at).enumerate().map(|(i, (p, t))| (long(less(on_curve(c, *t), *p)), i)).fold((0.0, run.len() / 2), |a: (f32, usize), b| if b.0 > a.0 { b } else { a });
        if bad.0 < worst.0 {
            (best, worst) = ((less(c[1], c[0]), less(c[2], c[3])), bad);
        }
        if worst.0 < near {
            break;
        }
        for (p, t) in run.iter().zip(at.iter_mut()) {
            *t = closer(c, *p, *t);
        }
    }
    if worst.0 > near && run.len() > 4 && deep < 7 {
        let cut = worst.1.clamp(2, run.len() - 3);
        let mid = unit(less(run[cut + 1], run[cut - 1]));
        smooth_run(&run[..=cut], from, times(mid, -1.0), near, deep + 1, out);
        return smooth_run(&run[cut..], mid, to, near, deep + 1, out);
    }
    if let Some(k) = out.last_mut() {
        k.at = first;
        k.ahead = best.0;
    }
    out.push(Knot { at: last, back: best.1, ahead: [0.0; 2] });
}

fn closer(c: [P; 4], p: P, t: f32) -> f32 {
    let u = 1.0 - t;
    let d: P = std::array::from_fn(|k| 3.0 * (u * u * (c[1][k] - c[0][k]) + 2.0 * u * t * (c[2][k] - c[1][k]) + t * t * (c[3][k] - c[2][k])));
    let dd: P = std::array::from_fn(|k| 6.0 * (u * (c[2][k] - 2.0 * c[1][k] + c[0][k]) + t * (c[3][k] - 2.0 * c[2][k] + c[1][k])));
    let off = less(on_curve(c, t), p);
    let under = dot(d, d) + dot(off, dd);
    if under.abs() < 1e-9 { t } else { (t - dot(off, d) / under).clamp(0.0, 1.0) }
}

fn best_curve(run: &[P], at: &[f32], from: P, to: P) -> [P; 4] {
    let (a, d) = (run[0], run[run.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in run.iter().zip(at) {
        let u = 1.0 - t;
        let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        let (v0, v1) = (times(from, b1), times(to, b2));
        let rest = less(*p, plus(times(a, b0 + b1), times(d, b2 + b3)));
        (c00, c01, c11) = (c00 + dot(v0, v0), c01 + dot(v0, v1), c11 + dot(v1, v1));
        (x0, x1) = (x0 + dot(v0, rest), x1 + dot(v1, rest));
    }
    let det = c00 * c11 - c01 * c01;
    let chord = long(less(d, a));
    let (mut l, mut r) = if det.abs() > 1e-9 { ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det) } else { (0.0, 0.0) };
    if l < chord * 0.01 || r < chord * 0.01 || l > chord * 3.0 || r > chord * 3.0 {
        (l, r) = (chord / 3.0, chord / 3.0);
    }
    [a, plus(a, times(from, l)), plus(d, times(to, r)), d]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(kind: NodeKind, x: f32, y: f32, w: f32, h: f32) -> DesignNode {
        DesignNode::new("a".into(), "a".into(), kind, x, y, w, h)
    }

    fn worst(ring: &Ring, points: &[P]) -> f32 {
        points.iter().filter_map(|p| ring.nearest(*p)).map(|n| n.2).fold(0.0, f32::max)
    }

    #[test]
    fn a_flat_circle_becomes_a_few_curves() {
        let pts: Vec<P> = (0..120).map(|i| (i as f32 * 3.0).to_radians().sin_cos()).map(|(s, c)| [100.0 + c * 100.0, 100.0 + s * 100.0]).collect();
        let ring = fit(&pts, true, 0.3);
        assert!(ring.closed && ring.knots.len() <= 8, "{} points", ring.knots.len());
        assert!(worst(&ring, &pts) < 0.5, "{}", worst(&ring, &pts));
    }

    #[test]
    fn a_square_keeps_its_four_corners() {
        let ring = fit(&[[0.0, 0.0], [80.0, 0.0], [80.0, 60.0], [0.0, 60.0]], true, 0.3);
        assert_eq!(ring.knots.len(), 4);
        assert!(ring.knots.iter().all(Knot::is_sharp));
    }

    #[test]
    fn a_round_box_keeps_its_straight_sides() {
        let mut n = made(NodeKind::Rect, 0.0, 0.0, 300.0, 200.0);
        n.radius = 40.0;
        let flat = read(&n).unwrap()[0].line();
        let ring = fit(&flat, true, 0.3);
        assert_eq!(ring.knots.len(), 8, "{ring:?}");
        assert!(worst(&ring, &flat) < 0.5);
        assert_eq!((0..8).filter(|i| ring.is_line(*i)).count(), 4);
    }

    #[test]
    fn curves_follow_a_resize_and_a_mirror() {
        let mut n = made(NodeKind::Ellipse, 10.0, 20.0, 100.0, 60.0);
        let rings = read(&n).unwrap();
        write(&mut n, rings);
        assert!((n.x - 10.0).abs() < 0.1 && (n.w - 100.0).abs() < 0.2);
        let mut odd = read(&n).unwrap();
        odd[0].knots[1].at[0] += 30.0;
        write(&mut n, odd);
        let w = n.w;
        for p in &mut n.vector.as_mut().unwrap().points {
            p[0] = (w - p[0]) * 2.0;
        }
        n.w *= 2.0;
        let now = kept(&n).expect("still the same shape");
        assert!(now[0].knots[1].at[0] < 1.0, "{:?}", now[0].knots[1]);
    }

    #[test]
    fn a_turned_shape_stays_where_it_is_when_it_grows() {
        let mut n = made(NodeKind::Rect, 0.0, 0.0, 100.0, 50.0);
        n.radius = 0.0;
        n.rotation = 90.0;
        let mut rings = read(&n).unwrap();
        rings[0].knots[1].at[0] += 40.0;
        rings[0].knots[2].at[0] += 40.0;
        write(&mut n, rings);
        assert!((n.w - 140.0).abs() < 0.01);
        let mid = [n.x + n.w * 0.5, n.y + n.h * 0.5];
        assert!((mid[0] - 50.0).abs() < 0.01 && (mid[1] - 45.0).abs() < 0.01, "{mid:?}");
    }

    #[test]
    fn a_bent_side_passes_under_the_pointer() {
        let mut ring = Ring { knots: vec![Knot::sharp([0.0, 0.0]), Knot::sharp([90.0, 0.0])], closed: false, full: false };
        ring.bend(0, 0.5, [45.0, 30.0]);
        assert!(long(less(on_curve(ring.side(0), 0.5), [45.0, 30.0])) < 0.01);
        let before = ring.line();
        ring.split(0, 0.3);
        assert!(worst(&ring, &before) < 0.1);
    }

    fn square(x: f32, y: f32, side: f32) -> Ring {
        Ring { knots: [[x, y], [x + side, y], [x + side, y + side], [x, y + side]].map(Knot::sharp).to_vec(), closed: true, full: false }
    }

    #[test]
    fn a_cut_across_a_ring_leaves_two_halves_and_the_hole_stays_open() {
        let made = slice(&[square(0.0, 0.0, 100.0), square(40.0, 40.0, 20.0)], [50.0, -10.0], [50.0, 110.0]).unwrap();
        assert_eq!(made.len(), 4);
        let lines: Vec<Vec<P>> = made.iter().map(Ring::line).collect();
        for (p, on) in [([20.0, 50.0], true), ([80.0, 50.0], true), ([45.0, 50.0], false), ([55.0, 50.0], false), ([45.0, 20.0], true)] {
            assert_eq!(inside(&lines, p), on, "{p:?}");
        }
        assert!(slice(&[square(0.0, 0.0, 10.0)], [20.0, 0.0], [20.0, 9.0]).is_none());
    }

    #[test]
    fn a_cut_or_erased_side_opens_the_line() {
        let mut rings = vec![square(0.0, 0.0, 10.0)];
        open_at(&mut rings, 0, 2);
        assert!(!rings[0].closed && rings[0].knots.len() == 5);
        assert_eq!(rings[0].knots[0].at, rings[0].knots[4].at);
        open_at(&mut rings, 0, 2);
        assert_eq!(rings.len(), 2);
        let mut rings = vec![square(0.0, 0.0, 10.0)];
        drop_side(&mut rings, 0, 1);
        assert_eq!((rings[0].knots[0].at, rings[0].knots[3].at), ([10.0, 10.0], [10.0, 0.0]));
    }

    #[test]
    fn paint_finds_the_smallest_ring_under_the_pointer() {
        let rings = [square(0.0, 0.0, 100.0), square(40.0, 40.0, 20.0)];
        assert_eq!(under(&rings, [50.0, 50.0]), Some(1));
        assert_eq!(under(&rings, [10.0, 50.0]), Some(0));
        assert!(outermost(&rings, 0) && !outermost(&rings, 1));
    }
}
