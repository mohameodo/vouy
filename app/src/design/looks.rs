use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::model::{ColorHex, DesignDocument, DesignNode, LayoutMode, NodeKind, Rect2};
use super::shader::{Shader, source};
use super::solid::{SHAPES, Solid};
use super::{craft, export};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub name: String,
    #[serde(default)]
    pub min: f32,
    #[serde(default)]
    pub max: f32,
    pub value: f32,
    #[serde(default)]
    pub color: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub pad: f32,
    #[serde(default)]
    pub controls: Vec<Control>,
    pub code: String,
    #[serde(skip)]
    pub own: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Look {
    pub effect: String,
    pub values: BTreeMap<String, f32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    pub shape: u8,
    pub turn: f32,
    pub tilt: f32,
    pub metal: f32,
    pub rough: f32,
    pub glass: f32,
    pub light: f32,
    pub shadow: f32,
    pub sun: f32,
    pub spin: f32,
}

impl Default for Form {
    fn default() -> Self {
        Self { shape: 1, turn: 32.0, tilt: 18.0, metal: 0.0, rough: 0.3, glass: 0.0, light: 1.0, shadow: 0.5, sun: 0.0, spin: 0.0 }
    }
}

impl Form {
    pub fn patch(&mut self, v: &Value) -> Result<(), String> {
        if let Some(s) = v["shape"].as_str().or(v.as_str()) {
            let s = match s.to_ascii_lowercase().as_str() {
                "sphere" => "ball".to_string(),
                "box" => "cube".to_string(),
                "torus" | "donut" => "ring".to_string(),
                "cylinder" => "tube".to_string(),
                "capsule" => "pill".to_string(),
                "diamond" | "octahedron" => "gem".to_string(),
                "disc" | "disk" | "medal" => "coin".to_string(),
                s => s.to_string(),
            };
            self.shape = SHAPES.iter().position(|n| n.eq_ignore_ascii_case(&s)).ok_or_else(|| format!("unknown 3D shape {s:?}: use {}", SHAPES.join(", ")))? as u8;
        }
        for (key, to, lo, hi) in [
            ("turn", &mut self.turn, -360.0, 360.0),
            ("tilt", &mut self.tilt, -360.0, 360.0),
            ("metal", &mut self.metal, 0.0, 1.0),
            ("rough", &mut self.rough, 0.0, 1.0),
            ("glass", &mut self.glass, 0.0, 1.0),
            ("light", &mut self.light, 0.1, 3.0),
            ("shadow", &mut self.shadow, 0.0, 1.0),
            ("sun", &mut self.sun, -180.0, 180.0),
            ("spin", &mut self.spin, -360.0, 360.0),
        ] {
            if let Some(n) = v[key].as_f64() {
                *to = (n as f32).clamp(lo, hi);
            }
        }
        Ok(())
    }

    fn solid(&self, color: ColorHex) -> Solid {
        let c = color.rgb;
        Solid {
            shape: self.shape as usize % SHAPES.len(),
            color: [16, 8, 0].map(|s| ((c >> s) & 255) as f32 / 255.0),
            turn: self.turn,
            tilt: self.tilt,
            metal: self.metal,
            rough: self.rough,
            glass: self.glass,
            light: self.light,
            shadow: self.shadow,
            sun: self.sun,
        }
    }
}

fn hex(s: &str) -> Option<f32> {
    ColorHex::parse(s).map(|c| c.rgb as f32)
}

fn controls_of(text: &str) -> Vec<Control> {
    text.split(';')
        .filter_map(|one| {
            let mut w = one.split_whitespace();
            let name = w.next()?.to_string();
            let rest: Vec<&str> = w.collect();
            if let [c] = rest[..] {
                return Some(Control { name, min: 0.0, max: 0.0, value: hex(c)?, color: true });
            }
            let n: Vec<f32> = rest.iter().filter_map(|v| v.parse().ok()).collect();
            let [min, max, value] = n[..] else { return None };
            Some(Control { name, min, max, value, color: false })
        })
        .collect()
}

pub fn built_in() -> &'static [Effect] {
    static ALL: OnceLock<Vec<Effect>> = OnceLock::new();
    ALL.get_or_init(|| {
        include_str!("effects/all.txt")
            .split("# ")
            .filter_map(|one| {
                let (head, rest) = one.split_once('\n')?;
                let (controls, code) = rest.split_once('\n')?;
                let mut h = head.split('|').map(str::trim);
                Some(Effect { name: h.next()?.into(), group: h.next()?.into(), pad: h.next()?.parse().ok()?, controls: controls_of(controls), code: code.trim().into(), own: false })
            })
            .collect()
    })
}

