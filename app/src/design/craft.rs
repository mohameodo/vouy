
use std::sync::{Arc, OnceLock};

use resvg::{tiny_skia, usvg};

use super::extras::Font;
use super::model::{DesignDocument, NodeKind, Rect2};

const REGULAR: [u16; 95] = [250, 213, 346, 478, 629, 802, 620, 178, 274, 274, 430, 558, 201, 419, 201, 480, 663, 384, 619, 613, 615, 626, 593, 524, 604, 593, 297, 297, 544, 540, 544, 559, 906, 668, 680, 703, 694, 603, 590, 700, 713, 270, 597, 640, 580, 877, 743, 739, 650, 733, 672, 640, 552, 689, 667, 945, 606, 576, 544, 347, 455, 347, 426, 557, 248, 551, 595, 546, 595, 561, 395, 594, 581, 244, 260, 590, 267, 877, 581, 573, 595, 595, 379, 520, 392, 575, 536, 819, 585, 537, 537, 389, 264, 389, 523];
const BOLD: [u16; 95] = [228, 257, 390, 589, 670, 825, 706, 203, 323, 323, 422, 570, 236, 417, 236, 522, 693, 449, 653, 650, 656, 671, 627, 544, 664, 631, 311, 311, 550, 552, 550, 591, 962, 730, 703, 734, 716, 622, 604, 738, 721, 300, 627, 689, 589, 915, 750, 776, 672, 769, 697, 681, 599, 703, 730, 1015, 688, 631, 594, 390, 501, 390, 461, 561, 278, 594, 634, 598, 634, 605, 447, 634, 611, 281, 331, 647, 313, 900, 611, 618, 634, 634, 425, 570, 445, 607, 609, 849, 650, 586, 583, 408, 294, 408, 523];

const INTER: [u16; 95] = [281, 288, 466, 633, 642, 982, 644, 300, 365, 365, 501, 662, 288, 460, 288, 360, 631, 407, 610, 618, 646, 593, 620, 566, 619, 620, 288, 302, 662, 662, 662, 511, 966, 690, 654, 730, 722, 601, 590, 746, 743, 269, 571, 672, 565, 903, 753, 765, 639, 765, 644, 642, 646, 744, 690, 985, 682, 679, 629, 365, 360, 365, 471, 456, 323, 562, 612, 571, 612, 583, 370, 613, 591, 242, 242, 549, 242, 876, 591, 600, 612, 612, 376, 528, 327, 591, 562, 818, 546, 562, 552, 426, 333, 426, 662];
const INTER_BOLD: [u16; 95] = [237, 338, 551, 649, 655, 1016, 672, 339, 377, 377, 559, 679, 334, 468, 334, 388, 674, 431, 629, 646, 676, 622, 649, 582, 651, 649, 334, 343, 679, 679, 679, 560, 1016, 747, 662, 740, 722, 607, 587, 750, 747, 281, 584, 719, 565, 932, 762, 771, 648, 777, 657, 655, 667, 732, 747, 1038, 738, 731, 664, 377, 388, 377, 487, 476, 365, 581, 630, 588, 630, 596, 398, 632, 623, 271, 271, 580, 271, 913, 623, 613, 630, 630, 407, 560, 366, 623, 600, 850, 580, 602, 573, 469, 372, 469, 679];
const SERIF: [u16; 95] = [170, 237, 371, 635, 417, 590, 579, 233, 340, 340, 444, 531, 217, 430, 213, 258, 460, 249, 404, 371, 393, 382, 404, 364, 433, 402, 213, 217, 531, 531, 531, 317, 660, 457, 478, 480, 530, 453, 408, 521, 546, 249, 249, 496, 413, 665, 540, 540, 466, 540, 513, 407, 461, 536, 457, 651, 546, 477, 427, 325, 258, 325, 433, 376, 354, 399, 443, 339, 457, 355, 288, 402, 470, 223, 215, 451, 220, 704, 470, 408, 444, 442, 318, 308, 259, 454, 393, 597, 385, 401, 353, 318, 252, 318, 531];
const DISPLAY: [u16; 95] = [210, 264, 315, 690, 452, 781, 585, 178, 305, 305, 430, 460, 198, 450, 234, 417, 588, 322, 453, 455, 537, 534, 503, 451, 490, 493, 274, 238, 532, 470, 532, 526, 880, 620, 616, 690, 688, 601, 565, 721, 720, 280, 537, 631, 570, 880, 720, 740, 606, 740, 642, 541, 550, 695, 600, 1036, 616, 590, 650, 343, 417, 347, 587, 790, 411, 569, 584, 546, 584, 535, 347, 538, 566, 224, 224, 518, 230, 890, 554, 562, 569, 584, 330, 441, 354, 554, 494, 771, 510, 505, 498, 419, 270, 419, 264];
const SCRIPT: [u16; 95] = [217, 257, 353, 659, 548, 796, 682, 196, 437, 413, 515, 442, 216, 290, 263, 311, 546, 317, 492, 514, 476, 517, 500, 464, 499, 489, 267, 276, 358, 515, 362, 441, 688, 668, 641, 497, 663, 459, 459, 578, 665, 375, 536, 601, 379, 787, 668, 665, 573, 665, 601, 570, 481, 716, 615, 962, 620, 620, 542, 400, 362, 400, 421, 444, 201, 526, 444, 384, 525, 384, 267, 507, 505, 267, 240, 518, 267, 752, 505, 439, 468, 486, 376, 382, 267, 505, 414, 661, 522, 486, 428, 352, 532, 352, 431];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Face {
    pub font: Font,
    pub size: f32,
    pub weight: u16,
    pub line: f32,
    pub track: f32,
}

