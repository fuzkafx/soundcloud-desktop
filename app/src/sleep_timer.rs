//! Таймер сна: пауза через выбранное время или в конце трека.

#[allow(unused_imports)]
use crate::*;

pub(crate) const MINUTES: [u32; 5] = [15, 30, 45, 60, 90];

#[derive(Clone, Debug, PartialEq)]
enum Stop {
    At(Instant),
    /// ждём конца этого трека (адрес или название)
    AfterTrack(String),
}

static STOP: Mutex<Option<Stop>> = Mutex::new(None);

fn get() -> Option<Stop> {
    STOP.lock().ok().and_then(|s| s.clone())
}

fn set(stop: Option<Stop>) {
    if let Ok(mut s) = STOP.lock() {
        *s = stop;
    }
}

fn track(state: &Value) -> String {
    let url = state["url"].as_str().unwrap_or("");
    if url.is_empty() { state["title"].as_str().unwrap_or("").to_string() } else { url.to_string() }
}

pub(crate) fn start(minutes: u32) {
    log(&format!("sleep timer: {minutes} min"));
    set(Some(Stop::At(Instant::now() + Duration::from_secs(minutes as u64 * 60))));
}

pub(crate) fn after_track() {
    log("sleep timer: after this track");
    set(Some(Stop::AfterTrack(track(&player::state()))));
}

pub(crate) fn off() {
    set(None);
}

pub(crate) fn waits_for_track() -> bool {
    matches!(get(), Some(Stop::AfterTrack(_)))
}

pub(crate) fn active() -> bool {
    get().is_some()
}

/// Подпись для меню: «Осталось 12 мин» или «После этого трека»; None — таймер выключен.
pub(crate) fn left() -> Option<String> {
    Some(match get()? {
        Stop::At(at) => {
            let min = at.saturating_duration_since(Instant::now()).as_secs().div_ceil(60).max(1);
            t("sleepLeft").replace("{n}", &min.to_string())
        }
        Stop::AfterTrack(_) => t("sleepAfterTrack"),
    })
}

fn fire(app: &AppHandle) {
    set(None);
    log("sleep timer: pause");
    player::command(app, "pause", Value::Null);
}

/// Раз в секунду из сторожа.
pub(crate) fn tick(app: &AppHandle) {
    if matches!(get(), Some(Stop::At(at)) if Instant::now() >= at) {
        fire(app);
    }
}

/// Трек закончился: осталась последняя секунда или уже начался следующий.
fn track_ended(waiting: &str, state: &Value) -> bool {
    let (pos, dur) = (state["pos"].as_f64().unwrap_or(0.0), state["dur"].as_f64().unwrap_or(0.0));
    let now = track(state);
    (!now.is_empty() && now != waiting) || (dur > 0.0 && dur - pos <= 1.0)
}

pub(crate) fn on_state(app: &AppHandle, state: &Value) {
    let playing = state["playing"].as_bool().unwrap_or(false);
    if let Some(Stop::AfterTrack(waiting)) = get()
        && playing
        && track_ended(&waiting, state)
    {
        fire(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_track_is_noticed() {
        let s = |url: &str, pos: f64| json!({ "url": url, "pos": pos, "dur": 200.0 });
        assert!(!track_ended("a", &s("a", 100.0)));
        assert!(track_ended("a", &s("a", 199.0)));
        assert!(track_ended("a", &s("b", 0.0)));
        // длительность ещё неизвестна
        assert!(!track_ended("a", &json!({ "url": "a", "pos": 0, "dur": 0 })));
        assert_eq!(track(&json!({ "title": "Song" })), "Song");
    }
}
