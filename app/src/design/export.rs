
use std::fmt::Write;

use super::extras::path_data;
use super::model::{
    ColorHex, CrossAlign, DesignDocument, DesignNode, GradientFill, LayoutAlign, LayoutMode, MotionPreset, NodeKind, Rect2, ShadowEffect, StrokeStyle,
    TextAlignMode, TextProps, VectorProps, trim_f,
};


fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c => out.push(c),
        }
    }
    out
}

fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else { break };
        let ent = &rest[1..end];
        match ent {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let code = ent
                    .strip_prefix("#x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()));
                match code.and_then(char::from_u32) {
                    Some(c) => out.push(c),
                    None => out.push_str(&rest[..=end]),
                }
            }
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn ident(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect()
}

fn js_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn roots_of(doc: &DesignDocument, node_id: Option<&str>) -> Vec<String> {
    match node_id {
        Some(id) if doc.node(id).is_some() => vec![id.to_string()],
        Some(_) => Vec::new(),
        None => doc.root_ids.iter().filter(|id| doc.node(id).is_some_and(|n| n.visible)).cloned().collect(),
    }
}

fn export_bounds(doc: &DesignDocument, node_id: Option<&str>, pad: f32) -> Rect2 {
    let r = match node_id.and_then(|id| doc.world_rect(id)) {
        Some(r) => r,
        None => {
            let mut b: Option<Rect2> = None;
            for id in roots_of(doc, None) {
                if let Some(r) = doc.world_rect(&id) {
                    b = Some(match b {
                        None => r,
                        Some(o) => {
                            let x = o.x.min(r.x);
                            let y = o.y.min(r.y);
                            Rect2 { x, y, w: o.right().max(r.right()) - x, h: o.bottom().max(r.bottom()) - y }
                        }
                    });
                }
            }
            b.unwrap_or(Rect2 { x: 0.0, y: 0.0, w: 800.0, h: 600.0 })
        }
    };
    r.expand(pad)
}

fn pascal(name: &str) -> String {
    let s: String = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect();
    if s.is_empty() || s.chars().next().is_some_and(|c| c.is_ascii_digit()) { format!("Design{s}") } else { s }
}


fn svg_paint(c: ColorHex) -> (String, f32) {
    (format!("#{:06X}", c.rgb & 0x00ff_ffff), c.a)
}

fn box_path(n: &DesignNode, by: f32) -> String {
    let (w, h) = ((n.w - by * 2.0).max(0.1), (n.h - by * 2.0).max(0.1));
    let r = n.corner_radii().map(|r| (r - by).max(0.0));
    if r.iter().all(|v| (v - r[0]).abs() < 0.01) {
        let at = if by > 0.0 { format!(" x=\"{0}\" y=\"{0}\"", trim_f(by)) } else { String::new() };
        return format!("<rect{at} width=\"{}\" height=\"{}\" rx=\"{}\"", trim_f(w), trim_f(h), trim_f(r[0]));
    }
    let (f, x1, y1) = (trim_f, by + w, by + h);
    let arc = |r: f32, x: f32, y: f32| if r > 0.0 { format!("A{0} {0} 0 0 1 {1} {2} ", f(r), f(x), f(y)) } else { String::new() };
    format!(
        "<path d=\"M{} {} H{} {}V{} {}H{} {}V{} {}Z\"",
        f(by + r[0]), f(by), f(x1 - r[1]), arc(r[1], x1, by + r[1]), f(y1 - r[2]), arc(r[2], x1 - r[2], y1), f(by + r[3]), arc(r[3], by, y1 - r[3]), f(by + r[0]), arc(r[0], by + r[0], by)
    )
}

fn clip_shape(n: &DesignNode) -> String {
    match n.kind {
        NodeKind::Ellipse => format!("<ellipse cx=\"{0}\" cy=\"{1}\" rx=\"{0}\" ry=\"{1}\"", trim_f(n.w * 0.5), trim_f(n.h * 0.5)),
        NodeKind::Vector => format!("<path clip-rule=\"evenodd\" d=\"{}\"", path_data(n, trim_f)),
        _ => box_path(n, 0.0),
    }
}

fn arrow_path(n: &DesignNode) -> Option<String> {
    let (from, to) = match (&n.vector, n.kind) {
        (_, NodeKind::Line) => ([0.0, n.h * 0.5], [n.w, n.h * 0.5]),
        (Some(v), NodeKind::Vector) if !v.closed => {
            let [.., a, b] = v.points[..] else { return None };
            (if n.more.smooth { super::extras::curve(&v.points, false).last().map_or(a, |c| c[1]) } else { a }, b)
        }
        _ => return None,
    };
    let h = super::extras::arrow_head(from, to, n.stroke.map_or(2.0, |s| s.width)).filter(|_| n.more.arrow)?;
    Some(format!("M{} {} L{} {} L{} {}", trim_f(h[0][0]), trim_f(h[0][1]), trim_f(h[1][0]), trim_f(h[1][1]), trim_f(h[2][0]), trim_f(h[2][1])))
}

pub fn svg_alone(n: &DesignNode, opacity: f32) -> (String, Rect2) {
    let mut doc = DesignDocument::empty("One");
    let mut one = n.clone();
    (one.x, one.y, one.parent, one.opacity, one.visible) = (0.0, 0.0, None, opacity, true);
    one.children.clear();
    let (sin, cos) = n.rotation.to_radians().sin_cos();
    let (w, h) = ((n.w * cos).abs() + (n.h * sin).abs(), (n.w * sin).abs() + (n.h * cos).abs());
    let room = 4.0 + n.blur * 1.6 + n.shadow.map_or(0.0, |s| s.blur * 1.6 + s.x.abs().max(s.y.abs())) + n.stroke.map_or(0.0, |s| s.width * 3.0);
    let seen = Rect2 { x: -w * 0.5 - room, y: -h * 0.5 - room, w: w + room * 2.0, h: h + room * 2.0 };
    let id = one.id.clone();
    doc.root_ids.push(id.clone());
    doc.nodes.push(one);
    let (mut defs, mut body) = (String::new(), String::new());
    svg_node(&doc, &id, false, &mut defs, &mut body, 0);
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\"><defs>{defs}</defs>{body}</svg>",
        trim_f(seen.x + n.w * 0.5), trim_f(seen.y + n.h * 0.5), trim_f(seen.w), trim_f(seen.h), trim_f(seen.w), trim_f(seen.h)
    );
    (svg, seen)
}