fn own_file() -> PathBuf {
    DesignDocument::storage_dir().join("effects.json")
}

static OWN: Mutex<Option<Vec<Effect>>> = Mutex::new(None);

pub fn own() -> Vec<Effect> {
    let mut own = OWN.lock().unwrap_or_else(|e| e.into_inner());
    own.get_or_insert_with(|| {
        let mut all: Vec<Effect> = std::fs::read_to_string(own_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        all.iter_mut().for_each(|e| e.own = true);
        all
    })
    .clone()
}

fn keep_own(all: Vec<Effect>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
    let file = own_file();
    std::fs::create_dir_all(DesignDocument::storage_dir()).map_err(|e| e.to_string())?;
    let fresh = file.with_extension("new");
    std::fs::write(&fresh, text).and_then(|_| std::fs::rename(&fresh, &file)).map_err(|e| e.to_string())?;
    *OWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(all);
    Ok(())
}

pub fn forget(name: &str) -> Result<(), String> {
    keep_own(own().into_iter().filter(|e| e.name != name).collect())
}

pub fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    plain(a) == plain(b)
}

pub fn find(doc: &DesignDocument, name: &str) -> Option<Effect> {
    doc.effects.iter().find(|e| same(&e.name, name)).cloned().or_else(|| built_in().iter().find(|e| same(&e.name, name)).cloned()).or_else(|| own().into_iter().find(|e| same(&e.name, name)))
}

