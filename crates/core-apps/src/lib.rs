//! Автообнаружение установленных приложений и их иконки.
//!
//! Пять источников, и порядок между ними — это порядок дедупа: один и тот же
//! exe остаётся в списке один раз, с именем того источника, что назвал его
//! первым. Поэтому сначала идут те, у кого имена человеческие.
//!
//! 1. Вшитый каталог (`include_str!`) — консольные инструменты и программы,
//!    которые не регистрируются в реестре: без сети, без файла рядом с exe.
//! 2. Ярлыки меню «Пуск» — то, что человек сам считает своими программами, и
//!    имя у ярлыка тоже человеческое («Telegram Desktop», а не `Telegram.exe`).
//! 3. Реестр Windows — то, что система и так знает об установленном:
//!    `Uninstall` (имя + `DisplayIcon`, почти всегда главный exe) и `App Paths`
//!    (имя exe → полный путь), у машины и у каждого пользователя в `HKEY_USERS`.
//! 4. Пакеты MSIX (Store, winget) — их нет ни в `Uninstall`, ни в `App Paths`,
//!    а путь вида `…\WindowsApps\Claude_1.6608.0.0_x64__pzs8sxrjxfjjc\app` несёт
//!    в себе версию и меняется при каждом обновлении, так что шаблоном каталога
//!    его тоже не поймать. Какой exe в пакете главный — знает его манифест.
//! 5. Запущенные процессы — единственный источник про машину, а не про
//!    установленное: portable-программа, распакованный архив, игра из чужой
//!    библиотеки в реестре не значатся и значиться не будут.
//!
//! Каталогов при этом обходится ровно два — меню «Пуск» и `WindowsApps`, — и
//! оба потому, что другого способа там нет. Обход `Program Files` не помог бы
//! всё равно: он не отличает главный exe от служебного.
//!
//! Обнаружение выполняется в службе, а служба работает под LocalSystem: её
//! `%USERPROFILE%` — это профиль SYSTEM внутри System32, `%APPDATA%` и
//! `%LOCALAPPDATA%` — его же. Раскрывать пользовательские переменные из своего
//! окружения ей бесполезно: Telegram, Spotify, Claude Code и всё прочее, что
//! ставится в домашний каталог, лежит не там. Окружение человека приходит от
//! клиента — он-то и работает от его имени; своё окружение службы отвечает
//! только за общесистемное (`%ProgramFiles%`, `%SystemRoot%`). Клиент ничего не
//! передал — остаётся старый ответ: пройти все профили из `ProfileList`, считая
//! их подкаталоги стандартными, потому что спросить больше не у кого.

pub mod cdp;

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

const CATALOG: &str = include_str!("../../../resources/apps/catalog.v1.json");

#[derive(Debug, Clone, Deserialize)]
pub struct Known {
    pub name: String,
    /// Шаблоны путей по убыванию предпочтения: первый существующий выигрывает.
    /// Шаблон без разделителя пути (`curl.exe`) ищется в PATH.
    pub paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Catalog {
    apps: Vec<Known>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub path: String,
}

pub fn catalog() -> Vec<Known> {
    // Каталог свой и вшитый: битым он может стать только при сборке, и это ловит тест.
    serde_json::from_str::<Catalog>(CATALOG).expect("каталог приложений разбирается").apps
}

/// Каталог первым: имена там человеческие и выверенные, а реестр и пакеты
/// только дополняют. Один и тот же exe из разных источников — одна запись.
///
/// `env` — окружение спрашивающего (см. `Request::Discover`). Без него в списке
/// на общей машине оказывались бы и чужие приложения: правила брандмауэра всё
/// равно ставятся по пути, то есть на всю машину, но предлагать человеку чужой
/// Telegram — не то же самое, что найти его собственный.
pub fn discover(env: &BTreeMap<String, String>) -> Vec<Found> {
    let catalog = catalog();
    // Чего в присланном окружении нет, то возьмётся из окружения службы:
    // %ProgramFiles% и прочее общесистемное у них и так одно на двоих.
    let client: Vec<(&str, String)> = env.iter().map(|(name, value)| (name.as_str(), value.clone())).collect();
    let mut found = discover_from(&catalog, &client);
    found.extend(from_shortcuts(&client));
    // Клиент представился — чужие профили не наше дело.
    let profiles = if env.contains_key("USERPROFILE") { Vec::new() } else { user_profiles() };
    for profile in profiles {
        let vars = user_vars(&profile);
        found.extend(discover_from(&catalog, &vars));
        found.extend(from_shortcuts(&vars));
    }
    found.extend(from_registry());
    found.extend(from_packages());
    found.extend(from_processes());
    let mut seen = std::collections::HashSet::new();
    found.retain(|f| seen.insert(f.path.to_lowercase()));
    found
}

/// Диск доступен, а сохранённый путь больше не указывает на файл.
/// Отказ в доступе и недоступный диск не подтверждают удаление приложения.
#[cfg(windows)]
pub fn missing_on_fixed_drive(path: &Path) -> bool {
    use std::io::ErrorKind;
    use std::path::{Component, Prefix};
    use windows::{
        core::PCWSTR,
        Win32::{Storage::FileSystem::GetDriveTypeW, System::WindowsProgramming::DRIVE_FIXED},
    };

    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(disk) | Prefix::VerbatimDisk(disk)) = prefix.kind() else {
        return false;
    };
    if !path.is_absolute() {
        return false;
    }
    let root = [u16::from(disk), b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is a null-terminated UTF-16 drive root.
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != DRIVE_FIXED {
        return false;
    }
    match path.metadata() {
        Ok(metadata) => metadata.is_dir(),
        Err(error) => error.kind() == ErrorKind::NotFound,
    }
}

/// `vars` подменяет переменные окружения на время прохода: так один и тот же
/// каталог раскрывается в профиль каждого пользователя по очереди.
pub fn discover_from(apps: &[Known], vars: &[(&str, String)]) -> Vec<Found> {
        apps.iter()
        .filter_map(|app| {
            let path = app.paths.iter().find_map(|template| {
                if template.contains(['\\', '/']) {
                    expand(template, vars).filter(|p| Path::new(p).is_file())
                } else {
                    in_path(template, vars)
                }
            })?;
            Some(Found { name: app.name.clone(), path })
        })
        .collect()
}

/// Переменные каталога, собранные из одного лишь пути к профилю, — это ответ
/// для случая, когда клиент не представился. Подкаталоги AppData считаются
/// стандартными: куда их перенесла групповая политика, знает только сам
/// пользователь, и приходит это в `Discover` его окружением.
fn user_vars(profile: &str) -> Vec<(&'static str, String)> {
    vec![
        ("USERPROFILE", profile.to_string()),
        ("LOCALAPPDATA", format!(r"{profile}\AppData\Local")),
        ("APPDATA", format!(r"{profile}\AppData\Roaming")),
    ]
}

/// Профиль живого человека — это SID машины или домена (`S-1-5-21-…`). В
/// `ProfileList` рядом лежат SYSTEM (`S-1-5-18`), LOCAL SERVICE и NETWORK
/// SERVICE: именно их окружение служба и так видит, и именно оно бесполезно.
/// В `HKEY_USERS` рядом с профилем лежит ещё и его ветка классов
/// (`S-1-5-21-…_Classes`) — то же самое, только про ассоциации файлов.
// Список профилей читается только на Windows, но фильтр SID проверяется везде —
// иначе на Linux он числился бы мёртвым кодом.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_user_sid(sid: &str) -> bool {
    sid.starts_with("S-1-5-21-") && !sid.ends_with("_Classes")
}

#[cfg(not(windows))]
fn user_profiles() -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
fn user_profiles() -> Vec<String> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;
    const PROFILE_LIST: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";

    let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(PROFILE_LIST, KEY_READ) else {
        return Vec::new();
    };
    root.enum_keys()
        .flatten()
        .filter(|sid| is_user_sid(sid))
        .filter_map(|sid| {
            let entry = root.open_subkey_with_flags(&sid, KEY_READ).ok()?;
            let raw: String = entry.get_value("ProfileImagePath").ok()?;
            // Внутри бывает %SystemDrive% — это переменная службы, не человека,
            // так что раскрывается своим же окружением.
            let path = expand(raw.trim(), &[]).map(native)?;
            // Профиль удалённого пользователя остаётся в реестре ещё долго.
            Path::new(&path).is_dir().then_some(path)
        })
        .collect()
}

/// Первый найденный браузер на Chromium — для кнопки «открыть через профиль».
/// Порядок предпочтения свой, а не каталожный. Firefox и Tor сюда не годятся:
/// `--proxy-server` понимают только Chromium-браузеры, у остальных прокси живёт
/// в настройках профиля.
///
/// Ищем в окружении того, кто спрашивает: вызывает это оболочка окна, а она и
/// работает от имени человека.
pub fn browser() -> Option<Found> {
    let found = discover_from(&catalog(), &[]);
    CHROMIUM.iter().find_map(|name| found.iter().find(|f| f.name == *name).cloned())
}

/// Имена из каталога, а не пути: пути там уже описаны, и дублировать их значило
/// бы разъехаться с ними на первом же обновлении каталога.
const CHROMIUM: [&str; 4] = ["Google Chrome", "Microsoft Edge", "Brave", "Яндекс.Браузер"];

/// Firefox для профилей с движком Firefox. Tor Browser — тоже Firefox, но не
/// годится: он поднимает собственный tor и ведёт окно через него, то есть мимо
/// нашего узла.
pub fn firefox() -> Option<Found> {
    discover_from(&catalog(), &[]).into_iter().find(|f| f.name == "Mozilla Firefox")
}

/// `user.js` профиля Firefox: прокси, WebRTC и, когда попросили, защита от
/// отпечатка.
///
/// Флага `--proxy-server` у Firefox нет, прокси живёт в настройках профиля, а
/// `user.js` Firefox перечитывает на каждом запуске и накладывает поверх
/// `prefs.js` — поэтому файл пишется целиком перед каждым открытием, и порт
/// нового сеанса попадает в окно, даже если человек крутил настройки руками.
///
/// Три строки здесь держат обещание «мимо узла ни такта», и каждая закрывает
/// свою дверь. `failover_direct = false`: иначе Firefox, не достучавшись до
/// прокси, идёт напрямую — ровно тогда, когда sing-box сеанса умер.
/// `socks_remote_dns = true`: иначе имена разрешает система, мимо узла.
/// `ice.proxy_only = true`: WebRTC собирает кандидатов по UDP с настоящих
/// интерфейсов, и без неё STUN показал бы сайту настоящий адрес — у Chromium
/// то же закрывает `disable_non_proxied_udp`. DoH (`trr.mode = 5`) выключен по
/// той же причине: у него свой резолвер и своё решение, куда ходить.
///
/// Геолокация выключена целиком: Firefox спрашивает местоположение у сервиса
/// по списку окрестных точек Wi-Fi, и через любой прокси это настоящий адрес
/// человека. Язык ставится, только если выбран, — тогда и английский RFP не
/// навязывает (`spoof_english = 1`). Сторож — `firefox_never_goes_around_the_proxy`.
pub fn firefox_user_js(port: u16, lang: &str, once: bool, compatibility: bool) -> String {
    let mut prefs: Vec<(&str, String)> = vec![
        ("network.proxy.type", "1".into()),
        ("network.proxy.socks", "\"127.0.0.1\"".into()),
        ("network.proxy.socks_port", port.to_string()),
        ("network.proxy.socks_version", "5".into()),
        ("network.proxy.socks_remote_dns", "true".into()),
        ("network.proxy.failover_direct", "false".into()),
        ("network.trr.mode", "5".into()),
        ("network.dns.disablePrefetch", "true".into()),
        ("media.peerconnection.ice.proxy_only", "true".into()),
        ("media.peerconnection.ice.default_address_only", "true".into()),
        ("media.peerconnection.ice.no_host", "true".into()),
        ("geo.enabled", "false".into()),
        // Одноразовому восстанавливать нечего; остальным — вкладки прошлого
        // раза, как у Chromium с `--restore-last-session`.
        ("browser.startup.page", if once { "0" } else { "3" }.into()),
        ("browser.shell.checkDefaultBrowser", "false".into()),
        ("browser.aboutwelcome.enabled", "false".into()),
        ("datareporting.policy.dataSubmissionPolicyBypassNotification", "true".into()),
        ("datareporting.healthreport.uploadEnabled", "false".into()),
        ("toolkit.telemetry.enabled", "false".into()),
        ("app.normandy.enabled", "false".into()),
    ];
    // Пишем оба значения явно: Firefox сохраняет применённый прежде user.js в
    // prefs.js, поэтому простое отсутствие строки не выключило бы RFP у уже
    // открывавшегося профиля. Транспортные запреты выше от этого не ослабевают.
    prefs.push(("privacy.resistFingerprinting", (!compatibility).to_string()));
    if !lang.is_empty() {
        prefs.push(("intl.accept_languages", serde_json::Value::String(lang.to_string()).to_string()));
        prefs.push(("privacy.spoof_english", "1".into()));
    }
    prefs.iter().map(|(name, value)| format!("user_pref(\"{name}\", {value});\n")).collect()
}

/// Ярлыки меню «Пуск» — список того, что человек сам считает своими
/// программами: туда попадает и то, что не регистрируется в `Uninstall`, и
/// распакованное руками, если для него делали ярлык. Имя ярлыка вдобавок
/// человеческое («Telegram Desktop»), а не имя файла.
///
/// Каталогов два: общий и пользовательский, и второй раскрывается окружением
/// спрашивающего — так же, как и всё остальное пользовательское.
fn from_shortcuts(vars: &[(&str, String)]) -> Vec<Found> {
    const MENUS: [&str; 2] = [
        r"%ProgramData%\Microsoft\Windows\Start Menu\Programs",
        r"%APPDATA%\Microsoft\Windows\Start Menu\Programs",
    ];
    let system = expand("%SystemRoot%", &[]).unwrap_or_default();
    MENUS
        .iter()
        .filter_map(|menu| expand(menu, vars))
        .flat_map(|menu| shortcuts_in(Path::new(&menu), 0))
        .filter(|found| is_own_process(&found.path, &system))
        .collect()
}

/// Меню разложено по подпапкам вендоров, поэтому обход рекурсивный. Предел
/// глубины — против junction, которым Windows умеет закольцевать дерево.
fn shortcuts_in(dir: &Path, depth: usize) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < 6 {
                out.extend(shortcuts_in(&path, depth + 1));
            }
            continue;
        }
        let Some(file) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        if !file.to_lowercase().ends_with(".lnk") {
            continue;
        }
        let name = file[..file.len() - ".lnk".len()].to_string();
        // Ярлык на справку или на сайт вендора цели-exe не имеет и отсеется сам,
        // а вот «Удалить...» рядом с программой лежит почти всегда.
        if let Some(target) = std::fs::read(&path).ok().as_deref().and_then(shortcut_target) {
            // Имя файла отделяем сами: в цели ярлыка разделитель всегда
            // windows-овский, чей бы Path нас ни разбирал.
            let file = target.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
            if !file.starts_with("unins") {
                out.push(Found { name, path: target });
            }
        }
    }
    out
}

