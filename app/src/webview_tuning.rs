//! Настройки WebView2 напрямую:
//! - закрытие окна входа по window.close();
//! - рекламные фреймы doubleclick не загружаются (каждый занимал свой процесс страницы);
//! - очистка данных входа (кнопка в настройках);
//! - сообщения об упавшем процессе страницы и о том, что сайт не открылся;
//! - спрятанные окна не рисуются;
//! и снижение памяти (эксперименты прототипа):
//! - MemoryUsageTargetLevel=Low, пока окно спрятано в трей;
//! - блокировка аналитики и рекламы, которые грузит soundcloud.com.

use tauri::{Manager, WebviewWindow};
use webview2_com::{
    CoTaskMemPWSTR,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_WEB_ERROR_STATUS,
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT, COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET,
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED, COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED,
        COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE, COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL, ICoreWebView2_13, ICoreWebView2_19, ICoreWebView2_22,
        ICoreWebView2Profile2,
    },
    ClearBrowsingDataCompletedHandler, NavigationCompletedEventHandler, ProcessFailedEventHandler, WebResourceRequestedEventHandler,
    WindowCloseRequestedEventHandler,
};
use windows::core::{BOOL, HSTRING, Interface, PWSTR};

/// Хосты аналитики и рекламы. Вход через Google / Apple / Facebook и сам SoundCloud сюда не попадают.
const BLOCKED: &[&str] = &[
    "google-analytics.com",
    "analytics.google.com",
    "googletagmanager.com",
    "googleadservices.com",
    "googlesyndication.com",
    "doubleclick.net",
    "adservice.google.com",
    "scorecardresearch.com",
    "quantserve.com",
    "quantcount.com",
    "amazon-adsystem.com",
    "adsrvr.org",
    "criteo.com",
    "criteo.net",
    "taboola.com",
    "outbrain.com",
    "chartbeat.com",
    "chartbeat.net",
    "hotjar.com",
    "browser-intake-datadoghq.com",
    "browser-intake-datadoghq.eu",
    "nr-data.net",
    "js-agent.newrelic.com",
    "bat.bing.com",
    "ads-twitter.com",
    "static.ads-twitter.com",
    "analytics.tiktok.com",
    "sc-static.net",
    "pubmatic.com",
    "rubiconproject.com",
    "adnxs.com",
    "moatads.com",
    "imasdk.googleapis.com",
];

fn blocked(uri: &str) -> bool {
    let Ok(u) = url::Url::parse(uri) else { return false };
    let Some(host) = u.host_str() else { return false };
    if BLOCKED.iter().any(|b| host == *b || host.ends_with(&format!(".{b}"))) {
        return true;
    }
    // google.com/ccm/collect, google.com/pagead — счётчики конверсий на основном домене Google
    (host == "www.google.com" || host == "google.com") && (u.path().starts_with("/ccm/") || u.path().starts_with("/pagead/"))
}

/// window.close() в окне входа (Google / Apple / Facebook после успешного входа).
/// wry на это уничтожает только саму веб-панель, и остаётся пустое белое окно — закрываем окно целиком.
pub fn close_on_script(w: &WebviewWindow) {
    let window = w.clone();
    let _ = w.with_webview(move |pv| unsafe {
        let Ok(core) = pv.controller().CoreWebView2() else { return };
        let handler = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            crate::log(&format!("{} closed by page", window.label()));
            let _ = window.destroy();
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = core.add_WindowCloseRequested(&handler, &mut token) {
            crate::log(&format!("popup close handler failed: {e}"));
        }
    });
}

/// Рисовать ли страницу окна. Что окно спрятано, WebView2 сам не замечает: невидимый мини-плеер продолжал
/// перерисовываться и занимал почти десятую часть ядра процессора.
pub fn set_visible(w: &WebviewWindow, visible: bool) {
    let label = w.label().to_string();
    let _ = w.with_webview(move |pv| {
        if let Err(e) = unsafe { pv.controller().SetIsVisible(visible) } {
            crate::log(&format!("{label}: set visible={visible} failed: {e}"));
        }
    });
}

/// Упал процесс страницы или весь браузер: окно оставалось пустым, пока программу не перезапустят.
pub fn watch_process(w: &WebviewWindow) {
    let window = w.clone();
    let _ = w.with_webview(move |pv| unsafe {
        let Ok(core) = pv.controller().CoreWebView2() else { return };
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            args.ProcessFailedKind(&mut kind)?;
            crate::log(&format!("{}: a browser process failed, kind {}", window.label(), kind.0));
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                crate::watchdog::browser_died(window.app_handle());
            } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                crate::watchdog::page_died(&window);
            }
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = core.add_ProcessFailed(&handler, &mut token) {
            crate::log(&format!("process watch failed: {e}"));
        }
    });
}

