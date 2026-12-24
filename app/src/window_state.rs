//! Положение и размер главного окна между запусками (window-state.json, как в Electron-версии).

#[allow(unused_imports)]
use crate::*;

pub(crate) fn window_state_path() -> PathBuf {
    data_dir().join("window-state.json")
}

/// Рабочая область экрана, на котором видна шапка окна с левым верхним углом в этой точке:
/// слева, сверху, ширина, высота в логических пикселях. None — такого экрана нет (монитор отключили).
pub(crate) fn screen_at(app: &AppHandle, x: f64, y: f64) -> Option<[f64; 4]> {
    app.available_monitors().ok()?.iter().find_map(|m| {
        let (wa, k) = (m.work_area(), m.scale_factor());
        let (l, t) = (wa.position.x as f64 / k, wa.position.y as f64 / k);
        let (w, h) = (wa.size.width as f64 / k, wa.size.height as f64 / k);
        (x >= l - 200.0 && x < l + w - 60.0 && y >= t - 20.0 && y < t + h - 40.0).then_some([l, t, w, h])
    })
}

/// Рабочая область основного экрана.
pub(crate) fn primary_screen(app: &AppHandle) -> Option<[f64; 4]> {
    let m = app.primary_monitor().ok().flatten()?;
    let (wa, k) = (m.work_area(), m.scale_factor());
    Some([wa.position.x as f64 / k, wa.position.y as f64 / k, wa.size.width as f64 / k, wa.size.height as f64 / k])
}

/// Уменьшить сохранённое окно до экрана и вернуть его внутрь: монитор мог смениться на меньший.
/// `screen` и результат — слева, сверху, ширина, высота; 32 пикселя по высоте занимает заголовок окна.
pub(crate) fn fit_window(screen: [f64; 4], x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
    let [l, t, sw, sh] = screen;
    let w = w.min(sw).max(480.0);
    let h = h.min(sh - 32.0).max(400.0);
    // за левый и правый край окно может немного выходить: у обычных окон Windows там невидимая рамка
    let x = if x + w > l + sw + 16.0 { l + sw - w } else { x };
    let x = if x < l - 16.0 { l } else { x };
    let y = if y + h + 32.0 > t + sh + 16.0 { t + sh - h - 32.0 } else { y };
    [x, y.max(t), w, h]
}

fn shape(w: &WebviewWindow) -> (bool, bool) {
    // спрашиваем саму Windows: события о перемещении приходят раньше, чем Tauri узнаёт, что окно развернули
    hwnd_of(w).map(|h| (win32::is_iconic(h), win32::is_zoomed(h))).unwrap_or((true, false))
}

/// Запомнить обычные положение и размер (не развёрнутого и не свёрнутого окна).
pub(crate) fn remember_bounds(w: &WebviewWindow) {
    let (iconic, zoomed) = shape(w);
    if iconic || zoomed || !w.is_visible().unwrap_or(false) {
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
    let (iconic, zoomed) = shape(&w);
    // свёрнутое окно, которое развернётся на весь экран, — тоже развёрнутое
    let iconic_zoomed = iconic && hwnd_of(&w).is_some_and(win32::restores_maximized);
    let maximized = zoomed || iconic_zoomed || main_window::PENDING_MAXIMIZE.load(Ordering::Relaxed);
    let state = json!({ "x": x.round(), "y": y.round(), "width": width.round(), "height": height.round(), "maximized": maximized });
    let _ = std::fs::write(window_state_path(), state.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: [f64; 4] = [0.0, 0.0, 1920.0, 1032.0];

    #[test]
    fn a_window_that_fits_stays_where_it_was() {
        assert_eq!(fit_window(SCREEN, 100.0, 60.0, 1280.0, 820.0), [100.0, 60.0, 1280.0, 820.0]);
        assert_eq!(fit_window(SCREEN, -8.0, 0.0, 960.0, 1000.0), [-8.0, 0.0, 960.0, 1000.0]);
    }

    #[test]
    fn a_window_from_a_bigger_monitor_is_pulled_in() {
        assert_eq!(fit_window(SCREEN, 300.0, 200.0, 2400.0, 1300.0), [0.0, 0.0, 1920.0, 1000.0]);
        assert_eq!(fit_window(SCREEN, 1500.0, 700.0, 1000.0, 600.0), [920.0, 400.0, 1000.0, 600.0]);
    }
}
