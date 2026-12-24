fn main() {
    // Свои команды получают права через capabilities: страница soundcloud.com может вызвать
    // только player_event и page_signal, свои окна — команды мини-плеера, меню и настроек.
    let manifest = tauri_build::AppManifest::new().commands(&[
        "player_event",
        "page_signal",
        "widget_cmd",
        "menu_cmd",
        "settings_get",
        "settings_set",
        "settings_action",
        "wallpaper",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).expect("tauri-build failed");
}
