//! Своё контекстное меню (ui/menu.html): у мини-плеера и у значка в трее.
//! Системное меню Windows не стилизуется, поэтому, как и в Electron-версии, это отдельное прозрачное окно.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::log;

#[derive(Clone, Copy, Debug)]
pub enum Act {
    Open,
    Settings,
    ToggleOnTop,
    ToggleLock,
    ToggleSize,
    HideWidget,
    ShowWidget,
    PlayPause,
    Next,
    Prev,
    ResetWidgetPos,
    Update,
    Quit,
}

pub enum Item {
    Action(String, Act),
    Check(String, bool, Act),
    Header(String),
    Separator,
}

const LABEL: &str = "menu";

static ACTIONS: Mutex<Vec<Option<Act>>> = Mutex::new(Vec::new());
static PAYLOAD: Mutex<Option<Value>> = Mutex::new(None);
static ANCHOR: Mutex<Option<PhysicalPosition<f64>>> = Mutex::new(None);
static SHOWN_AT: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_SIZE: Mutex<(f64, f64)> = Mutex::new((252.0, 300.0));
static OPEN: AtomicBool = AtomicBool::new(false);
static SIZED: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Окно меню создаётся заранее и прячется: первое открытие без задержки на загрузку страницы.
pub fn create(app: &AppHandle, browser_args: &str) -> tauri::Result<WebviewWindow> {
    let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("menu.html".into()))
        .title("SoundCloud menu")
        .inner_size(260.0, 300.0)
        .decorations(false)
        .transparent(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .shadow(false)
        .visible(false)
        .focused(false) // не забирать фокус при запуске программы
        .additional_browser_args(browser_args)
        .build()?;
    let a = app.clone();
    w.on_window_event(move |e| match e {
        // После клика по трею фокус ещё мгновение уходит на панель задач: первую потерю фокуса игнорируем
        WindowEvent::Focused(false) if shown_for() > Duration::from_millis(400) => close(&a),
        WindowEvent::CloseRequested { api, .. } if !crate::quitting() => {
            api.prevent_close();
            close(&a);
        }
        _ => {}
    });
    Ok(w)
}

fn shown_for() -> Duration {
    SHOWN_AT.lock().ok().and_then(|s| s.map(|t| t.elapsed())).unwrap_or(Duration::ZERO)
}

pub fn show(app: &AppHandle, items: Vec<Item>, theme: &str, accent: &str) {
    if app.get_webview_window(LABEL).is_none() {
        log("menu window missing");
        return;
    }
    let mut actions = Vec::new();
    let list: Vec<Value> = items
        .into_iter()
        .enumerate()
        .map(|(id, it)| {
            let (label, kind, checked, act) = match it {
                Item::Action(l, a) => (l, "", false, Some(a)),
                Item::Check(l, c, a) => (l, "checkbox", c, Some(a)),
                Item::Header(l) => (l, "header", false, None),
                Item::Separator => (String::new(), "separator", false, None),
            };
            actions.push(act);
            json!({ "id": id, "label": label, "type": kind, "checked": checked })
        })
        .collect();
    if let Ok(mut a) = ACTIONS.lock() {
        *a = actions;
    }
    if let Ok(mut anchor) = ANCHOR.lock() {
        *anchor = app.cursor_position().ok();
    }
    let payload = json!({ "items": list, "theme": if theme == "light" { "light" } else { "dark" }, "accent": accent });
    if let Ok(mut p) = PAYLOAD.lock() {
        *p = Some(payload.clone());
    }
    SIZED.store(false, Ordering::SeqCst);
    let _ = app.emit_to(LABEL, "menu:show", payload);

    // запасной вариант: если страница не сообщила размер, показываем с прошлым размером
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        if GENERATION.load(Ordering::SeqCst) == generation && !SIZED.load(Ordering::SeqCst) {
            log("menu size not received, showing with last size");
            let (w, h) = LAST_SIZE.lock().map(|s| *s).unwrap_or((252.0, 300.0));
            let a2 = a.clone();
            let _ = a.run_on_main_thread(move || place(&a2, w, h));
        }
    });
}

