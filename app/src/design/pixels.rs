#[derive(Clone, Debug)]
pub enum Ex {
    Num(f32),
    Var(usize),
    Neg(Box<Ex>),
    Two(u8, Box<Ex>, Box<Ex>),
    If(Box<Ex>, Box<Ex>, Box<Ex>),
    Call(Fun, Vec<Ex>),
    Over(Fold, usize, u32, Box<Ex>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fold {
    Sum,
    Most,
    Least,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fun {
    Sin, Cos, Tan, Atan, Abs, Floor, Fract, Sqrt, Exp, Log, Sign, Round,
    Pow, Mod, Min, Max, Step, Length,
    Mix, Clamp, Smooth,
    Rand, Noise, Fbm,
    R, G, B, A, L,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub slots: usize,
    pub lines: Vec<(usize, Ex)>,
}

pub const ROWS_OF: usize = 12;

impl Program {
    pub fn start(&self, size: (u32, u32), values: &[f32], time: f32, scale: f32) -> Vec<f32> {
        let mut start = vec![0.0f32; self.slots.max(ROWS_OF)];
        for (to, v) in start[ROWS_OF..].iter_mut().zip(values) {
            *to = *v;
        }
        (start[4], start[5], start[6], start[7]) = (size.0 as f32 / scale, size.1 as f32 / scale, time, std::f32::consts::PI);
        start
    }

    pub fn rows(&self, src: &Source, start: &[f32], scale: f32, first: usize, part: &mut [u8]) {
        let (w, h) = src.size();
        let mut vars = start.to_vec();
        for (i, px) in part.chunks_exact_mut(4).enumerate() {
            let (px_x, px_y) = ((i % w as usize) as f32 + 0.5, (first + i / w as usize) as f32 + 0.5);
            vars.copy_from_slice(start);
            (vars[0], vars[1], vars[2], vars[3]) = (px_x / w as f32, px_y / h as f32, px_x / scale, px_y / scale);
            let mut eye = Eye { src, last: ([f32::NAN; 3], [0.0; 4]) };
            let here = eye.look(vars[0], vars[1], 0.0);
            (vars[8], vars[9], vars[10], vars[11]) = (here[0], here[1], here[2], here[3]);
            for (slot, e) in &self.lines {
                vars[*slot] = e.run(&mut vars, &mut eye);
            }
            let a = vars[11].clamp(0.0, 1.0);
            for c in 0..3 {
                px[c] = (vars[8 + c].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
            px[3] = if a.is_finite() { (a * 255.0 + 0.5) as u8 } else { 0 };
        }
    }
}

const FUN: [Fun; 29] = [
    Fun::Sin, Fun::Cos, Fun::Tan, Fun::Atan, Fun::Abs, Fun::Floor, Fun::Fract, Fun::Sqrt, Fun::Exp, Fun::Log, Fun::Sign, Fun::Round, Fun::Pow, Fun::Mod, Fun::Min,
    Fun::Max, Fun::Step, Fun::Length, Fun::Mix, Fun::Clamp, Fun::Smooth, Fun::Rand, Fun::Noise, Fun::Fbm, Fun::R, Fun::G, Fun::B, Fun::A, Fun::L,
];
const SIGNS: [u8; 11] = [b'+', b'-', b'*', b'/', b'%', b'<', b'>', b'l', b'g', b'=', b'!'];

fn needs(f: Fun) -> usize {
    match f {
        Fun::Mix | Fun::Clamp | Fun::Smooth => 3,
        Fun::Atan | Fun::Pow | Fun::Mod | Fun::Min | Fun::Max | Fun::Step | Fun::Length | Fun::Rand | Fun::Noise | Fun::Fbm | Fun::R | Fun::G | Fun::B | Fun::A | Fun::L => 2,
        _ => 1,
    }
}

fn mixed(seed: u32, all: &mut [u8]) {
    let mut s = seed ^ 0x9E37_79B9;
    for b in all {
        s = s.wrapping_add(0x6D2B_79F5);
        let mut z = (s ^ (s >> 15)).wrapping_mul(s | 1);
        z ^= z.wrapping_add((z ^ (z >> 7)).wrapping_mul(z | 61));
        *b ^= (z ^ (z >> 14)) as u8;
    }
}

fn sum_of(all: &[u8]) -> u32 {
    all.iter().fold(0x811C_9DC5, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))
}

pub struct Step {
    pub program: Program,
    pub values: Vec<f32>,
}

pub struct Packed {
    pub steps: Vec<Step>,
}

struct Taker<'a>(&'a [u8]);

impl Taker<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*b)
    }

