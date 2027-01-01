//! How windows look: colours, borders, effects.

use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct AppearanceProfile {
    pub border_enabled: bool,
    pub border_width: i32,
    pub border_offset: i32,
    pub border_style: BorderStyle,
    pub active_border_color: (u8, u8, u8),
    pub inactive_border_color: (u8, u8, u8),
    pub active_border_alpha: u8,
    pub inactive_border_alpha: u8,
    /// Base alpha for every managed window before focus-relative effects.
    pub window_opacity: u8,
    /// Apply a lower effective alpha to unfocused managed windows.
    pub dim_inactive: bool,
    /// Maximum effective alpha for an inactive window when dimming is enabled.
    pub inactive_window_opacity: u8,
    /// Keep fullscreen windows fully opaque even while they are not focused.
    pub dim_fullscreen: bool,
    /// Tab strip shown above containers holding 2+ windows.
    pub stackbar: StackbarProfile,
    /// Master switch for the transparency system.
    /// When false, every managed window renders fully opaque regardless of
    /// the configured opacity values; `toggle-transparency` flips this at
    /// runtime.
    pub transparency_enabled: bool,
    /// For eyes that need it: the borders of the windows are drawn wide
    /// and in colours that stand out whatever is behind them (white
    /// around the window with the keyboard, grey around the others),
    /// whatever the settings above and the theme say; the desktop's own
    /// surfaces (the panel, the launcher, notifications, the lock screen)
    /// take their high-contrast colours, and applications are told that
    /// more contrast is wanted.
    pub high_contrast: bool,
    /// Base16 theme driving border and stackbar accent colors. Explicit
    /// per-color settings override theme-derived colors.
    pub theme: ThemeProfile,
    /// Transparent border reservation: tiled windows are shrunk by `size` on
    /// every edge as if a border were drawn, but no border is rendered
    ///.
    pub invisible_borders: InvisibleBordersProfile,
    /// Drawn effects around and over windows: shadow, glow, a gradient
    /// border, a tint. All off by default.
    pub effects: WindowEffectsProfile,
    /// The border and glow of floating windows, set apart from those of
    /// the tiled ones (the settings above).
    pub floating: FloatingAppearance,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// Effects drawn around and over the managed windows. They are drawn by the
/// window manager itself (not by the programs), so they look the same on
/// every window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(default)]
pub struct WindowEffectsProfile {
    /// Radius of the corners of the drawn border, glow and shadow, in pixels.
    pub corner_radius: CornerRadius,
    pub shadow: ShadowEffect,
    pub glow: GlowEffect,
    pub gradient: BorderGradient,
    pub tint: TintEffect,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl WindowEffectsProfile {
    /// Whether anything is drawn around the windows (the tint is drawn over
    /// them and does not count here).
    pub fn draws_around(&self) -> bool {
        self.shadow.enabled || self.glow.enabled || self.gradient.enabled
    }

    pub fn any(&self) -> bool {
        self.draws_around() || self.tint.enabled
    }

    /// How far the drawing reaches beyond the border, in pixels.
    pub fn margin(&self) -> i32 {
        let mut margin = 0;
        if self.shadow.enabled {
            // (Numbers out of a file, of any size: none of this overflows.)
            let far = |value: i32| value.checked_abs().unwrap_or(i32::MAX);
            let reach = i32::try_from(self.shadow.radius)
                .unwrap_or(i32::MAX)
                .saturating_add(far(self.shadow.offset_x).max(far(self.shadow.offset_y)));
            margin = margin.max(reach);
        }
        if self.glow.enabled {
            margin = margin.max(i32::try_from(self.glow.radius).unwrap_or(i32::MAX));
        }
        margin.clamp(0, 160)
    }
}

/// A corner radius in pixels (10 by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct CornerRadius(pub u32);

impl Default for CornerRadius {
    fn default() -> Self {
        Self(10)
    }
}

/// A soft shadow under every window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ShadowEffect {
    pub enabled: bool,
    /// How far the shadow fades out, in pixels.
    pub radius: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub color: (u8, u8, u8),
    /// Strength under the focused window, 0-255.
    pub opacity: u8,
    /// Strength under the other windows, 0-255.
    pub inactive_opacity: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for ShadowEffect {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            radius: 28,
            offset_x: 0,
            offset_y: 8,
            color: (0, 0, 0),
            opacity: 150,
            inactive_opacity: 90,
        }
    }
}

