use serde_json::{Map, Value, json};

use super::model::DesignDocument;
use super::solid::SHAPES;

const KINDS: [&str; 10] = ["frame", "rect", "ellipse", "polygon", "star", "text", "line", "vector", "image", "solid"];
const FLAGS: [&str; 20] = ["hug", "grow", "fixed", "wrap", "clip", "mask", "component", "locked", "hidden", "closed", "smooth", "arrow", "contain", "radial", "uppercase", "italic", "underline", "strike", "flip_x", "flip_y"];
const FORM: [&str; 10] = ["shape", "turn", "tilt", "metal", "rough", "glass", "light", "floor", "sun", "spin"];
const SHORT: [(&str, &str); 16] = [
    ("r", "radius"),
    ("size", "font_size"),
    ("weight", "font_weight"),
    ("line", "line_height"),
    ("color", "fill"),
    ("bg", "fill"),
    ("pad", "padding"),
    ("o", "opacity"),
    ("rot", "rotation"),
    ("src", "image_src"),
    ("ta", "text_align"),
    ("in", "parent"),
    ("fx", "effects"),
    ("track", "tracking"),
    ("clip", "clip_content"),
    ("mask", "is_mask"),
];

struct Line<'a> {
    deep: usize,
    row: usize,
    text: &'a str,
}

fn plain(s: &str) -> Value {
    match s {
        "true" | "yes" => json!(true),
        "false" | "no" => json!(false),
        "none" | "null" => Value::Null,
        _ => s.parse::<f64>().ok().filter(|n| n.is_finite()).map_or_else(|| json!(s), |n| json!(n)),
    }
}

fn listed(s: &str) -> Value {
    let parts: Vec<Value> = s.split(',').map(|p| plain(p.trim())).collect();
    if parts.len() > 1 && parts.iter().all(Value::is_number) { json!(parts) } else { plain(s) }
}

