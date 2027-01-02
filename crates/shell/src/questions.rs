//! The questions programs ask (`gevrek confirm`), each on a card among the
//! notifications until it is answered or whoever asked is gone.

use crate::notifications::Stack;
use gevrek_model::command::{AskAnswer, DispatchCommand};
use std::time::{Duration, Instant};

/// How often it is looked whether those who asked are still there, while a
/// question is open.
pub const LOOK: Duration = Duration::from_secs(1);

struct Question {
    id: String,
    /// Its card's number.
    card: u32,
    process: u32,
    words: Words,
}

/// What a question says, and its two answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub question: String,
    pub text: String,
    pub yes: String,
    pub no: String,
}

/// What was done in the box a question is answered in by the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InBox {
    Answer(bool),
    /// Its card stays, and the question with it.
    Later,
}

/// As much of a question, or of what is below it, as the box has room for:
/// the card has all of it.
const MOST: usize = 280;
const BOX_WIDTH: u32 = 460;
const LINE_LETTERS: usize = 50;

impl Words {
    fn cut(text: &str) -> String {
        match text.char_indices().nth(MOST) {
            Some((at, _)) => format!("{}\u{2026}", &text[..at]),
            None => text.to_string(),
        }
    }

    /// How large the box for it opens (it is as tall as `draw_box` says
    /// once it is drawn).
    pub fn box_size(&self) -> (u32, u32) {
        let lines = |text: &str| -> u32 {
            let of = |line: &str| (line.chars().count() / LINE_LETTERS + 1) as u32;
            text.lines().map(of).sum()
        };
        let (question, text) = (Self::cut(&self.question), Self::cut(&self.text));
        let height = 136 + lines(&question) * 21 + lines(&text) * 18;
        (BOX_WIDTH, height.min(540))
    }
}

/// The box a question is answered in by the keyboard: the arrows and Tab go
/// from answer to answer, Enter gives the one that is marked, Escape leaves
/// the question for later. `yes`: that one is marked. (It begins with the
/// other: an Enter that was meant for something else starts nothing.)
/// What was done, and how tall the box is to be for all it says.
pub fn draw_box(
    ui: &mut egui::Ui,
    palette: &gevrek_ui::theme::Palette,
    words: &Words,
    yes: &mut bool,
) -> (Option<InBox>, u32) {
    use egui::{Key, Modifiers, RichText};
    let mut done = None;
    ui.ctx().input_mut(|input| {
        let mut pressed = |key| input.consume_key(Modifiers::NONE, key);
        if pressed(Key::ArrowLeft) {
            *yes = true;
        }
        if pressed(Key::ArrowRight) {
            *yes = false;
        }
        if pressed(Key::Tab) {
            *yes = !*yes;
        }
        if pressed(Key::Enter) {
            done = Some(InBox::Answer(*yes));
        }
        if pressed(Key::Escape) {
            done = Some(InBox::Later);
        }
        if input.consume_key(Modifiers::SHIFT, Key::Tab) {
            *yes = !*yes;
        }
    });
    let height = crate::dialog::card(ui, palette, |ui| {
        let question = RichText::new(Words::cut(&words.question));
        ui.label(question.size(15.0).color(palette.text));
        if !words.text.is_empty() {
            let text = RichText::new(Words::cut(&words.text));
            ui.label(text.size(12.5).color(palette.muted));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            for (answer, word) in [(true, &words.yes), (false, &words.no)] {
                let marked = *yes == answer;
                let (fill, ink) = match marked {
                    true => (palette.accent, palette.on_accent()),
                    false => (palette.control_active(), palette.text),
                };
                let button = egui::Button::new(RichText::new(word).size(13.5).color(ink))
                    .fill(fill)
                    .corner_radius(8)
                    .min_size(egui::vec2(84.0, 30.0));
                if ui.add(button).clicked() {
                    done = Some(InBox::Answer(answer));
                }
            }
        });
        ui.add_space(6.0);
        let help = "Arrows and Enter answer it, Escape leaves it for later.";
        ui.label(RichText::new(help).size(12.0).color(palette.muted));
    });
    (done, height)
}

#[derive(Default)]
pub struct Questions {
    open: Vec<Question>,
}

/// The command that tells what came of a question.
fn tells(id: &str, answer: AskAnswer) -> String {
    let command = DispatchCommand::Answer {
        id: id.to_string(),
        answer,
    };
    serde_json::to_string(&command).unwrap_or_default()
}

