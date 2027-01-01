//! The programs that were installed, and how they are taken off again.
//!
//! On Windows each says its own way: what "Apps" in its settings lists. On
//! Linux it is the package manager's that brought its entry; which one that
//! is, is looked for when it is chosen. That runs in a terminal, asks for
//! the password and says what goes along before it does anything.

/// A program that can be taken off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    /// Who made it and which version, where that is said.
    pub detail: String,
    /// The command line that takes it off; on Linux its desktop entry.
    pub remove: String,
}

/// A command line as the program and what it is given, both as written.
/// Programs are often named without quotes though there are blanks in the
/// way to them: the name then ends with `.exe`.
#[cfg_attr(not(windows), allow(dead_code))]
fn split(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (program, rest) = rest.split_once('"')?;
        return (!program.is_empty()).then_some((program, rest.trim()));
    }
    // (By bytes: small letters may be longer than the large ones.)
    let bytes = line.as_bytes();
    let end = (0..bytes.len().saturating_sub(3)).find(|at| {
        bytes[*at..*at + 4].eq_ignore_ascii_case(b".exe")
            && bytes.get(at + 4).is_none_or(|next| *next == b' ')
    });
    let end = match end {
        Some(at) => at + 4,
        None => line.find(' ').unwrap_or(line.len()),
    };
    (end > 0).then(|| (&line[..end], line[end..].trim()))
}

/// Begin to take a program off: its own window asks the rest, and Windows
/// for an administrator's rights where they are needed.
#[cfg(windows)]
pub fn remove(line: &str) -> Result<(), String> {
    let (program, given) = split(line).ok_or("It does not say how it is taken off")?;
    // (`/I` of an installer's package offers to change it as well.)
    let given = if program.to_lowercase().ends_with("msiexec.exe") {
        given.replacen("/I{", "/X{", 1)
    } else {
        given.to_string()
    };
    crate::start_menu::open_as_written(program, &given)
        .map(|_| ())
        .map_err(|error| format!("It could not be started: {error}"))
}

/// Every program with an entry, by name.
#[cfg(target_os = "linux")]
pub fn all() -> Vec<Installed> {
    let mut found: Vec<Installed> = crate::apps::installed()
        .into_iter()
        .map(|app| Installed {
            name: app.name,
            detail: match app.comment.is_empty() {
                true => app.generic_name,
                false => app.comment,
            },
            remove: app.entry.to_string_lossy().into_owned(),
        })
        .collect();
    found.sort_by_key(|one| one.name.to_lowercase());
    found
}

/// The command that takes off the program of a desktop entry. `says`: what
/// a command answers, nothing where it is not there or failed.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn way_off(
    entry: &str,
    text: &str,
    in_image: bool,
    says: &dyn Fn(&[&str]) -> Option<String>,
) -> Result<Vec<String>, String> {
    let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect();
    let name = entry.rsplit('/').next().unwrap_or(entry);
    let id = name.strip_suffix(".desktop").unwrap_or(name);
    if entry.contains("/flatpak/") {
        // (One person's own, or the machine's.)
        let whose = match entry.starts_with("/var/") {
            true => "--system",
            false => "--user",
        };
        return Ok(words(&["flatpak", "uninstall", whose, id]));
    }
    if entry.contains("/snapd/") {
        let snap = id.split('_').next().unwrap_or(id);
        return Ok(words(&["sudo", "snap", "remove", snap]));
    }
    // A game of Steam's: Steam asks, and takes it off.
    let game = text.lines().find_map(|line| {
        let after = line.strip_prefix("Exec=")?.split("steam://rungameid/");
        let number = after.last()?.trim();
        let is_number = !number.is_empty() && number.chars().all(|one| one.is_ascii_digit());
        (line.contains("steam://") && is_number).then(|| number.to_string())
    });
    if let Some(game) = game {
        return Ok(words(&["steam", &format!("steam://uninstall/{game}")]));
    }
    // (A name as packages have them, and nothing that could be an option.)
    let is_package = |name: &str| {
        name.starts_with(|first: char| first.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|one| one.is_ascii_alphanumeric() || "+-._:@".contains(one))
    };
    let first = |said: String, until: Option<&str>| {
        let line = said.lines().next()?.trim().to_string();
        let name = match until {
            Some(until) => line.split(until).next()?.split(", ").next()?.to_string(),
            None => line,
        };
        is_package(&name).then_some(name)
    };
    if let Some(package) =
        says(&["rpm", "-qf", "--qf", "%{NAME}\\n", entry]).and_then(|said| first(said, None))
    {
        if in_image {
            return Ok(words(&["rpm-ostree", "uninstall", &package]));
        }
        let by = ["dnf", "zypper", "yum"]
            .into_iter()
            .find(|tool| says(&[tool, "--version"]).is_some())
            .ok_or("No program that takes packages off was found")?;
        return Ok(words(&["sudo", by, "remove", &package]));
    }
    if let Some(package) = says(&["pacman", "-Qqo", entry]).and_then(|said| first(said, None)) {
        return Ok(words(&["sudo", "pacman", "-Rs", &package]));
    }
    if let Some(package) = says(&["dpkg", "-S", entry]).and_then(|said| first(said, Some(": "))) {
        return Ok(words(&["sudo", "apt", "remove", &package]));
    }
    Err(format!(
        "No package brought it. Its entry is {entry}: what made that takes it away"
    ))
}

