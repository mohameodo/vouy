
use std::sync::atomic::{AtomicU8, Ordering};

use gpui::{AnyElement, ClipboardItem, Context, FontWeight, SharedString, Window, div, prelude::*, px};

use super::DesignRightTab;
use super::CtxAction;
use super::arrange::Join;
use super::export;
use super::extras::{Font, Pin};
use super::fields::Tint;
use super::model::{AlignTo, ColorHex, DesignDocument, DesignNode, GradientFill, CrossAlign, LayoutAlign, LayoutMode, MotionPreset, NodeKind, ShadowEffect, TextAlignMode};
use crate::app::VouyApp;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::ui::{icon, icon_button, pill, title_button, toggle};

static CODE_TAB: AtomicU8 = AtomicU8::new(0);

impl VouyApp {
    pub(crate) fn render_design_right_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let tab = self.design.right_tab;
        let selected_count = self.design.workspace.read(cx).selected.len();

        let tab_pill = |id: &'static str, label: &'static str, target: DesignRightTab, cx: &mut Context<Self>| {
            let active = tab == target;
            div()
                .id(id)
                .when(cfg!(windows), |d| d.occlude())
                .h(px(28.0))
                .px(px(11.0))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active { t.text } else { t.muted })
                .when(active, |d| d.bg(t.selected))
                .when(!active, |d| d.hover(|s| s.bg(t.hover).text_color(t.text)))
                .child(tr(label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.design.right_tab = target;
                    cx.notify();
                }))
        };

        let header = div()
            .h(px(52.0))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.0))
            .pl(px(if self.right_full && cfg!(target_os = "macos") && !window.is_fullscreen() { 84.0 } else { 10.0 }))
            .pr(px(if cfg!(target_os = "windows") { 140.0 } else { 10.0 }))
            .map(crate::ui::window_drag)
            .child(tab_pill("dr-tab-design", "Design", DesignRightTab::Style, cx))
            .child(tab_pill("dr-tab-agent", "Vouy", DesignRightTab::Agent, cx))
            .when(tab == DesignRightTab::Style && selected_count > 1, |d| {
                d.child(pill(None, format!("{selected_count} {}", tr("selected")), cx))
            })
            .child(div().flex_1().h_full().map(crate::ui::titlebar_space))
            .child(title_button("rt-close", "close", 14.0, cx, cx.listener(|this, _, _, cx| this.toggle_right_panel(cx))));

        let body: AnyElement = match tab {
            DesignRightTab::Style => self.render_design_style_tab(cx),
            DesignRightTab::Agent => self.render_design_agent_tab(cx),
        };

        div().size_full().flex().flex_col().child(header).child(body).into_any_element()
    }

    fn render_design_style_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let many = self.design.workspace.read(cx).selected.len() > 1;
        let selected_node = {
            let ws = self.design.workspace.read(cx);
            ws.single_selected().and_then(|id| ws.doc.node(&id)).cloned()
        };

        div()
            .id("design-inspector-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(14.0))
            .pt(px(6.0))
            .pb(px(20.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(if let Some(node) = selected_node {
                self.render_design_node_inspector(&node, cx)
            } else if many {
                self.render_design_many(cx)
            } else {
                self.render_design_canvas_inspector(cx)
            })
            .into_any_element()
    }

    fn render_design_canvas_inspector(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let (doc_name, frame_count, when, canvas_bg) = {
            let ws = self.design.workspace.read(cx);
            let frames = ws.doc.nodes.iter().filter(|n| n.kind == NodeKind::Frame).count();
            let when = std::fs::metadata(super::model::DesignDocument::path_for(&ws.doc.id)).and_then(|m| m.modified()).ok();
            (ws.doc.name.clone(), frames, when, ws.doc.canvas)
        };

        div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(div().text_size(px(14.0)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(doc_name))
                    .children(when.map(|at| div().text_size(px(12.0)).text_color(t.muted).child(super::hub::edited(at)))),
            )
            .child(self.design_background(canvas_bg, cx))
            .child(self.design_toggle_row("dc-rulers", "Show rulers", self.design.workspace.read(cx).rulers, cx, |this, cx| {
                this.design.workspace.update(cx, |w, cx| {
                    w.rulers = !w.rulers;
                    cx.notify();
                });
            }))
            .children(self.design_versions_section(cx))
            .children(self.design_comments_section(cx))
            .children(self.design_page_colors(cx))
            .child(self.design_export_section(cx))
            .child(self.render_design_figma(frame_count > 0, cx))
            .into_any_element()
    }

    fn design_versions_section(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *Theme::get(cx);
        let snaps = self.design.workspace.read(cx).doc.snapshots.clone();
        let mut body = div().flex().flex_col().gap(px(6.0)).child(
            div()
                .id("dv-save-snap")
                .h(px(28.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .rounded_full()
                .cursor_pointer()
                .bg(t.field)
                .hover(|s| s.bg(t.hover))
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.text)
                .child(icon("plus", 13.0, t.text))
                .child(tr("Save snapshot"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.design.workspace.update(cx, |w, cx| {
                        let n = w.doc.snapshots.len() + 1;
                        w.doc.save_version(format!("Snapshot {n}"));
                        w.persist();
                        w.set_status(tr("Snapshot saved"), cx);
                    });
                })),
        );
        for snap in snaps.into_iter().take(6) {
            let sid = snap.id.clone();
            body = body.child(
                div()
                    .id(SharedString::from(format!("dv-snap-{}", snap.id)))
                    .h(px(26.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .text_size(px(12.0))
                    .text_color(t.soft)
                    .child(div().truncate().child(snap.name))
                    .child(div().text_size(px(11.0)).text_color(t.info).child(tr("Restore")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = sid.clone();
                        this.design.workspace.update(cx, |w, cx| {
                            if w.doc.restore_version(&id) {
                                w.persist();
                                w.set_status(tr("Restored snapshot"), cx);
                                cx.notify();
                            }
                        });
                    })),
            );
        }
        Some(self.design_part(tr("Version history"), false, body.into_any_element(), cx))
    }

    fn design_comments_section(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *Theme::get(cx);
        let comments: Vec<_> = self.design.workspace.read(cx).doc.comments.iter().filter(|c| !c.resolved).cloned().collect();
        if comments.is_empty() {
            return None;
        }
        let mut body = div().flex().flex_col().gap(px(4.0));
        for (i, cmt) in comments.into_iter().enumerate() {
            let cid = cmt.id.clone();
            body = body.child(
                div()
                    .id(SharedString::from(format!("dv-cmt-{}", cmt.id)))
                    .h(px(26.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .rounded(px(8.0))
                    .bg(t.field)
                    .text_size(px(12.0))
                    .child(div().flex_1().truncate().text_color(t.text).child(format!("#{} {}", i + 1, cmt.text)))
                    .child(
                        div()
                            .id(SharedString::from(format!("dv-cmt-ok-{}", cmt.id)))
                            .px(px(6.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(t.muted)
                            .hover(|s| s.text_color(t.text))
                            .child(tr("Resolve"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let id = cid.clone();
                                this.design.workspace.update(cx, |w, cx| {
                                    if let Some(c) = w.doc.comments.iter_mut().find(|c| c.id == id) {
                                        c.resolved = true;
                                        w.persist();
                                        cx.notify();
                                    }
                                });
                            })),
                    ),
            );
        }
        Some(self.design_part(tr("Comments"), true, body.into_any_element(), cx))
    }

    fn design_background(&self, now: Option<ColorHex>, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let plain = gpui::Rgba::from(t.canvas);
        let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        let color = now.unwrap_or(ColorHex::rgb(part(plain.r) << 16 | part(plain.g) << 8 | part(plain.b)));
        let row = div()
            .h(px(28.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(self.design_swatch(Tint::Canvas, Some(color), cx))
            .child(self.design_hex(Tint::Canvas, Some(color), cx))
            .child(div().flex_1())
            .when(now.is_some(), |d| {
                d.child(
                    div()
                        .id("di-bg-theme")
                        .h(px(26.0))
                        .px(px(8.0))
                        .flex()
                        .items_center()
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(t.muted)
                        .hover(|s| s.bg(t.hover).text_color(t.text))
                        .child(tr("Use theme"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.design.tint = None;
                            this.design.workspace.update(cx, |w, cx| w.set_canvas_bg(None, cx));
                        })),
                )
            });
        let body = div().flex().flex_col().gap(px(8.0)).child(row).children(self.design_picker(&Tint::Canvas, Some(color), cx));
        self.design_section(tr("Background"), body.into_any_element(), cx)
    }

    fn design_page_colors(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *Theme::get(cx);
        let used = page_colors(&self.design.workspace.read(cx).doc);
        if used.is_empty() {
            return None;
        }
        let open = self.design.recolor.as_ref().map(|(c, uses)| (*c, uses.len()));
        let mut body = div().flex().flex_col().gap(px(8.0)).child(div().flex().flex_wrap().gap(px(6.0)).children(used.into_iter().map(|c| {
            let on = open.is_some_and(|(o, _)| o == c);
            div()
                .id(SharedString::from(format!("di-page-{c:06x}")))
                .p(px(2.0))
                .rounded(px(9.0))
                .cursor_pointer()
                .when(on, |d| d.bg(t.selected))
                .child(self.design_sample(ColorHex::rgb(c).to_hsla(1.0), 22.0, 7.0, cx))
                .tooltip(crate::studio::ui::tip(format!("#{c:06X}")))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.design.tint = (!on).then_some(Tint::Page);
                    this.design.recolor = (!on).then(|| (c, this.design.workspace.read(cx).doc.uses_of(c)));
                    cx.notify();
                }))
        })));
        if let Some((c, n)) = open {
            body = body
                .child(div().text_size(px(12.0)).text_color(t.muted).child(crate::tf!("Changes {n} places", n = n)))
                .children(self.design_picker(&Tint::Page, Some(ColorHex::rgb(c)), cx));
        }
        Some(self.design_section(tr("Page colors"), body.into_any_element(), cx))
    }

    fn design_export_section(&self, cx: &mut Context<Self>) -> AnyElement {
        use super::share::Format;
        let one = |label: &'static str, format: Format, cx: &mut Context<Self>| {
            self.design_choice(format!("di-export-{label}").into(), label.into(), false, cx, move |this, cx| this.design.workspace.update(cx, |w, cx| w.export_as(format, cx)))
        };
        let first = self.design_bar(cx).child(one("PNG", Format::Png(2), cx)).child(one("JPG", Format::Jpg, cx)).child(one("PDF", Format::Pdf, cx)).child(one("SVG", Format::Svg, cx));
        let second = self.design_bar(cx).child(one("WebP", Format::Webp, cx)).child(one("HTML", Format::Html, cx)).child(one("React", Format::React, cx)).child(one("JSON", Format::Json, cx));
        self.design_part(tr("Export"), self.design.workspace.read(cx).selected.is_empty(), div().flex().flex_col().gap(px(6.0)).child(first).child(second).into_any_element(), cx)
    }

    fn render_design_figma(&self, has_frames: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let row = |id: &'static str, glyph: &'static str, label: &'static str, cx: &mut Context<Self>| crate::ui::menu_row(id, Some(icon(glyph, 15.0, t.muted).into_any_element()), tr(label), false, cx).h(px(30.0));
        self.design_section(
            tr("Bring in and show"),
            div()
                .mx(px(-9.0))
                .flex()
                .flex_col()
                .child(row("di-paste-figma", "copy", "Paste from Figma", cx).on_click(cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.paste_from_clipboard(cx)))))
                .when(has_frames, |d| d.child(row("di-present", "play", "Present the frames", cx).on_click(cx.listener(|this, _, _, cx| this.start_design_present(cx)))))
                .into_any_element(),
            cx,
        )
    }

    fn design_align_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let one = |id: &'static str, glyph: &'static str, label: &'static str, to: AlignTo, cx: &mut Context<Self>| {
            self.design_icon_choice(id, glyph, label, false, cx, move |this, cx| {
                this.design.workspace.update(cx, |w, cx| {
                    let ids = w.selected.clone();
                    if w.doc.align_selected(&ids, to) {
                        w.persist();
                        cx.notify();
                    }
                });
            })
        };
        self.design_bar(cx)
            .child(one("dal-l", "align-box-left", "Align left", AlignTo::Left, cx))
            .child(one("dal-c", "align-box-center", "Align center", AlignTo::HCenter, cx))
            .child(one("dal-r", "align-box-right", "Align right", AlignTo::Right, cx))
            .child(one("dal-t", "align-box-top", "Align top", AlignTo::Top, cx))
            .child(one("dal-m", "align-box-middle", "Align middle", AlignTo::VMiddle, cx))
            .child(one("dal-b", "align-box-bottom", "Align bottom", AlignTo::Bottom, cx))
            .into_any_element()
    }

    fn render_design_many(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let row = |id: &'static str, glyph: &'static str, label: &'static str, cx: &mut Context<Self>| crate::ui::menu_row(id, Some(icon(glyph, 15.0, t.muted).into_any_element()), tr(label), false, cx).h(px(30.0));
        let act = |id: &'static str, label: &'static str, action: CtxAction, cx: &mut Context<Self>| {
            self.design_choice(id.into(), tr(label).into(), false, cx, move |this, cx| this.design.workspace.update(cx, |w, cx| w.act(action, cx)))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(self.design_section(
                tr("Align"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(self.design_align_bar(cx))
                    .child(self.design_bar(cx).child(act("dmy-sa", "Spread across", CtxAction::SpreadAcross, cx)).child(act("dmy-sd", "Spread down", CtxAction::SpreadDown, cx)))
                    .child(self.design_bar(cx).child(act("dmy-sw", "Same width", CtxAction::SameWidth, cx)).child(act("dmy-sh", "Same height", CtxAction::SameHeight, cx)).child(act("dmy-ti", "Tidy up", CtxAction::Tidy, cx)))
                    .into_any_element(),
                cx,
            ))
            .child(self.design_section(
                tr("Make one shape"),
                self.design_bar(cx).children(Join::ALL.map(|j| act(j.label(), j.label(), CtxAction::Join(j), cx))).into_any_element(),
                cx,
            ))
            .child(self.design_section(
                tr("Selection"),
                div()
                    .mx(px(-9.0))
                    .flex()
                    .flex_col()
                    .child(row("dmy-copy", "copy", "Copy for Figma", cx).on_click(cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.copy_selection_to_clipboard(cx)))))
                    .child(row("dmy-pic", "image", "Copy as picture", cx).on_click(cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.copy_picture(cx)))))
                    .child(row("dmy-dup", "plus", "Duplicate", cx).on_click(cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.duplicate_selected(cx)))))
                    .child(row("dmy-del", "trash", "Delete", cx).on_click(cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.delete_selected(cx)))))
                    .into_any_element(),
                cx,
            ))
            .into_any_element()
    }

    pub(crate) fn design_edit(&mut self, undo: bool, cx: &mut Context<Self>, f: impl FnOnce(&mut DesignNode)) {
        self.design.workspace.update(cx, |w, cx| {
            let Some(id) = w.single_selected() else { return };
            if undo {
                w.doc.push_undo();
            }
            let parent = w.doc.node(&id).and_then(|n| n.parent.clone());
            let old = w.doc.node(&id).map(|n| [n.w, n.h]);
            if let Some(n) = w.doc.node_mut(&id) {
                f(n);
            }
            if let Some(old) = old {
                w.doc.after_resize(&id, old);
            }
            w.doc.apply_auto_layout(&id);
            if let Some(p) = parent {
                w.doc.apply_auto_layout(&p);
            }
            w.sync_inspector_inputs(cx);
            w.persist();
            cx.notify();
        });
    }

    pub(super) fn design_toggle_row(&self, id: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>, handler: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> AnyElement {
        let t = *Theme::get(cx);
        div()
            .h(px(26.0))
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(12.0)).text_color(t.muted).child(tr(label)))
            .child(toggle(id, on, cx).on_click(cx.listener(move |this, _, _, cx| handler(this, cx))))
            .into_any_element()
    }

    fn render_design_node_inspector(&self, node: &DesignNode, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let id = node.id.clone();
        let (name_input, fill_input, text_input) = {
            let ws = self.design.workspace.read(cx);
            (ws.name_input.clone(), ws.fill_input.clone(), ws.text_input.clone())
        };
        let mut col = div().flex().flex_col().gap(px(14.0));

        let id_up = id.clone();
        let id_down = id.clone();
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon(node.icon(), 14.0, t.soft))
                        .child(div().flex_1().h(px(28.0)).px(px(9.0)).flex().items_center().rounded(px(14.0)).bg(t.on_panel().field).text_size(px(12.5)).child(name_input)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(12.0)).text_color(t.faint).child(tr(node.kind.label())))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.0))
                                .child(icon_button("di-up", "chevron-up", 13.0, cx, cx.listener(move |this, _, _, cx| {
                                    this.design.workspace.update(cx, |w, cx| w.reorder_selected(&id_up, 1, cx));
                                })).size(px(24.0)).rounded(px(9.0)))
                                .child(icon_button("di-down", "chevron-down", 13.0, cx, cx.listener(move |this, _, _, cx| {
                                    this.design.workspace.update(cx, |w, cx| w.reorder_selected(&id_down, -1, cx));
                                })).size(px(24.0)).rounded(px(9.0)))
                                .child(icon_button("di-dup", "copy", 13.0, cx, cx.listener(|this, _, _, cx| {
                                    this.design.workspace.update(cx, |w, cx| w.duplicate_selected(cx));
                                })).size(px(24.0)).rounded(px(9.0)))
                                .child(icon_button("di-del", "trash", 13.0, cx, cx.listener(|this, _, _, cx| {
                                    this.design.workspace.update(cx, |w, cx| w.delete_selected(cx));
                                })).size(px(24.0)).rounded(px(9.0))),
                        ),
                ),
        );

        let copy_of = {
            let doc = &self.design.workspace.read(cx).doc;
            doc.instance_of(&node.id).and_then(|(_, m)| doc.node(&m)).map(|m| m.name.clone())
        };
        if node.is_component || copy_of.is_some() {
            let row = |id: &'static str, glyph: &'static str, label: String, action: CtxAction, cx: &mut Context<Self>| {
                crate::ui::menu_row(id, Some(icon(glyph, 15.0, t.muted).into_any_element()), label, false, cx).h(px(30.0)).on_click(cx.listener(move |this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.act(action, cx))))
            };
            let rows = div().mx(px(-9.0)).flex().flex_col();
            col = col.child(match copy_of {
                Some(main) => self.design_section(tr("Copy of a component"), rows.child(row("dc-main", "cube", crate::tf!("Go to {name}", name = main), CtxAction::GoToMain, cx)).child(row("dc-detach", "link", tr("Let it go its own way"), CtxAction::Detach, cx)).into_any_element(), cx),
                None => self.design_section(tr("Component"), rows.child(row("dc-copy", "plus", tr("Add a copy that follows it"), CtxAction::Instance, cx)).into_any_element(), cx),
            });
        }

        let (flow, free) = {
            let doc = &self.design.workspace.read(cx).doc;
            let p = node.parent.as_deref().and_then(|p| doc.node(p));
            (p.is_some_and(|p| p.layout.mode != LayoutMode::Free), p.is_some_and(|p| p.layout.mode == LayoutMode::Free))
        };
        let can_round = matches!(node.kind, NodeKind::Frame | NodeKind::Rect | NodeKind::Image);
        let pair = |a: AnyElement, b: AnyElement| div().flex().gap(px(6.0)).child(a).child(b);
        col = col.child(self.design_align_bar(cx));
        col = col.child(self.design_section(
            tr("Layout"),
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(pair(self.design_num("dn-x", "X", node.x, "", 1.0, |n, v| n.x = v, cx), self.design_num("dn-y", "Y", node.y, "", 1.0, |n, v| n.y = v, cx)))
                .child(pair(
                    self.design_num("dn-w", "W", node.w, "", 1.0, |n, v| {
                        n.w = v.max(1.0);
                        reflow(n);
                    }, cx),
                    self.design_num("dn-h", "H", node.h, "", 1.0, |n, v| n.h = v.max(1.0), cx),
                ))
                .child(pair(
                    self.design_num("dn-rot", "Turn", node.rotation, "°", 1.0, |n, v| n.rotation = v.clamp(-360.0, 360.0), cx),
                    self.design_num("dn-rad", "Round", node.radius, "", 1.0, |n, v| (n.radius, n.more.corners) = (v.max(0.0), None), cx),
                ))
                .child(self.design_num("dn-op", "Opacity", node.opacity * 100.0, "%", 1.0, |n, v| n.opacity = (v / 100.0).clamp(0.0, 1.0), cx))
                .when(can_round, |d| {
                    d.child(self.design_toggle_row("dn-each", "Each corner", node.more.corners.is_some(), cx, |this, cx| {
                        this.design_edit(true, cx, |n| n.more.corners = if n.more.corners.is_some() { None } else { Some([n.radius; 4]) })
                    }))
                })
                .when_some(node.more.corners.filter(|_| can_round), |d, c| {
                    d.child(pair(self.design_num("dn-c0", "Top left", c[0], "", 1.0, |n, v| set_corner(n, 0, v), cx), self.design_num("dn-c1", "Top right", c[1], "", 1.0, |n, v| set_corner(n, 1, v), cx)))
                        .child(pair(self.design_num("dn-c3", "Low left", c[3], "", 1.0, |n, v| set_corner(n, 3, v), cx), self.design_num("dn-c2", "Low right", c[2], "", 1.0, |n, v| set_corner(n, 2, v), cx)))
                })
                .when(flow, |d| {
                    d.child(self.design_toggle_row("dn-grow", "Fill the space", node.more.grow, cx, |this, cx| this.design_edit(true, cx, |n| n.more.grow = !n.more.grow)))
                        .child(self.design_toggle_row("dn-abs", "Ignore auto layout", node.more.absolute, cx, |this, cx| this.design_edit(true, cx, |n| n.more.absolute = !n.more.absolute)))
                })
                .into_any_element(),
            cx,
        ));

        if free {
            let doc_now = self.design.workspace.read(cx).doc.light();
            let pins = |id: &'static str, across: bool, cx: &mut Context<Self>| {
                let now = if across { node.more.pin_x } else { node.more.pin_y };
                self.design_bar(cx).children(Pin::ALL.map(|p| {
                    self.design_choice(format!("{id}-{}", p.label(across)).into(), tr(p.label(across)).into(), now == p, cx, move |this, cx| {
                        this.design_edit(true, cx, move |n| if across { n.more.pin_x = p } else { n.more.pin_y = p })
                    })
                }))
            };
            col = col.child(self.design_part(tr("When the frame is resized"), false, div().flex().flex_col().gap(px(6.0)).child(pins("dpx", true, cx)).child(pins("dpy", false, cx)).into_any_element(), cx));
            let on_board = node.parent.as_deref().and_then(|p| doc_now.node(p)).is_some_and(|p| p.parent.is_none());
            if on_board {
                col = col.child(self.design_part(tr("When the page scrolls"), node.more.fixed, self.design_toggle_row("dn-fixed", "Stay in place", node.more.fixed, cx, |this, cx| this.design_edit(true, cx, |n| n.more.fixed = !n.more.fixed)), cx));
            }
        }

        if node.kind == NodeKind::Frame {
            let mode = node.layout.mode;
            let mode_btn = |id: &'static str, label: &'static str, target: LayoutMode, cx: &mut Context<Self>| {
                self.design_choice(SharedString::from(id), tr(label).into(), mode == target, cx, move |this, cx| {
                    this.design.workspace.update(cx, |w, cx| w.set_frame_layout_mode(target, cx));
                })
            };
            let pad = node.effective_padding();
            let align = node.align;
            let align_opt = |id: &'static str, a: LayoutAlign, cx: &mut Context<Self>| {
                self.design_choice(SharedString::from(id), tr(a.label()).into(), align == a, cx, move |this, cx| this.design_edit(true, cx, move |n| n.align = a))
            };
            col = col.child(self.design_section(
                tr("Auto layout"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(self.design_bar(cx).child(mode_btn("dl-free", "Free", LayoutMode::Free, cx)).child(mode_btn("dl-row", "Row", LayoutMode::Horizontal, cx)).child(mode_btn("dl-col", "Column", LayoutMode::Vertical, cx)))
                    .when(mode != LayoutMode::Free, |d| {
                        let named = |name: &'static str, bar: gpui::Div| div().flex().items_center().gap(px(8.0)).child(div().w(px(48.0)).flex_none().truncate().text_size(px(12.0)).text_color(t.muted).child(tr(name))).child(bar.flex_1().min_w_0());
                        let along = self.design_bar(cx).child(align_opt("dla-s", LayoutAlign::Start, cx)).child(align_opt("dla-c", LayoutAlign::Center, cx)).child(align_opt("dla-e", LayoutAlign::End, cx)).child(align_opt("dla-b", LayoutAlign::SpaceBetween, cx));
                        let across = self.design_bar(cx).children([CrossAlign::Start, CrossAlign::Center, CrossAlign::End, CrossAlign::Stretch].map(|c| {
                            self.design_choice(format!("dlx-{}", c.key()).into(), tr(c.label()).into(), node.layout.cross == c, cx, move |this, cx| this.design_edit(true, cx, move |n| n.layout.cross = c))
                        }));
                        d.child(named("Along", along))
                            .child(named("Across", across))
                            .child(self.design_num("dn-gap", "Gap", node.layout.gap, "", 1.0, |n, v| n.layout.gap = v.max(0.0), cx))
                            .child(pair(self.design_num("dn-pt", "Top", pad[0], "", 1.0, |n, v| set_pad(n, 0, v), cx), self.design_num("dn-pr", "Right", pad[1], "", 1.0, |n, v| set_pad(n, 1, v), cx)))
                            .child(pair(self.design_num("dn-pb", "Bottom", pad[2], "", 1.0, |n, v| set_pad(n, 2, v), cx), self.design_num("dn-pl", "Left", pad[3], "", 1.0, |n, v| set_pad(n, 3, v), cx)))
                            .child(self.design_toggle_row("dl-hug", "Fit to content", node.layout.hug, cx, |this, cx| this.design_edit(true, cx, |n| n.layout.hug = !n.layout.hug)))
                            .when(mode == LayoutMode::Horizontal, |d| d.child(self.design_toggle_row("dl-wrap", "New line when full", node.more.wrap, cx, |this, cx| this.design_edit(true, cx, |n| n.more.wrap = !n.more.wrap))))
                    })
                    .child(self.design_toggle_row("dl-clip", "Clip content", node.clip_content, cx, |this, cx| {
                        this.design_edit(true, cx, |n| {
                            n.clip_content = !n.clip_content;
                            n.layout.clip_content = n.clip_content;
                        })
                    }))
                    .child(self.design_toggle_row("dl-grid", "Layout grid", node.more.grid.is_some(), cx, |this, cx| {
                        this.design_edit(true, cx, |n| {
                            n.more.grid = if n.more.grid.is_some() { None } else { Some(super::extras::LayoutGrid::default()) };
                        })
                    }))
                    .when_some(node.more.grid, |d, g| {
                        d.child(pair(
                            self.design_num("dn-gcol", "Cols", g.columns as f32, "", 1.0, |n, v| if let Some(g) = n.more.grid.as_mut() { g.columns = v.clamp(1.0, 24.0) as u8 }, cx),
                            self.design_num("dn-ggut", "Gutter", g.gutter, "", 1.0, |n, v| if let Some(g) = n.more.grid.as_mut() { g.gutter = v.clamp(0.0, 120.0) }, cx),
                        ))
                        .child(self.design_num("dn-gmar", "Margin", g.margin, "", 2.0, |n, v| if let Some(g) = n.more.grid.as_mut() { g.margin = v.clamp(0.0, 240.0) }, cx))
                    })
                    .into_any_element(),
                cx,
            ));
        }

        if let Some(tp) = &node.text {
            let align = tp.align;
            let wt = tp.font_weight;
            let align_btn = |id: &'static str, glyph: &'static str, label: &'static str, target: TextAlignMode, cx: &mut Context<Self>| {
                self.design_icon_choice(id, glyph, label, align == target, cx, move |this, cx| {
                    this.design.workspace.update(cx, |w, cx| w.set_text_align(target, cx));
                })
            };
            let weight_btn = |id: &'static str, label: &'static str, target: u16, cx: &mut Context<Self>| {
                self.design_choice(SharedString::from(id), tr(label).into(), wt == target, cx, move |this, cx| {
                    this.design_edit(true, cx, move |n| {
                        if let Some(tp) = n.text.as_mut() {
                            tp.font_weight = target;
                        }
                        reflow(n);
                    });
                })
            };
            let line_btn = |id: &'static str, label: &'static str, on: bool, of: fn(&mut DesignNode) -> &mut bool, cx: &mut Context<Self>| {
                self.design_choice(id.into(), tr(label).into(), on, cx, move |this, cx| {
                    this.design_edit(true, cx, move |n| {
                        let v = of(n);
                        *v = !*v;
                        reflow(n);
                    })
                })
            };
            col = col.child(self.design_section(
                tr("Typography"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(div().min_h(px(32.0)).px(px(9.0)).py(px(6.0)).rounded(px(14.0)).bg(t.on_panel().field).text_size(px(12.5)).child(text_input))
                    .child(pair(
                        self.design_num("dn-fs", "Size", tp.font_size, "", 1.0, |n, v| {
                            if let Some(tp) = n.text.as_mut() {
                                tp.font_size = v.clamp(4.0, 400.0);
                            }
                            reflow(n);
                        }, cx),
                        self.design_num("dn-lh", "Line", tp.line_height, "", 0.01, |n, v| {
                            if let Some(tp) = n.text.as_mut() {
                                tp.line_height = v.clamp(0.7, 3.0);
                            }
                            reflow(n);
                        }, cx),
                    ))
                    .child(self.design_num("dn-track", "Letter space", node.more.tracking, "%", 0.5, |n, v| {
                        n.more.tracking = v.clamp(-20.0, 100.0);
                        reflow(n);
                    }, cx))
                    .child(self.design_bar(cx).children(Font::ALL.map(|f| {
                        self.design_choice(f.label().into(), tr(f.label()).into(), node.more.font == f, cx, move |this, cx| {
                            this.design_edit(true, cx, move |n| {
                                n.more.font = f;
                                reflow(n);
                            })
                        })
                    })))
                    .child(self.design_bar(cx).child(line_btn("dt-it", "Italic", node.more.italic, |n| &mut n.more.italic, cx)).child(line_btn("dt-up", "Capitals", node.more.uppercase, |n| &mut n.more.uppercase, cx)).child(line_btn("dt-un", "Underline", node.more.underline, |n| &mut n.more.underline, cx)).child(line_btn("dt-st", "Strike", node.more.strike, |n| &mut n.more.strike, cx)))
                    .when(matches!(node.more.font, Font::Sans | Font::Inter | Font::Mono), |d| d.child(self.design_bar(cx).child(weight_btn("dw-400", "Regular", 400, cx)).child(weight_btn("dw-500", "Medium", 500, cx)).child(weight_btn("dw-600", "Semi", 600, cx)).child(weight_btn("dw-700", "Bold", 700, cx))))
                    .child(self.design_bar(cx).child(align_btn("da-l", "align-text-left", "Align left", TextAlignMode::Left, cx)).child(align_btn("da-c", "align-text-center", "Align center", TextAlignMode::Center, cx)).child(align_btn("da-r", "align-text-right", "Align right", TextAlignMode::Right, cx)))
                    .into_any_element(),
                cx,
            ));
        }

        let gradient = node.gradient;
        let fill_body = {
            let mut body = div().flex().flex_col().gap(px(8.0));
            body = body.child(
                self.design_bar(cx)
                    .child(self.design_choice("df-solid".into(), tr("Solid").into(), gradient.is_none(), cx, |this, cx| this.design_edit(true, cx, |n| n.gradient = None)))
                    .children([("Linear", false), ("Radial", true)].map(|(label, radial)| {
                        self.design_choice(format!("df-{label}").into(), tr(label).into(), gradient.is_some() && node.more.radial == radial, cx, move |this, cx| {
                            this.design_edit(true, cx, move |n| {
                                n.more.radial = radial;
                                if n.gradient.is_none() {
                                    n.gradient = Some(GradientFill::from_color(n.fill.unwrap_or(ColorHex::rgb(0x262626))));
                                }
                            })
                        })
                    })),
            );
            if let Some(g) = gradient {
                let presets: [(&str, u32, u32, f32); 8] = [
                    ("Sunset", 0xFF6B6B, 0xFFD93D, 135.0),
                    ("Ocean", 0x38BDF8, 0x1D4ED8, 135.0),
                    ("Glass", 0xFFFFFF, 0xE2E8F0, 180.0),
                    ("Graphite", 0x262626, 0x0A0A0A, 180.0),
                    ("Mint", 0x34D399, 0x059669, 135.0),
                    ("Rose", 0xFB7185, 0xBE123C, 135.0),
                    ("Sand", 0xF5EFE6, 0xD6C7B2, 180.0),
                    ("Cobalt", 0x6366F1, 0x1E1B4B, 135.0),
                ];
                body = body
                    .child(
                        div()
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(22.0))
                                    .rounded(px(8.0))
                                    .overflow_hidden()
                                    .bg(t.field)
                                    .child(div().size_full().bg(gpui::linear_gradient(
                                        90.0,
                                        gpui::linear_color_stop(g.from.to_hsla(1.0), 0.0),
                                        gpui::linear_color_stop(g.to.to_hsla(1.0), 1.0),
                                    ))),
                            )
                            .child(
                                icon_button("df-swap", "refresh", 13.0, cx, cx.listener(|this, _, _, cx| {
                                    this.design_edit(true, cx, |n| {
                                        if let Some(g) = n.gradient.as_mut() {
                                            std::mem::swap(&mut g.from, &mut g.to);
                                        }
                                    });
                                }))
                                .size(px(24.0))
                                .rounded(px(8.0))
                                .tooltip(crate::studio::ui::tip(tr("Swap colors"))),
                            ),
                    )
                    .child(self.design_color_row(Tint::From, tr("From"), g.from, cx))
                    .child(self.design_color_row(Tint::To, tr("To"), g.to, cx))
                    .when(!node.more.radial, |d| {
                        d.child(self.design_num("dn-ang", "Angle", g.angle, "°", 1.0, |n, v| {
                            if let Some(g) = n.gradient.as_mut() {
                                g.angle = v.rem_euclid(360.0);
                            }
                        }, cx))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children(presets.into_iter().map(|(name, from, to, angle)| {
                                div()
                                    .id(SharedString::from(format!("gp-{name}")))
                                    .size(px(22.0))
                                    .rounded(px(7.0))
                                    .cursor_pointer()
                                    .bg(gpui::linear_gradient(
                                        angle,
                                        gpui::linear_color_stop(ColorHex::rgb(from).to_hsla(1.0), 0.0),
                                        gpui::linear_color_stop(ColorHex::rgb(to).to_hsla(1.0), 1.0),
                                    ))
                                    .hover(|s| s.opacity(0.85))
                                    .tooltip(crate::studio::ui::tip(name.to_string()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.design_edit(true, cx, move |n| {
                                            n.gradient = Some(GradientFill { angle, from: ColorHex::rgb(from), to: ColorHex::rgb(to) });
                                        });
                                    }))
                            })),
                    );
            } else {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(self.design_swatch(Tint::Fill, node.fill, cx))
                        .child(div().flex_1().h(px(28.0)).px(px(9.0)).flex().items_center().rounded(px(14.0)).bg(t.on_panel().field).text_size(px(12.0)).child(fill_input))
                        .when_some(node.fill, |d, c| d.child(self.design_alpha_value(Tint::Fill, c.a, cx)))
                        .child(toggle("di-fill-on", node.fill.is_some(), cx).on_click(cx.listener(|this, _, _, cx| {
                            this.design.workspace.update(cx, |w, cx| w.toggle_fill(cx));
                        }))),
                );
            }
            if gradient.is_none() {
                body = body.children(self.design_picker(&Tint::Fill, node.fill, cx));
            }
            for (idx, extra) in node.more.fills.iter().enumerate() {
                let (swatch_col, label) = match extra {
                    super::extras::FillLayer::Solid { color } => (color.to_hsla(1.0), format!("{} {}", tr("Overlay"), color.to_hex())),
                    super::extras::FillLayer::Gradient { gradient: g } => (g.from.to_hsla(1.0), tr("Gradient overlay")),
                };
                body = body.child(
                    div()
                        .h(px(26.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(self.design_sample(swatch_col, 20.0, 6.0, cx))
                        .child(div().flex_1().truncate().text_size(px(12.0)).text_color(t.soft).child(label))
                        .child(icon_button(SharedString::from(format!("df-rm-{idx}")), "close", 12.0, cx, cx.listener(move |this, _, _, cx| {
                            this.design_edit(true, cx, move |n| {
                                if idx < n.more.fills.len() {
                                    n.more.fills.remove(idx);
                                }
                            });
                        })).size(px(22.0)).rounded(px(6.0))),
                );
            }
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("df-add-fill")
                            .flex_1()
                            .h(px(26.0))
                            .px(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(4.0))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(t.field)
                            .hover(|s| s.bg(t.hover))
                            .text_size(px(11.5))
                            .text_color(t.soft)
                            .child(icon("plus", 12.0, t.soft))
                            .child(tr("Add overlay"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.design_edit(true, cx, |n| {
                                    n.more.fills.push(super::extras::FillLayer::Gradient {
                                        gradient: GradientFill {
                                            angle: 180.0,
                                            from: ColorHex::rgba(0x000000, 0.0),
                                            to: ColorHex::rgba(0x000000, 0.55),
                                        },
                                    });
                                });
                            })),
                    )
                    .child(
                        div()
                            .id("df-eyedrop")
                            .h(px(26.0))
                            .px(px(10.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .bg(t.field)
                            .hover(|s| s.bg(t.hover))
                            .text_size(px(11.5))
                            .text_color(t.soft)
                            .tooltip(crate::studio::ui::tip(format!("{}  I", tr("Eyedropper"))))
                            .child(tr("Pick"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.design.workspace.update(cx, |w, cx| {
                                    w.tool = super::DesignTool::Eyedropper;
                                    cx.notify();
                                });
                            })),
                    ),
            );
            body.into_any_element()
        };
        col = col.children(self.design_solid_section(node, cx));
        col = col.child(self.design_section(tr("Fill"), fill_body, cx));

        let shadow = node.shadow;
        let sh = shadow.unwrap_or_default();
        let mut fx = div().flex().flex_col().gap(px(6.0));
        fx = fx.child(self.design_toggle_row("di-stroke-on", "Stroke", node.stroke.is_some(), cx, |this, cx| {
            this.design.workspace.update(cx, |w, cx| w.toggle_stroke(cx));
        }));
        if let Some(st) = node.stroke {
            let align = node.more.stroke_align;
            fx = fx
                .child(self.design_bar(cx).children([
                    ("Inside", super::extras::StrokeAlign::Inside),
                    ("Center", super::extras::StrokeAlign::Center),
                    ("Outside", super::extras::StrokeAlign::Outside),
                ].map(|(label, target)| {
                    self.design_choice(format!("dsa-{label}").into(), tr(label).into(), align == target, cx, move |this, cx| {
                        this.design_edit(true, cx, move |n| n.more.stroke_align = target);
                    })
                })))
                .child(self.design_num("dn-sw", "Width", st.width, "", 0.5, |n, v| if let Some(s) = n.stroke.as_mut() { s.width = v.clamp(0.5, 64.0) }, cx))
                .child(self.design_toggle_row("dn-bside", "Each side", node.more.borders.is_some(), cx, |this, cx| {
                    this.design_edit(true, cx, |n| {
                        let w = n.stroke.map_or(1.0, |s| s.width);
                        n.more.borders = if n.more.borders.is_some() { None } else { Some([w; 4]) };
                    })
                }))
                .when_some(node.more.borders, |d, b| {
                    d.child(pair(
                        self.design_num("dn-bt", "Top", b[0], "", 0.5, |n, v| if let Some(b) = n.more.borders.as_mut() { b[0] = v.max(0.0) }, cx),
                        self.design_num("dn-br", "Right", b[1], "", 0.5, |n, v| if let Some(b) = n.more.borders.as_mut() { b[1] = v.max(0.0) }, cx),
                    ))
                    .child(pair(
                        self.design_num("dn-bb", "Bottom", b[2], "", 0.5, |n, v| if let Some(b) = n.more.borders.as_mut() { b[2] = v.max(0.0) }, cx),
                        self.design_num("dn-bl", "Left", b[3], "", 0.5, |n, v| if let Some(b) = n.more.borders.as_mut() { b[3] = v.max(0.0) }, cx),
                    ))
                })
                .child(self.design_num("dn-dash", "Dashes", node.more.dash, "", 1.0, |n, v| n.more.dash = v.clamp(0.0, 200.0), cx))
                .child(self.design_color_row(Tint::Stroke, tr("Color"), st.color, cx));
        }
        fx = fx.child(self.design_toggle_row("di-shadow-on", "Drop shadow", shadow.is_some(), cx, |this, cx| {
            this.design_edit(true, cx, |n| n.shadow = if n.shadow.is_some() { None } else { Some(ShadowEffect::default()) })
        }));
        if shadow.is_some() {
            fx = fx
                .child(pair(
                    self.design_num("dn-sx", "X", sh.x, "", 1.0, |n, v| if let Some(s) = n.shadow.as_mut() { s.x = v }, cx),
                    self.design_num("dn-sy", "Y", sh.y, "", 1.0, |n, v| if let Some(s) = n.shadow.as_mut() { s.y = v }, cx),
                ))
                .child(pair(
                    self.design_num("dn-sb", "Blur", sh.blur, "", 1.0, |n, v| if let Some(s) = n.shadow.as_mut() { s.blur = v.max(0.0) }, cx),
                    self.design_num("dn-ss", "Spread", sh.spread, "", 0.5, |n, v| if let Some(s) = n.shadow.as_mut() { s.spread = v.clamp(-64.0, 64.0) }, cx),
                ))
                .child(self.design_num("dn-so", "Opacity", sh.opacity * 100.0, "%", 1.0, |n, v| if let Some(s) = n.shadow.as_mut() { s.opacity = (v / 100.0).clamp(0.0, 1.0) }, cx))
                .child(self.design_toggle_row("di-shadow-in", "Inner shadow", sh.inset, cx, |this, cx| {
                    this.design_edit(true, cx, |n| if let Some(s) = n.shadow.as_mut() { s.inset = !s.inset })
                }))
                .child(self.design_color_row(Tint::Shadow, tr("Color"), sh.color, cx));
            for (idx, extra) in node.more.shadows.iter().enumerate() {
                let kind = if extra.inset { tr("Inner shadow") } else { tr("Drop shadow") };
                fx = fx.child(
                    div()
                        .h(px(26.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(self.design_sample(extra.color.to_hsla(extra.opacity), 18.0, 6.0, cx))
                        .child(div().flex_1().truncate().text_size(px(12.0)).text_color(t.soft).child(format!("{kind} ({}px)", extra.blur.round() as i32)))
                        .child(icon_button(SharedString::from(format!("ds-rm-{idx}")), "close", 12.0, cx, cx.listener(move |this, _, _, cx| {
                            this.design_edit(true, cx, move |n| {
                                if idx < n.more.shadows.len() {
                                    n.more.shadows.remove(idx);
                                }
                            });
                        })).size(px(22.0)).rounded(px(6.0))),
                );
            }
            fx = fx.child(
                div()
                    .id("ds-add-shadow")
                    .h(px(26.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(4.0))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(t.field)
                    .hover(|s| s.bg(t.hover))
                    .text_size(px(11.5))
                    .text_color(t.soft)
                    .child(icon("plus", 12.0, t.soft))
                    .child(tr("Add inner highlight"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.design_edit(true, cx, |n| {
                            n.more.shadows.push(ShadowEffect { x: 0.0, y: 1.0, blur: 0.0, spread: 0.0, color: ColorHex::rgb(0xFFFFFF), opacity: 0.25, inset: true });
                        });
                    })),
            );
        }
        fx = fx.child(self.design_num("dn-blur", "Layer blur", node.blur, "", 1.0, |n, v| n.blur = v.clamp(0.0, 64.0), cx));
        col = col.child(self.design_part(tr("Line and shadow"), node.stroke.is_some() || node.shadow.is_some() || node.blur > 0.0, fx.into_any_element(), cx));
        col = col.child(self.design_part(tr("Effects"), !node.more.looks.is_empty(), self.design_looks(node, cx), cx));

        if node.kind == NodeKind::Image {
            col = col.child(self.design_section(
                tr("Picture"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(div().mx(px(-9.0)).child(crate::ui::menu_row("dp-pick", Some(icon("image", 15.0, t.muted).into_any_element()), tr("Choose a picture"), false, cx).h(px(30.0)).on_click(cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.choose_picture(cx))))))
                    .child(self.design_picture_tools(node, cx))
                    .child(self.design_toggle_row("dp-whole", "Show all of it", node.more.contain, cx, |this, cx| this.design_edit(true, cx, |n| n.more.contain = !n.more.contain)))
                    .child(self.design_slide("dp-zoom".into(), tr("Zoom"), if node.more.image_zoom > 0.1 { node.more.image_zoom } else { 1.0 }, 1.0, 4.0, Some(1.0), cx, |n, v| n.more.image_zoom = v))
                    .child(pair(
                        self.design_num("dp-px", "Pan X", node.more.image_pos[0] * 100.0, "%", 2.0, |n, v| n.more.image_pos[0] = (v / 100.0).clamp(-1.0, 1.0), cx),
                        self.design_num("dp-py", "Pan Y", node.more.image_pos[1] * 100.0, "%", 2.0, |n, v| n.more.image_pos[1] = (v / 100.0).clamp(-1.0, 1.0), cx),
                    ))
                    .into_any_element(),
                cx,
            ));
        }

        if let Some(s) = node.more.shape {
            col = col.child(self.design_section(
                tr("Shape"),
                pair(
                    self.design_num("dsh-n", "Corners", s.sides as f32, "", 1.0, |n, v| {
                        if let Some(s) = n.more.shape.as_mut() {
                            s.sides = v.clamp(3.0, 60.0) as u8;
                        }
                        n.redraw_shape();
                    }, cx),
                    self.design_num("dsh-i", "Star", (1.0 - s.inner) * 100.0, "%", 1.0, |n, v| {
                        if let Some(s) = n.more.shape.as_mut() {
                            s.inner = (1.0 - v / 100.0).clamp(0.05, 1.0);
                        }
                        n.redraw_shape();
                    }, cx),
                )
                .into_any_element(),
                cx,
            ));
        }

        if let Some(vp) = node.vector.as_ref().filter(|_| node.more.shape.is_none()) {
            let node_id = node.id.clone();
            let shaping_this = self.design.workspace.read(cx).shaping.as_ref().is_some_and(|s| s.id == node.id);
            col = col.child(self.design_section(
                tr("Vector"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(div().h(px(24.0)).flex().items_center().justify_between().child(div().text_size(px(12.0)).text_color(t.muted).child(tr("Points"))).child(div().text_size(px(12.0)).text_color(t.text).child(if node.more.curves.is_empty() { vp.points.len() } else { node.more.curves.iter().map(|r| r.knots.len()).sum() }.to_string())))
                    .when(super::points::shapeable(node), |d| {
                        d.child(
                            div()
                                .id("dv-edit-points")
                                .h(px(28.0))
                                .px(px(10.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(6.0))
                                .rounded_full()
                                .cursor_pointer()
                                .bg(if shaping_this { t.selected } else { t.field })
                                .hover(|s| s.bg(t.hover))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text)
                                .child(icon("pt-bend", 14.0, t.text))
                                .child(tr(if shaping_this { "Done" } else { "Edit points" }))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let id = node_id.clone();
                                    this.design.workspace.update(cx, |w, cx| {
                                        if w.shaping.as_ref().is_some_and(|s| s.id == id) {
                                            w.close_points(cx);
                                        } else {
                                            w.open_points(&id, cx);
                                        }
                                        window.focus(&w.focus, cx);
                                    });
                                })),
                        )
                    })
                    .child(self.design_toggle_row("dv-closed", "Closed path", vp.closed, cx, |this, cx| {
                        this.design.workspace.update(cx, |w, cx| w.toggle_vector_closed(cx));
                    }))
                    .child(self.design_toggle_row("dv-smooth", "Smooth", node.more.smooth, cx, |this, cx| this.design_edit(true, cx, |n| n.more.smooth = !n.more.smooth)))
                    .when(!vp.closed, |d| d.child(self.design_toggle_row("dv-arrow", "Arrow", node.more.arrow, cx, |this, cx| this.design_edit(true, cx, |n| n.more.arrow = !n.more.arrow))))
                    .into_any_element(),
                cx,
            ));
        }

        col = col.child(self.design_presets_section(node, cx));

        col = col.child(self.design_link_section(node, cx));

        col = col.child(self.design_motion_section(node, cx));

        col = col.child(self.design_export_section(cx));

        col = col.child(self.design_code_section(&node.id, cx));

        col.into_any_element()
    }

    fn design_presets_section(&self, node: &DesignNode, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let presets = load_style_presets();
        let node_save = node.clone();
        let mut body = div().flex().flex_col().gap(px(6.0)).child(
            div()
                .id("dp-save-preset")
                .h(px(26.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .rounded_full()
                .cursor_pointer()
                .bg(t.field)
                .hover(|s| s.bg(t.hover))
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.text)
                .child(icon("plus", 12.0, t.text))
                .child(tr("Save as preset"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let mut all = load_style_presets();
                    let label = if node_save.name.trim().is_empty() { format!("Preset {}", all.len() + 1) } else { node_save.name.clone() };
                    all.insert(0, StylePreset::from_node(&node_save, label));
                    all.truncate(24);
                    save_style_presets(&all);
                    this.design.workspace.update(cx, |w, cx| w.set_status(tr("Saved as preset"), cx));
                    cx.notify();
                })),
        );
        if !presets.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(presets.into_iter().enumerate().map(|(i, preset)| {
                        let apply = preset.clone();
                        let swatch = preset.fill.or_else(|| preset.gradient.map(|g| g.from)).unwrap_or(ColorHex::rgb(0x404040));
                        div()
                            .id(SharedString::from(format!("dp-preset-{i}")))
                            .h(px(24.0))
                            .pl(px(5.0))
                            .pr(px(8.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(t.field)
                            .hover(|s| s.bg(t.hover))
                            .child(div().size(px(12.0)).rounded_full().bg(swatch.to_hsla(1.0)))
                            .child(div().max_w(px(90.0)).truncate().text_size(px(11.5)).text_color(t.text).child(preset.name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let p = apply.clone();
                                this.design_edit(true, cx, move |n| p.apply_to(n));
                            }))
                    })),
            );
        }
        self.design_part(tr("Presets"), false, body.into_any_element(), cx)
    }

    fn design_link_section(&self, node: &DesignNode, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let doc = &self.design.workspace.read(cx).doc;
        let frames: Vec<(String, String)> = super::figma::slide_frame_ids(doc).into_iter().filter(|i| !doc.within(&node.id, i) || node.more.link.as_ref() == Some(i)).filter_map(|i| doc.node(&i).map(|n| (i.clone(), n.name.clone()))).take(8).collect();
        let now = node.more.link.clone();
        let web = now.as_ref().filter(|l| doc.node(l).is_none()).cloned();
        let row = |id: SharedString, glyph: &'static str, label: String, on: bool, cx: &mut Context<Self>| crate::ui::menu_row(id, Some(icon(glyph, 15.0, if on { t.text } else { t.muted }).into_any_element()), label, on, cx).h(px(30.0));
        let mut rows = div().mx(px(-9.0)).flex().flex_col();
        for (i, name) in frames {
            let on = now.as_ref() == Some(&i);
            rows = rows.child(row(format!("dk-{i}").into(), "design-frame", name, on, cx).on_click(cx.listener(move |this, _, _, cx| {
                let to = (!on).then(|| i.clone());
                this.design_edit(true, cx, move |n| n.more.link = to);
            })));
        }
        let said = web.clone().unwrap_or_else(|| tr("Paste a web address"));
        rows = rows.child(row("dk-web".into(), "globe", said, web.is_some(), cx).on_click(cx.listener(|this, _, _, cx| {
            let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default().trim().to_string();
            if (text.starts_with("https://") || text.starts_with("http://")) && !text.contains(char::is_whitespace) {
                this.design_edit(true, cx, move |n| n.more.link = Some(text));
            } else {
                this.show_design_toast(tr("Copy a web address first, then press here"), cx);
            }
        })));
        if now.is_some() {
            rows = rows.child(row("dk-none".into(), "close", tr("No link"), false, cx).on_click(cx.listener(|this, _, _, cx| this.design_edit(true, cx, |n| n.more.link = None))));
        }
        self.design_part(tr("A click opens"), now.is_some(), rows.into_any_element(), cx)
    }

    fn design_motion_section(&self, node: &DesignNode, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let m = node.motion;
        let (hs, hy) = m.effective_hover();
        let preview = self.design.workspace.read(cx).motion_preview_since.is_some();
        let preset_btn = |p: MotionPreset, cx: &mut Context<Self>| {
            self.design_choice(SharedString::from(format!("dm-{}", p.key())), tr(p.label()).into(), m.preset == p, cx, move |this, cx| {
                this.design_edit(true, cx, move |n| {
                    n.motion.preset = p;
                    if p == MotionPreset::HoverLift && (n.motion.hover_scale - 1.0).abs() < 1e-4 && n.motion.hover_y.abs() < 1e-4 {
                        n.motion.hover_scale = 1.03;
                        n.motion.hover_y = -4.0;
                    }
                })
            })
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(MotionPreset::ALL.chunks(3).map(|some| self.design_bar(cx).children(some.iter().map(|p| preset_btn(*p, cx)).collect::<Vec<_>>()).children((some.len()..3).map(|_| div().flex_1()))).collect::<Vec<_>>());
        if m.preset != MotionPreset::None {
            let spring = m.preset.springs();
            body = body.child(if spring {
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(self.design_num("dn-mst", "Speed", m.stiffness, "", 5.0, |n, v| n.motion.stiffness = v.clamp(20.0, 1000.0), cx))
                    .child(self.design_num("dn-mda", "Settle", m.damping, "", 1.0, |n, v| n.motion.damping = v.clamp(1.0, 100.0), cx))
                    .into_any_element()
            } else {
                self.design_num("dn-mdu", "Time", m.duration_ms as f32, " ms", 10.0, |n, v| n.motion.duration_ms = v.clamp(50.0, 5000.0) as u32, cx)
            });
            if m.preset != MotionPreset::HoverLift {
                body = body.child(self.design_num("dn-mde", "Wait", m.delay_ms as f32, " ms", 20.0, |n, v| n.motion.delay_ms = v.clamp(0.0, 10000.0) as u32, cx));
            }
        }
        body = body.child(
            div()
                .flex()
                .gap(px(6.0))
                .child(self.design_num("dn-mhs", "Hover size", hs, "", 0.01, |n, v| n.motion.hover_scale = (v.clamp(0.1, 4.0) * 100.0).round() / 100.0, cx))
                .child(self.design_num("dn-mhy", "Hover Y", hy, "", 1.0, |n, v| n.motion.hover_y = v, cx)),
        );
        let row = |id: &'static str, glyph: &'static str, label: &'static str, cx: &mut Context<Self>| crate::ui::menu_row(id, Some(icon(glyph, 15.0, t.muted).into_any_element()), tr(label), false, cx).h(px(30.0));
        let (id, preset) = (node.id.clone(), if matches!(m.preset, MotionPreset::None | MotionPreset::HoverLift) { MotionPreset::SlideUp } else { m.preset });
        body = body.child(
            div()
                .mx(px(-9.0))
                .flex()
                .flex_col()
                .child(row("dm-preview", if preview { "stop" } else { "play" }, if preview { "Stop" } else { "Play" }, cx).on_click(cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.toggle_motion_preview(cx)))))
                .when(node.children.len() > 1, |d| {
                    d.child(row("dm-all", "list", "Bring all in, one by one", cx).on_click(cx.listener(move |this, _, _, cx| {
                        let id = id.clone();
                        this.design.workspace.update(cx, move |w, cx| {
                            w.doc.push_undo();
                            w.doc.animate(&[id], preset);
                            w.persist();
                            w.motion_preview_since = None;
                            w.toggle_motion_preview(cx);
                        })
                    })))
                }),
        );
        self.design_part(tr("Motion"), m.preset != MotionPreset::None, body.into_any_element(), cx)
    }

    fn design_code_section(&self, node_id: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let tab = CODE_TAB.load(Ordering::Relaxed).min(3);
        let code: SharedString = {
            let doc = &self.design.workspace.read(cx).doc;
            let key = (doc.rev(), format!("{}/{node_id}", doc.id), tab);
            let mut seen = self.design.code_seen.borrow_mut();
            match &*seen {
                Some((k, code)) if *k == key => code.clone(),
                _ => {
                    let id = Some(node_id);
                    let code: SharedString = match tab {
                        0 => export::to_framer_motion_tsx(doc, id),
                        1 => export::to_html_css(doc, id),
                        2 => export::to_svg(doc, id),
                        _ => export::to_xml(doc, id),
                    }
                    .into();
                    *seen = Some((key, code.clone()));
                    code
                }
            }
        };
        let shown = code.lines().take(80).collect::<Vec<_>>().join("\n");
        let bar = ["React", "HTML", "SVG", "XML"].into_iter().enumerate().fold(self.design_bar(cx), |bar, (i, label)| {
            bar.child(self.design_choice(format!("dc-tab-{label}").into(), label.into(), tab == i as u8, cx, move |_, cx| {
                CODE_TAB.store(i as u8, Ordering::Relaxed);
                cx.notify();
            }))
        });
        self.design_part(
            tr("Code"),
            false,
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(bar)
                .child(
                    div()
                        .relative()
                        .child(
                            div()
                                .id("dc-code")
                                .max_h(px(220.0))
                                .overflow_scroll()
                                .p(px(10.0))
                                .rounded(px(12.0))
                                .bg(t.field)
                                .font_family("Geist Mono")
                                .text_size(px(11.0))
                                .line_height(px(16.0))
                                .text_color(t.soft)
                                .whitespace_nowrap()
                                .child(shown),
                        )
                        .child(
                            div().absolute().top(px(6.0)).right(px(6.0)).child(
                                icon_button("dc-copy", "copy", 14.0, cx, cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()));
                                    this.show_design_toast(tr("Copied"), cx);
                                }))
                                .bg(t.field)
                                .tooltip(crate::studio::ui::tip(tr("Copy"))),
                            ),
                        ),
                )
                .into_any_element(),
            cx,
        )
    }

    fn render_design_agent_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let empty = self.design.chat.session.items.is_empty();
        let body = if empty { self.render_design_ideas(cx) } else { self.render_talk(&self.design.chat.session, crate::view_chat::Chat::Design, cx) };
        let composer = self.render_composer(cx).into_any_element();
        let t = *Theme::get(cx);
        let ground = t.sidebar.alpha(t.sidebar.a.max(0.92));
        let past = -f32::from(self.design.chat.scroll.handle().offset().y);
        let stopped = self.design.chat.stopped && !self.design.chat.busy() && !empty;
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(body)
                    .when(!empty && past > 2.0, |d| d.child(crate::ui::fade(true, ground, 10.0, 40.0).opacity((past / 40.0).clamp(0.0, 1.0))))
                    .when(!empty, |d| d.child(crate::ui::fade(false, ground, 6.0, 30.0))),
            )
            .when(stopped, |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(px(16.0))
                        .pb(px(10.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(12.5)).text_color(t.muted).child(tr("You stopped Vouy before it was done")))
                        .child(crate::ui::button("da-go-on", tr("Continue"), false, cx).on_click(cx.listener(|this, _, _, cx| this.send_design_prompt(tr("Continue"), cx)))),
                )
            })
            .child(div().flex_none().px(px(10.0)).pb(px(10.0)).child(composer))
            .into_any_element()
    }

    fn render_design_ideas(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let ws = self.design.workspace.read(cx);
        let ideas: [(&str, &str); 4] = if !ws.selected.is_empty() {
            [("palette", "Polish the selection"), ("st-design", "Try another direction for this"), ("design-frame", "Make a phone version"), ("play", "Add motion to this")]
        } else if ws.doc.nodes.is_empty() {
            [("browser-window", "Landing page for a coffee roaster"), ("laptop", "Dashboard for a running app"), ("chat", "Phone screens for a recipe app"), ("play", "Launch slides for a new product")]
        } else {
            [("palette", "Polish this page"), ("search", "Find what looks off and fix it"), ("design-frame", "Make a phone version"), ("st-design", "Make a dark version")]
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_end()
            .px(px(10.0))
            .pb(px(10.0))
            .children(ideas.into_iter().enumerate().map(|(i, (ic, text))| {
                crate::ui::menu_row(SharedString::from(format!("da-idea-{i}")), Some(icon(ic, 15.0, t.muted).into_any_element()), tr(text), false, cx)
                    .h(px(34.0))
                    .on_click(cx.listener(move |this, _, _, cx| this.send_design_prompt(tr(text), cx)))
            }))
            .into_any_element()
    }
}