impl Face {
    fn reach(&self) -> (f32, f32) {
        match self.font {
            Font::Sans => (1.005, 0.295),
            Font::Inter => (0.96875, 0.2412),
            Font::Serif => (0.990, 0.310),
            Font::Display => (0.925, 0.275),
            Font::Script => (1.000, 0.250),
            Font::Mono => (1.005, 0.295),
        }
    }

    fn width_of_space(&self) -> f32 {
        match self.font {
            Font::Sans => REGULAR[0] as f32,
            Font::Inter => INTER[0] as f32,
            Font::Serif => SERIF[0] as f32,
            Font::Display => DISPLAY[0] as f32,
            Font::Script => SCRIPT[0] as f32,
            Font::Mono => 600.0,
        }
    }

    pub fn width(&self, s: &str) -> f32 {
        let heavy = (self.weight.clamp(400, 700) - 400) as f32 / 300.0;
        let ems: f32 = s
            .chars()
            .map(|c| match (c as usize).checked_sub(32).filter(|i| *i < 95) {
                Some(i) => match self.font {
                    Font::Sans => REGULAR[i] as f32 + (BOLD[i] as f32 - REGULAR[i] as f32) * heavy,
                    Font::Inter => INTER[i] as f32 + (INTER_BOLD[i] as f32 - INTER[i] as f32) * heavy,
                    Font::Serif => SERIF[i] as f32,
                    Font::Display => DISPLAY[i] as f32,
                    Font::Script => SCRIPT[i] as f32,
                    Font::Mono => 600.0,
                },
                None if c == '\u{a0}' => return self.width_of_space(),
                None if (c as u32) >= 0x1100 => 1000.0,
                None => 600.0,
            })
            .sum();
        ems * self.size / 1000.0 + s.chars().count() as f32 * self.size * self.track / 100.0
    }

    pub fn baseline(&self) -> f32 {
        let (up, down) = self.reach();
        (self.size * self.line - self.size * (up + down)) * 0.5 + self.size * up
    }
}

pub fn wrap(content: &str, face: &Face, w: Option<f32>) -> Vec<String> {
    let Some(w) = w else { return content.split('\n').map(str::to_string).collect() };
    let mut out = vec![];
    for para in content.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && face.width(&longer) > w + 0.5 {
                out.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = longer;
            }
        }
        out.push(line);
    }
    out
}

