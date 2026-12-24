//! Главное окно с soundcloud.com: создание, ссылки и окна входа, показ и трей, страница «Нет соединения».

#[allow(unused_imports)]
use crate::*;

/// Окно было развёрнуто на весь экран, а программа запущена в трей: развернуть при первом показе.
pub(crate) static PENDING_MAXIMIZE: AtomicBool = AtomicBool::new(false);
/// Когда главное окно последний раз потеряло фокус: клик по трею забирает фокус раньше, чем приходит событие клика.
static BLUR: Mutex<Option<Instant>> = Mutex::new(None);
/// Последнее окно, в котором работали, не считая рабочего стола и панели задач (обновляет сторож).
pub(crate) static LAST_APP_FG: AtomicIsize = AtomicIsize::new(0);
static POPUP_ID: AtomicUsize = AtomicUsize::new(0);

/// По умолчанию — UA самого WebView2 (обычный Microsoft Edge). Подмена на Chrome ломала вход:
/// строка говорила «Chrome», а заголовки Sec-CH-UA и navigator.userAgentData — «Microsoft Edge WebView2».
/// Такое расхождение проверки Google и SoundCloud считают признаком бота.
/// SCD_UA=chrome — прежняя строка Chrome той же версии; SCD_UA=<строка> — своя строка.
pub(crate) fn user_agent() -> Option<String> {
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

fn open_external(url: &Url) {
    // mailto: открывает почтовую программу; раньше такие ссылки молча терялись
    if url_policy::is_web(url) || url.scheme() == "mailto" {
        log(&format!("external: {}", url_policy::for_log(url)));
        open_url(url.as_str());
    }
}

/// Переход внутри главного окна: SoundCloud и вход — внутри, остальное — в браузере по умолчанию.
fn allow_navigation(url: &Url) -> bool {
    // файл, случайно брошенный на окно, не должен открыться вместо сайта
    if url.scheme() == "file" {
        return false;
    }
    if url_policy::is_internal(url) || !url_policy::is_web(url) && url.scheme() != "mailto" {
        return true;
    }
    open_external(url);
    false
}

/// Где открыть окно входа: по центру главного окна (или экрана, если оно спрятано), логические пиксели.
fn popup_place(app: &AppHandle, w: f64, h: f64) -> Option<(f64, f64)> {
    let main = app.get_webview_window("main")?;
    if !main.is_visible().unwrap_or(false) || main.is_minimized().unwrap_or(true) {
        return None;
    }
    let k = main.scale_factor().ok()?;
    let (pos, size) = (main.outer_position().ok()?, main.outer_size().ok()?);
    let x = pos.x as f64 / k + (size.width as f64 / k - w) / 2.0;
    let y = pos.y as f64 / k + (size.height as f64 / k - h) / 2.0;
    let [x, y, _, _] = window_state::fit_window(window_state::screen_at(app, x, y)?, x, y, w, h);
    Some((x, y))
}

/// Ссылка, которую страница открывает в новом окне. Окно входа (Google / Apple / Facebook) создаём в том же
/// окружении WebView2, чтобы у него был window.opener и результат входа вернулся на страницу SoundCloud.
fn popup(app: &AppHandle, url: Url, features: NewWindowFeatures) -> NewWindowResponse<Wry> {
    match url_policy::new_window(&url) {
        url_policy::NewWindow::Main => {
            player::go(app, &url);
            return NewWindowResponse::Deny;
        }
        url_policy::NewWindow::Browser => {
            open_external(&url);
            return NewWindowResponse::Deny;
        }
        url_policy::NewWindow::Popup => {}
    }
    let label = format!("popup-{}", POPUP_ID.fetch_add(1, Ordering::Relaxed));
    log(&format!("popup {label}: {}", url_policy::for_log(&url)));
    let a = app.clone();
    // адрес сайта в заголовке: видно, кому вводишь пароль
    let host = std::sync::Arc::new(Mutex::new(String::new()));
    let host2 = host.clone();
    let mut b = WebviewWindowBuilder::new(app, &label, WebviewUrl::External("about:blank".parse().unwrap()))
        .title("SoundCloud")
        .inner_size(520.0, 720.0);
    b = match popup_place(app, 520.0, 720.0) {
        Some((x, y)) => b.position(x, y),
        None => b.center(),
    };
    b = b
        .window_features(features)
        .on_navigation(move |u| {
            log(&format!("popup nav: {}", url_policy::for_log(u)));
            // вход рабочим или учебным аккаунтом проходит через сайт организации — здесь пускаем любые страницы
            if !url_policy::is_web(u) && !matches!(u.scheme(), "about" | "blob" | "data") {
                open_external(u);
                return false;
            }
            if let (Ok(mut h), Some(new)) = (host.lock(), u.host_str()) {
                *h = new.to_string();
            }
            true
        })
        .on_new_window(move |u, f| popup(&a, u, f))
        .on_document_title_changed(move |w, t| {
            let host = host2.lock().map(|h| h.clone()).unwrap_or_default();
            let _ = w.set_title(&if host.is_empty() { t } else { format!("{t} ({host})") });
        });
    if let Some(ua) = user_agent() {
        b = b.user_agent(&ua);
    }
    // окно входа всегда над главным и не теряется под другими программами
    if let Some(main) = app.get_webview_window("main").filter(|m| m.is_visible().unwrap_or(false)) {
        b = match b.parent(&main) {
            Ok(b) => b,
            Err(e) => {
                log(&format!("popup {label} failed: {e}"));
                return NewWindowResponse::Deny;
            }
        };
    }
    match b.build() {
        Ok(window) => {
            let l = label.clone();
            window.on_window_event(move |e| {
                if let WindowEvent::Destroyed = e {
                    log(&format!("popup {l} closed"));
                }
            });
            webview_tuning::close_on_script(&window);
            NewWindowResponse::Create { window }
        }
        Err(e) => {
            log(&format!("popup {label} failed: {e}"));
            NewWindowResponse::Deny
        }
    }
}

fn load_started(finished: bool) {
    if let Ok(mut l) = LAST_LOAD.lock() {
        *l = Some((Instant::now(), finished));
    }
}

fn create(app: &AppHandle, visible: bool, url: &str) -> tauri::Result<WebviewWindow> {
    let a = app.clone();
    let saved: Value =
        std::fs::read_to_string(window_state::window_state_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let width = saved["width"].as_f64().unwrap_or(1280.0).clamp(480.0, 8000.0);
    let height = saved["height"].as_f64().unwrap_or(820.0).clamp(400.0, 8000.0);
    let maximized = saved["maximized"].as_bool().unwrap_or(false);
    let place = saved["x"]
        .as_f64()
        .zip(saved["y"].as_f64())
        .and_then(|(x, y)| window_state::screen_at(app, x, y).map(|s| window_state::fit_window(s, x, y, width, height)));
    let [_, _, width, height] = place
        .or_else(|| window_state::primary_screen(app).map(|s| window_state::fit_window(s, s[0], s[1], width, height)))
        .unwrap_or([0.0, 0.0, width, height]);
    let mut b = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse().unwrap_or_else(|_| home())))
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
        // перетаскивание файлов обрабатывает сам сайт: так на SoundCloud загружают треки
        .disable_drag_drop_handler()
        .additional_browser_args(&browser_args())
        .initialization_script(INJECT)
        .on_navigation(allow_navigation)
        .on_new_window(move |u, f| popup(&a, u, f))
        .on_page_load(|_w, p| {
            let finished = matches!(p.event(), PageLoadEvent::Finished);
            if finished {
                log(&format!("main loaded: {}", url_policy::for_log(p.url())));
            } else {
                player::page_loading();
            }
            load_started(finished);
        });
    if let Some([x, y, w, h]) = place {
        b = b.position(x, y);
        if let Ok(mut nb) = NORMAL_BOUNDS.lock() {
            *nb = Some([x, y, w, h]);
        }
    } else {
        b = b.center();
    }
    PENDING_MAXIMIZE.store(maximized && !visible, Ordering::Relaxed);
    if let Some(ua) = user_agent() {
        b = b.user_agent(&ua);
    }
    player::page_loading();
    load_started(false);
    let w = b.build()?;
    if opt_in("SCD_BLOCK") {
        webview_tuning::install_blocker(&w);
    }
    if flag("SCD_ADFRAMES") {
        webview_tuning::block_ad_frames(&w);
    }
    if !visible && flag("SCD_MEMLOW") {
        webview_tuning::set_low_memory(&w, true);
    }
    webview_tuning::watch_process(&w);
    webview_tuning::watch_navigation(&w);
    let a = app.clone();
    w.on_window_event(move |e| match e {
        WindowEvent::CloseRequested { api, .. } if !quitting() => {
            api.prevent_close();
            if store().bool("closeToTray") { hide_main(&a) } else { quit(&a) }
        }
        // свернули / развернули — показать или спрятать мини-плеер
        WindowEvent::Resized(_) => {
            if let Some(w) = a.get_webview_window("main") {
                window_state::remember_bounds(&w);
                if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true) {
                    widget::forget_dismissal();
                }
            }
            widget::update(&a);
        }
        WindowEvent::Moved(_) => {
            if let Some(w) = a.get_webview_window("main") {
                window_state::remember_bounds(&w);
            }
        }
        // светлая или тёмная тема Windows
        WindowEvent::ThemeChanged(_) => widget::apply(&a, "widgetTheme"),
        WindowEvent::Focused(false) => {
            if let Ok(mut b) = BLUR.lock() {
                *b = Some(Instant::now());
            }
        }
        _ => {}
    });
    Ok(w)
}

