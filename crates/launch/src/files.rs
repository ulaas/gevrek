//! Files and folders by their names.
//!
//! The folders are walked once, beside everything else, and what is found
//! is kept as names: a search looks at these and at no disk.

use gevrek_letters::plain;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How many are remembered, and how deep it is looked.
const MOST: usize = 200_000;
const DEEPEST: usize = 12;

/// Folders that hold what programs made for themselves.
const LEFT_OUT: &[&str] = &[
    "node_modules",
    "target",
    "__pycache__",
    "venv",
    "vendor",
    "dist",
    "build",
    "AppData",
    "Library",
    "$RECYCLE.BIN",
    "System Volume Information",
    "Application Data",
    "Local Settings",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub folder: bool,
    /// Its name in small letters.
    name: String,
}

impl Place {
    /// The file or folder of this path.
    pub fn of(path: PathBuf) -> Self {
        Self {
            folder: path.is_dir(),
            name: path
                .file_name()
                .map(|name| plain(&name.to_string_lossy()))
                .unwrap_or_default(),
            path,
        }
    }
}

/// What is walked and what is left out of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Where {
    pub folders: Vec<PathBuf>,
    /// Names and patterns (`*.tmp`, `secret`, `work/*/old`).
    pub ignored: Vec<String>,
}

/// Whether a text fits a pattern in which `*` is any letters and `?` one.
pub fn fits(pattern: &str, text: &str) -> bool {
    let (pattern, text): (Vec<char>, Vec<char>) =
        (pattern.chars().collect(), text.chars().collect());
    let (mut p, mut t) = (0, 0);
    // Where the last star was, and how far it reached.
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if pattern.get(p) == Some(&'*') {
            star = Some((p, t));
            p += 1;
        } else if pattern
            .get(p)
            .is_some_and(|letter| *letter == '?' || *letter == text[t])
        {
            p += 1;
            t += 1;
        } else if let Some((at, reached)) = star {
            star = Some((at, reached + 1));
            p = at + 1;
            t = reached + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|letter| *letter == '*')
}

/// Whether a path is one of those to be left out. A pattern with a stroke
/// in it is held against the end of the path, one without against its name.
fn is_ignored(path: &Path, name: &str, ignored: &[String]) -> bool {
    ignored.iter().any(|pattern| {
        let pattern = pattern.trim().replace('\\', "/").to_lowercase();
        let pattern = pattern.trim_end_matches('/');
        if pattern.is_empty() {
            return false;
        }
        if !pattern.contains('/') {
            return fits(pattern, name);
        }
        let path = path.to_string_lossy().replace('\\', "/").to_lowercase();
        fits(pattern, &path) || fits(&format!("*/{}", pattern.trim_start_matches('/')), &path)
    })
}

/// Walk the folders, the nearest things first. `stop` ends it early.
pub fn walk(places: &Where, stop: &AtomicBool) -> Vec<Place> {
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut waiting: std::collections::VecDeque<(PathBuf, usize)> = places
        .folders
        .iter()
        .map(|folder| (folder.clone(), 0))
        .collect();
    while let Some((folder, depth)) = waiting.pop_front() {
        if stop.load(Ordering::Relaxed) || found.len() >= MOST {
            break;
        }
        if !seen.insert(folder.clone()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let shown = entry.file_name().to_string_lossy().into_owned();
            let name = plain(&shown);
            // (A link is listed and not followed: it may lead back here.)
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name.starts_with('.') || is_ignored(&path, &name, &places.ignored) {
                continue;
            }
            // (A bundle of macOS is a program, not a folder.)
            let folder = kind.is_dir() && !name.ends_with(".app");
            if kind.is_dir() && LEFT_OUT.iter().any(|left| left.to_lowercase() == name) {
                continue;
            }
            if folder && depth + 1 < DEEPEST {
                waiting.push_back((path.clone(), depth + 1));
            }
            found.push(Place { path, folder, name });
            if found.len() >= MOST {
                break;
            }
        }
    }
    found
}