/// Разбор `.lnk` (MS-SHLLINK): заголовок фиксированной длины, за ним по флагам
/// идут списки, а нужный нам путь лежит в блоке `LinkInfo`. Ярлыки на
/// приложения Store сюда не попадут — у них вместо пути идентификатор пакета,
/// но пакеты мы и так перечисляем отдельно.
///
/// ponytail: читается только `LocalBasePath` в юникоде и его ASCII-вариант,
/// сетевые цели (`CommonNetworkRelativeLink`) пропускаются. Потолок — ярлык на
/// программу с сетевого диска не найдётся; апгрейд — дочитать вторую половину
/// структуры, когда такой случай появится.
fn shortcut_target(lnk: &[u8]) -> Option<String> {
    const HEADER: usize = 0x4C;
    const HAS_TARGET_LIST: u32 = 1;
    const HAS_LINK_INFO: u32 = 1 << 1;
    const HAS_LOCAL_PATH: u32 = 1;

    let u32_at = |at: usize| -> Option<u32> { Some(u32::from_le_bytes(lnk.get(at..at + 4)?.try_into().ok()?)) };
    if u32_at(0)? as usize != HEADER {
        return None;
    }
    let flags = u32_at(20)?;
    let mut at = HEADER;
    if flags & HAS_TARGET_LIST != 0 {
        at += 2 + u16::from_le_bytes(lnk.get(at..at + 2)?.try_into().ok()?) as usize;
    }
    if flags & HAS_LINK_INFO == 0 || u32_at(at + 8)? & HAS_LOCAL_PATH == 0 {
        return None;
    }
    // Юникодная половина структуры появилась позже и есть не у всех ярлыков:
    // видно это по длине заголовка блока, и от неё же зависит, где лежат строки.
    let unicode = u32_at(at + 4)? >= 0x24;
    let string_at = |offset_field: usize| -> Option<String> {
        let start = at + u32_at(offset_field)? as usize;
        let raw = lnk.get(start..)?;
        match unicode {
            true => {
                let chars: Vec<u16> =
                    raw.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).take_while(|c| *c != 0).collect();
                String::from_utf16(&chars).ok()
            }
            // Однобайтовая половина — в кодовой странице системы, и угадывать её
            // мы не станем: не ASCII — пусть находится другим источником.
            false => {
                let bytes: Vec<u8> = raw.iter().copied().take_while(|b| *b != 0).collect();
                bytes.is_ascii().then(|| String::from_utf8_lossy(&bytes).into_owned())
            }
        }
    };
    let path = string_at(at + if unicode { 28 } else { 16 })?;
    // Суффикс общего пути дописывается редко — обычно путь уже целый, — но
    // когда он есть, без него вместо файла получится каталог.
    let suffix = string_at(at + if unicode { 32 } else { 24 }).unwrap_or_default();
    Some(path + &suffix)
}

/// Что работает прямо сейчас. Единственный источник, отвечающий про машину, а
/// не про установленное: распакованный архив, программа из «Загрузок», игра из
/// библиотеки Steam на втором диске — ничего этого в реестре нет и не будет.
/// Чужие per-app-фаерволы (Portmaster, simplewall, OpenSnitch) на этом и стоят:
/// список строится из того, кто реально работает, а не из того, что кто-то
/// когда-то установил.
///
/// Идёт последним: имя тут — просто имя файла, и человеческое имя из каталога
/// или реестра выигрывает дедуп.
#[cfg(not(windows))]
fn from_processes() -> Vec<Found> {
    Vec::new()
}

#[cfg(windows)]
fn from_processes() -> Vec<Found> {
    // Служба видит все процессы машины, включая начинку Windows: её отсекаем
    // по каталогу. Предлагать человеку выбрать svchost — это не «полный
    // список», это ловушка: под правило попадут и службы, и обновления.
    let system = expand("%SystemRoot%", &[]).unwrap_or_default().to_lowercase();
    let mut out = Vec::new();
    for pid in pids() {
        let Some(path) = image_path(pid) else { continue };
        if !is_own_process(&path, &system) {
            continue;
        }
        let name = Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        out.push(Found { name, path });
    }
    out
}

/// Что у человека сейчас запущено — тот же обход, что и у автообнаружения, и
/// та же отсечка начинки Windows по каталогу.
///
/// Наружу он нужен службе ради ответа на `Request::Fenced`: заперто при
/// включённом приватном режиме всё, чего нет в белом списке, и назвать этот
/// список можно, только зная, что вообще работает. Второго обхода заводить
/// нельзя — разойдись он с автообнаружением отсечкой, и приложение, которое
/// показано запертым, невозможно было бы найти в списке, чтобы выбрать.
pub fn running() -> Vec<Found> {
    from_processes()
}

/// Путь к образу процесса по номеру — снаружи он нужен службе: она называет в
/// журнале того, кто прислал разрушающую команду (`note_caller`). unix-сокет
/// на этот вопрос отвечает не хуже именованного канала — `SO_PEERCRED` в
/// `core-ipc` называет pid, а имя по pid здесь.
#[cfg(windows)]
pub fn process_path(pid: u32) -> Option<String> {
    image_path(pid)
}

/// `/proc/<pid>/exe` — символьная ссылка на исполняемый файл, и её содержимое
/// живёт в пространстве имён того, кто её читает: подделать чужому процессу
/// нечем. Отсутствие (процесс уже завершился, доступ запрещён) — не ошибка,
/// а то же самое «не знаем», что и молчание `note_caller` на пустом ответе.
#[cfg(target_os = "linux")]
pub fn process_path(pid: u32) -> Option<String> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok().map(|p| p.to_string_lossy().into_owned())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn process_path(_pid: u32) -> Option<String> {
    None
}

