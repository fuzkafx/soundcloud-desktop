//! Мини-плеер: где стоит, когда виден, перетаскивание и прилипание, внешний вид.
//!
//! Место считаем в пикселях экрана и ставим через Windows напрямую: у мониторов бывает разный масштаб,
//! и «логические» координаты Tauri на границе двух экранов указывают не туда.

#[allow(unused_imports)]
use crate::*;

/// Отступ от краёв экрана и расстояние, с которого плеер прилипает к краю, логические пиксели.
const MARGIN: f64 = 8.0;
const SNAP: f64 = 24.0;
pub(crate) const CORNERS: [&str; 4] = ["tl", "tr", "bl", "br"];
/// «Прятать, если музыка не играет»: пауза короче этого — ещё не повод прятать.
const IDLE_AFTER: Duration = Duration::from_secs(5 * 60);

/// Плеер открыт пользователем вручную (из трея, клавишей, из настроек) — не прятать автоматически.
static MANUAL: AtomicBool = AtomicBool::new(false);
/// Плеер спрятал сам пользователь (крестик, «Скрыть мини-плеер»): не показывать снова, пока главное
/// окно не откроют или не спрячут.
static DISMISSED: AtomicBool = AtomicBool::new(false);
/// Плеер должен быть на экране (мы его показали и сами не прятали).
static SHOWN: AtomicBool = AtomicBool::new(false);
static HWND: AtomicIsize = AtomicIsize::new(0);
/// Программа на весь экран на том же мониторе (дескриптор окна, 0 — нет), и просьба показать плеер поверх неё.
static FULLSCREEN: AtomicIsize = AtomicIsize::new(0);
static OVER_FULLSCREEN: AtomicBool = AtomicBool::new(false);
/// Куда плеер последний раз поставили мы сами: такие перемещения не записываем как выбор пользователя.
static OURS: Mutex<[i32; 4]> = Mutex::new([0; 4]);
static MOVED_AT: Mutex<Option<Instant>> = Mutex::new(None);
static MOVE_WORKER: AtomicBool = AtomicBool::new(false);

// ---------- Геометрия (без Windows, проверяется тестами) ----------

/// Экран в пикселях: весь, без панели задач, масштаб. Прямоугольники — слева, сверху, ширина, высота.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    full: [i32; 4],
    work: [i32; 4],
    k: f64,
}

impl Screen {
    fn size(&self, logical: (f64, f64)) -> (i32, i32) {
        ((logical.0 * self.k).round() as i32, (logical.1 * self.k).round() as i32)
    }

    fn margin(&self) -> i32 {
        (MARGIN * self.k).round() as i32
    }

    fn holds(&self, r: [i32; 4]) -> bool {
        let (x, y) = (r[0] + r[2] / 2, r[1] + r[3] / 2);
        let f = self.full;
        x >= f[0] && x < f[0] + f[2] && y >= f[1] && y < f[1] + f[3]
    }
}

fn in_corner(s: &Screen, (w, h): (i32, i32), corner: &str) -> [i32; 4] {
    let ([l, t, ww, wh], m) = (s.work, s.margin());
    let x = if corner.ends_with('l') { l + m } else { l + ww - w - m };
    let y = if corner.starts_with('t') { t + m } else { t + wh - h - m };
    [x, y, w, h]
}

/// В каком углу стоит плеер (с точностью до округления).
fn corner_of(s: &Screen, r: [i32; 4]) -> Option<&'static str> {
    CORNERS.into_iter().find(|c| {
        let p = in_corner(s, (r[2], r[3]), c);
        (p[0] - r[0]).abs() <= 2 && (p[1] - r[1]).abs() <= 2
    })
}

/// Не выпускать за экран. Поверх панели задач стоять можно: некоторые держат плеер именно там.
fn keep_inside(s: &Screen, r: [i32; 4]) -> [i32; 4] {
    let f = s.full;
    [r[0].min(f[0] + f[2] - r[2]).max(f[0]), r[1].min(f[1] + f[3] - r[3]).max(f[1]), r[2], r[3]]
}

