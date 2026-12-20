use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub(super) struct State {
    scope: Option<Scope>,
    note: Option<bool>,
    pending: HashMap<String, bool>,
    scroll: ScrollHandle,
    adding: bool,
    submitting: bool,
    finding: bool,
    icons: HashMap<String, Option<Arc<Image>>>,
    loading: usize,
}

fn fate(tunnel: Tunnel, scope: Scope, checked: bool) -> &'static str {
    match (tunnel, scope, checked) {
        (Tunnel::Off, _, _) => "fateDirect",
        (_, Scope::None, _) => "fateClosed",
        (Tunnel::Up, Scope::Split, true) => "fateDirect",
        (Tunnel::Up, Scope::Split, false) => "splitDefault",
        (_, Scope::Whitelist, false) => "fateFenced",
        (Tunnel::Up, _, _) => "fateUp",
        _ => "fateClosed",
    }
}

fn split_edits<'a>(status: &'a Status, pending: &HashMap<String, bool>) -> Vec<(&'a str, bool)> {
    if status.scope != Scope::Split {
        return Vec::new();
    }
    status
        .apps
        .iter()
        .filter_map(|app| {
            let desired = *pending.get(&app.path)?;
            (desired != status.settings.direct_apps.contains(&app.path))
                .then_some((app.path.as_str(), desired))
        })
        .collect()
}

fn merge_direct_apps(current: &[String], edits: &[(&str, bool)]) -> Vec<String> {
    current
        .iter()
        .filter(|path| {
            !edits
                .iter()
                .any(|(changed, selected)| path.as_str() == *changed && !selected)
        })
        .cloned()
        .chain(
            edits
                .iter()
                .filter(|(path, selected)| *selected && !current.iter().any(|p| p == path))
                .map(|(path, _)| (*path).to_owned()),
        )
        .collect()
}
impl Shell {
    pub(super) fn apps_status_scope(&mut self, next: Option<Scope>) {
        if let Some(next) = next
            && self.apps.scope != Some(next)
        {
            if self.apps.scope.is_some() {
                self.apps.pending.clear();
            }
            self.apps.scope = Some(next);
            self.apps.note = None;
        }
    }

    pub(super) fn apps_pending(&self) -> usize {
        self.status
            .as_ref()
            .map_or(0, |status| split_edits(status, &self.apps.pending).len())
    }

    pub(super) fn pending_split(&self) -> bool {
        self.apps_pending() > 0
    }

    pub(super) fn direct_apps(&self) -> Vec<String> {
        self.status.as_ref().map_or_else(Vec::new, |status| {
            merge_direct_apps(
                &status.settings.direct_apps,
                &split_edits(status, &self.apps.pending),
            )
        })
    }

    fn set_app_checked(&mut self, path: String, enabled: bool, cx: &mut Context<Self>) {
        let Some(status) = self.status.as_ref() else {
            return;
        };
        let Some(app) = status.apps.iter().find(|app| app.path == path) else {
            return;
        };
        if status.scope == Scope::Split {
            let saved = status.settings.direct_apps.contains(&path);
            let want = !self.apps.pending.get(&path).copied().unwrap_or(saved);
            if want == saved {
                self.apps.pending.remove(&path);
            } else {
                self.apps.pending.insert(path, want);
            }
            cx.notify();
        } else if app.enabled == enabled {
            self.act(
                Request::SetApp {
                    path,
                    enabled: !enabled,
                },
                cx,
            );
        }
    }

    fn apply_split_apps(&mut self, cx: &mut Context<Self>) {
        let Some(status) = self.status.as_ref() else {
            return;
        };
        if !self.pending_split() || self.busy != 0 {
            return;
        }
        let mut settings = status.settings.clone();
        let pending = self.apps.pending.clone();
        settings.direct_apps = self.direct_apps();
        self.act_then(
            Request::SetSettings { settings },
            cx,
            move |s, response, cx| {
                if response.is_some_and(|r| !matches!(r, Response::Error { .. })) {
                    s.apps
                        .pending
                        .retain(|path, want| pending.get(path) != Some(want));
                }
                cx.notify();
            },
        );
    }
    pub(super) fn apps_tick(&mut self, cx: &mut Context<Self>) {
        self.poll_connections(cx);
    }