pub fn put_picture(svg: &str, src: &str, kind: &str, bytes: &[u8]) -> String {
    use base64::Engine as _;
    svg.replace(&format!("\"{}\"", esc(src)), &format!("\"data:image/{kind};base64,{}\"", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn svg_fill_attr(n: &DesignNode, defs: &mut String) -> String {
    if let Some(g) = n.gradient.filter(|_| n.more.radial) {
        let gid = format!("g-{}", ident(&n.id));
        let _ = writeln!(
            defs,
            "    <radialGradient id=\"{gid}\" cx=\"0.5\" cy=\"0.5\" r=\"0.7071\"><stop offset=\"0\" stop-color=\"{}\" stop-opacity=\"{}\"/><stop offset=\"1\" stop-color=\"{}\" stop-opacity=\"{}\"/></radialGradient>",
            svg_paint(g.from).0, trim_f(g.from.a), svg_paint(g.to).0, trim_f(g.to.a),
        );
        return format!(" fill=\"url(#{gid})\"");
    }
    if let Some(g) = n.gradient {
        let rad = g.angle.to_radians();
        let (s, c) = (rad.sin(), rad.cos());
        let gid = format!("g-{}", ident(&n.id));
        let _ = writeln!(
            defs,
            "    <linearGradient id=\"{gid}\" x1=\"{:.3}\" y1=\"{:.3}\" x2=\"{:.3}\" y2=\"{:.3}\"><stop offset=\"0\" stop-color=\"{}\" stop-opacity=\"{}\"/><stop offset=\"1\" stop-color=\"{}\" stop-opacity=\"{}\"/></linearGradient>",
            0.5 - s * 0.5,
            0.5 + c * 0.5,
            0.5 + s * 0.5,
            0.5 - c * 0.5,
            svg_paint(g.from).0,
            trim_f(g.from.a),
            svg_paint(g.to).0,
            trim_f(g.to.a),
        );
        return format!(" fill=\"url(#{gid})\"");
    }
    match n.fill {
        Some(c) => {
            let (hex, a) = svg_paint(c);
            if a < 0.995 { format!(" fill=\"{hex}\" fill-opacity=\"{}\"", trim_f(a)) } else { format!(" fill=\"{hex}\"") }
        }
        None => " fill=\"none\"".into(),
    }
}

fn svg_stroke_attr(stroke: Option<StrokeStyle>) -> String {
    match stroke {
        Some(s) => {
            let (hex, a) = svg_paint(s.color);
            let mut out = format!(" stroke=\"{hex}\" stroke-width=\"{}\"", trim_f(s.width));
            if a < 0.995 {
                let _ = write!(out, " stroke-opacity=\"{}\"", trim_f(a));
            }
            out
        }
        None => String::new(),
    }
}

fn svg_filter_attr(n: &DesignNode, defs: &mut String) -> String {
    if n.shadow.is_none() && n.blur <= 0.0 {
        return String::new();
    }
    let fid = format!("fx-{}", ident(&n.id));
    let mut body = String::new();
    let mut input = "SourceGraphic";
    if n.blur > 0.0 {
        let _ = write!(body, "<feGaussianBlur in=\"SourceGraphic\" stdDeviation=\"{}\" result=\"b\"/>", trim_f(n.blur * 0.5));
        input = "b";
    }
    if let Some(s) = n.shadow {
        let (hex, a) = svg_paint(s.color);
        let _ = write!(
            body,
            "<feDropShadow in=\"{input}\" dx=\"{}\" dy=\"{}\" stdDeviation=\"{}\" flood-color=\"{hex}\" flood-opacity=\"{}\"/>",
            trim_f(s.x),
            trim_f(s.y),
            trim_f(s.blur * 0.5),
            trim_f(a * s.opacity)
        );
    }
    let _ = writeln!(defs, "    <filter id=\"{fid}\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\" color-interpolation-filters=\"sRGB\">{body}</filter>");
    format!(" filter=\"url(#{fid})\"")
}

fn svg_kids(doc: &DesignDocument, ids: &[String], defs: &mut String, out: &mut String, depth: usize) {
    for (i, id) in ids.iter().enumerate() {
        if let Some(m) = doc.node(id).filter(|n| n.is_mask && n.visible) {
            let cid = format!("mask-{}", ident(id));
            let _ = writeln!(defs, "    <clipPath id=\"{cid}\">{} transform=\"translate({} {})\"/></clipPath>", clip_shape(m), trim_f(m.x), trim_f(m.y));
            let _ = writeln!(out, "<g clip-path=\"url(#{cid})\">");
            svg_kids(doc, &ids[i + 1..], defs, out, depth);
            out.push_str("</g>\n");
            return;
        }
        svg_node(doc, id, false, defs, out, depth);
    }
}

fn decoration(n: &DesignNode) -> Option<&'static str> {
    match (n.more.underline, n.more.strike) {
        (true, true) => Some("underline line-through"),
        (true, false) => Some("underline"),
        (false, true) => Some("line-through"),
        _ => None,
    }
}

fn svg_node(doc: &DesignDocument, id: &str, root: bool, defs: &mut String, out: &mut String, depth: usize) {
    if depth > 64 {
        return;
    }
    let Some(n) = doc.node(id) else { return };
    if !n.visible {
        return;
    }
    let pad = "  ".repeat(depth + 1);
    let (x, y) = if root { doc.world_rect(id).map(|r| (r.x, r.y)).unwrap_or((n.x, n.y)) } else { (n.x, n.y) };
    let mut tf = format!("translate({} {})", trim_f(x), trim_f(y));
    if n.rotation.abs() > 1e-3 {
        let _ = write!(tf, " rotate({} {} {})", trim_f(n.rotation), trim_f(n.w * 0.5), trim_f(n.h * 0.5));
    }
    let op = if (n.opacity - 1.0).abs() > 1e-3 { format!(" opacity=\"{}\"", trim_f(n.opacity)) } else { String::new() };
    let _ = writeln!(out, "{pad}<g id=\"{}\" data-name=\"{}\" transform=\"{tf}\"{op}>", esc(&n.id), esc(&n.name));
    let inner = format!("{pad}  ");
    let fill = svg_fill_attr(n, defs);
    let mut stroke = svg_stroke_attr(n.stroke);
    if n.more.dash > 0.0 && n.stroke.is_some() {
        let _ = write!(stroke, " stroke-dasharray=\"{0} {0}\"", trim_f(n.more.dash));
    }
    let inside = n.stroke.map_or(0.0, |s| s.width * 0.5);
    let filter = svg_filter_attr(n, defs);
    match n.kind {
        NodeKind::Frame | NodeKind::Rect => {
            let _ = writeln!(out, "{inner}{}{fill}{stroke}{filter}/>", box_path(n, inside));
        }
        NodeKind::Ellipse => {
            let _ = writeln!(
                out,
                "{inner}<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"{fill}{stroke}{filter}/>",
                trim_f(n.w * 0.5),
                trim_f(n.h * 0.5),
                trim_f(n.w * 0.5),
                trim_f(n.h * 0.5)
            );
        }
        NodeKind::Image => {
            if let Some(src) = n.image_src.as_ref().filter(|s| !s.starts_with(super::figclip::AWAY)) {
                let clip = if n.corner_radii().iter().any(|r| *r > 0.0) {
                    let cid = format!("img-{}", ident(&n.id));
                    let _ = writeln!(defs, "    <clipPath id=\"{cid}\">{}/></clipPath>", box_path(n, 0.0));
                    format!(" clip-path=\"url(#{cid})\"")
                } else {
                    String::new()
                };
                let fit = if n.more.contain { "meet" } else { "slice" };
                let turn = match (n.flip_x, n.flip_y) {
                    (false, false) => String::new(),
                    (x, y) => format!(" transform=\"translate({} {}) scale({} {})\"", if x { trim_f(n.w) } else { "0".into() }, if y { trim_f(n.h) } else { "0".into() }, if x { -1 } else { 1 }, if y { -1 } else { 1 }),
                };
                let _ = writeln!(out, "{inner}<g{clip}{filter}><image href=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"xMidYMid {fit}\"{turn}/></g>", esc(src), trim_f(n.w), trim_f(n.h));
                if n.stroke.is_some() {
                    let _ = writeln!(out, "{inner}{} fill=\"none\"{stroke}/>", box_path(n, inside));
                }
            } else {
                let _ = writeln!(out, "{inner}{}{fill}{stroke}{filter}/>", box_path(n, inside));
            }
        }
        NodeKind::Line => {
            let stroke = if n.stroke.is_some() { stroke } else { " stroke=\"#F2F2F2\" stroke-width=\"2\"".into() };
            let _ = writeln!(out, "{inner}<line x1=\"0\" y1=\"{h}\" x2=\"{}\" y2=\"{h}\"{stroke} stroke-linecap=\"round\"{filter}/>", trim_f(n.w), h = trim_f(n.h * 0.5));
            if let Some(d) = arrow_path(n) {
                let _ = writeln!(out, "{inner}<path d=\"{d}\" fill=\"none\"{} stroke-linecap=\"round\" stroke-linejoin=\"round\"/>", stroke.split(" stroke-dasharray").next().unwrap_or_default());
            }
        }
        NodeKind::Vector => {
            if let Some(vp) = n.vector.as_ref().filter(|v| !v.points.is_empty()) {
                let fill = if vp.closed { fill } else { " fill=\"none\"".into() };
                let rule = if n.more.breaks.is_empty() { "" } else { " fill-rule=\"evenodd\"" };
                let _ = writeln!(out, "{inner}<path d=\"{}\"{fill}{rule}{stroke} stroke-linecap=\"round\" stroke-linejoin=\"round\"{filter}/>", path_data(n, trim_f));
                if let Some(d) = arrow_path(n).filter(|_| n.stroke.is_some()) {
                    let _ = writeln!(out, "{inner}<path d=\"{d}\" fill=\"none\"{} stroke-linecap=\"round\" stroke-linejoin=\"round\"/>", svg_stroke_attr(n.stroke));
                }
            }
        }
        NodeKind::Text => {
            if let (Some(tp), Some(face)) = (&n.text, n.face()) {
                let (anchor, tx) = match tp.align {
                    TextAlignMode::Left => ("start", 0.0),
                    TextAlignMode::Center => ("middle", n.w * 0.5),
                    TextAlignMode::Right => ("end", n.w),
                };
                let mut spans = String::new();
                for (i, line) in super::craft::wrap(&n.words(), &face, Some(n.w)).iter().enumerate() {
                    let dy = if i == 0 { 0.0 } else { tp.font_size * tp.line_height };
                    let _ = write!(spans, "<tspan x=\"{}\" dy=\"{}\">{}</tspan>", trim_f(tx), trim_f(dy), esc(line));
                }
                let mut more = String::new();
                if n.more.tracking != 0.0 {
                    let _ = write!(more, " letter-spacing=\"{}\"", trim_f(tp.font_size * n.more.tracking / 100.0));
                }
                if let Some(line) = decoration(n) {
                    let _ = write!(more, " text-decoration=\"{line}\"");
                }
                let family = n.more.font.css();
                let _ = writeln!(
                    out,
                    "{inner}<text y=\"{}\" font-family=\"{family}\" font-size=\"{}\" font-weight=\"{}\" text-anchor=\"{anchor}\"{more}{fill}{filter}>{spans}</text>",
                    trim_f(face.baseline()),
                    trim_f(tp.font_size),
                    n.weight()
                );
            }
        }
    }
    if !n.children.is_empty() {
        let clip = n.kind == NodeKind::Frame && n.clip_content;
        let mut child_pad = depth + 1;
        if clip {
            let cid = format!("clip-{}", ident(&n.id));
            let _ = writeln!(defs, "    <clipPath id=\"{cid}\">{}/></clipPath>", box_path(n, 0.0));
            let _ = writeln!(out, "{inner}<g clip-path=\"url(#{cid})\">");
            child_pad += 1;
        }
        svg_kids(doc, &n.children, defs, out, child_pad);
        if clip {
            let _ = writeln!(out, "{inner}</g>");
        }
    }
    let _ = writeln!(out, "{pad}</g>");
}

pub fn to_svg_whole(doc: &DesignDocument, node_id: Option<&str>) -> String {
    with_pictures(to_svg(doc, node_id), doc)
}

pub fn with_pictures(mut text: String, doc: &DesignDocument) -> String {
    for src in doc.nodes.iter().filter_map(|n| n.image_src.as_deref()).filter(|s| std::path::Path::new(s).is_absolute()) {
        let name = format!("\"{}\"", esc(src));
        if !text.contains(&name) {
            continue;
        }
        let kind = match src.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => "jpeg",
            "webp" => "webp",
            "gif" => "gif",
            _ => "png",
        };
        if let Ok(b) = std::fs::read(src) {
            text = put_picture(&text, src, kind, &b);
        }
    }
    text
}

pub fn to_svg(doc: &DesignDocument, node_id: Option<&str>) -> String {
    svg_of(doc, node_id, if node_id.is_some() { 0.0 } else { 24.0 })
}

pub fn svg_with_room(doc: &DesignDocument, id: &str, room: f32) -> String {
    with_pictures(svg_of(doc, Some(id), room), doc)
}

pub fn svg_window(doc: &DesignDocument, id: &str, b: Rect2) -> String {
    with_pictures(svg_seen(doc, Some(id), b), doc)
}

fn svg_of(doc: &DesignDocument, node_id: Option<&str>, room: f32) -> String {
    svg_seen(doc, node_id, export_bounds(doc, node_id, room))
}

fn svg_seen(doc: &DesignDocument, node_id: Option<&str>, b: Rect2) -> String {
    let mut defs = String::new();
    let mut body = String::new();
    match node_id {
        Some(_) => roots_of(doc, node_id).iter().for_each(|id| svg_node(doc, id, true, &mut defs, &mut body, 0)),
        None => svg_kids(doc, &roots_of(doc, None), &mut defs, &mut body, 0),
    }
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\">\n",
        trim_f(b.x),
        trim_f(b.y),
        trim_f(b.w),
        trim_f(b.h),
        trim_f(b.w),
        trim_f(b.h)
    );
    if !defs.is_empty() {
        out.push_str("  <defs>\n");
        out.push_str(&defs);
        out.push_str("  </defs>\n");
    }
    out.push_str(&body);
    out.push_str("</svg>\n");
    out
}


