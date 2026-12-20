use super::*;
use core_ipc::Conn;

#[derive(Default)]
pub(super) struct State {
    rows: Vec<Conn>,
    total: usize,
    matched: usize,
    unreached: Vec<String>,
    fenced: Vec<String>,
    shown: bool,
    hold: bool,
    filter: String,
    pending_filter: Option<String>,
    filter_generation: u64,
    next_rows: Option<Instant>,
    next_fenced: Option<Instant>,
    pending: bool,
    fenced_pending: bool,
    epoch: u64,
    menu: Option<(Point<Pixels>, Vec<MenuAction>)>,
    scroll: ScrollHandle,
    routing: Option<(String, bool)>,
    asking: Option<String>,
}

#[derive(Clone)]
enum MenuAction {
    App { path: String, remove: bool },
    Route { path: String, direct: bool },
    Exception(String),
}

impl MenuAction {
    fn label(&self) -> &'static str {
        match self {
            Self::App { remove: true, .. } => "connsDrop",
            Self::App { remove: false, .. } => "connsAdd",
            Self::Route { direct: true, .. } => "connsDirectApp",
            Self::Route { direct: false, .. } => "connsBackToTunnel",
            Self::Exception(_) => "connsExcept",
        }
    }

    fn hint(&self) -> Option<&'static str> {
        match self {
            Self::App { remove: true, .. } => Some("connsDropHint"),
            Self::Exception(_) => Some("connsExceptHint"),
            _ => None,
        }
    }
}

fn same_path(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(|ch| if ch == '/' { '\\' } else { ch }.to_lowercase())
        .eq(b
            .chars()
            .flat_map(|ch| if ch == '/' { '\\' } else { ch }.to_lowercase()))
}

fn ui_cell(text: String, width: f32) -> Div {
    div().w(px(width)).flex_none().truncate().child(text)
}

fn byte_cell(text: String, width: f32, color: Hsla) -> Div {
    ui_cell(text, width)
        .text_size(px(12.))
        .text_align(TextAlign::Right)
        .font_family("Geist Mono")
        .text_color(color)
}
fn base(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or("")
}

fn exception(host: &str) -> Option<(String, String)> {
    let name = host
        .rsplit_once(':')
        .filter(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
        .map_or(host, |(name, _)| name)
        .to_ascii_lowercase();
    if name.parse::<std::net::Ipv4Addr>().is_ok() {
        return Some((name.clone(), format!("{name}/32")));
    }
    (name.contains('.')
        && name.bytes().any(|b| b.is_ascii_alphabetic())
        && name.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }))
    .then(|| (name.clone(), name))
}

