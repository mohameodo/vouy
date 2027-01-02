use std::collections::HashMap;

use super::pixels::{Ex, Fold, Fun, Program, Source};

const FUNS: [(&str, Fun, usize, usize); 29] = [
    ("sin", Fun::Sin, 1, 1), ("cos", Fun::Cos, 1, 1), ("tan", Fun::Tan, 1, 1), ("atan", Fun::Atan, 2, 2), ("abs", Fun::Abs, 1, 1),
    ("floor", Fun::Floor, 1, 1), ("fract", Fun::Fract, 1, 1), ("sqrt", Fun::Sqrt, 1, 1), ("exp", Fun::Exp, 1, 1), ("log", Fun::Log, 1, 1),
    ("sign", Fun::Sign, 1, 1), ("round", Fun::Round, 1, 1), ("pow", Fun::Pow, 2, 2), ("mod", Fun::Mod, 2, 2), ("min", Fun::Min, 2, 2),
    ("max", Fun::Max, 2, 2), ("step", Fun::Step, 2, 2), ("length", Fun::Length, 2, 2), ("mix", Fun::Mix, 3, 3), ("clamp", Fun::Clamp, 3, 3),
    ("smoothstep", Fun::Smooth, 3, 3), ("rand", Fun::Rand, 2, 2), ("noise", Fun::Noise, 2, 2), ("fbm", Fun::Fbm, 2, 2),
    ("R", Fun::R, 2, 3), ("G", Fun::G, 2, 3), ("B", Fun::B, 2, 3), ("A", Fun::A, 2, 3), ("L", Fun::L, 2, 3),
];

pub const GIVEN: [&str; 12] = ["u", "v", "x", "y", "w", "h", "t", "pi", "r", "g", "b", "alpha"];
const MOST_WORK: usize = 16000;

#[derive(Clone, Debug)]
pub struct Shader {
    pub program: Program,
    controls: Vec<String>,
}