/// Сайт не открылся из-за сети: показываем свою страницу «Нет соединения» сразу, а не через полминуты.
/// Отменённые переходы и ошибки самого сайта сюда не попадают.
pub fn watch_navigation(w: &WebviewWindow) {
    let app = w.app_handle().clone();
    let _ = w.with_webview(move |pv| unsafe {
        let Ok(core) = pv.controller().CoreWebView2() else { return };
        let handler = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut ok = BOOL::default();
            args.IsSuccess(&mut ok)?;
            if ok.as_bool() {
                return Ok(());
            }
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
            args.WebErrorStatus(&mut status)?;
            let no_network = [
                COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT,
                COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET,
                COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED,
                COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED,
                COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE,
                COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT,
            ]
            .contains(&status);
            crate::log(&format!("main: page failed to open, status {}, no network: {no_network}", status.0));
            if no_network {
                crate::watchdog::navigation_failed(&app);
            }
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = core.add_NavigationCompleted(&handler, &mut token) {
            crate::log(&format!("navigation watch failed: {e}"));
        }
    });
}

/// Рекламный фрейм doubleclick (cm.g.doubleclick.net) открывался в своём процессе страницы, 20–40 МБ.
/// Отвечаем 204: навигация фрейма отменяется, и процесс для него не создаётся. Скрипты и картинки с этих
/// адресов не трогаем: сайт мог бы принять пропажу за блокировщик рекламы.
/// Фреймы чужих сайтов видны обработчику только с фильтром «из любых источников» (ICoreWebView2_22).
/// Google reCAPTCHA и окна входа не трогаем.
pub fn block_ad_frames(w: &WebviewWindow) {
    let _ = w.with_webview(|pv| unsafe {
        let env = pv.environment();
        let Ok(core) = pv.controller().CoreWebView2() else { return };
        let filter = HSTRING::from("*doubleclick.net*");
        let added = match core.cast::<ICoreWebView2_22>() {
            Ok(c22) => c22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                &filter,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            ),
            Err(_) => core.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT),
        };
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_wv, args| {
            let Some(args) = args else { return Ok(()) };
            let mut raw = PWSTR::null();
            args.Request()?.Uri(&mut raw)?;
            let uri = CoTaskMemPWSTR::from(raw).to_string();
            let host = url::Url::parse(&uri).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
            if host == "doubleclick.net" || host.ends_with(".doubleclick.net") {
                let resp = env.CreateWebResourceResponse(None, 204, &HSTRING::from("No Content"), &HSTRING::new())?;
                args.SetResponse(&resp)?;
                crate::BLOCKED_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(())
        }));
        let mut token = 0i64;
        let r = core.add_WebResourceRequested(&handler, &mut token);
        crate::log(&format!("ad frame blocker: filter {added:?}, handler {r:?}"));
    });
}

/// Выйти из аккаунта: стереть куки, хранилище и кэш профиля (общего у всех окон), затем `done`.
pub fn clear_browsing_data(w: &WebviewWindow, done: impl FnOnce() + Send + 'static) {
    let _ = w.with_webview(move |pv| unsafe {
        let profile = pv.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_13>()).and_then(|c| c.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile2>());
        let profile = match profile {
            Ok(p) => p,
            Err(e) => return crate::log(&format!("clear data: no profile: {e}")),
        };
        let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |r| {
            crate::log(&format!("browsing data cleared: {r:?}"));
            done();
            Ok(())
        }));
        if let Err(e) = profile.ClearBrowsingDataAll(&handler) {
            crate::log(&format!("clear data failed: {e}"));
        }
    });
}

/// Пока окно скрыто, просим WebView2 держать минимум памяти (кэши, неактивные ресурсы).
pub fn set_low_memory(w: &WebviewWindow, low: bool) {
    let _ = w.with_webview(move |pv| unsafe {
        let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        let r = pv.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()).and_then(|c| c.SetMemoryUsageTargetLevel(level));
        crate::log(&format!("memory target level low={low}: {r:?}"));
    });
}

/// Отвечаем 403 на запросы к аналитике и рекламе, не пуская их в сеть и в JS-кучу страницы.
pub fn install_blocker(w: &WebviewWindow) {
    let _ = w.with_webview(|pv| unsafe {
        let env = pv.environment();
        let Ok(core) = pv.controller().CoreWebView2() else { return };
        let _ = core.AddWebResourceRequestedFilter(&HSTRING::from("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_wv, args| {
            let Some(args) = args else { return Ok(()) };
            let req = args.Request()?;
            let mut raw = PWSTR::null();
            req.Uri(&mut raw)?;
            let uri = CoTaskMemPWSTR::from(raw).to_string();
            if blocked(&uri) {
                let resp = env.CreateWebResourceResponse(None, 403, &HSTRING::from("Blocked"), &HSTRING::new())?;
                args.SetResponse(&resp)?;
                crate::BLOCKED_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(())
        }));
        let mut token = 0i64;
        let r = core.add_WebResourceRequested(&handler, &mut token);
        crate::log(&format!("request blocker installed: {r:?}"));
    });
}