pub fn make(v: &Value) -> Result<Effect, String> {
    let name: String = v["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or("an effect needs a `name`")?.chars().take(40).collect();
    if built_in().iter().any(|e| same(&e.name, &name)) {
        return Err(format!("{name} is already one of Vouy's effects, choose another name"));
    }
    let code = v["code"].as_str().filter(|s| !s.trim().is_empty() && s.len() < 20_000).ok_or("an effect needs `code`")?.to_string();
    let mut controls = vec![];
    for (name, c) in v["controls"].as_object().into_iter().flatten() {
        controls.push(match c {
            Value::String(s) => Control { name: name.clone(), min: 0.0, max: 0.0, value: hex(s).ok_or_else(|| format!("{s} is not a color"))?, color: true },
            Value::Array(a) if a.len() == 3 => {
                let n: Vec<f32> = a.iter().filter_map(Value::as_f64).map(|n| n as f32).collect();
                let [min, max, value] = n[..] else { return Err(format!("control {name} needs three numbers: least, most, start")) };
                Control { name: name.clone(), min: min.min(max), max: max.max(min), value: value.clamp(min.min(max), max.max(min)), color: false }
            }
            _ => return Err(format!("control {name} is [least, most, start] or a color like \"#FF8800\"")),
        });
    }
    let made = Effect { name, group: "Mine".into(), pad: v["pad"].as_f64().map_or(0.0, |p| (p as f32).clamp(0.0, 200.0)), controls, code, own: true };
    shader(&made)?;
    Ok(made)
}

pub fn keep(effect: Effect) -> Result<(), String> {
    let mut all = own();
    all.retain(|e| !same(&e.name, &effect.name));
    all.insert(0, effect);
    keep_own(all)
}

impl Look {
    pub fn of(e: &Effect) -> Self {
        Self { effect: e.name.clone(), ..Self::default() }
    }

    pub fn value(&self, c: &Control) -> f32 {
        self.values.get(&c.name).copied().unwrap_or(c.value)
    }
}

pub fn read_looks(v: &Value, doc: &DesignDocument) -> Result<Vec<Look>, String> {
    let list: Vec<Value> = match v {
        Value::Null => vec![],
        Value::Array(a) => a.clone(),
        v => vec![v.clone()],
    };
    let mut out = vec![];
    for one in list.iter().take(8) {
        let name = one.as_str().or(one["effect"].as_str()).or(one["name"].as_str()).ok_or("an effect needs its name, like {\"effect\": \"Grain\", \"amount\": 0.4}")?;
        let e = find(doc, name).ok_or_else(|| format!("there is no effect called {name:?}. Vouy has: {}", built_in().iter().map(|e| e.name.as_str()).chain(own().iter().map(|e| e.name.as_str())).collect::<Vec<_>>().join(", ")))?;
        let mut look = Look::of(&e);
        look.live = one["live"].as_bool().unwrap_or(false);
        look.off = one["off"].as_bool().unwrap_or(false);
        for c in &e.controls {
            let given = if one[&c.name].is_null() { &one["values"][&c.name] } else { &one[&c.name] };
            let n = match given {
                Value::String(s) if c.color => hex(s),
                v if !c.color => v.as_f64().map(|n| (n as f32).clamp(c.min, c.max)),
                v => v.as_f64().map(|n| n as f32),
            };
            if let Some(n) = n {
                look.values.insert(c.name.clone(), n);
            }
        }
        out.push(look);
    }
    Ok(out)
}

pub fn told(look: &Look, doc: &DesignDocument) -> Value {
    let mut v = json!({"effect": look.effect});
    for c in find(doc, &look.effect).into_iter().flat_map(|e| e.controls) {
        let n = look.value(&c);
        v[&c.name] = if c.color { json!(ColorHex::rgb(n as u32).to_hex()) } else { json!((n * 1000.0).round() / 1000.0) };
    }
    if look.live {
        v["live"] = json!(true);
    }
    v
}

pub fn glassy(e: &Effect) -> bool {
    e.group == "Glass"
}

fn names_of(e: &Effect) -> Vec<String> {
    let given = glassy(e).then(|| "corner".to_string());
    given.into_iter().chain(e.controls.iter().flat_map(|c| if c.color { vec![format!("{}_r", c.name), format!("{}_g", c.name), format!("{}_b", c.name)] } else { vec![c.name.clone()] })).collect()
}

fn shader(e: &Effect) -> Result<Arc<Shader>, String> {
    static SEEN: Mutex<Option<HashMap<String, Arc<Shader>>>> = Mutex::new(None);
    let names = names_of(e);
    let key = format!("{}\n{}", names.join(" "), e.code);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_default();
    if let Some(s) = seen.get(&key) {
        return Ok(s.clone());
    }
    let s = Arc::new(Shader::read(&e.code, &names)?);
    if seen.len() > 200 {
        seen.clear();
    }
    seen.insert(key, s.clone());
    Ok(s)
}

pub fn run(e: &Effect, look: &Look, pic: &image::RgbaImage, scale: f32, time: f32) -> Result<image::RgbaImage, String> {
    run_round(e, look, pic, scale, time, 20.0)
}

fn values_of(e: &Effect, look: &Look, corner: f32) -> HashMap<String, f32> {
    let mut values = HashMap::from([("corner".to_string(), corner)]);
    for c in &e.controls {
        let v = look.value(c);
        if c.color {
            for (k, by) in [("r", 16), ("g", 8), ("b", 0)] {
                values.insert(format!("{}_{k}", c.name), ((v as u32 >> by) & 255) as f32 / 255.0);
            }
        } else {
            values.insert(c.name.clone(), v);
        }
    }
    values
}

fn run_round(e: &Effect, look: &Look, pic: &image::RgbaImage, scale: f32, time: f32, corner: f32) -> Result<image::RgbaImage, String> {
    let values = values_of(e, look, corner);
    Ok(shader(e)?.paint(&source(pic, scale), &values, if look.live { time } else { 0.0 }, scale))
}

pub fn has(n: &DesignNode) -> bool {
    n.more.form.is_some() || n.more.looks.iter().any(|l| !l.off)
}

pub fn under(doc: &DesignDocument, n: &DesignNode) -> bool {
    !n.children.is_empty() && n.more.form.is_none() && n.more.looks.iter().filter(|l| !l.off).filter_map(|l| find(doc, &l.effect)).any(|e| makes_its_own(&e))
}

fn makes_its_own(e: &Effect) -> bool {
    static SEEN: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
    if e.group == "Fill" || glassy(e) {
        return true;
    }
    if !e.own {
        return false;
    }
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    *seen.get_or_insert_default().entry(e.code.clone()).or_insert_with(|| {
        let on = |c: [u8; 4]| run(e, &Look::of(e), &image::RgbaImage::from_pixel(12, 12, image::Rgba(c)), 1.0, 0.0).map(image::RgbaImage::into_raw).unwrap_or_default();
        on([20, 20, 20, 255]) == on([230, 120, 60, 255])
    })
}

pub fn alone(doc: &DesignDocument, id: &str) -> Option<DesignDocument> {
    let bare = under(doc, doc.node(id)?);
    let mut ids = vec![id.to_string()];
    let mut at = 0;
    while !bare && at < ids.len() && ids.len() < 4000 {
        let kids = doc.node(&ids[at])?.children.clone();
        ids.extend(kids);
        at += 1;
    }
    let mut out = DesignDocument::empty("Alone");
    out.effects = doc.effects.clone();
    out.nodes = ids.iter().filter_map(|i| doc.node(i)).cloned().collect();
    let n = out.nodes.first_mut()?;
    (n.parent, n.x, n.y, n.rotation, n.opacity, n.visible) = (None, 0.0, 0.0, 0.0, 1.0, true);
    if bare {
        n.children.clear();
    }
    out.root_ids = vec![id.to_string()];
    Some(out)
}

pub fn wants_behind(doc: &DesignDocument, n: &DesignNode) -> bool {
    n.more.form.is_none() && n.more.looks.iter().filter(|l| !l.off).filter_map(|l| find(doc, &l.effect)).any(|e| glassy(&e))
}

pub struct Behind {
    pub doc: DesignDocument,
    root: String,
    seen: Rect2,
}

pub fn behind(doc: &DesignDocument, id: &str) -> Option<Behind> {
    let seen = doc.world_rect(id)?;
    let mut path = vec![id.to_string()];
    while let Some(p) = doc.node(path.last()?).and_then(|n| n.parent.clone()) {
        path.push(p);
    }
    let root = path.last()?.clone();
    if path.len() < 2 {
        return ground(doc, id, seen);
    }
    let near = Rect2 { x: seen.x - 80.0, y: seen.y - 80.0, w: seen.w + 160.0, h: seen.h + 160.0 };
    let mut out = DesignDocument::empty("Behind");
    out.effects = doc.effects.clone();
    let mut next = vec![root.clone()];
    while let Some(i) = next.pop() {
        let Some(n) = doc.node(&i) else { continue };
        let on = path.iter().position(|p| *p == i);
        let hides = n.kind != NodeKind::Frame || n.clip_content || n.children.is_empty();
        if on.is_none() && (!n.visible || hides && n.rotation.abs() < 0.1 && n.shadow.is_none() && n.blur < 0.1 && !doc.world_rect(&i).is_some_and(|r| r.intersects(near))) {
            continue;
        }
        let mut n = n.clone();
        if let Some(at) = on.filter(|a| *a > 0) {
            let stop = n.children.iter().position(|c| *c == path[at - 1]).map_or(0, |k| if at == 1 { k } else { k + 1 });
            n.children.truncate(stop);
            n.opacity = 1.0;
        }
        next.extend(n.children.iter().cloned());
        out.nodes.push(n);
    }
    out.root_ids = vec![root.clone()];
    Some(Behind { doc: out, root, seen })
}

fn ground(doc: &DesignDocument, id: &str, seen: Rect2) -> Option<Behind> {
    let below: Vec<String> = doc.root_ids.iter().take_while(|i| *i != id).filter(|i| doc.world_rect(i).is_some_and(|r| r.intersects(seen.expand(80.0)))).cloned().collect();
    if below.is_empty() {
        return None;
    }
    let mut out = DesignDocument::empty("Behind");
    out.effects = doc.effects.clone();
    let mut next = below.clone();
    while let Some(i) = next.pop() {
        let Some(mut n) = doc.node(&i).cloned() else { continue };
        next.extend(n.children.iter().cloned());
        if n.parent.is_none() {
            n.parent = Some("ground".into());
        }
        out.nodes.push(n);
    }
    let root = "ground".to_string();
    let mut all = doc.node(id)?.clone();
    all.more = Default::default();
    (all.id, all.kind, all.children, all.parent) = (root.clone(), NodeKind::Frame, below, None);
    (all.x, all.y, all.w, all.h, all.opacity, all.rotation) = (0.0, 0.0, 1.0, 1.0, 1.0, 0.0);
    (all.fill, all.gradient, all.stroke, all.shadow, all.clip_content, all.layout.clip_content) = (None, None, None, None, false, false);
    all.layout.mode = super::model::LayoutMode::Free;
    out.nodes.push(all);
    out.root_ids = vec![root.clone()];
    Some(Behind { doc: out, root, seen })
}

impl Behind {
    fn paint(self, w: u32, h: u32, scale: f32, time: f32) -> Option<image::RgbaImage> {
        let flat = bake(&self.doc, scale.min(2.0), time);
        let pic = craft::draw(&export::svg_window(&flat, &self.root, self.seen), scale, 4096.0).ok()?;
        Some(if pic.dimensions() == (w, h) { pic } else { image::imageops::resize(&pic, w, h, image::imageops::FilterType::Triangle) })
    }
}

fn over(below: &mut image::RgbaImage, above: &image::RgbaImage) {
    image::imageops::overlay(below, above, 0, 0);
}

fn cut_to(pic: &mut image::RgbaImage, shape: &image::RgbaImage) {
    for (p, s) in pic.pixels_mut().zip(shape.pixels()) {
        p.0[3] = (p.0[3] as u16 * s.0[3] as u16 / 255) as u8;
    }
}

pub struct Moving {
    pub still: String,
    pub base: Vec<u8>,
    pub look: Vec<u8>,
    pub wide: f32,
}

pub fn moving(doc: &DesignDocument, scale: f32) -> Vec<Moving> {
    let one = |n: &DesignNode| -> Option<Moving> {
        let alone = alone(doc, &n.id)?;
        let mut bare = alone.clone();
        let looks: Vec<(Effect, Look)> = n.more.looks.iter().filter(|l| !l.off).filter_map(|l| find(doc, &l.effect).map(|e| (e, l.clone()))).collect();
        let pad = looks.iter().map(|(e, _)| e.pad).fold(0.0, f32::max).round();
        bare.node_mut(&n.id)?.more.looks.clear();
        let base = if n.more.form.is_some() {
            let (inner, _) = paint(bare, None, scale, 1600.0, 0.0).ok()?;
            let room = (pad * inner.width() as f32 / n.w.max(1.0)).round() as u32;
            let mut all = image::RgbaImage::new(inner.width() + room * 2, inner.height() + room * 2);
            image::imageops::overlay(&mut all, &inner, room as i64, room as i64);
            all
        } else {
            craft::draw(&export::svg_with_room(&bake(&bare, scale, 0.0), &n.id, pad), scale, 1600.0).ok()?
        };
        let shaders: Vec<(Arc<Shader>, Vec<f32>)> = looks.iter().filter_map(|(e, l)| shader(e).ok().map(|s| { let v = s.values(&values_of(e, l, 0.0)); (s, v) })).collect();
        let look = super::pixels::pack(&shaders.iter().map(|(s, v)| (&s.program, v.clone())).collect::<Vec<_>>());
        let (still, b) = paint(alone, None, scale, 4096.0, 0.0).ok()?;
        Some(Moving { still: keep_baked(&still)?, base: craft::encode(&base, image::ImageFormat::Png).ok()?, look, wide: b.w })
    };
    doc.nodes.iter().filter(|n| n.visible && !wants_behind(doc, n) && n.more.looks.iter().any(|l| l.live && !l.off)).filter_map(one).collect()
}

pub fn paint(alone: DesignDocument, back: Option<Behind>, scale: f32, max: f32, time: f32) -> Result<(image::RgbaImage, Rect2), String> {
    let id = alone.root_ids.first().cloned().ok_or("nothing to draw")?;
    let mut doc = alone;
    let n = doc.node_mut(&id).ok_or("nothing to draw")?;
    let looks: Vec<Look> = std::mem::take(&mut n.more.looks).into_iter().filter(|l| !l.off).collect();
    let form = n.more.form.take();
    let (w, h, color) = (n.w.max(1.0), n.h.max(1.0), n.fill.unwrap_or(ColorHex::rgb(0x8A8F98)));
    let looks: Vec<(Effect, Look)> = looks.into_iter().filter_map(|l| find(&doc, &l.effect).map(|e| (e, l))).collect();
    let pad = looks.iter().map(|(e, _)| e.pad).fold(0.0, f32::max).round();
    let (fw, fh) = (w + pad * 2.0, h + pad * 2.0);
    let scale = scale.min(max / fw.max(fh)).max(0.02);
    let (pw, ph) = (((fw * scale).round() as u32).max(1), ((fh * scale).round() as u32).max(1));
    let mut pic = match form {
        Some(mut f) => {
            f.turn += f.spin * time;
            let (sw, sh) = (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1));
            let shown = f.solid(color).paint(sw, sh);
            if pad < 0.5 {
                shown
            } else {
                let mut all = image::RgbaImage::new(pw, ph);
                image::imageops::overlay(&mut all, &shown, (pad * scale).round() as i64, (pad * scale).round() as i64);
                all
            }
        }
        None => {
            let doc = bake(&doc, scale, time);
            craft::draw(&export::svg_with_room(&doc, &id, pad), scale, max * 2.0)?
        }
    };
    let glass: Vec<&(Effect, Look)> = looks.iter().filter(|(e, _)| glassy(e)).collect();
    let corner = doc.node(&id).map_or(0.0, |n| n.corner_radii()[0]);
    if !glass.is_empty() {
        let mut pane = back.and_then(|b| b.paint(pw, ph, scale, time)).unwrap_or_else(|| image::RgbaImage::from_pixel(pw, ph, image::Rgba([150, 150, 156, 40])));
        for (e, l) in glass {
            pane = run_round(e, l, &pane, scale, time, corner)?;
        }
        let mut shape = doc.clone();
        if let Some(n) = shape.node_mut(&id) {
            (n.fill, n.gradient, n.stroke, n.shadow, n.opacity, n.image_src) = (Some(ColorHex::rgb(0xffffff)), None, None, None, 1.0, None);
        }
        cut_to(&mut pane, &craft::draw(&export::svg_with_room(&shape, &id, pad), scale, max * 2.0)?);
        over(&mut pane, &pic);
        pic = pane;
    }
    for (e, l) in looks.iter().filter(|(e, _)| !glassy(e)) {
        pic = run(e, l, &pic, scale, time)?;
    }
    Ok((pic, Rect2 { x: -pad, y: -pad, w: fw, h: fh }))
}