/// Подтянуть к близким краям рабочей области.
fn snapped(s: &Screen, r: [i32; 4]) -> [i32; 4] {
    let ([l, t, ww, wh], m, d) = (s.work, s.margin(), (SNAP * s.k) as i32);
    let [mut x, mut y, w, h] = r;
    if (x - l).abs() < d {
        x = l + m;
    } else if (l + ww - x - w).abs() < d {
        x = l + ww - w - m;
    }
    if (y - t).abs() < d {
        y = t + m;
    } else if (t + wh - y - h).abs() < d {
        y = t + wh - h - m;
    }
    [x, y, w, h]
}

/// Сохранённое место → прямоугольник на экране. `screens[0]` — основной экран.
/// Второе значение false, если нужного монитора сейчас нет: плеер встаёт в угол основного, а запись не трогаем —
/// монитор могли отключить на время.
fn restore(saved: &Value, screens: &[Screen], logical: (f64, f64)) -> Option<([i32; 4], bool)> {
    let main = screens.first()?;
    let corner = saved["corner"].as_str().filter(|c| CORNERS.contains(c));
    if saved.is_null() {
        return Some((in_corner(main, main.size(logical), "br"), true));
    }
    let found = screens.iter().find_map(|s| {
        let (w, h) = s.size(logical);
        let point = match (saved["px"].as_f64(), saved["py"].as_f64()) {
            (Some(x), Some(y)) => (x, y),
            // запись версии 2.4 и старше: логические пиксели
            _ => (saved["x"].as_f64()? * s.k, saved["y"].as_f64()? * s.k),
        };
        let r = [point.0.round() as i32, point.1.round() as i32, w, h];
        s.holds(r).then_some((s, r))
    });
    Some(match found {
        Some((s, r)) => (corner.map_or_else(|| keep_inside(s, r), |c| in_corner(s, (r[2], r[3]), c)), true),
        None => (in_corner(main, main.size(logical), corner.unwrap_or("br")), false),
    })
}

/// Размер поменялся, а плеер стоит в свободном месте: ближайший к краю экрана угол остаётся на месте.
fn resized(s: &Screen, r: [i32; 4], (w, h): (i32, i32)) -> [i32; 4] {
    let [l, t, ww, wh] = s.work;
    let right = r[0] + r[2] / 2 > l + ww / 2;
    let bottom = r[1] + r[3] / 2 > t + wh / 2;
    let x = if right { r[0] + r[2] - w } else { r[0] };
    let y = if bottom { r[1] + r[3] - h } else { r[1] };
    keep_inside(s, [x, y, w, h])
}

// ---------- Место на экране ----------

/// Логический размер окна: карточка + 4px прозрачного поля с каждой стороны, с учётом масштаба.
fn logical_size() -> (f64, f64) {
    let (w, h) = if store().str("widgetSize") == "compact" { (320.0, 72.0) } else { (384.0, 116.0) };
    // границы на случай испорченного settings.json: окно нулевого размера не создаётся
    let k = (store().num("widgetScale", 100.0) / 100.0).clamp(0.5, 2.0);
    ((w * k).round(), (h * k).round())
}

/// Все экраны, основной — первый.
fn screens(app: &AppHandle) -> Vec<Screen> {
    let main = app.primary_monitor().ok().flatten().map(|m| (m.position().x, m.position().y));
    let mut list: Vec<Screen> = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let (p, s, wa) = (m.position(), m.size(), m.work_area());
            Screen {
                full: [p.x, p.y, s.width as i32, s.height as i32],
                work: [wa.position.x, wa.position.y, wa.size.width as i32, wa.size.height as i32],
                k: m.scale_factor(),
            }
        })
        .collect();
    list.sort_by_key(|s| main != Some((s.full[0], s.full[1])));
    list
}

fn hwnd() -> Option<isize> {
    Some(HWND.load(Ordering::Relaxed)).filter(|h| *h != 0)
}

fn rect() -> Option<[i32; 4]> {
    hwnd().and_then(win32::rect)
}

