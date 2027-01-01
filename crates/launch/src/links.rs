//! Addresses of gevrek's own (`gevrek://search?q=tea`), so that a key
//! tool, a script or a note can open the launcher.
//!
//! Any page, letter or chat can hold such an address, so none is trusted:
//! it may open the launcher with a text in it (nothing is chosen), and ask
//! for what does no harm and can be undone ([`may_run`]). Everything else
//! of the shell's is only shown, for the person to press Enter on.

/// What an address asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// The launcher, with this in it.
    Launcher(String),
    /// Something the shell does, by its name (`night_light`).
    Command(String),
}

/// The longest address that is read, and the longest text in one.
const LONGEST: usize = 4096;
const LONGEST_TEXT: usize = 1024;

/// What the shell does at once when an address asks for it. All of it can
/// be undone by asking again or for the opposite.
const HARMLESS: &[&str] = &[
    "launcher",
    "control_center",
    "notification_center",
    "window_switcher",
    "volume_up",
    "volume_down",
    "volume_mute",
    "brightness_up",
    "brightness_down",
    "media_play_pause",
    "media_next",
    "media_previous",
    "media_stop",
    "do_not_disturb",
    "night_light",
    "tutorial",
    "welcome",
];

/// Whether an address alone is enough for this command of the shell's.
pub fn may_run(command: &str) -> bool {
    HARMLESS.contains(&command)
}

/// Read an address; an error says what is wrong with it.
pub fn read(address: &str) -> Result<Link, String> {
    if address.len() > LONGEST {
        return Err("the address is too long".to_string());
    }
    if address.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("an address has no blanks in it (%20 stands for one)".to_string());
    }
    let (scheme, rest) = address
        .split_once("://")
        .ok_or("this is no address of gevrek's (gevrek://…)")?;
    if !scheme.eq_ignore_ascii_case("gevrek") {
        return Err("this is no address of gevrek's (gevrek://…)".to_string());
    }
    if rest.contains('#') {
        return Err("a # has to be written %23".to_string());
    }
    let (way, query) = rest.split_once('?').unwrap_or((rest, ""));
    let way = way.strip_suffix('/').unwrap_or(way).to_ascii_lowercase();
    let mut text = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name != "q" {
            return Err(format!("{name} is not known here"));
        }
        if text.replace(plain(value)?).is_some() {
            return Err("q is there twice".to_string());
        }
    }
    let parts: Vec<&str> = way.split('/').collect();
    match (parts.as_slice(), text) {
        (["search"], text) => Ok(Link::Launcher(text.unwrap_or_default())),
        // `tool/emoji?q=tea`: a tool's word, and what comes after it.
        (["tool", word], text) if is_name(word) => Ok(Link::Launcher(format!(
            "{word} {}",
            text.unwrap_or_default()
        ))),
        (["command", name], None) if is_name(name) => Ok(Link::Command(name.to_string())),
        _ => Err("gevrek://search?q=…, tool/<word>?q=… and command/<name> are known".to_string()),
    }
}

fn is_name(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A value with its `%20`s read. (A `+` stays one: `2+2` is a sum.)
fn plain(value: &str) -> Result<String, String> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut rest = value.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let mut digit = || rest.next().and_then(|c| (c as char).to_digit(16));
        let (Some(high), Some(low)) = (digit(), digit()) else {
            return Err("a % is not followed by two digits".to_string());
        };
        bytes.push((high * 16 + low) as u8);
    }
    let text = String::from_utf8(bytes).map_err(|_| "the text is no UTF-8".to_string())?;
    if text.len() > LONGEST_TEXT {
        return Err("the text is too long".to_string());
    }
    if text.chars().any(char::is_control) {
        return Err("the text has control characters in it".to_string());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_opens_the_launcher_or_names_a_command() {
        let launcher = |text: &str| Ok(Link::Launcher(text.to_string()));
        assert_eq!(read("gevrek://search"), launcher(""));
        assert_eq!(
            read("GEVREK://Search/?q=20%25%20off%20150"),
            launcher("20% off 150")
        );
        assert_eq!(read("gevrek://search?q=2+2"), launcher("2+2"));
        assert_eq!(read("gevrek://tool/emoji?q=tea"), launcher("emoji tea"));
        assert_eq!(
            read("gevrek://command/night_light"),
            Ok(Link::Command("night_light".to_string()))
        );
    }

    #[test]
    fn what_is_not_quite_an_address_is_refused() {
        for address in [
            "https://search",
            "gevrek:search",
            "gevrek://",
            "gevrek://search?q=a b",
            "gevrek://search?q=%0Arm",
            "gevrek://search?q=%zz",
            "gevrek://search?q=%f",
            "gevrek://search?q=%ff",
            "gevrek://search?q=a&q=b",
            "gevrek://search?run=true",
            "gevrek://search#x",
            "gevrek://command/lock/now",
            "gevrek://command/lock?q=x",
            "gevrek://command/..",
        ] {
            assert!(read(address).is_err(), "{address}");
        }
        assert!(read(&format!("gevrek://search?q={}", "a".repeat(1025))).is_err());
        assert!(read(&format!("gevrek://search?q={}", "a".repeat(5000))).is_err());
    }

    #[test]
    fn an_address_alone_does_not_end_or_film_anything() {
        assert!(may_run("volume_up"));
        for name in ["lock", "logout", "power_menu", "displays_off", "mic_mute"] {
            assert!(!may_run(name), "{name}");
        }
        for name in ["screenshot_screen", "record_screen", "nothing"] {
            assert!(!may_run(name), "{name}");
        }
    }
}
