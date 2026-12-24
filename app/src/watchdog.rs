//! Фоновый сторож: просьбы второй копии и установщика, мини-плеер после Win+D, сон,
//! замолчавшая или зависшая страница SoundCloud.

#[allow(unused_imports)]
use crate::*;

/// Фоновый сторож, раз в 300 мс:
/// - просьбы от второй копии программы (показать окно) и от установщика (закрыться);
/// - мини-плеер: Win+D, программы на весь экран, долгая пауза (widget::watch);
/// - таймер сна;
/// - сон: пауза между проверками дольше 3 секунд значит, что компьютер спал;
/// - страница SoundCloud замолчала (нет сети, зависла) — перезагружаем (page_watch).
pub(crate) fn start_watchdog(app: AppHandle) {
    std::thread::spawn(move || {
        let (show_req, quit_req, cmd_req) = (show_request_path(), quit_request_path(), cmd_request_path());
        let mut last_tick = Instant::now();
        let mut ticks: u64 = 0;
        let mut widget_watch = widget::Watch::default();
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
            if instance::take_request(&quit_req).is_some() {
                log("asked to quit (installer)");
                let a = app.clone();
                let _ = app.run_on_main_thread(move || quit(&a));
                continue;
            }
            if instance::take_request(&show_req).is_some() {
                log("second instance asked to show the window");
                let a = app.clone();
                let _ = app.run_on_main_thread(move || show_main(&a));
            }
            if let Some(cmds) = instance::take_request(&cmd_req) {
                for c in cmds.lines().map(str::trim).filter(|c| COMMANDS.contains(c)).map(str::to_string) {
                    let a = app.clone();
                    let _ = app.run_on_main_thread(move || run_command(&a, &c));
                }
            }
            if ticks.is_multiple_of(3) {
                page_watch(&app);
                sleep_timer::tick(&app);
            }
            let (fg, class) = win32::foreground();
            if fg != 0 && !win32::is_shell_class(&class) {
                main_window::LAST_APP_FG.store(fg, Ordering::Relaxed);
            }
            widget::watch(&app, &mut widget_watch);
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
    // открыто окно входа: перезагрузка главной страницы оборвала бы вход
    if player::popup_open(app) {
        return;
    }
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
        log("page is hung, recreating the main window");
        recreate_main(app, false);
        return;
    }
    let target = url.filter(url_policy::is_soundcloud).unwrap_or_else(home);
    // перезагрузка не помогла, страница загрузилась без ответа — это страница ошибки: показываем свою
    if loaded && RELOADED_BY_US.load(Ordering::Relaxed) {
        log(&format!("still offline, showing the offline page (back to {})", url_policy::for_log(&target)));
        let _ = w.navigate(offline_page(&target));
        return;
    }
    log(&format!("page is silent (offline or hung), reloading {}", url_policy::for_log(&target)));
    RELOADED_BY_US.store(true, Ordering::Relaxed);
    let _ = w.navigate(target);
}

/// Нет связи: мини-плеер пишет «Нет соединения», Discord и кнопки на превью — «пауза».
pub(crate) fn mark_offline(app: &AppHandle) {
    if OFFLINE.swap(true, Ordering::Relaxed) {
        return;
    }
    log("offline");
    player::share(app);
    if PLAYING.swap(false, Ordering::Relaxed) {
        // связь вернётся — музыка продолжится сама, если это было недолго
        player::resume_later();
        let _ = app.run_on_main_thread(|| win32::thumbar_set_playing(false));
    }
}

/// Браузер сообщил, что сети нет (navigator.onLine), а музыка не играет: показать «Нет соединения».
/// Страница сама вернётся на сайт, когда сеть появится.
pub(crate) fn page_offline(app: &AppHandle) {
    mark_offline(app);
    let Some(w) = app.get_webview_window("main") else { return };
    let Some(url) = w.url().ok().filter(url_policy::is_soundcloud) else { return };
    log(&format!("no network, showing the offline page (back to {})", url_policy::for_log(&url)));
    let _ = w.navigate(offline_page(&url));
}

/// Сайт не открылся из-за сети (webview_tuning::watch_navigation, главный поток).
pub(crate) fn navigation_failed(app: &AppHandle) {
    let a = app.clone();
    std::thread::spawn(move || page_offline(&a));
}

/// Упал процесс страницы (главный поток, обработчик WebView2): перезагрузить её чуть позже.
pub(crate) fn page_died(w: &WebviewWindow) {
    let w = w.clone();
    if w.label() == "main" && PLAYING.load(Ordering::Relaxed) {
        player::resume_later();
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        log(&format!("{}: reloading after a crash: {:?}", w.label(), w.reload()));
    });
}

/// Завершился сам браузер WebView2: обновился, упал или его закрыли в диспетчере задач. Окна уже не оживить —
/// программа перезапускает себя: на том же месте, в трее или нет, с музыкой, если она играла.
pub(crate) fn browser_died(app: &AppHandle) {
    static ONCE: AtomicBool = AtomicBool::new(false);
    if quitting() || ONCE.swap(true, Ordering::SeqCst) {
        return;
    }
    let (visible, playing) = (is_visible(app, "main"), PLAYING.load(Ordering::Relaxed));
    let a = app.clone();
    // не в обработчике WebView2: окно с сообщением и выход ждали бы сами себя
    std::thread::spawn(move || {
        // только что запустились — перезапуск, скорее всего, упадёт так же
        if uptime() < Duration::from_secs(60) {
            win32::message_box(&t("browserFailed"), false);
        } else if let Ok(exe) = std::env::current_exe() {
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("--restart");
            if !visible {
                cmd.arg("--hidden");
            }
            if playing {
                cmd.arg("--resume");
            }
            log(&format!("the browser process is gone, restarting: {:?}", cmd.spawn().map(|c| c.id())));
        }
        let a2 = a.clone();
        let _ = a.run_on_main_thread(move || quit(&a2));
    });
}

/// Пересоздать главное окно с новым процессом страницы: сохраняются видимость, место, адрес и музыка.
/// `show` — показать окно, даже если его не было на экране.
pub(crate) fn recreate_main(app: &AppHandle, show: bool) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let a = app.clone();
    // WebView2: окно, созданное прямо в главном потоке из обработчика, подвешивает цикл сообщений (см. open_settings)
    std::thread::spawn(move || {
        let (mut visible, mut minimized, mut url) = (show, false, home());
        if let Some(w) = a.get_webview_window("main") {
            minimized = !show && w.is_minimized().unwrap_or(false);
            visible = show || (w.is_visible().unwrap_or(false) && !minimized);
            url = w.url().ok().filter(url_policy::is_soundcloud).unwrap_or(url);
            if PLAYING.swap(false, Ordering::Relaxed) {
                player::resume_later();
            }
            window_state::save_window_state(&a);
            let _ = w.destroy();
        }
        RELOADED_BY_US.store(false, Ordering::Relaxed);
        for _ in 0..50 {
            if a.get_webview_window("main").is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Ok(mut t) = PAGE_TITLE.lock() {
            t.clear();
        }
        for attempt in 1..=3 {
            match create_main(&a, visible, url.as_str()) {
                Ok(()) => {
                    log(&format!("main window recreated (visible={visible}, minimized={minimized})"));
                    break;
                }
                Err(e) => log(&format!("main window recreate failed, attempt {attempt}: {e}")),
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        if minimized && let Some(h) = a.get_webview_window("main").and_then(|w| hwnd_of(&w)) {
            win32::show_minimized(h);
        }
        BUSY.store(false, Ordering::SeqCst);
        widget::update(&a);
    });
}
