//! Папки с данными, одна работающая копия программы и просьбы к ней: показать окно, выполнить команду, закрыться.

#[allow(unused_imports)]
use crate::*;

/// Команды для запуска из командной строки и списка на значке в панели задач.
pub(crate) const COMMANDS: [&str; 5] = ["--play-pause", "--next", "--prev", "--widget", "--settings"];

/// SCD_DATA_DIR — своя папка данных: отдельная копия для проверок не трогает настройки, вход и автозапуск
/// установленной программы и работает рядом с ней.
fn own_dir() -> Option<PathBuf> {
    std::env::var_os("SCD_DATA_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub(crate) fn test_copy() -> bool {
    own_dir().is_some()
}

fn env_dir(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// Настройки: %APPDATA%\SoundCloud Desktop — та же папка, что у Electron-версии.
pub(crate) fn data_dir() -> PathBuf {
    own_dir().unwrap_or_else(|| env_dir("APPDATA").join("SoundCloud Desktop"))
}

/// Профиль WebView2 (вход в аккаунт, кэш) и журнал: %LOCALAPPDATA%\com.github.soundcloud-desktop.
pub(crate) fn local_dir() -> PathBuf {
    own_dir().map(|d| d.join("web")).unwrap_or_else(|| env_dir("LOCALAPPDATA").join("com.github.soundcloud-desktop"))
}

/// Просьба «покажи окно» от второй копии программы.
pub(crate) fn show_request_path() -> PathBuf {
    data_dir().join("show.request")
}

/// Просьба «закройся» от установщика и деинсталлятора (или от запуска с --quit).
pub(crate) fn quit_request_path() -> PathBuf {
    data_dir().join("quit.request")
}

/// Команды второй копии (--play-pause …), по одной в строке.
pub(crate) fn cmd_request_path() -> PathBuf {
    data_dir().join("cmd.request")
}

static INSTANCE_LOCK: OnceLock<File> = OnceLock::new();

/// Замок — файл, открытый без совместного доступа: Windows сама отпускает его, когда процесс завершается,
/// даже аварийно. None — его держит другая копия.
fn try_lock(path: &std::path::Path) -> Option<std::io::Result<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    match OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(path) {
        Err(e) if e.raw_os_error() == Some(32) => None, // ERROR_SHARING_VIOLATION
        r => Some(r),
    }
}

/// true — это единственная копия, можно запускаться. Иначе просьба передана работающей копии.
/// `restarted` — программу перезапустила она сама: подождать, пока прежняя закроется.
pub(crate) fn single_instance(start_hidden: bool, quit: bool, restarted: bool, cmd: Option<&str>) -> bool {
    let _ = std::fs::create_dir_all(data_dir());
    let path = data_dir().join("instance.lock");
    let mut lock = try_lock(&path);
    let end = Instant::now() + Duration::from_secs(10);
    while restarted && lock.is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
        lock = try_lock(&path);
    }
    match lock {
        Some(Ok(f)) => {
            if quit {
                return false; // --quit, а закрывать нечего
            }
            let _ = INSTANCE_LOCK.set(f);
            // старые просьбы от прошлого запуска
            for p in [show_request_path(), quit_request_path(), cmd_request_path()] {
                let _ = std::fs::remove_file(p);
            }
            true
        }
        Some(Err(_)) => !quit, // не смогли создать замок — работаем без него
        None => {
            win32::allow_foreground();
            if quit {
                let _ = std::fs::write(quit_request_path(), b"quit");
            } else if let Some(cmd) = cmd {
                if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(cmd_request_path()) {
                    let _ = writeln!(f, "{cmd}");
                }
            } else if !start_hidden && !restarted {
                let _ = std::fs::write(show_request_path(), b"show");
            }
            false
        }
    }
}

/// Процессы WebView2 закрываются чуть позже самой программы. Пока они держат профиль, новое окно может не открыться:
/// ждём. Файл lockfile браузер удаляет сам, когда завершается.
pub(crate) fn wait_for_old_browser() {
    let lock = local_dir().join("EBWebView").join("lockfile");
    let end = Instant::now() + Duration::from_secs(10);
    while lock.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Просьбы, накопившиеся с прошлой проверки. Файл, который не удалось удалить, не выполняем: иначе просьба
/// повторялась бы бесконечно.
pub(crate) fn take_request(path: &std::path::Path) -> Option<String> {
    if !path.exists() {
        return None;
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    std::fs::remove_file(path).is_ok().then_some(text)
}
