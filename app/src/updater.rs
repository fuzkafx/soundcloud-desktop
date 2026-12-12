//! Обновления: раз в сутки спрашиваем GitHub, какая версия последняя (без каких-либо данных о пользователе).
//! Если есть новее — пункт «Обновить до …» в меню трея и в настройках. Обновление: скачать установщик,
//! проверить размер, запустить его тихо (/S /RUN) и выйти; установщик поставит новую версию и запустит её.
//! Программа без установщика (просто SoundCloud.exe в папке) вместо этого открывает страницу выпуска.
//! Сеть — через curl.exe, который есть в Windows 10 1803+ и 11: так не нужен свой HTTP-клиент.

use std::{
    path::PathBuf,
    process::Command,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use serde_json::{Value, json};
use tauri::AppHandle;

use crate::{log, store};

const API: &str = "https://api.github.com/repos/fuzkafx/soundcloud-desktop/releases/latest";
const RELEASES: &str = "https://github.com/fuzkafx/soundcloud-desktop/releases/latest";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone)]
struct Release {
    version: String,
    url: String,
    size: u64,
}

/// idle | checking | latest | available | downloading | error
static STATUS: Mutex<&'static str> = Mutex::new("idle");
static AVAILABLE: Mutex<Option<Release>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

fn set_status(app: &AppHandle, s: &'static str) {
    if let Ok(mut st) = STATUS.lock() {
        *st = s;
    }
    crate::settings_changed(app);
}

/// Для страницы настроек.
pub fn state() -> Value {
    let status = STATUS.lock().map(|s| *s).unwrap_or("idle");
    let version = available();
    json!({ "status": status, "version": version, "installed": installed() })
}

/// Новая версия, если она есть.
pub fn available() -> Option<String> {
    AVAILABLE.lock().ok().and_then(|a| a.as_ref().map(|r| r.version.clone()))
}

fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches('v');
    let v = v.split(['-', '+']).next()?;
    let mut it = v.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

fn newer(remote: &str, current: &str) -> bool {
    matches!((parse_version(remote), parse_version(current)), (Some(r), Some(c)) if r > c)
}

#[cfg(windows)]
fn curl() -> Command {
    use std::os::windows::process::CommandExt;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut c = Command::new(PathBuf::from(root).join(r"System32\curl.exe"));
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: без мелькающей консоли
    c.args(["-sSfL", "--max-time", "120", "-A", concat!("soundcloud-desktop/", env!("CARGO_PKG_VERSION"))]);
    c
}

#[cfg(not(windows))]
fn curl() -> Command {
    let mut c = Command::new("curl");
    c.args(["-sSfL", "--max-time", "120"]);
    c
}

/// SCD_UPDATE_API — свой адрес (в автотесте GitHub Actions: file:///…/latest.json с «версией 9.9.9»).
fn api_url() -> String {
    std::env::var("SCD_UPDATE_API").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| API.to_string())
}

fn latest_release() -> Result<Release, String> {
    let out = curl()
        .args(["-H", "Accept: application/vnd.github+json"])
        .arg(api_url())
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl exit {:?}: {}", out.status.code(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("json: {e}"))?;
    let version = v["tag_name"].as_str().ok_or("no tag_name")?.trim_start_matches('v').to_string();
    let asset = v["assets"]
        .as_array()
        .and_then(|a| {
            a.iter().find(|x| {
                let n = x["name"].as_str().unwrap_or("");
                n.starts_with("SoundCloud-Desktop-Setup-") && n.ends_with(".exe")
            })
        })
        .ok_or("no installer asset")?;
    Ok(Release {
        version,
        url: asset["browser_download_url"].as_str().unwrap_or("").to_string(),
        size: asset["size"].as_u64().unwrap_or(0),
    })
}

/// Программа поставлена установщиком: её папка — та, что записал установщик.
fn installed() -> bool {
    #[cfg(windows)]
    {
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};
        let dir: Option<String> =
            RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\SoundCloud Desktop").and_then(|k| k.get_value("InstallDir")).ok();
        let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_string_lossy().to_lowercase()));
        matches!((dir, exe_dir), (Some(d), Some(e)) if d.trim_end_matches('\\').to_lowercase() == e.trim_end_matches('\\'))
    }
    #[cfg(not(windows))]
    false
}

/// Проверить сейчас. `manual` — нажали «Проверить» в настройках.
pub fn check(app: &AppHandle, manual: bool) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let a = app.clone();
    std::thread::spawn(move || {
        if manual {
            set_status(&a, "checking");
        }
        match latest_release() {
            Ok(r) if newer(&r.version, env!("CARGO_PKG_VERSION")) => {
                log(&format!("update available: {}", r.version));
                if let Ok(mut av) = AVAILABLE.lock() {
                    *av = Some(r);
                }
                set_status(&a, "available");
            }
            Ok(r) => {
                log(&format!("update check: latest is {}, up to date", r.version));
                if let Ok(mut av) = AVAILABLE.lock() {
                    *av = None;
                }
                set_status(&a, "latest");
            }
            Err(e) => {
                log(&format!("update check failed: {e}"));
                // тихая проверка по расписанию не пугает ошибкой
                if manual {
                    set_status(&a, "error");
                }
            }
        }
        BUSY.store(false, Ordering::SeqCst);
    });
}

/// Проверка через минуту после запуска и потом раз в сутки (по часам: сон компьютера не сбивает счёт).
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        let mut last: Option<SystemTime> = None;
        while !crate::quitting() {
            let due = last.is_none_or(|t| t.elapsed().unwrap_or(DAY) >= DAY);
            if due && store().bool("checkUpdates") {
                check(&app, false);
                last = Some(SystemTime::now());
            }
            std::thread::sleep(Duration::from_secs(600));
        }
    });
}

/// «Обновить»: скачать установщик и запустить его тихо. Без установщика — открыть страницу выпуска.
pub fn install(app: &AppHandle) {
    let Some(r) = AVAILABLE.lock().ok().and_then(|a| a.clone()) else { return };
    if !installed() || r.url.is_empty() {
        crate::open_url(app, RELEASES);
        return;
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let a = app.clone();
    std::thread::spawn(move || {
        set_status(&a, "downloading");
        let path = std::env::temp_dir().join(format!("SoundCloud-Desktop-Setup-{}.exe", r.version));
        let ok = curl().arg("-o").arg(&path).arg(&r.url).status().map(|s| s.success()).unwrap_or(false);
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if !ok || size == 0 || (r.size != 0 && size != r.size) {
            log(&format!("update download failed: ok={ok}, size={size}, expected={}", r.size));
            let _ = std::fs::remove_file(&path);
            BUSY.store(false, Ordering::SeqCst);
            set_status(&a, "error");
            return;
        }
        log(&format!("update {} downloaded, starting the installer", r.version));
        match Command::new(&path).args(["/S", "/RUN"]).spawn() {
            Ok(_) => {
                let a2 = a.clone();
                let _ = a.run_on_main_thread(move || crate::quit(&a2));
            }
            Err(e) => {
                log(&format!("installer start failed: {e}"));
                BUSY.store(false, Ordering::SeqCst);
                set_status(&a, "error");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare() {
        assert!(newer("2.4.0", "2.1.1"));
        assert!(newer("v2.10.0", "2.9.9"));
        assert!(newer("3", "2.9"));
        assert!(!newer("2.4.0", "2.4.0"));
        assert!(!newer("2.3.9", "2.4.0"));
        assert!(!newer("garbage", "2.4.0"));
        assert_eq!(parse_version("2.4.0-beta.1"), Some((2, 4, 0)));
    }
}
