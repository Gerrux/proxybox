#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Тонкий клиент службы: пробрасывает contract-запросы из фронтенда в core-ipc.
//! Своей логики и своего состояния у оболочки нет: всё, что она показывает, —
//! ответ службы. Решает она сама ровно одно — судьбу окна: закрытое окно
//! прячется в трей, потому что служба держит туннель и правила и без окна, а
//! значок в трее — единственное, что об этом говорит.
//!
//! Окон два. `main` — обычное, со списками и настройками. `tray` — плашка,
//! которую открывает левый клик по значку: тот же фронтенд в 380 px, но со
//! своей раскладкой (`Flyout.tsx`) в духе «Быстрых настроек», без рамки,
//! поверх всех и гаснущая при потере фокуса. Второе окно, а не переезд первого:
//! таскать окно человека к трею и обратно, меняя ему размер и положение, —
//! значит потерять и то и другое.

use core_ipc::{call, t, tf, Request, Response, Status};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, Rect, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

/// `async` здесь не про параллелизм, а про то, чтобы окно оставалось живым:
/// синхронную команду Tauri выполняет прямо в цикле событий главного потока, а
/// `call` — блокирующий ввод-вывод. Служба отвечает, только закончив работу
/// (`on` перезапускает sing-box, `test-profiles` идёт секундами), и всё это
/// время главный поток не разбирал бы очередь сообщений окна: ни свернуть, ни
/// закрыть, ни сдвинуть — Windows рисует «не отвечает». Со службой, которой
/// нет, то же самое мельче: каждый опрос статуса упирается в перебор канала
/// (`PIPE_TRIES` × `PIPE_PAUSE`) и отказ сокета.
///
/// `command(async)` уводит вызов в задачу рантайма Tauri; блокировка остаётся,
/// но уже не на потоке окна. Служба принимает соединения по потоку на каждое,
/// так что опрос статуса больше не стоит в очереди за долгой командой.
/// Последний статус, проехавший через мост окна, и когда он приехал.
///
/// Значок спрашивает службу своим потоком, потому что с закрытым окном спросить
/// за него некому. Но пока окно открыто, тот же статус едет мимо и так —
/// каждые две секунды, — и свой опрос значка становится вторым запросом об
/// одном и том же, а с открытой плашкой третьим. Служба на каждый заводит
/// поток и берёт свой замок, и стоит это ровно ничего полезного.
///
/// Условие тут не «окно видно», а «статус свежий»: окно, спрятанное в трей,
/// перестаёт спрашивать само, отметка стареет, и значок возвращается к
/// собственному опросу — без единой проверки видимости.
static SEEN: Mutex<Option<(Instant, Status)>> = Mutex::new(None);

/// Статус, если он моложе круга значка. Дальше — как будто кэша нет: значок
/// спросит службу сам.
fn seen(fresher_than: Duration) -> Option<Status> {
    let seen = SEEN.lock().ok()?;
    let (at, status) = seen.as_ref()?;
    (at.elapsed() < fresher_than).then(|| status.clone())
}

