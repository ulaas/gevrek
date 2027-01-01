//! What is typed, heard for two things the person may switch on: a
//! snippet's word is replaced by its text (`launcher.expand`), and a
//! modifier pressed twice opens the launcher (`launcher.double_tap`).
//!
//! It is heard here and stays here: no program is told what is typed, the
//! shell neither. The shell hears which snippet's word it was, and types the
//! text. No more is remembered than the longest word is long, and nothing
//! while the session is locked, or while a program has every key.
//!
//! The keys pressed while the text is on its way wait for it, and a moment at
//! the longest: else the letters after a word would be taken away for it.
//!
//! Only real keyboards are heard: what a program types is no one's typing.

use crate::state::State;
use crate::surface::KeyTarget;
use gevrek_engine::executor::RuntimeEventKind;
use gevrek_model::settings::DoubleTap;
use gevrek_model::typed::{Expander, Expansion, Taps};
use smithay::backend::input::KeyState;
use smithay::input::keyboard::{Keycode, Keysym, ModifiersState};
use smithay::wayland::compositor::get_role;
use smithay::wayland::input_method::InputMethodSeat as _;
use smithay::wayland::shell::wlr_layer::LAYER_SURFACE_ROLE;
use std::time::{Duration, Instant, SystemTime};

/// How long keys wait for a text that does not come.
const WAITS: Duration = Duration::from_millis(500);

/// How often the snippets' file is looked at, while something is typed.
const LOOKS: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct Typing {
    words: Vec<String>,
    expander: Expander,
    read: Option<SystemTime>,
    looked: Option<Instant>,
    /// What had the keyboard with the last key.
    into: Option<KeyTarget>,
    taps: Taps,
    /// A text is on its way since then, and these keys came meanwhile.
    awaited: Option<(Instant, Vec<WaitingKey>)>,
}

/// A key of the keyboard's, as `State::key_event` is told of it.
type WaitingKey = (Keycode, KeyState, u32);

impl Typing {
    /// Whether a text is on its way.
    pub(crate) fn waits(&self) -> bool {
        self.awaited.is_some()
    }

    /// Whether this key has to wait for a text that is on its way.
    pub(crate) fn keeps(&mut self, key: WaitingKey) -> bool {
        match &mut self.awaited {
            Some((_, waiting)) => {
                waiting.push(key);
                true
            }
            None => false,
        }
    }

    /// A text is being typed: a long one takes its time.
    pub(crate) fn goes_on(&mut self) {
        if let Some((since, _)) = &mut self.awaited {
            *since = Instant::now();
        }
    }

    /// What was typed before no longer counts.
    pub(crate) fn forget(&mut self) {
        self.expander.forget();
        self.taps.other();
    }

    /// The snippets may be others since.
    fn look(&mut self) {
        if self.looked.is_some_and(|at| at.elapsed() < LOOKS) {
            return;
        }
        self.looked = Some(Instant::now());
        let file = gevrek_model::paths::config_dir().join("snippets.json");
        let changed = std::fs::metadata(&file).and_then(|data| data.modified());
        let changed = changed.ok();
        if changed != self.read {
            self.read = changed;
            self.words = words_of(&std::fs::read_to_string(&file).unwrap_or_default());
            self.expander = Expander::new(self.words.iter().map(String::as_str));
        }
    }
}

