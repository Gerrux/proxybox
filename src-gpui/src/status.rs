use super::*;
#[derive(Default)]
pub(super) struct Traffic {
    prev: Option<(u64, u64, u64)>,
    pub(super) rates: Vec<[f32; 2]>,
    times: Vec<u64>,
    latency: Vec<u32>,
    last_latency: Option<Instant>,
}
impl Traffic {
    pub fn latency_count(&self) -> usize {
        self.latency.len()
    }
    pub fn observe(&mut self, st: Option<&Status>) {
        let Some(s) = st.filter(|s| s.tunnel == Tunnel::Up) else {
            *self = Self::default();
            return;
        };
        if let Some(ms) = s.latency_ms
            && self
                .last_latency
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(1500))
        {
            self.last_latency = Some(Instant::now());
            self.latency.push(ms);
            if self.latency.len() > 40 {
                self.latency.remove(0);
            }
        }
        if self.prev.is_some_and(|(at, _, _)| at == s.traffic_at) {
            return;
        }
        let Some((at, rx, tx)) = self.prev.replace((s.traffic_at, s.rx, s.tx)) else {
            return;
        };
        if at >= s.traffic_at {
            return;
        }
        let dt = (s.traffic_at - at) as f32 / 1000.;
        self.times.push(s.traffic_at);
        self.rates.push([
            s.rx.saturating_sub(rx) as f32 / dt,
            s.tx.saturating_sub(tx) as f32 / dt,
        ]);
        if self.rates.len() > 40 {
            self.rates.remove(0);
            self.times.remove(0);
        }
    }
}
pub(super) fn format_bytes(n: u64) -> String {
    let mut n = n as f64;
    let mut unit = "B";
    for u in ["KB", "MB", "GB", "TB"] {
        if n < 1024. {
            break;
        }
        unit = u;
        n /= 1024.;
    }
    if unit != "B" && n < 10. {
        format!("{n:.1} {unit}")
    } else {
        format!("{} {unit}", n.round() as u64)
    }
}
fn spark(rates: &[[f32; 2]], index: usize, peak: f32, color: Hsla) -> Div {
    // Each sample changes both curves. Draw directly into the current frame
    // instead of caching an unbounded stream of unique SVG resources.
    let values = rates.iter().map(|r| r[index] / peak).collect::<Vec<_>>();
    div().absolute().inset_0().child(
        canvas(
            |_, _, _| (),
            move |bounds, _, win, _| {
                let count = values.len();
                if count < 2 {
                    return;
                }
                let mut line = PathBuilder::stroke(px(1.5));
                let mut area = PathBuilder::fill();
                let base = bounds.origin + point(px(0.), bounds.size.height);
                area.move_to(base);
                for (i, &sample) in values.iter().enumerate() {
                    let v = base
                        + point(
                            bounds.size.width * (i as f32 / (count - 1) as f32),
                            -bounds.size.height * sample,
                        );
                    if i == 0 {
                        line.move_to(v)
                    } else {
                        line.line_to(v)
                    }
                    area.line_to(v);
                }
                area.line_to(base + point(bounds.size.width, px(0.)));
                area.close();
                if let Ok(path) = area.build() {
                    win.paint_path(path, color.opacity(0.16))
                }
                if let Ok(path) = line.build() {
                    win.paint_path(path, color.opacity(0.9))
                }
            },
        )
        .size_full(),
    )
}
pub(super) fn blocks_all(s: &Status) -> bool {
    s.scope == Scope::None || (s.scope == Scope::Whitelist && !s.apps.iter().any(|a| a.enabled))
}
fn locked_title(lang: Lang) -> String {
    match lang {
        Lang::Ru => "Доступ к сети закрыт",
        Lang::En => "Network access blocked",
        Lang::Tr => "Ağ erişimi engellendi",
        Lang::Id => "Akses jaringan diblokir",
        Lang::Zh => "网络访问已阻止",
        Lang::Fa => "دسترسی به شبکه مسدود است",
    }
    .into()
}
impl Shell {
    pub(super) fn bytes(&self, n: u64) -> String {
        format_bytes(n)
    }
    pub(super) fn latency(&self, ms: u32) -> String {
        format!("{ms} ms")
    }
    pub(super) fn exit_code(&self) -> Option<String> {
        let s = self.status.as_ref()?;
        let name = s
            .profile
            .as_ref()
            .or_else(|| s.profiles.first().map(|v| &v.name))?;
        s.probes.iter().find(|p| &p.name == name)?.code.clone()
    }
    pub(super) fn describe(&self) -> (String, String, Hsla, Hsla) {
        let p = self.p;
        let Some(s) = &self.status else {
            return (
                self.t("serviceDown"),
                self.t("serviceDownHint"),
                p.fault,
                p.fault_soft,
            );
        };
        if s.tunnel == Tunnel::Up && blocks_all(s) {
            return (
                locked_title(s.lang),
                self.t("noAppsLocked"),
                p.closed,
                p.closed_soft,
            );
        }
        let split = s.scope == Scope::Split;
        let all = s.scope == Scope::All;
        let n = s.apps.iter().filter(|v| v.enabled).count();
        let (title, mut hint, c, soft) = match s.tunnel {
            Tunnel::Off => (
                "off",
                self.t(if s.profiles.is_empty() {
                    "offNoProfiles"
                } else if all {
                    "offHintAll"
                } else {
                    "offHintWhitelist"
                }),
                p.muted,
                p.hover,
            ),
            Tunnel::Connecting => (
                "connecting",
                self.t(if all {
                    "connectingHintAll"
                } else {
                    "connectingHintWhitelist"
                }),
                p.wait,
                p.wait_soft,
            ),
            Tunnel::Up => (
                if split { "upSplit" } else { "up" },
                if all {
                    self.t("upHintAll")
                } else {
                    self.tr("upHintWhitelist", &[&n])
                },
                p.open,
                p.open_soft,
            ),
            Tunnel::Down => (
                "down",
                self.t(if all {
                    "downHintAll"
                } else {
                    "downHintWhitelist"
                }),
                p.closed,
                p.closed_soft,
            ),
        };
        if split {
            hint = self.t(match s.tunnel {
                Tunnel::Up => "splitHint",
                Tunnel::Off => "offHintAll",
                Tunnel::Connecting => "connectingHintAll",
                Tunnel::Down => "downHintAll",
            })
        } else if blocks_all(s) && !s.profiles.is_empty() {
            hint = self.t(if s.tunnel == Tunnel::Off {
                "noAppsAhead"
            } else {
                "noAppsLocked"
            })
        }
        if s.tunnel == Tunnel::Down
            && let Some(retry) = s.retry_in
        {
            hint.push_str(" · ");
            hint.push_str(&self.tr("retryIn", &[&retry]));
        }
        (self.t(title), hint, c, soft)
    }
    pub(super) fn switch(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self
            .status
            .as_ref()
            .is_some_and(|s| s.tunnel != Tunnel::Off);
        let p = self.p;
        let enabled = self
            .status
            .as_ref()
            .is_some_and(|s| on || s.profile.is_some() || !s.profiles.is_empty());
        row()
            .id("power-switch")
            .tab_index(0)
            .tab_stop(enabled)
            .focus_visible(move |s| s.border_2().border_color(p.ink))
            .tooltip(tip(self.t(if on { "turnOff" } else { "turnOn" })))
            .w(px(56.))
            .h(px(28.))
            .rounded_full()
            .flex_none()
            .px(px(4.))
            .border_1()
            .cursor_pointer()
            .border_color(if on { p.accent } else { p.muted })
            .when(on, |d| d.justify_end().bg(p.accent))
            .child(
                div()
                    .size(px(18.))
                    .rounded_full()
                    .bg(if on { p.on_accent } else { p.muted }),
            )
            .when(enabled, |d| {
                d.hover(|h| h.opacity(0.9))
                    .active(|h| h.opacity(0.75))
                    .on_click(cx.listener(|s, _, _, cx| s.toggle(cx)))
            })
            .when(!enabled, |d| d.opacity(0.4).cursor_default())
    }

