
use std::collections::HashMap;
use std::process::Stdio;

use serde_json::Value;

use super::model::{
    ColorHex, DesignDocument, GradientFill, LayoutAlign, LayoutMode, NodeKind, ShadowEffect,
    StrokeStyle, TextAlignMode, TextProps, VectorProps,
};

pub const FIGMA_MCP_NAME: &str = "figma";
pub const FIGMA_MCP_URL: &str = "https://mcp.figma.com/mcp";

pub const SLIDE_W: f32 = 1920.0;
pub const SLIDE_H: f32 = 1080.0;
pub const SLIDE_GAP: f32 = 120.0;


#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FigmaUrlKind {
    Design,
    File,
    Slides,
    Board,
    Proto,
}

impl FigmaUrlKind {
    pub fn is_presentation(self) -> bool {
        matches!(self, Self::Slides)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Design => "Figma Design",
            Self::File => "Figma File",
            Self::Slides => "Figma Slides",
            Self::Board => "FigJam Board",
            Self::Proto => "Figma Prototype",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FigmaUrl {
    pub file_key: String,
    pub node_id: Option<String>,
    pub kind: FigmaUrlKind,
    pub raw: String,
}

pub fn parse_figma_url(raw: &str) -> Option<FigmaUrl> {
    let trimmed = raw.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let without_www = without_scheme.strip_prefix("www.").unwrap_or(without_scheme);
    let rest = without_www.strip_prefix("figma.com/")?;

    let (path, query_and_frag) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => match rest.split_once('#') {
            Some((p, _)) => (p, None),
            None => (rest, None),
        },
    };

    let mut segs = path.split('/').filter(|s| !s.is_empty());
    let first = segs.next()?;
    let kind = match first {
        "design" => FigmaUrlKind::Design,
        "file" => FigmaUrlKind::File,
        "slides" => FigmaUrlKind::Slides,
        "board" => FigmaUrlKind::Board,
        "proto" => FigmaUrlKind::Proto,
        _ => return None,
    };

    let mut file_key = segs.next()?.to_string();
    if let Some(next) = segs.next() {
        if next == "branch" {
            if let Some(branch_key) = segs.next() {
                file_key = branch_key.to_string();
            }
        }
    }
    if file_key.is_empty() || !file_key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }

    let node_id = query_and_frag.and_then(|q| {
        let q = q.split('#').next().unwrap_or(q);
        for pair in q.split('&') {
            let (k, v) = pair.split_once('=')?;
            if k == "node-id" || k == "node_id" {
                let decoded = percent_decode(v);
                if decoded.is_empty() {
                    return None;
                }
                return Some(normalize_figma_node_id(&decoded));
            }
        }
        None
    });

