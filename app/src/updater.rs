//! Обновления: раз в сутки спрашиваем GitHub, какая версия последняя (без каких-либо данных о пользователе).
//! Если есть новее — пункт «Обновить до …» в меню трея и в настройках. Обновление: скачать установщик,
//! сверить размер и контрольную сумму, запустить его тихо (/S /RUN). Программу закрывает сам установщик,
//! когда у него всё готово; если он ничего не смог, программа продолжает работать и говорит об этом.
//! Программа без установщика (просто SoundCloud.exe в папке) вместо этого открывает страницу выпуска.
//! Сеть — через curl.exe, который есть в Windows 10 1803+ и 11: так не нужен свой HTTP-клиент.

use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

use serde_json::{Value, json};
use tauri::AppHandle;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

use crate::{instance, log, store};

const API: &str = "https://api.github.com/repos/fuzkafx/soundcloud-desktop/releases/latest";
const RELEASES: &str = "https://github.com/fuzkafx/soundcloud-desktop/releases/latest";
const HOUR: Duration = Duration::from_secs(60 * 60);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq)]
struct Release {
    version: String,
    url: String,
    size: u64,
    /// sha256 файла по данным GitHub; пусто — GitHub его не сообщил
    sha256: String,
}

/// idle | checking | latest | available | downloading | installing | error
static STATUS: Mutex<&'static str> = Mutex::new("idle");
/// Что не получилось: network | download | install
static ERROR: Mutex<&'static str> = Mutex::new("network");
/// Сколько процентов установщика скачано.
static PROGRESS: AtomicU64 = AtomicU64::new(0);
static AVAILABLE: Mutex<Option<Release>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
/// Проверку попросил человек: ошибку показать, а не промолчать.
static ASKED: AtomicBool = AtomicBool::new(false);

fn status() -> &'static str {
    STATUS.lock().map(|s| *s).unwrap_or("idle")
}

fn set_status(app: &AppHandle, s: &'static str) {
    if let Ok(mut st) = STATUS.lock() {
        *st = s;
    }
    crate::settings_changed(app);
}

fn fail(app: &AppHandle, what: &'static str) {
    if let Ok(mut e) = ERROR.lock() {
        *e = what;
    }
    set_status(app, "error");
}

/// Для страницы настроек.
pub fn state() -> Value {
    json!({
        "status": status(),
        "error": ERROR.lock().map(|e| *e).unwrap_or("network"),
        "progress": PROGRESS.load(Ordering::Relaxed),
        "version": available(),
        "installed": installed(),
    })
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

/// Прокси из настроек Windows: curl сам их не читает. Строка бывает общей («host:port») или по протоколам
/// («http=host:port;https=host:port»).
fn proxy_for_https(server: &str) -> Option<String> {
    let find = |name: &str| server.split(';').find_map(|p| p.trim().strip_prefix(name)).map(str::to_string);
    let p = if server.contains('=') { find("https=").or_else(|| find("http="))? } else { server.trim().to_string() };
    (!p.is_empty()).then_some(p)
}

fn windows_proxy() -> Option<String> {
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings").ok()?;
    if k.get_value::<u32, _>("ProxyEnable").ok()? == 0 {
        return None;
    }
    proxy_for_https(&k.get_value::<String, _>("ProxyServer").ok()?)
}

fn curl() -> Command {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut c = Command::new(PathBuf::from(root).join(r"System32\curl.exe"));
    c.creation_flags(CREATE_NO_WINDOW); // без мелькающей консоли
    c.stdin(Stdio::null());
    c.args(["-sSfL", "--proto-redir", "=https", "--connect-timeout", "20", "--retry", "2"]);
    c.args(["-A", concat!("soundcloud-desktop/", env!("CARGO_PKG_VERSION"))]);
    if let Some(p) = windows_proxy() {
        c.args(["--proxy", &p]);
    }
    c
}

/// SCD_UPDATE_API — свой адрес (в автотесте GitHub Actions: file:///…/latest.json с «версией 9.9.9»).
fn api_url() -> String {
    std::env::var("SCD_UPDATE_API").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| API.to_string())
}

