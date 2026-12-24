//! SoundCloud Desktop на Tauri (WebView2): главное окно с soundcloud.com, трей, мини-плеер,
//! своё меню (ui/menu.html), настройки (ui/settings.html), кнопки на превью в панели задач,
//! медиапанель Windows, глобальные горячие клавиши, автозапуск и статус в Discord.
//! Настройки — тот же settings.json, что у Electron-версии (%APPDATA%\SoundCloud Desktop).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod discord;
mod hotkeys;
mod instance;
mod main_window;
mod media;
mod menu;
mod menus;
mod player;
mod settings;
mod settings_window;
mod sleep_timer;
mod updater;
mod url_policy;
mod watchdog;
mod webview_tuning;
mod widget;
mod win32;
mod window_state;

use std::{
    fs::{File, OpenOptions},
    io::{Seek, SeekFrom, Write},
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use instance::{COMMANDS, cmd_request_path, data_dir, local_dir, quit_request_path, show_request_path, test_copy};
use main_window::{create_main, hide_main, load_deferred, offline_page, reload_page, show_main, system_dark, toggle_main, user_agent};
use menu::Item;
use menus::{Act, menu_action, show_menu, tray_items, widget_items};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::{Value, json};
use settings::store;
use settings_window::{open_settings, set_setting, settings_changed};
use tauri::{
    AppHandle, Emitter, Manager, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::{NewWindowFeatures, NewWindowResponse, PageLoadEvent},
    window::Color,
};
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use url::Url;

const HOME: &str = "https://soundcloud.com/discover";
const REPO: &str = "https://github.com/fuzkafx/soundcloud-desktop";
/// Установщик Microsoft Edge WebView2 от Microsoft.
const WEBVIEW2_SETUP: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
const INJECT: &str = include_str!("../../inject/player.js");
const I18N: &str = include_str!("../../ui/i18n.json");

/// Одинаковые аргументы для всех окон: WebView2 не даёт окнам с разными аргументами делить один профиль.
///
/// - `--disable-features`: Chromium учитывает только последний такой флаг, поэтому всё в одном.
///   msWebOOUI, msPdfOOUI, msSmartScreenProtection — значения wry по умолчанию (сбрасываются, если задать свои);
///   SpareRendererForSitePerProcess — не держать запасной процесс страницы;
///   HardwareMediaKeyHandling — медиаклавиши и медиапанель Windows ведёт сама программа (media.rs).
/// - autoplay / background / occluded: звук из трея и мини-плеера, скрытая страница не засыпает.
///
/// Флаги экономии памяти из прототипа убраны: они ломали вход.
/// - `--renderer-process-limit=1` (все страницы в одном процессе): окно входа Google / Facebook / Apple
///   создаётся, пока страница SoundCloud ждёт его внутри window.open, а создать его некому — единственный
///   процесс занят ожиданием. Окно оставалось пустым (about:blank), страница SoundCloud зависала.
/// - `--js-flags=--lite-mode` выключает JIT, а с ним и WebAssembly; `--disable-gpu` даёт программную
///   отрисовку WebGL. Проверки «вы не робот» у SoundCloud и Google видят в этом признаки бота.
/// - `--disable-site-isolation-trials`: окна входа делили процесс со сторонними скриптами сайта.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,SpareRendererForSitePerProcess,HardwareMediaKeyHandling \
    --autoplay-policy=no-user-gesture-required \
    --disable-background-timer-throttling \
    --disable-renderer-backgrounding \
    --disable-backgrounding-occluded-windows";

/// Флаги эксперимента: SCD_EXTRA_ARGS добавляет аргументы движка, SCD_MEMLOW=0 выключает режим пониженной памяти,
/// SCD_BLOCK=1 включает блокировку аналитики и рекламы (по умолчанию сайт не трогаем).
fn browser_args() -> String {
    match std::env::var("SCD_EXTRA_ARGS") {
        Ok(extra) if !extra.trim().is_empty() => format!("{BROWSER_ARGS} {}", extra.trim()),
        _ => BROWSER_ARGS.to_string(),
    }
}

fn flag(name: &str) -> bool {
    std::env::var(name).map(|v| v != "0").unwrap_or(true)
}

/// Эксперименты, выключенные по умолчанию: включаются значением 1.
fn opt_in(name: &str) -> bool {
    std::env::var(name).map(|v| v == "1").unwrap_or(false)
}

fn home() -> Url {
    HOME.parse().expect("home url")
}

static QUITTING: AtomicBool = AtomicBool::new(false);
static PLAYING: AtomicBool = AtomicBool::new(false);
static HAS_TITLE: AtomicBool = AtomicBool::new(false);
pub static BLOCKED_COUNT: AtomicUsize = AtomicUsize::new(0);
static PAGE_TITLE: Mutex<String> = Mutex::new(String::new());
static LANG: Mutex<&'static str> = Mutex::new("en");
/// Последнее сообщение от страницы SoundCloud и последняя загрузка страницы (момент, закончилась ли).
static LAST_BEAT: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_LOAD: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
/// Страница не отвечает: нет сети, зависла или упала. Мини-плеер пишет «Нет соединения».
static OFFLINE: AtomicBool = AtomicBool::new(false);
/// Мы сами перезагрузили замолчавшую страницу и ждём ответа.
static RELOADED_BY_US: AtomicBool = AtomicBool::new(false);
/// Положение и размер главного окна в обычном (не развёрнутом) виде, логические пиксели: x, y, ширина, высота.
static NORMAL_BOUNDS: Mutex<Option<[f64; 4]>> = Mutex::new(None);
static TOOLTIP: Mutex<String> = Mutex::new(String::new());
/// Запуск вместе с Windows в трей: сайт грузится не сразу, а через DEFER_SECS, чтобы не тормозить вход в систему.
static DEFERRED: AtomicBool = AtomicBool::new(false);
const DEFER_SECS: u64 = 20;
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn quitting() -> bool {
    QUITTING.load(Ordering::Relaxed)
}

// ---------- Строки интерфейса ----------

fn dict() -> &'static Value {
    static DICT: OnceLock<Value> = OnceLock::new();
    DICT.get_or_init(|| serde_json::from_str(I18N).unwrap_or(Value::Null))
}

