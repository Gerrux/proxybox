//! Подсказки о сетевых настройках пользователя, доступные даже без службы.
use super::*;
use core_adapters::{SystemProxy, VpnAdapter};
use network_controls::ChangeError;

#[derive(Default)]
pub(super) struct Warnings {
    proxy: Option<SystemProxy>,
    adapters: Vec<VpnAdapter>,
    checking: bool,
    pending: Option<Change>,
}

impl Warnings {
    pub(super) fn demo() -> Self {
        Self {
            proxy: Some(SystemProxy {
                address: Some("127.0.0.1:2080".into()),
            }),
            adapters: vec![
                VpnAdapter {
                    name: "Radmin VPN".into(),
                    description: "Famatech Radmin VPN Ethernet Adapter".into(),
                    disable_id: Some("22222222-3333-4444-5555-666666666666".into()),
                },
                VpnAdapter {
                    name: "wg-office".into(),
                    description: "WireGuard Tunnel".into(),
                    disable_id: Some("aaaa1111-bbbb-2222-cccc-123456789abc".into()),
                },
            ],
            ..Default::default()
        }
    }

    fn scan() -> Self {
        Self {
            proxy: core_adapters::system_proxy(),
            adapters: core_adapters::windows_vpn_adapters(core_tunnel_settings::TUN_NAME),
            ..Default::default()
        }
    }
}

#[derive(Clone)]
enum Change {
    Proxy(SystemProxy),
    Adapter(VpnAdapter),
}

impl Change {
    fn disable(&self) -> Result<(), ChangeError> {
        match self {
            Self::Proxy(proxy) => network_controls::disable_proxy(proxy),
            Self::Adapter(adapter) => network_controls::disable_adapter(adapter),
        }
    }

    fn still_detected(&self, warnings: &Warnings) -> bool {
        match self {
            Self::Proxy(original) => warnings.proxy.as_ref() == Some(original),
            Self::Adapter(adapter) => warnings
                .adapters
                .iter()
                .any(|a| a.disable_id == adapter.disable_id),
        }
    }
}

impl Shell {
    pub(super) fn check_network(&mut self, cx: &mut Context<Self>) {
        if self.network.checking || self.network.pending.is_some() || self.demo {
            return;
        }
        self.update_network(None, cx);
    }

    fn update_network(&mut self, change: Option<Change>, cx: &mut Context<Self>) {
        self.network.checking = true;
        cx.notify();
        let task = cx.background_spawn(async move {
            let outcome = change.as_ref().map_or(Ok(()), Change::disable);
            let warnings = Warnings::scan();
            let outcome = outcome.and_then(|()| {
                if change.is_some_and(|change| change.still_detected(&warnings)) {
                    Err(ChangeError::StillEnabled)
                } else {
                    Ok(())
                }
            });
            (warnings, outcome)
        });
        cx.spawn(async move |this, cx| {
            let (warnings, outcome) = task.await;
            let _ = this.update(cx, |s, cx| {
                s.network = warnings;
                s.error = match outcome {
                    Ok(()) | Err(ChangeError::Cancelled) => s.error.take(),
                    Err(ChangeError::Changed) => Some(s.t("networkTargetChanged")),
                    Err(ChangeError::Managed) => Some(s.t("networkManagedProxy")),
                    Err(ChangeError::StillEnabled) => Some(s.t("networkStillEnabled")),
                    Err(ChangeError::Windows(err)) => Some(s.tr("networkChangeError", &[&err])),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm_network_change(&mut self, cx: &mut Context<Self>) {
        let Some(change) = self.network.pending.take() else {
            return;
        };
        if self.demo {
            match change {
                Change::Proxy(_) => self.network.proxy = None,
                Change::Adapter(adapter) => self
                    .network
                    .adapters
                    .retain(|a| a.disable_id != adapter.disable_id),
            }
            cx.notify();
        } else {
            self.update_network(Some(change), cx);
        }
    }

    fn network_change_button(
        &self,
        cx: &mut Context<Self>,
        id: impl Into<SharedString>,
        label: &str,
        change: Change,
    ) -> Stateful<Div> {
        self.btn(id, self.t(label), false)
            .h(px(26.))
            .px(px(8.))
            .text_size(px(12.))
            .on_click(cx.listener(move |s, _, _, cx| {
                if !s.network.checking {
                    s.network.pending = Some(change.clone());
                    cx.notify();
                }
            }))
    }

    pub(super) fn cancel_network_change(&mut self, cx: &mut Context<Self>) -> bool {
        let cancelled = self.network.pending.take().is_some();
        if cancelled {
            cx.notify();
        }
        cancelled
    }

    fn network_confirmation(&self, change: &Change, cx: &mut Context<Self>) -> Div {
        let (title, hint) = match change {
            Change::Proxy(proxy) => {
                let name = proxy
                    .address
                    .clone()
                    .unwrap_or_else(|| self.t("networkProxy"));
                (
                    self.tr("networkConfirmProxy", &[&name]),
                    self.t("networkConfirmProxyHint"),
                )
            }
            Change::Adapter(adapter) => (
                self.tr("networkConfirmAdapter", &[&adapter.name]),
                self.t("networkConfirmAdapterHint"),
            ),
        };
        col()
            .gap(px(5.))
            .py(px(8.))
            .border_t_1()
            .border_color(self.p.edge)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().text_color(self.p.muted).child(hint))
            .child(
                row()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        self.btn("cancel-network-change", self.t("cancel"), false)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.cancel_network_change(cx);
                            })),
                    )
                    .child(
                        self.btn("confirm-network-change", self.t("networkDisable"), true)
                            .on_click(cx.listener(|s, _, _, cx| s.confirm_network_change(cx))),
                    ),
            )
    }

    fn network_row(&self, title: String, note: Option<String>) -> Div {
        row()
            .min_h(px(41.))
            .gap(px(10.))
            .py(px(4.))
            .border_t_1()
            .border_color(self.p.edge)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .children(note.map(|text| {
                        div()
                            .text_color(self.p.muted)
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .child(text)
                    })),
            )
    }