fn move_to(r: [i32; 4]) {
    let Some(h) = hwnd() else { return };
    if let Ok(mut o) = OURS.lock() {
        *o = r;
    }
    if win32::rect(h) != Some(r) {
        win32::set_rect(h, r);
    }
}

/// Поставить плеер туда, где он должен стоять по настройкам.
pub(crate) fn place(app: &AppHandle) {
    if let Some((r, _)) = restore(&store().get("widgetPos"), &screens(app), logical_size()) {
        move_to(r);
    }
}

/// Поставить и через мгновение проверить: переехав на экран с другим масштабом, окно само меняет себе размер.
fn place_and_check(app: &AppHandle) {
    place(app);
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        let a2 = a.clone();
        let _ = a.run_on_main_thread(move || {
            if !win32::mouse_down() {
                place(&a2);
            }
        });
    });
}

fn save_place(s: &Screen, r: [i32; 4], corner: Option<&str>) {
    store().set(
        "widgetPos",
        json!({
            // x, y — для версий до 2.5
            "x": (r[0] as f64 / s.k).round() as i64, "y": (r[1] as f64 / s.k).round() as i64,
            "px": r[0], "py": r[1], "corner": corner,
        }),
    );
}

/// Экран, на котором стоит это окно или этот прямоугольник; если ни на каком — основной.
fn screen_of(app: &AppHandle, r: Option<[i32; 4]>) -> Option<Screen> {
    let all = screens(app);
    r.and_then(|r| all.iter().find(|s| s.holds(r)).copied()).or_else(|| all.first().copied())
}

/// Угол, выбранный в настройках: на том экране, где открыто окно настроек.
pub(crate) fn set_corner(app: &AppHandle, corner: &str) {
    if !CORNERS.contains(&corner) {
        return;
    }
    let settings = app.get_webview_window("settings").and_then(|w| hwnd_of(&w)).and_then(win32::rect);
    let Some(s) = screen_of(app, settings.or_else(rect)) else { return };
    let r = in_corner(&s, s.size(logical_size()), corner);
    save_place(&s, r, Some(corner));
    place_and_check(app);
    settings_changed(app);
}

pub(crate) fn reset_place(app: &AppHandle) {
    store().set("widgetPos", Value::Null);
    place_and_check(app);
    settings_changed(app);
}

/// Угол, в котором плеер стоит сейчас (для настроек); null — в свободном месте.
fn current_corner(app: &AppHandle) -> Value {
    let saved = store().get("widgetPos");
    if let Some(c) = saved["corner"].as_str() {
        return json!(c);
    }
    if saved.is_null() {
        return json!("br");
    }
    rect().and_then(|r| screen_of(app, Some(r)).and_then(|s| corner_of(&s, r))).map_or(Value::Null, |c| json!(c))
}

/// Окно сдвинулось. Записываем только то, что сделал человек: тащит мышью.
fn moved(app: &AppHandle) {
    if rect() == OURS.lock().ok().map(|o| *o) || !win32::mouse_down() {
        return;
    }
    if let Ok(mut m) = MOVED_AT.lock() {
        *m = Some(Instant::now());
    }
    if MOVE_WORKER.swap(true, Ordering::SeqCst) {
        return;
    }
    let a = app.clone();
    std::thread::spawn(move || {
        // ждём, пока отпустят кнопку и окно постоит на месте
        while win32::mouse_down() || MOVED_AT.lock().ok().and_then(|m| *m).is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            std::thread::sleep(Duration::from_millis(50));
        }
        MOVE_WORKER.store(false, Ordering::SeqCst);
        let a2 = a.clone();
        let _ = a.run_on_main_thread(move || dropped(&a2));
    });
}

