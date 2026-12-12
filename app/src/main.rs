//! SoundCloud Desktop на Tauri (WebView2): главное окно с soundcloud.com, трей, мини-плеер,
//! своё меню (ui/menu.html), настройки (ui/settings.html), кнопки на превью в панели задач,
//! глобальные горячие клавиши, автозапуск и статус в Discord.
//! Настройки — тот же settings.json, что у Electron-версии (%APPDATA%\SoundCloud Desktop).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod discord;
mod hotkeys;
mod menu;
mod settings;
mod url_policy;
#[cfg(windows)]
mod webview_tuning;
#[cfg(windows)]
mod win32;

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

use menu::{Act, Item};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::{Value, json};
use settings::store;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalPosition, Theme, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent, Wry,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::{NewWindowFeatures, NewWindowResponse, PageLoadEvent},
    window::Color,
};
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use tauri_plugin_opener::OpenerExt;
use url::Url;

const HOME: &str = "https://soundcloud.com/discover";
const REPO: &str = "https://github.com/fuzkafx/soundcloud-desktop";
const INJECT: &str = include_str!("../../inject/player.js");
const I18N: &str = include_str!("../../ui/i18n.json");

/// Одинаковые аргументы для всех окон: WebView2 не даёт окнам с разными аргументами делить один профиль.
///
/// - `--disable-features`: Chromium учитывает только последний такой флаг, поэтому всё в одном.
///   msWebOOUI, msPdfOOUI, msSmartScreenProtection — значения wry по умолчанию (сбрасываются, если задать свои);
///   SpareRendererForSitePerProcess — не держать запасной процесс страницы.
/// - autoplay / background / occluded: звук из трея и мини-плеера, скрытая страница не засыпает.
///
/// Флаги экономии памяти из прототипа (вариант F в docs/rust-rewrite-plan.md) убраны: они ломали вход.
/// - `--renderer-process-limit=1` (все страницы в одном процессе): окно входа Google / Facebook / Apple
///   создаётся, пока страница SoundCloud ждёт его внутри window.open, а создать его некому — единственный
///   процесс занят ожиданием. Окно оставалось пустым (about:blank), страница SoundCloud зависала.
/// - `--js-flags=--lite-mode` выключает JIT, а с ним и WebAssembly; `--disable-gpu` даёт программную
///   отрисовку WebGL. Проверки «вы не робот» у SoundCloud и Google видят в этом признаки бота.
/// - `--disable-site-isolation-trials`: окна входа делили процесс со сторонними скриптами сайта.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,SpareRendererForSitePerProcess \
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

static QUITTING: AtomicBool = AtomicBool::new(false);
static PLAYING: AtomicBool = AtomicBool::new(false);
static HAS_TITLE: AtomicBool = AtomicBool::new(false);
/// Мини-плеер открыт пользователем вручную (из трея / «Показать в настройках») — не прятать автоматически.
static MANUAL_WIDGET: AtomicBool = AtomicBool::new(false);
static SETTINGS_OPENING: AtomicBool = AtomicBool::new(false);
static POPUP_ID: AtomicUsize = AtomicUsize::new(0);
static WIDGET_MOVE_GEN: AtomicU64 = AtomicU64::new(0);
pub static BLOCKED_COUNT: AtomicUsize = AtomicUsize::new(0);
static PLAYER: Mutex<Value> = Mutex::new(Value::Null);
static PAGE_TITLE: Mutex<String> = Mutex::new(String::new());
static LANG: Mutex<&'static str> = Mutex::new("en");
/// Когда главное окно последний раз потеряло фокус: клик по трею забирает фокус раньше, чем приходит событие клика.
static MAIN_BLUR: Mutex<Option<Instant>> = Mutex::new(None);
/// Последнее состояние плеера, попавшее в журнал: название и «играет».
static LOGGED_STATE: Mutex<(String, bool)> = Mutex::new((String::new(), false));
/// Мини-плеер должен быть на экране (мы его показали и сами не прятали).
static WIDGET_WANTED: AtomicBool = AtomicBool::new(false);
static WIDGET_HWND: AtomicIsize = AtomicIsize::new(0);
/// Последнее сообщение от страницы SoundCloud и последняя загрузка страницы (момент, закончилась ли).
static LAST_BEAT: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_LOAD: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
/// Страница не отвечает: нет сети, зависла или упала. Мини-плеер пишет «Нет соединения».
static OFFLINE: AtomicBool = AtomicBool::new(false);
/// Мы сами перезагрузили замолчавшую страницу и ждём ответа.
static RELOADED_BY_US: AtomicBool = AtomicBool::new(false);
/// Окно было развёрнуто на весь экран, а программа запущена в трей: развернуть при первом показе.
static PENDING_MAXIMIZE: AtomicBool = AtomicBool::new(false);
/// Положение и размер главного окна в обычном (не развёрнутом) виде, логические пиксели: x, y, ширина, высота.
static NORMAL_BOUNDS: Mutex<Option<[f64; 4]>> = Mutex::new(None);
static TOOLTIP: Mutex<String> = Mutex::new(String::new());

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
    #[cfg(windows)]
    return win32::user_locale();
    #[cfg(not(windows))]
    return std::env::var("LANG").unwrap_or_default();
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

fn init_log(app: &AppHandle) {
    let _ = START.set(Instant::now());
    let Ok(dir) = app.path().app_local_data_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("spike.log");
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
        "=== start, unix={epoch}, webview2={}, ua={:?}, args={:?}, block={}, memlow={}, log={}",
        tauri::webview_version().unwrap_or_default(),
        user_agent(),
        browser_args(),
        opt_in("SCD_BLOCK"),
        flag("SCD_MEMLOW"),
        path.display()
    ));
}

// ---------- Окна ----------