fn balanced(s: &str) -> Option<usize> {
    let (mut deep, mut quoted, mut skip) = (0usize, false, false);
    for (i, c) in s.char_indices() {
        match c {
            _ if skip => skip = false,
            '\\' if quoted => skip = true,
            '"' => quoted = !quoted,
            '[' | '{' if !quoted => deep += 1,
            ']' | '}' if !quoted => {
                deep = deep.checked_sub(1)?;
                if deep == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

fn sized(w: &str) -> Option<(f64, f64)> {
    let (a, b) = w.split_once('x')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn word_fits(w: &str) -> bool {
    w.starts_with(['@', '#']) || w.contains('=') || sized(w).is_some() || FLAGS.contains(&w) || matches!(w, "row" | "col")
}

fn quoted(s: &str) -> Option<(String, &str)> {
    let q = s.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let body = &s[1..];
    let ends: Vec<usize> = body.match_indices(q).map(|(i, _)| i).filter(|i| body[i + 1..].chars().next().is_none_or(char::is_whitespace)).collect();
    let end = ends.iter().copied().find(|i| body[i + 1..].split_whitespace().next().is_none_or(word_fits)).or(ends.last().copied())?;
    Some((body[..end].replace("\\n", "\n").replace("\\'", "'").replace("\\\"", "\""), &body[end + 1..]))
}

fn value<'a>(key: &str, s: &'a str) -> Result<(Value, &'a str), String> {
    if s.starts_with(['[', '{']) {
        let end = balanced(s).ok_or_else(|| format!("{key}= is not closed"))?;
        return serde_json::from_str(&s[..end]).map(|v| (v, &s[end..])).map_err(|e| format!("{key}=: {e}"));
    }
    if s.starts_with(['\'', '"']) {
        return quoted(s).map(|(v, rest)| (json!(v), rest)).ok_or_else(|| format!("{key}= has no closing quote"));
    }
    let end = s.find(char::is_whitespace).unwrap_or(s.len());
    Ok((listed(&s[..end]), &s[end..]))
}

fn shaped(key: &str, v: Value) -> (String, Value) {
    let text = v.as_str().map(str::to_string);
    let parts: Vec<&str> = text.as_deref().map(|t| t.split(',').map(str::trim).collect()).unwrap_or_default();
    let n = |i: usize, or: f64| parts.get(i).and_then(|p| p.parse::<f64>().ok()).unwrap_or(or);
    match key {
        "stroke" if parts.len() == 2 => ("stroke".into(), json!(parts)),
        "gradient" if parts.len() == 3 => ("gradient".into(), json!({"angle": n(0, 180.0), "from": parts[1], "to": parts[2]})),
        "shadow" if parts.len() >= 4 => {
            let inset = parts.iter().any(|p| p.eq_ignore_ascii_case("inset"));
            let spread = parts.get(5).and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.0);
            ("shadow".into(), json!({"x": n(0, 0.0), "y": n(1, 8.0), "blur": n(2, 24.0), "color": parts[3], "opacity": n(4, 0.2), "spread": spread, "inset": inset}))
        }
        "effects" if text.is_some() => ("effects".into(), parts.iter().filter(|p| !p.is_empty()).map(|p| effect(p)).collect()),
        "radius" if v.is_array() => ("corners".into(), v),
        "font_weight" => ("font_weight".into(), v.as_f64().map_or(v, |w| json!(w as u64))),
        "sides" => ("sides".into(), v.as_f64().map_or(v, |w| json!(w as u64))),
        _ => (key.into(), v),
    }
}

fn effect(s: &str) -> Value {
    let mut parts = s.split(':').map(str::trim);
    let name = parts.next().unwrap_or_default();
    let mut o = Map::from_iter([("effect".to_string(), json!(name))]);
    for p in parts {
        match p.split_once('=') {
            Some((k, v)) => o.insert(k.into(), plain(v)),
            None => o.insert(p.into(), json!(true)),
        };
    }
    if o.len() == 1 { json!(name) } else { Value::Object(o) }
}

fn tell_effect(v: &Value) -> String {
    let Some(o) = v.as_object() else { return v.as_str().unwrap_or_default().into() };
    let name = o.get("effect").and_then(Value::as_str).unwrap_or_default();
    let known = super::looks::built_in().iter().find(|e| e.name == name);
    let mut out = name.to_string();
    for (k, v) in o.iter().filter(|(k, _)| *k != "effect") {
        let usual = known.and_then(|e| e.controls.iter().find(|c| c.name == *k));
        let same = usual.is_some_and(|c| if c.color { v.as_str() == Some(super::model::ColorHex::rgb(c.value as u32).to_hex().as_str()) } else { v.as_f64().is_some_and(|n| (n as f32 - c.value).abs() < 0.001) });
        if !same {
            out.push_str(&match v {
                Value::Bool(true) => format!(":{k}"),
                Value::String(s) => format!(":{k}={s}"),
                v => format!(":{k}={}", num(v)),
            });
        }
    }
    out
}

fn read(line: &Line) -> Result<(String, Option<String>, Map<String, Value>), String> {
    let bad = |e: String| format!("line {}: {e}", line.row);
    let end = line.text.find(|c: char| c.is_whitespace() || c == '#').unwrap_or(line.text.len());
    let (word, mut rest) = (line.text[..end].to_ascii_lowercase(), &line.text[end..]);
    let mut o = Map::new();
    let mut form = Map::new();
    let mut id = None;
    let kind = if KINDS.contains(&word.as_str()) {
        word.clone()
    } else if SHAPES.iter().any(|s| s.eq_ignore_ascii_case(&word)) {
        form.insert("shape".into(), json!(word));
        "solid".into()
    } else {
        return Err(bad(format!("{word:?} is not a layer. Use {}, or a 3D shape: {}", KINDS.join(", "), SHAPES.join(", ").to_lowercase())));
    };
    loop {
        rest = rest.trim_start();
        let Some(first) = rest.chars().next() else { break };
        if matches!(first, '\'' | '"') {
            let (s, after) = quoted(rest).ok_or_else(|| bad("a quote is not closed".into()))?;
            o.insert(if kind == "text" { "text" } else { "name" }.into(), json!(s));
            rest = after;
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let w = &rest[..end];
        if let Some(i) = w.strip_prefix('#') {
            (id, rest) = (Some(i.to_string()), &rest[end..]);
        } else if let Some(at) = w.strip_prefix('@') {
            let (x, y) = at.split_once(',').and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?))).ok_or_else(|| bad(format!("{w} should be @x,y")))?;
            o.insert("x".into(), json!(x));
            o.insert("y".into(), json!(y));
            rest = &rest[end..];
        } else if let Some((a, b)) = sized(w) {
            o.insert("w".into(), json!(a));
            o.insert("h".into(), json!(b));
            rest = &rest[end..];
        } else if let Some(eq) = w.find('=') {
            let key = &w[..eq];
            let (v, after) = value(key, &rest[eq + 1..]).map_err(bad)?;
            rest = after;
            if kind == "solid" && (FORM.contains(&key) || key == "shadow" && v.is_number()) {
                form.insert(if key == "floor" { "shadow" } else { key }.into(), v);
                continue;
            }
            let long = SHORT.iter().find(|s| s.0 == key).map_or(key, |s| s.1);
            let (key, v) = shaped(long, v);
            if key == "stroke" && v.is_array() {
                o.insert("stroke".into(), v[0].clone());
                o.insert("stroke_width".into(), v[1].as_str().and_then(|n| n.parse::<f64>().ok()).map_or(json!(1), |n| json!(n)));
            } else {
                o.insert(key, v);
            }
        } else {
            let (key, v) = match w {
                "row" => ("layout_mode", json!("horizontal")),
                "col" => ("layout_mode", json!("vertical")),
                "clip" => ("clip_content", json!(true)),
                "mask" => ("is_mask", json!(true)),
                "component" => ("is_component", json!(true)),
                "hidden" => ("visible", json!(false)),
                w if FLAGS.contains(&w) => (w, json!(true)),
                _ => return Err(bad(format!("{w:?} is not known. Put words in quotes and values as key=value"))),
            };
            o.insert(key.into(), v);
            rest = &rest[end..];
        }
    }
    if !form.is_empty() {
        o.insert("solid".into(), Value::Object(form));
    }
    if id.is_none() {
        o.insert("kind".into(), json!(kind));
    }
    Ok((kind, id, o))
}

fn lines(text: &str) -> Vec<Line<'_>> {
    text.lines()
        .enumerate()
        .map(|(i, l)| {
            let body = l.trim_start_matches([' ', '\t']);
            let deep = l[..l.len() - body.len()].chars().map(|c| if c == '\t' { 2 } else { 1 }).sum();
            Line { deep, row: i + 1, text: body.trim_end() }
        })
        .filter(|l| !l.text.is_empty() && !l.text.starts_with("//") && !l.text.starts_with("..."))
        .collect()
}

