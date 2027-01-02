use image::{Rgba, RgbaImage};

type V = [f32; 3];

fn add(a: V, b: V) -> V { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn mul(a: V, k: f32) -> V { [a[0] * k, a[1] * k, a[2] * k] }
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn len(a: V) -> f32 { dot(a, a).sqrt() }
fn norm(a: V) -> V { mul(a, 1.0 / len(a).max(1e-6)) }
fn blend(a: V, b: V, k: f32) -> V { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k) }

pub const SHAPES: [&str; 12] = ["Ball", "Cube", "Ring", "Tube", "Cone", "Pill", "Gem", "Knot", "Star", "Heart", "Coin", "Arch"];

pub static QUICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn thick(flat: f32, z: f32, half: f32, round: f32) -> f32 {
    let (a, b) = (flat + round, z.abs() - half + round);
    a.max(b).min(0.0) + a.max(0.0).hypot(b.max(0.0)) - round
}

#[derive(Clone, Copy, Debug)]
pub struct Solid {
    pub shape: usize,
    pub color: V,
    pub turn: f32,
    pub tilt: f32,
    pub metal: f32,
    pub rough: f32,
    pub glass: f32,
    pub light: f32,
    pub shadow: f32,
    pub sun: f32,
}

fn far(shape: usize, p: V) -> f32 {
    let flat = (p[0] * p[0] + p[2] * p[2]).sqrt();
    match shape {
        0 => len(p) - 0.95,
        1 => {
            let q: V = std::array::from_fn(|i| p[i].abs() - 0.55);
            len([q[0].max(0.0), q[1].max(0.0), q[2].max(0.0)]) + q[0].max(q[1]).max(q[2]).min(0.0) - 0.13
        }
        2 => ((flat - 0.66).powi(2) + p[1] * p[1]).sqrt() - 0.3,
        3 => {
            let q = [flat - 0.52, p[1].abs() - 0.68];
            q[0].max(q[1]).min(0.0) + q[0].max(0.0).hypot(q[1].max(0.0)) - 0.1
        }
        4 => {
            let (x, y) = (flat, p[1] + 0.72);
            let t = ((x - 0.72) * -0.72 + y * 1.5) / (0.72 * 0.72 + 2.25);
            let c = [x - (0.72 - 0.72 * t.clamp(0.0, 1.0)), y - 1.5 * t.clamp(0.0, 1.0)];
            let inside = y > 0.0 && x < 0.72 * (1.0 - y / 1.5);
            let side = c[0].hypot(c[1]).min(if x < 0.72 { y.abs() } else { 9.0 });
            (if inside { -side } else { side }) - 0.1
        }
        5 => len([p[0], p[1] - p[1].clamp(-0.45, 0.45), p[2]]) - 0.5,
        6 => (p[0].abs() + p[1].abs() * 0.84 + p[2].abs() - 0.84) * 0.57 - 0.03,
        8 => {
            let part = std::f32::consts::PI / 5.0;
            let a = (p[0].atan2(p[1]) + part).rem_euclid(part * 2.0) - part;
            let r = p[0].hypot(p[1]);
            let (x, y) = (r * a.sin().abs(), r * a.cos());
            let (tip, dip) = ([0.0, 0.95], [0.44 * part.sin(), 0.44 * part.cos()]);
            let e = [dip[0] - tip[0], dip[1] - tip[1]];
            let w = [x - tip[0], y - tip[1]];
            let k = ((w[0] * e[0] + w[1] * e[1]) / (e[0] * e[0] + e[1] * e[1])).clamp(0.0, 1.0);
            let d = (w[0] - e[0] * k).hypot(w[1] - e[1] * k);
            let flat = if e[0] * w[1] - e[1] * w[0] < 0.0 { -d } else { d };
            thick(flat - 0.05, p[2], 0.26, 0.12) * 0.9
        }
        9 => {
            let (x, y) = (p[0].abs() / 1.5, (p[1] + 0.86) / 1.5);
            let flat = if x + y > 1.0 {
                (x - 0.25).hypot(y - 0.75) - 0.353_553
            } else {
                let m = 0.5 * (x + y).max(0.0);
                let d = (x * x + (y - 1.0).powi(2)).min((x - m).powi(2) + (y - m).powi(2)).sqrt();
                if x > y { d } else { -d }
            };
            thick(flat * 1.5, p[2], 0.34, 0.22) * 0.85
        }
        10 => {
            let rim = thick(p[0].hypot(p[1]) - 0.95, p[2], 0.17, 0.06);
            let dish = thick(p[0].hypot(p[1]) - 0.74, p[2].abs() - 0.19, 0.06, 0.03);
            rim.max(-dish)
        }
        11 => {
            let (x, y) = (p[0], p[1] + 0.3);
            let flat = (if y > 0.0 { x.hypot(y) - 0.62 } else { x.abs() - 0.62 }).abs() - 0.24;
            thick(flat.max(-y - 0.62), p[2], 0.34, 0.07)
        }
        _ => {
            let a = p[2].atan2(p[0]);
            let turn = |k: f32| {
                let b = a * 1.5 + k * std::f32::consts::PI;
                let (r, y) = (0.62 + 0.24 * b.cos(), 0.24 * b.sin());
                (flat - r).hypot(p[1] - y) - 0.155
            };
            turn(0.0).min(turn(1.0)) * 0.72
        }
    }
}

