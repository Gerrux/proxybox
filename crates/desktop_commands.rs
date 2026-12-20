//! OS integration shared by the two desktop front ends.
use super::quiet;
use core_ipc::{Request, call, t, tf};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};

/// Открыть ссылку в браузере пользователя. Нужна ровно одному месту — кнопке
/// «Скачать» у релиза: установщик качает и запускает человек, окно только
/// доводит до него.
///
/// Плагин `opener` ради этого не берём: `rundll32 url.dll,FileProtocolHandler`
/// не разбирает аргументы через оболочку, так что вставлять в ссылку нечего.
/// Ограничение на github.com — граница, а не паранойя: других ссылок окну
/// взять неоткуда, и появиться они должны осознанно.
///
/// `async` — по тому же правилу, что и у `ipc`: запуск процесса в цикле
/// событий главного потока окну не нужен.
pub(super) fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/") {
        return Err(tf!("ссылка не с github.com: {}", url));
    }
    quiet("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map(|_| ())
        .map_err(|e| tf!("не удалось открыть браузер: {}", e))
}

/// Открыть каталог службы в Проводнике. Нужен ровно одному делу — понять,
/// почему отвалился туннель: лента говорит, что он отвалился, а причину пишет
/// сам sing-box в `singbox.log`, и пути к нему из окна не было вовсе. Рядом
/// там же конфиг, с которым он запущен, и `state.json`.
///
/// Путь фиксирован и от фронтенда не приходит: `open_url` рядом принимает
/// ссылку и потому сверяет её с github.com, а здесь сверять было бы нечего —
/// принять путь значило отдать окну открытие любого каталога машины.
pub(super) fn open_logs() -> Result<(), String> {
    let dir =
        std::path::PathBuf::from(std::env::var("ProgramData").unwrap_or_default()).join("proxybox");
    quiet("explorer")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| tf!("не удалось открыть каталог: {}", e))
}

/// Каталог сеанса браузера: входы, куки и закладки этого профиля. Он же —
/// причина, по которой окно открывается пустым: это не общий профиль Chrome
/// человека, а отдельный, свой на каждый узел.
///
/// Имя каталога считает `core_ipc::dir_name` — та же функция, что и у службы:
/// чистка символов у обоих одинаковая, и два профиля с именами «a/b» и «a-b» не
/// делят один каталог.
fn session_dir(profile: &str) -> PathBuf {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
    browser_directory(&local, profile)
}

pub(super) fn browser_directory(local: &Path, profile: &str) -> PathBuf {
    local
        .join("proxybox")
        .join("browser")
        .join(core_ipc::dir_name(profile))
}

