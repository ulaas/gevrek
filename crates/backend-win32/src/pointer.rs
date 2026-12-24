//! The pointer on Windows: one of gevrek's own sets in place of the
//! system's pointers (`desktop.cursor`), for every program, for as long as
//! gevrek runs.
//!
//! - The pointers are changed for the session alone (`SetSystemCursor`):
//!   the person's own scheme in the registry is not touched, and Windows
//!   reads it again when the set is taken off and when gevrek stops. A
//!   gevrek that is ended at once leaves its set until the next one takes
//!   it over, or the person signs in anew.
//! - Windows loads a pointer from a file. The files are gevrek's own
//!   (`gevrek_cursors::windows`), written to its cache.
//! - A pointer has one size: it is made for the main display's scale, and
//!   made again when that changes.

use gevrek_cursors::{windows as files, CursorSet};
use gevrek_model::cursor::CursorConfig;
use std::path::Path;

/// The pointer as it was put on.
#[derive(Debug, Default)]
pub struct Pointer {
    /// The set, and its size in the display's pixels.
    given: Option<(CursorSet, u32)>,
    /// What was last tried and could not be done: said once, and not tried
    /// again until something else is asked for.
    failed: Option<(CursorSet, u32)>,
    /// Nothing is done to the system (tests).
    inert: bool,
}

/// The size in pixels at a display's dots per inch.
fn pixels(config: &CursorConfig, dpi: u32) -> u32 {
    (config.logical_size() * dpi.max(96) + 48) / 96
}

impl Pointer {
    /// One that leaves the system's pointer alone, for tests.
    pub fn nowhere() -> Self {
        Self {
            inert: true,
            ..Self::default()
        }
    }

    /// Make the system's pointers what the configuration asks for. Cheap
    /// when they are.
    pub fn follow(&mut self, config: &CursorConfig) {
        if self.inert {
            return;
        }
        if config.set == CursorSet::System {
            self.failed = None;
            self.restore();
            return;
        }
        let wanted = (config.set, pixels(config, system::dpi()));
        if self.given == Some(wanted) || self.failed == Some(wanted) {
            return;
        }
        let folder = gevrek_model::paths::cache_dir().join("pointer");
        match give(&folder, wanted) {
            Ok(()) => {
                log::info!(
                    "The pointer is gevrek's set '{}' at {} pixels",
                    wanted.0.title(),
                    wanted.1
                );
                self.given = Some(wanted);
                self.failed = None;
            }
            Err(error) => {
                log::warn!("The pointer's set could not be put on: {error}");
                // (Some may have been: none is better than half a set.)
                system::reset();
                self.given = None;
                self.failed = Some(wanted);
            }
        }
    }

    /// The system's own pointers again, where they are not.
    pub fn restore(&mut self) {
        if self.given.take().is_some() {
            system::reset();
        }
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        self.restore();
    }
}

fn give(folder: &Path, (set, size): (CursorSet, u32)) -> anyhow::Result<()> {
    std::fs::create_dir_all(folder)?;
    for (number, shape) in files::SYSTEM {
        let bytes = files::file(set, shape, size)
            .ok_or_else(|| anyhow::anyhow!("{shape:?} could not be drawn"))?;
        let ending = if files::moves(shape) { "ani" } else { "cur" };
        let file = folder.join(format!("{number}.{ending}"));
        std::fs::write(&file, bytes)?;
        if let Err(error) = system::set(number, &file) {
            // (Not every Windows has every one of them.)
            if number == 32512 {
                return Err(error);
            }
            log::debug!("pointer {number}: {error}");
        }
    }
    Ok(())
}

mod system {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyCursor, LoadImageW, SetSystemCursor, SystemParametersInfoW, HCURSOR, IMAGE_CURSOR,
        LR_LOADFROMFILE, SPI_SETCURSORS, SYSTEM_CURSOR_ID, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    /// The main display's dots per inch.
    pub fn dpi() -> u32 {
        let (mut across, mut down) = (96u32, 96u32);
        // SAFETY: the numbers are written to these two, which outlive the
        // call. (The main display begins at nothing.)
        unsafe {
            let main = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let _ = GetDpiForMonitor(main, MDT_EFFECTIVE_DPI, &mut across, &mut down);
        }
        across
    }

    /// Put the pointer in `file` in the place of a system's one.
    pub fn set(number: u32, file: &Path) -> anyhow::Result<()> {
        let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the path ends with a zero and outlives the call; the
        // pointer loaded is this function's own until the system takes it
        // over, which it does where the call succeeds.
        unsafe {
            // (Without a size asked for it is as large as its picture.)
            let loaded = LoadImageW(
                None,
                PCWSTR(path.as_ptr()),
                IMAGE_CURSOR,
                0,
                0,
                LR_LOADFROMFILE,
            )?;
            let cursor = HCURSOR(loaded.0);
            if let Err(error) = SetSystemCursor(cursor, SYSTEM_CURSOR_ID(number)) {
                let _ = DestroyCursor(cursor);
                return Err(error.into());
            }
        }
        Ok(())
    }

    /// Windows reads the person's own scheme again.
    pub fn reset() {
        // SAFETY: no buffer is passed; nothing is written to the profile.
        let result = unsafe {
            SystemParametersInfoW(
                SPI_SETCURSORS,
                0,
                None,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        if let Err(error) = result {
            log::warn!("The system's own pointers were not read again: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_is_made_for_the_displays_scale() {
        let mut config = CursorConfig::default();
        assert_eq!(pixels(&config, 96), 24);
        assert_eq!(pixels(&config, 144), 36);
        config.size = 32;
        assert_eq!(pixels(&config, 192), 64);
        assert_eq!(pixels(&config, 0), 32);
    }

    /// Windows reads the files as pointers (nothing is put on).
    #[test]
    fn windows_reads_every_file() {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::WindowsAndMessaging::{
            DestroyCursor, LoadImageW, HCURSOR, IMAGE_CURSOR, LR_LOADFROMFILE,
        };
        let folder =
            std::env::temp_dir().join(format!("gevrek-pointer-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        for set in CursorSet::OWN {
            for (number, shape) in files::SYSTEM {
                let file = folder.join(format!("{number}.cur"));
                let bytes = files::file(set, shape, 36).expect("a file's bytes");
                std::fs::write(&file, bytes).expect("a file");
                let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
                // SAFETY: as in `system::set`.
                unsafe {
                    let loaded = LoadImageW(
                        None,
                        PCWSTR(path.as_ptr()),
                        IMAGE_CURSOR,
                        0,
                        0,
                        LR_LOADFROMFILE,
                    )
                    .unwrap_or_else(|error| panic!("{set:?} {shape:?}: {error}"));
                    let _ = DestroyCursor(HCURSOR(loaded.0));
                }
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
