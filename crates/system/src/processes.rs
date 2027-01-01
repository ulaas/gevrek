//! The processes a program runs in: its parent, that one's, and so on.
//! `gevrek status` finds the window a script belongs to by them.

use gevrek_model::settings::LaunchProfile;

/// How far up is looked: more than any terminal needs, and an end where a
/// system's answers go round in a circle.
const MOST: usize = 32;

/// The processes this one was started by, the nearest first. It ends before
/// what starts programs for the person and is not what they run in (the
/// system's first process, Explorer on Windows, whose windows are folders).
pub fn ancestors() -> Vec<u32> {
    let parent_of = parents();
    chain(std::process::id(), parent_of)
}

fn chain(from: u32, parent_of: impl Fn(u32) -> Option<u32>) -> Vec<u32> {
    let (mut found, mut at) = (Vec::new(), from);
    while let Some(parent) = parent_of(at) {
        if parent <= 1 || parent == from || found.contains(&parent) || found.len() >= MOST {
            break;
        }
        found.push(parent);
        at = parent;
    }
    found
}

/// Whether a process is still there. One that may not be asked about (it
/// runs as another user, or elevated) counts as there.
#[cfg(windows)]
pub fn is_running(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    // SAFETY: the handle is closed here, once, and used before that only.
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(process) => {
                // (Some program may hold on to one that has ended.)
                let ended = WaitForSingleObject(process, 0) == WAIT_OBJECT_0;
                let _ = CloseHandle(process);
                !ended
            }
            Err(error) => error.code() != ERROR_INVALID_PARAMETER.to_hresult(),
        }
    }
}

#[cfg(target_os = "linux")]
pub fn is_running(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn is_running(pid: u32) -> bool {
    std::process::Command::new("/bin/ps")
        .args(["-o", "pid=", "-p", &pid.to_string()])
        .output()
        .map_or(true, |output| output.status.success())
}

#[cfg(windows)]
fn parents() -> impl Fn(u32) -> Option<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut all = std::collections::HashMap::new();
    // SAFETY: the snapshot is closed below, once; the entry is a plain
    // structure, with its size set, that the two calls fill in.
    unsafe {
        if let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
            while more {
                let end = entry.szExeFile.iter().position(|unit| *unit == 0);
                let name = &entry.szExeFile[..end.unwrap_or(entry.szExeFile.len())];
                all.insert(
                    entry.th32ProcessID,
                    (
                        entry.th32ParentProcessID,
                        String::from_utf16_lossy(name).eq_ignore_ascii_case("explorer.exe"),
                    ),
                );
                more = Process32NextW(snapshot, &mut entry).is_ok();
            }
            let _ = CloseHandle(snapshot);
        }
    }
    move |pid| {
        let parent = all.get(&pid)?.0;
        let (_, explorer) = all.get(&parent)?;
        // Windows keeps the number of a parent that is gone, and gives
        // numbers out again: one that began later is not the parent.
        let older = began(parent)
            .zip(began(pid))
            .is_none_or(|(its, own)| its <= own);
        (!explorer && older).then_some(parent)
    }
}

/// When a process began, in Windows' own count.
#[cfg(windows)]
fn began(pid: u32) -> Option<u64> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: the handle is closed here, once; the times are ours.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = GetProcessTimes(process, created, exited, kernel, user);
        let _ = CloseHandle(process);
        read.ok()?;
    }
    Some(u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime))
}

