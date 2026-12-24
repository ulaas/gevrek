//! The theme's colours as other programs are given them: a whole palette
//! (Base16's sixteen, and a few named roles beside), from a built-in
//! palette or made from the wallpaper's colour, and templates filled in
//! with it.
//!
//! A palette made from the wallpaper is Material You's: the colour that
//! stands out in the wallpaper is its source, and the scheme
//! (`ThemeProfile::scheme`) says what is made of it. Its sixteen are laid
//! out as Base16 lays its own: eight from the background to the brightest
//! text, then red, orange, yellow, green, cyan, blue, purple and brown,
//! each turned towards the source's hue so that they belong together.
//!
//! A template is any text with `{{name-hex}}` in it, Base16's way: the
//! many templates written for Base16 fill in as they are.

use crate::settings::{ThemeProfile, WallpaperScheme};
use crate::theme::{self, find_palette, palette_follows_wallpaper};
use material_colors::blend::harmonize;
use material_colors::color::Rgb;
use material_colors::dynamic_color::Variant;
use material_colors::hct::Hct;
use material_colors::theme::ThemeBuilder;

pub type Colour = (u8, u8, u8);

/// A whole palette, as other programs are given it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colours {
    /// What it is called (`Gruvbox Dark`, `Wallpaper`).
    pub name: String,
    /// `base00`..`base0F`: the background up to the brightest text, then
    /// the eight hues.
    pub base: [Colour; 16],
    /// The colour of what is active.
    pub accent: Colour,
    /// Text on the accent.
    pub on_accent: Colour,
    /// A light palette (dark text on a light background).
    pub light: bool,
}

/// The named roles, beside Base16's slots, with the slot each is where it
/// is not a colour of its own.
pub const ROLES: &[&str] = &[
    "background",
    "surface",
    "selection",
    "muted",
    "subtle",
    "text",
    "bright",
    "error",
    "warning",
    "ok",
    "info",
    "accent",
    "on_accent",
];

impl Colours {
    /// A colour by its name: a slot (`base0D`) or a role (`accent`).
    pub fn named(&self, name: &str) -> Option<Colour> {
        if let Some(index) = theme::accent_index(name) {
            return Some(self.base[index]);
        }
        Some(match name {
            "background" => self.base[0x00],
            "surface" => self.base[0x01],
            "selection" => self.base[0x02],
            "muted" => self.base[0x03],
            "subtle" => self.base[0x04],
            "text" => self.base[0x05],
            "bright" => self.base[0x07],
            "error" => self.base[0x08],
            "warning" => self.base[0x0A],
            "ok" => self.base[0x0B],
            "info" => self.base[0x0C],
            "accent" => self.accent,
            "on_accent" => self.on_accent,
            _ => return None,
        })
    }

    /// The terminal's sixteen colours (black, red, green, yellow, blue,
    /// magenta, cyan, white, then the bright ones), Base16's way.
    pub fn ansi(&self) -> [Colour; 16] {
        let b = &self.base;
        let (dark, bright) = if self.light {
            (b[0x07], b[0x00])
        } else {
            (b[0x00], b[0x07])
        };
        let hues = [b[0x08], b[0x0B], b[0x0A], b[0x0D], b[0x0E], b[0x0C]];
        let mut all = [(0, 0, 0); 16];
        all[0] = dark;
        all[1..7].copy_from_slice(&hues);
        all[7] = b[0x05];
        all[8] = b[0x03];
        all[9..15].copy_from_slice(&hues);
        all[15] = bright;
        all
    }
}

/// `#rrggbb`.
pub fn hex((red, green, blue): Colour) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// Text that reads on `on`: near black or near white.
pub fn text_on(on: Colour) -> Colour {
    if luminance(on) > 0.4 {
        (16, 16, 20)
    } else {
        (250, 250, 252)
    }
}

