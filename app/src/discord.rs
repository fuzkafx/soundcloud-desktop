//! Discord Rich Presence: «Слушает SoundCloud» с треком, обложкой, временем и кнопкой (порт src/discord.js).
//! Связь с Discord для компьютера — через именованный канал \\.\pipe\discord-ipc-N.
//! Discord не запущен — тихо пробуем снова раз в 20 секунд. Всё общение — в отдельном потоке.

use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::io::AsRawHandle,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use tauri::AppHandle;
use windows::Win32::{Foundation::HANDLE, System::Pipes::PeekNamedPipe};

use crate::log;

const CLIENT_ID: &str = "1571638526808690769";
const ICON_URL: &str = "https://raw.githubusercontent.com/fuzkafx/soundcloud-desktop/main/assets/icon-512.png";
const RETRY: Duration = Duration::from_secs(20);
/// Статус повторяется и без изменений: иначе перезапуск Discord не заметить до смены трека.
const RESEND: Duration = Duration::from_secs(30);
/// Сколько ждать ответа: зависший Discord не должен навсегда занять поток.
const ANSWER: Duration = Duration::from_secs(5);

static CONNECTED: AtomicBool = AtomicBool::new(false);

/// Есть ли связь с Discord (для страницы настроек).
pub fn connected() -> bool {
    CONNECTED.load(Ordering::Relaxed)
}

enum Msg {
    Enable(bool),
    State(Value),
    Label(String),
}

static TX: Mutex<Option<mpsc::Sender<Msg>>> = Mutex::new(None);

fn send(m: Msg) {
    if let Ok(tx) = TX.lock()
        && let Some(tx) = tx.as_ref()
    {
        let _ = tx.send(m);
    }
}

pub fn start(app: AppHandle, enabled: bool, label: String) {
    let (tx, rx) = mpsc::channel();
    if let Ok(mut t) = TX.lock() {
        *t = Some(tx);
    }
    std::thread::spawn(move || worker(app, rx, enabled, label));
}

pub fn set_enabled(on: bool) {
    send(Msg::Enable(on));
}

pub fn update(state: &Value) {
    send(Msg::State(state.clone()));
}

pub fn set_label(label: String) {
    send(Msg::Label(label));
}

// ---------- Протокол ----------

struct Conn {
    pipe: File,
    nonce: u64,
}

impl Conn {
    fn open() -> Option<Conn> {
        (0..10).find_map(|i| {
            let pipe = OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok()?;
            let mut c = Conn { pipe, nonce: 0 };
            match c.handshake() {
                Ok(()) => Some(c),
                Err(e) => {
                    log(&format!("discord: handshake on pipe {i} failed: {e}"));
                    None
                }
            }
        })
    }

    fn write(&mut self, op: u32, payload: &Value) -> io::Result<()> {
        let body = payload.to_string();
        let mut buf = Vec::with_capacity(8 + body.len());
        buf.extend_from_slice(&op.to_le_bytes());
        buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
        buf.extend_from_slice(body.as_bytes());
        self.pipe.write_all(&buf)
    }

    /// Прочитать ровно столько байт, но не ждать дольше ANSWER.
    fn fill(&mut self, buf: &mut [u8]) -> io::Result<()> {
        let end = Instant::now() + ANSWER;
        let mut got = 0;
        while got < buf.len() {
            let mut ready = 0u32;
            unsafe { PeekNamedPipe(HANDLE(self.pipe.as_raw_handle()), None, 0, None, Some(&mut ready), None)? };
            let n = (ready as usize).min(buf.len() - got);
            if n > 0 {
                self.pipe.read_exact(&mut buf[got..got + n])?;
                got += n;
            } else if Instant::now() >= end {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "no answer"));
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(())
    }

    fn read(&mut self) -> io::Result<(u32, Value)> {
        let mut head = [0u8; 8];
        self.fill(&mut head)?;
        let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if len > 1 << 20 {
            return Err(io::Error::other("frame too large"));
        }
        let mut body = vec![0u8; len];
        self.fill(&mut body)?;
        Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
    }