fn color_attr(c: Option<ColorHex>) -> String {
    c.map(ColorHex::to_hex).unwrap_or_else(|| "none".into())
}

fn node_attrs(n: &DesignNode) -> Vec<(&'static str, String)> {
    let mut a: Vec<(&'static str, String)> = vec![
        ("id", n.id.clone()),
        ("name", n.name.clone()),
        ("x", trim_f(n.x)),
        ("y", trim_f(n.y)),
        ("w", trim_f(n.w)),
        ("h", trim_f(n.h)),
        ("fill", color_attr(n.fill)),
        ("radius", trim_f(n.radius)),
    ];
    match n.stroke {
        Some(s) => {
            a.push(("stroke", s.color.to_hex()));
            a.push(("stroke-width", trim_f(s.width)));
        }
        None => a.push(("stroke", "none".into())),
    }
    if (n.opacity - 1.0).abs() > 1e-4 {
        a.push(("opacity", trim_f(n.opacity)));
    }
    if !n.visible {
        a.push(("visible", "false".into()));
    }
    if n.locked {
        a.push(("locked", "true".into()));
    }
    if n.rotation.abs() > 1e-4 {
        a.push(("rotation", trim_f(n.rotation)));
    }
    if !n.clip_content {
        a.push(("clip", "false".into()));
    }
    if n.kind == NodeKind::Frame {
        let mode = match n.layout.mode {
            LayoutMode::Free => "free",
            LayoutMode::Horizontal => "horizontal",
            LayoutMode::Vertical => "vertical",
        };
        a.push(("layout", mode.into()));
        a.push(("gap", trim_f(n.layout.gap)));
        a.push(("pad-x", trim_f(n.layout.padding_x)));
        a.push(("pad-y", trim_f(n.layout.padding_y)));
        if n.layout.hug {
            a.push(("hug", "true".into()));
        }
        if n.layout.cross != CrossAlign::Start {
            a.push(("cross", n.layout.cross.key().into()));
        }
        if !n.layout.clip_content {
            a.push(("layout-clip", "false".into()));
        }
    }
    if n.padding.iter().any(|p| *p != 0.0) {
        a.push(("padding", n.padding.iter().map(|p| trim_f(*p)).collect::<Vec<_>>().join(" ")));
    }
    if n.align != LayoutAlign::Start {
        a.push(("align", n.align.key().into()));
    }
    if let Some(g) = n.gradient {
        a.push(("gradient", format!("{} {} {}", trim_f(g.angle), g.from.to_hex(), g.to.to_hex())));
    }
    if let Some(s) = n.shadow {
        a.push(("shadow", format!("{} {} {} {} {}", trim_f(s.x), trim_f(s.y), trim_f(s.blur), s.color.to_hex(), trim_f(s.opacity))));
    }
    if n.blur > 0.0 {
        a.push(("blur", trim_f(n.blur)));
    }
    let m = n.motion;
    let d = super::model::MotionSpec::default();
    if m.preset != MotionPreset::None {
        a.push(("motion", m.preset.key().into()));
    }
    if m.duration_ms != d.duration_ms {
        a.push(("motion-duration", m.duration_ms.to_string()));
    }
    if m.delay_ms > 0 {
        a.push(("motion-delay", m.delay_ms.to_string()));
    }
    if m.stiffness != d.stiffness {
        a.push(("motion-stiffness", trim_f(m.stiffness)));
    }
    if m.damping != d.damping {
        a.push(("motion-damping", trim_f(m.damping)));
    }
    if m.hover_scale != d.hover_scale {
        a.push(("hover-scale", trim_f(m.hover_scale)));
    }
    if m.hover_y != d.hover_y {
        a.push(("hover-y", trim_f(m.hover_y)));
    }
    if let Some(t) = &n.text {
        a.push(("content", t.content.clone()));
        a.push(("font-size", trim_f(t.font_size)));
        a.push(("font-weight", t.font_weight.to_string()));
        a.push(("line-height", trim_f(t.line_height)));
        a.push((
            "text-align",
            match t.align {
                TextAlignMode::Left => "left",
                TextAlignMode::Center => "center",
                TextAlignMode::Right => "right",
            }
            .into(),
        ));
    }
    if let Some(v) = &n.vector {
        a.push(("points", v.points.iter().map(|p| format!("{},{}", trim_f(p[0]), trim_f(p[1]))).collect::<Vec<_>>().join(" ")));
        if v.closed {
            a.push(("closed", "true".into()));
        }
    }
    if let Some(src) = &n.image_src {
        a.push(("src", src.clone()));
    }
    if n.is_component {
        a.push(("component", "true".into()));
    }
    if n.is_mask {
        a.push(("mask", "true".into()));
    }
    if n.flip_x || n.flip_y {
        a.push(("flip", format!("{}{}", if n.flip_x { "x" } else { "" }, if n.flip_y { "y" } else { "" })));
    }
    if !n.more.is_plain() {
        a.push(("more", serde_json::to_string(&n.more).unwrap_or_default()));
    }
    a
}

fn xml_node(doc: &DesignDocument, id: &str, depth: usize, out: &mut String) {
    let Some(n) = doc.node(id) else { return };
    if depth > 64 {
        return;
    }
    let pad = "  ".repeat(depth + 1);
    let tag = n.kind.tag();
    let mut open = format!("{pad}<{tag}");
    for (k, v) in node_attrs(n) {
        let _ = write!(open, " {k}=\"{}\"", esc(&v));
    }
    let kids: Vec<&String> = n.children.iter().filter(|c| doc.node(c).is_some()).collect();
    if kids.is_empty() {
        let _ = writeln!(out, "{open}/>");
    } else {
        let _ = writeln!(out, "{open}>");
        for c in kids {
            xml_node(doc, c, depth + 1, out);
        }
        let _ = writeln!(out, "{pad}</{tag}>");
    }
}

pub fn to_xml(doc: &DesignDocument, node_id: Option<&str>) -> String {
    let mut out = format!("<design name=\"{}\" version=\"1\">\n", esc(&doc.name));
    for id in roots_of(doc, node_id).into_iter().chain(match node_id {
        None => doc.root_ids.iter().filter(|i| doc.node(i).is_some_and(|n| !n.visible)).cloned().collect(),
        Some(_) => Vec::new(),
    }) {
        xml_node(doc, &id, 0, &mut out);
    }
    out.push_str("</design>\n");
    out
}

#[derive(Debug, Default)]
struct XmlEl {
    tag: String,
    attrs: Vec<(String, String)>,
    children: Vec<XmlEl>,
}

impl XmlEl {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }
}