/// How light a colour is to the eye (WCAG's relative luminance).
pub fn luminance((red, green, blue): Colour) -> f64 {
    let linear = |part: u8| {
        let part = f64::from(part) / 255.0;
        if part <= 0.039_28 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
}

/// How far apart two colours are to the eye (WCAG's contrast ratio, 1 to 21).
pub fn contrast(one: Colour, other: Colour) -> f64 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

fn rgb((red, green, blue): Colour) -> Rgb {
    Rgb::new(red, green, blue)
}

fn back(colour: Rgb) -> Colour {
    (colour.red, colour.green, colour.blue)
}

/// The colour with the tone (lightness, 0-100) given, its hue and chroma
/// kept as far as they can be at that tone.
fn at_tone(colour: Colour, tone: f64) -> Colour {
    let mut hct = Hct::new(rgb(colour));
    hct.set_tone(tone);
    back(hct.into())
}

/// Shades of a colour, from light to dark, the colour itself fourth (as
/// Windows' accent palette is laid out).
pub fn shades(colour: Colour) -> [Colour; 8] {
    let tone = Hct::new(rgb(colour)).get_tone();
    let mut all = [colour; 8];
    for (index, step) in [30.0, 20.0, 10.0, 0.0, -10.0, -20.0, -30.0, -40.0]
        .into_iter()
        .enumerate()
    {
        if step != 0.0 {
            all[index] = at_tone(colour, (tone + step).clamp(4.0, 98.0));
        }
    }
    all
}

fn variant(scheme: WallpaperScheme) -> Variant {
    match scheme {
        WallpaperScheme::TonalSpot => Variant::TonalSpot,
        WallpaperScheme::Vibrant => Variant::Vibrant,
        WallpaperScheme::Expressive => Variant::Expressive,
        WallpaperScheme::Neutral => Variant::Neutral,
        WallpaperScheme::Fidelity => Variant::Fidelity,
        WallpaperScheme::Monochrome => Variant::Monochrome,
    }
}

/// A palette made from a colour (the wallpaper's), Material You's way.
pub fn from_source(source: Colour, scheme: WallpaperScheme, light: bool) -> Colours {
    let built = ThemeBuilder::with_source(rgb(source))
        .variant(variant(scheme))
        .build();
    let made = if light {
        built.schemes.light
    } else {
        built.schemes.dark
    };
    let on_surface = back(made.on_surface);
    // The eight from the background to the brightest: Material's
    // surfaces and texts, and two beyond its text.
    let ramp = [
        back(made.surface),
        back(made.surface_container),
        back(made.surface_container_highest),
        back(made.outline),
        back(made.on_surface_variant),
        on_surface,
        at_tone(on_surface, if light { 6.0 } else { 95.0 }),
        at_tone(on_surface, if light { 2.0 } else { 99.0 }),
    ];
    // The hues, Base16's red to brown, each turned towards the source and
    // made as light as reads on the background.
    let tone = if light { 42.0 } else { 74.0 };
    let monochrome = scheme == WallpaperScheme::Monochrome;
    let hue = |stock: u32| {
        let stock = (
            ((stock >> 16) & 0xFF) as u8,
            ((stock >> 8) & 0xFF) as u8,
            (stock & 0xFF) as u8,
        );
        let mut hct = Hct::new(harmonize(rgb(stock), rgb(source)));
        hct.set_chroma(if monochrome { 0.0 } else { 48.0 });
        hct.set_tone(tone);
        back(hct.into())
    };
    let accent = back(made.primary);
    let base = [
        ramp[0],
        ramp[1],
        ramp[2],
        ramp[3],
        ramp[4],
        ramp[5],
        ramp[6],
        ramp[7],
        hue(0xe0_40_40),
        hue(0xe8_8a_30),
        hue(0xe0_c0_40),
        hue(0x50_b0_50),
        hue(0x40_b8_c0),
        accent,
        back(made.tertiary),
        back(made.secondary),
    ];
    Colours {
        name: "Wallpaper".to_string(),
        base,
        accent,
        on_accent: back(made.on_primary),
        light,
    }
}

/// A built-in palette, its light version where that is asked for (its
/// eight from the background up turned around).
fn of_builtin(palette: &theme::Base16Palette, light: bool) -> [Colour; 16] {
    let mut base = palette.colors;
    let is_light = luminance(base[0]) > 0.5;
    if light != is_light {
        base[..8].reverse();
    }
    base
}

/// The theme's whole palette: the built-in one it names, or the one made
/// from the wallpaper (where its colour is known); its accent the slot it
/// names, the wallpaper's colour, or one of the person's own. `None`: the theme names no palette
/// (or the wallpaper's is not known yet).
pub fn colours_of(theme_profile: &ThemeProfile, wallpaper: Option<Colour>) -> Option<Colours> {
    let light = theme_profile.light;
    let mut colours = if palette_follows_wallpaper(theme_profile) {
        from_source(wallpaper?, theme_profile.scheme, light)
    } else {
        let palette = find_palette(theme_profile.palette.as_deref()?)?;
        let base = of_builtin(palette, light);
        Colours {
            name: palette.name.to_string(),
            base,
            accent: base[theme::DEFAULT_ACCENT_INDEX],
            on_accent: text_on(base[theme::DEFAULT_ACCENT_INDEX]),
            light,
        }
    };
    if let Some(own) = theme::own_accent(theme_profile) {
        colours.accent = own;
        colours.on_accent = text_on(own);
    } else if let Some(index) = theme_profile
        .accent
        .as_deref()
        .and_then(theme::accent_index)
    {
        colours.accent = colours.base[index];
        colours.on_accent = text_on(colours.accent);
    } else if let Some(from) = wallpaper.filter(|_| {
        theme::follows_wallpaper(theme_profile) && !palette_follows_wallpaper(theme_profile)
    }) {
        colours.accent = from;
        colours.on_accent = text_on(from);
    }
    Some(colours)
}

/// The accent the desktop shows for the wallpaper's colour: that colour,
/// or, where the whole palette is made from the wallpaper, that palette's
/// accent (made from it).
pub fn accent_for_wallpaper(theme_profile: &ThemeProfile, wallpaper: Colour) -> Colour {
    if palette_follows_wallpaper(theme_profile) {
        if let Some(colours) = colours_of(theme_profile, Some(wallpaper)) {
            return colours.accent;
        }
    }
    wallpaper
}

/// The name in a lower-case, dashed form (`gruvbox-dark`).
pub fn slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() {
            slug.extend(ch.to_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_string()
}

/// What a template's `{{...}}` stands for, by its name: a colour's
/// `<name>-hex` (`rrggbb`), `-hex-r`/`-g`/`-b` (its two digits),
/// `-hex-bgr`, `-rgb-r`/`-g`/`-b` (0-255), `-dec-r`/`-g`/`-b` (0-1),
/// where the name is a slot (`base0D`) or a role (`accent`); and the
/// palette's `scheme-name`, `scheme-slug`, `scheme-author`,
/// `scheme-variant` (`dark` or `light`) and `scheme-is-dark-variant` /
/// `scheme-is-light-variant` (`true` or `false`).
pub fn value_of(colours: &Colours, key: &str) -> Option<String> {
    match key {
        "scheme-name" => return Some(colours.name.clone()),
        "scheme-slug" => return Some(slug(&colours.name)),
        "scheme-author" => return Some("gevrek".to_string()),
        "scheme-system" => return Some("base16".to_string()),
        "scheme-variant" => return Some(if colours.light { "light" } else { "dark" }.to_string()),
        "scheme-is-dark-variant" => return Some((!colours.light).to_string()),
        "scheme-is-light-variant" => return Some(colours.light.to_string()),
        _ => {}
    }
    for (suffix, form) in [
        ("-hex-bgr", 0),
        ("-hex-r", 1),
        ("-hex-g", 2),
        ("-hex-b", 3),
        ("-rgb-r", 4),
        ("-rgb-g", 5),
        ("-rgb-b", 6),
        ("-dec-r", 7),
        ("-dec-g", 8),
        ("-dec-b", 9),
        ("-hex", 10),
    ] {
        let Some(name) = key.strip_suffix(suffix) else {
            continue;
        };
        let (red, green, blue) = colours.named(name)?;
        let dec = |part: u8| format!("{:.4}", f64::from(part) / 255.0);
        return Some(match form {
            0 => format!("{blue:02x}{green:02x}{red:02x}"),
            1 => format!("{red:02x}"),
            2 => format!("{green:02x}"),
            3 => format!("{blue:02x}"),
            4 => red.to_string(),
            5 => green.to_string(),
            6 => blue.to_string(),
            7 => dec(red),
            8 => dec(green),
            9 => dec(blue),
            _ => format!("{red:02x}{green:02x}{blue:02x}"),
        });
    }
    None
}

/// A template filled in: each `{{key}}` (or `{{{key}}}`, spaces allowed
/// inside) is what `value_of` gives, and a section
/// `{{#scheme-is-dark-variant}}...{{/scheme-is-dark-variant}}` (or `^`
/// for its opposite) is kept where its key is `true`. Returns the text
/// and the keys that were none of these (left as they were).
pub fn fill(template: &str, colours: &Colours) -> (String, Vec<String>) {
    let mut out = String::with_capacity(template.len());
    let mut unknown = Vec::new();
    // The sections open, and whether what is in them is kept.
    let mut keeping: Vec<(String, bool)> = Vec::new();
    let kept = |keeping: &[(String, bool)]| keeping.iter().all(|(_, keep)| *keep);
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        if kept(&keeping) {
            out.push_str(&rest[..start]);
        }
        let after = &rest[start..];
        let triple = after.starts_with("{{{");
        let (open, close) = if triple { (3, "}}}") } else { (2, "}}") };
        let Some(end) = after[open..].find(close) else {
            // An opening without its close: kept as it is.
            if kept(&keeping) {
                out.push_str(after);
            }
            rest = "";
            break;
        };
        let key = after[open..open + end].trim();
        let whole = &after[..open + end + close.len()];
        rest = &after[open + end + close.len()..];
        if let Some(section) = key.strip_prefix('#').or_else(|| key.strip_prefix('^')) {
            let section = section.trim();
            let truth = value_of(colours, section).is_some_and(|value| value == "true");
            let wants = key.starts_with('#');
            keeping.push((section.to_string(), truth == wants));
            continue;
        }
        if let Some(section) = key.strip_prefix('/') {
            let section = section.trim();
            if let Some(at) = keeping.iter().rposition(|(name, _)| name == section) {
                keeping.truncate(at);
            }
            continue;
        }
        if !kept(&keeping) {
            continue;
        }
        match value_of(colours, key) {
            Some(value) => out.push_str(&value),
            None => {
                if !key.starts_with('!') && !unknown.iter().any(|seen| seen == key) {
                    unknown.push(key.to_string());
                }
                if !key.starts_with('!') {
                    out.push_str(whole);
                }
            }
        }
    }
    if kept(&keeping) {
        out.push_str(rest);
    }
    (out, unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme_of(palette: &str) -> ThemeProfile {
        ThemeProfile {
            palette: Some(palette.to_string()),
            ..ThemeProfile::default()
        }
    }

    #[test]
    fn a_builtin_palette_is_its_sixteen_and_its_accent_its_blue() {
        let colours = colours_of(&theme_of("Ocean"), None).unwrap();
        let ocean = find_palette("Ocean").unwrap();
        assert_eq!(colours.base, ocean.colors);
        assert_eq!(colours.accent, ocean.colors[0x0D]);
        assert!(!colours.light);
        // Light: its eight from the background up turned around.
        let mut light = theme_of("Ocean");
        light.light = true;
        let colours = colours_of(&light, None).unwrap();
        assert_eq!(colours.base[0], ocean.colors[7]);
        assert_eq!(colours.base[7], ocean.colors[0]);
        assert_eq!(colours.base[0x08], ocean.colors[0x08]);
        // No palette: nothing to give.
        assert_eq!(colours_of(&ThemeProfile::default(), None), None);
    }

    #[test]
    fn the_accent_is_the_slot_named_or_the_wallpapers() {
        let mut theme = theme_of("Ocean");
        theme.accent = Some("base08".to_string());
        let colours = colours_of(&theme, Some((1, 2, 3))).unwrap();
        assert_eq!(colours.accent, find_palette("Ocean").unwrap().colors[8]);
        theme.accent = Some("wallpaper".to_string());
        let colours = colours_of(&theme, Some((200, 40, 40))).unwrap();
        assert_eq!(colours.accent, (200, 40, 40));
        assert_eq!(colours.on_accent, text_on((200, 40, 40)));
    }

    #[test]
    fn a_palette_from_the_wallpaper_reads_and_follows_its_colour() {
        let theme = theme_of("wallpaper");
        // Not known yet: nothing.
        assert_eq!(colours_of(&theme, None), None);
        for source in [(40, 90, 200), (200, 60, 40), (60, 160, 70), (128, 128, 128)] {
            for light in [false, true] {
                for scheme in [
                    WallpaperScheme::TonalSpot,
                    WallpaperScheme::Vibrant,
                    WallpaperScheme::Expressive,
                    WallpaperScheme::Neutral,
                    WallpaperScheme::Fidelity,
                    WallpaperScheme::Monochrome,
                ] {
                    let colours = from_source(source, scheme, light);
                    let background = colours.base[0];
                    assert_eq!(colours.light, light);
                    assert_eq!(luminance(background) > 0.5, light, "{source:?} {scheme:?}");
                    // The text reads on the background, and the hues do.
                    assert!(contrast(colours.base[5], background) >= 7.0);
                    for hue in &colours.base[8..0x0D] {
                        assert!(
                            contrast(*hue, background) >= 3.0,
                            "{source:?} {scheme:?} {light} {hue:?}"
                        );
                    }
                    assert!(contrast(colours.on_accent, colours.accent) >= 4.5);
                    // From the background to the brightest, in order.
                    let lightness: Vec<f64> =
                        colours.base[..8].iter().map(|c| luminance(*c)).collect();
                    for pair in lightness.windows(2) {
                        if light {
                            assert!(pair[0] >= pair[1], "{lightness:?}");
                        } else {
                            assert!(pair[0] <= pair[1], "{lightness:?}");
                        }
                    }
                }
            }
        }
        // A blue wallpaper gives a bluish accent.
        let (red, _, blue) = from_source((40, 90, 200), WallpaperScheme::TonalSpot, false).accent;
        assert!(blue > red);
    }

    #[test]
    fn a_base16_template_fills_in() {
        let colours = colours_of(&theme_of("Ocean"), None).unwrap();
        let (text, unknown) = fill(
            "bg={{base00-hex}} fg=#{{ base05-hex }} r={{base08-rgb-r}} d={{base08-dec-r}} \
             a={{{accent-hex}}} n={{scheme-name}} s={{scheme-slug}} \
             {{#scheme-is-dark-variant}}dark{{/scheme-is-dark-variant}}\
             {{^scheme-is-dark-variant}}light{{/scheme-is-dark-variant}} {{nope}} {{!a note}}",
            &colours,
        );
        assert_eq!(
            text,
            "bg=2b303b fg=#c0c5ce r=191 d=0.7490 a=8fa1b3 n=Ocean s=ocean dark {{nope}} "
        );
        assert_eq!(unknown, vec!["nope".to_string()]);
        assert_eq!(
            value_of(&colours, "base08-hex-bgr").as_deref(),
            Some("6a61bf")
        );
    }

    #[test]
    fn the_terminals_colours_are_base16s() {
        let colours = colours_of(&theme_of("Ocean"), None).unwrap();
        let ansi = colours.ansi();
        assert_eq!(ansi[0], colours.base[0]);
        assert_eq!(ansi[1], colours.base[8]);
        assert_eq!(ansi[4], colours.base[0x0D]);
        assert_eq!(ansi[15], colours.base[7]);
    }

    #[test]
    fn shades_go_from_light_to_dark_around_the_colour() {
        let all = shades((0, 120, 215));
        assert_eq!(all[3], (0, 120, 215));
        for pair in all.windows(2) {
            assert!(luminance(pair[0]) >= luminance(pair[1]));
        }
    }
}
