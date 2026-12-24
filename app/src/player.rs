//! Разговор со страницей SoundCloud: команды плеера и состояние, которое она присылает (inject/player.js).

#[allow(unused_imports)]
use crate::*;

/// Последнее состояние плеера от страницы.
static STATE: Mutex<Value> = Mutex::new(Value::Null);
/// Плеер страницы загрузился и понимает команды.
static READY: AtomicBool = AtomicBool::new(false);
/// Команды, нажатые до загрузки страницы: выполнятся, когда плеер появится.
static QUEUE: Mutex<Vec<(Instant, String, Value)>> = Mutex::new(Vec::new());
const QUEUE_LEN: usize = 8;
const QUEUE_LIFE: Duration = Duration::from_secs(90);
/// Включить музыку, когда страница загрузится: когда попросили и сам ли человек (или настройка и перезапуск).
static RESUME: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
const RESUME_LIFE: Duration = Duration::from_secs(120);
/// Последний раз, когда музыка играла.
static PLAYED_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// С какого момента браузер говорит, что сети нет.
static NO_NETWORK_SINCE: Mutex<Option<Instant>> = Mutex::new(None);
/// Короткий обрыв (спящий режим, смена Wi-Fi) страницу не меняет.
const NO_NETWORK_FOR: Duration = Duration::from_secs(15);
/// Последнее состояние, попавшее в журнал: какой трек (по адресу) и играет ли.
static LOGGED: Mutex<(String, bool)> = Mutex::new((String::new(), false));

/// Страница начала загружаться: прежний плеер больше не отвечает.
pub(crate) fn page_loading() {
    READY.store(false, Ordering::Relaxed);
}

pub(crate) fn state() -> Value {
    STATE.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Состояние для своих окон; None — страница ещё ничего не сообщала.
pub(crate) fn shown_state() -> Option<Value> {
    let mut s = state();
    let offline = OFFLINE.load(Ordering::Relaxed);
    if !s.is_object() {
        if !offline {
            return None;
        }
        s = json!({});
    }
    if offline {
        s["offline"] = json!(true);
        s["playing"] = json!(false);
    }
    Some(s)
}

/// Сколько времени музыка не играет; None — с запуска программы ещё не играла.
pub(crate) fn quiet_for() -> Option<Duration> {
    PLAYED_AT.lock().ok().and_then(|p| p.map(|t| t.elapsed()))
}

/// Включить музыку после загрузки страницы (настройка, перезапуск после сбоя).
pub(crate) fn resume_later() {
    if let Ok(mut r) = RESUME.lock() {
        *r = Some((Instant::now(), false));
    }
}

/// Команда нажата, а страница ещё не готова.
fn remember(name: &str, arg: Value) {
    match name {
        "play" | "resume" | "pause" => {
            if let Ok(mut r) = RESUME.lock() {
                // второе нажатие «играть» отменяет первое, но не автоматическое продолжение
                let cancel = name == "pause" || (name == "play" && matches!(*r, Some((_, true))));
                *r = if cancel { None } else { Some((Instant::now(), true)) };
            }
        }
        _ => {
            if let Ok(mut q) = QUEUE.lock()
                && q.len() < QUEUE_LEN
            {
                q.push((Instant::now(), name.to_string(), arg));
            }
        }
    }
}

fn send(app: &AppHandle, name: &str, arg: &Value) {
    if let Some(w) = app.get_webview_window("main") {
        let js = format!("window.__scd&&window.__scd.cmd({},{arg})", json!(name));
        if let Err(e) = w.eval(&js) {
            log(&format!("eval failed: {e}"));
        }
    }
}

/// Команда странице SoundCloud: window.__scd.cmd(name, arg) из inject/player.js.
pub(crate) fn command(app: &AppHandle, name: &str, arg: Value) {
    if READY.load(Ordering::Relaxed) {
        return send(app, name, &arg);
    }
    // «sync» шлёт сам мини-плеер при запуске; загрузившись, страница всё расскажет сама
    if name != "sync" {
        remember(name, arg);
        load_deferred(app);
    }
}

/// Открыть адрес SoundCloud в главном окне, не прерывая музыку: переходом внутри сайта.
pub(crate) fn go(app: &AppHandle, url: &Url) {
    show_main(app);
    if READY.load(Ordering::Relaxed) {
        send(app, "go", &json!(url.as_str()));
    } else if let Some(w) = app.get_webview_window("main") {
        let _ = w.navigate(url.clone());
    }
}

/// Выполнить то, что нажимали, пока страница грузилась.
fn catch_up(app: &AppHandle) {
    let queued: Vec<_> = QUEUE.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
    if queued.is_empty() {
        return;
    }
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(800));
        for (at, name, arg) in queued {
            if at.elapsed() < QUEUE_LIFE {
                send(&a, &name, &arg);
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    });
}

