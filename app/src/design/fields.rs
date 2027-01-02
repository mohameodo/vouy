
use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, DragMoveEvent, Focusable, FontWeight, MouseButton, MouseDownEvent, Pixels, SharedString, Window, div, linear_color_stop, linear_gradient, prelude::*, px, relative};

use super::model::{ColorHex, DesignNode};
use crate::app::VouyApp;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::ui::icon;
use crate::ui::text_input::{PickDown, PickEnter, PickUp};


pub struct NumDrag {
    id: SharedString,
    from: f32,
    value: f32,
    moved: bool,
}

#[derive(Clone)]
enum Typed {
    Number(Rc<dyn Fn(&mut DesignNode, f32)>),
    Color(Tint),
}

pub struct NumEdit {
    id: SharedString,
    to: Typed,
}

struct DragNum(SharedString);
struct DragSpot(SharedString);

#[derive(Clone, Debug, PartialEq)]
pub enum Tint {
    Fill,
    From,
    To,
    Stroke,
    Shadow,
    Page,
    Canvas,
    Look(usize, String),
}

fn to_hsv(rgb: u32) -> [f32; 3] {
    let [r, g, b] = [16, 8, 0].map(|s| ((rgb >> s) & 255) as f32 / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let d = most - least;
    let h = if d <= 0.0 {
        0.0
    } else if most == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if most == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, if most > 0.0 { d / most } else { 0.0 }, most]
}

fn from_hsv([h, s, v]: [f32; 3]) -> u32 {
    [5.0, 3.0, 1.0].iter().fold(0, |rgb, n| {
        let k = (n + h / 60.0).rem_euclid(6.0);
        rgb << 8 | ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u32
    })
}

fn near(a: u32, b: u32) -> bool {
    [16, 8, 0].iter().all(|s| ((a >> s) & 255).abs_diff((b >> s) & 255) < 4)
}

impl gpui::Render for DragNum {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl gpui::Render for DragSpot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub(super) fn calc(text: &str) -> Option<f32> {
    let text: String = text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '°' | '%')).map(|c| if c == ',' { '.' } else { c }).collect();
    let text = text.trim_end_matches("px").trim_end_matches("ms");
    let mut total = None;
    let (mut op, mut start) = ('+', 0);
    for (i, c) in text.char_indices().chain([(text.len(), '+')]) {
        if !matches!(c, '+' | '-' | '*' | '/') || (i == start && i < text.len()) {
            continue;
        }
        let n: f32 = text[start..i].parse().ok()?;
        total = Some(match (total, op) {
            (None, _) => n,
            (Some(a), '+') => a + n,
            (Some(a), '-') => a - n,
            (Some(a), '*') => a * n,
            (Some(a), _) => a / n,
        });
        (op, start) = (c, i + 1);
    }
    total.filter(|n: &f32| n.is_finite())
}

fn typed_color(text: &str) -> Option<u32> {
    let t = text.trim().trim_start_matches('#');
    let whole = if t.len() == 3 { t.chars().flat_map(|c| [c, c]).collect() } else { t.to_string() };
    ColorHex::parse(&format!("#{whole}")).or_else(|| ColorHex::parse(text.trim())).map(|c| c.rgb)
}

