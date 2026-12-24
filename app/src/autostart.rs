//! Автозапуск с Windows: HKCU\...\Run, то же имя значения, что у Electron-версии.

#[allow(unused_imports)]
use crate::*;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Здесь Windows помнит, что автозапуск выключили в диспетчере задач: запись в Run остаётся, но не выполняется.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "com.github.soundcloud-desktop";
const ELECTRON_NAME: &str = "electron.app.SoundCloud Desktop";

/// `asked` — переключатель нажал сам человек: тогда снимаем и запрет из диспетчера задач.
pub(crate) fn apply_autostart(asked: bool) {
    use winreg::{RegKey, enums::*};
    // отладочная сборка и отдельная копия для проверок не прописывают себя в автозапуск
    if cfg!(debug_assertions) || test_copy() {
        return;
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(run) = hkcu.open_subkey_with_flags(RUN, KEY_READ | KEY_SET_VALUE) else { return };
    // автозапуск Electron-версии (её имя значения) указывает на удалённую программу
    if run.get_value::<String, _>(ELECTRON_NAME).is_ok() {
        log(&format!("old Electron autostart removed: {:?}", run.delete_value(ELECTRON_NAME)));
    }
    let current: Option<String> = run.get_value(NAME).ok();
    if store().bool("autostart") {
        let Ok(exe) = std::env::current_exe() else { return };
        let mut cmd = format!("\"{}\"", exe.display());
        if store().bool("autostartHidden") {
            cmd.push_str(" --hidden");
        }
        // --autostart: в трее сайт грузится через DEFER_SECS после входа в Windows
        cmd.push_str(" --autostart");
        // путь обновляется, если программу перенесли или переустановили в другую папку
        if current.as_deref() != Some(cmd.as_str()) {
            log(&format!("autostart on: {cmd} -> {:?}", run.set_value(NAME, &cmd)));
        }
        if asked
            && blocked()
            && let Ok(k) = hkcu.open_subkey_with_flags(APPROVED, KEY_SET_VALUE)
        {
            log(&format!("autostart was off in Task Manager, allowed again: {:?}", k.delete_value(NAME)));
        }
    } else if current.is_some() {
        log(&format!("autostart off: {:?}", run.delete_value(NAME)));
    }
}

/// Автозапуск выключен в диспетчере задач (первый байт записи нечётный).
fn blocked() -> bool {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let Ok(v) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(APPROVED).and_then(|k| k.get_raw_value(NAME)) else { return false };
    v.bytes.first().is_some_and(|b| b & 1 == 1)
}

/// Запустится ли программа вместе с Windows на самом деле.
pub(crate) fn autostart_works() -> bool {
    store().bool("autostart") && !blocked()
}
