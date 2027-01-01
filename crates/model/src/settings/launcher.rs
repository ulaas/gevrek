//! The launcher, its links and words, and dictation.

use super::*;

/// Dictation: what is said while the action `dictate` listens is given to a
/// program on this machine, and what that writes down is typed into the
/// window in use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct DictationProfile {
    /// The program and its words, which has to write what it hears and
    /// nothing else. `{file}` stands for the recording (WAV, 16 kHz, one
    /// channel), `{model}` and `{language}` for the two below.
    pub command: Vec<String>,
    /// The file of the model the program hears with (`~` is the home
    /// folder): for whisper.cpp one of its `ggml-*.bin`.
    pub model: String,
    /// The language spoken, as the program names it (`en`, `de`, `tr`), or
    /// `auto`.
    pub language: String,
    /// What is heard is shown while one speaks. The program is then
    /// started again and again until the key is pressed: work for the
    /// machine, and money where the program asks a service that costs it.
    pub live: bool,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for DictationProfile {
    fn default() -> Self {
        let command = [
            "whisper-cli",
            "-m",
            "{model}",
            "-l",
            "{language}",
            "-np",
            "-nt",
            "-f",
            "{file}",
        ];
        Self {
            command: command.map(str::to_string).to_vec(),
            model: String::new(),
            language: "auto".to_string(),
            live: false,
            extra: Default::default(),
        }
    }
}

/// A key that does something when it is pressed twice.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DoubleTap {
    #[default]
    None,
    Ctrl,
    Alt,
    Shift,
}

/// The key that is held for several at once.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HyperKey {
    #[default]
    CapsLock,
    RightCtrl,
    RightAlt,
    RightShift,
    RightWin,
    ScrollLock,
    Insert,
}

/// What that key does when it is pressed and let go with no other.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HyperAlone {
    /// What it always does.
    #[default]
    Itself,
    Escape,
    Nothing,
}

/// What a window does that is told to take the half it has already.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HalfAgain {
    /// It takes two thirds, then a third, then the half.
    #[default]
    Sizes,
    /// It goes on to the other half of the display on that side.
    Displays,
}

/// A card under the launcher's empty field. Each is there only while it has
/// something to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LauncherCard {
    /// What is next in the calendars: chosen, the meeting is joined, or the
    /// agenda opens.
    Event,
    /// The timer that is due first.
    Timer,
    /// What plays: chosen, it is stopped for now, or goes on.
    Playing,
    /// The weather at `cards_weather`.
    Weather,
    /// The prices of `cards_shares`, a card for each.
    Share,
    /// The text that was copied last: chosen, it is copied again. Whoever
    /// sees the launcher open sees it.
    Clipboard,
    /// What the extensions that have a card show, one for each.
    Extensions,
}