#[cfg(target_os = "linux")]
fn parents() -> impl Fn(u32) -> Option<u32> {
    |pid| parent_in(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// The parent in a line of `/proc/<pid>/stat`: the second field after the
/// program's name, which is in brackets and may have any in it.
#[cfg(any(target_os = "linux", test))]
fn parent_in(stat: &str) -> Option<u32> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn parents() -> impl Fn(u32) -> Option<u32> {
    |pid| {
        let output = std::process::Command::new("/bin/ps")
            .args(["-o", "ppid=", "-p", &pid.to_string()])
            .output()
            .ok()?;
        String::from_utf8_lossy(&output.stdout).trim().parse().ok()
    }
}

/// How a process was started: its program, what it was given and the
/// folder it is in. `None` where the system does not say (it runs as
/// another user, or elevated).
#[cfg(target_os = "linux")]
pub fn started_as(pid: u32) -> Option<LaunchProfile> {
    let of = |what: &str| std::path::PathBuf::from(format!("/proc/{pid}/{what}"));
    // (A terminal goes to `/` itself: the folder that counts is its
    // shell's.)
    let directory = shell_of(pid)
        .and_then(|shell| std::fs::read_link(format!("/proc/{shell}/cwd")).ok())
        .or_else(|| std::fs::read_link(of("cwd")).ok());
    // One out of a sandbox is known by a path that is there only inside.
    if let Ok(said) = std::fs::read_to_string(of("root/.flatpak-info")) {
        let name = said.lines().find_map(|line| line.strip_prefix("name="))?;
        return Some(LaunchProfile {
            program: "flatpak".to_string(),
            args: vec!["run".to_string(), name.to_string()],
            ..Default::default()
        });
    }
    let said = std::fs::read(of("cmdline")).ok()?;
    let mut words = words_of(&String::from_utf8_lossy(&said));
    let named = words.first().cloned().unwrap_or_default();
    let file = std::fs::read_link(of("exe"))
        .ok()
        .map(|file| file.display().to_string())
        .map(|file| file.trim_end_matches(" (deleted)").to_string());
    // (As it was named: a program may go by its name, as busybox does. A
    // name that is none, as a login shell's `-bash`, is its file's.)
    let program = match named.starts_with('/') && std::path::Path::new(&named).exists() {
        true => named,
        false => file.or((!named.is_empty()).then_some(named))?,
    };
    if !words.is_empty() {
        words.remove(0);
    }
    Some(LaunchProfile {
        program,
        args: words,
        working_directory: directory.map(|folder| folder.display().to_string()),
        ..Default::default()
    })
}

/// The first process a terminal runs: a child of its own on a terminal
/// that it is not on itself.
#[cfg(target_os = "linux")]
fn shell_of(pid: u32) -> Option<u32> {
    let said = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/stat")).ok();
    let own = terminal_in(&said(pid)?)?;
    std::fs::read_dir("/proc")
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
        .filter(|other| {
            said(*other).is_some_and(|stat| {
                let terminal = terminal_in(&stat).unwrap_or(0);
                parent_in(&stat) == Some(pid) && terminal != 0 && terminal != own
            })
        })
        .min()
}

/// The terminal a process is on, by its number, out of `/proc/<pid>/stat`;
/// 0 where it is on none.
#[cfg(any(target_os = "linux", test))]
fn terminal_in(stat: &str) -> Option<i32> {
    let after = &stat[stat.rfind(')')? + 1..];
    after.split_whitespace().nth(4)?.parse().ok()
}

/// The words of `/proc/<pid>/cmdline`. Some programs (Chromium's) write
/// theirs anew, with spaces between them and one end.
#[cfg(any(target_os = "linux", test))]
fn words_of(said: &str) -> Vec<String> {
    let said = said.trim_end_matches('\0');
    if said.is_empty() {
        return Vec::new();
    }
    match said.contains('\0') || !said.contains(" -") {
        true => said.split('\0').map(str::to_string).collect(),
        false => said.split_whitespace().map(str::to_string).collect(),
    }
}

/// As above: the program's bundle is opened again, where it has one.
#[cfg(target_os = "macos")]
pub fn started_as(pid: u32) -> Option<LaunchProfile> {
    let said = |program: &str, args: &[&str]| {
        let output = std::process::Command::new(program)
            .args(args)
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    };
    let pid = pid.to_string();
    let program = said("/bin/ps", &["-o", "comm=", "-p", &pid]).filter(|said| !said.is_empty())?;
    if let Some(end) = program.find(".app/") {
        return Some(LaunchProfile {
            program: "/usr/bin/open".to_string(),
            args: vec!["-n".to_string(), program[..end + 4].to_string()],
            ..Default::default()
        });
    }
    let folder = said("/usr/sbin/lsof", &["-a", "-d", "cwd", "-p", &pid, "-Fn"]);
    Some(LaunchProfile {
        program,
        working_directory: folder.and_then(|said| {
            let line = said.lines().find_map(|line| line.strip_prefix('n'));
            line.map(str::to_string)
        }),
        ..Default::default()
    })
}

/// As above. The words and the folder are read where the process itself
/// has them; a program out of a package is started by the package's name.
#[cfg(windows)]
pub fn started_as(pid: u32) -> Option<LaunchProfile> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };
    // SAFETY: the handles are closed here, once, and used before that only;
    // each buffer is given with its own length.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut file = vec![0u16; 32 << 10];
        let mut length = file.len() as u32;
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(file.as_mut_ptr()),
            &mut length,
        );
        let mut model = [0u16; 512];
        let mut model_length = model.len() as u32;
        let packaged =
            GetApplicationUserModelId(process, &mut model_length, Some(PWSTR(model.as_mut_ptr())))
                == ERROR_SUCCESS;
        let _ = CloseHandle(process);
        named.ok()?;
        if packaged && model_length > 1 {
            let model = String::from_utf16_lossy(&model[..model_length as usize - 1]);
            return Some(LaunchProfile {
                program: "explorer.exe".to_string(),
                args: vec![format!("shell:AppsFolder\\{model}")],
                ..Default::default()
            });
        }
        let mut launch = LaunchProfile {
            program: String::from_utf16_lossy(&file[..length as usize]),
            ..Default::default()
        };
        let access = PROCESS_QUERY_INFORMATION | PROCESS_VM_READ;
        let process = OpenProcess(access, false, pid).ok()?;
        let said = own_words(process);
        let _ = CloseHandle(process);
        let (line, folder) = said?;
        launch.args = split(&line);
        // (`C:\` keeps its end, other folders are named without.)
        launch.working_directory = Some(match folder.trim_end_matches('\\') {
            drive if drive.ends_with(':') => format!("{drive}\\"),
            other => other.to_string(),
        })
        .filter(|folder| !folder.is_empty());
        Some(launch)
    }
}