fn parse_release(v: &Value) -> Result<Release, String> {
    let version = v["tag_name"].as_str().ok_or("no tag_name")?.trim_start_matches('v').to_string();
    let name = format!("SoundCloud-Desktop-Setup-{version}.exe");
    let asset = v["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(&name)))
        .ok_or_else(|| format!("no {name} in the release"))?;
    Ok(Release {
        url: asset["browser_download_url"].as_str().filter(|u| !u.is_empty()).ok_or("no download url")?.to_string(),
        size: asset["size"].as_u64().unwrap_or(0),
        sha256: asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or("").to_lowercase(),
        version,
    })
}

fn latest_release() -> Result<Release, String> {
    let out = curl()
        .args(["--max-time", "30", "-H", "Accept: application/vnd.github+json"])
        .arg(api_url())
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl exit {:?}: {}", out.status.code(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    parse_release(&serde_json::from_slice(&out.stdout).map_err(|e| format!("json: {e}"))?)
}

/// Программа поставлена установщиком: её папка — та, что записал установщик.
fn installed() -> bool {
    if instance::test_copy() {
        return false;
    }
    let dir: Option<String> =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\SoundCloud Desktop").and_then(|k| k.get_value("InstallDir")).ok();
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_string_lossy().to_lowercase()));
    matches!((dir, exe_dir), (Some(d), Some(e)) if d.trim_end_matches('\\').to_lowercase() == e.trim_end_matches('\\'))
}

/// Спросить GitHub; false — не получилось. Только в своём потоке.
fn check_now(app: &AppHandle) -> bool {
    let result = latest_release();
    let asked = ASKED.swap(false, Ordering::SeqCst);
    match result {
        Ok(r) => {
            let new = newer(&r.version, env!("CARGO_PKG_VERSION"));
            log(&format!("update check: latest is {}, {}", r.version, if new { "available" } else { "up to date" }));
            if let Ok(mut av) = AVAILABLE.lock() {
                *av = new.then_some(r);
            }
            set_status(app, if new { "available" } else { "latest" });
            true
        }
        Err(e) => {
            log(&format!("update check failed: {e}"));
            // тихая проверка по расписанию не пугает ошибкой
            if asked {
                fail(app, "network");
            }
            false
        }
    }
}

/// Проверить сейчас. `manual` — нажали «Проверить» в настройках.
pub fn check(app: &AppHandle, manual: bool) {
    if matches!(status(), "downloading" | "installing") {
        return;
    }
    if manual {
        ASKED.store(true, Ordering::SeqCst);
        set_status(app, "checking");
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return; // уже проверяем: ответ придёт и на эту просьбу
    }
    let a = app.clone();
    std::thread::spawn(move || {
        check_now(&a);
        BUSY.store(false, Ordering::SeqCst);
    });
}

fn download_dir() -> PathBuf {
    instance::local_dir().join("update")
}

/// Проверка через минуту после запуска и потом раз в сутки (по часам: сон компьютера не сбивает счёт).
/// Не получилось — ещё раз через час.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        // установщик, скачанный для прошлого обновления, больше не нужен
        let _ = std::fs::remove_dir_all(download_dir());
        let mut next = SystemTime::now();
        while !crate::quitting() {
            if SystemTime::now() >= next && store().bool("checkUpdates") && !BUSY.swap(true, Ordering::SeqCst) {
                let ok = check_now(&app);
                BUSY.store(false, Ordering::SeqCst);
                next = SystemTime::now() + if ok { HOUR * 24 } else { HOUR };
            }
            std::thread::sleep(Duration::from_secs(600));
        }
    });
}

fn sha256(data: &[u8]) -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut out = [0u8; 32];
    let r = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    (r.0 == 0).then(|| out.iter().map(|b| format!("{b:02x}")).collect())
}

