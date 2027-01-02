
use std::time::SystemTime;

use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

use super::RenameTarget;
use super::model::{DesignDocument, NodeKind, Template};
use crate::app::VouyApp;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::ui::{button, icon_button, pill};

const CARD_W: f32 = 220.0;
const THUMB_H: f32 = 140.0;

const TEMPLATES: [(Template, &str, &str); 5] = [
    (Template::Blank, "Blank Canvas", "Empty page"),
    (Template::Desktop, "Desktop Landing", "1200 wide hero"),
    (Template::Mobile, "Mobile App", "390 × 844 screen"),
    (Template::UiKit, "UI Kit", "Buttons and cards"),
    (Template::Presentation, "Presentation 16:9", "1920 × 1080 slides"),
];

pub(super) fn edited(at: SystemTime) -> String {
    let secs = SystemTime::now().duration_since(at).map(|d| d.as_secs()).unwrap_or(0);
    let days = secs / 86400;
    match (secs, days) {
        (0..60, _) => tr("Edited just now"),
        (60..120, _) => tr("Edited 1 minute ago"),
        (120..3600, _) => crate::tf!("Edited {n} minutes ago", n = secs / 60),
        (3600..7200, _) => tr("Edited 1 hour ago"),
        (_, 0) => crate::tf!("Edited {n} hours ago", n = secs / 3600),
        (_, 1) => tr("Edited yesterday"),
        (_, 2..7) => crate::tf!("Edited {n} days ago", n = days),
        (_, 7..14) => tr("Edited 1 week ago"),
        (_, 14..30) => crate::tf!("Edited {n} weeks ago", n = days / 7),
        (_, 30..60) => tr("Edited 1 month ago"),
        (_, 60..365) => crate::tf!("Edited {n} months ago", n = (days / 30).min(11)),
        (_, 365..730) => tr("Edited 1 year ago"),
        _ => crate::tf!("Edited {n} years ago", n = days / 365),
    }
}

fn thumbnail(doc: &DesignDocument, w: f32, h: f32, t: &Theme) -> gpui::Div {
    let base = div().relative().w(px(w)).h(px(h)).flex_none().overflow_hidden().rounded(px(12.0)).bg(t.field);
    let Some(bounds) = doc.content_bounds() else { return base };
    let pad = 14.0;
    let s = ((w - pad * 2.0) / bounds.w.max(1.0)).min((h - pad * 2.0) / bounds.h.max(1.0));
    let ox = (w - bounds.w * s) * 0.5 - bounds.x * s;
    let oy = (h - bounds.h * s) * 0.5 - bounds.y * s;
    let mut out = base;
    for id in doc.paint_order().into_iter().take(80) {
        let Some(n) = doc.node(&id) else { continue };
        if !doc.is_effectively_visible(&id) || n.kind == NodeKind::Vector {
            continue;
        }
        let Some(r) = doc.world_rect(&id) else { continue };
        let (rw, rh) = (r.w * s, r.h * s);
        if rw < 1.0 || rh < 1.0 {
            continue;
        }
        let fill = match (n.fill, n.kind) {
            (Some(c), NodeKind::Text) => c.to_hsla(0.55 * n.opacity),
            (Some(c), _) => c.to_hsla(n.opacity),
            (None, NodeKind::Frame) => t.composer,
            (None, _) => continue,
        };
        let (rh, top) = if n.kind == NodeKind::Text { ((rh * 0.35).max(2.0), r.y * s + rh * 0.3) } else { (rh, r.y * s) };
        let el = div().absolute().left(px(ox + r.x * s)).top(px(oy + top)).w(px(rw)).h(px(rh)).bg(fill);
        out = out.child(match n.kind {
            NodeKind::Ellipse => el.rounded_full(),
            NodeKind::Text => el.rounded(px(1.5)),
            _ => el.rounded(px((n.radius * s).min(rw.min(rh) * 0.5))),
        });
    }
    out
}

