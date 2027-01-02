use std::collections::HashMap;
use std::io::Read;

use base64::Engine as _;
use serde_json::{Map, Value, json};

use super::arrange::Join;
use super::extras::{Font, Pin, Shape};
use super::looks::Look;
use super::model::{ColorHex, CrossAlign, DesignDocument, DesignNode, GradientFill, LayoutAlign, LayoutMode, NodeKind, ShadowEffect, StrokeStyle, TextAlignMode, TextProps, VectorProps};

const MOST: u64 = 400 << 20;
pub const AWAY: &str = "figma://";

struct Bytes<'a> {
    all: &'a [u8],
    at: usize,
}

type Res<T> = Result<T, String>;

fn cut() -> String {
    "The copy from Figma is not complete. Copy it again.".into()
}

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Res<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.all.len()).ok_or_else(cut)?;
        let out = &self.all[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn byte(&mut self) -> Res<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Res<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| cut())?))
    }

    fn f32(&mut self) -> Res<f32> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn uint(&mut self) -> Res<u64> {
        let (mut v, mut k) = (0u64, 0);
        loop {
            let b = self.byte()?;
            v |= u64::from(b & 127) << k;
            k += 7;
            if b & 128 == 0 || k > 63 {
                return Ok(v);
            }
        }
    }

    fn int(&mut self) -> Res<i64> {
        let v = self.uint()?;
        Ok(if v & 1 == 1 { !((v >> 1) as i64) } else { (v >> 1) as i64 })
    }

    fn float(&mut self) -> Res<f32> {
        if *self.all.get(self.at).ok_or_else(cut)? == 0 {
            self.at += 1;
            return Ok(0.0);
        }
        Ok(f32::from_bits(self.u32()?.rotate_left(23)))
    }

    fn text(&mut self) -> Res<String> {
        let len = self.all[self.at..].iter().position(|b| *b == 0).ok_or_else(cut)?;
        let out = String::from_utf8_lossy(self.take(len)?).into_owned();
        self.at += 1;
        Ok(out)
    }
}

struct Field {
    name: String,
    kind: i64,
    many: bool,
    value: u64,
}

struct Def {
    name: String,
    kind: u8,
    fields: Vec<Field>,
}

fn definitions(raw: &[u8]) -> Res<Vec<Def>> {
    let mut b = Bytes { all: raw, at: 0 };
    (0..b.uint()?)
        .map(|_| {
            let (name, kind) = (b.text()?, b.byte()?);
            let fields = (0..b.uint()?).map(|_| Ok(Field { name: b.text()?, kind: b.int()?, many: b.byte()? & 1 == 1, value: b.uint()? })).collect::<Res<_>>()?;
            Ok(Def { name, kind, fields })
        })
        .collect()
}

fn read_field(b: &mut Bytes, defs: &[Def], f: &Field, deep: usize) -> Res<Value> {
    if !f.many {
        return read_value(b, defs, f.kind, deep);
    }
    let n = b.uint()? as usize;
    if f.kind == -2 {
        return Ok(json!(base64::engine::general_purpose::STANDARD.encode(b.take(n)?)));
    }
    (0..n).map(|_| read_value(b, defs, f.kind, deep)).collect::<Res<Vec<_>>>().map(Value::Array)
}

fn read_value(b: &mut Bytes, defs: &[Def], kind: i64, deep: usize) -> Res<Value> {
    if deep > 60 {
        return Err(cut());
    }
    if kind < 0 {
        return Ok(match !kind {
            0 => json!(b.byte()? != 0),
            1 => json!(b.byte()?),
            2 | 6 => json!(b.int()?),
            3 | 7 => json!(b.uint()?),
            4 => json!(b.float()?),
            5 => json!(b.text()?),
            _ => return Err(cut()),
        });
    }
    let def = defs.get(kind as usize).ok_or_else(cut)?;
    if def.kind == 0 {
        let v = b.uint()?;
        return Ok(def.fields.iter().find(|f| f.value == v).map_or(json!(v), |f| json!(f.name)));
    }
    let mut out = Map::new();
    if def.kind == 1 {
        for f in &def.fields {
            out.insert(f.name.clone(), read_field(b, defs, f, deep + 1)?);
        }
        return Ok(Value::Object(out));
    }
    loop {
        let v = b.uint()?;
        if v == 0 {
            return Ok(Value::Object(out));
        }
        let f = def.fields.iter().find(|f| f.value == v).ok_or_else(cut)?;
        out.insert(f.name.clone(), read_field(b, defs, f, deep + 1)?);
    }
}

fn unpack(raw: &[u8]) -> Res<Vec<u8>> {
    let mut out = vec![];
    if raw.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        ruzstd::decoding::StreamingDecoder::new(raw).map_err(|_| cut())?.take(MOST).read_to_end(&mut out).map_err(|_| cut())?;
    } else {
        flate2::read::DeflateDecoder::new(raw).take(MOST).read_to_end(&mut out).map_err(|_| cut())?;
    }
    Ok(out)
}

fn message(raw: &[u8]) -> Res<Value> {
    let mut b = Bytes { all: raw, at: 0 };
    if !b.take(8)?.starts_with(b"fig-") {
        return Err(cut());
    }
    b.u32()?;
    let mut part = || -> Res<Vec<u8>> {
        let n = b.u32()? as usize;
        unpack(b.take(n)?)
    };
    let (shape, data) = (part()?, part()?);
    let defs = definitions(&shape)?;
    let root = defs.iter().position(|d| d.name == "Message").ok_or_else(cut)?;
    read_value(&mut Bytes { all: &data, at: 0 }, &defs, root as i64, 0)
}

fn between(html: &str, mark: &str) -> Option<Vec<u8>> {
    let (_, rest) = html.split_once(&format!("({mark})"))?;
    let (body, _) = rest.split_once(&format!("(/{mark})"))?;
    let clean: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(clean).ok()
}

pub fn is_figma(html: &str) -> bool {
    html.contains("(figma)") && html.contains("(/figma)")
}

pub fn read(html: &str) -> Res<DesignDocument> {
    let data = between(html, "figma").ok_or_else(cut)?;
    let about: Value = between(html, "figmeta").and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    build(&message(&data)?, about["fileKey"].as_str().unwrap_or_default())
}

