use super::*;

fn language(code: &str) -> &'static str {
    match code.to_ascii_uppercase().as_str() {
        "NL" => "nl-NL,nl,en-US,en",
        "DE" => "de-DE,de,en-US,en",
        "FR" => "fr-FR,fr,en-US,en",
        "ES" => "es-ES,es,en-US,en",
        "IT" => "it-IT,it,en-US,en",
        "PL" => "pl-PL,pl,en-US,en",
        "SE" => "sv-SE,sv,en-US,en",
        "FI" => "fi-FI,fi,en-US,en",
        "TR" => "tr-TR,tr,en-US,en",
        "RU" => "ru-RU,ru,en-US,en",
        "UA" => "uk-UA,uk,en-US,en",
        "JP" => "ja-JP,ja,en-US,en",
        "US" => "en-US,en",
        "GB" => "en-GB,en",
        "CA" => "en-CA,en",
        "CH" => "de-CH,de,en-US,en",
        _ => "en-US,en",
    }
}
fn zone(code: &str) -> &'static str {
    match code.to_ascii_uppercase().as_str() {
        "NL" => "Europe/Amsterdam",
        "DE" => "Europe/Berlin",
        "FR" => "Europe/Paris",
        "ES" => "Europe/Madrid",
        "IT" => "Europe/Rome",
        "PL" => "Europe/Warsaw",
        "SE" => "Europe/Stockholm",
        "FI" => "Europe/Helsinki",
        "NO" => "Europe/Oslo",
        "DK" => "Europe/Copenhagen",
        "AT" => "Europe/Vienna",
        "CH" => "Europe/Zurich",
        "BE" => "Europe/Brussels",
        "CZ" => "Europe/Prague",
        "GB" => "Europe/London",
        "IE" => "Europe/Dublin",
        "PT" => "Europe/Lisbon",
        "TR" => "Europe/Istanbul",
        "RU" => "Europe/Moscow",
        "UA" => "Europe/Kyiv",
        "LV" => "Europe/Riga",
        "LT" => "Europe/Vilnius",
        "EE" => "Europe/Tallinn",
        "RO" => "Europe/Bucharest",
        "BG" => "Europe/Sofia",
        "RS" => "Europe/Belgrade",
        "GE" => "Asia/Tbilisi",
        "AM" => "Asia/Yerevan",
        "KZ" => "Asia/Almaty",
        "AE" => "Asia/Dubai",
        "IL" => "Asia/Jerusalem",
        "IN" => "Asia/Kolkata",
        "SG" => "Asia/Singapore",
        "HK" => "Asia/Hong_Kong",
        "JP" => "Asia/Tokyo",
        "KR" => "Asia/Seoul",
        "US" => "America/New_York",
        "CA" => "America/Toronto",
        "BR" => "America/Sao_Paulo",
        "AU" => "Australia/Sydney",
        _ => "UTC",
    }
}

use crate::browser_icon;
use core_ipc::{BrowserWindowIcon, Engine};
use rand::seq::IteratorRandom;

#[cfg(all(windows, target_arch = "x86_64"))]
use crate::helium::{self, Progress};

const MANAGED_HELIUM: bool = cfg!(all(windows, target_arch = "x86_64"));

#[cfg(all(windows, target_arch = "x86_64"))]
#[derive(Default)]
enum HeliumState {
    #[default]
    Missing,
    Installing(Progress),
    Installed,
    Failed(String),
}

const ICON_POOL: &[(BrowserWindowIcon, &str)] = &[
    (BrowserWindowIcon::Window, "browserIconWindow"),
    (BrowserWindowIcon::Crosshair, "browserIconCrosshair"),
    (BrowserWindowIcon::Chart, "browserIconChart"),
    (BrowserWindowIcon::Terminal, "browserIconTerminal"),
    (BrowserWindowIcon::Compass, "browserIconCompass"),
    (BrowserWindowIcon::Pencil, "browserIconPencil"),
    (BrowserWindowIcon::Rocket, "browserIconRocket"),
    (BrowserWindowIcon::Sparkles, "browserIconSparkles"),
    (BrowserWindowIcon::ArrowUpRight, "browserIconArrow"),
    (BrowserWindowIcon::Atom, "browserIconAtom"),
    (BrowserWindowIcon::Orbit, "browserIconOrbit"),
    (BrowserWindowIcon::Telescope, "browserIconTelescope"),
    (BrowserWindowIcon::FlaskConical, "browserIconFlaskConical"),
    (BrowserWindowIcon::Wind, "browserIconWind"),
    (BrowserWindowIcon::Zap, "browserIconZap"),
    (BrowserWindowIcon::PanelsTopLeft, "browserIconPanelsTopLeft"),
    (BrowserWindowIcon::Box, "browserIconBox"),
    (BrowserWindowIcon::Layers, "browserIconLayers"),
    (BrowserWindowIcon::Grid2x2, "browserIconGrid2x2"),
    (BrowserWindowIcon::CodeXml, "browserIconCodeXml"),
    (BrowserWindowIcon::Cpu, "browserIconCpu"),
    (BrowserWindowIcon::Flame, "browserIconFlame"),
    (BrowserWindowIcon::Shield, "browserIconShield"),
    (BrowserWindowIcon::LockKeyhole, "browserIconLockKeyhole"),
    (BrowserWindowIcon::Fingerprint, "browserIconFingerprint"),
    (BrowserWindowIcon::Globe, "browserIconGlobe"),
    (BrowserWindowIcon::Mountain, "browserIconMountain"),
    (BrowserWindowIcon::Leaf, "browserIconLeaf"),
    (BrowserWindowIcon::Moon, "browserIconMoon"),
    (BrowserWindowIcon::Sun, "browserIconSun"),
    (BrowserWindowIcon::Cloud, "browserIconCloud"),
    (BrowserWindowIcon::Waves, "browserIconWaves"),
    (BrowserWindowIcon::Feather, "browserIconFeather"),
    (BrowserWindowIcon::Star, "browserIconStar"),
    (BrowserWindowIcon::Diamond, "browserIconDiamond"),
    (BrowserWindowIcon::Hexagon, "browserIconHexagon"),
];

const ICON_COLORS: &[u32] = &[
    0x4c8dff, 0x8469ec, 0xd76abc, 0xe76972, 0xe9854b, 0xe2b947, 0x4ab38b, 0x5cb7c8,
];

fn starter_icons(engine: Engine) -> [BrowserWindowIcon; 6] {
    use BrowserWindowIcon::*;
    match engine {
        Engine::Helium => [Sparkles, Orbit, Atom, Rocket, FlaskConical, Wind],
        Engine::Chromium => [Window, Terminal, Grid2x2, Layers, CodeXml, Cpu],
        Engine::Firefox => [Flame, Shield, Fingerprint, Compass, Globe, LockKeyhole],
    }
}

use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct State {
    draft: Option<BrowserProfile>,
    editing: bool,
    editing_generation: u64,
    saving: bool,
    tag: Option<String>,
    trash_open: bool,
    chooser: Option<&'static str>,
    choice_cursor: Option<usize>,
    choice_scroll: ScrollHandle,
    visible_choices: Vec<String>,
    purging: BTreeSet<String>,
    starting: BTreeSet<String>,
    #[cfg(all(windows, target_arch = "x86_64"))]
    helium: HeliumState,
    #[cfg(all(windows, target_arch = "x86_64"))]
    helium_queue: BTreeSet<String>,
    advanced: bool,
    icon_picker_open: bool,
    icon_picker_button: Option<FocusHandle>,
    importing_icon: bool,
    icon_import_failed: bool,
    form_scroll: ScrollHandle,
    menu: Option<(Point<Pixels>, BrowserProfile, bool)>,
    purge_armed: Option<String>,
    menu_armed: bool,
}

impl State {
    pub(super) fn new(demo: bool) -> Self {
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        let _ = demo;
        Self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            helium: if !demo && helium::installed().is_some() {
                HeliumState::Installed
            } else {
                HeliumState::Missing
            },
            ..Default::default()
        }
    }
}

fn new_engine() -> Engine {
    if MANAGED_HELIUM {
        Engine::Helium
    } else {
        Engine::Chromium
    }
}

fn seed(profile: &BrowserProfile) -> &str {
    if profile.icon.is_empty() {
        &profile.name
    } else {
        &profile.icon
    }
}

fn roll() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{:x}{:x}",
        time.as_nanos(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

fn avatar_hash(profile: &BrowserProfile) -> (u32, u32) {
    let (mut h1, mut h2) = (0xdeadbeefu32, 0x41c6ce57u32);
    for c in seed(profile).chars() {
        h1 = (h1 ^ c as u32).wrapping_mul(2654435761);
        h2 = (h2 ^ c as u32).wrapping_mul(1597334677);
    }
    h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2246822507) ^ (h2 ^ (h2 >> 13)).wrapping_mul(3266489909);
    h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2246822507) ^ (h1 ^ (h1 >> 13)).wrapping_mul(3266489909);
    (h1, h2)
}

fn hue(profile: &BrowserProfile) -> u32 {
    let (h1, h2) = avatar_hash(profile);
    h1.to_le_bytes()
        .iter()
        .chain(h2.to_le_bytes().iter())
        .map(|b| u32::from(*b))
        .sum::<u32>()
        % 360
}

fn oklch(l: f64, c: f64, h: u32) -> u32 {
    let rad = f64::from(h).to_radians();
    let (a, b) = (c * rad.cos(), c * rad.sin());
    let lms = [
        (l + 0.3963377774 * a + 0.2158037573 * b).powi(3),
        (l - 0.1055613458 * a - 0.0638541728 * b).powi(3),
        (l - 0.0894841775 * a - 1.291485548 * b).powi(3),
    ];
    let [l, m, s] = lms;
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ]
    .into_iter()
    .fold(0, |acc, v| {
        let gamma = if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.powf(1. / 2.4) - 0.055
        };
        (acc << 8) | (gamma.clamp(0., 1.) * 255.).round() as u32
    })
}

fn color(profile: &BrowserProfile) -> u32 {
    profile
        .icon_color
        .filter(|&rgb| rgb <= 0xffffff)
        .unwrap_or_else(|| oklch(0.7, 0.2, (hue(profile) + 40) % 360))
}