fn show(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl VouyApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn design_num(&self, id: &'static str, label: &'static str, value: f32, unit: &'static str, step: f32, set: fn(&mut DesignNode, f32), cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let base = div()
            .flex_1()
            .min_w_0()
            .h(px(28.0))
            .px(px(9.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .rounded(px(14.0))
            .bg(t.on_panel().field)
            .text_size(px(12.0))
            .hover(|s| s.bg(t.selected))
            .child(div().flex_none().text_color(t.muted).child(tr(label)));
        self.design_value(base, id.into(), value, unit, step, Rc::new(set), cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn design_value(&self, base: gpui::Div, id: SharedString, value: f32, unit: &'static str, step: f32, set: Rc<dyn Fn(&mut DesignNode, f32)>, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        if let Some(input) = self.design_typing(&id, step, cx) {
            return base.id(id).child(input).into_any_element();
        }
        let (key, dragged, typed) = (id.clone(), id.clone(), id.clone());
        let pull = set.clone();
        base.id(id.clone())
            .cursor_ew_resize()
            .child(div().flex_1().min_w_0().truncate().text_right().text_color(t.text).child(format!("{}{unit}", show(value))))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.design.num_drag = Some(NumDrag { id: key.clone(), from: e.position.x.into(), value, moved: false });
            }))
            .on_drag(DragNum(id), |d, _, _, cx| cx.new(|_| DragNum(d.0.clone())))
            .on_drag_move::<DragNum>(cx.listener(move |this, e: &DragMoveEvent<DragNum>, _, cx| {
                let Some(d) = this.design.num_drag.as_mut().filter(|d| d.id == dragged) else { return };
                let held = e.event.modifiers;
                let pace = if held.shift { 10.0 } else if held.alt { 0.1 } else { 1.0 };
                let to = d.value + (f32::from(e.event.position.x) - d.from).round() * step * pace;
                let first = !std::mem::replace(&mut d.moved, true);
                let pull = pull.clone();
                this.design_edit(first, cx, move |n| pull(n, to));
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.start_typing(NumEdit { id: typed.clone(), to: Typed::Number(set.clone()) }, show(value), window, cx)))
            .into_any_element()
    }

    fn start_typing(&mut self, edit: NumEdit, now: String, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_num(cx);
        self.design.num_edit = Some(edit);
        self.design.num_input.update(cx, |i, cx| {
            i.set_text(now, cx);
            i.select_whole(cx);
        });
        window.focus(&self.design.num_input.focus_handle(cx), cx);
        cx.notify();
    }

    fn design_typing(&self, id: &SharedString, step: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.design.num_edit.as_ref().filter(|e| e.id == *id)?;
        let t = *Theme::get(cx);
        let back = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| window.focus(&this.design.workspace.read(cx).focus.clone(), cx);
        Some(
            div()
                .flex_1()
                .min_w_0()
                .text_color(t.text)
                .key_context("Picker")
                .on_action(cx.listener(move |this, _: &PickUp, _, cx| this.step_num(step, cx)))
                .on_action(cx.listener(move |this, _: &PickDown, _, cx| this.step_num(-step, cx)))
                .on_action(cx.listener(move |this, _: &PickEnter, window, cx| {
                    this.commit_num(cx);
                    back(this, window, cx);
                }))
                .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, window, cx| {
                    if e.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.design.num_edit = None;
                        back(this, window, cx);
                        cx.notify();
                    }
                }))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.commit_num(cx)))
                .child(self.design.num_input.clone())
                .into_any_element(),
        )
    }

    pub(super) fn commit_num(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.design.num_edit.take() else { return };
        let text = self.design.num_input.read(cx).text().to_string();
        match edit.to {
            Typed::Number(set) => {
                if let Some(v) = calc(&text) {
                    self.design_edit(true, cx, move |n| set(n, v));
                }
            }
            Typed::Color(tint) => {
                if let Some(c) = typed_color(&text) {
                    self.paint_tint(&tint, c, true, cx);
                }
            }
        }
        cx.notify();
    }

    fn step_num(&mut self, by: f32, cx: &mut Context<Self>) {
        let Some(Typed::Number(set)) = self.design.num_edit.as_ref().map(|e| e.to.clone()) else { return };
        let Some(v) = calc(self.design.num_input.read(cx).text()).map(|v| v + by) else { return };
        self.design.num_input.update(cx, |i, cx| {
            i.set_text(show(v), cx);
            i.select_whole(cx);
        });
        self.design_edit(true, cx, move |n| set(n, v));
    }

    pub(super) fn design_hex(&self, tint: Tint, color: Option<ColorHex>, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let id = SharedString::from(format!("hex-{tint:?}"));
        let base = div().w(px(84.0)).flex_none().h(px(26.0)).px(px(8.0)).flex().items_center().rounded(px(8.0)).text_size(px(12.0));
        if let Some(input) = self.design_typing(&id, 1.0, cx) {
            return base.id(id).bg(t.field).child(input).into_any_element();
        }
        let now = color.map(|c| format!("#{:06X}", c.rgb)).unwrap_or_else(|| tr("None"));
        let key = id.clone();
        base.id(id)
            .cursor_text()
            .text_color(t.soft)
            .hover(|s| s.bg(t.field).text_color(t.text))
            .child(now.clone())
            .on_click(cx.listener(move |this, _, window, cx| this.start_typing(NumEdit { id: key.clone(), to: Typed::Color(tint.clone()) }, if color.is_some() { now.clone() } else { "#".into() }, window, cx)))
            .into_any_element()
    }

    pub(super) fn design_sample(&self, color: gpui::Hsla, size: f32, round: f32, cx: &Context<Self>) -> gpui::Div {
        let round = round.min(size * 0.25);
        let t = *Theme::get(cx);
        let half = (size - 2.0) * 0.5;
        div()
            .size(px(size))
            .flex_none()
            .p(px(1.0))
            .rounded(px(round))
            .bg(t.line_strong)
            .child(
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .rounded(px(round - 1.0))
                    .bg(t.canvas)
                    .child(div().absolute().top_0().left_0().size(px(half)).bg(t.hover))
                    .child(div().absolute().bottom_0().right_0().size(px(half)).bg(t.hover))
                    .child(div().absolute().inset_0().bg(color)),
            )
    }

    pub(super) fn design_bar(&self, cx: &Context<Self>) -> gpui::Div {
        div().p(px(2.0)).flex().gap(px(2.0)).rounded(px(14.0)).bg(Theme::get(cx).on_panel().field)
    }

    pub(super) fn design_choice(&self, id: SharedString, label: SharedString, on: bool, cx: &mut Context<Self>, handler: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> gpui::Stateful<gpui::Div> {
        let t = *Theme::get(cx);
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .h(px(24.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.0))
            .cursor_pointer()
            .text_size(px(12.0))
            .text_color(if on { t.text } else { t.muted })
            .when(on, |d| d.bg(t.selected))
            .when(!on, |d| d.hover(|s| s.bg(t.hover).text_color(t.text)))
            .child(div().truncate().child(label))
            .on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
    }

    pub(super) fn design_icon_choice(&self, id: &'static str, glyph: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>, handler: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> gpui::Stateful<gpui::Div> {
        let t = *Theme::get(cx);
        div()
            .id(id)
            .flex_1()
            .h(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.0))
            .cursor_pointer()
            .when(on, |d| d.bg(t.selected))
            .when(!on, |d| d.hover(|s| s.bg(t.hover)))
            .tooltip(crate::studio::ui::tip(tr(label)))
            .child(icon(glyph, 15.0, if on { t.text } else { t.soft }))
            .on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
    }

    pub(super) fn design_drag(&self, id: SharedString, cx: &mut Context<Self>, on: impl Fn(&mut Self, [f32; 2], bool, &mut Context<Self>) + 'static) -> gpui::Stateful<gpui::Div> {
        let spot: Rc<Cell<Bounds<Pixels>>> = Default::default();
        let seen = spot.clone();
        let on = Rc::new(on);
        let moved = on.clone();
        let key = id.clone();
        let place = |at: gpui::Point<Pixels>, b: Bounds<Pixels>| [((at.x - b.left()) / b.size.width.max(px(1.0))).clamp(0.0, 1.0), ((at.y - b.top()) / b.size.height.max(px(1.0))).clamp(0.0, 1.0)];
        div()
            .id(id.clone())
            .group(id.clone())
            .relative()
            .cursor_pointer()
            .child(gpui::canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().inset_0())
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                this.design.sliding = Some(key.clone());
                on(this, place(e.position, spot.get()), true, cx);
                cx.notify();
            }))
            .on_drag(DragSpot(id.clone()), |d, _, _, cx| cx.new(|_| DragSpot(d.0.clone())))
            .on_drag_move::<DragSpot>(cx.listener(move |this, e: &DragMoveEvent<DragSpot>, _, cx| {
                if e.drag(cx).0 == id {
                    moved(this, place(e.event.position, e.bounds), false, cx);
                }
            }))
    }

    fn design_knob(&self, id: &SharedString, size: f32, color: gpui::Hsla, cx: &Context<Self>) -> gpui::Div {
        let held = self.design.sliding.as_ref() == Some(id) && cx.has_active_drag();
        div().absolute().size(px(size)).ml(px(-size / 2.0)).mt(px(-size / 2.0)).rounded_full().bg(color).when(!held, |d| d.invisible().group_hover(id.clone(), |s| s.visible()))
    }

    pub(super) fn design_slide(&self, id: SharedString, label: String, now: f32, min: f32, max: f32, usual: Option<f32>, cx: &mut Context<Self>, set: impl Fn(&mut DesignNode, f32) + 'static) -> AnyElement {
        let t = *Theme::get(cx);
        let set: Rc<dyn Fn(&mut DesignNode, f32)> = Rc::new(move |n, v| set(n, v.clamp(min, max)));
        let (typed, back) = (set.clone(), set.clone());
        let number = SharedString::from(format!("{id}-n"));
        let at = ((now - min) / (max - min).max(1e-6)).clamp(0.0, 1.0);
        let fine = if max - min >= 20.0 { 1.0 } else if max - min > 2.0 { 10.0 } else { 100.0 };
        let knob = self.design_knob(&id, 10.0, t.text, cx).left(relative(at)).top(relative(0.5));
        div()
            .h(px(26.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .id(SharedString::from(format!("{id}-l")))
                    .w(px(72.0))
                    .flex_none()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(t.muted)
                    .child(label)
                    .when_some(usual, |d, usual| {
                        d.cursor_pointer().hover(|s| s.text_color(t.text)).tooltip(crate::studio::ui::tip(tr("Double click to reset"))).on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                            if e.click_count() == 2 {
                                let back = back.clone();
                                this.design_edit(true, cx, move |n| back(n, usual));
                            }
                        }))
                    }),
            )
            .child(
                self.design_drag(id, cx, move |this, [x, _], first, cx| {
                    let v = ((min + (max - min) * x) * fine).round() / fine;
                    let set = set.clone();
                    this.design_edit(first, cx, move |n| set(n, v));
                })
                .flex_1()
                .h(px(20.0))
                .child(div().absolute().left_0().right_0().top(px(8.5)).h(px(3.0)).rounded_full().bg(t.line_strong).child(div().h_full().w(relative(at)).rounded_full().bg(t.soft)))
                .child(knob),
            )
            .child(self.design_value(div().w(px(46.0)).flex_none().h(px(24.0)).px(px(6.0)).mr(px(-6.0)).flex().items_center().rounded(px(8.0)).text_size(px(12.0)).hover(|s| s.bg(t.field)), number, now, "", 1.0 / fine, typed, cx))
            .into_any_element()
    }

    pub(super) fn design_swatch(&self, tint: Tint, color: Option<ColorHex>, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        div()
            .id(SharedString::from(format!("swatch-{tint:?}")))
            .cursor_pointer()
            .hover(|s| s.opacity(0.85))
            .child(self.design_sample(color.map_or(t.field, |c| c.to_hsla(1.0)), 24.0, 8.0, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.design.tint = if this.design.tint.as_ref() == Some(&tint) { None } else { Some(tint.clone()) };
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn design_alpha_value(&self, tint: Tint, alpha: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let id = SharedString::from(format!("alpha-num-{tint:?}"));
        let tint_set = tint.clone();
        self.design_value(
            div().w(px(46.0)).flex_none().h(px(26.0)).px(px(6.0)).flex().items_center().justify_end().rounded(px(8.0)).text_size(px(12.0)).hover(|s| s.bg(t.field)),
            id,
            (alpha * 100.0).round(),
            "%",
            1.0,
            Rc::new(move |n, v| {
                let a = (v / 100.0).clamp(0.0, 1.0);
                match &tint_set {
                    Tint::Fill => { if let Some(c) = n.fill.as_mut() { c.a = a; } }
                    Tint::From => { if let Some(g) = n.gradient.as_mut() { g.from.a = a; } }
                    Tint::To => { if let Some(g) = n.gradient.as_mut() { g.to.a = a; } }
                    Tint::Stroke => { if let Some(s) = n.stroke.as_mut() { s.color.a = a; } }
                    Tint::Shadow => { if let Some(s) = n.shadow.as_mut() { s.opacity = a; } }
                    _ => {}
                }
            }),
            cx,
        )
    }

    pub(super) fn design_color_row(&self, tint: Tint, label: String, color: ColorHex, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let has_alpha = matches!(tint, Tint::Fill | Tint::From | Tint::To | Tint::Stroke | Tint::Shadow);
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .h(px(28.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(12.0))
                    .child(div().w(px(62.0)).flex_none().truncate().text_color(t.muted).child(label))
                    .child(self.design_swatch(tint.clone(), Some(color), cx))
                    .child(self.design_hex(tint.clone(), Some(color), cx))
                    .when(has_alpha, |d| d.child(div().flex_1()).child(self.design_alpha_value(tint.clone(), color.a, cx))),
            )
            .children(self.design_picker(&tint, Some(color), cx))
            .into_any_element()
    }

    pub(super) fn design_picker(&self, tint: &Tint, color: Option<ColorHex>, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.design.tint.as_ref() != Some(tint) {
            return None;
        }
        let now = color.unwrap_or(ColorHex::rgb(0x262626));
        let [h, s, v] = to_hsv(now.rgb);
        let hue = if near(from_hsv([self.design.hue, s, v]), now.rgb) { self.design.hue } else { h };
        let full = ColorHex::rgb(from_hsv([hue, 1.0, 1.0])).to_hsla(1.0);
        let white = gpui::white();
        let (shade, strip, alpha_id) = (
            SharedString::from(format!("shade-{tint:?}")),
            SharedString::from(format!("hue-{tint:?}")),
            SharedString::from(format!("alpha-{tint:?}")),
        );
        let dot = |id: &SharedString, c: gpui::Hsla| self.design_knob(id, 14.0, white, cx).p(px(2.0)).child(div().size_full().rounded_full().bg(c));
        let (a, b, c_knob) = (
            dot(&shade, now.to_hsla(1.0)).left(relative(s)).top(relative(1.0 - v)),
            dot(&strip, full).left(relative(hue / 360.0)).top(relative(0.5)),
            dot(&alpha_id, now.to_hsla(1.0)).left(relative(now.a.clamp(0.0, 1.0))).top(relative(0.5)),
        );
        let (one, two, three) = (tint.clone(), tint.clone(), tint.clone());
        let has_alpha = matches!(tint, Tint::Fill | Tint::From | Tint::To | Tint::Stroke | Tint::Shadow);
        let t = *Theme::get(cx);
        let mut used = super::inspector::page_colors(&self.design.workspace.read(cx).doc);
        if *tint == Tint::Canvas {
            used = [0xFFFFFF, 0xF6F4EF, 0xE8ECEF, 0xDCE5DC, 0x1E2329, 0x17201B, 0x121212, 0x0A0A0A].into_iter().chain(used).fold(vec![], |mut all, c| {
                if !all.contains(&c) {
                    all.push(c);
                }
                all
            });
            used.truncate(20);
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    self.design_drag(shade, cx, move |this, [x, y], first, cx| {
                        this.design.hue = hue;
                        this.paint_tint(&one, from_hsv([hue, x, 1.0 - y]), first, cx);
                    })
                    .h(px(132.0))
                    .child(div().absolute().inset_0().rounded(px(10.0)).bg(linear_gradient(90.0, linear_color_stop(white, 0.0), linear_color_stop(full, 1.0))))
                    .child(div().absolute().inset_0().rounded(px(10.0)).bg(linear_gradient(0.0, linear_color_stop(gpui::black(), 0.0), linear_color_stop(gpui::black().opacity(0.0), 1.0))))
                    .child(a),
                )
                .child(
                    self.design_drag(strip, cx, move |this, [x, _], first, cx| {
                        this.design.hue = (x * 360.0).min(359.9);
                        this.paint_tint(&two, from_hsv([this.design.hue, s, v]), first, cx);
                    })
                    .h(px(16.0))
                    .child(div().absolute().left_0().right_0().top(px(4.0)).h(px(8.0)).flex().children((0..6).map(|i| {
                        let c = |k: i32| ColorHex::rgb(from_hsv([(k * 60) as f32, 1.0, 1.0])).to_hsla(1.0);
                        div().flex_1().h_full().when(i == 0, |d| d.rounded_l_full()).when(i == 5, |d| d.rounded_r_full()).bg(linear_gradient(90.0, linear_color_stop(c(i), 0.0), linear_color_stop(c(i + 1), 1.0)))
                    })))
                    .child(b),
                )
                .when(has_alpha, |d| {
                    let solid_rgb = ColorHex::rgb(now.rgb).to_hsla(1.0);
                    let clear_rgb = ColorHex::rgb(now.rgb).to_hsla(0.0);
                    d.child(
                        self.design_drag(alpha_id, cx, move |this, [x, _], first, cx| {
                            this.paint_alpha(&three, (x * 100.0).round() / 100.0, first, cx);
                        })
                        .h(px(16.0))
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(4.0))
                                .h(px(8.0))
                                .overflow_hidden()
                                .rounded_full()
                                .bg(t.field)
                                .child(div().size_full().bg(linear_gradient(90.0, linear_color_stop(clear_rgb, 0.0), linear_color_stop(solid_rgb, 1.0)))),
                        )
                        .child(c_knob),
                    )
                })
                .when(used.len() > 1, |d| {
                    d.child(div().flex().flex_wrap().gap(px(6.0)).children(used.into_iter().map(|c| {
                        let to = tint.clone();
                        div()
                            .id(SharedString::from(format!("used-{tint:?}-{c:06x}")))
                            .cursor_pointer()
                            .child(self.design_sample(ColorHex::rgb(c).to_hsla(1.0), 20.0, 7.0, cx))
                            .hover(|s| s.opacity(0.8))
                            .tooltip(crate::studio::ui::tip(format!("#{c:06X}")))
                            .on_click(cx.listener(move |this, _, _, cx| this.paint_tint(&to, c, true, cx)))
                    })))
                })
                .into_any_element(),
        )
    }

    fn paint_alpha(&mut self, tint: &Tint, alpha: f32, undo: bool, cx: &mut Context<Self>) {
        let a = alpha.clamp(0.0, 1.0);
        let tint = tint.clone();
        self.design_edit(undo, cx, move |n| match tint {
            Tint::Fill => { if let Some(c) = n.fill.as_mut() { c.a = a; } }
            Tint::From => { if let Some(g) = n.gradient.as_mut() { g.from.a = a; } }
            Tint::To => { if let Some(g) = n.gradient.as_mut() { g.to.a = a; } }
            Tint::Stroke => { if let Some(s) = n.stroke.as_mut() { s.color.a = a; } }
            Tint::Shadow => { if let Some(s) = n.shadow.as_mut() { s.opacity = a; } }
            _ => {}
        });
    }

    fn paint_tint(&mut self, tint: &Tint, rgb: u32, undo: bool, cx: &mut Context<Self>) {
        if *tint == Tint::Page {
            let Some((c, uses)) = self.design.recolor.as_mut() else { return };
            *c = rgb;
            let uses = uses.clone();
            return self.design.workspace.update(cx, |w, cx| {
                if undo {
                    w.doc.push_undo();
                }
                w.doc.paint_uses(&uses, rgb);
                w.persist();
                cx.notify();
            });
        }
        if *tint == Tint::Canvas {
            return self.design.workspace.update(cx, |w, cx| w.set_canvas_bg(Some(ColorHex::rgb(rgb)), cx));
        }
        let tint = tint.clone();
        self.design_edit(undo, cx, move |n| {
            let put = |c: &mut ColorHex| c.rgb = rgb;
            match tint {
                Tint::Fill => put(n.fill.get_or_insert(ColorHex::rgb(rgb))),
                Tint::From => n.gradient.iter_mut().for_each(|g| put(&mut g.from)),
                Tint::To => n.gradient.iter_mut().for_each(|g| put(&mut g.to)),
                Tint::Stroke => n.stroke.iter_mut().for_each(|s| put(&mut s.color)),
                Tint::Shadow => n.shadow.iter_mut().for_each(|s| put(&mut s.color)),
                Tint::Look(i, name) => {
                    if let Some(l) = n.more.looks.get_mut(i) {
                        l.values.insert(name, rgb as f32);
                    }
                }
                Tint::Page | Tint::Canvas => {}
            }
        });
    }

    pub(super) fn design_section(&self, title: String, body: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        self.design_part(title, true, body, cx)
    }

    pub(super) fn design_part(&self, title: String, usual: bool, body: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let open = self.design.folds.get(&title).copied().unwrap_or(usual);
        let key = title.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .pt(px(8.0))
            .border_t_1()
            .border_color(t.line_strong.opacity(0.35))
            .child(
                div()
                    .id(SharedString::from(format!("part-{title}")))
                    .mx(px(-6.0))
                    .h(px(26.0))
                    .px(px(6.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if open { t.text } else { t.soft })
                    .child(title.clone())
                    .child(icon(if open { "minus" } else { "plus" }, 13.0, if open { t.soft } else { t.muted }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.design.folds.insert(key.clone(), !open);
                        let _ = crate::db::set_pref("design_folds", serde_json::json!(this.design.folds));
                        cx.notify();
                    })),
            )
            .when(open, |d| d.child(crate::ui::appear(SharedString::from(format!("part-in-{title}")), div().child(body), -3.0)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{calc, from_hsv, near, to_hsv};

    #[test]
    fn colors_survive_the_picker() {
        for c in [0x000000, 0xFFFFFF, 0xE4572E, 0x2BD48A, 0x1234FE, 0x808080] {
            assert!(near(from_hsv(to_hsv(c)), c), "{c:06X}");
        }
    }

    #[test]
    fn a_typed_color_can_be_short() {
        for (text, c) in [("#1a2B3c", Some(0x1A2B3C)), ("fff", Some(0xFFFFFF)), (" e4572e ", Some(0xE4572E)), ("#12", None), ("", None)] {
            assert_eq!(super::typed_color(text), c, "{text:?}");
        }
    }

    #[test]
    fn typed_numbers_and_small_sums() {
        for (text, n) in [("120", 120.0), ("-8", -8.0), ("120 + 16", 136.0), ("390/2", 195.0), ("10*-2", -20.0), ("45°", 45.0), ("1,5", 1.5), ("80px", 80.0)] {
            assert_eq!(calc(text), Some(n), "{text}");
        }
        for bad in ["", "abc", "4+", "1/0"] {
            assert_eq!(calc(bad), None, "{bad}");
        }
    }
}