/// Страница меню загрузилась и подписалась на события: повторяем последнее меню, если оно ещё не показано.
pub fn on_ready(app: &AppHandle) {
    if !SIZED.load(Ordering::SeqCst)
        && let Some(p) = PAYLOAD.lock().ok().and_then(|p| p.clone())
    {
        let _ = app.emit_to(LABEL, "menu:show", p);
    }
}

/// Страница измерила панель (CSS-пиксели): ставим окно у курсора так, чтобы не вылезало за край экрана.
pub fn on_size(app: &AppHandle, w: f64, h: f64) {
    SIZED.store(true, Ordering::SeqCst);
    if let Ok(mut s) = LAST_SIZE.lock() {
        *s = (w, h);
    }
    place(app, w, h);
}

fn place(app: &AppHandle, w: f64, h: f64) {
    let (Some(win), Some(anchor)) = (app.get_webview_window(LABEL), ANCHOR.lock().ok().and_then(|a| *a)) else { return };
    let Ok(Some(mon)) = app.monitor_from_point(anchor.x, anchor.y) else { return };
    let k = mon.scale_factor();
    let wa = mon.work_area();
    let (left, top) = (wa.position.x as f64, wa.position.y as f64);
    let (right, bottom) = (left + wa.size.width as f64, top + wa.size.height as f64);
    let (pw, ph, pad) = (w * k, h * k, 8.0 * k); // 8px прозрачного поля под тень
    let mut x = anchor.x - pad;
    let mut y = anchor.y - pad;
    if x + pw > right {
        x = anchor.x - pw + pad; // не влезает справа — открываем влево
    }
    if y + ph > bottom {
        y = anchor.y - ph + pad; // не влезает снизу (трей) — открываем вверх
    }
    let x = x.max(left);
    let y = y.max(top);
    let _ = win.set_size(PhysicalSize::new(pw.round() as u32, ph.round() as u32));
    let _ = win.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    if let Ok(mut s) = SHOWN_AT.lock() {
        *s = Some(Instant::now());
    }
    let _ = win.show();
    let _ = win.set_focus();
    #[cfg(windows)]
    if let Some(hwnd) = crate::hwnd_of(&win) {
        crate::win32::force_foreground(hwnd);
    }
    if !OPEN.swap(true, Ordering::SeqCst) {
        watch_outside_clicks(app.clone());
    }
}

/// Если Windows так и не дала меню фокус, закрываем его по клику мимо.
fn watch_outside_clicks(app: AppHandle) {
    std::thread::spawn(move || {
        let mut was_down = true; // кнопка, открывшая меню, может быть ещё зажата
        while OPEN.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(40));
            #[cfg(windows)]
            {
                let down = crate::win32::mouse_down();
                if down && !was_down && shown_for() > Duration::from_millis(300) {
                    let outside = match (app.get_webview_window(LABEL), app.cursor_position()) {
                        (Some(w), Ok(p)) => match (w.outer_position(), w.outer_size()) {
                            (Ok(pos), Ok(size)) => {
                                p.x < pos.x as f64 || p.y < pos.y as f64 || p.x >= (pos.x + size.width as i32) as f64 || p.y >= (pos.y + size.height as i32) as f64
                            }
                            _ => false,
                        },
                        _ => false,
                    };
                    if outside {
                        let a = app.clone();
                        let _ = app.run_on_main_thread(move || close(&a));
                    }
                }
                was_down = down;
            }
        }
    });
}

pub fn close(app: &AppHandle) {
    OPEN.store(false, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window(LABEL)
        && w.is_visible().unwrap_or(false)
    {
        let _ = w.hide();
    }
}

pub fn pick(app: &AppHandle, id: usize) {
    let act = ACTIONS.lock().ok().and_then(|a| a.get(id).copied().flatten());
    close(app);
    if let Some(act) = act {
        log(&format!("menu pick: {act:?}"));
        let a = app.clone();
        let _ = app.run_on_main_thread(move || crate::menu_action(&a, act));
    }
}
