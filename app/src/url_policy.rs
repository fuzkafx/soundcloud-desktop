//! Какие адреса открываются внутри приложения, а какие — в системном браузере.
//! Порт `INTERNAL` / `isInternal` из src/main.js.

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

/// Сам SoundCloud (soundcloud.com и поддомены).
pub fn is_soundcloud(url: &Url) -> bool {
    url.host_str().is_some_and(|h| matches_suffix(&h.to_ascii_lowercase(), "soundcloud.com"))
}

pub fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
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
    fn soundcloud_detection() {
        assert!(is_soundcloud(&Url::parse("https://soundcloud.com/discover").unwrap()));
        assert!(is_soundcloud(&Url::parse("https://secure.soundcloud.com/x").unwrap()));
        assert!(!is_soundcloud(&Url::parse("https://accounts.google.com/").unwrap()));
        assert!(!is_soundcloud(&Url::parse("about:blank").unwrap()));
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
