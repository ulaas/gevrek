//! Notifications: what programs want the user to know.
//!
//! On Linux programs send them over the session's message bus, by the
//! desktop notifications specification (`org.freedesktop.Notifications`).
//! The service here answers on the bus, on a thread of its own; what
//! arrives is put on a stack that the shell shows in a corner of the
//! screen. On Windows the system keeps its own notifications; the stack
//! there holds what gevrek itself has to tell (the window manager's
//! notices, and what `gevrek notify` sends).
//!
//! [`Stack`] is the stack and its rules (what is shown, for how long,
//! what replaces what); it knows nothing of the bus or the screen.
//! [`draw_cards`] and [`draw_centre`] draw it, the same on every system;
//! the surfaces they are drawn on are each system's own.

use gevrek_model::settings::{NotificationRule, NotificationsProfile, RuleSound};
use std::time::{Duration, Instant};

/// How long a notification stays that does not say itself.
const STAY: Duration = Duration::from_secs(6);
/// How many are shown at once; the rest wait their turn.
pub const SHOWN: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    Low,
    Normal,
    /// Stays until it is dismissed.
    Critical,
}

/// One notification as it arrived.
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub id: u32,
    pub app: String,
    pub summary: String,
    pub body: String,
    pub urgency: Urgency,
    /// What can be done about it: a key the sender knows, and its words.
    pub actions: Vec<(String, String)>,
    /// How long it stays; `None`: until it is dismissed.
    pub stay: Option<Duration>,
    pub since: Instant,
    /// The picture it came with, or its sender's icon.
    pub picture: Option<std::sync::Arc<Pixels>>,
    /// Somebody waits for an answer ([`Stack::ask`]): only its buttons put
    /// it away.
    pub question: bool,
}

impl Notification {
    /// What it says, as it is put on the clipboard: its title, and under
    /// it all of its text (a card shows only the beginning of a long one).
    pub fn words(&self) -> String {
        match (self.summary.trim(), self.body.trim()) {
            (title, "") => title.to_string(),
            ("", text) => text.to_string(),
            (title, text) => format!("{title}\n{text}"),
        }
    }
}

/// Whether a notification that arrives is heard: the setting is on, its
/// sender does not ask for silence, and the user is not to be left
/// undisturbed (unless it cannot wait); all of it as the rule for its
/// sender says.
pub fn is_heard(
    sound_on: bool,
    silent: bool,
    quiet: bool,
    urgency: Urgency,
    rule: &NotificationRule,
) -> bool {
    let wanted = match rule.sound {
        RuleSound::Usual => sound_on,
        RuleSound::Always => true,
        RuleSound::Never => false,
    };
    wanted && !silent && (!quiet || rule.through || urgency == Urgency::Critical)
}

/// A picture as it is drawn: red, green, blue and how solid, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The largest side a notification's picture is kept at.
pub const PICTURE_SIDE: u32 = 96;

/// What a sender says its notification's picture is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    /// An icon's name, or a file.
    Named(String),
    Pixels(Pixels),
}

/// The pixels a sender put into its message (the hint `image-data`: so
/// many bytes a row, three or four a pixel), as a picture no larger than
/// [`PICTURE_SIDE`]. `None` when the numbers do not fit the bytes.
pub fn pixels_sent(
    width: i32,
    height: i32,
    row_bytes: i32,
    channels: i32,
    sent: &[u8],
) -> Option<Pixels> {
    let (width, height) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    let (row_bytes, channels) = (
        usize::try_from(row_bytes).ok()?,
        usize::try_from(channels).ok()?,
    );
    if width == 0 || height == 0 || !(3..=4).contains(&channels) {
        return None;
    }
    if row_bytes < width.checked_mul(channels)? {
        return None;
    }
    // (The last row need not be filled up to the row's length.)
    let needed = row_bytes
        .checked_mul(height - 1)?
        .checked_add(width * channels)?;
    if sent.len() < needed {
        return None;
    }
    // Made smaller by taking every so-manieth pixel: it is drawn small.
    let shrink = (width.max(height) as f32 / PICTURE_SIDE as f32).max(1.0);
    let (out_width, out_height) = (
        ((width as f32 / shrink) as usize).max(1),
        ((height as f32 / shrink) as usize).max(1),
    );
    let mut rgba = Vec::with_capacity(out_width * out_height * 4);
    for y in 0..out_height {
        let from_y = ((y as f32 * shrink) as usize).min(height - 1);
        for x in 0..out_width {
            let from_x = ((x as f32 * shrink) as usize).min(width - 1);
            let at = from_y * row_bytes + from_x * channels;
            rgba.extend_from_slice(&sent[at..at + 3]);
            rgba.push(if channels == 4 { sent[at + 3] } else { 255 });
        }
    }
    Some(Pixels {
        width: out_width as u32,
        height: out_height as u32,
        rgba,
    })
}

/// Which picture a notification has, of all a sender may name: the
/// pixels in the message before a file or name given with it, that before
/// the sender's icon, and the icon of the sender's desktop entry last.
pub fn picture_of(
    sent: Option<Pixels>,
    image_path: Option<&str>,
    app_icon: &str,
    desktop_entry: Option<&str>,
) -> Option<Picture> {
    let named = |name: &str| {
        let name = name.trim();
        let name = name.strip_prefix("file://").unwrap_or(name);
        (!name.is_empty()).then(|| Picture::Named(name.to_string()))
    };
    sent.map(Picture::Pixels)
        .or_else(|| image_path.and_then(named))
        .or_else(|| named(app_icon))
        .or_else(|| desktop_entry.and_then(named))
}

/// How large a file a sender names as its picture may be.
const PICTURE_FILE_AT_MOST: u64 = 16 * 1024 * 1024;

/// The picture as pixels: an icon is looked for and read, a file is read.
pub fn pixels_of(picture: Picture) -> Option<Pixels> {
    match picture {
        Picture::Pixels(pixels) => Some(pixels),
        Picture::Named(name) => {
            let read = if std::path::Path::new(&name).is_absolute() {
                // The sender names the file: only an ordinary one of a
                // picture's size is read. (Whatever it named was opened
                // and read to its end on the thread that draws: a pipe
                // nobody writes to held the whole shell for good.)
                let ordinary = std::fs::metadata(&name)
                    .is_ok_and(|file| file.is_file() && file.len() <= PICTURE_FILE_AT_MOST);
                if !ordinary {
                    log::debug!("a notification's picture {name} is not read: no ordinary file, or too large");
                    return None;
                }
                gevrek_system::icons::load(std::path::Path::new(&name), PICTURE_SIDE)
            } else {
                gevrek_system::icons::picture(&name, PICTURE_SIDE)
            }?;
            Some(Pixels {
                width: read.width,
                height: read.height,
                rgba: read.pixels,
            })
        }
    }
}

/// Why a notification went (the numbers of the specification).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    Expired = 1,
    Dismissed = 2,
    /// Its sender took it back.
    Closed = 3,
}

/// How many past notifications are kept to look at again.
pub const REMEMBERED: usize = 60;

pub struct Stack {
    items: Vec<Notification>,
    last_id: u32,
    /// Do not disturb: what arrives is remembered and not shown, unless
    /// it is critical.
    pub quiet: bool,
    /// What arrived, the newest first, for the notification centre.
    history: Vec<Notification>,
    /// How many are shown at once and how long one stays that does not
    /// say itself (`desktop.shell.notifications`; five and six seconds
    /// until the configuration is known).
    at_once: usize,
    stay: Duration,
    /// The settings, for the rules by sender.
    profile: NotificationsProfile,
}

impl Default for Stack {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            last_id: 0,
            quiet: false,
            history: Vec::new(),
            at_once: SHOWN,
            stay: STAY,
            profile: Default::default(),
        }
    }
}

impl Stack {
    /// How many are shown at once, how long one stays, and what is done
    /// with whose, from now on.
    pub fn configure(&mut self, profile: &NotificationsProfile) {
        self.at_once = profile.shown_at_once();
        self.stay = profile.stay();
        self.profile = profile.clone();
    }

    /// What is done with what one of these names sends.
    pub fn rule_for(&self, names: &[&str]) -> NotificationRule {
        self.profile.rule_for(names)
    }

