//! How windows and workspaces move.

use super::*;

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AnimationCurve {
    Linear,
    EaseIn,
    EaseOut,
    #[default]
    EaseInOut,
    CubicOut,
    BackOut,
    /// A spring that comes to rest without swinging past: quick at first,
    /// then settling.
    Spring,
    /// A spring that swings a little past where it is going and back.
    SpringBouncy,
}

/// How a spring with this much damping (1: just no swing) has moved after
/// the part `t` of its time, when it is at rest at the end of it.
pub(super) fn spring(t: f32, damping: f32) -> f32 {
    if t >= 1.0 {
        return 1.0;
    }
    // Stiff enough to be within a thousandth of rest when the time is up.
    let rate = 6.9 / damping;
    if damping >= 1.0 {
        // No swing: the fastest way to rest.
        return 1.0 - (1.0 + rate * t) * (-rate * t).exp();
    }
    let swing = rate * (1.0 - damping * damping).sqrt();
    let decay = (-damping * rate * t).exp();
    1.0 - decay * ((swing * t).cos() + damping * rate / swing * (swing * t).sin())
}

/// Where a spring is, measured from where it comes to rest, after the part
/// `t` of its time: it began `displacement` away, moving at `velocity`
/// (away from rest is the direction of `displacement`; per whole time).
/// With `displacement` -1 and no velocity this is `spring(t, damping) - 1`.
pub(super) fn spring_motion(t: f32, damping: f32, displacement: f32, velocity: f32) -> f32 {
    if t >= 1.0 {
        return 0.0;
    }
    let t = t.max(0.0);
    let rate = 6.9 / damping;
    if damping >= 1.0 {
        return (displacement + (velocity + rate * displacement) * t) * (-rate * t).exp();
    }
    let swing = rate * (1.0 - damping * damping).sqrt();
    let decay = (-damping * rate * t).exp();
    decay
        * (displacement * (swing * t).cos()
            + (velocity + damping * rate * displacement) / swing * (swing * t).sin())
}

impl AnimationCurve {
    /// The damping of the springs (1: just no swing); `None` for the curves
    /// that are a path through time and not a spring.
    pub fn spring_damping(self) -> Option<f32> {
        match self {
            Self::Spring => Some(1.0),
            Self::SpringBouncy => Some(0.55),
            _ => None,
        }
    }

