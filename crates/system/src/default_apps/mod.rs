//! Which program opens which kind of thing: the defaults, read and chosen.
//!
//! A kind is named as its system names it, here called its key:
//!
//! | System  | A kind of file                 | A kind of address          |
//! |---------|--------------------------------|----------------------------|
//! | Linux   | its MIME type (`image/png`)    | `x-scheme-handler/https`   |
//! | Windows | its ending (`.png`)            | its protocol (`https`)     |
//! | macOS   | its uniform type (`public.png`)| its scheme (`https`)       |
//!
//! The face is the same on each: [`Table::load`] reads what is known
//! (best on a thread of its own: it reads many files, or the registry),
//! [`Table::kinds`] is every kind there is a choice for,
//! [`Table::default_for`] and [`Table::candidates`] what opens a kind now
//! and what could, and [`choose`] makes a program the default for kinds.
//!
//! How a choice is made differs, and [`HOW`] says how:
//!
//! - **Linux**: written into the person's `mimeapps.list`
//!   (`$XDG_CONFIG_HOME`), which every program that follows the MIME
//!   Applications specification reads (`xdg-open`, GLib and so the
//!   portals, KDE). A choice can be taken back ([`reset`]).
//! - **Windows**: no program may set another's default since Windows 8:
//!   the choice is kept with a hash only Windows itself makes. This is
//!   the blocker that is named: gevrek opens Windows' own chooser for
//!   the kind (an ending), or the default apps of the Settings (an
//!   address, or a kind with many keys), and the person chooses there.
//! - **macOS**: LaunchServices sets it. macOS asks the person to confirm
//!   a new web browser itself. macOS keeps no list of every type that
//!   could be read, so its kinds are the common ones and those typed.

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(all(unix, not(target_os = "macos")))]
pub use linux::{choose, opened_with, programs_for, reset, OpenedWith, Table};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{choose, reset, Table};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{choose, reset, Table};

/// A program that can open things.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handler {
    /// What the system knows it by: its desktop entry
    /// (`google-chrome.desktop`), its program's file (Windows) or its
    /// bundle (`com.google.Chrome`).
    pub id: String,
    /// What it is called.
    pub name: String,
}

/// A kind of thing a program can be chosen for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kind {
    pub key: String,
    /// What the system calls it ("PNG image"); empty where it says
    /// nothing.
    pub description: String,
    /// The names of files of the kind (`*.png`), where the system says.
    pub endings: Vec<String>,
}

impl Kind {
    /// Whether what was typed finds the kind: in its key, what it is
    /// called or an ending.
    pub fn found_by(&self, typed: &str) -> bool {
        let typed = typed.trim().to_lowercase();
        typed.is_empty()
            || self.key.to_lowercase().contains(&typed)
            || self.description.to_lowercase().contains(&typed)
            || self
                .endings
                .iter()
                .any(|ending| ending.to_lowercase().contains(&typed))
    }
}

/// How a default is chosen on this system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// gevrek sets the program that was picked.
    Direct,
    /// The system lets only the person choose, in its own chooser, which
    /// gevrek opens.
    SystemChooser,
}

/// What [`choose`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chosen {
    /// The program is the default now.
    Set,
    /// The system's chooser was opened: what the person picks there
    /// decides.
    Asked,
}

#[cfg(windows)]
pub const HOW: How = How::SystemChooser;
#[cfg(not(windows))]
pub const HOW: How = How::Direct;

/// Whether a choice of the person's can be taken back, so that the
/// system's default holds again.
pub const CAN_RESET: bool = cfg!(all(unix, not(target_os = "macos")));

/// A kind most people choose a program for, with the keys it is made of.
#[derive(Debug, Clone, Copy)]
pub struct Role {
    pub title: &'static str,
    pub help: &'static str,
    pub keys: &'static [&'static str],
}

const fn role(title: &'static str, help: &'static str, keys: &'static [&'static str]) -> Role {
    Role { title, help, keys }
}