pub fn hwnd_of(w: &WebviewWindow) -> Option<isize> {
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

fn is_visible(app: &AppHandle, label: &str) -> bool {
    app.get_webview_window(label).and_then(|w| w.is_visible().ok()).unwrap_or(false)
}

/// По умолчанию — UA самого WebView2 (обычный Microsoft Edge). Подмена на Chrome ломала вход:
/// строка говорила «Chrome», а заголовки Sec-CH-UA и navigator.userAgentData — «Microsoft Edge WebView2».
/// Такое расхождение проверки Google и SoundCloud считают признаком бота.
/// SCD_UA=chrome — прежняя строка Chrome той же версии; SCD_UA=<строка> — своя строка.
fn user_agent() -> Option<String> {
    match std::env::var("SCD_UA") {
        Ok(v) if v == "chrome" => {
            let ver = tauri::webview_version().unwrap_or_default();
            let major = ver.split('.').next().filter(|m| !m.is_empty()).unwrap_or("130");
            Some(format!(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36"
            ))
        }
        Ok(v) if !v.is_empty() && v != "default" => Some(v),
        _ => None,
    }
}

fn open_external(app: &AppHandle, url: &Url) {
    // mailto: открывает почтовую программу; раньше такие ссылки молча терялись
    if url_policy::is_web(url) || url.scheme() == "mailto" {
        log(&format!("external: {url}"));
        let _ = app.opener().open_url(url.as_str(), None::<&str>);
    }
}

/// Переход внутри окна: SoundCloud и вход — внутри, остальное — в браузере по умолчанию.
fn allow_navigation(app: &AppHandle, url: &Url) -> bool {
    if url_policy::is_internal(url) || !url_policy::is_web(url) && url.scheme() != "mailto" {
        return true;
    }
    open_external(app, url);
    false
}

/// window.open: окно входа (Google / Apple / Facebook) создаём в том же окружении WebView2,
/// чтобы у него был window.opener и результат входа вернулся на страницу SoundCloud.
fn popup(app: &AppHandle, url: Url, features: NewWindowFeatures) -> NewWindowResponse<Wry> {
    if !url_policy::is_internal(&url) {
        open_external(app, &url);
        return NewWindowResponse::Deny;
    }
    let label = format!("popup-{}", POPUP_ID.fetch_add(1, Ordering::Relaxed));
    log(&format!("popup {label}: {url}"));
    let (a1, a2) = (app.clone(), app.clone());
    let mut b = WebviewWindowBuilder::new(app, &label, WebviewUrl::External("about:blank".parse().unwrap()))
        .title("SoundCloud")
        .inner_size(520.0, 720.0)
        .window_features(features)
        .on_navigation(move |u| {
            log(&format!("popup nav: {u}"));
            allow_navigation(&a1, u)
        })
        .on_new_window(move |u, f| popup(&a2, u, f))
        .on_document_title_changed(|w, t| {
            let _ = w.set_title(&t);
        });
    if let Some(ua) = user_agent() {
        b = b.user_agent(&ua);
    }
    match b.build() {
        Ok(window) => {
            let l = label.clone();
            window.on_window_event(move |e| {
                if let WindowEvent::Destroyed = e {
                    log(&format!("popup {l} closed"));
                }
            });
            #[cfg(windows)]
            webview_tuning::close_on_script(&window);
            NewWindowResponse::Create { window }
        }
        Err(e) => {
            log(&format!("popup {label} failed: {e}"));
            NewWindowResponse::Deny
        }
    }
}

// ---------- Положение и размер главного окна: window-state.json, как в Electron-версии ----------

fn window_state_path() -> PathBuf {
    data_dir_early().join("window-state.json")
}

/// Точка на каком-нибудь экране (монитор могли отключить).
fn on_screen(app: &AppHandle, x: f64, y: f64) -> bool {
    app.available_monitors().map(|ms| {
        ms.iter().any(|m| {
            let (wa, k) = (m.work_area(), m.scale_factor());
            let (l, t) = (wa.position.x as f64 / k, wa.position.y as f64 / k);
            let (w, h) = (wa.size.width as f64 / k, wa.size.height as f64 / k);
            x >= l - 200.0 && x < l + w - 60.0 && y >= t - 20.0 && y < t + h - 40.0
        })
    })
    .unwrap_or(false)
}

/// Запомнить обычные положение и размер (не развёрнутого и не свёрнутого окна).
fn remember_bounds(w: &WebviewWindow) {
    if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(true) || w.is_maximized().unwrap_or(true) {
        return;
    }
    let (Ok(pos), Ok(size), Ok(k)) = (w.outer_position(), w.inner_size(), w.scale_factor()) else { return };
    if let Ok(mut b) = NORMAL_BOUNDS.lock() {
        *b = Some([pos.x as f64 / k, pos.y as f64 / k, size.width as f64 / k, size.height as f64 / k]);
    }
}

fn save_window_state(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    remember_bounds(&w);
    let Some([x, y, width, height]) = NORMAL_BOUNDS.lock().ok().and_then(|b| *b) else { return };
    let maximized = w.is_maximized().unwrap_or(false) || PENDING_MAXIMIZE.load(Ordering::Relaxed);
    let state = json!({ "x": x.round(), "y": y.round(), "width": width.round(), "height": height.round(), "maximized": maximized });
    let _ = std::fs::write(window_state_path(), state.to_string());
}

fn create_main(app: &AppHandle, visible: bool) -> tauri::Result<WebviewWindow> {
    let (a1, a2) = (app.clone(), app.clone());
    let saved: Value = std::fs::read_to_string(window_state_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let width = saved["width"].as_f64().unwrap_or(1280.0).clamp(480.0, 8000.0);
    let height = saved["height"].as_f64().unwrap_or(820.0).clamp(400.0, 8000.0);
    let maximized = saved["maximized"].as_bool().unwrap_or(false);
    let mut b = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(HOME.parse().unwrap()))
        .title("SoundCloud")
        .inner_size(width, height)
        .min_inner_size(480.0, 400.0)
        .background_color(Color(0x12, 0x12, 0x12, 0xff))
        .visible(visible)
        // развёрнутое скрытое окно Windows показывает, поэтому при запуске в трей разворачиваем при первом показе
        .maximized(maximized && visible)
        // при запуске в трей скрытое окно не должно забирать фокус у программы пользователя
        .focused(visible)
        // Ctrl+колесо, Ctrl+= / Ctrl+- / Ctrl+0 — масштаб страницы, как в Electron-версии
        .zoom_hotkeys_enabled(true)
        .additional_browser_args(&browser_args())
        .initialization_script(INJECT)
        .on_navigation(move |u| allow_navigation(&a1, u))
        .on_new_window(move |u, f| popup(&a2, u, f))
        .on_page_load(|_w, p| {
            let finished = matches!(p.event(), PageLoadEvent::Finished);
            if finished {
                log(&format!("main loaded: {}", p.url()));
            }
            if let Ok(mut l) = LAST_LOAD.lock() {
                *l = Some((Instant::now(), finished));
            }
        });
    match (saved["x"].as_f64(), saved["y"].as_f64()) {
        (Some(x), Some(y)) if on_screen(app, x, y) => {
            b = b.position(x, y);
            if let Ok(mut nb) = NORMAL_BOUNDS.lock() {
                *nb = Some([x, y, width, height]);
            }
        }
        _ => b = b.center(),
    }
    PENDING_MAXIMIZE.store(maximized && !visible, Ordering::Relaxed);
    if let Some(ua) = user_agent() {
        b = b.user_agent(&ua);
    }
    if let Ok(mut l) = LAST_LOAD.lock() {
        *l = Some((Instant::now(), false));
    }
    let w = b.build()?;
    #[cfg(windows)]
    {
        if opt_in("SCD_BLOCK") {
            webview_tuning::install_blocker(&w);
        }
        if !visible && flag("SCD_MEMLOW") {
            webview_tuning::set_low_memory(&w, true);
        }
    }
    let a = app.clone();
    w.on_window_event(move |e| match e {
        WindowEvent::CloseRequested { api, .. } if !quitting() => {
            if store().bool("closeToTray") {
                api.prevent_close();
                hide_main(&a);
            } else {
                api.prevent_close();
                quit(&a);
            }
        }
        // свернули / развернули — показать или спрятать мини-плеер («Показывать, когда окно свёрнуто в панель задач»)
        WindowEvent::Resized(_) => {
            if let Some(w) = a.get_webview_window("main") {
                remember_bounds(&w);
            }
            update_widget_visibility(&a);
        }
        WindowEvent::Moved(_) => {
            if let Some(w) = a.get_webview_window("main") {
                remember_bounds(&w);
            }
        }
        WindowEvent::ThemeChanged(_) => apply_widget_config(&a),
        WindowEvent::Focused(false) => {
            if let Ok(mut b) = MAIN_BLUR.lock() {
                *b = Some(Instant::now());
            }
        }
        _ => {}
    });
    Ok(w)
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        if PENDING_MAXIMIZE.swap(false, Ordering::Relaxed) {
            let _ = w.maximize();
        }
        let _ = w.set_focus();
        #[cfg(windows)]
        if flag("SCD_MEMLOW") {
            webview_tuning::set_low_memory(&w, false);
        }
        log("main shown");
    }
    update_widget_visibility(app);
}