impl Shell {
    pub(super) fn poll_connections(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.tab, Tab::Conns) {
            let epoch = self.conns.epoch.wrapping_add(1);
            self.conns = State {
                epoch,
                ..Default::default()
            };
            self.set_value("connections-search", "", cx);
            return;
        }
        if self.hidden || self.settings_open || self.flyout_mode {
            return;
        }
        let live = self.status.as_ref().is_some_and(|s| s.tunnel == Tunnel::Up);
        let fencing = self.status.as_ref().is_some_and(|s| {
            s.tunnel != Tunnel::Off && matches!(s.scope, Scope::Whitelist | Scope::None)
        });
        let now = Instant::now();
        let filter = self.value("connections-search", cx).trim().to_owned();
        if self.conns.pending_filter.is_some() {
            return;
        }
        let changed = self.conns.filter != filter;
        let epoch = self.conns.epoch;
        if !live {
            self.conns.rows.clear();
            self.conns.unreached.clear();
            self.conns.next_rows = None;
        } else if !self.conns.pending
            && (changed
                || (self.conns.next_rows.is_none_or(|t| t <= now)
                    && (!self.conns.hold || self.conns.next_rows.is_none())))
        {
            self.conns.filter = filter.clone();
            self.conns.pending = true;
            self.conns.next_rows = Some(now + Duration::from_secs(2));
            self.query(
                Request::Connections { filter },
                cx,
                move |s, response, cx| {
                    if s.conns.epoch != epoch {
                        return;
                    }
                    s.conns.pending = false;
                    if s.status.as_ref().is_some_and(|st| st.tunnel == Tunnel::Up)
                        && let Some(Response::Connections {
                            conns,
                            total,
                            matched,
                            unreached,
                        }) = response
                    {
                        s.conns.rows = conns;
                        s.conns.total = total;
                        s.conns.matched = matched;
                        s.conns.unreached = unreached;
                    }
                    cx.notify();
                },
            );
        }
        if !fencing {
            self.conns.fenced.clear();
            self.conns.next_fenced = None;
        } else if !self.conns.fenced_pending && self.conns.next_fenced.is_none_or(|t| t <= now) {
            self.conns.fenced_pending = true;
            self.conns.next_fenced = Some(now + Duration::from_secs(8));
            self.query(Request::Fenced, cx, move |s, response, cx| {
                if s.conns.epoch != epoch {
                    return;
                }
                s.conns.fenced_pending = false;
                if s.status.as_ref().is_some_and(|st| {
                    st.tunnel != Tunnel::Off && matches!(st.scope, Scope::Whitelist | Scope::None)
                }) && let Some(Response::Fenced { apps }) = response
                {
                    s.conns.fenced = apps;
                }
                cx.notify();
            });
        }
    }

    fn debounce_connection_filter(&mut self, cx: &mut Context<Self>) {
        let term = self.value("connections-search", cx).trim().to_owned();
        if self.conns.pending_filter.as_ref() == Some(&term)
            || (self.conns.pending_filter.is_none() && self.conns.filter == term)
        {
            return;
        }
        let epoch = self.conns.epoch;
        self.conns.filter_generation = self.conns.filter_generation.wrapping_add(1);
        let generation = self.conns.filter_generation;
        self.conns.pending_filter = Some(term.clone());
        cx.spawn(async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = entity.update(cx, move |s, cx| {
                if s.conns.epoch == epoch && s.conns.filter_generation == generation {
                    s.conns.pending_filter = None;
                    if s.status.as_ref().is_some_and(|st| st.tunnel == Tunnel::Up) {
                        s.poll_connections(cx);
                    } else {
                        s.conns.filter = term;
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn refresh_connections_after_action(&mut self, cx: &mut Context<Self>) {
        self.conns.next_fenced = None;
        self.conns.next_rows = None;
        self.poll_connections(cx);
    }
    fn edit_connection_app(&mut self, path: String, remove: bool, cx: &mut Context<Self>) {
        self.act_then(
            if remove {
                Request::RemoveApp { path }
            } else {
                Request::AddApp { path }
            },
            cx,
            |s, _, cx| {
                s.refresh_connections_after_action(cx);
            },
        );
    }

    fn connection_header(&self, narrow: bool) -> Div {
        let p = self.p;
        let width = if narrow { 64. } else { 72. };
        row()
            .relative()
            .h(px(32.))
            .flex_none()
            .pl(px(18.))
            .pr(px(14.))
            .gap(px(12.))
            .bg(p.bg)
            .border_b_1()
            .border_color(p.edge)
            .child(div().absolute().inset_0().bg(p.hover))
            .child(
                row()
                    .relative()
                    .size_full()
                    .gap(px(12.))
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(ui_cell(
                        self.t("connsColRoute"),
                        if narrow { 72. } else { 80. },
                    ))
                    .child(
                        div()
                            .truncate()
                            .when(narrow, |d| d.flex_1().min_w_0())
                            .when(!narrow, |d| d.w(px(128.)).flex_none())
                            .child(self.t("connsColApp")),
                    )
                    .when(!narrow, |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(self.t("connsColAddr")),
                        )
                    })
                    .child(
                        ui_cell("↓".into(), width)
                            .id("conns-rx-head")
                            .text_align(TextAlign::Right)
                            .tooltip(tip(self.t("connsColRx"))),
                    )
                    .child(
                        ui_cell("↑".into(), width)
                            .id("conns-tx-head")
                            .text_align(TextAlign::Right)
                            .tooltip(tip(self.t("connsColTx"))),
                    ),
            )
    }

    fn connection_row(
        &mut self,
        index: usize,
        c: &Conn,
        narrow: bool,
        scope: Option<Scope>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = self.p;
        let (pill, text, label, hint) = if c.bypass {
            (p.accent, p.accent, "connsBypass", Some("connsBypassHint"))
        } else if c.tunneled && c.silent {
            (p.wait, p.wait, "connsSilent", Some("connsSilentHint"))
        } else if c.tunneled {
            (p.open, p.faint, "connsTunnel", None)
        } else if c.leak {
            (p.fault, p.fault, "connsLeak", Some("connsDirectHint"))
        } else {
            (p.muted, p.muted, "connsDirect", Some("connsAsideHint"))
        };
        let offer = if c.silent {
            exception(&c.host).and_then(|(entry, stored)| {
                (!self
                    .status
                    .as_ref()
                    .is_some_and(|s| s.bypass.contains(&stored)))
                .then_some(entry)
            })
        } else {
            None
        };
        let mut actions = vec![];
        if !c.process.is_empty() {
            if scope == Some(Scope::Split) {
                let direct = self.status.as_ref().is_some_and(|s| {
                    s.settings
                        .direct_apps
                        .iter()
                        .any(|path| same_path(path, &c.process))
                });
                actions.push(MenuAction::Route {
                    path: c.process.clone(),
                    direct: !direct,
                });
            } else {
                actions.push(MenuAction::App {
                    path: c.process.clone(),
                    remove: c.picked,
                });
            }
        }
        if let Some(entry) = offer.clone() {
            actions.push(MenuAction::Exception(entry));
        }
        let line = self.selectable_line(&format!("conns-host-{index}"), &c.host, p.muted, cx);
        let addr = row()
            .min_w_0()
            .gap(px(8.))
            .child(
                line.flex_1()
                    .id(("conns-host", index))
                    .tooltip(tip(c.host.clone())),
            )
            .when_some(offer, |d, entry| {
                d.child(
                    self.btn(format!("conn-except-{index}"), self.t("connsExcept"), false)
                        .tooltip(tip(self.t("connsExceptHint")))
                        .border_0()
                        .bg(gpui::transparent_black())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.conns.asking = Some(entry.clone());
                            cx.notify();
                        })),
                )
            });
        let (wide_addr, narrow_addr) = if narrow {
            (None, Some(addr))
        } else {
            (Some(addr), None)
        };
        let name = base(&c.process);
        let width = if narrow { 64. } else { 72. };
        let main = row()
            .h(px(36.))
            .gap(px(12.))
            .w_full()
            .child(
                ui_cell(self.t(label), if narrow { 72. } else { 80. })
                    .text_size(px(12.))
                    .text_color(text)
                    .when(label == "connsLeak", |d| {
                        d.font_weight(FontWeight::SEMIBOLD)
                    }),
            )
            .child(
                div()
                    .id(("conn-process", index))
                    .truncate()
                    .text_size(px(13.))
                    .when(name.is_empty(), |d| d.text_color(p.muted))
                    .when(narrow, |d| d.flex_1().min_w_0())
                    .when(!narrow, |d| d.w(px(128.)).flex_none())
                    .tooltip(tip(if name.is_empty() {
                        self.t("connsNoProcessHint")
                    } else {
                        c.process.clone()
                    }))
                    .child(if name.is_empty() {
                        self.t("connsNoProcess")
                    } else {
                        name.to_owned()
                    }),
            )
            .when_some(wide_addr, |d, addr| d.child(addr.flex_1()))
            .child(byte_cell(self.bytes(c.rx), width, p.muted))
            .child(byte_cell(self.bytes(c.tx), width, p.muted));
        col()
            .id(("connection", index))
            .relative()
            .flex_none()
            .pl(px(12.))
            .pr(px(8.))
            .rounded(px(4.))
            .hover(move |d| d.bg(p.hover))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(relative(0.5))
                    .mt(px(-8.))
                    .h(px(16.))
                    .w(px(3.))
                    .rounded_full()
                    .bg(pill),
            )
            .when_some(hint, |d, hint| d.tooltip(tip(self.t(hint))))
            .child(main)
            .when_some(narrow_addr, |d, addr| {
                d.child(addr.pl(px(84.)).min_h(px(16.)).pb(px(4.)))
            })
            .when(!actions.is_empty(), |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        s.conns.menu = Some((e.position, actions.clone()));
                        cx.notify();
                    }),
                )
            })
    }

    pub(super) fn conns(&mut self, _win: &mut Window, cx: &mut Context<Self>) -> Div {
        self.debounce_connection_filter(cx);
        if self.demo {
            self.poll_connections(cx);
        }
        let p = self.p;
        let live = self.status.as_ref().is_some_and(|s| s.tunnel == Tunnel::Up);
        let scope = self.status.as_ref().map(|s| s.scope);
        let count = self.conns.rows.len();
        let note = if !live || count == 0 {
            String::new()
        } else if self.conns.filter.is_empty() {
            self.tr("connsNote", &[&count, &self.conns.total])
        } else {
            self.tr(
                "connsFound",
                &[&count, &self.conns.matched, &self.conns.total],
            )
        };
        let mut pane = col().flex_1().min_h_0().min_w_0().overflow_hidden();
        if live || !self.conns.fenced.is_empty() {
            pane = pane.child(
                row()
                    .h(px(41.))
                    .flex_none()
                    .gap(px(8.))
                    .pr(px(12.))
                    .border_b_1()
                    .border_color(p.edge)
                    .child(
                        self.list_search("connections-search", "connsFind", cx)
                            .flex_1()
                            .min_w(px(96.))
                            .id("connections-find")
                            .tooltip(tip(self.t("connsFindHint"))),
                    )
                    .child(
                        div()
                            .id("connections-count")
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .tooltip(tip(self.t("connsHint")))
                            .child(note),
                    ),
            );
        }
        let query = self.conns.filter.to_lowercase();
        let locked: Vec<_> = self
            .conns
            .fenced
            .iter()
            .filter(|path| {
                query
                    .split_whitespace()
                    .all(|word| path.to_lowercase().contains(word))
            })
            .cloned()
            .collect();
        let banners = !locked.is_empty() || (live && !self.conns.unreached.is_empty());
        let mut scroll = col()
            .id("conns-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.conns.scroll)
            .on_scroll(cx.listener(|s, _, _, cx| {
                s.conns.menu = None;
                cx.notify();
            }));
        if banners {
            let mut section = col().px(px(12.)).pt(px(12.)).gap(px(10.)).flex_none();
            if !locked.is_empty() {
                let mut fenced = col().rounded(px(6.)).bg(p.control).child(
                    row()
                        .id("fenced-toggle")
                        .tab_index(0)
                        .focus_visible(move |s| s.border_1().border_color(p.accent))
                        .h(px(36.))
                        .px(px(10.))
                        .gap(px(8.))
                        .cursor_pointer()
                        .hover(move |d| d.bg(p.hover))
                        .tooltip(tip(self.t("connsFencedHint")))
                        .child(if self.conns.shown {
                            div().w(px(12.)).child("⌄")
                        } else {
                            icon("chevron", 12., p.muted)
                        })
                        .child(icon("lock", 14., p.closed))
                        .child(self.tr("connsFenced", &[&locked.len()]))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.conns.shown = !s.conns.shown;
                            cx.notify();
                        })),
                );
                if self.conns.shown {
                    let mut entries = col().px(px(6.)).pb(px(4.));
                    for (i, path) in locked.into_iter().enumerate() {
                        entries = entries.child(
                            row()
                                .pl(px(10.))
                                .pr(px(4.))
                                .gap(px(8.))
                                .rounded(px(4.))
                                .hover(move |d| d.bg(p.hover))
                                .child(
                                    div()
                                        .id(("fenced-name", i))
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .tooltip(tip(path.clone()))
                                        .child(base(&path).to_owned()),
                                )
                                .child(
                                    self.btn(format!("fenced-add-{i}"), self.t("connsAdd"), false)
                                        .border_0()
                                        .bg(gpui::transparent_black())
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.edit_connection_app(path.clone(), false, cx)
                                        })),
                                ),
                        );
                    }
                    fenced = fenced.child(entries);
                }
                section = section.child(fenced);
            }
            if live && !self.conns.unreached.is_empty() {
                section = section.child(
                    div()
                        .rounded(px(6.))
                        .bg(p.control)
                        .px(px(10.))
                        .py(px(6.))
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .child(self.tr("connsUnreached", &[&self.conns.unreached.join(", ")])),
                );
            }
            scroll = scroll.child(section);
        }
        let narrow = self.width < 768.;
        let mut sticky = false;
        if !live || count == 0 {
            let msg = if !live {
                self.t("connsOff")
            } else if !self.conns.filter.is_empty() {
                self.t("connsNothing")
            } else {
                let extra = if scope == Some(Scope::Whitelist) {
                    format!(" {}", self.t("connsEmptyFenced"))
                } else {
                    String::new()
                };
                format!("{}{} {}", self.t("connsEmpty"), extra, self.t("connsHint"))
            };
            scroll = scroll.child(div().p(px(12.)).child(self.list_empty(msg)));
        } else {
            sticky = self
                .conns
                .scroll
                .bounds_for_item(usize::from(banners))
                .is_some_and(|header| {
                    header.top() + self.conns.scroll.offset().y < self.conns.scroll.bounds().top()
                });
            scroll = scroll.child(self.connection_header(narrow));
            let mut entries = col()
                .id("conn-rows")
                .px(px(6.))
                .pt(px(4.))
                .pb(px(8.))
                .flex_none()
                .on_hover(cx.listener(|s, inside: &bool, _, _| s.conns.hold = *inside));
            let rows = self.conns.rows.clone();
            for (index, c) in rows.iter().enumerate() {
                entries = entries.child(self.connection_row(index, c, narrow, scope, cx));
            }
            scroll = scroll.child(entries);
        }
        pane.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(scroll)
                .when(sticky, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .child(self.connection_header(narrow)),
                    )
                }),
        )
    }

    fn confirm_exception(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.conns.asking.take() {
            let mut rules = self
                .status
                .as_ref()
                .map(|s| s.bypass.clone())
                .unwrap_or_default();
            if !exception(&entry).is_some_and(|(_, stored)| rules.contains(&stored)) {
                rules.push(entry);
                self.act_then(Request::SetBypass { rules }, cx, |s, _, cx| {
                    s.refresh_connections_after_action(cx)
                });
            }
        }
        cx.notify();
    }

    fn apply_connection_route(&mut self, path: String, direct: bool, cx: &mut Context<Self>) {
        let Some(status) = self.status.as_ref().filter(|s| s.scope == Scope::Split) else {
            return;
        };
        let mut settings = status.settings.clone();
        settings
            .direct_apps
            .retain(|entry| !same_path(entry, &path));
        if direct {
            let listed = status
                .apps
                .iter()
                .find(|app| same_path(&app.path, &path))
                .map_or(path, |app| app.path.clone());
            settings.direct_apps.push(listed);
        }
        self.act_then(Request::SetSettings { settings }, cx, |s, _, cx| {
            s.refresh_connections_after_action(cx)
        });
    }

    fn confirm_route(&mut self, cx: &mut Context<Self>) {
        let Some((path, direct)) = self.conns.routing.take() else {
            return;
        };
        let Some(status) = self.status.as_ref().filter(|s| s.scope == Scope::Split) else {
            cx.notify();
            return;
        };
        if direct {
            let listed = status
                .apps
                .iter()
                .find(|app| same_path(&app.path, &path))
                .map_or(path, |app| app.path.clone());
            self.act_then(
                Request::AddApp {
                    path: listed.clone(),
                },
                cx,
                move |s, r, cx| {
                    if r.is_some_and(|r| !matches!(r, Response::Error { .. })) {
                        s.apply_connection_route(listed, true, cx);
                    }
                },
            );
        } else {
            self.apply_connection_route(path, false, cx);
        }
        cx.notify();
    }

    pub(super) fn conns_overlay(
        &mut self,
        _win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(entry) = &self.conns.asking {
            let footer = row()
                .gap(px(8.))
                .justify_end()
                .child(
                    self.btn("except-cancel", self.t("cancel"), false)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.conns.asking = None;
                            cx.notify();
                        })),
                )
                .child(
                    self.btn("except-confirm", self.t("connsExceptYes"), true)
                        .on_click(cx.listener(|s, _, _, cx| s.confirm_exception(cx))),
                );
            return Some(self.dialog(
                self.t("connsExceptTitle"),
                460.,
                div().child(self.tr("connsExceptAsk", &[entry])),
                footer,
                cx,
                |s, _, cx| {
                    s.conns.asking = None;
                    cx.notify();
                },
            ));
        }
        if let Some((path, direct)) = &self.conns.routing {
            let title = self.tr(
                if *direct {
                    "connsSplitDirectAsk"
                } else {
                    "connsSplitBackAsk"
                },
                &[&base(path)],
            );
            let footer = row()
                .gap(px(8.))
                .justify_end()
                .child(
                    self.btn("route-cancel", self.t("cancel"), false)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.conns.routing = None;
                            cx.notify();
                        })),
                )
                .child(
                    self.btn("route-confirm", self.t("apply"), true)
                        .on_click(cx.listener(|s, _, _, cx| s.confirm_route(cx))),
                );
            return Some(self.dialog(
                self.t("connsSplitTitle"),
                460.,
                div().child(title),
                footer,
                cx,
                |s, _, cx| {
                    s.conns.routing = None;
                    cx.notify();
                },
            ));
        }
        let (at, actions) = self.conns.menu.clone()?;
        let p = self.p;
        let height = actions.len() as f32 * 32. + 16.;
        let mut menu = col()
            .absolute()
            .left(at.x.min(px(self.width - 216.)).max(px(8.)))
            .top(at.y.min(px(self.height - height)).max(px(8.)))
            .w(px(208.))
            .p(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.edge)
            .bg(p.surface)
            .shadow_md()
            .id("conns-menu")
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (i, action) in actions.into_iter().enumerate() {
            let danger = matches!(action, MenuAction::App { remove: true, .. });
            let hint = action.hint();
            menu = menu.child(
                row()
                    .id(format!("conn-menu-act-{i}"))
                    .tab_index(0)
                    .focus_visible(move |s| s.border_1().border_color(p.accent))
                    .h(px(32.))
                    .pl(px(24.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .child(self.t(action.label()))
                    .hover(move |d| {
                        if danger {
                            d.bg(p.hover).text_color(p.fault)
                        } else {
                            d.bg(p.hover)
                        }
                    })
                    .when_some(hint, |d, hint| d.tooltip(tip(self.t(hint))))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.conns.menu = None;
                        match &action {
                            MenuAction::App { path, remove } => {
                                s.edit_connection_app(path.clone(), *remove, cx)
                            }
                            MenuAction::Route { path, direct } => {
                                s.conns.routing = Some((path.clone(), *direct))
                            }
                            MenuAction::Exception(entry) => s.conns.asking = Some(entry.clone()),
                        }
                        cx.notify();
                    })),
            );
        }
        Some(
            div()
                .id("conn-menu-backdrop")
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, _, cx| {
                        s.conns.menu = None;
                        cx.notify();
                    }),
                )
                .child(menu)
                .into_any_element(),
        )
    }

    pub(super) fn conns_key(
        &mut self,
        e: &KeyDownEvent,
        _win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if e.keystroke.key == "escape"
            && (self.conns.asking.take().is_some()
                || self.conns.routing.take().is_some()
                || self.conns.menu.take().is_some())
        {
            cx.notify();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{exception, same_path};

    #[test]
    fn connection_exceptions_skip_ipv6_and_already_canonicalize_v4() {
        assert_eq!(
            exception("192.0.2.3:443"),
            Some(("192.0.2.3".into(), "192.0.2.3/32".into()))
        );
        assert_eq!(
            exception("WWW.Example.NET:443"),
            Some(("www.example.net".into(), "www.example.net".into()))
        );
        assert_eq!(exception("[2001:db8::4]:443"), None);
        assert_eq!(exception("localhost:443"), None);
        assert_eq!(exception("300.0.0.1:443"), None);
    }

    #[test]
    fn split_routes_match_paths_from_app_registry_and_socket_inventory() {
        assert!(same_path(
            "C:/Program Files/Bröwser.exe",
            r"c:\PROGRAM FILES\BRÖWSER.EXE"
        ));
        assert!(!same_path("C:/a/one.exe", "C:/b/one.exe"));
    }
}
