use super::*;

#[derive(Default)]
pub(super) struct Trouble {
    pub lines: Option<Vec<String>>,
    copied: bool,
}

// A mouse-occluding layer alone does not stop Tab from reaching controls
// behind a dialog. Bracket the layer's tab group with two non-tab stops.
pub(super) struct OverlayFocus {
    start: FocusHandle,
    end: FocusHandle,
    hide: FocusHandle,
    shown: bool,
}
impl OverlayFocus {
    pub fn new(cx: &App) -> Self {
        Self {
            start: cx.focus_handle().tab_stop(false),
            end: cx.focus_handle().tab_stop(false).tab_index(isize::MAX),
            hide: cx.focus_handle().tab_stop(true),
            shown: false,
        }
    }
    fn advance(&self, backwards: bool, win: &mut Window, cx: &mut App) {
        let step = |win: &mut Window, cx: &mut App| {
            if backwards {
                win.focus_prev(cx)
            } else {
                win.focus_next(cx)
            }
        };
        step(win, cx);
        if self.shown && !self.start.contains_focused(win, cx) {
            win.focus(if backwards { &self.end } else { &self.start }, cx);
            step(win, cx);
            if !self.start.contains_focused(win, cx) {
                win.focus(&self.start, cx)
            }
        }
    }
}
impl Shell {
    pub(super) fn restore_keyboard_focus(&self, win: &mut Window, cx: &mut App) {
        let target = if self.closing {
            &self.overlay_focus.hide
        } else if self.overlay_focus.shown {
            &self.overlay_focus.start
        } else {
            &self.focus
        };
        win.focus(target, cx);
    }
    fn titlebar(&self, win: &Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let drag = row()
            .id("caption")
            .pl(px(12.))
            .h_full()
            .flex_1()
            .gap(px(8.))
            .child(icon("mark", 16., p.accent))
            .when(self.width > 470., |d| {
                d.child("proxybox")
                    .child(div().text_color(p.muted).child(env!("CARGO_PKG_VERSION")))
            });
        // Win32 moves and maximizes the window through HTCAPTION. Keep the
        // controls outside this hitbox and let Windows handle double-clicks.
        #[cfg(windows)]
        let drag = drag.window_control_area(WindowControlArea::Drag);
        #[cfg(not(windows))]
        let drag = drag
            .on_mouse_down(MouseButton::Left, |e, w, _| {
                if e.click_count == 2 {
                    w.zoom_window()
                } else {
                    w.start_window_move()
                }
            })
            .on_mouse_down(MouseButton::Right, |_, w, _| tray::system_menu(w, true));
        let button = |name: &'static str, key: &str| {
            row()
                .id(name)
                .tab_index(0)
                .focus_visible(move |s| s.bg(p.control_hover))
                .justify_center()
                .w(px(44.))
                .h_full()
                .when(name == "gear" && self.settings_open, |d| d.bg(p.press))
                .hover(move |d| {
                    d.bg(if name == "cross" {
                        rgb(0xc42b1c).into()
                    } else {
                        p.hover
                    })
                })
                .child(icon(name, 12., p.ink))
                .tooltip(tip(self.t(key)))
        };
        let maximized = win.is_maximized();
        row()
            .h(px(32.))
            .flex_none()
            .text_size(px(12.))
            .line_height(px(16.))
            .gap(px(8.))
            .child(drag)
            .when_some(self.latest(), |d, tag| {
                d.child(
                    row()
                        .id("update")
                        .tab_index(0)
                        .focus_visible(move |s| s.bg(p.control_hover))
                        .h_full()
                        .gap(px(6.))
                        .px(px(10.))
                        .cursor_pointer()
                        .text_color(p.accent)
                        .hover(move |s| s.bg(p.hover))
                        .child(div().size(px(6.)).bg(p.accent).rounded_full())
                        .child(self.tr("updateTo", &[&tag]))
                        .on_click(cx.listener(|s, _, _, cx| s.open_update(cx))),
                )
            })
            .child(
                button("gear", "settingsHint")
                    .on_click(cx.listener(|s, _, w, cx| s.show_settings(w, cx))),
            )
            .child(button("minimize", "minimizeWindow").on_click(|_, w, _| w.minimize_window()))
            .child(
                button(
                    if maximized { "restore" } else { "maximize" },
                    if maximized {
                        "restoreWindow"
                    } else {
                        "maximizeWindow"
                    },
                )
                .on_click(|_, w, _| w.zoom_window()),
            )
            .child(
                button("cross", "closeWindow").on_click(cx.listener(|s, _, w, cx| s.close(w, cx))),
            )
    }
    fn show_settings(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = !self.settings_open;
        win.focus(&self.focus, cx);
        cx.notify();
    }
    fn rail(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.p;
        let s = self.status.as_ref();
        let wide = self.width >= 1100.;
        let selected = if wide && matches!(self.tab, Tab::Apps | Tab::Journal) {
            Tab::Profiles
        } else {
            self.tab
        };
        let count = s.map_or(0, |s| {
            if s.scope == Scope::Split {
                s.settings.direct_apps.len()
            } else {
                s.apps.iter().filter(|a| a.enabled).count()
            }
        });
        let small = self.width <= 470.;
        let mut tabs = if wide {
            vec![(Tab::Profiles, "server", "tabMain", 0)]
        } else {
            vec![
                (
                    Tab::Profiles,
                    "server",
                    "profiles",
                    s.map_or(0, |s| s.profiles.len()),
                ),
                (
                    Tab::Apps,
                    "screen",
                    "apps",
                    if s.is_some_and(|s| s.scope == Scope::All) {
                        0
                    } else {
                        count
                    },
                ),
                (Tab::Journal, "lines", "journal", 0),
            ]
        };
        tabs.push((
            Tab::Browsers,
            "browser",
            "tabBrowsers",
            s.map_or(0, |s| s.browser_profiles.len()),
        ));
        tabs.push((Tab::Conns, "swap", "tabConns", 0));
        col()
            .id("rail")
            .overflow_y_scroll()
            .w(px(if small { 48. } else { 88. }))
            .flex_none()
            .items_center()
            .py(px(6.))
            .gap(px(2.))
            .border_r_1()
            .border_color(p.edge)
            .children(tabs.into_iter().map(|(tab, name, key, n)| {
                let active = !self.settings_open && tab == selected;
                let label = self.t(key);
                let mut hint = label.clone();
                let mut dot = None;
                if n > 0 {
                    let text = if tab == Tab::Apps {
                        self.tr("railOf", &[&n, &s.map_or(0, |s| s.apps.len())])
                    } else {
                        n.to_string()
                    };
                    hint += &format!(" · {text}");
                } else if tab == Tab::Apps && s.is_some_and(|s| s.scope == Scope::Whitelist) {
                    dot = Some(p.closed);
                    hint += &format!(" · {}", self.t("noAppsAhead"));
                } else if tab == Tab::Journal
                    && s.and_then(|s| s.log.first()).is_some_and(|l| l.bad)
                {
                    dot = Some(p.fault);
                    hint += &format!(" · {}", self.t("journalBad"));
                }
                let pending = tab == Tab::Apps && self.apps_pending() > 0;
                if pending {
                    hint += &format!(" · {}", self.t("unapplied"));
                }
                let glyph = div()
                    .relative()
                    .size(px(20.))
                    .child(icon(name, 20., if active { p.accent } else { p.muted }))
                    .when(n > 0, |d| {
                        d.child(
                            row()
                                .absolute()
                                .left(px(if small { 10. } else { 24. }))
                                .top(px(if small { -8. } else { -1. }))
                                .h(px(16.))
                                .min_w(px(16.))
                                .px(px(4.))
                                .justify_center()
                                .text_color(p.ink)
                                .bg(p.surface)
                                .border_1()
                                .border_color(p.strong)
                                .rounded_full()
                                .font_weight(FontWeight::SEMIBOLD)
                                .whitespace_nowrap()
                                .child(if n > 99 {
                                    "99+".to_string()
                                } else {
                                    n.to_string()
                                }),
                        )
                    })
                    .when_some(dot, |d, c| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(if small { 15. } else { 24. }))
                                .top(px(if small { -4. } else { 2. }))
                                .size(px(10.))
                                .rounded_full()
                                .bg(c),
                        )
                    })
                    .when(pending, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(-2.))
                                .right(px(-4.))
                                .size(px(10.))
                                .rounded_full()
                                .bg(p.accent),
                        )
                    });
                col()
                    .id(key)
                    .tab_index(0)
                    .focus_visible(move |s| s.border_1().border_color(p.accent))
                    .relative()
                    .cursor_pointer()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(if small { 40. } else { 80. }))
                    .h(px(if small { 44. } else { 52. }))
                    .gap(px(4.))
                    .rounded(px(4.))
                    .text_size(px(12.))
                    .line_height(px(12.))
                    .text_color(if active { p.ink } else { p.muted })
                    .hover(move |d| d.bg(p.hover).text_color(p.ink))
                    .tooltip(tip(hint))
                    .when(active, |d| d.bg(p.press))
                    .child(glyph)
                    .when(!small, |d| {
                        d.child(div().max_w(px(76.)).truncate().child(label))
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.settings_open = false;
                        s.tab = tab;
                        w.focus(&s.focus, cx);
                        s.apps_tick(cx);
                        cx.notify()
                    }))
            }))
    }
    fn key(&mut self, e: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let mods = &e.keystroke.modifiers;
        let esc = key == "escape";
        #[cfg(windows)]
        if esc && !self.overlay_focus.shown && self.cancel_network_change(cx) {
            cx.stop_propagation();
            return;
        }
        let wide =
            self.width >= 1100. && matches!(self.tab, Tab::Profiles | Tab::Apps | Tab::Journal);
        let handled = if key == "tab" || (self.scope_menu.is_some() && matches!(key, "up" | "down"))
        {
            self.overlay_focus
                .advance(mods.shift || key == "up", win, cx);
            true
        } else if self.flyout_mode {
            if esc {
                self.hide(win, cx)
            }
            esc
        } else if self.scope_menu.is_some() {
            if esc {
                self.scope_menu = None;
                self.scope_ask = false
            }
            true
        } else if self.closing {
            if esc {
                self.closing = false
            }
            true
        } else if self.trouble.is_some() {
            if esc {
                self.trouble = None
            }
            true
        } else if !self.overlay_focus.shown
            && (mods.control || mods.platform)
            && matches!(key, "," | "б" | "comma")
        {
            self.show_settings(win, cx);
            true
        } else if mods.alt && key == "space" {
            tray::system_menu(win, false);
            true
        } else if self.settings_open {
            if self.settings_key(e, win, cx) {
                true
            } else if esc {
                self.show_settings(win, cx);
                true
            } else {
                false
            }
        } else if wide {
            self.apps_key(e, win, cx) || self.profiles_key(e, win, cx)
        } else {
            match self.tab {
                Tab::Profiles => self.profiles_key(e, win, cx),
                Tab::Apps => self.apps_key(e, win, cx),
                Tab::Journal => false,
                Tab::Browsers => self.browsers_key(e, win, cx),
                Tab::Conns => self.conns_key(e, win, cx),
            }
        };
        if handled {
            cx.stop_propagation();
            cx.notify()
        }
    }
    fn finish_close(&mut self, choice: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.remember {
            self.save("pg.close", choice)
        }
        self.closing = false;
        if choice == "quit" {
            self.quit(cx)
        } else {
            self.hide(w, cx)
        }
    }
    fn overlay(&mut self, win: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.p;
        if self.scope_menu.is_some() {
            return self.scope_overlay(cx);
        }
        if self.closing {
            let body = col()
                .gap(px(12.))
                .child(self.t("closeHint"))
                .child(div().text_color(p.muted).child(self.t("closeWarn")))
                .child(
                    row()
                        .id("remember")
                        .tab_index(0)
                        .focus_visible(move |s| s.bg(p.control_hover))
                        .gap(px(8.))
                        .cursor_pointer()
                        .child(self.check(self.remember))
                        .child(self.t("closeRemember"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.remember = !s.remember;
                            cx.notify()
                        })),
                );
            let footer = row().gap(px(8.)).children(
                [("hide", "closeToTray"), ("quit", "closeQuit")]
                    .into_iter()
                    .map(|(choice, key)| {
                        self.btn(choice, self.t(key), choice == "hide")
                            .when(choice == "hide", |d| {
                                d.track_focus(&self.overlay_focus.hide)
                            })
                            .flex_1()
                            .on_click(cx.listener(move |s, _, w, cx| s.finish_close(choice, w, cx)))
                    }),
            );
            return Some(
                self.dialog(self.t("closeTitle"), 448., body, footer, cx, |s, _, cx| {
                    s.closing = false;
                    cx.notify()
                }),
            );
        }
        if let Some(trouble) = self.trouble.as_ref() {
            let bad = self
                .status
                .iter()
                .flat_map(|s| &s.log)
                .filter(|l| l.bad)
                .take(3)
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let lines = trouble.lines.as_deref().unwrap_or_default();
            let log = lines.join("\n");
            let text = diagnostic_text(&bad, lines);
            let loading = trouble.lines.is_none();
            let copied = trouble.copied;
            let session = self.trouble_session;
            let body = col()
                .gap(px(8.))
                .child(self.t("whatsWrongJournal"))
                .child(
                    self.selectable_block(
                        "diagnostic-errors",
                        if bad.is_empty() {
                            "—".to_string()
                        } else {
                            bad
                        },
                        None,
                        cx,
                    )
                    .text_color(p.fault)
                    .font_family("Geist Mono")
                    .text_size(px(12.)),
                )
                .child(self.t("whatsWrongLog"))
                .child(
                    self.selectable_block(
                        "diagnostic-log",
                        if loading {
                            "…".into()
                        } else if log.is_empty() {
                            self.t("whatsWrongEmpty")
                        } else {
                            log
                        },
                        None,
                        cx,
                    )
                    .bg(p.surface2)
                    .text_size(px(12.))
                    .font_family("Geist Mono")
                    .p(px(8.)),
                );
            let footer = row().justify_end().child(
                self.btn(
                    "copy-log",
                    self.t(if copied { "copied" } else { "copyLog" }),
                    false,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if !s.demo {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                    }
                    if let Some(t) = s.trouble.as_mut() {
                        t.copied = true;
                    }
                    cx.notify();
                    cx.spawn(async move |weak, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(1500))
                            .await;
                        let _ = weak.update(cx, |s, cx| {
                            if s.trouble_session == session
                                && let Some(t) = s.trouble.as_mut()
                            {
                                t.copied = false;
                                cx.notify()
                            }
                        });
                    })
                    .detach();
                })),
            );
            return Some(
                self.dialog(self.t("whatsWrong"), 620., body, footer, cx, |s, _, cx| {
                    s.trouble = None;
                    cx.notify()
                }),
            );
        }
        if self.settings_open {
            return self.settings_overlay(win, cx);
        }
        match self.tab {
            Tab::Browsers => self.browsers_overlay(win, cx),
            Tab::Conns => self.conns_overlay(win, cx),
            _ if self.width >= 1100. => self
                .apps_overlay(win, cx)
                .or_else(|| self.profiles_overlay(win, cx)),
            Tab::Profiles => self.profiles_overlay(win, cx),
            Tab::Apps => self.apps_overlay(win, cx),
            Tab::Journal => None,
        }
    }
    fn panes(&mut self, win: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.settings_open {
            return self.settings(win, cx);
        }
        let intro = self.welcome(win, cx);
        let body = match self.tab {
            Tab::Browsers => self.browsers(win, cx),
            Tab::Conns => self.conns(win, cx),
            _ if self.width >= 1100. => {
                let width = self.width - 88.;
                let mut panes = div().flex().flex_1().min_h_0();
                for (idx, child) in [
                    self.profiles(win, cx),
                    self.apps(win, cx),
                    self.journal(win, cx),
                ]
                .into_iter()
                .enumerate()
                {
                    panes = panes.child(
                        col()
                            .w(px(width * [1., 1.4, 0.9][idx] / 3.3))
                            .min_w_0()
                            .overflow_hidden()
                            .when(idx > 0, |d| d.border_l_1().border_color(self.p.edge))
                            .child(child),
                    )
                }
                panes
            }
            Tab::Profiles => self.profiles(win, cx),
            Tab::Apps => self.apps(win, cx),
            Tab::Journal => self.journal(win, cx),
        };
        col()
            .min_w_0()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(intro)
            .child(body)
    }
}
impl Render for Shell {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.clear_blurred_selection(win);
        let size = win.viewport_size();
        if size.width != px(self.width) || size.height != px(self.height) {
            self.scope_menu = None;
            self.scope_ask = false;
        }
        self.width = size.width.into();
        self.height = size.height.into();
        let dark = match self.theme.as_str() {
            "light" => false,
            "dark" => true,
            _ => matches!(
                win.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        self.p = Palette::new(dark);
        let p = self.p;
        let mut root = col()
            .id("proxybox")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(p.bg)
            .text_color(p.ink)
            .font_family("Geist")
            .text_size(px(13.))
            .line_height(px(18.))
            .on_key_down(cx.listener(Self::key));
        if self.flyout_mode {
            return root.child(self.flyout(win, cx));
        }
        root = root
            .child(self.titlebar(win, cx))
            .child(self.status_bar(cx));
        if let Some(error) = self.error.clone() {
            root = root.child(
                row()
                    .flex_none()
                    .bg(p.fault_soft)
                    .border_b_1()
                    .border_color(p.edge)
                    .pl(px(16.))
                    .pr(px(4.))
                    .py(px(4.))
                    .gap(px(10.))
                    .child(icon("warn", 16., p.fault))
                    .child(
                        self.selectable_block("error-text", error, None, cx)
                            .flex_1()
                            .min_w_0()
                            .max_h(px(76.))
                            .overflow_y_scroll(),
                    )
                    .child(
                        self.ib("clear-error", "close", self.t("hideMessage"))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.error = None;
                                cx.notify()
                            })),
                    ),
            );
        }
        #[cfg(windows)]
        if let Some(warning) = self.network_warning(cx) {
            root = root.child(warning);
        }
        let rtl = self.status.as_ref().is_some_and(|s| s.lang == Lang::Fa);
        root = root.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .when(rtl, |d| d.flex_row_reverse())
                .child(self.rail(cx))
                .child(self.panes(win, cx)),
        );
        let layer = self.overlay(win, cx);
        if self.overlay_focus.shown != layer.is_some() {
            self.overlay_focus.shown = layer.is_some();
            let weak = cx.weak_entity();
            win.on_next_frame(move |w, cx| {
                let _ = weak.update(cx, |s, cx| {
                    if s.overlay_focus.shown {
                        // Respect a form's explicit autofocus (import, rename, etc.).
                        if s.closing {
                            w.focus(&s.overlay_focus.hide, cx)
                        } else if !s.overlay_focus.start.contains_focused(w, cx) {
                            w.focus(&s.overlay_focus.start, cx);
                        }
                    } else if !s.focus.contains_focused(w, cx) {
                        w.focus(&s.focus, cx)
                    }
                });
            });
        }
        // The Windows smoke test can observe the isolated demo without
        // inspecting clipboard contents, profile names or the real service.
        #[cfg(debug_assertions)]
        if self.demo && std::env::args().any(|arg| arg == "--trace-ui") {
            eprintln!(
                "UI {}",
                serde_json::json!({
                    "tab":format!("{:?}",self.tab),
                    "settings":self.settings_open,
                    "modal":layer.is_some(),
                    "scope_menu":self.scope_menu.is_some(),
                    "confirmation":self.scope_ask,
                    "close":self.closing,
                    "remember":self.remember,
                    "diagnostic":self.trouble.is_some(),
                    "copied":self.trouble.as_ref().is_some_and(|t|t.copied),
                    "lang":self.status.as_ref().map(|s|s.lang),
                    "scope":self.status.as_ref().map(|s|s.scope),
                    "tunnel":self.status.as_ref().map(|s|s.tunnel),
                    "profiles":self.status.as_ref().map(|s|s.profiles.len()),
                    "profile_layer":self.profiles.demo_layer(),
                    "journal":self.journal.trace(self.demo_selection()),
                    "editing":self.focused_input(win,cx).is_some(),
                    "pending":self.apps_pending(),
                })
            );
        }
        root.when_some(layer, |d, layer| {
            d.child(
                div()
                    .id("front-layer")
                    .absolute()
                    .inset_0()
                    .tab_group()
                    .track_focus(&self.overlay_focus.start)
                    .child(layer)
                    .child(div().absolute().track_focus(&self.overlay_focus.end)),
            )
        })
    }
}

fn diagnostic_text(bad: &str, lines: &[String]) -> String {
    bad.lines()
        .chain(std::iter::once(""))
        .chain(lines.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}
#[cfg(test)]
mod tests {
    #[test]
    fn diagnostic_copy_keeps_webview_separator() {
        assert_eq!(super::diagnostic_text("", &[]), "");
        assert_eq!(
            super::diagnostic_text("one\ntwo", &["three".into()]),
            "one\ntwo\n\nthree"
        );
        assert_eq!(super::diagnostic_text("one", &[]), "one\n");
    }
}