/// A process' command line and its folder, out of its own parameters (the
/// PEB's, whose places have been the same since 64-bit Windows began).
#[cfg(all(windows, target_pointer_width = "64"))]
unsafe fn own_words(process: windows::Win32::Foundation::HANDLE) -> Option<(String, String)> {
    use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
    use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows::Win32::System::Threading::PROCESS_BASIC_INFORMATION;
    const PARAMETERS: usize = 0x20;
    const FOLDER: usize = 0x38;
    const LINE: usize = 0x70;
    let read = |at: usize, into: &mut [u8]| {
        let mut read = 0;
        // SAFETY: what is read goes into the buffer, which is as long as said.
        let done = unsafe {
            ReadProcessMemory(
                process,
                at as *const _,
                into.as_mut_ptr().cast(),
                into.len(),
                Some(&mut read),
            )
        };
        (done.is_ok() && read == into.len()).then_some(())
    };
    let pointer = |at: usize| {
        let mut bytes = [0; 8];
        read(at, &mut bytes)?;
        Some(u64::from_le_bytes(bytes) as usize).filter(|there| *there != 0)
    };
    // (A UNICODE_STRING: its length in bytes, room, and where it is.)
    let text = |at: usize| {
        let mut length = [0; 2];
        read(at, &mut length)?;
        let mut bytes = vec![0; usize::from(u16::from_le_bytes(length))];
        if bytes.is_empty() {
            return Some(String::new());
        }
        read(pointer(at + 8)?, &mut bytes)?;
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|unit| u16::from_le_bytes(*unit))
            .collect();
        Some(String::from_utf16_lossy(&units))
    };
    let mut basic = PROCESS_BASIC_INFORMATION::default();
    // SAFETY: the structure is ours, and as large as said.
    let asked = unsafe {
        NtQueryInformationProcess(
            process,
            ProcessBasicInformation,
            (&raw mut basic).cast(),
            std::mem::size_of_val(&basic) as u32,
            std::ptr::null_mut(),
        )
    };
    asked.ok().ok()?;
    let parameters = pointer(basic.PebBaseAddress as usize + PARAMETERS)?;
    Some((text(parameters + LINE)?, text(parameters + FOLDER)?))
}

