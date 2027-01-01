//! The processes a program runs in: its parent, that one's, and so on.
//! `gevrek status` finds the window a script belongs to by them.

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
}