fn hide_main(app: &AppHandle) {
    save_window_state(app);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
        #[cfg(windows)]
        if flag("SCD_MEMLOW") {
            webview_tuning::set_low_memory(&w, true);
        }
        log("main hidden to tray");
    }
    update_widget_visibility(app);
}

/// Левый клик по значку в трее: спрятать окно, только если оно на виду и только что было активным.
/// Свёрнутое или закрытое другими окнами — показать.
fn toggle_main(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let visible = w.is_visible().unwrap_or(false);
    let minimized = w.is_minimized().unwrap_or(false);
    let just_blurred = MAIN_BLUR.lock().ok().and_then(|b| *b).is_some_and(|at| at.elapsed() < Duration::from_millis(400));
    let active = w.is_focused().unwrap_or(false) || just_blurred;
    if visible && !minimized && active { hide_main(app) } else { show_main(app) }
}

fn quit(app: &AppHandle) {
    if QUITTING.swap(true, Ordering::Relaxed) {
        return;
    }
    log("quit");
    save_window_state(app);
    store().flush(); // отложенная запись настроек могла не успеть
    let _ = app.global_shortcut().unregister_all();
    app.exit(0);
}

/// Выключение или выход из Windows (WM_ENDSESSION, главный поток): после этого процесс завершат.
pub fn session_end(app: &AppHandle) {
    QUITTING.store(true, Ordering::Relaxed);
    log("windows session end");
    save_window_state(app);
    store().flush();
}

/// Монитор отключили, сменили разрешение или масштаб: через полсекунды проверить, что мини-плеер на экране.
pub fn display_changed(app: &AppHandle) {
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        let a2 = a.clone();
        let _ = a.run_on_main_thread(move || ensure_widget_on_screen(&a2));
    });
}

/// После сна: обновить состояние плеера и проверить положение мини-плеера.
fn resumed(app: &AppHandle) {
    log("resume from sleep");
    player_cmd(app, "sync", Value::Null);
    ensure_widget_on_screen(app);
}

// ---------- Автозапуск: HKCU\...\Run, то же имя значения, что у Electron-версии ----------

#[cfg(windows)]
fn apply_autostart() {
    use winreg::{RegKey, enums::*};
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "com.github.soundcloud-desktop";
    const ELECTRON_NAME: &str = "electron.app.SoundCloud Desktop";
    if cfg!(debug_assertions) {
        return; // отладочная сборка не прописывает себя в автозапуск
    }
    let Ok(run) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN, KEY_READ | KEY_SET_VALUE) else { return };
    // автозапуск Electron-версии (её имя значения) указывает на удалённую программу
    if run.get_value::<String, _>(ELECTRON_NAME).is_ok() {
        log(&format!("old Electron autostart removed: {:?}", run.delete_value(ELECTRON_NAME)));
    }
    let current: Option<String> = run.get_value(NAME).ok();
    if store().bool("autostart") {
        let Ok(exe) = std::env::current_exe() else { return };
        let mut cmd = format!("\"{}\"", exe.display());
        if store().bool("autostartHidden") {
            cmd.push_str(" --hidden");
        }
        // путь обновляется, если программу перенесли или переустановили в другую папку
        if current.as_deref() != Some(cmd.as_str()) {
            log(&format!("autostart on: {cmd} -> {:?}", run.set_value(NAME, &cmd)));
        }
    } else if current.is_some() {
        log(&format!("autostart off: {:?}", run.delete_value(NAME)));
    }
}

#[cfg(not(windows))]
fn apply_autostart() {}

fn apply_hotkeys(app: &AppHandle) {
    hotkeys::apply(app, store().bool("hotkeysEnabled"), &store().get("hotkeys"));
}

/// Глобальная горячая клавиша нажата.
pub fn hotkey_action(app: &AppHandle, act: &str) {
    match act {
        "playPause" => player_cmd(app, "play", Value::Null),
        "next" => player_cmd(app, "next", Value::Null),
        "prev" => player_cmd(app, "prev", Value::Null),
        "volUp" => player_cmd(app, "volumeBy", json!(10)),
        "volDown" => player_cmd(app, "volumeBy", json!(-10)),
        "mute" => player_cmd(app, "mute", Value::Null),
        _ => {}
    }
}

// ---------- Одна копия программы ----------

/// %APPDATA%\SoundCloud Desktop — тот же каталог, что у настроек. Нужен до запуска Tauri, поэтому из окружения.
fn data_dir_early() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("SoundCloud Desktop")
}

/// Файл-просьба «покажи окно» от второй копии программы.
fn show_request_path() -> PathBuf {
    data_dir_early().join("show.request")
}

/// Файл-просьба «закройся» от установщика и деинсталлятора (или от запуска с --quit).
fn quit_request_path() -> PathBuf {
    data_dir_early().join("quit.request")
}

static INSTANCE_LOCK: OnceLock<File> = OnceLock::new();

