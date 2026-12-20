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

use core_ipc::{BrowserWindowIcon, Engine};

const WINDOW_ICONS: &[(BrowserWindowIcon, &str)] = &[
    (BrowserWindowIcon::Lucide, "Lucide"),
    (BrowserWindowIcon::Compass, "🧭 Twemoji"),
    (BrowserWindowIcon::Pencil, "✏️ Twemoji"),
    (BrowserWindowIcon::Rocket, "🚀 Twemoji"),
    (BrowserWindowIcon::Sparkles, "✨ Twemoji"),
];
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
    menu: Option<(Point<Pixels>, BrowserProfile, bool)>,
    purge_armed: Option<String>,
    menu_armed: bool,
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
    oklch(0.7, 0.2, (hue(profile) + 40) % 360)
}

fn avatar(profile: &BrowserProfile, size: f32) -> Div {
    use std::{cell::RefCell, collections::VecDeque, io::Cursor, sync::Arc};
    thread_local! {
        static BITMAPS: RefCell<VecDeque<(String, Arc<Image>)>> = const { RefCell::new(VecDeque::new()) };
    }
    let h = hue(profile);
    let vivid = rgb(color(profile));
    let light = rgb(oklch(0.88, 0.16, h));
    let (mut state, _) = avatar_hash(profile);
    let mut random = || {
        state = state.wrapping_add(0x6d2b79f5);
        let mut t = (state ^ (state >> 15)).wrapping_mul(1 | state);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4294967296.
    };
    let centers: [(f32, f32); 3] =
        std::array::from_fn(|_| ((0.2 + random() * 0.6) as f32, (0.2 + random() * 0.6) as f32));
    let font = ["Georgia", "Bahnschrift", "Geist Mono"][(random() * 3.) as usize];
    let weight = if random() < 0.5 {
        FontWeight::NORMAL
    } else {
        FontWeight::BOLD
    };
    let bitmap = BITMAPS.with_borrow_mut(|cache| {
        let key = seed(profile);
        if let Some(i) = cache.iter().position(|(name, _)| name == key) {
            let item = cache.remove(i).unwrap();
            let result = item.1.clone();
            cache.push_back(item);
            return Some(result);
        }
        let midpoint = [
            (light.r + vivid.r) * 0.5,
            (light.g + vivid.g) * 0.5,
            (light.b + vivid.b) * 0.5,
        ];
        let pigments = [
            [light.r, light.g, light.b],
            [vivid.r, vivid.g, vivid.b],
            midpoint,
        ];
        let bitmap = image::RgbaImage::from_fn(64, 64, |x, y| {
            let x = (x as f32 + 0.5) / 64.;
            let y = (y as f32 + 0.5) / 64.;
            let mut rgb = [0f32; 3];
            for ((cx, cy), color) in centers.iter().zip(pigments) {
                let fraction = (1. - (x - cx).hypot(y - cy) / 0.67).max(0.);
                for (value, tone) in rgb.iter_mut().zip(color) {
                    *value = 1. - (1. - *value) * (1. - tone * fraction);
                }
            }
            let channels = rgb.map(|c| (c * 255.).round() as u8);
            let alpha = ((0.5 - (x - 0.5).hypot(y - 0.5)) * 64. + 0.5).clamp(0., 1.);
            image::Rgba([
                channels[0],
                channels[1],
                channels[2],
                (alpha * 255.).round() as u8,
            ])
        });
        let mut buf = Cursor::new(Vec::new());
        bitmap.write_to(&mut buf, image::ImageFormat::Png).ok()?;
        let source = Arc::new(Image::from_bytes(ImageFormat::Png, buf.into_inner()));
        if cache.len() >= 128 {
            cache.pop_front();
        }
        cache.push_back((key.to_owned(), source.clone()));
        Some(source)
    });
    row()
        .relative()
        .justify_center()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .when(bitmap.is_none(), |d| d.bg(vivid))
        .when_some(bitmap, |d, bitmap| {
            d.child(img(bitmap).absolute().inset_0().size_full())
        })
        .text_color(rgb(oklch(0.22, 0.08, h)).opacity(0.7))
        .font_family(font)
        .font_weight(weight)
        .text_size(px((size * 0.46).round()))
        .child(
            profile
                .name
                .trim()
                .chars()
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .collect::<String>(),
        )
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
        let had_route = self.status.as_ref().is_some_and(|s| s.browsers.contains(&name));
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
                        profile.ephemeral,
                        engine(profile.engine).into(),
                        profile.timezone,
                        profile.compatibility,
                        helium,
                    );
                    if result.is_err() && profile.engine == Engine::Helium && !had_route {
                        let _ = core_ipc::call(&Request::BrowseStop { profile: profile.name });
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
        if profile.engine == Engine::Helium && !cfg!(all(windows, target_arch = "x86_64")) {
            self.error = Some(self.t("browserHeliumUnavailable"));
            cx.notify();
            return;
        }
        let name = profile.name.clone();
        if !self.browsers.starting.insert(name.clone()) {
            return;
        }
        self.error = None;
        cx.notify();
        #[cfg(all(windows, target_arch = "x86_64"))]
        if profile.engine == Engine::Helium && !self.demo {
            // Поднимаем маршрут после установки, чтобы минутная загрузка архива
            // не создавала ложное состояние «открыт» и не держала прокси.
            let task = cx.background_executor().spawn(async { crate::helium::ensure() });
            cx.spawn(async move |entity, cx| {
                let result = task.await;
                let _ = entity.update(cx, |s, cx| {
                    let current = s.status.as_ref()
                        .and_then(|status| status.browser_profiles.iter().find(|p| p.name == name))
                        .filter(|profile| profile.engine == Engine::Helium)
                        .cloned();
                    if let (Ok(path), Some(profile)) = (&result, current) {
                        s.launch_browser_profile(profile, Some(path.clone()), cx);
                        return;
                    }
                    s.browsers.starting.remove(&name);
                    if let Err(error) = result {
                        s.error = Some(s.tr("browserHeliumError", &[&error.to_string()]));
                    }
                    cx.notify();
                });
            }).detach();
            return;
        }
        self.launch_browser_profile(profile, None, cx);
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
                s.browser_editor(
                    BrowserProfile {
                        lang: "auto".into(),
                        timezone: "auto".into(),
                        ..Default::default()
                    },
                    false,
                    win,
                    cx,
                )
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
        let mut tools = row().gap(px(6.)).min_w_0();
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
            tools = tools.child(
                div()
                    .id("browser-tag-strip")
                    .max_w(px(352.))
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
                    .chain(item.tags.iter())
                    .any(|x| x.to_lowercase().contains(&q))
            {
                continue;
            }
            matched += 1;
            let live = open.contains(&item.name);
            let starting = self.browsers.starting.contains(&item.name);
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
            let ident = if item.engine == Engine::Helium {
                "Helium".into()
            } else if item.compatibility {
                self.t("browserCompatibilityMark")
            } else if item.engine == Engine::Firefox {
                self.t("browserFirefox")
            } else if item.ua.is_empty() {
                self.t("browserUaReal")
            } else {
                item.ua
                    .split_once("Chrome/")
                    .map_or(item.ua.clone(), |(_, ua)| {
                        format!("Chrome/{}", ua.split(" Safari").next().unwrap_or(ua))
                    })
            };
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
                                    .when(item.ephemeral, |d| {
                                        d.child(div().flex_none().child(self.t("browserOnceMark")))
                                    })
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
                                    )
                                    .child(div().truncate().child(ident)),
                            ),
                    )
                    .child(
                        self.btn(format!("browser-open-{i}"), self.t(if starting { "browserStarting" } else { "browserOpen" }), false)
                            .tooltip(tip(if starting && item.engine == Engine::Helium {
                                self.t("browserHeliumHint")
                            } else if gone {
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
        if !nodes.is_empty() {
            tools = tools.child(self.browser_new_button("browser-new", cx));
        }
        let search = (items.len() > 5).then(|| {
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
            "window-icon" => {
                if let Some((icon, _)) = WINDOW_ICONS.iter().find(|(icon, _)| icon.as_str() == value) {
                    profile.window_icon = *icon;
                }
            }
            "engine" => {
                profile.engine = match value {
                    "firefox" => Engine::Firefox,
                    "helium" => Engine::Helium,
                    _ => Engine::Chromium,
                }
            }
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
            && !self.browsers.saving;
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
            "browserNameHint"
        };
        let name_field = self
            .browser_field("tag", "browserName", self.t(name_hint), name)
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
        let mut engine_choices = vec![
            ("chromium".into(), "Chromium".into()),
            (
                "firefox".into(),
                if profile.compatibility {
                    "Firefox".into()
                } else {
                    self.t("browserFirefox")
                },
            ),
        ];
        if cfg!(all(windows, target_arch = "x86_64")) {
            engine_choices.push(("helium".into(), "Helium".into()));
        }
        let engine_select = self.browser_select(
            "engine",
            engine(profile.engine),
            engine_choices,
            String::new(),
            true,
            cx,
        );
        let window_icon_select = (profile.engine == Engine::Helium).then(|| {
            self.browser_select(
                "window-icon",
                profile.window_icon.as_str(),
                WINDOW_ICONS
                    .iter()
                    .map(|(icon, label)| (icon.as_str().into(), (*label).into()))
                    .collect(),
                String::new(),
                true,
                cx,
            )
        });
        let title_tools = self
            .btn("browser-close-editor", self.t("browserCancel"), false)
            .border_0()
            .bg(gpui::transparent_black())
            .on_click(cx.listener(|s, _, _, cx| {
                s.browsers.draft = None;
                cx.notify();
            }));
        let mut body = col()
            .max_w(px(672.))
            .w_full()
            .mx_auto()
            .gap(px(12.))
            .child(
                row()
                    .gap(px(12.))
                    .child(
                        avatar(&profile, 56.)
                            .group("browser-roll-icon")
                            .id("browser-roll-icon")
                            .tab_index(0)
                            .focus_visible(move |s| s.border_1().border_color(p.accent))
                            .child(
                                row()
                                    .id("browser-roll-overlay")
                                    .absolute()
                                    .inset_0()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(gpui::black().opacity(0.3))
                                    .invisible()
                                    .group_hover("browser-roll-icon", |style| style.visible())
                                    .child(icon("repeat", 20., gpui::white())),
                            )
                            .cursor_pointer()
                            .tooltip(tip(self.t("browserIconHint")))
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(draft) = s.browsers.draft.as_mut() {
                                    draft.icon = roll();
                                }
                                cx.notify();
                            })),
                    )
                    .child(name_field),
            )
            .child(self.browser_field("server", "browserNode", self.t("browserNodeHint"), node))
            .child(self.browser_field(
                "browser",
                "browserEngine",
                self.t(if profile.engine == Engine::Helium {
                    "browserHeliumHint"
                } else if profile.compatibility {
                    "browserCompatibleEngineHint"
                } else if profile.engine == Engine::Firefox {
                    "browserFirefoxHint"
                } else {
                    "browserChromiumHint"
                }),
                engine_select,
            ))
            .when_some(window_icon_select, |d, select| {
                d.child(self.browser_field("tag", "browserWindowIcon", String::new(), select))
            })
            .when(profile.engine != Engine::Helium, |d| d.child(self.browser_toggle(
                "browser-compatible",
                profile.compatibility,
                "browserCompatibility",
                "browserCompatibilityHint",
                |draft| draft.compatibility = !draft.compatibility,
                cx,
            )));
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
        let lang_control = col()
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
            let select = self.browser_select("zone", &zone_mode, zones, String::new(), true, cx);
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
        let tags = self.input("browser-tags", self.t("browserTagsPlaceholder"), cx);
        body = body
            .child(self.browser_field("tag", "browserTags", self.t("browserTagsHint"), tags))
            .child(self.browser_toggle(
                "browser-once",
                profile.ephemeral,
                "browserOnce",
                "browserOnceHint",
                |draft| draft.ephemeral = !draft.ephemeral,
                cx,
            ))
            .child(
                row().justify_end().child(
                    self.btn(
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
                    }),
                ),
            );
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
                            .min_h_0()
                            .flex_1()
                            .overflow_y_scroll()
                            .p(px(12.))
                            .child(body),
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
            return Some(self.browser_form(profile, cx));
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
                        _ => s.act(
                            Request::RemoveBrowserProfile {
                                name: profile.name.clone(),
                            },
                            cx,
                        ),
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
    fn automatic_geographic_values_keep_reference_defaults() {
        assert_eq!(language("nl"), "nl-NL,nl,en-US,en");
        assert_eq!(zone("nl"), "Europe/Amsterdam");
        assert_eq!(language(""), "en-US,en");
        assert_eq!(zone(""), "UTC");
    }
}
