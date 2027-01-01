//! What is new, out of `CHANGELOG.md`: written once, and shown by the studio
//! and the launcher.

use std::sync::LazyLock;

/// What came with one version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// As it is headed: `0.8.7 (2026-12-30)`, or `Not released yet`.
    pub title: String,
    pub news: Vec<News>,
}

/// One thing that is new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    /// What it is, in a few words.
    pub title: String,
    pub text: String,
}

static ALL: LazyLock<Vec<Release>> = LazyLock::new(|| read(include_str!("../../../CHANGELOG.md")));

/// Every version, the newest first.
pub fn all() -> &'static [Release] {
    &ALL
}

fn read(text: &str) -> Vec<Release> {
    let mut all: Vec<Release> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(title) = line.strip_prefix("## ") {
            all.push(Release {
                title: title.trim().to_string(),
                news: Vec::new(),
            });
            continue;
        }
        let Some(release) = all.last_mut() else {
            continue;
        };
        if let Some(item) = line.strip_prefix("- ") {
            release.news.push(News {
                title: String::new(),
                text: item.to_string(),
            });
        } else if let (Some(more), Some(last)) = (line.strip_prefix("  "), release.news.last_mut())
        {
            last.text.push(' ');
            last.text.push_str(more.trim());
        }
    }
    for news in all.iter_mut().flat_map(|release| &mut release.news) {
        let mut whole = String::new();
        // (What is typed stands in quotes, where no mark says so.)
        for (at, part) in std::mem::take(&mut news.text).split('`').enumerate() {
            if at > 0 {
                whole.push(if at % 2 == 1 { '\u{201c}' } else { '\u{201d}' });
            }
            whole.push_str(part);
        }
        (news.title, news.text) = match whole.strip_prefix("**").and_then(|rest| {
            let (title, rest) = rest.split_once("**")?;
            let title = title.trim_end_matches('.');
            Some((title.to_string(), rest.trim().to_string()))
        }) {
            Some(parts) => parts,
            None => (whole, String::new()),
        };
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read_and_begins_with_this_version() {
        let all = all();
        let newest = &all[0].title;
        let version = env!("CARGO_PKG_VERSION");
        let of_this = |release: &Release| release.title.starts_with(&format!("{version} ("));
        assert!(
            of_this(&all[0]) || newest == "Not released yet" && of_this(&all[1]),
            "CHANGELOG.md says nothing of {version}"
        );
        for release in all {
            assert!(!release.news.is_empty(), "{}", release.title);
            for news in &release.news {
                assert!(!news.title.is_empty(), "{news:?}");
                // (A title is one by itself, and its text whole sentences.)
                assert!(!news.title.ends_with(','), "{news:?}");
                let begins = news.text.chars().next();
                let sentence = |letter: char| letter.is_uppercase() || letter == '\u{201c}';
                assert!(begins.is_none_or(sentence), "{news:?}");
                assert!(!format!("{news:?}").contains("**"), "{news:?}");
            }
        }
    }

    #[test]
    fn a_line_goes_on_in_the_next() {
        let all = read("# x\n\n## 1 (now)\n\n- **One.** Of `two`\n  lines.\n- Plain\n");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].news[0].title, "One");
        assert_eq!(all[0].news[0].text, "Of \u{201c}two\u{201d} lines.");
        assert_eq!(all[0].news[1].title, "Plain");
    }
}
