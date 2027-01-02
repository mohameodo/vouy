use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use gpui::{ClipboardItem, Context, prelude::*, div, px};

use super::looks;
use super::model::{DesignDocument, NodeKind};
use super::sketch;
use crate::app::VouyApp;
use crate::i18n::tr;
use crate::theme::Theme;

const MOST: usize = 90_000;

#[derive(Clone, Copy, PartialEq)]
pub enum To {
    Vouy,
    Crew,
    Anyone,
}

fn short(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn inside(doc: &DesignDocument, of: &[String]) -> Vec<String> {
    let mut all = of.to_vec();
    let mut at = 0;
    while at < all.len() {
        all.extend(doc.node(&all[at]).map(|n| n.children.clone()).unwrap_or_default());
        at += 1;
    }
    all
}

fn tokens(doc: &DesignDocument, ids: &[String]) -> String {
    let mut colors: HashMap<String, (usize, usize)> = HashMap::new();
    let mut type_: HashMap<String, (usize, String, i32)> = HashMap::new();
    let (mut gaps, mut rounds): (BTreeMap<i32, usize>, BTreeMap<i32, usize>) = Default::default();
    for n in ids.iter().filter_map(|i| doc.node(i)).filter(|n| n.visible) {
        if let Some(c) = n.fill.filter(|_| n.gradient.is_none() && n.image_src.is_none()) {
            let e = colors.entry(c.to_hex()).or_default();
            if n.kind == NodeKind::Text { e.0 += 1 } else { e.1 += 1 }
        }
        if let Some(s) = n.stroke {
            colors.entry(s.color.to_hex()).or_default().1 += 1;
        }
        if let Some(t) = &n.text {
            let key = format!("{} {}px weight {} line {}", n.more.font.family(), short(t.font_size), n.weight(), short(t.line_height));
            let e = type_.entry(key).or_insert((0, n.name.clone(), (t.font_size * 10.0) as i32));
            e.0 += 1;
        }
        if n.kind == NodeKind::Frame && n.layout.gap > 0.0 && n.children.len() > 1 && n.layout.mode != super::model::LayoutMode::Free {
            *gaps.entry(n.layout.gap.round() as i32).or_default() += 1;
        }
        if n.radius > 0.0 {
            *rounds.entry(n.radius.round() as i32).or_default() += 1;
        }
    }
    let mut colors: Vec<_> = colors.into_iter().collect();
    colors.sort_by(|a, b| (b.1.0 + b.1.1).cmp(&(a.1.0 + a.1.1)).then(a.0.cmp(&b.0)));
    let mut type_: Vec<_> = type_.into_iter().collect();
    type_.sort_by(|a, b| b.1.2.cmp(&a.1.2).then(a.0.cmp(&b.0)));
    let mut out = String::from("## Colors\n");
    for (c, (text, shape)) in colors.into_iter().take(16) {
        out.push_str(&match (text, shape) {
            (t, 0) => format!("{c} text x{t}\n"),
            (0, s) => format!("{c} surfaces x{s}\n"),
            (t, s) => format!("{c} text x{t}, surfaces x{s}\n"),
        });
    }
    out.push_str("## Type\n");
    for (t, (n, name, _)) in type_.into_iter().take(12) {
        out.push_str(&format!("{t} x{n}, like '{}'\n", name.replace('\n', " ").chars().take(28).collect::<String>()));
    }
    let list = |m: &BTreeMap<i32, usize>| m.keys().map(i32::to_string).collect::<Vec<_>>().join(" ");
    if !gaps.is_empty() {
        out.push_str(&format!("## Gaps\n{}\n", list(&gaps)));
    }
    if !rounds.is_empty() {
        out.push_str(&format!("## Corners\n{}\n", list(&rounds)));
    }
    out
}

fn painted(doc: &DesignDocument, ids: &[String], folder: &Path) -> String {
    let mut out = String::new();
    for n in ids.iter().filter_map(|i| doc.node(i)).filter(|n| n.visible && looks::has(n) && !looks::wants_behind(doc, n)).take(24) {
        let Some(one) = looks::alone(doc, &n.id) else { continue };
        let Ok((pic, b)) = looks::paint(one, None, 2.0, 2400.0, 0.0) else { continue };
        let name: String = n.name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(32).collect();
        let path = folder.join(format!("{}-{}.png", name.trim_matches('-'), n.id));
        if pic.save(&path).is_ok() {
            let room = if b.x < -0.5 { format!(", {} px of room on each side", short(-b.x)) } else { String::new() };
            out.push_str(&format!("'{}' is ready at {}{room}\n", n.name, path.display()));
        }
    }
    if out.is_empty() { out } else { format!("## Layers with an effect, painted at 2x\n{out}") }
}

pub fn spec(doc: &DesignDocument, of: &[String], folder: Option<&Path>) -> String {
    let of = if of.is_empty() { &doc.root_ids } else { of };
    let ids = inside(doc, of);
    let layers = (0..=20).rev().map(|d| sketch::tell(doc, of, d, false)).find(|t| t.len() <= MOST).unwrap_or_default();
    let painted = folder.map(|f| painted(doc, &ids, f)).unwrap_or_default();
    format!("# {}\n{}{painted}## Layers\n{layers}", doc.name, tokens(doc, &ids))
}

pub fn folder(doc: &DesignDocument) -> PathBuf {
    let safe: String = doc.id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    DesignDocument::storage_dir().join("build").join(safe)
}

#[derive(Clone)]
pub struct Card {
    pub name: String,
    pub picture: Option<PathBuf>,
}

static CARDS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<PathBuf, Card>>> = std::sync::LazyLock::new(Default::default);

pub fn card(path: &Path) -> Option<Card> {
    if path.file_name()? != "design.md" || path.parent()?.parent()? != DesignDocument::storage_dir().join("build") {
        return None;
    }
    let mut seen = CARDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = seen.get(path) {
        return Some(c.clone());
    }
    let dir = path.parent()?;
    let picture = Some(dir.join("design.png")).filter(|p| p.is_file());
    let card = Card { name: std::fs::read_to_string(dir.join("name.txt")).ok()?, picture };
    seen.insert(path.to_path_buf(), card.clone());
    Some(card)
}

pub fn save(doc: &DesignDocument, of: &[String]) -> Result<(PathBuf, String), String> {
    let dir = folder(doc);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = spec(doc, of, Some(&dir));
    let path = dir.join("design.md");
    std::fs::write(&path, format!("{}\n{text}", include_str!("guides/build.md"))).map_err(|e| e.to_string())?;
    let one = if let [one] = of { doc.node(one) } else { None };
    let shot = dir.join("design.png");
    let _ = super::craft::picture(doc, one.map(|n| n.id.as_str()), 1.0, 900.0).map(|p| p.save(&shot));
    let _ = std::fs::write(dir.join("name.txt"), one.map_or(&doc.name, |n| &n.name));
    CARDS.lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
    Ok((path, text))
}

pub fn for_crew(id: &str) -> Result<String, String> {
    let doc = DesignDocument::load(id).ok_or_else(|| format!("There is no design {id:?}."))?;
    let (path, text) = save(&doc, &[])?;
    let text = if text.len() > 24_000 { format!("Read it in {}", path.display()) } else { text };
    Ok(format!("\n\nBuild it from this design. How to read it is in {}\n\n{text}", path.display()))
}

impl VouyApp {
    pub(crate) fn design_card(&self, i: usize, path: String, card: Card, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = *Theme::get(cx);
        let group = gpui::SharedString::from(format!("design-card-{i}"));
        div()
            .id(("design-card", i))
            .group(group.clone())
            .relative()
            .p(px(6.0))
            .pr(px(34.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .rounded(px(16.0))
            .bg(t.hover)
            .child(
                div().w(px(76.0)).h(px(54.0)).flex_none().rounded(px(10.0)).overflow_hidden().bg(t.hover).children(card.picture.map(|p| gpui::img(p).size_full().object_fit(gpui::ObjectFit::Contain))),
            )
            .child(
                div()
                    .min_w_0()
                    .max_w(px(220.0))
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(div().truncate().text_size(px(13.0)).font_weight(gpui::FontWeight::MEDIUM).text_color(t.text).child(card.name))
                    .child(div().text_size(px(12.0)).text_color(t.muted).child(tr("Design"))),
            )
            .child(
                crate::ui::icon_button(("design-card-x", i), "close", 11.0, cx, cx.listener(move |this, _, _, cx| {
                    this.attachments.retain(|a| *a != path);
                    cx.notify();
                }))
                .absolute()
                .top(px(6.0))
                .right(px(6.0))
                .size(px(22.0))
                .rounded_full()
                .invisible()
                .group_hover(group, |s| s.visible()),
            )
            .into_any_element()
    }

    pub(super) fn hand_over(&mut self, to: To, cx: &mut Context<Self>) {
        let w = self.design.workspace.read(cx);
        if w.doc.nodes.is_empty() {
            return self.show_design_toast(tr("There is nothing to build yet"), cx);
        }
        let doc = w.doc.light();
        let of: Vec<String> = w.export_scope().into_iter().collect();
        let name = of.first().and_then(|i| doc.node(i)).map_or(doc.name.clone(), |n| n.name.clone());
        cx.spawn(async move |this, cx| {
            let made = cx.background_executor().spawn(async move { save(&doc, &of) }).await;
            let _ = this.update(cx, |this, cx| {
                let (path, text) = match made {
                    Ok(m) => m,
                    Err(e) => return this.show_design_toast(e, cx),
                };
                if to == To::Anyone {
                    cx.write_to_clipboard(ClipboardItem::new_string(format!("{}\n{text}", include_str!("guides/build.md"))));
                    return this.show_design_toast(tr("Copied. Paste it in any chat that writes code."), cx);
                }
                let ask = if to == To::Crew {
                    crate::tf!("Build the design \"{name}\" in this project. Read {path} first.", name = name, path = path.display())
                } else {
                    tr("Build this design in this project.")
                };
                let input = if to == To::Crew {
                    this.open_crew(cx);
                    this.crew.input()
                } else {
                    this.new_thread(cx);
                    this.attachments = vec![path.display().to_string()];
                    this.input.clone()
                };
                input.update(cx, |i, cx| i.set_text(ask, cx));
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_design_becomes_a_short_spec() {
        let mut doc = DesignDocument::empty("Bakery");
        doc.apply_batch(sketch::commands("frame 'Page' 1440x900 fill=#F4EFE6\n  text 'Bread' size=96 font=serif color=#22201C\n  frame 'Order' row gap=12 pad=14,24 r=12 fill=#22201C\n    text 'Order now' size=16 color=#F4EFE6\n    text 'Warm until 9' size=13 color=#F4EFE6\n  rect 'Poster' 300x300 fill=#E4572E fx='Grain'").unwrap(), &mut vec![]);
        let dir = std::env::temp_dir().join("vouy-spec-test");
        std::fs::create_dir_all(&dir).unwrap();
        let s = spec(&doc, &[], Some(&dir));
        for part in ["# Bakery", "#22201C text x1, surfaces x1", "size=96", "Instrument Serif 96px", "## Gaps\n12", "'Poster' is ready at", "row gap=12 pad=14,24"] {
            assert!(s.contains(part), "{part}\n{s}");
        }
        assert!(!s.contains("frame-") && s.len() < 1500, "{}\n{s}", s.len());
    }
}
