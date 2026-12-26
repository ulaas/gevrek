//! A set as an XCursor theme: a folder of files that Wayland's and X11's
//! programs, and gevrek's compositor, all read. It is written into the
//! person's own folder of icons, where every one of them looks.

use crate::{picture, CursorSet, Shape, FRAME_MS};
use std::io;
use std::path::{Path, PathBuf};

/// The file that says a theme's folder is gevrek's, and how it was made.
const MARK: &str = "gevrek-cursors";

/// Changed whenever a picture is: themes written before are written anew.
const EDITION: u32 = 1;

/// The sizes every theme has; what is asked for besides is added.
const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 96];

/// The names a shape goes by: the first is its file, the others lead to
/// it. CSS' names, X11's of old, and the few hashes programs still ask by.
fn names(shape: Shape) -> &'static [&'static str] {
    match shape {
        Shape::Arrow => &[
            "default",
            "left_ptr",
            "arrow",
            "top_left_arrow",
            "left_arrow",
        ],
        Shape::Menu => &["context-menu"],
        Shape::Help => &[
            "help",
            "question_arrow",
            "whats_this",
            "left_ptr_help",
            "d9ce0ab605698f320427677b458ad60b",
        ],
        Shape::Hand => &[
            "pointer",
            "hand",
            "hand1",
            "hand2",
            "pointing_hand",
            "e29285e634086352946a0e7090d73106",
        ],
        Shape::Progress => &[
            "progress",
            "left_ptr_watch",
            "half-busy",
            "08e8e1c95fe2fc01f976f1e063a24ccd",
            "3ecb610c1bf2410f44200f48c40d3599",
        ],
        Shape::Wait => &["wait", "watch"],
        Shape::Cell => &["cell", "plus"],
        Shape::Crosshair => &["crosshair", "cross", "tcross", "cross_reverse"],
        Shape::Text => &["text", "xterm", "ibeam"],
        Shape::VerticalText => &["vertical-text"],
        Shape::Alias => &["alias", "link", "dnd-link"],
        Shape::Copy => &["copy", "dnd-copy", "dnd-ask"],
        Shape::NoDrop => &["no-drop", "dnd-none", "circle", "dnd-no-drop"],
        Shape::Move => &[
            "move",
            "all-scroll",
            "all-resize",
            "fleur",
            "size_all",
            "dnd-move",
        ],
        Shape::NotAllowed => &["not-allowed", "crossed_circle", "forbidden"],
        Shape::Grab => &["grab", "openhand"],
        Shape::Grabbing => &["grabbing", "closedhand"],
        Shape::ResizeEw => &[
            "ew-resize",
            "e-resize",
            "w-resize",
            "h_double_arrow",
            "size_hor",
            "left_side",
            "right_side",
        ],
        Shape::ResizeNs => &[
            "ns-resize",
            "n-resize",
            "s-resize",
            "v_double_arrow",
            "size_ver",
            "top_side",
            "bottom_side",
        ],
        Shape::ResizeNesw => &[
            "nesw-resize",
            "ne-resize",
            "sw-resize",
            "fd_double_arrow",
            "size_bdiag",
            "top_right_corner",
            "bottom_left_corner",
        ],
        Shape::ResizeNwse => &[
            "nwse-resize",
            "nw-resize",
            "se-resize",
            "bd_double_arrow",
            "size_fdiag",
            "top_left_corner",
            "bottom_right_corner",
        ],
        Shape::ColResize => &["col-resize", "split_h", "sb_h_double_arrow"],
        Shape::RowResize => &["row-resize", "split_v", "sb_v_double_arrow"],
        Shape::ZoomIn => &["zoom-in"],
        Shape::ZoomOut => &["zoom-out"],
        Shape::Up => &["up-arrow", "center_ptr", "sb_up_arrow"],
    }
}

/// A shape at every size, as one XCursor file.
fn file(set: CursorSet, shape: Shape, sizes: &[u32]) -> Option<Vec<u8>> {
    const IMAGE: u32 = 0xfffd_0002;
    let mut images = Vec::new();
    for size in sizes {
        for frame in 0..shape.frames() {
            images.push((*size, picture(set, shape, *size, frame)?));
        }
    }
    let mut bytes = Vec::new();
    let mut put = |numbers: &[u32]| {
        for number in numbers {
            bytes.extend_from_slice(&number.to_le_bytes());
        }
    };
    put(&[
        u32::from_le_bytes(*b"Xcur"),
        16,
        0x0001_0000,
        images.len() as u32,
    ]);
    let mut at = 16 + 12 * images.len() as u32;
    for (size, image) in &images {
        put(&[IMAGE, *size, at]);
        at += 36 + image.side * image.side * 4;
    }
    let delay = if shape.frames() > 1 { FRAME_MS } else { 0 };
    for (size, image) in &images {
        put(&[
            36,
            IMAGE,
            *size,
            1,
            image.side,
            image.side,
            image.hot.0,
            image.hot.1,
            delay,
        ]);
        for [red, green, blue, alpha] in image.pixels.as_chunks::<4>().0 {
            put(&[u32::from_be_bytes([*alpha, *red, *green, *blue])]);
        }
    }
    Some(bytes)
}

/// Where a theme's folder is, and whether it was written.
#[derive(Debug, PartialEq, Eq)]
pub struct Installed {
    pub folder: PathBuf,
    pub written: bool,
}