fn displayed_symbol(profile: &BrowserProfile) -> BrowserWindowIcon {
    if profile.window_icon != BrowserWindowIcon::Lucide {
        return profile.window_icon;
    }
    let [_, r, g, b] = color(profile).to_be_bytes();
    let glyph = core_apps::BrowserGlyph::for_color((r, g, b));
    ICON_POOL
        .iter()
        .find_map(|&(symbol, _)| {
            (desktop_commands::browser_glyph(symbol) == Some(glyph)).then_some(symbol)
        })
        .expect("В пуле есть исходные символы")
}

fn set_icon_color(profile: &mut BrowserProfile, rgb: u32) {
    // У старых профилей символ зависел от цвета. Закрепляем его перед перекраской.
    profile.window_icon = displayed_symbol(profile);
    profile.icon_color = Some(rgb);
}

fn randomize_color(profile: &mut BrowserProfile) {
    let current = color(profile);
    let rgb = ICON_COLORS
        .iter()
        .copied()
        .filter(|&candidate| candidate != current)
        .choose(&mut rand::rng())
        .expect("В палитре больше одного цвета");
    set_icon_color(profile, rgb);
}

fn randomize_icon(profile: &mut BrowserProfile, current: Option<BrowserWindowIcon>) {
    profile.window_icon = starter_icons(profile.engine)
        .into_iter()
        .filter(|&candidate| Some(candidate) != current)
        .choose(&mut rand::rng())
        .expect("В пуле больше одной иконки");
    profile.custom_icon = None;
    randomize_color(profile);
}

fn avatar(profile: &BrowserProfile, size: f32) -> Div {
    use std::{cell::RefCell, collections::VecDeque, sync::Arc};
    type BitmapKey = (u32, BrowserWindowIcon, core_apps::BrowserIconShape);
    thread_local! {
        static BITMAPS: RefCell<VecDeque<(BitmapKey, Option<String>, Arc<RenderImage>)>> = const { RefCell::new(VecDeque::new()) };
    }
    let color = color(profile);
    let symbol = profile.window_icon;
    let shape = desktop_commands::browser_icon_shape(engine(profile.engine));
    let key = (color, symbol, shape);
    let imported = profile
        .custom_icon
        .as_deref()
        .filter(|value| value.len() <= browser_icon::MAX_STORED);
    let bitmap = BITMAPS.with_borrow_mut(|cache| {
        if let Some(i) = cache
            .iter()
            .position(|(cached, saved, _)| (*cached, saved.as_deref()) == (key, imported))
        {
            let item = cache.remove(i).unwrap();
            let result = item.2.clone();
            cache.push_back(item);
            return Some(result);
        }
        let [_, r, g, b] = color.to_be_bytes();
        let mut pixels = imported
            .and_then(browser_icon::stored)
            .map(image::RgbaImage::into_raw)
            .unwrap_or_else(|| {
                core_apps::browser_icon_rgba(
                    (r, g, b),
                    desktop_commands::browser_glyph(symbol),
                    shape,
                    64,
                )
            });
        // GPUI принимает BGRA напрямую. При смене иконки не нужно заново кодировать PNG.
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        let frame = image::RgbaImage::from_raw(64, 64, pixels).map(image::Frame::new)?;
        let source = Arc::new(RenderImage::new([frame]));
        if cache.len() >= 128 {
            cache.pop_front();
        }
        cache.push_back((key, imported.map(str::to_owned), source.clone()));
        Some(source)
    });
    div()
        .size(px(size))
        .flex_none()
        .when_some(bitmap, |d, bitmap| d.child(img(bitmap).size_full()))
}

fn engine_name(engine: Engine) -> &'static str {
    match engine {
        Engine::Chromium => "Chromium",
        Engine::Firefox => "Firefox",
        Engine::Helium => "Helium",
    }
}

fn engine_icon(engine: Engine, size: f32) -> Div {
    use std::sync::{Arc, LazyLock};
    static ICONS: LazyLock<[Arc<Image>; 3]> = LazyLock::new(|| {
        [
            include_bytes!("../assets/browser-engines/helium.png").as_slice(),
            include_bytes!("../assets/browser-engines/chromium.png").as_slice(),
            include_bytes!("../assets/browser-engines/firefox.png").as_slice(),
        ]
        .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())))
    });
    let index = match engine {
        Engine::Helium => 0,
        Engine::Chromium => 1,
        Engine::Firefox => 2,
    };
    div()
        .size(px(size))
        .flex_none()
        .child(img(ICONS[index].clone()).size_full())
}

fn engine(e: Engine) -> &'static str {
    match e {
        Engine::Chromium => "chromium",
        Engine::Firefox => "firefox",
        Engine::Helium => "helium",
    }
}

fn platform_token(platform: &str) -> &'static str {
    match platform {
        "macos" => "Macintosh; Intel Mac OS X 10_15_7",
        "linux" => "X11; Linux x86_64",
        _ => "Windows NT 10.0; Win64; x64",
    }
}

fn make_ua(platform: &str, version: u32) -> String {
    if platform.is_empty() {
        return String::new();
    }
    format!(
        "Mozilla/5.0 ({}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{version}.0.0.0 Safari/537.36",
        platform_token(platform)
    )
}

fn ua_platform(text: &str) -> &'static str {
    if text.is_empty() {
        return "";
    }
    if ua_version(text).is_none_or(|major| major == 0) {
        return "custom";
    }
    ["windows", "macos", "linux"]
        .into_iter()
        .find(|p| text.contains(platform_token(p)))
        .unwrap_or("custom")
}

fn ua_version(text: &str) -> Option<u32> {
    text.split_once("Chrome/")?
        .1
        .split('.')
        .next()?
        .parse()
        .ok()
}

fn mode(value: &str) -> &str {
    if value.is_empty() || value == "auto" {
        value
    } else {
        "custom"
    }
}

impl Shell {
    fn browse(
        &mut self,
        profile: BrowserProfile,
        color: String,
        helium: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let name = profile.name.clone();
        let had_route = self
            .status
            .as_ref()
            .is_some_and(|s| s.browsers.contains(&name));
        self.act_then(
            Request::Browse {
                profile: name.clone(),
            },
            cx,
            move |s, response, cx| {
                if s.demo {
                    s.browsers.starting.remove(&name);
                    cx.notify();
                    return;
                }
                let Some(Response::Proxy { port }) = response else {
                    s.browsers.starting.remove(&name);
                    if !matches!(response, Some(Response::Error { .. })) {
                        s.error = Some(s.t("serviceDown"));
                    }
                    cx.notify();
                    return;
                };
                let task = cx.background_executor().spawn(async move {
                    let result = open_browser(
                        port,
                        profile.name.clone(),
                        profile.ua,
                        profile.lang,
                        color,
                        profile.window_icon,
                        profile
                            .custom_icon
                            .as_deref()
                            .and_then(browser_icon::windows_icon),
                        profile.ephemeral,
                        engine(profile.engine).into(),
                        profile.timezone,
                        profile.compatibility,
                        helium,
                    );
                    if result.is_err() && profile.engine == Engine::Helium && !had_route {
                        let _ = core_ipc::call(&Request::BrowseStop {
                            profile: profile.name,
                        });
                    }
                    result
                });
                cx.spawn(async move |entity, cx| {
                    let result = task.await;
                    let _ = entity.update(cx, |s, cx| {
                        s.browsers.starting.remove(&name);
                        if let Err(error) = result {
                            s.error = Some(error);
                        }
                        cx.notify();
                    });
                })
                .detach();
            },
        );
    }

