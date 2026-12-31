//! Where the windows stood: kept under a name, and put there again.

use crate::frames::Frame;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// A window as it stood.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stood {
    /// Its program, as the window manager knows it.
    pub class: String,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub type Layouts = BTreeMap<String, Vec<Stood>>;

pub fn load(file: &Path) -> std::io::Result<Layouts> {
    match std::fs::read(file) {
        Ok(text) => serde_json::from_slice(&text).map_err(std::io::Error::other),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Layouts::new()),
        Err(error) => Err(error),
    }
}

/// Keep one under a name, or (nothing given) know it no longer.
pub fn keep(file: &Path, name: &str, windows: Option<Vec<Stood>>) -> std::io::Result<()> {
    let mut all = load(file)?;
    match windows {
        Some(windows) => all.insert(name.to_string(), windows),
        None => all.remove(name),
    };
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&new, serde_json::to_vec_pretty(&all)?)?;
    std::fs::rename(&new, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// Which window goes where: each place takes a window of its program, the
/// one of the same title before another, and no window is taken twice.
pub fn matched(stood: &[Stood], open: &[(u64, String, String)]) -> Vec<(u64, Frame)> {
    let mut free: Vec<&(u64, String, String)> = open.iter().collect();
    let mut found: Vec<(usize, u64, Frame)> = Vec::new();
    for same_title in [true, false] {
        for (at, place) in stood.iter().enumerate() {
            if found.iter().any(|(known, ..)| *known == at) {
                continue;
            }
            let window = free.iter().position(|(_, class, title)| {
                *class == place.class && (!same_title || *title == place.title)
            });
            if let Some(window) = window {
                let (id, ..) = free.remove(window);
                let frame = Frame {
                    x: place.x,
                    y: place.y,
                    width: place.width,
                    height: place.height,
                };
                found.push((at, *id, frame));
            }
        }
    }
    found.sort_by_key(|(at, ..)| *at);
    found
        .into_iter()
        .map(|(_, id, frame)| (id, frame))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stood(class: &str, title: &str, x: i32) -> Stood {
        Stood {
            class: class.to_string(),
            title: title.to_string(),
            x,
            y: 0,
            width: 10,
            height: 10,
        }
    }

    #[test]
    fn a_window_goes_where_one_of_its_program_stood() {
        let places = [
            stood("term", "one", 0),
            stood("term", "two", 50),
            stood("gone", "", 90),
        ];
        let open = [
            (7, "term".to_string(), "two".to_string()),
            (8, "term".to_string(), "other".to_string()),
            (9, "mail".to_string(), "inbox".to_string()),
        ];
        let found: Vec<_> = matched(&places, &open)
            .into_iter()
            .map(|(id, frame)| (id, frame.x))
            .collect();
        assert_eq!(found, [(8, 0), (7, 50)]);
    }

    #[test]
    fn a_layout_is_kept_and_forgotten() {
        let folder = std::env::temp_dir().join(format!("gevrek-layouts-{}", std::process::id()));
        let file = folder.join("layouts.json");
        keep(&file, "work", Some(vec![stood("a", "b", 1)])).unwrap();
        assert_eq!(load(&file).unwrap()["work"][0].x, 1);
        keep(&file, "work", None).unwrap();
        assert!(load(&file).unwrap().is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