struct Reader<'a> {
    toks: Vec<(Tok<'a>, usize)>,
    at: usize,
    names: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tok<'a> {
    Num(f32),
    Word(&'a str),
    Sym(&'a str),
    End,
}

fn split(code: &str) -> Result<Vec<(Tok<'_>, usize)>, String> {
    let (mut out, mut i, mut line) = (vec![], 0, 1);
    let bytes = code.as_bytes();
    while i < bytes.len() {
        let c = bytes[i];
        let from = i;
        if c == b'\n' {
            line += 1;
            i += 1;
        } else if c.is_ascii_whitespace() {
            i += 1;
        } else if code[i..].starts_with("//") {
            while i < bytes.len() && bytes[i] != b'\n' { i += 1 }
        } else if c.is_ascii_digit() || (c == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') { i += 1 }
            out.push((Tok::Num(code[from..i].parse().map_err(|_| format!("line {line}: {} is not a number", &code[from..i]))?), line));
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') { i += 1 }
            out.push((Tok::Word(&code[from..i]), line));
        } else {
            i += if ["<=", ">=", "==", "!="].iter().any(|s| code[i..].starts_with(s)) { 2 } else { 1 };
            let Some(s) = code.get(from..i).filter(|s| "+-*/%^(),;=?:<><=>===!=".contains(*s)) else {
                return Err(format!("line {line}: {:?} does not belong here", code[from..].chars().next().unwrap_or(' ')));
            };
            out.push((Tok::Sym(s), line));
        }
    }
    out.push((Tok::End, line));
    Ok(out)
}

impl<'a> Reader<'a> {
    fn peek(&self) -> Tok<'a> { self.toks[self.at].0 }
    fn bad<T>(&self, what: &str) -> Result<T, String> { Err(format!("line {}: {what}", self.toks[self.at].1)) }
    fn take(&mut self, s: &str) -> bool {
        let yes = self.peek() == Tok::Sym(s);
        if yes { self.at += 1 }
        yes
    }
    fn need(&mut self, s: &str) -> Result<(), String> { if self.take(s) { Ok(()) } else { self.bad(&format!("{s:?} is missing")) } }

    fn all(&mut self, depth: usize) -> Result<Ex, String> {
        if depth > 60 { return self.bad("too deep") }
        let test = self.level(0, depth)?;
        if !self.take("?") { return Ok(test) }
        let yes = self.all(depth + 1)?;
        self.need(":")?;
        Ok(Ex::If(test.into(), yes.into(), self.all(depth + 1)?.into()))
    }

    fn level(&mut self, n: usize, depth: usize) -> Result<Ex, String> {
        const LEVELS: [&[&str]; 3] = [&["<", ">", "<=", ">=", "==", "!="], &["+", "-"], &["*", "/", "%"]];
        let Some(signs) = LEVELS.get(n) else { return self.one(depth) };
        let mut left = self.level(n + 1, depth)?;
        while let Some(s) = signs.iter().find(|s| self.peek() == Tok::Sym(s)) {
            self.at += 1;
            let code = match *s { "<=" => b'l', ">=" => b'g', "==" => b'=', "!=" => b'!', s => s.as_bytes()[0] };
            left = Ex::Two(code, left.into(), self.level(n + 1, depth)?.into());
        }
        Ok(left)
    }

    fn one(&mut self, depth: usize) -> Result<Ex, String> {
        if depth > 60 { return self.bad("too deep") }
        if self.take("-") { return Ok(Ex::Neg(self.one(depth + 1)?.into())) }
        let base = match self.peek() {
            Tok::Num(n) => { self.at += 1; Ex::Num(n) }
            Tok::Sym("(") => {
                self.at += 1;
                let e = self.all(depth + 1)?;
                self.need(")")?;
                e
            }
            Tok::Word(w) => {
                let w = w.to_string();
                self.at += 1;
                if self.take("(") { self.call(&w, depth)? } else {
                    match self.names.iter().rposition(|n| *n == w) {
                        Some(i) => Ex::Var(i),
                        None => return self.bad(&format!("{w} is not known")),
                    }
                }
            }
            _ => return self.bad("a value is missing"),
        };
        if self.take("^") { return Ok(Ex::Call(Fun::Pow, vec![base, self.one(depth + 1)?])) }
        Ok(base)
    }

    fn call(&mut self, w: &str, depth: usize) -> Result<Ex, String> {
        let fold = match w { "sum" => Some(Fold::Sum), "most" => Some(Fold::Most), "least" => Some(Fold::Least), _ => None };
        if let Some(fold) = fold {
            let Tok::Word(name) = self.peek() else { return self.bad("name the counter, like sum(i, 8, ...)") };
            let name = name.to_string();
            self.at += 1;
            self.need(",")?;
            let Tok::Num(n) = self.peek() else { return self.bad("the count must be a plain number") };
            if !(1.0..=64.0).contains(&n) { return self.bad("the count must be from 1 to 64") }
            self.at += 1;
            self.need(",")?;
            self.names.push(name);
            let slot = self.names.len() - 1;
            let body = self.all(depth + 1)?;
            self.names[slot] = format!(" {slot}");
            self.need(")")?;
            return Ok(Ex::Over(fold, slot, n as u32, body.into()));
        }
        let Some((_, fun, least, most)) = FUNS.into_iter().find(|f| f.0 == w) else { return self.bad(&format!("{w}() is not known")) };
        let mut given = vec![];
        while !self.take(")") {
            if !given.is_empty() { self.need(",")? }
            given.push(self.all(depth + 1)?);
        }
        if given.len() < least || given.len() > most { return self.bad(&format!("{w}() takes {least} values")) }
        Ok(Ex::Call(fun, given))
    }
}

fn work(e: &Ex) -> usize {
    1 + match e {
        Ex::Num(_) | Ex::Var(_) => 0,
        Ex::Neg(a) => work(a),
        Ex::Two(_, a, b) => work(a) + work(b),
        Ex::If(a, b, c) => work(a) + work(b).max(work(c)),
        Ex::Call(f, v) => v.iter().map(work).sum::<usize>() + match f { Fun::Fbm => 24, Fun::Noise | Fun::R | Fun::G | Fun::B | Fun::A | Fun::L => 6, _ => 0 },
        Ex::Over(_, _, n, a) => *n as usize * work(a),
    }
}

impl Shader {
    pub fn read(code: &str, controls: &[String]) -> Result<Self, String> {
        let mut names: Vec<String> = GIVEN.iter().map(|s| s.to_string()).collect();
        for c in controls {
            if names.contains(c) || FUNS.iter().any(|f| f.0 == c) { return Err(format!("a control cannot be called {c}")) }
            names.push(c.clone());
        }
        let mut r = Reader { toks: split(code)?, at: 0, names };
        let mut lines = vec![];
        while r.peek() != Tok::End {
            let Tok::Word(name) = r.peek() else { return r.bad("a line starts with a name, like r = 1 - r;") };
            let name = name.to_string();
            r.at += 1;
            r.need("=")?;
            let value = r.all(0)?;
            r.need(";")?;
            let slot = r.names.iter().position(|n| *n == name).unwrap_or_else(|| { r.names.push(name); r.names.len() - 1 });
            lines.push((slot, value));
        }
        if lines.is_empty() { return Err("the code is empty".into()) }
        if lines.iter().map(|(_, e)| work(e)).sum::<usize>() > MOST_WORK { return Err("this is too much work for each pixel, use fewer steps in sum()".into()) }
        Ok(Self { program: Program { slots: r.names.len(), lines }, controls: controls.to_vec() })
    }

    pub fn values(&self, values: &HashMap<String, f32>) -> Vec<f32> {
        self.controls.iter().map(|c| values.get(c).copied().unwrap_or(0.0)).collect()
    }

    pub fn paint(&self, src: &Source, values: &HashMap<String, f32>, time: f32, scale: f32) -> image::RgbaImage {
        let (w, h) = src.size();
        let mut out = image::RgbaImage::new(w, h);
        let start = self.program.start((w, h), &self.values(values), time, scale);
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(1, 10));
        let band = (h as usize).div_ceil(cores).max(1);
        std::thread::scope(|s| {
            for (k, part) in out.as_mut().chunks_mut(band * w as usize * 4).enumerate() {
                let (start, src) = (&start, &src);
                s.spawn(move || self.program.rows(src, start, scale, k * band, part));
            }
        });
        out
    }
}

pub fn source(pic: &image::RgbaImage, scale: f32) -> Source {
    Source::of(pic.width() as usize, pic.height() as usize, pic.as_raw(), scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(code: &str) -> [u8; 4] {
        let pic = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 100, 50, 255]));
        Shader::read(code, &["size".into()]).unwrap().paint(&source(&pic, 1.0), &[("size".to_string(), 2.0)].into(), 0.0, 1.0).get_pixel(3, 3).0
    }

    #[test]
    fn code_changes_pixels() {
        assert_eq!(run("r = 1 - r; k = g; g = b; b = k;"), [55, 50, 100, 255]);
        assert_eq!(run("r = size > 1 ? 1 : 0; g = (1 + 2 * 3 - 7) ^ 2; b = -(-1); alpha = 0.5;"), [255, 0, 255, 128]);
        assert_eq!(run("r = sum(i, 4, i) / 6; g = most(i, 4, i == 2); b = R(0.5, 0.5, 4);"), [255, 255, 200, 255]);
        assert_eq!(run("size = size * 2; r = size / 4; g = 0; b = 1 / 0;"), [255, 0, 0, 255]);
    }

    #[test]
    fn a_packed_effect_paints_the_same_and_says_nothing() {
        let code = "z = sum(i, 6, R(u + i / w * size, v, 1)) / 6;\nr = z > 0.2 ? mix(z, noise(x, y + t), 0.4) : 1 - g;\nsecret = -most(k, 3, k * u); b = secret ^ 2;";
        let pic = image::RgbaImage::from_fn(24, 16, |x, y| image::Rgba([(x * 10) as u8, (y * 14) as u8, 90, 255]));
        let (values, s) = (HashMap::from([("size".to_string(), 2.5)]), Shader::read(code, &["size".into()]).unwrap());
        let raw = super::super::pixels::pack(&[(&s.program, s.values(&values))]);
        let back = super::super::pixels::Packed::open(&raw).unwrap();
        let src = source(&pic, 1.0);
        let mut out = vec![0; 24 * 16 * 4];
        let step = &back.steps[0];
        step.program.rows(&src, &step.program.start((24, 16), &step.values, 1.5, 1.0), 1.0, 0, &mut out);
        assert_eq!(out, s.paint(&src, &values, 1.5, 1.0).into_raw());
        assert!(!String::from_utf8_lossy(&raw).contains("secret"));
        let mut bad = raw.clone();
        bad[20] ^= 1;
        assert!(super::super::pixels::Packed::open(&bad).is_none());
    }

    #[test]
    fn wrong_code_says_where() {
        let bad = |c: &str| Shader::read(c, &[]).unwrap_err();
        assert!(bad("r = 1;\ng = nope;").contains("line 2"));
        assert!(bad("r = sin(1").contains("missing"));
        assert!(bad("r = sum(i, 64, sum(j, 64, fbm(i, j) + fbm(j, i) + fbm(i, i) + fbm(j, j) + fbm(1, j) + fbm(i, 1)));").contains("too much"));
        assert!(bad("r = 1 $ 2;").contains("does not belong"));
        assert!(bad("").contains("empty"));
        assert!(bad(&format!("r = {}1;", "(".repeat(500))).contains("deep"));
    }
}
