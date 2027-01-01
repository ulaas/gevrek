//! The programs that were installed on Windows, and their own ways to take
//! themselves off again: what "Apps" in its settings lists.

/// A program that can be taken off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    /// Who made it and which version, where that is said.
    pub detail: String,
    /// The command line that takes it off.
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

    #[cfg(windows)]
    #[test]
    fn the_programs_of_this_machine_have_names_and_ways_off() {
        for one in all() {
            assert!(split(&one.remove).is_some(), "{one:?}");
        }
    }
}