pub fn text_size(content: &str, face: &Face, w: Option<f32>) -> [f32; 2] {
    let lines = wrap(content, face, w);
    let widest = lines.iter().map(|l| face.width(l)).fold(0.0, f32::max);
    let pad = (face.size * 0.15).max(3.0);
    [w.unwrap_or((widest + pad).ceil()), (lines.len() as f32 * face.size * face.line).ceil()]
}

fn luminance(rgb: u32) -> f32 {
    let ch = |s: u32| {
        let v = ((rgb >> s) & 0xff) as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
}

pub fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn audit(doc: &DesignDocument) -> Vec<String> {
    let order = doc.paint_order();
    let boxes: Vec<(usize, &str, Rect2)> = order.iter().enumerate().filter_map(|(i, id)| Some((i, id.as_str(), doc.world_rect(id)?))).collect();
    let inside = |id: &str, of: &str| {
        let mut cur = doc.node(id).and_then(|n| n.parent.as_deref());
        for _ in 0..64 {
            match cur {
                Some(p) if p == of => return true,
                Some(p) => cur = doc.node(p).and_then(|n| n.parent.as_deref()),
                None => break,
            }
        }
        false
    };
    let (mut bad, mut soft) = (vec![], vec![]);
    for (at, id, r) in &boxes {
        let Some(n) = doc.node(id) else { continue };
        if let Some(p) = n.parent.as_deref().and_then(|p| doc.node(p)) {
            let out = [(-n.x, "left"), (-n.y, "top"), (n.x + n.w - p.w, "right"), (n.y + n.h - p.h, "bottom")];
            let sides: Vec<String> = out.iter().filter(|(d, _)| *d > 1.5).map(|(d, s)| format!("{} px past the {s}", d.round())).collect();
            if !sides.is_empty() && matches!(n.kind, NodeKind::Text | NodeKind::Frame) {
                bad.push(format!("{id} \"{}\" sticks out of {} \"{}\": {}", n.name, p.id, p.name, sides.join(", ")));
            }
        }
        if n.parent.is_none() && n.kind != NodeKind::Line
            && let Some((_, board, _)) = boxes.iter().find(|(before, b, br)| {
                before < at && doc.node(b).is_some_and(|b| b.parent.is_none() && b.kind == NodeKind::Frame) && r.w * r.h < br.w * br.h * 0.9 && br.contains(r.center())
            })
        {
            bad.push(format!("{id} \"{}\" lies on {board} but is not in it: move it there with parent={board}", n.name));
        }
        if let Some(l) = n.more.link.as_ref().filter(|l| !l.contains(':') && doc.node(l).is_none()) {
            bad.push(format!("{id} \"{}\" links to {l}, which is not on this page", n.name));
        }
        if n.kind == NodeKind::Frame && n.layout.mode == super::model::LayoutMode::Free {
            let kids: Vec<_> = n.children.iter().filter_map(|c| doc.node(c)).filter(|c| matches!(c.kind, NodeKind::Text | NodeKind::Frame)).collect();
            if let Some((a, b)) = kids.iter().enumerate().find_map(|(i, a)| kids[i + 1..].iter().find(|b| (0.6..3.0).contains(&(a.x - b.x).abs()) && (a.x + a.w - b.x - b.w).abs() > 0.6).map(|b| (a, b))) {
                soft.push(format!("{} \"{}\" and {} \"{}\" almost line up on the left: x {} and {}", a.id, a.name, b.id, b.name, a.x, b.x));
            }
        }
        if n.kind == NodeKind::Image && n.image_src.is_none() {
            soft.push(format!("{id} \"{}\" is an image without image_src", n.name));
        }
        let Some(t) = n.text.as_ref().filter(|_| n.kind == NodeKind::Text) else { continue };
        let Some(need) = n.words_height() else { continue };
        if need > n.h + t.font_size * 0.4 {
            bad.push(format!("{id} \"{}\" needs height {need} but has {}", n.name, n.h.round()));
        }
        let widest = n.face().map_or(0.0, |f| n.words().split_whitespace().map(|w| text_size(w, &f, None)[0]).fold(0.0, f32::max));
        if widest > n.w + 2.0 {
            bad.push(format!("{id} \"{}\" has a word {widest} wide in a box of {}", n.name, n.w.round()));
        }
        if t.font_size < 11.0 {
            soft.push(format!("{id} \"{}\" is {} px, hard to read", n.name, t.font_size));
        }
        let mid = r.center();
        let under = boxes[..*at].iter().rev().filter(|(_, _, b)| b.contains(mid)).filter_map(|(_, b, _)| doc.node(b)).find(|b| {
            b.kind == NodeKind::Image || (b.kind != NodeKind::Text && b.opacity > 0.5 && (b.gradient.is_some() || b.fill.is_some_and(|c| c.a > 0.5)))
        });
        if let (Some(ink), Some(b)) = (n.fill, under)
            && b.kind != NodeKind::Image
            && let Some(back) = b.gradient.map(|g| g.from).or(b.fill)
        {
            let (got, want) = (contrast(ink.rgb, back.rgb), if t.font_size >= 24.0 { 3.0 } else { 4.5 });
            if got < want {
                bad.push(format!("{id} \"{}\" has contrast {got:.1} on {} \"{}\", needs {want}", n.name, b.id, b.name));
            }
        }
        for (_, other, o) in boxes.iter().filter(|(i, ..)| i > at) {
            let Some(m) = doc.node(other).filter(|m| m.kind == NodeKind::Text) else { continue };
            let (ow, oh) = (r.right().min(o.right()) - r.x.max(o.x), r.bottom().min(o.bottom()) - r.y.max(o.y));
            if ow > 4.0 && oh > 4.0 && !inside(other, id) {
                bad.push(format!("text {id} \"{}\" overlaps text {other} \"{}\"", n.name, m.name));
            }
        }
    }
    bad.extend(soft);
    let more = bad.len().saturating_sub(14);
    bad.truncate(14);
    if more > 0 {
        bad.push(format!("and {more} more"));
    }
    bad
}

pub const FONTS: [&str; 13] = ["Inter-Regular", "Inter-Medium", "Inter-SemiBold", "Inter-Bold", "Geist-Regular", "Geist-Medium", "Geist-SemiBold", "Geist-Bold", "GeistMono-Regular", "GeistMono-Medium", "InstrumentSerif-Regular", "Syne", "Lobster-Regular"];

fn options() -> &'static usvg::Options<'static> {
    static OPTIONS: OnceLock<usvg::Options<'static>> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        let mut o = usvg::Options { font_family: "Geist".into(), ..Default::default() };
        let fonts = Arc::make_mut(&mut o.fontdb);
        for name in FONTS {
            if let Some(f) = crate::assets::Assets::get(&format!("fonts/{name}.ttf")) {
                fonts.load_font_data(f.data.into_owned());
            }
        }
        o
    })
}

