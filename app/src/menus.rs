//! Что лежит в меню мини-плеера и значка в трее и что делают пункты.

#[allow(unused_imports)]
use crate::*;

/// Откуда открыли меню: чтобы вернуться из «Таймера сна».
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    Tray,
    Widget,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Act {
    Open,
    Settings,
    ToggleOnTop,
    ToggleLock,
    ToggleSize,
    HideWidget,
    ShowWidget,
    PlayPause,
    Next,
    Prev,
    Like,
    CopyLink,
    Reload,
    Update,
    Quit,
    /// страница «Таймер сна» и обратно; меню при этом не закрывается
    SleepPage(Place),
    Back(Place),
    Sleep(u32),
    SleepAfterTrack,
    SleepOff,
}

impl Act {
    /// Меню остаётся открытым и показывает другую страницу.
    pub(crate) fn next_page(self) -> Option<Vec<Item>> {
        match self {
            Act::SleepPage(from) => Some(sleep_items(from)),
            Act::Back(Place::Tray) => Some(tray_items()),
            Act::Back(Place::Widget) => Some(widget_items()),
            _ => None,
        }
    }
}

/// Пункт с подсказкой справа: горячая клавиша этого действия.
fn with_key(label: String, act: Act, hotkey: &str) -> Item {
    Item::Action { label, act, hint: hotkeys::hint(hotkey) }
}

fn action(label: String, act: Act) -> Item {
    Item::Action { label, act, hint: String::new() }
}

/// Лайк и таймер сна — одинаковые в обоих меню.
fn like_item(s: &Value) -> Option<Item> {
    s["hasLike"].as_bool().unwrap_or(false).then(|| Item::Check {
        label: t("likeTrack"),
        on: s["liked"].as_bool().unwrap_or(false),
        act: Act::Like,
        hint: hotkeys::hint("like"),
    })
}

fn sleep_item(from: Place) -> Item {
    Item::Page { label: t("sleepTimer"), act: Act::SleepPage(from), hint: sleep_timer::left().unwrap_or_default() }
}

pub(crate) fn widget_items() -> Vec<Item> {
    let s = store();
    let compact = s.str("widgetSize") == "compact";
    let mut items = vec![action(t("open"), Act::Open)];
    items.extend(like_item(&player::state()));
    items.push(sleep_item(Place::Widget));
    items.extend([
        Item::Separator,
        Item::Check { label: t("widgetOnTop"), on: s.bool("widgetOnTop"), act: Act::ToggleOnTop, hint: String::new() },
        Item::Check { label: t("widgetLock"), on: s.bool("widgetLock"), act: Act::ToggleLock, hint: String::new() },
        action(if compact { t("menuSizeNormal") } else { t("menuSizeCompact") }, Act::ToggleSize),
        action(t("widgetSettings"), Act::Settings),
        Item::Separator,
        with_key(t("hideWidget"), Act::HideWidget, "widget"),
    ]);
    items
}

pub(crate) fn tray_items() -> Vec<Item> {
    let s = player::state();
    let title = s["title"].as_str().unwrap_or("");
    let mut items = Vec::new();
    if !title.is_empty() {
        items.push(Item::Header(player::track_line(title, s["artist"].as_str().unwrap_or(""))));
        items.push(Item::Separator);
    }
    let playing = PLAYING.load(Ordering::Relaxed);
    items.extend([
        with_key(if playing { t("pause") } else { t("play") }, Act::PlayPause, "playPause"),
        with_key(t("next"), Act::Next, "next"),
        with_key(t("prev"), Act::Prev, "prev"),
    ]);
    items.extend(like_item(&s));
    if track_url(&s).is_some() {
        items.push(action(t("copyLink"), Act::CopyLink));
    }
    items.push(sleep_item(Place::Tray));
    items.extend([
        Item::Separator,
        action(t("open"), Act::Open),
        if widget::shown() { with_key(t("hideWidget"), Act::HideWidget, "widget") } else { with_key(t("showWidget"), Act::ShowWidget, "widget") },
        action(t("settings"), Act::Settings),
        action(t("reloadPage"), Act::Reload),
        Item::Separator,
    ]);
    if let Some(v) = updater::available() {
        items.push(action(t("updateTo").replace("{v}", &v), Act::Update));
    }
    items.push(action(t("quit"), Act::Quit));
    items
}