impl Questions {
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// A question was asked (the fields of `shell.command`): put on the
    /// stack, unless it is there. The command that says that it is shown.
    pub fn asked(
        &mut self,
        stack: &mut Stack,
        fields: &[(String, String)],
        now: Instant,
    ) -> Option<String> {
        let field = |wanted: &str| {
            fields
                .iter()
                .find(|(name, _)| name == wanted)
                .map_or("", |(_, value)| value.trim())
        };
        let or = |word: &'static str, name: &str| match field(name) {
            "" => word.to_string(),
            said => said.chars().take(24).collect(),
        };
        let (id, question) = (field("id"), field("question"));
        let process = field("process").parse().ok()?;
        if id.is_empty() || question.is_empty() {
            return None;
        }
        // (One whose card was lost has it back: nobody could answer it.)
        self.open
            .retain(|open| open.id != id || stack.has(open.card));
        if !self.open.iter().any(|open| open.id == id) {
            let (yes, no) = (or("Yes", "yes"), or("No", "no"));
            self.open.push(Question {
                id: id.to_string(),
                card: stack.ask(question, field("text"), (&yes, &no), now),
                process,
                words: Words {
                    question: question.to_string(),
                    text: field("text").to_string(),
                    yes,
                    no,
                },
            });
        }
        Some(tells(id, AskAnswer::Shown))
    }

    /// The one that waits the longest: its card, and what it says.
    pub fn first(&self) -> Option<(u32, Words)> {
        let first = self.open.first()?;
        Some((first.card, first.words.clone()))
    }

    /// Whether this card's question still waits for its answer.
    pub fn waits(&self, card: u32) -> bool {
        self.open.iter().any(|open| open.card == card)
    }

    /// A button of a card was pressed: the command that tells the answer,
    /// where the card is a question's.
    pub fn pressed(&mut self, card: u32, key: Option<&str>) -> Option<String> {
        let at = self.open.iter().position(|open| open.card == card)?;
        let answer = match key {
            Some("yes") => AskAnswer::Yes,
            _ => AskAnswer::No,
        };
        Some(tells(&self.open.remove(at).id, answer))
    }

    /// Take back the questions nobody waits for any more.
    pub fn tidy(&mut self, stack: &mut Stack, is_there: impl Fn(u32) -> bool) {
        self.open.retain(|open| {
            let waits = is_there(open.process);
            if !waits {
                stack.remove(open.card);
            }
            waits
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_asked_once_and_answered_once() {
        let (mut questions, mut stack) = (Questions::default(), Stack::default());
        let now = Instant::now();
        let ask = |id: &str, process: u32| {
            DispatchCommand::Ask {
                id: id.to_string(),
                question: "Deploy?".to_string(),
                text: String::new(),
                yes: "Deploy".to_string(),
                no: String::new(),
                process,
            }
            .shell_fields()
            .unwrap()
        };
        assert_eq!(questions.first(), None);
        for _ in 0..2 {
            let told = questions.asked(&mut stack, &ask("a", 1), now).unwrap();
            assert_eq!(told, r#"{"command":"answer","id":"a","answer":"shown"}"#);
        }
        questions.asked(&mut stack, &ask("b", 2), now).unwrap();
        questions.asked(&mut stack, &ask("c", 3), now).unwrap();
        assert_eq!(stack.shown().len(), 3);
        let (card, first) = questions.first().unwrap();
        assert!(questions.waits(card) && !questions.waits(card + 100));
        assert_eq!((&*first.yes, &*first.no), ("Deploy", "No"));
        let words = |at: usize| stack.shown()[0].actions[at].1.clone();
        assert_eq!(
            (words(0), words(1)),
            ("Deploy".to_string(), "No".to_string())
        );

        // A card that was lost comes back when it is asked again.
        let lost = stack.shown()[0].id;
        stack.remove(lost);
        questions.asked(&mut stack, &ask("a", 1), now).unwrap();
        assert_eq!(stack.shown().len(), 3);

        // Who asked the first is gone; the others are answered.
        questions.tidy(&mut stack, |process| process != 1);
        let cards: Vec<u32> = stack.shown().iter().map(|note| note.id).collect();
        assert_eq!(cards.len(), 2);
        assert!(questions
            .pressed(cards[0], Some("yes"))
            .unwrap()
            .contains(r#""b","answer":"yes""#));
        assert!(questions
            .pressed(cards[1], Some("no"))
            .unwrap()
            .contains(r#""c","answer":"no""#));
        assert!(questions.is_empty() && questions.pressed(cards[0], Some("yes")).is_none());
        // Nothing to ask, or nobody to answer: no card.
        assert_eq!(questions.asked(&mut stack, &[], now), None);
    }

    /// What the keys do in the box, and that it fits what it says.
    #[test]
    fn a_question_is_answered_by_the_keyboard() {
        use egui::Key::{ArrowLeft, ArrowRight, Enter, Escape, Tab};
        let words = Words {
            question: "Deploy?".to_string(),
            text: "Version 1.4".to_string(),
            yes: "Ship it".to_string(),
            no: "Not now".to_string(),
        };
        let after = |keys: &[egui::Key]| {
            let (context, mut yes) = (egui::Context::default(), false);
            let settings = gevrek_ui::Settings::default();
            let palette = settings.resolve(egui::Theme::Dark, egui::Color32::RED);
            let size = words.box_size();
            keys.iter().find_map(|key| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(size.0 as f32, size.1 as f32),
                    )),
                    events: vec![egui::Event::Key {
                        key: *key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let mut done = None;
                let mut output = context.run_ui(input, |ui| {
                    done = done.or(draw_box(ui, &palette, &words, &mut yes).0);
                });
                output.textures_delta.clear();
                done
            })
        };
        assert_eq!(after(&[Enter]), Some(InBox::Answer(false)));
        assert_eq!(after(&[ArrowLeft, Enter]), Some(InBox::Answer(true)));
        assert_eq!(after(&[Tab, Enter]), Some(InBox::Answer(true)));
        assert_eq!(after(&[Tab, ArrowRight, Enter]), Some(InBox::Answer(false)));
        assert_eq!(after(&[Escape]), Some(InBox::Later));
        assert_eq!(after(&[ArrowLeft]), None);
        let long = Words {
            question: "\u{fc}ber ".repeat(200),
            ..words.clone()
        };
        assert!(long.box_size().1 > words.box_size().1 && long.box_size().1 <= 540);
        // Nothing of a long one is cut: it is as tall as it says it has to be.
        let settings = gevrek_ui::Settings::default();
        let palette = settings.resolve(egui::Theme::Dark, egui::Color32::RED);
        let of = |words: &Words| {
            crate::dialog::settled(BOX_WIDTH, |ui| draw_box(ui, &palette, words, &mut false).1)
        };
        let (short, tall) = (of(&words), of(&long));
        assert!(short.0 == short.1 && tall.0 == tall.1 && tall.1 > short.1);
    }

    /// Draw the cards of questions, to look at:
    ///
    ///     GEVREK_LOOK_OUT=ask.png cargo test -p gevrek-shell \
    ///         the_questions_are_drawn_to_be_looked_at -- --ignored
    #[test]
    #[ignore = "draws a picture to look at: GEVREK_LOOK_OUT=<file>"]
    fn the_questions_are_drawn_to_be_looked_at() {
        use crate::notifications::{draw_cards, height, NOTE_WIDTH};
        let out = std::env::var("GEVREK_LOOK_OUT").expect("GEVREK_LOOK_OUT: a file");
        let (mut stack, now) = (Stack::default(), Instant::now());
        stack.ask("Deploy?", "", ("Yes", "No"), now);
        stack.ask(
            "Deploy?",
            "Version 1.4 to production",
            ("Ship it", "Not now"),
            now,
        );
        let long = "Delete the 14 branches that were merged into main, here and on the server, and forget them?";
        stack.ask(long, "", ("Yes", "No"), now);
        let size = (NOTE_WIDTH, height(&stack));
        let mut painter = gevrek_ui::picture::Painter::sized(size).unwrap();
        let context = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        gevrek_ui::theme::install_fonts(&context, false);
        let accent = egui::Color32::from_rgb(64, 224, 208);
        let palette = settings.resolve(egui::Theme::Dark, accent);
        gevrek_ui::theme::apply(&context, &palette, &settings);
        let mut pixels = Vec::new();
        for step in 0..4 {
            pixels = painter.frame_of(&context, 10.0 + f64::from(step) * 0.4, Vec::new(), |ui| {
                draw_cards(ui, &palette, &stack, true);
            });
        }
        painter.save(&pixels, std::path::Path::new(&out)).unwrap();
    }
}