    Some(FigmaUrl {
        file_key,
        node_id,
        kind,
        raw: trimmed.to_string(),
    })
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(val) = u8::from_str_radix(hex, 16)
            {
                out.push(val);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn normalize_figma_node_id(id: &str) -> String {
    let id = id.trim();
    if id.contains(':') {
        return id.to_string();
    }
    if let Some((a, b)) = id.split_once('-')
        && !a.is_empty()
        && !b.is_empty()
        && a.chars().all(|c| c.is_ascii_digit())
        && b.chars().all(|c| c.is_ascii_digit())
    {
        return format!("{a}:{b}");
    }
    id.to_string()
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardDesign {
    FigmaUrl(FigmaUrl),
    VouyNodes(String),
    DesignXml(String),
    Svg(String),
    FigmaJson(String),
}

pub fn detect_clipboard(raw: &str) -> Option<ClipboardDesign> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(url) = parse_figma_url(trimmed) {
        return Some(ClipboardDesign::FigmaUrl(url));
    }
    if trimmed.starts_with('{') && trimmed.contains("\"vouy_design_nodes\"") {
        return Some(ClipboardDesign::VouyNodes(trimmed.to_string()));
    }
    if trimmed.starts_with("<design") || trimmed.contains("<design ") || trimmed.contains("<design>") {
        return Some(ClipboardDesign::DesignXml(trimmed.to_string()));
    }
    if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg")) {
        return Some(ClipboardDesign::Svg(trimmed.to_string()));
    }
    if trimmed.starts_with('{') && looks_like_figma_json(trimmed) {
        return Some(ClipboardDesign::FigmaJson(trimmed.to_string()));
    }
    None
}

fn looks_like_figma_json(raw: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(raw) else { return false };
    if v.get("document").is_some() || v.get("nodes").and_then(|n| n.as_object()).is_some() {
        return true;
    }
    matches!(
        v.get("type").and_then(|t| t.as_str()),
        Some(
            "DOCUMENT"
                | "CANVAS"
                | "FRAME"
                | "COMPONENT"
                | "COMPONENT_SET"
                | "INSTANCE"
                | "GROUP"
                | "SECTION"
                | "SLIDE"
                | "SLIDE_GRID"
                | "RECTANGLE"
                | "ELLIPSE"
                | "LINE"
                | "TEXT"
                | "VECTOR"
        )
    )
}


pub fn import_figma_json(raw: &str) -> Result<DesignDocument, String> {
    let root: Value = serde_json::from_str(raw).map_err(|e| format!("Invalid Figma JSON: {e}"))?;
    let doc_name = root
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Figma Import")
        .to_string();

    let mut doc = DesignDocument::empty(doc_name);
    doc.id = DesignDocument::fresh_id();

    if let Some(document_node) = root.get("document") {
        import_figma_root_value(&mut doc, document_node)?;
    }
    else if let Some(nodes_map) = root.get("nodes").and_then(|n| n.as_object()) {
        let mut imported_any = false;
        for entry in nodes_map.values() {
            if let Some(n) = entry.get("document") {
                import_figma_node(&mut doc, n, None, [0.0, 0.0], 0);
                imported_any = true;
            }
        }
        if !imported_any {
            return Err("Figma nodes payload contained no document nodes".into());
        }
    }
    else if root.get("type").and_then(|t| t.as_str()).is_some() {
        import_figma_root_value(&mut doc, &root)?;
    } else {
        return Err("Unrecognized Figma JSON structure".into());
    }

    normalize_page_origins(&mut doc);
    Ok(doc)
}

fn import_figma_root_value(doc: &mut DesignDocument, val: &Value) -> Result<(), String> {
    let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "DOCUMENT" => {
            let pages = val
                .get("children")
                .and_then(|c| c.as_array())
                .ok_or_else(|| "Figma DOCUMENT has no children".to_string())?;
            let mut page_idx = 0usize;
            for page in pages {
                let page_name = page
                    .get("name")
                    .and_then(|n| n.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Page");
                if page_idx == 0 {
                    doc.rename_page(0, page_name);
                } else {
                    let idx = doc.add_page();
                    doc.rename_page(idx, page_name);
                }
                if let Some(children) = page.get("children").and_then(|c| c.as_array()) {
                    for child in children {
                        import_figma_node(doc, child, None, [0.0, 0.0], 0);
                    }
                }
                page_idx += 1;
            }
            if doc.pages.len() > 1 {
                doc.switch_page(0);
            }
            Ok(())
        }
        "CANVAS" => {
            if let Some(name) = val.get("name").and_then(|n| n.as_str()) {
                doc.rename_page(0, name);
            }
            if let Some(children) = val.get("children").and_then(|c| c.as_array()) {
                for child in children {
                    import_figma_node(doc, child, None, [0.0, 0.0], 0);
                }
            }
            Ok(())
        }
        _ => {
            import_figma_node(doc, val, None, [0.0, 0.0], 0);
            Ok(())
        }
    }
}

fn import_figma_node(
    doc: &mut DesignDocument,
    val: &Value,
    parent_id: Option<&str>,
    parent_abs_origin: [f32; 2],
    depth: usize,
) {
    if depth > 48 {
        return;
    }
    let figma_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("FRAME");
    if figma_type == "SLIDE_GRID" {
        if let Some(children) = val.get("children").and_then(|c| c.as_array()) {
            for child in children {
                import_figma_node(doc, child, parent_id, parent_abs_origin, depth + 1);
            }
        }
        return;
    }

    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(figma_type)
        .to_string();

    let (abs_x, abs_y, w, h) = extract_figma_bounds(val, parent_abs_origin);
    let rel_x = if parent_id.is_some() { abs_x - parent_abs_origin[0] } else { abs_x };
    let rel_y = if parent_id.is_some() { abs_y - parent_abs_origin[1] } else { abs_y };

    let has_image_fill = val
        .get("fills")
        .and_then(|f| f.as_array())
        .is_some_and(|arr| arr.iter().any(|f| f["visible"].as_bool() != Some(false) && f["type"].as_str() == Some("IMAGE")));
    let has_children = val
        .get("children")
        .and_then(|c| c.as_array())
        .is_some_and(|c| !c.is_empty());

    let kind = match figma_type {
        "FRAME" | "COMPONENT" | "COMPONENT_SET" | "INSTANCE" | "GROUP" | "SECTION" | "SLIDE" => {
            if has_image_fill && !has_children {
                NodeKind::Image
            } else {
                NodeKind::Frame
            }
        }
        "RECTANGLE" | "SHAPE_WITH_TEXT" => {
            if has_image_fill {
                NodeKind::Image
            } else {
                NodeKind::Rect
            }
        }
        "ELLIPSE" => NodeKind::Ellipse,
        "LINE" => NodeKind::Line,
        "TEXT" => NodeKind::Text,
        "VECTOR" | "STAR" | "REGULAR_POLYGON" | "BOOLEAN_OPERATION" => NodeKind::Vector,
        _ => {
            if has_children {
                NodeKind::Frame
            } else {
                NodeKind::Rect
            }
        }
    };

    let id = doc.create_node(parent_id, kind, Some(name), rel_x, rel_y, w.max(4.0), h.max(4.0));

    if let Some(node) = doc.node_mut(&id) {
        if let Some(vis) = val.get("visible").and_then(|v| v.as_bool()) {
            node.visible = vis;
        }
        if let Some(locked) = val.get("locked").and_then(|v| v.as_bool()) {
            node.locked = locked;
        }
        if let Some(op) = val.get("opacity").and_then(|v| v.as_f64()) {
            node.opacity = (op as f32).clamp(0.0, 1.0);
        }
        if let Some(rot) = val.get("rotation").and_then(|v| v.as_f64()) {
            node.rotation = rot as f32;
        }

        if let Some(r) = val.get("cornerRadius").and_then(|v| v.as_f64()) {
            node.radius = (r as f32).max(0.0);
        } else if let Some(radii) = val.get("rectangleCornerRadii").and_then(|v| v.as_array()) {
            let sum: f32 = radii.iter().filter_map(|v| v.as_f64().map(|x| x as f32)).sum();
            if !radii.is_empty() {
                node.radius = (sum / radii.len() as f32).max(0.0);
            }
        } else if figma_type == "GROUP" || kind == NodeKind::Frame {
            node.radius = 0.0;
        }

        if let Some(clip) = val.get("clipsContent").and_then(|v| v.as_bool()) {
            node.clip_content = clip;
            node.layout.clip_content = clip;
        } else if figma_type == "GROUP" {
            node.clip_content = false;
            node.layout.clip_content = false;
        }

        let (fill_color, grad) = extract_figma_fill(val);
        if fill_color.is_some() || grad.is_some() {
            node.fill = fill_color;
            node.gradient = grad;
        } else if figma_type == "GROUP" || kind == NodeKind::Frame || kind == NodeKind::Rect {
            if val.get("fills").and_then(|f| f.as_array()).is_some() {
                node.fill = None;
            }
        }

        if let Some(stroke) = extract_figma_stroke(val) {
            node.stroke = Some(stroke);
        }

        if let Some(effects) = val.get("effects").and_then(|e| e.as_array()) {
            for eff in effects {
                if eff.get("visible").and_then(|v| v.as_bool()) == Some(false) {
                    continue;
                }
                match eff.get("type").and_then(|t| t.as_str()) {
                    Some("DROP_SHADOW") if node.shadow.is_none() => {
                        let color = eff
                            .get("color")
                            .and_then(parse_figma_rgba)
                            .unwrap_or(ColorHex::rgb(0x000000));
                        let ox = eff.get("offset").and_then(|o| o["x"].as_f64()).unwrap_or(0.0) as f32;
                        let oy = eff.get("offset").and_then(|o| o["y"].as_f64()).unwrap_or(4.0) as f32;
                        let blur = eff.get("radius").and_then(|r| r.as_f64()).unwrap_or(12.0) as f32;
                        node.shadow = Some(ShadowEffect {
                            x: ox,
                            y: oy,
                            blur: blur.max(0.0),
                            color: ColorHex::rgb(color.rgb),
                            opacity: color.a,
                            spread: 0.0,
                            inset: false,
                        });
                    }
                    Some("LAYER_BLUR") => {
                        if let Some(r) = eff.get("radius").and_then(|r| r.as_f64()) {
                            node.blur = (r as f32).max(0.0);
                        }
                    }
                    _ => {}
                }
            }
        }

        if let Some(mode) = val.get("layoutMode").and_then(|v| v.as_str()) {
            node.layout.mode = match mode {
                "HORIZONTAL" => LayoutMode::Horizontal,
                "VERTICAL" => LayoutMode::Vertical,
                _ => LayoutMode::Free,
            };
        }
        if let Some(gap) = val.get("itemSpacing").and_then(|v| v.as_f64()) {
            node.layout.gap = (gap as f32).max(0.0);
        }
        let pt = val.get("paddingTop").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let pr = val.get("paddingRight").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let pb = val.get("paddingBottom").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let pl = val.get("paddingLeft").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        if pt > 0.0 || pr > 0.0 || pb > 0.0 || pl > 0.0 {
            node.padding = [pt.max(0.0), pr.max(0.0), pb.max(0.0), pl.max(0.0)];
            node.layout.padding_x = pl.max(pr).max(0.0);
            node.layout.padding_y = pt.max(pb).max(0.0);
        }
        if let Some(align) = val.get("primaryAxisAlignItems").and_then(|v| v.as_str()) {
            node.align = match align {
                "CENTER" => LayoutAlign::Center,
                "MAX" => LayoutAlign::End,
                "SPACE_BETWEEN" => LayoutAlign::SpaceBetween,
                _ => LayoutAlign::Start,
            };
        }

        if kind == NodeKind::Text {
            let content = val
                .get("characters")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let style = val.get("style");
            let font_size = style
                .and_then(|s| s.get("fontSize"))
                .and_then(|v| v.as_f64())
                .unwrap_or(16.0) as f32;
            let font_weight = style
                .and_then(|s| s.get("fontWeight"))
                .and_then(|v| v.as_u64())
                .unwrap_or(400) as u16;
            let line_height = style
                .and_then(|s| s.get("lineHeightPx").and_then(|v| v.as_f64()))
                .map(|lh| (lh as f32 / font_size.max(1.0)).clamp(0.8, 3.0))
                .or_else(|| {
                    style
                        .and_then(|s| s.get("lineHeightPercentFontSize").and_then(|v| v.as_f64()))
                        .map(|pct| (pct as f32 / 100.0).clamp(0.8, 3.0))
                })
                .unwrap_or(1.35);
            let align = match style
                .and_then(|s| s.get("textAlignHorizontal"))
                .and_then(|v| v.as_str())
            {
                Some("CENTER") => TextAlignMode::Center,
                Some("RIGHT") => TextAlignMode::Right,
                _ => TextAlignMode::Left,
            };
            node.text = Some(TextProps {
                content,
                font_size: font_size.clamp(8.0, 240.0),
                font_weight,
                line_height,
                align,
            });
            if node.fill.is_none() {
                node.fill = Some(ColorHex::rgb(0xF5F5F5));
            }
        }

        if kind == NodeKind::Vector {
            let mut pts = Vec::new();
            let mut closed = false;
            if let Some(geoms) = val
                .get("fillGeometry")
                .or_else(|| val.get("strokeGeometry"))
                .and_then(|g| g.as_array())
            {
                if let Some(path_str) = geoms.first().and_then(|g| g["path"].as_str()) {
                    let (parsed, is_closed) = parse_svg_path_points(path_str);
                    pts = parsed;
                    closed = is_closed;
                }
            }
            if pts.len() < 2 {
                pts = vec![[0.0, h * 0.5], [w * 0.5, 0.0], [w, h * 0.5], [w * 0.5, h]];
                closed = true;
            }
            node.vector = Some(VectorProps { points: pts, closed });
        }
    }

    if let Some(children) = val.get("children").and_then(|c| c.as_array()) {
        for child in children {
            import_figma_node(doc, child, Some(&id), [abs_x, abs_y], depth + 1);
        }
    }
}

fn extract_figma_bounds(val: &Value, parent_abs: [f32; 2]) -> (f32, f32, f32, f32) {
    if let Some(bb) = val.get("absoluteBoundingBox") {
        let x = bb["x"].as_f64().unwrap_or(0.0) as f32;
        let y = bb["y"].as_f64().unwrap_or(0.0) as f32;
        let w = bb["width"].as_f64().unwrap_or(100.0) as f32;
        let h = bb["height"].as_f64().unwrap_or(40.0) as f32;
        return (x, y, w.max(1.0), h.max(1.0));
    }
    let x = val["x"].as_f64().unwrap_or(0.0) as f32 + parent_abs[0];
    let y = val["y"].as_f64().unwrap_or(0.0) as f32 + parent_abs[1];
    let w = val["width"]
        .as_f64()
        .or_else(|| val.get("size").and_then(|s| s["x"].as_f64()))
        .unwrap_or(120.0) as f32;
    let h = val["height"]
        .as_f64()
        .or_else(|| val.get("size").and_then(|s| s["y"].as_f64()))
        .unwrap_or(48.0) as f32;
    (x, y, w.max(1.0), h.max(1.0))
}

fn parse_figma_rgba(c: &Value) -> Option<ColorHex> {
    let r = (c.get("r")?.as_f64()? * 255.0).round().clamp(0.0, 255.0) as u32;
    let g = (c.get("g")?.as_f64()? * 255.0).round().clamp(0.0, 255.0) as u32;
    let b = (c.get("b")?.as_f64()? * 255.0).round().clamp(0.0, 255.0) as u32;
    let a = c.get("a").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
    Some(ColorHex::rgba((r << 16) | (g << 8) | b, a.clamp(0.0, 1.0)))
}

fn extract_figma_fill(val: &Value) -> (Option<ColorHex>, Option<GradientFill>) {
    let Some(fills) = val.get("fills").and_then(|f| f.as_array()) else {
        return (None, None);
    };
    for f in fills {
        if f.get("visible").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        let op = f.get("opacity").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
        match f.get("type").and_then(|t| t.as_str()) {
            Some("SOLID") => {
                if let Some(mut c) = f.get("color").and_then(parse_figma_rgba) {
                    c.a = (c.a * op).clamp(0.0, 1.0);
                    return (Some(c), None);
                }
            }
            Some("GRADIENT_LINEAR") => {
                if let Some(stops) = f.get("gradientStops").and_then(|s| s.as_array())
                    && let (Some(first), Some(last)) = (stops.first(), stops.last())
                    && let (Some(mut from), Some(mut to)) = (
                        first.get("color").and_then(parse_figma_rgba),
                        last.get("color").and_then(parse_figma_rgba),
                    )
                {
                    from.a = (from.a * op).clamp(0.0, 1.0);
                    to.a = (to.a * op).clamp(0.0, 1.0);
                    let angle = f
                        .get("gradientHandlePositions")
                        .and_then(|h| h.as_array())
                        .and_then(|arr| {
                            let p0 = arr.first()?;
                            let p1 = arr.get(1)?;
                            let dx = (p1["x"].as_f64()? - p0["x"].as_f64()?) as f32;
                            let dy = (p1["y"].as_f64()? - p0["y"].as_f64()?) as f32;
                            let deg = dy.atan2(dx).to_degrees() + 90.0;
                            Some(deg.rem_euclid(360.0))
                        })
                        .unwrap_or(135.0);
                    return (Some(from), Some(GradientFill { angle, from, to }));
                }
            }
            _ => {}
        }
    }
    (None, None)
}

fn extract_figma_stroke(val: &Value) -> Option<StrokeStyle> {
    let strokes = val.get("strokes").and_then(|s| s.as_array())?;
    let weight = val.get("strokeWeight").and_then(|w| w.as_f64()).unwrap_or(1.0) as f32;
    for s in strokes {
        if s.get("visible").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        if s.get("type").and_then(|t| t.as_str()) == Some("SOLID")
            && let Some(mut c) = s.get("color").and_then(parse_figma_rgba)
        {
            let op = s.get("opacity").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
            c.a = (c.a * op).clamp(0.0, 1.0);
            return Some(StrokeStyle { color: c, width: weight.max(0.5) });
        }
    }
    None
}

fn normalize_page_origins(doc: &mut DesignDocument) {
    let Some(bounds) = doc.content_bounds() else { return };
    if (bounds.x - 80.0).abs() > 200.0 || (bounds.y - 80.0).abs() > 200.0 {
        let dx = 80.0 - bounds.x;
        let dy = 80.0 - bounds.y;
        let roots = doc.root_ids.clone();
        for id in roots {
            if let Some(n) = doc.node_mut(&id) {
                n.x += dx;
                n.y += dy;
            }
        }
    }
}


pub fn import_svg(svg: &str) -> Result<DesignDocument, String> {
    let trimmed = svg.trim();
    if !trimmed.contains("<svg") {
        return Err("Clipboard does not contain an <svg> element".into());
    }

    let mut doc = DesignDocument::empty("SVG Import");
    doc.id = DesignDocument::fresh_id();

    let tokens = tokenize_svg(trimmed);
    let mut svg_w = 320.0f32;
    let mut svg_h = 240.0f32;
    let mut root_frame: Option<String> = None;
    let mut translate_stack: Vec<[f32; 2]> = vec![[0.0, 0.0]];

    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            SvgToken::Open { tag, attrs, self_closing } => {
                let tag_lower = tag.to_ascii_lowercase();
                let style_map = parse_inline_style(attrs.get("style").map(String::as_str).unwrap_or(""));
                let get_attr = |k: &str| -> Option<&str> {
                    attrs
                        .get(k)
                        .map(String::as_str)
                        .or_else(|| style_map.get(k).map(String::as_str))
                };
                let tr = parse_translate(attrs.get("transform").map(String::as_str).unwrap_or(""));
                let cur_offset = translate_stack.last().copied().unwrap_or([0.0, 0.0]);
                let offset = [cur_offset[0] + tr[0], cur_offset[1] + tr[1]];

                match tag_lower.as_str() {
                    "svg" => {
                        if let Some(vb) = attrs.get("viewBox").or_else(|| attrs.get("viewbox")) {
                            let nums: Vec<f32> = vb
                                .split(|c: char| c.is_whitespace() || c == ',')
                                .filter_map(|s| s.parse::<f32>().ok())
                                .collect();
                            if nums.len() == 4 {
                                svg_w = nums[2].max(16.0);
                                svg_h = nums[3].max(16.0);
                            }
                        }
                        if let Some(w) = attrs.get("width").and_then(|s| parse_svg_len(s)) {
                            svg_w = w.max(16.0);
                        }
                        if let Some(h) = attrs.get("height").and_then(|s| parse_svg_len(s)) {
                            svg_h = h.max(16.0);
                        }
                        let fid = doc.create_node(None, NodeKind::Frame, Some("SVG Frame".into()), 80.0, 80.0, svg_w, svg_h);
                        if let Some(f) = doc.node_mut(&fid) {
                            f.fill = None;
                            f.radius = 0.0;
                        }
                        root_frame = Some(fid);
                    }
                    "g" => {
                        if !self_closing {
                            translate_stack.push(offset);
                        }
                    }
                    "rect" => {
                        let x = get_attr("x").and_then(parse_svg_len).unwrap_or(0.0) + offset[0];
                        let y = get_attr("y").and_then(parse_svg_len).unwrap_or(0.0) + offset[1];
                        let w = get_attr("width").and_then(parse_svg_len).unwrap_or(100.0);
                        let h = get_attr("height").and_then(parse_svg_len).unwrap_or(60.0);
                        let rx = get_attr("rx").or_else(|| get_attr("ry")).and_then(parse_svg_len).unwrap_or(0.0);
                        let name = attrs.get("id").cloned().unwrap_or_else(|| "Rectangle".into());
                        let nid = doc.create_node(root_frame.as_deref(), NodeKind::Rect, Some(name), x, y, w.max(1.0), h.max(1.0));
                        apply_svg_paint(&mut doc, &nid, &get_attr, Some(rx));
                    }
                    "circle" => {
                        let cx = get_attr("cx").and_then(parse_svg_len).unwrap_or(0.0) + offset[0];
                        let cy = get_attr("cy").and_then(parse_svg_len).unwrap_or(0.0) + offset[1];
                        let r = get_attr("r").and_then(parse_svg_len).unwrap_or(24.0);
                        let name = attrs.get("id").cloned().unwrap_or_else(|| "Circle".into());
                        let nid = doc.create_node(root_frame.as_deref(), NodeKind::Ellipse, Some(name), cx - r, cy - r, (r * 2.0).max(2.0), (r * 2.0).max(2.0));
                        apply_svg_paint(&mut doc, &nid, &get_attr, None);
                    }
                    "ellipse" => {
                        let cx = get_attr("cx").and_then(parse_svg_len).unwrap_or(0.0) + offset[0];
                        let cy = get_attr("cy").and_then(parse_svg_len).unwrap_or(0.0) + offset[1];
                        let rx = get_attr("rx").and_then(parse_svg_len).unwrap_or(32.0);
                        let ry = get_attr("ry").and_then(parse_svg_len).unwrap_or(24.0);
                        let name = attrs.get("id").cloned().unwrap_or_else(|| "Ellipse".into());
                        let nid = doc.create_node(root_frame.as_deref(), NodeKind::Ellipse, Some(name), cx - rx, cy - ry, (rx * 2.0).max(2.0), (ry * 2.0).max(2.0));
                        apply_svg_paint(&mut doc, &nid, &get_attr, None);
                    }
                    "line" => {
                        let x1 = get_attr("x1").and_then(parse_svg_len).unwrap_or(0.0) + offset[0];
                        let y1 = get_attr("y1").and_then(parse_svg_len).unwrap_or(0.0) + offset[1];
                        let x2 = get_attr("x2").and_then(parse_svg_len).unwrap_or(100.0) + offset[0];
                        let y2 = get_attr("y2").and_then(parse_svg_len).unwrap_or(0.0) + offset[1];
                        let min_x = x1.min(x2);
                        let min_y = y1.min(y2);
                        let w = (x2 - x1).abs().max(2.0);
                        let h = (y2 - y1).abs().max(2.0);
                        let name = attrs.get("id").cloned().unwrap_or_else(|| "Line".into());
                        let nid = doc.create_node(root_frame.as_deref(), NodeKind::Line, Some(name), min_x, min_y, w, h);
                        apply_svg_paint(&mut doc, &nid, &get_attr, None);
                    }
                    "path" | "polygon" | "polyline" => {
                        let (raw_pts, closed) = if tag_lower == "path" {
                            parse_svg_path_points(get_attr("d").unwrap_or(""))
                        } else {
                            let pts = parse_svg_point_list(get_attr("points").unwrap_or(""));
                            (pts, tag_lower == "polygon")
                        };
                        if raw_pts.len() >= 2 {
                            let min_x = raw_pts.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
                            let min_y = raw_pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
                            let max_x = raw_pts.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
                            let max_y = raw_pts.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
                            let w = (max_x - min_x).max(4.0);
                            let h = (max_y - min_y).max(4.0);
                            let rel_pts: Vec<[f32; 2]> = raw_pts.into_iter().map(|p| [p[0] - min_x, p[1] - min_y]).collect();
                            let name = attrs.get("id").cloned().unwrap_or_else(|| "Vector".into());
                            let nid = doc.create_node(root_frame.as_deref(), NodeKind::Vector, Some(name), min_x + offset[0], min_y + offset[1], w, h);
                            if let Some(n) = doc.node_mut(&nid) {
                                n.vector = Some(VectorProps { points: rel_pts, closed });
                            }
                            apply_svg_paint(&mut doc, &nid, &get_attr, None);
                        }
                    }
                    "text" => {
                        let mut text_content = String::new();
                        if !self_closing {
                            let mut j = i + 1;
                            while j < tokens.len() {
                                match &tokens[j] {
                                    SvgToken::Text(t) => text_content.push_str(t),
                                    SvgToken::Close(c) if c.eq_ignore_ascii_case("text") => {
                                        i = j;
                                        break;
                                    }
                                    _ => {}
                                }
                                j += 1;
                            }
                        }
                        let content = decode_xml_entities(text_content.trim());
                        if !content.is_empty() {
                            let font_size = get_attr("font-size").and_then(parse_svg_len).unwrap_or(16.0);
                            let font_weight = match get_attr("font-weight") {
                                Some("bold") => 700,
                                Some("semibold") => 600,
                                Some("medium") => 500,
                                Some(s) => s.parse::<u16>().unwrap_or(400),
                                None => 400,
                            };
                            let align = match get_attr("text-anchor") {
                                Some("middle") => TextAlignMode::Center,
                                Some("end") => TextAlignMode::Right,
                                _ => TextAlignMode::Left,
                            };
                            let x = get_attr("x").and_then(parse_svg_len).unwrap_or(0.0) + offset[0];
                            let y = (get_attr("y").and_then(parse_svg_len).unwrap_or(font_size) - font_size * 0.85).max(0.0) + offset[1];
                            let est_w = (content.chars().count() as f32 * font_size * 0.62).max(40.0);
                            let est_h = (font_size * 1.35).max(16.0);
                            let name = attrs.get("id").cloned().unwrap_or_else(|| "Text".into());
                            let nid = doc.create_node(root_frame.as_deref(), NodeKind::Text, Some(name), x, y, est_w, est_h);
                            if let Some(n) = doc.node_mut(&nid) {
                                n.text = Some(TextProps {
                                    content,
                                    font_size: font_size.clamp(8.0, 240.0),
                                    font_weight,
                                    line_height: 1.35,
                                    align,
                                });
                            }
                            apply_svg_paint(&mut doc, &nid, &get_attr, None);
                        }
                    }
                    _ => {}
                }
            }
            SvgToken::Close(tag) => {
                if tag.eq_ignore_ascii_case("g") && translate_stack.len() > 1 {
                    translate_stack.pop();
                }
            }
            SvgToken::Text(_) => {}
        }
        i += 1;
    }

    if doc.nodes.is_empty() {
        return Err("No importable SVG shapes found".into());
    }
    Ok(doc)
}

