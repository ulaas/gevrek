//! The pointer's picture. A client may give its own (a surface), or ask
//! for a named one (an arrow, a hand, a text cursor, a resize arrow).
//! Where no host session draws the pointer (on real hardware) gevrek draws
//! the named one from the cursor theme of the system, at the size the
//! output's scale needs; a plain arrow of its own is what is left when the
//! theme has no such picture.
//!
//! The theme is one of gevrek's own sets (`gevrek-cursors`) unless another
//! was asked for. It is written into the person's folder of icons
//! (`put_on`), where the programs that draw the pointer themselves find it
//! too.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The built-in arrow: `#` is the black outline, `.` the white inside.
const ARROW: [&str; 19] = [
    "#           ",
    "##          ",
    "#.#         ",
    "#..#        ",
    "#...#       ",
    "#....#      ",
    "#.....#     ",
    "#......#    ",
    "#.......#   ",
    "#........#  ",
    "#.........# ",
    "#......#####",
    "#...#..#    ",
    "#..# #..#   ",
    "#.#  #..#   ",
    "##    #..#  ",
    "#     #..#  ",
    "       #..# ",
    "        ##  ",
];

pub const ARROW_WIDTH: i32 = 12;
pub const ARROW_HEIGHT: i32 = 19;

/// The arrow as pixels: four bytes each in the order blue, green, red,
/// alpha. Its tip (the hot spot) is the top left pixel.
pub fn arrow() -> Vec<u8> {
    let mut pixels = Vec::with_capacity((ARROW_WIDTH * ARROW_HEIGHT * 4) as usize);
    for row in ARROW {
        for cell in row.bytes() {
            pixels.extend_from_slice(match cell {
                b'#' => &[0, 0, 0, 255],
                b'.' => &[255, 255, 255, 255],
                _ => &[0, 0, 0, 0],
            });
        }
    }
    pixels
}

/// One picture of a cursor theme, ready for the renderer.
pub struct Frame {
    pub buffer: smithay::backend::renderer::element::memory::MemoryRenderBuffer,
    /// The pixel that is the pointer's place, in logical pixels.
    pub hotspot: (i32, i32),
    /// How long it is shown, where the pointer moves.
    delay: Duration,
}

/// A pointer of a cursor theme: one picture, or several that follow each
/// other.
pub struct ThemedCursor {
    frames: Vec<Frame>,
}

/// Which of the pictures shown so long each is seen after `since`, and
/// how long it still is. `None` where nothing moves.
fn frame_after(delays: &[Duration], since: Duration) -> Option<(usize, Duration)> {
    let round: Duration = delays.iter().sum();
    if delays.len() < 2 || round.is_zero() {
        return None;
    }
    let mut left = Duration::from_nanos((since.as_nanos() % round.as_nanos()) as u64);
    for (index, delay) in delays.iter().enumerate() {
        if left < *delay {
            return Some((index, *delay - left));
        }
        left -= *delay;
    }
    None
}

impl ThemedCursor {
    fn after(&self, since: Duration) -> Option<(usize, Duration)> {
        let delays: Vec<Duration> = self.frames.iter().map(|frame| frame.delay).collect();
        frame_after(&delays, since)
    }
}

/// The environment's own theme and size, as they were before gevrek put
/// its own there.
fn inherited() -> &'static [(&'static str, Option<std::ffi::OsString>); 2] {
    static INHERITED: std::sync::OnceLock<[(&str, Option<std::ffi::OsString>); 2]> =
        std::sync::OnceLock::new();
    INHERITED.get_or_init(|| {
        ["XCURSOR_THEME", "XCURSOR_SIZE"].map(|name| (name, std::env::var_os(name)))
    })
}

/// The person's own folder of icons.
fn icons_folder() -> Option<PathBuf> {
    let set = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    set("XDG_DATA_HOME")
        .or_else(|| Some(set("HOME")?.join(".local/share")))
        .map(|data| data.join("icons"))
}