/// true — это единственная копия. Замок — файл, открытый без совместного доступа:
/// Windows сама отпускает его, когда процесс завершается, даже аварийно.
fn single_instance(start_hidden: bool, quit: bool) -> bool {
    let dir = data_dir_early();
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        match OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(dir.join("instance.lock")) {
            Ok(f) => {
                if quit {
                    return false; // --quit, а закрывать нечего
                }
                let _ = INSTANCE_LOCK.set(f);
                // старые просьбы от прошлого запуска
                let _ = std::fs::remove_file(show_request_path());
                let _ = std::fs::remove_file(quit_request_path());
            }
            // 32 = ERROR_SHARING_VIOLATION: файл держит уже работающая копия
            Err(e) if e.raw_os_error() == Some(32) => {
                if quit {
                    let _ = std::fs::write(quit_request_path(), b"quit");
                } else if !start_hidden {
                    let _ = std::fs::write(show_request_path(), b"show");
                }
                return false;
            }
            Err(_) => {} // не смогли создать замок — работаем без него
        }
    }
    #[cfg(not(windows))]
    let _ = (start_hidden, quit);
    true
}

/// Фоновый сторож, раз в 300 мс:
/// - просьбы от второй копии программы (показать окно) и от установщика (закрыться);
/// - Win+D кладёт рабочий стол поверх обычных окон. Пока рабочий стол на переднем плане, мини-плеер
///   поднимается поверх, даже если «Поверх всех окон» выключено, а потом возвращается в обычный режим.
///   Если Windows всё же свернула или спрятала плеер — возвращаем его, не забирая фокус;
/// - сон: пауза между проверками дольше 3 секунд значит, что компьютер спал;
/// - страница SoundCloud замолчала (нет сети, зависла) — перезагружаем (page_watch).
fn start_watchdog(app: AppHandle) {
    std::thread::spawn(move || {
        let (show_req, quit_req) = (show_request_path(), quit_request_path());
        let mut last_tick = Instant::now();
        let mut ticks: u64 = 0;
        #[cfg(windows)]
        let (mut was_desktop, mut temp_top) = (false, false);
        // плеер уже возвращали на прошлой проверке: серия попыток пишется в журнал один раз
        #[cfg(windows)]
        let mut restoring = false;
        while !quitting() {
            std::thread::sleep(Duration::from_millis(300));
            ticks += 1;
            if last_tick.elapsed() > Duration::from_secs(3) {
                // проснулись: страница ещё не успела ничего прислать, это не обрыв
                if let Ok(mut b) = LAST_BEAT.lock() {
                    *b = Some(Instant::now());
                }
                let a = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    let a2 = a.clone();
                    let _ = a.run_on_main_thread(move || resumed(&a2));
                });
            }
            last_tick = Instant::now();
            if quit_req.exists() {
                let _ = std::fs::remove_file(&quit_req);
                log("asked to quit (installer)");
                let a = app.clone();
                let _ = app.run_on_main_thread(move || quit(&a));
                continue;
            }
            if show_req.exists() {
                let _ = std::fs::remove_file(&show_req);
                log("second instance asked to show the window");
                let a = app.clone();
                let _ = app.run_on_main_thread(move || show_main(&a));
            }
            if ticks % 3 == 0 {
                page_watch(&app);
            }
            #[cfg(windows)]
            {
                let class = win32::foreground().1;
                let desktop = class == "WorkerW" || class == "Progman";
                let h = WIDGET_HWND.load(Ordering::Relaxed);
                let lost = h != 0 && WIDGET_WANTED.load(Ordering::Relaxed) && win32::needs_restore(h, desktop);
                if lost && !restoring {
                    log(&format!("widget restored (desktop={desktop})"));
                }
                restoring = lost;
                if lost {
                    let _ = app.run_on_main_thread(move || {
                        let on_top = store().bool("widgetOnTop") || desktop;
                        win32::show_no_activate(h, on_top);
                    });
                }
                if desktop == was_desktop {
                    continue;
                }
                was_desktop = desktop;
                if !desktop && !temp_top {
                    continue; // ушли с рабочего стола, а плеер и так был поверх всех окон
                }
                temp_top = desktop && !store().bool("widgetOnTop");
                if h == 0 || !WIDGET_WANTED.load(Ordering::Relaxed) {
                    continue;
                }
                let _ = app.run_on_main_thread(move || {
                    if desktop {
                        win32::raise_topmost(h);
                    } else if !store().bool("widgetOnTop") {
                        win32::drop_topmost(h);
                    }
                });
            }
        }
    });
}

/// Страница SoundCloud шлёт состояние плеера не реже раза в 5 секунд. Тишина значит, что страница
/// не загрузилась (нет сети), зависла или упал её процесс: мини-плеер пишет «Нет соединения»,
/// а страница перезагружается — сразу и потом снова, пока не ответит. Если и перезагрузка
/// не закончилась за 90 секунд, процесс страницы завис намертво: пересоздаём главное окно.
fn page_watch(app: &AppHandle) {
    let beat = LAST_BEAT.lock().ok().and_then(|b| *b);
    let Some((load_at, loaded)) = LAST_LOAD.lock().ok().and_then(|l| *l) else { return };
    let dead = match beat.filter(|b| *b >= load_at) {
        Some(b) => b.elapsed() > Duration::from_secs(30),             // отвечала и замолчала
        None if loaded => load_at.elapsed() > Duration::from_secs(15), // загрузилась, но не ответила ни разу
        None => load_at.elapsed() > Duration::from_secs(90),           // грузится слишком долго
    };
    if !dead {
        return;
    }
    let Some(w) = app.get_webview_window("main") else { return };
    if let Ok(mut l) = LAST_LOAD.lock() {
        *l = Some((Instant::now(), false));
    }
    let url = w.url().ok();
    // в главном окне открыт вход через Google / Apple / Facebook — это не наша страница, не мешаем
    if url.as_ref().is_some_and(|u| url_policy::is_web(u) && !url_policy::is_soundcloud(u)) {
        return;
    }
    if !OFFLINE.swap(true, Ordering::Relaxed) {
        let mut s = PLAYER.lock().map(|p| p.clone()).unwrap_or_default();
        if !s.is_object() {
            s = json!({});
        }
        s["offline"] = json!(true);
        s["playing"] = json!(false);
        let _ = app.emit_to("widget", "state", &s);
        discord::update(&s);
        if PLAYING.swap(false, Ordering::Relaxed) {
            #[cfg(windows)]
            let _ = app.run_on_main_thread(|| win32::thumbar_set_playing(false));
        }
    }
    if !loaded && RELOADED_BY_US.load(Ordering::Relaxed) {
        let a = app.clone();
        let _ = app.run_on_main_thread(move || recreate_main(&a));
        return;
    }
    let target = url.filter(url_policy::is_soundcloud).unwrap_or_else(|| HOME.parse().unwrap());
    log(&format!("page is silent (offline or hung), reloading {target}"));
    RELOADED_BY_US.store(true, Ordering::Relaxed);
    let _ = w.navigate(target);
}