    pub(super) fn scope_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.scope_menu?;
        let p = self.p;
        let s = self.status.as_ref()?;
        let width = (self.width - 24.).min(374.);
        let empty = !s.apps.iter().any(|a| a.enabled);
        let scope = s.scope;
        let menu = col()
            .id("scope-popup")
            .absolute()
            .left(at.x.min(px(self.width - width - 8.)).max(px(8.)))
            .top(at.y.min(px(self.height - 270.)).max(px(4.)))
            .w(px(width))
            .max_h(px(self.height - 16.) - at.y.min(px(self.height - 270.)))
            .overflow_y_scroll()
            .rounded(px(8.))
            .shadow_lg()
            .p(px(4.))
            .border_1()
            .border_color(p.edge)
            .bg(p.surface)
            .on_click(|_, _, cx| cx.stop_propagation())
            .children(
                [
                    (
                        Scope::Whitelist,
                        "scopeWhitelist",
                        if empty {
                            "noAppsAhead"
                        } else {
                            "scopeHintWhitelist"
                        },
                    ),
                    (Scope::All, "scopeAll", "scopeHint"),
                    (Scope::Split, "scopeSplit", "splitHint"),
                ]
                .into_iter()
                .map(|(choice, key, hint)| {
                    let ask = choice == Scope::Whitelist && empty && scope != choice;
                    let confirm = ask && self.scope_ask;
                    row()
                        .id(key)
                        .tab_index(0)
                        .focus_visible(move |s| s.bg(p.control_hover))
                        .rounded(px(5.))
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(8.))
                        .cursor_pointer()
                        .hover(move |d| d.bg(p.hover))
                        .child(
                            div()
                                .size(px(16.))
                                .when(scope == choice, |d| d.child(icon("check", 16., p.accent))),
                        )
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .when(confirm, |d| d.text_color(p.closed))
                                        .child(self.t(if confirm { "scopeLockAsk" } else { key })),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .line_height(px(16.))
                                        .text_color(if ask { p.closed } else { p.muted })
                                        .child(self.t(hint)),
                                ),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if ask && !confirm {
                                s.scope_ask = true;
                                cx.notify();
                                return;
                            }
                            s.scope_menu = None;
                            s.scope_ask = false;
                            if scope != choice {
                                s.act(Request::SetScope { scope: choice }, cx)
                            }
                            cx.notify()
                        }))
                }),
            );
        Some(
            div()
                .id("dismiss-scope")
                .absolute()
                .inset_0()
                .occlude()
                .on_click(cx.listener(|s, _, _, cx| {
                    s.scope_menu = None;
                    s.scope_ask = false;
                    cx.notify()
                }))
                .child(menu)
                .into_any_element(),
        )
    }
    pub(super) fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let (title, hint, tone, _) = self.describe();
        let mobile = self.width < 768.;
        let small = self.width <= 470.;
        let low = self.height <= 640.;
        let width = if mobile {
            self.width - if small { 16. } else { 24. }
        } else {
            (self.width - 40.) * 1.75 / 3.47
        };
        let (size, lh) = if width < 418. {
            (16., 22.)
        } else if width < 532. {
            (20., 26.)
        } else {
            (28., 34.)
        };
        let st = self.status.as_ref();
        let tunnel = st.map(|s| s.tunnel);
        let glyph = match tunnel {
            None => "warn",
            Some(Tunnel::Up) if st.is_some_and(blocks_all) => "lock",
            Some(Tunnel::Up) => "shield",
            Some(Tunnel::Connecting) => "ring",
            Some(Tunnel::Off) => "power",
            Some(Tunnel::Down) => "lock",
        };
        let down = tunnel == Some(Tunnel::Down);
        let scope = st.map_or(Scope::All, |s| s.scope);
        let label = self.t(match scope {
            Scope::Whitelist => "scopeWhitelist",
            Scope::All => "scopeAll",
            Scope::Split => "scopeSplit",
            Scope::None => "scope",
        });
        let code = self.exit_code();
        let country = st.and_then(|s| s.country.as_deref());
        let profile = st.and_then(|s| {
            s.profile
                .as_ref()
                .or_else(|| s.profiles.first().map(|p| &p.name))
        });
        let kind = st
            .and_then(|s| s.profiles.iter().find(|p| Some(&p.name) == profile))
            .map(|p| p.kind.clone())
            .filter(|s| !s.is_empty());
        let pending = st.is_some_and(|s| s.profile.is_none() && !s.profiles.is_empty());
        let (main, city) = country
            .map(|v| v.split_once(',').unwrap_or((v, "")))
            .unwrap_or_else(|| (profile.map_or("", String::as_str), ""));
        let exit = col()
            .id("exit")
            .min_w_0()
            .gap(px(2.))
            .tooltip(tip(if let Some(country) = country {
                country.to_string()
            } else {
                self.t(if pending {
                    "profileFirst"
                } else {
                    "exitUnknown"
                })
            }))
            .child(
                row()
                    .gap(px(8.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .when_some(code.as_deref().filter(|_| country.is_some()), |d, c| {
                        d.child(flag(c, 14.))
                    })
                    .child(
                        div()
                            .truncate()
                            .font_weight(if pending {
                                FontWeight::NORMAL
                            } else {
                                FontWeight::SEMIBOLD
                            })
                            .when(pending, |d| d.text_color(p.muted))
                            .child(if main.is_empty() {
                                self.t("noProfile")
                            } else {
                                main.to_owned()
                            }),
                    )
                    .when(!small && !city.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_color(p.muted)
                                .child(city.trim().to_owned()),
                        )
                    }),
            )
            .when(
                kind.is_some() || country.is_some() && profile.is_some(),
                |d| {
                    d.child(
                        row()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(p.muted)
                            .when_some(profile.filter(|_| country.is_some()), |d, name| {
                                d.child(div().truncate().child(self.tr("viaNode", &[name])))
                            })
                            .when_some(kind, |d, k| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .font_family("Geist Mono")
                                        .px(px(6.))
                                        .bg(p.control)
                                        .rounded(px(4.))
                                        .child(k),
                                )
                            }),
                    )
                },
            );
        let warning = down
            || tunnel == Some(Tunnel::Connecting)
            || st.is_none()
            || st.is_some_and(|s| {
                blocks_all(s) && (!s.profiles.is_empty() || s.tunnel == Tunnel::Up)
            });
        let hint_line = row()
            .gap(px(8.))
            .child(
                div()
                    .id("hint")
                    .min_w_0()
                    .flex_1()
                    .when(!warning, |d| d.truncate())
                    .when(warning, |d| d.text_size(px(12.)).line_height(px(16.)))
                    .text_color(if warning { p.ink } else { p.muted })
                    .tooltip(tip(hint.clone()))
                    .child(hint.clone()),
            )
            .when(down, |d| {
                d.child(
                    div()
                        .id("trouble")
                        .tab_index(0)
                        .focus_visible(|s| s.underline())
                        .flex_none()
                        .text_color(p.accent)
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .child(self.t("whatsWrong"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.trouble_session = s.trouble_session.wrapping_add(1);
                            let session = s.trouble_session;
                            s.trouble = Some(Default::default());
                            s.query(Request::SingboxLog, cx, move |s, r, cx| {
                                if s.trouble_session == session
                                    && let Some(t) = s.trouble.as_mut()
                                {
                                    t.lines = Some(match r {
                                        Some(Response::SingboxLog { mut lines }) => {
                                            lines.split_off(lines.len().saturating_sub(40))
                                        }
                                        _ => vec![],
                                    });
                                    cx.notify()
                                }
                            });
                            cx.notify()
                        })),
                )
            });
        let enabled = st.is_some() && self.busy == 0;
        let summary = col()
            .relative()
            .flex_none()
            .w(px(width))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(tone.opacity(0.09))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(relative(0.62))
                    .child(self.map(code.as_deref(), tone)),
            )
            .child(
                col()
                    .relative()
                    .flex_1()
                    .gap(px(if small { 4. } else { 6. }))
                    .px(px(if small { 12. } else { 16. }))
                    .py(px(if low { 8. } else { 10. }))
                    .child(
                        row()
                            .gap(px(12.))
                            .child(
                                row()
                                    .id("state-title")
                                    .min_w_0()
                                    .flex_1()
                                    .gap(px(10.))
                                    .tooltip(tip(format!("{title} · {hint}")))
                                    .child(icon(glyph, 22., tone))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_size(px(size))
                                            .line_height(px(lh))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if tunnel == Some(Tunnel::Off) {
                                                p.ink
                                            } else {
                                                tone
                                            })
                                            .child(title),
                                    ),
                            )
                            .child(self.switch(cx)),
                    )
                    .when(!low || warning, |d| d.child(hint_line))
                    .child(
                        row()
                            .id("scope-select")
                            .h(px(28.))
                            .flex_none()
                            .self_start()
                            .gap(px(6.))
                            .px(px(8.))
                            .rounded(px(6.))
                            .bg(p.control)
                            .font_weight(FontWeight::MEDIUM)
                            .tab_index(0)
                            .tab_stop(enabled)
                            .focus_visible(move |s| s.border_2().border_color(p.ink))
                            .when(self.scope_menu.is_none(), |d| {
                                d.tooltip(tip(format!("{} · {hint}", self.t("scope"))))
                            })
                            .child(div().size(px(6.)).rounded_full().bg(tone))
                            .child(label)
                            .child(icon("expand", 14., p.muted))
                            .when(!enabled, |d| d.opacity(0.4))
                            .when(enabled, |d| {
                                d.cursor_pointer()
                                    .hover(move |h| h.bg(p.control_hover))
                                    .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                                        let anchor = e.position();
                                        s.scope_menu = Some(point(
                                            px(if small { 20. } else { 28. }),
                                            anchor.y + px(18.),
                                        ));
                                        s.scope_ask = false;
                                        cx.notify()
                                    }))
                            }),
                    )
                    .child(div().mt_auto().child(exit)),
            );
        let (speed, latency) = self.metrics(mobile, low);
        let mut hero = div()
            .flex()
            .flex_none()
            .gap(px(if small { 6. } else { 8. }))
            .px(px(if small { 8. } else { 12. }))
            .pt(px(if small { 2. } else { 4. }))
            .pb(px(if small { 8. } else { 12. }))
            .border_b_1()
            .border_color(p.edge);
        if mobile {
            hero = hero.flex_col().child(summary).child(
                row()
                    .gap(px(10.))
                    .px(px(if small { 8. } else { 12. }))
                    .py(px(4.))
                    .bg(p.tile)
                    .rounded(px(12.))
                    .child(speed)
                    .child(latency),
            );
        } else {
            hero = hero.child(summary).child(speed).child(latency)
        }
        hero.relative().when(self.busy > 0, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(2.))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .h_full()
                            .w(relative(0.32))
                            .bg(tone)
                            .with_animation(
                                "command-progress",
                                Animation::new(Duration::from_millis(1150)).repeat(),
                                |bar, t| bar.left(relative(t * 1.32 - 0.32)),
                            ),
                    ),
            )
        })
    }
    fn metrics(&self, mobile: bool, low: bool) -> (Div, Div) {
        let p = self.p;
        let s = self.status.as_ref();
        let mono = "Geist Mono";
        let rates = &self.traffic.rates;
        let lat = &self.traffic.latency;
        let peak = rates.iter().flatten().copied().fold(1., f32::max);
        let ms = s.and_then(|s| s.latency_ms);
        let tone = |v: u32| {
            if v < 120 {
                p.open
            } else if v >= 300 {
                p.wait
            } else {
                p.ink
            }
        };
        let val = |v: Option<u32>| v.map_or_else(|| "—".to_string(), |v| v.to_string());
        let latency = row()
            .flex_none()
            .gap(px(4.))
            .items_baseline()
            .font_family(mono)
            .text_color(ms.map(tone).unwrap_or(p.ink))
            .child(
                div()
                    .text_size(px(if mobile { 13. } else { 28. }))
                    .line_height(px(if mobile { 18. } else { 34. }))
                    .font_weight(FontWeight::MEDIUM)
                    .child(val(ms)),
            )
            .when(ms.is_some(), |d| {
                d.child(div().text_size(px(13.)).text_color(p.muted).child("ms"))
            });
        let flow = row()
            .flex_none()
            .gap(px(if mobile { 8. } else { 16. }))
            .font_family(mono)
            .children([0usize, 1].into_iter().map(|i| {
                let text = rates
                    .last()
                    .map(|last| self.bytes(last[i] as u64))
                    .unwrap_or_default();
                let (n, unit) = text.split_once(' ').unwrap_or(("—", ""));
                let c = if i == 0 { p.open } else { p.accent };
                row()
                    .gap(px(4.))
                    .text_color(c)
                    .child(icon(if i == 0 { "down" } else { "up" }, 14., c))
                    .child(
                        row()
                            .gap(px(4.))
                            .items_baseline()
                            .child(
                                div()
                                    .text_size(px(if mobile { 13. } else { 20. }))
                                    .line_height(px(if mobile { 18. } else { 26. }))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(n.to_owned()),
                            )
                            .child(div().text_size(px(12.)).text_color(p.muted).child(
                                if unit.is_empty() {
                                    String::new()
                                } else {
                                    format!("{unit}{}", self.t("perSecond"))
                                },
                            )),
                    )
            }));
        let footer = || {
            row()
                .justify_between()
                .gap(px(8.))
                .text_color(p.faint)
                .text_size(px(12.))
                .line_height(px(16.))
                .flex_none()
        };
        let session = footer()
            .min_w_0()
            .overflow_hidden()
            .when(!mobile, |d| {
                d.child(div().truncate().child(self.t("sessionTotal")))
            })
            .child(
                row()
                    .id("totals")
                    .gap(px(10.))
                    .font_family(mono)
                    .text_color(p.muted)
                    .tooltip(tip(self.t("trafficHint")))
                    .children(["down", "up"].into_iter().map(|name| {
                        row()
                            .gap(px(2.))
                            .whitespace_nowrap()
                            .child(icon(name, 12., p.muted))
                            .child(
                                s.map(|s| self.bytes(if name == "down" { s.rx } else { s.tx }))
                                    .unwrap_or_else(|| "—".into()),
                            )
                    })),
            );
        if mobile {
            return (
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .overflow_hidden()
                    .child(flow)
                    .child(session),
                latency,
            );
        }
        let tile = |k: f32, key: &str, aside: String| {
            col()
                .w(px((self.width - 40.) * k / 3.47))
                .flex_none()
                .min_w_0()
                .overflow_hidden()
                .rounded(px(12.))
                .px(px(12.))
                .py(px(10.))
                .bg(p.tile)
                .when(!low, |d| {
                    d.child(
                        footer()
                            .mb(px(2.))
                            .child(div().text_color(p.muted).child(self.t(key)))
                            .child(div().truncate().child(aside)),
                    )
                })
        };
        let chart = || {
            div()
                .relative()
                .bg(p.well)
                .rounded(px(8.))
                .overflow_hidden()
                .flex_1()
                .min_h(px(28.))
                .my(px(6.))
                .children([1., 2.].into_iter().map(|i| {
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(relative(i / 3.))
                        .h(px(1.))
                        .bg(p.edge.opacity(0.7))
                }))
        };
        let span = if self.traffic.times.len() >= 2 {
            let times = &self.traffic.times;
            let sec = (times.last().unwrap().saturating_sub(times[0]) + 500) / 1000;
            self.tr("histSpan", &[&sec, &((sec + 30) / 60)])
        } else {
            String::new()
        };
        let speed = tile(1., "speed", span)
            .child(flow)
            .child(
                chart()
                    .id("speed-chart")
                    .tooltip(tip(self.tr(
                        "rateHint",
                        &[&format!(
                            "{}{}",
                            self.bytes(peak as u64),
                            self.t("perSecond")
                        )],
                    )))
                    .child(spark(rates, 0, peak, p.open))
                    .child(spark(rates, 1, peak, p.accent)),
            )
            .child(session);
        let max = lat.iter().max().copied();
        let min = lat.iter().min().copied();
        let bars = row()
            .absolute()
            .top(px(3.))
            .left(px(3.))
            .right(px(3.))
            .bottom_0()
            .items_end()
            .gap(px(1.))
            .children(lat.iter().map(|v| {
                div()
                    .flex_1()
                    .max_w(px(6.))
                    .min_w(px(1.))
                    .rounded(px(1.))
                    .bg(if (120..300).contains(v) {
                        p.muted
                    } else {
                        tone(*v)
                    })
                    .h(relative(
                        (*v as f32 / max.unwrap_or(1).max(1) as f32).max(0.14),
                    ))
            }));
        let rtt = tile(0.72, "latency", self.t("probeEvery"))
            .child(latency)
            .child(chart().child(bars))
            .child(
                footer().children([("minShort", min), ("maxShort", max)].into_iter().map(
                    |(k, v)| {
                        row()
                            .gap(px(4.))
                            .child(self.t(k))
                            .child(div().font_family(mono).text_color(p.muted).child(val(v)))
                    },
                )),
            );
        (speed, rtt)
    }
}