fn lang() -> &'static str {
    LANG.lock().map(|l| *l).unwrap_or("en")
}

fn t(key: &str) -> String {
    let d = dict();
    d[lang()][key].as_str().or_else(|| d["en"][key].as_str()).unwrap_or(key).to_string()
}

fn system_locale() -> String {
    win32::user_locale()
}

fn update_lang() {
    let l = settings::resolve_lang(&store().str("language"), &system_locale());
    if let Ok(mut cur) = LANG.lock() {
        *cur = l;
    }
}

// ---------- Журнал: %LOCALAPPDATA%\com.github.soundcloud-desktop\spike.log ----------

static LOG: OnceLock<Mutex<File>> = OnceLock::new();
static LOG_SIZE: AtomicU64 = AtomicU64::new(0);
static START: OnceLock<Instant> = OnceLock::new();
/// Журнал не растёт бесконечно: дойдя до этого размера, начинается заново.
const LOG_LIMIT: u64 = 512 * 1024;

pub fn log(msg: &str) {
    let secs = START.get().map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
    // часть сообщений приходит со страницы сайта: одна строка и разумная длина
    let msg: String = msg.chars().take(1000).map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
    let line = format!("[+{secs:>9.1}s] {msg}\n");
    if cfg!(debug_assertions) {
        eprint!("{line}");
    }
    if let Some(f) = LOG.get()
        && let Ok(mut f) = f.lock()
    {
        if LOG_SIZE.load(Ordering::Relaxed) + line.len() as u64 > LOG_LIMIT && f.set_len(0).is_ok() {
            let _ = f.seek(SeekFrom::Start(0));
            LOG_SIZE.store(0, Ordering::Relaxed);
        }
        if f.write_all(line.as_bytes()).is_ok() {
            LOG_SIZE.fetch_add(line.len() as u64, Ordering::Relaxed);
        }
    }
}