/// The words of the snippets in their file (`gevrek_launch::snippets`).
fn words_of(file: &str) -> Vec<String> {
    let all: serde_json::Value = serde_json::from_str(file).unwrap_or_default();
    let all = all.as_array().into_iter().flatten();
    all.map(|one| one["keyword"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// What a key that went down means for the words.
#[derive(Debug, PartialEq, Eq)]
enum Meant {
    /// It types nothing by itself (Shift, a dead accent).
    Nothing,
    Letter(char),
    Back,
    /// An arrow, Enter, a shortcut: what was typed before is over.
    Else,
}

fn meant(sym: Keysym, held: &ModifiersState) -> Meant {
    let dead = (0xfe50..=0xfe93).contains(&sym.raw());
    if sym.is_modifier_key() || dead {
        return Meant::Nothing;
    }
    // (AltGr is none of these: `@` on many keyboards.)
    if held.ctrl || held.alt || held.logo {
        return Meant::Else;
    }
    if sym == Keysym::BackSpace {
        return Meant::Back;
    }
    match sym.key_char().filter(|letter| !letter.is_control()) {
        Some(letter) => Meant::Letter(letter),
        None => Meant::Else,
    }
}

/// Whether a key is the one that is pressed twice, whichever of the two.
fn is_twice(key: DoubleTap, sym: Keysym) -> bool {
    match key {
        DoubleTap::None => false,
        DoubleTap::Shift => matches!(sym, Keysym::Shift_L | Keysym::Shift_R),
        DoubleTap::Ctrl => matches!(sym, Keysym::Control_L | Keysym::Control_R),
        DoubleTap::Alt => matches!(sym, Keysym::Alt_L | Keysym::Alt_R),
    }
}

impl State {
    /// The text that was awaited is there: the keys that waited follow.
    pub(crate) fn text_came(&mut self) {
        let Some((_, waiting)) = self.typing.awaited.take() else {
            return;
        };
        for (code, state, time) in waiting {
            self.key_event(code, state, time);
        }
    }

    /// It did not come in time: the keys go on without it.
    pub(crate) fn tick_typing(&mut self, now: Instant) {
        let awaited = self.typing.awaited.as_ref();
        if awaited.is_some_and(|(since, _)| now.duration_since(*since) > WAITS) {
            log::warn!("the text of a snippet did not come");
            self.text_came();
        }
    }

    /// A key of a real keyboard went down or up, and what it asked for is
    /// done. `reached`: the program in use got it.
    pub(crate) fn key_heard(
        &mut self,
        sym: Keysym,
        pressed: bool,
        held: &ModifiersState,
        reached: bool,
    ) {
        let launcher = &self.config.desktop.shell.launcher;
        let (expand, twice) = (launcher.expand, launcher.double_tap);
        if !expand && twice == DoubleTap::None {
            return;
        }
        if self.locked || self.paused || self.shortcuts_inhibited() {
            self.typing.forget();
            return;
        }
        if is_twice(twice, sym) {
            if self.typing.taps.key(pressed, Instant::now()) {
                let told = [("action".to_string(), "launcher".to_string())];
                self.emit(RuntimeEventKind::ShellCommand, None, told.to_vec());
            }
        } else {
            self.typing.taps.other();
        }
        if !expand || !pressed {
            return;
        }
        if let Some((word, found)) = self.word_typed(sym, held, reached) {
            let told = [
                ("action", "typed_word".to_string()),
                ("word", word),
                ("erase", found.erase.to_string()),
                ("after", found.after.to_string()),
            ];
            let told = told.map(|(name, value)| (name.to_string(), value));
            self.emit(RuntimeEventKind::ShellCommand, None, told.to_vec());
            self.typing.awaited = Some((Instant::now(), Vec::new()));
            self.host_soon();
        }
    }

    /// The word of a snippet, if this key was the last of one.
    fn word_typed(
        &mut self,
        sym: Keysym,
        held: &ModifiersState,
        reached: bool,
    ) -> Option<(String, Expansion)> {
        let into = self.seat.get_keyboard()?.current_focus();
        // (The launcher, a panel: what is typed there is gevrek's own.)
        let own = match &into {
            Some(KeyTarget::Wl(surface)) => get_role(surface) == Some(LAYER_SURFACE_ROLE),
            Some(KeyTarget::X11(_)) => false,
            None => true,
        };
        // An input method makes other text of the keys than they say.
        let composed = self.seat.input_method().keyboard_grabbed();
        let typing = &mut self.typing;
        if into != typing.into {
            typing.into = into;
            typing.expander.forget();
        }
        if own || composed {
            typing.expander.forget();
            return None;
        }
        typing.look();
        let found = match meant(sym, held) {
            Meant::Nothing => None,
            _ if !reached => None,
            Meant::Letter(letter) => typing.expander.letter(letter),
            Meant::Back => {
                typing.expander.back();
                None
            }
            Meant::Else => {
                typing.expander.forget();
                None
            }
        }?;
        Some((typing.words.get(found.snippet)?.clone(), found))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_read_in_their_order() {
        let file = r#"[{"keyword": ";sig", "text": "x"}, {"name": "none"}, {"keyword": "addr"}]"#;
        assert_eq!(words_of(file), [";sig", "", "addr"]);
        assert!(words_of("").is_empty());
        assert!(words_of("{}").is_empty());
    }

    #[test]
    fn a_shortcut_is_no_letter_and_shift_is_nothing() {
        let none = ModifiersState::default();
        let ctrl = ModifiersState { ctrl: true, ..none };
        assert_eq!(meant(Keysym::a, &none), Meant::Letter('a'));
        assert_eq!(meant(Keysym::semicolon, &none), Meant::Letter(';'));
        assert_eq!(meant(Keysym::a, &ctrl), Meant::Else);
        assert_eq!(meant(Keysym::Shift_L, &none), Meant::Nothing);
        assert_eq!(meant(Keysym::dead_acute, &none), Meant::Nothing);
        assert_eq!(meant(Keysym::BackSpace, &none), Meant::Back);
        assert_eq!(meant(Keysym::Return, &none), Meant::Else);
        assert_eq!(meant(Keysym::Left, &none), Meant::Else);
        assert!(is_twice(DoubleTap::Shift, Keysym::Shift_R));
        assert!(!is_twice(DoubleTap::None, Keysym::Shift_R));
    }
}