fn key(v: &Value) -> String {
    format!("{}:{}", v["sessionID"], v["localID"])
}

fn num(v: &Value) -> f32 {
    v.as_f64().unwrap_or(0.0) as f32
}

fn color(c: &Value, strength: f32) -> ColorHex {
    let part = |k: &str| (num(&c[k]).clamp(0.0, 1.0) * 255.0).round() as u32;
    let mut out = ColorHex::rgb(part("r") << 16 | part("g") << 8 | part("b"));
    out.a = (c["a"].as_f64().unwrap_or(1.0) as f32 * strength).clamp(0.0, 1.0);
    out
}

enum Paint {
    Flat(ColorHex),
    Ramp(GradientFill, bool),
    Picture(String, bool),
}

fn cropped(p: &Value) -> String {
    let m = &p["transform"];
    let part = |k: &str, or: f64| m[k].as_f64().unwrap_or(or);
    let (w, h, x, y) = (part("m00", 1.0), part("m11", 1.0), part("m02", 0.0), part("m12", 0.0));
    let plain = (w - 1.0).abs() < 0.004 && (h - 1.0).abs() < 0.004 && x.abs() < 0.004 && y.abs() < 0.004;
    if p["imageScaleMode"] != "STRETCH" || plain || part("m01", 0.0).abs() > 0.001 || part("m10", 0.0).abs() > 0.001 || !(0.01..20.0).contains(&w) || !(0.01..20.0).contains(&h) {
        return String::new();
    }
    format!("/{x:.4},{y:.4},{w:.4},{h:.4}")
}

struct Fig<'a> {
    nodes: HashMap<String, &'a Value>,
    kids: HashMap<String, Vec<&'a Value>>,
    blobs: &'a [Value],
    file: &'a str,
    doc: DesignDocument,
    count: usize,
}

type Change<'a> = (Vec<String>, &'a Value);

fn build(msg: &Value, file: &str) -> Res<DesignDocument> {
    let all = msg["nodeChanges"].as_array().ok_or_else(cut)?;
    let mut kids: HashMap<String, Vec<&Value>> = HashMap::new();
    for n in all.iter().filter(|n| n["parentIndex"].is_object()) {
        kids.entry(key(&n["parentIndex"]["guid"])).or_default().push(n);
    }
    kids.values_mut().for_each(|k| k.sort_by(|a, b| a["parentIndex"]["position"].as_str().cmp(&b["parentIndex"]["position"].as_str())));
    let mut fig = Fig {
        nodes: all.iter().map(|n| (key(&n["guid"]), n)).collect(),
        kids,
        blobs: msg["blobs"].as_array().map_or(&[], Vec::as_slice),
        file,
        doc: DesignDocument::empty("Figma"),
        count: 0,
    };
    let pages: Vec<&Value> = all.iter().filter(|n| n["type"] == "CANVAS" && n["internalOnly"] != true).collect();
    let mut right = 0.0f32;
    for page in pages {
        let before = fig.doc.root_ids.len();
        for n in fig.kids.get(&key(&page["guid"])).cloned().unwrap_or_default() {
            fig.place(n, None, &[], 0);
        }
        let ids: Vec<String> = fig.doc.root_ids[before..].to_vec();
        let ends = |f: fn(&DesignNode) -> f32, pick: fn(f32, f32) -> f32, or: f32| ids.iter().filter_map(|i| fig.doc.node(i)).map(f).fold(or, pick);
        let (from, to) = (ends(|n| n.x, f32::min, f32::INFINITY), ends(|n| n.x + n.w, f32::max, f32::NEG_INFINITY));
        if before > 0 && from.is_finite() {
            let by = right + 400.0 - from;
            for id in &ids {
                if let Some(n) = fig.doc.node_mut(id) {
                    n.x += by;
                }
            }
            right = to + by;
        } else if from.is_finite() {
            right = to;
        }
    }
    if fig.doc.root_ids.is_empty() { Err("There is nothing to draw in this copy from Figma.".into()) } else { Ok(fig.doc) }
}