/// How the program of a desktop entry is taken off: to be run in a
/// terminal, where it asks.
#[cfg(target_os = "linux")]
pub fn remove(entry: &str) -> Result<Vec<String>, String> {
    let says = |words: &[&str]| {
        let output = std::process::Command::new(words[0])
            .args(&words[1..])
            .env("LC_ALL", "C")
            .stdin(std::process::Stdio::null())
            .output()
            .ok()?;
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        output.status.success().then_some(said)
    };
    let text = std::fs::read_to_string(entry).unwrap_or_default();
    // (An entry that is a link belongs to what it leads to; flatpak's are
    // links out of the folder they are known by.)
    let real = std::fs::canonicalize(entry).unwrap_or_else(|_| entry.into());
    let place = match entry.contains("/flatpak/") || entry.contains("/snapd/") {
        true => entry.to_string(),
        false => real.to_string_lossy().into_owned(),
    };
    let in_image = std::path::Path::new("/run/ostree-booted").exists();
    way_off(&place, &text, in_image, &says)
}

/// Every program that says how it is taken off, by name.
#[cfg(windows)]
pub fn all() -> Vec<Installed> {
    use windows::core::{w, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };
    let text = |key: HKEY, under: &HSTRING, name: PCWSTR| -> String {
        let mut letters = vec![0u16; 2048];
        let mut size = (letters.len() * 2) as u32;
        // SAFETY: the buffer is ours, with its length in bytes.
        let read = unsafe {
            RegGetValueW(
                key,
                under,
                name,
                RRF_RT_REG_SZ,
                None,
                Some(letters.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if read.is_err() {
            return String::new();
        }
        let length = letters.iter().position(|one| *one == 0).unwrap_or(0);
        String::from_utf16_lossy(&letters[..length])
            .trim()
            .to_string()
    };
    let hidden = |key: HKEY, under: &HSTRING| {
        let (mut value, mut size) = (0u32, 4u32);
        // SAFETY: the number is ours, and as long as is said.
        let read = unsafe {
            RegGetValueW(
                key,
                under,
                w!("SystemComponent"),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        read.is_ok() && value != 0
    };
    let places = [
        (
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        ),
        (
            HKEY_LOCAL_MACHINE,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        ),
        (
            HKEY_LOCAL_MACHINE,
            w!(r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        ),
    ];
    let mut found = Vec::new();
    for (root, path) in places {
        let mut key = HKEY::default();
        // SAFETY: the key is ours, and closed below.
        if unsafe { RegOpenKeyExW(root, path, None, KEY_READ, &mut key) }.is_err() {
            continue;
        }
        for at in 0.. {
            let mut name = [0u16; 256];
            let mut length = name.len() as u32;
            // SAFETY: the buffer is ours, with its length.
            let read = unsafe {
                RegEnumKeyExW(
                    key,
                    at,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut length,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if read.is_err() {
                break;
            }
            let under = HSTRING::from_wide(&name[..length as usize]);
            let one = Installed {
                name: text(key, &under, w!("DisplayName")),
                detail: [
                    text(key, &under, w!("Publisher")),
                    text(key, &under, w!("DisplayVersion")),
                ]
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("  \u{b7}  "),
                remove: text(key, &under, w!("UninstallString")),
            };
            if !one.name.is_empty() && !one.remove.is_empty() && !hidden(key, &under) {
                found.push(one);
            }
        }
        // SAFETY: opened above, closed once.
        unsafe {
            let _ = RegCloseKey(key);
        }
    }
    found.sort_by_key(|one| one.name.to_lowercase());
    found.dedup();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_is_taken_apart_as_programs_write_it() {
        for (line, program, given) in [
            (
                r#""C:\A b\un.exe" /x "y z""#,
                r"C:\A b\un.exe",
                r#"/x "y z""#,
            ),
            (
                r"C:\Program Files\A\un.EXE /S",
                r"C:\Program Files\A\un.EXE",
                "/S",
            ),
            ("MsiExec.exe /I{12-3}", "MsiExec.exe", "/I{12-3}"),
            (r"C:\a.exe.dir\un.exe", r"C:\a.exe.dir\un.exe", ""),
            ("un /x", "un", "/x"),
        ] {
            assert_eq!(split(line), Some((program, given)), "{line}");
        }
        assert_eq!(split("  "), None);
        assert_eq!(split("\"\" /x"), None);
    }

    #[test]
    fn a_program_is_taken_off_by_what_brought_it() {
        let none = |_: &[&str]| None;
        let way = |entry: &str, text: &str, says: &dyn Fn(&[&str]) -> Option<String>| {
            way_off(entry, text, false, says).map(|words| words.join(" "))
        };
        let at = |entry: &str| way(entry, "", &none).unwrap();
        assert_eq!(
            at("/var/lib/flatpak/exports/share/applications/org.gimp.GIMP.desktop"),
            "flatpak uninstall --system org.gimp.GIMP"
        );
        assert_eq!(
            at("/home/me/.local/share/flatpak/exports/share/applications/a.b.C.desktop"),
            "flatpak uninstall --user a.b.C"
        );
        assert_eq!(
            at("/var/lib/snapd/desktop/applications/code_code.desktop"),
            "sudo snap remove code"
        );
        let own = "/home/me/.local/share/applications/Game.desktop";
        assert_eq!(
            way(own, "Exec=steam steam://rungameid/620\n", &none).unwrap(),
            "steam steam://uninstall/620"
        );
        assert!(way(own, "Exec=game\n", &none).unwrap_err().contains(own));
        let entry = "/usr/share/applications/foot.desktop";
        let by = |tool: &'static str, said: &'static str, also: &'static str| {
            move |words: &[&str]| {
                let known = words[0] == tool || words[0] == also;
                known.then(|| said.to_string())
            }
        };
        assert_eq!(
            way(entry, "", &by("rpm", "foot\n", "dnf")).unwrap(),
            "sudo dnf remove foot"
        );
        assert_eq!(
            way_off(entry, "", true, &by("rpm", "foot\n", "")).unwrap(),
            ["rpm-ostree", "uninstall", "foot"]
        );
        assert_eq!(
            way(entry, "", &by("pacman", "foot\n", "")).unwrap(),
            "sudo pacman -Rs foot"
        );
        assert_eq!(
            way(entry, "", &by("dpkg", "foot:amd64, x: /usr/a\n", "")).unwrap(),
            "sudo apt remove foot:amd64"
        );
        assert!(way(entry, "", &by("pacman", "-rf /\n", "")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn the_programs_of_this_machine_have_names_and_ways_off() {
        for one in all() {
            assert!(split(&one.remove).is_some(), "{one:?}");
        }
    }
}