/// Путь к образу процесса по его номеру. Одна на два источника — список
/// установленного (`from_processes`) и владельца порта (`port_owners`): оба
/// спрашивают Windows об одном и том же, и разъехаться им незачем.
#[cfg(windows)]
fn image_path(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // Ограниченный доступ хватает для имени и не требует прав на сам
    // процесс: защищённые процессы иначе отвечали бы отказом.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0u16; 260 * 2];
    let mut len = buffer.len() as u32;
    // SAFETY: буфер и длина — наши, дескриптор жив до CloseHandle ниже.
    unsafe {
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buffer.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        ok.is_ok().then(|| String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

/// Процесс человека, а не начинка Windows. Начинку отсекаем по каталогу:
/// предлагать выбрать svchost — это не «полный список», а ловушка, под правило
/// попали бы и службы, и обновления системы.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_own_process(path: &str, system: &str) -> bool {
    is_exe(path) && (system.is_empty() || !path.to_lowercase().starts_with(&system.to_lowercase()))
}

/// Все номера процессов машины.
///
/// Буфер растёт, пока не окажется свободного места: «сколько не влезло»
/// `EnumProcesses` не сообщает вовсе, и полностью заполненный буфер — это и
/// есть «может быть, влезло не всё». Начинаем с 4096: столько процессов не
/// бывает даже на сервере, так что второй заход — случай почти теоретический,
/// а вот молча потерянный хвост списка означал бы приложение, которое человек
/// не нашёл и потому оставил без туннеля.
#[cfg(windows)]
fn pids() -> Vec<u32> {
    use windows::Win32::System::ProcessStatus::EnumProcesses;

    let mut pids = vec![0u32; 4096];
    loop {
        let mut filled = 0u32;
        let size = std::mem::size_of_val(&pids[..]) as u32;
        // SAFETY: размер передаётся в байтах, ответ — сколько байт заполнено.
        if unsafe { EnumProcesses(pids.as_mut_ptr(), size, &mut filled) }.is_err() {
            return Vec::new();
        }
        let count = filled as usize / std::mem::size_of::<u32>();
        if count < pids.len() {
            pids.truncate(count);
            return pids;
        }
        pids.resize(pids.len() * 2, 0);
    }
}

/// Кто владеет локальным портом: `(протокол, порт)` → путь к его exe.
///
/// Заведено ради панели соединений. Имя процесса раньше приходило от sing-box
/// в `metadata.processPath`, но он заполняет это поле, только если поиск
/// процесса кому-то нужен, — то есть если в маршрутизации стоит правило по
/// `process_path`. Такого правила у нас нет ни одного и не будет: один матчер
/// где угодно в наборе заставлял sing-box выяснять процесс **каждому**
/// соединению машины (снимок таблицы TCP/UDP плюс открытие чужого процесса на
/// каждый `connect`), и это ровно тот расход, из-за которого весь слой
/// переделывали. Поле молча опустело, и панель писала «без процесса» всем
/// подряд.
///
/// Спрашиваем то же самое сами и на других условиях: один снимок таблицы на
/// запрос вместо снимка на соединение, и только пока панель открыта. Отбора
/// приложений это не касается вовсе — он держится на брандмауэре, и пустая
/// карта его не меняет.
///
/// Только IPv4: адреса v6 у нашего TUN нет, и v6-сокет в туннель не заходит.
#[cfg(not(windows))]
pub fn port_owners() -> BTreeMap<(&'static str, u16), Owner> {
    BTreeMap::new()
}

#[cfg(windows)]
pub fn port_owners() -> BTreeMap<(&'static str, u16), Owner> {
    // Один процесс держит десятки сокетов: путь по номеру спрашиваем раз.
    let mut paths: BTreeMap<u32, Option<String>> = BTreeMap::new();
    let rows: Vec<((&'static str, u16), (String, u32))> = tcp_rows().into_iter().chain(udp_rows()).collect();
    fold_owners(rows.into_iter().filter_map(|(key, (addr, pid))| {
        paths.entry(pid).or_insert_with(|| image_path(pid)).clone().map(|path| (key, (addr, path)))
    }))
}

/// Кто держит локальный порт.
///
/// Обычный случай — один процесс, и адрес ему не нужен вовсе: тот же номер
/// порта на нескольких локальных адресах держит один и тот же exe (слушающий
/// сокет и установленное соединение — две строки одной таблицы). Адрес
/// спрашивается только там, где на порту действительно двое.
///
/// Почему не всегда: адрес соединения приходит от sing-box
/// (`metadata.sourceIP`), а список портов — из таблицы сокетов Windows, и
/// совпадение этих двух записей проверяемо только на живой машине. Сверяй мы
/// адрес всегда — расхождение стоило бы имени у **каждой** строки панели;
/// сверяя только на спорном порту, мы рискуем ровно тем, что и так уже
/// потеряно.
#[derive(Debug, Clone, PartialEq)]
pub enum Owner {
    /// Порт держит один процесс, на всех своих адресах.
    One(String),
    /// Локальный адрес → путь. Ключ сверяется с `metadata.sourceIP`.
    Split(BTreeMap<String, String>),
}

impl Owner {
    /// Путь к exe. `addr` — локальный адрес соединения; спрашивается он только
    /// у спорного порта, а `None` означает «назвать нечем» — и это лучше, чем
    /// назвать чужим: панель открывают, чтобы узнать, кто ходит, а уверенный
    /// неправильный ответ в средстве приватности хуже пустоты.
    pub fn path(&self, addr: &str) -> Option<&str> {
        match self {
            Owner::One(path) => Some(path),
            Owner::Split(by_addr) => by_addr.get(addr).map(String::as_str),
        }
    }
}

/// Сворачивание снимка в карту. Отдельно от Win32 потому, что здесь и живёт
/// единственное решение, которое можно принять неверно, — что делать со
/// столкновением.
///
/// Спорят на самом деле не за порт, а за пару «адрес + порт»: два разных
/// процесса на одном номере с разных адресов — обычное дело, и раньше имени
/// лишались оба. Теперь их разводит адрес, а выбрасывается только то, что
/// неразличимо и с ним: одна пара, названная двумя путями. Сторож —
/// `a_clashing_port_has_no_owner`.
#[cfg_attr(not(windows), allow(dead_code))]
fn fold_owners(
    rows: impl Iterator<Item = ((&'static str, u16), (String, String))>,
) -> BTreeMap<(&'static str, u16), Owner> {
    use std::collections::btree_map::Entry;

    let mut by_key: BTreeMap<(&'static str, u16), BTreeMap<String, String>> = BTreeMap::new();
    let mut clashed: std::collections::BTreeSet<((&'static str, u16), String)> = Default::default();
    for (key, (addr, path)) in rows {
        match by_key.entry(key).or_default().entry(addr.clone()) {
            // Тот же процесс на том же адресе — обычное дело: строка про
            // прослушивание и строка про установленное соединение.
            Entry::Occupied(kept) if kept.get().eq_ignore_ascii_case(&path) => {}
            Entry::Occupied(_) => {
                clashed.insert((key, addr));
            }
            Entry::Vacant(slot) => {
                slot.insert(path);
            }
        }
    }
    by_key
        .into_iter()
        .filter_map(|(key, mut by_addr)| {
            by_addr.retain(|addr, _| !clashed.contains(&(key, addr.clone())));
            let first = by_addr.values().next()?.clone();
            let same = by_addr.values().all(|path| path.eq_ignore_ascii_case(&first));
            // Один и тот же путь на всех адресах — это один владелец, и
            // спрашивать у него адрес незачем.
            Some((key, if same { Owner::One(first) } else { Owner::Split(by_addr) }))
        })
        .collect()
}

/// Строки таблицы TCP: `(("tcp", локальный порт), номер процесса)`.
///
/// `CONNECTIONS`, а не `ALL`: слушающие сокеты нам не нужны вовсе, а мешают —
/// слушатель на порту и чужое исходящее с того же номера столкнулись бы, и
/// имени лишились бы оба.
#[cfg(windows)]
fn tcp_rows() -> Vec<((&'static str, u16), (String, u32))> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_CONNECTIONS,
    };

    let Some(buf) = table(|ptr, size| unsafe {
        GetExtendedTcpTable(ptr, size, false, AF_INET, TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
    }) else {
        return Vec::new();
    };
    // SAFETY: буфер заполнен самой Windows по этой же форме и выровнен на u32.
    // Смещаемся от адреса поля, а не от ссылки на него: в объявлении массив
    // длиной в одну строку, и ссылка обещала бы ровно одну.
    unsafe {
        let table = buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID;
        let rows = std::ptr::addr_of!((*table).table) as *const MIB_TCPROW_OWNER_PID;
        (0..(*table).dwNumEntries as usize)
            .map(|i| {
                let row = &*rows.add(i);
                (("tcp", host_port(row.dwLocalPort)), (host_addr(row.dwLocalAddr), row.dwOwningPid))
            })
            .collect()
    }
}

/// То же для UDP. Удалённого адреса у строки нет вовсе, но он и не нужен:
/// сверяемся по локальному порту.
#[cfg(windows)]
fn udp_rows() -> Vec<((&'static str, u16), (String, u32))> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedUdpTable, MIB_UDPROW_OWNER_PID, MIB_UDPTABLE_OWNER_PID, UDP_TABLE_OWNER_PID,
    };

    let Some(buf) = table(|ptr, size| unsafe {
        GetExtendedUdpTable(ptr, size, false, AF_INET, UDP_TABLE_OWNER_PID, 0)
    }) else {
        return Vec::new();
    };
    // SAFETY: та же форма, тот же источник.
    unsafe {
        let table = buf.as_ptr() as *const MIB_UDPTABLE_OWNER_PID;
        let rows = std::ptr::addr_of!((*table).table) as *const MIB_UDPROW_OWNER_PID;
        (0..(*table).dwNumEntries as usize)
            .map(|i| {
                let row = &*rows.add(i);
                (("udp", host_port(row.dwLocalPort)), (host_addr(row.dwLocalAddr), row.dwOwningPid))
            })
            .collect()
    }
}

#[cfg(windows)]
const AF_INET: u32 = 2;

/// Порт в строке таблицы лежит в сетевом порядке байт в младшем слове DWORD.
#[cfg(windows)]
fn host_port(raw: u32) -> u16 {
    u16::from_be(raw as u16)
}

/// Локальный адрес — там же и так же: сетевой порядок байт в DWORD. Пишется
/// строкой, потому что сверяется он со строкой из Clash API (`sourceIP`), а не
/// с числом.
#[cfg(windows)]
fn host_addr(raw: u32) -> String {
    std::net::Ipv4Addr::from(u32::from_be(raw)).to_string()
}

/// Двухзаходный вызов `GetExtended*Table`: сначала спрашиваем размер, потом
/// читаем. Буфер держим в `Vec<u32>` — так он выровнен под структуру, которую
/// Windows в него пишет, а `Vec<u8>` выравнивания не обещает.
///
/// Между заходами таблица растёт, поэтому размер перечитывается: отказ по
/// нехватке места — не ошибка, а обычный ответ первого захода. Кругов четыре, а
/// не «пока не выйдет»: таблица сокетов меняется всегда, и цикл без потолка тут
/// значит зависшую службу.
#[cfg(windows)]
fn table(mut call: impl FnMut(Option<*mut std::ffi::c_void>, *mut u32) -> u32) -> Option<Vec<u32>> {
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    let mut size = 0u32;
    let mut buf: Vec<u32> = Vec::new();
    for _ in 0..4 {
        let code = call((!buf.is_empty()).then(|| buf.as_mut_ptr() as *mut std::ffi::c_void), &mut size);
        if code == 0 && !buf.is_empty() {
            return Some(buf);
        }
        if code != 0 && code != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
        buf = vec![0u32; (size as usize).div_ceil(4).max(1)];
    }
    None
}

/// Путь в том виде, в каком его увидит sing-box.
///
/// Правило `process_path` он сверяет побайтово — `processMap[ProcessPath]`,
/// поиск по ключу, никакой нормализации, — а путь процесса Windows отдаёт таким,
/// как тот записан в файловой системе: `C:\Windows\System32\OpenSSH\ssh.exe`.
/// Наш же путь приходит из `PATH` (`C:\WINDOWS\system32\…`), из реестра или
/// прямо из поля ввода, и регистр там какой угодно. Разойдись они на один
/// символ — правило не совпадает, соединение уходит по `final: direct`, а
/// брандмауэр про регистр не знает и блокирует исправно. Получается худшее из
/// возможного: туннель поднят — приложение идёт мимо него, туннель упал —
/// приложение без сети.
pub fn canonical(path: &str) -> String {
    let Ok(full) = std::fs::canonicalize(path) else { return path.to_string() };
    let full = full.to_string_lossy().into_owned();
    // canonicalize отдаёт путь с префиксом расширенной длины, а Windows
    // показывает процесс без него.
    match full.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => full.strip_prefix(r"\\?\").unwrap_or(&full).to_string(),
    }
}

/// Иконка приложения как PNG в data-URL — окно показывает её прямо в `<img>`.
/// Не Windows, не exe, нет ресурса — `None`, и список обходится без картинки.
pub fn icon(path: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let base64 = windows_icons::get_icon_base64_by_path(path).ok()?;
        Some(format!("data:image/png;base64,{base64}"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Раскрывает `%VAR%`: сначала из `vars`, потом из окружения процесса. Нет
/// переменной — нет и пути: значит эта ветка каталога к текущей системе не
/// относится.
pub fn expand(template: &str, vars: &[(&str, String)]) -> Option<String> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        let end = after.find('%')?;
        out.push_str(&rest[..start]);
        out.push_str(&var(&after[..end], vars)?);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// Разделитель приводится к родному. Реестр не обязан писать путь через `\`:
/// кроссплатформенные установщики кладут туда `C:/Program Files/...`, и это
/// такой же валидный путь для самой Windows. Но правило sing-box сравнивает
/// `process_path` строкой, а реальный процесс всегда приходит с `\` — правило
/// с чужим разделителем не совпало бы молча, и выбранное приложение ушло бы
/// мимо туннеля. Нормализуем на выходе из реестра, ближе к правилу поздно.
#[cfg(windows)]
fn native(path: String) -> String {
    path.replace('/', "\\")
}

#[cfg(not(windows))]
fn native(path: String) -> String {
    path
}

/// Имена переменных в Windows регистронезависимы, и в каталоге они написаны
/// так, как принято у людей (`%ProgramFiles(x86)%`), а не как в реестре.
fn var(name: &str, vars: &[(&str, String)]) -> Option<String> {
    vars.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var(name).ok())
}

fn in_path(name: &str, vars: &[(&str, String)]) -> Option<String> {
    // PATH из vars — пользовательский, из окружения — свой, службы.
    let path = match vars.iter().find(|(key, _)| *key == "PATH") {
        Some((_, path)) => std::ffi::OsString::from(path),
        None => std::env::var_os("PATH")?,
    };
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

/// `DisplayIcon` — это ресурс иконки, а не путь: `"C:\p\app.exe",0`,
/// `C:\p\app.exe,0`, иногда просто `.ico` из кэша установщика. Нас интересует
/// только тот случай, когда за иконкой стоит настоящий exe: маршрутизация
/// sing-box работает по `process_path`, у `.ico` перехватывать нечего.
// Разбор реестровых значений вызывается только на Windows, но тестами покрыт
// везде — иначе на Linux он числился бы мёртвым кодом.
#[cfg_attr(not(windows), allow(dead_code))]
fn exe_from_icon_resource(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let path = match raw.strip_prefix('"') {
        // В кавычках путь целиком, индекс иконки — уже за закрывающей.
        Some(rest) => rest.split('"').next()?,
        None => match raw.rsplit_once(',') {
            // Запятая отрезается, только если за ней действительно индекс:
            // в самом пути запятая тоже встречается.
            Some((head, index)) if index.trim().parse::<i32>().is_ok() => head,
            _ => raw,
        },
    };
    let path = expand(path.trim(), &[]).map(native)?;
    is_exe(&path).then_some(path)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn is_exe(path: &str) -> bool {
    path.len() > 4 && path[path.len() - 4..].eq_ignore_ascii_case(".exe") && Path::new(path).is_file()
}

#[cfg(not(windows))]
fn from_registry() -> Vec<Found> {
    Vec::new()
}

#[cfg(windows)]
fn from_registry() -> Vec<Found> {
    use winreg::enums::KEY_READ;
    use winreg::RegKey;

    // Ветки есть и у машины, и у каждого пользователя; 32-битные программы на
    // 64-битной системе живут в своей.
    const UNINSTALL: [&str; 2] = [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    const APP_PATHS: [&str; 2] = [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths",
    ];

    let mut out = Vec::new();
    for (hive, branch) in branches(&UNINSTALL) {
        let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(&branch, KEY_READ) else { continue };
        for key in root.enum_keys().flatten() {
            let Ok(entry) = root.open_subkey_with_flags(&key, KEY_READ) else { continue };
            // Обновления и системные компоненты — не программы пользователя.
            if entry.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 {
                continue;
            }
            let Ok(name) = entry.get_value::<String, _>("DisplayName") else { continue };
            let name = name.trim();
            // `DisplayIcon` — почти всегда главный exe, но пишут его не все;
            // тогда остаётся каталог установки, где exe надо ещё и опознать.
            let path = entry
                .get_value::<String, _>("DisplayIcon")
                .ok()
                .and_then(|resource| exe_from_icon_resource(&resource))
                .or_else(|| {
                    let location = entry.get_value::<String, _>("InstallLocation").ok()?;
                    main_exe(Path::new(&expand(location.trim(), &[])?), name)
                });
            if let Some(path) = path {
                out.push(Found { name: name.to_string(), path });
            }
        }
    }
    // `App Paths` — канонический ответ Windows на вопрос «где лежит этот exe».
    // Подбирает то, у чего в `Uninstall` иконкой стоит `.ico`.
    for (hive, branch) in branches(&APP_PATHS) {
        let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(&branch, KEY_READ) else { continue };
        for key in root.enum_keys().flatten() {
            let Ok(entry) = root.open_subkey_with_flags(&key, KEY_READ) else { continue };
            let Ok(raw) = entry.get_value::<String, _>("") else { continue };
            let Some(path) = expand(raw.trim().trim_matches('"'), &[]).map(native) else { continue };
            if is_exe(&path) {
                // Имени тут нет, есть только `chrome.exe` — сойдёт как запасное:
                // записи с человеческим именем пришли раньше и выиграют дедуп.
                out.push(Found { name: key.trim_end_matches(".exe").to_string(), path });
            }
        }
    }
    out
}

/// Одна и та же ветка у машины и у каждого пользователя. Собственный
/// `HKEY_CURRENT_USER` службе бесполезен ровно так же, как её `%USERPROFILE%`:
/// под LocalSystem это hive SYSTEM, и установленного «для меня» — VS Code,
/// Discord, Telegram — там нет вовсе. Настоящие ветки лежат в `HKEY_USERS`.
///
/// ponytail: видны только загруженные hive, то есть вошедших в систему. Профиль
/// вышедшего лежит файлом `NTUSER.DAT` и требует `RegLoadKey` с
/// `SeRestorePrivilege`. Потолок — программы такого пользователя не найдутся;
/// апгрейд — грузить hive руками, когда это кому-нибудь понадобится.
#[cfg(windows)]
fn branches(under: &[&str]) -> Vec<(winreg::HKEY, String)> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, HKEY_USERS, KEY_READ};
    use winreg::RegKey;

    let mut out: Vec<(winreg::HKEY, String)> =
        under.iter().map(|branch| (HKEY_LOCAL_MACHINE, branch.to_string())).collect();
    let Ok(users) = RegKey::predef(HKEY_USERS).open_subkey_with_flags("", KEY_READ) else { return out };
    for sid in users.enum_keys().flatten().filter(|sid| is_user_sid(sid)) {
        out.extend(under.iter().map(|branch| (HKEY_USERS, format!(r"{sid}\{branch}"))));
    }
    out
}

/// Какой exe в каталоге установки главный — вопрос без надёжного ответа, а
/// ошибиться тут дороже, чем промолчать: в туннель попадёт не то приложение.
/// Поэтому только два бесспорных случая — имя exe совпадает с именем программы
/// или exe в каталоге ровно один. Деинсталляторы не в счёт: они есть почти
/// везде и «единственным» exe оказались бы чаще всех.
#[cfg_attr(not(windows), allow(dead_code))]
fn main_exe(dir: &Path, name: &str) -> Option<String> {
    let simplify = |s: &str| s.to_lowercase().replace([' ', '-', '_'], "");
    let mut exes: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|file| file.to_lowercase().ends_with(".exe"))
        .filter(|file| !file.to_lowercase().starts_with("unins"))
        .collect();
    let wanted = simplify(name);
    exes.sort();
    let exe = exes
        .iter()
        .find(|file| simplify(file.trim_end_matches(".exe")) == wanted)
        .or_else(|| exes.first().filter(|_| exes.len() == 1))?;
    Some(dir.join(exe).to_string_lossy().into_owned())
}

/// Пакеты MSIX лежат в одном общем каталоге, папкой на пакет, и какой exe в
/// пакете главный — знает только манифест внутри самой папки. Поэтому здесь
/// каталог всё-таки читается: на один уровень, по кнопке, и деваться некуда —
/// имя папки несёт версию (`Claude_1.6608.0.0_x64__pzs8sxrjxfjjc`), поимённо
/// такое не перечислить. Учёт пакетов ведёт ещё и реестр (`AppModel\Repository`),
/// но это та же работа через ключ, который виден одному лишь SYSTEM.
fn from_packages() -> Vec<Found> {
    let Some(root) = expand(r"%ProgramFiles%\WindowsApps", &[]) else { return Vec::new() };
    packages_in(Path::new(&root))
}

/// Сам каталог закрыт ACL: под администратором тут отказ, под службой — список.
/// Отказ и отсутствие каталога одинаково значат «пакетов не нашлось».
fn packages_in(root: &Path) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out = Vec::new();
    for package in entries.flatten() {
        let dir = package.path();
        // Нет манифеста — нет и пакета; у фреймворков и языковых довесков он
        // есть, но приложений внутри не окажется, и они отсеются сами.
        let Ok(manifest) = std::fs::read_to_string(dir.join("AppxManifest.xml")) else { continue };
        let name = package_name(&manifest, &dir);
        out.extend(package_exes(&manifest, &dir).into_iter().map(|path| Found { name: name.clone(), path }));
    }
    out
}

/// Имя пакета Windows хранит ссылкой на ресурс (`ms-resource:AppName`), а
/// разрешать её без запущенного пакета нечем. Тогда сойдёт первое поле имени
/// папки: человек узнаёт «Claude» и в `Claude_1.6608.0.0_x64__pzs8sxrjxfjjc`.
fn package_name(manifest: &str, dir: &Path) -> String {
    manifest
        .split_once("<DisplayName>")
        .and_then(|(_, rest)| rest.split_once("</DisplayName>"))
        .map(|(name, _)| name.trim().to_string())
        .filter(|name| !name.is_empty() && !name.starts_with("ms-resource:"))
        .unwrap_or_else(|| {
            let folder = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            folder.split('_').next().unwrap_or(&folder).to_string()
        })
}

/// Комментарии и CDATA — единственные места, где `<Application` стоит, ничего
/// не объявляя: закомментированный блок в манифесте бывает и у хороших пакетов,
/// а разбор подстрокой видел бы там приложение и заводил бы человеку exe,
/// которого в пакете нет.
///
/// Незакрытый комментарий — это обрубленный манифест: остаток выбрасывается
/// целиком, потому что разобрать его наполовину значит соврать половиной.
fn strip_noise(xml: &str) -> String {
    const PAIRS: [(&str, &str); 2] = [("<!--", "-->"), ("<![CDATA[", "]]>")];

    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    loop {
        let next = PAIRS
            .iter()
            .filter_map(|(open, close)| rest.find(open).map(|at| (at, *open, *close)))
            .min_by_key(|(at, _, _)| *at);
        let Some((at, open, close)) = next else { break };
        out.push_str(&rest[..at]);
        let after = &rest[at + open.len()..];
        match after.find(close) {
            Some(end) => rest = &after[end + close.len()..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Из манифеста нужен ровно один атрибут — `Executable` у `<Application>`.
///
/// ponytail: разбор подстрокой вместо XML. Комментарии и CDATA вырезаны
/// (`strip_noise`), но остаётся сам способ: `Executable="…"` внутри чужого
/// значения атрибута будет прочитан как настоящий. Апгрейд — `quick-xml`, если
/// такой манифест однажды попадётся; полноценный разбор ради одного атрибута не
/// окупается.
fn package_exes(manifest: &str, dir: &Path) -> Vec<String> {
    strip_noise(manifest)
        .split("<Application ")
        .skip(1)
        .filter_map(|app| {
            let app = app.split("</Application>").next().unwrap_or(app);
            // Приложение, которого нет в «Пуске», — служебное: хелпер обновления,
            // фоновая задача. В списке человек его всё равно не опознает.
            if app.contains(r#"AppListEntry="none""#) {
                return None;
            }
            let exe = attr(app, "Executable")?;
            let path = dir.join(exe.replace('\\', std::path::MAIN_SEPARATOR_STR)).to_string_lossy().into_owned();
            is_exe(&path).then_some(path)
        })
        .collect()
}

/// Пакет MSIX переезжает при каждом обновлении: версия стоит прямо в имени
/// папки. Выбранное приложение после обновления просто исчезло бы из обоих
/// слоёв разом — sing-box не нашёл бы его `process_path`, брандмауэр не нашёл
/// бы свой `program=`, — и оно пошло бы напрямую, никому об этом не сказав.
/// Поэтому путь переспрашивается: в имени `Claude_1.6608.0.0_x64__pzs8sxrjxfjjc`
/// неизменны первое поле и хвост после `__` (хеш издателя), по ним новая папка
/// и находится. Хвост пути внутри пакета остаётся тем же.
pub fn rebind(path: &str) -> Option<String> {
    // Файл на месте — значит и переезда не было; это же и весь расход в мирное время.
    if Path::new(path).is_file() {
        return None;
    }
    let (root, sep, rest) = split_windowsapps(path)?;
    let (old, tail) = rest.split_once(['\\', '/'])?;
    let identity = package_identity(old)?;
    std::fs::read_dir(root).ok()?.flatten().find_map(|entry| {
        let folder = entry.file_name().to_string_lossy().into_owned();
        if package_identity(&folder)? != identity {
            return None;
        }
        let candidate = format!("{root}{sep}{folder}{sep}{tail}");
        Path::new(&candidate).is_file().then_some(candidate)
    })
}

/// `to_ascii_lowercase` вместо `to_lowercase` не ради скорости: он не меняет
/// длину строки, и байтовые смещения из копии остаются годными для оригинала —
/// в пути бывает и кириллица (имя профиля).
fn split_windowsapps(path: &str) -> Option<(&str, char, &str)> {
    let lower = path.to_ascii_lowercase();
    let at = lower.find(r"\windowsapps\").or_else(|| lower.find("/windowsapps/"))?;
    let sep = path[at..].chars().next()?;
    let end = at + 1 + "windowsapps".len();
    Some((&path[..end], sep, path.get(end + 1..)?))
}

/// Имя папки пакета — `Имя_Версия_Архитектура__Хеш`; между версиями держатся
/// только края. Нет `__` — это не пакет, и переспрашивать нечего.
fn package_identity(folder: &str) -> Option<(String, String)> {
    let (name, rest) = folder.split_once('_')?;
    let (_, hash) = rest.rsplit_once("__")?;
    Some((name.to_lowercase(), hash.to_lowercase()))
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    tag.split_once(&format!("{name}=\""))?.1.split('"').next()
}

/// Процесс и его прямые дети — по снимку процессов системы.
#[cfg(windows)]
fn with_children(pid: u32) -> Vec<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut pids = vec![pid];
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return pids;
    };
    let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = unsafe { Process32FirstW(snap, &mut entry) }.is_ok();
    while more {
        if entry.th32ParentProcessID == pid {
            pids.push(entry.th32ProcessID);
        }
        more = unsafe { Process32NextW(snap, &mut entry) }.is_ok();
    }
    let _ = unsafe { CloseHandle(snap) };
    pids
}

/// Значок окна браузерного сеанса — тот, что видно в панели задач.
///
/// Живёт здесь, а не в оболочке, по одной причине: `src-tauri` — отдельный
/// Cargo-проект вне воркспейса, и `cargo check --workspace --target
/// x86_64-pc-windows-msvc` его не трогает. Полсотни строк небезопасных вызовов
/// Win32, которые нигде, кроме живой Windows, даже не компилируются, — плохая
/// сделка; здесь их проверяет тот же прогон, что и всё остальное.
///
/// Заменить иконку самого Chromium нельзя: она лежит в ресурсах `chrome.exe`,
/// и аргументом командной строки не переопределяется. Зато окну можно послать
/// свою (`WM_SETICON`) — панель задач берёт значок кнопки из окна.
///
/// ponytail: красим окна, которые есть на момент вызова. Откроет человек из
/// того же сеанса второе окно — у него будет значок Chrome. Потолок — первое
/// окно сеанса; апгрейд — свой хук на появление окон процесса, а это уже
/// `SetWinEventHook` и цикл сообщений в отдельном потоке.
/// Совместимость: старый вызов без имени профиля. Иконку всё равно
/// ставим, но без AppUserModelID — на закреплённой панели задач Windows 11
/// задача покажет иконку ярлыка, а не окна.
#[cfg(windows)]
pub fn set_window_icon(pid: u32, icon: &Path) -> bool {
    set_window_icon_for_profile(pid, icon, "")
}

/// Восстановление сеанса Helium подставляет прежний заголовок. Поддерживаем
/// имя профиля в заголовке Windows, пока жив процесс этого профиля.
#[cfg(windows)]
pub fn keep_helium_window_title(pid: u32, title: &str) {
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, TRUE, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetClassNameW, GetWindow, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible, SetWindowTextW,
    };
    use windows::core::PCWSTR;

    struct Caption {
        pid: u32,
        title: Vec<u16>,
        buffer: Vec<u16>,
    }

    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> windows::core::BOOL {
        let caption = unsafe { &mut *(data.0 as *mut Caption) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid != caption.pid
            || !unsafe { IsWindowVisible(hwnd) }.as_bool()
            || unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok()
        {
            return TRUE;
        }
        let mut class = [0; 32];
        let len = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
        if !class[..len].iter().copied().eq("Chrome_WidgetWin_1".encode_utf16()) {
            return TRUE;
        }
        let len = unsafe { GetWindowTextW(hwnd, &mut caption.buffer) } as usize;
        if caption.buffer[..len] != caption.title[..caption.title.len() - 1] {
            let _ = unsafe { SetWindowTextW(hwnd, PCWSTR(caption.title.as_ptr())) };
        }
        TRUE
    }

    let Ok(process) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else {
        return;
    };
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let mut caption = Caption {
        pid,
        buffer: vec![0; title.len() + 1],
        title,
    };
    while unsafe { WaitForSingleObject(process, 0) } == WAIT_TIMEOUT {
        let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut caption as *mut Caption as isize)) };
        if unsafe { WaitForSingleObject(process, 500) } != WAIT_TIMEOUT {
            break;
        }
    }
    let _ = unsafe { CloseHandle(process) };
}

/// Ставит иконку всем подходящим окнам PID и отделяет их от Chrome в
/// панели задач. Без отдельного AppUserModelID WM_SETICON меняет только
/// иконку в заголовке окна, а в панели задач остаётся значок из
/// закреплённого ярлыка Chrome (группировка по AUMI). См.
/// https://learn.microsoft.com/en-us/windows/win32/shell/appids
/// и chromium: BrowserWindowPropertyManager::UpdateWindowProperties.
#[cfg(windows)]
pub fn set_window_icon_for_profile(pid: u32, icon: &Path, profile: &str) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{HWND, LPARAM, TRUE, WPARAM};
    use windows::Win32::Storage::EnhancedStorage::{
        PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchDisplayNameResource,
        PKEY_AppUserModel_RelaunchIconResource,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, EnumWindows, GetWindow, GetWindowThreadProcessId, HICON, IsWindowVisible, LoadImageW,
        SendMessageW, GW_OWNER, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_LOADFROMFILE, WM_SETICON,
    };
    use windows::core::PCWSTR;

    struct Found {
        pids: Vec<u32>,
        hwnds: Vec<HWND>,
    }

    /// У Chrome полно окон без рамки — служебных, невидимых, принадлежащих
    /// другим окнам. В панели задач видно ровно то, у которого нет владельца и
    /// которое показано; ему значок и нужен.
    /// Иконку ставим всем подходящим окнам PID, а не первому: у процесса
    /// бывает окно-заставка, окно профиля и основное — первое попавшее не
    /// обязательно то, что видно в панели задач.
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let found = unsafe { &mut *(lparam.0 as *mut Found) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let top = unsafe { GetWindow(hwnd, GW_OWNER) }.is_err();
        if found.pids.contains(&pid) && top && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            found.hwnds.push(hwnd);
        }
        TRUE
    }

    // Окно рисует не всегда запущенный нами процесс: `firefox.exe` на Windows —
    // это процесс-запускатель, и окно принадлежит его ребёнку. Прямые дети и
    // есть весь нужный охват — внуков у запускателя с окнами не бывает.
    let mut found = Found { pids: with_children(pid), hwnds: Vec::new() };
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut found as *mut Found as isize)) };
    if found.hwnds.is_empty() {
        return false;
    }
    let path: Vec<u16> = icon.as_os_str().encode_wide().chain([0]).collect();
    // В файле 16/32/48/256 — грузим 32 и 16 как раньше, но 256 в файле нужен
    // чтобы Windows 11 не проигнорировала маленький значок в панели задач
    // (WM_SETICON с 16×16 молча не обновляет taskbar на HiDPI).
    let big = unsafe { LoadImageW(None, PCWSTR(path.as_ptr()), IMAGE_ICON, 32, 32, LR_LOADFROMFILE) };
    let small = unsafe { LoadImageW(None, PCWSTR(path.as_ptr()), IMAGE_ICON, 16, 16, LR_LOADFROMFILE) };
    let (Ok(big), Ok(small)) = (big, small) else { return false };

    // Пустое имя — совместимость со старым вызовом, тогда свойства не трогаем.
    let (app_id, display_name, icon_resource) = if profile.is_empty() {
        (String::new(), String::new(), String::new())
    } else {
        // RelaunchIconResource — путь к .ico, без ",0" тоже работает, но с
        // индексом — канонично для шелла.
        let icon_str = icon.to_string_lossy().into_owned();
        let icon_res = format!("{},0", icon_str);
        let display = format!("proxybox — {}", profile);
        (app_user_model_id(profile), display, icon_res)
    };

    // SHGetPropertyStoreForWindow — COM, а поток paint_icon свежий
    // и без CoInitialize вернёт CO_E_NOTINITIALIZED. На Win10 это могло
    // молча проходить, на Win11 — нет, и тогда без отдельного AUMI
    // WM_SETICON меняет только заголовок, а в панели задач остаётся
    // иконка закреплённого ярлыка Chrome. Инициализируем STA и
    // запоминаем, надо ли CoUninitialize.
    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let com_init = com_ok.is_ok();

    let mut ok = false;
    for hwnd in found.hwnds {
        unsafe {
            // WM_SETICON хендл не копирует — окно берёт его себе и держит,
            // пока не получит следующий. Поэтому освободить пару сразу после
            // отправки нельзя, и освобождается она кругом позже (ниже).
            // Кругов много, потому что Chromium после создания окна шлёт свой
            // WM_SETICON из ресурсов и перетирает наш (см. paint_icon).
            SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(big.0 as isize)));
            SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(small.0 as isize)));
        }
        // Отдельная группировка в панели задач: без своего AUMI окно
        // Chrome группируется с обычным Chrome и берёт иконку закреплённого
        // ярлыка, а не WM_SETICON. Ставим свойства через IPropertyStore.
        if !app_id.is_empty() {
            unsafe {
                if let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) {
                    // Порядок важен: Relaunch* до ID (дока MS).
                    let pv_icon = PROPVARIANT::from(icon_resource.as_str());
                    let _ = store.SetValue(&PKEY_AppUserModel_RelaunchIconResource, &pv_icon);
                    let pv_name = PROPVARIANT::from(display_name.as_str());
                    let _ = store.SetValue(&PKEY_AppUserModel_RelaunchDisplayNameResource, &pv_name);
                    let pv_id = PROPVARIANT::from(app_id.as_str());
                    let _ = store.SetValue(&PKEY_AppUserModel_ID, &pv_id);
                    // Commit не нужен, но и не мешает.
                }
            }
        }
        ok = true;
    }

    // Пара прошлого круга: новая уже разослана всем окнам PID, `SendMessageW`
    // синхронный даже через границу процесса, так что на старую никто больше
    // не смотрит — её и освобождаем. Без этого дежурный цикл `paint_icon`
    // оставлял бы по два USER-объекта на круг, до шестисот на сеанс браузера
    // при квоте в десять тысяч на процесс. Процесс тут — оболочка, и теми же
    // объектами она рисует собственное окно: полтора десятка открытых
    // профилей, и рисовать станет нечем.
    //
    // Последняя пара сеанса не освобождается никогда, и не должна: ею окно
    // и живёт. Два хендла на сеанс — цена того, что владелец у иконки окно,
    // а не мы. Сторож — `every_loaded_icon_is_released`.
    let prev = PREV.with(|p| p.replace((big.0 as isize, small.0 as isize)));
    if prev.0 != 0 {
        unsafe {
            let _ = DestroyIcon(HICON(prev.0 as *mut _));
            let _ = DestroyIcon(HICON(prev.1 as *mut _));
        }
    }

    if com_init {
        unsafe { CoUninitialize() };
    }
    ok
}

/// Идентификатор задачи в панели задач: по нему Windows решает, к какой
/// кнопке отнести окно и чей значок на ней рисовать. Своей функцией, а не
/// строчкой на месте, потому что `set_window_icon_for_profile` целиком под
/// `#[cfg(windows)]` и на Linux не собирается — а правила тут строгие, и без
/// отдельной функции сторожу не за что взяться. Сторож —
/// `the_task_id_fits_the_shell_limit`.
///
/// Идентификатор обязан быть без пробелов и не длиннее ста двадцати восьми
/// знаков. Лишнее шелл не обрезает, а отказывается принимать целиком — и
/// молча: ошибку `SetValue` наверху глотает `let _`, так что длинное имя
/// профиля отправило бы окно в общую кнопку Chrome вместе со значком, ради
/// которого всё и затевалось. Неалфавитно-цифровое становится дефисом,
/// заодно уходят пробелы и слэши. Режем по символам, а не по байтам: срез
/// посреди кириллицы уронил бы поток. Длину считаем в UTF-16 — меряет её
/// буфер шелла, а не Rust.
///
/// Два имени, разошедшиеся после сто четвёртого знака, склеятся в одну
/// кнопку. Это цена обрезки, и чинится она хешем в хвосте — если такие
/// имена вообще у кого-нибудь заведутся.
///
/// Вне Windows её зовёт только сторож — отсюда и `cfg`.
#[cfg(any(windows, test))]
fn app_user_model_id(profile: &str) -> String {
    const PREFIX: &str = "Gerrux.ProxyBox.Browser";
    let safe: String = profile.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let mut room = 128 - PREFIX.len() - 1; // минус точка-разделитель
    let mut tail = String::new();
    for c in safe.trim_matches('-').chars() {
        let Some(left) = room.checked_sub(c.len_utf16()) else { break };
        room = left;
        tail.push(c);
    }
    // Второй trim: обрезка могла кончиться ровно на разделителе, а
    // идентификатор с дефисом на хвосте потом никто не опознает.
    let tail = tail.trim_matches('-');
    if tail.is_empty() {
        PREFIX.to_string()
    } else {
        format!("{PREFIX}.{tail}")
    }
}

#[cfg(windows)]
thread_local! {
    /// Пара хендлов, отданная окнам на прошлом круге. Своя у каждого потока:
    /// `paint_icon` заводит поток на сеанс браузера и зовёт отсюда только из
    /// него, так что делить пару между сеансами незачем — а общая ещё и
    /// путала бы цвета, у каждого профиля свой.
    static PREV: std::cell::Cell<(isize, isize)> = const { std::cell::Cell::new((0, 0)) };
}

/// Системное меню окна — «Переместить», «Размер», «Свернуть», «Закрыть».
///
/// У окна с рамкой его приносит Windows: правый клик по титульной полосе и
/// Alt+Space. У безрамочного полоса лежит в клиентской области, куда меню не
/// приносит никто, и привычный жест перестаёт работать — окно, которое нельзя
/// подвинуть с клавиатуры, для человека без мыши просто заперто там, где
/// оказалось.
///
/// Меню берётся у самой Windows (`GetSystemMenu`), а не собирается своё: там уже
/// и правильные названия на языке системы, и правильные запреты (у
/// развёрнутого окна «Размер» серый). Выбранный пункт уезжает обратно окну
/// `WM_SYSCOMMAND` — обрабатывает его тоже Windows, нам разбирать нечего.
///
/// `at_cursor` — правый клик: меню встаёт под указателем. Иначе Alt+Space, и
/// меню встаёт у левого верхнего угла окна, как у обычного окна Windows.
/// Координаты берутся здесь, а не приезжают из окна: у вебвью они логические,
/// и на HiDPI их пришлось бы делить на масштаб — лишняя арифметика ради того,
/// что Windows и так знает точнее.
///
/// Живёт в этом крейте, а не в оболочке, по той же причине, что и значок окна
/// браузера: `src-tauri` вне воркспейса, и `cargo check --target
/// x86_64-pc-windows-msvc` его не трогает вовсе. Небезопасные вызовы, которые
/// нигде не компилируются, кроме живой Windows, — плохая сделка.
///
/// Звать обязательно из потока, которому принадлежит окно: меню в Windows
/// живёт в очереди сообщений своего потока, и с чужого `TrackPopupMenu` просто
/// ничего не покажет. В оболочке это `run_on_main_thread`.
#[cfg(windows)]
pub fn system_menu(window: isize, at_cursor: bool) {
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetSystemMenu, GetWindowRect, PostMessageW, SetForegroundWindow, TrackPopupMenu,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL, WM_SYSCOMMAND,
    };

    let hwnd = HWND(window as *mut std::ffi::c_void);
    // SAFETY: окно живо — хэндл приехал от оболочки, которая его и держит.
    unsafe {
        let menu = GetSystemMenu(hwnd, false);
        if menu.is_invalid() {
            return;
        }
        let at = match at_cursor {
            true => {
                let mut point = POINT::default();
                GetCursorPos(&mut point).ok().map(|()| point)
            }
            false => {
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect).ok().map(|()| POINT { x: rect.left, y: rect.top })
            }
        };
        let Some(at) = at else { return };
        // Меню закрывается по клику мимо себя, только когда его окно на
        // переднем плане: без этого оно остаётся висеть, пока по нему не
        // попадут. Кликнули по нашей же полосе — значит окно уже впереди, и
        // вызов ничего не меняет; Alt+Space — тем более.
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, hwnd, None);
        // Пустое сообщение следом — старое требование самой Windows
        // (KB135788): без него меню, закрытое кликом мимо, остаётся висеть до
        // следующего попадания по нему.
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        if chosen.as_bool() {
            let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(chosen.0 as usize), LPARAM(0));
        }
    }
}

