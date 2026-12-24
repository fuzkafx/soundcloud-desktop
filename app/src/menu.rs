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
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::{log, menus::Act, win32};

pub enum Item {
    /// `hint` — приглушённая подпись справа: горячая клавиша или состояние
    Action { label: String, act: Act, hint: String },
    Check { label: String, on: bool, act: Act, hint: String },
    /// открывает другую страницу этого же меню
    Page { label: String, act: Act, hint: String },
    /// возвращает на предыдущую страницу
    Back { label: String, act: Act },
    Header(String),
    Separator,
}

const LABEL: &str = "menu";

static ACTIONS: Mutex<Vec<Option<Act>>> = Mutex::new(Vec::new());
static PAYLOAD: Mutex<Option<Value>> = Mutex::new(None);
static ANCHOR: Mutex<Option<PhysicalPosition<f64>>> = Mutex::new(None);
static SHOWN_AT: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_SIZE: Mutex<(f64, f64)> = Mutex::new((252.0, 300.0));
/// Тема и цвет меню.
static LOOK: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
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

/// Показать меню у курсора.
pub fn show(app: &AppHandle, items: Vec<Item>, theme: &str, accent: &str) {
    if app.get_webview_window(LABEL).is_none() {
        log("menu window missing");
        return;
    }
    if let Ok(mut anchor) = ANCHOR.lock() {
        *anchor = app.cursor_position().ok();
    }
    if let Ok(mut l) = LOOK.lock() {
        *l = (if theme == "light" { "light" } else { "dark" }.to_string(), accent.to_string());
    }
    render(app, items, false);
}

/// Отдать пункты странице меню. `page` — меню уже открыто и меняет страницу.
fn render(app: &AppHandle, items: Vec<Item>, page: bool) {
    let mut actions = Vec::new();
    let list: Vec<Value> = items
        .into_iter()
        .enumerate()
        .map(|(id, it)| {
            let (label, kind, checked, act, hint) = match it {
                Item::Action { label, act, hint } => (label, "", false, Some(act), hint),
                Item::Check { label, on, act, hint } => (label, "checkbox", on, Some(act), hint),
                Item::Page { label, act, hint } => (label, "page", false, Some(act), hint),
                Item::Back { label, act } => (label, "back", false, Some(act), String::new()),
                Item::Header(label) => (label, "header", false, None, String::new()),
                Item::Separator => (String::new(), "separator", false, None, String::new()),
            };
            actions.push(act);
            json!({ "id": id, "label": label, "type": kind, "checked": checked, "hint": hint })
        })
        .collect();
    if let Ok(mut a) = ACTIONS.lock() {
        *a = actions;
    }
    let (theme, accent) = LOOK.lock().map(|l| l.clone()).unwrap_or_default();
    let payload = json!({ "items": list, "theme": theme, "accent": accent, "page": page });
    if let Ok(mut p) = PAYLOAD.lock() {
        *p = Some(payload.clone());
    }
    SIZED.store(false, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window(LABEL) {
        crate::webview_tuning::set_visible(&w, true);
    }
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
    let Some(hwnd) = crate::hwnd_of(&win) else { return };
    let r = [x.round() as i32, y.round() as i32, pw.round() as i32, ph.round() as i32];
    // дважды: переехав на экран с другим масштабом, окно само меняет себе размер
    win32::set_rect(hwnd, r);
    win32::set_rect(hwnd, r);
    if OPEN.swap(true, Ordering::SeqCst) {
        return; // сменилась страница уже открытого меню
    }
    if let Ok(mut s) = SHOWN_AT.lock() {
        *s = Some(Instant::now());
    }
    let _ = win.show();
    let _ = win.set_focus();
    win32::force_foreground(hwnd);
    watch_outside_clicks(app.clone(), hwnd);
}

/// Закрыть меню по клику мимо, даже если Windows так и не дала ему фокус.
fn watch_outside_clicks(app: AppHandle, hwnd: isize) {
    std::thread::spawn(move || {
        win32::mouse_clicked(); // кнопка, открывшая меню, не в счёт
        let mut was_down = true;
        let mut checked_focus = false;
        while OPEN.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(40));
            // фокус, потерянный в первые мгновения, меню не закрывает — тогда просим его ещё раз
            if !checked_focus && shown_for() > Duration::from_millis(400) {
                checked_focus = true;
                if win32::foreground().0 != hwnd {
                    win32::force_foreground(hwnd);
                }
            }
            let down = win32::mouse_clicked();
            if down && !was_down && shown_for() > Duration::from_millis(150) {
                let outside = match (win32::rect(hwnd), app.cursor_position()) {
                    (Some([x, y, w, h]), Ok(p)) => {
                        p.x < x as f64 || p.y < y as f64 || p.x >= (x + w) as f64 || p.y >= (y + h) as f64
                    }
                    _ => false,
                };
                if outside {
                    let a = app.clone();
                    let _ = app.run_on_main_thread(move || close(&a));
                }
            }
            was_down = down;
        }
    });
}

pub fn close(app: &AppHandle) {
    OPEN.store(false, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
        crate::webview_tuning::set_visible(&w, false);
    }
}

pub fn pick(app: &AppHandle, id: usize) {
    let Some(act) = ACTIONS.lock().ok().and_then(|a| a.get(id).copied().flatten()) else { return };
    if let Some(items) = act.next_page() {
        return render(app, items, true);
    }
    close(app);
    log(&format!("menu pick: {act:?}"));
    let a = app.clone();
    let _ = app.run_on_main_thread(move || crate::menus::menu_action(&a, act));
}
