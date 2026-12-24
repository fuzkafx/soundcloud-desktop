//! Медиапанель Windows (рядом с громкостью, на экране блокировки, кнопки наушников и клавиатуры):
//! название, обложка, пауза, переключение и перемотка.
//!
//! У WebView2 есть своя, но она подписана «Microsoft Edge», не знает обложку SoundCloud крупнее 50 пикселей и
//! пропадает вместе со страницей. Поэтому встроенная выключена (HardwareMediaKeyHandling в BROWSER_ARGS).

use std::sync::mpsc;

#[allow(unused_imports)]
use crate::*;
use windows::{
    Foundation::{TimeSpan, TypedEventHandler, Uri},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, SystemMediaTransportControls,
        SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    },
    Storage::Streams::RandomAccessStreamReference,
    Win32::{
        Foundation::HWND,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx},
            WinRT::ISystemMediaTransportControlsInterop,
        },
    },
    core::{HSTRING, Result, factory},
};

static PANEL: Mutex<Option<SystemMediaTransportControls>> = Mutex::new(None);
/// Номер панели: главное окно пересоздали — в новую всё пишется заново.
static PANEL_ID: AtomicUsize = AtomicUsize::new(0);
static TX: Mutex<Option<mpsc::Sender<Value>>> = Mutex::new(None);
/// Длительность текущего трека, секунды × 1000: перемотка приходит в секундах, а странице нужна доля.
static DURATION: AtomicU64 = AtomicU64::new(0);

/// Секунды → единицы Windows (100 нс).
fn span(sec: f64) -> TimeSpan {
    TimeSpan { Duration: (sec.max(0.0) * 1e7) as i64 }
}

fn pressed(app: &AppHandle, b: SystemMediaTransportControlsButton) {
    let cmd = match b {
        SystemMediaTransportControlsButton::Play => "resume",
        SystemMediaTransportControlsButton::Pause | SystemMediaTransportControlsButton::Stop => "pause",
        SystemMediaTransportControlsButton::Next => "next",
        SystemMediaTransportControlsButton::Previous => "prev",
        _ => return,
    };
    log(&format!("media panel: {cmd}"));
    player::command(app, cmd, Value::Null);
}

fn open(app: &AppHandle, h: isize) -> Result<SystemMediaTransportControls> {
    let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
    let panel: SystemMediaTransportControls = unsafe { interop.GetForWindow(HWND(h as *mut _))? };
    panel.SetIsEnabled(false)?;
    panel.SetIsPlayEnabled(true)?;
    panel.SetIsPauseEnabled(true)?;
    panel.SetIsStopEnabled(true)?;
    panel.SetIsNextEnabled(true)?;
    panel.SetIsPreviousEnabled(true)?;
    let a = app.clone();
    panel.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(
        move |_, args| {
            if let Some(args) = args.as_ref() {
                pressed(&a, args.Button()?);
            }
            Ok(())
        },
    ))?;
    let a = app.clone();
    panel.PlaybackPositionChangeRequested(
        &TypedEventHandler::<SystemMediaTransportControls, PlaybackPositionChangeRequestedEventArgs>::new(move |_, args| {
            let dur = DURATION.load(Ordering::Relaxed) as f64 / 1000.0;
            if let Some(args) = args.as_ref()
                && dur > 0.0
            {
                let sec = args.RequestedPlaybackPosition()?.Duration as f64 / 1e7;
                player::command(&a, "seek", json!((sec / dur).clamp(0.0, 1.0)));
            }
            Ok(())
        }),
    )?;
    Ok(panel)
}

/// Привязать панель к главному окну. Вызывать в главном потоке, после каждого создания окна.
pub(crate) fn attach(app: &AppHandle, h: isize) {
    match open(app, h) {
        Ok(p) => {
            if let Ok(mut panel) = PANEL.lock() {
                *panel = Some(p);
            }
            PANEL_ID.fetch_add(1, Ordering::Relaxed);
            log("media panel attached");
        }
        Err(e) => log(&format!("media panel unavailable: {e}")),
    }
}

/// Обращения к панели идут в другой процесс Windows, поэтому в своём потоке, а не в главном.
pub(crate) fn start() {
    let (tx, rx) = mpsc::channel();
    if let Ok(mut t) = TX.lock() {
        *t = Some(tx);
    }
    std::thread::spawn(move || worker(rx));
}

