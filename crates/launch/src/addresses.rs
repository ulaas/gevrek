//! An address that is typed: `https://a.org`, `docs.rs/jiff`,
//! `localhost:3000`. A name with a dot in it is one only where it cannot be
//! a file's.

/// Endings that are taken for a page's. None that files have too (`.md`,
/// `.py`, `.zip`): those need a way behind them, or `https://` before.
const ENDINGS: &[&str] = &[
    "com", "org", "net", "io", "dev", "app", "edu", "gov", "info", "co", "ai", "me", "tv", "gg",
    "xyz", "eu", "uk", "de", "fr", "nl", "tr", "es", "it", "se", "no", "fi", "dk", "ch", "at",
    "be", "ca", "us", "au", "nz", "jp", "kr", "cn", "in", "br", "mx", "ie", "cz", "gr", "pt",
    "tech", "cloud", "site", "online", "blog", "news", "wiki", "page", "land", "fm", "to", "ly",
];
const WITH_A_WAY: &[&str] = &["rs", "sh", "pl", "so", "st", "is", "im", "la", "md"];

fn host_is(host: &str, has_more: bool) -> bool {
    if host == "localhost" {
        return has_more;
    }
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() >= 2
        && parts.iter().all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        && parts
            .last()
            .is_some_and(|end| ENDINGS.contains(end) || has_more && WITH_A_WAY.contains(end))
}

/// The whole address of what is typed, if it is one.
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty()
        || typed.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let lower = typed.to_lowercase();
    for scheme in ["https://", "http://"] {
        if let Some(rest) = lower.strip_prefix(scheme) {
            let host = rest.split(['/', '?', '#']).next()?;
            return (!host.is_empty() && !host.starts_with([':', '.'])).then(|| typed.to_string());
        }
    }
    // (`name@host` is a letter's address, not a page's.)
    if lower.contains("://") || lower.contains('@') {
        return None;
    }
    let end = lower.find(['/', '?', '#']).unwrap_or(lower.len());
    let (place, way) = lower.split_at(end);
    let (host, port) = match place.split_once(':') {
        Some((host, port)) => {
            port.parse::<u16>().ok().filter(|port| *port > 0)?;
            (host, true)
        }
        None => (place, false),
    };
    if !host_is(host, port || !way.is_empty()) {
        return None;
    }
    // (What runs on this machine or beside it seldom speaks TLS.)
    let here = host == "localhost" || host.parse::<std::net::Ipv4Addr>().is_ok();
    Some(format!("{}://{typed}", if here { "http" } else { "https" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_known_and_made_whole() {
        for (typed, whole) in [
            ("github.com", "https://github.com"),
            ("docs.rs/jiff", "https://docs.rs/jiff"),
            ("localhost:3000/a", "http://localhost:3000/a"),
            ("192.168.1.1", "http://192.168.1.1"),
            ("HTTPS://A.org/B", "HTTPS://A.org/B"),
            (
                "en.wikipedia.org/wiki/Rust#x",
                "https://en.wikipedia.org/wiki/Rust#x",
            ),
        ] {
            assert_eq!(address(typed).as_deref(), Some(whole), "{typed}");
        }
    }

    #[test]
    fn a_files_name_and_a_word_are_none() {
        for typed in [
            "main.rs",
            "readme.md",
            "archive.zip",
            "localhost",
            "firefox",
            "1.5",
            "a..com",
            "me@a.com",
            "file:///c:/x.exe",
            "javascript:alert(1)",
            "a.com:0",
            "a.com:99999",
            "-a.com",
            "https://",
            "c:\\a.com",
            "two words.com",
        ] {
            assert_eq!(address(typed), None, "{typed}");
        }
    }
}