#[tauri::command(async)]
fn ipc(req: Request) -> Result<Response, String> {
    // Единственное, что оболочка добавляет от себя: своё окружение. Фронтенду
    // его взять неоткуда — он в вебвью, — а служба под LocalSystem видит
    // System32 и системный PATH.
    let req = match req {
        Request::Discover { .. } => Request::Discover { env: core_ipc::whoami() },
        req => req,
    };
    let out = call(&req);
    if let Ok(Response::Status(s)) = &out {
        if let Ok(mut seen) = SEEN.lock() {
            *seen = Some((Instant::now(), s.clone()));
        }
    }
    // Пульс — те же горячие поля, и значку их хватает: он читает состояние,
    // профиль, страну и задержку. Подмешивается в запомненный статус и
    // освежает отметку; статуса ещё не было — значок спросит сам.
    if let Ok(Response::Pulse(p)) = &out {
        if let Ok(mut seen) = SEEN.lock() {
            if let Some((at, s)) = seen.as_mut() {
                s.tunnel = p.tunnel;
                s.profile = p.profile.clone();
                s.latency_ms = p.latency_ms;
                s.country = p.country.clone();
                s.rx = p.rx;
                s.tx = p.tx;
                s.traffic_at = p.traffic_at;
                s.rx_rate = p.rx_rate;
                s.tx_rate = p.tx_rate;
                s.retry_in = p.retry_in;
                s.testing = p.testing.clone();
                *at = Instant::now();
            }
        }
    }
    // Включили или выключили из окна — значку не ждать своего круга.
    if matches!(req, Request::On { .. } | Request::Off) {
        nudge();
    }
    out.map_err(|e| match e.kind() {
        // Ни канала, ни сокета — служба не запущена. Код ошибки об этом не
        // говорит, а человеку нужно ровно одно действие.
        io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound => tf!("служба не запущена ({}): запустите proxybox", e),
        _ => tf!("служба недоступна: {}", e),
    })
}

/// Системное меню окна — то, что у окна с рамкой даёт правый клик по титульной
/// полосе и Alt+Space. У безрамочного полоса лежит в клиентской области, и меню
/// туда не приносит никто: жест перестаёт работать, а окно, которое нельзя
/// подвинуть с клавиатуры, для человека без мыши заперто там, где оказалось.
///
/// Рисует его Windows (`core_apps::system_menu`) — здесь только хэндл окна и
/// поток. Поток обязателен: меню живёт в очереди сообщений того потока,
/// которому окно принадлежит, а `command(async)` уводит вызов в задачу
/// рантайма — оттуда `TrackPopupMenu` просто ничего не покажет.
/// `run_on_main_thread` возвращает вызов туда, где окно, и очередь при этом
/// продолжает разбираться: меню её и крутит.
#[tauri::command(async)]
fn system_menu(window: tauri::Window, at_cursor: bool) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        let at = hwnd.0 as isize;
        let _ = window.run_on_main_thread(move || core_apps::system_menu(at, at_cursor));
    }
    #[cfg(not(windows))]
    let _ = (window, at_cursor);
}