fn parse_xml(src: &str) -> Result<XmlEl, String> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut stack: Vec<XmlEl> = Vec::new();
    let mut root: Option<XmlEl> = None;
    let skip_to = |i: usize, pat: &str| -> Result<usize, String> { src[i..].find(pat).map(|p| i + p + pat.len()).ok_or_else(|| format!("unterminated `{pat}`")) };
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        if src[i..].starts_with("<?") {
            i = skip_to(i, "?>")?;
        } else if src[i..].starts_with("<!--") {
            i = skip_to(i, "-->")?;
        } else if src[i..].starts_with("<!") {
            i = skip_to(i, ">")?;
        } else if src[i..].starts_with("</") {
            let end = skip_to(i, ">")?;
            let tag = src[i + 2..end - 1].trim();
            let el = stack.pop().ok_or("unexpected closing tag")?;
            if el.tag != tag {
                return Err(format!("mismatched tag: <{}> closed by </{tag}>", el.tag));
            }
            match stack.last_mut() {
                Some(p) => p.children.push(el),
                None => root = Some(el),
            }
            i = end;
        } else {
            i += 1;
            let start = i;
            while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
                i += 1;
            }
            let mut el = XmlEl { tag: src[start..i].to_string(), ..Default::default() };
            let mut self_close = false;
            loop {
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i >= b.len() {
                    return Err("unterminated tag".into());
                }
                if b[i] == b'>' {
                    i += 1;
                    break;
                }
                if b[i] == b'/' {
                    self_close = true;
                    i += 1;
                    continue;
                }
                let ns = i;
                while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                let name = src[ns..i].to_string();
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i >= b.len() || b[i] != b'=' {
                    return Err(format!("attribute `{name}` needs a value"));
                }
                i += 1;
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1;
                }
                let q = *b.get(i).ok_or("unterminated attribute")?;
                if q != b'"' && q != b'\'' {
                    return Err(format!("attribute `{name}` must be quoted"));
                }
                let vs = i + 1;
                let ve = src[vs..].find(q as char).map(|p| vs + p).ok_or("unterminated attribute value")?;
                el.attrs.push((name, unesc(&src[vs..ve])));
                i = ve + 1;
            }
            if self_close {
                match stack.last_mut() {
                    Some(p) => p.children.push(el),
                    None => root = Some(el),
                }
            } else {
                stack.push(el);
            }
        }
    }
    if !stack.is_empty() {
        return Err(format!("unclosed tag <{}>", stack.last().map(|e| e.tag.as_str()).unwrap_or("")));
    }
    root.ok_or_else(|| "empty XML".into())
}

fn num(el: &XmlEl, k: &str) -> Option<f32> {
    el.attr(k).and_then(|v| v.trim().parse().ok())
}

fn color(v: &str) -> Option<Option<ColorHex>> {
    if v == "none" { Some(None) } else { ColorHex::parse(v).map(Some) }
}

fn build_node(doc: &mut DesignDocument, el: &XmlEl, parent: Option<&str>, depth: usize) -> Result<(), String> {
    if depth > 64 {
        return Err("design nested too deeply".into());
    }
    let kind = NodeKind::from_tag(&el.tag).ok_or_else(|| format!("unknown element <{}>", el.tag))?;
    let id = el.attr("id").filter(|s| !s.is_empty() && doc.node(s).is_none()).map(str::to_string).unwrap_or_else(|| {
        let id = format!("{}-{}", kind.tag(), doc.next_id);
        doc.next_id += 1;
        id
    });
    let mut n = DesignNode::new(id.clone(), el.attr("name").unwrap_or(kind.label()).to_string(), kind, num(el, "x").unwrap_or(0.0), num(el, "y").unwrap_or(0.0), num(el, "w").unwrap_or(100.0), num(el, "h").unwrap_or(100.0));
    n.parent = parent.map(str::to_string);
    if let Some(c) = el.attr("fill").and_then(color) {
        n.fill = c;
    }
    if let Some(r) = num(el, "radius") {
        n.radius = r;
    }
    match el.attr("stroke").and_then(color) {
        Some(Some(c)) => n.stroke = Some(StrokeStyle { color: c, width: num(el, "stroke-width").unwrap_or(1.0) }),
        Some(None) => n.stroke = None,
        None => {}
    }
    if let Some(v) = num(el, "opacity") {
        n.opacity = v.clamp(0.0, 1.0);
    }
    n.visible = el.attr("visible") != Some("false");
    n.locked = el.attr("locked") == Some("true");
    n.rotation = num(el, "rotation").unwrap_or(0.0);
    n.clip_content = el.attr("clip") != Some("false");
    n.layout.mode = match el.attr("layout") {
        Some("horizontal") => LayoutMode::Horizontal,
        Some("vertical") => LayoutMode::Vertical,
        _ => LayoutMode::Free,
    };
    if let Some(v) = num(el, "gap") {
        n.layout.gap = v;
    }
    if let Some(v) = num(el, "pad-x") {
        n.layout.padding_x = v;
    }
    if let Some(v) = num(el, "pad-y") {
        n.layout.padding_y = v;
    }
    n.layout.hug = el.attr("hug") == Some("true");
    n.layout.cross = el.attr("cross").and_then(CrossAlign::parse).unwrap_or_default();
    n.layout.clip_content = el.attr("layout-clip") != Some("false");
    if let Some(p) = el.attr("padding") {
        let v: Vec<f32> = p.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() == 4 {
            n.padding = [v[0], v[1], v[2], v[3]];
        }
    }
    if let Some(a) = el.attr("align").and_then(LayoutAlign::parse) {
        n.align = a;
    }
    if let Some(g) = el.attr("gradient") {
        let p: Vec<&str> = g.split_whitespace().collect();
        if let [a, f, t] = p[..]
            && let (Ok(angle), Some(from), Some(to)) = (a.parse::<f32>(), ColorHex::parse(f), ColorHex::parse(t))
        {
            n.gradient = Some(GradientFill { angle, from, to });
        }
    }
    if let Some(s) = el.attr("shadow") {
        let p: Vec<&str> = s.split_whitespace().collect();
        if let [x, y, b, c, o] = p[..]
            && let (Ok(x), Ok(y), Ok(blur), Some(col), Ok(opacity)) = (x.parse(), y.parse(), b.parse(), ColorHex::parse(c), o.parse())
        {
            n.shadow = Some(ShadowEffect { x, y, blur, color: col, opacity, spread: 0.0, inset: false });
        }
    }
    n.blur = num(el, "blur").unwrap_or(0.0);
    if let Some(p) = el.attr("motion").and_then(MotionPreset::parse) {
        n.motion.preset = p;
    }
    if let Some(v) = num(el, "motion-duration") {
        n.motion.duration_ms = v as u32;
    }
    if let Some(v) = num(el, "motion-delay") {
        n.motion.delay_ms = v.max(0.0) as u32;
    }
    if let Some(v) = num(el, "motion-stiffness") {
        n.motion.stiffness = v;
    }
    if let Some(v) = num(el, "motion-damping") {
        n.motion.damping = v;
    }
    if let Some(v) = num(el, "hover-scale") {
        n.motion.hover_scale = v;
    }
    if let Some(v) = num(el, "hover-y") {
        n.motion.hover_y = v;
    }
    if kind == NodeKind::Text {
        let mut t = n.text.take().unwrap_or_else(TextProps::default);
        if let Some(c) = el.attr("content") {
            t.content = c.to_string();
        }
        if let Some(v) = num(el, "font-size") {
            t.font_size = v;
        }
        if let Some(v) = num(el, "font-weight") {
            t.font_weight = v as u16;
        }
        if let Some(v) = num(el, "line-height") {
            t.line_height = v;
        }
        t.align = match el.attr("text-align") {
            Some("center") => TextAlignMode::Center,
            Some("right") => TextAlignMode::Right,
            _ => TextAlignMode::Left,
        };
        n.text = Some(t);
    }
    if kind == NodeKind::Vector {
        let points = el
            .attr("points")
            .map(|p| {
                p.split_whitespace()
                    .filter_map(|pair| {
                        let (a, b) = pair.split_once(',')?;
                        Some([a.parse().ok()?, b.parse().ok()?])
                    })
                    .collect()
            })
            .unwrap_or_default();
        n.vector = Some(VectorProps { points, closed: el.attr("closed") == Some("true") });
    }
    n.image_src = el.attr("src").map(str::to_string);
    n.is_component = el.attr("component") == Some("true");
    n.is_mask = el.attr("mask") == Some("true");
    let flip = el.attr("flip").unwrap_or_default();
    (n.flip_x, n.flip_y) = (flip.contains('x'), flip.contains('y'));
    if let Some(more) = el.attr("more").and_then(|m| serde_json::from_str(m).ok()) {
        n.more = more;
    }
    doc.nodes.push(n);
    match parent {
        Some(p) => {
            if let Some(pn) = doc.node_mut(p) {
                pn.children.push(id.clone());
            }
        }
        None => doc.root_ids.push(id.clone()),
    }
    for c in &el.children {
        build_node(doc, c, Some(&id), depth + 1)?;
    }
    Ok(())
}