fn apply_svg_paint<'a>(
    doc: &mut DesignDocument,
    node_id: &str,
    get_attr: &impl Fn(&str) -> Option<&'a str>,
    radius: Option<f32>,
) {
    let Some(n) = doc.node_mut(node_id) else { return };
    if let Some(r) = radius {
        n.radius = r.max(0.0);
    }
    if let Some(op) = get_attr("opacity").and_then(|s| s.parse::<f32>().ok()) {
        n.opacity = op.clamp(0.0, 1.0);
    }
    if let Some(fill_str) = get_attr("fill") {
        let f = fill_str.trim();
        if f.eq_ignore_ascii_case("none") || f.eq_ignore_ascii_case("transparent") {
            n.fill = None;
        } else if let Some(mut c) = parse_css_color(f) {
            if let Some(fo) = get_attr("fill-opacity").and_then(|s| s.parse::<f32>().ok()) {
                c.a = (c.a * fo).clamp(0.0, 1.0);
            }
            n.fill = Some(c);
        }
    }
    if let Some(stroke_str) = get_attr("stroke") {
        let s = stroke_str.trim();
        if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
            n.stroke = None;
        } else if let Some(mut c) = parse_css_color(s) {
            if let Some(so) = get_attr("stroke-opacity").and_then(|v| v.parse::<f32>().ok()) {
                c.a = (c.a * so).clamp(0.0, 1.0);
            }
            let width = get_attr("stroke-width").and_then(parse_svg_len).unwrap_or(1.5).max(0.5);
            n.stroke = Some(StrokeStyle { color: c, width });
        }
    }
}