/// Пересоздать главное окно с новым процессом страницы; видимость, размер и положение сохраняются.
fn recreate_main(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let visible = w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false);
    log(&format!("page is hung, recreating the main window (visible={visible})"));
    save_window_state(app);
    RELOADED_BY_US.store(false, Ordering::Relaxed);
    let _ = w.destroy();
    let a = app.clone();
    // WebView2: окно, созданное прямо в главном потоке из обработчика, подвешивает цикл сообщений (см. open_settings)
    std::thread::spawn(move || {
        for _ in 0..50 {
            if a.get_webview_window("main").is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        PLAYING.store(false, Ordering::Relaxed);
        if let Ok(mut t) = PAGE_TITLE.lock() {
            t.clear();
        }
        match create_main(&a, visible) {
            Ok(_) => {
                #[cfg(windows)]
                {
                    let a2 = a.clone();
                    let _ = a.run_on_main_thread(move || {
                        if let Some(h) = a2.get_webview_window("main").and_then(|w| hwnd_of(&w)) {
                            win32::install_thumbar(h, a2.clone(), thumbar_labels());
                        }
                    });
                }
                log("main window recreated");
            }
            Err(e) => log(&format!("main window recreate failed: {e}")),
        }
    });
}

// ---------- Мини-плеер ----------

/// Логический размер окна: карточка + 4px прозрачного поля с каждой стороны, с учётом масштаба.
fn widget_size() -> (f64, f64) {
    let (w, h) = if store().str("widgetSize") == "compact" { (320.0, 72.0) } else { (384.0, 116.0) };
    // границы на случай испорченного settings.json: окно нулевого размера не создаётся
    let k = (store().num("widgetScale", 100.0) / 100.0).clamp(0.5, 2.0);
    ((w * k).round(), (h * k).round())
}

fn default_widget_pos(app: &AppHandle) -> LogicalPosition<f64> {
    let (w, h) = widget_size();
    match app.primary_monitor() {
        Ok(Some(m)) => {
            let (wa, k) = (m.work_area(), m.scale_factor());
            LogicalPosition::new(
                (wa.position.x as f64 + wa.size.width as f64) / k - w - 12.0,
                (wa.position.y as f64 + wa.size.height as f64) / k - h - 12.0,
            )
        }
        _ => LogicalPosition::new(100.0, 100.0),
    }
}

/// Сохранённая позиция ещё на каком-нибудь экране (монитор могли отключить)?
fn saved_widget_pos(app: &AppHandle) -> Option<LogicalPosition<f64>> {
    let p = store().get("widgetPos");
    let (x, y) = (p["x"].as_f64()?, p["y"].as_f64()?);
    on_screen(app, x, y).then(|| LogicalPosition::new(x, y))
}

/// Мини-плеер вылез за край (отключили монитор, сменили разрешение или масштаб) — вернуть внутрь.
fn ensure_widget_on_screen(app: &AppHandle) {
    let Some(w) = app.get_webview_window("widget") else { return };
    let (Ok(pos), Ok(size), Ok(Some(mon))) = (w.outer_position(), w.outer_size(), w.current_monitor()) else { return };
    let (wa, k) = (mon.work_area(), mon.scale_factor());
    let m = (8.0 * k).round() as i32;
    let (l, t) = (wa.position.x, wa.position.y);
    let (r, b) = (l + wa.size.width as i32, t + wa.size.height as i32);
    let x = pos.x.min(r - size.width as i32 - m).max(l + m);
    let y = pos.y.min(b - size.height as i32 - m).max(t + m);
    if (x, y) != (pos.x, pos.y) {
        let _ = w.set_position(PhysicalPosition::new(x, y));
        store().set("widgetPos", json!({ "x": (x as f64 / k).round() as i64, "y": (y as f64 / k).round() as i64 }));
        log(&format!("widget moved back on screen: {},{} -> {x},{y}", pos.x, pos.y));
    }
}

fn widget_theme(app: &AppHandle) -> String {
    match store().str("widgetTheme").as_str() {
        "auto" => {
            let dark = app.get_webview_window("main").and_then(|w| w.theme().ok()).map(|t| t == Theme::Dark).unwrap_or(true);
            if dark { "dark" } else { "light" }.into()
        }
        other => other.to_string(),
    }
}

fn widget_config(app: &AppHandle) -> Value {
    let s = store();
    json!({
        "lang": lang(), "strings": dict()[lang()],
        "size": s.str("widgetSize"), "theme": widget_theme(app), "accent": s.str("widgetAccent"),
        "opacity": s.get("widgetOpacity"), "scale": s.get("widgetScale"),
        "showVolume": s.bool("widgetShowVolume"), "showExtra": s.bool("widgetShowExtra"), "lock": s.bool("widgetLock"),
        "dim": if s.bool("widgetDimIdle") { s.num("widgetDimLevel", 60.0) } else { 0.0 },
    })
}

fn create_widget(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let (w, h) = widget_size();
    let pos = saved_widget_pos(app).unwrap_or_else(|| default_widget_pos(app));
    let on_top = store().bool("widgetOnTop");
    let win = WebviewWindowBuilder::new(app, "widget", WebviewUrl::App("widget.html".into()))
        .title("SoundCloud mini player")
        .inner_size(w, h)
        .position(pos.x, pos.y)
        .decorations(false)
        .transparent(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(on_top)
        .focusable(false)
        // без этого wry при создании вызывает MoveFocus и окно забирает фокус, несмотря на focusable(false)
        .focused(false)
        .shadow(false)
        .visible(false)
        .additional_browser_args(&browser_args())
        .build()?;
    let a = app.clone();
    win.on_window_event(move |e| match e {
        WindowEvent::CloseRequested { api, .. } if !quitting() => {
            api.prevent_close();
            MANUAL_WIDGET.store(false, Ordering::Relaxed);
            hide_widget(&a);
        }
        WindowEvent::Moved(_) => schedule_widget_pos_save(&a),
        _ => {}
    });
    #[cfg(windows)]
    if let Some(h) = hwnd_of(&win) {
        win32::make_tool_window(h, on_top);
        WIDGET_HWND.store(h, Ordering::Relaxed);
    }
    Ok(win)
}

/// Перетаскивание закончилось (250 мс без движения): прилипание к краям и запись позиции.
fn schedule_widget_pos_save(app: &AppHandle) {
    let generation = WIDGET_MOVE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        if WIDGET_MOVE_GEN.load(Ordering::SeqCst) != generation {
            return;
        }
        let a2 = a.clone();
        let _ = a.run_on_main_thread(move || {
            let Some(w) = a2.get_webview_window("widget") else { return };
            let (Ok(pos), Ok(size), Ok(Some(mon))) = (w.outer_position(), w.outer_size(), w.current_monitor()) else { return };
            let (wa, k) = (mon.work_area(), mon.scale_factor());
            let (mut x, mut y) = (pos.x as f64, pos.y as f64);
            if store().bool("widgetSnap") {
                let (s, m) = (24.0 * k, 8.0 * k);
                let (l, t) = (wa.position.x as f64, wa.position.y as f64);
                let (r, b) = (l + wa.size.width as f64, t + wa.size.height as f64);
                let (ww, wh) = (size.width as f64, size.height as f64);
                if (x - l).abs() < s {
                    x = l + m;
                }
                if (r - (x + ww)).abs() < s {
                    x = r - ww - m;
                }
                if (y - t).abs() < s {
                    y = t + m;
                }
                if (b - (y + wh)).abs() < s {
                    y = b - wh - m;
                }
                if x as i32 != pos.x || y as i32 != pos.y {
                    let _ = w.set_position(PhysicalPosition::new(x as i32, y as i32));
                }
            }
            store().set("widgetPos", json!({ "x": (x / k).round() as i64, "y": (y / k).round() as i64 }));
        });
    });
}