/// Перетаскивание закончилось: прилипание к краям и запись места.
fn dropped(app: &AppHandle) {
    let Some(mut r) = rect() else { return };
    let Some(s) = screen_of(app, Some(r)) else { return };
    // размер под масштаб этого экрана: окно могли перетащить с другого
    (r[2], r[3]) = s.size(logical_size());
    r = keep_inside(&s, r);
    let mut corner = None;
    if store().bool("widgetSnap") {
        r = snapped(&s, r);
        corner = corner_of(&s, r);
    }
    save_place(&s, r, corner);
    place_and_check(app);
    settings_changed(app);
}

// ---------- Когда виден ----------

pub(crate) fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

/// Главное окно открыли или спрятали: прежнее «Скрыть мини-плеер» больше не действует.
pub(crate) fn forget_dismissal() {
    DISMISSED.store(false, Ordering::Relaxed);
}

/// Музыка не играет, и давно: только что нажатая пауза плеер не прячет.
fn idle() -> bool {
    if PLAYING.load(Ordering::Relaxed) {
        return false;
    }
    !HAS_TITLE.load(Ordering::Relaxed) || player::quiet_for().is_none_or(|d| d >= IDLE_AFTER)
}

/// Нужен ли мини-плеер сейчас.
fn wanted(app: &AppHandle) -> bool {
    if FULLSCREEN.load(Ordering::Relaxed) != 0 && !OVER_FULLSCREEN.load(Ordering::Relaxed) {
        return false;
    }
    if MANUAL.load(Ordering::Relaxed) {
        return true;
    }
    if DISMISSED.load(Ordering::Relaxed) {
        return false;
    }
    let Some(main) = app.get_webview_window("main") else { return shown() };
    let visible = main.is_visible().unwrap_or(false);
    let minimized = visible && main.is_minimized().unwrap_or(false);
    let s = store();
    let want = (!visible && s.bool("widgetOnTray")) || (minimized && s.bool("widgetOnMinimize"));
    want && !(s.bool("widgetHideIdle") && idle())
}

/// Показать или спрятать, если пора.
pub(crate) fn update(app: &AppHandle) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || match (wanted(&a), shown()) {
        (true, false) => show(&a),
        (false, true) => hide(&a),
        _ => {}
    });
}

fn show(app: &AppHandle) {
    let Some(w) = app.get_webview_window("widget") else { return };
    let Some(h) = hwnd() else { return };
    SHOWN.store(true, Ordering::Relaxed);
    let on_top = store().bool("widgetOnTop");
    webview_tuning::set_visible(&w, true);
    place_and_check(app);
    win32::make_tool_window(h, on_top);
    win32::show_no_activate(h, on_top);
    let _ = app.emit_to("widget", "config", config(app));
    send_state(app);
    settings_changed(app);
    log("widget shown");
}

fn hide(app: &AppHandle) {
    SHOWN.store(false, Ordering::Relaxed);
    if let Some(h) = hwnd() {
        win32::hide(h);
    }
    if let Some(w) = app.get_webview_window("widget") {
        // спрятанный плеер не рисуется и не занимает процессор
        webview_tuning::set_visible(&w, false);
    }
    settings_changed(app);
    log("widget hidden");
}

/// Показать по просьбе человека: остаётся на экране, пока его не скроют.
pub(crate) fn show_by_user(app: &AppHandle) {
    MANUAL.store(true, Ordering::Relaxed);
    DISMISSED.store(false, Ordering::Relaxed);
    OVER_FULLSCREEN.store(true, Ordering::Relaxed);
    update(app);
}

/// Спрятать по просьбе человека (крестик, меню, клавиша).
pub(crate) fn dismiss(app: &AppHandle) {
    MANUAL.store(false, Ordering::Relaxed);
    DISMISSED.store(true, Ordering::Relaxed);
    OVER_FULLSCREEN.store(false, Ordering::Relaxed);
    update(app);
}

pub(crate) fn toggle(app: &AppHandle) {
    if shown() { dismiss(app) } else { show_by_user(app) }
}

/// Состояние плеера → окну мини-плеера. Спрятанному не шлём: он не должен рисовать.
pub(crate) fn send_state(app: &AppHandle) {
    if shown()
        && let Some(s) = player::shown_state()
    {
        let _ = app.emit_to("widget", "state", s);
    }
}