fn init_log() {
    let _ = START.set(Instant::now());
    let dir = local_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("spike.log");
    let _ = LOG_PATH.set(path.clone());
    // не append: такой файл в Windows нельзя обрезать, а журнал ограничен по размеру (LOG_LIMIT)
    if let Ok(mut f) = OpenOptions::new().create(true).truncate(false).write(true).open(&path) {
        let size = f.metadata().map(|m| m.len()).unwrap_or(0);
        if size > LOG_LIMIT / 2 && f.set_len(0).is_ok() {
            let _ = f.seek(SeekFrom::Start(0));
        } else if let Ok(end) = f.seek(SeekFrom::End(0)) {
            LOG_SIZE.store(end, Ordering::Relaxed);
        }
        let _ = LOG.set(Mutex::new(f));
    }
    let epoch = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    log(&format!(
        "=== start {}, unix={epoch}, webview2={}, ua={:?}, args={:?}, block={}, memlow={}, data={}",
        env!("CARGO_PKG_VERSION"),
        tauri::webview_version().unwrap_or_default(),
        user_agent(),
        browser_args(),
        opt_in("SCD_BLOCK"),
        flag("SCD_MEMLOW"),
        data_dir().display()
    ));
}

/// Сколько работает программа.
fn uptime() -> Duration {
    START.get().map(|s| s.elapsed()).unwrap_or_default()
}

// ---------- Общее ----------

pub fn hwnd_of(w: &WebviewWindow) -> Option<isize> {
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

fn is_visible(app: &AppHandle, label: &str) -> bool {
    app.get_webview_window(label).and_then(|w| w.is_visible().ok()).unwrap_or(false)
}

/// Открыть ссылку в браузере по умолчанию.
pub fn open_url(url: &str) {
    if let Err(e) = tauri_plugin_opener::open_url(url, None::<&str>) {
        log(&format!("opening a link failed: {e}"));
    }
}

/// Команда из командной строки (--play-pause …) или из списка на значке в панели задач.
fn run_command(app: &AppHandle, cmd: &str) {
    log(&format!("command {cmd}"));
    match cmd {
        "--play-pause" => player::command(app, "play", Value::Null),
        "--next" => player::command(app, "next", Value::Null),
        "--prev" => player::command(app, "prev", Value::Null),
        "--widget" => widget::toggle(app),
        "--settings" => open_settings(app, None),
        _ => {}
    }
}

/// Пункты на значке в панели задач (правый клик): те же команды.
fn apply_jump_list(app: &AppHandle) {
    let tasks = vec![
        (t("jlPlayPause"), "--play-pause"),
        (t("next"), "--next"),
        (t("prev"), "--prev"),
        (t("jlWidget"), "--widget"),
        (t("settings"), "--settings"),
    ];
    let _ = app.run_on_main_thread(move || {
        if let Err(e) = win32::set_jump_list(&tasks) {
            log(&format!("jump list failed: {e}"));
        }
    });
}

/// Подписи кнопок на превью в панели задач: назад, играть, пауза, вперёд.
fn thumbar_labels() -> [String; 4] {
    [t("prev"), t("play"), t("pause"), t("next")]
}

fn quit(app: &AppHandle) {
    if QUITTING.swap(true, Ordering::Relaxed) {
        return;
    }
    log("quit");
    window_state::save_window_state(app);
    store().flush(); // отложенная запись настроек могла не успеть
    let _ = app.global_shortcut().unregister_all();
    app.exit(0);
}

/// Выключение или выход из Windows (WM_ENDSESSION, главный поток): после этого процесс завершат.
pub fn session_end(app: &AppHandle) {
    QUITTING.store(true, Ordering::Relaxed);
    log("windows session end");
    window_state::save_window_state(app);
    store().flush();
}

/// Монитор отключили, сменили разрешение или масштаб, передвинули панель задач: через полсекунды вернуть
/// мини-плеер на его место.
pub fn display_changed(app: &AppHandle) {
    static PENDING: AtomicBool = AtomicBool::new(false);
    if PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        PENDING.store(false, Ordering::SeqCst);
        let a2 = a.clone();
        let _ = a.run_on_main_thread(move || widget::place(&a2));
    });
}

