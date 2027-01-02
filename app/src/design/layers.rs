
use gpui::{AnyElement, Context, Focusable, FontWeight, MouseButton, SharedString, div, prelude::*, px};

use super::{DesignSidebarTab, RenameTarget};
use super::model::{ColorHex, DesignDocument, NodeKind};
use crate::app::VouyApp;
use crate::i18n::tr;
use crate::studio::ui::tip;
use crate::ui::{icon, icon_button};

#[derive(Clone)]
struct DragLayer {
    id: String,
    name: String,
}

impl Render for DragLayer {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *crate::theme::Theme::get(cx);
        div()
            .px(px(10.0))
            .py(px(5.0))
            .rounded_full()
            .bg(t.menu)
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.text)
            .child(self.name.clone())
    }
}

impl VouyApp {
    pub(crate) fn render_design_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::theme::sidebar_palette(cx);
        let tab = self.design.sidebar_tab;
        let query = self.design.layer_search.read(cx).text().trim().to_lowercase();

        let tab_pill = |id: &'static str, label: &'static str, target: DesignSidebarTab, cx: &mut Context<Self>| {
            let active = tab == target;
            div()
                .id(id)
                .h(px(28.0))
                .px(px(11.0))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .whitespace_nowrap()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active { t.text } else { t.muted })
                .when(active, |d| d.bg(t.selected))
                .when(!active, |d| d.hover(|s| s.bg(t.hover).text_color(t.text)))
                .child(tr(label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.design.sidebar_tab = target;
                    if target == DesignSidebarTab::Assets {
                        this.load_kit(cx);
                    }
                    cx.notify();
                }))
        };

        let bar = div().h(px(40.0)).flex_none().px(px(10.0)).flex().items_center().gap(px(4.0));
        let bar = if self.design.search_open {
            bar.child(
                crate::ui::appear(
                    "ds-search",
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(30.0))
                        .pl(px(11.0))
                        .pr(px(4.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .rounded_full()
                        .bg(t.field)
                        .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                            if e.keystroke.key == "escape" {
                                cx.stop_propagation();
                                this.close_layer_search(window, cx);
                            }
                        }))
                        .child(icon("search", 14.0, t.muted))
                        .child(div().flex_1().min_w_0().text_size(px(13.0)).child(self.design.layer_search.clone()))
                        .child(icon_button("ds-search-close", "close", 13.0, cx, cx.listener(|this, _, window, cx| this.close_layer_search(window, cx))).size(px(22.0)).rounded_full()),
                    0.0,
                ),
            )
        } else {
            bar.child(tab_pill("ds-tab-layers", "Layers", DesignSidebarTab::Layers, cx))
                .child(tab_pill("ds-tab-assets", "Assets", DesignSidebarTab::Assets, cx))
                .child(div().flex_1())
                .child(
                    icon_button("ds-search-open", "search", 15.0, cx, cx.listener(|this, _, window, cx| {
                        this.design.search_open = true;
                        window.focus(&this.design.layer_search.focus_handle(cx), cx);
                        cx.notify();
                    }))
                    .tooltip(tip(tr("Search"))),
                )
        };
        let body: AnyElement = match tab {
            DesignSidebarTab::Layers => self.render_design_layers_body(&query, cx),
            DesignSidebarTab::Assets => self.render_design_assets_body(&query, cx),
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(bar)
            .child(
                div()
                    .id("design-sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.design.layers_scroll)
                    .px(px(8.0))
                    .pb(px(16.0))
                    .child(body),
            )
            .into_any_element()
    }

    fn render_design_layers_body(&self, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::theme::sidebar_palette(cx);
        let (doc, selected, collapsed_layers) = {
            let ws = self.design.workspace.read(cx);
            (self.design.layers_doc(&ws.doc), ws.selected.clone(), ws.collapsed_layers.clone())
        };
        let mut shown = vec![];
        Self::layer_order(&doc, &doc.root_ids, 0, query, &collapsed_layers, &mut shown);
        const ROW: f32 = 29.0;
        let scroll = &self.design.layers_scroll;
        let head = 100.0 + doc.pages.len() as f32 * 31.0;
        let tall = f32::from(scroll.bounds().size.height).max(600.0);
        let first = (((-f32::from(scroll.offset().y) - head) / ROW).floor() as isize - 12).clamp(0, shown.len() as isize) as usize;
        let last = (first + (tall / ROW) as usize + 36).min(shown.len());
        let (above, below) = (first as f32 * ROW, (shown.len() - last) as f32 * ROW);
        let rows: Vec<AnyElement> = shown[first..last].iter().map(|(id, depth)| self.render_design_layer_row(&doc, id, *depth, query, &selected, &collapsed_layers, cx)).collect();

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .id("ds-pages-hdr")
                    .group("ds-pages-grp")
                    .h(px(26.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.design.pages_collapsed = !this.design.pages_collapsed;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.faint)
                            .child(tr("Pages"))
                            .child(
                                icon(if self.design.pages_collapsed { "chevron-right" } else { "chevron-down" }, 10.0, t.faint)
                                    .invisible()
                                    .group_hover("ds-pages-grp", |s| s.visible()),
                            ),
                    )
                    .child(
                        icon_button("ds-add-page-frame", "plus", 13.5, cx, cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.design.workspace.update(cx, |w, cx| w.add_page(cx));
                        }))
                        .size(px(20.0))
                        .rounded(px(6.0)),
                    ),
            )
            .when(!self.design.pages_collapsed, |d| d.child(div().flex().flex_col().gap(px(1.0)).mb(px(6.0)).children(self.render_design_page_rows(cx))))
            .child(
                div()
                    .id("ds-layers-hdr")
                    .group("ds-layers-grp")
                    .h(px(26.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .drag_over::<DragLayer>(move |s, _, _, _| s.bg(t.info.opacity(0.18)))
                    .on_drop(cx.listener(|this, dragged: &DragLayer, _, cx| {
                        let id = dragged.id.clone();
                        this.design.workspace.update(cx, |w, cx| {
                            w.doc.push_undo();
                            if w.doc.move_into(&id, None, None) {
                                w.persist();
                                cx.notify();
                            }
                        });
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.design.layers_collapsed = !this.design.layers_collapsed;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(t.faint).child(tr("Layers")))
                                                        .child(
                                icon(if self.design.layers_collapsed { "chevron-right" } else { "chevron-down" }, 10.0, t.faint)
                                    .invisible()
                                    .group_hover("ds-layers-grp", |s| s.visible()),
                            ),
                    )
                    .child(
                        icon_button("design-add-frame", "plus", 13.5, cx, cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.design.workspace.update(cx, |w, cx| w.add_preset_frame(cx));
                        }))
                        .size(px(20.0))
                        .rounded(px(6.0)),
                    ),
            )
            .when(!self.design.layers_collapsed, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .when(rows.is_empty(), |col| {
                            col.child(
                                div()
                                    .px(px(8.0))
                                    .py(px(12.0))
                                    .text_size(px(12.0))
                                    .text_color(t.muted)
                                    .child(if query.is_empty() {
                                        tr("No layers yet. Add a frame or draw on the canvas.")
                                    } else {
                                        tr("No matching layers")
                                    }),
                            )
                        })
                        .when(above > 0.0, |d| d.child(div().h(px(above - 1.0)).flex_none()))
                        .children(rows)
                        .when(below > 0.0, |d| d.child(div().h(px(below)).flex_none())),
                )
            })
            .into_any_element()
    }

    fn layer_order(doc: &DesignDocument, ids: &[String], depth: usize, query: &str, collapsed: &std::collections::HashSet<String>, out: &mut Vec<(String, usize)>) {
        if depth > 32 {
            return;
        }
        for id in ids.iter().rev() {
            let Some(node) = doc.node(id) else { continue };
            let found = query.is_empty() || node.name.to_lowercase().contains(query) || node.kind.label().to_lowercase().contains(query);
            if !found && !Self::subtree_matches(doc, &node.children, query) {
                continue;
            }
            out.push((id.clone(), depth));
            if !query.is_empty() || !collapsed.contains(id) {
                Self::layer_order(doc, &node.children, depth + 1, query, collapsed, out);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_design_layer_row(
        &self,
        doc: &DesignDocument,
        id: &String,
        depth: usize,
        query: &str,
        selected: &std::collections::HashSet<String>,
        collapsed_layers: &std::collections::HashSet<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
            let t = crate::theme::sidebar_palette(cx);
            let Some(node) = doc.node(id) else { return div().into_any_element() };
            let is_selected = selected.contains(id);
            let has_children = !node.children.is_empty();
            let collapsed = query.is_empty() && collapsed_layers.contains(id);
            let over = self.design.workspace.read(cx).hovered.as_ref() == Some(id);
            let id_over = id.clone();
            let id_select = id.clone();
            let id_ctx = id.clone();
            let id_toggle = id.clone();
            let id_vis = id.clone();
            let id_lock = id.clone();
            let id_ren = id.clone();
            let id_ren_btn = id.clone();
            let name_ren = node.name.clone();
            let name_ren_btn = node.name.clone();
            let renaming = self.design.rename == Some(RenameTarget::Layer(id.clone()));
            let indent = (depth.min(4) as f32) * 14.0 + (depth.clamp(4, 12) - 4) as f32 * 7.0;
            let row_opacity = if node.visible { 1.0 } else { 0.45 };

            let id_drag = id.clone();
            let name_drag = node.name.replace(['\n', '\r'], " ");
            let id_drop = id.clone();
            let drop_is_frame = node.kind == NodeKind::Frame;
            let drop_parent = node.parent.clone();

            div()
                .id(SharedString::from(format!("dl-row-{id}")))
                .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                    let on = *on;
                    this.design.workspace.update(cx, |w, cx| w.point_at_layer(&id_over, on, cx));
                }))
                .on_drag(DragLayer { id: id_drag, name: name_drag }, |d: &DragLayer, _, _, cx| cx.new(|_| d.clone()))
                .drag_over::<DragLayer>(move |s, _, _, _| s.bg(t.info.opacity(0.18)))
                .on_drop(cx.listener(move |this, dragged: &DragLayer, _, cx| {
                    if dragged.id == id_drop {
                        return;
                    }
                    let src = dragged.id.clone();
                    let dst = id_drop.clone();
                    let fallback_parent = drop_parent.clone();
                    this.design.workspace.update(cx, |w, cx| {
                        let (target_parent, index) = if drop_is_frame {
                            (Some(dst.as_str()), None)
                        } else {
                            let idx = match fallback_parent.as_deref().and_then(|p| w.doc.node(p)) {
                                Some(p) => p.children.iter().position(|c| c == &dst),
                                None => w.doc.root_ids.iter().position(|c| c == &dst),
                            };
                            (fallback_parent.as_deref(), idx)
                        };
                        w.doc.push_undo();
                        if w.doc.move_into(&src, target_parent, index) {
                            w.persist();
                            cx.notify();
                        }
                    });
                }))
                .h(px(28.0))
                .pl(px(4.0 + indent))
                .pr(px(4.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .opacity(row_opacity)
                .when(is_selected, |d| d.bg(t.selected))
                .when(!is_selected, |d| d.hover(|s| s.bg(t.hover)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let pos = e.position;
                    this.design.workspace.update(cx, |w, cx| {
                        w.open_context_menu(id_ctx.clone(), pos, cx);
                        window.focus(&w.focus, cx);
                    });
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let additive = e.modifiers.shift || e.modifiers.secondary(cx);
                    this.design.workspace.update(cx, |w, cx| {
                        w.select_node(id_select.clone(), additive, cx);
                        window.focus(&w.focus, cx);
                    });
                    if e.click_count == 2 {
                        this.begin_design_rename(RenameTarget::Layer(id_ren.clone()), name_ren.clone(), window, cx);
                    }
                }))
                .child(if has_children {
                    div()
                        .id(SharedString::from(format!("dl-exp-{id}")))
                        .size(px(16.0))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .hover(|s| s.bg(t.hover))
                        .child(icon(if collapsed { "chevron-right" } else { "chevron-down" }, 10.5, t.faint))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.design.workspace.update(cx, |w, cx| w.toggle_layer_collapsed(&id_toggle, cx));
                        }))
                        .into_any_element()
                } else {
                    div().w(px(16.0)).flex_none().into_any_element()
                })
                .child(icon(
                    node.icon(),
                    13.5,
                    if is_selected {
                        t.text
                    } else if node.kind == NodeKind::Frame {
                        t.soft
                    } else {
                        t.muted
                    },
                ))
                .child(if renaming {
                    self.design_rename_field(None, cx)
                } else {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.0))
                        .font_weight(if node.kind == NodeKind::Frame { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                        .text_color(if is_selected { t.text } else { t.soft })
                        .child(node.name.replace(['\n', '\r'], " "))
                        .into_any_element()
                })
                .when(over && !renaming, |d| {
                    d.child(
                        icon_button(SharedString::from(format!("dl-ren-{id}")), "edit", 12.0, cx, cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.begin_design_rename(RenameTarget::Layer(id_ren_btn.clone()), name_ren_btn.clone(), window, cx);
                        }))
                        .size(px(20.0))
                        .rounded(px(8.0)),
                    )
                })
                .children((over || node.locked).then(|| {
                    icon_button(SharedString::from(format!("dl-lock-{id}")), "lock", 12.0, cx, cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.design.workspace.update(cx, |w, cx| w.toggle_node_lock(&id_lock, cx));
                    }))
                    .size(px(20.0))
                    .rounded(px(8.0))
                }))
                .children((over || !node.visible).then(|| {
                    icon_button(
                        SharedString::from(format!("dl-vis-{id}")),
                        if node.visible { "eye" } else { "eye-off" },
                        12.5,
                        cx,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.design.workspace.update(cx, |w, cx| w.toggle_node_visibility(&id_vis, cx));
                        }),
                    )
                    .size(px(20.0))
                    .rounded(px(8.0))
                }))
                .into_any_element()
    }

    fn subtree_matches(doc: &DesignDocument, ids: &[String], query: &str) -> bool {
        for id in ids {
            let Some(node) = doc.node(id) else { continue };
            if node.name.to_lowercase().contains(query)
                || node.kind.label().to_lowercase().contains(query)
                || Self::subtree_matches(doc, &node.children, query)
            {
                return true;
            }
        }
        false
    }

    fn render_design_page_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = crate::theme::sidebar_palette(cx);
        let (pages, active) = {
            let ws = self.design.workspace.read(cx);
            (ws.doc.pages.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), ws.doc.active_page)
        };
        let can_delete = pages.len() > 1;
        pages
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let on = i == active;
                let renaming = self.design.rename == Some(RenameTarget::Page(i));
                let group = SharedString::from(format!("dpg-{i}"));
                let name_ren = name.clone();
                let name_btn = name.clone();
                let name_menu = name.clone();
                let rows = move || {
                    use crate::right_menu::row;
                    let called = name_menu.clone();
                    let mut all = vec![
                        row("edit", "Rename", move |this, window, cx| this.begin_design_rename(RenameTarget::Page(i), called.clone(), window, cx)),
                    ];
                    if can_delete {
                        all.push(row("trash", "Delete", move |this, _, cx| this.design.workspace.update(cx, |w, cx| w.delete_page(i, cx))).danger());
                    }
                    all
                };
                div()
                    .on_mouse_down(MouseButton::Right, Self::on_right_click(rows, cx))
                    .id(SharedString::from(format!("dp-page-{i}")))
                    .group(group.clone())
                    .h(px(28.0))
                    .pl(px(8.0))
                    .pr(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .when(on, |d| d.bg(t.selected))
                    .when(!on, |d| d.hover(|s| s.bg(t.hover)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.design.workspace.update(cx, |w, cx| w.switch_page(i, cx));
                        if e.click_count == 2 {
                            this.begin_design_rename(RenameTarget::Page(i), name_ren.clone(), window, cx);
                        }
                    }))
                    .child(icon("design-frame", 14.0, if on { t.text } else { t.muted }))
                    .child(if renaming {
                        self.design_rename_field(None, cx)
                    } else {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .font_weight(if on { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                            .text_color(if on { t.text } else { t.soft })
                            .child(name)
                            .into_any_element()
                    })
                    .when(!renaming, |d| {
                        d.child(
                            icon_button(SharedString::from(format!("dp-ren-{i}")), "edit", 12.0, cx, cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.begin_design_rename(RenameTarget::Page(i), name_btn.clone(), window, cx);
                            }))
                            .size(px(20.0))
                            .rounded(px(6.0))
                            .invisible()
                            .group_hover(group.clone(), |s| s.visible()),
                        )
                        .when(can_delete, |d| {
                            d.child(
                                icon_button(SharedString::from(format!("dp-del-{i}")), "trash", 12.0, cx, cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.design.workspace.update(cx, |w, cx| w.delete_page(i, cx));
                                }))
                                .size(px(20.0))
                                .rounded(px(6.0))
                                .invisible()
                                .group_hover(group.clone(), |s| s.visible()),
                            )
                        })
                    })
                    .into_any_element()
            })
            .collect()
    }

    fn render_design_assets_body(&self, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::theme::sidebar_palette(cx);
        const FRAMES: [(&str, &str, f32, f32); 5] =
            [("Desktop", "laptop", 1440.0, 900.0), ("Tablet", "st-doc", 834.0, 1194.0), ("Phone", "tab-ios", 390.0, 844.0), ("Slide", "play", 1920.0, 1080.0), ("Square post", "st-box", 1080.0, 1080.0)];
        let found = |name: &str| query.is_empty() || name.to_lowercase().contains(query) || tr(name).to_lowercase().contains(query);
        let title = |s: &str| div().h(px(26.0)).px(px(8.0)).flex().items_center().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(t.faint).child(tr(s));
        let frames: Vec<AnyElement> = FRAMES
            .into_iter()
            .filter(|f| found(f.0))
            .map(|(name, ic, w, h)| {
                div()
                    .id(SharedString::from(format!("da-frame-{name}")))
                    .h(px(28.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(icon(ic, 15.0, t.muted))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.0)).text_color(t.soft).child(tr(name)))
                    .child(div().text_size(px(12.0)).text_color(t.muted).child(format!("{w} × {h}")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.design.workspace.update(cx, |w_, cx| {
                            w_.add_frame_sized(name, w, h, cx);
                            w_.fit_canvas(cx);
                        });
                    }))
                    .into_any_element()
            })
            .collect();
        let all = super::kit::parts();
        let mut groups: Vec<(&str, Vec<AnyElement>)> = vec![];
        for (i, part) in all.iter().enumerate().filter(|(_, p)| found(&p.name)) {
            let thumb = self.design.kit.get(i).cloned().flatten();
            let tile = div()
                .id(("da-part", i))
                .w(gpui::relative(0.485))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .cursor_pointer()
                .group("da-part")
                .tooltip(tip(tr(&part.detail)))
                .child(
                    div()
                        .h(px(78.0))
                        .p(px(10.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.0))
                        .bg(ColorHex::rgb(0xDEDEDA).to_hsla(1.0))
                        .hover(|s| s.opacity(0.88))
                        .children(thumb.map(|img| crate::ui::appear(("da-thumb", i), super::kit::fitted(&img, 100.0, 58.0), 0.0))),
                )
                .child(div().px(px(4.0)).pb(px(6.0)).truncate().text_size(px(12.0)).text_color(t.soft).child(tr(&part.name)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.design.workspace.update(cx, |w, cx| w.add_part(&super::kit::parts()[i], cx));
                }))
                .into_any_element();
            match groups.last_mut() {
                Some((g, tiles)) if *g == part.group => tiles.push(tile),
                _ => groups.push((&part.group, vec![tile])),
            }
        }
        let none = frames.is_empty() && groups.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .when(!frames.is_empty(), |d| d.child(div().flex().flex_col().gap(px(1.0)).child(title("Frames")).children(frames)))
            .children(groups.into_iter().map(|(g, tiles)| div().child(title(g)).child(div().px(px(4.0)).flex().flex_wrap().justify_between().gap_y(px(4.0)).children(tiles))))
            .when(none, |d| d.child(div().px(px(8.0)).py(px(12.0)).text_size(px(12.5)).text_color(t.muted).child(tr("Nothing found"))))
            .into_any_element()
    }

    fn close_layer_search(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.design.search_open = false;
        self.design.layer_search.update(cx, |s, cx| s.clear(cx));
        window.focus(&self.design.workspace.read(cx).focus.clone(), cx);
        cx.notify();
    }
}
