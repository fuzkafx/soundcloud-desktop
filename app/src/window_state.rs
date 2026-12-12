//! Положение и размер главного окна между запусками (window-state.json, как в Electron-версии).

#[allow(unused_imports)]
use crate::*;

pub(crate) fn window_state_path() -> PathBuf {
    data_dir_early().join("window-state.json")
}

/// Точка на каком-нибудь экране (монитор могли отключить).
pub(crate) fn on_screen(app: &AppHandle, x: f64, y: f64) -> bool {
    app.available_monitors().map(|ms| {
        ms.iter().any(|m| {
            let (wa, k) = (m.work_area(), m.scale_factor());
            let (l, t) = (wa.position.x as f64 / k, wa.position.y as f64 / k);
            let (w, h) = (wa.size.width as f64 / k, wa.size.height as f64 / k);
            x >= l - 200.0 && x < l + w - 60.0 && y >= t - 20.0 && y < t + h - 40.0
        })
    })
    .unwrap_or(false)
}

/// Запомнить обычные положение и размер (не развёрнутого и не свёрнутого окна).
pub(crate) fn remember_bounds(w: &WebviewWindow) {
    if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(true) || w.is_maximized().unwrap_or(true) {
        return;
    }
    let (Ok(pos), Ok(size), Ok(k)) = (w.outer_position(), w.inner_size(), w.scale_factor()) else { return };
    if let Ok(mut b) = NORMAL_BOUNDS.lock() {
        *b = Some([pos.x as f64 / k, pos.y as f64 / k, size.width as f64 / k, size.height as f64 / k]);
    }
}

pub(crate) fn save_window_state(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    remember_bounds(&w);
    let Some([x, y, width, height]) = NORMAL_BOUNDS.lock().ok().and_then(|b| *b) else { return };
    let maximized = w.is_maximized().unwrap_or(false) || PENDING_MAXIMIZE.load(Ordering::Relaxed);
    let state = json!({ "x": x.round(), "y": y.round(), "width": width.round(), "height": height.round(), "maximized": maximized });
    let _ = std::fs::write(window_state_path(), state.to_string());
}