fn parse_svg_len(s: &str) -> Option<f32> {
    let trimmed = s
        .trim()
        .trim_end_matches("px")
        .trim_end_matches("pt")
        .trim_end_matches("em")
        .trim_end_matches('%');
    trimmed.parse::<f32>().ok()
}

fn parse_css_color(raw: &str) -> Option<ColorHex> {
    let s = raw.trim();
    if let Some(c) = ColorHex::parse(s) {
        return Some(c);
    }
    let lower = s.to_ascii_lowercase();
    if let Some(inner) = lower.strip_prefix("rgba(").and_then(|x| x.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4 {
            let r = parts[0].trim().parse::<u32>().ok()?.min(255);
            let g = parts[1].trim().parse::<u32>().ok()?.min(255);
            let b = parts[2].trim().parse::<u32>().ok()?.min(255);
            let a = parts[3].trim().parse::<f32>().ok()?.clamp(0.0, 1.0);
            return Some(ColorHex::rgba((r << 16) | (g << 8) | b, a));
        }
    }
    if let Some(inner) = lower.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            let r = parts[0].trim().parse::<u32>().ok()?.min(255);
            let g = parts[1].trim().parse::<u32>().ok()?.min(255);
            let b = parts[2].trim().parse::<u32>().ok()?.min(255);
            return Some(ColorHex::rgb((r << 16) | (g << 8) | b));
        }
    }
    Some(match lower.as_str() {
        "white" => ColorHex::rgb(0xFFFFFF),
        "black" => ColorHex::rgb(0x000000),
        "red" => ColorHex::rgb(0xEF4444),
        "green" => ColorHex::rgb(0x22C55E),
        "blue" => ColorHex::rgb(0x3B82F6),
        "yellow" => ColorHex::rgb(0xEAB308),
        "orange" => ColorHex::rgb(0xF97316),
        "purple" => ColorHex::rgb(0xA855F7),
        "pink" => ColorHex::rgb(0xEC4899),
        "cyan" => ColorHex::rgb(0x06B6D4),
        "gray" | "grey" => ColorHex::rgb(0x737373),
        _ => return None,
    })
}

