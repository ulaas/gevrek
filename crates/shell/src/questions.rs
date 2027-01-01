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
            });
        }
        Some(tells(id, AskAnswer::Shown))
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
        for _ in 0..2 {
            let told = questions.asked(&mut stack, &ask("a", 1), now).unwrap();
            assert_eq!(told, r#"{"command":"answer","id":"a","answer":"shown"}"#);
        }
        questions.asked(&mut stack, &ask("b", 2), now).unwrap();
        questions.asked(&mut stack, &ask("c", 3), now).unwrap();
        assert_eq!(stack.shown().len(), 3);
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
