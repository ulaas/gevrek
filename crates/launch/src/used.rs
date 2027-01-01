//! What was chosen in the launcher, and how often: what is chosen often
//! goes before what answers as well.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// How many are remembered.
const MOST: usize = 500;

#[derive(Default)]
pub struct Used {
    file: Option<PathBuf>,
    /// By name: how often, and when last (in seconds since 1970).
    known: HashMap<String, (u32, i64)>,
}

impl Used {
    pub fn load(file: &Path) -> Self {
        let known = std::fs::read(file).ok();
        Self {
            file: Some(file.to_path_buf()),
            known: known
                .and_then(|text| serde_json::from_slice(&text).ok())
                .unwrap_or_default(),
        }
    }

    pub fn count(&self, name: &str) -> u32 {
        self.known.get(name).map_or(0, |(count, _)| *count)
    }

    /// It was chosen at this time.
    pub fn bump(&mut self, name: &str, now: i64) {
        let one = self.known.entry(name.to_string()).or_default();
        *one = (one.0.saturating_add(1), now);
        while self.known.len() > MOST {
            let oldest = self.known.iter().min_by_key(|(_, (_, at))| *at);
            let Some(oldest) = oldest.map(|(name, _)| name.clone()) else {
                break;
            };
            self.known.remove(&oldest);
        }
        if let Some(file) = &self.file {
            let written = serde_json::to_string(&self.known)
                .map_err(std::io::Error::other)
                .and_then(|text| crate::write_whole(file, &text));
            if let Err(error) = written {
                log::warn!("what is used often cannot be kept: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_chosen_is_known_after_a_restart_and_the_oldest_goes() {
        let file = std::env::temp_dir().join(format!("gevrek-used-{}.json", std::process::id()));
        let mut used = Used::load(&file);
        used.bump("one", 1);
        used.bump("one", 2);
        assert_eq!(Used::load(&file).count("one"), 2);
        std::fs::remove_file(&file).unwrap();
        used.file = None;
        for at in 0..MOST {
            used.bump(&format!("other {at}"), 10 + at as i64);
        }
        assert_eq!(used.count("one"), 0);
        assert_eq!(used.count("other 0"), 1);
    }
}
