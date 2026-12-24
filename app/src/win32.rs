//! Всё, что в Electron-версии делалось через koffi: стили окна мини-плеера,
//! показ без фокуса, кнопки на превью в панели задач; плюс сообщения Windows главному окну
//! (смена мониторов, завершение работы).

use std::{cell::RefCell, path::PathBuf, sync::OnceLock, time::Duration};

use tauri::AppHandle;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Shell::{
                DefSubclassProc, ITaskbarList3, SetWindowSubclass, TaskbarList, THBF_ENABLED, THBN_CLICKED, THB_FLAGS,
                THB_ICON, THB_TOOLTIP, THUMBBUTTON,
            },
            WindowsAndMessaging::{
                CreateIcon, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
                GetWindowThreadProcessId, HICON, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
                RegisterWindowMessageW, SPI_SETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_COMMAND, WM_DISPLAYCHANGE,
                WM_ENDSESSION, WM_SETTINGCHANGE, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            },
        },
    },
    core::w,
};

fn hwnd(h: isize) -> HWND {
    HWND(h as *mut _)
}

// ---------- Мини-плеер ----------

/// WS_EX_TOOLWINDOW: окна нет в Alt+Tab и Win+D его не сворачивает. Но рабочий стол при Win+D всё равно
/// ложится поверх обычных окон, поэтому плеер без «Поверх всех окон» поднимает сторож (start_watchdog).
/// WS_EX_NOACTIVATE: клик по окну не забирает фокус у игры или редактора.
pub fn make_tool_window(h: isize, topmost: bool) {
    unsafe {
        let w = hwnd(h);
        let ex = GetWindowLongPtrW(w, GWL_EXSTYLE);
        let ex = (ex | WS_EX_TOOLWINDOW.0 as isize | WS_EX_NOACTIVATE.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
        SetWindowLongPtrW(w, GWL_EXSTYLE, ex);
        let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(w, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Показать окно, не забирая фокус (SW_SHOWNOACTIVATE), и поднять поверх остальных.
pub fn show_no_activate(h: isize, topmost: bool) {
    unsafe {
        let w = hwnd(h);
        let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
        if topmost {
            let _ = SetWindowPos(w, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

/// Спрятать мини-плеер. Не через Tauri: окно показано в обход него (show_no_activate), он считает его
/// спрятанным, и его hide() ничего не делает — плеер оставался на экране.
pub fn hide(h: isize) {
    unsafe {
        let _ = ShowWindow(hwnd(h), SW_HIDE);
    }
}

/// Показать окно сразу свёрнутым в панель задач.
pub fn show_minimized(h: isize) {
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE;
    unsafe {
        let _ = ShowWindow(hwnd(h), SW_SHOWMINNOACTIVE);
    }
}

/// Поднять окно поверх остальных, не забирая фокус (рабочий стол на переднем плане после Win+D).
pub fn raise_topmost(h: isize) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

/// Вернуть окно из «поверх всех» в обычный режим — и под окно, в котором сейчас работают: иначе после Win+D
/// плеер без «Поверх всех окон» оказывался поверх только что открытой программы.
pub fn drop_topmost(h: isize) {
    unsafe {
        let w = hwnd(h);
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = SetWindowPos(w, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
        let fg = GetForegroundWindow();
        let fg_topmost = GetWindowLongPtrW(fg, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        if !fg.is_invalid() && fg != w && !fg_topmost {
            let _ = SetWindowPos(w, Some(fg), 0, 0, 0, 0, flags);
        }
    }
}

/// Место и размер окна в пикселях экрана: слева, сверху, ширина, высота.
pub fn rect(h: isize) -> Option<[i32; 4]> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd(h), &mut r).ok()? };
    Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
}

/// Поставить окно точно в эти пиксели, сразу и место, и размер. Порядок окон и фокус не меняются.
pub fn set_rect(h: isize, r: [i32; 4]) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), None, r[0], r[1], r[2], r[3], SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

pub fn is_zoomed(h: isize) -> bool {
    unsafe { IsZoomed(hwnd(h)).as_bool() }
}

pub fn is_iconic(h: isize) -> bool {
    unsafe { IsIconic(hwnd(h)).as_bool() }
}

/// Свёрнутое сейчас окно развернётся на весь экран.
pub fn restores_maximized(h: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED};
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(hwnd(h), &mut p).is_ok() && p.flags.contains(WPF_RESTORETOMAXIMIZED) }
}

/// Windows свернула, спрятала или «замаскировала» окно (так бывает после Win+D).
/// Маскировку без рабочего стола на переднем плане не считаем: так Windows прячет окна других виртуальных столов.
pub fn needs_restore(h: isize, desktop_foreground: bool) -> bool {
    unsafe {
        let w = hwnd(h);
        if IsIconic(w).as_bool() || !IsWindowVisible(w).as_bool() {
            return true;
        }
        let mut cloaked = 0u32;
        desktop_foreground
            && DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4).is_ok()
            && cloaked != 0
    }
}

fn class_name(w: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(w, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Какое окно сейчас на переднем плане (дескриптор и класс): для журнала и для сторожа Win+D.
pub fn foreground() -> (isize, String) {
    let w = unsafe { GetForegroundWindow() };
    (w.0 as isize, class_name(w))
}

/// Окна самой Windows: рабочий стол, панель задач, скрытые значки, «Пуск», Alt+Tab, представление задач.
const SHELL_CLASSES: [&str; 10] = [
    "WorkerW",
    "Progman",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
    "Windows.UI.Core.CoreWindow",
    "ForegroundStaging",
    "MultitaskingViewFrame",
];

pub fn is_shell_class(class: &str) -> bool {
    SHELL_CLASSES.contains(&class)
}

/// Программа, открытая на весь экран (игра, видео), на том же мониторе, где стоит окно `near`; 0 — такой нет.
/// `last` — найденная в прошлый раз: пока человек работает на другом мониторе, игра на этом остаётся открытой.
pub fn fullscreen_near(near: isize, last: isize) -> isize {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    unsafe {
        let mon = MonitorFromWindow(hwnd(near), MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return 0;
        }
        let m = mi.rcMonitor;
        let covers = |w: HWND| {
            if !IsWindow(Some(w)).as_bool() || !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() || is_shell_class(&class_name(w)) {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(w, Some(&mut pid));
            let mut r = RECT::default();
            if pid == std::process::id() || GetWindowRect(w, &mut r).is_err() {
                return false;
            }
            if r.left > m.left || r.top > m.top || r.right < m.right || r.bottom < m.bottom {
                return false;
            }
            // обычное развёрнутое окно тоже закрывает монитор, если панель задач прячется сама
            let caption = GetWindowLongPtrW(w, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
            !(caption && IsZoomed(w).as_bool())
        };
        let fg = GetForegroundWindow();
        if MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == mon {
            return if covers(fg) { fg.0 as isize } else { 0 };
        }
        if last != 0 && covers(hwnd(last)) { last } else { 0 }
    }
}

/// Вывести окно на передний план (меню из трея / мини-плеера должно получить фокус для клавиатуры).
pub fn force_foreground(h: isize) -> bool {
    unsafe { windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd(h)).as_bool() }
}

fn mouse_state() -> u16 {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 | GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 }
}

/// Нажата ли сейчас левая или правая кнопка мыши.
pub fn mouse_down() -> bool {
    mouse_state() & 0x8000 != 0
}

/// То же, но видит и быстрый клик, который уложился между двумя проверками (младший бит).
pub fn mouse_clicked() -> bool {
    mouse_state() & 0x8001 != 0
}

/// За сколько Windows считает два клика двойным.
pub fn double_click_time() -> Duration {
    Duration::from_millis(unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } as u64)
}

/// Разрешить уже запущенной копии программы вывести своё окно вперёд: без этого Windows только мигает кнопкой
/// на панели задач. Вызывает вторая копия, которую запустил сам человек.
pub fn allow_foreground() {
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Печатает ли AltGr (то же, что Ctrl+Alt) с этой клавишей символ хотя бы на одной из включённых раскладок.
pub fn alt_gr_types(vk: u8, shift: bool) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayoutList, HKL, MAPVK_VK_TO_VSC, MapVirtualKeyExW, ToUnicodeEx, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    let mut layouts = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) }.clamp(0, 32) as usize;
    let mut keys = [0u8; 256];
    keys[VK_CONTROL.0 as usize] = 0x80;
    keys[VK_MENU.0 as usize] = 0x80;
    if shift {
        keys[VK_SHIFT.0 as usize] = 0x80;
    }
    layouts[..n].iter().any(|l| unsafe {
        let scan = MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_VSC, Some(*l));
        let mut out = [0u16; 8];
        // 4 — не менять состояние клавиатуры; отрицательный ответ — мёртвая клавиша (надстрочный знак)
        let r = ToUnicodeEx(vk as u32, scan, &keys, &mut out, 4, Some(*l));
        r < 0 || (r > 0 && out[0] >= 0x20)
    })
}

/// Окно Windows с сообщением — когда свои окна ещё или уже не работают. true — нажали «Да».
pub fn message_box(text: &str, yes_no: bool) -> bool {
    use windows::{
        Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_YESNO, MessageBoxW},
        core::HSTRING,
    };
    let buttons = if yes_no { MB_YESNO } else { MB_OK };
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("SoundCloud"), buttons | MB_ICONERROR | MB_SETFOREGROUND) == IDYES }
}

