//! The mark of the boot splash, in the login's gevrek: from its first
//! frame until its login has a picture, the mark stands on the black
//! where gevrek's splash for plymouth left it (resources/plymouth: the
//! splash's end takes its bars away and leaves the mark), at the same
//! place and the same size on every display. The login then comes out
//! of the black, and the mark goes with the black.
//!
//! Where and how large is plymouth's own arithmetic (its `two-step`
//! module and `ply_get_device_scale`, read in plymouth 26.134), done
//! again here: it cannot be asked.

use smithay::backend::renderer::element::memory::MemoryRenderBuffer;

/// The mark's side in the splash's pictures, and the pictures' size
/// (scripts/make-plymouth-theme.py: `MARK`, `WIDTH`, `HEIGHT`). The mark
/// is at the top of its picture, `CLEAR` in from the left.
pub const MARK: i32 = 192;
const CLEAR: i32 = MARK / 4;
const WIDTH: i32 = MARK + 2 * CLEAR;
const HEIGHT: i32 = 260;

/// The mark alone, as it is in every picture of the splash (drawn by
/// the same script in the same run).
const PICTURE: &[u8] = include_bytes!("../assets/splash-mark.png");

/// The mark as something to draw; `None` when its picture cannot be
/// read (said once: the login then begins in black alone).
pub fn mark() -> Option<MemoryRenderBuffer> {
    let picture = match image::load_from_memory_with_format(PICTURE, image::ImageFormat::Png) {
        Ok(picture) => picture.into_rgba8(),
        Err(error) => {
            log::warn!("the mark of the boot splash cannot be read: {error}");
            return None;
        }
    };
    let (width, height) = picture.dimensions();
    let mut bytes = picture.into_raw();
    // (Each colour times the pixel's own solidity, as the renderer
    // wants them.)
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let solid = u16::from(pixel[3]);
        for part in &mut pixel[..3] {
            *part = ((u16::from(*part) * solid + 127) / 255) as u8;
        }
    }
    Some(MemoryRenderBuffer::from_slice(
        &bytes,
        smithay::backend::allocator::Fourcc::Abgr8888,
        (width as i32, height as i32),
        1,
        smithay::utils::Transform::Normal,
        None,
    ))
}

/// What plymouth was told about its scale on this machine, besides what
/// the displays say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Told {
    /// A scale for every display (`plymouth.force-scale=` on the
    /// kernel's command line, `DeviceScale` in plymouthd's files).
    pub scale: Option<i32>,
    /// The splash may start on the firmware's framebuffer
    /// (`plymouth.use-simpledrm`, `UseSimpledrm`): that one does not know
    /// how large a display is, the scale is guessed from the mode, and a
    /// scale that was guessed once is guessed from then on.
    pub guessed: bool,
}

/// A number after `key` in a file of plymouthd's (`[Daemon]`, `Key=3`).
fn in_file(file: &str, key: &str) -> Option<i32> {
    file.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim() == key)
            .then(|| value.trim().parse().ok())
            .flatten()
    })
}

