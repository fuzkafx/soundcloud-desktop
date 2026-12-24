//! Какие адреса открываются внутри приложения, а какие — в системном браузере.

use url::Url;

/// Домены (вместе с поддоменами), которые открываются внутри приложения.
const INTERNAL_SUFFIXES: &[&str] = &[
    "soundcloud.com",
    "sndcdn.com",
    // вход через Google / Apple / Facebook
    "google.com",
    "googleusercontent.com",
    "gstatic.com",
    "youtube.com",
    "apple.com",
    "facebook.com",
    "fbcdn.net",
];

fn matches_suffix(host: &str, suffix: &str) -> bool {
    host == suffix || (host.len() > suffix.len() && host.ends_with(suffix) && host.as_bytes()[host.len() - suffix.len() - 1] == b'.')
}

/// Национальные зоны Google: google.ru, google.com.tr, google.co.uk (и их поддомены).
fn is_google_cctld(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let cc = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_lowercase());
    labels.iter().enumerate().any(|(i, &l)| {
        if l != "google" {
            return false;
        }
        match &labels[i + 1..] {
            [tld] => cc(tld),
            [mid, tld] => (*mid == "com" || *mid == "co") && cc(tld),
            _ => false,
        }
    })
}

pub fn is_internal(url: &Url) -> bool {
    // всплывающее окно входа сначала открывается пустым (about:blank), потом уходит на страницу провайдера
    if url.scheme() == "about" {
        return true;
    }
    let Some(host) = url.host_str() else { return false };
    let host = host.to_ascii_lowercase();
    INTERNAL_SUFFIXES.iter().any(|s| matches_suffix(&host, s)) || is_google_cctld(&host)
}

/// Куда отправить ссылку, которую страница хочет открыть в новом окне.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewWindow {
    /// страница самого сайта — в главное окно, без второго плеера
    Main,
    /// вход и оплата: странице нужен ответ из нового окна
    Popup,
    /// всё остальное — в браузер по умолчанию
    Browser,
}

/// Справочные разделы SoundCloud: вход для них не нужен, в браузере их удобнее читать и сохранять.
const INFO_HOSTS: &[&str] = &["help.", "community.", "press.", "blog.", "developers.", "copyright.", "status."];
/// Службы оплаты подписки.
const PAYMENT: &[&str] = &["recurly.com", "paypal.com", "stripe.com"];

pub fn new_window(url: &Url) -> NewWindow {
    if url.scheme() == "about" {
        return NewWindow::Popup; // окно входа открывается пустым и только потом уходит на свою страницу
    }
    let Some(host) = url.host_str().map(str::to_ascii_lowercase).filter(|_| is_web(url)) else { return NewWindow::Browser };
    let path = url.path().to_ascii_lowercase();
    let starts = |list: &[&str]| list.iter().any(|p| path == *p || path.starts_with(&format!("{p}/")));
    if matches!(host.as_str(), "soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com") {
        let sign_in = starts(&["/signin", "/connect", "/login", "/logout", "/oauth", "/auth"]);
        return if sign_in { NewWindow::Popup } else { NewWindow::Main };
    }
    if matches_suffix(&host, "soundcloud.com") {
        return if INFO_HOSTS.iter().any(|p| host.starts_with(p)) { NewWindow::Browser } else { NewWindow::Popup };
    }
    let google = host.strip_prefix("accounts.").is_some_and(|h| h == "google.com" || h == "youtube.com" || is_google_cctld(h));
    let apple = matches!(host.as_str(), "appleid.apple.com" | "idmsa.apple.com");
    // у Facebook в новом окне открывают и вход, и «Поделиться»: второе — в браузер, там человек уже вошёл
    let facebook = matches_suffix(&host, "facebook.com")
        && (starts(&["/login", "/login.php", "/oauth", "/dialog", "/privacy/consent"])
            || path.trim_start_matches('/').split_once('/').is_some_and(|(v, rest)| v.starts_with('v') && rest.starts_with("dialog/")));
    if google || apple || facebook || PAYMENT.iter().any(|d| matches_suffix(&host, d)) {
        return NewWindow::Popup;
    }
    NewWindow::Browser
}

/// Сам SoundCloud (soundcloud.com и поддомены).
pub fn is_soundcloud(url: &Url) -> bool {
    url.host_str().is_some_and(|h| matches_suffix(&h.to_ascii_lowercase(), "soundcloud.com"))
}

