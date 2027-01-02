use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::{AnyElement, Context, FontWeight, ImageSource, MouseButton, RenderImage, SharedString, div, img, prelude::*, px};
use serde_json::{Value, json};

use super::DesignWorkspace;
use super::fields::Tint;
use super::kit::on_screen;
use super::looks::{self, Effect, Look};
use super::model::{ColorHex, DesignNode, NodeKind};
use super::solid::SHAPES;
use crate::app::VouyApp;
use crate::i18n::tr;
use crate::studio::ui::tip;
use crate::theme::Theme;
use crate::ui::{button, icon, icon_button};

#[derive(Default)]
pub struct Gallery {
    tried: Vec<(String, usize)>,
}

static PICS: Mutex<Option<HashMap<String, Arc<RenderImage>>>> = Mutex::new(None);

fn pic_key(e: &Effect) -> String {
    format!("{}\n{}", e.name, e.code)
}

fn moves(e: &Effect) -> bool {
    e.code.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == "t")
}

impl DesignWorkspace {
    fn make_here(&mut self, mut what: Value, w: f32, h: f32, cx: &mut Context<Self>) -> Option<String> {
        let inside = self.single_selected().filter(|id| self.doc.node(id).is_some_and(|n| n.kind == NodeKind::Frame));
        let spot = match inside.as_deref().and_then(|id| self.doc.node(id)) {
            Some(f) => [(f.w - w) * 0.5, (f.h - h) * 0.5],
            None => {
                let [x, y] = self.middle();
                [x - w * 0.5, y - h * 0.5]
            }
        };
        for (k, v) in [("action", json!("create")), ("parent", json!(inside)), ("x", json!(spot[0].round())), ("y", json!(spot[1].round())), ("w", json!(w)), ("h", json!(h))] {
            what[k] = v;
        }
        let mut made = vec![];
        self.run_agent_commands(vec![what], &mut made, cx);
        let id = made.into_iter().find(|i| !i.is_empty())?;
        self.selected = std::collections::HashSet::from([id.clone()]);
        self.tool = super::DesignTool::Select;
        self.sync_inspector_inputs(cx);
        Some(id)
    }

    pub(super) fn add_solid(&mut self, cx: &mut Context<Self>) {
        self.make_here(json!({"kind": "solid", "name": tr("3D shape"), "fill": "#E4572E", "solid": {"shape": "cube"}}), 280.0, 280.0, cx);
    }

    pub(super) fn hold_cut(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.cutting = id;
        cx.notify();
    }

