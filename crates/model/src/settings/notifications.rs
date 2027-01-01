//! What programs tell, and the rules for it.

use super::*;

/// The corner of the display notifications are shown in.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum NotificationCorner {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

/// How notifications are shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct NotificationsProfile {
    pub corner: NotificationCorner,
    /// How many are shown at once; the others wait their turn. 1 to 10.
    pub shown: u32,
    /// How long one stays that does not say itself, in seconds. 1 to 60.
    pub stay_seconds: u32,
    /// A sound when one arrives (the desktop's sound for a message, or
    /// the one the sender names). Not while do not disturb is on, unless
    /// the sender says it cannot wait; not when the sender asks for none.
    pub sound: bool,
    /// What is done with the notifications of some programs. The first rule
    /// that is for the sender counts.
    pub rules: Vec<NotificationRule>,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// When a program's notifications are heard.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RuleSound {
    /// As the others: where sounds are on.
    #[default]
    Usual,
    /// Though the others are not. (Not while do not disturb holds them
    /// back, nor where the sender asks for silence.)
    Always,
    Never,
}

/// What is done with a program's notifications.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct NotificationRule {
    /// Who sends them, as the notification centre calls it (`Firefox`), or
    /// on Linux the name of its desktop entry; a `*` stands for any
    /// letters. Upper and lower case are the same. gevrek's own are
    /// `gevrek`.
    pub app: String,
    /// They are shown on a card when they arrive.
    pub popup: bool,
    /// They are kept in the notification centre.
    pub history: bool,
    pub sound: RuleSound,
    /// They are shown and heard while do not disturb is on, too.
    pub through: bool,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for NotificationRule {
    fn default() -> Self {
        Self {
            app: String::new(),
            popup: true,
            history: true,
            sound: RuleSound::Usual,
            through: false,
            extra: Default::default(),
        }
    }
}

impl Default for NotificationsProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            corner: NotificationCorner::TopRight,
            shown: 5,
            stay_seconds: 6,
            sound: false,
            rules: Vec::new(),
        }
    }
}

impl NotificationsProfile {
    /// What is done with what one of these names sends.
    pub fn rule_for(&self, names: &[&str]) -> NotificationRule {
        let rule = self.rules.iter().find(|rule| {
            let is = |name: &&str| !name.is_empty() && crate::layer_rules::matches(&rule.app, name);
            !rule.app.trim().is_empty() && names.iter().any(is)
        });
        rule.cloned().unwrap_or_default()
    }

    pub(super) fn doubts(&self) -> Vec<ConfigIssue> {
        let all = self.rules.iter().enumerate();
        all.filter(|(_, rule)| rule.app.trim().is_empty())
            .map(|(index, _)| {
                ConfigIssue::warning(
                    format!("desktop.shell.notifications.rules[{index}].app"),
                    "a rule for no program does nothing",
                )
            })
            .collect()
    }

    /// How many are shown at once, within what makes sense.
    pub fn shown_at_once(&self) -> usize {
        self.shown.clamp(1, 10) as usize
    }

    /// How long one stays, within what makes sense.
    pub fn stay(&self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.stay_seconds.clamp(1, 60)))
    }
}
