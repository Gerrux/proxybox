//! First run follows the service, including changes made outside the window.
use super::*;

fn progress(status: &Status) -> [bool; 3] {
    [
        !status.profiles.is_empty(),
        matches!(status.scope, Scope::All | Scope::Split) || status.apps.iter().any(|a| a.enabled),
        status.tunnel == Tunnel::Up,
    ]
}

impl Shell {
    pub(super) fn welcome_observe(&mut self, status: Option<&Status>) {
        if status.is_some_and(|s| progress(s).into_iter().all(|done| done))
            && self.pref("pg.welcome").as_deref() != Some("1")
        {
            self.save("pg.welcome", "1");
        }
    }

    pub(super) fn welcome(&mut self, _win: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(status) = self.status.as_ref() else {
            return div();
        };
        if self.pref("pg.welcome").as_deref() == Some("1") {
            return div();
        }
        let done = progress(status);
        let Some(next) = done.iter().position(|v| !v) else {
            return div();
        };
        if status.tunnel == Tunnel::Connecting && done[0] && done[1] {
            return div();
        }
        let whole = matches!(status.scope, Scope::All | Scope::Split);
        let p = self.p;
        let compact = self.width <= 470. || self.height <= 600.;
        let mut steps = col().gap(px(if compact { 6. } else { 10. }));
        for (i, complete) in done.into_iter().enumerate() {
            let step = format!("welcomeStep{}", i + 1);
            let hint = if whole && i == 1 {
                "welcomeStep2All".into()
            } else {
                format!("{step}Hint")
            };
            let marker = row()
                .justify_center()
                .mt(px(1.))
                .size(px(20.))
                .flex_shrink_0()
                .rounded_full()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .when(complete, |d| d.bg(p.open).text_color(p.bg).child("✓"))
                .when(!complete, |d| {
                    d.border_1()
                        .border_color(p.edge)
                        .text_color(p.muted)
                        .child((i + 1).to_string())
                });
            steps = steps.child(
                row()
                    .items_start()
                    .gap(px(if compact { 8. } else { 12. }))
                    .child(marker)
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_color(if complete { p.muted } else { p.ink })
                                    .child(self.t(&step)),
                            )
                            .when(next == i || whole && i == 1 && !compact, |d| {
                                d.child(
                                    div()
                                        .text_size(px(12.))
                                        .line_height(px(16.))
                                        .text_color(p.muted)
                                        .child(self.t(&hint)),
                                )
                            }),
                    ),
            );
        }
        let dismiss = self
            .btn("dismiss-welcome", self.t("welcomeHide"), false)
            .bg(transparent_black())
            .border_0()
            .on_click(cx.listener(|me, _, _, cx| {
                me.save("pg.welcome", "1");
                cx.notify();
            }));
        let intro = div().text_color(p.muted).child(self.t("welcomeIntro"));
        let body = col()
            .p(px(if compact { 8. } else { 12. }))
            .gap(px(if compact { 8. } else { 12. }))
            .text_size(px(13.))
            .line_height(px(18.));
        col()
            .flex_shrink_0()
            .min_w_0()
            .border_b_1()
            .border_color(p.edge)
            .child(self.panel(self.t("welcomeTitle"), dismiss))
            .map(|card| {
                if compact {
                    card.child(
                        body.id("welcome-scroll")
                            .max_h(px(self.height * 0.23))
                            .overflow_y_scroll()
                            .child(steps.flex_shrink_0())
                            .when(whole && next != 1, |d| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(12.))
                                        .line_height(px(16.))
                                        .text_color(p.muted)
                                        .child(self.t("welcomeStep2All")),
                                )
                            })
                            .child(intro.flex_shrink_0()),
                    )
                } else {
                    card.child(body.child(intro).child(steps))
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Scope, Status, progress};

    #[test]
    fn whole_machine_scopes_skip_the_whitelist_step() {
        let mut status: Status = serde_json::from_value(serde_json::json!({
            "tunnel": "off", "profile": null, "latency_ms": null, "rx": 0, "tx": 0,
            "apps": [], "profiles": [], "scope": "whitelist"
        }))
        .unwrap();
        assert_eq!(progress(&status), [false, false, false]);
        status.scope = Scope::All;
        assert_eq!(progress(&status), [false, true, false]);
        status.scope = Scope::Split;
        assert_eq!(progress(&status), [false, true, false]);
    }
}