    fn network_settings_button(
        &self,
        cx: &mut Context<Self>,
        id: impl Into<SharedString>,
        label: &'static str,
    ) -> Stateful<Div> {
        self.btn(id, self.t(label), false)
            .h(px(26.))
            .px(px(8.))
            .text_size(px(12.))
            .on_click(cx.listener(move |s, _, _, cx| {
                if s.demo {
                    return;
                }
                if let Err(error) = quiet("control.exe").arg("ncpa.cpl").spawn() {
                    s.error = Some(s.tr("networkOpenError", &[&error]));
                    cx.notify();
                }
            }))
    }

    pub(super) fn network_warning(&self, cx: &mut Context<Self>) -> Option<Div> {
        let warnings = &self.network;
        if warnings.proxy.is_none() && warnings.adapters.is_empty() {
            return None;
        }
        let p = self.p;
        let mut details = col()
            .id("network-warning-details")
            .max_h(px(148.))
            .overflow_y_scroll()
            .text_size(px(12.))
            .line_height(px(16.));
        if let Some(change) = &warnings.pending {
            details = details.child(self.network_confirmation(change, cx));
        } else {
            if let Some(proxy) = &warnings.proxy {
                let note = proxy.address.as_ref().map(|address| {
                    if proxy.uses_throne_default() {
                        format!("{address} ({})", self.t("networkThroneHint"))
                    } else {
                        address.clone()
                    }
                });
                details = details.child(self.network_row(self.t("networkProxy"), note).when(
                    !warnings.checking,
                    |row| {
                        row.child(self.network_change_button(
                            cx,
                            "disable-network-proxy",
                            "networkDisable",
                            Change::Proxy(proxy.clone()),
                        ))
                    },
                ));
            }
            for (idx, adapter) in warnings.adapters.iter().enumerate() {
                let shows_driver = !adapter
                    .description
                    .to_lowercase()
                    .contains(&adapter.name.to_lowercase());
                let note = shows_driver.then(|| adapter.description.clone());
                let mut line = self.network_row(adapter.name.clone(), note);
                if !warnings.checking {
                    line = if adapter.disable_id.is_some() {
                        line.child(self.network_change_button(
                            cx,
                            format!("disable-network-adapter-{idx}"),
                            "networkDisable",
                            Change::Adapter(adapter.clone()),
                        ))
                    } else {
                        line.child(self.network_settings_button(
                            cx,
                            format!("open-network-connections-{idx}"),
                            "networkOpenAdapters",
                        ))
                    };
                }
                details = details.child(line);
            }
        }
        let mut header = row()
            .min_h(px(32.))
            .gap(px(8.))
            .child(icon("warn", 16., p.wait))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.t("networkWarning")),
            );
        if warnings.checking {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(p.muted)
                    .child(self.t("networkChecking")),
            );
        } else if warnings.pending.is_none() {
            header = header
                .child(
                    self.ib("recheck-network", "refresh", self.t("networkRecheck"))
                        .on_click(cx.listener(|s, _, _, cx| s.check_network(cx))),
                )
                .child(
                    self.ib("dismiss-network-warning", "close", self.t("hideMessage"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.network = Warnings::default();
                            cx.notify()
                        })),
                );
        }
        Some(
            col()
                .flex_none()
                .bg(p.surface)
                .border_b_1()
                .border_color(p.edge)
                .px(px(16.))
                .pt(px(2.))
                .pb(px(4.))
                .child(header)
                .child(details),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::{Lang, translate};

    #[test]
    fn startup_warning_translates_in_every_language() {
        for lang in [Lang::Ru, Lang::En, Lang::Fa, Lang::Zh, Lang::Tr, Lang::Id] {
            for key in [
                "networkWarning",
                "networkProxy",
                "networkThroneHint",
                "networkRecheck",
                "networkChecking",
                "networkOpenAdapters",
                "networkDisable",
                "networkTargetChanged",
                "networkManagedProxy",
                "networkStillEnabled",
                "networkConfirmProxyHint",
                "networkConfirmAdapterHint",
            ] {
                assert_ne!(translate(lang, key, &[]), key);
            }
            for key in [
                "networkOpenError",
                "networkChangeError",
                "networkConfirmProxy",
                "networkConfirmAdapter",
            ] {
                assert!(translate(lang, key, &[&"Radmin VPN"]).contains("Radmin VPN"));
            }
        }
    }
}
