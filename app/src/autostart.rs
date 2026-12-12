//! Автозапуск с Windows: HKCU\...\Run, то же имя значения, что у Electron-версии.

#[allow(unused_imports)]
use crate::*;

#[cfg(windows)]
pub(crate) fn apply_autostart() {
    use winreg::{RegKey, enums::*};
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "com.github.soundcloud-desktop";
    const ELECTRON_NAME: &str = "electron.app.SoundCloud Desktop";
    if cfg!(debug_assertions) {
        return; // отладочная сборка не прописывает себя в автозапуск
    }
    let Ok(run) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN, KEY_READ | KEY_SET_VALUE) else { return };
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
    } else if current.is_some() {
        log(&format!("autostart off: {:?}", run.delete_value(NAME)));
    }
}

#[cfg(not(windows))]
pub(crate) fn apply_autostart() {}