/// What the launcher finds besides programs, windows and commands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LauncherProfile {
    /// Sums, measures in another unit and times elsewhere are answered
    /// (`20% off 150`, `72 f to c`, `3pm pst in est`), on this machine.
    pub answers: bool,
    /// Pages found by a word and what comes after it: `gh smithay`
    /// searches GitHub for "smithay".
    pub links: Vec<LauncherLink>,
    /// The `keyword` of the link that is offered, last, for whatever else
    /// is typed; several with blanks between them (`g wiki`) are offered in
    /// that order. Empty: none is.
    pub search_with: String,
    /// Short names of your own for programs and gevrek's commands.
    pub aliases: Vec<LauncherAlias>,
    /// Programs that stand first while nothing is typed, in this order (by
    /// their names).
    pub favourites: Vec<String>,
    /// Programs that are not listed (by their names).
    pub hidden: Vec<String>,
    /// How many texts that were copied are remembered (after a `:`).
    #[schemars(range(min = 1, max = 1000))]
    pub copies: u32,
    /// A text with one of these in it is not remembered.
    pub copies_not: Vec<String>,
    /// What looks like a key or a token is remembered as well.
    pub copies_secrets: bool,
    /// Nothing is remembered that was copied in one of these programs, by
    /// the names of their files (`keepass`), on Linux by what they call
    /// themselves (`org.keepassxc.KeePassXC`, or the last part of it). Not
    /// on macOS.
    pub copies_not_from: Vec<String>,
    /// The texts are known after a restart too, in a file only you can
    /// read; on Windows it is encrypted with your account.
    pub copies_saved: bool,
    /// The word of a snippet is replaced by its text while you type it, in
    /// any program (Windows, Linux). gevrek hears every key for it; what was typed
    /// is neither kept nor written anywhere.
    pub expand: bool,
    /// Folders whose files are found besides those of your home (`~` is
    /// your home).
    pub folders: Vec<String>,
    /// Files and folders that are not found: a name (`secret`), or a
    /// pattern (`*.tmp`, `work/*/old`).
    pub ignored: Vec<String>,
    /// Addresses of calendars (`https://…/basic.ics`) whose events are
    /// found with `agenda`, besides those of `calendars` in gevrek's folder.
    pub calendars: Vec<String>,
    /// Other machines may be asked for what a money is worth, and for the
    /// weather, a word or a share when you type the word for it
    /// (`weather oslo`), and for the calendars above. Nothing else that is
    /// typed is sent anywhere.
    pub online: bool,
    /// Your own key for KLIPY (klipy.com/developers), whose moving pictures
    /// `gif` finds. Empty: none are asked for.
    pub gifs_key: String,
    /// Your own key for GIPHY (developers.giphy.com), for the same: with
    /// both, those of both are found. Empty: none are asked for.
    pub giphy_key: String,
    /// The cards under the field while nothing is typed, in this order; four
    /// of them at the most. Empty: none.
    pub cards: Vec<LauncherCard>,
    /// The place whose weather the card shows (`Oslo`). Empty: none is
    /// asked for.
    pub cards_weather: String,
    /// The shares whose prices the cards show, by the letters they are
    /// traded as (`AAPL`).
    pub cards_shares: Vec<String>,
    /// Only the field is there until something is typed.
    pub compact: bool,
    /// The launcher is missing in pictures of the screen, and where it is
    /// shared (Windows, macOS; in gevrek's own compositor a layer rule for
    /// `gevrek-launcher` does it).
    pub private: bool,
    /// The launcher opens when this key is pressed twice, quickly and alone
    /// (Windows, Linux).
    pub double_tap: DoubleTap,
    /// Caps Lock (or `hyper_key`) held is Ctrl, Alt, Shift and the Windows
    /// key together (Windows).
    pub hyper: bool,
    /// The key that does it (Windows).
    pub hyper_key: HyperKey,
    /// What that key does when it is pressed with no other (Windows).
    pub hyper_alone: HyperAlone,
    /// Shift is among the keys it holds; without it, it holds Ctrl, Alt and
    /// the Windows key, and Shift is free to make more of them (Windows).
    pub hyper_shift: bool,
    /// A window told to take a half again (`window left half`): it goes
    /// through two thirds and a third, or on to the next display.
    pub half_again: HalfAgain,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for LauncherProfile {
    fn default() -> Self {
        let link = |keyword: &str, name: &str, address: &str| LauncherLink {
            keyword: keyword.to_string(),
            name: name.to_string(),
            address: address.to_string(),
        };
        Self {
            answers: true,
            links: vec![
                link("g", "Google", "https://www.google.com/search?q={query}"),
                link("gh", "GitHub", "https://github.com/search?q={query}"),
                link(
                    "yt",
                    "YouTube",
                    "https://www.youtube.com/results?search_query={query}",
                ),
                link(
                    "wiki",
                    "Wikipedia",
                    "https://en.wikipedia.org/w/index.php?search={query}",
                ),
                link(
                    "map",
                    "OpenStreetMap",
                    "https://www.openstreetmap.org/search?query={query}",
                ),
            ],
            search_with: "g".to_string(),
            aliases: Vec::new(),
            favourites: Vec::new(),
            hidden: Vec::new(),
            copies: 30,
            copies_not: Vec::new(),
            copies_secrets: false,
            copies_not_from: Vec::new(),
            copies_saved: true,
            expand: false,
            folders: Vec::new(),
            ignored: Vec::new(),
            calendars: Vec::new(),
            online: true,
            gifs_key: String::new(),
            giphy_key: String::new(),
            cards: vec![
                LauncherCard::Event,
                LauncherCard::Timer,
                LauncherCard::Playing,
                LauncherCard::Weather,
                LauncherCard::Share,
            ],
            cards_weather: String::new(),
            cards_shares: Vec::new(),
            compact: false,
            private: false,
            double_tap: DoubleTap::None,
            hyper: false,
            hyper_key: HyperKey::CapsLock,
            hyper_alone: HyperAlone::Itself,
            hyper_shift: true,
            half_again: HalfAgain::Sizes,
            extra: Default::default(),
        }
    }
}