pub fn from_xml(xml: &str) -> Result<DesignDocument, String> {
    let root = parse_xml(xml)?;
    let mut doc = DesignDocument::empty(root.attr("name").unwrap_or("Imported Design").to_string());
    doc.id = DesignDocument::fresh_id();
    let top: Vec<&XmlEl> = if root.tag == "design" { root.children.iter().collect() } else { vec![&root] };
    for el in top {
        build_node(&mut doc, el, None, 0)?;
    }
    let max = doc.nodes.iter().filter_map(|n| n.id.rsplit('-').next()?.parse::<u64>().ok()).max().unwrap_or(0);
    doc.next_id = (max + 1).max(doc.nodes.len() as u64 + 1);
    if let Some(p) = doc.pages.get_mut(0) {
        p.next_id = doc.next_id;
    }
    Ok(doc)
}


#[derive(Clone, Copy, PartialEq, Eq)]
enum Flavor {
    Html,
    Tsx,
}

#[derive(Clone, Copy)]
struct Ctx {
    plain_root: bool,
    in_flow: bool,
    offset: Option<(f32, f32)>,
}

fn decls(n: &DesignNode, cx: Ctx) -> Vec<(&'static str, String)> {
    let px = |v: f32| format!("{}px", trim_f(v));
    let mut d: Vec<(&'static str, String)> = Vec::new();
    let relative = cx.plain_root || cx.in_flow;
    d.push(("position", if relative { "relative" } else { "absolute" }.into()));
    if cx.in_flow && n.more.grow {
        d.push(("flex", "1 1 0".into()));
    } else if cx.in_flow {
        d.push(("flex-shrink", "0".into()));
    }
    if !relative {
        let (x, y) = cx.offset.unwrap_or((n.x, n.y));
        d.push(("left", px(x)));
        d.push(("top", px(if n.kind == NodeKind::Line { y } else { y })));
    }
    d.push(("width", px(n.w)));
    d.push(("height", if n.kind == NodeKind::Line { px(n.stroke.map(|s| s.width).unwrap_or(2.0)) } else { px(n.h) }));
    if n.kind == NodeKind::Text {
        if let Some(t) = &n.text {
            if let Some(c) = n.fill {
                d.push(("color", c.css(1.0)));
            }
            d.push(("font-size", px(t.font_size)));
            d.push(("font-weight", n.weight().to_string()));
            d.push(("line-height", trim_f(t.line_height)));
            d.push((
                "text-align",
                match t.align {
                    TextAlignMode::Left => "left",
                    TextAlignMode::Center => "center",
                    TextAlignMode::Right => "right",
                }
                .into(),
            ));
            d.push(("white-space", "pre-wrap".into()));
            if n.more.font != Default::default() {
                d.push(("font-family", n.more.font.css().into()));
            }
            if n.more.tracking != 0.0 {
                d.push(("letter-spacing", format!("{}em", trim_f(n.more.tracking / 100.0))));
            }
            if n.more.uppercase {
                d.push(("text-transform", "uppercase".into()));
            }
            if let Some(line) = decoration(n) {
                d.push(("text-decoration", line.into()));
            }
        }
    } else if n.kind == NodeKind::Line {
        let c = n.stroke.map(|s| s.color).unwrap_or(ColorHex::rgb(0xF2F2F2));
        d.push(("background", c.css(1.0)));
        d.push(("border-radius", "9999px".into()));
    } else if n.kind != NodeKind::Vector {
        if let Some(g) = n.gradient {
            d.push(("background", if n.more.radial { format!("radial-gradient(farthest-corner,{},{})", g.from.css(1.0), g.to.css(1.0)) } else { g.css() }));
        } else if let Some(c) = n.fill {
            d.push(("background", c.css(1.0)));
        }
    }
    if n.kind == NodeKind::Ellipse {
        d.push(("border-radius", "9999px".into()));
    } else if !matches!(n.kind, NodeKind::Line | NodeKind::Vector | NodeKind::Text) {
        let r = n.corner_radii();
        if n.more.corners.is_some() && r.iter().any(|v| *v != r[0]) {
            d.push(("border-radius", r.map(px).join(" ")));
        } else if r[0] > 0.0 {
            d.push(("border-radius", px(r[0])));
        }
    }
    if n.kind == NodeKind::Image {
        d.push(("object-fit", if n.more.contain { "contain" } else { "cover" }.into()));
        if n.flip_x || n.flip_y {
            d.push(("scale", format!("{} {}", if n.flip_x { -1 } else { 1 }, if n.flip_y { -1 } else { 1 })));
        }
    }
    if n.kind == NodeKind::Vector {
        d.push(("overflow", "visible".into()));
    }
    if let Some(s) = n.stroke.filter(|_| matches!(n.kind, NodeKind::Frame | NodeKind::Rect | NodeKind::Ellipse | NodeKind::Image)) {
        d.push(("box-sizing", "border-box".into()));
        d.push(("border-width", px(s.width)));
        d.push(("border-style", if n.more.dash > 0.0 { "dashed" } else { "solid" }.into()));
        d.push(("border-color", s.color.css(1.0)));
    }
    if let Some(s) = n.shadow {
        d.push(("box-shadow", s.css()));
    }
    if n.blur > 0.0 {
        d.push(("filter", format!("blur({})", px(n.blur * 0.5))));
    }
    if n.rotation.abs() > 1e-3 {
        d.push(("transform", format!("rotate({}deg)", trim_f(n.rotation))));
    }
    if (n.opacity - 1.0).abs() > 1e-3 {
        d.push(("opacity", trim_f(n.opacity)));
    }
    if n.kind == NodeKind::Frame {
        if n.clip_content && !n.children.is_empty() {
            d.push(("overflow", "hidden".into()));
        }
        if n.layout.mode != LayoutMode::Free {
            let p = n.effective_padding();
            d.push(("display", "flex".into()));
            d.push(("flex-direction", if n.layout.mode == LayoutMode::Horizontal { "row" } else { "column" }.into()));
            d.push(("gap", px(n.layout.gap)));
            d.push(("padding", p.iter().map(|v| px(*v)).collect::<Vec<_>>().join(" ")));
            d.push(("justify-content", n.align.css_justify().into()));
            d.push(("align-items", n.layout.cross.css().into()));
            if n.more.wrap {
                d.push(("flex-wrap", "wrap".into()));
            }
        }
    }
    d
}

fn tw_val(v: &str) -> String {
    v.replace(' ', "_")
}

fn tailwind(decls: &[(&'static str, String)], drop_rotate: bool) -> String {
    let mut c: Vec<String> = Vec::new();
    for (k, v) in decls {
        let class = match (*k, v.as_str()) {
            ("position", v) => v.to_string(),
            ("flex-shrink", _) => "shrink-0".into(),
            ("left", v) => format!("left-[{v}]"),
            ("top", v) => format!("top-[{v}]"),
            ("width", v) => format!("w-[{v}]"),
            ("height", v) => format!("h-[{v}]"),
            ("color", v) => format!("text-[{v}]"),
            ("font-size", v) => format!("text-[{v}]"),
            ("font-weight", v) => format!("font-[{v}]"),
            ("line-height", v) => format!("leading-[{v}]"),
            ("text-align", v) => format!("text-{v}"),
            ("white-space", "pre-wrap") => "whitespace-pre-wrap".into(),
            ("background", v) => format!("bg-[{}]", tw_val(v)),
            ("border-radius", "9999px") => "rounded-full".into(),
            ("border-radius", v) => format!("rounded-[{}]", tw_val(v)),
            ("box-sizing", _) => "box-border".into(),
            ("border-width", v) => format!("border-[{v}]"),
            ("border-style", v) => format!("border-{v}"),
            ("flex", _) => "flex-1".into(),
            ("flex-wrap", _) => "flex-wrap".into(),
            ("object-fit", v) => format!("object-{v}"),
            ("text-transform", v) => v.into(),
            ("border-color", v) => format!("border-[{}]", tw_val(v)),
            ("box-shadow", v) => format!("shadow-[{}]", tw_val(v)),
            ("filter", v) => v.replacen('(', "-[", 1).replacen(')', "]", 1),
            ("transform", v) => {
                if drop_rotate {
                    continue;
                }
                format!("rotate-[{}]", v.trim_start_matches("rotate(").trim_end_matches(')'))
            }
            ("opacity", v) => format!("opacity-[{v}]"),
            ("overflow", "hidden") => "overflow-hidden".into(),
            ("display", "flex") => "flex".into(),
            ("flex-direction", "row") => "flex-row".into(),
            ("flex-direction", "column") => "flex-col".into(),
            ("gap", v) => format!("gap-[{v}]"),
            ("padding", v) => format!("p-[{}]", tw_val(v)),
            ("justify-content", "flex-start") => "justify-start".into(),
            ("justify-content", "center") => "justify-center".into(),
            ("justify-content", "flex-end") => "justify-end".into(),
            ("justify-content", "space-between") => "justify-between".into(),
            ("align-items", "flex-start") => "items-start".into(),
            (k, v) => format!("[{k}:{}]", tw_val(v)),
        };
        c.push(class);
    }
    c.join(" ")
}

fn motion_props(n: &DesignNode) -> Option<(String, String, Option<String>, String)> {
    let m = n.motion;
    let (hs, hy) = m.effective_hover();
    let hover = ((hs - 1.0).abs() > 1e-4 || hy.abs() > 1e-4).then(|| {
        let mut parts = Vec::new();
        if (hs - 1.0).abs() > 1e-4 {
            parts.push(format!("scale: {}", trim_f(hs)));
        }
        if hy.abs() > 1e-4 {
            parts.push(format!("y: {}", trim_f(hy)));
        }
        format!("{{ {} }}", parts.join(", "))
    });
    let dur = trim_f(m.duration_ms as f32 / 1000.0);
    let spring = format!("{{ type: \"spring\", stiffness: {}, damping: {} }}", trim_f(m.stiffness), trim_f(m.damping));
    match m.preset {
        MotionPreset::None => hover.map(|h| ("false".to_string(), "{ }".to_string(), Some(h), spring)),
        MotionPreset::HoverLift => Some(("false".into(), "{ }".into(), hover, spring)),
        p => {
            let (from, far) = (p.start(), p.middle());
            let pose = from.or(far)?;
            let (mut a, mut b) = (vec![], vec![]);
            for (key, v, rest) in [("opacity", pose.opacity, 1.0), ("x", pose.x, 0.0), ("y", pose.y, 0.0), ("scale", pose.scale, 1.0)] {
                if (v - rest).abs() > 1e-4 {
                    a.push(format!("{key}: {}", trim_f(v)));
                    b.push(if far.is_some() { format!("{key}: [{0}, {1}, {0}]", trim_f(rest), trim_f(v)) } else { format!("{key}: {}", trim_f(rest)) });
                }
            }
            let wait = if m.delay_ms > 0 { format!(", delay: {}", trim_f(m.delay_ms as f32 / 1000.0)) } else { String::new() };
            let how = match () {
                _ if far.is_some() => format!("{{ duration: {}, ease: \"easeInOut\", repeat: Infinity{wait} }}", trim_f(m.duration_ms as f32 / 250.0)),
                _ if p.springs() => spring.replace(" }", &format!("{wait} }}")),
                _ if p == MotionPreset::FadeIn => format!("{{ duration: {dur}{wait} }}"),
                _ => format!("{{ duration: {dur}, ease: \"easeOut\"{wait} }}"),
            };
            Some((if far.is_some() { "false".into() } else { format!("{{ {} }}", a.join(", ")) }, format!("{{ {} }}", b.join(", ")), hover, how))
        }
    }
}

struct Emit<'a> {
    doc: &'a DesignDocument,
    flavor: Flavor,
    out: String,
    css: String,
    uses_motion: bool,
    linked: bool,
}

impl Emit<'_> {
    fn node(&mut self, id: &str, cx: Ctx, depth: usize) {
        if depth > 64 {
            return;
        }
        let Some(n) = self.doc.node(id) else { return };
        if !n.visible {
            return;
        }
        let as_path;
        let n = if n.kind == NodeKind::Line && (n.more.dash > 0.0 || n.more.arrow) {
            let mut v = n.clone();
            v.kind = NodeKind::Vector;
            v.fill = None;
            v.stroke = Some(n.stroke.unwrap_or(StrokeStyle { color: ColorHex::rgb(0xF2F2F2), width: 2.0 }));
            v.vector = Some(VectorProps { points: vec![[0.0, n.h * 0.5], [n.w, n.h * 0.5]], closed: false });
            as_path = v;
            &as_path
        } else {
            n
        };
        let link = n.more.link.as_ref().filter(|_| !self.linked).map(|l| if self.doc.node(l).is_some() { format!("#n-{}", ident(l)) } else { l.clone() });
        let was_linked = self.linked;
        self.linked |= link.is_some();
        self.element(n, cx, depth, link);
        self.linked = was_linked;
    }

    fn element(&mut self, n: &DesignNode, cx: Ctx, depth: usize, link: Option<String>) {
        let pad = "  ".repeat(depth + 2);
        let mut ds = decls(n, cx);
        if n.children.iter().any(|c| self.doc.node(c).is_some_and(|c| c.more.fixed)) {
            ds.iter_mut().filter(|(k, _)| *k == "overflow").for_each(|(_, v)| *v = "clip".into());
        }
        let motion = if self.flavor == Flavor::Tsx { motion_props(n) } else { None };
        let tag = match n.kind {
            NodeKind::Text => "p",
            NodeKind::Image => "img",
            NodeKind::Vector => "svg",
            _ => "div",
        };
        let href = link.map(|l| format!(" href=\"{}\"{}", esc(&l), if l.starts_with("http") { " target=\"_blank\" rel=\"noreferrer\"" } else { "" }));
        let (tag, around) = match &href {
            Some(_) if matches!(tag, "p" | "div") => ("a", false),
            Some(_) => (tag, true),
            None => (tag, false),
        };
        let class_attr = match self.flavor {
            Flavor::Html => {
                let cls = format!("n-{}", ident(&n.id));
                let body: String = ds.iter().map(|(k, v)| format!("  {k}: {v};\n")).collect();
                let _ = write!(self.css, ".{cls} {{\n{body}{}}}\n", css_motion(n));
                let (hs, hy) = n.motion.effective_hover();
                if (hs - 1.0).abs() > 1e-4 || hy.abs() > 1e-4 {
                    let _ = write!(self.css, ".{cls}:hover {{\n  scale: {};\n  translate: 0 {}px;\n}}\n", trim_f(hs), trim_f(hy));
                }
                format!("class=\"{cls}\"")
            }
            Flavor::Tsx => format!("className=\"{}\"", tailwind(&ds, motion.is_some() && n.rotation.abs() > 1e-3)),
        };
        let mut attrs = class_attr;
        if self.flavor == Flavor::Html {
            let _ = write!(attrs, " data-name=\"{}\"", esc(&n.name));
        }
        if self.doc.nodes.iter().any(|m| m.more.link.as_deref() == Some(n.id.as_str())) {
            let _ = write!(attrs, " id=\"n-{}\"", ident(&n.id));
        }
        if let Some(h) = &href {
            if around {
                let style = if self.flavor == Flavor::Html { "style=\"display:contents\"" } else { "className=\"contents\"" };
                let _ = writeln!(self.out, "{pad}<a{h} {style}>");
            } else {
                attrs.push_str(h);
            }
        }
        let mut el_tag = tag.to_string();
        if let Some((init, anim, hover, trans)) = &motion {
            self.uses_motion = true;
            el_tag = format!("motion.{tag}");
            let _ = write!(attrs, " initial={{{init}}}");
            if anim != "{ }" {
                let _ = write!(attrs, " animate={{{anim}}}");
            }
            if let Some(h) = hover {
                let _ = write!(attrs, " whileHover={{{h}}}");
            }
            let _ = write!(attrs, " transition={{{trans}}}");
            if n.rotation.abs() > 1e-3 {
                let _ = write!(attrs, " style={{{{ rotate: {} }}}}", trim_f(n.rotation));
            }
        }
        let flow_children = n.kind == NodeKind::Frame && n.layout.mode != LayoutMode::Free;
        match n.kind {
            NodeKind::Image => {
                let src = n.image_src.clone().unwrap_or_default();
                let alt = esc(&n.name);
                match self.flavor {
                    Flavor::Html => {
                        let _ = writeln!(self.out, "{pad}<img {attrs} src=\"{}\" alt=\"{alt}\">", esc(&src));
                    }
                    Flavor::Tsx => {
                        let _ = writeln!(self.out, "{pad}<{el_tag} {attrs} src={} alt=\"{alt}\" />", js_str(&src));
                    }
                }
            }
            NodeKind::Vector => {
                let closed = n.vector.as_ref().is_some_and(|v| v.closed);
                let mut defs = String::new();
                let fill = match (closed, n.gradient) {
                    (false, _) => "none".into(),
                    (_, Some(_)) => {
                        svg_fill_attr(n, &mut defs);
                        format!("url(#g-{})", ident(&n.id))
                    }
                    _ => n.fill.map(|c| c.css(1.0)).unwrap_or_else(|| "none".into()),
                };
                let (sc, sw) = n.stroke.map(|s| (s.color.css(1.0), trim_f(s.width))).unwrap_or_else(|| ("none".into(), "0".into()));
                let (linecap, linejoin) = match self.flavor {
                    Flavor::Html => ("stroke-linecap", "stroke-linejoin"),
                    Flavor::Tsx => ("strokeLinecap", "strokeLinejoin"),
                };
                let (sw_attr, _) = match self.flavor {
                    Flavor::Html => ("stroke-width", ()),
                    Flavor::Tsx => ("strokeWidth", ()),
                };
                let (rule, dashes) = if self.flavor == Flavor::Html { ("fill-rule", "stroke-dasharray") } else { ("fillRule", "strokeDasharray") };
                let pen = format!("stroke=\"{sc}\" {sw_attr}=\"{sw}\" {linecap}=\"round\" {linejoin}=\"round\"");
                let mut extra = if n.more.breaks.is_empty() { String::new() } else { format!(" {rule}=\"evenodd\"") };
                if n.more.dash > 0.0 {
                    let _ = write!(extra, " {dashes}=\"{0} {0}\"", trim_f(n.more.dash));
                }
                if self.flavor == Flavor::Tsx {
                    defs = defs.replace("stop-color", "stopColor").replace("stop-opacity", "stopOpacity");
                }
                let defs = if defs.is_empty() { defs } else { format!("<defs>{}</defs>", defs.trim()) };
                let head = arrow_path(n).filter(|_| n.stroke.is_some()).map(|d| format!("<path d=\"{d}\" {pen} />")).unwrap_or_default();
                let _ = writeln!(
                    self.out,
                    "{pad}<{el_tag} {attrs} viewBox=\"0 0 {} {}\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">{defs}<path d=\"{}\" fill=\"{fill}\" {pen}{extra} />{head}</{el_tag}>",
                    trim_f(n.w),
                    trim_f(n.h),
                    path_data(n, trim_f)
                );
            }
            NodeKind::Text => {
                let content = n.text.as_ref().map(|t| t.content.clone()).unwrap_or_default();
                match self.flavor {
                    Flavor::Html => {
                        let _ = writeln!(self.out, "{pad}<{el_tag} {attrs}>{}</{el_tag}>", esc(&content).replace("&#10;", "\n"));
                    }
                    Flavor::Tsx => {
                        let _ = writeln!(self.out, "{pad}<{el_tag} {attrs}>{{{}}}</{el_tag}>", js_str(&content));
                    }
                }
            }
            _ => {
                let kids: Vec<String> = n.children.clone();
                let has_kids = kids.iter().any(|c| self.doc.node(c).is_some_and(|k| k.visible));
                if has_kids {
                    let _ = writeln!(self.out, "{pad}<{el_tag} {attrs}>");
                    self.kids(&kids, flow_children, depth + 1);
                    let _ = writeln!(self.out, "{pad}</{el_tag}>");
                } else {
                    let _ = if self.flavor == Flavor::Html { writeln!(self.out, "{pad}<{el_tag} {attrs}></{el_tag}>") } else { writeln!(self.out, "{pad}<{el_tag} {attrs} />") };
                }
            }
        }
        if around {
            let _ = writeln!(self.out, "{pad}</a>");
        }
    }

    fn kids(&mut self, ids: &[String], flow: bool, depth: usize) {
        for (i, id) in ids.iter().enumerate() {
            if let Some(m) = self.doc.node(id).filter(|m| m.is_mask && m.visible) {
                let clip = css_clip(m);
                let pad = "  ".repeat(depth + 2);
                let _ = if self.flavor == Flavor::Html {
                    writeln!(self.out, "{pad}<div style=\"position:absolute;inset:0;clip-path:{clip}\">")
                } else {
                    writeln!(self.out, "{pad}<div className=\"absolute inset-0 [clip-path:{}]\">", tw_val(&clip))
                };
                self.kids(&ids[i + 1..], false, depth + 1);
                let _ = writeln!(self.out, "{pad}</div>");
                return;
            }
            let held = self.doc.node(id).filter(|n| !flow && n.visible && n.more.fixed).and_then(|n| Some((n, self.doc.node(n.parent.as_deref()?).filter(|p| p.parent.is_none())?)));
            if let Some((n, page)) = held {
                let pad = "  ".repeat(depth + 2);
                let top = if n.more.pin_y == super::extras::Pin::End { format!("calc(100dvh - {}px)", trim_f(page.h)) } else { "0".into() };
                let _ = if self.flavor == Flavor::Html {
                    writeln!(self.out, "{pad}<div style=\"position:sticky;top:0;height:0;z-index:2\"><div style=\"position:absolute;left:0;top:{top}\">")
                } else {
                    writeln!(self.out, "{pad}<div className=\"sticky top-0 z-2 h-0\"><div className=\"absolute left-0 top-[{}]\">", tw_val(&top))
                };
                self.node(id, Ctx { plain_root: false, in_flow: false, offset: None }, depth + 1);
                let _ = writeln!(self.out, "{pad}</div></div>");
                continue;
            }
            self.node(id, Ctx { plain_root: false, in_flow: flow, offset: None }, depth);
        }
    }
}

fn css_clip(m: &DesignNode) -> String {
    let px = |v: f32| format!("{}px", trim_f(v));
    match (&m.vector, m.kind) {
        (_, NodeKind::Ellipse) => format!("ellipse({} {} at {} {})", px(m.w * 0.5), px(m.h * 0.5), px(m.x + m.w * 0.5), px(m.y + m.h * 0.5)),
        (Some(v), NodeKind::Vector) => format!("polygon(evenodd, {})", v.points.iter().map(|p| format!("{} {}", px(m.x + p[0]), px(m.y + p[1]))).collect::<Vec<_>>().join(", ")),
        _ => format!("inset({} calc(100% - {}) calc(100% - {}) {} round {})", px(m.y), px(m.x + m.w), px(m.y + m.h), px(m.x), m.corner_radii().map(px).join(" ")),
    }
}

fn css_motion(n: &DesignNode) -> String {
    let m = n.motion;
    let (hs, hy) = m.effective_hover();
    let mut out = String::new();
    let name = m.preset.css_name();
    if !name.is_empty() {
        let wait = if m.delay_ms > 0 { format!(" {}s", trim_f(m.delay_ms as f32 / 1000.0)) } else { String::new() };
        let secs = m.duration_ms as f32 / 1000.0;
        let _ = match (m.preset.middle().is_some(), m.preset.springs()) {
            (true, _) => writeln!(out, "  animation: {name} {}s ease-in-out{wait} infinite;", trim_f(secs * 4.0)),
            (_, true) => writeln!(out, "  animation: {name} {}s cubic-bezier(0.34, 1.4, 0.64, 1){wait} backwards;", trim_f(secs)),
            _ => writeln!(out, "  animation: {name} {}s cubic-bezier(0.23, 1, 0.32, 1){wait} backwards;", trim_f(secs)),
        };
    }
    if (hs - 1.0).abs() > 1e-4 || hy.abs() > 1e-4 {
        out.push_str("  transition: scale 0.2s cubic-bezier(0.23, 1, 0.32, 1), translate 0.2s cubic-bezier(0.23, 1, 0.32, 1);\n");
    }
    out
}

fn run_emit<'a>(doc: &'a DesignDocument, node_id: Option<&str>, flavor: Flavor) -> (Emit<'a>, Rect2) {
    let mut e = Emit { doc, flavor, out: String::new(), css: String::new(), uses_motion: false, linked: false };
    let b = export_bounds(doc, node_id, 0.0);
    match node_id {
        Some(id) => e.node(id, Ctx { plain_root: true, in_flow: false, offset: None }, 0),
        None => {
            for id in roots_of(doc, None) {
                let (ox, oy) = doc.world_rect(&id).map(|r| (r.x - b.x, r.y - b.y)).unwrap_or((0.0, 0.0));
                e.node(&id, Ctx { plain_root: false, in_flow: false, offset: Some((ox, oy)) }, 0);
            }
        }
    }
    (e, b)
}