/// Процесс из окна запускается только так. Без `CREATE_NO_WINDOW` Windows
/// заводит консольной программе собственное окно: `reg`, которым панель
/// настроек читает автозапуск, мелькает чёрным прямоугольником поверх всего на
/// каждое открытие. Флаг безвреден для программ с собственным окном (браузер),
/// поэтому исключений нет: единственный запуск процесса в оболочке живёт здесь,
/// и за этим следит `the_shell_never_calls_from_its_event_loop`.
fn quiet(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    // 0x0800_0000 — CREATE_NO_WINDOW из winbase.h; зависимость ради одной
    // константы оболочке не нужна.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

#[path = "../../crates/desktop_commands.rs"]
mod desktop_commands;
use desktop_commands::migrate_autostart;

#[tauri::command(async)]
fn open_url(url: String) -> Result<(), String> {
    desktop_commands::open_url(url)
}

#[tauri::command(async)]
fn open_logs() -> Result<(), String> {
    desktop_commands::open_logs()
}

#[allow(clippy::too_many_arguments)]
#[tauri::command(async)]
fn open_browser(
    port: u16,
    profile: String,
    ua: String,
    lang: String,
    color: String,
    once: bool,
    engine: String,
    timezone: String,
    compatibility: bool,
) -> Result<(), String> {
    desktop_commands::open_browser(
        port, profile, ua, lang, color, core_ipc::BrowserWindowIcon::default(), None,
        once, engine, timezone, compatibility, None,
    )
}

#[tauri::command(async)]
fn forget_browser(profile: String) -> Result<(), String> {
    desktop_commands::forget_browser(profile)
}

#[tauri::command(async)]
fn autostart() -> bool {
    desktop_commands::autostart()
}

#[tauri::command(async)]
fn set_autostart(enabled: bool) -> Result<bool, String> {
    desktop_commands::set_autostart(enabled)
}

/// Значок в трее живёт, пока живёт оболочка, и удался ли он — знать обязательно:
/// без значка закрытое окно нельзя прятать, иначе приложение исчезнет совсем.
static TRAY: AtomicBool = AtomicBool::new(false);

/// Круг значка: чаще службы всё равно не узнать — надзор у неё тот же.
const TRAY_EVERY: Duration = Duration::from_secs(3);

/// Показать окно с любого места: из меню значка и по клику по нему. Свёрнутое
/// окно `show()` не поднимает — нужен ещё и `unminimize()`.
fn raise(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Из плашки — в главное окно. Плашка гаснет сама: окно, открытое поверх неё,
/// забрало бы фокус, и она всё равно спряталась бы — но на кадр позже, мигнув.
/// С `settings` окно открывает настройки тем же событием, что и пункт меню
/// значка.
#[tauri::command(async)]
fn open_main(app: tauri::AppHandle, settings: bool) {
    if let Some(w) = app.get_webview_window("tray") {
        let _ = w.hide();
    }
    raise(&app);
    if settings {
        let _ = app.emit_to("main", "open-settings", ());
    }
}

/// Выйти из окна совсем. Плагина процесса ради одной кнопки не берём, а сам
/// `app.exit` из вебвью не вызвать.
///
/// Именно из окна: служба остаётся работать, туннель — поднятым, правила — на
/// месте. Обещать здесь «выход» целиком было бы неправдой, и диалог закрытия
/// говорит об этом теми же словами.
#[tauri::command(async)]
fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

/// Как выглядит состояние — в значке, в подписи и в меню. Пять положений, те
/// же, что у шапки окна; «служба не отвечает» отдельным не заводим — снаружи
/// это такая же поломка, как и всё, что требует человека.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Up,
    Wait,
    Closed,
    Off,
    Fault,
}

fn look(status: Option<&Status>) -> Look {
    match status.map(|s| s.tunnel) {
        None => Look::Fault,
        Some(core_ipc::Tunnel::Up) => Look::Up,
        Some(core_ipc::Tunnel::Connecting) => Look::Wait,
        Some(core_ipc::Tunnel::Down) => Look::Closed,
        Some(core_ipc::Tunnel::Off) => Look::Off,
    }
}

/// Сторона значка. 32 px хватает: Windows показывает его в 16 и масштабирует
/// сама, а рисунок здесь — знак, ему детализация ни к чему.
const ICON: u32 = 32;

/// Знак в поле 100×100: углы, радиус лаза и его центр. Форма взята мелкая
/// (18 / 26 / 36,62), а не та, что положена 32 px, потому что размер значка
/// здесь — не 32, а 16: столько ему отводит панель задач, а 32 мы отдаём,
/// чтобы Windows ужимала сама и не мылила. Разбор трёх форм — в
/// `docs/brand.md`, оттуда же их берёт `scripts/icons.py`. Сторож —
/// `the_mark_is_one_shape` в `core-ipc`.
const CORNER: f32 = 18.0;
const HOLE: f32 = 26.0;
const HOLE_AT: (f32, f32) = (36.0, 62.0);

/// Значок трея под состояние. Рисуется в коде, а не лежит пятью .ico рядом:
/// картинка — тот же знак, что у приложения, и держать под неё файлы, которых
/// не видно в дифе и которые невозможно поправить текстом, дороже двадцати
/// строк арифметики.
///
/// Плоский цвет, без свечения: свечение принадлежит значку операционной
/// системы и больше нигде не появляется. Цвета — из фирменного стиля, тёмный
/// ряд: панель задач чаще тёмная, и светлые значения на ней тонут.
///
/// Состояний у продукта пять, а в стиле их четыре: «заперто намеренно» там
/// нет. Красным его красить нельзя — сработавшая защита не поломка, — поэтому
/// янтарь остаётся свой, из токенов окна (`ui/app-shell/src/tokens.css`,
/// тёмный вариант). Остальные четыре взяты у стиля как есть.
///
/// Форма марки одна на все состояния: круг раньше рубился поперёк, но на знаке
/// тот же разрез сливается с лазом — в 16 px выходит клякса, которую уже не
/// опознать как марку. Проверено рисованием. Второй канал, помимо цвета, —
/// бляшка в нижнем углу (`badge_at`), и только у двух состояний, которые
/// требуют человека: «заперто» — чёрточка, «сбой» — точка; «выключено» —
/// та же марка вполсилы. У остальных бляшки нет: «защищено» и «подключение»
/// — работа продукта, не тревога. Марку бляшка не трогает — она стоит на ней
/// с зазором, так что константы знака остаются знаком
/// (`the_mark_is_one_shape`).
fn tray_icon(look: Look) -> Image<'static> {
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
            let alpha = if look == Look::Off { alpha * 55 / 100 } else { alpha };
            rgba[i + 3] = alpha as u8;
        }
    }
    Image::new_owned(rgba, ICON, ICON)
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