/// После сна: обновить состояние плеера и проверить положение мини-плеера.
fn resumed(app: &AppHandle) {
    log("resume from sleep");
    player::command(app, "sync", Value::Null);
    widget::place(app);
}

fn apply_hotkeys(app: &AppHandle) {
    hotkeys::apply(app, store().bool("hotkeysEnabled"), &store().get("hotkeys"));
}

/// Глобальная горячая клавиша нажата.
pub fn hotkey_action(app: &AppHandle, act: &str) {
    match act {
        "playPause" => player::command(app, "play", Value::Null),
        "next" => player::command(app, "next", Value::Null),
        "prev" => player::command(app, "prev", Value::Null),
        "like" => player::command(app, "like", Value::Null),
        "volUp" => player::command(app, "volumeBy", json!(10)),
        "volDown" => player::command(app, "volumeBy", json!(-10)),
        "mute" => player::command(app, "mute", Value::Null),
        "widget" => widget::toggle(app),
        _ => {}
    }
}

// ---------- Команды страниц ----------

/// Состояние плеера от страницы soundcloud.com (inject/player.js).
#[tauri::command]
fn player_event(app: AppHandle, state: Value) {
    player::event(&app, state);
}

/// Сигналы страницы: показать окно (окно входа после play / like), Ctrl+, и Ctrl+Q.
#[tauri::command]
fn page_signal(app: AppHandle, kind: String) {
    log(&format!("page signal: {kind}"));
    match kind.as_str() {
        "show" => show_main(&app),
        "settings" => open_settings(&app, None),
        "quit" => quit(&app),
        _ => {}
    }
}

/// Команды мини-плеера (то же, что ipcMain.on('widget') в Electron-версии).
/// На "ready" возвращает настройки мини-плеера прямо в ответе: событие, отправленное сразу после
/// загрузки страницы, могло потеряться, и спрятанный плеер оставался без настроек.
#[tauri::command]
fn widget_cmd(app: AppHandle, cmd: String, arg: Value) -> Value {
    if !matches!(cmd.as_str(), "volume" | "volumeBy" | "seek") {
        log(&format!("widget cmd={cmd}"));
    }
    match cmd.as_str() {
        "play" | "next" | "prev" | "like" | "shuffle" | "repeat" | "mute" | "volume" | "volumeBy" | "seek" => {
            player::command(&app, &cmd, arg)
        }
        "open" => show_main(&app),
        "close" => widget::dismiss(&app),
        "menu" => show_menu(&app, widget_items()),
        "ready" => {
            player::command(&app, "sync", Value::Null);
            widget::send_state(&app);
            return widget::config(&app);
        }
        _ => {}
    }
    Value::Null
}

#[tauri::command]
fn menu_cmd(app: AppHandle, cmd: String, w: Option<f64>, h: Option<f64>, id: Option<usize>) {
    match cmd.as_str() {
        "ready" => menu::on_ready(&app),
        "size" => menu::on_size(&app, w.unwrap_or(252.0), h.unwrap_or(300.0)),
        "pick" => {
            if let Some(id) = id {
                menu::pick(&app, id);
            }
        }
        "close" => menu::close(&app),
        _ => {}
    }
}

#[tauri::command]
fn settings_get(app: AppHandle) -> Value {
    settings_window::payload(&app)
}

#[tauri::command]
fn settings_set(app: AppHandle, key: String, value: Value) {
    set_setting(&app, &key, value);
}

#[tauri::command]
fn settings_action(app: AppHandle, action: String) {
    settings_window::action(&app, &action);
}

/// Картинка рабочего стола для сцены с мини-плеером в настройках; пусто — вместо картинки сплошной цвет.
/// Никуда не отправляется и не сохраняется. async — чтение файла не в главном потоке.
#[tauri::command]
async fn wallpaper() -> tauri::ipc::Response {
    tauri::ipc::Response::new(win32::wallpaper().unwrap_or_default())
}

// ---------- Запуск ----------