pub fn picture(doc: &DesignDocument, id: Option<&str>, scale: f32, max: f32) -> Result<image::RgbaImage, String> {
    let flat = super::looks::bake(doc, scale, 0.0);
    draw(&super::export::to_svg_whole(&flat, id), scale, max)
}

pub fn draw(svg: &str, scale: f32, max: f32) -> Result<image::RgbaImage, String> {
    let tree = usvg::Tree::from_str(svg, options()).map_err(|e| e.to_string())?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let scale = scale.min(max / w.max(h));
    let (pw, ph) = (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1));
    let mut map = tiny_skia::Pixmap::new(pw, ph).ok_or("The design is too big to draw.")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(pw as f32 / w, ph as f32 / h), &mut map.as_mut());
    let bytes = map.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    image::RgbaImage::from_raw(pw, ph, bytes).ok_or_else(|| "The design could not be drawn.".into())
}

pub fn encode(img: &image::RgbaImage, format: image::ImageFormat) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(vec![]);
    let done = if format == image::ImageFormat::Jpeg {
        flat(img).write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92))
    } else {
        img.write_to(&mut out, format)
    };
    done.map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn flat(img: &image::RgbaImage) -> image::RgbImage {
    image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b, a] = img.get_pixel(x, y).0;
        let on = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
        image::Rgb([on(r), on(g), on(b)])
    })
}