    /// Ответ на команду. 2 — Discord закрыл соединение, 3 — ping (отвечаем pong).
    fn reply(&mut self) -> io::Result<Value> {
        loop {
            match self.read()? {
                (1, v) => return Ok(v),
                (2, v) => return Err(io::Error::other(format!("closed by discord: {v}"))),
                (3, v) => self.write(4, &v)?,
                _ => {}
            }
        }
    }

    fn handshake(&mut self) -> io::Result<()> {
        self.write(0, &json!({ "v": 1, "client_id": CLIENT_ID }))?;
        let v = self.reply()?;
        if v["evt"] == "READY" { Ok(()) } else { Err(io::Error::other(format!("unexpected: {v}"))) }
    }

    /// activity = None — убрать статус.
    fn set_activity(&mut self, activity: Option<Value>) -> io::Result<()> {
        self.nonce += 1;
        let mut args = json!({ "pid": std::process::id() });
        if let Some(a) = activity {
            args["activity"] = a;
        }
        self.write(1, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": self.nonce.to_string() }))?;
        let v = self.reply()?;
        if v["evt"] == "ERROR" {
            log(&format!("discord: SET_ACTIVITY error: {}", v["data"]));
        }
        Ok(())
    }
}

// ---------- Состояние плеера → статус ----------

/// Discord требует от 2 до `max` символов в текстовых полях.
fn fit(s: &str, max: usize) -> String {
    let s = s.trim();
    let n = s.chars().count();
    if n < 2 {
        format!("{s:<2}")
    } else if n > max {
        let mut out: String = s.chars().take(max - 1).collect();
        out.push('…');
        out
    } else {
        s.to_string()
    }
}

/// Обложка покрупнее: …-t200x200.jpg → …-t500x500.jpg
fn big_art(url: &str) -> String {
    let b = url.as_bytes();
    let mut i = 0;
    while let Some(p) = url[i..].find("-t").map(|p| p + i) {
        let mut j = p + 2;
        let d1 = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > d1 && j < b.len() && b[j] == b'x' {
            j += 1;
            let d2 = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > d2 && j < b.len() && b[j] == b'.' {
                return format!("{}-t500x500{}", &url[..p], &url[j..]);
            }
        }
        i = p + 2;
    }
    url.to_string()
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn activity(s: &Value, label: &str, start: i64) -> Value {
    let title = s["title"].as_str().unwrap_or("");
    let artist = s["artist"].as_str().unwrap_or("");
    let url = s["url"].as_str().filter(|u| u.starts_with("https://soundcloud.com/"));
    let art = s["art"].as_str().filter(|a| a.starts_with("https://")).map(big_art);
    let mut a = json!({
        "type": 2,                // Listening
        "status_display_type": 2, // в списке участников — название трека
        "details": fit(title, 128),
        "state": fit(if artist.is_empty() { "SoundCloud" } else { artist }, 128),
        "assets": { "large_image": art.clone().unwrap_or_else(|| ICON_URL.into()), "large_text": fit(title, 128) },
        "timestamps": { "start": start },
        "instance": false,
    });
    let dur = s["dur"].as_f64().unwrap_or(0.0);
    if dur > 0.0 {
        a["timestamps"]["end"] = json!(start + (dur * 1000.0).round() as i64);
    }
    if art.is_some() {
        a["assets"]["small_image"] = json!(ICON_URL);
        a["assets"]["small_text"] = json!("SoundCloud Desktop");
    }
    if let Some(url) = url {
        a["details_url"] = json!(url);
        a["assets"]["large_url"] = json!(url);
        a["buttons"] = json!([{ "label": fit(label, 32), "url": url }]);
    }
    a
}

#[derive(PartialEq)]
enum Sent {
    Nothing,
    Clear,
    Track(String, i64),
}

fn push(c: &mut Conn, s: &Value, label: &str, sent: &mut Sent) -> io::Result<()> {
    let title = s["title"].as_str().unwrap_or("").trim();
    let playing = s["playing"].as_bool() == Some(true) && s["offline"].as_bool() != Some(true);
    if title.is_empty() || !playing {
        if *sent != Sent::Clear {
            c.set_activity(None)?;
            *sent = Sent::Clear;
        }
        return Ok(());
    }
    let start = now_ms() - (s["pos"].as_f64().unwrap_or(0.0) * 1000.0).round() as i64;
    // не дёргать Discord каждую секунду: только смена трека, паузы или перемотка (сдвиг больше 3 с)
    let key = format!("{title}|{}|{}|{label}", s["artist"], s["url"]);
    if let Sent::Track(k, st) = sent
        && *k == key
        && (*st - start).abs() < 3000
    {
        return Ok(());
    }
    c.set_activity(Some(activity(s, label, start)))?;
    *sent = Sent::Track(key, start);
    Ok(())
}

fn worker(app: AppHandle, rx: mpsc::Receiver<Msg>, mut enabled: bool, mut label: String) {
    let mut conn: Option<Conn> = None;
    let mut next_try = Instant::now();
    let mut state = Value::Null;
    let mut sent = Sent::Nothing;
    let mut sent_at = Instant::now();
    loop {
        // всё, что накопилось, — разом: важно только последнее состояние
        let mut msgs = Vec::new();
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(m) => msgs.push(m),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        msgs.extend(rx.try_iter());
        for m in msgs {
            match m {
                Msg::State(s) => state = s,
                Msg::Label(l) => {
                    label = l;
                    sent = Sent::Nothing;
                }
                Msg::Enable(on) if on != enabled => {
                    enabled = on;
                    if on {
                        next_try = Instant::now();
                    } else if let Some(mut c) = conn.take() {
                        let _ = c.set_activity(None);
                        log("discord: disabled");
                    }
                    sent = Sent::Nothing;
                }
                Msg::Enable(_) => {}
            }
        }
        if CONNECTED.swap(conn.is_some(), Ordering::Relaxed) != conn.is_some() {
            crate::settings_changed(&app);
        }
        if !enabled {
            continue;
        }
        if conn.is_none() {
            if Instant::now() < next_try {
                continue;
            }
            conn = Conn::open();
            if conn.is_none() {
                next_try = Instant::now() + RETRY;
                continue;
            }
            log("discord: connected");
            sent = Sent::Nothing;
        }
        if sent_at.elapsed() >= RESEND {
            sent = Sent::Nothing;
        }
        if let Some(c) = conn.as_mut() {
            let nonce = c.nonce;
            if let Err(e) = push(c, &state, &label, &mut sent) {
                log(&format!("discord: disconnected: {e}"));
                conn = None;
                next_try = Instant::now() + RETRY;
            } else if c.nonce != nonce {
                sent_at = Instant::now();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fits_discord_limits() {
        assert_eq!(fit("a", 128), "a ");
        assert_eq!(fit("  ok ", 128), "ok");
        assert_eq!(fit(&"x".repeat(40), 32).chars().count(), 32);
    }

    #[test]
    fn artwork_is_enlarged() {
        assert_eq!(big_art("https://i1.sndcdn.com/artworks-abc-t200x200.jpg"), "https://i1.sndcdn.com/artworks-abc-t500x500.jpg");
        assert_eq!(big_art("https://i1.sndcdn.com/a-t-b.jpg"), "https://i1.sndcdn.com/a-t-b.jpg");
    }

    #[test]
    fn activity_has_button_only_for_soundcloud_links() {
        let s = json!({ "title": "Song", "artist": "Band", "url": "https://soundcloud.com/band/song", "art": "", "dur": 100.0 });
        let a = activity(&s, "Listen", 1000);
        assert_eq!(a["buttons"][0]["url"], "https://soundcloud.com/band/song");
        assert_eq!(a["timestamps"]["end"], 101_000);
        let s = json!({ "title": "Song", "url": "https://evil.example/" });
        assert!(activity(&s, "Listen", 0).get("buttons").is_none());
    }
}
