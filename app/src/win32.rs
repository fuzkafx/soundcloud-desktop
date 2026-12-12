//! Всё, что в Electron-версии делалось через koffi: стили окна мини-плеера,
//! показ без фокуса, кнопки на превью в панели задач; плюс сообщения Windows главному окну
//! (смена мониторов, завершение работы).

use std::{cell::RefCell, sync::OnceLock};

use tauri::AppHandle;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Shell::{
                DefSubclassProc, ITaskbarList3, SetWindowSubclass, TaskbarList, THBF_ENABLED, THBN_CLICKED, THB_FLAGS,
                THB_ICON, THB_TOOLTIP, THUMBBUTTON,
            },
            WindowsAndMessaging::{
                CreateIcon, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, HICON, HWND_NOTOPMOST,
                HWND_TOPMOST, IsIconic, IsWindowVisible, RegisterWindowMessageW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED,
                SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
                WM_COMMAND, WM_DISPLAYCHANGE, WM_ENDSESSION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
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

/// Поднять окно поверх остальных, не забирая фокус (рабочий стол на переднем плане после Win+D).
pub fn raise_topmost(h: isize) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

/// Вернуть окно из «поверх всех» в обычный режим.
pub fn drop_topmost(h: isize) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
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

/// Какое окно сейчас на переднем плане (дескриптор и класс): для журнала и для сторожа Win+D.
pub fn foreground() -> (isize, String) {
    unsafe {
        let w = GetForegroundWindow();
        let mut buf = [0u16; 128];
        let n = GetClassNameW(w, &mut buf) as usize;
        (w.0 as isize, String::from_utf16_lossy(&buf[..n]))
    }
}

/// Вывести окно на передний план (меню из трея / мини-плеера должно получить фокус для клавиатуры).
pub fn force_foreground(h: isize) -> bool {
    unsafe { windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd(h)).as_bool() }
}

/// Нажата ли сейчас левая или правая кнопка мыши.
pub fn mouse_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 || (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0 }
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
                crate::log(&format!("thumbar: buttons added"));
            }
            Err(e) => crate::log(&format!("thumbar: add failed (will retry on TaskbarButtonCreated): {e}")),
        }
    }
}

unsafe extern "system" fn subclass_proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_DISPLAYCHANGE {
        // монитор отключили, сменили разрешение или масштаб — мини-плеер мог оказаться за краем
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
            let _ = app.run_on_main_thread(move || crate::player_cmd(&a, cmd, serde_json::Value::Null));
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