/// Состояние словами: заголовок и строка под ним. Те же слова, что и в шапке
/// окна, — оболочка не выдумывает своих, она показывает ответ службы.
fn words(status: Option<&Status>, compact: bool) -> (String, String) {
    let Some(s) = status else {
        return (
            t("Служба не отвечает"),
            t("запустите proxybox"),
        );
    };
    let title = match s.tunnel {
        core_ipc::Tunnel::Off => t("Приватный режим выключен"),
        core_ipc::Tunnel::Connecting => t("Подключение…"),
        core_ipc::Tunnel::Up if s.scope == core_ipc::Scope::Split => t("Туннель с исключениями"),
        core_ipc::Tunnel::Up => t("Защищено"),
        core_ipc::Tunnel::Down => {
            t("Туннеля нет — доступ закрыт")
        }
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
        detail.push(t("узел не выбран"));
    }
    // Охват называем всегда: «весь компьютер» меняет не состояние, а того, о
    // ком оно, и молчать об этом в трее нельзя — окна может не быть вовсе.
    match s.scope {
        core_ipc::Scope::Split if compact && s.tunnel == core_ipc::Tunnel::Up => {}
        core_ipc::Scope::Split if compact => detail.push(t("раздельно")),
        core_ipc::Scope::Split => detail.push(t("раздельно: выбранные приложения и наборы правил напрямую, остальное через туннель")),
        core_ipc::Scope::All => detail.push(t("весь компьютер")),
        core_ipc::Scope::Whitelist => {
            detail.push(t("остальным сеть закрыта"))
        }
        // Диагностический охват: замок стоит, а пропусков нет ни у кого. В окне
        // его не выбрать вовсе, но приехать в статус он может — ставят его из
        // консоли, и молчать о нём в трее нельзя: это машина без сети, и
        // объяснение у неё ровно одно.
        core_ipc::Scope::None => detail.push(t("в туннель не идёт никто")),
    }
    (title, detail.join(" · "))
}