/// Make the pointer what the configuration says, for gevrek and for every
/// program it starts from now on: gevrek's own set is written where they
/// look for themes, and the environment names it.
pub fn put_on(desktop: &gevrek_model::settings::DesktopConfig) -> Cursors {
    let [(_, own_theme), (_, own_size)] = inherited();
    let mut pointer = desktop.wayland_pointer();
    if let Some(set) = pointer.own {
        let size = if pointer.size > 0 {
            pointer.size
        } else {
            gevrek_model::cursor::USUAL_SIZE
        };
        let started = Instant::now();
        let installed = icons_folder()
            .ok_or_else(|| std::io::Error::other("no home folder is known"))
            .and_then(|icons| {
                let theme = gevrek_cursors::xcursor::install(&icons, set, &[size, size * 2])?;
                see(&icons);
                Ok(theme)
            });
        match installed {
            Ok(theme) if theme.written => log::info!(
                "The pointer's set '{}' was written to {} in {} ms",
                set.title(),
                theme.folder.display(),
                started.elapsed().as_millis()
            ),
            Ok(_) => {}
            Err(error) => {
                log::warn!(
                    "The pointer's set '{}' could not be written ({error}): the system's is used",
                    set.title()
                );
                pointer.theme = None;
            }
        }
    }
    let environment = &desktop.session.environment;
    let size = (pointer.size > 0).then(|| pointer.size.to_string().into());
    for (name, wanted, before) in [
        ("XCURSOR_THEME", pointer.theme.map(Into::into), own_theme),
        ("XCURSOR_SIZE", size, own_size),
    ] {
        // (What the session's own variables say was put there by them.)
        let value: Option<std::ffi::OsString> = wanted
            .or_else(|| environment.get(name).map(Into::into))
            .or_else(|| before.clone())
            .filter(|value: &std::ffi::OsString| !value.is_empty());
        match value {
            Some(value) => std::env::set_var(name, value),
            None => std::env::remove_var(name),
        }
    }
    Cursors::new("", 0)
}

/// Where the environment lists the folders of themes (`XCURSOR_PATH`), the
/// person's own has to be among them.
fn see(icons: &Path) {
    let Some(path) = std::env::var_os("XCURSOR_PATH").filter(|path| !path.is_empty()) else {
        return;
    };
    let mut folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if !folders.iter().any(|folder| folder == icons) {
        folders.insert(0, icons.to_path_buf());
        if let Ok(path) = std::env::join_paths(folders) {
            std::env::set_var("XCURSOR_PATH", path);
        }
    }
}

/// The cursor theme, and the pictures taken from it so far.
pub struct Cursors {
    theme: xcursor::CursorTheme,
    /// The size asked for, in logical pixels.
    size: u32,
    /// Since when the pointers that move do.
    since: Instant,
    loaded: std::cell::RefCell<Loaded>,
}

/// The pointers that were looked for, by name and size (`None`: the
/// theme has no such one).
type Loaded = std::collections::HashMap<(String, u32), Option<std::rc::Rc<ThemedCursor>>>;

impl Cursors {
    /// The theme and size of the configuration; where it names none, of
    /// the environment (`XCURSOR_THEME`, `XCURSOR_SIZE`); else "default"
    /// at 24.
    pub fn new(theme: &str, size: u32) -> Self {
        let theme = if theme.trim().is_empty() {
            std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".to_string())
        } else {
            theme.trim().to_string()
        };
        let size = if size > 0 {
            size
        } else {
            std::env::var("XCURSOR_SIZE")
                .ok()
                .and_then(|value| value.parse().ok())
                .filter(|size| (8..=256).contains(size))
                .unwrap_or(24)
        };
        Self {
            theme: xcursor::CursorTheme::load(&theme),
            size,
            since: Instant::now(),
            loaded: Default::default(),
        }
    }

    /// The picture of a named cursor for an output of this scale, if the
    /// theme has one.
    pub fn get(
        &self,
        icon: smithay::input::pointer::CursorIcon,
        scale: f64,
    ) -> Option<std::rc::Rc<ThemedCursor>> {
        // Drawn for whole multiples of the size, so it is sharp; a
        // fractional scale takes the next whole one and is scaled down.
        let factor = scale.ceil().clamp(1.0, 4.0) as u32;
        let key = (icon.name().to_string(), factor);
        if let Some(found) = self.loaded.borrow().get(&key) {
            return found.clone();
        }
        let loaded = self.load(icon, factor).map(std::rc::Rc::new);
        self.loaded.borrow_mut().insert(key, loaded.clone());
        loaded
    }