#[cfg(not(windows))]
pub fn system_menu(_window: isize, _at_cursor: bool) {
    // Системное меню есть только на целевой платформе.
}

fn inside_rounded_rect(x: f32, y: f32, bounds: [f32; 4], radius: f32) -> bool {
    let [left, top, right, bottom] = bounds;
    let dx = x - x.clamp(left + radius, right - radius);
    let dy = y - y.clamp(top + radius, bottom - radius);
    dx * dx + dy * dy <= radius * radius
}

/// Геометрия [Lucide](https://lucide.dev) на сетке 24×24. Здесь нужны только
/// отрезки, кольца и скруглённые рамки, поэтому их рисует тот же код, что и ICO.
/// Условия приведены в assets/browser-icons/LICENSE-browser-icons.txt.
struct LucideGlyph {
    lines: &'static [[f32; 4]],
    ring: bool,
    frame: Option<[f32; 4]>,
}

const LUCIDE_GLYPHS: &[LucideGlyph] = &[
    // app-window
    LucideGlyph {
        lines: &[[14., 4., 14., 8.], [18., 4., 18., 8.], [2., 8., 22., 8.]],
        ring: false,
        frame: Some([2., 4., 22., 20.]),
    },
    // crosshair
    LucideGlyph {
        lines: &[
            [18., 12., 22., 12.],
            [2., 12., 6., 12.],
            [12., 2., 12., 6.],
            [12., 18., 12., 22.],
        ],
        ring: true,
        frame: None,
    },
    // chart-no-axes-column
    LucideGlyph {
        lines: &[[5., 15., 5., 21.], [12., 3., 12., 21.], [19., 9., 19., 21.]],
        ring: false,
        frame: None,
    },
    // square-terminal
    LucideGlyph {
        lines: &[[7., 7., 9., 9.], [9., 9., 7., 11.], [11., 13., 15., 13.]],
        ring: false,
        frame: Some([3., 3., 21., 21.]),
    },
    // compass: два коротких скругления стрелки сведены к отрезкам.
    LucideGlyph {
        lines: &[
            [16.24, 7.76, 14.44, 13.17],
            [14.44, 13.17, 13.17, 14.44],
            [13.17, 14.44, 7.76, 16.24],
            [7.76, 16.24, 9.56, 10.83],
            [9.56, 10.83, 10.83, 9.56],
            [10.83, 9.56, 16.24, 7.76],
        ],
        ring: true,
        frame: None,
    },
    // move-up-right
    LucideGlyph {
        lines: &[[13., 5., 19., 5.], [19., 5., 19., 11.], [19., 5., 5., 19.]],
        ring: false,
        frame: None,
    },
    // pencil-line
    LucideGlyph {
        lines: &[
            [4., 20., 5., 15.], [5., 15., 15., 5.], [15., 5., 19., 9.],
            [19., 9., 9., 19.], [9., 19., 4., 20.], [12., 8., 16., 12.],
        ],
        ring: false,
        frame: None,
    },
    // rocket
    LucideGlyph {
        lines: &[
            [8., 14., 9., 10.], [9., 10., 14., 5.], [14., 5., 20., 4.],
            [20., 4., 19., 10.], [19., 10., 14., 15.], [14., 15., 10., 16.],
            [10., 16., 8., 14.], [8., 14., 5., 14.], [14., 15., 14., 18.],
            [7., 17., 4., 20.],
        ],
        ring: false,
        frame: None,
    },
    // sparkle
    LucideGlyph {
        lines: &[
            [12., 3., 15., 9.], [15., 9., 21., 12.],
            [21., 12., 15., 15.], [15., 15., 12., 21.],
            [12., 21., 9., 15.], [9., 15., 3., 12.],
            [3., 12., 9., 9.], [9., 9., 12., 3.],
        ],
        ring: false,
        frame: None,
    },
];