    /// Take a notification in; it gets a number, or keeps the number of
    /// the one it replaces. Returns the number.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        app: &str,
        replaces: u32,
        summary: &str,
        body: &str,
        actions: &[String],
        urgency: Urgency,
        expire_ms: i32,
        now: Instant,
        rule: &NotificationRule,
    ) -> u32 {
        self.take(
            app, replaces, summary, body, actions, urgency, expire_ms, now, true, rule,
        )
    }

    /// Take in words of gevrek's own, which are text as they stand (no
    /// markup to take out: a `<` is a `<`). `stay_ms` as a sender says
    /// it: 0 is until dismissed, less the usual time. Returns the number.
    pub fn tell(
        &mut self,
        app: &str,
        summary: &str,
        body: &str,
        stay_ms: i32,
        now: Instant,
    ) -> u32 {
        let rule = self.rule_for(&[app]);
        self.take(
            app,
            0,
            summary,
            body,
            &[],
            Urgency::Normal,
            stay_ms,
            now,
            false,
            &rule,
        )
    }

    /// Take in a question, with the words on its two buttons (their keys
    /// are `yes` and `no`). It is shown whatever is quiet, stays until it is
    /// answered or taken back, and is not among what arrived: there is
    /// nothing to answer it with there. Returns the number.
    pub fn ask(
        &mut self,
        question: &str,
        text: &str,
        (yes, no): (&str, &str),
        now: Instant,
    ) -> u32 {
        // (One too long for the title's line, with no text of its own, has
        // the lines below it.)
        let long = text.trim().is_empty() && question.chars().count() > TITLE_LETTERS;
        let (title, body) = if long {
            ("A question", question)
        } else {
            (question, text)
        };
        let actions = ["yes", yes, "no", no].map(str::to_string);
        let urgency = Urgency::Critical;
        // (No rule is for it: who asked waits.)
        let rule = NotificationRule::default();
        let id = self.take(
            "gevrek", 0, title, body, &actions, urgency, 0, now, false, &rule,
        );
        self.forget_one(id);
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.question = true;
        }
        id
    }

    #[allow(clippy::too_many_arguments)]
    fn take(
        &mut self,
        app: &str,
        replaces: u32,
        summary: &str,
        body: &str,
        actions: &[String],
        urgency: Urgency,
        expire_ms: i32,
        now: Instant,
        markup: bool,
        rule: &NotificationRule,
    ) -> u32 {
        let stay = match (urgency, expire_ms) {
            // The sender says how long.
            (_, milliseconds) if milliseconds > 0 => {
                Some(Duration::from_millis(milliseconds as u64))
            }
            // The sender says: never.
            (_, 0) => None,
            (Urgency::Critical, _) => None,
            _ => Some(self.stay),
        };
        let replaced = self
            .items
            .iter()
            .position(|item| replaces != 0 && item.id == replaces);
        let id = match replaced {
            Some(_) => replaces,
            None => {
                self.last_id = self.last_id.wrapping_add(1).max(1);
                self.last_id
            }
        };
        // (The summary carries no markup: only the body may.)
        let (summary, body) = if markup {
            (summary.to_string(), plain(body))
        } else {
            (summary.to_string(), body.to_string())
        };
        let notification = Notification {
            id,
            app: app.to_string(),
            summary,
            body,
            urgency,
            // The list comes as key, words, key, words.
            actions: actions
                .chunks(2)
                .filter_map(|pair| Some((pair.first()?.clone(), pair.get(1)?.clone())))
                .collect(),
            stay,
            since: now,
            picture: None,
            question: false,
        };
        self.history.retain(|past| past.id != id);
        if rule.history {
            self.history.insert(0, notification.clone());
            self.history.truncate(REMEMBERED);
        }
        match replaced {
            Some(index) => self.items[index] = notification,
            // Not shown while the user does not want to be disturbed,
            // unless the sender says it cannot wait, or the person says
            // so of the sender.
            None if !rule.popup => {}
            None if self.quiet && !rule.through && urgency != Urgency::Critical => {}
            None => self.items.push(notification),
        }
        // A program that sends without end does not fill the memory:
        // of those that wait their turn, the oldest that can wait no
        // longer goes (it is still in the list of what was told).
        const WAITING_MOST: usize = 100;
        while self.items.len() > self.at_once + WAITING_MOST {
            let oldest = self
                .items
                .iter()
                .enumerate()
                .skip(self.at_once)
                .find(|(_, item)| item.urgency != Urgency::Critical)
                .map_or(self.at_once, |(at, _)| at);
            self.items.remove(oldest);
        }
        id
    }

    /// Take one away. `false` when there is none with that number.
    pub fn remove(&mut self, id: u32) -> bool {
        let Some(at) = self.items.iter().position(|item| item.id == id) else {
            return false;
        };
        self.items.remove(at);
        // One that comes into view by it starts its time now, as when
        // another's time is over (`expire`). (It kept the time of its
        // arrival: one that had waited longer than it stays was gone
        // with the next look, never seen.)
        if at < self.at_once {
            if let Some(came) = self
                .at_once
                .checked_sub(1)
                .and_then(|last| self.items.get_mut(last))
            {
                came.since = Instant::now();
            }
        }
        true
    }

    /// Those whose time is over at `now`, taken off the stack. Only what
    /// is shown counts its time: one that waits its turn has all of it.
    pub fn expire(&mut self, now: Instant) -> Vec<u32> {
        let over: Vec<u32> = self
            .items
            .iter()
            .take(self.at_once)
            .filter(|item| {
                item.stay
                    .is_some_and(|stay| now.duration_since(item.since) >= stay)
            })
            .map(|item| item.id)
            .collect();
        self.items.retain(|item| !over.contains(&item.id));
        // Those that come into view now start their time now.
        if !over.is_empty() {
            let came = self.at_once.saturating_sub(over.len());
            for item in self.items.iter_mut().take(self.at_once).skip(came) {
                item.since = now;
            }
        }
        over
    }

    /// What arrived, the newest first.
    /// Give a notification its picture.
    pub fn set_picture(&mut self, id: u32, picture: Pixels) {
        let picture = std::sync::Arc::new(picture);
        for note in self
            .items
            .iter_mut()
            .chain(self.history.iter_mut())
            .filter(|note| note.id == id)
        {
            note.picture = Some(std::sync::Arc::clone(&picture));
        }
    }

    pub fn history(&self) -> &[Notification] {
        &self.history
    }

    /// What the notification with this number says, to be copied: one
    /// that is shown or waits, or one of those that arrived.
    pub fn words(&self, id: u32) -> Option<String> {
        self.items
            .iter()
            .chain(self.history.iter())
            .find(|note| note.id == id)
            .map(Notification::words)
    }

    /// What arrived, as it is written down to be there again after the
    /// shell was started anew: who said it, what, and how long ago (by the
    /// clock on the wall, which outlives the program).
    pub fn remembered(&self, now: Instant, wall: std::time::SystemTime) -> String {
        let saved = wall
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let notes: Vec<serde_json::Value> = self
            .history
            .iter()
            .map(|note| {
                serde_json::json!({
                    "app": note.app,
                    "summary": note.summary,
                    "body": note.body,
                    "age": now.saturating_duration_since(note.since).as_secs(),
                })
            })
            .collect();
        serde_json::json!({"saved": saved, "notes": notes}).to_string()
    }

    /// Take what was written down by [`Stack::remembered`] as what
    /// arrived (none of it is shown again). Only into a stack that has
    /// heard nothing yet; what cannot be read is nothing.
    pub fn remember(&mut self, written: &str, now: Instant, wall: std::time::SystemTime) {
        if !self.history.is_empty() {
            return;
        }
        let Ok(read) = serde_json::from_str::<serde_json::Value>(written) else {
            return;
        };
        let since_saved = wall
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
            .saturating_sub(read["saved"].as_u64().unwrap_or(0));
        for note in read["notes"]
            .as_array()
            .into_iter()
            .flatten()
            .take(REMEMBERED)
        {
            let text = |key: &str| note[key].as_str().unwrap_or_default().to_string();
            // (An age as large as numbers get, as a file from outside
            // may say, is as old as can be.)
            let age = Duration::from_secs(
                note["age"]
                    .as_u64()
                    .unwrap_or(0)
                    .saturating_add(since_saved),
            );
            self.last_id = self.last_id.wrapping_add(1).max(1);
            self.history.push(Notification {
                id: self.last_id,
                app: text("app"),
                summary: text("summary"),
                body: text("body"),
                urgency: Urgency::Normal,
                actions: Vec::new(),
                stay: None,
                // (As long ago as the machine's own clock reaches back.)
                since: now.checked_sub(age).unwrap_or(now),
                picture: None,
                question: false,
            });
        }
    }

    /// The history and live popups have separate lifetimes.
    pub fn forget_one(&mut self, id: u32) {
        self.history.retain(|entry| entry.id != id);
    }

    pub fn forget_history(&mut self) {
        self.history.clear();
    }

    /// Put away everything that is shown or waits to be; what arrived is
    /// still remembered. (Not a question: somebody waits for its answer.)
    pub fn put_away(&mut self) {
        self.items.retain(|item| item.question);
    }

    /// The next one that goes where all are put away one by one: none of
    /// the questions.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn first_to_put_away(&self) -> Option<u32> {
        let mut all = self.items.iter().filter(|item| !item.question);
        all.next().map(|item| item.id)
    }

    /// Whether the one with this number is shown or waits to be.
    pub fn has(&self, id: u32) -> bool {
        self.items.iter().any(|item| item.id == id)
    }

    /// The ones to show, the oldest first.
    pub fn shown(&self) -> &[Notification] {
        &self.items[..self.items.len().min(self.at_once)]
    }

    /// How many wait behind the ones that are shown.
    pub fn waiting(&self) -> usize {
        self.items.len().saturating_sub(self.at_once)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// When the next one's time is over, if any counts.
    pub fn next_expiry(&self) -> Option<Instant> {
        self.items
            .iter()
            .take(self.at_once)
            .filter_map(|item| Some(item.since + item.stay?))
            .min()
    }
}