#[cfg(test)]
mod tests {
    use super::{Status, Traffic, Tunnel, format_bytes};
    #[test]
    fn diagnostic_scope_always_blocks_network_even_with_saved_apps() {
        let mut s: Status = serde_json::from_str(include_str!("../demo.json")).unwrap();
        s.scope = super::Scope::None;
        assert!(super::blocks_all(&s));
        s.scope = super::Scope::Whitelist;
        s.apps[0].enabled = true;
        assert!(!super::blocks_all(&s));
        s.apps.clear();
        assert!(super::blocks_all(&s));
        s.scope = super::Scope::Split;
        assert!(!super::blocks_all(&s));
    }
    #[test]
    fn rates_follow_service_timestamps_and_reset_per_session() {
        let mut traffic = Traffic::default();
        let mut s = Status {
            tunnel: Tunnel::Up,
            latency_ms: Some(22),
            ..Default::default()
        };
        for (at, rx, tx) in [
            (1000, 10, 20),
            (1000, 100, 100),
            (3500, 5010, 270),
            (4500, 5, 8),
            (4000, 0, 0),
            (5000, 10, 50),
        ] {
            s.traffic_at = at;
            s.rx = rx;
            s.tx = tx;
            traffic.observe(Some(&s));
        }
        assert_eq!(traffic.rates, [[2000., 100.], [0., 0.], [10., 50.]]);
        assert_eq!(traffic.latency, [22]);
        for i in 1..=50 {
            s.traffic_at = 5000 + i * 2000;
            traffic.observe(Some(&s))
        }
        assert_eq!(traffic.rates.len(), 40);
        assert_eq!(traffic.times[0], 27000);
        s.tunnel = Tunnel::Off;
        traffic.observe(Some(&s));
        assert!(traffic.rates.is_empty() && traffic.latency.is_empty() && traffic.prev.is_none());
        assert_eq!(format_bytes(1536), "1.5 KB");
    }
}