fn parse_inline_style(style: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in style.split(';') {
        if let Some((k, v)) = pair.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim().to_string();
            if !k.is_empty() && !v.is_empty() {
                map.insert(k, v);
            }
        }
    }
    map
}

fn parse_translate(transform: &str) -> [f32; 2] {
    let Some(start) = transform.find("translate(") else { return [0.0, 0.0] };
    let rest = &transform[start + 10..];
    let Some(end) = rest.find(')') else { return [0.0, 0.0] };
    let nums: Vec<f32> = rest[..end]
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter_map(|s| s.parse::<f32>().ok())
        .collect();
    match nums.as_slice() {
        [x] => [*x, 0.0],
        [x, y, ..] => [*x, *y],
        _ => [0.0, 0.0],
    }
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn parse_svg_point_list(raw: &str) -> Vec<[f32; 2]> {
    let nums: Vec<f32> = raw
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter_map(|s| s.parse::<f32>().ok())
        .collect();
    nums.chunks_exact(2).map(|c| [c[0], c[1]]).collect()
}

pub fn parse_svg_path_points(d: &str) -> (Vec<[f32; 2]>, bool) {
    let mut pts: Vec<[f32; 2]> = Vec::new();
    let mut closed = false;
    let bytes = d.as_bytes();
    let mut i = 0;
    let mut cmd: u8 = b'M';
    let mut cur = [0.0f32, 0.0f32];
    let mut start = [0.0f32, 0.0f32];

    let skip_sep = |i: &mut usize| {
        while *i < bytes.len() && (bytes[*i].is_ascii_whitespace() || bytes[*i] == b',') {
            *i += 1;
        }
    };
    let read_num = |i: &mut usize| -> Option<f32> {
        skip_sep(i);
        let begin = *i;
        if *i < bytes.len() && (bytes[*i] == b'-' || bytes[*i] == b'+') {
            *i += 1;
        }
        let mut seen_dot = false;
        while *i < bytes.len() {
            let b = bytes[*i];
            if b.is_ascii_digit() {
                *i += 1;
            } else if b == b'.' && !seen_dot {
                seen_dot = true;
                *i += 1;
            } else if (b == b'e' || b == b'E') && *i > begin {
                *i += 1;
                if *i < bytes.len() && (bytes[*i] == b'-' || bytes[*i] == b'+') {
                    *i += 1;
                }
            } else {
                break;
            }
        }
        if *i == begin {
            return None;
        }
        std::str::from_utf8(&bytes[begin..*i]).ok()?.parse::<f32>().ok()
    };

    while i < bytes.len() {
        skip_sep(&mut i);
        if i >= bytes.len() {
            break;
        }
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i];
            i += 1;
            if cmd == b'Z' || cmd == b'z' {
                closed = true;
                cur = start;
                continue;
            }
        }
        match cmd {
            b'M' | b'L' => {
                let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) else { break };
                cur = [x, y];
                if cmd == b'M' {
                    start = cur;
                    cmd = b'L';
                }
                pts.push(cur);
            }
            b'm' | b'l' => {
                let (Some(dx), Some(dy)) = (read_num(&mut i), read_num(&mut i)) else { break };
                cur = [cur[0] + dx, cur[1] + dy];
                if cmd == b'm' {
                    start = cur;
                    cmd = b'l';
                }
                pts.push(cur);
            }
            b'H' => {
                let Some(x) = read_num(&mut i) else { break };
                cur[0] = x;
                pts.push(cur);
            }
            b'h' => {
                let Some(dx) = read_num(&mut i) else { break };
                cur[0] += dx;
                pts.push(cur);
            }
            b'V' => {
                let Some(y) = read_num(&mut i) else { break };
                cur[1] = y;
                pts.push(cur);
            }
            b'v' => {
                let Some(dy) = read_num(&mut i) else { break };
                cur[1] += dy;
                pts.push(cur);
            }
            b'C' => {
                let (Some(_), Some(_), Some(_), Some(_), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                cur = [x, y];
                pts.push(cur);
            }
            b'c' => {
                let (Some(_), Some(_), Some(_), Some(_), Some(dx), Some(dy)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                cur = [cur[0] + dx, cur[1] + dy];
                pts.push(cur);
            }
            b'Q' | b'S' => {
                let (Some(_), Some(_), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                cur = [x, y];
                pts.push(cur);
            }
            b'q' | b's' => {
                let (Some(_), Some(_), Some(dx), Some(dy)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                cur = [cur[0] + dx, cur[1] + dy];
                pts.push(cur);
            }
            _ => {
                if read_num(&mut i).is_none() {
                    i += 1;
                }
            }
        }
    }
    (pts, closed)
}

enum SvgToken {
    Open {
        tag: String,
        attrs: HashMap<String, String>,
        self_closing: bool,
    },
    Close(String),
    Text(String),
}

fn tokenize_svg(input: &str) -> Vec<SvgToken> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    i += 4 + end + 3;
                    continue;
                } else {
                    break;
                }
            }
            if input[i..].starts_with("<?") || input[i..].starts_with("<!") {
                if let Some(end) = input[i..].find('>') {
                    i += end + 1;
                    continue;
                } else {
                    break;
                }
            }
            let Some(end_rel) = input[i..].find('>') else { break };
            let raw_tag = &input[i + 1..i + end_rel];
            i += end_rel + 1;
            let trimmed = raw_tag.trim();
            if let Some(close_name) = trimmed.strip_prefix('/') {
                out.push(SvgToken::Close(close_name.trim().to_string()));
                continue;
            }
            let self_closing = trimmed.ends_with('/');
            let body = trimmed.trim_end_matches('/').trim();
            let mut parts = body.splitn(2, |c: char| c.is_whitespace());
            let tag = parts.next().unwrap_or("").to_string();
            let attr_str = parts.next().unwrap_or("");
            let attrs = parse_xml_attrs(attr_str);
            out.push(SvgToken::Open { tag, attrs, self_closing });
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            let txt = &input[start..i];
            if !txt.trim().is_empty() {
                out.push(SvgToken::Text(txt.to_string()));
            }
        }
    }
    out
}