/// Text without the markup a sender may put in it (`<b>`, `<a href>`),
/// and with the few named characters written out.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        // A tag begins with a letter (or a stroke, where it ends one) and
        // has its end: a "<" that is only a sign ("less than 5 % free")
        // stays, with all that follows it.
        let begins = after
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '/');
        match after.find('>').filter(|_| begins) {
            Some(end) => rest = &after[end + 1..],
            None => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(target_os = "linux")]
/// What the service on the bus tells the shell.
pub enum FromBus {
    Notify {
        app: String,
        replaces: u32,
        summary: String,
        body: String,
        actions: Vec<String>,
        urgency: Urgency,
        expire_ms: i32,
        picture: Option<Picture>,
        /// The sender asks for no sound, or names the one it wants.
        silent: bool,
        sound: Option<String>,
        /// The name of its desktop entry, where it says it.
        entry: Option<String>,
        /// The number is decided by the shell and sent back here.
        answer: std::sync::mpsc::Sender<u32>,
    },
    Close(u32),
}

#[cfg(target_os = "linux")]
/// What the shell tells the bus.
pub enum ToBus {
    Closed(u32, Gone),
    Action(u32, String),
}

#[cfg(target_os = "linux")]
struct Service<F: Fn(FromBus) + Send + Sync + 'static> {
    tell: F,
}

#[cfg(target_os = "linux")]
#[zbus::interface(name = "org.freedesktop.Notifications")]
impl<F: Fn(FromBus) + Send + Sync + 'static> Service<F> {
    fn get_capabilities(&self) -> Vec<&'static str> {
        vec!["body", "actions", "persistence", "icon-static", "sound"]
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<String>,
        hints: std::collections::HashMap<String, zbus::OwnedVariant>,
        expire_timeout: i32,
    ) -> u32 {
        let urgency = match hints
            .get("urgency")
            .and_then(|value| u8::try_from(value).ok())
        {
            Some(0) => Urgency::Low,
            Some(2) => Urgency::Critical,
            _ => Urgency::Normal,
        };
        // Its picture: pixels in the message (under the name of today
        // or those of before), a file or a name, the sender's icon.
        let sent = ["image-data", "image_data", "icon_data"]
            .iter()
            .find_map(|name| hints.get(*name))
            .and_then(|value| value.try_clone().ok())
            .and_then(|value| <(i32, i32, i32, bool, i32, i32, Vec<u8>)>::try_from(value).ok())
            .and_then(|(width, height, row_bytes, _, _, channels, bytes)| {
                pixels_sent(width, height, row_bytes, channels, &bytes)
            });
        let text = |name: &str| {
            hints
                .get(name)
                .and_then(|value| <&str>::try_from(value).ok())
                .map(str::to_string)
        };
        let image_path = text("image-path").or_else(|| text("image_path"));
        let picture = picture_of(
            sent,
            image_path.as_deref(),
            app_icon,
            text("desktop-entry").as_deref(),
        );
        let silent = hints
            .get("suppress-sound")
            .and_then(|value| bool::try_from(value).ok())
            .unwrap_or(false);
        let (answer, number) = std::sync::mpsc::channel();
        (self.tell)(FromBus::Notify {
            picture,
            silent,
            sound: text("sound-name"),
            entry: text("desktop-entry"),
            app: app_name.to_string(),
            replaces: replaces_id,
            summary: summary.to_string(),
            body: body.to_string(),
            actions,
            urgency,
            expire_ms: expire_timeout,
            answer,
        });
        // The shell answers within its next turn; a sender is not kept
        // waiting when it does not.
        // (Who sent it, never what it says.)
        match number.recv_timeout(Duration::from_secs(2)) {
            Ok(id) => {
                log::debug!("a notification of {app_name} is shown as {id} ({urgency:?})");
                id
            }
            Err(error) => {
                log::debug!("a notification of {app_name} was not numbered in time: {error}");
                0
            }
        }
    }

    fn close_notification(&self, id: u32) {
        log::debug!("notification {id} is taken back by its sender");
        (self.tell)(FromBus::Close(id));
    }

    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        ("gevrek", "gevrek", env!("CARGO_PKG_VERSION"), "1.2")
    }
}

#[cfg(target_os = "linux")]
const PATH: &str = "/org/freedesktop/Notifications";
#[cfg(target_os = "linux")]
const NAME: &str = "org.freedesktop.Notifications";

#[cfg(target_os = "linux")]
/// Answer on the session's bus as the notification service, on a thread
/// of its own. `tell` is called for what arrives; what is sent into the
/// returned channel goes out as the service's signals. An error when the
/// bus is not there or another service has the name.
pub fn serve(
    tell: impl Fn(FromBus) + Send + Sync + 'static,
) -> anyhow::Result<std::sync::mpsc::Sender<ToBus>> {
    let connection = zbus::block_on(
        zbus::connection::Builder::session()
            .name(NAME)
            .serve_at(PATH, Service { tell })
            .build(),
    )
    .map_err(|error| {
        anyhow::anyhow!("the notification service could not take its name on the bus: {error}")
    })?;
    let (sender, receiver) = std::sync::mpsc::channel::<ToBus>();
    std::thread::Builder::new()
        .name("gevrek-notifications".to_string())
        .spawn(move || {
            for message in receiver {
                match &message {
                    ToBus::Closed(id, why) => log::debug!("notification {id} is closed ({why:?})"),
                    ToBus::Action(id, key) => log::debug!("on notification {id}, {key} was chosen"),
                }
                let sent = match message {
                    ToBus::Closed(id, why) => zbus::block_on(connection.emit_signal(
                        Option::<&str>::None,
                        PATH,
                        NAME,
                        "NotificationClosed",
                        &(id, why as u32),
                    )),
                    ToBus::Action(id, key) => zbus::block_on(connection.emit_signal(
                        Option::<&str>::None,
                        PATH,
                        NAME,
                        "ActionInvoked",
                        &(id, key.as_str()),
                    )),
                };
                if let Err(error) = sent {
                    log::warn!("a notification's sender was not told: {error}");
                }
            }
        })?;
    Ok(sender)
}

/// The width of the notifications' surface, in logical pixels.
pub const NOTE_WIDTH: u32 = 380;
/// A card's height, its edge and inside margin included.
pub const NOTE_HEIGHT: u32 = 92;

/// The height of the notifications' surface for what is on the stack.
pub fn height(stack: &Stack) -> u32 {
    let shown: u32 = stack.shown().iter().map(|note| height_of(note) + 8).sum();
    shown + if stack.waiting() > 0 { 22 } else { 0 }
}

/// The height of one card. A question with words under it is higher: its
/// buttons are never to be out of the card, or off the surface.
fn height_of(note: &Notification) -> u32 {
    if note.question && !note.body.is_empty() {
        NOTE_HEIGHT + 22
    } else {
        NOTE_HEIGHT
    }
}

/// A notification's picture as something to draw, made once for each
/// picture (kept with the drawing's own memory, by the notification's
/// number and the picture it was made of). The picture is kept with it:
/// which picture it is, is told by where it lies in memory, and a
/// picture that is let go of gives its place to the next one. (A
/// notification that was replaced with another picture showed the old
/// one.)
fn texture_of(ui: &egui::Ui, note: &Notification) -> Option<egui::TextureHandle> {
    let pixels = note.picture.as_ref()?;
    let key = egui::Id::unique(("note-picture", note.id));
    let known = ui
        .ctx()
        .data(|data| data.get_temp::<(std::sync::Arc<Pixels>, egui::TextureHandle)>(key));
    if let Some((made_of, texture)) = known {
        if std::sync::Arc::ptr_eq(&made_of, pixels) {
            return Some(texture);
        }
    }
    let texture = ui.ctx().load_texture(
        format!("note-{}", note.id),
        egui::ColorImage::from_rgba_unmultiplied(
            [pixels.width as usize, pixels.height as usize],
            &pixels.rgba,
        ),
        egui::TextureOptions::LINEAR,
    );
    ui.ctx()
        .data_mut(|data| data.insert_temp(key, (std::sync::Arc::clone(pixels), texture.clone())));
    Some(texture)
}

/// About how many letters a card's title has room for.
const TITLE_LETTERS: usize = 34;

/// How large a notification's picture is drawn (its longer side).
const PICTURE_DRAWN: f32 = 40.0;

