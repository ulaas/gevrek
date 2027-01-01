//! The remote desktop's program (`gevrek-remote`), as the window manager
//! keeps it: started where `desktop.remote.enabled` says so, told the
//! settings on its input whenever they change, heard on its output, begun
//! again when it falls over, and gone when it is switched off.
//!
//! A program of its own, and not a part of this one: it is spoken to by
//! other machines, and what goes wrong in it goes wrong in it alone.

use gevrek_engine::overlay_data::Notice;
use gevrek_model::remote::{RemoteConfig, RemoteState, RemoteStatus};
use std::io::{BufRead, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// It is given this long to let go of what it holds and end.
const TO_END: Duration = Duration::from_secs(3);
/// It ran for so long: what went wrong before is forgotten.
const SOUND: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct RemoteDesktop {
    running: Option<Running>,
    /// Told to end, and not gone yet.
    ending: Vec<(Child, Instant)>,
    status: RemoteStatus,
    failures: u32,
    not_before: Option<Instant>,
    /// Another program than the one next to this one (the tests').
    program: Option<std::path::PathBuf>,
}

struct Running {
    child: Child,
    /// Its end is what tells the program to go.
    told: ChildStdin,
    config: RemoteConfig,
    heard: Receiver<RemoteStatus>,
    since: Instant,
}

/// The program next to this one; failing that, the one on the `PATH`.
fn beside() -> std::path::PathBuf {
    let name = format!("gevrek-remote{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|folder| folder.join(&name)))
        .filter(|path| path.exists())
        .unwrap_or_else(|| name.into())
}

impl Running {
    fn start(program: &std::path::Path, config: &RemoteConfig) -> anyhow::Result<Self> {
        let mut command = Command::new(program);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        // (Not in the job that ends a program with this one: what is started
        // for another machine would be in it too, and end with the server. It
        // ends by itself when its input does.)
        let pipes = child.stdin.take().zip(child.stdout.take());
        let (Some((told, said)), (tell, heard)) = (pipes, std::sync::mpsc::channel()) else {
            anyhow::bail!("it has no input or output");
        };
        std::thread::Builder::new()
            .name("gevrek-remote-heard".to_string())
            .spawn(move || {
                for line in std::io::BufReader::new(said).lines() {
                    let Ok(line) = line else { break };
                    match serde_json::from_str(&line) {
                        Ok(status) => {
                            if tell.send(status).is_err() {
                                break;
                            }
                        }
                        Err(error) => log::debug!("gevrek-remote says {line:?}: {error}"),
                    }
                }
            })?;
        let mut running = Self {
            child,
            told,
            config: config.clone(),
            heard,
            since: Instant::now(),
        };
        running.tell(config)?;
        Ok(running)
    }

    fn tell(&mut self, config: &RemoteConfig) -> anyhow::Result<()> {
        writeln!(self.told, "{}", serde_json::to_string(config)?)?;
        self.told.flush()?;
        self.config = config.clone();
        Ok(())
    }
}

impl RemoteDesktop {
    pub fn status(&self) -> &RemoteStatus {
        &self.status
    }

    /// Have it be as it is wanted. Called at every pass; whether anything
    /// is other than it was.
    pub fn tick(&mut self, wanted: &RemoteConfig) -> bool {
        self.ending.retain_mut(|(child, since)| {
            if matches!(child.try_wait(), Ok(None)) {
                if since.elapsed() < TO_END {
                    return true;
                }
                log::warn!("gevrek-remote does not end by itself: it is ended");
                let _ = child.kill();
                let _ = child.wait();
            }
            false
        });
        if !wanted.enabled {
            self.failures = 0;
            self.not_before = None;
            self.end();
            return self.is_now(RemoteStatus::default());
        }
        let Some(running) = &mut self.running else {
            // (The one before may still have the port.)
            if !self.ending.is_empty() || self.not_before.is_some_and(|time| Instant::now() < time)
            {
                return false;
            }
            let program = self.program.clone().unwrap_or_else(beside);
            return match Running::start(&program, wanted) {
                Ok(running) => {
                    log::info!("The remote desktop is started (pid {})", running.child.id());
                    self.running = Some(running);
                    // (What went wrong is said until it is known better.)
                    self.failures == 0
                        && self.is_now(RemoteStatus {
                            state: RemoteState::Starting,
                            port: wanted.port,
                            ..RemoteStatus::default()
                        })
                }
                Err(error) => self.failed(format!(
                    "gevrek-remote cannot be started ({}): {error}",
                    program.display()
                )),
            };
        };
        let mut said = None;
        let ended = loop {
            match running.heard.try_recv() {
                Ok(status) => said = Some(status),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        if running.since.elapsed() > SOUND {
            self.failures = 0;
        }
        if ended || (running.config != *wanted && running.tell(wanted).is_err()) {
            let code = running.child.wait().map(|status| status.to_string());
            self.running = None;
            return self.failed(format!(
                "gevrek-remote ended by itself ({})",
                code.unwrap_or_default()
            ));
        }
        said.is_some_and(|status| self.is_now(status))
    }

    fn is_now(&mut self, status: RemoteStatus) -> bool {
        let other = self.status != status;
        self.status = status;
        other
    }

    /// Tried again, each time after a longer while.
    fn failed(&mut self, error: String) -> bool {
        let wait = Duration::from_secs(1 << self.failures.min(6));
        log::warn!("{error}; tried again in {} s", wait.as_secs());
        self.failures += 1;
        self.not_before = Some(Instant::now() + wait);
        self.is_now(RemoteStatus {
            state: RemoteState::Failed,
            error,
            ..RemoteStatus::default()
        })
    }

    fn end(&mut self) {
        if let Some(Running { child, told, .. }) = self.running.take() {
            log::info!("The remote desktop is switched off");
            drop(told);
            self.ending.push((child, Instant::now()));
        }
    }

    /// gevrek ends: this does too, and is waited for (a key it holds down
    /// would stay so).
    pub fn shutdown(&mut self) {
        self.end();
        let off = RemoteConfig::default();
        while !self.ending.is_empty() {
            self.tick(&off);
            // (A child is waited for with a limit only by looking.)
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Whoever sits at the machine sees that somebody else does too.
    pub fn notice(&self) -> Option<Notice> {
        let viewers = &self.status.viewers;
        let first = viewers.first()?;
        let mut from: Vec<&str> = viewers
            .iter()
            .map(|one| match one.name.as_str() {
                "" => one.address.as_str(),
                name => name,
            })
            .collect();
        from.sort_unstable();
        from.dedup();
        // (All of them see the desktop, or all of them windows.)
        let seen = if first.shows.contains("window") {
            "windows of this desktop"
        } else {
            "this desktop"
        };
        Some(Notice {
            id: "remote-desktop".to_string(),
            title: if let [one] = from[..] {
                format!("{one} sees {seen}")
            } else {
                format!("{} machines see {seen}", from.len())
            },
            text: format!(
                "The remote desktop is on, and connected from {}. It is switched off in \
                 gevrek studio, under Remote desktop.",
                from.join(", ")
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn until(
        remote: &mut RemoteDesktop,
        wanted: &RemoteConfig,
        so: impl Fn(&RemoteStatus) -> bool,
    ) {
        let began = Instant::now();
        while !so(&remote.status) {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "{:?}",
                remote.status
            );
            remote.tick(wanted);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn nothing_runs_while_it_is_off() {
        let mut remote = RemoteDesktop::default();
        assert!(!remote.tick(&RemoteConfig::default()));
        assert!(remote.running.is_none() && remote.notice().is_none());
        assert_eq!(remote.status().state, RemoteState::Off);
    }

    #[test]
    fn a_program_that_is_missing_is_told_of_and_tried_again() {
        let mut remote = RemoteDesktop {
            program: Some("no-such-gevrek-remote".into()),
            ..Default::default()
        };
        let on = RemoteConfig {
            enabled: true,
            ..Default::default()
        };
        assert!(remote.tick(&on));
        assert_eq!(remote.status().state, RemoteState::Failed);
        assert!(remote.status().error.contains("no-such-gevrek-remote"));
        assert!(!remote.tick(&on), "not at once");
        assert!(remote.not_before.is_some());
        assert!(remote.tick(&RemoteConfig::default()));
        assert_eq!(remote.status().state, RemoteState::Off);
    }

    /// A stand-in that answers each line with a status whose error is the
    /// line, and ends with its input.
    #[cfg(unix)]
    #[test]
    fn it_is_told_each_change_and_ends_when_it_is_switched_off() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("gevrek-remote-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("stand-in");
        let script = "#!/bin/sh\nwhile read -r line; do\n\
            port=$(printf %s \"$line\" | sed 's/.*\"port\":\\([0-9]*\\).*/\\1/')\n\
            [ \"$port\" = 6666 ] && exit 3\n\
            printf '{\"state\":\"listening\",\"port\":%s,\"viewers\":[{\"address\":\"10.0.0.9\"}]}\\n' \"$port\"\n\
            done\n";
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut remote = RemoteDesktop {
            program: Some(program),
            ..Default::default()
        };
        let mut on = RemoteConfig {
            enabled: true,
            ..Default::default()
        };
        until(&mut remote, &on, |status| {
            status.port == 5900 && !status.viewers.is_empty()
        });
        assert_eq!(remote.notice().unwrap().title, "10.0.0.9 sees this desktop");
        on.port = 5910;
        until(&mut remote, &on, |status| status.port == 5910);
        on.port = 6666;
        until(&mut remote, &on, |status| {
            status.state == RemoteState::Failed
        });
        assert!(remote.status().error.contains("ended by itself"));
        on.port = 5911;
        until(&mut remote, &on, |status| status.port == 5911);
        remote.shutdown();
        assert!(remote.running.is_none() && remote.ending.is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
