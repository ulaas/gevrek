//! The housing of the camera at the top of a laptop's panel (its notch):
//! how large it is, as the kernel tells it.
//!
//! The display driver of Apple's laptops gives a connector the file
//! `cutout_geometry`: the panel's size, the housing's left, top, width and
//! height, its two radii, and how many rows of the panel lie beside it, in
//! the panel's own pixels. A display without such a file has no notch.

use gevrek_engine::outputs::Notch;

/// The notch on the display at `connector` (`eDP-1`) in a mode of `mode`
/// pixels. `None` where there is none, or where the mode leaves its rows
/// out (the picture begins below it then).
pub fn of(connector: &str, mode: (i32, i32)) -> Option<Notch> {
    let ending = format!("-{connector}");
    std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .filter(|entry| {
            // (`card1-eDP-1`)
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_suffix(ending.as_str()))
                .is_some_and(|card| card.starts_with("card") && !card.contains('-'))
        })
        .find_map(|entry| std::fs::read_to_string(entry.path().join("cutout_geometry")).ok())
        .and_then(|text| read(&text, mode))
}

/// What the kernel's line says, in the pixels of a mode.
fn read(text: &str, mode: (i32, i32)) -> Option<Notch> {
    let numbers: Vec<f64> = text
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let &[panel_width, panel_height, left, _, width, _, _, _, rows, ..] = numbers.as_slice() else {
        return None;
    };
    if panel_width < 1.0 || panel_height < 1.0 || width < 1.0 || rows < 1.0 || mode.0 < 1 {
        return None;
    }
    // The mode may be a scaled one: it shows the whole panel when it has
    // the panel's shape, and the part below the notch when it is less high.
    let scale = f64::from(mode.0) / panel_width;
    if (f64::from(mode.1) - panel_height * scale).abs() > rows * scale / 2.0 {
        return None;
    }
    Some(Notch {
        height: (rows * scale).ceil() as i32,
        left: (left * scale).floor() as i32,
        width: (width * scale).ceil() as i32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A MacBook Pro 14" (M4 Pro), as its kernel says it.
    const LINE: &str = "3024 1964 1328 0 368 63 0 20 74\n";

    #[test]
    fn the_notch_is_there_in_the_modes_that_show_its_rows() {
        let whole = Notch {
            height: 74,
            left: 1328,
            width: 368,
        };
        assert_eq!(read(LINE, (3024, 1964)), Some(whole));
        // The mode that begins below it.
        assert_eq!(read(LINE, (3024, 1890)), None);
        // Scaled modes, with its rows and without.
        let large = read(LINE, (5040, 3273)).expect("the whole panel");
        assert_eq!((large.height, large.left, large.width), (124, 2213, 614));
        assert_eq!(read(LINE, (5040, 3152)), None);
    }

    #[test]
    fn what_is_no_such_line_is_no_notch() {
        assert_eq!(read("", (3024, 1964)), None);
        assert_eq!(read("3024 1964 1328", (3024, 1964)), None);
        assert_eq!(read("a b c d e f g h i", (3024, 1964)), None);
        assert_eq!(read("3024 1964 0 0 0 0 0 0 0", (3024, 1964)), None);
        assert_eq!(of("no-such-connector", (3024, 1964)), None);
    }
}