/// What a press on a card asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pressed {
    /// The card goes: its number, and the key of what was chosen on it
    /// (`default` for a press on a card that offers that, nothing for a
    /// press that only puts it away).
    Gone(u32, Option<String>),
    /// What it says is wanted on the clipboard ([`Stack::words`]); the
    /// card stays.
    Copy(u32),
}

/// How long the button that copies shows that it did, in seconds.
const COPIED_SHOWN: f64 = 1.5;

/// The button that copies what a notification says: a sign as high as a
/// line of text, which is a tick for a moment after it was pressed.
/// Whether it was pressed.
fn copy_button(ui: &mut egui::Ui, palette: &gevrek_ui::theme::Palette, id: u32) -> bool {
    use gevrek_ui::theme::icons;
    let key = egui::Id::unique("the notification that was copied");
    let now = ui.input(|input| input.time);
    let left = ui
        .ctx()
        .data(|data| data.get_temp::<(u32, f64)>(key))
        .filter(|(which, _)| *which == id)
        .map(|(_, at)| COPIED_SHOWN - (now - at))
        .filter(|left| *left > 0.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 4, palette.control);
    }
    let (sign, colour) = match left {
        Some(_) => (icons::CHECK, palette.ok),
        None if response.hovered() => (icons::COPY, palette.text),
        None => (icons::COPY, palette.faint),
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        sign,
        egui::FontId::proportional(13.0),
        colour,
    );
    // (The tick goes by itself.)
    if let Some(left) = left {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(left + 0.03));
    }
    let pressed = response.clicked();
    if pressed {
        ui.ctx().data_mut(|data| data.insert_temp(key, (id, now)));
        ui.ctx().request_repaint();
    }
    pressed
}

/// Draw the cards of what is shown, one under the other, and say what was
/// pressed, if anything was. `copies`: whether there is a clipboard to
/// copy to (a card has its button for it only then).
pub fn draw_cards(
    ui: &mut egui::Ui,
    palette: &gevrek_ui::theme::Palette,
    stack: &Stack,
    copies: bool,
) -> Option<Pressed> {
    let mut gone: Option<(u32, Option<String>)> = None;
    let mut copy: Option<u32> = None;
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for note in stack.shown() {
                let edge = if note.question {
                    palette.accent
                } else if note.urgency == Urgency::Critical {
                    palette.error
                } else {
                    palette.border_strong()
                };
                // A press anywhere on the card: asked for before what is
                // on it, so that the buttons on it lie above it and have
                // their own presses. (Asked for after them, it lay over
                // them: a press on a button was a press on the card, and
                // what the sender offered was never chosen.) The card is
                // as large as its place in the sum above.
                let click = ui.interact(
                    egui::Rect::from_min_size(
                        ui.cursor().min,
                        egui::vec2(NOTE_WIDTH as f32, height_of(note) as f32),
                    ),
                    ui.scope_id().with(("note", note.id)),
                    egui::Sense::click(),
                );
                // (All of a question can be read: a card cuts what is long.)
                let click = if note.question {
                    click.on_hover_text(note.words())
                } else {
                    click
                };
                egui::Frame::new()
                    .fill(palette.surface)
                    .stroke(egui::Stroke::new(1.0, edge))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(NOTE_WIDTH as f32 - 30.0);
                        // A card is as high as its place in the sum above:
                        // the frame adds its margin (10 above and below)
                        // and its edge.
                        let inside = height_of(note) as f32 - 22.0;
                        ui.set_min_height(inside);
                        ui.set_max_height(inside);
                        let picture = texture_of(ui, note);
                        ui.horizontal_top(|ui| {
                            if let Some(texture) = &picture {
                                // As high as two lines, its shape kept.
                                let size = texture.resolution_vec2();
                                let scale = PICTURE_DRAWN / size.x.max(size.y).max(1.0);
                                ui.add(
                                    egui::Image::new(texture)
                                        .fit_to_exact_size(size * scale)
                                        .corner_radius(6),
                                );
                                ui.add_space(4.0);
                            }
                            ui.vertical(|ui| {
                                if note.question {
                                    ui.spacing_mut().item_spacing.y = 5.0;
                                }
                                ui.horizontal(|ui| {
                                    // The sender's name first, at the right
                                    // end; what is left of the line is the
                                    // title's, and one that is longer ends
                                    // in dots (it ran on under the name).
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if copies && copy_button(ui, palette, note.id) {
                                                copy = Some(note.id);
                                            }
                                            // (None of a card's words
                                            // can be selected: a press on
                                            // them is a press on the card.)
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&note.app)
                                                        .size(11.5)
                                                        .color(palette.faint),
                                                )
                                                .selectable(false),
                                            );
                                            ui.with_layout(
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&note.summary)
                                                                .strong()
                                                                .size(14.5)
                                                                .color(palette.text),
                                                        )
                                                        .selectable(false)
                                                        .truncate(),
                                                    );
                                                },
                                            );
                                        },
                                    );
                                });
                                if !note.body.is_empty() {
                                    // (A question's ends in dots where it is
                                    // cut, and leaves its buttons their room.)
                                    let cut = note.question && note.body.chars().count() > 80;
                                    let most = if cut { 78 } else { 96 };
                                    let mut body: String = note.body.chars().take(most).collect();
                                    if cut {
                                        body.push('…');
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(body)
                                                .size(13.0)
                                                .color(palette.muted),
                                        )
                                        .selectable(false)
                                        .wrap(),
                                    );
                                }
                                // What the sender offers beyond a click on the card.
                                if note.actions.iter().any(|(key, _)| key != "default") {
                                    ui.horizontal(|ui| {
                                        for (key, words) in
                                            note.actions.iter().filter(|(key, _)| key != "default")
                                        {
                                            if ui.small_button(words).clicked() {
                                                gone = Some((note.id, Some(key.clone())));
                                            }
                                        }
                                    });
                                }
                            });
                        });
                    });
                // (A question is answered by its buttons alone: a press
                // beside them is not a no.)
                if click.clicked() && gone.is_none() && copy.is_none() && !note.question {
                    let default = note
                        .actions
                        .iter()
                        .any(|(key, _)| key == "default")
                        .then(|| "default".to_string());
                    gone = Some((note.id, default));
                }
            }
            if stack.waiting() > 0 {
                ui.label(
                    egui::RichText::new(format!("and {} more", stack.waiting()))
                        .size(12.0)
                        .color(palette.muted),
                );
            }
        });
    match (copy, gone) {
        (Some(id), _) => Some(Pressed::Copy(id)),
        (None, Some((id, action))) => Some(Pressed::Gone(id, action)),
        (None, None) => None,
    }
}

/// What a frame of the notification centre asks for.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CentreAsked {
    /// Put the centre away (its button; the surface sees to Escape).
    pub close: bool,
    /// Forget everything that arrived.
    pub forget: bool,
    pub forget_one: Option<u32>,
    /// Do not disturb, as its switch stands after this frame.
    pub quiet: bool,
    /// Where the button that forgets everything is, on the surface.
    pub clear: Option<egui::Rect>,
    /// The notification whose words are wanted on the clipboard
    /// ([`Stack::words`]).
    pub copy: Option<u32>,
}

/// How long ago something arrived, as it is said in a list: `now`, `5
/// min`, `3 h`, `2 d`.
pub fn ago(seconds: u64) -> String {
    match seconds {
        0..=59 => "now".to_string(),
        60..=3599 => format!("{} min", seconds / 60),
        3600..=86_399 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86_400),
    }
}

/// What arrived, put together by who sent it: the senders in the order
/// of their newest notification, each with its own, the newest first.
fn by_sender<'a>(
    history: &'a [Notification],
    query: &str,
) -> Vec<(&'a str, Vec<&'a Notification>)> {
    let mut groups: Vec<(&str, Vec<&Notification>)> = Vec::new();
    let mut indices = std::collections::HashMap::new();
    let query = query.trim().to_lowercase();
    for note in history {
        if !crate::surface::matches(&query, [&note.app, &note.summary, &note.body]) {
            continue;
        }
        let index = *indices.entry(note.app.as_str()).or_insert_with(|| {
            groups.push((&note.app, Vec::new()));
            groups.len() - 1
        });
        groups[index].1.push(note);
    }
    groups
}

