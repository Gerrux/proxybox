#![cfg_attr(windows, windows_subsystem = "windows")]
use core_ipc::{BrowserProfile, Lang, Request, Response, Scope, Status, Tunnel};
use gpui::{prelude::*, *};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

mod apps;
mod browser_icon;
mod browsers;
mod conns;
mod demo;
#[path = "../../crates/desktop_commands.rs"]
mod desktop_commands;
#[cfg(all(windows, target_arch = "x86_64"))]
mod helium;
mod flags;
mod flyout;
mod input;
mod journal;
mod layout;
mod map;
#[cfg(windows)]
mod notifications;
#[cfg(windows)]
mod network;
#[cfg(windows)]
mod network_controls;
mod profiles;
mod selection;
mod settings;
mod status;
mod tray;
mod welcome;
mod widgets;
use desktop_commands::*;
use widgets::*;

fn quiet(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Profiles,
    Apps,
    Journal,
    Browsers,
    Conns,
}

struct Shell {
    status: Option<Status>,
    cold: Option<u64>,
    busy: usize,
    refreshing: bool,
    generation: u64,
    error: Option<String>,
    tab: Tab,
    settings_open: bool,
    width: f32,
    height: f32,
    theme: String,
    p: Palette,
    flyout_mode: bool,
    demo: bool,
    inputs: BTreeMap<String, Entity<input::TextInput>>,
    prefs: BTreeMap<String, String>,
    focus: FocusHandle,
    overlay_focus: layout::OverlayFocus,
    scope_menu: Option<Point<Pixels>>,
    scope_ask: bool,
    flyout: flyout::State,
    closing: bool,
    remember: bool,
    trouble: Option<layout::Trouble>,
    trouble_session: u64,
    hidden: bool,
    #[cfg(windows)]
    network: network::Warnings,
    tray: Option<tray::Tray>,
    events: async_channel::Sender<tray::Event>,
    profiles: profiles::State,
    apps: apps::State,
    browsers: browsers::State,
    conns: conns::State,
    settings: settings::State,
    journal: journal::State,
    selection: Option<selection::Selection>,
    traffic: status::Traffic,
    map_state: map::State,
}