fn sky(d: V) -> V {
    let up = d[1] * 0.5 + 0.5;
    let base = blend([0.16, 0.16, 0.18], [0.62, 0.66, 0.74], up.powf(1.4));
    let panel = |c: V, w: f32, soft: f32, k: f32| {
        let n = dot(d, norm(c));
        let edge = ((n - w) / soft).clamp(0.0, 1.0);
        edge * edge * (3.0 - 2.0 * edge) * k
    };
    let hot = panel([-0.6, 0.9, 0.75], 0.86, 0.06, 3.4) + panel([1.0, 0.25, 0.35], 0.9, 0.08, 1.5) + panel([-0.1, -0.5, -1.0], 0.8, 0.15, 0.9);
    add(base, [hot, hot * 0.985, hot * 0.96])
}

fn soft_sky(d: V, rough: f32) -> V {
    if rough < 0.04 { return sky(d) }
    let side = norm(if d[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [d[2], 0.0, -d[0]] });
    let up = [d[1] * side[2] - d[2] * side[1], d[2] * side[0] - d[0] * side[2], d[0] * side[1] - d[1] * side[0]];
    let mut sum = [0.0; 3];
    for i in 0..20 {
        let (a, r) = (i as f32 * 2.399963, ((i as f32 + 0.5) / 20.0).sqrt() * rough * 1.25);
        sum = add(sum, sky(norm(add(d, add(mul(side, a.cos() * r), mul(up, a.sin() * r))))));
    }
    mul(sum, 0.05)
}

fn film(c: f32) -> f32 {
    let c = c.max(0.0);
    let m = (c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14);
    m.clamp(0.0, 1.0).powf(1.0 / 2.2)
}

impl Solid {
    fn turned(&self, p: V, back: bool) -> V {
        let k = if back { -1.0 } else { 1.0 };
        let (sy, cy) = (self.turn.to_radians() * k).sin_cos();
        let (sx, cx) = (self.tilt.to_radians() * -k).sin_cos();
        let about_y = |p: V| [p[0] * cy - p[2] * sy, p[1], p[0] * sy + p[2] * cy];
        let about_x = |p: V| [p[0], p[1] * cx - p[2] * sx, p[1] * sx + p[2] * cx];
        if back { about_x(about_y(p)) } else { about_y(about_x(p)) }
    }

    fn slope(&self, p: V) -> V {
        let e = 0.0015;
        let at = |d: V| far(self.shape, add(p, d));
        norm([at([e, 0.0, 0.0]) - at([-e, 0.0, 0.0]), at([0.0, e, 0.0]) - at([0.0, -e, 0.0]), at([0.0, 0.0, e]) - at([0.0, 0.0, -e])])
    }

    fn lit(&self, d: V) -> V {
        let (s, c) = self.sun.to_radians().sin_cos();
        [d[0] * c + d[2] * s, d[1], d[2] * c - d[0] * s]
    }

    fn lit_back(&self, d: V) -> V {
        Self { sun: -self.sun, ..*self }.lit(d)
    }

    fn shade(&self, p: V, to: V) -> f32 {
        let (mut open, mut t) = (1.0f32, 0.05);
        for _ in 0..14 {
            let h = far(self.shape, add(p, mul(to, t)));
            open = open.min(7.0 * h / t);
            t += h.clamp(0.04, 0.3);
            if open < 0.02 || t > 2.4 { break }
        }
        let k = open.clamp(0.0, 1.0);
        0.25 + 0.75 * k * k * (3.0 - 2.0 * k)
    }

    fn see(&self, x: f32, y: f32) -> [f32; 4] {
        let eye = [0.0, 0.25, 5.2];
        let ray = norm([x, y - 0.05, -4.1]);
        let (o, d) = (self.turned(eye, false), self.turned(ray, false));
        let mut t = 3.2;
        for _ in 0..90 {
            let h = far(self.shape, add(o, mul(d, t)));
            if h < 0.0006 * t { return self.skin(add(o, mul(d, t)), ray) }
            t += h * 0.92;
            if t > 7.4 { break }
        }
        let floor = -1.12;
        let mut under = 0.0;
        if ray[1] < -0.01 {
            let k = (floor - eye[1]) / ray[1];
            let p = add(eye, mul(ray, k));
            let r = (p[0] * p[0] / 1.15 + (p[2] + 0.05).powi(2) / 0.55).sqrt();
            under = (1.0 - (r / 1.35).min(1.0)).powi(2) * self.shadow * 0.85 * ((y + 1.14) / 0.14).clamp(0.0, 1.0);
        }
        [0.0, 0.0, 0.0, under]
    }