pub fn to_framer_motion_tsx(doc: &DesignDocument, node_id: Option<&str>) -> String {
    let (e, b) = run_emit(doc, node_id, Flavor::Tsx);
    let name = pascal(&node_id.and_then(|id| doc.node(id).map(|n| n.name.clone())).unwrap_or_else(|| doc.name.clone()));
    let mut out = String::new();
    if e.uses_motion {
        out.push_str("import { motion } from \"framer-motion\";\n\n");
    }
    let _ = writeln!(out, "export default function {name}() {{");
    out.push_str("  return (\n");
    if node_id.is_some() {
        out.push_str(&e.out.replacen("      ", "    ", 1).lines().map(|l| l.strip_prefix("  ").unwrap_or(l).to_string() + "\n").collect::<String>());
    } else {
        let _ = writeln!(out, "    <div className=\"relative w-[{}px] h-[{}px]\">", trim_f(b.w), trim_f(b.h));
        out.push_str(&e.out);
        out.push_str("    </div>\n");
    }
    out.push_str("  );\n}\n");
    out
}

const PAGE_CSS: &str = "    * { margin: 0; box-sizing: border-box; }\n    html { scroll-behavior: smooth; }\n    body { font-family: Geist, system-ui, sans-serif; -webkit-font-smoothing: antialiased; }\n    a { color: inherit; text-decoration: none; cursor: pointer; }\n    @media (prefers-reduced-motion: reduce) { * { animation: none !important; transition: none !important; } html { scroll-behavior: auto; } }\n";