/// Have the set's theme in this folder of icons, with these sizes among
/// its own (in the display's pixels). One that is there as it should be is
/// left; one of gevrek's that is not is written anew, and is whole at
/// every moment somebody could read it. A folder of that name that is not
/// gevrek's is left alone.
pub fn install(icons: &Path, set: CursorSet, wanted: &[u32]) -> io::Result<Installed> {
    let name = set
        .theme_name()
        .ok_or_else(|| io::Error::other("the system's own pointer has no theme of gevrek's"))?;
    let mut sizes = SIZES.to_vec();
    sizes.extend(wanted.iter().map(|size| (*size).clamp(8, 384)));
    sizes.sort_unstable();
    sizes.dedup();
    let list: Vec<String> = sizes.iter().map(u32::to_string).collect();
    let mark = format!("edition {EDITION}\nsizes {}\n", list.join(" "));

    let folder = icons.join(name);
    let there = std::fs::symlink_metadata(&folder).is_ok();
    if there {
        match std::fs::read_to_string(folder.join(MARK)) {
            Ok(found) if found == mark => {
                return Ok(Installed {
                    folder,
                    written: false,
                })
            }
            Ok(_) => {}
            // Somebody else's: used as it is.
            Err(_) => {
                return Ok(Installed {
                    folder,
                    written: false,
                })
            }
        }
    }
    std::fs::create_dir_all(icons)?;
    let part = |what: &str| icons.join(format!(".{name}.{what}-{}", std::process::id()));
    let (new, old) = (part("new"), part("old"));
    let _ = std::fs::remove_dir_all(&new);
    let made = write(&new, set, &sizes, &mark).and_then(|()| {
        if there {
            std::fs::rename(&folder, &old)?;
        }
        std::fs::rename(&new, &folder).inspect_err(|_| {
            if there {
                let _ = std::fs::rename(&old, &folder);
            }
        })
    });
    let _ = std::fs::remove_dir_all(&old);
    if let Err(error) = made {
        let _ = std::fs::remove_dir_all(&new);
        return Err(error);
    }
    Ok(Installed {
        folder,
        written: true,
    })
}

fn write(folder: &Path, set: CursorSet, sizes: &[u32], mark: &str) -> io::Result<()> {
    let cursors = folder.join("cursors");
    std::fs::create_dir_all(&cursors)?;
    for shape in Shape::ALL {
        let bytes = file(set, shape, sizes)
            .ok_or_else(|| io::Error::other(format!("{shape:?} could not be drawn")))?;
        let names = names(shape);
        std::fs::write(cursors.join(names[0]), &bytes)?;
        for other in &names[1..] {
            #[cfg(unix)]
            std::os::unix::fs::symlink(names[0], cursors.join(other))?;
            #[cfg(not(unix))]
            std::fs::write(cursors.join(other), &bytes)?;
        }
    }
    std::fs::write(
        folder.join("index.theme"),
        format!(
            "[Icon Theme]\nName=gevrek {}\nComment=The pointer of gevrek\n",
            set.title()
        ),
    )?;
    std::fs::write(folder.join(MARK), mark)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn scratch(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("gevrek-cursors-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn no_name_is_given_twice() {
        let mut all: Vec<&str> = Shape::ALL.into_iter().flat_map(names).copied().collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_files_are_read_as_they_were_written() {
        let bytes = file(CursorSet::Ember, Shape::Wait, &[24, 40]).expect("a file");
        let images = xcursor::parser::parse_xcursor(&bytes).expect("an XCursor file");
        assert_eq!(images.len(), 2 * Shape::Wait.frames());
        let (image, own) = (
            &images[0],
            picture(CursorSet::Ember, Shape::Wait, 24, 0).expect("a picture"),
        );
        assert_eq!((image.size, image.width, image.delay), (24, 32, FRAME_MS));
        assert_eq!((image.xhot, image.yhot), own.hot);
        // (Whatever the reader calls them, the bytes are the file's: blue,
        // green, red, alpha.)
        let turned: Vec<u8> = own
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[red, green, blue, alpha]| [*blue, *green, *red, *alpha])
            .collect();
        assert!(image.pixels_rgba == turned);
        assert_eq!(images.last().map(|image| image.size), Some(40));
    }

    #[cfg(unix)]
    #[test]
    fn a_theme_is_written_once_and_anew_when_it_is_another() {
        let icons = scratch("install");
        let install = |wanted: &[u32]| install(&icons, CursorSet::Pixel, wanted).expect("a theme");
        let first = install(&[]);
        assert!(first.written);
        let hand = first.folder.join("cursors/hand2");
        assert_eq!(
            std::fs::read(&hand).expect("the hand by its old name"),
            std::fs::read(first.folder.join("cursors/pointer")).expect("the hand"),
        );
        assert!(!install(&[24]).written, "24 is there anyway");
        assert!(install(&[40]).written);
        assert!(!install(&[40]).written);
        // Nothing is left beside it.
        let left: Vec<_> = std::fs::read_dir(&icons)
            .expect("icons")
            .flatten()
            .collect();
        assert_eq!(left.len(), 1, "{left:?}");
        // Somebody's own folder of that name is not touched.
        std::fs::remove_file(first.folder.join(MARK)).expect("the mark");
        std::fs::write(first.folder.join("cursors/pointer"), "mine").expect("a file");
        assert!(!install(&[50]).written);
        assert_eq!(
            std::fs::read(first.folder.join("cursors/pointer")).expect("the file"),
            b"mine"
        );
        let _ = std::fs::remove_dir_all(&icons);
    }
}