/// A number after `key` on the kernel's command line (`key=3`).
fn on_command_line(command_line: &str, key: &str) -> Option<i32> {
    command_line
        .split_whitespace()
        .find_map(|word| word.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
}

/// What plymouth was told, from the kernel's command line and its
/// files in the order it reads them (the command line first, then the
/// machine's file, then the distribution's: the first that says).
pub fn told(command_line: &str, files: &[&str]) -> Told {
    let scale = on_command_line(command_line, "plymouth.force-scale")
        .or_else(|| files.iter().find_map(|file| in_file(file, "DeviceScale")))
        .filter(|scale| (1..=8).contains(scale));
    let simpledrm = on_command_line(command_line, "plymouth.use-simpledrm")
        .or_else(|| {
            command_line
                .split_whitespace()
                .any(|word| word == "plymouth.use-simpledrm")
                .then_some(1)
        })
        .or_else(|| files.iter().find_map(|file| in_file(file, "UseSimpledrm")));
    Told {
        scale,
        guessed: simpledrm.is_some_and(|value| value >= 1),
    }
}

/// What plymouth was told on this machine. `GEVREK_SPLASH_SCALE` says
/// the scale where this cannot know it (a splash that began on the
/// firmware's framebuffer because the card's driver was late).
pub fn told_here() -> Told {
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let mut told = told(
        &read("/proc/cmdline"),
        &[
            &read("/etc/plymouth/plymouthd.conf"),
            &read("/usr/share/plymouth/plymouthd.defaults"),
        ],
    );
    if let Some(scale) = std::env::var("GEVREK_SPLASH_SCALE")
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .filter(|scale| (1..=8).contains(scale))
    {
        told.scale = Some(scale);
    }
    told
}

/// How many of the display's pixels plymouth draws one of its own with
/// (`ply_get_device_scale`): for a display with a mode of `mode` that
/// says it is `size_mm` large.
pub fn device_scale(mode: (i32, i32), size_mm: (i32, i32), told: Told) -> i32 {
    if let Some(scale) = told.scale {
        return scale;
    }
    if told.guessed {
        let (long, short) = (mode.0.max(mode.1), mode.0.min(mode.1));
        // (Three to two is only built into small machines.)
        return if long * 2 == short * 3 {
            if long >= 1800 && short >= 1200 {
                2
            } else {
                1
            }
        } else if long >= 2880 && short >= 1620 {
            2
        } else {
            1
        };
    }
    // (Displays that say their shape in place of their size.)
    if matches!(size_mm, (160, 90) | (160, 100) | (16, 9) | (16, 10))
        || size_mm.0 <= 0
        || size_mm.1 <= 0
    {
        return 1;
    }
    let across_inches = ((size_mm.0 * size_mm.0 + size_mm.1 * size_mm.1) as f32).sqrt() / 25.4;
    let across_pixels = ((mode.0 * mode.0 + mode.1 * mode.1) as f32).sqrt();
    let wanted = if across_inches >= 20.0 { 110.0 } else { 135.0 };
    if across_pixels / across_inches / wanted > 1.625 {
        2
    } else {
        1
    }
}

/// Where the mark is on a display of this mode, in the display's own
/// pixels: its left, its top and its side. (plymouth works in pixels of
/// its scale: the display's size divided by it, the picture's middle in
/// the display's middle with what is left over cut off, and all of it
/// times the scale again.)
pub fn place(mode: (i32, i32), scale: i32) -> (i32, i32, i32) {
    let scale = scale.max(1);
    let (width, height) = (mode.0 / scale, mode.1 / scale);
    let left = (0.5 * f64::from(width) - f64::from(WIDTH) / 2.0) as i32;
    let top = (0.5 * f64::from(height) - f64::from(HEIGHT) / 2.0) as i32;
    ((left + CLEAR) * scale, top * scale, MARK * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_where_the_splash_has_it() {
        // 1920x1080: the splash's picture (288x260) in the middle, the
        // mark at its top, a quarter of the mark in from its left.
        assert_eq!(place((1920, 1080), 1), (864, 410, 192));
        assert_eq!(place((2560, 1440), 1), (1184, 590, 192));
        // Twice as large: placed in half as many pixels, each drawn as
        // two.
        assert_eq!(place((3840, 2160), 2), (1728, 820, 384));
        // A side that does not divide: what is left over is cut off, as
        // plymouth cuts it.
        assert_eq!(place((1367, 769), 1), (587, 254, 192));
        assert_eq!(place((1366, 768), 1), (587, 254, 192));
    }

    #[test]
    fn the_scale_is_what_plymouth_takes_for_a_display() {
        let plain = Told::default();
        // 27 inches: 2560x1440 and 3840x2160 are both drawn as they are.
        assert_eq!(device_scale((2560, 1440), (597, 336), plain), 1);
        assert_eq!(device_scale((3840, 2160), (597, 336), plain), 1);
        // 24 inches with 3840x2160, and a 14 inch laptop with 2880x1800.
        assert_eq!(device_scale((3840, 2160), (527, 296), plain), 2);
        assert_eq!(device_scale((2880, 1800), (302, 189), plain), 2);
        // A laptop's 1920x1080 on 14 inches.
        assert_eq!(device_scale((1920, 1080), (309, 174), plain), 1);
        // No size, or a shape in its place.
        assert_eq!(device_scale((3840, 2160), (0, 0), plain), 1);
        assert_eq!(device_scale((3840, 2160), (160, 90), plain), 1);
    }

    #[test]
    fn a_scale_that_is_guessed_goes_by_the_mode_alone() {
        let guessed = Told {
            scale: None,
            guessed: true,
        };
        assert_eq!(device_scale((3840, 2160), (597, 336), guessed), 2);
        assert_eq!(device_scale((2560, 1440), (597, 336), guessed), 1);
        // Three to two, also on its side.
        assert_eq!(device_scale((2160, 1440), (0, 0), guessed), 2);
        assert_eq!(device_scale((1440, 2160), (0, 0), guessed), 2);
        assert_eq!(device_scale((1500, 1000), (0, 0), guessed), 1);
    }

    #[test]
    fn what_plymouth_was_told_is_read_as_it_reads_it() {
        assert_eq!(
            told("ro rhgb quiet", &["[Daemon]\nTheme=gevrek\n"]),
            Told::default()
        );
        // The command line before the files, the machine's file before
        // the distribution's.
        let files = ["[Daemon]\nDeviceScale=2\n", "[Daemon]\nDeviceScale=1\n"];
        assert_eq!(told("ro quiet", &files).scale, Some(2));
        assert_eq!(
            told("ro plymouth.force-scale=1 quiet", &files).scale,
            Some(1)
        );
        assert_eq!(
            device_scale(
                (1920, 1080),
                (309, 174),
                told("plymouth.force-scale=2", &[])
            ),
            2
        );
        // The firmware's framebuffer.
        assert!(told("ro plymouth.use-simpledrm", &[]).guessed);
        assert!(told("ro plymouth.use-simpledrm=1", &[]).guessed);
        assert!(!told("ro plymouth.use-simpledrm=0", &[]).guessed);
        assert!(told("ro", &["[Daemon]\nUseSimpledrm=1\n"]).guessed);
    }

    #[test]
    fn the_mark_is_the_one_the_splash_was_drawn_with() {
        let picture = image::load_from_memory(PICTURE).expect("the mark");
        assert_eq!(
            (picture.width(), picture.height()),
            (MARK as u32, MARK as u32)
        );
        assert!(mark().is_some());
    }
}