/// Положить текст в буфер обмена. `owner` — любое своё окно: без владельца Windows данные не примет.
pub fn set_clipboard(owner: isize, text: &str) -> windows::core::Result<()> {
    use windows::Win32::{
        Foundation::HANDLE,
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };
    const CF_UNICODETEXT: u32 = 13;
    let data: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        // буфер мог на мгновение занять другая программа
        let mut opened = OpenClipboard(Some(hwnd(owner)));
        for _ in 0..5 {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
            opened = OpenClipboard(Some(hwnd(owner)));
        }
        opened?;
        let put = || -> windows::core::Result<()> {
            EmptyClipboard()?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2)?;
            let p = GlobalLock(mem) as *mut u16;
            if p.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0)))?; // дальше памятью владеет Windows
            Ok(())
        };
        let r = put();
        let _ = CloseClipboard();
        r
    }
}

/// Картинка рабочего стола для сцены в настройках. None — вместо картинки сплошной цвет или файл не прочитать.
pub fn wallpaper() -> Option<Vec<u8>> {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    const LIMIT: u64 = 40 * 1024 * 1024;
    let mut buf = [0u16; 1024];
    let got = unsafe {
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
    if got.is_err() || len == 0 {
        return None;
    }
    let read = |p: PathBuf| {
        let ok = std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() <= LIMIT);
        if ok { std::fs::read(p).ok() } else { None }
    };
    // исходный файл могли удалить: Windows хранит свою копию
    read(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
        .or_else(|| read(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper")))
}

/// Цвет рабочего стола (виден, когда картинки нет), «#rrggbb».
pub fn desktop_color() -> String {
    use windows::Win32::Graphics::Gdi::{COLOR_DESKTOP, GetSysColor};
    let c = unsafe { GetSysColor(COLOR_DESKTOP) };
    format!("#{:02x}{:02x}{:02x}", c & 0xff, (c >> 8) & 0xff, (c >> 16) & 0xff)
}

/// Язык пользователя Windows, например "ru-RU".
pub fn user_locale() -> String {
    let mut buf = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf) };
    if n > 1 { String::from_utf16_lossy(&buf[..(n - 1) as usize]) } else { String::new() }
}

// ---------- Кнопки на превью в панели задач ----------

const ID_PREV: u32 = 1;
const ID_PLAY: u32 = 2;
const ID_NEXT: u32 = 3;
const SUBCLASS_ID: usize = 0x5C0D;

static APP: OnceLock<AppHandle> = OnceLock::new();
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

struct Thumbar {
    list: ITaskbarList3,
    hwnd: HWND,
    prev: HICON,
    play: HICON,
    pause: HICON,
    next: HICON,
    added: bool,
    playing: bool,
    /// подписи на текущем языке: назад, играть, пауза, вперёд
    labels: [String; 4],
}

thread_local! {
    // ITaskbarList3 — COM-объект главного потока
    static THUMBAR: RefCell<Option<Thumbar>> = const { RefCell::new(None) };
}

fn icon_from_png(png: &[u8]) -> HICON {
    let Ok(img) = tauri::image::Image::from_bytes(png) else { return HICON::default() };
    let (w, h) = (img.width() as i32, img.height() as i32);
    let bgra: Vec<u8> = img.rgba().chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let mask = vec![0u8; (((w + 15) / 16 * 2) * h) as usize];
    unsafe { CreateIcon(None, w, h, 1, 32, mask.as_ptr(), bgra.as_ptr()).unwrap_or_default() }
}

fn tip(s: &str) -> [u16; 260] {
    let mut out = [0u16; 260];
    for (i, c) in s.encode_utf16().take(259).enumerate() {
        out[i] = c;
    }
    out
}

fn button(id: u32, icon: HICON, tooltip: &str) -> THUMBBUTTON {
    THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: id,
        iBitmap: 0,
        hIcon: icon,
        szTip: tip(tooltip),
        dwFlags: THBF_ENABLED,
    }
}