fn reset_widget_pos(app: &AppHandle) {
    store().set("widgetPos", Value::Null);
    if let Some(w) = app.get_webview_window("widget") {
        let _ = w.set_position(default_widget_pos(app));
    }
}

/// Нужен ли мини-плеер сейчас (как wantWidget в Electron-версии).
fn want_widget(app: &AppHandle) -> bool {
    if MANUAL_WIDGET.load(Ordering::Relaxed) {
        return true;
    }
    let Some(main) = app.get_webview_window("main") else { return false };
    let visible = main.is_visible().unwrap_or(false);
    let minimized = visible && main.is_minimized().unwrap_or(false);
    let s = store();
    let want = (!visible && s.bool("widgetOnTray")) || (minimized && s.bool("widgetOnMinimize"));
    want && !(s.bool("widgetHideIdle") && !HAS_TITLE.load(Ordering::Relaxed))
}

fn update_widget_visibility(app: &AppHandle) {
    let want = want_widget(app);
    if want && !is_visible(app, "widget") {
        show_widget(app);
    } else if !want && is_visible(app, "widget") {
        hide_widget(app);
    }
}

fn show_widget(app: &AppHandle) {
    let w = match app.get_webview_window("widget") {
        Some(w) => w,
        None => match create_widget(app) {
            Ok(w) => w,
            Err(e) => return log(&format!("widget create failed: {e}")),
        },
    };
    WIDGET_WANTED.store(true, Ordering::Relaxed);
    let on_top = store().bool("widgetOnTop");
    #[cfg(windows)]
    if let Some(h) = hwnd_of(&w) {
        win32::make_tool_window(h, on_top);
        win32::show_no_activate(h, on_top);
    }
    #[cfg(not(windows))]
    let _ = w.show();
    let _ = app.emit_to("widget", "config", widget_config(app));
    // пока страница SoundCloud ничего не сообщила, состояния нет: пустое не шлём
    if let Some(mut state) = PLAYER.lock().ok().map(|p| p.clone()).filter(|p| !p.is_null()) {
        if OFFLINE.load(Ordering::Relaxed) {
            state["offline"] = json!(true);
            state["playing"] = json!(false);
        }
        let _ = app.emit_to("widget", "state", state);
    }
    log("widget shown");
}