    fn skin(&self, p: V, ray: V) -> [f32; 4] {
        let n = self.turned(self.slope(p), true);
        let facing = -dot(n, ray);
        let bounce = norm(add(ray, mul(n, 2.0 * facing)));
        let edge = (1.0 - facing.clamp(0.0, 1.0)).powi(5);
        let paint = self.color.map(|c| c.powf(2.2));
        let soft = soft_sky(self.lit_back(n), 1.0);
        let mirror = soft_sky(self.lit_back(bounce), self.rough);
        let sun = self.lit(norm([-0.6, 0.9, 0.75]));
        let own = self.slope(p);
        let key = dot(n, sun).max(0.0);
        let key = if key > 0.0 { key * self.shade(add(p, mul(own, 0.02)), self.turned(sun, false)) } else { 0.0 };
        let dent: f32 = (1..5).map(|i| { let d = i as f32 * 0.09; (d - far(self.shape, add(p, mul(own, d)))).max(0.0) / (1 << i) as f32 }).sum();
        let shade = (1.0 - dent * 3.0).clamp(0.25, 1.0) * (0.72 + 0.28 * (n[1] * 0.5 + 0.5));
        let plain: V = std::array::from_fn(|i| paint[i] * (soft[i] * 0.5 + key * 1.1));
        let f0: V = std::array::from_fn(|i| 0.045 + (paint[i] - 0.045) * self.metal);
        let shine: V = std::array::from_fn(|i| mirror[i] * (f0[i] + (1.0 - f0[i]) * edge) * (1.0 - self.rough * 0.35));
        let mut out: V = std::array::from_fn(|i| (plain[i] * (1.0 - self.metal) + shine[i]) * shade * self.light);
        let mut alpha = 1.0;
        if self.glass > 0.01 {
            let bent = |k: f32| sky(self.lit_back(norm(add(ray, mul(n, -k * facing.max(0.15))))));
            let (r, g, b) = (bent(0.62), bent(0.68), bent(0.74));
            let hue = |i: usize| 0.14 + paint[i] * 0.95;
            let through = [r[0] * hue(0), g[1] * hue(1), b[2] * hue(2)];
            let clear: V = std::array::from_fn(|i| (through[i] * 0.95 * (1.0 - edge) + mirror[i] * (0.06 + 0.94 * edge)) * self.light);
            out = blend(out, clear, self.glass);
            alpha = 1.0 - self.glass * 0.42 * (1.0 - edge);
        }
        [film(out[0]), film(out[1]), film(out[2]), alpha]
    }

    pub fn paint(&self, w: u32, h: u32) -> RgbaImage {
        let quick = QUICK.load(std::sync::atomic::Ordering::Relaxed);
        let spots: &[(f32, f32)] = if quick { &[(0.5, 0.5)] } else { &[(0.25, 0.375), (0.75, 0.125), (0.625, 0.75), (0.125, 0.875)] };
        let share = 255.0 / spots.len() as f32;
        let mut img = RgbaImage::new(w, h);
        let half = w.min(h) as f32 * 0.5;
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(1, 10));
        let band = (h as usize).div_ceil(cores * 3).max(1);
        let (mid_x, mid_y) = (w as f32 * 0.5, h as f32 * 0.5);
        let parts: std::sync::Mutex<Vec<(usize, &mut [u8])>> = std::sync::Mutex::new(img.as_mut().chunks_mut(band * w as usize * 4).enumerate().collect());
        std::thread::scope(|s| {
            for _ in 0..cores {
                s.spawn(|| loop {
                    let Some((k, part)) = parts.lock().unwrap_or_else(|e| e.into_inner()).pop() else { return };
                    for (i, px) in part.chunks_exact_mut(4).enumerate() {
                        let (x, y) = ((i % w as usize) as f32, (k * band + i / w as usize) as f32);
                        let mut sum = [0.0f32; 4];
                        for &(dx, dy) in spots {
                            let c = self.see((x + dx - mid_x) / half * 1.14, (mid_y - y - dy) / half * 1.14);
                            for j in 0..3 { sum[j] += c[j] * c[3] }
                            sum[3] += c[3];
                        }
                        let a = sum[3].max(1e-4);
                        px.copy_from_slice(&Rgba([sum[0] / a * 255.0, sum[1] / a * 255.0, sum[2] / a * 255.0, sum[3] * share].map(|v| (v + 0.5).clamp(0.0, 255.0) as u8)).0);
                    }
                });
            }
        });
        img
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_stands_in_clear_air() {
        for (i, name) in SHAPES.iter().enumerate() {
            for a in [-1.3f32, 1.3] {
                for b in [-1.3f32, 1.3] {
                    assert!(far(i, [a, b, 0.0]) > 0.0, "{name} fills its corner");
                }
            }
            let inside = match i { 2 => [0.66, 0.0, 0.0], 7 => [0.86, 0.0, 0.0], 11 => [0.0, 0.32, 0.0], _ => [0.0; 3] };
            assert!(far(i, inside) < 0.0, "{name} is hollow");
        }
    }
}