fn resume_if_asked(app: &AppHandle, playing: bool) {
    let Some((at, _)) = RESUME.lock().ok().and_then(|mut r| r.take()) else { return };
    // просили давно (сайт долго не открывался): музыка внезапно не включается
    if playing || at.elapsed() > RESUME_LIFE {
        return;
    }
    log("resuming playback");
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(800));
        send(&a, "resume", &Value::Null);
    });
}

/// Окно входа или оплаты открыто: главную страницу под ним не трогаем.
pub(crate) fn popup_open(app: &AppHandle) -> bool {
    app.webview_windows().keys().any(|l| l.starts_with("popup-"))
}

/// Есть ли сеть по словам браузера. Играющий трек доигрывает из буфера — его не прерываем.
fn watch_network(app: &AppHandle, online: bool, playing: bool) {
    let Ok(mut since) = NO_NETWORK_SINCE.lock() else { return };
    if online || playing {
        *since = None;
        if OFFLINE.swap(false, Ordering::Relaxed) {
            log("page is responding again");
        }
        return;
    }
    let started = *since.get_or_insert_with(Instant::now);
    if started.elapsed() >= NO_NETWORK_FOR && !OFFLINE.load(Ordering::Relaxed) && !popup_open(app) {
        let a = app.clone();
        std::thread::spawn(move || watchdog::page_offline(&a));
    }
}

/// Состояние плеера от страницы.
pub(crate) fn event(app: &AppHandle, state: Value) {
    let playing = state["playing"].as_bool().unwrap_or(false);
    let title = state["title"].as_str().unwrap_or("");
    let artist = state["artist"].as_str().unwrap_or("");
    let d = &state["diag"];
    if let Ok(mut b) = LAST_BEAT.lock() {
        *b = Some(Instant::now());
    }
    RELOADED_BY_US.store(false, Ordering::Relaxed);
    watch_network(app, state["online"].as_bool() != Some(false), playing);
    if playing && let Ok(mut p) = PLAYED_AT.lock() {
        *p = Some(Instant::now());
    }

    // в журнал — смена трека или паузы и отметка раз в минуту, а не каждая секунда. Что именно играет, не пишем:
    // журнал прикладывают к сообщениям об ошибках
    let track = state["url"].as_str().unwrap_or("");
    let changed = LOGGED
        .lock()
        .map(|mut last| {
            let changed = last.0 != track || last.1 != playing;
            if changed {
                *last = (track.to_string(), playing);
            }
            changed
        })
        .unwrap_or(false);
    if changed || d["beat"].as_u64().unwrap_or(0) % 60 == 0 {
        log(&format!(
            "state beat={} gap={}ms hidden={} mainVisible={} playing={playing} title={} pos={:.0}/{:.0} vol={} blocked={}",
            d["beat"],
            d["maxGap"],
            d["hidden"],
            is_visible(app, "main"),
            !title.is_empty(),
            state["pos"].as_f64().unwrap_or(0.0),
            state["dur"].as_f64().unwrap_or(0.0),
            state["volume"],
            BLOCKED_COUNT.load(Ordering::Relaxed)
        ));
    }

    // плеер на странице появляется позже самой страницы; без входа и истории трека в нём может не быть вовсе
    let ready = state["ready"].as_bool() == Some(true) && (!title.is_empty() || d["uptime"].as_u64().unwrap_or(0) > 8000);
    if ready && !READY.swap(true, Ordering::Relaxed) {
        log("player is ready");
        catch_up(app);
    }
    if ready && !title.is_empty() {
        resume_if_asked(app, playing);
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

    let tip = if title.is_empty() { "SoundCloud".to_string() } else { track_line(title, artist) };
    let tip: String = tip.chars().take(127).collect();
    if let Ok(mut cur) = TOOLTIP.lock()
        && *cur != tip
        && let Some(tray) = app.tray_by_id("main")
    {
        let _ = tray.set_tooltip(Some(&tip));
        *cur = tip;
    }

    let play_changed = PLAYING.swap(playing, Ordering::Relaxed) != playing;
    if play_changed {
        let _ = app.run_on_main_thread(move || win32::thumbar_set_playing(playing));
    }
    let title_changed = HAS_TITLE.swap(!title.is_empty(), Ordering::Relaxed) == title.is_empty();
    sleep_timer::on_state(app, &state);
    if let Ok(mut s) = STATE.lock() {
        *s = state;
    }
    share(app);
    if play_changed || title_changed {
        widget::update(app); // «Прятать, если музыка не играет»
    }
}

/// Разослать состояние: мини-плеер, настройки, Discord, медиапанель Windows.
pub(crate) fn share(app: &AppHandle) {
    let Some(s) = shown_state() else { return };
    widget::send_state(app);
    if app.get_webview_window("settings").is_some() {
        let _ = app.emit_to("settings", "state", &s);
    }
    discord::update(&s);
    media::update(&s);
}

pub(crate) fn track_line(title: &str, artist: &str) -> String {
    if artist.is_empty() { title.to_string() } else { format!("{title} — {artist}") }
}