/// Меню значка. Собирается заново, только когда изменилось то, что в нём
/// написано: перестроенное под открытой рукой меню закрывается само.
///
/// Выключение приватного режима здесь есть, и это осознанно: это самое частое
/// действие продукта, а прятать его в окно, которое ещё надо открыть, значит
/// сделать трей витриной. Цена — один клик до открытой сети, поэтому цену и
/// написали прямо в пункте: он говорит, что случится, а не «выключить».
fn build_menu(app: &tauri::AppHandle, status: Option<&Status>) -> tauri::Result<Menu<tauri::Wry>> {
    let (title, detail) = words(status, true);
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(app, "state", title, false, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "detail", detail, false, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;

    if let Some(s) = status {
        if !s.profiles.is_empty() {
            let items: Vec<CheckMenuItem<tauri::Wry>> = s
                .profiles
                .iter()
                .map(|p| {
                    let name = &p.name;
                    CheckMenuItem::with_id(
                        app,
                        format!("profile:{name}"),
                        name,
                        true,
                        Some(name) == s.profile.as_ref(),
                        None::<&str>,
                    )
                })
                .collect::<tauri::Result<_>>()?;
            let refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> =
                items.iter().map(|i| i as &dyn tauri::menu::IsMenuItem<tauri::Wry>).collect();
            menu.append(&Submenu::with_items(app, t("Профиль"), true, &refs)?)?;
        }
        let on = s.tunnel != core_ipc::Tunnel::Off;
        let label = match (on, s.scope) {
            (true, core_ipc::Scope::All | core_ipc::Scope::Split) => t("Выключить — компьютер пойдёт в сеть напрямую"),
            // В белом списке выключение не только выпускает выбранных мимо
            // туннеля, но и открывает сеть всем остальным. Пункт обязан
            // говорить, что случится, — иначе цена клика тут вдвое больше
            // написанного.
            // Охват «ничего» тут неотличим от белого списка, и это не
            // экономия на строке: замок в нём стоит ровно так же, значит и
            // выключение открывает сеть ровно всем.
            (true, core_ipc::Scope::Whitelist | core_ipc::Scope::None) => t("Выключить — сеть откроется всем"),
            (false, _) => t("Включить приватный режим"),
        };
        // Без профилей включать нечего, и гаснущий пункт говорит об этом лучше,
        // чем отказ после нажатия.
        menu.append(&MenuItem::with_id(
            app,
            "toggle",
            label,
            on || !s.profiles.is_empty(),
            None::<&str>,
        )?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }

    menu.append(&MenuItem::with_id(app, "open", t("Открыть окно"), true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "settings", t("Настройки"), true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        "quit",
        t("Выйти из окна"),
        true,
        None::<&str>,
    )?)?;
    Ok(menu)
}

/// Отпечаток того, что видно снаружи. Значок и меню трогаем, только когда он
/// изменился: перестроенное меню закрывается под рукой, а `set_icon` каждые три
/// секунды — это мигание в панели задач на ровном месте.
fn signature(status: Option<&Status>) -> String {
    match status {
        None => "down".into(),
        Some(s) => format!(
            "{:?}|{}|{}|{}|{:?}|{}|{}",
            s.tunnel,
            s.profile.clone().unwrap_or_default(),
            s.country.clone().unwrap_or_default(),
            s.latency_ms.unwrap_or(0),
            s.lang,
            format!("{:?}", s.scope),
            // Имена, а не узлы целиком: отпечаток нужен, чтобы заметить смену
            // списка в меню, а меню показывает имена.
            s.profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(",")
        ),
    }
}

/// Видно ли окно. Спрятанное в трей и свёрнутое одинаково не видно, а
/// уведомление нужно ровно тому, кто на окно сейчас не смотрит: на открытом
/// окне то же самое написано в шапке крупными буквами.
fn unseen(app: &tauri::AppHandle) -> bool {
    match app.get_webview_window("main") {
        Some(w) => !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false),
        None => true,
    }
}

/// Сказать в системное уведомление. Отказ глотаем: на Windows тост требует
/// ярлыка в меню «Пуск» (его ставит установщик) и разрешения в параметрах
/// системы — без них показать нечего, но ронять из-за этого значок незачем.
fn notify(app: &tauri::AppHandle, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Команда службе из меню — всегда своим потоком. `call` блокирующий, а
/// обработчик меню крутится в цикле событий: секунда на ответ службы (а `on`
/// перезапускает sing-box) — это секунда, когда окно не разбирает очередь
/// сообщений и Windows рисует «не отвечает».
fn detached(req: Request) {
    std::thread::spawn(move || {
        let _ = call(&req);
        nudge();
    });
}

/// Толчок кругу значка: команда из меню значка или окна только что сменила
/// состояние, и ждать до трёх секунд, показывая прежнее, незачем — выбрали
/// профиль, а галочка и подпись стоят на старом. Запомненный статус
/// забывается, чтобы круг не взял его из отметки: он старше команды. Сам круг
/// ждёт на условной переменной, а не спит, — иначе будить его было бы нечем.
static NUDGE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

fn nudge() {
    if let Ok(mut seen) = SEEN.lock() {
        *seen = None;
    }
    if let Ok(mut due) = NUDGE.0.lock() {
        *due = true;
    }
    NUDGE.1.notify_all();
}

/// Плашка гаснет при потере фокуса — а клик по значку фокус и уводит. Без этой
/// отметки тот же клик, которым её закрывают, тут же открывал бы её заново.
static HIDDEN_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// Показать плашку в углу рабочей области — там же, где всплывают панели самой
/// Windows. Положение значка на это больше не влияет: значок уезжает в
/// переполнение трея и обратно, а угол стоит на месте.
fn show_flyout(app: &tauri::AppHandle, icon: Rect) {
    let Some(w) = app.get_webview_window("tray") else { return };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    if HIDDEN_AT
        .lock()
        .ok()
        .and_then(|t| *t)
        .is_some_and(|t| t.elapsed() < Duration::from_millis(300))
    {
        return;
    }
    let Ok(size) = w.outer_size() else { return };
    let (ix, iy) = match icon.position {
        tauri::Position::Physical(p) => (p.x as f64, p.y as f64),
        tauri::Position::Logical(p) => (p.x, p.y),
    };
    // Монитор ищем по значку: их бывает несколько, и всплыть плашка должна на
    // том, где нажали. Угол считаем от рабочей области, а не от экрана: это
    // экран без панели задач, иначе плашка уехала бы под неё.
    if let Ok(Some(m)) = app.monitor_from_point(ix, iy) {
        let area = m.work_area();
        let (left, top) = (area.position.x as f64, area.position.y as f64);
        let (right, bottom) = (left + area.size.width as f64, top + area.size.height as f64);
        let gap = 8.0;
        let x = right - size.width as f64 - gap;
        // Панель задач бывает и сверху: тогда и угол верхний, иначе плашка
        // всплывала бы у противоположной кромки экрана.
        let y = if iy < (top + bottom) / 2.0 {
            top + gap
        } else {
            bottom - size.height as f64 - gap
        };
        let _ = w.set_position(tauri::PhysicalPosition::new(x as i32, y as i32));
    }
    let _ = w.show();
    let _ = w.set_focus();
}

/// Значок в трее и его меню.
///
/// Нужен он ровно из-за инварианта продукта: служба держит туннель и правила
/// брандмауэра независимо от окна, и в охвате «весь компьютер» закрытое окно
/// оставляло машину запертой вообще без единого следа в интерфейсе. Значок —
/// и есть этот след, поэтому закрытие окна его прячет, а не гасит продукт.
///
/// Левый клик открывает плашку, правый — меню: показывать меню на оба значило
/// бы отобрать самый частый жест.
fn tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    TrayIconBuilder::with_id("pg")
        .icon(tray_icon(Look::Fault))
        .tooltip("proxybox")
        .menu(&build_menu(&handle, None)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => raise(app),
            "settings" => {
                raise(app);
                // Какую панель показать, решает фронтенд: своего состояния у
                // оболочки нет и заводить его ради одного пункта меню незачем.
                let _ = app.emit_to("main", "open-settings", ());
            }
            "toggle" => {
                let app = app.clone();
                // Со статусом сверяемся тоже не здесь: это ещё один поход в
                // службу, а мы в цикле событий.
                std::thread::spawn(move || {
                    let Ok(Response::Status(s)) = call(&Request::Status) else { return };
                    match s.tunnel {
                        core_ipc::Tunnel::Off => {
                            match s.profile.or_else(|| s.profiles.first().map(|p| p.name.clone())) {
                                Some(profile) => {
                                    let _ = call(&Request::On { profile });
                                }
                                // Включать нечем — это разговор про профили, и
                                // он не в меню из пяти строк.
                                None => raise(&app),
                            }
                        }
                        _ => {
                            let _ = call(&Request::Off);
                        }
                    }
                    nudge();
                });
            }
            // Имя профиля приходит из подписки и содержит что угодно, включая
            // двоеточие, — поэтому режем по первому, а не по последнему.
            id => {
                if let Some(profile) = id.strip_prefix("profile:") {
                    detached(Request::On { profile: profile.to_string() });
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                show_flyout(tray.app_handle(), rect);
            }
        })
        .build(app)?;

    // Значок, подпись и меню обновляются своим потоком: чаще службы всё равно не
    // узнать, а окно к этому времени может быть спрятано — спрашивать за него
    // некому.
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        let mut shown = String::new();
        // Что было в прошлый круг и говорили ли мы уже о падении. Уведомление
        // рассказывает о переходе, а не о состоянии: «туннеля нет» каждые три
        // секунды — это не уведомление, а сирена.
        let mut was: Option<core_ipc::Tunnel> = None;
        let mut warned = false;
        loop {
            // Спрашиваем службу, только если окно не спросило за нас: см. `SEEN`.
            let status = seen(TRAY_EVERY).or_else(|| match call(&Request::Status) {
                Ok(Response::Status(s)) => Some(s),
                _ => None,
            });
            // Язык выбирают в окне, и хранит его служба: значок обязан говорить
            // на нём же. Заодно на него переходят и сообщения оболочки.
            if let Some(s) = &status {
                core_ipc::set_lang(s.lang);
            }
            let now = signature(status.as_ref());
            let (title, detail) = words(status.as_ref(), false);
            // Единственный однозначный переход — «подтверждён → упал»: выбранные
            // приложения (а в охвате «весь компьютер» — вся машина) только что
            // остались без сети, и сказать об этом больше нечему: окно спрятано,
            // а значок в трее меняет цвет молча.
            //
            // Отказ старта (Connecting → Down) сюда не входит намеренно: его
            // повторяет цикл перезапуска, и это был бы тост в минуту. Смерть
            // самой службы — тоже: снаружи не отличить остановку командой, где
            // правила сняты и сеть есть, от падения, где правила остались.
            let tunnel = status.as_ref().map(|s| s.tunnel);
            match (was, tunnel) {
                (Some(core_ipc::Tunnel::Up), Some(core_ipc::Tunnel::Down)) => {
                    // Отметку ставит сказанное, а не случившееся: падение при
                    // открытом окне человек увидел сам, и «всё снова хорошо» в
                    // ответ на непрозвучавшую плохую новость — тост ни о чём.
                    if unseen(&handle) {
                        notify(&handle, &title, &detail);
                        warned = true;
                    }
                }
                // О возвращении говорим только тому, кому сказали о падении:
                // «Защищено» без предшествующей плохой новости — это просто
                // рабочий продукт, и поздравлять с ним человека не с чем.
                (Some(core_ipc::Tunnel::Down), Some(core_ipc::Tunnel::Up)) if warned => {
                    warned = false;
                    if unseen(&handle) {
                        notify(&handle, &title, &detail);
                    }
                }
                _ => {}
            }
            was = tunnel;
            if now != shown {
                shown = now;
                if let Some(tray) = handle.tray_by_id("pg") {
                    let _ = tray.set_icon(Some(tray_icon(look(status.as_ref()))));
                    let _ = tray.set_tooltip(Some(format!("proxybox — {title}\n{detail}")));
                    if let Ok(menu) = build_menu(&handle, status.as_ref()) {
                        let _ = tray.set_menu(Some(menu));
                    }
                }
            }
            // До следующего круга — или до толчка (`nudge`), смотря что раньше.
            let (due, wake) = &NUDGE;
            if let Ok(due) = due.lock() {
                let (mut due, _) = wake
                    .wait_timeout_while(due, TRAY_EVERY, |due| !*due)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *due = false;
            }
        }
    });
    Ok(())
}