// ---------- Внешний вид ----------

pub(crate) fn theme(app: &AppHandle) -> String {
    match store().str("widgetTheme").as_str() {
        "auto" => if system_dark(app) { "dark" } else { "light" }.into(),
        other => other.to_string(),
    }
}

pub(crate) fn config(app: &AppHandle) -> Value {
    let s = store();
    json!({
        "lang": lang(), "strings": dict()[lang()],
        "size": s.str("widgetSize"), "theme": theme(app), "accent": s.str("widgetAccent"),
        "opacity": s.get("widgetOpacity"), "scale": s.get("widgetScale"),
        "showVolume": s.bool("widgetShowVolume"), "showExtra": s.bool("widgetShowExtra"), "lock": s.bool("widgetLock"),
        "dim": if s.bool("widgetDimIdle") { s.num("widgetDimLevel", 60.0) } else { 0.0 },
    })
}

/// Для страницы настроек: виден ли плеер и в каком углу стоит.
pub(crate) fn status(app: &AppHandle) -> Value {
    json!({ "config": config(app), "visible": shown(), "corner": current_corner(app) })
}

/// Настройка плеера поменялась.
pub(crate) fn apply(app: &AppHandle, key: &str) {
    if key == "widgetSize" || key == "widgetScale" {
        let saved = store().get("widgetPos");
        let free = !saved.is_null() && saved["corner"].is_null();
        let on_its_screen = restore(&saved, &screens(app), logical_size()).is_some_and(|(_, found)| found);
        if free
            && on_its_screen
            && let Some(r) = rect()
            && let Some(s) = screen_of(app, Some(r))
        {
            save_place(&s, resized(&s, r, s.size(logical_size())), None);
        }
        place_and_check(app);
    }
    if key == "widgetOnTop"
        && let Some(h) = hwnd()
    {
        win32::make_tool_window(h, store().bool("widgetOnTop"));
    }
    let _ = app.emit_to("widget", "config", config(app));
    update(app);
}

pub(crate) fn create(app: &AppHandle) -> tauri::Result<()> {
    let (w, h) = logical_size();
    let on_top = store().bool("widgetOnTop");
    let win = WebviewWindowBuilder::new(app, "widget", WebviewUrl::App("widget.html".into()))
        .title("SoundCloud mini player")
        .inner_size(w, h)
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
            dismiss(&a);
        }
        WindowEvent::Moved(_) => moved(&a),
        _ => {}
    });
    if let Some(h) = hwnd_of(&win) {
        win32::make_tool_window(h, on_top);
        HWND.store(h, Ordering::Relaxed);
    }
    webview_tuning::set_visible(&win, false);
    place(app);
    Ok(())
}

// ---------- Сторож ----------

/// Что было на прошлой проверке (раз в 300 мс, из start_watchdog).
#[derive(Default)]
pub(crate) struct Watch {
    ticks: u32,
    was_desktop: bool,
    /// плеер временно поднят поверх всех окон, пока на переднем плане рабочий стол
    raised: bool,
    /// плеер уже возвращали на прошлой проверке: серия попыток пишется в журнал один раз
    restoring: bool,
    /// окно на весь экран, замеченное на прошлой проверке
    fullscreen: isize,
}