impl VouyApp {
    pub(super) fn load_hub_pics(&mut self, cx: &mut Context<Self>) {
        let have = &self.design.hub_pics;
        let templates = TEMPLATES.iter().filter(|(_, n, _)| !have.contains_key(*n)).map(|(k, n, _)| (n.to_string(), SystemTime::UNIX_EPOCH, DesignDocument::from_template(*k)));
        let saved = self.design.hub.iter().filter(|(d, at)| have.get(&d.id).is_none_or(|(when, _)| when != at)).map(|(d, at)| (d.id.clone(), *at, d.light()));
        let todo: Vec<_> = templates.chain(saved).collect();
        cx.spawn(async move |this, cx| {
            for (key, at, doc) in todo {
                let pic = cx.background_executor().spawn(async move { super::craft::picture(&doc, None, 1.0, 640.0).ok().map(|mut p| super::kit::on_screen(&mut p)) }).await;
                let Some(pic) = pic else { continue };
                let _ = this.update(cx, |this, cx| {
                    this.design.hub_pics.insert(key, (at, pic));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn copy_saved_design(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(mut doc) = DesignDocument::load(id) else { return };
        doc.id = DesignDocument::fresh_id();
        doc.name = crate::tf!("{name} copy", name = doc.name);
        if let Err(e) = doc.save_to_disk() {
            return self.show_design_toast(e.to_string(), cx);
        }
        self.refresh_design_hub(cx);
        cx.notify();
    }

    fn hub_thumb(&self, key: &str, doc: &DesignDocument, h: f32, t: &Theme) -> AnyElement {
        let tile = div().w_full().h(px(h)).rounded(px(12.0)).overflow_hidden();
        match self.design.hub_pics.get(key) {
            Some((_, pic)) if !doc.nodes.is_empty() => tile
                .bg(t.field)
                .flex()
                .items_center()
                .justify_center()
                .child(crate::ui::appear(SharedString::from(format!("dh-pic-{key}")), super::kit::fitted(pic, 126.0_f32.max(h * 1.3), h - 24.0), 0.0))
                .into_any_element(),
            _ if doc.nodes.is_empty() => tile.bg(t.field).flex().items_center().justify_center().child(crate::ui::icon("design-frame", 20.0, t.faint)).into_any_element(),
            _ => tile.bg(t.field).flex().justify_center().child(thumbnail(doc, CARD_W - 12.0, h, t)).into_any_element(),
        }
    }

    pub(crate) fn render_design_hub(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let entries = self.design.hub.clone();

        let header = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(div().text_size(px(26.0)).font_weight(FontWeight::BOLD).text_color(t.text).child(tr("Design")))
            .child(pill(None, tr("Beta"), cx))
            .child(div().flex_1())
            .child(
                button("dh-import-figma", tr("Import Figma"), false, cx)
                    .h(px(32.0))
                    .px(px(14.0))
                    .text_size(px(13.0))
                    .on_click(cx.listener(|this, _, _, cx| this.import_design_from_clipboard(true, cx))),
            )
            .child(
                button("dh-new", tr("New design"), true, cx)
                    .h(px(32.0))
                    .px(px(14.0))
                    .text_size(px(13.0))
                    .on_click(cx.listener(|this, _, _, cx| this.new_design(Template::Blank, cx))),
            );

        let section = |label: &'static str| div().pt(px(28.0)).pb(px(12.0)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(t.muted).child(tr(label));

        let templates = div().mx(px(-6.0)).flex().flex_wrap().gap(px(8.0)).children(TEMPLATES.iter().map(|(kind, label, detail)| {
            let kind = *kind;
            let preview = DesignDocument::from_template(kind);
            div()
                .id(SharedString::from(format!("dh-tpl-{label}")))
                .flex_1()
                .min_w(px(150.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(6.0))
                .rounded(px(18.0))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .child(if kind == Template::Blank {
                    div().w_full().h(px(104.0)).flex().items_center().justify_center().rounded(px(12.0)).bg(t.field).child(crate::ui::icon("plus", 20.0, t.soft)).into_any_element()
                } else {
                    self.hub_thumb(label, &preview, 104.0, &t)
                })
                .child(
                    div()
                        .px(px(4.0))
                        .pb(px(4.0))
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(tr(label)))
                        .child(div().text_size(px(12.0)).text_color(t.muted).child(tr(detail))),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.new_design(kind, cx)))
        }));

        let fresh = div()
            .id("dh-new-card")
            .w(px(CARD_W))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(6.0))
            .rounded(px(18.0))
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(div().w_full().h(px(THUMB_H)).flex().items_center().justify_center().rounded(px(12.0)).bg(t.field).child(crate::ui::icon("plus", 22.0, t.soft)))
            .child(
                div()
                    .px(px(4.0))
                    .pb(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(tr("New design")))
                    .child(div().text_size(px(12.0)).text_color(t.muted).child(tr("Blank canvas"))),
            )
            .on_click(cx.listener(|this, _, _, cx| this.new_design(Template::Blank, cx)))
            .into_any_element();

        let cards: Vec<AnyElement> = std::iter::once(fresh).chain(entries
            .iter()
            .map(|(doc, at)| {
                let id = doc.id.clone();
                let group = SharedString::from(format!("dh-grp-{id}"));
                let renaming = self.design.rename == Some(RenameTarget::Hub(id.clone()));
                let confirming = self.design.hub_delete.as_deref() == Some(id.as_str());
                let (open_id, rename_id, trash_id, del_id) = (id.clone(), id.clone(), id.clone(), id.clone());
                let name = doc.name.clone();
                let rename_name = name.clone();
                let (menu_id, menu_name) = (id.clone(), name.clone());
                let rows = move || {
                    use crate::right_menu::row;
                    let (open, rename, twin, gone, called) = (menu_id.clone(), menu_id.clone(), menu_id.clone(), menu_id.clone(), menu_name.clone());
                    vec![
                        row("external", "Open", move |this, _, cx| this.open_saved_design(&open, cx)),
                        row("edit", "Rename", move |this, window, cx| this.begin_design_rename(RenameTarget::Hub(rename.clone()), called.clone(), window, cx)),
                        row("copy", "Duplicate", move |this, _, cx| this.copy_saved_design(&twin, cx)),
                        row("trash", "Delete", move |this, _, cx| {
                            this.design.hub_delete = Some(gone.clone());
                            cx.notify();
                        })
                        .danger(),
                    ]
                };

                let title: AnyElement = if renaming {
                    self.design_rename_field(None, cx)
                } else {
                    div().truncate().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(name).into_any_element()
                };
                let meta: AnyElement = if confirming {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            button(SharedString::from(format!("dh-del-yes-{id}")), tr("Delete"), true, cx)
                                .h(px(24.0))
                                .text_size(px(12.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.delete_saved_design(&del_id, cx);
                                })),
                        )
                        .child(
                            button(SharedString::from(format!("dh-del-no-{id}")), tr("Cancel"), false, cx)
                                .h(px(24.0))
                                .text_size(px(12.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.design.hub_delete = None;
                                    cx.notify();
                                })),
                        )
                        .into_any_element()
                } else {
                    div()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(t.muted)
                        .child(edited(*at))
                        .into_any_element()
                };

                div()
                    .id(SharedString::from(format!("dh-card-{id}")))
                    .on_mouse_down(gpui::MouseButton::Right, Self::on_right_click(rows, cx))
                    .group(group.clone())
                    .relative()
                    .w(px(CARD_W))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .p(px(6.0))
                    .rounded(px(18.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(self.hub_thumb(&id, doc, THUMB_H, &t))
                    .child(div().px(px(4.0)).pb(px(4.0)).flex().flex_col().gap(px(2.0)).child(title).child(meta))
                    .child(
                        div()
                            .absolute()
                            .top(px(12.0))
                            .right(px(12.0))
                            .flex()
                            .gap(px(2.0))
                            .invisible()
                            .group_hover(group, |s| s.visible())
                            .child(
                                icon_button(SharedString::from(format!("dh-ren-{id}")), "edit", 13.0, cx, cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.begin_design_rename(RenameTarget::Hub(rename_id.clone()), rename_name.clone(), window, cx);
                                }))
                                .size(px(26.0))
                                .rounded_full()
                                .bg(t.menu),
                            )
                            .child(
                                icon_button(SharedString::from(format!("dh-trash-{id}")), "trash", 13.0, cx, cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.design.hub_delete = Some(trash_id.clone());
                                    cx.notify();
                                }))
                                .size(px(26.0))
                                .rounded_full()
                                .bg(t.menu),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.open_saved_design(&open_id, cx)))
                    .into_any_element()
            }))
            .collect();

