//! Глобальные горячие клавиши (applyHotkeys в Electron-версии).
//! Сочетания в settings.json — в формате Electron: "Ctrl+Alt+P", "Ctrl+Shift+Alt+M", "Ctrl+Alt+Right".

use std::{str::FromStr, sync::Mutex};

use serde_json::Value;
use tauri::{AppHandle, Wry, plugin::TauriPlugin};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::log;

pub const ACTIONS: [&str; 6] = ["playPause", "next", "prev", "volUp", "volDown", "mute"];

/// Зарегистрированные сочетания: id сочетания → действие.
static BOUND: Mutex<Vec<(u32, &'static str)>> = Mutex::new(Vec::new());
/// Действия, чьи сочетания заняты другой программой (показываются в настройках).
static FAILED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

pub fn plugin() -> TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            let id = shortcut.id();
            let act = BOUND.lock().ok().and_then(|b| b.iter().find(|(i, _)| *i == id).map(|(_, a)| *a));
            if let Some(act) = act {
                crate::hotkey_action(app, act);
            }
        })
        .build()
}

/// Имя клавиши из Electron Accelerator → имя кода клавиши (W3C UI Events code).
fn key_code(k: &str) -> Option<Code> {
    let low = k.to_ascii_lowercase();
    let b = low.as_bytes();
    let name = match low.as_str() {
        "up" | "arrowup" => "ArrowUp".to_string(),
        "down" | "arrowdown" => "ArrowDown".into(),
        "left" | "arrowleft" => "ArrowLeft".into(),
        "right" | "arrowright" => "ArrowRight".into(),
        "space" => "Space".into(),
        "esc" | "escape" => "Escape".into(),
        "enter" | "return" => "Enter".into(),
        "tab" => "Tab".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        "insert" => "Insert".into(),
        "delete" => "Delete".into(),
        "backspace" => "Backspace".into(),
        "mediaplaypause" => "MediaPlayPause".into(),
        "medianexttrack" => "MediaTrackNext".into(),
        "mediaprevioustrack" => "MediaTrackPrevious".into(),
        "mediastop" => "MediaStop".into(),
        "volumeup" => "AudioVolumeUp".into(),
        "volumedown" => "AudioVolumeDown".into(),
        "volumemute" => "AudioVolumeMute".into(),
        _ if b.len() == 1 && b[0].is_ascii_lowercase() => format!("Key{}", low.to_ascii_uppercase()),
        _ if b.len() == 1 && b[0].is_ascii_digit() => format!("Digit{low}"),
        _ if b.len() == 4 && low.starts_with("num") && b[3].is_ascii_digit() => format!("Numpad{}", &low[3..]),
        _ if b.len() >= 2 && b[0] == b'f' && low[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => format!("F{}", &low[1..]),
        _ => return None,
    };
    Code::from_str(&name).ok()
}

pub fn parse(accel: &str) -> Option<Shortcut> {
    let mut mods = Modifiers::empty();
    let mut code = None;
    for part in accel.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => mods |= Modifiers::CONTROL,
            "alt" | "option" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "super" | "meta" | "win" | "cmd" | "command" => mods |= Modifiers::SUPER,
            _ if code.is_none() => code = Some(key_code(part)?),
            _ => return None, // две основные клавиши
        }
    }
    Some(Shortcut::new(if mods.is_empty() { None } else { Some(mods) }, code?))
}

/// Снять все сочетания (на время записи нового сочетания в настройках).
pub fn pause(app: &AppHandle) {
    let _ = app.global_shortcut().unregister_all();
    if let Ok(mut b) = BOUND.lock() {
        b.clear();
    }
}

/// Зарегистрировать сочетания заново. `keys` — сохранённые сочетания; пустая строка — сочетание убрано.
pub fn apply(app: &AppHandle, enabled: bool, keys: &Value) {
    pause(app);
    let defaults = crate::settings::default_hotkeys();
    let (mut bound, mut failed) = (Vec::new(), Vec::new());
    if enabled {
        for act in ACTIONS {
            let accel = keys.get(act).or_else(|| defaults.get(act)).and_then(Value::as_str).unwrap_or("");
            if accel.is_empty() {
                continue;
            }
            let Some(sc) = parse(accel) else {
                log(&format!("hotkey {act}: can't parse {accel:?}"));
                failed.push(act);
                continue;
            };
            let id = sc.id();
            match app.global_shortcut().register(sc) {
                Ok(()) => bound.push((id, act)),
                Err(e) => {
                    log(&format!("hotkey {act} ({accel}) not registered: {e}"));
                    failed.push(act);
                }
            }
        }
    }
    if let Ok(mut b) = BOUND.lock() {
        *b = bound;
    }
    if let Ok(mut f) = FAILED.lock() {
        *f = failed;
    }
}

pub fn failed() -> Vec<&'static str> {
    FAILED.lock().map(|f| f.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn electron_accelerators_parse() {
        assert_eq!(parse("Ctrl+Alt+P"), Some(Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyP)));
        assert_eq!(parse("Ctrl+Alt+Right"), Some(Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::ArrowRight)));
        assert_eq!(
            parse("Ctrl+Shift+Alt+M"),
            Some(Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT | Modifiers::ALT), Code::KeyM))
        );
        assert_eq!(parse("F9"), Some(Shortcut::new(None, Code::F9)));
        assert_eq!(parse("Alt+num5"), Some(Shortcut::new(Some(Modifiers::ALT), Code::Numpad5)));
        assert_eq!(parse("Ctrl+7"), Some(Shortcut::new(Some(Modifiers::CONTROL), Code::Digit7)));
        assert_eq!(parse("Ctrl+Space"), Some(Shortcut::new(Some(Modifiers::CONTROL), Code::Space)));
    }

    #[test]
    fn bad_accelerators_are_rejected() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("Ctrl+Alt"), None);
        assert_eq!(parse("Ctrl+P+Q"), None);
        assert_eq!(parse("Ctrl+Nonsense"), None);
    }
}