/// - Win+D кладёт рабочий стол поверх обычных окон. Пока рабочий стол на переднем плане, мини-плеер
///   поднимается поверх, даже если «Поверх всех окон» выключено, а потом возвращается в обычный режим.
///   Если Windows всё же свернула или спрятала плеер — возвращаем его, не забирая фокус;
/// - игра или видео на весь экран — плеер прячется, потом возвращается;
/// - долгая пауза — прячется («Прятать, если музыка не играет»).
pub(crate) fn watch(app: &AppHandle, st: &mut Watch) {
    let Some(h) = hwnd() else { return };
    st.ticks = st.ticks.wrapping_add(1);

    let seen = if store().bool("widgetHideFullscreen") { win32::fullscreen_near(h, FULLSCREEN.load(Ordering::Relaxed)) } else { 0 };
    // верим только второй проверке подряд: при переключении окон чужое окно на миг закрывает экран
    if seen == st.fullscreen && FULLSCREEN.swap(seen, Ordering::Relaxed) != seen {
        if seen == 0 {
            OVER_FULLSCREEN.store(false, Ordering::Relaxed);
        }
        update(app);
    }
    st.fullscreen = seen;
    if st.ticks.is_multiple_of(20) && shown() && store().bool("widgetHideIdle") {
        update(app);
    }

    let class = win32::foreground().1;
    let desktop = class == "WorkerW" || class == "Progman";
    let lost = shown() && win32::needs_restore(h, desktop);
    if lost && !st.restoring {
        log(&format!("widget restored (desktop={desktop})"));
    }
    st.restoring = lost;
    if lost {
        let _ = app.run_on_main_thread(move || {
            if shown() {
                win32::show_no_activate(h, store().bool("widgetOnTop") || desktop);
            }
        });
    }
    if desktop == st.was_desktop {
        return;
    }
    st.was_desktop = desktop;
    let was_raised = std::mem::replace(&mut st.raised, desktop && !store().bool("widgetOnTop"));
    if !shown() || !(desktop || was_raised) {
        return;
    }
    let _ = app.run_on_main_thread(move || {
        if desktop {
            win32::raise_topmost(h);
        } else if !store().bool("widgetOnTop") {
            win32::drop_topmost(h);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f64, f64) = (384.0, 116.0);
    /// 1920×1080 с панелью задач снизу
    const MAIN: Screen = Screen { full: [0, 0, 1920, 1080], work: [0, 0, 1920, 1032], k: 1.0 };
    /// второй экран слева, масштаб 150%
    const LEFT: Screen = Screen { full: [-2560, 0, 2560, 1440], work: [-2560, 0, 2560, 1368], k: 1.5 };

    #[test]
    fn first_run_puts_the_player_in_the_bottom_right_corner() {
        assert_eq!(restore(&Value::Null, &[MAIN, LEFT], SIZE), Some(([1528, 908, 384, 116], true)));
        assert_eq!(restore(&Value::Null, &[], SIZE), None);
    }

    #[test]
    fn a_corner_follows_the_screen_and_its_scale() {
        let saved = json!({ "px": -2000, "py": 20, "corner": "tl" });
        assert_eq!(restore(&saved, &[MAIN, LEFT], SIZE), Some(([-2548, 12, 576, 174], true)));
    }

    #[test]
    fn a_missing_monitor_falls_back_without_forgetting() {
        let saved = json!({ "px": -2000, "py": 20, "corner": "tl" });
        assert_eq!(restore(&saved, &[MAIN], SIZE), Some(([8, 8, 384, 116], false)));
    }

    #[test]
    fn a_place_saved_by_an_older_version_is_understood() {
        assert_eq!(restore(&json!({ "x": 100, "y": 200 }), &[MAIN, LEFT], SIZE), Some(([100, 200, 384, 116], true)));
        assert_eq!(restore(&json!({ "x": -1000, "y": 200 }), &[MAIN, LEFT], SIZE), Some(([-1500, 300, 576, 174], true)));
    }

    #[test]
    fn edges_attract_the_player() {
        assert_eq!(snapped(&MAIN, [15, 500, 384, 116]), [8, 500, 384, 116]);
        let r = snapped(&MAIN, [1530, 900, 384, 116]);
        assert_eq!((r, corner_of(&MAIN, r)), ([1528, 908, 384, 116], Some("br")));
        assert_eq!(corner_of(&MAIN, [600, 500, 384, 116]), None);
    }

    #[test]
    fn resizing_keeps_the_nearest_corner() {
        assert_eq!(resized(&MAIN, [1400, 800, 384, 116], (320, 72)), [1464, 844, 320, 72]);
        assert_eq!(resized(&MAIN, [50, 50, 320, 72], (384, 116)), [50, 50, 384, 116]);
    }
}