/// Окно браузера через отдельный туннель профиля. Порт поднимает служба
/// (`Request::Browse`), а браузер запускает оболочка: служба работает в сессии
/// 0, и её окна человек бы не увидел.
///
/// Свой `--user-data-dir` обязателен: без него Chromium передаёт аргументы уже
/// запущенному экземпляру и открывает обычную вкладку мимо прокси. Он же делает
/// сеансы независимыми: у каждого профиля свои входы, и одним сайтом можно
/// пользоваться из разных стран одновременно.
///
/// `--user-agent` и язык — личность браузерного профиля, и её потолок написан у
/// `core_ipc::BrowserProfile`: строка запроса и `navigator.userAgent` меняются,
/// `Sec-CH-UA` — нет.
///
/// Политика `disable_non_proxied_udp` запрещает WebRTC отправлять UDP в обход
/// прокси. Иначе STUN может показать сайту адрес другого маршрута даже тогда,
/// когда все запросы страниц идут через SOCKS профиля.
///
/// `--restore-last-session` — вкладки прошлого раза. Окно профиля открывают,
/// чтобы вернуться к тому же аккаунту, и чистая стартовая страница заставляла
/// бы искать всё заново. Флагом, а не `session.restore_on_startup` в
/// `Preferences`, как язык: стартовые настройки Chromium охраняет подписью в
/// `Secure Preferences` и на Windows правку снаружи сбрасывает к умолчанию.
/// Восстановление работает только на старте процесса, так что второе нажатие
/// при живом окне вкладок не удваивает.
///
/// `once` — одноразовый профиль: каталог стирается, когда окно закрыли, и ещё
/// раз перед запуском, если окна нет. Второе не лишнее: оболочку могли закрыть
/// раньше браузера, и ждать окна было уже некому — тогда каталог прошлого раза
/// дожил бы до этого запуска со всеми входами. Пока окно живо, каталог не
/// трогаем: второе нажатие — это вкладка в том же окне, и стирать каталог из-под
/// работающего браузера значило бы испортить ему профиль на ходу. Вкладки
/// одноразовому не восстанавливаются — восстанавливать нечего.
///
/// Firefox берёт
/// прокси не из аргументов, а из `user.js` своего профиля
/// (`core_apps::firefox_user_js`), и профиль этот лежит подкаталогом `firefox`
/// в том же каталоге сеанса. Helium хранит данные в подкаталоге `helium`.
///
/// `timezone` — IANA-имя часового пояса, уже раскрытое окном из «авто»; пусто —
/// системный. Chromium его, как и `Sec-CH-UA` и запрет геолокации, получает не
/// флагом, а через DevTools-канал (`core_apps::cdp`): флага для этого нет, а
/// переменную `TZ` Chromium на Windows не читает. Канал держит свой поток, пока
/// окно живо. Не поднялся канал — окно не открывается вовсе: открыть его без
/// подмены значило бы показать сайту московское время и настоящее
/// местоположение под обещанием обратного.
///
/// `compatibility` оставляет сайтам настоящее цельное окружение браузера:
/// Chromium запускается без DevTools-канала и не получает подменённый UA, а у
/// Firefox не включается RFP. Отдельный каталог, SOCKS и защита WebRTC при этом
/// остаются — меняется отпечаток, не маршрут.
///
/// `async` — по тому же правилу, что и у `ipc`.
#[allow(clippy::too_many_arguments)] // The IPC command and both front ends share this signature.
pub(super) fn open_browser(
    port: u16,
    profile: String,
    ua: String,
    lang: String,
    color: String,
    window_icon: core_ipc::BrowserWindowIcon,
    imported_ico: Option<Vec<u8>>,
    once: bool,
    engine: String,
    timezone: String,
    compatibility: bool,
    helium: Option<PathBuf>,
) -> Result<(), String> {
    let managed = engine == "helium";
    if managed && helium.is_none() {
        return Err(t("Helium поддерживается в окне ProxyBox для Windows x64"));
    }
    let data = session_dir(&profile);
    let data = if managed { data.join("helium") } else { data };
    let mut running = waiting().lock().unwrap_or_else(|e| e.into_inner());
    let old = running.get(&profile);
    if old.is_some_and(|(old_engine, old_port)| {
        (managed || old_engine == "helium") && (old_engine != &engine || *old_port != port)
    }) {
        return Err(t("Закройте окно профиля, чтобы сменить движок или восстановить маршрут"));
    }
    let open = old.is_some();
    let compatibility = compatibility || managed;
    let firefox = engine == "firefox";
    // Второй Firefox на занятом профиле не открывает вкладку, как Chromium, а
    // показывает «Firefox уже запущен»: окно и так открыто, делать нечего.
    if firefox && open {
        return Ok(());
    }
    if once && !open {
        wipe(&data).map_err(|e| tf!("не удалось стереть сеанс браузера: {}", e))?;
    }
    // Трубы DevTools — только новому окну Chromium: второе нажатие при живом
    // окне отдаёт аргументы уже запущенному экземпляру, и канал у того свой.
    #[cfg(windows)]
    let pipes = match !compatibility && !firefox && !open {
        true => Some(
            core_apps::cdp::Pipes::new()
                .map_err(|e| tf!("не удалось открыть канал DevTools: {}", e))?,
        ),
        false => None,
    };
    let (path, mut command) = if firefox {
        let browser = core_apps::firefox()
            .ok_or_else(|| t("Firefox не найден: установите его или выберите профилю Chromium"))?;
        let dir = data.join("firefox");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        std::fs::write(
            dir.join("user.js"),
            core_apps::firefox_user_js(port, &lang, once, compatibility),
        )
        .map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut command = quiet(&browser.path);
        // `-no-remote` — свой процесс, а не вкладка в уже открытом Firefox
        // человека: тот ходит в сеть сам, мимо узла. `-wait-for-browser` —
        // `firefox.exe` на Windows только запускатель и выходит сразу, а сеанс
        // гасится по выходу того, кого мы ждём.
        command
            .arg("-profile")
            .arg(&dir)
            .arg("-no-remote")
            .arg("-wait-for-browser");
        (browser.path, command)
    } else {
        let path = if let Some(helium) = helium {
            helium
        } else {
            PathBuf::from(core_apps::browser().ok_or_else(|| {
                t("браузер на Chromium не найден: нужен Chrome, Edge, Brave или Яндекс")
            })?.path)
        };
        if !managed || !open {
            set_accept_language(&data, &lang);
        }
        let mut command = chromium_command(&path, &data, port, managed);
        if managed && !open {
            helium_appearance(&mut command, &profile, &color);
        }
        if !once {
            command.arg("--restore-last-session");
        }
        if !compatibility && !ua.is_empty() {
            command.arg(format!("--user-agent={ua}"));
        }
        // Языков в списке несколько, а интерфейсу браузера нужен один — первый.
        // Сайту он не виден, но окно на чужом языке смущает человека, а не сайт.
        if let Some(first) = lang.split(',').next().filter(|l| !l.is_empty()) {
            command.arg(format!("--lang={first}"));
        }
        #[cfg(windows)]
        if let Some(pipes) = &pipes {
            command.args(&pipes.args);
        }
        (path.to_string_lossy().into_owned(), command)
    };
    #[cfg(windows)]
    let icon = if open {
        None
    } else {
        prepare_browser_icon(&data, &color, window_icon, browser_icon_shape(&engine), imported_ico)
    };
    let mut child = command.spawn().map_err(|e| format!("{path}: {e}"))?;
    #[cfg(windows)]
    if let Some(pipes) = pipes {
        let (read, write) = pipes.spawned();
        let persona = core_apps::cdp::Persona {
            ua: ua.clone(),
            lang: lang.clone(),
            timezone,
        };
        std::thread::spawn(move || {
            let _ = core_apps::cdp::drive(read, write, &persona);
        });
    }
    #[cfg(not(windows))]
    let _ = (timezone, window_icon, imported_ico);
    #[cfg(windows)]
    if managed && !open {
        let pid = child.id();
        let title = profile.clone();
        std::thread::spawn(move || core_apps::keep_helium_window_title(pid, &title));
    }
    #[cfg(windows)]
    if let Some(icon) = icon {
        paint_icon(child.id(), icon, &profile);
    }
    // Закрытие окна службе не видно: она видит живой sing-box, а тот переживает
    // браузер легко — и метка «браузер» врала бы, пока жив процесс. Ждёт тот,
    // кто окно и запустил.
    //
    // Ждёт ровно один поток на профиль: второе нажатие при живом окне — это «ещё
    // одна вкладка», Chromium передаёт аргументы уже запущенному экземпляру и
    // тут же выходит сам. Дождаться такого выхода значило бы погасить сеанс
    // из-под открытого окна.
    //
    // ponytail: ждём мы, а не служба, поэтому закрытое раньше браузера окно
    // proxybox оставляет сеанс жить до перезапуска службы. Потолок —
    // сирота на один сеанс: без TUN, без правил, никуда не маршрутизирует;
    // апгрейд — сообщать службе время жизни сеанса и гасить по молчанию, но
    // тогда придётся выдумывать «молчание» для окна, которое просто открыто.
    if !open {
        running.insert(profile.clone(), (engine, port));
        std::thread::spawn(move || {
            let _ = child.wait();
            if once {
                let _ = wipe(&data);
            }
            let mut running = waiting().lock().unwrap_or_else(|e| e.into_inner());
            let _ = call(&Request::BrowseStop { profile: profile.clone() });
            running.remove(&profile);
        });
    }
    Ok(())
}