fn hide_widget(app: &AppHandle) {
    WIDGET_WANTED.store(false, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window("widget") {
        let _ = w.hide();
    }
}

/// Настройки мини-плеера поменялись: размер, «поверх всех окон», внешний вид.
fn apply_widget_config(app: &AppHandle) {
    let Some(w) = app.get_webview_window("widget") else { return };
    let (width, height) = widget_size();
    // при смене размера держаться за ближайший к краю экрана угол (мини-плеер обычно у правого нижнего)
    if let (Ok(pos), Ok(old), Ok(Some(mon))) = (w.outer_position(), w.outer_size(), w.current_monitor()) {
        let k = mon.scale_factor();
        let (nw, nh) = ((width * k).round() as i32, (height * k).round() as i32);
        let (ow, oh) = (old.width as i32, old.height as i32);
        if (nw, nh) != (ow, oh) {
            let wa = mon.work_area();
            let (cx, cy) = (pos.x + ow / 2, pos.y + oh / 2);
            let right = cx > wa.position.x + wa.size.width as i32 / 2;
            let bottom = cy > wa.position.y + wa.size.height as i32 / 2;
            let x = if right { pos.x + ow - nw } else { pos.x };
            let y = if bottom { pos.y + oh - nh } else { pos.y };
            let _ = w.set_position(PhysicalPosition::new(x, y));
        }
    }
    let _ = w.set_size(LogicalSize::new(width, height));
    let on_top = store().bool("widgetOnTop");
    let _ = w.set_always_on_top(on_top);
    #[cfg(windows)]
    if let Some(h) = hwnd_of(&w) {
        win32::make_tool_window(h, on_top);
    }
    let _ = app.emit_to("widget", "config", widget_config(app));
}

// ---------- Своё меню ----------

fn menu_theme(app: &AppHandle) -> (String, String) {
    (widget_theme(app), store().str("widgetAccent"))
}

fn widget_menu_items() -> Vec<Item> {
    let s = store();
    let compact = s.str("widgetSize") == "compact";
    vec![
        Item::Action(t("open"), Act::Open),
        Item::Action(t("settings"), Act::Settings),
        Item::Separator,
        Item::Check(t("widgetOnTop"), s.bool("widgetOnTop"), Act::ToggleOnTop),
        Item::Check(t("widgetLock"), s.bool("widgetLock"), Act::ToggleLock),
        Item::Action(if compact { t("sizeNormal") } else { t("sizeCompact") }, Act::ToggleSize),
        Item::Separator,
        Item::Action(t("hideWidget"), Act::HideWidget),
    ]
}

fn tray_menu_items(app: &AppHandle) -> Vec<Item> {
    let player = PLAYER.lock().map(|p| p.clone()).unwrap_or_default();
    let title = player["title"].as_str().unwrap_or("");
    let artist = player["artist"].as_str().unwrap_or("");
    let mut items = Vec::new();
    if !title.is_empty() {
        items.push(Item::Header(if artist.is_empty() { title.to_string() } else { format!("{title} — {artist}") }));
        items.push(Item::Separator);
    }
    let playing = PLAYING.load(Ordering::Relaxed);
    items.extend([
        Item::Action(if playing { t("pause") } else { t("play") }, Act::PlayPause),
        Item::Action(t("next"), Act::Next),
        Item::Action(t("prev"), Act::Prev),
        Item::Separator,
        Item::Action(t("open"), Act::Open),
        if is_visible(app, "widget") { Item::Action(t("hideWidget"), Act::HideWidget) } else { Item::Action(t("showWidget"), Act::ShowWidget) },
        Item::Action(t("settings"), Act::Settings),
        Item::Action(t("resetWidgetPos"), Act::ResetWidgetPos),
        Item::Separator,
        Item::Action(t("quit"), Act::Quit),
    ]);
    items
}

fn show_menu(app: &AppHandle, items: Vec<Item>) {
    let (theme, accent) = menu_theme(app);
    menu::show(app, items, &theme, &accent);
}

/// Выбран пункт меню (вызывается в главном потоке).
pub fn menu_action(app: &AppHandle, act: Act) {
    match act {
        Act::Open => show_main(app),
        Act::Settings => open_settings(app),
        Act::ToggleOnTop => set_setting(app, "widgetOnTop", json!(!store().bool("widgetOnTop"))),
        Act::ToggleLock => set_setting(app, "widgetLock", json!(!store().bool("widgetLock"))),
        Act::ToggleSize => {
            let next = if store().str("widgetSize") == "compact" { "normal" } else { "compact" };
            set_setting(app, "widgetSize", json!(next));
        }
        Act::HideWidget => {
            MANUAL_WIDGET.store(false, Ordering::Relaxed);
            hide_widget(app);
        }
        Act::ShowWidget => {
            MANUAL_WIDGET.store(true, Ordering::Relaxed);
            show_widget(app);
        }
        Act::PlayPause => player_cmd(app, "play", Value::Null),
        Act::Next => player_cmd(app, "next", Value::Null),
        Act::Prev => player_cmd(app, "prev", Value::Null),
        Act::ResetWidgetPos => reset_widget_pos(app),
        Act::Quit => quit(app),
    }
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

// ---------- Настройки ----------

fn open_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    if SETTINGS_OPENING.swap(true, Ordering::SeqCst) {
        return; // двойной клик по пункту меню
    }
    // страница настроек следует теме системы (prefers-color-scheme), фон окна тоже
    let dark = app.get_webview_window("main").and_then(|w| w.theme().ok()).map(|t| t == Theme::Dark).unwrap_or(true);
    let bg = if dark { Color(0x14, 0x14, 0x15, 0xff) } else { Color(0xfa, 0xfa, 0xfa, 0xff) };
    let a = app.clone();
    // WebView2 на Windows: окно, созданное прямо в главном потоке из обработчика команды или меню,
    // остаётся пустым и подвешивает цикл сообщений. Из другого потока Tauri сам передаёт создание в главный.
    std::thread::spawn(move || {
        match WebviewWindowBuilder::new(&a, "settings", WebviewUrl::App("settings.html".into()))
            .title(t("settingsTitle"))
            .inner_size(520.0, 720.0)
            .min_inner_size(420.0, 400.0)
            .center()
            .background_color(bg)
            .additional_browser_args(&browser_args())
            .build()
        {
            Ok(w) => {
                // окно могли закрыть во время записи сочетания, когда глобальные клавиши сняты
                let a2 = a.clone();
                w.on_window_event(move |e| {
                    if let WindowEvent::Destroyed = e
                        && !quitting()
                    {
                        apply_hotkeys(&a2);
                    }
                });
                let _ = w.set_focus();
                #[cfg(windows)]
                if let Some(h) = hwnd_of(&w) {
                    win32::force_foreground(h);
                }
                log("settings opened");
            }
            Err(e) => log(&format!("settings window failed: {e}")),
        }
        SETTINGS_OPENING.store(false, Ordering::SeqCst);
    });
}

fn settings_payload() -> Value {
    json!({
        "settings": store().all(),
        "lang": lang(),
        "strings": dict()[lang()],
        "version": env!("CARGO_PKG_VERSION"),
        "hotkeyFailed": hotkeys::failed(),
        // всё, что умеет Electron-версия, есть и здесь; список оставлен для совместимости страницы настроек
        "unsupported": [],
    })
}

fn set_setting(app: &AppHandle, key: &str, value: Value) {
    if !store().set(key, value) {
        return;
    }
    log(&format!("setting {key} = {}", store().get(key)));
    if key == "language" {
        update_lang();
        if let Some(w) = app.get_webview_window("settings") {
            let _ = w.set_title(&t("settingsTitle"));
        }
        #[cfg(windows)]
        {
            let labels = thumbar_labels();
            let _ = app.run_on_main_thread(move || win32::thumbar_set_labels(labels));
        }
        discord::set_label(t("discordButton"));
    }
    match key {
        "discord" => discord::set_enabled(store().bool("discord")),
        "autostart" | "autostartHidden" => apply_autostart(),
        "hotkeys" | "hotkeysEnabled" => apply_hotkeys(app),
        _ => {}
    }
    if key.starts_with("widget") || key == "language" {
        apply_widget_config(app);
        update_widget_visibility(app);
    }
    let _ = app.emit_to("settings", "settings", settings_payload());
}

#[tauri::command]
fn settings_get() -> Value {
    settings_payload()
}

#[tauri::command]
fn settings_set(app: AppHandle, key: String, value: Value) {
    set_setting(&app, &key, value);
}

#[tauri::command]
fn settings_action(app: AppHandle, action: String) {
    log(&format!("settings action: {action}"));
    match action.as_str() {
        "previewWidget" => {
            MANUAL_WIDGET.store(true, Ordering::Relaxed);
            show_widget(&app);
        }
        "resetWidgetPos" => reset_widget_pos(&app),
        "resetHotkeys" => set_setting(&app, "hotkeys", settings::default_hotkeys()),
        // пока в настройках записывают сочетание, глобальные клавиши сняты, иначе нажатие сработает как команда
        "hotkeysPause" => hotkeys::pause(&app),
        "hotkeysResume" => {
            apply_hotkeys(&app);
            let _ = app.emit_to("settings", "settings", settings_payload());
        }
        "openRepo" => {
            let _ = app.opener().open_url(REPO, None::<&str>);
        }
        _ => {}
    }
}

// ---------- Плеер ----------

/// Команда странице SoundCloud: window.__scd.cmd(name, arg) из inject/player.js.
pub fn player_cmd(app: &AppHandle, name: &str, arg: Value) {
    if let Some(w) = app.get_webview_window("main") {
        let js = format!("window.__scd&&window.__scd.cmd({},{})", json!(name), arg);
        if let Err(e) = w.eval(&js) {
            log(&format!("eval failed: {e}"));
        }
    }
}

/// Состояние плеера от страницы (push-модель).
#[tauri::command]
fn player_event(app: AppHandle, state: Value) {
    let playing = state["playing"].as_bool().unwrap_or(false);
    let title = state["title"].as_str().unwrap_or("");
    let artist = state["artist"].as_str().unwrap_or("");
    let d = &state["diag"];
    if let Ok(mut b) = LAST_BEAT.lock() {
        *b = Some(Instant::now());
    }
    RELOADED_BY_US.store(false, Ordering::Relaxed);
    if OFFLINE.swap(false, Ordering::Relaxed) {
        log("page is responding again");
    }
    // в журнал — смена трека или паузы и отметка раз в минуту, а не каждая секунда
    let changed = LOGGED_STATE
        .lock()
        .map(|mut last| {
            let changed = last.0 != title || last.1 != playing;
            if changed {
                *last = (title.to_string(), playing);
            }
            changed
        })
        .unwrap_or(false);
    if changed || d["beat"].as_u64().unwrap_or(0) % 60 == 0 {
        log(&format!(
            "state beat={} gap={}ms hidden={} mainVisible={} playing={playing} pos={:.0}/{:.0} vol={} blocked={} \"{title}\"",
            d["beat"],
            d["maxGap"],
            d["hidden"],
            is_visible(&app, "main"),
            state["pos"].as_f64().unwrap_or(0.0),
            state["dur"].as_f64().unwrap_or(0.0),
            state["volume"],
            BLOCKED_COUNT.load(Ordering::Relaxed)
        ));
    }

    // заголовок окна без «▶»
    let page_title = state["pageTitle"].as_str().unwrap_or("").trim_start_matches('▶').trim().to_string();
    if let Ok(mut t) = PAGE_TITLE.lock()
        && *t != page_title
    {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.set_title(if page_title.is_empty() { "SoundCloud" } else { &page_title });
        }
        *t = page_title;
    }

    let tip = if title.is_empty() { "SoundCloud".to_string() } else if artist.is_empty() { title.to_string() } else { format!("{title} — {artist}") };
    let tip: String = tip.chars().take(127).collect();
    if let Ok(mut cur) = TOOLTIP.lock()
        && *cur != tip
        && let Some(tray) = app.tray_by_id("main")
    {
        let _ = tray.set_tooltip(Some(&tip));
        *cur = tip;
    }

    if PLAYING.swap(playing, Ordering::Relaxed) != playing {
        #[cfg(windows)]
        let _ = app.run_on_main_thread(move || win32::thumbar_set_playing(playing));
    }
    // «Прятать, когда ничего не играет»
    if HAS_TITLE.swap(!title.is_empty(), Ordering::Relaxed) != !title.is_empty() {
        update_widget_visibility(&app);
    }

    let _ = app.emit_to("widget", "state", &state);
    discord::update(&state);
    if let Ok(mut p) = PLAYER.lock() {
        *p = state;
    }
}