pub(super) fn reflow(n: &mut DesignNode) {
    if let Some(h) = n.words_height() {
        n.h = h;
    }
}

fn set_corner(n: &mut DesignNode, i: usize, v: f32) {
    let mut c = n.more.corners.unwrap_or([n.radius; 4]);
    c[i] = v.max(0.0);
    n.more.corners = Some(c);
}

fn set_pad(n: &mut DesignNode, side: usize, v: f32) {
    let mut p = n.effective_padding();
    p[side] = v.max(0.0);
    n.set_padding(p);
}

pub(super) fn page_colors(doc: &DesignDocument) -> Vec<u32> {
    let mut seen: std::collections::HashMap<u32, usize> = Default::default();
    for n in &doc.nodes {
        for c in [n.fill, n.stroke.map(|s| s.color), n.gradient.map(|g| g.from), n.gradient.map(|g| g.to)].into_iter().flatten() {
            *seen.entry(c.rgb).or_default() += 1;
        }
    }
    let mut all: Vec<(u32, usize)> = seen.into_iter().collect();
    all.sort_by_key(|(c, n)| (std::cmp::Reverse(*n), *c));
    all.into_iter().take(16).map(|(c, _)| c).collect()
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct StylePreset {
    name: String,
    fill: Option<ColorHex>,
    gradient: Option<GradientFill>,
    stroke: Option<super::model::StrokeStyle>,
    radius: f32,
    corners: Option<[f32; 4]>,
    shadow: Option<ShadowEffect>,
    shadows: Vec<ShadowEffect>,
    looks: Vec<super::looks::Look>,
    motion: super::model::MotionSpec,
}

impl StylePreset {
    fn from_node(n: &DesignNode, name: String) -> Self {
        Self {
            name,
            fill: n.fill,
            gradient: n.gradient,
            stroke: n.stroke,
            radius: n.radius,
            corners: n.more.corners,
            shadow: n.shadow,
            shadows: n.more.shadows.clone(),
            looks: n.more.looks.clone(),
            motion: n.motion,
        }
    }

    fn apply_to(&self, n: &mut DesignNode) {
        n.fill = self.fill;
        n.gradient = self.gradient;
        n.stroke = self.stroke;
        n.radius = self.radius;
        n.more.corners = self.corners;
        n.shadow = self.shadow;
        n.more.shadows = self.shadows.clone();
        n.more.looks = self.looks.clone();
        n.motion = self.motion;
    }
}

fn presets_path() -> std::path::PathBuf {
    DesignDocument::storage_dir().join("presets.json")
}

fn load_style_presets() -> Vec<StylePreset> {
    std::fs::read_to_string(presets_path())
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_style_presets(all: &[StylePreset]) {
    let p = presets_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(all) {
        let _ = std::fs::write(p, text);
    }
}