fn prefs_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })?;
    Some(base.join("proxybox").join("gpui.json"))
}
fn read_prefs() -> BTreeMap<String, String> {
    prefs_path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or_default()
}
impl Shell {
    fn pref(&self, key: &str) -> Option<String> {
        self.prefs.get(key).cloned()
    }
    fn save(&mut self, key: &str, value: &str) {
        self.prefs.insert(key.to_owned(), value.to_owned());
        if !self.demo
            && let Some(path) = prefs_path()
        {
            let result = (|| -> std::io::Result<()> {
                std::fs::create_dir_all(path.parent().unwrap())?;
                let tmp = path.with_extension("tmp");
                std::fs::write(&tmp, serde_json::to_vec_pretty(&self.prefs)?)?;
                std::fs::rename(tmp, path)
            })();
            if let Err(e) = result {
                self.error = Some(e.to_string())
            }
        }
    }
    fn set_theme(&mut self, theme: &str, cx: &mut Context<Self>) {
        self.theme = theme.to_string();
        self.save("pg.theme", theme);
        cx.notify();
    }
    fn new(
        win: &mut Window,
        cx: &mut Context<Self>,
        demo: bool,
        flyout: bool,
        events: async_channel::Sender<tray::Event>,
    ) -> Self {
        let prefs = if demo { BTreeMap::new() } else { read_prefs() };
        let theme = prefs
            .get("pg.theme")
            .cloned()
            .unwrap_or_else(|| "system".to_string());
        let focus = cx.focus_handle();
        win.focus(&focus, cx);
        let mut s = Self {
            status: None,
            cold: None,
            busy: 0,
            refreshing: false,
            generation: 0,
            error: None,
            tab: Tab::Profiles,
            settings_open: false,
            width: 1000.,
            height: 700.,
            theme,
            p: Palette::new(false),
            flyout_mode: flyout,
            demo,
            inputs: BTreeMap::new(),
            prefs,
            focus,
            overlay_focus: layout::OverlayFocus::new(cx),
            scope_menu: None,
            scope_ask: false,
            flyout: Default::default(),
            closing: false,
            remember: false,
            trouble: None,
            trouble_session: 0,
            hidden: false,
            #[cfg(windows)]
            network: Default::default(),
            tray: if demo || flyout {
                None
            } else {
                tray::Tray::new(win, events.clone())
            },
            events,
            profiles: Default::default(),
            apps: Default::default(),
            conns: Default::default(),
            browsers: browsers::State::new(demo),
            settings: Default::default(),
            journal: Default::default(),
            selection: None,
            traffic: Default::default(),
            map_state: Default::default(),
        };
        if demo {
            s.init_demo();
            s.traffic.observe(s.status.as_ref());
        }
        if !flyout {
            s.settings_init(cx)
        }
        let weak = cx.weak_entity();
        win.on_window_should_close(cx, move |win, cx| {
            let _ = weak.update(cx, |s, cx| s.close(win, cx));
            false
        });
        // A disappearing menu item or submit button must not orphan the
        // keyboard. Give Escape and Tab to the remaining dialog or the shell.
        cx.on_focus_lost(win, |s, w, cx| {
            s.restore_keyboard_focus(w, cx);
        })
        .detach();
        cx.observe_window_appearance(win, |_, _, cx| cx.notify())
            .detach();
        cx.observe_window_activation(win, |s, win, cx| {
            if s.flyout_mode && !s.demo && !win.is_window_active() {
                win.remove_window();
                return;
            }
            if win.is_window_active() {
                s.hidden = false;
                s.refresh(cx)
            }
        })
        .detach();
        cx.observe_window_visibility(win, |s, _, win, cx| {
            s.hidden = !win.is_visible();
            if !s.hidden {
                s.refresh(cx)
            }
        })
        .detach();
        if !demo {
            s.refresh(cx);
            #[cfg(windows)]
            if !flyout {
                s.check_network(cx);
            }
            cx.spawn(async move |this, cx| {
                let mut last_apps = Instant::now();
                let mut last_status = Instant::now();
                loop {
                    let Ok(delay) = this.update(cx, |s, cx| {
                        let ms = if s.hidden {
                            3000
                        } else if s
                            .status
                            .as_ref()
                            .is_some_and(|s| s.tunnel == Tunnel::Connecting)
                        {
                            600
                        } else {
                            2000
                        };
                        if last_status.elapsed() >= Duration::from_millis(ms) {
                            s.refresh(cx);
                            last_status = Instant::now();
                        }
                        let connections =
                            !s.hidden && !s.settings_open && s.tab == Tab::Conns && !s.flyout_mode;
                        if connections && last_apps.elapsed() >= Duration::from_secs(1) {
                            s.apps_tick(cx);
                            last_apps = Instant::now();
                        }
                        if connections { ms.min(1000) } else { ms }
                    }) else {
                        break;
                    };
                    cx.background_executor()
                        .timer(Duration::from_millis(delay))
                        .await;
                }
            })
            .detach();
        }
        s
    }
    fn install_status(&mut self, status: Option<Status>, cx: &mut Context<Self>) {
        self.cold = status.as_ref().map(core_ipc::cold_hash);
        self.display_status(status, cx);
    }
    fn display_status(&mut self, status: Option<Status>, cx: &mut Context<Self>) {
        if !self.flyout_mode {
            self.welcome_observe(status.as_ref());
            self.apps_status_scope(status.as_ref().map(|s| s.scope));
        }
        if status.is_none() {
            self.scope_menu = None;
            self.scope_ask = false;
            self.trouble = None;
        }
        if let Some(s) = &status {
            core_ipc::set_lang(s.lang)
        }
        if let Some(tray) = &mut self.tray {
            tray.update(status.as_ref(), self.hidden)
        }
        let samples = self.traffic.latency_count();
        self.traffic.observe(status.as_ref());
        if self.traffic.latency_count() != samples {
            cx.notify()
        }
        if status != self.status {
            self.status = status;
            cx.notify()
        }
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.demo || self.refreshing {
            return;
        }
        self.refreshing = true;
        let generation = self.generation;
        let req = if self.status.is_some() {
            Request::Pulse
        } else {
            Request::Status
        };
        self.query(req, cx, move |s, r, cx| {
            s.refreshing = false;
            if generation != s.generation {
                return;
            }
            match r {
                Some(Response::Status(st)) => s.install_status(Some(st), cx),
                Some(Response::Pulse(pulse)) => {
                    if Some(pulse.cold) != s.cold {
                        s.refreshing = true;
                        s.query(Request::Status, cx, move |s, r, cx| {
                            s.refreshing = false;
                            if s.generation == generation {
                                s.install_status(
                                    match r {
                                        Some(Response::Status(st)) => Some(st),
                                        _ => None,
                                    },
                                    cx,
                                )
                            }
                        });
                    } else if let Some(st) = &s.status {
                        let mut st = st.clone();
                        apply_pulse(&mut st, pulse);
                        s.display_status(Some(st), cx);
                    }
                }
                _ => s.install_status(None, cx),
            }
        })
    }
    fn query(
        &mut self,
        req: Request,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Shell, Option<Response>, &mut Context<Shell>) + 'static,
    ) {
        if self.demo {
            let reply = self.demo_request(req);
            let weak = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = weak.update(cx, |s, cx| {
                    done(s, reply, cx);
                    cx.notify()
                });
            });
            return;
        }
        let task = cx.background_spawn(async move {
            let req = match req {
                Request::Discover { .. } => Request::Discover {
                    env: core_ipc::whoami(),
                },
                req => req,
            };
            core_ipc::call(&req).ok()
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| done(s, r, cx));
        })
        .detach()
    }
    fn act_then(
        &mut self,
        req: Request,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Shell, Option<Response>, &mut Context<Shell>) + 'static,
    ) {
        self.act_with_errors(req, cx, false, done)
    }
    fn act_local(
        &mut self,
        req: Request,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Shell, Option<Response>, &mut Context<Shell>) + 'static,
    ) {
        self.act_with_errors(req, cx, true, done)
    }
    fn act_with_errors(
        &mut self,
        req: Request,
        cx: &mut Context<Self>,
        local: bool,
        done: impl FnOnce(&mut Shell, Option<Response>, &mut Context<Shell>) + 'static,
    ) {
        self.error = None;
        self.busy += 1;
        self.generation += 1;
        cx.notify();
        self.query(req, cx, move |s, r, cx| {
            if !local {
                match &r {
                    Some(Response::Error { message }) => s.error = Some(message.clone()),
                    None => s.error = Some(s.t("serviceDown")),
                    _ => {}
                }
            }
            if s.demo {
                s.busy -= 1;
                s.apps_status_scope(s.status.as_ref().map(|st| st.scope));
                s.traffic.observe(s.status.as_ref());
                done(s, r, cx);
                cx.notify();
                return;
            }
            s.generation += 1;
            let generation = s.generation;
            s.query(Request::Status, cx, move |s, status, cx| {
                s.busy -= 1;
                if generation == s.generation {
                    s.install_status(
                        match status {
                            Some(Response::Status(st)) => Some(st),
                            _ => None,
                        },
                        cx,
                    );
                }
                done(s, r, cx);
                cx.notify()
            });
        });
    }
    fn act(&mut self, req: Request, cx: &mut Context<Self>) {
        self.act_then(req, cx, |_, _, _| {})
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        let Some(st) = &mut self.status else { return };
        let req = if st.tunnel != Tunnel::Off {
            st.tunnel = Tunnel::Off;
            Request::Off
        } else if let Some(profile) = st
            .profile
            .clone()
            .or_else(|| st.profiles.first().map(|p| p.name.clone()))
        {
            st.tunnel = Tunnel::Connecting;
            st.profile = Some(profile.clone());
            Request::On { profile }
        } else {
            return;
        };
        self.act(req, cx)
    }
    fn close(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.flyout_mode {
            self.hide(win, cx);
            return;
        }
        if self.tray.is_none() && !self.demo {
            self.quit(cx);
            return;
        }
        match self.pref("pg.close").as_deref() {
            Some("quit") => self.quit(cx),
            Some("hide") => self.hide(win, cx),
            _ => {
                self.scope_menu = None;
                self.scope_ask = false;
                self.closing = true;
                self.remember = false;
                cx.notify()
            }
        }
    }
    fn open_main(&mut self, settings: bool, win: &mut Window, cx: &mut Context<Self>) {
        let _ = self.events.try_send(tray::Event::Open(settings));
        if self.flyout_mode {
            self.hide(win, cx)
        }
    }
    fn hide(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.flyout_mode {
            win.remove_window()
        } else if self.tray.is_none() {
            win.minimize_window()
        } else {
            self.hidden = true;
            tray::hide(win)
        }
        cx.notify();
    }
    fn quit(&mut self, cx: &mut Context<Self>) {
        self.tray.take();
        cx.quit()
    }
}