    /// For the springs: how far from its end a movement still is after the
    /// part `t` of its time, when it began `displacement` from the end and
    /// already moving at `velocity` (in the same unit, per whole time of
    /// the movement). This is what lets a movement that interrupts another
    /// go on at the speed the first one had, instead of starting from rest.
    /// `None` for the other curves: they have no speed to take over.
    pub fn spring_remaining(self, t: f32, displacement: f32, velocity: f32) -> Option<f32> {
        self.spring_damping()
            .map(|damping| spring_motion(t, damping, displacement, velocity))
    }

    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => 1.0 - (1.0 - t).powi(2),
            Self::EaseInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
            Self::CubicOut => 1.0 - (1.0 - t).powi(3),
            Self::BackOut => {
                let c1 = 1.70158;
                let c3 = c1 + 1.0;
                1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
            }
            Self::Spring => spring(t, 1.0),
            Self::SpringBouncy => spring(t, 0.55),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct AnimationChannelProfile {
    pub enabled: bool,
    pub duration_ms: u32,
    pub curve: AnimationCurve,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl AnimationChannelProfile {
    pub const fn new(enabled: bool, duration_ms: u32, curve: AnimationCurve) -> Self {
        Self {
            extra: crate::Extra::new(),
            enabled,
            duration_ms,
            curve,
        }
    }
}

impl Default for AnimationChannelProfile {
    fn default() -> Self {
        Self::new(true, 180, AnimationCurve::EaseInOut)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct AnimationProfile {
    pub enabled: bool,
    /// Nothing moves across the screen: windows and workspaces are at
    /// their new places at once, whatever the channels below say. What
    /// stays where it is and only changes (a border's colour, a window
    /// fading in or out) still does. For people whom movement on the
    /// screen makes unwell, and for anyone who finds it in the way.
    pub reduce_motion: bool,
    /// How fast every animation runs, the window manager's and the
    /// shell's, in percent (25-400): 200 takes half the time.
    pub speed: u32,
    /// How many times a second what moves is moved on, at most (30-240).
    /// Not given: once for each picture the display shows, at whatever
    /// rate that is. Given, it is kept to in whole pictures of the
    /// display, the nearest there is: 60 on a display of 120 Hz is every
    /// second one, and more than the display shows is as much as it
    /// shows. (How long a movement takes does not depend on it.)
    #[schemars(range(min = 30, max = 240))]
    pub fps: Option<u32>,
    pub layout: AnimationChannelProfile,
    pub workspace: AnimationChannelProfile,
    pub border: AnimationChannelProfile,
    pub window: AnimationChannelProfile,
    pub window_enter_style: WindowTransitionStyle,
    pub window_exit_style: WindowTransitionStyle,
    /// How one workspace gives way to another: `slide` (the old one goes
    /// out sideways as the new one comes in), `slide_vertical` (upwards
    /// and downwards), `fade` (the old one fades as the new one appears).
    /// On Windows, where a window is seen wherever it is, a workspace
    /// comes from a side on which no other display lies, and the old one
    /// goes out only where its way is clear of other displays too (else
    /// it is gone at once).
    pub workspace_style: WorkspaceTransitionStyle,
    /// On Windows: when one workspace gives way to another, pictures of
    /// the windows slide and the windows themselves stay where they are
    /// (unseen until the movement is over). Their programs are then not
    /// told of a new place sixty times a second, which costs less and is
    /// smoother with programs that are slow to follow. Off: the windows
    /// themselves are moved. (A window whose picture cannot be had is
    /// moved itself either way. On Linux the compositor draws every
    /// window itself and has no use for this.)
    pub workspace_slides_as_pictures: bool,
    /// On Windows: while a workspace's windows slide, their shadow and
    /// glow are left out, and are back when the windows have arrived.
    /// They are large see-through pictures, and carrying them along at
    /// every frame is most of what a change of workspace costs the
    /// graphics card. The border itself stays.
    pub workspace_slides_without_shadows: bool,
    /// The changes of the whole picture: between the desktop and the
    /// lock screen, and between the login and the desktop.
    pub session: SessionChangeProfile,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// How the desktop and the lock screen, and the login and the desktop,
/// change into each other: the picture goes under a veil and the other
/// comes out from under it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SessionChangeProfile {
    /// Off: the lock screen and the desktop are there at once.
    pub enabled: bool,
    /// How long the desktop takes to go under the veil (the lock screen
    /// then comes out in about as long again; between login and desktop,
    /// through black, it is a little longer).
    pub duration_ms: u32,
    /// The veil is the wallpaper blurred (off: a plain dark one).
    pub blur: bool,
    /// The picture goes dark from its edges first and clears there last.
    pub vignette: bool,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for SessionChangeProfile {
    fn default() -> Self {
        Self {
            enabled: true,
            duration_ms: 480,
            blur: true,
            vignette: true,
            extra: Default::default(),
        }
    }
}

impl AnimationProfile {
    pub fn channels(&self) -> [(&'static str, &AnimationChannelProfile); 4] {
        [
            ("layout", &self.layout),
            ("workspace", &self.workspace),
            ("border", &self.border),
            ("window", &self.window),
        ]
    }

    /// How long something takes at `speed` that takes `ms` at 100.
    pub fn at_speed(&self, ms: u32) -> u32 {
        let speed = self.speed.clamp(25, 400);
        ((u64::from(ms) * 100 + u64::from(speed) / 2) / u64::from(speed)) as u32
    }

    /// This with every duration as long as `speed` makes it, and the speed
    /// then 100: what is carried out.
    pub fn scaled(&self) -> AnimationProfile {
        let mut scaled = self.clone();
        for channel in [
            &mut scaled.layout,
            &mut scaled.workspace,
            &mut scaled.border,
            &mut scaled.window,
        ] {
            channel.duration_ms = self.at_speed(channel.duration_ms);
        }
        scaled.session.duration_ms = self.at_speed(self.session.duration_ms);
        scaled.speed = 100;
        scaled
    }

    /// The time from one frame of a movement to the next that `fps` asks
    /// for; `None`: the display's own.
    pub fn frame_interval_ms(&self) -> Option<u32> {
        self.fps.map(|fps| (1000 / fps.max(1)).max(1))
    }
}

impl Default for AnimationProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: true,
            reduce_motion: false,
            speed: 100,
            fps: None,
            layout: AnimationChannelProfile::new(true, 180, AnimationCurve::EaseInOut),
            workspace: AnimationChannelProfile::new(true, 240, AnimationCurve::CubicOut),
            border: AnimationChannelProfile::new(true, 140, AnimationCurve::EaseOut),
            window: AnimationChannelProfile::new(true, 220, AnimationCurve::BackOut),
            window_enter_style: WindowTransitionStyle::Scale,
            window_exit_style: WindowTransitionStyle::Fade,
            workspace_style: WorkspaceTransitionStyle::Slide,
            workspace_slides_as_pictures: false,
            workspace_slides_without_shadows: false,
            session: SessionChangeProfile::default(),
        }
    }
}

/// How one workspace gives way to another.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceTransitionStyle {
    /// Sideways: the old one out, the new one in.
    #[default]
    Slide,
    /// Up and down.
    SlideVertical,
    /// The old one fades, the new one appears.
    Fade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WindowTransitionStyle {
    None,
    Fade,
    Slide,
    Scale,
}