fn parse_xml_attrs(s: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key = s[k_start..i].trim().to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        let val = if quote == b'"' || quote == b'\'' {
            i += 1;
            let v_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let v = s[v_start..i].to_string();
            if i < bytes.len() {
                i += 1;
            }
            v
        } else {
            let v_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            s[v_start..i].to_string()
        };
        if !key.is_empty() {
            map.insert(key, val);
        }
    }
    map
}


#[derive(Clone, Debug)]
pub struct SlideSpec {
    pub title: String,
    pub subtitle: Option<String>,
    pub bullets: Vec<String>,
    pub dark: bool,
}

pub fn import_presentation_deck(title: &str, slides: &[SlideSpec]) -> DesignDocument {
    let mut doc = DesignDocument::empty(title);
    doc.id = DesignDocument::fresh_id();
    doc.rename_page(0, "Slides");

    for (idx, slide) in slides.iter().enumerate() {
        let sx = 80.0 + idx as f32 * (SLIDE_W + SLIDE_GAP);
        let sy = 80.0;
        let bg = if slide.dark { ColorHex::rgb(0x0E0E0E) } else { ColorHex::rgb(0xFFFFFF) };
        let fg = if slide.dark { ColorHex::rgb(0xF5F5F5) } else { ColorHex::rgb(0x0A0A0A) };
        let muted = if slide.dark { ColorHex::rgb(0xA3A3A3) } else { ColorHex::rgb(0x525252) };
        let surface = if slide.dark { ColorHex::rgb(0x181818) } else { ColorHex::rgb(0xF4F4F4) };

        let fid = doc.create_node(
            None,
            NodeKind::Frame,
            Some(format!("Slide {:02} / {}", idx + 1, slide.title)),
            sx,
            sy,
            SLIDE_W,
            SLIDE_H,
        );
        if let Some(n) = doc.node_mut(&fid) {
            n.fill = Some(bg);
            n.radius = 24.0;
        }

        let num_id = doc.create_node(Some(&fid), NodeKind::Text, Some("Slide Number".into()), 120.0, 96.0, 160.0, 36.0);
        if let Some(n) = doc.node_mut(&num_id) {
            n.fill = Some(muted);
            n.text = Some(TextProps {
                content: format!("{:02} / {:02}", idx + 1, slides.len().max(1)),
                font_size: 24.0,
                font_weight: 500,
                line_height: 1.3,
                align: TextAlignMode::Left,
            });
        }

        let title_y = if slide.bullets.is_empty() { 380.0 } else { 196.0 };
        let title_size = if slide.bullets.is_empty() { 96.0 } else { 68.0 };
        let tid = doc.create_node(Some(&fid), NodeKind::Text, Some("Slide Title".into()), 120.0, title_y, 1680.0, 180.0);
        if let Some(n) = doc.node_mut(&tid) {
            n.fill = Some(fg);
            n.text = Some(TextProps {
                content: slide.title.clone(),
                font_size: title_size,
                font_weight: 700,
                line_height: 1.1,
                align: TextAlignMode::Left,
            });
        }

        if let Some(sub) = &slide.subtitle {
            let sub_y = title_y + if slide.bullets.is_empty() { 150.0 } else { 112.0 };
            let sid = doc.create_node(Some(&fid), NodeKind::Text, Some("Subtitle".into()), 120.0, sub_y, 1360.0, 88.0);
            if let Some(n) = doc.node_mut(&sid) {
                n.fill = Some(muted);
                n.text = Some(TextProps {
                    content: sub.clone(),
                    font_size: 34.0,
                    font_weight: 400,
                    line_height: 1.4,
                    align: TextAlignMode::Left,
                });
            }
        }

        if !slide.bullets.is_empty() {
            let cols = slide.bullets.len().min(3);
            let card_gap = 36.0;
            let total_w = 1680.0;
            let card_w = (total_w - card_gap * (cols.saturating_sub(1) as f32)) / cols.max(1) as f32;
            let base_y = 460.0;
            for (bi, bullet) in slide.bullets.iter().take(3).enumerate() {
                let cx = 120.0 + bi as f32 * (card_w + card_gap);
                let cid = doc.create_node(
                    Some(&fid),
                    NodeKind::Rect,
                    Some(format!("Point {}", bi + 1)),
                    cx,
                    base_y,
                    card_w,
                    440.0,
                );
                if let Some(n) = doc.node_mut(&cid) {
                    n.fill = Some(surface);
                    n.radius = 20.0;
                }
                let btid = doc.create_node(
                    Some(&fid),
                    NodeKind::Text,
                    Some(format!("Point {} Text", bi + 1)),
                    cx + 40.0,
                    base_y + 44.0,
                    card_w - 80.0,
                    352.0,
                );
                if let Some(n) = doc.node_mut(&btid) {
                    n.fill = Some(fg);
                    n.text = Some(TextProps {
                        content: bullet.clone(),
                        font_size: 30.0,
                        font_weight: 500,
                        line_height: 1.45,
                        align: TextAlignMode::Left,
                    });
                }
            }
        }
    }

    doc
}