fn font_links(doc: &DesignDocument) -> String {
    use super::extras::Font;
    let used: Vec<String> = Font::ALL
        .into_iter()
        .filter(|f| doc.nodes.iter().any(|n| n.kind == NodeKind::Text && n.more.font == *f))
        .map(|f| format!("family={}{}", f.family().replace(' ', "+"), if matches!(f, Font::Serif | Font::Script) { "" } else { ":wght@400;500;600;700" }))
        .collect();
    if used.is_empty() { String::new() } else { format!("  <link rel=\"stylesheet\" href=\"https://fonts.googleapis.com/css2?{}&amp;display=swap\">\n", used.join("&amp;")) }
}

pub fn to_prototype(doc: &DesignDocument) -> String {
    let screens = super::figma::slide_frame_ids(doc);
    let mut e = Emit { doc, flavor: Flavor::Html, out: String::new(), css: String::new(), uses_motion: false, linked: false };
    for id in &screens {
        let _ = writeln!(e.out, "    <section data-screen=\"n-{}\" hidden>", ident(id));
        e.node(id, Ctx { plain_root: true, in_flow: false, offset: None }, 1);
        e.out.push_str("    </section>\n");
    }
    let back = screens.first().and_then(|id| doc.node(id)).and_then(|n| n.fill).map_or("#FFFFFF".into(), |c| c.css(1.0));
    let mut out = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>{}</title>\n{}  <style>\n{PAGE_CSS}{}    body {{ background: {back}; }}\n    section {{ width: max-content; margin: 0 auto; }}\n    section[hidden] {{ display: none; }}\n    section > :first-child {{ border-radius: 0 !important; }}\n",
        esc(&doc.name),
        font_links(doc),
        super::motion::keyframes()
    );
    for line in e.css.lines() {
        let _ = writeln!(out, "    {line}");
    }
    let _ = write!(
        out,
        "  </style>\n</head>\n<body>\n{}  <script>\n    const screens = [...document.querySelectorAll(\"[data-screen]\")];\n    const show = () => {{\n      const at = screens.find((s) => \"#\" + s.dataset.screen === location.hash) ?? screens[0];\n      screens.forEach((s) => (s.hidden = s !== at));\n      if (at) document.body.style.backgroundColor = getComputedStyle(at.firstElementChild).backgroundColor;\n      scrollTo({{ top: 0, behavior: \"instant\" }});\n    }};\n    addEventListener(\"hashchange\", show);\n    show();\n  </script>\n</body>\n</html>\n",
        e.out
    );
    out
}

