//! Настройки в %APPDATA%\SoundCloud Desktop\settings.json — тот же файл и формат, что у Electron-версии (src/settings.js).
//! Неизвестные ключи из файла сохраняются, чтобы откат на старую версию ничего не терял.

use std::{
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde_json::{Map, Value, json};

/// Глобальные горячие клавиши (формат Electron Accelerator).
pub fn default_hotkeys() -> Value {
    json!({
        "playPause": "Ctrl+Alt+P",
        "next": "Ctrl+Alt+Right",
        "prev": "Ctrl+Alt+Left",
        "volUp": "Ctrl+Alt+Up",
        "volDown": "Ctrl+Alt+Down",
        "mute": "Ctrl+Shift+Alt+M",
    })
}

fn defaults() -> Map<String, Value> {
    let v = json!({
        "language": "auto",        // auto | ru | en
        "closeToTray": true,
        "autostart": false,
        "autostartHidden": true,
        "discord": true,
        "hotkeysEnabled": true,
        "hotkeys": default_hotkeys(),
        "checkUpdates": true,
        "resumeOnStart": false,

        "widgetOnTray": true,
        "widgetOnMinimize": false,
        "widgetOnTop": true,
        "widgetHideIdle": false,
        "widgetLock": false,
        "widgetSnap": true,
        "widgetShowVolume": true,
        "widgetShowExtra": false,
        "widgetSize": "normal",    // normal | compact
        "widgetTheme": "dark",     // dark | light | auto | art
        "widgetAccent": "#ff5500",
        "widgetOpacity": 96,       // 50..100
        "widgetScale": 100,        // 80..130
        "widgetDimIdle": false,
        "widgetDimLevel": 60,      // 40..90
        "widgetPos": null,
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

pub struct Store {
    path: PathBuf,
    data: Mutex<Map<String, Value>>,
    generation: AtomicU64,
    /// отложенная запись и запись перед выходом не должны писать временный файл одновременно
    saving: Mutex<()>,
}

static STORE: OnceLock<Store> = OnceLock::new();

/// Загрузить один раз при старте.
pub fn init(dir: PathBuf) -> &'static Store {
    STORE.get_or_init(|| {
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        let mut data = defaults();
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(Value::Object(saved)) = serde_json::from_str::<Value>(&text)
        {
            data.extend(saved);
        }
        Store { path, data: Mutex::new(data), generation: AtomicU64::new(0), saving: Mutex::new(()) }
    })
}

pub fn store() -> &'static Store {
    STORE.get().expect("settings::init not called")
}

impl Store {
    pub fn get(&self, k: &str) -> Value {
        self.data.lock().map(|d| d.get(k).cloned().unwrap_or(Value::Null)).unwrap_or(Value::Null)
    }

    pub fn bool(&self, k: &str) -> bool {
        self.get(k).as_bool().unwrap_or(false)
    }

    pub fn str(&self, k: &str) -> String {
        self.get(k).as_str().unwrap_or("").to_string()
    }

    pub fn num(&self, k: &str, def: f64) -> f64 {
        self.get(k).as_f64().unwrap_or(def)
    }

    pub fn all(&self) -> Value {
        self.data.lock().map(|d| Value::Object(d.clone())).unwrap_or(Value::Null)
    }

    /// Только известные ключи; запись на диск через 200 мс после последнего изменения (ползунки шлют много значений).
    pub fn set(&'static self, k: &str, v: Value) -> bool {
        if !defaults().contains_key(k) {
            return false;
        }
        if let Ok(mut d) = self.data.lock() {
            d.insert(k.to_string(), v);
        }
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            if self.generation.load(Ordering::SeqCst) == generation {
                self.save();
            }
        });
        true
    }

    /// Записать сразу (перед выходом: отложенная запись могла не успеть).
    pub fn flush(&self) {
        self.save();
    }

    fn save(&self) {
        let _guard = self.saving.lock();
        let Ok(text) = self.data.lock().map(|d| serde_json::to_string_pretty(&*d).unwrap_or_default()) else { return };
        // сначала во временный файл: обрыв посреди записи не портит настройки
        let tmp = self.path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }
}

/// auto → по языку системы (ru для ru/be/uk/kk), как resolveLang в src/i18n.js.
pub fn resolve_lang(setting: &str, system_locale: &str) -> &'static str {
    match setting {
        "ru" => "ru",
        "en" => "en",
        _ => {
            let l = system_locale.to_ascii_lowercase();
            if ["ru", "be", "uk", "kk"].iter().any(|p| l.starts_with(p)) { "ru" } else { "en" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_resolution() {
        assert_eq!(resolve_lang("auto", "ru-RU"), "ru");
        assert_eq!(resolve_lang("auto", "uk-UA"), "ru");
        assert_eq!(resolve_lang("auto", "en-US"), "en");
        assert_eq!(resolve_lang("auto", ""), "en");
        assert_eq!(resolve_lang("en", "ru-RU"), "en");
    }

    #[test]
    fn defaults_cover_all_electron_keys() {
        let d = defaults();
        for k in ["language", "closeToTray", "hotkeys", "widgetPos", "widgetDimLevel", "widgetTheme"] {
            assert!(d.contains_key(k), "{k}");
        }
    }
}