impl Thumbar {
    fn play_button(&self) -> THUMBBUTTON {
        if self.playing { button(ID_PLAY, self.pause, &self.labels[2]) } else { button(ID_PLAY, self.play, &self.labels[1]) }
    }

    fn buttons(&self) -> [THUMBBUTTON; 3] {
        [button(ID_PREV, self.prev, &self.labels[0]), self.play_button(), button(ID_NEXT, self.next, &self.labels[3])]
    }

    fn add(&mut self) {
        if self.added {
            return;
        }
        let buttons = self.buttons();
        match unsafe { self.list.ThumbBarAddButtons(self.hwnd, &buttons) } {
            Ok(()) => {
                self.added = true;
                crate::log("thumbar: buttons added");
            }
            Err(e) => crate::log(&format!("thumbar: add failed (will retry on TaskbarButtonCreated): {e}")),
        }
    }
}

unsafe extern "system" fn subclass_proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_DISPLAYCHANGE || (msg == WM_SETTINGCHANGE && wp.0 == SPI_SETWORKAREA.0 as usize) {
        // монитор отключили, сменили разрешение, передвинули панель задач — мини-плеер мог оказаться за краем
        if let Some(app) = APP.get() {
            crate::display_changed(app);
        }
    } else if msg == WM_ENDSESSION && wp.0 != 0 {
        // выключение или выход из Windows: после ответа процесс завершат, сохраняем всё сразу
        if let Some(app) = APP.get() {
            crate::session_end(app);
        }
    } else if TASKBAR_CREATED.get() == Some(&msg) {
        THUMBAR.with(|t| {
            if let Some(t) = t.borrow_mut().as_mut() {
                t.added = false; // Explorer перезапустился или кнопка создана заново
                t.add();
            }
        });
    } else if msg == WM_COMMAND && ((wp.0 >> 16) & 0xffff) as u32 == THBN_CLICKED {
        let cmd = match (wp.0 & 0xffff) as u32 {
            ID_PREV => "prev",
            ID_PLAY => "play",
            ID_NEXT => "next",
            _ => "",
        };
        if let (false, Some(app)) = (cmd.is_empty(), APP.get()) {
            crate::log(&format!("thumbar: click {cmd}"));
            let a = app.clone();
            let _ = app.run_on_main_thread(move || crate::player::command(&a, cmd, serde_json::Value::Null));
        }
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(w, msg, wp, lp) }
}

