//! The words in the pictures of the screen, read once and remembered, so
//! that a picture is found by them.
//!
//! They are read on this machine, beside the drawing, when pictures are
//! first looked for by a word; the newest first. What was read is kept in a
//! file only the person can read, beside other things that can be made anew.

use crate::files::Place;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// How many pictures are read and remembered.
const MOST: usize = 1000;
/// The words of one picture that are kept, in letters.
const LONGEST: usize = 20_000;
/// So often what was read is written down while there is more to read.
const WRITTEN: Duration = Duration::from_secs(10);
/// So many in a row that cannot be read, and the reading is given up (the
/// program that does it is not there).
const FAULTS: usize = 3;

/// A picture as it was when it was read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Known {
    /// When it was last written, and how large it is.
    at: (u64, u64),
    words: String,
}

#[derive(Default)]
struct All {
    known: HashMap<PathBuf, Arc<Known>>,
    file: Option<PathBuf>,
    /// Pictures that are still to be read; none reads them at 0.
    left: usize,
    /// Why none can be.
    why: Option<String>,
    /// Counted up with each that was read.
    round: u64,
}

static ALL: LazyLock<Mutex<All>> = LazyLock::new(Default::default);

fn held() -> std::sync::MutexGuard<'static, All> {
    ALL.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn state_of(path: &Path) -> Option<(u64, u64)> {
    let data = std::fs::metadata(path).ok()?;
    let at = data.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((at.as_secs(), data.len()))
}

/// The line of some words with what is looked for in it, for the list. The
/// words typed are plain already; each has to stand somewhere.
fn line_with(words: &str, typed: &str) -> Option<String> {
    let typed = typed.split_whitespace().next()?;
    let line = words
        .lines()
        .find(|line| gevrek_letters::plain(line).contains(typed))?;
    let line = line.trim();
    let short: String = line.chars().take(90).collect();
    Some(if short.len() < line.len() {
        format!("{short}\u{2026}")
    } else {
        short
    })
}

/// How far the reading is: how many are left, and why none can be read.
pub fn progress() -> (usize, Option<String>) {
    let all = held();
    (all.left, all.why.clone())
}

/// A number that is another one when more is known.
pub fn round() -> u64 {
    held().round
}

/// Whether a picture's name or what stands in it has every word; and the
/// line that does, where it is not the name.
pub fn has(path: &Path, typed: &str) -> Option<Option<String>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = gevrek_letters::plain(&name);
    if typed.split_whitespace().all(|word| name.contains(word)) {
        return Some(None);
    }
    let known = held().known.get(path).cloned()?;
    let within = gevrek_letters::plain(&known.words);
    typed
        .split_whitespace()
        .all(|word| name.contains(word) || within.contains(word))
        .then(|| line_with(&known.words, typed))
}

/// Read those that are not known, or are other ones by now. `file`: where
/// what was read is kept; empty: nowhere.
pub fn read(pictures: &[Place], file: &Path, words: fn(&[u8]) -> Result<String, String>) {
    let pictures: Vec<PathBuf> = pictures
        .iter()
        .take(MOST)
        .map(|place| place.path.clone())
        .collect();
    {
        let mut all = held();
        if all.left > 0 || all.why.is_some() {
            return;
        }
        let kept = Some(file.to_path_buf()).filter(|file| !file.as_os_str().is_empty());
        if all.file != kept {
            let was = kept.as_ref().and_then(|file| std::fs::read(file).ok());
            all.known = was
                .and_then(|text| serde_json::from_slice::<HashMap<_, Known>>(&text).ok())
                .unwrap_or_default()
                .into_iter()
                .map(|(path, known)| (path, Arc::new(known)))
                .collect();
            all.file = kept;
            all.round += 1;
        }
        let new = pictures
            .iter()
            .filter(|path| !all.known.contains_key(*path))
            .count();
        // (One that was written again is seen by who reads them; a folder
        // that is as it was is not gone through with each letter typed.)
        if new == 0 {
            return;
        }
        all.left = new;
    }
    std::thread::spawn(move || {
        read_all(&pictures, words);
        held().left = 0;
    });
}

fn read_all(pictures: &[PathBuf], words: fn(&[u8]) -> Result<String, String>) {
    let mut written = Instant::now();
    let mut faults = 0;
    for path in pictures {
        let Some(at) = state_of(path) else { continue };
        let old = held().known.get(path).is_some_and(|known| known.at == at);
        if old {
            continue;
        }
        let said = std::fs::read(path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| words(&bytes));
        let words = match said {
            Ok(said) => {
                faults = 0;
                said.chars().take(LONGEST).collect()
            }
            // (Without words, or one that is no picture: not tried again.)
            Err(why) => {
                faults += 1;
                log::debug!("{}: {why}", path.display());
                if faults == FAULTS && !why.starts_with("There are no words") {
                    held().why = Some(why);
                    break;
                }
                String::new()
            }
        };
        let mut all = held();
        all.known
            .insert(path.clone(), Arc::new(Known { at, words }));
        all.left = all.left.saturating_sub(1).max(1);
        all.round += 1;
        drop(all);
        if written.elapsed() > WRITTEN {
            written = Instant::now();
            write();
        }
    }
    // (Those that are gone are known no longer.)
    held().known.retain(|path, _| path.exists());
    write();
}

fn write() {
    let (known, file) = {
        let all = held();
        (all.known.clone(), all.file.clone())
    };
    let Some(file) = file else { return };
    let plain: HashMap<&PathBuf, &Known> =
        known.iter().map(|(path, known)| (path, &**known)).collect();
    let written = serde_json::to_string(&plain)
        .map_err(std::io::Error::other)
        .and_then(|text| crate::write_private(&file, &text));
    if let Err(error) = written {
        log::warn!("the words of the pictures cannot be kept: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_found_by_the_words_in_it() {
        let folder =
            std::env::temp_dir().join(format!("gevrek-words-in-shots-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("known.json");
        let put = |name: &str, text: &str| {
            let path = folder.join(name);
            std::fs::write(&path, text).unwrap();
            Place::of(path)
        };
        let places = [
            put("one.png", "Invoice 17\nDue on Friday"),
            put("two.png", ""),
            put("three.png", "Caf\u{e9} menu"),
        ];
        fn words(picture: &[u8]) -> Result<String, String> {
            let said = String::from_utf8_lossy(picture).into_owned();
            if said.is_empty() {
                return Err("There are no words in it".to_string());
            }
            Ok(said)
        }
        let done = || {
            let until = Instant::now() + Duration::from_secs(20);
            while progress().0 > 0 {
                assert!(Instant::now() < until, "they are not read");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        read(&places, &file, words);
        done();
        let path = |at: usize| places[at].path.as_path();
        assert_eq!(has(path(0), "one"), Some(None));
        assert_eq!(has(path(0), "friday"), Some(Some("Due on Friday".into())));
        assert!(has(path(0), "one 17 due").is_some());
        assert_eq!(has(path(0), "friday lunch"), None);
        assert_eq!(has(path(1), "friday"), None);
        assert_eq!(has(path(2), "cafe"), Some(Some("Caf\u{e9} menu".into())));
        // They are known after a restart, and none is read again.
        *held() = All::default();
        fn never(_: &[u8]) -> Result<String, String> {
            Err("read again".to_string())
        }
        read(&places, &file, never);
        done();
        assert!(has(path(0), "friday").is_some());
        assert_eq!(progress(), (0, None));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