/// Главное окно вместе с кнопками на превью и медиапанелью. `from_setup` — вызов из главного потока при запуске.
pub(crate) fn create_main(app: &AppHandle, visible: bool, url: &str) -> tauri::Result<()> {
    let w = create(app, visible, url)?;
    let Some(h) = hwnd_of(&w) else { return Ok(()) };
    let a = app.clone();
    // кнопки на превью и медиапанель создаются в главном потоке
    app.run_on_main_thread(move || {
        win32::install_thumbar(h, a.clone(), thumbar_labels());
        media::attach(&a, h);
    })
}

/// Тёмная ли тема у Windows.
pub(crate) fn system_dark(app: &AppHandle) -> bool {
    app.get_webview_window("main").and_then(|w| w.theme().ok()).is_none_or(|t| t == Theme::Dark)
}

/// Загрузить сайт, если загрузка была отложена (запуск вместе с Windows).
pub(crate) fn load_deferred(app: &AppHandle) {
    if !DEFERRED.swap(false, Ordering::Relaxed) {
        return;
    }
    if let Some(w) = app.get_webview_window("main") {
        log("loading the deferred page");
        load_started(false);
        let _ = w.navigate(home());
    }
}

/// «Обновить страницу» в меню трея.
pub(crate) fn reload_page(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return show_main(app) };
    if DEFERRED.load(Ordering::Relaxed) {
        return load_deferred(app);
    }
    log("reload asked by the user");
    if PLAYING.load(Ordering::Relaxed) {
        player::resume_later();
    }
    load_started(false);
    let on_site = w.url().is_ok_and(|u| url_policy::is_soundcloud(&u));
    let _ = if on_site { w.reload() } else { w.navigate(home()) };
}