/// Вызывать в главном потоке, до показа окна.
pub fn install_thumbar(h: isize, app: AppHandle, labels: [String; 4]) {
    let _ = APP.set(app);
    unsafe {
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarButtonCreated")));
        let list: ITaskbarList3 = match CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
            Ok(l) => l,
            Err(e) => {
                crate::log(&format!("thumbar: ITaskbarList3 unavailable: {e}"));
                return;
            }
        };
        let _ = list.HrInit();
        let mut t = Thumbar {
            list,
            hwnd: hwnd(h),
            prev: icon_from_png(include_bytes!("../../assets/icons/prev.png")),
            play: icon_from_png(include_bytes!("../../assets/icons/play.png")),
            pause: icon_from_png(include_bytes!("../../assets/icons/pause.png")),
            next: icon_from_png(include_bytes!("../../assets/icons/next.png")),
            added: false,
            playing: false,
            labels,
        };
        let ok = SetWindowSubclass(hwnd(h), Some(subclass_proc), SUBCLASS_ID, 0).as_bool();
        crate::log(&format!("thumbar: subclass installed={ok}"));
        t.add(); // если кнопка в панели задач уже есть
        THUMBAR.with(|cell| *cell.borrow_mut() = Some(t));
    }
}

/// Сменить «Играть» / «Пауза». Вызывать в главном потоке.
pub fn thumbar_set_playing(playing: bool) {
    THUMBAR.with(|t| {
        if let Some(t) = t.borrow_mut().as_mut() {
            t.playing = playing;
            if t.added {
                let _ = unsafe { t.list.ThumbBarUpdateButtons(t.hwnd, &[t.play_button()]) };
            }
        }
    });
}