        div()
            .id("design-hub")
            .size_full()
            .overflow_y_scroll()
            .bg(t.canvas)
            .child(
                div()
                    .w_full()
                    .max_w(px(1000.0))
                    .mx_auto()
                    .px(px(32.0))
                    .pt(px(28.0))
                    .pb(px(48.0))
                    .child(header)
                    .child(section("Start from template"))
                    .child(templates)
                    .child(section("Recent designs"))
                    .child(div().mx(px(-6.0)).flex().flex_wrap().gap(px(16.0)).children(cards)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edited_time_grows_with_age() {
        let said = |secs: u64| edited(SystemTime::now() - std::time::Duration::from_secs(secs));
        let day = 86400;
        for (secs, part) in [(5, "just now"), (70, "1 minute"), (600, "10 minutes"), (3700, "1 hour"), (3 * 3600, "3 hours"), (day + 9, "yesterday"), (5 * day, "5 days"), (8 * day, "1 week"), (22 * day, "3 weeks"), (40 * day, "1 month"), (200 * day, "6 months"), (364 * day, "11 months"), (400 * day, "1 year"), (800 * day, "2 years")] {
            assert!(said(secs).contains(part), "{} {part}", said(secs));
        }
    }

    #[test]
    fn what_a_frame_hides_does_not_make_the_page_bigger() {
        let mut doc = DesignDocument::empty("Cut");
        doc.apply_batch(crate::design::sketch::commands("frame 'Phone' 390x844 @0,0 clip\n  rect 'Poster' 300x400 @3000,0").unwrap(), &mut vec![]);
        assert_eq!(doc.content_bounds().unwrap().w, 390.0);
    }

    #[test]
    fn looking_at_a_design_does_not_make_it_edited() {
        let path = std::env::temp_dir().join("vouy-same.json");
        let doc = DesignDocument::empty("Same");
        doc.save_to(&path).unwrap();
        let old = SystemTime::now() - std::time::Duration::from_secs(9000);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        DesignDocument::load_from(&path).unwrap().save_to(&path).unwrap();
        assert!(edited(path.metadata().unwrap().modified().unwrap()).contains("2 hours"));
    }
}