/// Скачать установщик и убедиться, что файл — тот самый.
fn download(app: &AppHandle, r: &Release, path: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(path);
    std::fs::create_dir_all(download_dir()).map_err(|e| e.to_string())?;
    let mut child = curl()
        // без общего срока: на медленном интернете файл качается долго; обрываем, только если он почти не идёт
        .args(["--speed-limit", "1024", "--speed-time", "30", "-o"])
        .arg(path)
        .arg(&r.url)
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("curl: {e}"))?;
    let size = || std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let exit = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        let percent = (size() * 100).checked_div(r.size).unwrap_or(0).min(100);
        if PROGRESS.swap(percent, Ordering::Relaxed) != percent {
            crate::settings_changed(app);
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    if !exit.success() {
        return Err(format!("curl exit {:?}", exit.code()));
    }
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    if data.is_empty() || (r.size != 0 && data.len() as u64 != r.size) {
        return Err(format!("size {}, expected {}", data.len(), r.size));
    }
    if !r.sha256.is_empty() && sha256(&data).as_deref() != Some(&r.sha256) {
        return Err("checksum does not match".into());
    }
    Ok(())
}

/// «Обновить»: скачать установщик и запустить его тихо. Без установщика — открыть страницу выпуска.
pub fn install(app: &AppHandle) {
    let Some(known) = AVAILABLE.lock().ok().and_then(|a| a.clone()) else { return };
    if !installed() {
        crate::open_url(RELEASES);
        return;
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    PROGRESS.store(0, Ordering::Relaxed);
    set_status(app, "downloading");
    let a = app.clone();
    std::thread::spawn(move || {
        // с прошлой проверки могла выйти версия ещё новее
        let r = latest_release().ok().filter(|r| newer(&r.version, &known.version)).unwrap_or(known);
        let path = download_dir().join(format!("SoundCloud-Desktop-Setup-{}.exe", r.version));
        if let Err(e) = download(&a, &r, &path) {
            log(&format!("update download failed: {e}"));
            let _ = std::fs::remove_file(&path);
            BUSY.store(false, Ordering::SeqCst);
            return fail(&a, "download");
        }
        log(&format!("update {} downloaded, starting the installer", r.version));
        set_status(&a, "installing");
        let mut cmd = Command::new(&path);
        cmd.args(["/S", "/RUN"]);
        // новая версия откроется так же: в трее или окном, с музыкой, если она играла
        if !crate::is_visible(&a, "main") {
            cmd.arg("/HIDDEN");
        }
        if crate::PLAYING.load(Ordering::Relaxed) {
            cmd.arg("/RESUME");
        }
        // установщик сам попросит программу закрыться; если он вернулся, а мы ещё здесь, — обновить не вышло
        let result = cmd.status();
        std::thread::sleep(Duration::from_secs(3));
        log(&format!("the installer returned without closing the app: {result:?}"));
        BUSY.store(false, Ordering::SeqCst);
        fail(&a, "install");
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

    #[test]
    fn the_installer_of_this_very_version_is_chosen() {
        let asset = |name: &str| json!({ "name": name, "browser_download_url": format!("https://x/{name}"), "size": 5, "digest": "sha256:AB" });
        let v = json!({ "tag_name": "v2.6.0", "assets": [asset("SoundCloud.exe"), asset("SoundCloud-Desktop-Setup-2.6.0.exe")] });
        let r = parse_release(&v).unwrap();
        assert_eq!((r.version.as_str(), r.url.as_str(), r.sha256.as_str()), ("2.6.0", "https://x/SoundCloud-Desktop-Setup-2.6.0.exe", "ab"));
        assert!(parse_release(&json!({ "tag_name": "v2.7.0", "assets": [asset("SoundCloud-Desktop-Setup-2.6.0.exe")] })).is_err());
    }

    #[test]
    fn windows_proxy_settings_are_understood() {
        assert_eq!(proxy_for_https("10.0.0.1:8080").as_deref(), Some("10.0.0.1:8080"));
        assert_eq!(proxy_for_https("http=a:1;https=b:2").as_deref(), Some("b:2"));
        assert_eq!(proxy_for_https("http=a:1").as_deref(), Some("a:1"));
        assert_eq!(proxy_for_https("ftp=a:1"), None);
        assert_eq!(proxy_for_https(""), None);
    }

    #[test]
    fn checksum() {
        assert_eq!(sha256(b"abc").as_deref(), Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    }
}
