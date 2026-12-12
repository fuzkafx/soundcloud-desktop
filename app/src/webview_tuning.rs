//! Настройки WebView2 напрямую:
//! - закрытие окна входа по window.close();
//! и снижение памяти (эксперименты прототипа):
//! - MemoryUsageTargetLevel=Low, пока окно спрятано в трей;
//! - блокировка аналитики и рекламы, которые грузит soundcloud.com.

use tauri::WebviewWindow;
use webview2_com::{
    CoTaskMemPWSTR,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, ICoreWebView2_19,
    },
    WebResourceRequestedEventHandler, WindowCloseRequestedEventHandler,
};
use windows::core::{HSTRING, Interface, PWSTR};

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
