use super::*;

pub(super) enum Event {
    Open(bool),
    Toggle,
    On(String),
    Quit,
    Flyout(i32, i32),
}

#[cfg(windows)]
mod native {
    use super::*;
    use crate::notifications::{self, Kind, Notice, Presented};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{ptr::null_mut, sync::OnceLock};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
        menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
    };
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, POINT, RECT, WAIT_OBJECT_0,
        },
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        System::Threading::{CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject},
        UI::{Shell::*, WindowsAndMessaging::*},
    };

    static INSTANCE_EVENT: OnceLock<usize> = OnceLock::new();
    const TRAY_ID: &str = "proxybox-gpui";
    const BALLOON_ID: u32 = u32::MAX;

    pub(crate) struct Tray {
        icon: TrayIcon,
        owner: HWND,
        version: String,
        last: Option<Tunnel>,
        warned: bool,
        balloon_at: Option<Instant>,
        toast: Option<Presented>,
        events: async_channel::Sender<Event>,
    }

    fn hwnd(win: &Window) -> Option<HWND> {
        match HasWindowHandle::window_handle(win).ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
            _ => None,
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub(crate) fn second_instance() -> bool {
        unsafe {
            let name = wide("Local\\ProxyBox.GPUI.Instance");
            let instance = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if instance.is_null() {
                return false;
            }
            let second = GetLastError() == ERROR_ALREADY_EXISTS;
            let name = wide("Local\\ProxyBox.GPUI.Activate");
            // Auto-reset retains a signal when the first window is still opening.
            let activation = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
            if second {
                if !activation.is_null() {
                    SetEvent(activation);
                    CloseHandle(activation);
                }
                CloseHandle(instance);
            } else if !activation.is_null() {
                // Both handles belong to this process for its entire lifetime.
                let _ = INSTANCE_EVENT.set(activation as usize);
            }
            second
        }
    }

    pub(crate) fn hide(win: &Window) {
        if let Some(window) = hwnd(win) {
            unsafe {
                ShowWindow(window, SW_HIDE);
            }
        }
    }

    pub(crate) fn raise(win: &Window) {
        if let Some(window) = hwnd(win) {
            unsafe {
                let mode = if IsIconic(window) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                ShowWindow(window, mode);
                SetForegroundWindow(window);
            }
        }
        win.activate_window();
    }

    pub(crate) fn foreground_window() -> isize {
        unsafe { GetForegroundWindow() as isize }
    }

    pub(crate) fn activate_flyout(popup: WindowHandle<Shell>, previous: isize, cx: &mut AsyncApp) {
        let Ok(Some(window)) = popup.update(cx, |_, win, _| hwnd(win).map(|h| h as isize)) else {
            return;
        };
        let foreground = foreground_window();
        if foreground == window {
            return;
        }
        if foreground == previous || previous == 0 {
            unsafe { SetForegroundWindow(window as HWND) };
        }
        // Windows can show the popup without granting it foreground focus.
        // Until it gains focus, dismiss it when the user switches windows.
        cx.spawn(async move |cx| {
            let mut previous = previous;
            loop {
                let foreground = foreground_window();
                if foreground == window {
                    break;
                }
                if previous == 0 {
                    previous = foreground;
                }
                if foreground != 0 && foreground != previous {
                    let _ = popup.update(cx, |_, win, _| win.remove_window());
                    break;
                }
                if popup.update(cx, |_, _, _| ()).is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
        })
        .detach();
    }

    pub(crate) fn position(win: &Window, x: i32, y: i32) {
        let Some(window) = hwnd(win) else { return };
        unsafe {
            let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..std::mem::zeroed()
            };
            let mut bounds: RECT = std::mem::zeroed();
            if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(window, &mut bounds) == 0 {
                return;
            }
            let area = info.rcWork;
            let left = (area.right - (bounds.right - bounds.left) - 8).max(area.left);
            let top = if y < area.top + (area.bottom - area.top) / 2 {
                area.top + 8
            } else {
                (area.bottom - (bounds.bottom - bounds.top) - 8).max(area.top)
            };
            SetWindowPos(
                window,
                null_mut(),
                left,
                top,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub(crate) fn system_menu(win: &Window, at_cursor: bool) {
        if let Some(window) = hwnd(win) {
            core_apps::system_menu(window as isize, at_cursor);
        }
    }

    impl Tray {
        pub(crate) fn new(win: &Window, tx: async_channel::Sender<Event>) -> Option<Self> {
            let owner = hwnd(win)?;
            let icon = TrayIconBuilder::new()
                .with_id(TRAY_ID)
                .with_icon(make_icon(None)?)
                .with_tooltip("proxybox")
                .with_menu_on_left_click(false)
                .with_menu(Box::new(build_menu(None).ok()?))
                .build()
                .ok()?;
            let clicks = tx.clone();
            TrayIconEvent::set_event_handler(Some(move |event| {
                if let TrayIconEvent::Click {
                    id,
                    rect,
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                    && id.as_ref() == TRAY_ID
                {
                    let _ = clicks.try_send(Event::Flyout(
                        rect.position.x as i32,
                        rect.position.y as i32,
                    ));
                }
            }));
            let menu = tx.clone();
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                let action = match event.id().as_ref() {
                    "open" => Event::Open(false),
                    "settings" => Event::Open(true),
                    "toggle" => Event::Toggle,
                    "quit" => Event::Quit,
                    value => {
                        let Some(name) = value.strip_prefix("profile:") else {
                            return;
                        };
                        Event::On(name.to_owned())
                    }
                };
                let _ = menu.try_send(action);
            }));
            let activations = tx.clone();
            if let Some(&signal) = INSTANCE_EVENT.get() {
                std::thread::spawn(move || {
                    while unsafe { WaitForSingleObject(signal as _, INFINITE) } == WAIT_OBJECT_0 {
                        if tx.send_blocking(Event::Open(false)).is_err() {
                            break;
                        }
                    }
                });
            }
            Some(Self {
                icon,
                owner,
                version: String::new(),
                last: None,
                warned: false,
                balloon_at: None,
                toast: None,
                events: activations,
            })
        }

        pub(crate) fn update(&mut self, status: Option<&Status>, hidden: bool) {
            if self
                .balloon_at
                .is_some_and(|at| at.elapsed() >= Duration::from_secs(12))
            {
                self.clear_balloon();
            }
            let hidden = hidden || unsafe { IsIconic(self.owner) != 0 };
            let tunnel = status.map(|s| s.tunnel);
            let (title, detail) = words(status, false);
            if let Some(status) = status
                && hidden
                && self.last == Some(Tunnel::Up)
                && tunnel == Some(Tunnel::Down)
            {
                self.warned = self.notify(Kind::Disconnected, status);
            } else if self.warned && tunnel == Some(Tunnel::Up) {
                self.warned = false;
                if let Some(status) = status
                    && hidden
                {
                    self.notify(Kind::Restored, status);
                } else {
                    self.clear_notification();
                }
            } else if tunnel == Some(Tunnel::Off) || tunnel.is_none() {
                self.warned = false;
                self.clear_notification();
            }
            if self.last != tunnel {
                let _ = self.icon.set_icon(make_icon(tunnel));
            }
            self.last = tunnel;

            let signature = format!(
                "{title:?}|{detail:?}|{:?}",
                status.map(|s| (
                    s.lang,
                    s.scope,
                    s.tunnel,
                    &s.profile,
                    s.profiles.iter().map(|p| &p.name).collect::<Vec<_>>(),
                ))
            );
            if self.version != signature {
                self.version = signature;
                let tooltip = format!("proxybox — {title}\n{detail}");
                let tooltip: String = tooltip.chars().take(62).collect();
                let _ = self.icon.set_tooltip(Some(tooltip));
                if let Ok(menu) = build_menu(status) {
                    self.icon.set_menu(Some(Box::new(menu)));
                }
            }
        }

        fn notify(&mut self, kind: Kind, status: &Status) -> bool {
            self.clear_notification();
            let notice = Notice::new(kind, status.lang, status.profile.as_deref());
            match Presented::show(&notice, notifications::GROUP, &self.events) {
                Ok(Some(toast)) => {
                    self.toast = Some(toast);
                    true
                }
                Ok(None) => false,
                // Если ярлык с AppUserModelID ещё не создан, доступно уведомление трея.
                Err(_) => self.notify_balloon(&notice.title, &notice.body),
            }
        }

        fn clear_notification(&mut self) {
            self.toast.take();
            self.clear_balloon();
        }

        fn notify_balloon(&mut self, title: &str, detail: &str) -> bool {
            fn copy_text(target: &mut [u16], value: &str) {
                let written = wide(value);
                let length = written.len().min(target.len() - 1);
                target[..length].copy_from_slice(&written[..length]);
            }
            unsafe {
                let mut data = self.balloon_data();
                let module = GetWindowLongPtrW(self.owner, GWLP_HINSTANCE) as _;
                let logo = LoadIconW(module, 1_usize as _);
                data.uFlags = NIF_ICON | NIF_TIP;
                data.hIcon = if logo.is_null() {
                    LoadIconW(null_mut(), IDI_INFORMATION)
                } else {
                    logo
                };
                copy_text(&mut data.szTip, "ProxyBox");
                if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                    return false;
                }
                self.balloon_at = Some(Instant::now());
                data.uFlags = NIF_INFO;
                data.hBalloonIcon = logo;
                data.dwInfoFlags =
                    NIIF_RESPECT_QUIET_TIME | if logo.is_null() { NIIF_INFO } else { NIIF_USER };
                copy_text(&mut data.szInfoTitle, title);
                copy_text(&mut data.szInfo, detail);
                if Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
                    self.clear_balloon();
                    return false;
                }
                true
            }
        }

        fn balloon_data(&self) -> NOTIFYICONDATAW {
            NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.icon.window_handle(),
                uID: BALLOON_ID,
                ..Default::default()
            }
        }

        fn clear_balloon(&mut self) {
            if self.balloon_at.take().is_some() {
                unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &self.balloon_data());
                }
            }
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            self.clear_notification();
        }
    }

    fn words(status: Option<&Status>, compact: bool) -> (String, String) {
        let Some(s) = status else {
            return (
                core_ipc::t("Служба не отвечает"),
                core_ipc::t("запустите proxybox"),
            );
        };
        let title = match s.tunnel {
            core_ipc::Tunnel::Off => core_ipc::t("Приватный режим выключен"),
            core_ipc::Tunnel::Connecting => core_ipc::t("Подключение…"),
            core_ipc::Tunnel::Up if s.scope == core_ipc::Scope::Split => {
                core_ipc::t("Туннель с исключениями")
            }
            core_ipc::Tunnel::Up => core_ipc::t("Защищено"),
            core_ipc::Tunnel::Down => core_ipc::t("Туннеля нет — доступ закрыт"),
        };
        // Профиль, страна и задержка — то, ради чего в меню и заглядывают: «через
        // что я сейчас хожу и не тормозит ли». Их же показывает шапка окна.
        let mut detail: Vec<String> = Vec::new();
        if let Some(p) = &s.profile {
            detail.push(p.clone());
        }
        if let (core_ipc::Tunnel::Up, Some(c)) = (s.tunnel, &s.country) {
            detail.push(c.clone());
        }
        if compact && !detail.is_empty() {
            // Ширину нативного меню задаёт самая длинная строка.
            let mut node = detail.join(" · ");
            if let Some((end, _)) = node.char_indices().nth(42) {
                node.truncate(end);
                node.push('…');
            }
            detail = vec![node];
        }
        if let (core_ipc::Tunnel::Up, Some(ms)) = (s.tunnel, s.latency_ms) {
            detail.push(format!("{ms} ms"));
        }
        if detail.is_empty() {
            detail.push(core_ipc::t("узел не выбран"));
        }
        // Охват называем всегда: «весь компьютер» меняет не состояние, а того, о
        // ком оно, и молчать об этом в трее нельзя — окна может не быть вовсе.
        match s.scope {
            core_ipc::Scope::Split if compact && s.tunnel == core_ipc::Tunnel::Up => {}
            core_ipc::Scope::Split if compact => detail.push(core_ipc::t("раздельно")),
            core_ipc::Scope::Split => detail.push(core_ipc::t(
                "раздельно: выбранные приложения и наборы правил напрямую, остальное через туннель",
            )),
            core_ipc::Scope::All => detail.push(core_ipc::t("весь компьютер")),
            core_ipc::Scope::Whitelist => detail.push(core_ipc::t("остальным сеть закрыта")),
            // Диагностический охват: замок стоит, а пропусков нет ни у кого. В окне
            // его не выбрать вовсе, но приехать в статус он может — ставят его из
            // консоли, и молчать о нём в трее нельзя: это машина без сети, и
            // объяснение у неё ровно одно.
            core_ipc::Scope::None => detail.push(core_ipc::t("в туннель не идёт никто")),
        }
        (title, detail.join(" · "))
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Look {
        Up,
        Wait,
        Closed,
        Off,
        Fault,
    }

    /// Знак в поле 100×100: углы, радиус лаза и его центр. Форма взята мелкая
    /// (18 / 26 / 36,62), а не та, что положена 32 px, потому что размер значка
    /// здесь — не 32, а 16: столько ему отводит панель задач, а 32 мы отдаём,
    /// чтобы Windows ужимала сама и не мылила. Разбор трёх форм — в
    /// `docs/brand.md`, оттуда же их берёт `scripts/icons.py`. Сторож —
    /// `the_mark_is_one_shape` в `core-ipc`.
    const ICON: u32 = 32;
    const CORNER: f32 = 18.0;
    const HOLE: f32 = 26.0;
    const HOLE_AT: (f32, f32) = (36.0, 62.0);
    fn make_icon(tunnel: Option<Tunnel>) -> Option<Icon> {
        let look = match tunnel {
            None => Look::Fault,
            Some(Tunnel::Up) => Look::Up,
            Some(Tunnel::Connecting) => Look::Wait,
            Some(Tunnel::Down) => Look::Closed,
            Some(Tunnel::Off) => Look::Off,
        };
        let (r, g, b) = match look {
            Look::Up => (0x2F, 0xBE, 0x6C),     // поток
            Look::Wait => (0xFF, 0x9A, 0x2E),   // подключение
            Look::Closed => (0xEB, 0xBD, 0x57), // заперто намеренно — токен окна
            Look::Fault => (0xF4, 0x56, 0x4A),  // сбой
            Look::Off => (0x8A, 0x93, 0xA6),    // выключено
        };
        let mut rgba = vec![0u8; (ICON * ICON * 4) as usize];
        for y in 0..ICON {
            for x in 0..ICON {
                // Шестнадцать проб на пиксель вместо сглаживания: у знака есть и
                // скруглённые углы, и кромка лаза, и в 32 px четырёх градаций
                // прозрачности им мало — перемычка между лазом и краем выходит
                // рваной. Полноценный растеризатор сюда тащить незачем.
                let mut hits = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let px = (x as f32 + (sx as f32 + 0.5) / 4.0) * 100.0 / ICON as f32;
                        let py = (y as f32 + (sy as f32 + 0.5) / 4.0) * 100.0 / ICON as f32;
                        let (badge, gap) = badge_at(look, px, py);
                        if badge || (inside(px, py) && !gap) {
                            hits += 1;
                        }
                    }
                }
                let i = ((y * ICON + x) * 4) as usize;
                rgba[i] = r;
                rgba[i + 1] = g;
                rgba[i + 2] = b;
                // «Выключено» — марка вполсилы: цвет серый, и без этого на серой
                // панели задач она читалась бы как «защищено» тем, кто цветов не
                // различает.
                let alpha = hits * 255 / 16;
                let alpha = if look == Look::Off {
                    alpha * 55 / 100
                } else {
                    alpha
                };
                rgba[i + 3] = alpha as u8;
            }
        }
        Icon::from_rgba(rgba, ICON, ICON).ok()
    }

    /// Бляшка состояния в поле 100×100: сама и зазор вокруг неё. Зазор вычитается
    /// из марки, чтобы бляшка не слилась с корпусом — цвет у них один. Размеры под
    /// 16 px: точка выходит около четырёх пикселей, чёрточка — пять на два; меньше
    /// не читается, больше съедает лаз. Центр — нижний угол, дальний от лаза.
    fn badge_at(look: Look, x: f32, y: f32) -> (bool, bool) {
        const AT: (f32, f32) = (78.0, 78.0);
        const GAP: f32 = 7.0;
        let (dx, dy) = ((x - AT.0).abs(), (y - AT.1).abs());
        match look {
            Look::Fault => {
                let d = (dx * dx + dy * dy).sqrt();
                (d <= 13.0, d <= 13.0 + GAP)
            }
            Look::Closed => (dx <= 17.0 && dy <= 6.0, dx <= 17.0 + GAP && dy <= 6.0 + GAP),
            Look::Up | Look::Wait | Look::Off => (false, false),
        }
    }

    /// Точка внутри массы знака: в корпусе и не в лазу. Лаз сквозной, поэтому он
    /// именно вычитается — заглушка своим цветом сделала бы из марки запрещённый
    /// вариант с белым кружком.
    fn inside(x: f32, y: f32) -> bool {
        let dx = (x - 50.0).abs() - (50.0 - CORNER);
        let dy = (y - 50.0).abs() - (50.0 - CORNER);
        // Скругление считается только в углу — там, где точка вышла за прямые
        // кромки сразу по обеим осям; во всех остальных местах корпус прямой.
        let corpus = dx <= 0.0 || dy <= 0.0 || (dx * dx + dy * dy).sqrt() <= CORNER;
        let hx = x - HOLE_AT.0;
        let hy = y - HOLE_AT.1;
        corpus && (hx * hx + hy * hy).sqrt() > HOLE
    }
    fn build_menu(status: Option<&Status>) -> Result<Menu, tray_icon::menu::Error> {
        use core_ipc::t;
        let (title, detail) = words(status, true);
        let menu = Menu::new();
        menu.append(&MenuItem::new(title, false, None))?;
        menu.append(&MenuItem::new(detail, false, None))?;
        menu.append(&PredefinedMenuItem::separator())?;
        if let Some(s) = status {
            if !s.profiles.is_empty() {
                let profiles = Submenu::new(t("Профиль"), true);
                for profile in &s.profiles {
                    let name = &profile.name;
                    profiles.append(&CheckMenuItem::with_id(
                        format!("profile:{name}"),
                        name.replace('&', "&&"),
                        true,
                        s.profile.as_ref() == Some(name),
                        None,
                    ))?;
                }
                menu.append(&profiles)?;
            }
            let on = s.tunnel != Tunnel::Off;
            let toggle = match (on, s.scope) {
                (true, Scope::All | Scope::Split) => {
                    t("Выключить — компьютер пойдёт в сеть напрямую")
                }
                (true, Scope::Whitelist | Scope::None) => t("Выключить — сеть откроется всем"),
                (false, _) => t("Включить приватный режим"),
            };
            menu.append(&MenuItem::with_id(
                "toggle",
                toggle,
                on || !s.profiles.is_empty(),
                None,
            ))?;
            menu.append(&PredefinedMenuItem::separator())?;
        }
        menu.append(&MenuItem::with_id("open", t("Открыть окно"), true, None))?;
        menu.append(&MenuItem::with_id("settings", t("Настройки"), true, None))?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&MenuItem::with_id("quit", t("Выйти из окна"), true, None))?;
        Ok(menu)
    }
}

#[cfg(windows)]
pub(super) use native::{
    Tray, activate_flyout, foreground_window, hide, position, raise, second_instance, system_menu,
};

#[cfg(not(windows))]
pub(super) struct Tray;

#[cfg(not(windows))]
impl Tray {
    pub(super) fn new(_win: &Window, _tx: async_channel::Sender<Event>) -> Option<Self> {
        None
    }
    pub(super) fn update(&mut self, _status: Option<&Status>, _hidden: bool) {}
}

#[cfg(not(windows))]
pub(super) fn second_instance() -> bool {
    false
}

#[cfg(not(windows))]
pub(super) fn hide(win: &Window) {
    win.minimize_window();
}

#[cfg(not(windows))]
pub(super) fn raise(win: &Window) {
    win.activate_window();
}

#[cfg(not(windows))]
pub(super) fn position(_win: &Window, _x: i32, _y: i32) {}

#[cfg(not(windows))]
pub(super) fn system_menu(_win: &Window, _at_cursor: bool) {}