pub fn to_html_css(doc: &DesignDocument, node_id: Option<&str>) -> String {
    let (e, b) = run_emit(doc, node_id, Flavor::Html);
    let title = esc(&node_id.and_then(|id| doc.node(id).map(|n| n.name.clone())).unwrap_or_else(|| doc.name.clone()));
    let mut out = String::new();
    out.push_str("<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(out, "  <title>{title}</title>\n{}  <style>", font_links(doc));
    out.push_str(PAGE_CSS);
    out.push_str(&super::motion::keyframes());
    if node_id.is_none() {
        let _ = writeln!(out, "    .page {{ position: relative; width: {}px; height: {}px; }}", trim_f(b.w), trim_f(b.h));
    }
    for line in e.css.lines() {
        let _ = writeln!(out, "    {line}");
    }
    out.push_str("  </style>\n</head>\n<body>\n");
    if node_id.is_none() {
        out.push_str("  <main class=\"page\">\n");
    }
    for line in e.out.lines() {
        let _ = writeln!(out, "{}", line.strip_prefix("  ").unwrap_or(line));
    }
    if node_id.is_none() {
        out.push_str("  </main>\n");
    }
    out.push_str("</body>\n</html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> DesignDocument {
        let mut doc = DesignDocument::empty("Hero Card");
        let f = doc.apply_agent_command(&json!({"action":"create","kind":"frame","name":"Card","x":10,"y":20,"w":300,"h":200,"fill":"#161616","radius":16,
            "shadow":{"y":8,"blur":24,"color":"#000000","opacity":0.3},
            "gradient":{"angle":90,"from":"#111111","to":"#333333"},
            "motion":{"preset":"slide_up","duration_ms":500}})).unwrap()["id"].as_str().unwrap().to_string();
        doc.apply_agent_command(&json!({"action":"create","kind":"text","parent":f,"name":"Title","x":16,"y":16,"w":200,"h":30,"text":"Hello <b> \"Vouy\"\nline two","font_size":20,"fill":"#FFFFFF"})).unwrap();
        doc.apply_agent_command(&json!({"action":"create","kind":"line","parent":f,"x":16,"y":80,"w":120,"h":4,"stroke":"#888888"})).unwrap();
        doc.apply_agent_command(&json!({"action":"create","kind":"rect","parent":f,"x":16,"y":100,"w":80,"h":40,"motion":{"preset":"hover_lift"},"rotation":10,"blur":4})).unwrap();
        doc.apply_agent_command(&json!({"action":"create","kind":"vector","parent":f,"x":120,"y":100,"w":60,"h":40,"points":[[0,0],[30,40],[60,0]]})).unwrap();
        doc
    }

    #[test]
    fn a_fixed_bar_stays_in_the_page_made_for_the_web() {
        let mut d = DesignDocument::empty("Fixed");
        d.apply_batch(super::super::sketch::commands("frame 'Phone' 390x1800 @0,0 clip\n  rect 'Top' 390x60 @0,0 fixed\n  rect 'Tab' 390x60 @0,1740 fixed pin_y=end").unwrap(), &mut vec![]);
        let html = to_html_css(&d, None);
        assert!(html.matches("position:sticky").count() == 2 && html.contains("calc(100dvh - 1800px)") && html.contains("overflow: clip"), "{html}");
        assert!(!html.contains("overflow: hidden"), "{html}");
    }

    #[test]
    fn svg_has_gradient_shadow_text_and_line() {
        let svg = to_svg(&sample(), None);
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("<linearGradient") && svg.contains("feDropShadow") && svg.contains("feGaussianBlur"));
        assert!(svg.contains("Hello &lt;b&gt;") && svg.contains("<line ") && svg.contains("<path ") && svg.contains("clip-path"));
        assert!(svg.contains("rotate(10"));
    }

    #[test]
    fn xml_roundtrip_is_lossless() {
        let doc = sample();
        let xml = to_xml(&doc, None);
        assert!(xml.starts_with("<design name=\"Hero Card\"") && xml.contains("<frame ") && xml.contains("<line "));
        let back = from_xml(&xml).unwrap();
        assert_eq!(back.nodes.len(), doc.nodes.len());
        assert_eq!(to_xml(&back, None), xml);
        let card = back.nodes.iter().find(|n| n.kind == NodeKind::Frame).unwrap();
        assert_eq!(card.gradient.unwrap().angle, 90.0);
        assert_eq!(card.motion.preset, MotionPreset::SlideUp);
        let text = back.nodes.iter().find(|n| n.kind == NodeKind::Text).unwrap();
        assert_eq!(text.text.as_ref().unwrap().content, "Hello <b> \"Vouy\"\nline two");
    }

    #[test]
    fn xml_errors_and_foreign_input() {
        assert!(from_xml("<design><frame></design>").is_err());
        assert!(from_xml("<design><blob/></design>").is_err());
        let doc = from_xml("<?xml version=\"1.0\"?><design><!-- c --><rect x='5' y=\"6\" w=\"7\" h=\"8\" fill=\"#fff\"/></design>").unwrap();
        assert_eq!(doc.nodes.len(), 1);
        assert_eq!(doc.nodes[0].x, 5.0);
    }

    #[test]
    fn framer_motion_tsx_is_valid_looking() {
        let tsx = to_framer_motion_tsx(&sample(), None);
        assert!(tsx.starts_with("import { motion } from \"framer-motion\";"));
        assert!(tsx.contains("export default function HeroCard()"));
        assert!(tsx.contains("<motion.div") && tsx.contains("initial={{ opacity: 0, y: 24 }}") && tsx.contains("whileHover={{ scale: 1.03, y: -4 }}"));
        assert!(tsx.contains("style={{ rotate: 10 }}") && tsx.contains("bg-[linear-gradient(90deg,#111111,#333333)]"));
        assert!(tsx.contains("{\"Hello <b> \\\"Vouy\\\"\\nline two\"}"));
    }

    #[test]
    fn html_css_snippet() {
        let doc = sample();
        let id = doc.root_ids[0].clone();
        let html = to_html_css(&doc, Some(&id));
        assert!(html.starts_with("<!doctype html>") && html.contains("box-shadow: 0px 8px 24px rgba(0,0,0,0.3);"));
        assert!(html.contains("background: linear-gradient(90deg,#111111,#333333);") && html.contains("overflow: hidden;"));
        assert!(html.contains("Hello &lt;b&gt;") && html.trim_end().ends_with("</html>"));
        assert!(to_html_css(&doc, None).contains("<main class=\"page\">"));
    }

    #[test]
    fn auto_layout_children_sit_in_flow() {
        let mut doc = DesignDocument::empty("Flow");
        let f = doc.apply_agent_command(&json!({"action":"create","kind":"frame","w":200,"h":100,"layout_mode":"horizontal","gap":8,"align":"space-between","padding":12})).unwrap()["id"].as_str().unwrap().to_string();
        doc.apply_agent_command(&json!({"action":"create","kind":"rect","parent":f,"w":40,"h":40})).unwrap();
        let css = to_html_css(&doc, Some(&f));
        assert!(css.contains("display: flex;") && css.contains("justify-content: space-between;") && css.contains("padding: 12px 12px 12px 12px;"));
        assert!(to_framer_motion_tsx(&doc, Some(&f)).contains("justify-between"));
    }
}
