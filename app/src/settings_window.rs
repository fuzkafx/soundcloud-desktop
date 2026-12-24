//! Окно настроек (ui/settings.html): открытие, данные для страницы, применение изменений и кнопки.

#[allow(unused_imports)]
use crate::*;

static OPENING: AtomicBool = AtomicBool::new(false);

/// Открыть настройки; `tab` — вкладка: main, widget или keys (None — та, что открыта).
pub(crate) fn open_settings(app: &AppHandle, tab: Option<&'static str>) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        if let Some(tab) = tab {
            let _ = w.eval(format!("location.hash={}", json!(tab)));
        }
        return;
    }
    if OPENING.swap(true, Ordering::SeqCst) {
        return; // двойной клик по пункту меню
    }
    // страница настроек следует теме системы (prefers-color-scheme), фон окна тоже
    let bg = if system_dark(app) { Color(0x15, 0x15, 0x16, 0xff) } else { Color(0xf6, 0xf6, 0xf7, 0xff) };
    let (mut width, mut height) = (880.0, 720.0);
    if let Some([_, _, w, h]) = window_state::primary_screen(app) {
        (width, height) = (f64::min(width, w), f64::min(height, h - 32.0));
    }
    let a = app.clone();
    // WebView2 на Windows: окно, созданное прямо в главном потоке из обработчика команды или меню,
    // остаётся пустым и подвешивает цикл сообщений. Из другого потока Tauri сам передаёт создание в главный.
    std::thread::spawn(move || {
        let page = tab.map_or("settings.html".to_string(), |t| format!("settings.html#{t}"));
        match WebviewWindowBuilder::new(&a, "settings", WebviewUrl::App(page.into()))
            .title(t("settingsTitle"))
            .inner_size(width, height)
            .min_inner_size(480.0, 400.0)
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
                webview_tuning::watch_process(&w);
                let _ = w.set_focus();
                if let Some(h) = hwnd_of(&w) {
                    win32::force_foreground(h);
                }
                log("settings opened");
            }
            Err(e) => log(&format!("settings window failed: {e}")),
        }
        OPENING.store(false, Ordering::SeqCst);
    });
}

/// Обновить открытую страницу настроек.
pub(crate) fn settings_changed(app: &AppHandle) {
    if app.get_webview_window("settings").is_some() {
        let _ = app.emit_to("settings", "settings", payload(app));
    }
}

pub(crate) fn payload(app: &AppHandle) -> Value {
    let mut s = store().all();
    // автозапуск могли выключить в диспетчере задач: показываем то, что есть на самом деле
    s["autostart"] = json!(autostart::autostart_works());
    json!({
        "settings": s,
        "lang": lang(),
        "strings": dict()[lang()],
        "version": env!("CARGO_PKG_VERSION"),
        "hotkeysDefault": settings::default_hotkeys(),
        "hotkeyFailed": hotkeys::failed(),
        "update": updater::state(),
        "widget": widget::status(app),
        "state": player::shown_state(),
        "discord": discord::connected(),
        "desktopColor": win32::desktop_color(),
    })
}

pub(crate) fn set_setting(app: &AppHandle, key: &str, value: Value) {
    if !store().set(key, value) {
        return;
    }
    log(&format!("setting {key} = {}", store().get(key)));
    if key == "language" {
        update_lang();
        if let Some(w) = app.get_webview_window("settings") {
            let _ = w.set_title(&t("settingsTitle"));
        }
        let labels = thumbar_labels();
        let _ = app.run_on_main_thread(move || win32::thumbar_set_labels(labels));
        discord::set_label(t("discordButton"));
        apply_jump_list(app);
    }
    match key {
        "checkUpdates" if store().bool("checkUpdates") => updater::check(app, false),
        "discord" => discord::set_enabled(store().bool("discord")),
        "autostart" => autostart::apply_autostart(true),
        "autostartHidden" => autostart::apply_autostart(false),
        "hotkeys" | "hotkeysEnabled" => apply_hotkeys(app),
        _ => {}
    }
    if key.starts_with("widget") || key == "language" {
        widget::apply(app, key);
    }
    settings_changed(app);
}

/// Кнопки на странице настроек.
pub(crate) fn action(app: &AppHandle, action: &str) {
    log(&format!("settings action: {action}"));
    if let Some(corner) = action.strip_prefix("corner:") {
        return widget::set_corner(app, corner);
    }
    match action {
        "previewWidget" => widget::show_by_user(app),
        "hideWidget" => widget::dismiss(app),
        "resetWidgetPos" => widget::reset_place(app),
        "resetHotkeys" => set_setting(app, "hotkeys", settings::default_hotkeys()),
        // пока в настройках записывают сочетание, глобальные клавиши сняты, иначе нажатие сработает как команда
        "hotkeysPause" => hotkeys::pause(app),
        "hotkeysResume" => {
            apply_hotkeys(app);
            settings_changed(app);
        }
        "openRepo" => open_url(REPO),
        "checkUpdates" => updater::check(app, true),
        "installUpdate" => updater::install(app),
        "openLog" => {
            if let Some(p) = LOG_PATH.get() {
                let _ = tauri_plugin_opener::open_path(p, None::<&str>);
            }
        }
        "clearData" => sign_out(app),
        "close" => {
            if let Some(w) = app.get_webview_window("settings") {
                let _ = w.close();
            }
        }
        _ => {}
    }
}

/// «Выйти из аккаунта»: стираем куки и кэш, страница открывается заново уже без входа.
fn sign_out(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let a = app.clone();
    webview_tuning::clear_browsing_data(&w, move || {
        let a2 = a.clone();
        let _ = a.run_on_main_thread(move || {
            if let Some(w) = a2.get_webview_window("main") {
                let _ = w.navigate(home());
            }
            show_main(&a2);
        });
    });
}