pub fn presentation_starter_deck() -> DesignDocument {
    import_presentation_deck(
        "Presentation 16:9",
        &[
            SlideSpec {
                title: "Product Overview".into(),
                subtitle: Some("Design, prototype, and present directly inside Vouy Studio.".into()),
                bullets: vec![],
                dark: true,
            },
            SlideSpec {
                title: "Key Highlights".into(),
                subtitle: Some("Three pillars shipping in this release".into()),
                bullets: vec![
                    "Native Canvas\nVector, auto-layout, and instant export.".into(),
                    "Figma Import\nPaste links, JSON, or SVG directly.".into(),
                    "Live Present\nStep through 16:9 slides full-screen.".into(),
                ],
                dark: true,
            },
            SlideSpec {
                title: "Next Steps".into(),
                subtitle: Some("Questions, roadmap review, and launch checklist.".into()),
                bullets: vec![],
                dark: false,
            },
        ],
    )
}

pub fn slide_frame_ids(doc: &DesignDocument) -> Vec<String> {
    let mut frames: Vec<(String, f32, f32)> = doc
        .root_ids
        .iter()
        .filter_map(|id| {
            let n = doc.node(id)?;
            if n.kind == NodeKind::Frame && n.visible {
                Some((id.clone(), n.x, n.y))
            } else {
                None
            }
        })
        .collect();
    frames.sort_by(|a, b| {
        let row_a = (a.2 / 240.0).round() as i32;
        let row_b = (b.2 / 240.0).round() as i32;
        row_a.cmp(&row_b).then_with(|| a.1.total_cmp(&b.1))
    });
    frames.into_iter().map(|(id, _, _)| id).collect()
}