pub fn bake(doc: &DesignDocument, scale: f32, time: f32) -> DesignDocument {
    let mut out = doc.light();
    let mut order: Vec<String> = vec![];
    let mut next: Vec<String> = out.root_ids.clone();
    while let Some(id) = next.pop() {
        let Some(n) = out.node(&id) else { continue };
        let looks = has(n) && n.visible;
        if !looks || under(&out, n) {
            next.extend(n.children.iter().rev().cloned());
        }
        if looks {
            order.push(id);
        }
    }
    let glass = |id: &String| out.node(id).is_some_and(|n| wants_behind(&out, n));
    let (panes, rest): (Vec<String>, Vec<String>) = order.into_iter().partition(glass);
    for id in rest.into_iter().chain(panes) {
        let Some(one) = alone(&out, &id) else { continue };
        let back = out.node(&id).filter(|n| wants_behind(&out, n)).and_then(|_| behind(&out, &id));
        let Ok((pic, b)) = paint(one, back, scale, 4096.0, time) else { continue };
        let Some(src) = keep_baked(&pic) else { continue };
        put_picture(&mut out, &id, src, b);
    }
    out
}

fn put_picture(out: &mut DesignDocument, id: &str, src: String, b: Rect2) {
    let stay = out.node(id).filter(|n| under(out, n)).map(|n| n.children.clone()).unwrap_or_default();
    let gone: Vec<String> = out.node(id).map(|n| n.children.clone()).filter(|_| stay.is_empty()).unwrap_or_default();
    let mut all = gone.clone();
    let mut at = 0;
    while at < all.len() {
        all.extend(out.node(&all[at]).map(|n| n.children.clone()).unwrap_or_default());
        at += 1;
    }
    let Some(n) = out.node_mut(id) else { return };
    let round = (n.radius, n.more.corners);
    n.children.clear();
    (n.fill, n.stroke, n.gradient, n.shadow, n.blur, n.radius, n.vector, n.text) = (None, None, None, None, 0.0, 0.0, None, None);
    (n.more.looks, n.more.form, n.more.corners, n.more.shape, n.more.radial) = (vec![], None, None, None, false);
    (n.flip_x, n.flip_y, n.layout.hug, n.layout.mode) = (false, false, false, LayoutMode::Free);
    let (w, name) = (n.w, n.name.clone());
    let clips = n.clip_content && b.w <= w + 0.5;
    if b.w <= w + 0.5 && stay.is_empty() {
        (n.kind, n.image_src) = (NodeKind::Image, Some(src));
    } else {
        (n.kind, n.image_src, n.clip_content, n.layout.clip_content) = (NodeKind::Frame, None, clips, clips);
        let inner = format!("{id}-look");
        let mut pic = DesignNode::new(inner.clone(), name, NodeKind::Image, b.x, b.y, b.w, b.h);
        (pic.parent, pic.image_src, pic.fill, pic.stroke, pic.radius) = (Some(id.to_string()), Some(src), None, None, 0.0);
        if clips {
            (n.radius, n.more.corners) = round;
        }
        n.children.push(inner);
        n.children.extend(stay);
        out.nodes.push(pic);
    }
    let gone: std::collections::HashSet<String> = all.into_iter().collect();
    out.nodes.retain(|n| !gone.contains(&n.id));
}

