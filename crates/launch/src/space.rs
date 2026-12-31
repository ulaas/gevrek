//! What takes the room: the folders and files of one folder, the largest
//! first, each with all that is in it.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub path: PathBuf,
    pub folder: bool,
    pub bytes: u64,
    /// There was more than could be counted in the time.
    pub more: bool,
}

/// How long is counted at most, for all of them together.
const LONG: Duration = Duration::from_secs(20);

/// Everything in a folder with its size. Links are not followed: what they
/// lead to takes its room elsewhere.
pub fn of(folder: &Path) -> std::io::Result<Vec<Taken>> {
    let until = Instant::now() + LONG;
    let mut found: Vec<Taken> = Vec::new();
    for entry in std::fs::read_dir(folder)?.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let (bytes, more) = if kind.is_dir() {
            within(&entry.path(), until)
        } else {
            (entry.metadata().map_or(0, |about| about.len()), false)
        };
        found.push(Taken {
            path: entry.path(),
            folder: kind.is_dir(),
            bytes,
            more,
        });
    }
    found.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    Ok(found)
}

fn within(folder: &Path, until: Instant) -> (u64, bool) {
    let mut bytes = 0;
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(folder) = waiting.pop() {
        if Instant::now() > until {
            return (bytes, true);
        }
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => waiting.push(entry.path()),
                Ok(kind) if kind.is_file() => {
                    bytes += entry.metadata().map_or(0, |about| about.len());
                }
                _ => {}
            }
        }
    }
    (bytes, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_has_the_size_of_all_that_is_in_it() {
        let folder = std::env::temp_dir().join(format!("gevrek-space-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("deep").join("er")).unwrap();
        std::fs::write(folder.join("small"), [0; 10]).unwrap();
        std::fs::write(folder.join("deep").join("a"), [0; 100]).unwrap();
        std::fs::write(folder.join("deep").join("er").join("b"), [0; 50]).unwrap();
        let found = of(&folder).unwrap();
        let sizes: Vec<_> = found.iter().map(|one| (one.bytes, one.folder)).collect();
        assert_eq!(sizes, [(150, true), (10, false)]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