/// Those whose names answer to what is typed, the best first. The last
/// word may be an ending (`report .pdf`), and any word may be of the
/// folder it is in, as long as one is of its name.
pub fn find<'a>(places: &'a [Place], typed: &str, most: usize) -> Vec<&'a Place> {
    let typed = plain(typed.trim());
    let words: Vec<&str> = typed.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u32, usize, &Place)> = places
        .iter()
        .filter_map(|place| {
            let mut score = if place.name == typed {
                1000
            } else if place.name.starts_with(&typed) {
                800
            } else {
                0
            };
            let mut missing = Vec::new();
            for word in &words {
                match place.name.find(word) {
                    Some(0) => score += 100,
                    Some(at) if !place.name.as_bytes()[at - 1].is_ascii_alphanumeric() => {
                        score += 80
                    }
                    Some(_) => score += 40,
                    None => missing.push(word),
                }
            }
            if missing.len() == words.len() {
                return None;
            }
            if !missing.is_empty() {
                let folder = plain(&place.path.parent()?.to_string_lossy());
                if !missing.iter().all(|word| folder.contains(**word)) {
                    return None;
                }
            }
            Some((score, place.path.as_os_str().len(), place))
        })
        .collect();
    // The shorter path first, among equals.
    found.sort_by(|one, other| other.0.cmp(&one.0).then(one.1.cmp(&other.1)));
    found
        .into_iter()
        .take(most)
        .map(|(.., place)| place)
        .collect()
}

/// Of those, the ones that are named so: every word typed begins a word of
/// the name.
pub fn find_named<'a>(places: &'a [Place], typed: &str, most: usize) -> Vec<&'a Place> {
    let words = plain(typed);
    let mut found = find(places, typed, usize::MAX);
    found.retain(|place| {
        words.split_whitespace().all(|word| {
            let mut parts = place.name.split(|c: char| !c.is_alphanumeric());
            parts.any(|part| part.starts_with(word))
        })
    });
    found.truncate(most);
    found
}

/// What stands in a folder that is being typed (`~/doc`, `C:\Us`), folders
/// first.
pub fn beside(typed: &str, home: &Path, most: usize) -> Vec<Place> {
    let typed = typed.trim();
    let whole = match typed.strip_prefix('~') {
        Some(rest) => {
            home.join(rest.trim_start_matches(['/', '\\']))
                .to_string_lossy()
                .into_owned()
                + if rest.is_empty() || rest.len() == 1 {
                    std::path::MAIN_SEPARATOR_STR
                } else {
                    ""
                }
        }
        None => typed.to_string(),
    };
    let is_stroke = |letter: char| letter == '/' || cfg!(windows) && letter == '\\';
    let Some(at) = whole.rfind(is_stroke) else {
        return Vec::new();
    };
    let (folder, begun) = whole.split_at(at + 1);
    if !Path::new(folder).is_absolute() {
        return Vec::new();
    }
    let begun = plain(begun);
    let mut found: Vec<Place> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = plain(&entry.file_name().to_string_lossy());
            let hidden = name.starts_with('.') && !begun.starts_with('.');
            (name.starts_with(&begun) && !hidden).then(|| Place {
                folder: entry.path().is_dir(),
                path: entry.path(),
                name,
            })
        })
        .collect();
    found.sort_by(|one, other| {
        other
            .folder
            .cmp(&one.folder)
            .then(one.name.cmp(&other.name))
    });
    found.truncate(most);
    found
}

/// The pictures of some folders, the newest first.
pub fn pictures(folders: &[PathBuf], endings: &[&str]) -> Vec<Place> {
    let mut found = Vec::new();
    for entry in folders
        .iter()
        .flat_map(std::fs::read_dir)
        .flatten()
        .flatten()
    {
        let path = entry.path();
        let ending = path.extension().unwrap_or_default().to_string_lossy();
        if !endings.contains(&ending.to_ascii_lowercase().as_str()) {
            continue;
        }
        if let Ok(at) = entry.metadata().and_then(|data| data.modified()) {
            found.push((at, path));
        }
    }
    found.sort_by(|one, other| other.cmp(one));
    found.dedup();
    found.into_iter().map(|(_, path)| Place::of(path)).collect()
}