pub fn keep_baked(pic: &image::RgbaImage) -> Option<String> {
    use sha2::Digest;
    let name: String = sha2::Sha256::digest(pic.as_raw()).iter().take(10).map(|b| format!("{b:02x}")).collect();
    let dir = std::env::temp_dir().join("vouy-design-looks");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{name}-{}x{}.png", pic.width(), pic.height()));
    if !path.exists() {
        std::fs::write(&path, craft::encode(pic, image::ImageFormat::Png).ok()?).ok()?;
    }
    Some(path.to_string_lossy().into_owned())
}

pub fn sample(w: u32, h: u32) -> image::RgbaImage {
    let back = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\"><defs><linearGradient id=\"s\" x1=\"0\" y1=\"0\" x2=\"0.3\" y2=\"1\"><stop offset=\"0\" stop-color=\"#9CC7E8\"/><stop offset=\"0.62\" stop-color=\"#F4D9C0\"/><stop offset=\"1\" stop-color=\"#E9A98A\"/></linearGradient></defs><rect width=\"{w}\" height=\"{h}\" fill=\"url(#s)\"/></svg>");
    let mut pic = craft::draw(&back, 1.0, 4096.0).unwrap_or_else(|_| image::RgbaImage::new(w, h));
    let form = Form { shape: 7, turn: 24.0, tilt: 62.0, rough: 0.22, shadow: 0.35, ..Form::default() };
    let knot = form.solid(ColorHex::rgb(0xE4572E)).paint(w, h);
    image::imageops::overlay(&mut pic, &knot, 0, 0);
    pic
}

