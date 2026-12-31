//! The programs that run, the ports they listen on, and ending one.

use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Process {
    pub id: u32,
    pub name: String,
    /// The memory it takes, in bytes.
    pub memory: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub process: u32,
    pub name: String,
}

fn said(program: &str, arguments: &[&str]) -> String {
    let mut command = Command::new(program);
    command.args(arguments);
    match crate::quiet(&mut command).output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).into_owned(),
        Err(error) => {
            log::warn!("{program} did not start: {error}");
            String::new()
        }
    }
}

/// The columns of a line of `tasklist /fo csv`.
fn columns(line: &str) -> Vec<&str> {
    line.trim().trim_matches('"').split("\",\"").collect()
}

/// `tasklist /fo csv /nh`: name, id, session, its number, memory. (The
/// memory is written as the language has it: its digits count.)
fn of_tasklist(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let columns = columns(line);
            let digits: String = columns
                .get(4)?
                .chars()
                .filter(char::is_ascii_digit)
                .collect();
            Some(Process {
                id: columns.get(1)?.parse().ok()?,
                name: columns[0].to_string(),
                memory: digits.parse::<u64>().unwrap_or(0) * 1024,
            })
        })
        .collect()
}

/// `ps -axo pid=,rss=,comm=`.
fn of_ps(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let (id, rest) = line.trim().split_once(char::is_whitespace)?;
            let (memory, path) = rest.trim().split_once(char::is_whitespace)?;
            Some(Process {
                id: id.parse().ok()?,
                name: path.trim().rsplit('/').next()?.to_string(),
                memory: memory.parse::<u64>().ok()? * 1024,
            })
        })
        .collect()
}

/// `netstat -ano -p TCP`: protocol, here, there, state, process. (The
/// state is written in the system's language: one that listens is known by
/// having nobody at the other end.)
fn of_netstat(text: &str) -> Vec<(u16, u32)> {
    text.lines()
        .filter_map(|line| {
            let columns: Vec<&str> = line.split_whitespace().collect();
            if columns.len() < 5 || !columns[0].starts_with("TCP") || !columns[2].ends_with(":0") {
                return None;
            }
            Some((
                columns[1].rsplit(':').next()?.parse().ok()?,
                columns.last()?.parse().ok()?,
            ))
        })
        .collect()
}

/// `ss -ltnpH`: `LISTEN 0 128 0.0.0.0:22 0.0.0.0:* users:(("sshd",pid=7,fd=3))`.
fn of_ss(text: &str) -> Vec<(u16, u32)> {
    text.lines()
        .filter_map(|line| {
            let port = line
                .split_whitespace()
                .nth(3)?
                .rsplit(':')
                .next()?
                .parse()
                .ok()?;
            let id = line.split("pid=").nth(1)?.split(',').next()?.parse().ok()?;
            Some((port, id))
        })
        .collect()
}

/// `lsof -nP -iTCP -sTCP:LISTEN -Fpn`: `p7`, then `n*:22` for each.
fn of_lsof(text: &str) -> Vec<(u16, u32)> {
    let mut process = 0;
    let mut found = Vec::new();
    for line in text.lines() {
        if let Some(id) = line.strip_prefix('p') {
            process = id.parse().unwrap_or(0);
        } else if let Some(port) = line.strip_prefix('n').and_then(|at| at.rsplit(':').next()) {
            found.extend(port.parse().ok().map(|port| (port, process)));
        }
    }
    found
}

/// Every program that runs, the largest first.
pub fn running() -> Vec<Process> {
    let mut all = if cfg!(windows) {
        of_tasklist(&said("tasklist", &["/fo", "csv", "/nh"]))
    } else {
        of_ps(&said("ps", &["-axo", "pid=,rss=,comm="]))
    };
    all.retain(|process| process.id > 4 || !cfg!(windows));
    all.sort_by_key(|process| std::cmp::Reverse(process.memory));
    all
}