fn tree(all: &[Line], parent: Option<&str>, known: bool, out: &mut Vec<Value>) -> Result<Vec<Value>, String> {
    let mut made = vec![];
    let mut i = 0;
    while i < all.len() {
        let more = all[i + 1..].iter().take_while(|l| l.deep > all[i].deep).count();
        let inside = &all[i + 1..i + 1 + more];
        if let Some(ids) = all[i].text.strip_prefix("delete ") {
            out.extend(ids.split([' ', ',']).map(|d| d.trim_start_matches('#')).filter(|d| !d.is_empty()).map(|d| json!({"action": "delete", "id": d})));
            i += 1 + more;
            continue;
        }
        let (_, id, mut o) = read(&all[i])?;
        if let Some(id) = id {
            if !known {
                return Err(format!("line {}: #{id} is already on the page and cannot be drawn inside a new layer. Use move", all[i].row));
            }
            if !o.is_empty() {
                o.insert("action".into(), json!("update"));
                o.insert("id".into(), json!(id));
                out.push(Value::Object(o));
            }
            tree(inside, Some(&id), true, out)?;
        } else {
            let kids = tree(inside, None, false, out)?;
            if !kids.is_empty() {
                o.insert("children".into(), json!(kids));
            }
            if known {
                o.insert("action".into(), json!("create"));
                if let Some(p) = parent {
                    o.insert("parent".into(), json!(p));
                }
                out.push(Value::Object(o));
            } else {
                made.push(Value::Object(o));
            }
        }
        i += 1 + more;
    }
    Ok(made)
}