    fn two(&mut self) -> Option<usize> {
        Some(self.byte()? as usize | (self.byte()? as usize) << 8)
    }

    fn num(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes([self.byte()?, self.byte()?, self.byte()?, self.byte()?]))
    }

    fn ex(&mut self, slots: usize, deep: usize) -> Option<Ex> {
        if deep > 200 {
            return None;
        }
        let slot = |n: usize| (n < slots).then_some(n);
        Some(match self.byte()? {
            0 => Ex::Num(self.num()?),
            1 => Ex::Var(slot(self.two()?)?),
            2 => Ex::Neg(self.ex(slots, deep + 1)?.into()),
            3 => Ex::If(self.ex(slots, deep + 1)?.into(), self.ex(slots, deep + 1)?.into(), self.ex(slots, deep + 1)?.into()),
            4 => {
                let fold = match self.byte()? { 0 => Fold::Sum, 1 => Fold::Most, _ => Fold::Least };
                let (to, n) = (slot(self.two()?)?, self.byte()?.min(64) as u32);
                Ex::Over(fold, to, n, self.ex(slots, deep + 1)?.into())
            }
            n @ 8..40 => {
                let fun = *FUN.get(n as usize - 8)?;
                let count = self.byte()? as usize;
                if count < needs(fun) || count > 3 {
                    return None;
                }
                Ex::Call(fun, (0..count).map(|_| self.ex(slots, deep + 1)).collect::<Option<_>>()?)
            }
            n => Ex::Two(*SIGNS.get((n as usize).checked_sub(64)?)?, self.ex(slots, deep + 1)?.into(), self.ex(slots, deep + 1)?.into()),
        })
    }
}