impl LucideGlyph {
    fn covers(&self, x: f32, y: f32) -> bool {
        // Растим штрих на исходной сетке для читаемости в 16×16.
        const HALF_STROKE: f32 = 1.3;
        let x = 12. + (x - 0.5) * 35.;
        let y = 12. + (y - 0.5) * 35.;
        if x.min(y) < 0. || x.max(y) > 24. {
            return false;
        }
        if self.ring {
            let radius_squared = (x - 12.).powi(2) + (y - 12.).powi(2);
            if ((10. - HALF_STROKE).powi(2)..=(10. + HALF_STROKE).powi(2)).contains(&radius_squared) {
                return true;
            }
        }
        if let Some([left, top, right, bottom]) = self.frame {
            let d = HALF_STROKE;
            if inside_rounded_rect(x, y, [left - d, top - d, right + d, bottom + d], 2. + d)
                && !inside_rounded_rect(x, y, [left + d, top + d, right - d, bottom - d], 2. - d)
            {
                return true;
            }
        }
        self.lines.iter().any(|&[x1, y1, x2, y2]| {
            let (dx, dy) = (x2 - x1, y2 - y1);
            let t = (((x - x1) * dx + (y - y1) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
            (x - x1 - t * dx).powi(2) + (y - y1 - t * dy).powi(2) <= HALF_STROKE.powi(2)
        })
    }
}

mod browser_lucide;

/// Символы для списка профилей и панели задач.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BrowserGlyph {
    Window,
    Crosshair,
    Chart,
    Terminal,
    Compass,
    ArrowUpRight,
    Pencil,
    Rocket,
    Sparkles,
    Svg(&'static str),
}

impl BrowserGlyph {
    pub fn preset(name: &str) -> Option<Self> {
        browser_lucide::asset(name).map(Self::Svg)
    }

    fn outline(self) -> Option<&'static LucideGlyph> {
        let index = match self {
            Self::Window => 0,
            Self::Crosshair => 1,
            Self::Chart => 2,
            Self::Terminal => 3,
            Self::Compass => 4,
            Self::ArrowUpRight => 5,
            Self::Pencil => 6,
            Self::Rocket => 7,
            Self::Sparkles => 8,
            Self::Svg(_) => return None,
        };
        Some(&LUCIDE_GLYPHS[index])
    }

    /// Контур для выбора символа. Геометрия общая с превью и файлом ICO.
    pub fn outline_svg(self) -> std::borrow::Cow<'static, str> {
        use std::fmt::Write;

        if let Self::Svg(source) = self {
            return source.into();
        }
        let glyph = self.outline().expect("У исходного символа есть контур");
        let mut svg = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><g fill="none" stroke="black" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">"#,
        );
        if glyph.ring {
            svg.push_str(r#"<circle cx="12" cy="12" r="10"/>"#);
        }
        if let Some([left, top, right, bottom]) = glyph.frame {
            let (width, height) = (right - left, bottom - top);
            let _ = write!(
                svg,
                r#"<rect x="{left}" y="{top}" width="{width}" height="{height}" rx="2"/>"#,
            );
        }
        for &[x1, y1, x2, y2] in glyph.lines {
            let _ = write!(svg, r#"<path d="M{x1} {y1}L{x2} {y2}"/>"#);
        }
        svg.push_str("</g></svg>");
        svg.into()
    }

    /// Символ старых профилей, в которых хранился только цвет.
    pub fn for_color((r, g, b): (u8, u8, u8)) -> Self {
        let index = (usize::from(r) * 3 + usize::from(g) * 5 + usize::from(b) * 7) % 6;
        [
            Self::Window,
            Self::Crosshair,
            Self::Chart,
            Self::Terminal,
            Self::Compass,
            Self::ArrowUpRight,
        ][index]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BrowserIconShape {
    Chromium,
    Helium,
    Firefox,
}

impl BrowserIconShape {
    fn outline(self) -> &'static str {
        match self {
            Self::Chromium => r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
                <circle cx="12" cy="12" r="11.25"/>
            </svg>"#,
            Self::Helium => r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
                <path d="M12 .6
                    C16 0.6 13.48 5.23 15.3 6.28 C17.12 7.33 19.87 2.84 21.87 6.3 C23.87 9.76 18.6 9.9 18.6 12
                    C18.6 14.1 23.87 14.24 21.87 17.7 C19.87 21.16 17.12 16.67 15.3 17.72 C13.48 18.77 16 23.4 12 23.4
                    C8 23.4 10.52 18.77 8.7 17.72 C6.88 16.67 4.13 21.16 2.13 17.7 C0.13 14.24 5.4 14.1 5.4 12
                    C5.4 9.9 0.13 9.76 2.13 6.3 C4.13 2.84 6.88 7.33 8.7 6.28 C10.52 5.23 8 0.6 12 0.6Z"/>
            </svg>"#,
            Self::Firefox => r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
                <path d="M13.2 1.5 C14.4 1.35 13.6 3.05 14.5 4.65
                    C15.45 6.34 17.65 7.6 19.15 9.2 C20.85 11 22.2 13.05 22.2 15.7
                    C22.2 20.1 17.7 22.9 12 22.9 C6.3 22.9 2 20 2 15.7
                    C2 12.65 3.5 10.4 5.5 8.55 C6.4 7.72 6.95 8 6.9 9.08
                    C6.84 10.3 7 11.3 7.95 11.55 C8.65 11.73 8.4 10.7 8.55 9.5
                    C8.9 6.5 10.35 3.5 12.15 2.1 C12.54 1.8 12.85 1.55 13.2 1.5Z"/>
            </svg>"#,
        }
    }
}

/// Свет проходит через цветную основу и два перекрывающихся слоя.
struct ProfileGlass {
    tint: [f32; 3],
    ink: [f32; 3],
}

impl ProfileGlass {
    fn new(accent: [f32; 3]) -> Self {
        Self {
            tint: std::array::from_fn(|i| accent[i] * 0.78 + [22., 37., 109.][i] * 0.22),
            ink: accent.map(|channel| 20. + channel * 0.13),
        }
    }

    fn sample(&self, x: f32, y: f32, shape: BrowserIconShape) -> ([f32; 3], f32) {
        if shape == BrowserIconShape::Chromium {
            use std::f32::consts::{FRAC_PI_2, TAU};

            let (dx, dy) = (x - 0.5, y - 0.5);
            let angle = dy.atan2(dx) + FRAC_PI_2;
            let phase = angle.rem_euclid(TAU) / (TAU / 3.);
            let boundary = phase.round();
            let distance = phase - boundary;
            let starts = [0.12, 0.21, 0.30];
            let sector = boundary as usize % starts.len();
            let before = starts[(sector + 2) % starts.len()] + 0.24;
            let after = starts[sector];
            let mix = (0.5 + distance / 0.24).clamp(0., 1.);
            let ease = mix * mix * (3. - 2. * mix);
            let light = before + (after - before) * ease + 0.24 * distance;
            let radius_fade = ((dx * dx + dy * dy) / 0.018).min(1.);
            let light = 0.33 + (light - 0.33) * radius_fade;
            return (
                self.tint.map(|channel| channel + (255. - channel) * light),
                0.94,
            );
        }
        let depth = x * 0.28 + y * 0.72;
        let glow = (1. - 5. * (x - 0.28).powi(2) - 8. * (y - 0.16).powi(2)).max(0.);
        // Разный радиус двух слоёв даёт широкую полосу цвета и тонкий блик на стыке.
        let fold = 0.49 + 0.70 * (x - 0.26).powi(2) - 0.12 * x;
        let below_fold = ((y - fold) * 9. + 0.5).clamp(0., 1.);
        let seam = (1. - 39. * (y - fold).abs()).max(0.);
        let light = (0.60 - 0.39 * depth - 0.15 * below_fold + 0.25 * glow + 0.17 * seam)
            .clamp(0., 0.95);
        let color = self.tint.map(|channel| channel + (255. - channel) * light);
        (color, 0.94 - glow * 0.12)
    }
}

fn svg_icon_mask(
    source: &str,
    size: usize,
    width: f32,
    center_y: f32,
) -> Option<resvg::tiny_skia::Pixmap> {
    use resvg::{tiny_skia, usvg};

    let tree = usvg::Tree::from_str(source, &usvg::Options::default()).ok()?;
    let side = (size * 2) as u32;
    let mut mask = tiny_skia::Pixmap::new(side, side)?;
    let side = side as f32;
    let scale = side * width / tree.size().width();
    let x = side * (0.5 - width / 2.);
    let y = side * (center_y - width / 2.);
    let transform = tiny_skia::Transform::from_row(scale, 0., 0., scale, x, y);
    resvg::render(&tree, transform, &mut mask.as_mut());
    Some(mask)
}

fn mask_coverage(mask: &resvg::tiny_skia::Pixmap, x: f32, y: f32) -> f32 {
    let side = mask.width() as f32;
    mask.pixel((x * side) as u32, (y * side) as u32)
        .map_or(0., |pixel| f32::from(pixel.alpha()) / 255.)
}

/// Рисунок профиля для редактора, списка и Windows ICO в обычном RGBA.
pub fn browser_icon_rgba(
    (r, g, b): (u8, u8, u8),
    glyph: Option<BrowserGlyph>,
    shape: BrowserIconShape,
    size: usize,
) -> Vec<u8> {
    if size == 0 {
        return Vec::new();
    }
    let backdrop = svg_icon_mask(shape.outline(), size, 1., 0.5)
        .expect("Контуры подложек встроены в приложение");
    let glass = ProfileGlass::new([r, g, b].map(f32::from));
    let glyph = glyph.unwrap_or_else(|| BrowserGlyph::for_color((r, g, b)));
    let (svg_width, stamp_scale, center_y) = match shape {
        BrowserIconShape::Chromium => (0.64, 1.16, 0.5),
        BrowserIconShape::Helium => (0.55, 1.35, 0.5),
        BrowserIconShape::Firefox => (0.53, 1.40, 0.62),
    };
    let mask = match glyph {
        BrowserGlyph::Svg(source) => svg_icon_mask(source, size, svg_width, center_y),
        _ => None,
    };
    let outline = glyph.outline().unwrap_or(&LUCIDE_GLYPHS[0]);
    let coverage = |x: f32, y: f32| {
        if let Some(mask) = &mask {
            return mask_coverage(mask, x, y);
        }
        let stamp_x = 0.5 + (x - 0.5) * stamp_scale;
        let stamp_y = 0.5 + (y - center_y) * stamp_scale;
        if outline.covers(stamp_x, stamp_y) {
            1.
        } else {
            0.
        }
    };

    let mut pixels = Vec::with_capacity(size * size * 4);
    for row in 0..size {
        for col in 0..size {
            let mut alpha = 0.;
            let mut pixel = [0.; 3];
            for (dy, dx) in [(0.25, 0.25), (0.25, 0.75), (0.75, 0.25), (0.75, 0.75)] {
                let x = (col as f32 + dx) / size as f32;
                let y = (row as f32 + dy) / size as f32;
                let edge = mask_coverage(&backdrop, x, y);
                if edge == 0. {
                    continue;
                }
                let (background, opacity) = glass.sample(x, y, shape);
                let ink = coverage(x, y);
                let (foreground, foreground_alpha) = if ink > 0. {
                    (glass.ink, ink * 0.96)
                } else {
                    ([255.; 3], coverage(x, y - 0.024 / stamp_scale) * 0.42)
                };
                // Сначала смешиваем и сглаживаем с учётом прозрачности,
                // потом записываем в ICO обычный, непредумноженный BGRA.
                let background_alpha = opacity * (1. - foreground_alpha) * edge;
                let foreground_alpha = foreground_alpha * edge;
                alpha += foreground_alpha + background_alpha;
                for (i, total) in pixel.iter_mut().enumerate() {
                    *total +=
                        foreground[i] * foreground_alpha + background[i] * background_alpha;
                }
            }
            let pixel_alpha = (alpha * (255. / 4.)).round() as u8;
            if pixel_alpha == 0 {
                pixels.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let [r, g, b] = pixel.map(|value| (value / alpha).round() as u8);
                pixels.extend_from_slice(&[r, g, b, pixel_alpha]);
            }
        }
    }
    pixels
}

/// Значок в нескольких размерах для окна и панели задач Windows.
pub fn icon_bytes(rgb: (u8, u8, u8), glyph: Option<BrowserGlyph>, shape: BrowserIconShape) -> Vec<u8> {
    encode_profile_ico(|size| browser_icon_rgba(rgb, glyph, shape, size))
}

/// Собирает ICO из квадратных изображений RGBA для каждого размера Windows.
pub fn encode_profile_ico(mut render: impl FnMut(usize) -> Vec<u8>) -> Vec<u8> {
    const SIZES: &[usize] = &[16, 32, 48, 256];
    struct Image {
        size: usize,
        header: [u8; 40],
        pixels: Vec<u8>,
        mask: Vec<u8>,
    }

    let mut images: Vec<Image> = Vec::with_capacity(SIZES.len());
    for &size in SIZES {
        let mut pixels = Vec::with_capacity(size * size * 4);
        let mask_stride = size.div_ceil(32) * 4;
        let mut mask = vec![0u8; mask_stride * size];
        let rgba = render(size);
        for (row, line) in rgba.chunks_exact(size * 4).rev().enumerate() {
            for (col, pixel) in line.chunks_exact(4).enumerate() {
                pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
                if pixel[3] == 0 {
                    mask[row * mask_stride + col / 8] |= 0x80 >> (col % 8);
                }
            }
        }
        // Маска идёт по биту на пиксель, и её строки выравниваются по 4
        // байта, как всякий DIB. Наивные size * size / 8 короче нужного там,
        // где ширина не кратна 32: у 16 строка занимает 2 байта вместо
        // четырёх, у 48 — шесть вместо восьми. Windows на укороченной маске
        // берёт не наш значок, а что придётся.
        let mut header = [0u8; 40];
        header[0] = 40;
        header[4..8].copy_from_slice(&(size as u32).to_le_bytes());
        header[8..12].copy_from_slice(&(size as u32 * 2).to_le_bytes());
        header[12..14].copy_from_slice(&1u16.to_le_bytes());
        header[14..16].copy_from_slice(&32u16.to_le_bytes());
        images.push(Image { size, header, pixels, mask });
    }

    let dir_len = 6 + images.len() * 16;
    let mut ico = Vec::with_capacity(dir_len + images.iter().map(|im| im.header.len() + im.pixels.len() + im.mask.len()).sum::<usize>());
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = dir_len as u32;
    for im in &images {
        let w = if im.size >= 256 { 0 } else { im.size as u8 };
        let h = w;
        let image_len = (im.header.len() + im.pixels.len() + im.mask.len()) as u32;
        ico.push(w);
        ico.push(h);
        ico.push(0);
        ico.push(0);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&image_len.to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += image_len;
    }
    for im in images {
        ico.extend_from_slice(&im.header);
        ico.extend_from_slice(&im.pixels);
        ico.extend_from_slice(&im.mask);
    }
    ico
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Значок собирается руками, и ошибка в смещении делает файл, который
    /// Windows молча не покажет. Проверяем то, на что она смотрит: подпись,
    /// длину и заявленный размер картинки.
    #[test]
    fn icon_is_a_valid_ico() {
        let ico = icon_bytes((0x4c, 0x8d, 0xff), None, BrowserIconShape::Chromium);
        // 4 картинки: 16, 32, 48, 256
        assert_eq!(&ico[..4], &[0, 0, 1, 0], "подпись ICONDIR");
        let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        assert_eq!(count, 4, "ожидаем 4 размера для панели задач (16/32/48/256)");
        let dir_len = 6 + count * 16;
        // Последняя запись обязана кончаться вместе с файлом
        let last = count - 1;
        let base = 6 + last * 16;
        let len = u32::from_le_bytes(ico[base + 8..base + 12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(ico[base + 12..base + 16].try_into().unwrap()) as usize;
        assert_eq!(offset + len, ico.len(), "последняя картинка обязана кончаться вместе с файлом");
        assert_eq!(ico[dir_len], 40, "за картинками идёт BITMAPINFOHEADER");
        // 256 кодируется нулём
        assert_eq!(ico[6 + 3 * 16], 0, "256×256 кодируется 0");
        // Длина каждой записи обязана сходиться с заголовком, пикселями и
        // выровненной маской. Укороченная маска — файл, который читается
        // нашими глазами и не читается Windows: значок молча заменяется чужим.
        for (i, size) in [16usize, 32, 48, 256].into_iter().enumerate() {
            let base = 6 + i * 16;
            let len = u32::from_le_bytes(ico[base + 8..base + 12].try_into().unwrap()) as usize;
            let want = 40 + size * size * 4 + size.div_ceil(32) * 4 * size;
            assert_eq!(len, want, "у {size}×{size} не сходится длина: маска не выровнена по 4 байта");
            let offset =
                u32::from_le_bytes(ico[base + 12..base + 16].try_into().unwrap()) as usize + 40;
            let pixel = |x, y| {
                let index = offset + ((size - 1 - y) * size + x) * 4;
                &ico[index..index + 4]
            };
            assert!(pixel(size / 2, size / 5)[3] > 0, "круг виден у {size}×{size}");
            assert_eq!(pixel(0, 0), [0; 4], "прозрачный угол у {size}×{size}");
            assert_ne!(ico[offset + size * size * 4] & 0x80, 0, "угол отражён в маске");
        }
        assert_ne!(
            ico,
            icon_bytes((0x2e, 0xb8, 0x72), None, BrowserIconShape::Chromium),
            "цвет доезжает до пикселей",
        );
        let glyphs = [
            BrowserGlyph::Compass, BrowserGlyph::Pencil, BrowserGlyph::Rocket, BrowserGlyph::Sparkles,
            BrowserGlyph::Window, BrowserGlyph::Crosshair, BrowserGlyph::Chart, BrowserGlyph::Terminal,
            BrowserGlyph::ArrowUpRight,
        ];
        let explicit_icons: std::collections::BTreeSet<_> = glyphs
            .iter()
            .map(|&glyph| browser_icon_rgba((0x4c, 0x8d, 0xff), Some(glyph), BrowserIconShape::Chromium, 32))
            .collect();
        assert_eq!(explicit_icons.len(), glyphs.len(), "каждый рисунок отличим в панели задач");
    }

    #[test]
    fn helium_silhouette_retains_six_separate_rays_at_16_pixels() {
        use std::f32::consts::{FRAC_PI_2, PI};

        let size = 16;
        let pixels = browser_icon_rgba((0x4c, 0x8d, 0xff), None, BrowserIconShape::Helium, size);
        let alpha_at = |angle: f32| {
            let x = ((0.5 + 0.40 * angle.cos()) * size as f32) as usize;
            let y = ((0.5 + 0.40 * angle.sin()) * size as f32) as usize;
            pixels[(y * size + x) * 4 + 3]
        };
        for ray in 0..6 {
            let angle = ray as f32 * PI / 3. - FRAC_PI_2;
            assert!(alpha_at(angle) > 128, "луч {ray}");
            assert_eq!(alpha_at(angle + PI / 6.), 0, "выемка после луча {ray}");
        }
    }

    #[test]
    fn chromium_circle_has_three_gradient_sectors() {
        use std::f32::consts::{FRAC_PI_2, TAU};

        let size = 64;
        let pixels = browser_icon_rgba((0x4c, 0x8d, 0xff), None, BrowserIconShape::Chromium, size);
        let shade_at = |phase: f32| {
            let angle = phase * TAU / 3. - FRAC_PI_2;
            let x = ((0.5 + 0.40 * angle.cos()) * size as f32) as usize;
            let y = ((0.5 + 0.40 * angle.sin()) * size as f32) as usize;
            let offset = (y * size + x) * 4;
            assert!(pixels[offset + 3] > 220, "круг непрерывен");
            pixels[offset]
        };
        for sector in [0., 1., 2.] {
            assert!(shade_at(sector + 0.76) > shade_at(sector + 0.24) + 15);
            assert!(shade_at(sector - 0.03).abs_diff(shade_at(sector + 0.03)) < 32);
        }
        assert!(shade_at(0.5) < shade_at(1.5));
        assert!(shade_at(1.5) < shade_at(2.5));
    }

    #[test]
    fn firefox_flame_has_a_narrow_asymmetric_tip_and_a_wide_base() {
        let size = 32;
        let pixels = browser_icon_rgba((0xe9, 0x85, 0x4b), None, BrowserIconShape::Firefox, size);
        let alpha = |x: usize, y: usize| pixels[(y * size + x) * 4 + 3];
        assert!(alpha(16, 27) > 220);
        assert!(alpha(6, 21) > 220 && alpha(26, 21) > 220);
        assert!(alpha(17, 5) > 128);
        assert_eq!(alpha(8, 5), 0);
        assert_eq!(alpha(26, 5), 0);
    }

    #[test]
    fn taskbar_ico_matches_profile_preview_pixels() {
        let color = (0xe9, 0x85, 0x4b);
        for (glyph, shape) in [
            (Some(BrowserGlyph::Rocket), BrowserIconShape::Chromium),
            (BrowserGlyph::preset("orbit"), BrowserIconShape::Helium),
            (BrowserGlyph::preset("flame"), BrowserIconShape::Firefox),
        ] {
            assert!(glyph.is_some());
            let ico = icon_bytes(color, glyph, shape);
            let preview = browser_icon_rgba(color, glyph, shape, 32);
            let offset = u32::from_le_bytes(ico[34..38].try_into().unwrap()) as usize + 40;
            let dib = &ico[offset..offset + 32 * 32 * 4];
            let rgba: Vec<_> = dib
                .chunks_exact(32 * 4)
                .rev()
                .flat_map(|row| row.chunks_exact(4))
                .flat_map(|px| [px[2], px[1], px[0], px[3]])
                .collect();
            assert_eq!(rgba, preview);
        }
    }

    /// Идентификатор задачи обязан влезать в предел шелла и быть без
    /// пробелов: длиннее — и `SetValue` откажет молча, окно уедет в общую
    /// кнопку Chrome, то есть ровно туда, откуда его этим полем и уводят.
    #[test]
    fn the_task_id_fits_the_shell_limit() {
        let long = app_user_model_id(&"Длинное имя профиля ".repeat(30));
        assert!(long.encode_utf16().count() <= 128, "{} знаков в UTF-16: {long}", long.encode_utf16().count());
        assert!(!long.ends_with('-'), "обрезка оставила разделитель на хвосте: {long}");
        assert!(!app_user_model_id("Работа / дом").contains(' '), "пробелов в идентификаторе быть не может");
        assert_eq!(app_user_model_id(" / "), "Gerrux.ProxyBox.Browser", "имя без букв — общий идентификатор");
        assert_ne!(app_user_model_id("дом"), app_user_model_id("работа"), "разные профили — разные кнопки");
    }

    /// Каждый загруженный значок обязан быть освобождён. Проверить это
    /// исполнением нечем: постановка значка вся под `#[cfg(windows)]`, а
    /// тесты бегут на Linux — поэтому сторож текстовый, как
    /// `the_shell_never_calls_from_its_event_loop` в `core-ipc`. Считаем
    /// вызовы: сколько загрузили, столько и освободили. Иглы склеены из
    /// кусков намеренно — иначе тест нашёл бы сам себя.
    #[test]
    fn every_loaded_icon_is_released() {
        let src = include_str!("lib.rs");
        let loads = src.matches(concat!("LoadImage", "W(")).count();
        let frees = src.matches(concat!("Destroy", "Icon(")).count();
        assert_eq!(loads, 2, "значков грузится не два — пересчитайте освобождение");
        assert_eq!(
            frees, loads,
            "{loads} загрузок против {frees} освобождений: дежурный цикл paint_icon жжёт хендлы"
        );
    }

    /// Профиль Firefox обязан не уметь уйти мимо узла ни одной дверью: ни
    /// откатом на прямое соединение при мёртвом прокси, ни системным
    /// резолвером, ни WebRTC, ни своим DoH. И защита от отпечатка обязана быть
    /// включена — ради неё движок и выбирают.
    #[test]
    fn firefox_never_goes_around_the_proxy() {
        let js = firefox_user_js(48321, "nl-NL,nl,en-US,en", false, false);
        for line in [
            r#"user_pref("network.proxy.type", 1);"#,
            r#"user_pref("network.proxy.socks", "127.0.0.1");"#,
            r#"user_pref("network.proxy.socks_port", 48321);"#,
            r#"user_pref("network.proxy.socks_remote_dns", true);"#,
            r#"user_pref("network.proxy.failover_direct", false);"#,
            r#"user_pref("network.trr.mode", 5);"#,
            r#"user_pref("media.peerconnection.ice.proxy_only", true);"#,
            r#"user_pref("privacy.resistFingerprinting", true);"#,
            r#"user_pref("geo.enabled", false);"#,
            r#"user_pref("intl.accept_languages", "nl-NL,nl,en-US,en");"#,
            r#"user_pref("browser.startup.page", 3);"#,
        ] {
            assert!(js.contains(line), "нет строки {line}:\n{js}");
        }
        let once = firefox_user_js(1, "", true, false);
        assert!(once.contains(r#"user_pref("browser.startup.page", 0);"#), "одноразовому восстанавливать нечего");
        assert!(!once.contains("accept_languages"), "системный язык — без строки");
        // Кавычка в языке не должна разорвать строку настройки.
        assert!(firefox_user_js(1, "a\"b", false, false).contains(r#""a\"b""#));
        let compatible = firefox_user_js(1, "", false, true);
        assert!(compatible.contains(r#"user_pref("privacy.resistFingerprinting", false);"#));
        assert!(compatible.contains(r#"user_pref("network.proxy.failover_direct", false);"#));
    }

    #[test]
    fn catalog_is_sane() {
        let apps = catalog();
        assert!(apps.len() > 20, "каталог подозрительно мал: {}", apps.len());
        let mut names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len(), "в каталоге повторяются имена");
        for app in &apps {
            assert!(!app.paths.is_empty(), "у «{}» нет путей", app.name);
        }
    }

    #[test]
    fn expand_uses_environment() {
        std::env::set_var("PG_TEST_ROOT", "/root");
        assert_eq!(expand("%PG_TEST_ROOT%/a/b.exe", &[]).as_deref(), Some("/root/a/b.exe"));
        assert_eq!(expand("без переменных", &[]).as_deref(), Some("без переменных"));
        assert_eq!(expand("%PG_TEST_MISSING%/x", &[]), None, "нет переменной — нет пути");
        assert_eq!(expand("%незакрытая/x", &[]), None);
    }

    /// Окружение клиента, каким его шлёт `core_ipc::whoami()`. Свой крейт ради
    /// одного теста не подключаем — собираем те же переменные руками.
    fn core_ipc_env() -> BTreeMap<String, String> {
        ["USERPROFILE", "HOME", "PATH"]
            .iter()
            .filter_map(|name| Some((name.to_string(), std::env::var(name).ok()?)))
            .map(|(name, value)| (if name == "HOME" { "USERPROFILE".to_string() } else { name }, value))
            .collect()
    }

    /// Ради этого всё и затевалось: у службы под LocalSystem свой `%USERPROFILE%`,
    /// и он не должен побеждать профиль человека.
    #[test]
    fn profile_vars_win_over_service_environment() {
        std::env::set_var("USERPROFILE", "/системный/профиль");
        std::env::set_var("PG_TEST_ROOT", "/root");
        let vars = user_vars("/дом/петя");
        assert_eq!(expand("%USERPROFILE%/.local/bin/claude.exe", &vars).as_deref(), Some("/дом/петя/.local/bin/claude.exe"));
        // Регистр в каталоге написан по-человечески, в реестре — как попало.
        assert_eq!(expand("%userprofile%/x", &vars).as_deref(), Some("/дом/петя/x"));
        // Чего в профиле нет, то берётся из окружения службы как раньше.
        assert_eq!(expand("%PG_TEST_ROOT%/x", &vars).as_deref(), Some("/root/x"));
        assert_eq!(
            expand("%LOCALAPPDATA%|%APPDATA%", &vars).as_deref(),
            Some(r"/дом/петя\AppData\Local|/дом/петя\AppData\Roaming"),
            "AppData выводится из профиля, а не из окружения"
        );
    }

    /// В `ProfileList` вперемешку и люди, и служебные учётки — а окружение
    /// служебных и есть то бесполезное, от которого мы уходим.
    #[test]
    fn only_real_users_are_profiles() {
        assert!(is_user_sid("S-1-5-21-3623811015-3361044348-30300820-1013"));
        assert!(!is_user_sid("S-1-5-18"), "SYSTEM");
        assert!(!is_user_sid("S-1-5-19"), "LOCAL SERVICE");
        assert!(!is_user_sid("S-1-5-20"), "NETWORK SERVICE");
        assert!(!is_user_sid(".DEFAULT"));
        assert!(!is_user_sid("S-1-5-21-3623811015-3361044348-30300820-1013_Classes"), "ветка классов, не профиль");
    }

    /// Запись без `DisplayIcon` — половина установщиков MSI. Промолчать про неё
    /// дешевле, чем угадать не тот exe: угаданное попадёт в туннель как есть.
    #[test]
    fn picks_main_exe_from_install_location() {
        let dir = std::env::temp_dir().join("pg-location-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("solo")).unwrap();
        std::fs::write(dir.join("solo/tool.exe"), b"").unwrap();
        std::fs::write(dir.join("solo/unins000.exe"), b"").unwrap();
        assert!(main_exe(&dir.join("solo"), "Что-то своё").unwrap().ends_with("tool.exe"), "единственный exe");

        std::fs::create_dir_all(dir.join("many")).unwrap();
        for exe in ["Cool App.exe", "crashpad.exe", "helper.exe"] {
            std::fs::write(dir.join("many").join(exe), b"").unwrap();
        }
        assert!(main_exe(&dir.join("many"), "Cool App").unwrap().ends_with("Cool App.exe"), "имя совпало с программой");
        assert_eq!(main_exe(&dir.join("many"), "Совсем другое"), None, "гадать среди нескольких не будем");
        assert_eq!(main_exe(&dir.join("нет"), "X"), None, "каталога нет");
    }

    /// Имена браузеров — единственная связь кода с каталогом по имени: их
    /// переименование в каталоге кнопку «открыть через профиль» молча сломает.
    #[test]
    fn chromium_names_match_the_catalog() {
        let catalog = catalog();
        for name in CHROMIUM {
            assert!(catalog.iter().any(|app| app.name == name), "в каталоге нет «{name}»");
        }
    }

    /// Инструмент, прописанный только в пользовательском `PATH` (`HKCU\\Environment`):
    /// окружение службы его не видит, присланное клиентом — видит.
    #[test]
    fn user_path_finds_what_the_service_path_cannot() {
        let dir = std::env::temp_dir().join("pg-user-path-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pg-tool.exe"), b"").unwrap();

        let apps = [Known { name: "Инструмент".into(), paths: vec!["pg-tool.exe".into()] }];
        assert!(discover_from(&apps, &[]).is_empty(), "в PATH службы такого нет");
        let found = discover_from(&apps, &[("PATH", dir.to_string_lossy().into_owned())]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].path.ends_with("pg-tool.exe"));
    }

    /// Приложение из домашнего каталога находится, только если каталог прошли
    /// с переменными этого профиля.
    #[test]
    fn finds_app_inside_user_profile() {
        let profile = std::env::temp_dir().join("pg-profile-test");
        std::fs::create_dir_all(profile.join(".local/bin")).unwrap();
        std::fs::write(profile.join(".local/bin/claude.exe"), b"").unwrap();
        std::env::set_var("USERPROFILE", "/нет/такого/профиля");

        let apps = [Known { name: "Claude Code".into(), paths: vec!["%USERPROFILE%/.local/bin/claude.exe".into()] }];
        assert!(discover_from(&apps, &[]).is_empty(), "окружение службы этот exe не видит");
        let found = discover_from(&apps, &user_vars(&profile.to_string_lossy()));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].path.ends_with("claude.exe"));
    }

    #[test]
    fn discovers_only_existing_files() {
        let dir = std::env::temp_dir().join("pg-discover-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("real.exe"), b"").unwrap();
        std::env::set_var("PG_TEST_DIR", &dir);

        let apps = vec![
            Known { name: "Есть".into(), paths: vec!["%PG_TEST_DIR%/нет.exe".into(), "%PG_TEST_DIR%/real.exe".into()] },
            Known { name: "Нет".into(), paths: vec!["%PG_TEST_DIR%/нет.exe".into()] },
            Known { name: "Без переменной".into(), paths: vec!["%PG_TEST_UNSET%/real.exe".into()] },
        ];
        let found = discover_from(&apps, &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].name, "Есть");
        assert!(found[0].path.ends_with("real.exe"), "берётся первый существующий путь");
    }

    #[test]
    fn finds_tools_in_path() {
        let sh = if cfg!(windows) { "cmd.exe" } else { "sh" };
        let found = discover_from(&[Known { name: "Оболочка".into(), paths: vec![sh.into()] }], &[]);
        assert_eq!(found.len(), 1, "{sh} должен находиться в PATH: {found:?}");
    }

    /// Форматы `DisplayIcon` из реестра — то, обо что спотыкается наивный разбор.
    #[test]
    fn parses_display_icon() {
        let dir = std::env::temp_dir().join("pg-icon-test");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("app.exe");
        std::fs::write(&exe, b"").unwrap();
        std::fs::write(dir.join("app.ico"), b"").unwrap();
        std::env::set_var("PG_TEST_ICON_DIR", &dir);
        let exe = exe.to_string_lossy().into_owned();
        let dir = dir.display().to_string();

        assert_eq!(exe_from_icon_resource(&exe).as_ref(), Some(&exe), "голый путь");
        assert_eq!(exe_from_icon_resource(&format!("{exe},0")).as_ref(), Some(&exe), "индекс отрезается");
        assert_eq!(exe_from_icon_resource(&format!("\"{exe}\",0")).as_ref(), Some(&exe), "кавычки и индекс");
        assert_eq!(exe_from_icon_resource(&format!("  \"{exe}\"  ")).as_ref(), Some(&exe), "пробелы по краям");
        assert_eq!(
            exe_from_icon_resource("%PG_TEST_ICON_DIR%/app.exe,0").as_ref(),
            Some(&exe),
            "переменная окружения раскрывается"
        );
        assert_eq!(exe_from_icon_resource(&format!("{dir}/app.ico")), None, "у иконки перехватывать нечего");
        assert_eq!(exe_from_icon_resource(&format!("{dir}/нет.exe")), None, "несуществующий exe");
        assert_eq!(exe_from_icon_resource(&format!("{exe},x")), None, "«,x» — часть имени, такого файла нет");
    }

    /// Ради этого источника всё и затевалось: путь пакета несёт версию, шаблоном
    /// каталога его не поймать, а в `Uninstall` пакетов нет вовсе.
    #[test]
    fn finds_msix_packages() {
        let root = std::env::temp_dir().join("pg-windowsapps-test");
        let _ = std::fs::remove_dir_all(&root);
        let claude = root.join("Claude_1.6608.0.0_x64__pzs8sxrjxfjjc");
        std::fs::create_dir_all(claude.join("app")).unwrap();
        std::fs::write(claude.join("app/Claude.exe"), b"").unwrap();
        std::fs::write(claude.join("Updater.exe"), b"").unwrap();
        std::fs::write(
            claude.join("AppxManifest.xml"),
            r#"<Package><Properties><DisplayName>ms-resource:AppName</DisplayName></Properties><Applications>
               <Application Id="App" Executable="app\Claude.exe" EntryPoint="Windows.FullTrustApplication">
                 <uap:VisualElements DisplayName="Claude" /></Application>
               <Application Id="Upd" Executable="Updater.exe">
                 <uap:VisualElements AppListEntry="none" /></Application>
               </Applications></Package>"#,
        )
        .unwrap();
        // Фреймворк: манифест есть, приложений нет — в списке ему не место.
        let vclibs = root.join("Microsoft.VCLibs.140.00_14.0.33728.0_x64__8wekyb3d8bbwe");
        std::fs::create_dir_all(&vclibs).unwrap();
        std::fs::write(vclibs.join("AppxManifest.xml"), "<Package><Properties/></Package>").unwrap();
        // Закомментированный блок в манифесте — обычное дело, и приложением он
        // не является: разбор подстрокой видел бы там `<Application` и заводил
        // человеку exe, которого в пакете нет вовсе. То же и с CDATA.
        let noisy = root.join("Noisy_1.0.0.0_x64__pzs8sxrjxfjjc");
        std::fs::create_dir_all(&noisy).unwrap();
        std::fs::write(noisy.join("Real.exe"), b"").unwrap();
        std::fs::write(noisy.join("Ghost.exe"), b"").unwrap();
        std::fs::write(
            noisy.join("AppxManifest.xml"),
            r#"<Package><Properties><DisplayName>Noisy</DisplayName></Properties><Applications>
               <!-- <Application Id="Old" Executable="Ghost.exe"/> -->
               <Application Id="App" Executable="Real.exe"/>
               <Description><![CDATA[ <Application Id="Doc" Executable="Ghost.exe"/> ]]></Description>
               </Applications></Package>"#,
        )
        .unwrap();

        // Пакет с человеческим именем в манифесте — оно и должно победить папку.
        let tg = root.join("TelegramMessengerLLP.TelegramDesktop_5.1.0_x64__t4vj0pshhgkwm");
        std::fs::create_dir_all(&tg).unwrap();
        std::fs::write(tg.join("Telegram.exe"), b"").unwrap();
        std::fs::write(
            tg.join("AppxManifest.xml"),
            r#"<Package><Properties><DisplayName>Telegram Desktop</DisplayName></Properties>
               <Applications><Application Id="App" Executable="Telegram.exe"/></Applications></Package>"#,
        )
        .unwrap();

        let mut found = packages_in(&root);
        found.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(found.len(), 3, "служебное приложение и фреймворк не берутся: {found:?}");
        assert_eq!(found[0].name, "Claude", "имя-ресурс не разрешить — берётся первое поле папки");
        assert!(found[0].path.ends_with(&native("app/Claude.exe".into())), "{:?}", found[0].path);
        assert_eq!(found[1].name, "Noisy");
        assert!(found[1].path.ends_with("Real.exe"), "закомментированное приложение — не приложение: {:?}", found[1].path);
        assert_eq!(found[2].name, "Telegram Desktop", "имя из манифеста лучше имени папки");
        assert!(packages_in(&root.join("нет")).is_empty(), "нет каталога — нет и пакетов");
    }

    /// Регистр в пути — разница между «приложение в туннеле» и «приложение
    /// ходит мимо туннеля, считаясь защищённым».
    #[test]
    fn canonical_path_survives_detours() {
        let dir = std::env::temp_dir().join("pg-canonical-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/app.exe"), b"").unwrap();
        let real = canonical(&dir.join("bin/app.exe").to_string_lossy());

        let detour = dir.join("bin/../bin/./app.exe").to_string_lossy().into_owned();
        assert_eq!(canonical(&detour), real, "путь в обход и напрямую — один и тот же файл");
        assert!(!real.starts_with(r"\\?\"), "префикс расширенной длины sing-box не увидит: {real}");
        let missing = dir.join("нет.exe").to_string_lossy().into_owned();
        assert_eq!(canonical(&missing), missing, "файла нет — путь остаётся как был");
    }

    /// Обновление пакета переносит exe в папку с новой версией. Выбранное
    /// приложение обязано переехать за ним: по старому пути его не увидят ни
    /// sing-box, ни брандмауэр — то есть оно молча пошло бы напрямую.
    #[test]
    fn rebinds_updated_package() {
        let sep = std::path::MAIN_SEPARATOR;
        let apps = std::env::temp_dir().join("pg-rebind-test").join("WindowsApps");
        let _ = std::fs::remove_dir_all(&apps);
        let new = apps.join("Claude_1.7.0.0_x64__pzs8sxrjxfjjc");
        std::fs::create_dir_all(new.join("app")).unwrap();
        std::fs::write(new.join("app").join("Claude.exe"), b"").unwrap();
        // Тёзка от другого издателя: имя совпало, хеш — нет, и это чужой пакет.
        let stranger = apps.join("Claude_9.9.9.9_x64__aaaaaaaaaaaaa");
        std::fs::create_dir_all(stranger.join("app")).unwrap();
        std::fs::write(stranger.join("app").join("Claude.exe"), b"").unwrap();
        let root = apps.display();

        let old = format!("{root}{sep}Claude_1.6608.0.0_x64__pzs8sxrjxfjjc{sep}app{sep}Claude.exe");
        let moved = rebind(&old).expect("папка находится по имени и хешу издателя");
        assert!(moved.contains("1.7.0.0"), "{moved}");
        assert_eq!(rebind(&moved), None, "файл на месте — переезда не было");
        assert_eq!(
            rebind(&format!("{root}{sep}Telegram_1.0_x64__zzzzzzzzzzzzz{sep}Telegram.exe")),
            None,
            "пакет удалён совсем — заменять нечем"
        );
        assert_eq!(rebind(&format!("C:{sep}Program Files{sep}app.exe")), None, "обычная программа не переезжает");
    }

    /// Служебные процессы Windows в списке приложений не нужны, а вот программа
    /// из «Загрузок» — единственное место, где она вообще может найтись.
    #[test]
    fn keeps_only_processes_worth_showing() {
        let dir = std::env::temp_dir().join("pg-process-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("game.exe"), b"").unwrap();
        let exe = dir.join("game.exe").to_string_lossy().into_owned();
        assert!(is_own_process(&exe, r"C:\Windows"));
        assert!(!is_own_process(&exe, &dir.to_string_lossy().to_uppercase()), "регистр каталога не важен");
        assert!(!is_own_process(&dir.join("нет.exe").to_string_lossy(), ""), "процесс есть, файла нет");
        assert!(!is_own_process(&dir.join("game.dll").to_string_lossy(), ""), "не exe");
    }

    /// Ярлык — бинарная структура, и путь в ней лежит по смещению, которого в
    /// заголовке нет: разобрать вслепую нельзя, а промахнуться легко.
    fn lnk(target: &str, unicode: bool) -> Vec<u8> {
        let mut out = vec![0u8; 0x4C];
        out[..4].copy_from_slice(&0x4Cu32.to_le_bytes());
        out[20..24].copy_from_slice(&2u32.to_le_bytes()); // только LinkInfo, без списка целей
        let header: u32 = if unicode { 0x24 } else { 0x1C };
        let path: Vec<u8> = match unicode {
            true => target.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(),
            false => target.bytes().chain([0]).collect(),
        };
        let mut info = vec![0u8; header as usize];
        info[4..8].copy_from_slice(&header.to_le_bytes());
        info[8..12].copy_from_slice(&1u32.to_le_bytes()); // VolumeIDAndLocalBasePath
        let path_at = if unicode { 28 } else { 16 };
        info[path_at..path_at + 4].copy_from_slice(&header.to_le_bytes());
        let suffix_at = if unicode { 32 } else { 24 };
        info[suffix_at..suffix_at + 4].copy_from_slice(&(header + path.len() as u32).to_le_bytes());
        info.extend(path);
        info.extend(if unicode { vec![0, 0] } else { vec![0] });
        let size = info.len() as u32;
        info[..4].copy_from_slice(&size.to_le_bytes());
        out.extend(info);
        out
    }

    #[test]
    fn reads_shortcut_target() {
        let target = r"C:\Программы\Telegram.exe";
        assert_eq!(shortcut_target(&lnk(target, true)).as_deref(), Some(target), "юникодная половина");
        assert_eq!(shortcut_target(&lnk(r"C:\App\app.exe", false)).as_deref(), Some(r"C:\App\app.exe"), "старый ярлык");
        assert_eq!(shortcut_target(&lnk(target, false)), None, "кодовую страницу не угадываем");
        assert_eq!(shortcut_target("не ярлык вовсе".as_bytes()), None, "заголовок не тот");
        assert_eq!(shortcut_target(&[]), None, "пустой файл");
    }

    /// Меню «Пуск» — то, что человек сам считает своими программами, и имена
    /// там человеческие. Деинсталляторы лежат рядом с ними и в список не идут.
    #[test]
    fn walks_start_menu() {
        let menu = std::env::temp_dir().join("pg-menu-test");
        let _ = std::fs::remove_dir_all(&menu);
        std::fs::create_dir_all(menu.join("Telegram Desktop")).unwrap();
        std::fs::write(menu.join("Telegram Desktop/Telegram Desktop.lnk"), lnk(r"C:\tg\Telegram.exe", true)).unwrap();
        std::fs::write(menu.join("Telegram Desktop/Удалить Telegram.LNK"), lnk(r"C:\tg\unins000.exe", true)).unwrap();
        std::fs::write(menu.join("Readme.txt"), "не ярлык").unwrap();

        let found = shortcuts_in(&menu, 0);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].name, "Telegram Desktop", "имя берётся у ярлыка, а не у файла");
        assert_eq!(found[0].path, r"C:\tg\Telegram.exe");
    }

    /// Дедуп по пути: каталог и реестр находят одно и то же, в списке это одна строка.
    #[test]
    fn discover_deduplicates_by_path() {
        let found = discover(&core_ipc_env());
        let mut paths: Vec<String> = found.iter().map(|f| f.path.to_lowercase()).collect();
        paths.sort();
        let before = paths.len();
        paths.dedup();
        assert_eq!(before, paths.len(), "один и тот же exe попал в список дважды");
    }

    /// Спорят за пару «адрес + порт», а не за порт: два разных процесса на
    /// одном номере с разных адресов — обычное дело, и раньше имени лишались
    /// оба. Теперь их разводит локальный адрес, а без имени остаётся только то,
    /// что неразличимо и с ним. Назвать соединение чужим процессом хуже, чем не
    /// назвать никак: панель для того и открыта, чтобы узнать, кто ходит, а
    /// уверенный неправильный ответ этот вопрос закрывает ложно.
    ///
    /// Повтор того же процесса столкновением не считается: одну и ту же пару
    /// Windows отдаёт и строкой про прослушивание, и строкой про установленное
    /// соединение. И адрес у такого владельца не спрашивается вовсе — иначе
    /// расхождение снимка сокетов с `sourceIP` от sing-box стоило бы имени
    /// каждой строке панели, а проверить это можно только на живой машине.
    #[test]
    fn a_clashing_port_has_no_owner() {
        let row = |proto, port, addr: &str, path: &str| ((proto, port), (addr.to_string(), path.to_string()));
        let owners = fold_owners(
            [
                row("tcp", 49152u16, "192.168.1.5", r"C:\apps\zen.exe"),
                row("tcp", 49152u16, "172.27.234.1", r"C:\apps\ZEN.EXE"),
                row("udp", 49152u16, "0.0.0.0", r"C:\apps\other.exe"),
                row("tcp", 49153u16, "192.168.1.5", r"C:\apps\a.exe"),
                row("tcp", 49153u16, "172.27.234.1", r"C:\apps\b.exe"),
                row("tcp", 49154u16, "192.168.1.5", r"C:\apps\a.exe"),
                row("tcp", 49154u16, "192.168.1.5", r"C:\apps\b.exe"),
            ]
            .into_iter(),
        );
        // Один и тот же exe на двух адресах — один владелец, и адрес ему не
        // нужен: спрашивать его было бы не с чего.
        // Регистр пути тут какой прислала Windows: она отдаёт один и тот же exe
        // и так, и так, а сверяют его всюду без регистра.
        let one = owners[&("tcp", 49152)].path("").expect("владелец порта");
        assert!(one.eq_ignore_ascii_case(r"C:\apps\zen.exe"), "{one}");
        assert!(matches!(owners[&("tcp", 49152)], Owner::One(_)), "один exe на двух адресах — один владелец");
        // Протокол — часть ключа: тот же номер порта у TCP и UDP берут разные
        // процессы, и складывать их в один ключ значило бы врать про обоих.
        assert_eq!(owners[&("udp", 49152)].path("10.0.0.1"), Some(r"C:\apps\other.exe"));
        // Двое на одном номере — теперь у каждого своё имя, а не пустота у
        // обоих. Это и был потолок: панель писала «без процесса» им обоим.
        let split = &owners[&("tcp", 49153)];
        assert_eq!(split.path("192.168.1.5"), Some(r"C:\apps\a.exe"));
        assert_eq!(split.path("172.27.234.1"), Some(r"C:\apps\b.exe"));
        assert_eq!(split.path("10.0.0.9"), None, "адрес не из снимка — имени нет");
        // А неразличимое остаётся неразличимым: одна и та же пара названа
        // двумя путями, и выбрать между ними нечем.
        assert_eq!(owners.get(&("tcp", 49154)), None, "пара «адрес + порт» с двумя путями — имени нет");
    }
}