/// The kinds most people choose a program for, on this system.
pub fn roles() -> &'static [Role] {
    #[cfg(all(unix, not(target_os = "macos")))]
    const ROLES: &[Role] = &[
        role(
            "Web browser",
            "Opens web addresses and web pages.",
            &[
                "x-scheme-handler/http",
                "x-scheme-handler/https",
                "text/html",
                "application/xhtml+xml",
            ],
        ),
        role(
            "Mail",
            "Opens mailto: addresses.",
            &["x-scheme-handler/mailto"],
        ),
        role(
            "Calendar",
            "Opens calendar files (.ics).",
            &["text/calendar"],
        ),
        role("Files and folders", "Opens folders.", &["inode/directory"]),
        role("Text", "Opens plain text files.", &["text/plain"]),
        role("PDF documents", "Opens PDF files.", &["application/pdf"]),
        role(
            "Pictures",
            "Opens PNG, JPEG, GIF, WebP and AVIF pictures.",
            &[
                "image/png",
                "image/jpeg",
                "image/gif",
                "image/webp",
                "image/avif",
            ],
        ),
        role(
            "Music",
            "Opens MP3, FLAC, Ogg, Opus and WAV sound.",
            &[
                "audio/mpeg",
                "audio/flac",
                "audio/x-vorbis+ogg",
                "audio/x-opus+ogg",
                "audio/x-wav",
            ],
        ),
        role(
            "Video",
            "Opens MP4, Matroska and WebM videos.",
            &["video/mp4", "video/x-matroska", "video/webm"],
        ),
        role(
            "Archives",
            "Opens Zip, tar and 7-Zip archives.",
            &[
                "application/zip",
                "application/x-compressed-tar",
                "application/x-xz-compressed-tar",
                "application/x-7z-compressed",
            ],
        ),
    ];
    #[cfg(windows)]
    const ROLES: &[Role] = &[
        role(
            "Web browser",
            "Opens web addresses and web pages.",
            &["https", "http", ".html", ".htm"],
        ),
        role("Mail", "Opens mailto: addresses.", &["mailto"]),
        role("Calendar", "Opens calendar files (.ics).", &[".ics"]),
        role("Text", "Opens plain text files.", &[".txt"]),
        role("PDF documents", "Opens PDF files.", &[".pdf"]),
        role(
            "Pictures",
            "Opens PNG, JPEG, GIF, WebP and AVIF pictures.",
            &[".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif"],
        ),
        role(
            "Music",
            "Opens MP3, FLAC, Ogg, Opus and WAV sound.",
            &[".mp3", ".flac", ".ogg", ".opus", ".wav"],
        ),
        role(
            "Video",
            "Opens MP4, Matroska and WebM videos.",
            &[".mp4", ".mkv", ".webm"],
        ),
        role(
            "Archives",
            "Opens Zip and 7-Zip archives.",
            &[".zip", ".7z"],
        ),
    ];
    #[cfg(target_os = "macos")]
    const ROLES: &[Role] = &[
        role(
            "Web browser",
            "Opens web addresses and web pages.",
            &["https", "http", "public.html"],
        ),
        role("Mail", "Opens mailto: addresses.", &["mailto"]),
        role(
            "Calendar",
            "Opens calendar files (.ics).",
            &["com.apple.ical.ics"],
        ),
        role("Files and folders", "Opens folders.", &["public.folder"]),
        role("Text", "Opens plain text files.", &["public.plain-text"]),
        role("PDF documents", "Opens PDF files.", &["com.adobe.pdf"]),
        role(
            "Pictures",
            "Opens PNG, JPEG, GIF and WebP pictures.",
            &[
                "public.png",
                "public.jpeg",
                "com.compuserve.gif",
                "org.webmproject.webp",
            ],
        ),
        role(
            "Music",
            "Opens MP3, FLAC and WAV sound.",
            &[
                "public.mp3",
                "org.xiph.flac",
                "com.microsoft.waveform-audio",
            ],
        ),
        role(
            "Video",
            "Opens MP4, QuickTime and Matroska videos.",
            &[
                "public.mpeg-4",
                "com.apple.quicktime-movie",
                "org.matroska.mkv",
            ],
        ),
        role("Archives", "Opens Zip archives.", &["public.zip-archive"]),
    ];
    ROLES
}

/// The programs that can open every one of these kinds, in the order
/// the first kind lists them; then those that open only some of them.
/// (A browser that opens addresses and not pages is still offered for
/// the role, after the ones that open both.)
pub fn candidates_of_all(table: &Table, keys: &[String]) -> Vec<Handler> {
    let lists: Vec<Vec<Handler>> = keys.iter().map(|key| table.candidates(key)).collect();
    let mut all: Vec<Handler> = Vec::new();
    for list in &lists {
        for handler in list {
            if !all.iter().any(|known| known.id == handler.id) {
                all.push(handler.clone());
            }
        }
    }
    let opens_every = |handler: &Handler| {
        lists
            .iter()
            .all(|list| list.iter().any(|known| known.id == handler.id))
    };
    let (mut every, some): (Vec<Handler>, Vec<Handler>) =
        all.into_iter().partition(|handler| opens_every(handler));
    every.extend(some);
    every
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_found_by_its_key_its_name_and_its_endings() {
        let kind = Kind {
            key: "image/png".into(),
            description: "PNG image".into(),
            endings: vec!["*.png".into()],
        };
        assert!(kind.found_by(""));
        assert!(kind.found_by("PNG"));
        assert!(kind.found_by("image/"));
        assert!(kind.found_by(".png"));
        assert!(!kind.found_by("jpeg"));
    }

    #[test]
    fn every_role_has_keys() {
        for role in roles() {
            assert!(!role.keys.is_empty(), "{} has no keys", role.title);
        }
    }
}
