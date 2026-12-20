//! The --demo switch is deliberately handled before IPC, tray registration and preference IO.
//! Snapshot of docs/mock/stage.js with timestamps relative to 1700000000.
use super::*;
#[path = "apps_demo.rs"]
mod apps_demo;

#[path = "profile_demo.rs"]
mod profile_demo;

pub(super) fn profile_audit() -> bool {
    std::env::args().any(|arg| arg == "--profiles-audit")
}

fn fixture() -> Status {
    let mut st: Status = serde_json::from_str(include_str!("../demo.json")).expect("demo fixture");
    let offset = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .saturating_sub(1700000000);
    for line in &mut st.log {
        line.at += offset
    }
    for p in &mut st.probes {
        p.at += offset
    }
    if let Some(at) = &mut st.refreshed_at {
        *at += offset
    }
    for sub in &mut st.subscriptions {
        if let Some(q) = &mut sub.quota {
            q.expire += offset
        }
    }
    st.scope = Scope::Split;
    st
}
impl Shell {
    pub(super) fn init_demo(&mut self) {
        let mut st = fixture();
        self.theme = if std::env::args().any(|a| a == "--light") {
            "light"
        } else {
            "dark"
        }
        .into();
        self.save("pg.welcome", "1");
        for arg in std::env::args() {
            match arg.as_str() {
                "--profiles-audit" => profile_demo::install(&mut st),
                "--settings" => self.settings_open = true,
                "--apps" => self.tab = Tab::Apps,
                "--browsers" => self.tab = Tab::Browsers,
                "--journal-audit" => {
                    self.tab = Tab::Journal;
                    if let Some(line) = st.log.first_mut() {
                        line.bad = true;
                        line.text = "Demo error. Проверка журнала. ".repeat(20);
                    }
                }
                "--journal" => self.tab = Tab::Journal,
                "--conns" => self.tab = Tab::Conns,
                "--traffic" => {
                    for i in 0..40u64 {
                        st.traffic_at += 2000;
                        st.rx += 512000 + ((i * 19) % 37) * 140000;
                        st.tx += ((i * 11) % 23) * 62000;
                        self.traffic.observe(Some(&st));
                    }
                }
                "--locked" => {
                    st.scope = Scope::Whitelist;
                    st.apps.clear();
                }
                "--down" => {
                    st.tunnel = Tunnel::Down;
                    st.country = None;
                    st.latency_ms = None;
                    st.retry_in = Some(4);
                    st.scope = Scope::All
                }
                #[cfg(windows)]
                "--network-warnings" => {
                    self.network = network::Warnings::demo();
                }
                "--first-run" => {
                    st = Status::default();
                    self.prefs.remove("pg.welcome");
                }
                "--fault" => return,
                _ => {}
            }
        }
        self.status = Some(st)
    }
    pub(super) fn demo_request(&mut self, req: Request) -> Option<Response> {
        let s = self.status.as_mut()?;
        if let Some(reply) = apps_demo::request(s, &req) {
            return Some(reply);
        }
        if profile_audit()
            && let Some(reply) = profile_demo::request(s, &req)
        {
            return Some(reply);
        }
        match req {
            Request::Status => return Some(Response::Status(s.clone())),
            Request::Pulse => return Some(Response::Pulse(core_ipc::Pulse::of(s))),
            Request::On { profile } => {
                let probe = s.probes.iter().find(|p| p.name == profile);
                s.country = probe.and_then(|p| p.country.clone());
                s.latency_ms = probe.and_then(|p| p.latency_ms);
                s.tunnel = Tunnel::Up;
                s.profile = Some(profile)
            }
            Request::Off => {
                s.tunnel = Tunnel::Off;
                s.country = None;
                s.latency_ms = None
            }
            Request::SetScope { scope } => s.scope = scope,
            Request::SetLang { lang } => s.lang = lang,
            Request::SetSettings { settings } => s.settings = settings,
            Request::SetBypass { rules } => s.bypass = rules,
            Request::SetFavorite { name, on } => {
                if let Some(p) = s.profiles.iter_mut().find(|p| p.name == name) {
                    p.favorite = on
                }
            }
            Request::SetApp { path, enabled } => {
                if let Some(app) = s.apps.iter_mut().find(|a| a.path == path) {
                    app.enabled = enabled
                }
            }
            Request::RemoveApp { path } => s.apps.retain(|a| a.path != path),
            Request::RemoveProfile { name } => s.profiles.retain(|p| p.name != name),
            Request::SetBrowserProfile { profile } => {
                s.browser_profiles.retain(|p| p.name != profile.name);
                s.browser_profiles.push(profile)
            }
            Request::SingboxLog => return Some(Response::SingboxLog { lines: vec![] }),
            Request::Icon { .. } => return Some(Response::Icon(None)),
            Request::ListApps => {
                return Some(Response::Apps(s.apps.clone()));
            }
            _ => {
                return Some(Response::Error {
                    message: "Demo · IPC disabled".into(),
                });
            }
        }
        Some(Response::Done)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn demo_uses_the_service_schema() {
        let s = super::fixture();
        assert_eq!(s.profiles.len(), 7);
        assert_eq!(s.browser_profiles.len(), 2);
    }
}
