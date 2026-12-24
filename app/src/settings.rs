//! Настройки в %APPDATA%\SoundCloud Desktop\settings.json — тот же файл и формат, что у Electron-версии (src/settings.js).
//! Неизвестные ключи из файла сохраняются, чтобы откат на старую версию ничего не терял.

use std::{
    mem::discriminant,
    path::{Path, PathBuf},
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
        "like": "Ctrl+Alt+L",
        "volUp": "Ctrl+Alt+Up",
        "volDown": "Ctrl+Alt+Down",
        "mute": "Ctrl+Shift+Alt+M",
        "widget": "Ctrl+Alt+W",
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
        "widgetHideFullscreen": true,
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
        "widgetPos": null,         // место мини-плеера, см. widget.rs
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

/// Сочетание для сравнения: «Alt+Ctrl+L» и «Ctrl+Alt+L» — одно и то же.
fn combo_key(s: &str) -> String {
    let mut parts: Vec<String> = s.split('+').map(|p| p.trim().to_ascii_lowercase()).filter(|p| !p.is_empty()).collect();
    parts.sort();
    parts.join("+")
}

/// Сочетания из файла поверх стандартных. Действие, которого в файле нет (появилось в новой версии), получает
/// своё сочетание, если только человек уже не занял его другим действием — тогда остаётся пустым.
fn merge_hotkeys(def: &Map<String, Value>, saved: Map<String, Value>) -> Map<String, Value> {
    let taken: Vec<String> = saved.values().filter_map(Value::as_str).map(combo_key).collect();
    let mut out = def.clone();
    for (act, combo) in out.iter_mut() {
        if !saved.contains_key(act) && combo.as_str().is_some_and(|c| taken.contains(&combo_key(c))) {
            *combo = json!("");
        }
    }
    for (act, combo) in saved {
        if combo.is_string() {
            out.insert(act, combo);
        }
    }
    out
}

/// Настройки из файла поверх стандартных. Значение не того типа (файл правили руками) не берём: иначе настройка
/// молча считалась бы выключенной. Неизвестные ключи остаются.
fn merge(mut data: Map<String, Value>, saved: Map<String, Value>) -> Map<String, Value> {
    for (k, v) in saved {
        let v = match (data.get(&k), v) {
            (Some(Value::Object(def)), Value::Object(s)) if k == "hotkeys" => Value::Object(merge_hotkeys(def, s)),
            (None | Some(Value::Null), v) => v,
            (Some(def), v) if discriminant(def) == discriminant(&v) => v,
            _ => continue,
        };
        data.insert(k, v);
    }
    data
}

fn load(path: &Path) -> Map<String, Value> {
    let Ok(bytes) = std::fs::read(path) else { return defaults() }; // файла нет — первый запуск
    let body = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes); // Блокнот мог добавить BOM
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(saved)) => merge(defaults(), saved),
        r => {
            // не стираем то, что не смогли прочитать: копия остаётся рядом
            let copy = path.with_extension("bad.json");
            crate::log(&format!("settings file is broken ({:?}), kept as {}: {:?}", r.err(), copy.display(), std::fs::copy(path, &copy)));
            defaults()
        }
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
        let data = load(&path);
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
        match defaults().get(k) {
            Some(d) if d.is_null() || discriminant(d) == discriminant(&v) => {}
            _ => return false,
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
        if std::fs::write(&tmp, text).is_err() {
            return;
        }
        // файл мог на мгновение занять антивирус или резервное копирование
        for _ in 0..4 {
            if std::fs::rename(&tmp, &self.path).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        crate::log("settings were not saved: the file is busy");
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

    fn object(v: Value) -> Map<String, Value> {
        match v {
            Value::Object(m) => m,
            _ => panic!("not an object"),
        }
    }

    #[test]
    fn saved_values_win_and_unknown_keys_stay() {
        let d = merge(defaults(), object(json!({ "closeToTray": false, "widgetPos": { "x": 1, "y": 2 }, "future": 5 })));
        assert_eq!(d["closeToTray"], json!(false));
        assert_eq!(d["widgetPos"]["y"], json!(2));
        assert_eq!(d["future"], json!(5));
    }

    #[test]
    fn values_of_a_wrong_type_are_ignored() {
        let d = merge(defaults(), object(json!({ "widgetOnTop": "yes", "widgetOpacity": null, "hotkeys": [] })));
        assert_eq!(d["widgetOnTop"], json!(true));
        assert_eq!(d["widgetOpacity"], json!(96));
        assert_eq!(d["hotkeys"], default_hotkeys());
    }

    #[test]
    fn new_hotkeys_are_added_to_an_old_file() {
        // файл версии 2.4: шести прежних действий хватает, новые берут свои сочетания
        let d = merge(defaults(), object(json!({ "hotkeys": { "playPause": "F9", "mute": "" } })));
        assert_eq!(d["hotkeys"]["playPause"], json!("F9"));
        assert_eq!(d["hotkeys"]["mute"], json!(""));
        assert_eq!(d["hotkeys"]["like"], json!("Ctrl+Alt+L"));
        // сочетание уже занято — новое действие без клавиши, а не с повтором
        let d = merge(defaults(), object(json!({ "hotkeys": { "next": "alt+ctrl+l" } })));
        assert_eq!(d["hotkeys"]["like"], json!(""));
        assert_eq!(d["hotkeys"]["widget"], json!("Ctrl+Alt+W"));
    }

    #[test]
    fn defaults_cover_all_electron_keys() {
        let d = defaults();
        for k in ["language", "closeToTray", "hotkeys", "widgetPos", "widgetDimLevel", "widgetTheme"] {
            assert!(d.contains_key(k), "{k}");
        }
    }
}