    pub(super) fn cut_out(&mut self, cx: &mut Context<Self>) {
        let Some((id, src)) = self.single_selected().and_then(|id| Some((id.clone(), self.doc.node(&id)?.image_src.clone()?))) else { return };
        self.cutting = Some(id.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let from = src.clone();
            let done = cx.background_executor().spawn(async move { super::cutout::cut(&from) }).await;
            let _ = this.update(cx, |this, cx| {
                this.cutting = None;
                match done {
                    Ok(path) if this.doc.node(&id).is_some_and(|n| n.image_src.as_deref() == Some(src.as_str())) => {
                        this.doc.push_undo();
                        if let Some(n) = this.doc.node_mut(&id) {
                            n.image_src = Some(path);
                        }
                        this.persist();
                    }
                    Ok(_) => {}
                    Err(e) => this.set_status(tr(&e), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl VouyApp {
    pub(super) fn toggle_design_gallery(&mut self, cx: &mut Context<Self>) {
        self.design.gallery = if self.design.gallery.is_some() { None } else { Some(Gallery::default()) };
        if self.design.gallery.is_some() {
            self.design.gallery_search.update(cx, |i, cx| i.clear(cx));
            self.load_effect_pics(cx);
        }
        cx.notify();
    }

    fn load_effect_pics(&mut self, cx: &mut Context<Self>) {
        let missing: Vec<Effect> = {
            let mut pics = PICS.lock().unwrap_or_else(|e| e.into_inner());
            let pics = pics.get_or_insert_default();
            looks::own().into_iter().chain(looks::built_in().iter().cloned()).filter(|e| !pics.contains_key(&pic_key(e))).collect()
        };
        if missing.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let base = Arc::new(cx.background_executor().spawn(async { looks::sample(264, 176) }).await);
            for some in missing.chunks(6) {
                let (some, base) = (some.to_vec(), base.clone());
                cx.background_executor()
                    .spawn(async move {
                        for e in some {
                            if let Some(mut pic) = looks::preview(&e, &base) {
                                PICS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(pic_key(&e), on_screen(&mut pic));
                            }
                        }
                    })
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    pub(super) fn use_design_effect(&mut self, e: &Effect, cx: &mut Context<Self>) {
        let tried = self.design.gallery.as_mut().map(|g| std::mem::take(&mut g.tried)).unwrap_or_default();
        let (now, open) = self.design.workspace.update(cx, |w, cx| {
            if w.selected.is_empty() {
                if e.group != "Fill" {
                    return (None, None);
                }
                let id = w.make_here(json!({"kind": "rect", "name": e.name, "fill": "#E7E5E4", "effects": [e.name]}), 480.0, 320.0, cx);
                return (Some(id.map(|i| (i, 0)).into_iter().collect::<Vec<_>>()), Some(0));
            }
            let mut ids: Vec<String> = w.selected.iter().cloned().collect();
            ids.sort();
            let again = ids.len() == tried.len() && ids.iter().zip(&tried).all(|(a, (b, _))| a == b);
            if !again {
                w.doc.push_undo();
            }
            let look = Look::of(e);
            let mut now = vec![];
            for (k, id) in ids.iter().enumerate() {
                let Some(n) = w.doc.node_mut(id) else { continue };
                let at = if again { tried[k].1 } else { n.more.looks.len() };
                if at < n.more.looks.len() {
                    n.more.looks[at] = look.clone();
                } else if at < 8 {
                    n.more.looks.push(look.clone());
                } else {
                    continue;
                }
                now.push((id.clone(), at));
            }
            w.doc.carry_effects(&[look]);
            w.persist();
            cx.notify();
            let open = now.first().map(|n| n.1);
            (Some(now), open)
        });
        let Some(now) = now else { return self.show_design_toast(tr("Select a layer first"), cx) };
        if let Some(g) = self.design.gallery.as_mut() {
            g.tried = now;
        }
        self.design.look_open = open;
        cx.notify();
    }

    fn effect_tile(&self, e: &Effect, pic: Option<Arc<RenderImage>>, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let (one, name, group) = (e.clone(), e.name.clone(), SharedString::from(format!("fx-{}", e.name)));
        div()
            .id(SharedString::from(format!("fx-tile-{}", e.name)))
            .group(group.clone())
            .w(px(w))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px((w * 2.0 / 3.0).round()))
                    .rounded(px(10.0))
                    .overflow_hidden()
                    .bg(t.field)
                    .children(pic.map(|p| img(ImageSource::Render(p)).size_full().rounded(px(10.0))))
                    .hover(|s| s.opacity(0.86))
                    .when(e.own, |d| {
                        d.child(div().absolute().top(px(4.0)).right(px(4.0)).rounded(px(9.0)).bg(t.menu).invisible().group_hover(group, |s| s.visible()).child(
                            icon_button("fx-forget", "trash", 14.0, cx, cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Err(e) = looks::forget(&name) {
                                    this.show_design_toast(e, cx);
                                }
                                cx.notify();
                            }))
                            .size(px(24.0))
                            .tooltip(tip(tr("Delete"))),
                        ))
                    }),
            )
            .child(div().truncate().text_size(px(12.0)).text_color(t.soft).child(if e.own { e.name.clone() } else { tr(&e.name) }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.use_design_effect(&one, cx);
            }))
            .into_any_element()
    }

    pub(super) fn render_design_gallery(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.design.gallery.as_ref()?;
        let t = *Theme::get(cx);
        let typed = self.design.gallery_search.read(cx).text().trim().to_lowercase();
        let fits = |e: &&Effect| typed.is_empty() || [e.name.to_lowercase(), tr(&e.name).to_lowercase(), tr(&e.group).to_lowercase()].iter().any(|s| s.contains(&typed));
        let pics = PICS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
        let own = looks::own();
        let mut parts: Vec<(String, Vec<&Effect>)> = vec![];
        let mine: Vec<&Effect> = own.iter().filter(fits).collect();
        if !mine.is_empty() {
            parts.push((tr("Created by you"), mine));
        }
        for e in looks::built_in().iter().filter(fits) {
            let title = tr(&e.group);
            match parts.iter_mut().find(|p| p.0 == title) {
                Some(p) => p.1.push(e),
                None => parts.push((title, vec![e])),
            }
        }
        let area = self.design.workspace.read(cx).area.get().size;
        let wide = f32::from(area.width).clamp(200.0, 604.0 + 24.0) - 24.0;
        let room = wide - 28.0;
        let across = ((room + 10.0) / 134.0).floor().max(1.0);
        let tile = ((room - 10.0 * (across - 1.0)) / across).floor();
        let none = parts.is_empty();
        let mut list = div().id("fx-list").flex_1().min_h_0().overflow_y_scroll().px(px(14.0)).pb(px(14.0)).flex().flex_col().gap(px(16.0));
        for (title, some) in parts {
            let tiles: Vec<AnyElement> = some.into_iter().map(|e| self.effect_tile(e, pics.get(&pic_key(e)).cloned(), tile, cx)).collect();
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(title))
                    .child(div().flex().flex_wrap().gap_x(px(10.0)).gap_y(px(12.0)).children(tiles)),
            );
        }
        if none {
            let words = typed.clone();
            list = list.child(
                div().flex_1().flex().flex_col().items_center().justify_center().gap(px(10.0)).child(div().text_size(px(13.0)).text_color(t.muted).child(tr("No effect has this name"))).child(
                    button("fx-build", tr("Let Vouy build it"), false, cx).on_click(cx.listener(move |this, _, _, cx| this.ask_for_effect(&words, cx))),
                ),
            );
        }
        let high = (f32::from(area.height) - 110.0).clamp(180.0, 470.0);
        let card = div()
            .id("fx-gallery")
            .w(px(wide))
            .h(px(high))
            .flex()
            .flex_col()
            .rounded(px(16.0))
            .bg(t.menu)
            .overflow_hidden()
            .occlude()
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.design.gallery = None;
                    window.focus(&this.design.workspace.read(cx).focus.clone(), cx);
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .p(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().flex_1().min_w_0().h(px(32.0)).px(px(10.0)).flex().items_center().gap(px(8.0)).rounded(px(10.0)).bg(t.field).text_size(px(13.0)).child(icon("search", 15.0, t.muted)).child(div().flex_1().min_w_0().child(self.design.gallery_search.clone())))
                    .child(icon_button("fx-new", "plus", 16.0, cx, cx.listener(|this, _, _, cx| this.ask_for_effect("", cx))).tooltip(tip(tr("Build an effect with Vouy"))))
                    .child(icon_button("fx-close", "close", 16.0, cx, cx.listener(|this, _, _, cx| {
                        this.design.gallery = None;
                        cx.notify();
                    })).tooltip(tip(tr("Close")))),
            )
            .child(list);
        Some(div().absolute().left_0().right_0().bottom(px(70.0)).flex().justify_center().child(crate::ui::appear("fx-gallery-in", card, 6.0)).into_any_element())
    }

    fn ask_for_effect(&mut self, words: &str, cx: &mut Context<Self>) {
        self.design.gallery = None;
        let text = if words.is_empty() { tr("Build a new effect: ") } else { format!("{}{words}", tr("Build a new effect: ")) };
        self.design.agent_input.update(cx, |i, cx| i.set_text(text, cx));
        if !self.design_agent_shown() {
            self.design.workspace.update(cx, |w, cx| w.set_ai_open(true, cx));
        }
        cx.notify();
    }

    pub(super) fn design_looks(&self, node: &DesignNode, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let mut all = div().flex().flex_col().gap(px(4.0));
        for (i, look) in node.more.looks.iter().enumerate() {
            let Some(e) = looks::find(&self.design.workspace.read(cx).doc, &look.effect) else { continue };
            let open = self.design.look_open == Some(i);
            let off = look.off;
            let group = SharedString::from(format!("look-{i}"));
            let quiet = |id: &'static str, glyph: &'static str, label: &'static str| {
                div().id((id, i)).size(px(24.0)).flex().flex_none().items_center().justify_center().rounded(px(8.0)).cursor_pointer().hover(|s| s.bg(t.hover)).tooltip(tip(tr(label))).child(icon(glyph, 14.0, t.soft))
            };
            all = all.child(
                div()
                    .id(("look", i))
                    .group(group.clone())
                    .mx(px(-9.0))
                    .h(px(30.0))
                    .pl(px(9.0))
                    .pr(px(3.0))
                    .flex()
                    .items_center()
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.0)).text_color(if off { t.muted } else { t.text }).child(if e.own { e.name.clone() } else { tr(&e.name) }))
                    .child(div().invisible().group_hover(group, |s| s.visible()).child(quiet("look-gone", "trash", "Remove").on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.design.look_open = None;
                        this.design_edit(true, cx, move |n| {
                            if i < n.more.looks.len() {
                                n.more.looks.remove(i);
                            }
                        });
                    }))))
                    .child(quiet("look-eye", if off { "eye-off" } else { "eye" }, if off { "Show" } else { "Hide" }).on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.design_edit(true, cx, move |n| n.more.looks[i].off = !off);
                    })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.design.look_open = (!open).then_some(i);
                        cx.notify();
                    })),
            );
            if !open {
                continue;
            }
            for c in &e.controls {
                let (key, now) = (c.name.clone(), look.value(c));
                let label = tr(&worded(&c.name));
                all = all.child(if c.color {
                    self.design_color_row(Tint::Look(i, key), label, ColorHex::rgb(now as u32), cx)
                } else {
                    self.design_slide(format!("look-{i}-{key}").into(), label, now, c.min, c.max, Some(c.value), cx, move |n, v| {
                        if let Some(l) = n.more.looks.get_mut(i) {
                            l.values.insert(key.clone(), v);
                        }
                    })
                });
            }
            if moves(&e) {
                let live = look.live;
                all = all.child(self.design_toggle_row("look-live", "Moves", live, cx, move |this, cx| this.design_edit(true, cx, move |n| n.more.looks[i].live = !live)));
            }
        }
        all.child(div().mx(px(-9.0)).child(crate::ui::menu_row("look-add", Some(icon("plus", 15.0, t.muted).into_any_element()), tr("Add an effect"), false, cx).h(px(30.0)).on_click(cx.listener(|this, _, _, cx| {
            if this.design.gallery.is_none() {
                this.toggle_design_gallery(cx);
            }
        }))))
        .into_any_element()
    }

    pub(super) fn design_picture_tools(&self, node: &DesignNode, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let busy = self.design.workspace.read(cx).cutting.as_ref() == Some(&node.id);
        let row = |id: &'static str, glyph: &'static str, label: String, cx: &mut Context<Self>| crate::ui::menu_row(id, Some(icon(glyph, 15.0, t.muted).into_any_element()), label, false, cx).h(px(30.0));
        let adjusted = node.more.looks.iter().position(|l| l.effect == "Adjust");
        div()
            .mx(px(-9.0))
            .flex()
            .flex_col()
            .when(node.image_src.is_some(), |d| {
                d.child(if busy {
                    div().h(px(30.0)).px(px(9.0)).flex().items_center().gap(px(8.0)).text_size(px(13.0)).child(icon("wand", 15.0, t.muted)).child(crate::ui::shine("dp-cut-busy", tr("Removing the background…"), t.muted, t.text)).into_any_element()
                } else {
                    row("dp-cut", "wand", tr("Remove the background"), cx).on_click(cx.listener(|this, _, _, cx| this.design.workspace.update(cx, |w, cx| w.cut_out(cx)))).into_any_element()
                })
            })
            .child(row("dp-adjust", "sliders", tr("Edit light and color"), cx).on_click(cx.listener(move |this, _, _, cx| {
                this.design.look_open = Some(adjusted.unwrap_or_else(|| {
                    let mut at = 0;
                    this.design_edit(true, cx, |n| {
                        at = n.more.looks.len();
                        n.more.looks.push(Look { effect: "Adjust".into(), ..Look::default() });
                    });
                    at
                }));
                cx.notify();
            })))
            .child(row("dp-filter", "design-effects", tr("Filters"), cx).on_click(cx.listener(|this, _, _, cx| {
                if this.design.gallery.is_none() {
                    this.toggle_design_gallery(cx);
                }
                this.design.gallery_search.update(cx, |i, cx| i.set_text(tr("Color"), cx));
            })))
            .into_any_element()
    }

    pub(super) fn design_solid_section(&self, node: &DesignNode, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = node.more.form?;
        let shapes = |from: usize, cx: &mut Context<Self>| {
            self.design_bar(cx).children(SHAPES.iter().enumerate().skip(from).take(4).map(|(i, name)| {
                self.design_choice(format!("d3-{name}").into(), tr(name).into(), form.shape as usize == i, cx, move |this, cx| {
                    this.design_edit(true, cx, move |n| {
                        if let Some(f) = n.more.form.as_mut() {
                            f.shape = i as u8;
                        }
                    })
                })
            }))
        };
        let mut body = div().flex().flex_col().gap(px(6.0)).child(shapes(0, cx)).child(shapes(4, cx)).child(shapes(8, cx));
        let same = |a: [f32; 3]| (form.metal - a[0]).abs() < 0.01 && (form.rough - a[1]).abs() < 0.01 && (form.glass - a[2]).abs() < 0.01;
        for row in MATERIALS.chunks(4) {
            body = body.child(self.design_bar(cx).children(row.iter().map(|(name, make)| {
                self.design_choice(format!("d3m-{name}").into(), tr(name).into(), same(*make), cx, move |this, cx| {
                    this.design_edit(true, cx, move |n| {
                        if let Some(f) = n.more.form.as_mut() {
                            (f.metal, f.rough, f.glass) = (make[0], make[1], make[2]);
                        }
                    })
                })
            })));
        }
        type Part = fn(&mut looks::Form) -> &mut f32;
        let parts: [(&str, f32, f32, f32, Part); 9] = [
            ("Turn", form.turn, -180.0, 180.0, |f| &mut f.turn),
            ("Tilt", form.tilt, -90.0, 90.0, |f| &mut f.tilt),
            ("Metal", form.metal, 0.0, 1.0, |f| &mut f.metal),
            ("Rough", form.rough, 0.0, 1.0, |f| &mut f.rough),
            ("Glass", form.glass, 0.0, 1.0, |f| &mut f.glass),
            ("Light", form.light, 0.2, 2.0, |f| &mut f.light),
            ("Light from", form.sun, -180.0, 180.0, |f| &mut f.sun),
            ("Shadow", form.shadow, 0.0, 1.0, |f| &mut f.shadow),
            ("Spin", form.spin, -180.0, 180.0, |f| &mut f.spin),
        ];
        for (name, now, lo, hi, part) in parts {
            body = body.child(self.design_slide(format!("d3-{name}-s").into(), tr(name), now, lo, hi, Some(*part(&mut looks::Form::default())), cx, move |n, v| {
                if let Some(f) = n.more.form.as_mut() {
                    *part(f) = v;
                }
            }));
        }
        Some(self.design_section(tr("3D shape"), body.into_any_element(), cx))
    }
}

const MATERIALS: [(&str, [f32; 3]); 8] = [("Clay", [0.0, 0.85, 0.0]), ("Plastic", [0.0, 0.25, 0.0]), ("Rubber", [0.0, 0.55, 0.0]), ("Chrome", [1.0, 0.05, 0.0]), ("Satin", [1.0, 0.35, 0.0]), ("Crystal", [0.0, 0.02, 1.0]), ("Frosted", [0.0, 0.45, 0.9]), ("Candy", [0.0, 0.1, 0.45])];

pub fn worded(name: &str) -> String {
    let name = match name {
        "cx" => "across".to_string(),
        "cy" => "down".to_string(),
        _ => name.replace('_', " "),
    };
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
