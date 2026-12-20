use core_ipc::{App, Conn, Request, Response, Scope, Status, TrashedBrowser};

pub(super) fn request(status: &mut Status, request: &Request) -> Option<Response> {
    match request {
        Request::AddApp { path } => {
            if !status.apps.iter().any(|app| same_path(&app.path, path)) {
                let name = path
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(path)
                    .trim_end_matches(".exe");
                status.apps.push(App {
                    path: path.clone(),
                    name: name.into(),
                    enabled: status.scope != Scope::Split,
                });
            }
        }
        Request::Discover { .. } => {
            for name in [
                "audacity",
                "calculator",
                "notepad",
                "paint",
                "steam",
                "wordpad",
            ] {
                let path = format!("C:/Demo/{name}.exe");
                if !status.apps.iter().any(|app| same_path(&app.path, &path)) {
                    status.apps.push(App {
                        path,
                        name: name.into(),
                        enabled: false,
                    });
                }
            }
            return Some(Response::Apps(status.apps.clone()));
        }
        Request::Browse { profile } => {
            if !status.browser_profiles.iter().any(|p| &p.name == profile) {
                return Some(Response::Error {
                    message: "Demo profile not found".into(),
                });
            }
            if !status.browsers.contains(profile) {
                status.browsers.push(profile.clone());
            }
            return Some(Response::Proxy { port: 0 });
        }
        Request::RemoveBrowserProfile { name } => {
            if let Some(i) = status.browser_profiles.iter().position(|p| &p.name == name) {
                status.browsers.retain(|p| p != name);
                status.browser_trash.push(TrashedBrowser {
                    profile: status.browser_profiles.remove(i),
                    at: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                });
            }
        }
        Request::RestoreBrowserProfile { name } => {
            if let Some(i) = status
                .browser_trash
                .iter()
                .position(|p| &p.profile.name == name)
            {
                status
                    .browser_profiles
                    .push(status.browser_trash.remove(i).profile);
            }
        }
        Request::PurgeBrowserProfile { name } => {
            status.browser_trash.retain(|p| &p.profile.name != name)
        }
        Request::Connections { filter } => return Some(connections(status, filter)),
        Request::Fenced => {
            let blocked = r"C:\Demo\blocked.exe";
            let mut apps = status
                .apps
                .iter()
                .filter(|app| !app.enabled || status.scope == Scope::None)
                .map(|app| app.path.clone())
                .collect::<Vec<_>>();
            if !status.apps.iter().any(|app| same_path(blocked, &app.path)) {
                apps.push(blocked.into());
            }
            return Some(Response::Fenced { apps });
        }
        _ => return None,
    }
    Some(Response::Done)
}

fn same_path(a: &str, b: &str) -> bool {
    a.replace('/', "\\")
        .eq_ignore_ascii_case(&b.replace('/', "\\"))
}

fn connections(status: &Status, filter: &str) -> Response {
    let path = |name: &str| {
        status
            .apps
            .iter()
            .find(|app| app.name == name)
            .map_or_else(|| format!("C:/Demo/{name}.exe"), |app| app.path.clone())
    };
    let mut rows = vec![];
    for (process, host, silent, rx, tx) in [
        (path("chrome"), "example.com:443", false, 32_000, 8_000),
        (path("firefox"), "silent.example:443", true, 0, 600),
        (String::new(), "192.0.2.3:443", true, 0, 300),
    ] {
        let picked = status.scope == Scope::Whitelist
            && status
                .apps
                .iter()
                .any(|a| same_path(&a.path, &process) && a.enabled);
        let bypass = status
            .settings
            .direct_apps
            .iter()
            .any(|p| status.scope == Scope::Split && same_path(&process, p))
            || status.bypass.iter().any(|p| {
                p == "silent.example" && host.starts_with("silent.example:")
                    || (p == "192.0.2.3" || p == "192.0.2.3/32") && host.starts_with("192.0.2.3:")
            });
        rows.push(Conn {
            process,
            host: host.into(),
            tunneled: !bypass,
            picked,
            leak: false,
            bypass,
            silent: silent && !bypass,
            rx,
            tx,
        });
    }
    let total = rows.len();
    let filter = filter.to_lowercase();
    rows.retain(|row| {
        let haystack = format!("{} {}", row.process, row.host).to_lowercase();
        filter
            .split_whitespace()
            .all(|word| haystack.contains(word))
    });
    Response::Connections {
        matched: rows.len(),
        conns: rows,
        total,
        unreached: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::request;
    use core_ipc::{BrowserProfile, Request, Response, Scope, Status};

    #[test]
    fn simulated_browser_session_trashes_restores_and_purges_in_memory() {
        let mut status = Status {
            browser_profiles: vec![BrowserProfile {
                name: "Profile".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let name = String::from("Profile");
        assert!(matches!(
            request(
                &mut status,
                &Request::Browse {
                    profile: name.clone()
                }
            ),
            Some(Response::Proxy { port: 0 })
        ));
        assert_eq!(status.browsers.as_slice(), std::slice::from_ref(&name));
        request(
            &mut status,
            &Request::RemoveBrowserProfile { name: name.clone() },
        );
        assert!(status.browser_profiles.is_empty() && status.browsers.is_empty());
        request(
            &mut status,
            &Request::RestoreBrowserProfile { name: name.clone() },
        );
        assert_eq!(status.browser_profiles[0].name, name);
        request(
            &mut status,
            &Request::RemoveBrowserProfile { name: name.clone() },
        );
        request(&mut status, &Request::PurgeBrowserProfile { name });
        assert!(status.browser_trash.is_empty());
    }

    #[test]
    fn demo_fenced_entry_disappears_after_whitelist_add() {
        let mut status = Status {
            scope: Scope::Whitelist,
            ..Default::default()
        };
        let Some(Response::Fenced { apps }) = request(&mut status, &Request::Fenced) else {
            panic!("fenced reply")
        };
        let path = apps.first().unwrap().clone();
        request(&mut status, &Request::AddApp { path });
        assert!(
            matches!(request(&mut status,&Request::Fenced),Some(Response::Fenced{apps}) if apps.is_empty())
        );
    }
}