fn apply_pulse(s: &mut Status, p: core_ipc::Pulse) {
    s.tunnel = p.tunnel;
    s.profile = p.profile;
    s.latency_ms = p.latency_ms;
    s.country = p.country;
    s.rx = p.rx;
    s.tx = p.tx;
    s.traffic_at = p.traffic_at;
    s.rx_rate = p.rx_rate;
    s.tx_rate = p.tx_rate;
    s.retry_in = p.retry_in;
    s.testing = p.testing;
}

fn window_options(cx: &App, demo: bool, flyout: bool) -> WindowOptions {
    let mut sz = if flyout {
        size(px(380.), px(520.))
    } else {
        size(px(1000.), px(700.))
    };
    if demo
        && !flyout
        && let Ok(value) = std::env::var("PROXYBOX_DEMO_SIZE")
        && let Some((w, h)) = value.split_once('x')
    {
        sz = size(
            px(w.parse::<f32>().unwrap_or(1000.).max(380.)),
            px(h.parse::<f32>().unwrap_or(700.).max(520.)),
        );
    }
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, sz, cx))),
        window_min_size: Some(size(px(380.), px(520.))),
        is_resizable: !flyout,
        kind: if flyout {
            WindowKind::PopUp
        } else {
            WindowKind::Normal
        },
        titlebar: Some(TitlebarOptions {
            title: Some(
                if demo {
                    "proxybox · GPUI demo"
                } else {
                    "proxybox"
                }
                .into(),
            ),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    }
}
fn main() {
    let demo = std::env::args().any(|a| a == "--demo");
    let hidden = !demo && std::env::args().any(|a| a == "--hidden");
    let background_demo = demo && std::env::args().any(|a| a == "--background-demo");
    let flyout = demo && std::env::args().any(|a| a == "--flyout");
    if !demo && tray::second_instance() {
        return;
    }
    gpui_platform::application().run(move |cx: &mut App| {
        use std::borrow::Cow;
        let fonts: [&'static [u8]; 4] = [
            include_bytes!("../fonts/geist-400.ttf"),
            include_bytes!("../fonts/geist-600.ttf"),
            include_bytes!("../fonts/geist-mono-400.ttf"),
            include_bytes!("../fonts/geist-mono-600.ttf"),
        ];
        if let Err(e) = cx
            .text_system()
            .add_fonts(fonts.into_iter().map(Cow::Borrowed).collect())
        {
            eprintln!("{e}")
        }
        input::init(cx);
        if !demo {
            cx.background_spawn(async { migrate_autostart() }).detach()
        }
        let (tx, rx) = async_channel::unbounded();
        let events = tx.clone();
        let mut options = window_options(cx, demo, flyout);
        options.show = !hidden;
        options.focus = !hidden && !background_demo;
        let opening = cx.open_window(options, move |w, cx| {
            cx.new(|cx| Shell::new(w, cx, demo, flyout, events))
        });
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            let main = opening.await.expect("GPUI window");
            if hidden {
                let _ = main.update(cx, |s, w, _| {
                    if s.tray.is_some() {
                        s.hidden = true;
                        tray::hide(w)
                    } else {
                        tray::raise(w)
                    }
                });
            }
            #[cfg(all(windows, debug_assertions))]
            if demo && let Some(kind) = notifications::preview_kind() {
                let _ = main.update(cx, |s, _, cx| {
                    if let Some(status) = &s.status {
                        let notice = notifications::Notice::new(kind, status.lang, status.profile.as_deref());
                        match notifications::Presented::show(&notice, "proxybox-preview", &s.events) {
                            Ok(Some(toast)) => {
                                eprintln!("Показано системное уведомление ProxyBox");
                                cx.spawn(async move |_, cx| {
                                    cx.background_executor().timer(Duration::from_secs(10)).await;
                                    drop(toast);
                                }).detach();
                            }
                            Ok(None) => eprintln!("Системные уведомления ProxyBox отключены"),
                            Err(error) => eprintln!("Не удалось показать уведомление: {error}"),
                        }
                    }
                });
            }
            let mut last_popup: Option<WindowHandle<Shell>> = None;
            while let Ok(event) = rx.recv().await {
                use tray::Event;
                if let Event::Flyout(x, y) = event {
                    if let Some(old) = last_popup.take()
                        && old.update(cx, |_, w, _| w.remove_window()).is_ok()
                    {
                        continue;
                    }
                    let events = tx.clone();
                    #[cfg(windows)]
                    let foreground_before_open = tray::foreground_window();
                    let options = cx.update(|cx| window_options(cx, false, true));
                    let popup = cx
                        .open_window(options, move |w, cx| {
                            tray::position(w, x, y);
                            cx.new(|cx| Shell::new(w, cx, false, true, events))
                        })
                        .await;
                    if let Ok(popup) = popup {
                        #[cfg(windows)]
                        tray::activate_flyout(popup, foreground_before_open, cx);
                        last_popup = Some(popup);
                    } else {
                        let _ = main.update(cx, |_, w, _| tray::raise(w));
                    }
                    continue;
                }
                let _ = main.update(cx, |s, w, cx| match event {
                    Event::Open(settings) => {
                        tray::raise(w);
                        s.hidden = false;
                        if settings {
                            s.scope_menu = None;
                            s.trouble = None;
                            s.closing = false;
                            w.focus(&s.focus, cx);
                            s.settings_open = true
                        }
                        s.refresh(cx);
                        cx.notify()
                    }
                    Event::Toggle => s.query(Request::Status, cx, |s, r, cx| {
                        if let Some(Response::Status(st)) = r {
                            s.install_status(Some(st), cx);
                            s.toggle(cx)
                        }
                    }),
                    Event::On(profile) => s.act(Request::On { profile }, cx),
                    Event::Quit => s.quit(cx),
                    Event::Flyout(..) => {}
                });
            }
        })
        .detach();
        if !hidden && !background_demo {
            cx.activate(true)
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Lang, Status, Tunnel, apply_pulse, translate};
    #[test]
    fn pulse_updates_every_live_field_and_preserves_lists() {
        let mut s: Status = serde_json::from_str(include_str!("../demo.json")).unwrap();
        let data = s.clone();
        let p = core_ipc::Pulse {
            tunnel: Tunnel::Down,
            profile: Some("other".to_string()),
            latency_ms: None,
            country: None,
            traffic_at: 12,
            rx: 11,
            tx: 22,
            rx_rate: 33,
            tx_rate: 44,
            retry_in: Some(9),
            testing: Some(core_ipc::TestRun { done: 1, total: 4, ..Default::default() }),
            cold: core_ipc::cold_hash(&data),
        };
        apply_pulse(&mut s, p.clone());
        assert_eq!(core_ipc::Pulse::of(&s), p);
        assert_eq!(s.profiles, data.profiles);
        assert_eq!(s.log, data.log);
    }
    #[test]
    fn translation_templates_handle_counts_and_do_not_expand_user_input() {
        for lang in [Lang::Ru, Lang::En, Lang::Tr, Lang::Id, Lang::Fa, Lang::Zh] {
            let text = translate(lang, "imported", &[&7, &0, &0]);
            assert!(text.contains('7') && !text.contains('0'), "{text}");
            assert!(translate(lang, "imported", &[&7, &6, &8]).contains('8'));
            assert!(!translate(lang, "connsNote", &[&4, &4]).contains('{'));
            assert!(translate(lang, "viaNode", &[&"a{1}b", &5]).contains("a{1}b"));
            for sec in [60, 120] {
                assert!(!translate(lang, "histSpan", &[&sec, &2]).contains('{'))
            }
        }
        assert_eq!(translate(Lang::Ru, "histSpan", &[&90, &2]), "2 мин");
        assert_eq!(translate(Lang::Ru, "connsNote", &[&2, &2]), "2");
    }
}