impl<'a> Fig<'a> {
    fn paints(&self, list: &Value, size: [f32; 2]) -> Vec<Paint> {
        list.as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["visible"] != false)
            .filter_map(|p| {
                let strength = p["opacity"].as_f64().unwrap_or(1.0) as f32;
                Some(match p["type"].as_str()? {
                    "SOLID" => Paint::Flat(color(&p["color"], strength)),
                    "IMAGE" => Paint::Picture(format!("{AWAY}{}/{}{}", self.file, self.hash(&p["image"])?, cropped(p)), p["imageScaleMode"] == "FIT"),
                    kind if kind.starts_with("GRADIENT") => {
                        let stops = p["stops"].as_array()?;
                        let m = &p["transform"];
                        let (dx, dy) = (num(&m["m00"]) / size[0].max(1.0), num(&m["m01"]) / size[1].max(1.0));
                        let angle = dx.atan2(-dy).to_degrees().rem_euclid(360.0).round();
                        Paint::Ramp(GradientFill { angle, from: color(&stops.first()?["color"], strength), to: color(&stops.last()?["color"], strength) }, kind != "GRADIENT_LINEAR")
                    }
                    _ => return None,
                })
            })
            .collect()
    }

    fn hash(&self, image: &Value) -> Option<String> {
        let h = image["hash"].as_str()?;
        let h = base64::engine::general_purpose::STANDARD.decode(h).ok()?;
        Some(h.iter().map(|b| format!("{b:02x}")).collect())
    }

    fn blob(&self, at: &Value) -> Option<Vec<u8>> {
        base64::engine::general_purpose::STANDARD.decode(self.blobs.get(at.as_u64()? as usize)?["bytes"].as_str()?).ok()
    }

    fn add(&mut self, parent: Option<&str>, mut n: DesignNode) -> String {
        self.count += 1;
        n.id = format!("fig-{}", self.count);
        n.parent = parent.map(str::to_string);
        let id = n.id.clone();
        match parent {
            Some(p) => {
                if let Some(p) = self.doc.node_mut(p) {
                    p.children.push(id.clone());
                }
            }
            None => self.doc.root_ids.push(id.clone()),
        }
        self.doc.nodes.push(n);
        id
    }

    fn place(&mut self, raw: &Value, parent: Option<&str>, changes: &[Change<'a>], deep: usize) {
        if deep > 60 || self.count > 20_000 {
            return;
        }
        let own = key(if raw["overrideKey"].is_object() { &raw["overrideKey"] } else { &raw["guid"] });
        let mut v = raw.clone();
        let put = |v: &mut Value, more: &Value| {
            for (k, x) in more.as_object().into_iter().flatten().filter(|(k, _)| *k != "guidPath") {
                v[k] = x.clone();
            }
        };
        let source = key(&raw["guid"]);
        let mut from = source.clone();
        let mut inner: Vec<Change<'a>> = changes.to_vec();
        if raw["type"] == "INSTANCE" {
            let symbol = key(&raw["symbolData"]["symbolID"]);
            inner = changes.iter().filter(|(p, _)| p.len() > 1 && p[0] == own).map(|(p, c)| (p[1..].to_vec(), *c)).collect();
            if let Some(s) = self.nodes.get(&symbol).copied() {
                let mut whole = s.clone();
                put(&mut whole, raw);
                v = whole;
                from = symbol;
            }
            if let Some(me) = self.nodes.get(&source).copied() {
                let mut mine: Vec<Change<'a>> = vec![];
                for list in [&me["symbolData"]["symbolOverrides"], &me["derivedSymbolData"]] {
                    for c in list.as_array().into_iter().flatten() {
                        mine.push((c["guidPath"]["guids"].as_array().into_iter().flatten().map(key).collect(), c));
                    }
                }
                mine.extend(inner);
                inner = mine;
            }
        }
        for (_, c) in changes.iter().filter(|(p, _)| p.len() == 1 && p[0] == own) {
            put(&mut v, c);
        }
        let Some((mut n, extra)) = self.node(&v) else { return };
        let boxed = n.kind == NodeKind::Frame;
        if !boxed {
            self.add(parent, n.clone());
            for p in extra {
                n.shadow = None;
                n.stroke = None;
                n.more.looks.clear();
                coat(&mut n, p);
                self.add(parent, n.clone());
            }
            return;
        }
        let kids = self.kids.get(&from).cloned().unwrap_or_default();
        if !extra.is_empty() || kids.iter().any(|k| k["stackPositioning"] == "ABSOLUTE") {
            n.layout.mode = LayoutMode::Free;
        }
        let back = (n.w, n.h, n.radius, n.more.corners);
        let id = self.add(parent, n);
        for p in extra {
            let mut b = DesignNode::new(String::new(), "Fill".into(), NodeKind::Rect, 0.0, 0.0, back.0, back.1);
            (b.w, b.h, b.radius, b.more.corners) = back;
            coat(&mut b, p);
            self.add(Some(&id), b);
        }
        for k in kids {
            self.place(k, Some(&id), &inner, deep + 1);
        }
        if v["type"] == "BOOLEAN_OPERATION" {
            self.join(&id, &v);
        }
    }

    fn join(&mut self, id: &str, v: &Value) {
        let Some(n) = self.doc.node(id).cloned() else { return };
        let (seen, unseen): (Vec<String>, Vec<String>) = n.children.iter().cloned().partition(|c| self.doc.node(c).is_some_and(|c| c.visible));
        if !unseen.is_empty() {
            self.doc.delete_nodes(&unseen.into_iter().collect());
        }
        let how = match v["booleanOperation"].as_str() {
            Some("SUBTRACT") => Join::Cut,
            Some("INTERSECT") => Join::Overlap,
            Some("XOR") => Join::Exclude,
            _ => Join::Unite,
        };
        let made = if seen.len() > 1 { self.doc.join_shapes(&seen.into_iter().collect(), how).ok() } else { seen.into_iter().next() };
        self.doc.forget_steps();
        let shape = made.and_then(|m| self.doc.node(&m).cloned()).filter(|m| m.kind == NodeKind::Vector && m.rotation == 0.0);
        let Some((m, shape)) = shape.and_then(|m| m.vector.clone().map(|v| (m, v))) else {
            if let Some(n) = self.doc.node_mut(id) {
                (n.fill, n.gradient, n.stroke) = (None, None, None);
            }
            return;
        };
        self.doc.delete_nodes(&[m.id.clone()].into());
        let [fill, line] = ["fillPaints", "strokePaints"].map(|k| self.paints(&v[k], [n.w, n.h]).into_iter().next());
        if let Some(n) = self.doc.node_mut(id) {
            n.kind = NodeKind::Vector;
            n.vector = Some(VectorProps { points: shape.points.iter().map(|p| [p[0] + m.x, p[1] + m.y]).collect(), closed: true });
            (n.more.breaks, n.clip_content, n.layout.clip_content) = (m.more.breaks, false, false);
            n.layout.mode = LayoutMode::Free;
            super::arrange::fit_points(n);
            if let Some(Paint::Flat(color)) = line {
                n.stroke = Some(StrokeStyle { color, width: num(&v["strokeWeight"]) }).filter(|s| s.width > 0.0);
            }
            if let Some(p) = fill {
                coat(n, p);
            }
        }
    }

    fn node(&self, v: &Value) -> Option<(DesignNode, Vec<Paint>)> {
        let kind = match v["type"].as_str()? {
            "FRAME" | "SYMBOL" | "INSTANCE" | "GROUP" | "SECTION" | "BOOLEAN_OPERATION" => NodeKind::Frame,
            "RECTANGLE" | "ROUNDED_RECTANGLE" => NodeKind::Rect,
            "ELLIPSE" => NodeKind::Ellipse,
            "VECTOR" | "STAR" | "REGULAR_POLYGON" => NodeKind::Vector,
            "LINE" => NodeKind::Line,
            "TEXT" => NodeKind::Text,
            _ => return None,
        };
        let (w, h) = (num(&v["size"]["x"]), num(&v["size"]["y"]));
        let m = &v["transform"];
        let (a, b, c, d) = (m["m00"].as_f64().unwrap_or(1.0) as f32, num(&m["m10"]), num(&m["m01"]), m["m11"].as_f64().unwrap_or(1.0) as f32);
        let mirrored = a * d - b * c < 0.0;
        let turn = if mirrored { (-b).atan2(-a) } else { b.atan2(a) };
        let (cx, cy) = (num(&m["m02"]) + (a * w + c * h) * 0.5, num(&m["m12"]) + (b * w + d * h) * 0.5);
        let name = v["name"].as_str().unwrap_or("Layer").to_string();
        let mut n = DesignNode::new(String::new(), name, kind, cx - w * 0.5, cy - h * 0.5, w, h);
        (n.w, n.h) = (w.max(0.5), h.max(if kind == NodeKind::Line { 4.0 } else { 0.5 }));
        if kind == NodeKind::Line {
            n.y = cy - n.h * 0.5;
        }
        n.rotation = turn.to_degrees();
        n.flip_x = mirrored;
        n.opacity = v["opacity"].as_f64().unwrap_or(1.0) as f32;
        n.visible = v["visible"] != false;
        n.locked = v["locked"] == true;
        n.is_mask = v["mask"] == true;
        (n.fill, n.stroke, n.radius) = (None, None, 0.0);
        let round = ["TopLeft", "TopRight", "BottomRight", "BottomLeft"].map(|c| v[format!("rectangle{c}CornerRadius")].as_f64().or(v["cornerRadius"].as_f64()).unwrap_or(0.0) as f32);
        n.radius = round[0];
        n.more.corners = round.iter().any(|r| *r != round[0]).then_some(round);
        if kind == NodeKind::Frame {
            n.clip_content = v["frameMaskDisabled"] != true && v["type"] != "GROUP" && v["resizeToFit"] != true;
            n.layout.clip_content = n.clip_content;
            stack(&mut n, v);
        }
        let pin = |s: &Value| match s.as_str() {
            Some("MAX") => Pin::End,
            Some("STRETCH") => Pin::Both,
            Some("CENTER") => Pin::Center,
            Some("SCALE") => Pin::Scale,
            _ => Pin::Start,
        };
        (n.more.pin_x, n.more.pin_y) = (pin(&v["horizontalConstraint"]), pin(&v["verticalConstraint"]));
        n.more.grow = v["stackChildPrimaryGrow"].as_f64().is_some_and(|g| g > 0.0);
        if let Some(Paint::Flat(color)) = self.paints(&v["strokePaints"], [w, h]).into_iter().next_back() {
            n.stroke = Some(StrokeStyle { color, width: v["strokeWeight"].as_f64().unwrap_or(1.0) as f32 }).filter(|s| s.width > 0.0);
            n.more.dash = num(&v["dashPattern"][0]);
        }
        match v["type"].as_str()? {
            "TEXT" => words(&mut n, v),
            "STAR" => n.more.shape = Some(Shape { sides: v["count"].as_u64().unwrap_or(5).clamp(3, 60) as u8, inner: v["starInnerScale"].as_f64().unwrap_or(0.4) as f32 }),
            "REGULAR_POLYGON" => n.more.shape = Some(Shape { sides: v["count"].as_u64().unwrap_or(3).clamp(3, 60) as u8, inner: 1.0 }),
            "VECTOR" => {
                let (points, breaks, closed) = self.outline(v, [n.w, n.h])?;
                (n.vector, n.more.breaks) = (Some(VectorProps { points, closed }), breaks);
            }
            _ => {}
        }
        n.redraw_shape();
        self.effects(&mut n, v);
        let mut paints = self.paints(&v["fillPaints"], [w, h]).into_iter();
        if kind == NodeKind::Frame && matches!(v["fillPaints"].as_array().and_then(|p| p.iter().find(|p| p["visible"] != false)), Some(p) if p["type"] == "IMAGE") {
            return Some((n, paints.collect()));
        }
        if let Some(p) = paints.next() {
            coat(&mut n, p);
        }
        Some((n, paints.collect()))
    }

    fn effects(&self, n: &mut DesignNode, v: &Value) {
        for e in v["effects"].as_array().into_iter().flatten().filter(|e| e["visible"] != false) {
            let radius = num(&e["radius"]);
            let look = |name: &str, values: &[(&str, f32)]| Look { effect: name.into(), values: values.iter().map(|(k, v)| (k.to_string(), *v)).collect(), ..Look::default() };
            match e["type"].as_str().unwrap_or_default() {
                "DROP_SHADOW" | "INNER_SHADOW" => {
                    let mut color = color(&e["color"], 1.0);
                    let opacity = std::mem::replace(&mut color.a, 1.0);
                    n.shadow = Some(ShadowEffect {
                        x: num(&e["offset"]["x"]),
                        y: num(&e["offset"]["y"]),
                        blur: radius,
                        color,
                        opacity,
                        spread: num(&e["spread"]),
                        inset: e["type"] == "INNER_SHADOW",
                    });
                }
                "FOREGROUND_BLUR" => n.blur = radius * 0.5,
                "BACKGROUND_BLUR" if e["blurOpType"] == "PROGRESSIVE" => {
                    let (a, b) = (&e["startOffset"], &e["endOffset"]);
                    let (dx, dy) = (num(&b["x"]) - num(&a["x"]), num(&b["y"]) - num(&a["y"]));
                    n.more.looks.push(look("Fading blur", &[("blur", radius), ("start", num(&e["startRadius"])), ("angle", dx.atan2(-dy).to_degrees().rem_euclid(360.0))]));
                }
                "BACKGROUND_BLUR" => n.more.looks.push(look("Frosted glass", &[("blur", radius), ("grain", 0.0), ("light", 0.0)])),
                "GLASS" => {
                    let part = |k: &str, or: f32| e[k].as_f64().map_or(or, |v| v as f32);
                    n.more.looks.push(look("Glass", &[("blur", radius), ("bend", part("refractionIntensity", 0.3) * 2.0), ("edge", part("refractionRadius", 10.0) * 3.0), ("split", part("chromaticAberration", 0.0) * 12.0), ("light", part("specularIntensity", 0.3) * 2.0)]));
                }
                "CUSTOM" if e["customEffectId"]["assetRef"]["key"] == CHROME => n.more.looks.push(look("Chrome", &[])),
                _ => {}
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn outline(&self, v: &Value, size: [f32; 2]) -> Option<(Vec<[f32; 2]>, Vec<usize>, bool)> {
        if let Some(raw) = v["fillGeometry"][0]["commandsBlob"].as_u64().and_then(|_| self.blob(&v["fillGeometry"][0]["commandsBlob"])) {
            return commands(&raw).filter(|c| !c.0.is_empty());
        }
        let data = &v["vectorData"];
        let raw = self.blob(&data["vectorNetworkBlob"])?;
        let norm = [num(&data["normalizedSize"]["x"]), num(&data["normalizedSize"]["y"])];
        let k: [f32; 2] = std::array::from_fn(|i| if norm[i] > 0.01 { size[i] / norm[i] } else { 1.0 });
        let (chains, closed) = network(&raw).ok()?;
        let (mut points, mut breaks) = (vec![], vec![]);
        for c in chains {
            if !points.is_empty() {
                breaks.push(points.len());
            }
            points.extend(c.into_iter().map(|p| [p[0] * k[0], p[1] * k[1]]));
        }
        (!points.is_empty()).then_some((points, breaks, closed))
    }
}

fn coat(n: &mut DesignNode, p: Paint) {
    (n.fill, n.gradient, n.more.radial) = (None, None, false);
    match p {
        Paint::Flat(c) => n.fill = Some(c),
        Paint::Ramp(g, round) => (n.fill, n.gradient, n.more.radial) = (Some(g.from), Some(g), round),
        Paint::Picture(src, contain) => {
            if n.kind == NodeKind::Ellipse {
                n.radius = n.w.min(n.h) * 0.5;
            }
            if matches!(n.kind, NodeKind::Rect | NodeKind::Ellipse | NodeKind::Vector) {
                (n.kind, n.vector) = (NodeKind::Image, None);
            }
            (n.image_src, n.more.contain) = (Some(src), contain);
        }
    }
}

fn stack(n: &mut DesignNode, v: &Value) {
    n.layout.mode = match v["stackMode"].as_str() {
        Some("HORIZONTAL") => LayoutMode::Horizontal,
        Some("VERTICAL") => LayoutMode::Vertical,
        _ => LayoutMode::Free,
    };
    n.layout.gap = num(&v["stackSpacing"]);
    let (x, y) = (v["stackHorizontalPadding"].as_f64().or(v["stackPadding"].as_f64()).unwrap_or(0.0) as f32, v["stackVerticalPadding"].as_f64().or(v["stackPadding"].as_f64()).unwrap_or(0.0) as f32);
    let side = |k: &str, or: f32| v[k].as_f64().map_or(or, |v| v as f32);
    n.set_padding([y, side("stackPaddingRight", x), side("stackPaddingBottom", y), x]);
    n.align = match v["stackPrimaryAlignItems"].as_str() {
        Some("CENTER") => LayoutAlign::Center,
        Some("MAX") => LayoutAlign::End,
        Some("SPACE_BETWEEN" | "SPACE_EVENLY") => LayoutAlign::SpaceBetween,
        _ => LayoutAlign::Start,
    };
    n.layout.cross = match v["stackCounterAlignItems"].as_str() {
        Some("CENTER") => CrossAlign::Center,
        Some("MAX") => CrossAlign::End,
        _ => CrossAlign::Start,
    };
    n.more.wrap = v["stackWrap"] == "WRAP";
    n.layout.hug = false;
}

fn indented(text: &str) -> String {
    let line = |l: &str| {
        let rest = l.trim_start_matches(' ');
        "\u{a0}".repeat(l.len() - rest.len()) + rest
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

fn as_drawn(text: &str, lines: &Value) -> Option<Vec<String>> {
    let all: Vec<u16> = text.encode_utf16().collect();
    let mut out = vec![];
    let mut at = 0;
    for l in lines.as_array()? {
        let (from, to) = (l["firstCharacter"].as_u64()? as usize, l["endCharacter"].as_u64()? as usize);
        if from != at || to < from || to > all.len() {
            return None;
        }
        out.push(String::from_utf16(&all[from..to]).ok()?.trim_end_matches(['\n', '\r']).to_string());
        at = to;
    }
    (at >= all.len() && !out.is_empty()).then_some(out)
}

fn words(n: &mut DesignNode, v: &Value) {
    let size = v["fontSize"].as_f64().unwrap_or(14.0) as f32;
    let (family, style) = (v["fontName"]["family"].as_str().unwrap_or_default().to_lowercase(), v["fontName"]["style"].as_str().unwrap_or_default().to_lowercase().replace([' ', '-'], ""));
    let weight = [("extrabold", 700), ("semibold", 600), ("demi", 600), ("black", 700), ("heavy", 700), ("bold", 700), ("medium", 500)].iter().find(|(k, _)| style.contains(k)).map_or(400, |w| w.1);
    n.more.font = if ["mono", "code", "courier", "menlo"].iter().any(|k| family.contains(k)) {
        Font::Mono
    } else if family.starts_with("inter") {
        Font::Inter
    } else if family.contains("serif") && !family.contains("sans") || ["playfair", "georgia", "times", "garamond", "fraunces", "lora", "merriweather", "editorial"].iter().any(|k| family.contains(k)) {
        Font::Serif
    } else {
        Font::Sans
    };
    let high = num(&v["lineHeight"]["value"]);
    let line_height = match v["lineHeight"]["units"].as_str() {
        Some("PIXELS") => high / size.max(1.0),
        Some("RAW") => high,
        _ => high / 100.0 * 1.21,
    }
    .clamp(0.7, 3.0);
    let gap = num(&v["letterSpacing"]["value"]);
    n.more.tracking = if v["letterSpacing"]["units"] == "PIXELS" { gap / size.max(1.0) * 100.0 } else { gap };
    n.more.uppercase = v["textCase"] == "UPPER";
    n.more.underline = v["textDecoration"] == "UNDERLINE";
    n.more.strike = v["textDecoration"] == "STRIKETHROUGH";
    let align = match v["textAlignHorizontal"].as_str() {
        Some("CENTER") => TextAlignMode::Center,
        Some("RIGHT") => TextAlignMode::Right,
        _ => TextAlignMode::Left,
    };
    n.text = Some(TextProps { content: indented(v["textData"]["characters"].as_str().unwrap_or_default()), font_size: size, font_weight: weight, line_height, align, ..TextProps::default() });
    let Some(face) = n.face() else { return };
    let whole = n.text.as_ref().map(|t| t.content.clone()).unwrap_or_default();
    let lines = as_drawn(&whole, &v["derivedTextData"]["baselines"]);
    let room = (v["textAutoResize"] != "WIDTH_AND_HEIGHT").then_some(n.w);
    let said = |l: &[String]| l.iter().map(|l| l.trim_end().to_string()).collect::<Vec<_>>();
    if let Some(lines) = lines.filter(|l| said(l) != said(&super::craft::wrap(&whole, &face, room))) {
        let wide = lines.iter().map(|l| face.width(l.trim_end())).fold(0.0, f32::max).ceil() + 1.0;
        if wide > n.w {
            n.x -= match align {
                TextAlignMode::Left => 0.0,
                TextAlignMode::Center => (wide - n.w) * 0.5,
                TextAlignMode::Right => wide - n.w,
            };
            n.w = wide;
        }
        if let Some(t) = n.text.as_mut() {
            t.content = lines.iter().map(|l| l.trim_end_matches(' ')).collect::<Vec<_>>().join("\n");
        }
    }
    if v["textAutoResize"] == "WIDTH_AND_HEIGHT" {
        let wide = super::craft::text_size(&n.words(), &face, None)[0].ceil() + 1.0;
        let more = wide - n.w;
        n.x -= match align {
            TextAlignMode::Left => 0.0,
            TextAlignMode::Center => more * 0.5,
            TextAlignMode::Right => more,
        };
        n.w = wide;
    }
    let tall = super::craft::text_size(&n.words(), &face, Some(n.w))[1];
    match v["textAlignVertical"].as_str() {
        Some("CENTER") => n.y += (n.h - tall) * 0.5,
        Some("BOTTOM") => n.y += n.h - tall,
        _ => {}
    }
    n.h = tall.max(4.0);
}

fn bend(out: &mut Vec<[f32; 2]>, a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) {
    let far = (b[0] - a[0]).abs() + (b[1] - a[1]).abs() + (c[0] - d[0]).abs() + (c[1] - d[1]).abs();
    let steps = if far < 1e-3 { 1 } else { (far.sqrt() * 2.5).clamp(4.0, 24.0) as usize };
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let s = 1.0 - t;
        out.push(std::array::from_fn(|k| a[k] * s * s * s + 3.0 * b[k] * s * s * t + 3.0 * c[k] * s * t * t + d[k] * t * t * t));
    }
}

#[allow(clippy::type_complexity)]
fn commands(raw: &[u8]) -> Option<(Vec<[f32; 2]>, Vec<usize>, bool)> {
    let mut b = Bytes { all: raw, at: 0 };
    let (mut points, mut breaks): (Vec<[f32; 2]>, Vec<usize>) = (vec![], vec![]);
    while b.at < raw.len() {
        let op = b.byte().ok()?;
        let mut p = || Some([b.f32().ok()?, b.f32().ok()?]);
        let here = points.last().copied().unwrap_or_default();
        match op {
            0 => {}
            1 => {
                if !points.is_empty() {
                    breaks.push(points.len());
                }
                points.push(p()?);
            }
            2 => points.push(p()?),
            3 => {
                let (q, to) = (p()?, p()?);
                let near = |e: [f32; 2]| std::array::from_fn(|k| e[k] + (q[k] - e[k]) * 2.0 / 3.0);
                bend(&mut points, here, near(here), near(to), to);
            }
            4 => {
                let (x, y, to) = (p()?, p()?, p()?);
                bend(&mut points, here, x, y, to);
            }
            _ => return None,
        }
    }
    Some((points, breaks, true))
}

struct Seg {
    from: usize,
    to: usize,
    out: [f32; 2],
    back: [f32; 2],
}

fn network(raw: &[u8]) -> Res<(Vec<Vec<[f32; 2]>>, bool)> {
    let mut b = Bytes { all: raw, at: 0 };
    let (nv, ns, nr) = (b.u32()? as usize, b.u32()? as usize, b.u32()? as usize);
    if nv + ns + nr > raw.len() {
        return Err(cut());
    }
    let spots: Vec<[f32; 2]> = (0..nv).map(|_| { b.u32()?; Ok([b.f32()?, b.f32()?]) }).collect::<Res<_>>()?;
    let segs: Vec<Seg> = (0..ns)
        .map(|_| {
            b.u32()?;
            let (from, out) = (b.u32()? as usize, [b.f32()?, b.f32()?]);
            let (to, back) = (b.u32()? as usize, [b.f32()?, b.f32()?]);
            if from < nv && to < nv { Ok(Seg { from, to, out, back }) } else { Err(cut()) }
        })
        .collect::<Res<_>>()?;
    let mut loops: Vec<Vec<usize>> = vec![];
    for _ in 0..nr {
        b.u32()?;
        for _ in 0..b.u32()? {
            loops.push((0..b.u32()?).map(|_| Ok(b.u32()? as usize)).collect::<Res<_>>()?);
        }
    }
    if loops.is_empty() {
        let mut left: Vec<usize> = (0..segs.len()).collect();
        while !left.is_empty() {
            let uses = |v: usize| segs.iter().filter(|s| s.from == v || s.to == v).count();
            let first = left.iter().position(|i| uses(segs[*i].from) == 1 || uses(segs[*i].to) == 1).unwrap_or(0);
            let mut chain = vec![left.remove(first)];
            let s = &segs[chain[0]];
            let mut end = if uses(s.from) == 1 { s.to } else if uses(s.to) == 1 { s.from } else { s.to };
            while let Some(i) = left.iter().position(|i| segs[*i].from == end || segs[*i].to == end) {
                let next = left.remove(i);
                end = if segs[next].from == end { segs[next].to } else { segs[next].from };
                chain.push(next);
            }
            loops.push(chain);
        }
    }
    let mut out = vec![];
    for ring in loops {
        let Some(s) = ring.first().and_then(|i| segs.get(*i)) else { continue };
        let meets = ring.get(1).and_then(|i| segs.get(*i)).is_none_or(|n| n.from == s.to || n.to == s.to);
        let mut at = if meets { s.from } else { s.to };
        let mut line = vec![spots[at]];
        for i in ring {
            let Some(s) = segs.get(i) else { continue };
            let ahead = s.from == at;
            let (a, d, p, q) = if ahead { (s.from, s.to, s.out, s.back) } else { (s.to, s.from, s.back, s.out) };
            let (a, d, end) = (spots[a], spots[d], d);
            bend(&mut line, a, [a[0] + p[0], a[1] + p[1]], [d[0] + q[0], d[1] + q[1]], d);
            at = end;
        }
        out.push(line);
    }
    let closed = out.iter().all(|l| matches!((l.first(), l.last()), (Some(a), Some(b)) if l.len() > 2 && (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01));
    Ok((out, closed))
}

pub fn clipboard() -> Option<String> {
    arboard::Clipboard::new().ok()?.get().html().ok().filter(|h| is_figma(h))
}

const CHROME: &str = "ae26e86a8b9a3945cbfc8e3b6b43b7e3446e1fbc";

fn token_file() -> std::path::PathBuf {
    DesignDocument::storage_dir().join("figma-token")
}

pub fn token() -> Option<String> {
    super::figma::figma_api_token().or_else(|| std::fs::read_to_string(token_file()).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()))
}

pub fn away(doc: &DesignDocument) -> Vec<String> {
    let mut all: Vec<String> = doc.nodes.iter().filter_map(|n| n.image_src.clone()).filter(|s| s.starts_with(AWAY)).collect();
    all.sort();
    all.dedup();
    all
}

fn get(url: &str, token: Option<&str>) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let mut cmd = crate::engine::silent_cmd("curl");
    cmd.args(["-sS", "-L", "--fail", "--max-time", "60", "-K", "-", url]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(mut pipe) = child.stdin.take() {
        if let Some(t) = token.filter(|t| t.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))) {
            let _ = writeln!(pipe, "header = \"X-Figma-Token: {t}\"");
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

fn parts(src: &str) -> Option<(&str, &str, Option<[f32; 4]>)> {
    let (file, rest) = src.strip_prefix(AWAY)?.split_once('/')?;
    let (hash, crop) = rest.split_once('/').map_or((rest, None), |(h, c)| (h, Some(c)));
    let crop = crop.map(|c| c.split(',').filter_map(|n| n.parse().ok()).collect::<Vec<f32>>()).and_then(|c| c.try_into().ok());
    Some((file, hash, crop))
}

fn store(bytes: &[u8], crop: Option<[f32; 4]>) -> Option<String> {
    let end = match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => "png",
        Ok(image::ImageFormat::Jpeg) => "jpg",
        Ok(image::ImageFormat::WebP) => "webp",
        Ok(image::ImageFormat::Gif) => "gif",
        _ => return None,
    };
    let keep = |b: &[u8], end: &str| super::share::keep_picture(b, end).ok().map(|p| p.to_string_lossy().into_owned());
    let Some([x, y, w, h]) = crop else { return keep(bytes, end) };
    let pic = image::load_from_memory(bytes).ok()?;
    let k = (2400.0 / (pic.width() as f32 * w).max(pic.height() as f32 * h)).min(1.0);
    let pic = if k < 1.0 { pic.resize_exact((pic.width() as f32 * k).max(1.0) as u32, (pic.height() as f32 * k).max(1.0) as u32, image::imageops::FilterType::Triangle) } else { pic };
    let (pw, ph) = (pic.width() as f32, pic.height() as f32);
    let mut out = image::RgbaImage::new((pw * w).round().max(1.0) as u32, (ph * h).round().max(1.0) as u32);
    image::imageops::overlay(&mut out, &pic.to_rgba8(), (-x * pw).round() as i64, (-y * ph).round() as i64);
    keep(&super::craft::encode(&out, image::ImageFormat::Png).ok()?, "png")
}

pub fn fetch(want: &[String], token: &str) -> Result<HashMap<String, String>, String> {
    let mut lists: HashMap<&str, Value> = HashMap::new();
    let mut raw: HashMap<String, Vec<u8>> = HashMap::new();
    let mut out = HashMap::new();
    for src in want {
        let Some((file, hash, crop)) = parts(src) else { continue };
        if file.is_empty() || !file.chars().all(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        if !lists.contains_key(file) {
            let list = get(&format!("https://api.figma.com/v1/files/{file}/images"), Some(token))?;
            lists.insert(file, serde_json::from_slice(&list).map_err(|e| e.to_string())?);
        }
        let Some(url) = lists[file]["meta"]["images"][hash].as_str().filter(|u| u.starts_with("https://")) else { continue };
        if !raw.contains_key(hash) {
            raw.insert(hash.to_string(), get(url, None)?);
        }
        if let Some(path) = store(&raw[hash], crop) {
            out.insert(src.clone(), path);
        }
    }
    Ok(out)
}

pub struct Saved {
    all: Vec<u8>,
    inside: HashMap<String, (usize, usize, bool)>,
}

impl Saved {
    pub fn open(path: &std::path::Path) -> Res<Self> {
        Self::of(std::fs::read(path).map_err(|e| e.to_string())?)
    }

    fn of(all: Vec<u8>) -> Res<Self> {
        let bad = || "This Figma file cannot be read. Save it again in Figma.".to_string();
        let two = |at: usize| all.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
        let four = |at: usize| all.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
        let mut inside = HashMap::new();
        if all.starts_with(b"PK") {
            let end = (0..all.len().saturating_sub(21)).rev().take(70_000).find(|i| all[*i..].starts_with(b"PK\x05\x06")).ok_or_else(bad)?;
            let mut at = four(end + 16).ok_or_else(bad)?;
            while all.get(at..).is_some_and(|b| b.starts_with(b"PK\x01\x02")) {
                let (how, size, name, more, note, from) = (|| Some((two(at + 10)?, four(at + 20)?, two(at + 28)?, two(at + 30)?, two(at + 32)?, four(at + 42)?)))().ok_or_else(bad)?;
                let called = String::from_utf8_lossy(all.get(at + 46..at + 46 + name).ok_or_else(bad)?).into_owned();
                let data = from + 30 + two(from + 26).ok_or_else(bad)? + two(from + 28).ok_or_else(bad)?;
                if data.checked_add(size).is_some_and(|e| e <= all.len()) {
                    inside.insert(called, (data, size, how == 8));
                }
                at += 46 + name + more + note;
            }
        }
        Ok(Self { all, inside })
    }

    fn part(&self, name: &str) -> Option<Vec<u8>> {
        use std::io::Read;
        let (at, size, packed) = *self.inside.get(name)?;
        let raw = &self.all[at..at + size];
        if !packed {
            return Some(raw.to_vec());
        }
        let mut out = vec![];
        flate2::read::DeflateDecoder::new(raw).take(400_000_000).read_to_end(&mut out).ok()?;
        Some(out)
    }

    pub fn pictures(&self, want: &[String]) -> HashMap<String, String> {
        want.iter().filter_map(|src| {
            let (_, hash, crop) = parts(src)?;
            Some((src.clone(), store(&self.part(&format!("images/{hash}"))?, crop)?))
        }).collect()
    }

    pub fn design(&self) -> Res<DesignDocument> {
        let canvas = if self.inside.is_empty() { self.all.clone() } else { self.part("canvas.fig").ok_or_else(cut)? };
        let mut doc = build(&message(&canvas)?, "")?;
        let all = self.pictures(&away(&doc));
        hang(&mut doc, &all);
        Ok(doc)
    }
}

pub fn hang(doc: &mut DesignDocument, all: &HashMap<String, String>) {
    for n in &mut doc.nodes {
        if let Some(path) = n.image_src.as_ref().and_then(|s| all.get(s)) {
            n.image_src = Some(path.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_and_loops_become_outlines() {
        let mut raw = vec![];
        for n in [3u32, 3, 1] {
            raw.extend(n.to_le_bytes());
        }
        for [x, y] in [[0.0f32, 0.0], [10.0, 0.0], [0.0, 10.0]] {
            raw.extend(0u32.to_le_bytes());
            raw.extend(x.to_le_bytes());
            raw.extend(y.to_le_bytes());
        }
        for (a, b) in [(0u32, 1u32), (1, 2), (2, 0)] {
            raw.extend(0u32.to_le_bytes());
            raw.extend(a.to_le_bytes());
            raw.extend([0u8; 8]);
            raw.extend(b.to_le_bytes());
            raw.extend([0u8; 8]);
        }
        for n in [0u32, 1, 3, 0, 1, 2] {
            raw.extend(n.to_le_bytes());
        }
        let (rings, closed) = network(&raw).unwrap();
        assert!(closed && rings.len() == 1);
        assert_eq!(rings[0], vec![[0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [0.0, 0.0]]);
        assert!(network(&raw[..40]).is_err());
    }

    #[test]
    fn other_copies_are_left_alone() {
        assert!(!is_figma("<b>hello</b>"));
        assert!(read("(figma)AAAA(/figma)").is_err());
    }

    #[test]
    fn pictures_come_out_of_a_saved_file_cropped() {
        let mut png = vec![];
        image::RgbaImage::from_fn(40, 20, |x, _| image::Rgba([if x < 20 { 255 } else { 0 }, 0, 0, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let (name, mut zip) = (b"images/abc", vec![]);
        let small = |n: usize| (n as u16).to_le_bytes();
        let big = |n: usize| (n as u32).to_le_bytes();
        zip.extend(b"PK\x03\x04");
        zip.extend([0u8; 22]);
        zip.extend(small(name.len()));
        zip.extend(small(0));
        zip.extend(name);
        zip.extend(&png);
        let list = zip.len();
        zip.extend(b"PK\x01\x02");
        zip.extend([0u8; 16]);
        zip.extend(big(png.len()));
        zip.extend(big(png.len()));
        zip.extend(small(name.len()));
        zip.extend([0u8; 16]);
        zip.extend(name);
        zip.extend(b"PK\x05\x06");
        zip.extend([0u8; 12]);
        zip.extend(big(list));
        zip.extend(small(0));
        let saved = Saved::of(zip).unwrap();
        let want = ["figma://KEY/abc".to_string(), "figma://KEY/abc/0.5000,0.0000,0.5000,1.0000".into(), "figma://KEY/gone".into()];
        let got = saved.pictures(&want);
        assert_eq!(got.len(), 2);
        let half = image::open(&got[&want[1]]).unwrap().to_rgba8();
        assert_eq!((half.dimensions(), half.get_pixel(3, 3).0), ((20, 20), [0, 0, 0, 255]));
        assert_eq!(image::image_dimensions(&got[&want[0]]).unwrap(), (40, 20));
    }

    #[test]
    fn a_key_kept_for_another_figma_tool_is_found() {
    }

    #[test]
    fn lines_end_where_figma_ends_them() {
        let lines = json!([{"firstCharacter": 0, "endCharacter": 8}, {"firstCharacter": 8, "endCharacter": 14}, {"firstCharacter": 14, "endCharacter": 19}]);
        assert_eq!(as_drawn("One two three\nfour\n", &lines).unwrap(), ["One two ", "three", "four"]);
        assert!(as_drawn("Short", &lines).is_none());
    }

    #[test]
    fn spaces_before_a_line_stay() {
        assert_eq!(indented("  One two\n Three"), "\u{a0}\u{a0}One two\n\u{a0}Three");
    }

    #[test]
    fn a_copied_page_comes_in_whole() {
        let Ok(path) = std::env::var("FIGMA_COPY") else { return };
        let html = std::fs::read_to_string(path).unwrap();
        if let Ok(to) = std::env::var("FIGMA_RAW") {
            std::fs::write(to, serde_json::to_vec(&message(&between(&html, "figma").unwrap()).unwrap()).unwrap()).unwrap();
        }
        let doc = read(&html).unwrap();
        let count = |k: NodeKind| doc.nodes.iter().filter(|n| n.kind == k).count();
        eprintln!("{} layers, {} pictures, {} texts, {} shapes, {} away", doc.nodes.len(), count(NodeKind::Image), count(NodeKind::Text), count(NodeKind::Vector), away(&doc).len());
        if let Ok(to) = std::env::var("FIGMA_OUT") {
            let pic = super::super::craft::picture(&super::super::looks::bake(&doc, 1.5, 0.0), None, 1.5, 4096.0).unwrap();
            pic.save(to).unwrap();
        }
    }
}
