use super::*;
use core_ipc::Settings;
use serde::Deserialize;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const RULES_INPUT: &str = "settings-rules-text";
const BYPASS: &str = "settings-bypass-text";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    published_at: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

impl Release {
    fn target(&self) -> String {
        self.assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
            .map(|a| a.browser_download_url.clone())
            .unwrap_or_else(|| self.html_url.clone())
    }
}

fn release_version(tag: &str) -> Vec<u32> {
    tag.trim_start_matches('v')
        .split('.')
        .map(|x| x.parse().unwrap_or_default())
        .collect()
}

#[derive(Default)]
pub(super) struct State {
    autorun: bool,
    autorun_busy: bool,
    scroll: ScrollHandle,
    index_scroll: ScrollHandle,
    index_active: Option<usize>,
    note_open: std::collections::BTreeSet<&'static str>,
    note_overflow: std::collections::BTreeMap<&'static str, bool>,
    lang_focus: Vec<FocusHandle>,
    rule_sets: bool,
    custom: Option<bool>,
    originals: std::collections::HashMap<&'static str, String>,
    bypass_error: Option<String>,
    bypass_busy: bool,
    settings_busy: bool,
    releases: Option<Vec<Release>>,
    release_error: Option<String>,
    checking: bool,
    expanded: bool,
    show_log: bool,
    log_generation: u64,
    log: Option<Vec<String>>,
    log_scroll: ScrollHandle,
}