pub fn pdf(pages: &[(image::RgbaImage, f32, f32)]) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut at = vec![];
    let object = |out: &mut Vec<u8>, at: &mut Vec<usize>, head: String, body: Option<&[u8]>| {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{head}\n", at.len()).bytes());
        if let Some(b) = body {
            out.extend(b"stream\n");
            out.extend(b);
            out.extend(b"\nendstream\n");
        }
        out.extend(b"endobj\n");
    };
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + i * 3)).collect();
    object(&mut out, &mut at, "<< /Type /Catalog /Pages 2 0 R >>".into(), None);
    object(&mut out, &mut at, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()), None);
    for (i, (img, w, h)) in pages.iter().enumerate() {
        let n = 3 + i * 3;
        object(&mut out, &mut at, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R /Resources << /XObject << /I {} 0 R >> >> >>", n + 1, n + 2), None);
        let draw = format!("q {w} 0 0 {h} 0 0 cm /I Do Q");
        object(&mut out, &mut at, format!("<< /Length {} >>", draw.len()), Some(draw.as_bytes()));
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
        z.write_all(flat(img).as_raw()).map_err(|e| e.to_string())?;
        let data = z.finish().map_err(|e| e.to_string())?;
        object(&mut out, &mut at, format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>", img.width(), img.height(), data.len()), Some(&data));
    }
    let start = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for o in &at {
        out.extend(format!("{o:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", at.len() + 1).bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page() -> DesignDocument {
        let mut d = DesignDocument::empty("T");
        let mut made = vec![];
        let res = d.apply_batch(
            vec![
                json!({"action": "create", "kind": "frame", "name": "Page", "x": 0, "y": 0, "w": 400, "h": 300, "fill": "#101010"}),
                json!({"action": "create", "kind": "text", "parent": "$0", "name": "Title", "x": 24, "y": 24, "w": 200, "text": "A title that needs more than one line", "font_size": 32, "font_weight": 700, "fill": "#F5F5F5"}),
            ],
            &mut made,
        );
        assert!(res.iter().all(Result::is_ok), "{res:?}");
        d
    }

    #[test]
    fn words_get_the_room_they_need() {
        let d = page();
        let title = d.nodes.iter().find(|n| n.name == "Title").unwrap();
        assert!(title.h > 32.0 * 1.35 * 2.5, "{}", title.h);
        assert!(audit(&d).is_empty(), "{:?}", audit(&d));
    }

    #[test]
    fn a_bad_layout_is_named() {
        let mut d = page();
        let id = d.nodes[1].id.clone();
        d.apply_agent_command(&json!({"action": "update", "id": id, "x": 290, "fill": "#222222"})).unwrap();
        let said = audit(&d).join("\n");
        assert!(said.contains("past the right") && said.contains("contrast"), "{said}");
    }

    #[test]
    fn draws_and_exports() {
        let d = page();
        let img = picture(&d, Some(&d.root_ids[0]), 2.0, 4000.0).unwrap();
        assert_eq!(img.dimensions(), (800, 600));
        assert!(img.pixels().any(|p| p.0[0] > 200));
        let doc = pdf(&[(img.clone(), 400.0, 300.0), (img.clone(), 400.0, 300.0)]).unwrap();
        assert!(doc.starts_with(b"%PDF") && doc.ends_with(b"%%EOF\n"));
        assert!(encode(&img, image::ImageFormat::Png).unwrap().starts_with(b"\x89PNG"));
        assert!(encode(&img, image::ImageFormat::Jpeg).unwrap().starts_with(&[0xff, 0xd8]));
    }
}