/// A coloured light around the focused window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct GlowEffect {
    pub enabled: bool,
    /// How far the light reaches, in pixels.
    pub radius: u32,
    /// Its colour; the border's colour when not given.
    pub color: Option<(u8, u8, u8)>,
    /// Strength around the focused window, 0-255.
    pub opacity: u8,
    /// Strength around the other windows, 0-255 (0: only the focused one glows).
    pub inactive_opacity: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for GlowEffect {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            radius: 18,
            color: None,
            opacity: 170,
            inactive_opacity: 0,
        }
    }
}

/// The border runs from its own colour into a second one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct BorderGradient {
    pub enabled: bool,
    /// The colour the focused window's border runs into.
    pub active_end: (u8, u8, u8),
    /// The colour the other windows' borders run into.
    pub inactive_end: (u8, u8, u8),
    /// Direction of the run, in degrees (0: left to right, 90: top to bottom).
    pub angle: f32,
    /// Seconds for one turn of the focused window's gradient; 0 keeps it still.
    pub spin_seconds: f32,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for BorderGradient {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            active_end: (200, 80, 255),
            inactive_end: (40, 45, 60),
            angle: 45.0,
            spin_seconds: 0.0,
        }
    }
}

/// A veil of colour over windows, to set the focused one apart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct TintEffect {
    pub enabled: bool,
    pub color: (u8, u8, u8),
    /// Strength over the windows that are not focused, 0-255.
    pub inactive_opacity: u8,
    /// Strength over the focused window, 0-255 (0: none).
    pub active_opacity: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for TintEffect {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            color: (12, 16, 32),
            inactive_opacity: 70,
            active_opacity: 0,
        }
    }
}

impl Default for AppearanceProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            border_enabled: true,
            border_width: 4,
            border_offset: -1,
            border_style: BorderStyle::Rounded,
            active_border_color: (0, 170, 255),
            inactive_border_color: (70, 80, 95),
            active_border_alpha: 255,
            inactive_border_alpha: 180,
            window_opacity: 255,
            dim_inactive: false,
            inactive_window_opacity: 220,
            dim_fullscreen: false,
            stackbar: StackbarProfile::default(),
            transparency_enabled: true,
            high_contrast: false,
            theme: ThemeProfile::default(),
            invisible_borders: InvisibleBordersProfile::default(),
            effects: WindowEffectsProfile::default(),
            floating: FloatingAppearance::softer_than(4, -1, &GlowEffect::default()),
        }
    }
}

/// The border and the glow of a floating window. A window that floats
/// lies over the others, and reads as lighter with a thinner border and
/// less of a glow than the tiled windows have; what is not set here (the
/// colours when they are left out, the border's style, the shadow, the
/// gradient, the corners) is as for every window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct FloatingAppearance {
    /// Floating windows have the look set here. Off: they look as the
    /// tiled windows do, and nothing else of this section is read.
    pub separate: bool,
    pub border_enabled: bool,
    pub border_width: i32,
    pub border_offset: i32,
    /// The border's colour around the focused floating window; the tiled
    /// windows' colour when not given.
    pub active_border_color: Option<(u8, u8, u8)>,
    /// The same for the other floating windows.
    pub inactive_border_color: Option<(u8, u8, u8)>,
    /// How opaque the focused floating window's border is, 0-255; as for
    /// the tiled windows when not given.
    pub active_border_alpha: Option<u8>,
    pub inactive_border_alpha: Option<u8>,
    /// How far the glow reaches around a floating window, in pixels (the
    /// glow itself is switched on and coloured under `effects.glow`).
    pub glow_radius: u32,
    /// Its strength around the focused floating window, 0-255.
    pub glow_opacity: u8,
    /// Its strength around the other floating windows, 0-255.
    pub glow_inactive_opacity: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl FloatingAppearance {
    /// The look that goes with a tiled look: a border one pixel thinner
    /// (never none at all), and two thirds of the glow, in reach and in
    /// strength. The colours are the tiled windows'.
    pub fn softer_than(border_width: i32, border_offset: i32, glow: &GlowEffect) -> Self {
        let two_thirds = |value: u32| value.saturating_mul(2).div_ceil(3);
        Self {
            extra: Default::default(),
            separate: true,
            border_enabled: true,
            border_width: if border_width > 1 {
                border_width - 1
            } else {
                border_width
            },
            border_offset,
            active_border_color: None,
            inactive_border_color: None,
            active_border_alpha: None,
            inactive_border_alpha: None,
            glow_radius: two_thirds(glow.radius),
            glow_opacity: two_thirds(u32::from(glow.opacity)) as u8,
            glow_inactive_opacity: two_thirds(u32::from(glow.inactive_opacity)) as u8,
        }
    }

    /// The look that goes with the rest of an appearance (see
    /// [`Self::softer_than`]).
    pub fn softer_than_tiled(appearance: &AppearanceProfile) -> Self {
        Self::softer_than(
            appearance.border_width,
            appearance.border_offset,
            &appearance.effects.glow,
        )
    }
}

