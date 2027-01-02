use std::rc::Rc;

use gpui::{AnyElement, Context, MouseButton, MouseDownEvent, Pixels, Point, Window, div, prelude::*, px};

use crate::app::VouyApp;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::ui::icon;

type Act = Rc<dyn Fn(&mut VouyApp, &mut Window, &mut Context<VouyApp>)>;

#[derive(Clone)]
pub struct Row {
    icon: &'static str,
    label: String,
    danger: bool,
    act: Act,
}

pub fn row(icon: &'static str, label: &str, act: impl Fn(&mut VouyApp, &mut Window, &mut Context<VouyApp>) + 'static) -> Row {
    Row { icon, label: tr(label), danger: false, act: Rc::new(act) }
}

impl Row {
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

pub struct RightMenu {
    at: Point<Pixels>,
    seq: usize,
    focus: gpui::FocusHandle,
    before: Option<gpui::FocusHandle>,
    rows: Vec<Row>,
}

pub fn copy_row(label: &str, text: String) -> Row {
    row("copy", label, move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone())))
}

pub fn file_rows(path: &std::path::Path) -> Vec<Row> {
    let (open, show) = (path.to_path_buf(), path.to_path_buf());
    vec![
        row("external", "Open", move |_, _, _| crate::config::reveal(&open)),
        row("folder", "Show in folder", move |_, _, _| crate::media_viewer::show_in_folder(&show)),
        copy_row("Copy path", path.display().to_string()),
    ]
}

impl VouyApp {
    pub(crate) fn open_right_menu(&mut self, at: Point<Pixels>, rows: Vec<Row>, window: &mut Window, cx: &mut Context<Self>) {
        let seq = self.right_menu.as_ref().map_or(0, |m| m.seq + 1);
        let before = match self.right_menu.take() {
            Some(old) => old.before,
            None => window.focused(cx),
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.right_menu = Some(RightMenu { at, seq, focus, before, rows });
        cx.notify();
    }

    pub(crate) fn close_right_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(before) = self.right_menu.take().filter(|m| m.focus.is_focused(window)).and_then(|m| m.before) {
            window.focus(&before, cx);
        }
        cx.notify();
    }

    pub(crate) fn on_right_click(rows: impl Fn() -> Vec<Row> + 'static, cx: &mut Context<Self>) -> impl Fn(&MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.open_right_menu(e.position, rows(), window, cx);
        })
    }

    pub(crate) fn open_page_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut rows = vec![
            row("compose", "New task", |this, _, cx| this.new_thread(cx)),
            row("design-pen", "New design", |this, _, cx| this.new_design(crate::design::model::Template::Blank, cx)),
            row("search", "Search", |this, window, cx| this.start_search(window, cx)),
            row("sidebar", if self.sidebar { "Hide sidebar" } else { "Show sidebar" }, |this, _, cx| this.toggle_sidebar(cx)),
        ];
        rows.push(row("settings", "Settings", |this, _, cx| this.show_settings(crate::view_settings::Section::General, cx)));
        self.open_right_menu(at, rows, window, cx);
    }

    pub(crate) fn render_right_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *Theme::get(cx);
        let menu = self.right_menu.as_ref()?;
        let list = div()
            .id("right-menu")
            .track_focus(&menu.focus)
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_right_menu(window, cx);
                }
            }))
            .min_w(px(188.))
            .max_w(px(280.))
            .p(px(5.))
            .rounded(px(14.))
            .bg(t.menu)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_right_menu(window, cx)))
            .children(menu.rows.iter().enumerate().map(|(i, r)| {
                let color = if r.danger { t.danger } else { t.soft };
                let act = r.act.clone();
                crate::ui::menu_row(("right-menu-row", i), Some(icon(r.icon, 15., color).into_any_element()), r.label.clone(), false, cx).text_color(color).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_right_menu(window, cx);
                    act(this, window, cx);
                    cx.notify();
                }))
            }));
        Some(gpui::deferred(gpui::anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(crate::ui::appear(("right-menu-pop", menu.seq), list, -4.))).priority(3).into_any_element())
    }
}