pub(crate) fn update(state: &Value) {
    if let Ok(tx) = TX.lock()
        && let Some(tx) = tx.as_ref()
    {
        let _ = tx.send(state.clone());
    }
}

/// Что сейчас показано на панели.
struct Shown {
    enabled: bool,
    track: String,
    playing: Option<bool>,
    /// позиция и когда её сообщили
    pos: (f64, Instant),
}

impl Shown {
    fn new() -> Shown {
        Shown { enabled: false, track: String::new(), playing: None, pos: (0.0, Instant::now()) }
    }

    fn apply(&mut self, panel: &SystemMediaTransportControls, s: &Value) -> Result<()> {
        let text = |k: &str| s[k].as_str().unwrap_or("");
        let (title, artist, art) = (text("title"), text("artist"), text("art"));
        let (pos, dur) = (s["pos"].as_f64().unwrap_or(0.0), s["dur"].as_f64().unwrap_or(0.0));
        if title.is_empty() || s["offline"].as_bool() == Some(true) {
            if self.enabled {
                *self = Shown::new();
                panel.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
                panel.DisplayUpdater()?.ClearAll()?;
                panel.DisplayUpdater()?.Update()?;
                panel.SetIsEnabled(false)?;
            }
            return Ok(());
        }
        if !self.enabled {
            panel.SetIsEnabled(true)?;
            self.enabled = true;
        }
        let track = format!("{title}\n{artist}\n{art}");
        let new_track = track != self.track;
        if new_track {
            self.track = track;
            let d = panel.DisplayUpdater()?;
            d.ClearAll()?;
            d.SetType(MediaPlaybackType::Music)?;
            let m = d.MusicProperties()?;
            m.SetTitle(&HSTRING::from(title))?;
            m.SetArtist(&HSTRING::from(artist))?;
            if art.starts_with("https://") {
                let uri = Uri::CreateUri(&HSTRING::from(art.replace("-t200x200.", "-t500x500.")))?;
                d.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&uri)?)?;
            }
            d.Update()?;
        }
        let playing = s["playing"].as_bool() == Some(true);
        let play_changed = self.playing != Some(playing);
        if play_changed {
            self.playing = Some(playing);
            panel.SetPlaybackStatus(if playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
        }
        // Windows сама двигает полоску; ей хватает отметки раз в 5 секунд, при перемотке и на паузе
        let passed = if playing { self.pos.1.elapsed().as_secs_f64() } else { 0.0 };
        let jumped = (pos - self.pos.0 - passed).abs() > 2.0;
        if new_track || play_changed || jumped || (playing && passed >= 5.0) {
            self.pos = (pos, Instant::now());
            DURATION.store((dur * 1000.0) as u64, Ordering::Relaxed);
            let t = SystemMediaTransportControlsTimelineProperties::new()?;
            t.SetStartTime(span(0.0))?;
            t.SetMinSeekTime(span(0.0))?;
            t.SetEndTime(span(dur))?;
            t.SetMaxSeekTime(span(dur))?;
            t.SetPosition(span(pos.min(dur)))?;
            panel.UpdateTimelineProperties(&t)?;
        }
        Ok(())
    }
}

fn worker(rx: mpsc::Receiver<Value>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut shown = Shown::new();
    let mut panel_id = 0;
    let mut failed = false;
    while let Ok(mut state) = rx.recv() {
        // важно только последнее состояние
        while let Ok(newer) = rx.try_recv() {
            state = newer;
        }
        let id = PANEL_ID.load(Ordering::Relaxed);
        let Some(panel) = PANEL.lock().ok().and_then(|p| p.clone()) else { continue };
        if id != panel_id {
            panel_id = id;
            shown = Shown::new();
        }
        if let Err(e) = shown.apply(&panel, &state) {
            if !failed {
                log(&format!("media panel update failed: {e}"));
            }
            failed = true;
            shown = Shown::new();
        } else {
            failed = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_become_windows_ticks() {
        assert_eq!(span(1.5).Duration, 15_000_000);
        assert_eq!(span(-3.0).Duration, 0);
    }
}