/// Плашка заводится сразу, но спрятанной: строить окно в момент клика — это
/// пустой прямоугольник на полсекунды, пока поднимается вебвью.
///
/// Размер — 380 × 520: ширина «Быстрых настроек» Windows, под которую собрана
/// раскладка плашки (`Flyout.tsx`). Без рамки, поверх всех и мимо панели задач:
/// у плашки из трея своей кнопки на панели быть не должно.
fn flyout(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    WebviewWindowBuilder::new(app, "tray", WebviewUrl::App("index.html".into()))
        .title("proxybox")
        .inner_size(380.0, 520.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()?;
    Ok(())
}

fn main() {
    // Язык до первого ответа службы берётся из окружения — как в CLI. Дальше
    // его уточнит подпись значка: она спрашивает статус и знает выбранный.
    core_ipc::set_lang(core_ipc::lang_from_env());
    tauri::Builder::default()
        // Плагин обязан стоять первым в цепочке — таково его условие. Второй
        // запуск не заводит своего окна: он поднимает окно первого и уходит.
        // Без этого спрятанный в трей продукт открывался бы по ярлыку заново,
        // и окон становилось бы столько, сколько раз по нему нажали.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| raise(app)))
        // Уведомления — единственное, чем оболочка говорит о том, чего человек
        // не спрашивал: см. `notify`.
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            // Переезд автозапуска на новое имя — своим потоком: три вызова
            // `reg` в цикле событий задержали бы появление окна на ровном месте,
            // а ответа от них никто не ждёт.
            std::thread::spawn(migrate_autostart);
            match tray(app) {
                Ok(()) => {
                    TRAY.store(true, Ordering::Relaxed);
                    // Плашка нужна только со значком: открывать её больше
                    // нечем, а спрятанное окно без входа — это потерянное окно.
                    if let Err(e) = flyout(app) {
                        eprintln!(
                            "{}",
                            tf!("плашка из трея не создана: {}", e)
                        );
                    }
                    // Запуск из автозапуска: окна не показываем, продукт живёт
                    // значком. Прятать можно только со значком — без него
                    // приложение стало бы невидимым и незакрываемым, ровно как
                    // при закрытии окна.
                    if std::env::args().any(|a| a == "--hidden") {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.hide();
                        }
                    }
                }
                // Не удался значок — окно остаётся единственным интерфейсом, и
                // прятать его тогда нельзя ни в коем случае.
                Err(e) => eprintln!("{}", tf!("значок в трее не создан: {}", e)),
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // Плашка гаснет, стоит уйти фокусу: это выпадающая панель у значка,
            // а не окно, и оставаться поверх всего ей незачем. Момент гашения
            // помним — клик по значку уводит фокус, и без отметки тот же клик
            // открывал бы её заново (см. `show_flyout`).
            tauri::WindowEvent::Focused(false) if window.label() == "tray" => {
                let _ = window.hide();
                if let Ok(mut t) = HIDDEN_AT.lock() {
                    *t = Some(Instant::now());
                }
            }
            tauri::WindowEvent::CloseRequested { api, .. } => {
                if window.label() == "tray" {
                    // У плашки нет своей кнопки закрытия, но Esc и Alt+F4 есть:
                    // закрыть её насовсем значило бы остаться без левого клика.
                    api.prevent_close();
                    let _ = window.hide();
                } else if TRAY.load(Ordering::Relaxed) {
                    // Спрашивает фронтенд, а не оболочка: свернуть в трей или
                    // закрыть совсем — это разговор с человеком, и вести его
                    // системным диалогом посреди безрамочного окна нельзя. Он же
                    // помнит ответ, если попросили не спрашивать больше.
                    api.prevent_close();
                    // Именно `emit_to`: `emit` рассылает событие всем окнам, и
                    // плашка получила бы чужой крестик — а она на него отвечает
                    // тем же вопросом про закрытие продукта.
                    let _ = window.emit_to("main", "close-requested", ());
                }
                // Значка нет — прятать некуда: окно закрывается как обычное.
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            ipc,
            system_menu,
            open_url,
            open_logs,
            open_browser,
            forget_browser,
            open_main,
            autostart,
            set_autostart,
            quit_app
        ])
        .run(tauri::generate_context!())
        .expect("не удалось запустить окно");
}
