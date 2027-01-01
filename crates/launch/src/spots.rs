//! Where a person goes back to: the machines of their `ssh` configuration,
//! the folders their editor had open, the pages their browser keeps, and
//! the pages of the system's settings.
//!
//! All of it is read from files that are there anyway, and nothing is
//! written into them. A Firefox keeps its bookmarks in a database, which is
//! not read.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// One place, and how it is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub name: String,
    pub detail: String,
    /// The address that opens it; for a machine, its name for `ssh`.
    pub opens: String,
}

impl Spot {
    fn new(name: impl Into<String>, detail: impl Into<String>, opens: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            detail: detail.into(),
            opens: opens.into(),
        }
    }
}

/// Whether it is safe as the name of a machine on a command line: nothing
/// in it is an option, or means something to a terminal.
pub fn is_host(name: &str) -> bool {
    !name.starts_with('-')
        && !name.is_empty()
        && name
            .chars()
            .all(|letter| letter.is_alphanumeric() || "._-@".contains(letter))
}

/// The machines of an `ssh` configuration, in its order. (Patterns name no
/// machine; other files it takes in are not followed.)
pub fn hosts(config: &str) -> Vec<Spot> {
    let mut found: Vec<Spot> = Vec::new();
    // Where the machines of the part being read begin.
    let mut part = 0;
    for line in config.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once(|c: char| c.is_whitespace() || c == '=') else {
            continue;
        };
        let value = value.trim_start_matches(['=', ' ', '\t']).trim_matches('"');
        match key.to_ascii_lowercase().as_str() {
            "host" => {
                part = found.len();
                for name in value.split_whitespace().filter(|name| is_host(name)) {
                    found.push(Spot::new(name, "ssh", name));
                }
            }
            "match" => part = found.len(),
            "hostname" => {
                for spot in &mut found[part..] {
                    spot.detail = format!("ssh  \u{b7}  {value}");
                }
            }
            _ => {}
        }
    }
    found
}

/// The folders an editor of the family of Visual Studio Code had open, by
/// its `storage.json`; `scheme`: what its addresses begin with.
pub fn projects(storage: &Value, editor: &str, scheme: &str) -> Vec<Spot> {
    let known = storage["profileAssociations"]["workspaces"].as_object();
    let mut found: Vec<Spot> = known
        .into_iter()
        .flatten()
        .filter_map(|(address, _)| {
            let opens = if let Some(path) = address.strip_prefix("file://") {
                format!("{scheme}://file{path}/")
            } else {
                // (A folder on another machine, or in a container.)
                format!("{scheme}://{}", address.replacen("://", "/", 1))
            };
            let shown = plain(address.split_once("://")?.1);
            let shown = shown.trim_end_matches('/');
            let name = shown.rsplit('/').next().filter(|name| !name.is_empty())?;
            let folder = shown.strip_suffix(name).unwrap_or("");
            let folder = folder.trim_end_matches('/');
            // (`/c:/work`: the stroke before a drive is not one.)
            let folder = match folder.as_bytes() {
                [b'/', _, b':', ..] => &folder[1..],
                _ => folder,
            };
            Some(Spot::new(
                name,
                format!("{editor}  \u{b7}  {folder}"),
                opens,
            ))
        })
        .collect();
    // (What was opened last is written last.)
    found.reverse();
    found
}

