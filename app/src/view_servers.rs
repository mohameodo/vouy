//! The person's own servers: the menu under the message box that picks where a
//! new task runs, and the list in Settings.

use gpui::{AnyElement, Context, Entity, SharedString, div, prelude::*, px};

use crate::app::VouyApp;
use crate::i18n::tr;
use crate::remote_engine as re;
use crate::theme::Theme;
use crate::ui::text_input::TextInput;
use crate::ui::{button, field, icon, menu_item, menu_row, menu_title, spinner};
use crate::view_settings::Section;

/// The server whose projects the menu shows. None while they load.
#[derive(Default)]
pub struct Servers {
    open: Option<(String, Option<Result<Vec<re::RemoteRepo>, String>>)>,
    connecting: bool,
}

impl VouyApp {
    pub(crate) fn place_menu(&self, in_worktree: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let here = re::split(&self.cwd).map(|s| s.0.to_string());
        if let Some((id, found)) = &self.servers.open {
            let name = re::server(id).map(|s| s.name).unwrap_or_default();
            let mut items = vec![menu_title(name, cx)];
            let note = |text: String| div().px(px(10.)).py(px(6.)).max_w(px(300.)).text_size(px(12.5)).text_color(t.muted).child(text).into_any_element();
            match found {
                None => items.push(div().px(px(10.)).py(px(6.)).child(spinner("server-wait", 14., t.muted)).into_any_element()),
                Some(Err(e)) => items.push(note(e.clone())),
                Some(Ok(list)) => {
                    for (i, repo) in list.iter().enumerate() {
                        let to = repo.path.clone();
                        let selected = repo.path == self.cwd;
                        let lead_icon = if repo.branch.is_some() { "branch" } else { "folder" };
                        let branch_meta = repo.branch.as_ref().map(|b| {
                            if repo.dirty > 0 {
                                format!("{b} · {}", repo.dirty)
                            } else {
                                b.clone()
                            }
                        });
                        let mut item = menu_row(
                            ("server-project", i),
                            Some(icon(lead_icon, 13.5, if selected { t.text } else { t.muted }).into_any_element()),
                            repo.name.clone(),
                            selected,
                            cx,
                        );
                        if let Some(meta) = branch_meta {
                            item = item.child(div().flex_none().text_size(px(11.5)).text_color(t.muted).child(meta));
                        }
                        items.push(
                            item.on_click(cx.listener(move |this, _, _, cx| this.go_to_project(to.clone(), cx)))
                                .into_any_element(),
                        );
                    }
                    let id = id.clone();
                    let taken: Vec<String> = list.iter().map(|r| r.path.clone()).collect();
                    items.push(menu_item("server-new", tr("New project"), false, cx).on_click(cx.listener(move |this, _, _, cx| this.new_server_project(&id, &taken, cx))).into_any_element());
                }
            }
            return self.popover("instance", items, cx);
        }
        let mut items = vec![
            menu_item("inst-local", tr("Local"), here.is_none() && !in_worktree, cx)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.worktree.picked = false;
                    this.menu = None;
                    this.leave_server(cx);
                    cx.notify();
                }))
                .into_any_element(),
        ];
        if here.is_none() {
            items.push(self.worktree_menu_item(cx));
        }
        for s in re::servers() {
            let id = s.id.clone();
            items.push(
                menu_item(SharedString::from(format!("inst-{id}")), s.name, here.as_ref() == Some(&id), cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_server(id.clone(), cx)))
                    .into_any_element(),
            );
        }
        items.push(
            menu_item("inst-manage", tr("Connect a server"), false, cx)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    this.show_settings(Section::General, cx);
                }))
                .into_any_element(),
        );
        self.popover("instance", items, cx)
    }

    pub(crate) fn toggle_place_menu(&mut self, cx: &mut Context<Self>) {
        self.servers.open = None;
        self.menu = if self.menu.as_deref() == Some("instance") { None } else { Some("instance".into()) };
        cx.notify();
    }

    fn show_server(&mut self, id: String, cx: &mut Context<Self>) {
        self.servers.open = Some((id.clone(), None));
        cx.notify();
        let ask = id.clone();
        let found = cx.background_executor().spawn(async move { re::repos(&ask) });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |app, cx| {
                if let Some((_, list)) = app.servers.open.as_mut().filter(|o| o.0 == id) {
                    *list = Some(found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn go_to_project(&mut self, path: String, cx: &mut Context<Self>) {
        self.menu = None;
        self.worktree.picked = false;
        crate::threads::set_hidden(&path, false);
        if !self.projects.iter().any(|p| p.path == path) {
            self.projects.insert(0, crate::threads::Project { name: crate::threads::display_name(&path), path: path.clone(), threads: vec![] });
        }
        self.new_thread_in(path, cx);
    }

    /// Opens the first project on a server, or makes one. It works with nothing on this computer.
    fn open_server(&mut self, id: String, cx: &mut Context<Self>) {
        let found = cx.background_executor().spawn(async move {
            match re::folders(&id)?.into_iter().next() {
                Some(path) => Ok(path),
                None => re::new_folder(&id, &free_name(&[])),
            }
        });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |app, cx| match found {
                Ok(path) => {
                    app.settings_open = false;
                    app.go_to_project(path, cx);
                }
                Err(e) => app.done(Err(e), "", false, cx),
            });
        })
        .detach();
    }

    fn new_server_project(&mut self, id: &str, taken: &[String], cx: &mut Context<Self>) {
        let name = free_name(taken);
        self.servers.open = Some((id.to_string(), None));
        cx.notify();
        let id = id.to_string();
        let ask = id.clone();
        let made = cx.background_executor().spawn(async move { re::new_folder(&ask, &name) });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |app, cx| match made {
                Ok(path) => app.go_to_project(path, cx),
                Err(e) => {
                    app.servers.open = Some((id, Some(Err(e))));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Back to a project on this computer, when the open one is on a server.
    fn leave_server(&mut self, cx: &mut Context<Self>) {
        if !re::is_remote(&self.cwd) {
            return;
        }
        let local = self.projects.iter().map(|p| p.path.clone()).find(|p| std::path::Path::new(p).is_dir());
        let home = || dirs::home_dir().unwrap_or_default().to_string_lossy().into_owned();
        self.new_thread_in(local.unwrap_or_else(home), cx);
    }

    fn connect_server(&mut self, link: &Entity<TextInput>, cx: &mut Context<Self>) {
        let text = link.read(cx).text().trim().to_string();
        if text.is_empty() || self.servers.connecting {
            return;
        }
        self.servers.connecting = true;
        cx.notify();
        let link = link.clone();
        let pair = cx.background_executor().spawn(async move { re::pair(&text) });
        cx.spawn(async move |this, cx| {
            let made = pair.await;
            let _ = this.update(cx, |app, cx| {
                app.servers.connecting = false;
                if let Ok(ref inst) = made {
                    re::clear_org_info(&inst.id);
                    link.update(cx, |i, cx| i.set_text(String::new(), cx));
                }
                app.done(made.map(|_| ()), "Connected. Pick it under the message box when you start a task.", false, cx);
            });
        })
        .detach();
    }

    fn connect_server_google(&mut self, link: &Entity<TextInput>, cx: &mut Context<Self>) {
        let typed = link.read(cx).text().trim().to_string();
        let target = if !typed.is_empty() {
            typed
        } else if let Some(first) = re::servers().into_iter().next() {
            first.url
        } else {
            String::new()
        };
        match re::google_auth_url(&target) {
            Ok(url) => {
                cx.open_url(&url);
                self.done(Ok(()), "Opened Google sign-in in your browser. Paste the returned link to finish connecting.", false, cx);
            }
            Err(e) => self.done(Err(e), "", false, cx),
        }
    }

    fn connect_server_github(&mut self, link: &Entity<TextInput>, cx: &mut Context<Self>) {
        let typed = link.read(cx).text().trim().to_string();
        let target = if !typed.is_empty() {
            typed
        } else if let Some(first) = re::servers().into_iter().next() {
            first.url
        } else {
            String::new()
        };
        match re::github_auth_url(&target) {
            Ok(url) => {
                cx.open_url(&url);
                self.done(Ok(()), "Opened GitHub sign-in in your browser. Paste the returned link to finish connecting.", false, cx);
            }
            Err(e) => self.done(Err(e), "", false, cx),
        }
    }

    fn open_server_admin(&mut self, server_url: &str, cx: &mut Context<Self>) {
        match re::admin_panel_url(server_url) {
            Ok(url) => cx.open_url(&url),
            Err(e) => self.done(Err(e), "", false, cx),
        }
    }

    fn ensure_org_loaded(&self, id: &str, cx: &mut Context<Self>) {
        if re::org_info(id).is_some() || !re::claim_org_fetch(id) {
            return;
        }
        let id = id.to_string();
        let fetch = cx.background_executor().spawn(async move { re::fetch_org_info(&id) });
        cx.spawn(async move |this, cx| {
            if fetch.await.is_some() {
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    pub(crate) fn server_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = *Theme::get(cx);
        let mut rows: Vec<AnyElement> = re::servers()
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                self.ensure_org_loaded(&s.id, cx);
                let org_line = re::org_info(&s.id).map(|org| match org.user_email {
                    Some(email) => format!("{} · {} / {} seats · {email}", org.name, org.seat_count, org.max_seats),
                    None => format!("{} · {} / {} seats", org.name, org.seat_count, org.max_seats),
                });
                let id_remove = s.id.clone();
                let remove = button(("server-remove", i), tr("Remove"), false, cx).on_click(cx.listener(move |this, _, _, cx| {
                    re::clear_org_info(&id_remove);
                    let res = crate::remote_server::remove_instance(&id_remove);
                    if re::split(&this.cwd).is_some_and(|(srv, _)| srv == id_remove) {
                        this.leave_server(cx);
                    }
                    this.done(res, "Server removed", false, cx);
                }));
                let admin_url = s.url.clone();
                let admin = button(("server-admin", i), tr("Admin Panel"), false, cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.open_server_admin(&admin_url, cx);
                }));
                let id_open = s.id.clone();
                let open = button(("server-open", i), tr("Open"), false, cx).on_click(cx.listener(move |this, _, _, cx| this.open_server(id_open.clone(), cx)));
                self.row(
                    s.name,
                    org_line,
                    div().flex().items_center().gap(px(6.)).child(open).child(admin).child(remove).into_any_element(),
                    cx,
                )
                .into_any_element()
            })
            .collect();
        let link = self.prefs.server_link.clone();
        let google_link = self.prefs.server_link.clone();
        let github_link = self.prefs.server_link.clone();
        rows.push(
            div()
                .py(px(10.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().text_size(px(12.)).text_color(t.muted).child(tr("Run Vouy on a computer that is always on. Paste a server link or connect with Google or GitHub.")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().child(field(&self.prefs.server_link, cx)))
                        .child(button("server-connect", tr(if self.servers.connecting { "Connecting…" } else { "Connect" }), true, cx).on_click(cx.listener(move |this, _, _, cx| this.connect_server(&link, cx)))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(button("server-google", tr("Connect with Google"), false, cx).on_click(cx.listener(move |this, _, _, cx| this.connect_server_google(&google_link, cx))))
                        .child(button("server-github", tr("Connect with GitHub"), false, cx).on_click(cx.listener(move |this, _, _, cx| this.connect_server_github(&github_link, cx)))),
                )
                .into_any_element(),
        );
        rows
    }
}

fn free_name(taken: &[String]) -> String {
    let used = |n: &str| taken.iter().any(|p| p.rsplit('/').next() == Some(n));
    (1..).map(|i| if i == 1 { "project".to_string() } else { format!("project-{i}") }).find(|n| !used(n)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_new_project_never_takes_a_used_name() {
        let taken = ["vouy:/a/work/project".to_string(), "vouy:/a/work/project-2".to_string()];
        assert_eq!(super::free_name(&[]), "project");
        assert_eq!(super::free_name(&taken), "project-3");
    }
}