pub fn commands(text: &str) -> Result<Vec<Value>, String> {
    let mut out = vec![];
    tree(&lines(text), None, true, &mut out)?;
    Ok(out)
}

pub fn so_far(text: &str) -> Vec<Value> {
    let whole = text.rfind('\n').map_or("", |i| &text[..i]);
    commands(whole).unwrap_or_default()
}

fn num(v: &Value) -> String {
    v.as_f64().map_or_else(|| v.to_string(), |n| format!("{}", (n * 100.0).round() / 100.0))
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\n', "\\n"))
}

fn tell_one(v: &Value, deep: usize, placed: bool, ids: bool, out: &mut String) {
    let solid = v["solid"].as_object();
    let mut kind = v["kind"].as_str().unwrap_or("rect").to_ascii_lowercase();
    let mut same_word = None;
    if let Some(s) = solid {
        kind = s.get("shape").and_then(Value::as_u64).and_then(|i| SHAPES.get(i as usize)).map_or("solid".into(), |s| s.to_lowercase());
        if KINDS.contains(&kind.as_str()) {
            (kind, same_word) = ("solid".into(), Some(kind));
        }
    } else if let Some(s) = v["shape"].as_object() {
        kind = if s.get("inner").and_then(Value::as_f64).unwrap_or(1.0) < 1.0 { "star" } else { "polygon" }.into();
    }
    out.push_str(&"  ".repeat(deep));
    out.push_str(&kind);
    if ids {
        out.push('#');
        out.push_str(v["id"].as_str().unwrap_or_default());
    }
    let mut add = |s: String| {
        out.push(' ');
        out.push_str(&s);
    };
    if let Some(s) = same_word {
        add(format!("shape={s}"));
    }
    let text = v["text"].as_str();
    add(quote(text.or(v["name"].as_str()).unwrap_or_default()));
    add(format!("{}x{}", num(&v["w"]), num(&v["h"])));
    if placed {
        add(format!("@{},{}", num(&v["x"]), num(&v["y"])));
    }
    let l = &v["layout"];
    let row = match l["mode"].as_str().map(str::to_ascii_lowercase).as_deref() {
        Some("horizontal") => Some("row"),
        Some("vertical") => Some("col"),
        _ => None,
    };
    if let Some(row) = row {
        add(row.into());
        if l["gap"].as_f64().is_some_and(|g| g != 0.0) {
            add(format!("gap={}", num(&l["gap"])));
        }
        if let Some(p) = l["padding"].as_array() {
            let p: Vec<String> = p.iter().map(num).collect();
            let same = p.iter().all(|x| *x == p[0]);
            if !same || p[0] != "0" {
                add(format!("pad={}", if same { p[0].clone() } else if p.len() == 4 && p[0] == p[2] && p[1] == p[3] { p[..2].join(",") } else { p.join(",") }));
            }
        }
        for (k, usual) in [("align", "start"), ("cross", "start")] {
            if let Some(s) = l[k].as_str().filter(|s| *s != usual) {
                add(format!("{k}={s}"));
            }
        }
        if l["hug"] == true {
            add("hug".into());
        }
    }
    for (k, v) in v.as_object().into_iter().flatten() {
        let said = match (k.as_str(), v) {
            ("id" | "name" | "kind" | "x" | "y" | "w" | "h" | "text" | "layout" | "children" | "more_children", _) | (_, Value::Null) => continue,
            ("shape", v) => {
                let mut s = format!("sides={}", num(&v["sides"]));
                if v["inner"].as_f64().is_some_and(|i| i < 1.0) {
                    s.push_str(&format!(" inner={}", num(&v["inner"])));
                }
                s
            }
            ("solid", v) => v.as_object().into_iter().flatten().filter(|(k, _)| *k != "shape").map(|(k, v)| format!("{}={}", if k == "shadow" { "floor" } else { k }, num(v))).collect::<Vec<_>>().join(" "),
            ("type", Value::String(s)) if text.is_some() && s.contains(" line ") => {
                let p: Vec<&str> = s.split(' ').collect();
                format!("size={} weight={} line={}", p[0], p[1], p[3])
            }
            ("gradient", v) => format!("gradient={},{},{}", num(&v["angle"]), v["from"].as_str().unwrap_or_default(), v["to"].as_str().unwrap_or_default()),
            ("shadow", v) => {
                let c = &v["color"];
                let color = c.as_str().map_or_else(|| format!("#{:06X}", c["rgb"].as_u64().unwrap_or(0)), str::to_string);
                format!("shadow={},{},{},{color},{}", num(&v["x"]), num(&v["y"]), num(&v["blur"]), num(&v["opacity"]))
            }
            ("stroke", Value::String(s)) => format!("stroke={}", s.replace(' ', ",")),
            ("corners", Value::Array(a)) => format!("r={}", a.iter().map(num).collect::<Vec<_>>().join(",")),
            ("effects", Value::Array(a)) => format!("fx='{}'", a.iter().map(tell_effect).collect::<Vec<_>>().join(",")),
            ("visible", Value::Bool(false)) => "hidden".into(),
            ("is_component", Value::Bool(true)) => "component".into(),
            ("is_mask", Value::Bool(true)) => "mask".into(),
            (k, Value::Bool(true)) => k.into(),
            (_, Value::Bool(false)) => continue,
            (k, v) => {
                let k = SHORT.iter().find(|s| s.1 == k && !matches!(s.0, "color" | "bg")).map_or(k, |s| s.0);
                match v {
                    Value::String(s) if s.contains(char::is_whitespace) || s.is_empty() => format!("{k}={}", quote(s)),
                    Value::String(s) => format!("{k}={s}"),
                    Value::Number(_) => format!("{k}={}", num(v)),
                    v => format!("{k}={v}"),
                }
            }
        };
        add(said);
    }
    out.push('\n');
    if let Some(n) = v["more_children"].as_u64() {
        out.push_str(&format!("{}... {n} more inside\n", "  ".repeat(deep + 1)));
    }
    for c in v["children"].as_array().into_iter().flatten() {
        tell_one(c, deep + 1, row.is_none(), ids, out);
    }
}