/// The file that was downloaded last, once it is whole.
pub fn latest_download(folder: &Path) -> Option<PathBuf> {
    const UNFINISHED: &[&str] = &[
        "part",
        "crdownload",
        "download",
        "partial",
        "tmp",
        "opdownload",
    ];
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let ending = path
                .extension()
                .map(|end| end.to_string_lossy().to_lowercase());
            let unfinished = ending.is_some_and(|end| UNFINISHED.contains(&end.as_str()));
            let facts = entry.metadata().ok()?;
            (facts.is_file() && !unfinished && !name.starts_with('.') && name != "desktop.ini")
                .then_some((facts.modified().ok()?, path))
        })
        .max()
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_named_so_are_told_from_those_with_the_letters_somewhere() {
        let place = |name: &str| Place {
            path: PathBuf::from("/home/ada").join(name),
            folder: false,
            name: name.to_string(),
        };
        let places = [place("af72e5f-topics.txt"), place("oven 72 f to c.txt")];
        let names = |found: Vec<&Place>| {
            let names = found.iter().map(|place| place.name.clone());
            names.collect::<Vec<_>>()
        };
        assert_eq!(find(&places, "72 f to c", 3).len(), 2);
        let named = names(find_named(&places, "72 F to c", 3));
        assert_eq!(named, ["oven 72 f to c.txt"]);
    }

    #[test]
    fn the_newest_picture_is_first_and_what_is_none_is_left() {
        let folder = std::env::temp_dir().join(format!("gevrek-shots-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (name, age) in [("old.PNG", 50), ("new.png", 5), ("words.txt", 1)] {
            let file = std::fs::File::create(folder.join(name)).unwrap();
            let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            file.set_modified(at).unwrap();
        }
        // (A folder that is named twice, and one that is not there.)
        let folders = [folder.clone(), folder.clone(), folder.join("none")];
        let found = pictures(&folders, &["png"]);
        let names: Vec<_> = found
            .iter()
            .filter_map(|one| one.path.file_name())
            .collect();
        assert_eq!(names, ["new.png", "old.PNG"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn folder(name: &str, files: &[&str]) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("gevrek-launch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for file in files {
            let path = folder.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        folder
    }

    fn names(places: &[&Place]) -> Vec<String> {
        places
            .iter()
            .map(|place| {
                place
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn a_pattern_fits_as_in_a_shell() {
        assert!(fits("*.tmp", "a.tmp"));
        assert!(fits("a?c*", "abcdef"));
        assert!(fits("*a*b", "xxaxxab"));
        assert!(!fits("*.tmp", "a.tmp.txt"));
        assert!(!fits("a", ""));
        assert!(fits("*", ""));
        // (Many stars take no longer.)
        assert!(!fits(&"*a".repeat(30), &"a".repeat(29)));
    }

    #[test]
    fn files_are_found_by_name_and_by_their_folder() {
        let root = folder(
            "walk",
            &[
                "taxes/2026/report.pdf",
                "report.txt",
                "old/my-report.pdf",
                "node_modules/report.js",
                ".hidden/report.md",
                "secret/report.key",
                "notes.tmp",
            ],
        );
        let places = walk(
            &Where {
                folders: vec![root.clone(), root.clone()],
                ignored: vec!["secret".into(), "*.tmp".into()],
            },
            &AtomicBool::new(false),
        );
        assert_eq!(
            names(&find(&places, "report", 9)),
            ["report.txt", "report.pdf", "my-report.pdf"]
        );
        assert_eq!(names(&find(&places, "report taxes", 9)), ["report.pdf"]);
        assert_eq!(names(&find(&places, "report .pdf", 1)), ["report.pdf"]);
        assert!(find(&places, "taxes nothing", 9).is_empty());
        assert!(find(&places, "notes", 9).is_empty());
        assert!(walk(
            &Where {
                folders: vec![root.clone()],
                ignored: vec![]
            },
            &AtomicBool::new(true)
        )
        .is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_path_that_is_begun_lists_what_goes_on() {
        let root = folder(
            "beside",
            &["Documents/a.txt", "Downloads/b.txt", "draft.txt"],
        );
        let typed = format!("{}{}d", root.display(), std::path::MAIN_SEPARATOR);
        let found = beside(&typed, Path::new("/"), 9);
        let found: Vec<&Place> = found.iter().collect();
        assert_eq!(names(&found), ["Documents", "Downloads", "draft.txt"]);
        assert_eq!(beside("~/do", &root, 9).len(), 2);
        assert_eq!(beside("~", &root, 9).len(), 3);
        assert!(beside("relative/do", &root, 9).is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_latest_download_is_one_that_is_whole() {
        let root = folder("latest", &["old.zip", "new.zip", "newer.zip.part"]);
        let at = |name: &str, second| {
            let file = std::fs::File::options()
                .write(true)
                .open(root.join(name))
                .unwrap();
            file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(second))
                .unwrap();
        };
        at("old.zip", 100);
        at("new.zip", 200);
        at("newer.zip.part", 300);
        assert_eq!(latest_download(&root), Some(root.join("new.zip")));
        let _ = std::fs::remove_dir_all(root);
    }
}