    fn open_app_folder(&mut self, path: String, cx: &mut Context<Self>) {
        if self.demo {
            return;
        }
        let task = cx.background_spawn(async move {
            let path = std::path::Path::new(&path);
            let Some(folder) = path.parent().filter(|parent| parent.is_absolute()) else {
                return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
            };
            if !folder.metadata()?.is_dir() {
                return Err(std::io::Error::from(std::io::ErrorKind::NotADirectory));
            }
            Ok(folder.to_path_buf())
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |s, cx| match result {
                Ok(folder) => cx.open_with_system(&folder),
                Err(error) => {
                    s.error = Some(core_ipc::tf!("не удалось открыть каталог: {}", error));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn danger_close(&self, id: String, label: String) -> Stateful<Div> {
        let p = self.p;
        row()
            .group(id.clone())
            .id(id.clone())
            .tab_index(0)
            .focus_visible(move |s| s.border_1().border_color(p.accent))
            .size(px(32.))
            .flex_none()
            .relative()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .tooltip(tip(label))
            .hover(move |d| d.bg(p.hover))
            .child(icon("close", 16., p.ink))
            .child(
                row()
                    .id(format!("{id}-danger"))
                    .absolute()
                    .inset_0()
                    .justify_center()
                    .invisible()
                    .group_hover(id, |style| style.visible())
                    .child(icon("close", 16., p.fault)),
            )
    }

    pub(super) fn list_empty(&self, text: String) -> Div {
        div()
            .px(px(12.))
            .py(px(24.))
            .text_center()
            .text_size(px(13.))
            .text_color(self.p.muted)
            .child(text)
    }

    pub(super) fn list_search(
        &mut self,
        key: &'static str,
        label: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let flush = key != "browser-node-search";
        let field = if flush {
            self.input_flush(key, self.t(label), cx)
        } else {
            self.input(key, self.t(label), cx)
        };
        row()
            .relative()
            .flex_none()
            .child(field.flex_1().min_w_0())
            .when(!self.value(key, cx).is_empty(), |d| {
                d.child(
                    self.ib(format!("clear-{key}"), "close", self.t("cancel"))
                        .absolute()
                        .right_0()
                        .when(flush, |d| d.top(px(4.)))
                        .on_click(cx.listener(move |s, _, win, cx| {
                            s.set_value(key, "", cx);
                            s.focus_input(key, win, cx);
                            cx.notify();
                        })),
                )
            })
    }
    // Bound parallel icon reads. Misses are cached too, otherwise a missing executable
    // would cause a fresh request on every poll.
    fn app_icons(&mut self, cx: &mut Context<Self>) {
        if self.demo || self.apps.loading >= 4 {
            return;
        }
        let Some(status) = self.status.as_ref() else {
            return;
        };
        let queue = status
            .apps
            .iter()
            .map(|app| &app.path)
            .filter(|path| !self.apps.icons.contains_key(*path))
            .take(4 - self.apps.loading)
            .cloned()
            .collect::<Vec<_>>();
        for path in queue {
            self.apps.icons.insert(path.clone(), None);
            self.apps.loading += 1;
            self.query(
                Request::Icon { path: path.clone() },
                cx,
                move |s, response, cx| {
                    s.apps.loading -= 1;
                    if let Some(Response::Icon(Some(data))) = response
                        && let Some(raw) = data
                            .strip_prefix("data:image/png;base64,")
                            .and_then(|b| STANDARD.decode(b).ok())
                    {
                        s.apps.icons.insert(
                            path,
                            Some(Arc::new(Image::from_bytes(ImageFormat::Png, raw))),
                        );
                    }
                    cx.notify();
                },
            );
        }
    }

    fn add_app(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.apps.adding = true;
        self.set_value("add-app-path", "", cx);
        self.focus_input("add-app-path", win, cx);
        cx.notify();
    }

    fn submit_app(&mut self, cx: &mut Context<Self>) {
        let path = self.value("add-app-path", cx).trim().to_owned();
        if path.is_empty() || self.apps.submitting {
            return;
        }
        self.apps.submitting = true;
        self.act_then(
            Request::AddApp { path: path.clone() },
            cx,
            move |s, reply, cx| {
                s.apps.submitting = false;
                if matches!(reply,Some(r) if !matches!(r,Response::Error{..}))
                    && s.value("add-app-path", cx).trim() == path
                {
                    s.set_value("add-app-path", "", cx);
                }
                cx.notify();
            },
        );
    }

    pub(super) fn apps_overlay(
        &mut self,
        _win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.apps.adding {
            return None;
        }
        let ready = !self.apps.submitting && !self.value("add-app-path", cx).trim().is_empty();
        let body = row()
            .gap(px(8.))
            .child(
                self.input("add-app-path", self.t("appPlaceholder"), cx)
                    .min_w_0()
                    .flex_1(),
            )
            .child(
                self.btn(
                    "submit-app",
                    self.t(if self.apps.submitting {
                        "adding"
                    } else {
                        "addApp"
                    }),
                    true,
                )
                .when(!ready, |d| d.opacity(0.4).tab_stop(false))
                .when(ready, |d| {
                    d.on_click(cx.listener(|s, _, _, cx| s.submit_app(cx)))
                }),
            );
        Some(
            self.dialog(self.t("addApp"), 576., body, div(), cx, |s, _, cx| {
                s.apps.adding = false;
                cx.notify();
            }),
        )
    }

    pub(super) fn apps_key(
        &mut self,
        e: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.apps.adding {
            return false;
        }
        match e.keystroke.key.as_str() {
            "escape" => {
                self.apps.adding = false;
                cx.notify();
            }
            "enter" if self.input_focused("add-app-path", win, cx) => self.submit_app(cx),
            _ => return false,
        }
        true
    }

    fn app_section_title(&self, checked: bool, count: usize) -> Div {
        row()
            .h(px(36.))
            .pl(px(16.))
            .pr(px(8.))
            .flex_none()
            .bg(self.p.bg)
            .child(row().absolute().inset_0().bg(self.p.hover))
            .relative()
            .child(
                div()
                    .relative()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.tr(if checked { "appsPicked" } else { "appsRest" }, &[&count])),
            )
    }

    fn app_row(
        &mut self,
        index: usize,
        app: core_ipc::App,
        scope: Scope,
        tunnel: Tunnel,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = self.p;
        let path = app.path;
        let path_toggle = path.clone();
        let folder_path = path.clone();
        let checked = self
            .apps
            .pending
            .get(&path)
            .copied()
            .filter(|_| scope == Scope::Split)
            .unwrap_or(app.enabled);
        let pending = checked != app.enabled;
        let name = app.name;
        let group = format!("app-line-{index}");
        let mut app_icon = div().size(px(20.)).flex_none();
        if let Some(Some(image)) = self.apps.icons.get(&path) {
            app_icon = app_icon.child(img(image.clone()).size_full());
        }
        let path_line = self.selectable_line(&format!("app-path-{index}"), &path, p.faint, cx);
        let heading = div()
            .max_w(relative(0.94))
            .flex_none()
            .truncate()
            .min_w_0()
            .when(app.enabled, |d| d.font_weight(FontWeight::SEMIBOLD))
            .child(name.clone());
        let label = row()
            .id(("app-label", index))
            .when(self.busy == 0, |d| {
                d.tab_index(0)
                    .focus_visible(move |s| s.border_1().border_color(p.accent))
            })
            .h_full()
            .flex_1()
            .min_w_0()
            .gap(px(10.))
            .child(self.check(checked).when(self.busy > 0, |d| d.opacity(0.4)))
            .child(app_icon)
            .child(
                row()
                    .gap(px(8.))
                    .min_w_0()
                    .flex_1()
                    .child(heading)
                    .when(pending, |d| {
                        d.child(
                            div()
                                .id(("pending-app", index))
                                .size(px(6.))
                                .flex_none()
                                .rounded_full()
                                .bg(p.accent)
                                .tooltip(tip(self.t("unapplied"))),
                        )
                    })
                    .child(
                        path_line
                            .id(("app-path", index))
                            .invisible()
                            .flex_1()
                            .min_w_0()
                            .group_hover(group.clone(), |style| style.visible())
                            .on_click(|_, _, cx| cx.stop_propagation()),
                    ),
            )
            .when(self.busy == 0, |d| {
                d.cursor_pointer().on_click(cx.listener(move |s, _, _, cx| {
                    s.set_app_checked(path_toggle.clone(), app.enabled, cx)
                }))
            });
        row()
            .group(group)
            .id(("app-row", index))
            .h(px(34.))
            .flex_none()
            .pl(px(8.))
            .pr(px(4.))
            .gap(px(10.))
            .rounded(px(4.))
            .hover(move |d| d.bg(p.hover))
            .tooltip(tip(format!(
                "{path}\n{}",
                self.t(fate(tunnel, scope, checked))
            )))
            .child(label)
            .child(
                self.ib(
                    format!("app-folder-{index}"),
                    "folder",
                    self.t("openAppFolder"),
                )
                .on_click(
                    cx.listener(move |s, _, _, cx| s.open_app_folder(folder_path.clone(), cx)),
                ),
            )
            .child(
                self.danger_close(
                    format!("remove-app-{index}"),
                    self.tr("removeApp", &[&name]),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.act(Request::RemoveApp { path: path.clone() }, cx)
                })),
            )
    }

    pub(super) fn apps(&mut self, _win: &mut Window, cx: &mut Context<Self>) -> Div {
        self.app_icons(cx);
        let p = self.p;
        let scope = self.status.as_ref().map(|status| status.scope);
        self.apps_status_scope(scope);
        let split = scope == Some(Scope::Split);
        let all = scope == Some(Scope::All);
        let narrow = self.width < 1100.;
        let tunnel = self.status.as_ref().map_or(Tunnel::Off, |s| s.tunnel);
        let query = self.value("search-apps", cx);
        let words = query.to_lowercase();
        let mut list = self
            .status
            .as_ref()
            .map(|s| s.apps.clone())
            .unwrap_or_default();
        if let Some(status) = self.status.as_ref().filter(|_| split) {
            for app in &mut list {
                app.enabled = status.settings.direct_apps.contains(&app.path);
            }
        }
        let total = list.len();
        let on = list.iter().filter(|app| app.enabled).count();
        let note_open = self
            .apps
            .note
            .unwrap_or(split || all || (scope == Some(Scope::Whitelist) && on == 0));
        list.retain(|app| {
            let text = format!("{} {}", app.name, app.path).to_lowercase();
            words.split_whitespace().all(|word| text.contains(word))
        });
        list.sort_by_cached_key(|app| app.name.to_lowercase());
        let mut count = if total == 0 {
            String::new()
        } else if all {
            self.t("appsNotApplied")
        } else {
            self.tr(
                if split { "splitAppsCount" } else { "appsCount" },
                &[&on, &total],
            )
        };
        if total > 0 && !query.is_empty() {
            count.push_str(" · ");
            count.push_str(&self.tr("appsShown", &[&list.len()]));
        }
        let tools = row()
            .gap(px(4.))
            .child(
                self.btn(
                    "discover",
                    self.t(if self.apps.finding {
                        "searching"
                    } else {
                        "refreshAppList"
                    }),
                    false,
                )
                .bg(gpui::transparent_black())
                .border_0()
                .text_color(p.muted)
                .tooltip(tip(self.t("refreshAppListHint")))
                .when(self.busy > 0, |d| d.opacity(0.4).tab_stop(false))
                .when(self.busy == 0, |d| {
                    d.on_click(cx.listener(|s, _, _, cx| {
                        s.apps.finding = true;
                        s.act_then(
                            Request::Discover {
                                env: Default::default(),
                            },
                            cx,
                            |s, _, cx| {
                                s.apps.finding = false;
                                if let Some(status) = &s.status {
                                    let paths: std::collections::HashSet<_> =
                                        status.apps.iter().map(|app| app.path.as_str()).collect();
                                    s.apps
                                        .pending
                                        .retain(|path, _| paths.contains(path.as_str()));
                                    s.apps.icons.retain(|path, _| paths.contains(path.as_str()));
                                }
                                cx.notify();
                            },
                        );
                    }))
                }),
            )
            .child(
                self.ib("apps-help", "help", self.t("whatIsCheck"))
                    .when(note_open, |d| d.bg(p.press))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.apps.note = Some(!note_open);
                        cx.notify();
                    })),
            )
            .child(
                self.ib("add-app", "plus", self.t("appPlaceholder"))
                    .border_1()
                    .border_color(p.edge)
                    .bg(p.surface2)
                    .on_click(cx.listener(|s, _, win, cx| s.add_app(win, cx))),
            );
        let has_search = total > 8 || !query.is_empty();
        let mut pane = col().flex_1().min_h_0().min_w_0().overflow_hidden();
        let mut bar = row()
            .h(px(41.))
            .flex_none()
            .border_b_1()
            .border_color(p.edge)
            .pr(px(4.))
            .gap(px(8.));
        if has_search {
            bar = bar.child(
                self.list_search("search-apps", "searchApps", cx)
                    .flex_1()
                    .min_w(px(96.)),
            );
        }
        if narrow {
            bar = bar
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .when(!has_search, |d| d.flex_1().pl(px(12.)))
                        .child(count),
                )
                .child(tools);
        } else {
            pane = pane.child(self.panel_note(self.t("apps"), count, tools));
        }
        if narrow || has_search {
            pane = pane.child(bar);
        }
        if note_open {
            pane = pane.child(
                div()
                    .flex_none()
                    .border_b_1()
                    .border_color(p.edge)
                    .bg(p.hover)
                    .px(px(16.))
                    .py(px(8.))
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child(self.t(if split {
                        "splitAppsNote"
                    } else if all {
                        "scopeAllNote"
                    } else {
                        "whitelistNote"
                    })),
            );
        }
        let mut list_body = col();
        let mut sticky = None;
        if total == 0 {
            list_body = list_body.child(
                col()
                    .p(px(12.))
                    .items_center()
                    .gap(px(8.))
                    .child(self.list_empty(self.t("noApps")))
                    .child(
                        self.btn("first-app", self.t("addApp"), true)
                            .on_click(cx.listener(|s, _, win, cx| s.add_app(win, cx))),
                    ),
            );
        } else if list.is_empty() {
            list_body =
                list_body.child(div().p(px(12.)).child(self.list_empty(self.t("noMatches"))));
        } else {
            let offset = -f32::from(self.apps.scroll.offset().y);
            let selected = list.iter().filter(|app| app.enabled).count();
            let rest = list.len() - selected;
            let filtered = !query.is_empty();
            if offset > 0. {
                let show_first = selected > 0 || !filtered;
                let show_second = rest > 0 || !filtered;
                let second_top = if show_first {
                    36. + selected as f32 * 34.
                } else {
                    0.
                };
                let (checked, count, y) = if show_second && offset >= second_top {
                    (false, rest, 0.)
                } else {
                    (
                        true,
                        selected,
                        if show_second {
                            (second_top - offset - 36.).min(0.)
                        } else {
                            0.
                        },
                    )
                };
                sticky = Some(
                    div()
                        .absolute()
                        .top(px(y))
                        .left_0()
                        .right_0()
                        .child(self.app_section_title(checked, count)),
                );
            }
            let mut selected_rows = col().px(px(8.));
            let mut other_rows = col().px(px(8.));
            for (index, app) in list.into_iter().enumerate() {
                let enabled = app.enabled;
                let row = self.app_row(index, app, scope.unwrap_or_default(), tunnel, cx);
                if enabled {
                    selected_rows = selected_rows.child(row);
                } else {
                    other_rows = other_rows.child(row);
                }
            }
            list_body = list_body
                .when(selected > 0 || !filtered, |d| {
                    d.child(self.app_section_title(true, selected))
                        .child(selected_rows)
                })
                .when(rest > 0 || !filtered, |d| {
                    d.child(self.app_section_title(false, rest))
                        .child(other_rows)
                });
        }
        pane = pane.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(
                    div()
                        .id("apps-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.apps.scroll)
                        .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                        .child(list_body),
                )
                .when_some(sticky, |d, sticky| d.child(sticky)),
        );
        let pending = self.apps_pending();
        if pending > 0 {
            pane = pane.child(
                row()
                    .id("split-apply")
                    .flex_none()
                    .gap(px(8.))
                    .p(px(8.))
                    .pl(px(12.))
                    .border_t_1()
                    .border_color(p.edge)
                    .tooltip(tip(self.t("splitApplyHint")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(self.tr("splitPending", &[&pending])),
                    )
                    .child(
                        self.btn("apps-discard", self.t("splitDiscard"), false)
                            .when(self.busy > 0, |d| d.opacity(0.4))
                            .when(self.busy == 0, |d| {
                                d.on_click(cx.listener(|s, _, _, cx| {
                                    s.apps.pending.clear();
                                    cx.notify();
                                }))
                            }),
                    )
                    .child(
                        self.btn("apps-apply", self.t("apply"), true)
                            .when(self.busy > 0, |d| d.opacity(0.4))
                            .when(self.busy == 0, |d| {
                                d.on_click(cx.listener(|s, _, _, cx| s.apply_split_apps(cx)))
                            }),
                    ),
            );
        }
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::{fate, merge_direct_apps, split_edits};
    use core_ipc::{Scope, Status, Tunnel};
    use std::collections::HashMap;

    #[test]
    fn split_picker_applies_staged_changes_together_and_ignores_stale_paths() {
        let app = |path: &str| core_ipc::App {
            path: path.into(),
            name: path.into(),
            enabled: false,
        };
        let mut status = Status {
            scope: Scope::Split,
            apps: vec![app("a"), app("b"), app("c")],
            ..Default::default()
        };
        status.settings.direct_apps = vec!["a".into(), "c".into(), "unlisted".into()];
        let pending = HashMap::from([
            ("a".into(), false),
            ("b".into(), true),
            ("c".into(), true),
            ("removed".into(), true),
        ]);
        let edits = split_edits(&status, &pending);
        assert_eq!(edits, [("a", false), ("b", true)]);
        assert_eq!(
            merge_direct_apps(&status.settings.direct_apps, &edits),
            ["c", "unlisted", "b"]
        );
        status.scope = Scope::Whitelist;
        assert!(split_edits(&status, &pending).is_empty());
    }

    #[test]
    fn hints_track_scope_and_tunnel() {
        assert_eq!(fate(Tunnel::Off, Scope::None, true), "fateDirect");
        assert_eq!(fate(Tunnel::Up, Scope::Split, true), "fateDirect");
        assert_eq!(fate(Tunnel::Up, Scope::Split, false), "splitDefault");
        assert_eq!(fate(Tunnel::Up, Scope::Whitelist, false), "fateFenced");
        assert_eq!(fate(Tunnel::Up, Scope::All, false), "fateUp");
        assert_eq!(fate(Tunnel::Down, Scope::Split, true), "fateClosed");
        assert_eq!(fate(Tunnel::Up, Scope::None, true), "fateClosed");
    }
}