fn sleep_items(from: Place) -> Vec<Item> {
    let mut items = vec![Item::Back { label: t("sleepTimer"), act: Act::Back(from) }, Item::Separator];
    items.extend(sleep_timer::MINUTES.map(|m| action(t("sleepMinutes").replace("{n}", &m.to_string()), Act::Sleep(m))));
    items.push(Item::Check {
        label: t("sleepAfterTrack"),
        on: sleep_timer::waits_for_track(),
        act: Act::SleepAfterTrack,
        hint: String::new(),
    });
    if sleep_timer::active() {
        let hint = if sleep_timer::waits_for_track() { String::new() } else { sleep_timer::left().unwrap_or_default() };
        items.extend([Item::Separator, Item::Action { label: t("sleepOff"), act: Act::SleepOff, hint }]);
    }
    items
}

/// Адрес страницы трека без лишних параметров.
fn track_url(state: &Value) -> Option<String> {
    let mut u = Url::parse(state["url"].as_str()?).ok().filter(|u| url_policy::is_web(u) && url_policy::is_soundcloud(u))?;
    u.set_query(None);
    u.set_fragment(None);
    Some(u.to_string())
}

pub(crate) fn show_menu(app: &AppHandle, items: Vec<Item>) {
    menu::show(app, items, &widget::theme(app), &store().str("widgetAccent"));
}

/// Выбран пункт меню (вызывается в главном потоке).
pub(crate) fn menu_action(app: &AppHandle, act: Act) {
    match act {
        Act::Open => show_main(app),
        Act::Settings => open_settings(app, None),
        Act::ToggleOnTop => set_setting(app, "widgetOnTop", json!(!store().bool("widgetOnTop"))),
        Act::ToggleLock => set_setting(app, "widgetLock", json!(!store().bool("widgetLock"))),
        Act::ToggleSize => {
            let next = if store().str("widgetSize") == "compact" { "normal" } else { "compact" };
            set_setting(app, "widgetSize", json!(next));
        }
        Act::HideWidget => widget::dismiss(app),
        Act::ShowWidget => widget::show_by_user(app),
        Act::PlayPause => player::command(app, "play", Value::Null),
        Act::Next => player::command(app, "next", Value::Null),
        Act::Prev => player::command(app, "prev", Value::Null),
        Act::Like => player::command(app, "like", Value::Null),
        Act::CopyLink => {
            if let (Some(url), Some(h)) = (track_url(&player::state()), app.get_webview_window("main").and_then(|w| hwnd_of(&w)))
                && let Err(e) = win32::set_clipboard(h, &url)
            {
                log(&format!("copying the link failed: {e}"));
            }
        }
        Act::Reload => reload_page(app),
        Act::Update => {
            // ход обновления виден в настройках
            open_settings(app, Some("main"));
            updater::install(app);
        }
        Act::Quit => quit(app),
        Act::Sleep(minutes) => sleep_timer::start(minutes),
        Act::SleepAfterTrack => {
            if sleep_timer::waits_for_track() { sleep_timer::off() } else { sleep_timer::after_track() }
        }
        Act::SleepOff => sleep_timer::off(),
        Act::SleepPage(_) | Act::Back(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copied_link_is_clean() {
        let u = |s: &str| track_url(&json!({ "url": s }));
        assert_eq!(u("https://soundcloud.com/band/song?in=user/sets/x#t=1:00").as_deref(), Some("https://soundcloud.com/band/song"));
        assert_eq!(u("https://evil.example/x"), None);
        assert_eq!(u(""), None);
    }
}
