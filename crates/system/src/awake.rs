//! Keeping the machine awake because the person said so: no sleep and no
//! dark display while a [`Awake`] is there.
//!
//! Windows and macOS. On Linux the compositor is asked, by the shell
//! (`inhibit`).

/// The machine is kept awake for as long as this is there.
pub struct Awake {
    #[cfg(windows)]
    end: Option<std::sync::mpsc::Sender<()>>,
    #[cfg(target_os = "macos")]
    keeper: std::process::Child,
}

/// Windows keeps awake for a thread, and as long as that thread is there:
/// it is one of its own that does nothing else.
#[cfg(windows)]
pub fn keep() -> Result<Awake, String> {
    use windows::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };
    let (end, ended) = std::sync::mpsc::channel::<()>();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("gevrek-awake".to_string())
        .spawn(move || {
            // SAFETY: no pointers; it concerns this thread alone.
            let before = unsafe {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED)
            };
            // (Nought: the system said no.)
            let _ = tell.send(before.0 != 0);
            if before.0 != 0 {
                // (Until the other end is gone.)
                let _ = ended.recv();
                // SAFETY: as above, on the same thread.
                unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            }
        })
        .map_err(|error| error.to_string())?;
    match told.recv() {
        Ok(true) => Ok(Awake { end: Some(end) }),
        _ => Err("Windows does not let the machine be kept awake".to_string()),
    }
}

#[cfg(windows)]
impl Drop for Awake {
    fn drop(&mut self) {
        self.end.take();
    }
}

/// macOS' own program for it, which ends with this one.
#[cfg(target_os = "macos")]
pub fn keep() -> Result<Awake, String> {
    std::process::Command::new("/usr/bin/caffeinate")
        .args(["-di", "-w", &std::process::id().to_string()])
        .stdin(std::process::Stdio::null())
        .spawn()
        .map(|keeper| Awake { keeper })
        .map_err(|error| format!("caffeinate did not start: {error}"))
}

#[cfg(target_os = "macos")]
impl Drop for Awake {
    fn drop(&mut self) {
        let _ = self.keeper.kill();
        let _ = self.keeper.wait();
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_machine_is_kept_awake_and_let_go() {
        let awake = super::keep().expect("Windows lets it");
        drop(awake);
        drop(super::keep().expect("and again"));
    }
}