/// An address' `%20` and the like as the letters they are.
fn plain(address: &str) -> String {
    let bytes = address.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let coded = (bytes[at] == b'%')
            .then(|| address.get(at + 1..at + 3))
            .flatten()
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match coded {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The pages kept in a browser of Chromium's family, by its `Bookmarks`.
pub fn bookmarks(kept: &Value, browser: &str) -> Vec<Spot> {
    fn into(node: &Value, folder: &str, browser: &str, found: &mut Vec<Spot>) {
        let name = node["name"].as_str().unwrap_or("");
        if let Some(address) = node["url"].as_str() {
            // (A page, and not a program written as one: `javascript:`.)
            if address.starts_with("https://") || address.starts_with("http://") {
                let shown = if name.is_empty() { address } else { name };
                let place = if folder.is_empty() { browser } else { folder };
                found.push(Spot::new(
                    shown,
                    format!("{place}  \u{b7}  {address}"),
                    address,
                ));
            }
        }
        for child in node["children"].as_array().into_iter().flatten() {
            into(child, name, browser, found);
        }
    }
    let mut found = Vec::new();
    for root in kept["roots"].as_object().into_iter().flatten() {
        into(root.1, "", browser, &mut found);
    }
    found
}

/// The pages Firefox keeps, by one of the copies it makes of them each day
/// (`bookmarkbackups`): what it works with itself is a database it holds.
fn of_firefox(copy: &[u8]) -> Option<Vec<Spot>> {
    fn into(node: &Value, folder: &str, found: &mut Vec<Spot>) {
        let title = node["title"].as_str().unwrap_or("");
        let page = node["uri"]
            .as_str()
            .filter(|address| address.starts_with("https://") || address.starts_with("http://"));
        if let Some(address) = page {
            let place = if folder.is_empty() { "Firefox" } else { folder };
            found.push(Spot::new(
                if title.is_empty() { address } else { title },
                format!("{place}  \u{b7}  {address}"),
                address,
            ));
        }
        for child in node["children"].as_array().into_iter().flatten() {
            into(child, title, found);
        }
    }
    let packed = copy.strip_prefix(b"mozLz40\0")?;
    let (length, packed) = packed.split_first_chunk::<4>()?;
    let text = unpacked(packed, u32::from_le_bytes(*length) as usize)?;
    let mut found = Vec::new();
    into(&serde_json::from_slice(&text).ok()?, "", &mut found);
    Some(found)
}

/// A block packed as LZ4 does it, which comes to `length` bytes.
fn unpacked(packed: &[u8], length: usize) -> Option<Vec<u8>> {
    // (Nobody has that many bookmarks.)
    if length > 256 << 20 {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    let mut bytes = packed.iter().copied();
    fn more(count: usize, bytes: &mut impl Iterator<Item = u8>) -> Option<usize> {
        let mut count = count;
        if count == 15 {
            loop {
                let byte = bytes.next()?;
                count += byte as usize;
                if byte != 255 {
                    break;
                }
            }
        }
        Some(count)
    }
    while let Some(token) = bytes.next() {
        let plain = more(token as usize >> 4, &mut bytes)?;
        for _ in 0..plain {
            out.push(bytes.next()?);
        }
        // (The last piece has nothing after its letters.)
        let Some(low) = bytes.next() else { break };
        let back = low as usize | (bytes.next()? as usize) << 8;
        let again = more(token as usize & 15, &mut bytes)? + 4;
        let from = out.len().checked_sub(back).filter(|_| back > 0)?;
        if out.len() + again > length {
            return None;
        }
        for at in from..from + again {
            out.push(out[at]);
        }
    }
    (out.len() == length).then_some(out)
}

/// The newest copy of each person's pages in Firefox.
fn firefox_copies(home: &Path) -> Vec<PathBuf> {
    let config = dirs::config_dir().unwrap_or_default();
    let places = if cfg!(windows) {
        vec![config.join("Mozilla/Firefox/Profiles")]
    } else if cfg!(target_os = "macos") {
        vec![config.join("Firefox/Profiles")]
    } else {
        vec![
            home.join(".mozilla/firefox"),
            config.join("mozilla/firefox"),
        ]
    };
    let within = |folder: PathBuf| {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|entry| entry.path())
    };
    let profiles = places.into_iter().flat_map(within);
    profiles
        .filter_map(|profile| {
            // (Their names begin with the day.)
            within(profile.join("bookmarkbackups"))
                .filter(|path| path.extension().is_some_and(|end| end == "jsonlz4"))
                .max()
        })
        .collect()
}

/// Pages of the system's own settings.
pub const SETTINGS: &[(&str, &str)] = if cfg!(windows) {
    &[
        ("Display", "ms-settings:display"),
        ("Night light", "ms-settings:nightlight"),
        ("Sound", "ms-settings:sound"),
        ("Notifications", "ms-settings:notifications"),
        ("Focus", "ms-settings:quiethours"),
        ("Power and battery", "ms-settings:powersleep"),
        ("Storage", "ms-settings:storagesense"),
        ("Clipboard", "ms-settings:clipboard"),
        ("About this machine", "ms-settings:about"),
        ("Bluetooth and devices", "ms-settings:bluetooth"),
        ("Printers and scanners", "ms-settings:printers"),
        ("Mouse", "ms-settings:mousetouchpad"),
        ("Touchpad", "ms-settings:devices-touchpad"),
        ("Typing", "ms-settings:typing"),
        ("Network and internet", "ms-settings:network-status"),
        ("Wi-Fi", "ms-settings:network-wifi"),
        ("VPN", "ms-settings:network-vpn"),
        ("Proxy", "ms-settings:network-proxy"),
        ("Background", "ms-settings:personalization-background"),
        ("Colours", "ms-settings:colors"),
        ("Lock screen", "ms-settings:lockscreen"),
        ("Taskbar", "ms-settings:taskbar"),
        ("Fonts", "ms-settings:fonts"),
        ("Installed apps", "ms-settings:appsfeatures"),
        ("Default apps", "ms-settings:defaultapps"),
        ("Startup apps", "ms-settings:startupapps"),
        ("Your account", "ms-settings:yourinfo"),
        ("Sign-in options", "ms-settings:signinoptions"),
        ("Date and time", "ms-settings:dateandtime"),
        ("Language and region", "ms-settings:regionlanguage"),
        ("Accessibility", "ms-settings:easeofaccess"),
        ("Microphone privacy", "ms-settings:privacy-microphone"),
        ("Camera privacy", "ms-settings:privacy-webcam"),
        ("Location privacy", "ms-settings:privacy-location"),
        ("Windows Update", "ms-settings:windowsupdate"),
        ("Windows Security", "ms-settings:windowsdefender"),
        ("For developers", "ms-settings:developers"),
    ]
} else if cfg!(target_os = "macos") {
    &[
        (
            "Displays",
            "x-apple.systempreferences:com.apple.Displays-Settings.extension",
        ),
        (
            "Sound",
            "x-apple.systempreferences:com.apple.Sound-Settings.extension",
        ),
        (
            "Notifications",
            "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
        ),
        (
            "Focus",
            "x-apple.systempreferences:com.apple.Focus-Settings.extension",
        ),
        (
            "Battery",
            "x-apple.systempreferences:com.apple.Battery-Settings.extension",
        ),
        (
            "Bluetooth",
            "x-apple.systempreferences:com.apple.BluetoothSettings",
        ),
        (
            "Network",
            "x-apple.systempreferences:com.apple.Network-Settings.extension",
        ),
        (
            "Wi-Fi",
            "x-apple.systempreferences:com.apple.wifi-settings-extension",
        ),
        (
            "Appearance",
            "x-apple.systempreferences:com.apple.Appearance-Settings.extension",
        ),
        (
            "Wallpaper",
            "x-apple.systempreferences:com.apple.Wallpaper-Settings.extension",
        ),
        (
            "Keyboard",
            "x-apple.systempreferences:com.apple.Keyboard-Settings.extension",
        ),
        (
            "Trackpad",
            "x-apple.systempreferences:com.apple.Trackpad-Settings.extension",
        ),
        (
            "Login items",
            "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
        ),
        (
            "Accessibility",
            "x-apple.systempreferences:com.apple.Accessibility-Settings.extension",
        ),
        (
            "Privacy and security",
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension",
        ),
        (
            "Software update",
            "x-apple.systempreferences:com.apple.Software-Update-Settings.extension",
        ),
    ]
} else {
    // (Each desktop has a program of its own for them.)
    &[]
};

/// What was found, each kind by itself.
#[derive(Debug, Default)]
pub struct Spots {
    pub hosts: Vec<Spot>,
    pub projects: Vec<Spot>,
    pub bookmarks: Vec<Spot>,
}

fn json_of(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Read them all; this waits for the disk.
pub fn read(home: &Path) -> Spots {
    let config = std::fs::read_to_string(home.join(".ssh").join("config")).unwrap_or_default();
    let mut spots = Spots {
        hosts: hosts(&config),
        ..Default::default()
    };
    let programs = dirs::config_dir().unwrap_or_default();
    for (folder, editor, scheme) in [
        ("Code", "Visual Studio Code", "vscode"),
        (
            "Code - Insiders",
            "Visual Studio Code Insiders",
            "vscode-insiders",
        ),
        ("VSCodium", "VSCodium", "vscodium"),
        ("Cursor", "Cursor", "cursor"),
        ("Windsurf", "Windsurf", "windsurf"),
    ] {
        let storage = programs
            .join(folder)
            .join("User")
            .join("globalStorage")
            .join("storage.json");
        if let Some(storage) = json_of(&storage) {
            spots.projects.extend(projects(&storage, editor, scheme));
        }
    }
    for (folder, browser) in browsers() {
        // (Each person of a browser has a folder: `Default`, `Profile 1`.)
        let profiles = std::fs::read_dir(&folder).into_iter().flatten().flatten();
        let profiles = profiles.map(|entry| entry.path());
        for profile in profiles.chain([folder.clone()]) {
            if let Some(kept) = json_of(&profile.join("Bookmarks")) {
                spots.bookmarks.extend(bookmarks(&kept, browser));
            }
        }
    }
    for copy in firefox_copies(home) {
        let pages = std::fs::read(&copy).ok().and_then(|copy| of_firefox(&copy));
        spots.bookmarks.extend(pages.unwrap_or_default());
    }
    let mut seen = std::collections::HashSet::new();
    spots
        .bookmarks
        .retain(|page| seen.insert((page.name.clone(), page.opens.clone())));
    spots
}

/// Where the browsers of Chromium's family keep what is a person's.
fn browsers() -> Vec<(PathBuf, &'static str)> {
    let places: &[(&str, &str)] = if cfg!(windows) {
        &[
            ("Google/Chrome/User Data", "Chrome"),
            ("Microsoft/Edge/User Data", "Edge"),
            ("BraveSoftware/Brave-Browser/User Data", "Brave"),
            ("Vivaldi/User Data", "Vivaldi"),
            ("Chromium/User Data", "Chromium"),
        ]
    } else if cfg!(target_os = "macos") {
        &[
            ("Google/Chrome", "Chrome"),
            ("Microsoft Edge", "Edge"),
            ("BraveSoftware/Brave-Browser", "Brave"),
            ("Vivaldi", "Vivaldi"),
            ("Arc/User Data", "Arc"),
            ("Chromium", "Chromium"),
        ]
    } else {
        &[
            ("google-chrome", "Chrome"),
            ("microsoft-edge", "Edge"),
            ("BraveSoftware/Brave-Browser", "Brave"),
            ("vivaldi", "Vivaldi"),
            ("chromium", "Chromium"),
        ]
    };
    let base = if cfg!(windows) {
        dirs::data_local_dir()
    } else {
        dirs::config_dir()
    }
    .unwrap_or_default();
    places
        .iter()
        .map(|(folder, name)| (base.join(folder), *name))
        .collect()
}

/// Those whose name or detail has every word, the ones whose name begins so
/// before the others.
pub fn find<'a>(spots: &'a [Spot], typed: &str) -> Vec<&'a Spot> {
    let typed = gevrek_letters::plain(typed);
    let mut found: Vec<(u8, &Spot)> = spots
        .iter()
        .filter_map(|spot| {
            let name = gevrek_letters::plain(&spot.name);
            let all = format!("{name} {}", gevrek_letters::plain(&spot.detail));
            if !typed.split_whitespace().all(|word| all.contains(word)) {
                return None;
            }
            let rank = match () {
                _ if name.starts_with(&typed) => 0,
                _ if typed.split_whitespace().all(|word| name.contains(word)) => 1,
                _ => 2,
            };
            Some((rank, spot))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, spot)| spot).collect()
}

/// Begin a session with a machine, in the person's terminal.
pub fn connect(host: &str) -> Result<(), String> {
    if !is_host(host) {
        return Err(format!("{host:?} is no name of a machine"));
    }
    if cfg!(target_os = "macos") {
        return started(&[vec!["open".into(), format!("ssh://{host}")]]);
    }
    let ssh = if cfg!(windows) { "ssh.exe" } else { "ssh" };
    in_terminal(&[ssh.to_string(), host.to_string()])
}

/// Run a program with its arguments in the person's terminal.
pub fn in_terminal(words: &[String]) -> Result<(), String> {
    let within = |before: &[&str]| -> Vec<String> {
        let before = before.iter().map(|word| word.to_string());
        before.chain(words.iter().cloned()).collect()
    };
    if cfg!(windows) {
        return started(&[within(&["wt.exe"]), within(&["conhost.exe"])]);
    }
    let all = terminals();
    let tries = all.iter().map(|terminal| within(&[terminal, "-e"]));
    started(&tries.collect::<Vec<_>>())
}

/// The terminals that are tried, the person's own first (not on Windows).
fn terminals() -> Vec<String> {
    let own = std::env::var("TERMINAL").ok();
    own.into_iter()
        .filter(|name| !name.is_empty())
        .chain(["foot", "alacritty", "kitty", "konsole", "xterm"].map(str::to_string))
        .collect()
}

/// The command that runs some words in the first terminal that is there.
pub fn terminal_for(words: &[String]) -> Vec<String> {
    let all = terminals();
    let there = |name: &&String| {
        let path = std::env::var_os("PATH").unwrap_or_default();
        name.contains('/') || std::env::split_paths(&path).any(|at| at.join(name).is_file())
    };
    let terminal = all.iter().find(there).unwrap_or(&all[0]);
    let mut command = vec![terminal.clone(), "-e".to_string()];
    command.extend(words.iter().cloned());
    command
}

/// Run it in the terminal, which stays until Enter is pressed: what it said
/// last is to be read.
pub fn in_terminal_to_read(words: &[String]) -> Result<(), String> {
    // (The words are given to the shell as they are, and not read by it.)
    let run = r#"printf '$ %s\n\n' "$*"; "$@"; printf '\nPress Enter to close. '; read -r _"#;
    let mut all: Vec<String> = ["sh", "-c", run, "sh"].map(str::to_string).to_vec();
    all.extend(words.iter().cloned());
    in_terminal(&all)
}

/// Start the first of some commands that is there.
fn started(tries: &[Vec<String>]) -> Result<(), String> {
    let mut why = String::new();
    for command in tries {
        match std::process::Command::new(&command[0])
            .args(&command[1..])
            .spawn()
        {
            Ok(mut child) => {
                // (Waited for, so that nothing is left of it once it ends.)
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(());
            }
            Err(error) => why = format!("{}: {error}", command[0]),
        }
    }
    Err(format!("No terminal was started ({why})"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_machines_of_an_ssh_configuration_are_found_and_patterns_are_not() {
        let found = hosts(
            "# mine\nHost web web2\n  HostName 192.0.2.7\n  User me\nHost *\n  ForwardAgent no\n\
             Host=box\n\tHostname = box.example.org\nMatch host x\n HostName nowhere\nHost -oProxyCommand=x a;b\n",
        );
        let shown: Vec<_> = found
            .iter()
            .map(|spot| (spot.name.as_str(), spot.detail.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("web", "ssh  \u{b7}  192.0.2.7"),
                ("web2", "ssh  \u{b7}  192.0.2.7"),
                ("box", "ssh  \u{b7}  box.example.org"),
            ]
        );
        assert!(connect("-oProxyCommand=calc").is_err());
    }

    #[test]
    fn an_editors_folders_are_found_the_last_first() {
        let storage = json!({"profileAssociations": {"workspaces": {
            "file:///c%3A/work/my%20site": "x",
            "vscode-remote://ssh-remote%2Bbox/srv/app": "x",
        }}});
        let found = projects(&storage, "Code", "vscode");
        let site = found.iter().find(|spot| spot.name == "my site").unwrap();
        assert_eq!(site.opens, "vscode://file/c%3A/work/my%20site/");
        assert_eq!(site.detail, "Code  \u{b7}  c:/work");
        let app = found.iter().find(|spot| spot.name == "app").unwrap();
        assert_eq!(app.opens, "vscode://vscode-remote/ssh-remote%2Bbox/srv/app");
        assert!(projects(&json!({"a": 1}), "Code", "vscode").is_empty());
    }

    #[test]
    fn firefoxs_pages_are_read_from_the_copy_it_makes() {
        assert_eq!(
            unpacked(b"\x35abc\x03\x00\x10d", 13).unwrap(),
            b"abcabcabcabcd"
        );
        assert_eq!(unpacked(b"\x35abc\x09\x00", 12), None);
        assert_eq!(unpacked(b"\x35abc\x00\x00", 12), None);
        let text = br#"{"title":"","children":[{"title":"Work","children":[{"title":"Tickets","uri":"https://t.example/"},{"title":"q","uri":"place:x"}]}]}"#;
        let mut copy = b"mozLz40\0".to_vec();
        copy.extend((text.len() as u32).to_le_bytes());
        copy.extend([0xF0, (text.len() - 15) as u8]);
        copy.extend(text);
        let pages = of_firefox(&copy).unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].name, "Tickets");
        assert!(pages[0].detail.starts_with("Work"));
        assert_eq!(of_firefox(b"mozLz40\0"), None);
    }

    #[test]
    fn a_browsers_pages_are_found_in_their_folders_and_programs_are_not() {
        let kept = json!({"roots": {"bookmark_bar": {"name": "Bar", "children": [
            {"name": "Rust", "url": "https://www.rust-lang.org/"},
            {"name": "Reads", "children": [{"name": "", "url": "http://example.org/a"}]},
            {"name": "Trick", "url": "javascript:alert(1)"},
        ]}, "sync": 3}});
        let found = bookmarks(&kept, "Edge");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].detail, "Bar  \u{b7}  https://www.rust-lang.org/");
        assert_eq!(found[1].name, "http://example.org/a");
        assert_eq!(find(&found, "rust")[0].name, "Rust");
        assert_eq!(find(&found, "reads").len(), 1);
        assert!(find(&found, "nothing").is_empty());
    }
}