/// The ports something listens on, by their numbers.
pub fn listening(running: &[Process]) -> Vec<Listener> {
    let mut found = if cfg!(windows) {
        let mut all = of_netstat(&said("netstat", &["-ano", "-p", "TCP"]));
        all.extend(of_netstat(&said("netstat", &["-ano", "-p", "TCPv6"])));
        all
    } else if cfg!(target_os = "macos") {
        of_lsof(&said("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpn"]))
    } else {
        of_ss(&said("ss", &["-ltnpH"]))
    };
    found.sort_unstable();
    found.dedup();
    found
        .into_iter()
        .map(|(port, process)| Listener {
            port,
            process,
            name: running
                .iter()
                .find(|known| known.id == process)
                .map_or_else(|| "?".to_string(), |known| known.name.clone()),
        })
        .collect()
}

/// End a program: asked to at first, made to with `force`. `name` is what
/// it was called when it was listed: its number may be another's by now.
pub fn end(id: u32, name: &str, force: bool) -> Result<(), String> {
    if id == std::process::id() {
        return Err("gevrek's own shell is not ended from here".to_string());
    }
    if !running()
        .iter()
        .any(|process| process.id == id && process.name == name)
    {
        return Err(format!("{name} does not run any more"));
    }
    let number = id.to_string();
    let mut command = if cfg!(windows) {
        let mut command = Command::new("taskkill");
        command.args(["/PID", &number]);
        if force {
            command.arg("/F");
        }
        command
    } else {
        let mut command = Command::new("kill");
        command.args([if force { "-KILL" } else { "-TERM" }, &number]);
        command
    };
    let output = crate::quiet(&mut command)
        .output()
        .map_err(|error| format!("{name} could not be ended: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&output.stderr);
    Err(format!(
        "{name} could not be ended: {}",
        crate::text::one_line(&why)
    ))
}

/// `1.5 GB`, `320 MB`.
pub fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB"] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    if value < 10.0 && unit != "B" {
        format!("{value:.1} {unit}")
    } else {
        format!("{value:.0} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_systems_tools_say_is_read() {
        let all = of_tasklist("\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\"\r\n\"a, b.exe\",\"7\",\"Console\",\"1\",\"12.345 K\"\r\nINFO\r\n");
        assert_eq!(
            all[1],
            Process {
                id: 7,
                name: "a, b.exe".into(),
                memory: 12345 * 1024
            }
        );
        assert_eq!(all.len(), 2);
        let all = of_ps("    1  1200 /sbin/launchd\n  90 80 /A B.app/Contents/A B\n");
        assert_eq!(all[1].name, "A B");
        assert_eq!(
            of_netstat("  TCP    0.0.0.0:135   0.0.0.0:0   ABH\u{d6}REN   7\r\n  TCP 1.1.1.1:5 2.2.2.2:443 X 8\r\n  TCP [::]:80 [::]:0 LISTENING 4\r\n"),
            [(135, 7), (80, 4)]
        );
        assert_eq!(
            of_ss("LISTEN 0 128 [::]:22 [::]:* users:((\"sshd\",pid=7,fd=3))\n"),
            [(22, 7)]
        );
        assert_eq!(
            of_lsof("p7\nf3\nn*:22\nn127.0.0.1:80\np8\nn[::1]:90\n"),
            [(22, 7), (80, 7), (90, 8)]
        );
    }

    #[test]
    fn this_program_runs_and_is_not_ended() {
        let id = std::process::id();
        let all = running();
        let this = all
            .iter()
            .find(|process| process.id == id)
            .expect("it runs");
        assert!(this.memory > 0);
        assert!(end(id, &this.name, true).is_err());
        assert!(end(u32::MAX, "nothing", true)
            .unwrap_err()
            .contains("any more"));
    }

    #[test]
    fn a_port_that_is_listened_on_is_found() {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        if cfg!(windows) {
            let found = listening(&running());
            let ours = found
                .iter()
                .find(|listener| listener.port == port)
                .expect("it is listed");
            assert_eq!(ours.process, std::process::id());
        }
    }

    #[test]
    fn a_size_is_told_as_people_tell_it() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(320 << 20), "320 MB");
    }
}
