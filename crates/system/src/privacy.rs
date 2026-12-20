//! Who may be listening and watching: the programs that use the
//! microphone, the camera and the screen, now.
//!
//! On Linux the microphone is asked of the session's sound server (the
//! programs that record from a device that is not only listening to what
//! plays), and the camera of the kernel (the programs that hold one of
//! `/dev/video*` open, found among the session's own). The screen is the
//! shell's to know there: gevrek shares it itself.
//!
//! On Windows the system keeps, for each program that may use the
//! microphone, the camera or the screen (a program that takes pictures of
//! it without the yellow border), when it last began to and last ended:
//! one that began and has not ended uses it now (`ConsentStore` under
//! `CapabilityAccessManager` of the user's registry).
//!
//! On macOS nothing is known yet.

/// The programs, by their names, that use each now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InUse {
    pub microphone: Vec<String>,
    pub camera: Vec<String>,
    pub screen: Vec<String>,
}

impl InUse {
    /// Nothing is in use.
    pub fn is_empty(&self) -> bool {
        self.microphone.is_empty() && self.camera.is_empty() && self.screen.is_empty()
    }
}

/// Who uses what now. (It asks the system: a moment's work, for a
/// thread that is not drawing.)
pub fn in_use() -> InUse {
    let mut found = read();
    for names in [&mut found.microphone, &mut found.camera, &mut found.screen] {
        names.retain(|name| !name.trim().is_empty());
        names.sort();
        names.dedup();
    }
    found
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read() -> InUse {
    InUse {
        microphone: crate::sound_server::recording().unwrap_or_default(),
        camera: camera_users(std::path::Path::new("/proc")),
        screen: Vec::new(),
    }
}

#[cfg(target_os = "macos")]
fn read() -> InUse {
    InUse::default()
}

/// Tell `changed` who uses what each time that is another, from a thread
/// of its own, for as long as `changed` says to go on. On Windows the
/// system tells when its records change; elsewhere there is nothing to
/// watch (the caller asks again, with the rest it asks). Whether it
/// watches.
pub fn watch(changed: impl FnMut(InUse) -> bool + Send + 'static) -> bool {
    watch_on(changed)
}

#[cfg(not(windows))]
fn watch_on(_changed: impl FnMut(InUse) -> bool + Send + 'static) -> bool {
    false
}

#[cfg(windows)]
fn watch_on(mut changed: impl FnMut(InUse) -> bool + Send + 'static) -> bool {
    let spawned = std::thread::Builder::new()
        .name("gevrek-privacy".to_string())
        .spawn(move || {
            let Some(key) = registry::open(registry::STORE) else {
                log::warn!("who uses the microphone and the camera is not watched");
                return;
            };
            let mut known = in_use();
            if !changed(known.clone()) {
                return;
            }
            // (Each change to a record wakes it; several come at once.)
            while registry::wait_for_change(key) {
                std::thread::sleep(std::time::Duration::from_millis(150));
                let now = in_use();
                if now != known {
                    known = now.clone();
                    if !changed(now) {
                        return;
                    }
                }
            }
        });
    spawned.is_ok()
}

/// The programs (their names, as the kernel has them) that hold a camera
/// open: a link among a process's open files to `/dev/video…`. `proc`: the
/// processes' folder. Another user's processes are not looked into (their
/// files are not readable), and are not counted.
#[cfg(unix)]
pub fn camera_users(proc: &std::path::Path) -> Vec<String> {
    let Ok(processes) = std::fs::read_dir(proc) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for process in processes.flatten() {
        let name = process.file_name();
        if !name
            .to_string_lossy()
            .bytes()
            .all(|byte| byte.is_ascii_digit())
        {
            continue;
        }
        let Ok(files) = std::fs::read_dir(process.path().join("fd")) else {
            continue;
        };
        let holds = files.flatten().any(|file| {
            std::fs::read_link(file.path()).is_ok_and(|target| {
                target
                    .to_str()
                    .is_some_and(|target| target.starts_with("/dev/video"))
            })
        });
        if holds {
            let called = std::fs::read_to_string(process.path().join("comm")).unwrap_or_default();
            found.push(called.trim().to_string());
        }
    }
    found
}

/// What a program is called of its key in the system's list of who used
/// what: a packaged one by its package's name (`Microsoft.WindowsCamera_
/// 8wekyb3d8bbwe`: `WindowsCamera`), another by its file (`C:#Program
/// Files#Zoom#bin#Zoom.exe`: `Zoom`).
pub fn program_of_consent_key(key: &str, packaged: bool) -> String {
    if packaged {
        let package = key.split('_').next().unwrap_or(key);
        return package.rsplit('.').next().unwrap_or(package).to_string();
    }
    let file = key.rsplit(['#', '\\', '/']).next().unwrap_or(key);
    match file.rsplit_once('.') {
        Some((stem, extension)) if extension.eq_ignore_ascii_case("exe") => stem.to_string(),
        _ => file.to_string(),
    }
}

#[cfg(windows)]
fn read() -> InUse {
    let users = |capability: &str| {
        let mut found = Vec::new();
        let at = format!(r"{}\{capability}", registry::STORE);
        for key in registry::subkeys(&at) {
            if key == "NonPackaged" {
                let inner = format!(r"{at}\NonPackaged");
                for program in registry::subkeys(&inner) {
                    if registry::in_use(&format!(r"{inner}\{program}")) {
                        found.push(program_of_consent_key(&program, false));
                    }
                }
            } else if registry::in_use(&format!(r"{at}\{key}")) {
                found.push(program_of_consent_key(&key, true));
            }
        }
        found
    };
    InUse {
        microphone: users("microphone"),
        camera: users("webcam"),
        screen: users("graphicsCaptureWithoutBorder"),
    }
}

#[cfg(windows)]
mod registry {
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY,
        HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET,
        REG_NOTIFY_CHANGE_NAME, RRF_RT_REG_QWORD,
    };

    /// Where the system keeps who used what.
    pub const STORE: &str =
        r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

    /// One of the user's keys, to be told of its changes; kept open.
    pub fn open(path: &str) -> Option<HKEY> {
        let mut key = HKEY::default();
        let path = HSTRING::from(path);
        // SAFETY: the path lives through the call.
        let opened = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                Some(0),
                KEY_READ | KEY_NOTIFY,
                &mut key,
            )
        };
        (opened == ERROR_SUCCESS).then_some(key)
    }

    /// Wait until anything under the key changes. Whether it did (false:
    /// it can not be waited on).
    pub fn wait_for_change(key: HKEY) -> bool {
        // SAFETY: an open key; the call returns when something changed.
        let waited = unsafe {
            RegNotifyChangeKeyValue(
                key,
                true,
                REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME,
                None,
                false,
            )
        };
        waited == ERROR_SUCCESS
    }

    /// The names of the keys under one of the user's.
    pub fn subkeys(path: &str) -> Vec<String> {
        let mut key = HKEY::default();
        let path = HSTRING::from(path);
        // SAFETY: the path lives through the call; the key is closed below.
        let opened = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                Some(0),
                KEY_READ,
                &mut key,
            )
        };
        if opened != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut names = Vec::new();
        for index in 0.. {
            let mut name = [0u16; 512];
            let mut length = name.len() as u32;
            // SAFETY: `name` holds `length` characters, as the call is told.
            let found = unsafe {
                RegEnumKeyExW(
                    key,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut length,
                    None,
                    Some(PWSTR::null()),
                    None,
                    None,
                )
            };
            if found != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&name[..length as usize]));
        }
        // SAFETY: opened above, closed once.
        unsafe {
            let _ = RegCloseKey(key);
        }
        names
    }

    fn time(path: &str, name: &str) -> Option<u64> {
        let (path, name) = (HSTRING::from(path), HSTRING::from(name));
        let mut value = 0u64;
        let mut size = std::mem::size_of::<u64>() as u32;
        // SAFETY: `value` holds `size` bytes, as the call is told.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_QWORD,
                None,
                Some((&mut value as *mut u64).cast()),
                Some(&mut size),
            )
        };
        (read == ERROR_SUCCESS).then_some(value)
    }

    /// The program of this key began to use it and has not ended.
    pub fn in_use(path: &str) -> bool {
        time(path, "LastUsedTimeStart").is_some_and(|start| start != 0)
            && time(path, "LastUsedTimeStop") == Some(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_called_by_its_package_or_its_file() {
        assert_eq!(
            program_of_consent_key("Microsoft.WindowsCamera_8wekyb3d8bbwe", true),
            "WindowsCamera"
        );
        assert_eq!(
            program_of_consent_key("C:#Program Files#Zoom#bin#Zoom.exe", false),
            "Zoom"
        );
        assert_eq!(
            program_of_consent_key("C:#Tools#recorder", false),
            "recorder"
        );
    }

    #[test]
    fn nothing_in_use_is_empty() {
        assert!(InUse::default().is_empty());
        assert!(!InUse {
            camera: vec!["cheese".to_string()],
            ..InUse::default()
        }
        .is_empty());
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_program_that_holds_a_camera_open_uses_it() {
        let proc = std::env::temp_dir().join(format!("gevrek-proc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&proc);
        for (pid, name, target) in [
            ("10", "cheese", "/dev/video0"),
            ("11", "foot", "/dev/pts/1"),
            ("12", "obs", "/dev/video2"),
        ] {
            let fd = proc.join(pid).join("fd");
            std::fs::create_dir_all(&fd).unwrap();
            std::os::unix::fs::symlink(target, fd.join("3")).unwrap();
            std::fs::write(proc.join(pid).join("comm"), format!("{name}\n")).unwrap();
        }
        std::fs::create_dir_all(proc.join("self")).unwrap();
        let mut found = camera_users(&proc);
        found.sort();
        assert_eq!(found, ["cheese", "obs"]);
        let _ = std::fs::remove_dir_all(&proc);
    }
}
