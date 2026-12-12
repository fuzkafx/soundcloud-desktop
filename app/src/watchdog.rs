//! Фоновый сторож: просьбы второй копии и установщика, мини-плеер после Win+D, сон,
//! замолчавшая или зависшая страница SoundCloud.

#[allow(unused_imports)]
use crate::*;

/// Фоновый сторож, раз в 300 мс:
/// - просьбы от второй копии программы (показать окно) и от установщика (закрыться);
/// - Win+D кладёт рабочий стол поверх обычных окон. Пока рабочий стол на переднем плане, мини-плеер
///   поднимается поверх, даже если «Поверх всех окон» выключено, а потом возвращается в обычный режим.
///   Если Windows всё же свернула или спрятала плеер — возвращаем его, не забирая фокус;
/// - сон: пауза между проверками дольше 3 секунд значит, что компьютер спал;
/// - страница SoundCloud замолчала (нет сети, зависла) — перезагружаем (page_watch).
pub(crate) fn start_watchdog(app: AppHandle) {
    std::thread::spawn(move || {
        let (show_req, quit_req, cmd_req) = (show_request_path(), quit_request_path(), cmd_request_path());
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
            if cmd_req.exists() {
                let cmds = std::fs::read_to_string(&cmd_req).unwrap_or_default();
                let _ = std::fs::remove_file(&cmd_req);
                for c in cmds.lines().map(str::trim).filter(|c| COMMANDS.contains(c)).map(str::to_string) {
                    let a = app.clone();
                    let _ = app.run_on_main_thread(move || run_command(&a, &c));
                }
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
pub(crate) fn page_watch(app: &AppHandle) {
    if DEFERRED.load(Ordering::Relaxed) {
        return; // сайт ещё не загружали
    }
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
    // уже показана страница «Нет соединения»: она сама вернётся на сайт, когда сеть появится
    if url.as_ref().is_some_and(|u| u.scheme() == "data") {
        return;
    }
    mark_offline(app);
    if !loaded && RELOADED_BY_US.load(Ordering::Relaxed) {
        let a = app.clone();
        let _ = app.run_on_main_thread(move || recreate_main(&a));
        return;
    }
    let target = url.filter(url_policy::is_soundcloud).unwrap_or_else(|| HOME.parse().unwrap());
    // перезагрузка не помогла, страница загрузилась без ответа — это страница ошибки: показываем свою
    if loaded && RELOADED_BY_US.load(Ordering::Relaxed) {
        log(&format!("still offline, showing the offline page (back to {target})"));
        let _ = w.navigate(offline_page(&target));
        return;
    }
    log(&format!("page is silent (offline or hung), reloading {target}"));
    RELOADED_BY_US.store(true, Ordering::Relaxed);
    let _ = w.navigate(target);
}

/// Нет связи: мини-плеер пишет «Нет соединения», Discord и кнопки на превью — «пауза».
pub(crate) fn mark_offline(app: &AppHandle) {
    if OFFLINE.swap(true, Ordering::Relaxed) {
        return;
    }
    log("offline");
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

/// Браузер сообщил, что сети нет (navigator.onLine), а музыка не играет: показать «Нет соединения».
/// Страница сама вернётся на сайт, когда сеть появится.
pub(crate) fn page_offline(app: &AppHandle) {
    mark_offline(app);
    let Some(w) = app.get_webview_window("main") else { return };
    let Some(url) = w.url().ok().filter(url_policy::is_soundcloud) else { return };
    log(&format!("browser is offline, showing the offline page (back to {url})"));
    let _ = w.navigate(offline_page(&url));
}

/// Пересоздать главное окно с новым процессом страницы; видимость, размер и положение сохраняются.
pub(crate) fn recreate_main(app: &AppHandle) {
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