    fn purge_browser(&mut self, name: String, cx: &mut Context<Self>) {
        if self.demo {
            self.act(Request::PurgeBrowserProfile { name }, cx);
            return;
        }
        if !self.browsers.purging.insert(name.clone()) {
            return;
        }
        let profile = name.clone();
        let task = cx
            .background_executor()
            .spawn(async move { forget_browser(profile) });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, move |s, cx| match result {
                Ok(()) => {
                    s.act_then(
                        Request::PurgeBrowserProfile { name: name.clone() },
                        cx,
                        move |s, _, cx| {
                            s.browsers.purging.remove(&name);
                            cx.notify();
                        },
                    );
                }
                Err(error) => {
                    s.browsers.purging.remove(&name);
                    s.error = Some(error);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn browser_editor(
        &mut self,
        draft: BrowserProfile,
        editing: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.browsers.editing_generation = self.browsers.editing_generation.wrapping_add(1);
        self.browsers.editing = editing;
        self.browsers.advanced = false;
        self.browsers.icon_picker_open = false;
        self.browsers.icon_picker_button = Some(cx.focus_handle().tab_index(0));
        self.browsers.importing_icon = false;
        self.browsers.icon_import_failed = false;
        self.browsers.form_scroll = ScrollHandle::new();
        self.browsers.saving = false;
        self.browsers.menu = None;
        self.browsers.chooser = None;
        for (key, value) in [
            ("browser-name", draft.name.clone()),
            ("browser-ua", draft.ua.clone()),
            ("browser-lang", draft.lang.clone()),
            ("browser-zone", draft.timezone.clone()),
            ("browser-tags", draft.tags.join(", ")),
        ] {
            self.set_value(key, value, cx);
        }
        self.browsers.draft = Some(draft);
        if !editing {
            let _ = self.input("browser-name", self.t("browserNamePlaceholder"), cx);
            self.focus_input("browser-name", win, cx);
        }
        cx.notify();
    }

    fn browser_code(&self, node: &str) -> String {
        self.status
            .as_ref()
            .and_then(|s| s.probes.iter().find(|p| p.name == node))
            .and_then(|p| p.code.clone())
            .unwrap_or_default()
    }

    fn browser_profile(&self, cx: &App) -> Option<BrowserProfile> {
        let mut profile = self.browsers.draft.clone()?;
        if !self.browsers.editing {
            profile.name = self.value("browser-name", cx);
        }
        profile.ua = self.value("browser-ua", cx);
        if mode(&profile.lang) == "custom" {
            profile.lang = self.value("browser-lang", cx);
        }
        if mode(&profile.timezone) == "custom" {
            profile.timezone = self.value("browser-zone", cx);
        }
        let mut seen = BTreeSet::new();
        profile.tags = self
            .value("browser-tags", cx)
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty() && seen.insert(tag.to_lowercase()))
            .map(str::to_owned)
            .collect();
        Some(profile)
    }

    fn browser_conflict(&self, name: &str) -> (bool, bool) {
        self.status
            .as_ref()
            .filter(|_| !self.browsers.editing)
            .map_or((false, false), |s| {
                (
                    s.browser_profiles.iter().any(|p| p.name == name.trim()),
                    s.browser_trash
                        .iter()
                        .any(|p| p.profile.name == name.trim()),
                )
            })
    }

    fn save_browser(&mut self, cx: &mut Context<Self>) {
        let Some(mut profile) = self.browser_profile(cx) else {
            return;
        };
        let (taken, trashed) = self.browser_conflict(&profile.name);
        if profile.name.trim().is_empty()
            || profile.node.is_empty()
            || taken
            || trashed
            || self.browsers.saving
            || self.browsers.importing_icon
        {
            return;
        }
        profile.name = profile.name.trim().to_owned();
        self.browsers.saving = true;
        let generation = self.browsers.editing_generation;
        self.act_then(
            Request::SetBrowserProfile { profile },
            cx,
            move |s, r, cx| {
                if s.browsers.editing_generation == generation {
                    s.browsers.saving = false;
                    if r.is_some_and(|r| !matches!(r, Response::Error { .. })) {
                        s.browsers.draft = None;
                    }
                }
                cx.notify();
            },
        );
    }

    fn open_browser_profile(&mut self, profile: BrowserProfile, cx: &mut Context<Self>) {
        if profile.engine == Engine::Helium && !MANAGED_HELIUM {
            self.error = Some(self.t("browserHeliumUnavailable"));
            cx.notify();
            return;
        }
        if !self.browsers.starting.insert(profile.name.clone()) {
            return;
        }
        self.error = None;
        cx.notify();
        #[cfg(all(windows, target_arch = "x86_64"))]
        if profile.engine == Engine::Helium {
            if let Some(path) = (!self.demo).then(helium::installed).flatten() {
                self.browsers.helium = HeliumState::Installed;
                self.launch_browser_profile(profile, Some(path), cx);
            } else if self.demo && matches!(self.browsers.helium, HeliumState::Installed) {
                self.launch_browser_profile(profile, None, cx);
            } else {
                self.browsers.helium_queue.insert(profile.name);
                self.prepare_helium(cx);
            }
            return;
        }
        self.launch_browser_profile(profile, None, cx);
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    fn prepare_helium(&mut self, cx: &mut Context<Self>) {
        if matches!(self.browsers.helium, HeliumState::Installing(_)) {
            return;
        }
        self.browsers.helium = HeliumState::Installing(Progress::Preparing);
        cx.notify();
        let (tx, rx) = async_channel::unbounded();
        let demo = self.demo;
        let executor = cx.background_executor().clone();
        let task = executor.clone().spawn(async move {
            if demo {
                for progress in (0..=10)
                    .map(|n| Progress::Downloading(helium::SIZE * n / 10))
                    .chain([Progress::Verifying, Progress::Extracting])
                {
                    let _ = tx.send(progress).await;
                    executor.timer(std::time::Duration::from_millis(220)).await;
                }
                return Ok(std::path::PathBuf::new());
            }
            helium::ensure(|step| {
                let _ = tx.try_send(step);
            })
        });
        cx.spawn(async move |entity, cx| {
            while let Ok(step) = rx.recv().await {
                let _ = entity.update(cx, |s, cx| {
                    s.browsers.helium = HeliumState::Installing(step);
                    cx.notify();
                });
            }
            let result = task.await;
            let _ = entity.update(cx, |s, cx| {
                s.browsers.helium = match &result {
                    Ok(_) => HeliumState::Installed,
                    Err(error) => HeliumState::Failed(error.to_string()),
                };
                for name in std::mem::take(&mut s.browsers.helium_queue) {
                    let current = s
                        .status
                        .as_ref()
                        .and_then(|status| {
                            status.browser_profiles.iter().find(|p| {
                                p.name == name
                                    && p.engine == Engine::Helium
                                    && status.profiles.iter().any(|node| node.name == p.node)
                            })
                        })
                        .cloned();
                    if let (Ok(path), Some(profile)) = (&result, current) {
                        s.launch_browser_profile(profile, Some(path.clone()), cx);
                    } else {
                        s.browsers.starting.remove(&name);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn launch_browser_profile(
        &mut self,
        mut profile: BrowserProfile,
        helium: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let code = self.browser_code(&profile.node);
        if profile.lang == "auto" {
            profile.lang = language(&code).into();
        }
        if profile.timezone == "auto" {
            profile.timezone = zone(&code).into();
        }
        let color = format!("#{:06x}", color(&profile));
        self.browse(profile, color, helium, cx);
    }

    fn browser_new_button(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        self.btn(id, "", true)
            .child(icon("plus", 14., self.p.on_accent))
            .child(self.t("browserNew"))
            .on_click(cx.listener(|s, _, win, cx| {
                let mut draft = BrowserProfile {
                    engine: new_engine(),
                    lang: "auto".into(),
                    timezone: "auto".into(),
                    ..Default::default()
                };
                randomize_icon(&mut draft, None);
                s.browser_editor(draft, false, win, cx);
            }))
    }
    pub(super) fn browsers(&mut self, _win: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let (items, trash, nodes, open) = self
            .status
            .as_ref()
            .map(|s| {
                (
                    s.browser_profiles.clone(),
                    s.browser_trash.clone(),
                    s.profiles.clone(),
                    s.browsers.clone(),
                )
            })
            .unwrap_or_default();
        let mut body = col().p(px(12.)).gap(px(16.)).min_h(relative(1.));
        if nodes.is_empty() {
            body = body.child(self.list_empty(self.t("browserNeedsNode")));
        }
        let tags: BTreeSet<_> = items.iter().flat_map(|p| p.tags.iter().cloned()).collect();
        let active = self
            .browsers
            .tag
            .as_ref()
            .filter(|tag| tags.contains(*tag))
            .cloned();
        let mut tag_strip = None;
        if !tags.is_empty() {
            let mut filters = row().gap(px(2.)).p(px(2.)).flex_none();
            for (i, tag) in std::iter::once(None)
                .chain(tags.into_iter().map(Some))
                .enumerate()
            {
                let current = tag == active;
                filters = filters.child(
                    row()
                        .id(format!("browser-filter-{i}"))
                        .tab_index(0)
                        .focus_visible(move |s| s.border_1().border_color(p.accent))
                        .flex_none()
                        .h(px(26.))
                        .rounded(px(3.))
                        .px(px(12.))
                        .cursor_pointer()
                        .bg(if current {
                            p.control_hover
                        } else {
                            gpui::transparent_black()
                        })
                        .text_color(if current { p.ink } else { p.muted })
                        .hover(move |d| {
                            d.bg(if current { p.control_hover } else { p.hover })
                                .text_color(p.ink)
                        })
                        .child(tag.clone().unwrap_or_else(|| self.t("browserTagsAll")))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.browsers.tag = tag.clone();
                            cx.notify();
                        })),
                );
            }
            tag_strip = Some(
                div()
                    .id("browser-tag-strip")
                    .w_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .child(filters),
            );
        }
        let q = self.value("browser-search", cx).trim().to_lowercase();
        let mut list = col().mx(px(-6.));
        let mut matched = 0;
        for (i, item) in items.iter().enumerate() {
            if active.as_ref().is_some_and(|tag| !item.tags.contains(tag))
                || ![&item.name, &item.node]
                    .into_iter()
                    .map(String::as_str)
                    .chain(item.tags.iter().map(String::as_str))
                    .chain([engine_name(item.engine)])
                    .any(|x| x.to_lowercase().contains(&q))
            {
                continue;
            }
            matched += 1;
            let live = open.contains(&item.name);
            let starting = self.browsers.starting.contains(&item.name);
            #[cfg(all(windows, target_arch = "x86_64"))]
            let downloading = self.browsers.helium_queue.contains(&item.name);
            #[cfg(not(all(windows, target_arch = "x86_64")))]
            let downloading = false;
            let gone = !nodes.iter().any(|n| n.name == item.node);
            let profile = item.clone();
            let right = item.clone();
            let actions = item.clone();
            let mut tags = row().min_w_0().gap(px(4.)).overflow_hidden();
            for tag in &item.tags {
                tags = tags.child(
                    div()
                        .flex_none()
                        .rounded_full()
                        .px(px(8.))
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .bg(p.hover)
                        .child(tag.clone()),
                );
            }
            let code = self.browser_code(&item.node);
            let (flag, node) = flyout::profile_label(&item.node, Some(&code));
            let (own_flag, node) = flyout::profile_label(&node, None);
            list = list.child(
                row()
                    .id(("browser-row", i))
                    .relative()
                    .min_h(px(48.))
                    .gap(px(10.))
                    .pl(px(10.))
                    .pr(px(4.))
                    .rounded(px(4.))
                    .when(live, |d| {
                        d.bg(p.press).child(
                            div()
                                .absolute()
                                .left_0()
                                .h(px(26.))
                                .w(px(2.))
                                .rounded_full()
                                .bg(p.open),
                        )
                    })
                    .hover(move |d| d.bg(p.hover))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            s.browsers.menu_armed = false;
                            s.browsers.menu = Some((e.position, right.clone(), live));
                            cx.notify();
                        }),
                    )
                    .child(avatar(item, 28.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                row()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id(("browser-name", i))
                                            .max_w(relative(0.7))
                                            .truncate()
                                            .when(live, |d| d.font_weight(FontWeight::SEMIBOLD))
                                            .tooltip(tip(item.name.clone()))
                                            .child(item.name.clone()),
                                    )
                                    .when(item.ephemeral, |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .text_size(px(12.))
                                                .text_color(p.muted)
                                                .child(self.t("browserOnceMark")),
                                        )
                                    })
                                    .child(tags),
                            )
                            .child(
                                row()
                                    .gap(px(8.))
                                    .overflow_hidden()
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .when(live, |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .text_color(p.open)
                                                .child(self.t("browserOpenState")),
                                        )
                                    })
                                    .child(
                                        row()
                                            .gap(px(4.))
                                            .flex_none()
                                            .child(engine_icon(item.engine, 13.))
                                            .child(engine_name(item.engine)),
                                    )
                                    .child(div().flex_none().text_color(p.faint).child("·"))
                                    .child(
                                        div()
                                            .id(("browser-node", i))
                                            .truncate()
                                            .when(gone, |d| d.text_color(p.fault))
                                            .tooltip(tip(if gone {
                                                self.t("browserNodeGone")
                                            } else {
                                                item.node.clone()
                                            }))
                                            .child(
                                                row()
                                                    .gap(px(4.))
                                                    .min_w_0()
                                                    .when_some(flag, |d, code| {
                                                        d.child(widgets::flag(&code, 12.))
                                                    })
                                                    .when_some(own_flag, |d, code| {
                                                        d.child(widgets::flag(&code, 12.))
                                                    })
                                                    .child(div().truncate().child(node)),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        self.btn(
                            format!("browser-open-{i}"),
                            self.t(if downloading {
                                "browserHeliumQueued"
                            } else if starting {
                                "browserStarting"
                            } else {
                                "browserOpen"
                            }),
                            false,
                        )
                        .tooltip(tip(if gone {
                            self.t("browserNodeGone")
                        } else {
                            self.tr("browserOpenHint", &[&item.node])
                        }))
                        .when(gone || starting, |d| d.opacity(0.4).tab_stop(false))
                        .when(!gone && !starting, |d| {
                            d.on_click(cx.listener(move |s, _, _, cx| {
                                s.open_browser_profile(profile.clone(), cx)
                            }))
                        }),
                    )
                    .child(
                        row()
                            .id(format!("browser-more-{i}"))
                            .tab_index(0)
                            .focus_visible(move |s| s.border_1().border_color(p.accent))
                            .size(px(32.))
                            .flex_none()
                            .justify_center()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.hover))
                            .when(self.browsers.menu.is_none(), |d| {
                                d.tooltip(tip(self.t("actions")))
                            })
                            .child(icon("more", 16., p.ink))
                            .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                                s.browsers.menu_armed = false;
                                s.browsers.menu = Some((e.position(), actions.clone(), live));
                                cx.notify();
                            })),
                    ),
            );
        }
        if items.is_empty() {
            body = body.child(
                col()
                    .my_auto()
                    .items_center()
                    .gap(px(12.))
                    .py(px(24.))
                    .child(self.list_empty(self.t("browserEmpty")))
                    .when(!nodes.is_empty(), |d| {
                        d.child(self.browser_new_button("browser-first", cx))
                    }),
            );
        } else if matched == 0 {
            body = body.child(self.list_empty(self.t("browserNoMatch")));
        } else {
            body = body.child(list);
        }
        if !trash.is_empty() {
            let mut section = col()
                .border_t_1()
                .border_color(p.edge)
                .pt(px(12.))
                .gap(px(4.))
                .child(
                    row()
                        .id("browser-trash")
                        .tab_index(0)
                        .focus_visible(move |s| s.border_1().border_color(p.accent))
                        .h(px(32.))
                        .gap(px(8.))
                        .px(px(8.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(move |d| d.bg(p.hover))
                        .child(if self.browsers.trash_open {
                            div().w(px(12.)).child("⌄")
                        } else {
                            icon("chevron", 12., p.muted)
                        })
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.t("browserTrash")),
                        )
                        .child(div().text_color(p.muted).child(trash.len().to_string()))
                        .tooltip(tip(self.t("browserTrashHint")))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.browsers.trash_open = !s.browsers.trash_open;
                            cx.notify();
                        })),
                );
            if self.browsers.trash_open {
                for (i, entry) in trash.into_iter().enumerate() {
                    let name = entry.profile.name.clone();
                    let restore = name.clone();
                    let purging = self.browsers.purging.contains(&name);
                    let date = chrono::DateTime::from_timestamp(entry.at as i64, 0)
                        .map(|d| d.with_timezone(&chrono::Local).format("%x").to_string())
                        .unwrap_or_default();
                    section = section.child(
                        row()
                            .min_h(px(44.))
                            .gap(px(10.))
                            .px(px(6.))
                            .rounded(px(4.))
                            .hover(move |d| d.bg(p.hover))
                            .child(avatar(&entry.profile, 28.).opacity(0.7))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().child(name.clone()))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(p.muted)
                                            .child(self.tr("browserTrashedAt", &[&date])),
                                    ),
                            )
                            .child(
                                self.btn(
                                    format!("browser-restore-{i}"),
                                    self.t("browserRestore"),
                                    false,
                                )
                                .border_0()
                                .bg(gpui::transparent_black())
                                .when(purging, |d| d.opacity(0.4).tab_stop(false))
                                .when(!purging, |d| {
                                    d.on_click(cx.listener(move |s, _, _, cx| {
                                        s.act(
                                            Request::RestoreBrowserProfile {
                                                name: restore.clone(),
                                            },
                                            cx,
                                        )
                                    }))
                                }),
                            )
                            .child(if self.browsers.purge_armed.as_ref() == Some(&name) {
                                let label = self.tr("browserPurge", &[&name]);
                                self.btn(
                                    format!("browser-purge-confirm-{i}"),
                                    self.t("browserPurgeAsk"),
                                    false,
                                )
                                .text_color(p.fault)
                                .tooltip(tip(label))
                                .on_hover(cx.listener(|s, inside: &bool, _, cx| {
                                    if !*inside && s.browsers.purge_armed.take().is_some() {
                                        cx.notify();
                                    }
                                }))
                                .on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        s.browsers.purge_armed = None;
                                        s.purge_browser(name.clone(), cx);
                                        cx.notify();
                                    },
                                ))
                            } else {
                                self.danger_close(
                                    format!("browser-purge-{i}"),
                                    self.tr("browserPurge", &[&name]),
                                )
                                .when(purging, |d| d.opacity(0.4).tab_stop(false))
                                .when(!purging, |d| {
                                    d.on_click(cx.listener(move |s, _, _, cx| {
                                        s.browsers.purge_armed = Some(name.clone());
                                        cx.notify();
                                    }))
                                })
                            }),
                    );
                }
            }
            body = body.child(section);
        }
        let tools = row().when(!nodes.is_empty(), |d| {
            d.child(self.browser_new_button("browser-new", cx))
        });
        let search = (!items.is_empty()).then(|| {
            row()
                .h(px(41.))
                .flex_none()
                .border_b_1()
                .border_color(p.edge)
                .child(
                    self.list_search("browser-search", "browserSearch", cx)
                        .flex_1()
                        .min_w_0(),
                )
        });
        col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(self.panel_note(
                self.t("browsers"),
                if items.is_empty() {
                    String::new()
                } else {
                    items.len().to_string()
                },
                tools,
            ))
            .when_some(search, |d, search| d.child(search))
            .when_some(tag_strip, |d, strip| {
                d.child(div().px(px(12.)).child(strip))
            })
            .when(MANAGED_HELIUM, |d| {
                d.child(div().px(px(12.)).pt(px(10.)).child(self.helium_status(cx)))
            })
            .child(
                div()
                    .id("browser-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
    }

    fn browser_major(&self) -> Option<u32> {
        if self.demo {
            Some(131)
        } else {
            installed_major()
        }
    }
    fn browser_pick(&mut self, field: &'static str, value: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.browsers.draft.as_ref() else {
            return;
        };
        let code = self.browser_code(&profile.node);
        let ua = self.value("browser-ua", cx);
        let major = self.browser_major().unwrap_or(131);
        let profile = self.browsers.draft.as_mut().unwrap();
        match field {
            "node" => profile.node = value.into(),
            "language" if mode(&profile.lang) != value => {
                profile.lang = if value == "custom" {
                    language(&code)
                } else {
                    value
                }
                .into();
                let text = profile.lang.clone();
                self.set_value("browser-lang", text, cx);
            }
            "zone" if mode(&profile.timezone) != value => {
                profile.timezone = if value == "custom" {
                    zone(&code)
                } else {
                    value
                }
                .into();
                let text = profile.timezone.clone();
                self.set_value("browser-zone", text, cx);
            }
            "platform" => {
                if let Some(ua) = change_ua_platform(&ua, value, major) {
                    self.set_value("browser-ua", ua, cx);
                }
            }
            "version" => {
                if let Ok(major) = value.parse() {
                    self.set_value("browser-ua", make_ua(ua_platform(&ua), major), cx);
                }
            }
            _ => {}
        }
        self.browsers.chooser = None;
        cx.notify();
    }

    fn browser_select(
        &mut self,
        key: &'static str,
        value: &str,
        items: Vec<(String, String)>,
        fallback: String,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.p;
        let opened = self.browsers.chooser == Some(key);
        let label = items
            .iter()
            .find(|(id, _)| id == value)
            .map(|(_, label)| label.clone())
            .unwrap_or(fallback);
        let button = row()
            .id(format!("browser-pick-{key}"))
            .h(px(36.))
            .justify_between()
            .gap(px(8.))
            .px(px(10.))
            .border_1()
            .border_color(p.edge)
            .bg(p.surface2)
            .rounded(px(4.))
            .child(div().min_w_0().truncate().child(label))
            .child(div().text_color(p.muted).child("⌄"))
            .when(!enabled, |d| d.opacity(0.5))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .tab_index(0)
                    .focus_visible(move |s| s.border_color(p.accent))
                    .hover(move |d| d.border_color(p.strong))
                    .on_click(cx.listener(move |s, e: &ClickEvent, win, cx| {
                        if matches!(e, ClickEvent::Keyboard(_))
                            && s.browsers.chooser == Some(key)
                            && let Some(value) = s
                                .browsers
                                .choice_cursor
                                .and_then(|i| s.browsers.visible_choices.get(i))
                                .cloned()
                        {
                            s.browser_pick(key, &value, cx);
                            return;
                        }
                        s.browsers.chooser = (s.browsers.chooser != Some(key)).then_some(key);
                        s.browsers.choice_cursor = None;
                        s.browsers.choice_scroll = ScrollHandle::new();
                        if key == "node" && s.browsers.chooser.is_some() {
                            let _ = s.input("browser-node-search", s.t("connsFind"), cx);
                            s.set_value("browser-node-search", "", cx);
                            s.focus_input("browser-node-search", win, cx);
                        }
                        cx.notify();
                    }))
            });
        let mut out = col()
            .id(format!("browser-select-wrap-{key}"))
            .min_w_0()
            .gap(px(4.))
            .child(button)
            .when(opened, |d| {
                d.on_mouse_down_out(cx.listener(move |s, _, _, cx| {
                    if s.browsers.chooser == Some(key) {
                        s.browsers.chooser = None;
                        cx.notify();
                    }
                }))
            });
        if opened {
            if key == "node" {
                out = out.child(self.list_search("browser-node-search", "connsFind", cx));
            }
            let query = if key == "node" {
                self.value("browser-node-search", cx).trim().to_lowercase()
            } else {
                String::new()
            };
            let items: Vec<_> = items
                .into_iter()
                .filter(|(_, label)| query.is_empty() || label.to_lowercase().contains(&query))
                .collect();
            self.browsers.visible_choices = items.iter().map(|(id, _)| id.clone()).collect();
            let cursor = self.browsers.choice_cursor;
            let mut list = div()
                .id(format!("browser-choices-{key}"))
                .track_scroll(&self.browsers.choice_scroll)
                .max_h(px(180.))
                .overflow_y_scroll()
                .border_1()
                .border_color(p.edge)
                .bg(p.surface2)
                .rounded(px(4.));
            for (i, (id, label)) in items.into_iter().enumerate() {
                let selected = cursor.map_or(id == value, |cursor| cursor == i);
                list = list.child(
                    div()
                        .id(("browser-pick-option", i))
                        .tab_index(0)
                        .focus_visible(move |s| s.border_1().border_color(p.accent))
                        .px(px(10.))
                        .py(px(6.))
                        .truncate()
                        .cursor_pointer()
                        .when(selected, |d| d.bg(p.press))
                        .hover(move |d| d.bg(p.hover))
                        .child(label)
                        .on_click(cx.listener(move |s, _, _, cx| s.browser_pick(key, &id, cx))),
                );
            }
            out = out.child(list);
        }
        div().child(out)
    }

    fn browser_field(
        &self,
        glyph: &str,
        label: &str,
        hint: String,
        inner: impl IntoElement,
    ) -> Div {
        col()
            .gap(px(4.))
            .min_w_0()
            .child(
                row()
                    .gap(px(6.))
                    .child(icon(glyph, 14., self.p.muted))
                    .child(self.t(label)),
            )
            .child(inner)
            .when(!hint.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(self.p.muted)
                        .child(hint),
                )
            })
    }

    #[cfg(not(all(windows, target_arch = "x86_64")))]
    fn helium_status(&self, _: &mut Context<Self>) -> Div {
        div()
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    fn helium_status(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let mut fraction = None;
        let mut detail = None;
        let (label, tone, action) = match &self.browsers.helium {
            HeliumState::Missing => (
                self.tr(
                    "browserHeliumMissing",
                    &[&(helium::SIZE as f64 / 1048576.).round()],
                ),
                p.muted,
                Some("browserHeliumDownload"),
            ),
            HeliumState::Installing(step) => {
                let label =
                    match step {
                        Progress::Preparing => self.t("browserHeliumPreparing"),
                        Progress::Downloading(bytes) => {
                            let part = *bytes as f64 / helium::SIZE as f64;
                            fraction = Some(part as f32);
                            self.tr(
                                "browserHeliumProgress",
                                &[
                                    &((part * 100.).round() as u64)
                                        .min(if *bytes == helium::SIZE { 100 } else { 99 }),
                                    &format!("{:.1}", *bytes as f64 / 1048576.),
                                    &((helium::SIZE as f64 / 1048576.).round() as u64),
                                ],
                            )
                        }
                        Progress::Verifying => self.t("browserHeliumVerifying"),
                        Progress::Extracting => self.t("browserHeliumExtracting"),
                    };
                (label, p.accent, None)
            }
            HeliumState::Installed => (self.t("browserHeliumReady"), p.open, None),
            HeliumState::Failed(error) => {
                detail = Some(error.clone());
                (
                    self.t("browserHeliumFailed"),
                    p.fault,
                    Some("browserHeliumRetry"),
                )
            }
        };
        col()
            .flex_none()
            .gap(px(7.))
            .p(px(9.))
            .rounded(px(6.))
            .bg(p.well)
            .border_1()
            .border_color(p.edge)
            .child(
                row()
                    .gap(px(8.))
                    .child(engine_icon(Engine::Helium, 26.))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .gap(px(2.))
                            .child(
                                row()
                                    .gap(px(6.))
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Helium"))
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(p.muted)
                                            .child(helium::VERSION),
                                    ),
                            )
                            .child(div().text_size(px(12.)).text_color(tone).child(label)),
                    )
                    .when_some(action, |d, key| {
                        d.child(
                            self.btn("browser-helium-install", self.t(key), false)
                                .flex_none()
                                .on_click(cx.listener(|s, _, _, cx| s.prepare_helium(cx))),
                        )
                    }),
            )
            .when_some(fraction, |d, fraction| {
                d.child(
                    div()
                        .h(px(4.))
                        .bg(p.control)
                        .rounded_full()
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(fraction))
                                .bg(p.accent)
                                .rounded_full(),
                        ),
                )
            })
            .when_some(detail, |d, detail| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .id("browser-helium-error")
                        .truncate()
                        .tooltip(tip(detail.clone()))
                        .child(detail),
                )
            })
    }

    fn browser_section(&self, label: &str) -> Div {
        col().gap(px(9.)).child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(self.t(label)),
        )
    }

    fn browser_engines(&self, profile: &BrowserProfile, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let wide = self.width >= 650.;
        let mut options = row().items_stretch().gap(px(6.));
        let mut selected_copy = None;
        for (choice, summary, tradeoff) in [
            (
                Engine::Helium,
                "browserHeliumBenefit",
                "browserHeliumTradeoff",
            ),
            (
                Engine::Chromium,
                "browserChromiumBenefit",
                "browserChromiumTradeoff",
            ),
            (
                Engine::Firefox,
                "browserFirefoxBenefit",
                "browserFirefoxTradeoff",
            ),
        ] {
            let selected = choice == profile.engine;
            if choice == Engine::Helium && !MANAGED_HELIUM && !selected {
                continue;
            }
            let available = choice != Engine::Helium || MANAGED_HELIUM;
            let summary = self.t(summary);
            let tradeoff = self.t(if available {
                tradeoff
            } else {
                "browserHeliumUnavailable"
            });
            let copy = col()
                .gap(px(3.))
                .child(div().text_size(px(12.)).child(summary))
                .child(div().text_size(px(12.)).text_color(p.muted).child(tradeoff));
            let (inline_copy, below_copy) = if wide {
                (Some(copy), None)
            } else {
                (None, Some(copy))
            };
            if selected {
                selected_copy = below_copy;
            }
            let select = cx.listener(move |s, _, _, cx| {
                if let Some(draft) = s.browsers.draft.as_mut() {
                    draft.engine = choice;
                }
                s.browsers.chooser = None;
                cx.notify();
            });
            let card = col()
                .id(format!("browser-engine-option-{}", engine(choice)))
                .min_w_0()
                .flex_1()
                .gap(px(5.))
                .p(px(9.))
                .rounded(px(6.))
                .border_1()
                .border_color(if selected { p.accent } else { p.edge })
                .bg(if selected {
                    p.accent.opacity(0.09)
                } else {
                    p.tile
                })
                .when(available, |d| {
                    d.tab_index(0)
                        .cursor_pointer()
                        .focus_visible(move |d| d.border_color(p.accent))
                        .hover(move |d| d.border_color(p.accent))
                        .on_click(select)
                })
                .child(
                    if wide {
                        row().gap(px(7.))
                    } else {
                        col().items_center().gap(px(4.))
                    }
                    .child(engine_icon(choice, 23.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(wide, |d| d.flex_1())
                            .child(engine_name(choice)),
                    )
                    .when(wide, |d| {
                        d.child(
                            row()
                                .size(px(15.))
                                .justify_center()
                                .rounded_full()
                                .border_1()
                                .border_color(if selected { p.accent } else { p.strong })
                                .when(selected, |d| {
                                    d.child(div().size(px(7.)).rounded_full().bg(p.accent))
                                }),
                        )
                    }),
                )
                .when_some(inline_copy, |d, copy| d.child(copy));
            options = options.child(card);
        }
        let data_switched = self.browsers.editing
            && self.status.as_ref().is_some_and(|status| {
                status
                    .browser_profiles
                    .iter()
                    .any(|saved| saved.name == profile.name && saved.engine != profile.engine)
            });
        self.browser_section("browserEngine")
            .child(options)
            .when_some(selected_copy, |d, copy| {
                d.child(div().px(px(3.)).child(copy))
            })
            .when(profile.engine == Engine::Helium && MANAGED_HELIUM, |d| {
                d.child(self.helium_status(cx))
            })
            .when(data_switched, |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.wait)
                        .child(self.t("browserEngineData")),
                )
            })
    }

    fn pick_browser_icon_file(&mut self, cx: &mut Context<Self>) {
        let generation = self.browsers.editing_generation;
        self.browsers.importing_icon = true;
        self.browsers.icon_import_failed = false;
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.t("browserIconPick").into()),
        });
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let result = match pick.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => cx
                        .background_executor()
                        .spawn(async move { browser_icon::import(&path) })
                        .await
                        .map(Some)
                        .map_err(|_| ()),
                    None => Ok(None),
                },
                Ok(Ok(None)) => Ok(None),
                _ => Err(()),
            };
            let _ = entity.update(cx, |s, cx| {
                if s.browsers.editing_generation != generation {
                    return;
                }
                s.browsers.importing_icon = false;
                if let Some(draft) = s.browsers.draft.as_mut() {
                    match result {
                        Ok(Some(png)) => {
                            draft.custom_icon = Some(png);
                            s.browsers.icon_picker_open = false;
                        }
                        Ok(None) => {}
                        Err(()) => s.browsers.icon_import_failed = true,
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn close_browser_icon_picker(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.browsers.icon_picker_open = false;
        if let Some(button) = self.browsers.icon_picker_button.as_ref() {
            button.focus(win, cx);
        }
        cx.notify();
    }

    fn browser_icon_picker(
        &mut self,
        profile: &BrowserProfile,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.p;
        let busy = self.browsers.importing_icon;
        let current = profile
            .custom_icon
            .is_none()
            .then(|| displayed_symbol(profile));
        let suggested = starter_icons(profile.engine);
        let query = self.value("browser-icon-search", cx).trim().to_lowercase();
        let catalog: Vec<_> = ICON_POOL
            .iter()
            .copied()
            .filter(|&(symbol, label)| {
                if query.is_empty() {
                    !suggested.contains(&symbol)
                } else {
                    self.t(label).to_lowercase().contains(&query)
                        || symbol.as_str().replace('_', " ").contains(&query)
                }
            })
            .map(|(symbol, _)| symbol)
            .collect();
        let mut groups = Vec::with_capacity(2);
        if query.is_empty() {
            groups.push((
                Some(profile.engine),
                self.tr("browserIconSuggested", &[&engine_name(profile.engine)]),
                suggested.as_slice(),
            ));
        }
        groups.push((
            None,
            if query.is_empty() {
                self.t("browserIconOther")
            } else {
                String::new()
            },
            catalog.as_slice(),
        ));
        let mut list = col().gap(px(12.));
        let wide = self.width >= 520.;
        for (engine, label, symbols) in groups {
            let columns = if wide {
                6
            } else if engine.is_some() {
                3
            } else {
                4
            };
            let mut group = col().gap(px(6.)).when(!label.is_empty(), |d| {
                d.child(
                    row()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .when_some(engine, |d, e| d.child(engine_icon(e, 16.)))
                        .child(label),
                )
            });
            for chunk in symbols.chunks(columns) {
                let mut cards = row().gap(px(6.)).items_stretch();
                for &symbol in chunk {
                    let label = ICON_POOL
                        .iter()
                        .find_map(|&(candidate, label)| (candidate == symbol).then_some(label))
                        .expect("У символа из пула есть название");
                    let glyph = desktop_commands::browser_glyph(symbol)
                        .expect("У символа из пула есть контур");
                    let outline = glyph.outline_svg();
                    let selected = current == Some(symbol);
                    cards = cards.child(
                        col()
                            .id(format!("browser-icon-option-{}", symbol.as_str()))
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .justify_center()
                            .gap(px(4.))
                            .py(px(6.))
                            .px(px(3.))
                            .rounded(px(5.))
                            .bg(if selected { p.control } else { p.tile })
                            .border_1()
                            .border_color(if selected { p.accent } else { p.edge })
                            .text_size(px(11.))
                            .text_center()
                            .child(
                                svg()
                                    .data(outline.as_bytes())
                                    .size(px(22.))
                                    .text_color(if selected { p.accent } else { p.ink }),
                            )
                            .tooltip(tip(self.t(label)))
                            .child(div().w_full().truncate().child(self.t(label)))
                            .when(!busy, |d| {
                                d.tab_index(0)
                                    .cursor_pointer()
                                    .focus_visible(move |d| d.border_color(p.accent))
                                    .hover(move |d| d.bg(p.hover))
                                    .on_click(cx.listener(move |s, _, win, cx| {
                                        if let Some(draft) = s.browsers.draft.as_mut() {
                                            draft.window_icon = symbol;
                                            draft.custom_icon = None;
                                        }
                                        s.browsers.icon_import_failed = false;
                                        s.close_browser_icon_picker(win, cx);
                                    }))
                            }),
                    );
                }
                for _ in chunk.len()..columns {
                    cards = cards.child(div().flex_1().min_w_0());
                }
                group = group.child(cards);
            }
            list = list.child(group);
        }
        if catalog.is_empty() {
            list = list.child(
                div()
                    .py(px(8.))
                    .text_color(p.muted)
                    .child(self.t("browserIconEmpty")),
            );
        }
        let body = col()
            .gap(px(12.))
            .child(self.list_search("browser-icon-search", "browserIconSearch", cx))
            .child(
                div()
                    .id("browser-icon-catalog")
                    .h(px((self.height - 194.).clamp(90., 440.)))
                    .overflow_y_scroll()
                    .child(list),
            );
        let footer = col()
            .gap(px(6.))
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        self.btn("browser-icon-from-file", self.t("fromFile"), false)
                            .when(busy, |d| d.opacity(0.5).tab_stop(false))
                            .when(!busy, |d| {
                                d.on_click(cx.listener(|s, _, _, cx| s.pick_browser_icon_file(cx)))
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child("PNG, ICO"),
                    ),
            )
            .when(self.browsers.icon_import_failed, |d| {
                d.child(
                    div()
                        .text_color(p.fault)
                        .child(self.t("browserIconImportError")),
                )
            });
        self.dialog(
            self.t("browserIconPick"),
            520.,
            body,
            footer,
            cx,
            |s, win, cx| s.close_browser_icon_picker(win, cx),
        )
    }

    fn browser_appearance(&self, profile: &BrowserProfile, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let busy = self.browsers.importing_icon;
        let auto = self
            .btn("browser-icon-auto", self.t("browserIconAuto"), false)
            .when(busy, |d| d.opacity(0.5).tab_stop(false))
            .when(!busy, |d| {
                d.on_click(cx.listener(|s, _, _, cx| {
                    if let Some(draft) = s.browsers.draft.as_mut() {
                        let current = draft.custom_icon.is_none().then(|| displayed_symbol(draft));
                        randomize_icon(draft, current);
                    }
                    s.browsers.icon_picker_open = false;
                    s.browsers.icon_import_failed = false;
                    cx.notify();
                }))
            });
        let pick = self
            .btn("browser-icon-picker", self.t("browserIconPick"), false)
            .child(icon("chevron", 13., p.muted))
            .when_some(self.browsers.icon_picker_button.as_ref(), |d, button| {
                d.track_focus(button)
            })
            .when(busy, |d| d.opacity(0.5).tab_stop(false))
            .when(!busy, |d| {
                d.on_click(cx.listener(|s, _, win, cx| {
                    s.browsers.icon_picker_open = true;
                    s.browsers.chooser = None;
                    s.browsers.icon_import_failed = false;
                    let _ = s.input("browser-icon-search", s.t("browserIconSearch"), cx);
                    s.set_value("browser-icon-search", "", cx);
                    s.focus_input("browser-icon-search", win, cx);
                    cx.notify();
                }))
            });
        let picker = row()
            .gap(px(6.))
            .flex_wrap()
            .child(avatar(profile, 38.))
            .child(auto)
            .child(pick);

        let mut swatches = row().gap(px(5.)).flex_wrap();
        for value in std::iter::once(None).chain(ICON_COLORS.iter().copied().map(Some)) {
            let selected = value.is_some() && profile.icon_color == value;
            let tooltip = value.map_or_else(
                || self.t("browserIconColorRandom"),
                |rgb| format!("#{rgb:06X}"),
            );
            let mark = match value {
                Some(rgb) => div().size(px(16.)).rounded_full().bg(gpui::rgb(rgb)),
                None => icon("dice", 14., p.muted),
            };
            swatches = swatches.child(
                row()
                    .id((
                        "browser-icon-color",
                        value.map_or(0, |rgb| rgb as usize + 1),
                    ))
                    .size(px(25.))
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(if selected { p.accent } else { p.edge })
                    .tab_index(0)
                    .cursor_pointer()
                    .tooltip(tip(tooltip))
                    .focus_visible(move |d| d.border_color(p.accent))
                    .hover(move |d| d.bg(p.hover))
                    .child(mark)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(draft) = s.browsers.draft.as_mut() {
                            if let Some(rgb) = value {
                                set_icon_color(draft, rgb);
                            } else {
                                randomize_color(draft);
                            }
                        }
                        cx.notify();
                    })),
            );
        }
        let palette = col()
            .min_w_0()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(self.t("browserIconColor")),
            )
            .child(swatches);
        let controls = if self.width >= 650. {
            row().items_center()
        } else {
            col()
        }
        .gap(px(14.))
        .child(picker)
        .child(palette);

        self.browser_section("browserWindowIcon")
            .child(controls)
            .when(self.browsers.icon_import_failed, |d| {
                d.child(
                    div()
                        .text_color(p.fault)
                        .text_size(px(12.))
                        .child(self.t("browserIconImportError")),
                )
            })
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(self.t(if cfg!(windows) {
                        "browserIconReopen"
                    } else {
                        "browserIconListOnly"
                    })),
            )
    }

    fn browser_form(&mut self, profile: BrowserProfile, cx: &mut Context<Self>) -> AnyElement {
        let p = self.p;
        let editing = self.browsers.editing;
        let title = if editing {
            self.tr("browserEdit", &[&profile.name])
        } else {
            self.t("browserNew")
        };
        let (taken, trashed) = self.browser_conflict(&profile.name);
        let ready = !profile.name.trim().is_empty()
            && !profile.node.is_empty()
            && !taken
            && !trashed
            && !self.browsers.saving
            && !self.browsers.importing_icon;
        let name = if editing {
            div()
                .h(px(36.))
                .px(px(10.))
                .flex()
                .items_center()
                .text_color(p.muted)
                .bg(p.surface2)
                .rounded(px(4.))
                .border_1()
                .border_color(p.edge)
                .child(profile.name.clone())
        } else {
            self.input("browser-name", self.t("browserNamePlaceholder"), cx)
        };
        let name_hint = if editing {
            "browserNameLocked"
        } else if taken {
            "browserNameTaken"
        } else if trashed {
            "browserNameInTrash"
        } else {
            ""
        };
        let name_field = self
            .browser_field(
                "tag",
                "browserName",
                if name_hint.is_empty() {
                    String::new()
                } else {
                    self.t(name_hint)
                },
                name,
            )
            .flex_1();
        let nodes = self
            .status
            .as_ref()
            .map(|s| {
                s.profiles
                    .iter()
                    .map(|n| {
                        let label = if n.server.is_empty() {
                            n.name.clone()
                        } else {
                            format!("{} — {}", n.name, n.server)
                        };
                        (n.name.clone(), label)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let node_label = if profile.node.is_empty() {
            self.t("browserNodePick")
        } else {
            profile.node.clone()
        };
        let nodes = std::iter::once((String::new(), self.t("browserNodePick")))
            .chain(nodes)
            .collect();
        let node = self.browser_select("node", &profile.node, nodes, node_label, true, cx);
        let title_tools = self
            .btn("browser-close-editor", self.t("browserCancel"), false)
            .border_0()
            .bg(gpui::transparent_black())
            .on_click(cx.listener(|s, _, _, cx| {
                s.browsers.draft = None;
                cx.notify();
            }));
        let node_field = self.browser_field("server", "browserNode", String::new(), node);
        let identity = if self.width >= 650. {
            row()
                .items_start()
                .gap(px(12.))
                .child(name_field)
                .child(node_field.flex_1())
        } else {
            col().gap(px(8.)).child(name_field).child(node_field)
        };
        let tags = self.input("browser-tags", self.t("browserTagsPlaceholder"), cx);
        let mut essentials = col()
            .max_w(px(810.))
            .w_full()
            .mx_auto()
            .gap(px(15.))
            .child(identity)
            .child(self.browser_engines(&profile, cx))
            .child(self.browser_appearance(&profile, cx))
            .child(self.browser_field("tag", "browserTags", String::new(), tags));
        let advanced = self.browsers.advanced;
        essentials = essentials.child(
            row()
                .id("browser-advanced")
                .h(px(35.))
                .gap(px(7.))
                .px(px(8.))
                .tab_index(0)
                .cursor_pointer()
                .rounded(px(4.))
                .border_1()
                .border_color(p.edge)
                .focus_visible(move |d| d.border_color(p.accent))
                .hover(move |d| d.bg(p.hover))
                .child(icon(
                    if advanced { "expand" } else { "chevron" },
                    14.,
                    p.muted,
                ))
                .child(self.t("browserAdvanced"))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.browsers.advanced = !s.browsers.advanced;
                    s.browsers.chooser = None;
                    cx.notify();
                })),
        );
        let mut body = col().gap(px(10.)).p(px(10.)).bg(p.tile).rounded(px(6.));
        if advanced && profile.engine != Engine::Helium {
            body = body.child(self.browser_toggle(
                "browser-compatible",
                profile.compatibility,
                "browserCompatibility",
                "browserCompatibilityHint",
                |draft| draft.compatibility = !draft.compatibility,
                cx,
            ));
        }
        if advanced {
            let code = self.browser_code(&profile.node);
            if profile.engine == Engine::Chromium && !profile.compatibility {
                let platform = ua_platform(&profile.ua);
                let current = self.browser_major();
                let version = ua_version(&profile.ua);
                let mut platforms = vec![
                    (String::new(), self.t("browserPlatformReal")),
                    ("windows".into(), "Windows".into()),
                    ("macos".into(), "macOS".into()),
                    ("linux".into(), "Linux".into()),
                ];
                if platform == "custom" {
                    platforms.push(("custom".into(), self.t("browserPlatformCustom")));
                }
                let platform_select =
                    self.browser_select("platform", platform, platforms, String::new(), true, cx);
                let mut majors: BTreeSet<_> = (0..8)
                    .map(|n| current.unwrap_or(131).saturating_sub(n))
                    .collect();
                if let Some(v) = version {
                    majors.insert(v);
                }
                let versions = majors
                    .into_iter()
                    .rev()
                    .map(|v| (v.to_string(), format!("Chrome {v}")))
                    .collect();
                let version_select = self.browser_select(
                    "version",
                    &version.map(|v| v.to_string()).unwrap_or_default(),
                    versions,
                    "—".into(),
                    !matches!(platform, "" | "custom"),
                    cx,
                );
                let ua = self
                    .input("browser-ua", self.t("browserUa"), cx)
                    .id("browser-ua-field")
                    .tooltip(tip(self.t("browserUaField")))
                    .font_family("Geist Mono");
                let real = if cfg!(target_os = "macos") {
                    "macOS"
                } else if cfg!(target_os = "linux") {
                    "Linux"
                } else {
                    "Windows"
                };
                let real_id = if cfg!(target_os = "macos") {
                    "macos"
                } else if cfg!(target_os = "linux") {
                    "linux"
                } else {
                    "windows"
                };
                let random = self
                    .btn("browser-random-ua", self.t("browserRandom"), false)
                    .tooltip(tip(self.t("browserRandomHint")))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let nanos = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .subsec_nanos();
                        let platform = if matches!(platform, "" | "custom") {
                            real_id
                        } else {
                            platform
                        };
                        s.set_value(
                            "browser-ua",
                            make_ua(platform, current.unwrap_or(131).saturating_sub(nanos % 8)),
                            cx,
                        );
                        cx.notify();
                    }));
                let (random_inline, random_under) = if self.width < 540. {
                    (None, Some(random))
                } else {
                    (Some(random), None)
                };
                body = body.child(
                    col()
                        .p(px(10.))
                        .gap(px(8.))
                        .bg(p.control)
                        .rounded(px(6.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.muted)
                                .child(self.t("browserIdentity")),
                        )
                        .child(
                            row()
                                .items_end()
                                .gap(px(8.))
                                .child(
                                    self.browser_field(
                                        "screen",
                                        "browserPlatform",
                                        String::new(),
                                        platform_select,
                                    )
                                    .flex_1(),
                                )
                                .child(
                                    self.browser_field(
                                        "chip",
                                        "browserVersion",
                                        String::new(),
                                        version_select,
                                    )
                                    .flex_1(),
                                )
                                .when_some(random_inline, |d, b| d.child(b)),
                        )
                        .when_some(random_under, |d, b| d.child(row().justify_end().child(b)))
                        .child(ua)
                        .child(div().text_size(px(12.)).text_color(p.muted).child(
                            if platform.is_empty() {
                                current.map_or_else(
                                    || self.t("browserUaReal"),
                                    |v| self.tr("browserUaRealNow", &[&real, &v]),
                                )
                            } else {
                                self.t("browserUaSet")
                            },
                        ))
                        .when(
                            !matches!(platform, "" | "custom") && platform != real_id,
                            |d| {
                                d.child(
                                    row()
                                        .gap(px(6.))
                                        .text_size(px(12.))
                                        .text_color(p.wait)
                                        .child(icon("warn", 14., p.wait))
                                        .child(self.tr("browserMismatch", &[&real])),
                                )
                            },
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(self.t("browserUaHint")),
                        ),
                );
            }
            let lang_mode = self
                .browsers
                .draft
                .as_ref()
                .map(|d| mode(&d.lang).to_owned())
                .unwrap_or_default();
            let languages = vec![
                ("auto".into(), self.t("browserLangAuto")),
                (String::new(), self.t("browserLangSystem")),
                ("custom".into(), self.t("browserLangCustom")),
            ];
            let lang_select =
                self.browser_select("language", &lang_mode, languages, String::new(), true, cx);
            let lang_control =
                col()
                    .gap(px(4.))
                    .child(lang_select)
                    .when(lang_mode == "custom", |d| {
                        d.child(
                            self.input("browser-lang", String::new(), cx)
                                .font_family("Geist Mono"),
                        )
                    });
            body = body.child(self.browser_field(
                "speech",
                "browserLang",
                self.t("browserLangHint"),
                lang_control,
            ));
            if lang_mode == "auto" {
                let country = self
                    .status
                    .as_ref()
                    .and_then(|s| s.probes.iter().find(|probe| probe.name == profile.node))
                    .and_then(|probe| probe.country.as_ref());
                body = body.child(div().text_size(px(12.)).text_color(p.muted).child(
                    if let Some(country) = country {
                        self.tr("browserLangAutoNow", &[country, &language(&code)])
                    } else {
                        self.tr("browserLangAutoUnknown", &[&language(&code)])
                    },
                ));
            }
            if profile.engine == Engine::Chromium && !profile.compatibility {
                let zone_mode = self
                    .browsers
                    .draft
                    .as_ref()
                    .map(|d| mode(&d.timezone).to_owned())
                    .unwrap_or_default();
                let zones = vec![
                    ("auto".into(), self.t("browserZoneAuto")),
                    (String::new(), self.t("browserZoneSystem")),
                    ("custom".into(), self.t("browserZoneCustom")),
                ];
                let select =
                    self.browser_select("zone", &zone_mode, zones, String::new(), true, cx);
                let controls = col()
                    .gap(px(4.))
                    .child(select)
                    .when(zone_mode == "custom", |d| {
                        d.child(
                            self.input("browser-zone", "Europe/Amsterdam", cx)
                                .font_family("Geist Mono"),
                        )
                    });
                body = body.child(self.browser_field(
                    "clock",
                    "browserZone",
                    self.tr(
                        "browserZoneHint",
                        &[&if zone_mode == "auto" {
                            zone(&code)
                        } else {
                            &profile.timezone
                        }],
                    ),
                    controls,
                ));
            }
            body = body.child(self.browser_toggle(
                "browser-once",
                profile.ephemeral,
                "browserOnce",
                "browserOnceHint",
                |draft| draft.ephemeral = !draft.ephemeral,
                cx,
            ));
            essentials = essentials.child(body);
        }
        let save = self
            .btn(
                "browser-save",
                self.t(if editing {
                    "browserSave"
                } else {
                    "browserCreate"
                }),
                true,
            )
            .when(!ready, |d| d.opacity(0.4).tab_stop(false))
            .when(ready, |d| {
                d.on_click(cx.listener(|s, _, _, cx| s.save_browser(cx)))
            });
        let footer_label = if taken || trashed {
            self.t(name_hint)
        } else if profile.name.trim().is_empty() {
            self.t("browserNameRequired")
        } else if profile.node.is_empty() {
            self.t("browserNodePick")
        } else {
            String::new()
        };
        col()
            .absolute()
            .inset_0()
            .p(px(12.))
            .bg(p.bg)
            .child(
                col()
                    .flex_1()
                    .min_h_0()
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.edge)
                    .rounded(px(6.))
                    .overflow_hidden()
                    .child(self.panel(title, title_tools))
                    .child(
                        div()
                            .id("browser-form-scroll")
                            .track_scroll(&self.browsers.form_scroll)
                            .min_h_0()
                            .flex_1()
                            .overflow_y_scroll()
                            .p(px(12.))
                            .child(essentials),
                    )
                    .child(
                        row()
                            .flex_none()
                            .min_h(px(50.))
                            .gap(px(8.))
                            .px(px(12.))
                            .border_t_1()
                            .border_color(p.edge)
                            .bg(p.surface)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .child(footer_label),
                            )
                            .child(save.flex_none()),
                    ),
            )
            .into_any_element()
    }

    fn browser_toggle(
        &self,
        id: &'static str,
        checked: bool,
        label: &str,
        hint: &str,
        change: fn(&mut BrowserProfile),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let accent = self.p.accent;
        row()
            .id(id)
            .tab_index(0)
            .focus_visible(move |s| s.border_1().border_color(accent))
            .items_start()
            .w_full()
            .min_w_0()
            .cursor_pointer()
            .gap(px(8.))
            .child(div().mt(px(2.)).flex_none().child(self.check(checked)))
            .child(
                col()
                    .gap(px(2.))
                    .min_w_0()
                    .flex_1()
                    .whitespace_normal()
                    .child(self.t(label))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(self.p.muted)
                            .child(self.t(hint)),
                    ),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                if let Some(draft) = s.browsers.draft.as_mut() {
                    change(draft);
                }
                cx.notify();
            }))
    }

    pub(super) fn browsers_overlay(
        &mut self,
        _win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(profile) = self.browser_profile(cx) {
            return Some(if self.browsers.icon_picker_open {
                self.browser_icon_picker(&profile, cx)
            } else {
                self.browser_form(profile, cx)
            });
        }
        let (at, profile, live) = self.browsers.menu.clone()?;
        let p = self.p;
        let mut menu = col()
            .absolute()
            .left(at.x.min(px(self.width - 225.)).max(px(8.)))
            .top(at.y.min(px(self.height - 118.)).max(px(8.)))
            .w(px(215.))
            .p(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(p.edge)
            .bg(p.surface2)
            .shadow_md()
            .id("browser-actions-menu")
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (i, label) in ["browserEditItem", "browserClone", "browserTrashAct"]
            .into_iter()
            .enumerate()
        {
            let profile = profile.clone();
            menu = menu.child(
                self.btn(
                    format!("browser-action-{i}"),
                    self.t(if i == 2 && self.browsers.menu_armed {
                        "browserTrashLive"
                    } else {
                        label
                    }),
                    false,
                )
                .justify_start()
                .border_0()
                .bg(gpui::transparent_black())
                .when(i == 1, |d| d.tooltip(tip(self.t("browserCloneHint"))))
                .when(i == 2, |d| d.text_color(p.fault))
                .on_click(cx.listener(move |s, _, win, cx| {
                    if i == 2 && live && !s.browsers.menu_armed {
                        s.browsers.menu_armed = true;
                        cx.notify();
                        return;
                    }
                    s.browsers.menu = None;
                    s.browsers.menu_armed = false;
                    match i {
                        0 => s.browser_editor(profile.clone(), true, win, cx),
                        1 => {
                            let mut draft = profile.clone();
                            let names = s
                                .status
                                .as_ref()
                                .map(|st| {
                                    st.browser_profiles
                                        .iter()
                                        .map(|p| p.name.as_str())
                                        .chain(
                                            st.browser_trash
                                                .iter()
                                                .map(|t| t.profile.name.as_str()),
                                        )
                                        .collect::<BTreeSet<_>>()
                                })
                                .unwrap_or_default();
                            draft.name = (2..)
                                .map(|n| format!("{} {n}", profile.name))
                                .find(|n| !names.contains(n.as_str()))
                                .unwrap();
                            draft.icon = roll();
                            s.browser_editor(draft, false, win, cx);
                        }
                        _ => {
                            #[cfg(all(windows, target_arch = "x86_64"))]
                            if s.browsers.helium_queue.remove(&profile.name) {
                                s.browsers.starting.remove(&profile.name);
                            }
                            s.act(
                                Request::RemoveBrowserProfile {
                                    name: profile.name.clone(),
                                },
                                cx,
                            );
                        }
                    }
                    cx.notify();
                })),
            );
        }
        Some(
            div()
                .id("browser-menu-backdrop")
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, _, cx| {
                        s.browsers.menu = None;
                        cx.notify();
                    }),
                )
                .child(menu)
                .into_any_element(),
        )
    }

    pub(super) fn browsers_key(
        &mut self,
        e: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.browsers.icon_picker_open {
            if e.keystroke.key == "escape" {
                self.close_browser_icon_picker(win, cx);
                return true;
            }
            return false;
        }
        if e.keystroke.key == "escape"
            && (self.browsers.purge_armed.take().is_some()
                || self.browsers.chooser.take().is_some()
                || self.browsers.draft.take().is_some()
                || self.browsers.menu.take().is_some())
        {
            cx.notify();
            return true;
        }
        if let Some(key) = self.browsers.chooser {
            let count = self.browsers.visible_choices.len();
            match e.keystroke.key.as_str() {
                "down" | "up" if count > 0 => {
                    let index = match (e.keystroke.key.as_str(), self.browsers.choice_cursor) {
                        ("down", Some(i)) => (i + 1).min(count - 1),
                        ("up", Some(i)) => i.saturating_sub(1),
                        ("up", None) => count - 1,
                        _ => 0,
                    };
                    self.browsers.choice_cursor = Some(index);
                    self.browsers.choice_scroll.scroll_to_item(index);
                    cx.notify();
                    return true;
                }
                "enter" if self.input_focused("browser-node-search", win, cx) => {
                    if let Some(value) = self
                        .browsers
                        .visible_choices
                        .get(self.browsers.choice_cursor.unwrap_or(0))
                        .cloned()
                    {
                        self.browser_pick(key, &value, cx);
                    }
                    return true;
                }
                _ => {}
            }
        }
        if e.keystroke.key == "enter"
            && self.browsers.draft.is_some()
            && self.browsers.chooser.is_none()
            && matches!(
                self.focused_input(win, cx).as_deref(),
                Some(
                    "browser-name"
                        | "browser-ua"
                        | "browser-lang"
                        | "browser-zone"
                        | "browser-tags"
                )
            )
        {
            self.save_browser(cx);
            return true;
        }
        false
    }
}