/// Страница «Нет соединения» в главном окне вместо ошибки WebView2. Сама проверяет сеть раз в 5 секунд
/// и по кнопке «Повторить»; когда soundcloud.com отвечает, возвращается на `target`.
pub(crate) fn offline_page(target: &Url) -> Url {
    let esc = |s: String| s.replace('&', "&amp;").replace('<', "&lt;");
    let html = format!(
        r##"<!doctype html><html lang="{lang}"><meta charset="utf-8"><title>SoundCloud</title><style>
html,body{{height:100%;margin:0;background:#121212;color:#ededed;font:15px/1.5 "Segoe UI Variable Text","Segoe UI",sans-serif}}
body{{display:flex;align-items:center;justify-content:center;text-align:center;padding:24px;box-sizing:border-box}}
svg{{margin-bottom:16px;opacity:.6}}h1{{font-size:22px;font-weight:500;margin:0 0 8px}}p{{color:#a1a1a6;margin:0 0 24px}}
button{{background:#ededed;color:#121212;border:0;border-radius:8px;height:36px;padding:0 20px;font:inherit;font-weight:500;cursor:pointer}}
button:focus-visible{{outline:2px solid #ff5500;outline-offset:3px}}
button:disabled{{opacity:.6;cursor:default}}
</style><body><div><svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="#ededed" stroke-width="1.6" stroke-linecap="round"><path d="M2 8.8a15 15 0 0 1 20 0M5 12.5a10 10 0 0 1 14 0M8.5 16a5 5 0 0 1 7 0M12 19.5h.01"/><path d="M3 3l18 18"/></svg>
<h1>{title}</h1><p>{hint}</p><button id="b">{retry}</button></div><script>
const T={target};let busy=false;const b=document.getElementById('b');
async function go(){{if(busy)return;busy=true;b.disabled=true;
try{{await fetch('https://soundcloud.com/favicon.ico?'+Date.now(),{{mode:'no-cors',cache:'no-store'}});location.replace(T);}}
catch(e){{busy=false;b.disabled=false;}}}}
b.onclick=go;setInterval(go,5000);addEventListener('online',go);
</script></body></html>"##,
        lang = lang(),
        title = esc(t("offline")),
        hint = esc(t("offlineHint")),
        retry = esc(t("retry")),
        target = json!(target.as_str()).to_string().replace('<', "\\u003c"),
    );
    let mut data = String::from("data:text/html;charset=utf-8,");
    for b in html.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            data.push(b as char);
        } else {
            data.push_str(&format!("%{b:02X}"));
        }
    }
    Url::parse(&data).unwrap_or_else(|_| home())
}

pub(crate) fn show_main(app: &AppHandle) {
    load_deferred(app);
    let Some(w) = app.get_webview_window("main") else {
        // окна нет: не создалось после сбоя — пробуем ещё раз
        return watchdog::recreate_main(app, true);
    };
    let _ = w.unminimize();
    let _ = w.show();
    if PENDING_MAXIMIZE.swap(false, Ordering::Relaxed) {
        let _ = w.maximize();
    }
    let _ = w.set_focus();
    if flag("SCD_MEMLOW") {
        webview_tuning::set_low_memory(&w, false);
    }
    log("main shown");
    widget::forget_dismissal();
    widget::update(app);
}

pub(crate) fn hide_main(app: &AppHandle) {
    window_state::save_window_state(app);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
        if flag("SCD_MEMLOW") {
            webview_tuning::set_low_memory(&w, true);
        }
        log("main hidden to tray");
    }
    widget::forget_dismissal();
    widget::update(app);
}

/// Левый клик по значку в трее: спрятать окно, только если оно на виду и работали последним именно в нём.
/// Свёрнутое или закрытое другими окнами — показать.
pub(crate) fn toggle_main(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return show_main(app) };
    let visible = w.is_visible().unwrap_or(false);
    let minimized = w.is_minimized().unwrap_or(false);
    let just_blurred = BLUR.lock().ok().and_then(|b| *b).is_some_and(|at| at.elapsed() < Duration::from_millis(400));
    // значок может лежать среди скрытых: пока их открывали, фокус ушёл из окна давно
    let last = hwnd_of(&w) == Some(LAST_APP_FG.load(Ordering::Relaxed));
    let active = w.is_focused().unwrap_or(false) || just_blurred || last;
    if visible && !minimized && active { hide_main(app) } else { show_main(app) }
}