/// Сменить подписи кнопок (язык интерфейса). Вызывать в главном потоке.
pub fn thumbar_set_labels(labels: [String; 4]) {
    THUMBAR.with(|t| {
        if let Some(t) = t.borrow_mut().as_mut() {
            t.labels = labels;
            if t.added {
                let _ = unsafe { t.list.ThumbBarUpdateButtons(t.hwnd, &t.buttons()) };
            }
        }
    });
}

// ---------- Список на значке в панели задач ----------

/// Пункты «Задачи» в меню значка на панели задач (правый клик): ярлыки на эту же программу с командой
/// (--play-pause …). Уже запущенная копия получает команду через cmd.request.
pub fn set_jump_list(tasks: &[(String, &str)]) -> windows::core::Result<()> {
    use windows::{
        Win32::{
            Storage::EnhancedStorage::PKEY_Title,
            System::Com::StructuredStorage::PROPVARIANT,
            UI::Shell::{
                Common::{IObjectArray, IObjectCollection},
                DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
                PropertiesSystem::IPropertyStore, ShellLink,
            },
        },
        core::{HSTRING, Interface},
    };
    let Ok(exe) = std::env::current_exe() else { return Ok(()) };
    let exe = HSTRING::from(exe.as_os_str());
    unsafe {
        let list: ICustomDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        let mut slots = 0u32;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;
        let items: IObjectCollection = CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for (title, arg) in tasks {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&exe)?;
            link.SetArguments(&HSTRING::from(*arg))?;
            link.SetIconLocation(&exe, 0)?;
            link.SetDescription(&HSTRING::from(title.as_str()))?;
            let props: IPropertyStore = link.cast()?;
            props.SetValue(&PKEY_Title, &PROPVARIANT::from(title.as_str()))?;
            props.Commit()?;
            items.AddObject(&link)?;
        }
        list.AddUserTasks(&items.cast::<IObjectArray>()?)?;
        list.CommitList()?;
    }
    Ok(())
}