impl Shell {
    pub(super) fn settings_init(&mut self, cx: &mut Context<Self>) {
        if self.demo {
            return;
        }
        self.settings.autorun_busy = true;
        cx.spawn(async move |entity, cx| {
            let on = cx.background_executor().spawn(async { autostart() }).await;
            let _ = entity.update(cx, |me, cx| {
                me.settings.autorun = on;
                me.settings.autorun_busy = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn settings_set_autorun(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.autorun_busy {
            return;
        }
        if self.demo {
            self.settings.autorun = enabled;
            cx.notify();
            return;
        }
        self.settings.autorun_busy = true;
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { set_autostart(enabled) })
                .await;
            let _ = entity.update(cx, |me, cx| {
                me.settings.autorun_busy = false;
                match result {
                    Ok(on) => me.settings.autorun = on,
                    Err(error) => me.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn latest(&self) -> Option<String> {
        self.settings
            .releases
            .as_ref()?
            .first()
            .filter(|r| release_version(&r.tag_name) > release_version(VERSION))
            .map(|r| r.tag_name.clone())
    }

    pub(super) fn open_update(&mut self, cx: &mut Context<Self>) {
        if let Some(target) = self
            .settings
            .releases
            .as_ref()
            .and_then(|r| r.first())
            .map(Release::target)
        {
            self.settings_link(target, cx);
        }
    }

    fn settings_link(&mut self, target: String, cx: &mut Context<Self>) {
        if !self.demo
            && let Err(error) = open_url(target)
        {
            self.error = Some(error);
            cx.notify();
        }
    }

    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.settings.checking {
            return;
        }
        self.settings.release_error = None;
        if self.demo {
            self.settings.releases = Some(Vec::new());
            cx.notify();
            return;
        }
        self.settings.checking = true;
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let result = cx
                .background_executor()
                .spawn(async {
                    let config = ureq::Agent::config_builder()
                        .timeout_global(Some(Duration::from_secs(12)))
                        .build();
                    let agent: ureq::Agent = config.into();
                    let response = agent
                        .get("https://api.github.com/repos/Gerrux/proxybox/releases")
                        .header("Accept", "application/vnd.github+json")
                        .call()
                        .map_err(|e| e.to_string())?;
                    let mut releases: Vec<Release> = response
                        .into_body()
                        .read_json()
                        .map_err(|e| e.to_string())?;
                    releases.retain(|r| !r.draft && !r.prerelease);
                    releases
                        .sort_by_cached_key(|r| std::cmp::Reverse(release_version(&r.tag_name)));
                    Ok::<_, String>(releases)
                })
                .await;
            let _ = entity.update(cx, |me, cx| {
                me.settings.checking = false;
                match result {
                    Ok(releases) => me.settings.releases = Some(releases),
                    Err(error) => {
                        me.settings.release_error = Some(error);
                        me.settings.releases = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn settings_row(
        &self,
        title: &'static str,
        note: String,
        controls: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        self.settings_row_with_status(title, None, note, controls, cx)
    }

    fn settings_row_with_status(
        &self,
        title: &'static str,
        status: Option<Div>,
        note: String,
        controls: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.p;
        let rtl = self.status.as_ref().is_some_and(|s| s.lang == Lang::Fa);
        let mut description = col()
            .flex_1()
            .min_w(px(200.))
            .gap(px(2.))
            .when(rtl, |d| d.text_right());
        if !title.is_empty() {
            description = description.child(div().text_size(px(14.)).child(self.t(title)));
        }
        if let Some(status) = status {
            description = description.child(
                status
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(p.muted),
            );
        }
        let note_key = if title.is_empty() {
            "bypassTitle"
        } else {
            title
        };
        let open = self.settings.note_open.contains(note_key);
        let overflow = self
            .settings
            .note_overflow
            .get(note_key)
            .copied()
            .unwrap_or(false);
        let shell = cx.entity().downgrade();
        let measure = note.clone();
        let font = gpui::font("Geist");
        description = description.child(
            div()
                .relative()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(p.muted)
                .when(!open, |d| {
                    d.line_clamp(2)
                        .text_ellipsis()
                        .max_h(px(32.))
                        .overflow_hidden()
                })
                .child(note)
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, win, _| {
                            let font = font.clone();
                            let color = p.muted;
                            let text: SharedString = measure.clone().into();
                            let text_runs = [TextRun {
                                len: text.len(),
                                font,
                                color,
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            }];
                            let overflowing = win
                                .text_system()
                                .shape_text(
                                    text,
                                    px(12.),
                                    &text_runs,
                                    Some(bounds.size.width.max(px(1.))),
                                    None,
                                )
                                .is_ok_and(|lines| {
                                    lines
                                        .iter()
                                        .map(|line| line.wrap_boundaries().len() + 1)
                                        .sum::<usize>()
                                        > 2
                                });
                            if !open && overflow != overflowing {
                                let shell = shell.clone();
                                win.on_next_frame(move |_, cx| {
                                    let _ = shell.update(cx, |me, cx| {
                                        me.settings.note_overflow.insert(note_key, overflowing);
                                        cx.notify();
                                    });
                                });
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                ),
        );
        if overflow || open {
            description = description.child(
                row()
                    .id(format!("settings-note-{note_key}"))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(p.accent)
                    .child(self.t(if open { "noteLess" } else { "noteMore" }))
                    .on_click(cx.listener(move |me, _, _, cx| {
                        if !me.settings.note_open.remove(note_key) {
                            me.settings.note_open.insert(note_key);
                        }
                        cx.notify();
                    })),
            );
        }
        row()
            .flex_wrap()
            .gap_x(px(16.))
            .gap_y(px(10.))
            .min_h(px(64.))
            .py(px(12.))
            .border_b_1()
            .border_color(p.edge)
            .child(description)
            .child(
                row()
                    .when(!rtl, |d| d.ml_auto())
                    .when(rtl, |d| d.mr_auto().flex_row_reverse())
                    .flex_wrap()
                    .justify_end()
                    .max_w_full()
                    .min_w_0()
                    .gap(px(8.))
                    .child(controls),
            )
    }

    fn settings_group(&self, title: &str) -> Div {
        col()
            .when(
                self.status.as_ref().is_some_and(|s| s.lang == Lang::Fa),
                |d| d.text_right(),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(14.))
                    .pb(px(4.))
                    .child(self.t(title)),
            )
    }

    fn settings_switch(
        &self,
        id: &'static str,
        checked: bool,
        enabled: bool,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let p = self.p;
        row()
            .id(id)
            .gap(px(12.))
            .text_size(px(14.))
            .flex_shrink_0()
            .when(!enabled, |d| d.opacity(0.4))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |me, _, _, cx| change(me, cx)))
            })
            .child(div().min_w(px(32.)).text_right().child(self.t(if checked {
                "switchOn"
            } else {
                "switchOff"
            })))
            .child(
                row()
                    .w(px(40.))
                    .h(px(20.))
                    .rounded_full()
                    .border_1()
                    .border_color(if checked { p.accent } else { p.strong })
                    .bg(if checked { p.accent } else { p.surface })
                    .px(px(4.))
                    .when(checked, |d| d.justify_end())
                    .child(div().size(px(12.)).rounded_full().bg(if checked {
                        p.on_accent
                    } else {
                        p.muted
                    })),
            )
    }

    fn patch_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        if self.settings.settings_busy {
            return;
        }
        if let Some(state) = self.status.as_ref() {
            let mut settings = state.settings.clone();
            change(&mut settings);
            self.settings.settings_busy = true;
            self.act_then(Request::SetSettings { settings }, cx, |me, _, cx| {
                me.settings.settings_busy = false;
                cx.notify();
            });
        }
    }

    fn settings_sync(&mut self, id: &'static str, value: String, cx: &mut Context<Self>) {
        if self.settings.originals.get(id) != Some(&value) {
            self.set_value(id, value.clone(), cx);
            self.settings.originals.insert(id, value);
        }
    }

    fn settings_apply_text(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let Some(status) = self.status.as_ref() else {
            return;
        };
        if id == "settings-refresh" && !status.settings.refresh {
            return;
        }
        let value = self.value(id, cx).trim().to_owned();
        if self.settings.originals.get(id) == Some(&value) {
            return;
        }
        self.patch_settings(
            move |settings| match id {
                "settings-refresh" => settings.refresh_hours = refresh_hours(&value),
                "settings-probe" => settings.probe = value,
                "settings-singbox" => settings.singbox = value,
                _ => {}
            },
            cx,
        );
    }

    fn settings_text(
        &mut self,
        id: &'static str,
        value: String,
        placeholder: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.p;
        let input = self.input(id, self.t(placeholder), cx);
        self.settings_sync(id, value.clone(), cx);
        let dirty = enabled && !self.settings.settings_busy && self.value(id, cx).trim() != value;
        row()
            .gap(px(8.))
            .w(px(292.))
            .max_w_full()
            .child(input.flex_1().min_w_0().when(!enabled, |d| d.opacity(0.4)))
            .child(
                self.btn(format!("{id}-apply"), self.t("apply"), true)
                    .when(!dirty, |d| d.bg(p.strong).text_color(p.bg.opacity(0.72)))
                    .when(dirty, |d| {
                        d.on_click(cx.listener(move |me, _, _, cx| me.settings_apply_text(id, cx)))
                    }),
            )
    }

    fn settings_language(&mut self, lang: Lang, panel_width: f32, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let choices = [
            (Lang::Ru, "Русский", "langRu"),
            (Lang::En, "English", "langEn"),
            (Lang::Fa, "فارسی", "langFa"),
            (Lang::Zh, "中文", "langZh"),
            (Lang::Tr, "Türkçe", "langTr"),
            (Lang::Id, "Bahasa Indonesia", "langId"),
        ];
        if self.settings.lang_focus.is_empty() {
            self.settings.lang_focus = choices.iter().map(|_| cx.focus_handle()).collect();
        }
        let wide = panel_width >= 720.;
        let room = if wide {
            panel_width - 188. - 32.
        } else {
            panel_width - 32.
        };
        let width = if room >= 660. {
            444.
        } else {
            room.clamp(144., 444.)
        };
        let cols = if width >= 432. { 3 } else { 2 };
        let cell = (width - 6. * (cols - 1) as f32) / cols as f32;
        let rtl = lang == Lang::Fa;
        let mut grid = col().w(px(width)).max_w_full().gap(px(6.));
        for (row_index, chunk) in choices.chunks(cols).enumerate() {
            let mut cells = row().gap(px(6.)).when(rtl, |d| d.flex_row_reverse());
            for (column, &(choice, native, key)) in chunk.iter().enumerate() {
                let idx = row_index * cols + column;
                let selected = choice == lang;
                let description = self.t(key);
                let focus = self.settings.lang_focus[idx]
                    .clone()
                    .tab_index(0)
                    .tab_stop(selected);
                cells = cells.child(
                    col()
                        .id(key)
                        .track_focus(&focus)
                        .relative()
                        .w(px(cell))
                        .min_w_0()
                        .h(px(46.))
                        .gap(px(2.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .tooltip(tip(description.clone()))
                        .bg(if selected {
                            p.accent.opacity(0.16)
                        } else {
                            p.control
                        })
                        .hover(|d| d.bg(p.control_hover))
                        .focus_visible(|d| d.border_1().border_color(p.accent))
                        .when(selected, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left_0()
                                    .right_0()
                                    .h(px(2.))
                                    .bg(p.accent),
                            )
                        })
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(native),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(if native == description {
                                    " ".into()
                                } else {
                                    description
                                }),
                        )
                        .on_click(cx.listener(move |me, _, _, cx| {
                            if !selected {
                                me.act(Request::SetLang { lang: choice }, cx);
                            }
                        }))
                        .on_key_down(cx.listener(move |me, event: &KeyDownEvent, win, cx| {
                            let key = event.keystroke.key.as_str();
                            let step = match key {
                                "down" => 1,
                                "up" => -1,
                                "left" => {
                                    if rtl {
                                        1
                                    } else {
                                        -1
                                    }
                                }
                                "right" => {
                                    if rtl {
                                        -1
                                    } else {
                                        1
                                    }
                                }
                                _ => return,
                            };
                            let next = (idx as i32 + step).rem_euclid(6) as usize;
                            me.settings.lang_focus[next].focus(win, cx);
                            cx.stop_propagation();
                        })),
                );
            }
            grid = grid.child(cells);
        }
        grid
    }

    fn settings_theme(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let mut segment = row().rounded(px(6.)).p(px(2.));
        for (theme, title) in [
            ("system", "themeSystem"),
            ("light", "themeLight"),
            ("dark", "themeDark"),
        ] {
            let selected = self.theme == theme;
            segment = segment.child(
                self.btn(title, self.t(title), false)
                    .h(px(26.))
                    .border_0()
                    .bg(if selected {
                        p.control_hover
                    } else {
                        transparent_black()
                    })
                    .text_color(if selected { p.ink } else { p.muted })
                    .on_click(cx.listener(move |me, _, _, cx| me.set_theme(theme, cx))),
            );
        }
        segment
    }

    fn settings_bypass_submit(&mut self, cx: &mut Context<Self>) {
        let Some(status) = self.status.as_ref() else {
            return;
        };
        let mut rules = status.bypass.clone();
        let draft = self.value(BYPASS, cx);
        let mut entered = false;
        for entry in draft
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|s| !s.is_empty())
        {
            entered = true;
            if !rules.iter().any(|r| r == entry) {
                rules.push(entry.into());
            }
        }
        if entered {
            self.settings_bypass_send(rules, true, cx);
        }
    }

    fn settings_bypass_send(&mut self, rules: Vec<String>, clear: bool, cx: &mut Context<Self>) {
        if self.settings.bypass_busy {
            return;
        }
        self.settings.bypass_busy = true;
        self.settings.bypass_error = None;
        let draft = self.value(BYPASS, cx);
        self.act_then(Request::SetBypass { rules }, cx, move |me, response, cx| {
            me.settings.bypass_busy = false;
            match response {
                Some(Response::Error { message }) => me.settings.bypass_error = Some(message),
                Some(_) if clear && me.value(BYPASS, cx) == draft => me.set_value(BYPASS, "", cx),
                None => me.settings.bypass_error = me.error.clone(),
                _ => {}
            }
            cx.notify();
        });
    }

    fn settings_bypass(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let field = self.input(BYPASS, self.t("bypassPlaceholder"), cx);
        let can_add = self.status.is_some()
            && !self.settings.bypass_busy
            && self
                .value(BYPASS, cx)
                .chars()
                .any(|c| !c.is_whitespace() && c != ',' && c != ';');
        let add = self
            .btn("settings-bypass-add", self.t("bypassAdd"), true)
            .when(!can_add, |d| d.opacity(0.4))
            .when(can_add, |d| {
                d.on_click(cx.listener(|me, _, _, cx| me.settings_bypass_submit(cx)))
            });
        let mut list = col().border_b_1().border_color(p.edge).py(px(4.));
        let rules = self
            .status
            .as_ref()
            .map(|s| s.bypass.as_slice())
            .unwrap_or_default();
        if rules.is_empty() {
            list = list.child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(self.t("bypassEmpty")),
            );
        }
        for (i, rule) in rules.iter().enumerate() {
            let remaining = rules
                .iter()
                .filter(|x| *x != rule)
                .cloned()
                .collect::<Vec<_>>();
            list = list.child(
                row()
                    .pl(px(8.))
                    .gap(px(8.))
                    .child(
                        self.selectable_block(("bypass-rule", i), rule.clone(), None, cx)
                            .truncate()
                            .flex_1()
                            .font_family("Consolas")
                            .text_size(px(12.)),
                    )
                    .child(
                        self.ib(
                            format!("bypass-remove-{i}"),
                            "close",
                            self.tr("bypassRemove", &[rule]),
                        )
                        .when(self.settings.bypass_busy, |d| d.opacity(0.4))
                        .when(!self.settings.bypass_busy, |d| {
                            d.on_click(cx.listener(move |me, _, _, cx| {
                                me.settings_bypass_send(remaining.clone(), false, cx);
                            }))
                        }),
                    ),
            );
        }
        col()
            .child(
                self.settings_row(
                    "",
                    self.t("bypassHint"),
                    row()
                        .w(px(292.))
                        .max_w_full()
                        .gap(px(8.))
                        .child(field.flex_1().min_w_0())
                        .child(add),
                    cx,
                ),
            )
            .when_some(self.settings.bypass_error.clone(), |d, error| {
                d.child(
                    self.selectable_block("bypass-error", error, None, cx)
                        .px(px(8.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .text_color(p.fault),
                )
            })
            .child(list)
    }

    fn settings_open_log(&mut self, win: &Window, cx: &mut Context<Self>) {
        self.settings.show_log = true;
        self.settings.log = self.demo.then(Vec::new);
        self.settings.log_scroll = ScrollHandle::new();
        self.settings.log_generation += 1;
        let generation = self.settings.log_generation;
        let window = win.window_handle();
        cx.notify();
        if self.demo {
            return;
        }
        cx.spawn(async move |entity, cx| {
            loop {
                let Ok(visible) = cx.update_window(window, |_, win, _| win.is_visible()) else {
                    break;
                };
                let active = entity
                    .update(cx, |me, cx| {
                        if !me.settings.show_log
                            || !me.settings_open
                            || me.settings.log_generation != generation
                        {
                            return false;
                        }
                        if !visible {
                            return true;
                        }
                        me.query(Request::SingboxLog, cx, move |me, reply, cx| {
                            if me.settings.show_log
                                && me.settings.log_generation == generation
                                && let Some(Response::SingboxLog { lines }) = reply
                            {
                                if me.settings.log.is_none() {
                                    me.settings.log_scroll.scroll_to_bottom();
                                }
                                me.settings.log = Some(lines);
                                cx.notify();
                            }
                        });
                        true
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
    }

    pub(super) fn settings_overlay(
        &mut self,
        _win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.settings_open || !self.settings.show_log {
            return None;
        }
        let p = self.p;
        let mut log = col()
            .id("settings-log-scroll")
            .track_scroll(&self.settings.log_scroll)
            .max_h(px(self.height * 0.55))
            .overflow_y_scroll()
            .rounded(px(6.))
            .p(px(8.))
            .border_1()
            .border_color(p.edge)
            .bg(p.sunken)
            .text_color(p.muted)
            .text_size(px(12.))
            .line_height(px(16.))
            .font_family("Consolas");
        let mut footer = row()
            .w_full()
            .justify_between()
            .gap(px(8.))
            .text_size(px(12.))
            .text_color(p.muted)
            .child(self.t("logsTail"));
        match self.settings.log.as_ref() {
            None => log = log.child("…"),
            Some(lines) if lines.is_empty() => log = log.child(self.t("logsEmpty")),
            Some(lines) => {
                for (i, line) in lines.iter().enumerate() {
                    log = log.child(
                        self.selectable_block(("singbox-line", i), line.clone(), None, cx)
                            .min_h(px(16.)),
                    );
                }
                footer = footer.child(self.copy_log_button("copy-singbox", lines.join("\n"), cx));
            }
        }
        Some(
            self.dialog(self.t("logsTitle"), 640., log, footer, cx, |me, _, cx| {
                me.settings.show_log = false;
                cx.notify();
            }),
        )
    }

    pub(super) fn settings_key(
        &mut self,
        e: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.settings_open {
            return false;
        }
        match e.keystroke.key.as_str() {
            "escape" if self.settings.show_log => {
                self.settings.show_log = false;
                cx.notify();
                true
            }
            "enter" if !self.settings.show_log => {
                if self.input_focused(BYPASS, win, cx) {
                    self.settings_bypass_submit(cx);
                    return true;
                }
                for id in ["settings-refresh", "settings-probe", "settings-singbox"] {
                    if self.input_focused(id, win, cx) {
                        self.settings_apply_text(id, cx);
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }
}

pub(super) fn settings_chevron(expanded: bool, color: Hsla) -> Div {
    if !expanded {
        return icon("chevron", 14., color);
    }
    let down = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path stroke="black" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" fill="none" d="M6 9l6 6 6-6"/></svg>"#;
    div()
        .size(px(14.))
        .flex_shrink_0()
        .child(svg().data(down.as_bytes()).text_color(color).size_full())
}

fn refresh_hours(value: &str) -> u32 {
    let value = value.trim_start();
    let (negative, digits) = if let Some(digits) = value.strip_prefix('-') {
        (true, digits)
    } else {
        (false, value.strip_prefix('+').unwrap_or(value))
    };
    let digit_count = digits.bytes().take_while(u8::is_ascii_digit).count();
    match (digit_count, negative) {
        (0, _) => 6,
        (_, true) => 1,
        (n, false) => digits[..n].parse::<u32>().unwrap_or(720).clamp(1, 720),
    }
}

fn rule_urls(draft: &str) -> Vec<String> {
    let mut entries = Vec::new();
    for line in draft.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if !entries.iter().any(|e| e == line) {
            entries.push(line.to_owned());
        }
    }
    entries
}

fn valid_urls(urls: &[String]) -> bool {
    urls.len() <= 64
        && urls.iter().all(|raw| {
            url::Url::parse(raw).is_ok_and(|url| {
                url.scheme() == "https"
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.fragment().is_none()
                    && (url.path().ends_with(".json") || url.path().ends_with(".srs"))
            })
        })
}

impl Shell {
    fn settings_rules(&mut self, settings: &Settings, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let mut group = self
            .settings_group("splitTitle")
            .child(
                div()
                    .py(px(12.))
                    .border_b_1()
                    .border_color(p.edge)
                    .text_size(px(14.))
                    .text_color(p.muted)
                    .child(self.t("splitSitesPointer")),
            )
            .child(
                row()
                    .id("settings-rule-sets")
                    .gap(px(6.))
                    .py(px(12.))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .child(settings_chevron(self.settings.rule_sets, p.muted))
                    .child(format!(
                        "{} · {}",
                        self.t("rulesReady"),
                        self.tr("rulesSelected", &[&settings.direct_rule_sets.len()])
                    ))
                    .on_click(cx.listener(|me, _, _, cx| {
                        me.settings.rule_sets = !me.settings.rule_sets;
                        if !me.settings.rule_sets {
                            me.settings.originals.remove(RULES_INPUT);
                            me.set_value("settings-rules-search", "", cx);
                            me.settings.custom = None;
                        }
                        cx.notify();
                    })),
            );
        if !self.settings.rule_sets {
            return group.border_b_1().border_color(p.edge);
        }
        let custom = self
            .multiline(RULES_INPUT, "https://example.com/rules.srs", cx)
            .h(px(92.))
            .w_full();
        let saved = settings.direct_rule_sets.join("\n");
        self.settings_sync(RULES_INPUT, saved.clone(), cx);
        let entries = rule_urls(&self.value(RULES_INPUT, cx));
        let valid = valid_urls(&entries);
        let search = self.input("settings-rules-search", self.t("rulesSearch"), cx);
        let query = self
            .value("settings-rules-search", cx)
            .trim()
            .to_lowercase();
        let geo = "SagerNet/sing-geosite";
        let domain =
            |id: &str| format!("https://raw.githubusercontent.com/{geo}/rule-set/geosite-{id}.srs");
        let mut catalog = vec![
            (self.t("rulesRussiaDomains"), geo, domain("category-ru"), false),
            (self.t("rulesRussiaIps"), "SagerNet/sing-geoip", "https://raw.githubusercontent.com/SagerNet/sing-geoip/rule-set/geoip-ru.srs".into(), true),
            (self.t("rulesPrivate"), "MetaCubeX/meta-rules-dat", "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/sing/geo/geoip/private.srs".into(), true),
        ];
        for name in [
            "Apple",
            "Microsoft",
            "Google",
            "YouTube",
            "Steam",
            "Telegram",
            "Discord",
            "WhatsApp",
            "OpenAI",
            "GitHub",
        ] {
            catalog.push((name.into(), geo, domain(&name.to_lowercase()), false));
        }
        let ip_selected = catalog
            .iter()
            .any(|(_, _, url, ip)| *ip && entries.contains(url));
        let auto_custom = entries
            .iter()
            .any(|url| !catalog.iter().any(|(_, _, listed, _)| listed == url));
        let custom_open = self.settings.custom.unwrap_or(auto_custom);
        let mut list = col()
            .id("settings-rule-sets-list")
            .max_h(px(256.))
            .overflow_y_scroll();
        let mut count = 0;
        for (i, (name, source, url, ip)) in catalog.into_iter().enumerate() {
            if !format!("{name} {source}").to_lowercase().contains(&query) {
                continue;
            }
            count += 1;
            let checked = entries.contains(&url);
            let repository = format!("https://github.com/{source}");
            list = list.child(
                row()
                    .gap(px(12.))
                    .min_h(px(44.))
                    .rounded(px(4.))
                    .child(
                        row()
                            .id(("settings-rule-set", i))
                            .flex_1()
                            .min_w_0()
                            .gap(px(12.))
                            .cursor_pointer()
                            .tooltip(tip(url.clone()))
                            .child(self.check(checked))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().child(name))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(p.muted)
                                            .child(if ip {
                                                format!("{source} · {}", self.t("rulesIpTag"))
                                            } else {
                                                source.to_owned()
                                            }),
                                    ),
                            )
                            .on_click(cx.listener(move |me, _, _, cx| {
                                let mut urls = rule_urls(&me.value(RULES_INPUT, cx));
                                if urls.contains(&url) {
                                    urls.retain(|entry| entry != &url);
                                } else {
                                    urls.push(url.clone());
                                }
                                me.set_value(RULES_INPUT, urls.join("\n"), cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        self.btn(format!("rule-source-{i}"), self.t("rulesSource"), false)
                            .border_0()
                            .bg(transparent_black())
                            .on_click(cx.listener(move |me, _, _, cx| {
                                me.settings_link(repository.clone(), cx)
                            })),
                    ),
            );
        }
        let changed = valid && !self.settings.settings_busy && entries.join("\n") != saved;
        let apply = self
            .btn("rules-apply", self.t("apply"), true)
            .when(!changed, |d| d.opacity(0.4))
            .when(changed, |d| {
                d.on_click(cx.listener(|me, _, _, cx| {
                    let urls = rule_urls(&me.value(RULES_INPUT, cx));
                    if valid_urls(&urls) {
                        me.patch_settings(move |settings| settings.direct_rule_sets = urls, cx);
                    }
                }))
            });
        group = group.child(
            col()
                .gap(px(8.))
                .pb(px(12.))
                .border_b_1()
                .border_color(p.edge)
                .text_size(px(14.))
                .child(
                    col().child(self.t("splitRuleSets")).child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child(self.t("splitRulesNote")),
                    ),
                )
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("rulesReady")),
                )
                .child(search)
                .child(list)
                .when(count == 0, |d| {
                    d.child(div().text_color(p.muted).child(self.t("noMatches")))
                })
                .when(ip_selected, |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child(self.t("rulesIpHint")),
                    )
                })
                .child(
                    row()
                        .id("rules-custom-toggle")
                        .cursor_pointer()
                        .gap(px(6.))
                        .mt(px(6.))
                        .child(settings_chevron(custom_open, p.muted))
                        .child(self.t("rulesCustom"))
                        .on_click(cx.listener(move |me, _, _, cx| {
                            me.settings.custom = Some(!custom_open);
                            cx.notify();
                        })),
                )
                .when(custom_open, |d| d.child(custom))
                .when(!valid, |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.fault)
                            .child(self.t("splitRulesInvalid")),
                    )
                })
                .child(
                    col()
                        .items_end()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(self.tr("rulesSelected", &[&entries.len()])),
                        )
                        .child(apply),
                ),
        );
        group
    }

    fn settings_about(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let latest = self.latest();
        let lang = self.status.as_ref().map(|s| s.lang).unwrap_or_default();
        let releases = self.settings.releases.as_deref().unwrap_or_default();
        let release_status = col().child(
            row()
                .flex_wrap()
                .gap(px(4.))
                .child(self.t("version"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink)
                        .child(VERSION),
                )
                .when_some(latest.clone(), |d, tag| {
                    d.child(
                        div()
                            .text_color(p.accent)
                            .child(format!("· {}", self.tr("updateAvailable", &[&tag]))),
                    )
                })
                .when(self.settings.releases.is_some() && latest.is_none(), |d| {
                    d.child(format!("· {}", self.t("upToDate")))
                })
                .when_some(self.settings.release_error.clone(), |d, error| {
                    d.child(
                        self.selectable_block("release-error", format!("· {error}"), None, cx)
                            .text_color(p.fault),
                    )
                }),
        );
        let actions = row()
            .gap(px(8.))
            .flex_wrap()
            .when(latest.is_some(), |d| {
                d.child(
                    self.btn("release-download", self.t("download"), true)
                        .on_click(cx.listener(|me, _, _, cx| me.open_update(cx))),
                )
            })
            .when(!releases.is_empty(), |d| {
                d.child(
                    self.btn(
                        "release-list",
                        self.tr("allReleases", &[&releases.len()]),
                        false,
                    )
                    .on_click(cx.listener(|me, _, _, cx| {
                        me.settings.expanded = !me.settings.expanded;
                        cx.notify();
                    })),
                )
            })
            .child(
                self.btn(
                    "release-check",
                    self.t(if self.settings.checking {
                        "checking"
                    } else {
                        "checkUpdates"
                    }),
                    false,
                )
                .when(self.settings.checking, |d| d.opacity(0.4))
                .on_click(cx.listener(|me, _, _, cx| me.check_updates(cx))),
            );
        let mut about = self
            .settings_group("groupAbout")
            .child(self.settings_row_with_status(
                "versionAndUpdates",
                Some(release_status),
                self.t("updatesHint"),
                actions,
                cx,
            ));
        if self.settings.expanded && !releases.is_empty() {
            let mut list = col()
                .id("release-history")
                .max_h(px(192.))
                .overflow_y_scroll()
                .px(px(8.))
                .py(px(4.))
                .border_b_1()
                .border_color(p.edge);
            for (i, r) in releases.iter().enumerate() {
                let target = r.target();
                list = list.child(
                    row()
                        .gap(px(12.))
                        .pl(px(8.))
                        .child(
                            div()
                                .when(
                                    release_version(&r.tag_name) == release_version(VERSION),
                                    |d| d.font_weight(FontWeight::SEMIBOLD).text_color(p.accent),
                                )
                                .child(r.tag_name.clone()),
                        )
                        .child(
                            div().flex_1().text_size(px(12.)).text_color(p.muted).child(
                                r.published_at
                                    .as_deref()
                                    .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                                    .map(|at| {
                                        journal::short_date(
                                            lang,
                                            at.with_timezone(&chrono::Local).date_naive(),
                                        )
                                    })
                                    .unwrap_or_default(),
                            ),
                        )
                        .child(
                            self.btn(format!("download-release-{i}"), self.t("download"), false)
                                .bg(transparent_black())
                                .border_0()
                                .on_click(cx.listener(move |me, _, _, cx| {
                                    me.settings_link(target.clone(), cx)
                                })),
                        ),
                );
            }
            about = about.child(list);
        }
        about
            .child(self.settings_row("shortcutsTitle", self.t("shortcutsHint"), div(), cx))
            .child(
                self.settings_row(
                    "issueTitle",
                    self.t("issueHint"),
                    self.btn("report-issue", self.t("issueOpen"), false)
                        .bg(transparent_black())
                        .border_0()
                        .on_click(cx.listener(|me, _, _, cx| {
                            me.settings_link(
                                "https://github.com/Gerrux/proxybox/issues/new".into(),
                                cx,
                            )
                        })),
                    cx,
                ),
            )
    }

    pub(super) fn settings(&mut self, _win: &mut Window, cx: &mut Context<Self>) -> Div {
        let status = self.status.as_ref();
        let enabled = status.is_some();
        let can_patch = enabled && !self.settings.settings_busy;
        let lang = status.map(|s| s.lang).unwrap_or_default();
        let settings = status.map(|s| s.settings.clone()).unwrap_or_default();
        let panel_width = self.width - if self.width <= 470. { 48. } else { 88. };
        let index_row = panel_width < 720.;
        let language = self.settings_language(lang, panel_width, cx);
        let appearance = self
            .settings_group("groupLook")
            .child(self.settings_row("language", self.t("languageHint"), language, cx))
            .child(self.settings_row(
                "themeTitle",
                self.t("themeHint"),
                self.settings_theme(cx),
                cx,
            ));
        let autorun = self.settings.autorun;
        let startup = self.settings_group("groupStartup").child(self.settings_row(
            "autostartTitle",
            self.t("autostartHint"),
            self.settings_switch(
                "settings-autorun",
                autorun,
                !self.settings.autorun_busy,
                cx,
                move |me, cx| me.settings_set_autorun(!autorun, cx),
            ),
            cx,
        ));
        let refresh = settings.refresh;
        let mut refresh_controls = row().gap(px(8.)).flex_wrap().justify_end();
        if refresh && enabled {
            refresh_controls = refresh_controls.child(self.settings_text(
                "settings-refresh",
                settings.refresh_hours.to_string(),
                "refreshHoursPlaceholder",
                enabled,
                cx,
            ));
        }
        refresh_controls = refresh_controls.child(self.settings_switch(
            "settings-refresh-toggle",
            refresh,
            can_patch,
            cx,
            move |me, cx| me.patch_settings(|s| s.refresh = !refresh, cx),
        ));
        let geo = settings.geo;
        let nodes = self
            .settings_group("groupNodes")
            .child(self.settings_row(
                "refreshSubs",
                self.t("refreshSubsHint"),
                refresh_controls,
                cx,
            ))
            .child(self.settings_row(
                "geoTitle",
                self.t("geoHint"),
                self.settings_switch("settings-geo", geo, can_patch, cx, move |me, cx| {
                    me.patch_settings(|s| s.geo = !geo, cx)
                }),
                cx,
            ));
        let probe = self.settings_text(
            "settings-probe",
            settings.probe.clone(),
            "probePlaceholder",
            enabled,
            cx,
        );
        let singbox = self.settings_text(
            "settings-singbox",
            settings.singbox.clone(),
            "singboxPlaceholder",
            enabled,
            cx,
        );
        let bypass = self.settings_bypass(cx);
        let failover = settings.failover;
        let tunnel = self
            .settings_group("groupTunnel")
            .child(self.settings_row("probeTitle", self.t("probeHint"), probe, cx))
            .child(self.settings_row(
                "failoverTitle",
                self.t("failoverHint"),
                self.settings_switch(
                    "settings-failover",
                    failover,
                    can_patch,
                    cx,
                    move |me, cx| me.patch_settings(|s| s.failover = !failover, cx),
                ),
                cx,
            ));
        let diagnostics = self
            .settings_group("groupDiagnostics")
            .child(self.settings_row("singboxTitle", self.t("singboxHint"), singbox, cx))
            .child(
                self.settings_row(
                    "logsTitle",
                    self.t("logsHint"),
                    row()
                        .gap(px(8.))
                        .child(
                            self.btn("show-singbox-log", self.t("logsShow"), false)
                                .on_click(
                                    cx.listener(|me, _, win, cx| me.settings_open_log(win, cx)),
                                ),
                        )
                        .child(
                            self.btn("open-singbox-logs", self.t("logsOpen"), false)
                                .on_click(cx.listener(|me, _, _, cx| {
                                    if !me.demo
                                        && let Err(error) = open_logs()
                                    {
                                        me.error = Some(error);
                                        cx.notify();
                                    }
                                })),
                        ),
                    cx,
                ),
            );
        let mut sections = vec![
            ("groupLook", appearance),
            ("groupNodes", nodes),
            ("groupTunnel", tunnel),
        ];
        if enabled {
            sections.push(("scopeSplit", self.settings_rules(&settings, cx)));
        }
        sections.extend([
            (
                "bypassTitle",
                self.settings_group("bypassTitle").child(bypass),
            ),
            ("groupStartup", startup),
            ("groupDiagnostics", diagnostics),
            ("groupAbout", self.settings_about(cx)),
        ]);
        let scroll = &self.settings.scroll;
        let active = if scroll.max_offset().y > px(0.)
            && scroll.offset().y.abs() >= scroll.max_offset().y - px(2.)
        {
            sections.len() - 1
        } else {
            scroll.top_item().min(sections.len() - 1)
        };
        let p = self.p;
        let items = sections
            .iter()
            .enumerate()
            .map(|(i, (name, _))| {
                row()
                    .id(("settings-index-item", i))
                    .relative()
                    .h(px(32.))
                    .px(px(12.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .text_color(if active == i { p.ink } else { p.muted })
                    .tooltip(tip(self.t(name)))
                    .hover(|d| d.bg(p.hover))
                    .when(active == i, |d| {
                        d.bg(p.press).child(
                            div()
                                .absolute()
                                .bg(p.accent)
                                .when(index_row, |d| {
                                    d.bottom_0().left(px(8.)).right(px(8.)).h(px(2.))
                                })
                                .when(!index_row, |d| {
                                    d.left_0().top(px(8.)).h(px(16.)).w(px(3.)).rounded_full()
                                }),
                        )
                    })
                    .child(
                        div()
                            .when(index_row, |d| d.whitespace_nowrap())
                            .when(!index_row, |d| d.truncate())
                            .child(self.t(name)),
                    )
                    .on_click(cx.listener(move |me, _, win, cx| {
                        me.settings.scroll.scroll_to_top_of_item(i);
                        let shell = cx.entity().downgrade();
                        win.on_next_frame(move |_, cx| {
                            let _ = shell.update(cx, |_, cx| cx.notify());
                        });
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
        let mut content = col()
            .id("settings-scroll")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(scroll)
            .gap(px(32.))
            .p(px(16.))
            .pb(px(32.))
            .on_scroll(cx.listener(|_, _, win, _| win.refresh()));
        content = content.children(
            sections
                .into_iter()
                .map(|(_, section)| section.w_full().max_w(px(768.)).flex_shrink_0()),
        );
        let body = if index_row {
            if self.settings.index_active != Some(active) {
                self.settings.index_scroll.scroll_to_item(active);
                self.settings.index_active = Some(active);
            }
            col()
                .min_h_0()
                .flex_1()
                .child(
                    row()
                        .id("settings-index-scroll")
                        .flex_shrink_0()
                        .overflow_x_scroll()
                        .track_scroll(&self.settings.index_scroll)
                        .px(px(12.))
                        .py(px(6.))
                        .gap(px(4.))
                        .children(items.into_iter().map(|item| item.flex_shrink_0())),
                )
                .child(content)
        } else {
            self.settings.index_active = None;
            let rtl = lang == Lang::Fa;
            row()
                .items_start()
                .min_h_0()
                .flex_1()
                .when(rtl, |d| d.flex_row_reverse())
                .child(
                    col()
                        .w(px(188.))
                        .flex_shrink_0()
                        .pl(px(12.))
                        .pt(px(16.))
                        .gap(px(2.))
                        .children(items),
                )
                .child(content.h_full())
        };
        let done = self
            .btn("settings-done", self.t("done"), false)
            .bg(transparent_black())
            .border_0()
            .on_click(cx.listener(|me, _, _, cx| {
                me.settings_open = false;
                me.settings.show_log = false;
                cx.notify();
            }));
        col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(self.panel(self.t("settings"), done))
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{refresh_hours, release_version, rule_urls, valid_urls};

    #[test]
    fn refresh_hours_matches_the_webview_decimal_prefix_and_bounds() {
        for (input, expected) in [
            ("12h", 12),
            (" +12.5", 12),
            ("-9999999999999", 1),
            ("9999999999999999", 720),
            ("0", 1),
            ("", 6),
            ("oops", 6),
        ] {
            assert_eq!(refresh_hours(input), expected, "{input}");
        }
    }

    #[test]
    fn release_tags_sort_by_numeric_component() {
        assert!(release_version("v0.10.0") > release_version("v0.9.9"));
        assert_eq!(release_version("v0.8.1"), release_version("0.8.1"));
    }

    #[test]
    fn rule_sources_trim_and_deduplicate_in_input_order() {
        let urls = rule_urls(
            " https://example.com/a.srs\r\n\nhttps://example.com/b.json\nhttps://example.com/a.srs",
        );
        assert_eq!(
            urls,
            ["https://example.com/a.srs", "https://example.com/b.json"]
        );
        assert!(valid_urls(&urls));
    }

    #[test]
    fn rule_sources_require_https_without_credentials_or_fragments() {
        for url in [
            "http://example.com/rules.srs",
            "https://me:secret@example.com/rules.srs",
            "https://example.com/rules.srs#fragment",
            "https://example.com/rules.txt",
        ] {
            assert!(!valid_urls(&[url.to_owned()]));
        }
        assert!(!valid_urls(&vec![
            "https://example.com/rules.srs".into();
            65
        ]));
    }
}