/// Программа закрывается из-за внутренней ошибки: записать её в журнал и сказать об этом, а не исчезнуть молча.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        static ONCE: AtomicBool = AtomicBool::new(false);
        if ONCE.swap(true, Ordering::SeqCst) {
            return;
        }
        log(&format!("panic: {info}"));
        let path = LOG_PATH.get().map(|p| p.display().to_string()).unwrap_or_default();
        win32::message_box(&t("crashed").replace("{log}", &path), false);
    }));
}

/// Без WebView2 окна не открываются. Обычно его ставит установщик; рядом с программой без установщика его может не быть.
fn webview2_missing() -> bool {
    if tauri::webview_version().is_ok() {
        return false;
    }
    log("WebView2 runtime is missing");
    if win32::message_box(&t("noWebView2"), true) {
        open_url(WEBVIEW2_SETUP);
    }
    true
}

fn setup(app: &AppHandle, start_hidden: bool, autostarted: bool, resume: bool, command: Option<&'static str>) -> tauri::Result<()> {
    if autostarted && start_hidden {
        DEFERRED.store(true, Ordering::Relaxed);
        let a = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(DEFER_SECS));
            let a2 = a.clone();
            let _ = a.run_on_main_thread(move || load_deferred(&a2));
        });
    }
    if resume || store().bool("resumeOnStart") {
        player::resume_later();
    }
    media::start();
    create_main(app, !start_hidden, if DEFERRED.load(Ordering::Relaxed) { "about:blank" } else { HOME })?;
    widget::create(app)?;
    menu::create(app, &browser_args())?;
    widget::update(app);
    apply_hotkeys(app);
    autostart::apply_autostart(false);
    discord::start(app.clone(), store().bool("discord"), t("discordButton"));
    watchdog::start_watchdog(app.clone());
    updater::start(app.clone());
    apply_jump_list(app);
    match command {
        // плеер только что создан и спрятан: --widget при запуске — показать
        Some("--widget") => widget::show_by_user(app),
        Some(c) => run_command(app, c),
        None => {}
    }
    Ok(())
}

/// Второй щелчок двойного клика по значку не должен отменять первый.
fn double_click() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut last) = LAST.lock() else { return false };
    let double = last.is_some_and(|t| t.elapsed() < win32::double_click_time());
    *last = if double { None } else { Some(Instant::now()) };
    double
}

fn main() {
    let has = |name: &str| std::env::args().any(|a| a == name);
    let command = std::env::args().find_map(|a| COMMANDS.iter().find(|c| **c == a).copied());
    // вторая копия не запускается: просит уже работающую показать окно, выполнить команду
    // или закрыться (--quit) и выходит
    if !instance::single_instance(has("--hidden"), has("--quit"), has("--restart"), command) {
        return;
    }
    // команда, а программа не запущена: запускаемся в трей и выполняем её
    let start_hidden = has("--hidden") || command.is_some();
    let (autostarted, resume) = (has("--autostart"), has("--resume"));
    if test_copy() {
        // SAFETY: других потоков ещё нет
        unsafe { std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", local_dir()) };
    }
    init_log();
    install_panic_hook();
    settings::init(data_dir());
    update_lang();
    if webview2_missing() {
        return;
    }
    instance::wait_for_old_browser();
    tauri::Builder::default()
        // ссылки на странице сайта открывает сам WebView2 по нашим правилам (url_policy.rs)
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .plugin(hotkeys::plugin())
        .invoke_handler(tauri::generate_handler![
            player_event,
            page_signal,
            widget_cmd,
            menu_cmd,
            settings_get,
            settings_set,
            settings_action,
            wallpaper
        ])
        .setup(move |app| {
            setup(app.handle(), start_hidden, autostarted, resume, command)?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("icon"))
                .tooltip("SoundCloud")
                .on_tray_icon_event(|tray, e| {
                    let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, .. } = e else { return };
                    let app = tray.app_handle();
                    match button {
                        MouseButton::Left if !double_click() => toggle_main(app),
                        MouseButton::Left => {}
                        MouseButton::Middle => player::command(app, "play", Value::Null),
                        MouseButton::Right => show_menu(app, tray_items()),
                    }
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