pub fn tell(doc: &DesignDocument, of: &[String], depth: usize, ids: bool) -> String {
    let mut out = String::new();
    for v in doc.outline(of, depth).as_array().into_iter().flatten() {
        tell_one(v, 0, true, ids, &mut out);
    }
    if out.is_empty() { "(empty)\n".into() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: &str = "frame 'Hero' 1200x760 @0,0 fill=#F4EFE6\n  text 'Don't rush the dogs' dinner' @70,80 size=96 font=serif color=#22201C\n  frame 'Price' @70,300 col gap=12 pad=24 hug r=16 bg=#FFFFFF shadow=0,12,32,#000000,0.2\n    text 'One\\nloaf' size=18 weight=600\n    frame 'Button' row pad=12,20 hug r=8 fill=#111111 fx='Light rays:amount=0.5:live,Grain'\n      text 'Order' size=15 color=#FFFFFF\n  ring 320x320 @520,290 fill=#E0A030 tilt=30 metal=0.5\n  star 80x80 @900,80 sides=5 inner=0.45 stroke=#111111,2 gradient=90,#FFAA00,#FF5500\n";

    fn drawn(text: &str) -> DesignDocument {
        let mut doc = DesignDocument::empty("Sketch");
        let out = doc.apply_batch(commands(text).unwrap(), &mut vec![]);
        assert!(out.iter().all(Result::is_ok), "{out:?}");
        assert!(out.iter().flatten().all(|o| o.get("ignored").is_none()), "{out:?}");
        doc
    }

    #[test]
    fn a_solid_star_stays_solid() {
        let doc = drawn("solid 'Prize' 200x200 @0,0 shape=star fill=#FFAA00 spin=40 sun=90\ncoin 90x90 @240,0 fill=#DDDDDD metal=1\nframe 'Page' 390x1600 @400,0\n  rect 'Bar' 350x60 @20,20 fixed");
        let star = doc.nodes.iter().find(|n| n.name == "Prize").unwrap().more.form.unwrap();
        assert_eq!((SHAPES[star.shape as usize], star.spin, star.sun), ("Star", 40.0, 90.0));
        let told = tell(&doc, &doc.root_ids, 9, false);
        assert!(told.contains("solid") && told.contains("shape=star") && told.contains("coin") && told.contains(" fixed"), "{told}");
    }

    #[test]
    fn a_sketch_becomes_layers_and_comes_back_the_same() {
        let doc = drawn(CARD);
        assert_eq!(doc.nodes.len(), 8);
        let words: Vec<String> = doc.nodes.iter().filter_map(|n| n.text.as_ref().map(|t| t.content.clone())).collect();
        assert!(words.contains(&"Don't rush the dogs' dinner".to_string()) && words.contains(&"One\nloaf".to_string()), "{words:?}");
        let told = tell(&doc, &doc.root_ids, 9, false);
        let again = drawn(&told);
        assert_eq!(told, tell(&again, &again.root_ids, 9, false));
        assert!(told.contains("fx='Light rays:amount=0.5:live,Grain'") && told.contains("col gap=12 pad=24") && told.contains("size=96") && told.contains("pad=12,20 "), "{told}");
    }

    #[test]
    fn it_takes_far_fewer_letters_than_json() {
        let doc = drawn(CARD);
        let (short, long) = (tell(&doc, &doc.root_ids, 9, true).len(), doc.outline(&doc.root_ids, 9).to_string().len());
        assert!(short * 9 < long * 5, "{short} of {long}");
    }

    #[test]
    fn known_layers_change_and_new_ones_go_inside() {
        let mut doc = drawn(CARD);
        let root = doc.root_ids[0].clone();
        let gone = doc.node(&root).unwrap().children[2].clone();
        let cmds = commands(&format!("frame#{root} fill=#000000\n  rect 'Bar' 40x4 @0,0\ndelete #{gone}")).unwrap();
        assert!(doc.apply_batch(cmds, &mut vec![]).iter().all(Result::is_ok));
        assert!(doc.node(&gone).is_none());
        assert_eq!(doc.node(&root).unwrap().fill.unwrap().to_hex(), "#000000");
        assert!(doc.node(doc.node(&root).unwrap().children.last().unwrap()).unwrap().name == "Bar");
    }

    #[test]
    fn mistakes_name_the_line() {
        assert!(commands("frame 'A' 10x10\n  blob 'B'").unwrap_err().starts_with("line 2"));
        assert!(commands("rect 'A' shiny").unwrap_err().contains("shiny"));
        assert!(commands("rect 'A").is_err());
        assert!(so_far("frame 'A' 10x10\n  text 'half").len() == 1);
    }
}