    /// The picture of a pointer at this moment.
    pub fn now<'a>(&self, cursor: &'a ThemedCursor) -> &'a Frame {
        let index = cursor
            .after(self.since.elapsed())
            .map_or(0, |(index, _)| index);
        &cursor.frames[index]
    }

    /// How long until a pointer looks different; `None` where it stays.
    pub fn next_change(&self, cursor: &ThemedCursor) -> Option<Duration> {
        cursor.after(self.since.elapsed()).map(|(_, left)| left)
    }

    fn load(&self, icon: smithay::input::pointer::CursorIcon, factor: u32) -> Option<ThemedCursor> {
        // Themes name their pictures by the CSS name or by an older one.
        let path = std::iter::once(icon.name())
            .chain(icon.alt_names().iter().copied())
            .find_map(|name| self.theme.load_icon(name))?;
        let images = xcursor::parser::parse_xcursor(&std::fs::read(path).ok()?)?;
        // The size nearest to the one wanted. (A theme without that size
        // is shown as large as its picture is.)
        let wanted = self.size * factor;
        let size = images
            .iter()
            .map(|image| image.size)
            .min_by_key(|size| (i64::from(*size) - i64::from(wanted)).abs())?;
        // Several pictures of one size follow each other.
        let frames: Vec<Frame> = images
            .iter()
            .filter(|image| image.size == size && image.width > 0 && image.height > 0)
            .map(|image| Frame {
                // (The reader calls them red, green, blue, alpha. They are
                // the file's bytes, which begin with the blue.)
                buffer: smithay::backend::renderer::element::memory::MemoryRenderBuffer::from_slice(
                    &image.pixels_rgba,
                    smithay::backend::allocator::Fourcc::Argb8888,
                    (image.width as i32, image.height as i32),
                    factor as i32,
                    smithay::utils::Transform::Normal,
                    None,
                ),
                hotspot: ((image.xhot / factor) as i32, (image.yhot / factor) as i32),
                delay: Duration::from_millis(u64::from(image.delay)),
            })
            .collect();
        (!frames.is_empty()).then_some(ThemedCursor { frames })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pictures_of_a_pointer_follow_each_other() {
        let ms = Duration::from_millis;
        let delays = [ms(60), ms(40)];
        assert_eq!(frame_after(&delays, ms(0)), Some((0, ms(60))));
        assert_eq!(frame_after(&delays, ms(75)), Some((1, ms(25))));
        assert_eq!(frame_after(&delays, ms(1010)), Some((0, ms(50))));
        // One picture, and pictures no time is given for, stay.
        assert_eq!(frame_after(&[ms(60)], ms(75)), None);
        assert_eq!(frame_after(&[ms(0), ms(0)], ms(75)), None);
    }

    #[test]
    fn the_arrow_is_an_outlined_shape_with_its_tip_at_the_top_left() {
        assert!(ARROW.iter().all(|row| row.len() == ARROW_WIDTH as usize));
        let pixels = arrow();
        assert_eq!(pixels.len(), (ARROW_WIDTH * ARROW_HEIGHT * 4) as usize);
        let at = |x: i32, y: i32| {
            let index = ((y * ARROW_WIDTH + x) * 4) as usize;
            (pixels[index], pixels[index + 3])
        };
        assert_eq!(at(0, 0), (0, 255), "the tip is outline");
        assert_eq!(at(2, 5), (255, 255), "white inside");
        assert_eq!(at(11, 0).1, 0, "clear beside the tip");
        // Every white pixel has outline or white on both sides in its row.
        for (y, row) in ARROW.iter().enumerate() {
            let bytes = row.as_bytes();
            for (x, cell) in bytes.iter().enumerate() {
                if *cell == b'.' {
                    assert!(x > 0 && bytes[x - 1] != b' ', "row {y}");
                    assert!(x + 1 < bytes.len() && bytes[x + 1] != b' ', "row {y}");
                }
            }
        }
    }
}