pub fn figma_api_token() -> Option<String> {
    for key in ["FIGMA_API_KEY", "FIGMA_ACCESS_TOKEN"] {
        if let Ok(v) = std::env::var(key) {
            let t = v.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

pub fn fetch_figma_rest(url: &FigmaUrl, token: &str) -> Result<DesignDocument, String> {
    let endpoint = match &url.node_id {
        Some(nid) => format!(
            "https://api.figma.com/v1/files/{}/nodes?ids={}",
            url.file_key,
            nid.replace(':', "%3A")
        ),
        None => format!("https://api.figma.com/v1/files/{}", url.file_key),
    };
    let out = crate::engine::silent_cmd("curl")
        .args(["-sS", "--fail-with-body", "-H", &format!("X-Figma-Token: {token}"), &endpoint])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Could not invoke curl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let body = String::from_utf8_lossy(&out.stdout);
        let msg = if !err.trim().is_empty() { err.trim() } else { body.trim() };
        return Err(format!("Figma API request failed: {msg}"));
    }
    let body = String::from_utf8_lossy(&out.stdout);
    import_figma_json(&body)
}

pub fn figma_mcp_prompt_for_url(url: &FigmaUrl) -> String {
    let target = match &url.node_id {
        Some(nid) => format!("file `{}` node `{}` ({})", url.file_key, nid, url.raw),
        None => format!("file `{}` ({})", url.file_key, url.raw),
    };
    if url.kind.is_presentation() {
        format!(
            "Import this Figma Slides presentation using the connected Figma MCP server: {target}. \
             Recreate each slide as a 1920x1080 frame inside a fenced ```design JSON command array with faithful layout, colors, typography, and spacing."
        )
    } else {
        format!(
            "Import this Figma design using the connected Figma MCP server: {target}. \
             Fetch its design context and recreate the exact hierarchy, colors, typography, auto-layout, and corner radii inside a fenced ```design JSON command array."
        )
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_figma_url_variants() {
        let d = parse_figma_url("https://www.figma.com/design/abc123XYZ/Landing-Page?node-id=12-34&t=foo").unwrap();
        assert_eq!(d.file_key, "abc123XYZ");
        assert_eq!(d.node_id.as_deref(), Some("12:34"));
        assert_eq!(d.kind, FigmaUrlKind::Design);

        let f = parse_figma_url("https://figma.com/file/FileKey99/Spec?node-id=1%3A2").unwrap();
        assert_eq!(f.file_key, "FileKey99");
        assert_eq!(f.node_id.as_deref(), Some("1:2"));
        assert_eq!(f.kind, FigmaUrlKind::File);

        let s = parse_figma_url("https://www.figma.com/slides/DeckKey77/Q3-Review?node-id=5-10").unwrap();
        assert_eq!(s.file_key, "DeckKey77");
        assert_eq!(s.node_id.as_deref(), Some("5:10"));
        assert_eq!(s.kind, FigmaUrlKind::Slides);
        assert!(s.kind.is_presentation());

        let b = parse_figma_url("https://www.figma.com/board/Board42/Brainstorm").unwrap();
        assert_eq!(b.file_key, "Board42");
        assert_eq!(b.node_id, None);
        assert_eq!(b.kind, FigmaUrlKind::Board);

        assert!(parse_figma_url("https://example.com/design/abc").is_none());
    }

    #[test]
    fn imports_figma_rest_json_with_hierarchy_and_styles() {
        let sample = r#"{
            "name": "Hero Spec",
            "document": {
                "type": "DOCUMENT",
                "children": [
                    {
                        "type": "CANVAS",
                        "name": "Marketing",
                        "children": [
                            {
                                "type": "FRAME",
                                "name": "Hero Card",
                                "absoluteBoundingBox": { "x": 100, "y": 100, "width": 600, "height": 320 },
                                "cornerRadius": 20,
                                "layoutMode": "VERTICAL",
                                "itemSpacing": 16,
                                "paddingTop": 24,
                                "paddingRight": 24,
                                "paddingBottom": 24,
                                "paddingLeft": 24,
                                "fills": [{ "type": "SOLID", "color": { "r": 0.08, "g": 0.08, "b": 0.08, "a": 1.0 } }],
                                "effects": [
                                    { "type": "DROP_SHADOW", "offset": { "x": 0, "y": 12 }, "radius": 32, "color": { "r": 0, "g": 0, "b": 0, "a": 0.35 } }
                                ],
                                "children": [
                                    {
                                        "type": "TEXT",
                                        "name": "Heading",
                                        "characters": "Ship faster",
                                        "absoluteBoundingBox": { "x": 124, "y": 124, "width": 320, "height": 48 },
                                        "fills": [{ "type": "SOLID", "color": { "r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0 } }],
                                        "style": { "fontSize": 36, "fontWeight": 700, "textAlignHorizontal": "LEFT" }
                                    },
                                    {
                                        "type": "RECTANGLE",
                                        "name": "CTA",
                                        "absoluteBoundingBox": { "x": 124, "y": 188, "width": 160, "height": 44 },
                                        "cornerRadius": 22,
                                        "fills": [{
                                            "type": "GRADIENT_LINEAR",
                                            "gradientStops": [
                                                { "position": 0, "color": { "r": 0.2, "g": 0.5, "b": 1.0, "a": 1.0 } },
                                                { "position": 1, "color": { "r": 0.5, "g": 0.2, "b": 1.0, "a": 1.0 } }
                                            ]
                                        }]
                                    }
                                ]
                            }
                        ]
                    }
                ]
            }
        }"#;

        let doc = import_figma_json(sample).expect("figma json should parse");
        assert_eq!(doc.name, "Hero Spec");
        assert_eq!(doc.pages[0].name, "Marketing");
        assert_eq!(doc.root_ids.len(), 1);
        let frame = doc.node(&doc.root_ids[0]).unwrap();
        assert_eq!(frame.kind, NodeKind::Frame);
        assert_eq!(frame.radius, 20.0);
        assert_eq!(frame.layout.mode, LayoutMode::Vertical);
        assert_eq!(frame.layout.gap, 16.0);
        assert!(frame.shadow.is_some());
        assert_eq!(frame.children.len(), 2);

        let text = doc.node(&frame.children[0]).unwrap();
        assert_eq!(text.kind, NodeKind::Text);
        assert_eq!(text.text.as_ref().unwrap().content, "Ship faster");
        assert_eq!(text.text.as_ref().unwrap().font_size, 36.0);
        assert_eq!(text.text.as_ref().unwrap().font_weight, 700);

        let cta = doc.node(&frame.children[1]).unwrap();
        assert_eq!(cta.kind, NodeKind::Rect);
        assert!(cta.gradient.is_some());
    }

    #[test]
    fn imports_raw_svg_into_native_nodes() {
        let svg = r##"<svg width="400" height="200" viewBox="0 0 400 200">
            <rect id="bg" x="0" y="0" width="400" height="200" rx="16" fill="#141414" />
            <circle id="dot" cx="48" cy="48" r="20" fill="#3B82F6" />
            <text id="lbl" x="84" y="54" font-size="20" font-weight="600" fill="#FFFFFF">Hello Figma</text>
            <path id="curve" d="M 20 150 L 120 120 L 240 160" stroke="#F5F5F5" stroke-width="2" fill="none" />
        </svg>"##;

        let doc = import_svg(svg).expect("svg should parse");
        assert_eq!(doc.root_ids.len(), 1);
        let frame = doc.node(&doc.root_ids[0]).unwrap();
        assert_eq!(frame.w, 400.0);
        assert_eq!(frame.h, 200.0);
        assert_eq!(frame.children.len(), 4);

        let rect = doc.node(&frame.children[0]).unwrap();
        assert_eq!(rect.kind, NodeKind::Rect);
        assert_eq!(rect.radius, 16.0);

        let circle = doc.node(&frame.children[1]).unwrap();
        assert_eq!(circle.kind, NodeKind::Ellipse);
        assert_eq!(circle.w, 40.0);

        let text = doc.node(&frame.children[2]).unwrap();
        assert_eq!(text.kind, NodeKind::Text);
        assert_eq!(text.text.as_ref().unwrap().content, "Hello Figma");

        let vec = doc.node(&frame.children[3]).unwrap();
        assert_eq!(vec.kind, NodeKind::Vector);
        assert_eq!(vec.vector.as_ref().unwrap().points.len(), 3);
    }

    #[test]
    fn builds_presentation_deck_and_orders_slides() {
        let deck = presentation_starter_deck();
        let slides = slide_frame_ids(&deck);
        assert_eq!(slides.len(), 3);
        let s1 = deck.node(&slides[0]).unwrap();
        assert_eq!(s1.w, SLIDE_W);
        assert_eq!(s1.h, SLIDE_H);
    }

    #[test]
    fn detects_clipboard_formats() {
        assert!(matches!(
            detect_clipboard("https://www.figma.com/design/abc123/App?node-id=1-2"),
            Some(ClipboardDesign::FigmaUrl(_))
        ));
        assert!(matches!(
            detect_clipboard("<svg width=\"100\" height=\"100\"><rect width=\"50\" height=\"50\"/></svg>"),
            Some(ClipboardDesign::Svg(_))
        ));
        assert!(matches!(
            detect_clipboard("<design name=\"Test\"><frame name=\"A\" w=\"100\" h=\"100\"/></design>"),
            Some(ClipboardDesign::DesignXml(_))
        ));
        assert!(matches!(
            detect_clipboard(r#"{"type":"FRAME","name":"Card","width":200,"height":100}"#),
            Some(ClipboardDesign::FigmaJson(_))
        ));
    }
}
