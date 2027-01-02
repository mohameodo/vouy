use gpui::{AnyElement, Context, FontWeight, MouseButton, div, prelude::*, px};

use super::model::{DesignDocument, Template};
use crate::app::VouyApp;
use crate::i18n::tr;
use crate::studio::ui::tip;
use crate::theme::Theme;
use crate::ui::{button, icon, icon_button, menu_row};

impl VouyApp {
    pub(crate) fn design_fit(&mut self, cx: &mut Context<Self>) {
        self.design.workspace.update(cx, |w, cx| w.fit_canvas(cx));
    }

    fn open_design_whole(&mut self, cx: &mut Context<Self>) {
        let doc = self.design.workspace.read(cx).doc.id.clone();
        self.open_design(cx);
        self.design.workspace.update(cx, |w, _| w.placed = false);
        self.design.chat.switch_to(&doc);
        self.design.editing = true;
        cx.notify();
    }

    pub(crate) fn render_small_design(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.follow_design_work(cx);
        let t = *Theme::get(cx);
        let (none, name, undo, redo, presents) = {
            let w = self.design.workspace.read(cx);
            (w.doc.id.is_empty() || !self.design.picked, w.doc.name.clone(), w.doc.can_undo(), w.doc.can_redo(), w.doc.nodes.iter().any(|n| n.parent.is_none()))
        };
        if none {
            let saved = self.design.hub.clone();
            return div()
                .id("small-hub")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(10.0))
                .pt(px(10.0))
                .flex()
                .flex_col()
                .child(menu_row("small-new", Some(icon("plus", 15.0, t.soft).into_any_element()), tr("New design"), false, cx).h(px(34.0)).on_click(cx.listener(|this, _, _, cx| {
                    let doc = DesignDocument::from_template(Template::Blank);
                    let _ = doc.save_to_disk();
                    this.pick_small_design(doc, cx);
                })))
                .children(saved.into_iter().take(30).enumerate().map(|(i, (d, _))| {
                    menu_row(("small-saved", i), Some(icon("design-frame", 15.0, t.muted).into_any_element()), d.name.clone(), false, cx).h(px(34.0)).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(doc) = DesignDocument::load(&d.id) {
                            this.pick_small_design(doc, cx);
                        }
                    }))
                }))
                .into_any_element();
        }
        let quiet = |on: bool, d: gpui::Stateful<gpui::Div>| d.when(!on, |d| d.opacity(0.35));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(40.0))
                    .flex_none()
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(icon_button("small-back", "chevron-left", 15.0, cx, cx.listener(|this, _, _, cx| {
                        this.design.workspace.update(cx, |w, _| w.persist());
                        this.design.picked = false;
                        cx.notify();
                    })).tooltip(tip(tr("All designs"))))
                    .child(div().flex_1().min_w_0().truncate().px(px(4.0)).text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(name))
                    .child(quiet(undo, icon_button("small-undo", "st-undo", 15.0, cx, cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.undo_action(cx)))).tooltip(tip(tr("Undo")))))
                    .child(quiet(redo, icon_button("small-redo", "design-redo", 15.0, cx, cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.redo_action(cx)))).tooltip(tip(tr("Redo")))))
                    .child(
                        quiet(presents, icon_button("small-play", "play", 15.0, cx, cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.toggle_motion_preview(cx)))))
                            .tooltip(tip(tr("Play the motion"))),
                    )
                    .child(div().w(px(4.0)))
                    .child(button("small-open", tr("Open in Design"), false, cx).on_click(cx.listener(|this, _, _, cx| this.open_design_whole(cx)))),
            )
            .child(div().flex_1().min_h_0().mx(px(10.0)).mb(px(10.0)).flex().rounded(px(14.0)).overflow_hidden().on_mouse_down(MouseButton::Left, |_, _, _| {}).child(self.render_design_workspace()))
            .into_any_element()
    }

    fn pick_small_design(&mut self, doc: DesignDocument, cx: &mut Context<Self>) {
        if let Some(chat) = self.active.clone() {
            self.design.link_chat(&chat, doc.id.clone());
        }
        self.show_design(doc, cx);
        cx.notify();
    }
}