impl Default for FloatingAppearance {
    fn default() -> Self {
        Self::softer_than(4, -1, &GlowEffect::default())
    }
}

/// Base16 theme selection: a built-in palette plus the
/// accent slot used for the active border and stackbar accent. Resolution
/// lives in `crate::theme`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ThemeProfile {
    /// Built-in Base16 palette name (see `crate::theme::BASE16_PALETTES`);
    /// `None` disables theming. `wallpaper`: a whole palette made from the
    /// colour that stands out in the wallpaper (Material You's way, as
    /// `scheme` says), its accent that colour.
    pub palette: Option<String>,
    /// Base16 accent slot (`base00`..`base0F`); defaults to `base0D` when a
    /// palette is configured. `wallpaper`: the colour that stands out in
    /// the wallpaper, with or without a palette. `#rrggbb`: a colour of
    /// your own, with or without a palette.
    pub accent: Option<String>,
    /// The kind of palette made from the wallpaper (`palette: wallpaper`).
    pub scheme: WallpaperScheme,
    /// Other programs given the palette's colours, by name: `gtk` (GTK 3
    /// and 4, and the desktop's dark or light wish), `qt` (KDE's colour
    /// scheme, qt5ct and qt6ct), `kitty`, `foot`, `alacritty`, `wezterm`,
    /// `beacon` (1.0.10 or later), `windows-terminal` (a colour scheme
    /// called gevrek), `windows` (Windows' own accent colour and dark or light apps), or a template
    /// of one's own (`templates/<name>.json` beside the configuration).
    /// What gevrek wrote for one that is no longer named is taken back.
    pub apply_to: Vec<String>,
    /// Other programs are given the light version of the palette.
    pub light: bool,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// What kind of palette is made from the wallpaper's colour (Material
/// You's schemes).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperScheme {
    /// Calm: the colour, softened, and neutrals tinted by it.
    #[default]
    TonalSpot,
    /// Strong colours.
    Vibrant,
    /// Its hue turned, playful.
    Expressive,
    /// Close to grey.
    Neutral,
    /// As near the wallpaper's colour as can be read.
    Fidelity,
    /// Greys alone, the accent too.
    Monochrome,
}

/// Transparent border reservation: tiled
/// windows are shrunk by `size` on every edge as if a border were drawn, but
/// no border is rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct InvisibleBordersProfile {
    pub enabled: bool,
    /// Width in pixels of the transparent band reserved around every tiled
    /// window.
    pub size: i32,
}

impl Default for InvisibleBordersProfile {
    fn default() -> Self {
        Self {
            enabled: false,
            size: 8,
        }
    }
}

/// Tab strip rendered above a container that holds 2+ windows, showing one
/// tab per window with the focused tab highlighted.
/// Opt-in: disabled by default; `toggle-stackbar` flips
/// `enabled` at runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct StackbarProfile {
    pub enabled: bool,
    /// Height of the tab strip in pixels; the container's windows get the
    /// layout rect minus this strip at the top.
    pub height: i32,
    pub background_color: (u8, u8, u8),
    /// Text (and active-tab accent) color of the focused tab.
    pub active_text_color: (u8, u8, u8),
    /// Text color of unfocused tabs.
    pub inactive_text_color: (u8, u8, u8),
    /// The family of the font the titles are written in, as "Segoe UI" or
    /// "Inter". Empty: the system's own (Segoe UI on Windows, fontconfig's
    /// sans-serif on Linux).
    pub font: String,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for StackbarProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            // (Lower and darker than it was until 2026-11-15, as the
            // panel is; the tab of the window shown is marked in that
            // window's border colour where it has a border, in this
            // one where it has none.)
            height: 30,
            background_color: (22, 22, 28),
            active_text_color: (64, 224, 208),
            inactive_text_color: (170, 172, 184),
            font: String::new(),
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ShadowPolicy {
    /// Respect the target window's native style and Windows compositor policy.
    #[default]
    Default,
    /// Ask DWM to render the native non-client frame and its shadow.
    Enabled,
    /// Disable DWM non-client rendering, including the native shadow.
    Disabled,
}