pub(super) fn chromium_command(
    executable: &Path,
    data: &Path,
    port: u16,
    managed: bool,
) -> std::process::Command {
    let mut command = quiet(executable);
    let mut data_option = std::ffi::OsString::from("--user-data-dir=");
    data_option.push(data);
    command
        .arg(format!("--proxy-server=socks5://127.0.0.1:{port}"))
        .arg(data_option)
        // Helium читает политику из параметра браузера. Старый параметр
        // сохраняем для других сборок Chromium, которые его учитывают.
        .arg("--webrtc-ip-handling-policy=disable_non_proxied_udp")
        .arg("--force-webrtc-ip-handling-policy=disable_non_proxied_udp")
        .arg("--no-first-run");
    if managed {
        command.args(["--proxy-bypass-list=<-loopback>", "--disable-quic"]);
    }
    command
}

fn profile_rgb(color: &str) -> Option<(u8, u8, u8)> {
    let hex = color.strip_prefix('#').unwrap_or(color);
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some((rgb[1], rgb[2], rgb[3]))
}

/// Helium сам применяет тему и задаёт имя нового окна. Восстановленное окно
/// может взять прежний заголовок из сеанса, его отдельно обновляет Windows.
fn helium_appearance(command: &mut std::process::Command, profile: &str, color: &str) {
    command.arg(format!("--window-name={profile}"));
    if let Some((r, g, b)) = profile_rgb(color) {
        command.arg(format!("--install-autogenerated-theme={r},{g},{b}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_forbids_webrtc_udp_outside_the_profile_proxy() {
        for managed in [false, true] {
            let command =
                chromium_command(Path::new("chrome"), Path::new("profile"), 12345, managed);
            assert!(
                command
                    .get_args()
                    .any(|arg| arg == "--webrtc-ip-handling-policy=disable_non_proxied_udp")
            );
        }
    }

    #[test]
    fn helium_uses_profile_name_and_rgb_as_browser_settings() {
        let mut command = std::process::Command::new("chrome");
        helium_appearance(&mut command, "Работа · Швеция", "#4c8dff");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [
                "--window-name=Работа · Швеция",
                "--install-autogenerated-theme=76,141,255",
            ]
        );
        assert_eq!(profile_rgb("АБ0123"), None);
        assert_eq!(profile_rgb("#4c8dff00"), None);
    }
}

/// `Accept-Language` Chromium берёт из настроек профиля, а не из аргументов, —
/// поэтому язык кладётся в `Preferences` каталога сеанса до запуска. Читаем и
/// правим одно поле, а не пишем файл целиком: всё остальное в нём — настройки
/// самого браузера, накопленные человеком.
///
/// ponytail: у уже открытого окна язык прежний — Chrome держит настройки в
/// памяти и при выходе перепишет файл своим. Потолок — правка применяется со
/// следующего запуска окна; апгрейд — гасить сеанс при смене языка, но это
/// значит закрыть человеку то, что он в окне делает.
fn set_accept_language(data: &std::path::Path, lang: &str) {
    if lang.is_empty() {
        return;
    }
    let file = data.join("Default").join("Preferences");
    let mut prefs: serde_json::Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    prefs["intl"]["accept_languages"] = serde_json::Value::String(lang.to_string());
    if std::fs::create_dir_all(file.parent().unwrap_or(data)).is_err() {
        return;
    }
    let _ = std::fs::write(&file, prefs.to_string());
}

pub(super) fn browser_glyph(window_icon: core_ipc::BrowserWindowIcon) -> Option<core_apps::BrowserGlyph> {
    use core_apps::BrowserGlyph;
    use core_ipc::BrowserWindowIcon;
    match window_icon {
        BrowserWindowIcon::Lucide => None,
        BrowserWindowIcon::Compass => Some(BrowserGlyph::Compass),
        BrowserWindowIcon::Pencil => Some(BrowserGlyph::Pencil),
        BrowserWindowIcon::Rocket => Some(BrowserGlyph::Rocket),
        BrowserWindowIcon::Sparkles => Some(BrowserGlyph::Sparkles),
        BrowserWindowIcon::Window => Some(BrowserGlyph::Window),
        BrowserWindowIcon::Crosshair => Some(BrowserGlyph::Crosshair),
        BrowserWindowIcon::Chart => Some(BrowserGlyph::Chart),
        BrowserWindowIcon::Terminal => Some(BrowserGlyph::Terminal),
        BrowserWindowIcon::ArrowUpRight => Some(BrowserGlyph::ArrowUpRight),
        preset => BrowserGlyph::preset(preset.as_str()),
    }
}

pub(super) fn browser_icon_shape(engine: &str) -> core_apps::BrowserIconShape {
    match engine {
        "helium" => core_apps::BrowserIconShape::Helium,
        "firefox" => core_apps::BrowserIconShape::Firefox,
        _ => core_apps::BrowserIconShape::Chromium,
    }
}

/// Пишем значок до запуска, пока браузер не начал читать настройки профиля.
/// Для уже открытого профиля значком продолжает заниматься поток его окна.
#[cfg(windows)]
fn prepare_browser_icon(
    data: &Path,
    color: &str,
    window_icon: core_ipc::BrowserWindowIcon,
    shape: core_apps::BrowserIconShape,
    imported_ico: Option<Vec<u8>>,
) -> Option<PathBuf> {
    let (name, bytes) = if let Some(bytes) = imported_ico {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        let revision = BuildHasherDefault::<DefaultHasher>::new().hash_one(&bytes);
        (format!("profile-custom-{revision:016x}.ico"), bytes)
    } else {
        let rgb = profile_rgb(color)?;
        let prefix = match shape {
            core_apps::BrowserIconShape::Helium => "profile-star-helium",
            core_apps::BrowserIconShape::Chromium => "profile-circle-chromium",
            core_apps::BrowserIconShape::Firefox => "profile-flame-firefox",
        };
        (
            format!("{prefix}-{}-{}.ico", window_icon.as_str(), color.trim_start_matches('#')),
            core_apps::icon_bytes(rgb, browser_glyph(window_icon), shape),
        )
    };
    let icon = data.join(name);
    std::fs::create_dir_all(data).ok()?;
    std::fs::write(&icon, &bytes).ok()?;
    // Хром хранит иконку профиля отдельно и сам ставит её в
    // PKEY_AppUserModel_RelaunchIconResource (Google Profile.ico внутри
    // Default). Если перебить только окно, хром после
    // BrowserWindowPropertyManager::UpdateWindowProperties перетрёт наш
    // AUMI/icon своим — поэтому кладём тот же значок туда, где его ищет
    // хром. Тогда он сам поставит значок профиля, даже если перезапишет AUMI.
    let chrome_icon = data.join("Default").join("Google Profile.ico");
    let _ = std::fs::create_dir_all(chrome_icon.parent().unwrap_or(data));
    let _ = std::fs::write(&chrome_icon, &bytes);
    // И не даём хрому решить что иконка устарела (kProfileIconVersion=10)
    // — иначе он пересоздаст Google Profile.ico поверх нашего.
    let prefs = data.join("Default").join("Preferences");
    let mut settings: serde_json::Value = match std::fs::read_to_string(&prefs) {
        Ok(raw) => match serde_json::from_str(&raw) {
            Ok(settings) => settings,
            Err(_) => return Some(icon),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(_) => return Some(icon),
    };
    let profile = settings.as_object_mut().and_then(|root| {
        root
            .entry("profile")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
    });
    if let Some(profile) = profile.filter(|profile| {
        profile.get("icon_version").and_then(|v| v.as_i64()).unwrap_or(0) < 10
    }) {
        profile.insert("icon_version".into(), serde_json::Value::Number(10.into()));
        let _ = std::fs::write(&prefs, settings.to_string());
    }
    Some(icon)
}

#[cfg(windows)]
fn paint_icon(pid: u32, icon: PathBuf, profile: &str) {
    let profile_owned = profile.to_owned();
    std::thread::spawn(move || {
        // Chromium после создания окна шлёт свой WM_SETICON из ресурсов
        // chrome.exe и перетирает наш. Одной постановки мало — переставляем
        // несколько секунд подряд, пока окно не перестанет пересоздавать иконку.
        // Дополнительно ставим отдельный AppUserModelID чтобы Windows 11 в
        // сгруппированной панели задач не брала иконку из закреплённого ярлыка
        // Chrome, а использовала WM_SETICON (SHGetPropertyStoreForWindow).
        //
        // COM-инициализация вынесена в set_window_icon_for_profile, но без
        // неё SHGetPropertyStoreForWindow падал с CO_E_NOTINITIALIZED и
        // группировка оставалась за Chrome — тогда WM_SETICON виден только
        // в заголовке, а в панели задач остаётся стандартный значок
        // (симптом после обновлений Chrome/Win11).
        //
        // Chromium переставляет свой AUMI не только при создании окна, но и
        // позже — на OnProfileIconVersionChange, при смене темы/расширения.
        // Поэтому после первоначальной серии делаем дежурный цикл: раз в
        // секунду сверяем и, если Chrome перетёр, ставим снова. Держим
        // поток живо пока процесс жив, иначе вечный утечный цикл.
        let mut successes = 0u32;
        let mut consecutive_fails = 0u32;
        let mut burst_done = false;
        for iter in 0..300 {
            let ok = core_apps::set_window_icon_for_profile(pid, &icon, &profile_owned);
            if ok {
                successes += 1;
                consecutive_fails = 0;
            } else {
                successes = 0;
                consecutive_fails += 1;
            }
            if !burst_done && successes >= 5 {
                // Окно стабилизировалось — контрольная через секунду и
                // переход в дежурный режим (реже, но долго).
                std::thread::sleep(std::time::Duration::from_secs(1));
                let _ = core_apps::set_window_icon_for_profile(pid, &icon, &profile_owned);
                burst_done = true;
            }
            // После всплеска реже: 1 сек вместо 250 мс, чтобы не жечь
            // GDI-дескрипторы (каждый вызов грузит 2 HICON).
            let pause = if burst_done {
                std::time::Duration::from_secs(1)
            } else {
                std::time::Duration::from_millis(250)
            };
            std::thread::sleep(pause);
            // Если после обязательного всплеска (60 итераций ≈15 сек на
            // холодный старт) 15 секунд подряд окна нет — процесс закрыт,
            // дальше держать поток незачем.
            if burst_done && consecutive_fails >= 15 {
                return;
            }
            // Даже без всплеска холодный старт мог занять все 60 попыток;
            // если и после него окна нет долго — тоже выходим.
            if iter >= 75 && consecutive_fails >= 15 {
                return;
            }
            // 300 итераций ≈ 5 минут дежурства — хватает на любые
            // отложенные перерисовки Chromium (OnProfileIconVersionChange
            // и т.п.), дальше значок уже закрепился в шелле.
            if iter >= 299 {
                return;
            }
        }
    });
}

/// Профили, за окнами которых уже кто-то ждёт. Своё состояние оболочке иметь не
/// положено, и это не оно: правда о сеансах живёт в службе, здесь — только
/// список собственных потоков, чтобы их не заводилось по одному на нажатие.
fn waiting() -> &'static Mutex<HashMap<String, (String, u16)>> {
    static WAITING: OnceLock<Mutex<HashMap<String, (String, u16)>>> = OnceLock::new();
    WAITING.get_or_init(Mutex::default)
}

/// Стереть сеанс браузера: входы, куки и закладки этого профиля. Зовётся из
/// окна вместе с удалением самого профиля — узла больше нет, и хранить его
/// вход не для чего.
///
/// Делает это оболочка, а не служба: каталог лежит в `%LOCALAPPDATA%` человека,
/// а служба работает под LocalSystem и видит там системный профиль.
///
/// Отказ теперь не проглатывается: профиль стирают из корзины, и запись о нём
/// уходит только после того, как каталог действительно снесён. Занят он бывает
/// окном, которое пережило свой сеанс, — тогда человек видит «закройте окно», а
/// не пропавший профиль с входами, оставшимися лежать.
pub(super) fn forget_browser(profile: String) -> Result<(), String> {
    wipe(&session_dir(&profile)).map_err(|e| tf!("не удалось стереть сеанс браузера: {}", e))
}

/// Снести каталог сеанса. Отсутствующий — уже снесён: профиль в браузере ни
/// разу не открывали.
///
/// Несколько попыток — не суеверие: браузер выходит раньше своих помощников
/// (crashpad, утилиты GPU), и первые полсекунды после закрытия окна файлы
/// каталога ещё заняты. Две секунды с шагом в четверть — это про тот хвост, а не
/// про окно, которое всё ещё открыто: его ждать бессмысленно, и отказ уедет
/// человеку.
fn wipe(dir: &std::path::Path) -> io::Result<()> {
    let mut last = Ok(());
    for _ in 0..8 {
        last = match std::fs::remove_dir_all(dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            other => other,
        };
        if last.is_ok() {
            return last;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    last
}

/// Автозапуск окна вместе с Windows. Служба стартует сама — она в SCM, и
/// туннель поднимается без всякого окна; автозапуск нужен ровно значку в трее:
/// в охвате «весь компьютер» запертая машина иначе не оставляет о себе следа в
/// интерфейсе, пока человек не вспомнит про ярлык.
///
/// Ключ `HKCU\...\Run`, а не плагин и не задача планировщика: это тот же
/// приём, которым продукт уже пользуется у брандмауэра (`netsh` в
/// `core-filter`) — системная команда вместо ещё одной зависимости в дереве.
/// `HKCU`, а не `HKLM`: окно принадлежит человеку, а прав администратора у него
/// может и не быть.
///
/// Ставится с `--hidden`: автозапуск, каждое утро открывающий окно поверх
/// работы, выключат в первый же день.
#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_NAME: &str = "proxybox";
/// Имя записи до переименования продукта. Оставленная в реестре, она указывает
/// на exe прошлой установки — а он никуда не делся, установщик кладёт новый в
/// каталог под новым именем. То есть после перезагрузки человеку открывалось бы
/// прошлое приложение, разговаривающее с уже удалённой службой: «служба не
/// запущена» на исправной машине.
#[cfg(windows)]
const LEGACY_RUN_NAME: &str = "Privacy Gateway";

/// Переносит автозапуск на новое имя. Именно переносит, а не стирает: тумблер
/// человек когда-то включил сам, и молча его выключить — та же потеря выбора,
/// что и потерянный `state.json`, только незаметнее. Ставим новую запись на
/// свой путь, старую убираем.
///
/// Ничего не делаем, когда старой записи нет или новая уже стоит: второе — это
/// повторный запуск, и переносить там нечего.
#[cfg(windows)]
pub(super) fn migrate_autostart() {
    let has = |name: &str| {
        quiet("reg")
            .args(["query", RUN_KEY, "/v", name])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if !has(LEGACY_RUN_NAME) {
        return;
    }
    if !has(RUN_NAME) {
        let _ = set_autostart(true);
    }
    let _ = quiet("reg")
        .args(["delete", RUN_KEY, "/v", LEGACY_RUN_NAME, "/f"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(not(windows))]
pub(super) fn migrate_autostart() {}

#[cfg(windows)]
pub(super) fn autostart() -> bool {
    quiet("reg")
        .args(["query", RUN_KEY, "/v", RUN_NAME])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(windows)]
pub(super) fn set_autostart(enabled: bool) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| tf!("не найден свой путь: {}", e))?;
    let value = format!("\"{}\" --hidden", exe.display());
    let args: Vec<&str> = match enabled {
        true => vec![
            "add", RUN_KEY, "/v", RUN_NAME, "/t", "REG_SZ", "/d", &value, "/f",
        ],
        false => vec!["delete", RUN_KEY, "/v", RUN_NAME, "/f"],
    };
    let out = quiet("reg")
        .args(&args)
        .output()
        .map_err(|e| tf!("не удалось править реестр: {}", e))?;
    // Снятие того, чего нет, — не отказ: тумблер выключен и был выключен.
    if !out.status.success() && enabled {
        let detail = String::from_utf8_lossy(&out.stderr);
        return Err(tf!("реестр не принял запись: {}", detail.trim()));
    }
    Ok(enabled)
}

/// В разработке не на Windows автозапуска нет и подделывать его нечем: окно
/// показывает тумблер выключенным и не даёт его тронуть.
#[cfg(not(windows))]
pub(super) fn autostart() -> bool {
    false
}

#[cfg(not(windows))]
pub(super) fn set_autostart(_enabled: bool) -> Result<bool, String> {
    Err(t("автозапуск есть только в Windows"))
}