/// Draw the notification centre: what arrived, put together by who sent
/// it, the newest first; do not disturb as the tile it is in the control
/// centre; and at the foot, always in sight, the button that forgets all
/// of it. `copies`: whether there is a clipboard to copy to (each has its
/// button for it only then).
pub fn draw_centre(
    ui: &mut egui::Ui,
    palette: &gevrek_ui::theme::Palette,
    stack: &Stack,
    now: Instant,
    query: &mut String,
    look: &crate::frost::Look,
    copies: bool,
) -> CentreAsked {
    use gevrek_ui::controls::{self, Tile};
    use gevrek_ui::theme::icons;
    use gevrek_ui::widgets;
    let quiet = stack.quiet;
    let mut asked = CentreAsked {
        quiet,
        ..Default::default()
    };
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            // The ground (frosted glass, or plain), where it is in this
            // frame; what follows stands on it.
            let card = look.ground(ui, palette, 18);
            let builder = egui::UiBuilder::new().max_rect(card.shrink(18.0));
            ui.scope_builder(builder, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let history = stack.history();
                ui.horizontal(|ui| {
                    crate::surface::title(ui, palette, icons::BELL, "Notifications");
                    if !history.is_empty() {
                        ui.label(
                            egui::RichText::new(history.len().to_string())
                                .color(palette.accent_fg())
                                .strong(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::brand_icon_button(
                            ui,
                            gevrek_ui::brand_icons::BrandIcon::Close,
                            icons::X,
                            "Put it away (Escape)",
                        )
                        .clicked()
                        {
                            asked.close = true;
                        }
                    });
                });
                // Do not disturb: what arrives is kept here and not shown.
                let inside = ui.available_width();
                let pressed = controls::tile(
                    ui,
                    egui::vec2(inside, 52.0),
                    &Tile {
                        icon: if quiet {
                            icons::BELL_SLASH
                        } else {
                            icons::BELL
                        },
                        name: "Do not disturb",
                        state: if quiet {
                            "On. Only critical alerts pop up."
                        } else {
                            "Off. Show alerts as they arrive."
                        },
                        on: quiet,
                        more: None,
                        busy: false,
                    },
                );
                if pressed.switched {
                    asked.quiet = !quiet;
                }

                let changed =
                    crate::surface::search(ui, palette, query, "Search notifications", false);
                let groups = by_sender(history, query);
                let filtered = !query.trim().is_empty();
                // The foot is kept room for; what is between scrolls, its
                // bar in the card's margin.
                let foot = 30.0 + ui.spacing().item_spacing.y + 8.0;
                let room = (ui.available_height() - foot).max(80.0);
                let part =
                    egui::Rect::from_min_size(ui.cursor().min, egui::vec2(inside + 12.0, room));
                ui.scope_builder(egui::UiBuilder::new().max_rect(part), |ui| {
                    let mut scroll = egui::ScrollArea::vertical().id_salt("the notifications");
                    if changed {
                        scroll = scroll.vertical_scroll_offset(0.0);
                    }
                    scroll
                        .max_height(room)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_max_width(inside);
                            ui.spacing_mut().item_spacing.y = 6.0;
                            if groups.is_empty() {
                                ui.add_space(room * 0.28);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        egui::RichText::new(icons::BELL)
                                            .size(34.0)
                                            .color(palette.faint),
                                    );
                                    ui.label(
                                        egui::RichText::new(if filtered {
                                            "No matching notifications"
                                        } else {
                                            "No notifications yet"
                                        })
                                        .color(palette.muted),
                                    );
                                });
                                return;
                            }
                            for (app, notes) in groups {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let name = if app.is_empty() { "Other" } else { app };
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::Vec2::splat(22.0),
                                        egui::Sense::hover(),
                                    );
                                    let initial = name
                                        .chars()
                                        .next()
                                        .unwrap_or('?')
                                        .to_uppercase()
                                        .to_string();
                                    crate::surface::badge(
                                        ui,
                                        rect,
                                        &initial,
                                        palette.accent,
                                        palette,
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(name)
                                                .size(13.0)
                                                .strong()
                                                .color(palette.text),
                                        )
                                        .truncate(),
                                    );
                                    if notes.len() > 1 {
                                        ui.label(
                                            egui::RichText::new(notes.len().to_string())
                                                .size(10.5)
                                                .color(palette.faint),
                                        );
                                    }
                                });
                                for note in notes {
                                    let edge = if note.urgency == Urgency::Critical {
                                        palette.error
                                    } else {
                                        palette.border
                                    };
                                    egui::Frame::new()
                                        .fill(palette.control)
                                        .stroke(egui::Stroke::new(1.0, edge))
                                        .corner_radius(12)
                                        .inner_margin(egui::Margin::symmetric(12, 9))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.spacing_mut().item_spacing.y = 3.0;
                                            ui.horizontal(|ui| {
                                                // Its picture, as high as the line.
                                                if let Some(texture) = texture_of(ui, note) {
                                                    let size = texture.resolution_vec2();
                                                    let scale = 18.0 / size.x.max(size.y).max(1.0);
                                                    ui.add(
                                                        egui::Image::new(&texture)
                                                            .fit_to_exact_size(size * scale)
                                                            .corner_radius(4),
                                                    );
                                                }
                                                // When, at the right end; the
                                                // title has what is left, cut
                                                // where it is longer.
                                                let when = ago(now
                                                    .saturating_duration_since(note.since)
                                                    .as_secs());
                                                let when = ui.painter().layout_no_wrap(
                                                    when,
                                                    egui::FontId::proportional(11.5),
                                                    palette.faint,
                                                );
                                                // (Room is left at the end
                                                // for the button that copies.)
                                                let button = 24.0
                                                    + ui.spacing().item_spacing.x
                                                    + if copies {
                                                        18.0 + ui.spacing().item_spacing.x
                                                    } else {
                                                        0.0
                                                    };
                                                let (rect, title_response) = ui
                                                    .allocate_exact_size(
                                                        egui::vec2(
                                                            (ui.available_width() - button)
                                                                .max(0.0),
                                                            20.0,
                                                        ),
                                                        egui::Sense::hover(),
                                                    );
                                                title_response.on_hover_text(&note.summary);
                                                let title = controls::one_line(
                                                    ui,
                                                    &note.summary,
                                                    egui::FontId::proportional(13.5),
                                                    palette.text,
                                                    rect.width() - when.size().x - 10.0,
                                                );
                                                ui.painter().galley(
                                                    egui::pos2(
                                                        rect.left(),
                                                        rect.center().y - title.size().y / 2.0,
                                                    ),
                                                    title,
                                                    palette.text,
                                                );
                                                ui.painter().galley(
                                                    egui::pos2(
                                                        rect.right() - when.size().x,
                                                        rect.center().y - when.size().y / 2.0,
                                                    ),
                                                    when,
                                                    palette.faint,
                                                );
                                                if copies && copy_button(ui, palette, note.id) {
                                                    asked.copy = Some(note.id);
                                                }
                                                let (place, remove) = ui.allocate_exact_size(
                                                    egui::vec2(24.0, 22.0),
                                                    egui::Sense::click(),
                                                );
                                                remove.widget_info(|| {
                                                    egui::WidgetInfo::labeled(
                                                        egui::Role::Button,
                                                        true,
                                                        "Remove from history",
                                                    )
                                                });
                                                let hot = remove.hovered() || remove.has_focus();
                                                if hot {
                                                    ui.painter().rect_filled(
                                                        place,
                                                        5.0,
                                                        palette.control_hover(),
                                                    );
                                                }
                                                ui.painter().text(
                                                    place.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    icons::X,
                                                    egui::FontId::proportional(14.0),
                                                    if hot { palette.text } else { palette.muted },
                                                );
                                                if remove
                                                    .on_hover_text("Remove from history")
                                                    .clicked()
                                                {
                                                    asked.forget_one = Some(note.id);
                                                }
                                            });
                                            if !note.body.is_empty() {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(&note.body)
                                                            .size(12.5)
                                                            .color(palette.muted),
                                                    )
                                                    .wrap(),
                                                );
                                            }
                                        });
                                }
                            }
                        });
                });

                // The foot: always in sight, as wide as what is above it.
                let line = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(inside, 1.0));
                ui.painter().hline(
                    line.x_range(),
                    line.top() + 3.0,
                    egui::Stroke::new(1.0, palette.border),
                );
                ui.add_space(7.0);
                let clear = ui.add_enabled(
                    filtered || !history.is_empty(),
                    egui::Button::new(if filtered {
                        format!("{}  Clear search", icons::X)
                    } else {
                        format!("{}  Clear all", icons::TRASH)
                    })
                    .min_size(egui::vec2(inside, 30.0)),
                );
                asked.clear = Some(clear.rect);
                if clear.clicked() {
                    if filtered {
                        query.clear();
                    } else {
                        asked.forget = true;
                    }
                }
            });
            crate::coach::ring_within(ui, card, 18);
        });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_search_spans_fields_and_removing_a_match_leaves_live_cards_alone() {
        let now = Instant::now();
        let mut stack = Stack::default();
        let one = stack.tell("Mail", "Invoice", "Zürich office", 0, now);
        let two = stack.tell("Chat", "Invoice", "Other office", 0, now);
        let matches = by_sender(stack.history(), "MAIL zÜrich inv");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].1[0].id, one);
        stack.forget_one(one);
        assert_eq!(stack.history().len(), 1);
        assert_eq!(stack.history()[0].id, two);
        assert_eq!(stack.shown().len(), 2);
    }

    #[test]
    fn what_arrived_is_put_together_by_who_sent_it_and_says_how_long_ago() {
        assert_eq!(ago(0), "now");
        assert_eq!(ago(59), "now");
        assert_eq!(ago(60), "1 min");
        assert_eq!(ago(3599), "59 min");
        assert_eq!(ago(3600), "1 h");
        assert_eq!(ago(86_399), "23 h");
        assert_eq!(ago(3 * 86_400 + 5), "3 d");

        let start = Instant::now();
        let mut stack = Stack::default();
        for (app, title) in [
            ("Mail", "one"),
            ("Chat", "two"),
            ("Mail", "three"),
            ("gevrek", "four"),
            ("Chat", "five"),
        ] {
            stack.tell(app, title, "", -1, start);
        }
        // The newest first: so the senders are in the order of their
        // newest, and each has its own together.
        let groups: Vec<(&str, Vec<&str>)> = by_sender(stack.history(), "")
            .into_iter()
            .map(|(app, notes)| {
                (
                    app,
                    notes.iter().map(|note| note.summary.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            groups,
            [
                ("Chat", vec!["five", "two"]),
                ("gevrek", vec!["four"]),
                ("Mail", vec!["three", "one"]),
            ]
        );
        assert!(by_sender(&[], "").is_empty());
    }

    /// The notification centre drawn into a picture, to be looked at:
    ///
    ///     GEVREK_LOOK_OUT=notes.png cargo test -p gevrek-shell \
    ///         notification_centre_is_drawn -- --ignored
    ///
    /// `GEVREK_LOOK=empty` for one that nothing arrived in.
    #[test]
    #[ignore = "draws a picture to look at: GEVREK_LOOK_OUT=<file>"]
    fn the_notification_centre_is_drawn_to_be_looked_at() {
        let said = |name: &str| std::env::var(name).ok().filter(|text| !text.is_empty());
        let out =
            std::path::PathBuf::from(said("GEVREK_LOOK_OUT").expect("GEVREK_LOOK_OUT: a file"));
        let start = Instant::now();
        let mut stack = Stack::default();
        if said("GEVREK_LOOK").as_deref() != Some("empty") {
            for (app, title, text) in [
                (
                    "Mail",
                    "Weekly report",
                    "The numbers for the week are in the sheet that is attached.",
                ),
                ("gevrek", "A new configuration is applied", ""),
                (
                    "Chat",
                    "Deniz",
                    "Are you coming to the simit place at twelve? We have a table by the window.",
                ),
                (
                    "Mail",
                    "Your order has shipped and will arrive on Thursday before noon",
                    "Track it with the number in this message.",
                ),
                ("Chat", "Deniz", "Bring the cables."),
                (
                    "gevrek",
                    "Recording the screen",
                    "gevrek does not record the screen on Windows yet.",
                ),
                ("Calendar", "Stand-up in ten minutes", "Room 3"),
            ] {
                stack.tell(app, title, text, -1, start);
            }
        }
        let size = (400, 760);
        let mut painter = gevrek_ui::picture::Painter::sized(size)
            .expect("a graphics device that computes on the processor");
        let context = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        gevrek_ui::theme::install_fonts(&context, false);
        let palette = settings.resolve(egui::Theme::Dark, egui::Color32::from_rgb(64, 224, 208));
        gevrek_ui::theme::apply(&context, &palette, &settings);
        let later = start + Duration::from_secs(7 * 60);
        let mut query = said("GEVREK_LOOK_QUERY").unwrap_or_default();
        let mut pixels = Vec::new();
        for step in 0..4 {
            pixels = painter.frame_of(&context, 10.0 + f64::from(step) * 0.4, Vec::new(), |ui| {
                draw_centre(
                    ui,
                    &palette,
                    &stack,
                    later,
                    &mut query,
                    &crate::frost::Look::plain(),
                    true,
                );
            });
        }
        painter.save(&pixels, &out).expect("the picture is written");
        println!("drawn: {}", out.display());
    }

    #[test]
    fn a_notification_is_heard_when_the_setting_the_sender_and_the_user_allow() {
        assert!(is_heard(
            true,
            false,
            false,
            Urgency::Normal,
            &NotificationRule::default()
        ));
        assert!(!is_heard(
            false,
            false,
            false,
            Urgency::Critical,
            &NotificationRule::default()
        ));
        assert!(!is_heard(
            true,
            true,
            false,
            Urgency::Critical,
            &NotificationRule::default()
        ));
        // Do not disturb: only what cannot wait.
        assert!(!is_heard(
            true,
            false,
            true,
            Urgency::Normal,
            &NotificationRule::default()
        ));
        assert!(is_heard(
            true,
            false,
            true,
            Urgency::Critical,
            &NotificationRule::default()
        ));
    }

    #[test]
    fn a_rule_says_what_is_done_with_a_programs_notifications() {
        let rule = |app: &str| NotificationRule {
            app: app.to_string(),
            ..Default::default()
        };
        let mut stack = Stack::default();
        stack.configure(&NotificationsProfile {
            rules: vec![
                NotificationRule {
                    popup: false,
                    sound: RuleSound::Never,
                    ..rule("chat*")
                },
                NotificationRule {
                    history: false,
                    through: true,
                    sound: RuleSound::Always,
                    ..rule("org.build")
                },
                rule(""),
            ],
            ..Default::default()
        });
        stack.quiet = true;
        let now = Instant::now();
        let mut send = |names: &[&str], urgency| {
            let rule = stack.rule_for(names);
            stack.push(names[0], 0, "a", "", &[], urgency, -1, now, &rule)
        };
        // (Even what cannot wait: the person has said so.)
        let chat = send(&["Chatter"], Urgency::Critical);
        let build = send(&["Build", "org.build"], Urgency::Normal);
        let other = send(&["Other", ""], Urgency::Normal);
        let shown: Vec<u32> = stack.shown().iter().map(|note| note.id).collect();
        assert_eq!(shown, [build]);
        let kept: Vec<u32> = stack.history().iter().map(|note| note.id).collect();
        assert_eq!(kept, [other, chat]);
        let heard = |on, quiet, names: &[&str]| {
            is_heard(on, false, quiet, Urgency::Normal, &stack.rule_for(names))
        };
        assert!(heard(false, true, &["org.build"]));
        assert!(!heard(true, false, &["chat"]));
        assert!(!heard(true, true, &["Other"]));
    }

    #[test]
    fn a_notifications_picture_is_the_nearest_to_it_that_is_named() {
        let dot = Pixels {
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
        };
        // The pixels in the message before everything else.
        assert_eq!(
            picture_of(Some(dot.clone()), Some("/a.png"), "icon", Some("app")),
            Some(Picture::Pixels(dot))
        );
        assert_eq!(
            picture_of(None, Some("file:///home/x/a.png"), "icon", Some("app")),
            Some(Picture::Named("/home/x/a.png".to_string()))
        );
        assert_eq!(
            picture_of(None, None, " mail-unread ", Some("app")),
            Some(Picture::Named("mail-unread".to_string()))
        );
        assert_eq!(
            picture_of(None, Some(""), "", Some("org.gnome.Calendar")),
            Some(Picture::Named("org.gnome.Calendar".to_string()))
        );
        assert_eq!(picture_of(None, None, "", None), None);
    }

    #[test]
    fn pixels_of_a_message_are_read_by_its_rows() {
        // Two by two, three bytes a pixel, rows of eight bytes (two to
        // spare), the last row not filled up.
        let sent = [
            10, 11, 12, 20, 21, 22, 0, 0, //
            30, 31, 32, 40, 41, 42,
        ];
        let read = pixels_sent(2, 2, 8, 3, &sent).expect("a picture");
        assert_eq!((read.width, read.height), (2, 2));
        assert_eq!(
            read.rgba,
            [10, 11, 12, 255, 20, 21, 22, 255, 30, 31, 32, 255, 40, 41, 42, 255]
        );
        // With solidness.
        let read = pixels_sent(1, 1, 4, 4, &[1, 2, 3, 128]).expect("a picture");
        assert_eq!(read.rgba, [1, 2, 3, 128]);
        // A large one is made small, its shape kept.
        let large = vec![7u8; 400 * 200 * 4];
        let read = pixels_sent(400, 200, 1600, 4, &large).expect("a picture");
        assert_eq!((read.width, read.height), (96, 48));
        assert_eq!(read.rgba.len(), 96 * 48 * 4);
        // Numbers that do not fit the bytes.
        assert_eq!(pixels_sent(2, 2, 8, 3, &sent[..10]), None);
        assert_eq!(pixels_sent(2, 2, 4, 3, &sent), None);
        assert_eq!(pixels_sent(0, 2, 8, 3, &sent), None);
        assert_eq!(pixels_sent(2, 2, 8, 2, &sent), None);
        assert_eq!(pixels_sent(-2, 2, 8, 3, &sent), None);
    }

    fn push(
        stack: &mut Stack,
        summary: &str,
        urgency: Urgency,
        expire_ms: i32,
        replaces: u32,
        now: Instant,
    ) -> u32 {
        stack.push(
            "test",
            replaces,
            summary,
            "",
            &[],
            urgency,
            expire_ms,
            now,
            &stack.rule_for(&["test"]),
        )
    }

    #[test]
    fn one_that_comes_into_view_when_another_is_dismissed_has_all_its_time() {
        // Both came a while ago; only one is shown at once.
        let Some(then) = Instant::now().checked_sub(Duration::from_secs(10)) else {
            return;
        };
        let mut stack = Stack::default();
        stack.configure(&NotificationsProfile {
            shown: 1,
            ..Default::default()
        });
        let first = push(&mut stack, "first", Urgency::Normal, 1000, 0, then);
        let second = push(&mut stack, "second", Urgency::Normal, 1000, 0, then);
        let shown = stack.shown().first().map(|note| note.id);
        let waits = if shown == Some(first) { second } else { first };
        // The one that is shown is dismissed: the other is seen from now,
        // and not gone with the next look for having waited too long.
        assert!(stack.remove(shown.expect("one is shown")));
        assert!(stack.expire(Instant::now()).is_empty());
        assert_eq!(stack.shown().first().map(|note| note.id), Some(waits));
    }

    #[test]
    fn a_notification_stays_its_time_and_a_critical_one_until_dismissed() {
        let start = Instant::now();
        let mut stack = Stack::default();
        let usual = push(&mut stack, "usual", Urgency::Normal, -1, 0, start);
        let short = push(&mut stack, "short", Urgency::Normal, 1000, 0, start);
        let critical = push(&mut stack, "critical", Urgency::Critical, -1, 0, start);
        let forever = push(&mut stack, "forever", Urgency::Normal, 0, 0, start);
        assert_eq!((usual, short, critical, forever), (1, 2, 3, 4));
        assert!(stack.expire(start + Duration::from_millis(500)).is_empty());
        assert_eq!(stack.expire(start + Duration::from_millis(1500)), [short]);
        assert_eq!(stack.next_expiry(), Some(start + STAY));
        assert_eq!(stack.expire(start + Duration::from_secs(60)), [usual]);
        let left: Vec<&str> = stack
            .shown()
            .iter()
            .map(|item| item.summary.as_str())
            .collect();
        assert_eq!(left, ["critical", "forever"]);
        assert_eq!(stack.next_expiry(), None);
        assert!(stack.remove(critical));
        assert!(!stack.remove(critical));
    }

    #[test]
    fn what_arrived_is_there_again_after_the_shell_was_started_anew() {
        let now = Instant::now() + Duration::from_secs(10_000);
        let wall = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let mut stack = Stack::default();
        stack.tell("gevrek", "first", "one", -1, now - Duration::from_secs(120));
        stack.tell("gevrek", "second", "two", -1, now - Duration::from_secs(30));
        let written = stack.remembered(now, wall);

        // Started anew a minute later (by the clock on the wall).
        let later = now + Duration::from_secs(60);
        let mut anew = Stack::default();
        anew.remember(&written, later, wall + Duration::from_secs(60));
        let titles: Vec<&str> = anew
            .history()
            .iter()
            .map(|note| note.summary.as_str())
            .collect();
        assert_eq!(titles, ["second", "first"]);
        // As long ago as they were, plus the time in between.
        assert_eq!(
            later.duration_since(anew.history()[0].since),
            Duration::from_secs(90)
        );
        // None of it is shown again, and what arrives now gets a number
        // of its own.
        assert!(anew.shown().is_empty());
        let id = anew.tell("gevrek", "third", "", -1, later);
        assert!(anew.history().iter().filter(|note| note.id == id).count() == 1);
        assert_eq!(anew.history().len(), 3);
        // A stack that has heard something is left as it is; what cannot
        // be read is nothing.
        anew.remember(&written, later, wall);
        assert_eq!(anew.history().len(), 3);
        let mut empty = Stack::default();
        empty.remember("not json", later, wall);
        assert!(empty.history().is_empty());
    }

    #[test]
    fn a_notification_can_be_replaced_and_keeps_its_number_and_place() {
        let now = Instant::now();
        let mut stack = Stack::default();
        let first = push(&mut stack, "download 10%", Urgency::Normal, -1, 0, now);
        let second = push(&mut stack, "mail", Urgency::Normal, -1, 0, now);
        let again = push(&mut stack, "download 90%", Urgency::Normal, -1, first, now);
        assert_eq!(again, first);
        let shown: Vec<&str> = stack
            .shown()
            .iter()
            .map(|item| item.summary.as_str())
            .collect();
        assert_eq!(shown, ["download 90%", "mail"]);
        // A number nothing has is a new notification.
        let new = push(&mut stack, "other", Urgency::Normal, -1, 999, now);
        assert!(new != 999 && new != first && new != second);
    }

    #[test]
    fn only_a_few_are_shown_and_the_rest_wait() {
        let now = Instant::now();
        let mut stack = Stack::default();
        for index in 0..8 {
            push(&mut stack, &format!("n{index}"), Urgency::Normal, 0, 0, now);
        }
        assert_eq!(stack.shown().len(), SHOWN);
        assert_eq!(stack.waiting(), 3);
        assert_eq!(stack.shown()[0].summary, "n0");
        stack.remove(1);
        assert_eq!(stack.shown().len(), SHOWN);
        assert_eq!(stack.waiting(), 2);
        // Put away, all of them are still what arrived.
        stack.put_away();
        assert!(stack.is_empty() && stack.waiting() == 0);
        assert_eq!(stack.history().len(), 8);
    }

    #[test]
    fn do_not_disturb_remembers_and_does_not_show() {
        let now = Instant::now();
        let mut stack = Stack::default();
        push(&mut stack, "before", Urgency::Normal, -1, 0, now);
        stack.quiet = true;
        let hidden = push(&mut stack, "quietly", Urgency::Normal, -1, 0, now);
        let urgent = push(&mut stack, "fire", Urgency::Critical, -1, 0, now);
        let shown: Vec<&str> = stack
            .shown()
            .iter()
            .map(|item| item.summary.as_str())
            .collect();
        assert_eq!(shown, ["before", "fire"]);
        assert!(
            hidden != 0 && urgent != hidden,
            "what is not shown still has a number"
        );
        // All three are remembered, the newest first.
        let past: Vec<&str> = stack
            .history()
            .iter()
            .map(|item| item.summary.as_str())
            .collect();
        assert_eq!(past, ["fire", "quietly", "before"]);
        // A replaced one is remembered once, as it is now.
        push(&mut stack, "before, changed", Urgency::Normal, -1, 1, now);
        let past: Vec<&str> = stack
            .history()
            .iter()
            .map(|item| item.summary.as_str())
            .collect();
        assert_eq!(past, ["before, changed", "fire", "quietly"]);
        for index in 0..REMEMBERED + 10 {
            push(&mut stack, &format!("n{index}"), Urgency::Low, -1, 0, now);
        }
        assert_eq!(stack.history().len(), REMEMBERED);
        stack.forget_history();
        assert!(stack.history().is_empty());
    }

    #[test]
    fn gevreks_own_words_are_text_as_they_stand() {
        let now = Instant::now();
        let mut stack = Stack::default();
        let id = stack.tell("gevrek", "a < b", "and b > c", 2000, now);
        assert_eq!(stack.shown()[0].summary, "a < b");
        assert_eq!(stack.shown()[0].body, "and b > c");
        assert_eq!(stack.history()[0].id, id);
        // It goes by itself after its time, and stays in what arrived.
        assert_eq!(stack.expire(now + Duration::from_millis(2100)), [id]);
        assert!(stack.is_empty());
        assert_eq!(stack.history().len(), 1);
    }

    #[test]
    fn the_cards_and_the_centre_are_drawn_and_ask_for_nothing_by_themselves() {
        let now = Instant::now();
        let mut stack = Stack::default();
        for index in 0..7 {
            stack.tell("gevrek", &format!("n{index}"), "some words", 0, now);
        }
        assert_eq!(height(&stack), SHOWN as u32 * (NOTE_HEIGHT + 8) + 22);
        assert_eq!(height(&Stack::default()), 0);
        let context = egui::Context::default();
        let palette = gevrek_ui::Settings::default()
            .resolve(egui::Theme::Dark, egui::Color32::from_rgb(64, 224, 208));
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 700.0),
            )),
            ..Default::default()
        };
        let mut gone = None;
        let mut output = context.run_ui(input(), |ui| {
            gone = draw_cards(ui, &palette, &stack, true);
        });
        output.textures_delta.clear();
        assert_eq!(gone, None);
        let mut asked = None;
        let mut output = context.run_ui(input(), |ui| {
            asked = Some(draw_centre(
                ui,
                &palette,
                &stack,
                now,
                &mut String::new(),
                &crate::frost::Look::plain(),
                true,
            ));
        });
        output.textures_delta.clear();
        let asked = asked.expect("drawn");
        assert!(!asked.close && !asked.forget && !asked.quiet && asked.copy.is_none());
        // The button that forgets is on the surface, for who looks for it:
        // its foot, as wide as what is above it.
        let clear = asked.clear.expect("the button");
        assert!(
            clear.min.x >= 18.0
                && clear.max.x <= 382.0
                && clear.min.y > 600.0
                && clear.max.y <= 700.0,
            "{clear:?}"
        );
    }

    /// The cards drawn through a press of the pointer at a place on
    /// their surface (it comes there, goes down, comes up): what they say
    /// was pressed.
    fn pressed_at(
        context: &egui::Context,
        stack: &Stack,
        at: egui::Pos2,
        copies: bool,
    ) -> Option<Pressed> {
        let palette = gevrek_ui::Settings::default()
            .resolve(egui::Theme::Dark, egui::Color32::from_rgb(64, 224, 208));
        let button = |pressed: bool| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut said = None;
        for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(NOTE_WIDTH as f32, 400.0),
                )),
                events: vec![event],
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                if let Some(pressed) = draw_cards(ui, &palette, stack, copies) {
                    said = Some(pressed);
                }
            });
            output.textures_delta.clear();
        }
        said
    }

    /// Everything a press says, over places a few points apart in a part
    /// of the surface.
    fn pressed_within(
        context: &egui::Context,
        stack: &Stack,
        part: egui::Rect,
        copies: bool,
    ) -> Vec<Pressed> {
        let mut all = Vec::new();
        let mut y = part.top();
        while y <= part.bottom() {
            let mut x = part.left();
            while x <= part.right() {
                all.extend(pressed_at(context, stack, egui::pos2(x, y), copies));
                x += 5.0;
            }
            y += 5.0;
        }
        all
    }

    #[test]
    fn a_cards_button_copies_what_it_says_and_the_card_stays() {
        let mut stack = Stack::default();
        let long = "word ".repeat(60);
        let id = stack.tell("gevrek", "Not applied", &long, 0, Instant::now());
        // All of what it says, not only what the card has room for.
        assert_eq!(
            stack.words(id),
            Some(format!("Not applied\n{}", long.trim()))
        );
        assert_eq!(stack.words(id + 1), None);
        // A title alone, or a text alone, is that.
        let title = stack.tell("gevrek", "Kept.", "", 0, Instant::now());
        assert_eq!(stack.words(title).as_deref(), Some("Kept."));
        let text = stack.tell("gevrek", " ", "only this", 0, Instant::now());
        assert_eq!(stack.words(text).as_deref(), Some("only this"));

        // The button is at the right end of the first card's first line.
        let context = egui::Context::default();
        let corner = egui::Rect::from_min_max(egui::pos2(340.0, 8.0), egui::pos2(370.0, 32.0));
        let said = pressed_within(&context, &stack, corner, true);
        assert!(said.contains(&Pressed::Copy(id)), "{said:?}");
        // A press on its words is still a press on the card.
        assert_eq!(
            pressed_at(&context, &stack, egui::pos2(120.0, 50.0), true),
            Some(Pressed::Gone(id, None))
        );
        // Where there is no clipboard there is no button: the corner is
        // the card's.
        let context = egui::Context::default();
        let said = pressed_within(&context, &stack, corner, false);
        assert!(
            !said.is_empty() && said.iter().all(|one| *one == Pressed::Gone(id, None)),
            "{said:?}"
        );
    }

    #[test]
    fn a_question_stays_until_one_of_its_buttons_is_pressed() {
        let now = Instant::now();
        let mut stack = Stack {
            quiet: true,
            ..Stack::default()
        };
        let id = stack.ask("Deploy?", "To production", ("Yes", "No"), now);
        assert_eq!(stack.shown().len(), 1, "shown though all is quiet");
        assert!(stack.history().is_empty());
        stack.quiet = false;
        let other = stack.tell("Mail", "A letter", "", 0, now);
        assert_eq!(stack.first_to_put_away(), Some(other));
        stack.remove(other);
        assert_eq!(stack.first_to_put_away(), None);
        stack.put_away();
        assert!(stack.expire(now + Duration::from_secs(9999)).is_empty());
        assert_eq!(stack.shown().len(), 1);
        let context = egui::Context::default();
        assert_eq!(
            pressed_at(&context, &stack, egui::pos2(300.0, 80.0), true),
            None,
            "beside its buttons"
        );
        let part = egui::Rect::from_min_max(egui::pos2(16.0, 50.0), egui::pos2(160.0, 86.0));
        // Also one as long as a card shows: its buttons have their room.
        let long = stack.ask(&"Really deploy it ".repeat(20), "", ("Yes", "No"), now);
        stack.remove(id);
        let said = pressed_within(&context, &stack, part, true);
        for key in ["yes", "no"] {
            let wanted = Pressed::Gone(long, Some(key.to_string()));
            assert!(said.contains(&wanted), "{key}: {said:?}");
        }
    }

    #[test]
    fn what_a_sender_offers_on_a_card_is_chosen_by_a_press_on_it() {
        let mut stack = Stack::default();
        let actions: Vec<String> = ["default", "Open", "snooze", "Later"]
            .map(str::to_string)
            .to_vec();
        let id = stack.push(
            "Mail",
            0,
            "A letter",
            "",
            &actions,
            Urgency::Normal,
            0,
            Instant::now(),
            &NotificationRule::default(),
        );
        // Its button is under the title, at the left.
        let context = egui::Context::default();
        let part = egui::Rect::from_min_max(egui::pos2(16.0, 30.0), egui::pos2(70.0, 70.0));
        let said = pressed_within(&context, &stack, part, true);
        assert!(
            said.contains(&Pressed::Gone(id, Some("snooze".to_string()))),
            "{said:?}"
        );
        // Beside it, the card: what a press on a card is to its sender.
        assert_eq!(
            pressed_at(&context, &stack, egui::pos2(300.0, 80.0), true),
            Some(Pressed::Gone(id, Some("default".to_string())))
        );
    }

    #[test]
    fn markup_is_taken_out_and_actions_come_in_pairs() {
        assert_eq!(
            plain("<b>Done</b>: 3 &lt; 5 &amp; <a href=\"x\">more</a>"),
            "Done: 3 < 5 & more"
        );
        let mut stack = Stack::default();
        let actions = vec![
            "default".to_string(),
            "Open".to_string(),
            "snooze".to_string(),
            "Later".to_string(),
            "odd".to_string(),
        ];
        stack.push(
            "app",
            0,
            "s",
            "b",
            &actions,
            Urgency::Normal,
            -1,
            Instant::now(),
            &NotificationRule::default(),
        );
        assert_eq!(
            stack.shown()[0].actions,
            [
                ("default".to_string(), "Open".to_string()),
                ("snooze".to_string(), "Later".to_string())
            ]
        );
    }

    #[test]
    fn how_many_are_shown_and_how_long_follows_the_configuration() {
        let mut stack = Stack::default();
        stack.configure(&NotificationsProfile {
            shown: 2,
            stay_seconds: 20,
            ..Default::default()
        });
        let start = Instant::now();
        for index in 0..4 {
            push(
                &mut stack,
                &format!("note {index}"),
                Urgency::Normal,
                -1,
                0,
                start,
            );
        }
        assert_eq!(stack.shown().len(), 2);
        assert_eq!(stack.waiting(), 2);
        assert_eq!(stack.next_expiry(), Some(start + Duration::from_secs(20)));
    }

    /// What was written down is a file anyone may have written: ages
    /// as large as numbers get (they ended a debug build), and things
    /// where a note or a text belongs, are lived with.
    #[test]
    fn what_was_written_down_by_another_is_lived_with() {
        let now = Instant::now() + Duration::from_secs(10_000);
        let wall = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let mut stack = Stack::default();
        stack.remember(
            r#"{"saved": 0, "notes": [{"age": 18446744073709551615, "app": "a", "summary": "s"}]}"#,
            now,
            wall,
        );
        assert_eq!(stack.history.len(), 1, "it is kept, as old as can be");

        for written in [
            r#"{"saved": 18446744073709551615, "notes": [{"age": 18446744073709551615}]}"#,
            r#"{"saved": -1, "notes": [null, 1, "x", [], {"age": -5, "app": 7, "summary": []}]}"#,
            r#"{"saved": 1e308, "notes": [{"age": 1e308}]}"#,
            r#"{"notes": {}}"#,
            r#"{"notes": [{"age": 1}"#,
            "[]",
            "null",
            "",
        ] {
            let mut stack = Stack::default();
            stack.remember(written, now, wall);
            let _ = stack.remembered(now, wall);
        }
    }
}