fn change_ua_platform(ua: &str, value: &str, major: u32) -> Option<String> {
    (value != "custom" && value != ua_platform(ua))
        .then(|| make_ua(value, ua_version(ua).filter(|n| *n > 0).unwrap_or(major)))
}
fn installed_major() -> Option<u32> {
    static MAJOR: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *MAJOR.get_or_init(|| {
        for app in [
            "Google/Chrome/Application",
            "Microsoft/Edge/Application",
            "Chromium/Application",
        ] {
            for root in ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"] {
                let Some(root) = std::env::var_os(root) else {
                    continue;
                };
                let Ok(entries) = std::fs::read_dir(std::path::Path::new(&root).join(app)) else {
                    continue;
                };
                if let Some(major) = entries
                    .flatten()
                    .filter_map(|entry| {
                        let name = entry.file_name();
                        let name = name.to_str()?;
                        (name.split('.').count() == 4)
                            .then(|| name.split('.').next()?.parse::<u32>().ok())
                            .flatten()
                    })
                    .max()
                {
                    return Some(major);
                }
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::{
        BrowserProfile, change_ua_platform, color, language, make_ua, ua_platform, ua_version, zone,
    };

    #[test]
    fn user_agent_builder_roundtrips_platform_and_version() {
        for platform in ["windows", "macos", "linux"] {
            let ua = make_ua(platform, 145);
            assert_eq!(ua_platform(&ua), platform);
            assert_eq!(ua_version(&ua), Some(145));
        }
        assert_eq!(make_ua("", 145), "");
        assert_eq!(ua_platform("handwritten"), "custom");
        assert_eq!(ua_version("handwritten"), None);
    }

    #[test]
    fn reselecting_a_platform_keeps_the_current_ua_and_custom_never_rewrites_it() {
        let custom = "Example User-Agent";
        assert_eq!(change_ua_platform(custom, "custom", 131), None);
        assert_eq!(
            change_ua_platform(custom, "windows", 131),
            Some(make_ua("windows", 131))
        );
        let ua = make_ua("windows", 143);
        assert_eq!(change_ua_platform(&ua, "windows", 131), None);
        assert_eq!(
            change_ua_platform(&ua, "linux", 131),
            Some(make_ua("linux", 143))
        );
    }
    #[test]
    fn avatar_color_follows_the_profile_seed_across_name_changes() {
        let p = BrowserProfile {
            name: "Работа".into(),
            icon: "chosen".into(),
            ..Default::default()
        };
        let mut renamed = p.clone();
        renamed.name = "Production".into();
        assert_eq!(color(&p), color(&renamed));
        renamed.icon.clear();
        assert_ne!(color(&p), color(&renamed));
    }

    #[test]
    fn automatic_icon_chooses_a_different_icon_and_palette_color() {
        use super::{
            Engine, ICON_COLORS, displayed_symbol, randomize_color, randomize_icon, starter_icons,
        };

        let mut profile = BrowserProfile {
            custom_icon: Some("user image".into()),
            ..Default::default()
        };
        for engine in [Engine::Helium, Engine::Chromium, Engine::Firefox] {
            profile.engine = engine;
            for _ in 0..4 {
                let previous = (displayed_symbol(&profile), color(&profile));
                randomize_icon(&mut profile, Some(previous.0));
                assert_ne!(profile.window_icon, previous.0);
                assert_ne!(color(&profile), previous.1);
                assert!(starter_icons(engine).contains(&profile.window_icon));
                assert!(ICON_COLORS.contains(&color(&profile)));
                assert!(profile.custom_icon.is_none());
            }
        }

        let (symbol, previous_color) = (profile.window_icon, color(&profile));
        profile.custom_icon = Some("user image".into());
        randomize_color(&mut profile);
        assert_ne!(color(&profile), previous_color);
        assert_eq!(profile.window_icon, symbol);
        assert_eq!(profile.custom_icon.as_deref(), Some("user image"));
    }

    #[test]
    fn catalog_renders_distinct_symbols_and_keeps_serialized_names() {
        use super::{ICON_POOL, desktop_commands};
        use std::collections::BTreeSet;

        for engine in ["chromium", "helium", "firefox"] {
            let mut previews = BTreeSet::new();
            let shape = desktop_commands::browser_icon_shape(engine);
            for &(symbol, _) in ICON_POOL {
                let name = serde_json::to_string(&symbol).unwrap();
                assert_eq!(name, format!("\"{}\"", symbol.as_str()));
                let glyph = desktop_commands::browser_glyph(symbol).unwrap();
                let preview =
                    core_apps::browser_icon_rgba((0x4c, 0x8d, 0xff), Some(glyph), shape, 32);
                assert!(previews.insert(preview), "{engine}: {name}");
            }
        }
    }

    #[test]
    fn changing_color_preserves_the_legacy_symbol() {
        use super::{displayed_symbol, set_icon_color};

        for blue in 0..6 {
            let mut profile = BrowserProfile {
                icon_color: Some(blue),
                ..Default::default()
            };
            let symbol = displayed_symbol(&profile);
            set_icon_color(&mut profile, 0x4c8dff);
            assert_eq!(profile.window_icon, symbol);
            assert_eq!(color(&profile), 0x4c8dff);
        }
    }

    #[test]
    fn automatic_geographic_values_keep_reference_defaults() {
        assert_eq!(language("nl"), "nl-NL,nl,en-US,en");
        assert_eq!(zone("nl"), "Europe/Amsterdam");
        assert_eq!(language(""), "en-US,en");
        assert_eq!(zone(""), "UTC");
    }
}