#[cfg(all(windows, not(target_pointer_width = "64")))]
unsafe fn own_words(_: windows::Win32::Foundation::HANDLE) -> Option<(String, String)> {
    None
}

/// The words of a command line after the program's own, as programs on
/// Windows take them apart.
#[cfg(windows)]
fn split(line: &str) -> Vec<String> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::UI::Shell::CommandLineToArgvW;
    // (For an empty line it would answer with this program's own name.)
    if line.trim().is_empty() {
        return Vec::new();
    }
    let mut count = 0;
    // SAFETY: the system's list has `count` texts, and is given back once,
    // after they were copied.
    unsafe {
        let list = CommandLineToArgvW(&HSTRING::from(line), &mut count);
        if list.is_null() {
            return Vec::new();
        }
        let words = (1..count.max(1) as usize)
            .filter_map(|index| (*list.add(index)).to_string().ok())
            .collect();
        let _ = LocalFree(Some(HLOCAL(list.cast())));
        words
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn started_as(_pid: u32) -> Option<LaunchProfile> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_ends_at_the_top_and_goes_round_no_circle() {
        let parent = |pid: u32| match pid {
            9 => Some(7),
            7 => Some(5),
            5 => Some(1),
            20 => Some(21),
            21 => Some(22),
            22 => Some(21),
            _ => None,
        };
        assert_eq!(chain(9, parent), [7, 5]);
        assert_eq!(chain(20, parent), [21, 22]);
        assert!(chain(1000, parent).is_empty());
    }

    #[test]
    fn a_programs_name_may_have_brackets_in_it() {
        assert_eq!(parent_in("42 (a) b) (c) S 17 42 42 0 -1"), Some(17));
        assert_eq!(parent_in("nothing"), None);
    }

    #[test]
    fn a_process_is_there_until_it_has_ended() {
        assert!(is_running(std::process::id()));
        let program = if cfg!(windows) { "cmd" } else { "true" };
        let mut child = std::process::Command::new(program)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        child.wait().unwrap();
        assert!(!is_running(child.id()));
    }

    #[test]
    fn this_test_was_started_by_something() {
        assert!(!ancestors().contains(&std::process::id()));
        assert!(!ancestors().is_empty());
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn a_process_is_known_with_its_words_and_its_folder() {
        let folder =
            std::env::temp_dir().join(format!("gevrek started \u{e9} {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        #[cfg(windows)]
        let (program, args) = ("ping.exe", ["-n", "30", "127.0.0.1"]);
        #[cfg(not(windows))]
        let (program, args) = ("tail", ["-f", "/dev/null", "--pid=1"]);
        let mut child = std::process::Command::new(program)
            .args(args)
            .current_dir(&folder)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // (On Linux it is this program until it has become the other.)
        let begun = std::time::Instant::now();
        let found = loop {
            let found = started_as(child.id());
            let there = found.as_ref().is_some_and(|found| found.args == args);
            if there || begun.elapsed().as_secs() > 5 {
                break found;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let _ = child.kill();
        let _ = child.wait();
        let found = found.expect("known");
        assert_eq!(found.args, args);
        assert!(
            std::path::Path::new(&found.program).is_absolute(),
            "{found:?}"
        );
        let there = std::fs::canonicalize(found.working_directory.unwrap()).unwrap();
        assert_eq!(there, std::fs::canonicalize(&folder).unwrap());
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn the_terminal_of_a_process_is_read_behind_its_name() {
        let stat = "12 (a (b) c) S 7 12 12 34817 12 4194304 1";
        assert_eq!((terminal_in(stat), parent_in(stat)), (Some(34817), Some(7)));
        assert_eq!(terminal_in("12 (x) S 7 12 12 0 -1"), Some(0));
        assert_eq!(terminal_in("12 (x"), None);
    }

    #[test]
    fn words_with_spaces_between_them_are_taken_apart() {
        assert_eq!(words_of("kitty\0-d\0/a b\0"), ["kitty", "-d", "/a b"]);
        assert_eq!(words_of("/opt/My App/app\0"), ["/opt/My App/app"]);
        let chromium = "/opt/chrome --type=x --no-first-run\0\0";
        assert_eq!(words_of(chromium).len(), 3);
        assert!(words_of("").is_empty());
    }
}
