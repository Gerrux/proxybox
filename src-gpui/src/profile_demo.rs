use super::*;
use core_ipc::{ProfileInfo, Subscription};

pub(in crate::demo) fn install(status: &mut Status) {
    status.subscriptions.push(Subscription {
        url: "https://second-panel.example.invalid/list".into(),
        name: "Audit panel".into(),
        nodes: vec!["Audit node".into()],
        quota: None,
    });
    status.profiles.push(ProfileInfo {
        name: "Audit node".into(),
        kind: "socks".into(),
        server: "audit-node.example.invalid:1080".into(),
        ..ProfileInfo::default()
    });
    for (name, server) in [
        ("Amsterdam · Reality", "192.0.2.1:443"),
        ("Tokyo", "192.0.2.2:443"),
    ] {
        if let Some(profile) = status.profiles.iter_mut().find(|p| p.name == name) {
            profile.server = server.into();
            profile.auto_candidate = true;
        }
    }
}

pub(in crate::demo) fn request(status: &mut Status, request: &Request) -> Option<Response> {
    let node_link = |profile: &ProfileInfo| {
        if profile.kind == "urltest" {
            return None;
        }
        let address = if profile.server.contains(':') {
            profile.server.as_str()
        } else {
            "demo-node.example.invalid:1080"
        };
        let mut link = url::Url::parse(&format!("socks5://{address}")).ok()?;
        link.set_fragment(Some(&profile.name));
        Some(link.to_string())
    };
    let imported = |added, kept| Response::Imported {
        added,
        kept,
        gone: 0,
        skipped: Vec::new(),
        skipped_total: 0,
    };
    match request {
        Request::ProfileNode { name } => {
            let item = status.profiles.iter().find(|p| &p.name == name)?;
            Some(Response::ProfileNode {
                json: String::new(),
                link: node_link(item).unwrap_or_default(),
            })
        }
        Request::ExportLinks { names } => {
            let links = names
                .iter()
                .filter_map(|name| {
                    status
                        .profiles
                        .iter()
                        .find(|p| &p.name == name)
                        .and_then(node_link)
                })
                .collect::<Vec<_>>();
            Some(Response::Links {
                skipped: names.len().saturating_sub(links.len()),
                links,
            })
        }
        Request::Preview { .. } => Some(imported(1, 0)),
        Request::CreateAutoProfile { name, profiles } => {
            if status.profiles.iter().any(|profile| &profile.name == name) {
                return Some(Response::Error { message: core_ipc::tf!("профиль «{}» уже есть", name) });
            }
            let selected = profiles.iter().collect::<std::collections::HashSet<_>>();
            if name.is_empty()
                || selected.len() != profiles.len()
                || selected.len() < 2
                || selected.iter().any(|name| !status.profiles.iter().any(|p| p.auto_candidate && &p.name == *name))
            {
                return Some(Response::Error { message: core_ipc::t("выберите минимум два разных профиля для автоподбора") });
            }
            status.profiles.push(ProfileInfo {
                name: name.clone(),
                kind: "urltest".into(),
                server: profiles.join(", "),
                ..ProfileInfo::default()
            });
            Some(Response::Done)
        }
        Request::AddProfile { link } => {
            if status.subscriptions.iter().any(|sub| &sub.url == link) {
                status.refreshed_at = Some(chrono::Utc::now().timestamp().max(0) as u64);
                return Some(imported(0, 1));
            }
            let url = url::Url::parse(link.trim()).ok()?;
            let subscription = matches!(url.scheme(), "http" | "https");
            let name = url
                .fragment()
                .map(|name| {
                    percent_encoding::percent_decode_str(name)
                        .decode_utf8_lossy()
                        .to_string()
                })
                .unwrap_or_else(|| {
                    if subscription {
                        "Imported audit subscription".into()
                    } else {
                        "Imported audit node".into()
                    }
                });
            if status.profiles.iter().any(|p| p.name == name) {
                return Some(imported(0, 1));
            }
            status.profiles.push(ProfileInfo {
                name: name.clone(),
                kind: "socks".into(),
                server: "imported.example.invalid:1080".into(),
                ..ProfileInfo::default()
            });
            if subscription {
                status.subscriptions.push(Subscription {
                    url: link.clone(),
                    name: "Imported audit panel".into(),
                    nodes: vec![name],
                    quota: None,
                });
            }
            Some(imported(1, 0))
        }
        Request::EditSubscription { url, new_url, name } => {
            let sub = status
                .subscriptions
                .iter_mut()
                .find(|sub| &sub.url == url)?;
            sub.url = new_url.clone();
            sub.name = name.clone();
            Some(Response::Done)
        }
        Request::EditProfile { name, rename, node } => {
            let item = status.profiles.iter_mut().find(|p| &p.name == name)?;
            item.name = rename.clone();
            if let Ok(url) = url::Url::parse(node)
                && let (Some(host), Some(port)) = (url.host_str(), url.port())
            {
                item.server = format!("{host}:{port}");
            }
            if status.profile.as_ref() == Some(name) {
                status.profile = Some(rename.clone());
            }
            for probe in &mut status.probes {
                if &probe.name == name {
                    probe.name = rename.clone();
                }
            }
            Some(Response::Done)
        }
        Request::RemoveProfiles { names } => {
            remove_profiles(status, names);
            Some(Response::Done)
        }
        Request::RemoveProfile { name } => {
            remove_profiles(status, std::slice::from_ref(name));
            Some(Response::Done)
        }
        Request::RemoveSubscription { url } => {
            let at = status
                .subscriptions
                .iter()
                .position(|sub| &sub.url == url)?;
            let nodes = status.subscriptions.remove(at).nodes;
            remove_profiles(status, &nodes);
            Some(Response::Done)
        }
        Request::SetOrder {
            profiles,
            subscriptions,
        } => {
            let rank = |order: &[String], name: &str| {
                order
                    .iter()
                    .position(|value| value == name)
                    .unwrap_or(usize::MAX)
            };
            status.profiles.sort_by_key(|p| rank(profiles, &p.name));
            status
                .subscriptions
                .sort_by_key(|s| rank(subscriptions, &s.url));
            for sub in &mut status.subscriptions {
                sub.nodes.sort_by_key(|name| rank(profiles, name));
            }
            Some(Response::Done)
        }
        Request::TestProfiles { only } => {
            for probe in &mut status.probes {
                if only
                    .as_ref()
                    .is_none_or(|names| names.contains(&probe.name))
                {
                    probe.at = chrono::Utc::now().timestamp().max(0) as u64;
                }
            }
            Some(Response::Done)
        }
        _ => None,
    }
}

fn remove_profiles(status: &mut Status, names: &[String]) {
    status.profiles.retain(|p| !names.contains(&p.name));
    status.probes.retain(|p| !names.contains(&p.name));
    for sub in &mut status.subscriptions {
        sub.nodes.retain(|name| !names.contains(name));
    }
    if status.profile.as_ref().is_some_and(|p| names.contains(p)) {
        status.profile = None;
        status.tunnel = Tunnel::Off;
    }
}