/// Сигналы страницы: показать окно (окно входа после play / like), Ctrl+, и Ctrl+Q.
#[tauri::command]
fn page_signal(app: AppHandle, kind: String) {
    log(&format!("page signal: {kind}"));
    match kind.as_str() {
        "show" => show_main(&app),
        "settings" => open_settings(&app),
        "quit" => quit(&app),
        _ => {}
    }
}

/// Команды мини-плеера (то же, что ipcMain.on('widget') в Electron-версии).
/// На "ready" возвращает настройки мини-плеера прямо в ответе: событие, отправленное сразу после
/// загрузки страницы, могло потеряться, и спрятанный плеер оставался без настроек.
#[tauri::command]
fn widget_cmd(app: AppHandle, cmd: String, arg: Value) -> Value {
    #[cfg(windows)]
    {
        // проверка п.4: при клике по мини-плееру на переднем плане должно остаться прежнее окно
        let (fg, class) = win32::foreground();
        let widget = app.get_webview_window("widget").and_then(|w| hwnd_of(&w));
        log(&format!("widget cmd={cmd} arg={arg} foreground={class} stolen={}", Some(fg) == widget));
    }
    match cmd.as_str() {
        "play" | "next" | "prev" | "like" | "shuffle" | "repeat" | "mute" | "volume" | "seek" => player_cmd(&app, &cmd, arg),
        "open" => show_main(&app),
        "close" => {
            MANUAL_WIDGET.store(false, Ordering::Relaxed);
            hide_widget(&app);
        }
        "menu" => show_menu(&app, widget_menu_items()),
        "ready" => {
            player_cmd(&app, "sync", Value::Null);
            return widget_config(&app);
        }
        _ => {}
    }
    Value::Null
}

/// Подписи кнопок на превью в панели задач: назад, играть, пауза, вперёд.
#[cfg(windows)]
fn thumbar_labels() -> [String; 4] {
    [t("prev"), t("play"), t("pause"), t("next")]
}

fn main() {
    let start_hidden = std::env::args().any(|a| a == "--hidden");
    let quit_running = std::env::args().any(|a| a == "--quit");
    // вторая копия не запускается: просит уже работающую показать окно (или закрыться, --quit) и выходит
    if !single_instance(start_hidden, quit_running) {
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(hotkeys::plugin())
        .invoke_handler(tauri::generate_handler![
            player_event,
            page_signal,
            widget_cmd,
            menu_cmd,
            settings_get,
            settings_set,
            settings_action
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            init_log(&handle);
            // тот же каталог, что у Electron-версии: %APPDATA%\SoundCloud Desktop
            let data_dir = app.path().data_dir()?.join("SoundCloud Desktop");
            settings::init(data_dir.clone());
            update_lang();
            log(&format!("settings: {}, lang={}", data_dir.join("settings.json").display(), lang()));

            let main = create_main(&handle, !start_hidden)?;
            #[cfg(windows)]
            if let Some(h) = hwnd_of(&main) {
                win32::install_thumbar(h, handle.clone(), thumbar_labels());
            }
            create_widget(&handle)?;
            menu::create(&handle, &browser_args())?;
            update_widget_visibility(&handle);
            apply_hotkeys(&handle);
            apply_autostart();
            discord::start(store().bool("discord"), t("discordButton"));
            start_watchdog(handle.clone());

            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("icon"))
                .tooltip("SoundCloud")
                .on_tray_icon_event(|tray, e| {
                    let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, .. } = e else { return };
                    let app = tray.app_handle();
                    match button {
                        MouseButton::Left => toggle_main(app),
                        MouseButton::Right => show_menu(app, tray_menu_items(app)),
                        _ => {}
                    }
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