pub fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

/// Адрес для журнала: без параметров и якоря. При входе через Google / Apple / Facebook в них лежат
/// одноразовые коды и ключи, а журнал пользователь может приложить к сообщению об ошибке.
pub fn for_log(url: &Url) -> String {
    match url.scheme() {
        "http" | "https" => format!("{}://{}{}", url.scheme(), url.host_str().unwrap_or(""), url.path()),
        "about" => url.as_str().split(['?', '#']).next().unwrap_or("about:").to_string(),
        other => format!("{other}:…"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn internal(s: &str) -> bool {
        is_internal(&Url::parse(s).unwrap())
    }

    #[test]
    fn soundcloud_and_login_providers_are_internal() {
        for u in [
            "https://soundcloud.com/discover",
            "https://m.soundcloud.com/x",
            "https://i1.sndcdn.com/a.jpg",
            "https://accounts.google.com/o/oauth2",
            "https://www.google.ru/",
            "https://google.com.tr/",
            "https://www.google.co.uk/",
            "https://appleid.apple.com/auth",
            "https://www.facebook.com/dialog/oauth",
            "about:blank",
        ] {
            assert!(internal(u), "{u}");
        }
    }

    #[test]
    fn new_windows_go_to_the_right_place() {
        let go = |s: &str| new_window(&Url::parse(s).unwrap());
        for u in ["https://soundcloud.com/band/song", "https://soundcloud.com/", "https://m.soundcloud.com/x", "https://soundcloud.com/authors"] {
            assert_eq!(go(u), NewWindow::Main, "{u}");
        }
        for u in [
            "about:blank",
            "https://soundcloud.com/signin",
            "https://soundcloud.com/connect/session",
            "https://secure.soundcloud.com/web-auth?x=1",
            "https://checkout.soundcloud.com/go",
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://accounts.google.ru/signin",
            "https://accounts.youtube.com/accounts/SetSID",
            "https://appleid.apple.com/auth/authorize",
            "https://www.facebook.com/v19.0/dialog/oauth?client_id=1",
            "https://www.facebook.com/dialog/oauth",
            "https://m.facebook.com/login.php",
            "https://www.paypal.com/checkoutnow",
        ] {
            assert_eq!(go(u), NewWindow::Popup, "{u}");
        }
        for u in [
            "https://www.facebook.com/sharer/sharer.php?u=x",
            "https://help.soundcloud.com/hc/en-us",
            "https://support.google.com/accounts",
            "https://accounts.google.com.evil.io/",
            "https://twitter.com/intent/tweet",
            "https://example.com/",
            "mailto:a@b.c",
        ] {
            assert_eq!(go(u), NewWindow::Browser, "{u}");
        }
    }

    #[test]
    fn soundcloud_detection() {
        assert!(is_soundcloud(&Url::parse("https://soundcloud.com/discover").unwrap()));
        assert!(is_soundcloud(&Url::parse("https://secure.soundcloud.com/x").unwrap()));
        assert!(!is_soundcloud(&Url::parse("https://accounts.google.com/").unwrap()));
        assert!(!is_soundcloud(&Url::parse("about:blank").unwrap()));
    }

    #[test]
    fn log_has_no_sign_in_codes() {
        let log = |s: &str| for_log(&Url::parse(s).unwrap());
        assert_eq!(log("https://accounts.google.com/o/oauth2/v2/auth?code=SECRET&state=X#id_token=Y"), "https://accounts.google.com/o/oauth2/v2/auth");
        assert_eq!(log("https://user:pass@soundcloud.com/signin?x=1"), "https://soundcloud.com/signin");
        assert_eq!(log("mailto:someone@example.com?subject=hi"), "mailto:…");
        assert_eq!(log("data:text/html,<b>x</b>"), "data:…");
        assert_eq!(log("about:blank#x"), "about:blank");
    }

    #[test]
    fn everything_else_is_external() {
        for u in [
            "https://evil-google.com/",
            "https://google.com.evil.io/",
            "https://googlex.ru/",
            "https://notsoundcloud.com/",
            "https://soundcloud.com.evil.io/",
            "https://google.community/",
            "https://github.com/fuzkafx/soundcloud-desktop",
            "mailto:a@b.c",
        ] {
            assert!(!internal(u), "{u}");
        }
    }
}