pub fn preview(e: &Effect, base: &image::RgbaImage) -> Option<image::RgbaImage> {
    let scale = base.width() as f32 / 300.0;
    let mut done = run(e, &Look::of(e), base, scale, 0.0).ok()?;
    if e.group == "Edge" || e.pad > 0.0 {
        let (w, h) = (base.width(), base.height());
        let form = Form { shape: 7, turn: 24.0, tilt: 62.0, rough: 0.22, shadow: 0.0, ..Form::default() };
        let alone = form.solid(ColorHex::rgb(0xE4572E)).paint(w, h);
        if e.pad > 0.0 {
            done = run(e, &Look::of(e), &alone, scale, 0.0).ok()?;
            let mut back = image::RgbaImage::from_pixel(w, h, image::Rgba([205, 210, 218, 255]));
            image::imageops::overlay(&mut back, &done, 0, 0);
            return Some(back);
        }
        let mut back = image::RgbaImage::from_pixel(w, h, image::Rgba([245, 245, 244, 255]));
        image::imageops::overlay(&mut back, &done, 0, 0);
        return Some(back);
    }
    let half = done.width() / 2;
    for y in 0..done.height() {
        for x in 0..half {
            done.put_pixel(x, y, *base.get_pixel(x, y));
        }
    }
    Some(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_draws_something() {
        let base = sample(150, 100);
        let all = built_in();
        assert!(all.len() > 60, "{}", all.len());
        let broken: Vec<String> = all.iter().filter_map(|e| shader(e).err().map(|x| format!("{}: {x}", e.name))).collect();
        assert!(broken.is_empty(), "{broken:#?}");
        for e in all {
            assert!(!e.controls.is_empty() && !e.group.is_empty(), "{}", e.name);
            for c in e.controls.iter().filter(|c| !c.color) {
                assert!(c.min < c.max && (c.min..=c.max).contains(&c.value), "{} {}", e.name, c.name);
            }
            let out = run(e, &Look::of(e), &base, 0.5, 0.0).unwrap_or_else(|x| panic!("{}: {x}", e.name));
            let changed = out.pixels().zip(base.pixels()).filter(|(a, b)| a != b).count();
            let quiet = matches!(e.name.as_str(), "Adjust" | "Halo" | "Sticker" | "Deep edge");
            assert!(quiet || changed > 300, "{} changed only {changed}", e.name);
        }
    }

    #[test]
    fn the_agent_can_build_and_use_an_effect() {
        let mut doc = DesignDocument::empty("Fx");
        let bad = doc.apply_agent_command(&json!({"action": "effect", "name": "Broken", "code": "r = nope;"}));
        assert!(bad.unwrap_err().contains("nope is not known"));
        doc.apply_agent_command(&json!({"action": "effect", "name": "My stripes", "code": "k = floor(x / size) % 2; r = mix(r, tint_r, k); g = mix(g, tint_g, k); b = mix(b, tint_b, k);", "controls": {"size": [2, 50, 10], "tint": "#FF0000"}})).unwrap();
        let id = doc.apply_agent_command(&json!({"action": "create", "kind": "rect", "x": 10, "y": 20, "w": 100, "h": 50, "fill": "#0000FF", "effects": [{"effect": "my stripes", "size": 20}, {"effect": "Halo"}]})).unwrap()["id"].as_str().unwrap().to_string();
        let told = doc.outline(std::slice::from_ref(&id), 1).to_string();
        assert!(told.contains("My stripes") && told.contains("\"size\":20"), "{told}");
        let flat = bake(&doc, 1.0, 0.0);
        let n = flat.node(&id).unwrap();
        assert_eq!((n.x, n.w, n.kind, n.children.len()), (10.0, 100.0, NodeKind::Frame, 1));
        let pic = craft::picture(&doc, Some(&id), 1.0, 500.0).unwrap();
        assert_eq!((pic.get_pixel(10, 25).0, pic.get_pixel(30, 25).0), ([0, 0, 255, 255], [255, 0, 0, 255]));
        let err = doc.apply_agent_command(&json!({"action": "update", "id": id, "effects": ["Sparkly"]})).unwrap_err();
        assert!(err.contains("no effect called") && err.contains("Bloom"), "{err}");
        doc.apply_agent_command(&json!({"action": "update", "id": id, "effects": null})).unwrap();
        assert!(!has(doc.node(&id).unwrap()));
    }

    #[test]
    fn a_solid_is_drawn_and_kept() {
        let mut doc = DesignDocument::empty("3D");
        let id = doc.apply_agent_command(&json!({"action": "create", "kind": "solid", "w": 120, "h": 120, "fill": "#E4572E", "solid": {"shape": "torus", "metal": 1}})).unwrap()["id"].as_str().unwrap().to_string();
        let back: DesignDocument = serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
        assert_eq!(back.node(&id).unwrap().more.form.unwrap().shape, 2);
        let pic = craft::picture(&back, Some(&id), 1.0, 500.0).unwrap();
        assert!(pic.pixels().filter(|p| p.0[3] > 200).count() > 2000);
    }

    #[test]
    #[ignore]
    fn sheet() {
        let Ok(dir) = std::env::var("LOOKS_DIR") else { return };
        let (w, h) = (210, 140);
        let base = sample(w, h);
        let all = built_in();
        let mut sheet = image::RgbaImage::from_pixel(w * 8 + 72, (h + 8) * all.len().div_ceil(8) as u32 + 8, image::Rgba([30, 30, 30, 255]));
        for (i, e) in all.iter().enumerate() {
            let t = std::time::Instant::now();
            let p = preview(e, &base).unwrap();
            eprintln!("{i} {} {} ms", e.name, t.elapsed().as_millis());
            image::imageops::overlay(&mut sheet, &p, (8 + (i as u32 % 8) * (w + 8)) as i64, (8 + (i as u32 / 8) * (h + 8)) as i64);
        }
        sheet.save(format!("{dir}/effects.png")).unwrap();
        let mut row = image::RgbaImage::from_pixel(8 * 220, 440, image::Rgba([226, 228, 232, 255]));
        for i in 0..16 {
            let f = Form { shape: (i % 8) as u8, metal: if i > 11 { 1.0 } else { 0.0 }, glass: if (8..12).contains(&i) { 1.0 } else { 0.0 }, rough: if i % 2 == 0 { 0.1 } else { 0.4 }, ..Form::default() };
            let p = f.solid(ColorHex::rgb([0xE4572E, 0x3A6EA5, 0xF2B134, 0x2F9E6E][i % 4])).paint(220, 220);
            image::imageops::overlay(&mut row, &p, (i as i64 % 8) * 220, (i as i64 / 8) * 220);
        }
        row.save(format!("{dir}/solids.png")).unwrap();
    }

    #[test]
    fn a_background_effect_leaves_the_words_on_top() {
        let mut doc = DesignDocument::empty("Words");
        let mut made = vec![];
        let out = doc.apply_batch(vec![json!({"action":"create","kind":"frame","name":"Hero","x":0,"y":0,"w":300,"h":200,"radius":18,"fill":"#22201C","effects":["Aurora"],"children":[{"kind":"text","x":20,"y":20,"text":"Menu"}]})], &mut made);
        assert!(out.iter().all(Result::is_ok), "{out:?}");
        let id = doc.root_ids[0].clone();
        assert!(under(&doc, doc.node(&id).unwrap()));
        let flat = bake(&doc, 1.0, 0.0);
        let n = flat.node(&id).unwrap();
        assert_eq!((n.children.len(), n.radius), (2, 18.0));
        assert_eq!(flat.node(&n.children[0]).unwrap().kind, NodeKind::Image);
        assert_eq!(flat.node(&n.children[1]).unwrap().kind, NodeKind::Text);
        doc.node_mut(&id).unwrap().more.looks[0].effect = "Grain".into();
        assert!(!under(&doc, doc.node(&id).unwrap()));
        let all = make(&json!({"name":"Plain blue","code":"r = 0; g = u; b = 1; alpha = 1;"})).unwrap();
        let tint = make(&json!({"name":"Half blue","code":"b = b * 0.5 + 0.5;"})).unwrap();
        assert!(makes_its_own(&all) && !makes_its_own(&tint));
    }
}
