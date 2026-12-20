use super::*;
use core_ipc::{Probe, ProfileInfo, Subscription};

#[derive(Default)]
pub(super) struct State {
    lock_ask: bool,
    groups: std::collections::BTreeMap<String, bool>,
}

const SEARCH_FROM: usize = 8;

pub(super) fn profile_label(name: &str, measured: Option<&str>) -> (Option<String>, String) {
    let own = name.chars().take(2).collect::<Vec<_>>();
    let own_code = (own.len() == 2 && own.iter().all(|c| ('🇦'..='🇿').contains(c))).then(|| {
        own.iter()
            .map(|c| (b'A' + (*c as u32 - '🇦' as u32) as u8) as char)
            .collect::<String>()
    });
    let measured =
        measured.filter(|code| code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic()));
    let strip = own_code
        .as_ref()
        .is_some_and(|own| measured.is_none_or(|m| m.eq_ignore_ascii_case(own)));
    let title = if strip { name[8..].trim_start() } else { name };
    (
        measured.map(str::to_uppercase).or(own_code),
        title.to_owned(),
    )
}

fn latency_color(ms: u32, p: Palette) -> Hsla {
    match ms {
        ..120 => p.open,
        300.. => p.wait,
        _ => p.muted,
    }
}

impl Shell {
    pub(super) fn flyout(&mut self, _win: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let (title, hint, tone, soft) = self.describe();
        let code = self.exit_code();
        let status = self.status.as_ref();
        let on = status.is_some_and(|s| s.tunnel != Tunnel::Off);
        let allowed = status.is_some_and(|s| on || s.profile.is_some() || !s.profiles.is_empty());
        let glyph = match status.map(|s| s.tunnel) {
            Some(Tunnel::Up) if status.is_some_and(status::blocks_all) => "lock",
            Some(Tunnel::Up) => "shield",
            Some(Tunnel::Connecting) => "ring",
            Some(Tunnel::Down) => "lock",
            Some(Tunnel::Off) => "power",
            None => "warn",
        };
        let mut exit = col().flex_1().min_w_0().text_size(px(14.));
        if let Some(country) = status.and_then(|s| s.country.as_deref()) {
            let (country, city) = country.split_once(',').unwrap_or((country, ""));
            exit = exit.child(
                row()
                    .gap(px(6.))
                    .min_w_0()
                    .when_some(code.as_deref(), |d, code| d.child(flag(code, 16.)))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(country.to_owned()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(p.muted)
                            .child(city.trim().to_owned()),
                    ),
            );
        } else {
            let name = status
                .and_then(|s| {
                    s.profile
                        .as_ref()
                        .or_else(|| s.profiles.first().map(|p| &p.name))
                })
                .cloned()
                .unwrap_or_else(|| self.t("noProfile"));
            exit = exit.child(
                div()
                    .id("fly-exit")
                    .tooltip(tip(self.t("exitUnknown")))
                    .truncate()
                    .text_color(p.muted)
                    .child(name),
            );
        }
        let latency = status
            .filter(|s| s.tunnel == Tunnel::Up)
            .and_then(|s| s.latency_ms);
        if let Some(s) = status.filter(|s| s.tunnel == Tunnel::Up) {
            let last = (s.traffic_at > 0)
                .then_some((s.rx_rate, s.tx_rate))
                .or_else(|| {
                    self.traffic
                        .rates
                        .last()
                        .map(|rates| (rates[0] as u64, rates[1] as u64))
                });
            let speed = |n: Option<u64>| {
                n.map(|n| format!("{}{}", self.bytes(n), self.t("perSecond")))
                    .unwrap_or_else(|| "—".into())
            };
            exit = exit.child(
                row()
                    .id("fly-speed")
                    .gap(px(12.))
                    .mt(px(2.))
                    .text_size(px(12.))
                    .font_family("Geist Mono")
                    .tooltip(tip(self.t("speed")))
                    .child(
                        row()
                            .id("fly-rx")
                            .gap(px(2.))
                            .tooltip(tip(self.t("received")))
                            .text_color(p.open)
                            .child(icon("down", 12., p.open))
                            .child(speed(last.map(|v| v.0))),
                    )
                    .child(
                        row()
                            .id("fly-tx")
                            .gap(px(2.))
                            .tooltip(tip(self.t("sent")))
                            .text_color(p.accent)
                            .child(icon("up", 12., p.accent))
                            .child(speed(last.map(|v| v.1))),
                    ),
            );
        }
        let exit = row()
            .relative()
            .gap(px(12.))
            .px(px(12.))
            .pt(px(6.))
            .pb(px(8.))
            .child(exit)
            .when_some(latency, |d, ms| {
                d.child(
                    row()
                        .id("fly-latency")
                        .flex_shrink_0()
                        .gap(px(4.))
                        .tooltip(tip(self.t("latency")))
                        .font_family("Geist Mono")
                        .child(
                            div()
                                .text_size(px(28.))
                                .line_height(px(28.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(latency_color(ms, p))
                                .child(ms.to_string()),
                        )
                        .child(div().text_size(px(14.)).text_color(p.muted).child("ms")),
                )
            });
        let card = col()
            .relative()
            .overflow_hidden()
            .rounded(px(8.))
            .flex_shrink_0()
            .bg(soft)
            .child(self.map(code.as_deref(), tone).absolute().inset_0())
            // Фон темы приглушает карту под заголовком и показателями.
            .child(div().absolute().inset_0().bg(p.bg.opacity(0.64)))
            .child(
                row()
                    .relative()
                    .items_start()
                    .gap(px(12.))
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(8.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                row()
                                    .gap(px(8.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(20.))
                                    .line_height(px(26.))
                                    .text_color(tone)
                                    .child(icon(glyph, 18., tone))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .line_clamp(2)
                                            .text_ellipsis()
                                            .child(title),
                                    ),
                            )
                            .child(
                                div()
                                    .pt(px(2.))
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(p.muted)
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .child(hint),
                            ),
                    )
                    .child(
                        div()
                            .when(!allowed, |d| d.opacity(0.45))
                            .child(self.switch(cx)),
                    ),
            )
            .child(div().h(px(64.)).flex_shrink_0())
            .child(exit)
            .when(self.busy > 0, |d| {
                d.child(div().h(px(2.)).w_full().bg(tone))
            });
        let count = status.map_or(0, |s| s.profiles.len());
        let search =
            (count > SEARCH_FROM).then(|| self.input("fly-search", self.t("searchProfiles"), cx));
        let query = if search.is_some() {
            self.value("fly-search", cx).trim().to_lowercase()
        } else {
            String::new()
        };
        let status = self.status.as_ref();
        let mut list = div()
            .id("fly-profiles")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(6.))
            .pb(px(4.));
        if count == 0 {
            list = list.child(
                div()
                    .py(px(16.))
                    .text_center()
                    .text_color(p.muted)
                    .child(self.t("offNoProfiles")),
            );
        }
        let mut index = 0;
        if let Some(s) = status {
            let by_name = s
                .profiles
                .iter()
                .map(|p| (p.name.as_str(), p))
                .collect::<std::collections::HashMap<_, _>>();
            let probes = s
                .probes
                .iter()
                .map(|p| (p.name.as_str(), p))
                .collect::<std::collections::HashMap<_, _>>();
            let fastest = s
                .probes
                .iter()
                .filter(|probe| by_name.contains_key(probe.name.as_str()))
                .filter_map(|probe| probe.latency_ms.map(|latency| (latency, &probe.name)))
                .min_by_key(|(latency, _)| *latency);
            if let Some((ms, name)) = fastest {
                let target = name.clone();
                list = list.child(
                    row()
                        .id("fly-fastest")
                        .w_full()
                        .h(px(36.))
                        .gap(px(10.))
                        .px(px(10.))
                        .rounded(px(4.))
                        .tooltip(tip(self.t("fastestHint")))
                        .when(
                            self.busy == 0 && !(on && s.profile.as_ref() == Some(name)),
                            |d| {
                                d.cursor_pointer()
                                    .hover(|d| d.bg(p.hover))
                                    .on_click(cx.listener(move |me, _, _, cx| {
                                        me.act(
                                            Request::On {
                                                profile: target.clone(),
                                            },
                                            cx,
                                        )
                                    }))
                            },
                        )
                        .child(
                            row()
                                .w(px(20.))
                                .justify_center()
                                .child(icon("bolt", 14., p.accent)),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(p.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.t("fastestNode")),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_right()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .font_family("Geist Mono")
                                .text_size(px(12.))
                                .text_color(latency_color(ms, p))
                                .child(self.latency(ms)),
                        ),
                );
            }
            let subscriptions = s
                .subscriptions
                .iter()
                .flat_map(|sub| sub.nodes.iter())
                .collect::<std::collections::HashSet<_>>();
            let own = s
                .profiles
                .iter()
                .filter(|p| !subscriptions.contains(&p.name))
                .collect::<Vec<_>>();
            let groups = std::iter::once((None, own))
                .chain(s.subscriptions.iter().map(|sub| {
                    (
                        Some(sub),
                        sub.nodes
                            .iter()
                            .filter_map(|name| by_name.get(name.as_str()).copied())
                            .collect::<Vec<_>>(),
                    )
                }))
                .collect::<Vec<(Option<&Subscription>, Vec<&ProfileInfo>)>>();
            let holder = s.profile.as_ref().and_then(|name| {
                groups
                    .iter()
                    .position(|(_, all)| all.iter().any(|p| &p.name == name))
            });
            let mut first_match = true;
            for (group_index, (sub, all)) in groups.into_iter().enumerate() {
                let mut matching = all
                    .iter()
                    .copied()
                    .filter(|p| {
                        query.is_empty()
                            || [
                                p.name.as_str(),
                                p.server.as_str(),
                                p.kind.as_str(),
                                probes
                                    .get(p.name.as_str())
                                    .and_then(|p| p.country.as_deref())
                                    .unwrap_or_default(),
                            ]
                            .iter()
                            .any(|text| text.to_lowercase().contains(&query))
                    })
                    .collect::<Vec<_>>();
                if matching.is_empty() {
                    continue;
                }
                let fallback = holder.map_or(first_match, |holder| holder == group_index);
                first_match = false;
                matching.sort_by_key(|p| !p.favorite);
                if !s.subscriptions.is_empty() {
                    let key = sub.map_or("", |s| &s.url).to_owned();
                    let open = !query.is_empty()
                        || self.flyout.groups.get(&key).copied().unwrap_or(fallback);
                    let name = sub
                        .map(|sub| {
                            if sub.name.is_empty() {
                                sub.url.trim_start_matches("https://").to_owned()
                            } else {
                                sub.name.clone()
                            }
                        })
                        .unwrap_or_else(|| self.t("ownProfiles"));
                    let alive = all
                        .iter()
                        .filter(|p| {
                            probes
                                .get(p.name.as_str())
                                .is_some_and(|p| p.latency_ms.is_some())
                        })
                        .count();
                    let expired = sub.and_then(|s| s.quota.as_ref()).is_some_and(|q| {
                        q.expire > 0 && q.expire < chrono::Utc::now().timestamp() as u64
                    });
                    list = list.child(
                        row()
                            .id(("fly-group", group_index))
                            .gap(px(8.))
                            .px(px(10.))
                            .w_full()
                            .h(px(32.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|d| d.bg(p.hover))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::settings::settings_chevron(open, p.muted))
                            .child(div().flex_1().min_w_0().truncate().child(name))
                            .when(expired, |d| {
                                d.child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(p.fault)
                                        .child(self.t("expiredShort")),
                                )
                            })
                            .child(
                                div()
                                    .id(("fly-alive", group_index))
                                    .tooltip(tip(self.tr("groupAlive", &[&alive, &all.len()])))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::NORMAL)
                                    .font_family("Geist Mono")
                                    .text_color(p.muted)
                                    .child(format!("{alive}/{}", all.len())),
                            )
                            .on_click(cx.listener(move |me, _, _, cx| {
                                me.flyout.groups.insert(key.clone(), !open);
                                cx.notify();
                            })),
                    );
                    if !open {
                        continue;
                    }
                }
                for profile in matching {
                    list = list.child(self.fly_profile_row(
                        index,
                        profile,
                        probes.get(profile.name.as_str()).copied(),
                        tone,
                        cx,
                    ));
                    index += 1;
                }
            }
        }
        col()
            .flex_1()
            .size_full()
            .min_h_0()
            .text_size(px(14.))
            .child(card)
            .child(self.fly_scope(cx))
            .when_some(self.error.clone(), |d, message| {
                d.child(
                    row()
                        .items_start()
                        .gap(px(8.))
                        .pl(px(12.))
                        .pr(px(4.))
                        .py(px(6.))
                        .bg(p.fault_soft)
                        .border_b_1()
                        .border_color(p.edge)
                        .child(
                            self.selectable_block("flyout-error", message, None, cx)
                                .flex_1()
                                .min_w_0()
                                .py(px(4.))
                                .max_h(px(48.))
                                .overflow_hidden()
                                .text_size(px(12.))
                                .text_color(p.fault)
                                .line_clamp(3),
                        )
                        .child(
                            self.ib("fly-dismiss", "close", self.t("hideMessage"))
                                .on_click(cx.listener(|me, _, _, cx| {
                                    me.error = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                row()
                    .h(px(28.))
                    .flex_shrink_0()
                    .items_end()
                    .justify_between()
                    .px(px(12.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.t("profiles")),
                    )
                    .when(count > 0, |d| d.child(count.to_string())),
            )
            .when_some(search, |d, input| {
                d.child(div().px(px(6.)).pb(px(4.)).child(input))
            })
            .child(list)
            .child(
                row()
                    .h(px(40.))
                    .flex_shrink_0()
                    .px(px(4.))
                    .gap(px(4.))
                    .border_t_1()
                    .border_color(p.edge)
                    .child(
                        self.btn("fly-open", "", false)
                            .flex_1()
                            .justify_start()
                            .border_0()
                            .bg(transparent_black())
                            .child(icon("launch", 16., p.muted))
                            .child(self.t("openApp"))
                            .on_click(cx.listener(|me, _, win, cx| me.open_main(false, win, cx))),
                    )
                    .child(
                        self.ib("fly-settings", "sliders", self.t("settings"))
                            .on_click(cx.listener(|me, _, win, cx| me.open_main(true, win, cx))),
                    ),
            )
    }
    fn fly_profile_row(
        &self,
        i: usize,
        profile: &ProfileInfo,
        probe: Option<&Probe>,
        tone: Hsla,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = self.p;
        let status = self.status.as_ref();
        let on = status.is_some_and(|s| s.tunnel != Tunnel::Off);
        let (code, name) = profile_label(&profile.name, probe.and_then(|p| p.code.as_deref()));
        let active = status.and_then(|s| s.profile.as_deref()) == Some(profile.name.as_str());
        let live = active && on;
        let target = profile.name.clone();
        row()
            .id(("fly-profile", i))
            .relative()
            .w_full()
            .h(px(36.))
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(4.))
            .tooltip(tip(profile.server.clone()))
            .when(active, |d| {
                d.bg(p.hover).child(
                    div()
                        .absolute()
                        .left_0()
                        .w(px(3.))
                        .h(px(20.))
                        .rounded_full()
                        .bg(if live { tone } else { p.accent }),
                )
            })
            .when(!live && self.busy == 0, |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(p.hover))
                    .on_click(cx.listener(move |me, _, _, cx| {
                        me.act(
                            Request::On {
                                profile: target.clone(),
                            },
                            cx,
                        )
                    }))
            })
            .child(
                row()
                    .w(px(20.))
                    .justify_center()
                    .flex_shrink_0()
                    .child(match code {
                        Some(code) => flag(&code, 16.),
                        None => icon("server", 14., p.faint),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(name),
            )
            .when(profile.plain, |d| {
                d.child(
                    div()
                        .id(("fly-plain", i))
                        .tooltip(tip(self.t("plainHint")))
                        .child(icon("lockOpen", 14., p.wait)),
                )
            })
            .when(profile.favorite, |d| d.child(icon("star", 12., p.accent)))
            .map(|d| {
                if let Some(ms) = probe.and_then(|p| p.latency_ms) {
                    d.child(
                        div()
                            .w(px(56.))
                            .text_right()
                            .font_family("Geist Mono")
                            .text_size(px(12.))
                            .text_color(latency_color(ms, p))
                            .child(self.latency(ms)),
                    )
                } else if let Some(brief) = probe.and_then(|p| p.brief.as_ref()) {
                    d.child(
                        div()
                            .max_w(px(80.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(p.fault)
                            .child(brief.clone()),
                    )
                } else {
                    d
                }
            })
    }

    fn fly_scope(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let current = self.status.as_ref().map_or(Scope::All, |s| s.scope);
        let empty = self
            .status
            .as_ref()
            .is_none_or(|s| !s.apps.iter().any(|a| a.enabled));
        let disabled = self.status.is_none() || self.busy > 0;
        let tabs = [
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
        ];
        col()
            .px(px(8.))
            .pt(px(8.))
            .gap(px(6.))
            .flex_shrink_0()
            .child(
                row()
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(px(5.))
                    .when(disabled, |d| d.opacity(0.45))
                    .children(tabs.map(|(scope, label, hint)| {
                        self.btn(label, self.t(label), false)
                            .flex_auto()
                            .h(px(26.))
                            .border_0()
                            .bg(if current == scope {
                                p.control_hover
                            } else {
                                transparent_black()
                            })
                            .tooltip(tip(self.t(hint)))
                            .when(!disabled, |d| {
                                d.on_click(cx.listener(move |me, _, _, cx| {
                                    if scope == current {
                                        return;
                                    }
                                    me.flyout.lock_ask = scope == Scope::Whitelist && empty;
                                    if !me.flyout.lock_ask {
                                        me.act(Request::SetScope { scope }, cx);
                                    }
                                    cx.notify();
                                }))
                            })
                    })),
            )
            .when(self.flyout.lock_ask && current != Scope::Whitelist, |d| {
                d.child(
                    row()
                        .gap(px(8.))
                        .rounded(px(4.))
                        .bg(p.closed_soft)
                        .pl(px(10.))
                        .pr(px(4.))
                        .py(px(4.))
                        .text_size(px(12.))
                        .child(div().min_w_0().flex_1().child(self.t("scopeLockAsk")))
                        .child(
                            self.btn("fly-confirm-lock", self.t("scopeWhitelist"), false)
                                .border_0()
                                .bg(transparent_black())
                                .on_click(cx.listener(|me, _, _, cx| {
                                    me.flyout.lock_ask = false;
                                    me.act(
                                        Request::SetScope {
                                            scope: Scope::Whitelist,
                                        },
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            self.btn("fly-cancel-lock", self.t("cancel"), false)
                                .border_0()
                                .bg(transparent_black())
                                .on_click(cx.listener(|me, _, _, cx| {
                                    me.flyout.lock_ask = false;
                                    cx.notify();
                                })),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::profile_label;

    #[test]
    fn measured_flag_takes_precedence_without_hiding_disagreement() {
        assert_eq!(
            profile_label("🇳🇱 Amsterdam", Some("nl")),
            (Some("NL".into()), "Amsterdam".into())
        );
        assert_eq!(
            profile_label("🇳🇱 Amsterdam", Some("DE")),
            (Some("DE".into()), "🇳🇱 Amsterdam".into())
        );
        assert_eq!(
            profile_label("🇳🇱 Amsterdam", Some("?")),
            (Some("NL".into()), "Amsterdam".into())
        );
        assert_eq!(
            profile_label("🇳 Amsterdam", None),
            (None, "🇳 Amsterdam".into())
        );
    }
}