/// A page the launcher opens for a word and what is typed after it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LauncherLink {
    /// The word it is found by, without blanks.
    pub keyword: String,
    /// What it is called in the list.
    pub name: String,
    /// The address, `{query}` where the words go.
    pub address: String,
}

impl LauncherProfile {
    /// Take in links from elsewhere. One whose address is here already is
    /// left, as is one whose word is taken. Tells how many are new.
    pub fn take_links(&mut self, links: &[LauncherLink]) -> usize {
        let before = self.links.len();
        for link in links {
            let taken = |known: &LauncherLink| {
                known.address == link.address || known.keyword.eq_ignore_ascii_case(&link.keyword)
            };
            if !self.links.iter().any(taken) {
                self.links.push(link.clone());
            }
        }
        self.links.len() - before
    }

    /// What of it cannot work as it is written: told, and nothing is
    /// held up by it (a link just added has no address yet).
    pub(super) fn doubts(&self) -> Vec<ConfigIssue> {
        let mut issues = Vec::new();
        for (index, link) in self.links.iter().enumerate() {
            let path = format!("desktop.shell.launcher.links[{index}]");
            if link.keyword.is_empty() || link.keyword.contains(char::is_whitespace) {
                issues.push(ConfigIssue::warning(
                    format!("{path}.keyword"),
                    "a link is found by one word without blanks",
                ));
            }
            if !link.is_address() {
                issues.push(ConfigIssue::warning(
                    format!("{path}.address"),
                    "a link needs a whole address, such as https://example.org/?q={query}",
                ));
            }
        }
        for search in self.search_with.split_whitespace() {
            let known = |link: &LauncherLink| link.keyword.eq_ignore_ascii_case(search);
            if !self.links.iter().any(known) {
                issues.push(ConfigIssue::warning(
                    "desktop.shell.launcher.search_with",
                    format!("no link has the keyword {search:?}"),
                ));
            }
        }
        issues
    }
}

impl LauncherLink {
    /// Whether it is an address with its scheme (`https://`), and not a
    /// program or a file, which the system would start or open as well.
    pub fn is_address(&self) -> bool {
        self.address
            .split_once("://")
            .is_some_and(|(scheme, rest)| {
                scheme.len() > 1
                    && !scheme.eq_ignore_ascii_case("file")
                    && scheme.starts_with(|letter: char| letter.is_ascii_alphabetic())
                    && scheme
                        .chars()
                        .all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter))
                    && !rest.is_empty()
            })
    }

    /// The address with `words` in it, each letter that means something
    /// in an address written so that it does not.
    pub fn filled(&self, words: &str) -> String {
        let mut query = String::new();
        for byte in words.trim().bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                query.push(char::from(byte));
            } else {
                query.push_str(&format!("%{byte:02X}"));
            }
        }
        self.address.replace("{query}", &query)
    }
}

/// A short name for something the launcher finds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LauncherAlias {
    /// What is typed.
    pub alias: String,
    /// The program's name, or the command's as the launcher lists it
    /// after a `>`.
    pub opens: String,
}