impl Packed {
    pub fn open(raw: &[u8]) -> Option<Self> {
        let (head, body) = raw.split_at_checked(8)?;
        let seed = u32::from_le_bytes(head[..4].try_into().ok()?);
        if sum_of(body) ^ seed != u32::from_le_bytes(head[4..].try_into().ok()?) {
            return None;
        }
        let mut body = body.to_vec();
        mixed(seed, &mut body);
        let mut t = Taker(&body);
        let steps = (0..t.byte()?)
            .map(|_| {
                let slots = t.two()?;
                let values = (0..t.two()?).map(|_| t.num()).collect::<Option<Vec<_>>>()?;
                let lines = (0..t.two()?).map(|_| Some((t.two().filter(|s| *s < slots)?, t.ex(slots, 0)?))).collect::<Option<_>>()?;
                Some(Step { program: Program { slots, lines }, values })
            })
            .collect::<Option<_>>()?;
        Some(Self { steps })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Ex {
    fn put(&self, out: &mut Vec<u8>) {
        let two = |n: usize, out: &mut Vec<u8>| out.extend((n as u16).to_le_bytes());
        match self {
            Ex::Num(n) => {
                out.push(0);
                out.extend(n.to_le_bytes());
            }
            Ex::Var(i) => {
                out.push(1);
                two(*i, out);
            }
            Ex::Neg(a) => {
                out.push(2);
                a.put(out);
            }
            Ex::If(a, b, c) => {
                out.push(3);
                [a, b, c].iter().for_each(|e| e.put(out));
            }
            Ex::Over(fold, slot, n, e) => {
                out.extend([4, *fold as u8]);
                two(*slot, out);
                out.push(*n as u8);
                e.put(out);
            }
            Ex::Call(f, v) => {
                out.extend([8 + FUN.iter().position(|x| x == f).unwrap_or(0) as u8, v.len() as u8]);
                v.iter().for_each(|e| e.put(out));
            }
            Ex::Two(s, a, b) => {
                out.push(64 + SIGNS.iter().position(|x| x == s).unwrap_or(0) as u8);
                a.put(out);
                b.put(out);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn pack(steps: &[(&Program, Vec<f32>)]) -> Vec<u8> {
    let mut body = vec![steps.len() as u8];
    for (p, values) in steps {
        let two = |n: usize| (n as u16).to_le_bytes();
        body.extend(two(p.slots));
        body.extend(two(values.len()));
        values.iter().for_each(|v| body.extend(v.to_le_bytes()));
        body.extend(two(p.lines.len()));
        for (slot, e) in &p.lines {
            body.extend(two(*slot));
            e.put(&mut body);
        }
    }
    let seed = sum_of(&body).rotate_left(7) ^ 0x5A17_C0DE;
    mixed(seed, &mut body);
    let mut out = seed.to_le_bytes().to_vec();
    out.extend((sum_of(&body) ^ seed).to_le_bytes());
    out.extend(body);
    out
}

pub struct Source {
    steps: Vec<(usize, usize, Vec<[f32; 4]>)>,
    scale: f32,
}

impl Source {
    pub fn of(w: usize, h: usize, raw: &[u8], scale: f32) -> Self {
        let first: Vec<[f32; 4]> = raw
            .chunks_exact(4)
            .take(w * h)
            .map(|p| {
                let a = p[3] as f32 / 255.0;
                [p[0] as f32 / 255.0 * a, p[1] as f32 / 255.0 * a, p[2] as f32 / 255.0 * a, a]
            })
            .collect();
        let mut steps = vec![(w, h, first)];
        while steps.last().is_some_and(|s| s.0.min(s.1) > 2) && steps.len() < 10 {
            let (w, h, old) = &steps[steps.len() - 1];
            let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
            let mut next = Vec::with_capacity(nw * nh);
            for y in 0..nh {
                for x in 0..nw {
                    let at = |dx: usize, dy: usize| old[(y * 2 + dy).min(h - 1) * w + (x * 2 + dx).min(w - 1)];
                    let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                    next.push(std::array::from_fn(|c| four.iter().map(|p| p[c]).sum::<f32>() * 0.25));
                }
            }
            steps.push((nw, nh, next));
        }
        Self { steps, scale }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.steps[0].0 as u32, self.steps[0].1 as u32)
    }

    fn at(&self, step: usize, u: f32, v: f32) -> [f32; 4] {
        if step == 0 { self.smooth(0, u, v) } else { self.soft(step, u, v) }
    }

    fn soft(&self, step: usize, u: f32, v: f32) -> [f32; 4] {
        let (w, h, all) = &self.steps[step.min(self.steps.len() - 1)];
        let (x, y) = (u.clamp(0.0, 1.0) * *w as f32 - 0.5, v.clamp(0.0, 1.0) * *h as f32 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let bell = |t: f32| {
            let s = 1.0 - t;
            [s * s * s / 6.0, (4.0 - 6.0 * t * t + 3.0 * t * t * t) / 6.0, (4.0 - 6.0 * s * s + 3.0 * s * s * s) / 6.0, t * t * t / 6.0]
        };
        let (bx, by) = (bell(x - x0), bell(y - y0));
        let mut out = [0.0; 4];
        for (j, ky) in by.iter().enumerate() {
            let row = (y0 as isize + j as isize - 1).clamp(0, *h as isize - 1) as usize * w;
            for (i, kx) in bx.iter().enumerate() {
                let p = all[row + (x0 as isize + i as isize - 1).clamp(0, *w as isize - 1) as usize];
                let k = kx * ky;
                (0..4).for_each(|c| out[c] += p[c] * k);
            }
        }
        out
    }

    fn smooth(&self, step: usize, u: f32, v: f32) -> [f32; 4] {
        let (w, h, all) = &self.steps[step.min(self.steps.len() - 1)];
        let (x, y) = ((u * *w as f32 - 0.5).clamp(0.0, (*w - 1) as f32), (v * *h as f32 - 0.5).clamp(0.0, (*h - 1) as f32));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1, fx, fy) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1), x.fract(), y.fract());
        let (a, b, c, d) = (all[y0 * w + x0], all[y0 * w + x1], all[y1 * w + x0], all[y1 * w + x1]);
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }
}

struct Eye<'a> {
    src: &'a Source,
    last: ([f32; 3], [f32; 4]),
}

impl Eye<'_> {
    fn look(&mut self, u: f32, v: f32, blur: f32) -> [f32; 4] {
        if self.last.0 == [u, v, blur] { return self.last.1 }
        let out = if !(u.is_finite() && v.is_finite()) {
            [0.0; 4]
        } else {
            let level = (blur * self.src.scale).max(1.0).log2().min(self.src.steps.len() as f32 - 1.0);
            let (lo, part) = (level as usize, level.fract());
            let mut c = self.src.at(lo, u, v);
            if part > 0.01 {
                let n = self.src.at(lo + 1, u, v);
                c = std::array::from_fn(|i| c[i] + (n[i] - c[i]) * part);
            }
            let a = c[3].max(1e-4);
            [c[0] / a, c[1] / a, c[2] / a, c[3]]
        };
        self.last = ([u, v, blur], out);
        out
    }
}

pub fn rand(x: f32, y: f32) -> f32 {
    let mut h = (x.floor() as i32 as u32).wrapping_mul(374761393).wrapping_add((y.floor() as i32 as u32).wrapping_mul(668265263));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

pub fn noise(x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (fx, fy) = (ease(x - x0), ease(y - y0));
    let (a, b, c, d) = (rand(x0, y0), rand(x0 + 1.0, y0), rand(x0, y0 + 1.0), rand(x0 + 1.0, y0 + 1.0));
    (a + (b - a) * fx) * (1.0 - fy) + (c + (d - c) * fx) * fy
}

pub fn fbm(mut x: f32, mut y: f32) -> f32 {
    let (mut sum, mut amp) = (0.0, 0.5);
    for _ in 0..5 {
        sum += noise(x, y) * amp;
        (x, y) = (x * 1.6 - y * 1.2 + 17.3, x * 1.2 + y * 1.6 + 9.1);
        amp *= 0.5;
    }
    sum / 0.96875
}

impl Ex {
    fn run(&self, vars: &mut [f32], eye: &mut Eye) -> f32 {
        let yes = |b: bool| if b { 1.0 } else { 0.0 };
        match self {
            Ex::Num(n) => *n,
            Ex::Var(i) => vars[*i],
            Ex::Neg(a) => -a.run(vars, eye),
            Ex::Two(op, a, b) => {
                let (a, b) = (a.run(vars, eye), b.run(vars, eye));
                match op {
                    b'+' => a + b,
                    b'-' => a - b,
                    b'*' => a * b,
                    b'/' => if b.abs() < 1e-9 { 0.0 } else { a / b },
                    b'%' => if b.abs() < 1e-9 { 0.0 } else { a - b * (a / b).floor() },
                    b'<' => yes(a < b),
                    b'>' => yes(a > b),
                    b'l' => yes(a <= b),
                    b'g' => yes(a >= b),
                    b'=' => yes((a - b).abs() < 1e-5),
                    _ => yes((a - b).abs() >= 1e-5),
                }
            }
            Ex::If(a, b, c) => if a.run(vars, eye) > 0.5 { b.run(vars, eye) } else { c.run(vars, eye) },
            Ex::Over(fold, slot, n, body) => {
                let mut out = match fold { Fold::Sum => 0.0, Fold::Most => f32::NEG_INFINITY, Fold::Least => f32::INFINITY };
                for i in 0..*n {
                    vars[*slot] = i as f32;
                    let v = body.run(vars, eye);
                    out = match fold { Fold::Sum => out + v, Fold::Most => out.max(v), Fold::Least => out.min(v) };
                }
                out
            }
            Ex::Call(f, v) => {
                let a = v[0].run(vars, eye);
                let b = v.get(1).map_or(0.0, |e| e.run(vars, eye));
                let c = v.get(2).map_or(0.0, |e| e.run(vars, eye));
                match f {
                    Fun::Sin => a.sin(),
                    Fun::Cos => a.cos(),
                    Fun::Tan => a.tan(),
                    Fun::Atan => a.atan2(b),
                    Fun::Abs => a.abs(),
                    Fun::Floor => a.floor(),
                    Fun::Fract => a - a.floor(),
                    Fun::Sqrt => a.max(0.0).sqrt(),
                    Fun::Exp => a.min(40.0).exp(),
                    Fun::Log => a.max(1e-9).ln(),
                    Fun::Sign => a.signum(),
                    Fun::Round => a.round(),
                    Fun::Pow => a.max(0.0).powf(b),
                    Fun::Mod => if b.abs() < 1e-9 { 0.0 } else { a - b * (a / b).floor() },
                    Fun::Min => a.min(b),
                    Fun::Max => a.max(b),
                    Fun::Step => yes(b >= a),
                    Fun::Length => a.hypot(b),
                    Fun::Mix => a + (b - a) * c,
                    Fun::Clamp => a.max(b).min(c),
                    Fun::Smooth => {
                        let p = if (b - a).abs() < 1e-9 { yes(c >= a) } else { ((c - a) / (b - a)).clamp(0.0, 1.0) };
                        p * p * (3.0 - 2.0 * p)
                    }
                    Fun::Rand => rand(a, b),
                    Fun::Noise => noise(a, b),
                    Fun::Fbm => fbm(a, b),
                    Fun::R => eye.look(a, b, c)[0],
                    Fun::G => eye.look(a, b, c)[1],
                    Fun::B => eye.look(a, b, c)[2],
                    Fun::A => eye.look(a, b, c)[3],
                    Fun::L => {
                        let p = eye.look(a, b, c);
                        p[0] * 0.299 + p[1] * 0.587 + p[2] * 0.114
                    }
                }
            }
        }
    }
}
