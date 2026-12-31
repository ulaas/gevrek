//! Colours: one in every way it is written (`#1e90ff`, `rgb(30 144 255)`,
//! `rebeccapurple`), and how well one can be read on another (`white on
//! #1e90ff`).

use crate::Answer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colour {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

/// The names of CSS that people type.
const NAMES: &[(&str, u32)] = &[
    ("black", 0x000000),
    ("white", 0xffffff),
    ("red", 0xff0000),
    ("green", 0x008000),
    ("blue", 0x0000ff),
    ("yellow", 0xffff00),
    ("cyan", 0x00ffff),
    ("aqua", 0x00ffff),
    ("magenta", 0xff00ff),
    ("fuchsia", 0xff00ff),
    ("gray", 0x808080),
    ("grey", 0x808080),
    ("silver", 0xc0c0c0),
    ("maroon", 0x800000),
    ("olive", 0x808000),
    ("lime", 0x00ff00),
    ("teal", 0x008080),
    ("navy", 0x000080),
    ("purple", 0x800080),
    ("orange", 0xffa500),
    ("pink", 0xffc0cb),
    ("brown", 0xa52a2a),
    ("gold", 0xffd700),
    ("coral", 0xff7f50),
    ("salmon", 0xfa8072),
    ("tomato", 0xff6347),
    ("crimson", 0xdc143c),
    ("indigo", 0x4b0082),
    ("violet", 0xee82ee),
    ("orchid", 0xda70d6),
    ("plum", 0xdda0dd),
    ("khaki", 0xf0e68c),
    ("beige", 0xf5f5dc),
    ("ivory", 0xfffff0),
    ("lavender", 0xe6e6fa),
    ("turquoise", 0x40e0d0),
    ("tan", 0xd2b48c),
    ("chocolate", 0xd2691e),
    ("sienna", 0xa0522d),
    ("skyblue", 0x87ceeb),
    ("steelblue", 0x4682b4),
    ("royalblue", 0x4169e1),
    ("dodgerblue", 0x1e90ff),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("hotpink", 0xff69b4),
    ("deeppink", 0xff1493),
    ("forestgreen", 0x228b22),
    ("seagreen", 0x2e8b57),
    ("limegreen", 0x32cd32),
    ("springgreen", 0x00ff7f),
    ("darkorange", 0xff8c00),
    ("firebrick", 0xb22222),
    ("midnightblue", 0x191970),
    ("rebeccapurple", 0x663399),
];

fn byte(value: f64) -> u8 {
    // (A small step up, so that a half that came out a hair short is one.)
    (value + 1e-9).round().clamp(0.0, 255.0) as u8
}

/// A number, or a part of a hundred of `whole`.
fn part(text: &str, whole: f64) -> Option<f64> {
    let value = match text.strip_suffix('%') {
        Some(percent) => percent.parse::<f64>().ok()? / 100.0 * whole,
        None => text.parse().ok()?,
    };
    value.is_finite().then_some(value)
}

fn hue(text: &str) -> Option<f64> {
    let (number, turn) = [
        ("deg", 360.0),
        ("grad", 400.0),
        ("rad", std::f64::consts::TAU),
        ("turn", 1.0),
    ]
    .iter()
    .find_map(|(unit, turn)| Some((text.strip_suffix(unit)?, *turn)))
    .unwrap_or((text, 360.0));
    let value: f64 = number.parse().ok()?;
    value
        .is_finite()
        .then(|| (value / turn * 360.0).rem_euclid(360.0))
}

fn from_hsl(hue: f64, saturation: f64, light: f64) -> [f64; 3] {
    let reach = saturation * light.min(1.0 - light);
    [0.0, 8.0, 4.0].map(|step: f64| {
        let at = (step + hue / 30.0) % 12.0;
        (light - reach * (at - 3.0).min(9.0 - at).clamp(-1.0, 1.0)) * 255.0
    })
}

fn linear(value: u8) -> f64 {
    let value = f64::from(value) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn bent(value: f64) -> f64 {
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

/// OKLCH to red, green and blue between 0 and 1 (outside of it: a screen
/// cannot show it).
fn from_oklch(light: f64, chroma: f64, hue: f64) -> [f64; 3] {
    let (sin, cos) = hue.to_radians().sin_cos();
    let (a, b) = (chroma * cos, chroma * sin);
    let l = (light + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (light - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (light - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
    ]
    .map(bent)
}

impl Colour {
    fn of(channels: [f64; 3], alpha: u8) -> Self {
        let [red, green, blue] = channels.map(byte);
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }

    /// A colour as it is written in a style sheet, or by its name.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        if let Some(digits) = text.strip_prefix('#') {
            if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
                return None;
            }
            let twice: String = match digits.len() {
                3 | 4 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
                6 | 8 => digits.to_string(),
                _ => return None,
            };
            let at = |n: usize| u8::from_str_radix(twice.get(n * 2..n * 2 + 2)?, 16).ok();
            return Some(Self {
                red: at(0)?,
                green: at(1)?,
                blue: at(2)?,
                alpha: at(3).unwrap_or(255),
            });
        }
        if let Some((_, code)) = NAMES.iter().find(|(name, _)| *name == text) {
            return Some(Self {
                red: (code >> 16) as u8,
                green: (code >> 8) as u8,
                blue: *code as u8,
                alpha: 255,
            });
        }
        let (kind, rest) = text.split_once('(')?;
        let inside = rest.strip_suffix(')')?.replace(['/', ','], " ");
        let parts: Vec<&str> = inside.split_whitespace().collect();
        if !(3..=4).contains(&parts.len()) {
            return None;
        }
        let alpha = match parts.get(3) {
            Some(alpha) => byte(part(alpha, 1.0)?.clamp(0.0, 1.0) * 255.0),
            None => 255,
        };
        let within = |value: f64, most: f64| (0.0..=most).contains(&value).then_some(value);
        match kind.trim() {
            "rgb" | "rgba" => {
                let mut channels = [0.0; 3];
                for (channel, text) in channels.iter_mut().zip(&parts) {
                    *channel = within(part(text, 255.0)?, 255.0)?;
                }
                Some(Self::of(channels, alpha))
            }
            "hsl" | "hsla" => {
                let of_a_hundred =
                    |text: &str| within(text.trim_end_matches('%').parse().ok()?, 100.0);
                let (saturation, light) = (of_a_hundred(parts[1])?, of_a_hundred(parts[2])?);
                let channels = from_hsl(hue(parts[0])?, saturation / 100.0, light / 100.0);
                Some(Self::of(channels, alpha))
            }
            "oklch" => {
                let light = within(part(parts[0], 1.0)?, 1.0)?;
                let chroma = within(part(parts[1], 0.4)?, 1.0)?;
                let hue = hue(parts[2])?;
                let shown = |chroma: f64| {
                    from_oklch(light, chroma, hue)
                        .iter()
                        .all(|value| (-1e-4..=1.0001).contains(value))
                };
                // What no screen shows is made less strong until one does.
                let (mut low, mut high) = (0.0, chroma);
                if !shown(chroma) {
                    for _ in 0..24 {
                        let middle = (low + high) / 2.0;
                        if shown(middle) {
                            low = middle;
                        } else {
                            high = middle;
                        }
                    }
                    high = low;
                }
                let channels = from_oklch(light, high, hue).map(|value| value * 255.0);
                Some(Self::of(channels, alpha))
            }
            _ => None,
        }
    }

    fn see_through(&self) -> Option<f64> {
        (self.alpha != 255).then(|| (f64::from(self.alpha) / 2.55).round() / 100.0)
    }

    pub fn hex(&self) -> String {
        let mut text = format!("#{:02X}{:02X}{:02X}", self.red, self.green, self.blue);
        if self.alpha != 255 {
            text.push_str(&format!("{:02X}", self.alpha));
        }
        text
    }

    pub fn rgb(&self) -> String {
        let (red, green, blue) = (self.red, self.green, self.blue);
        match self.see_through() {
            Some(alpha) => format!("rgba({red}, {green}, {blue}, {alpha})"),
            None => format!("rgb({red}, {green}, {blue})"),
        }
    }

    pub fn hsl(&self) -> String {
        let [red, green, blue] = [self.red, self.green, self.blue].map(|v| f64::from(v) / 255.0);
        let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
        let (light, spread) = ((most + least) / 2.0, most - least);
        let hue = if spread == 0.0 {
            0.0
        } else if most == red {
            ((green - blue) / spread).rem_euclid(6.0)
        } else if most == green {
            (blue - red) / spread + 2.0
        } else {
            (red - green) / spread + 4.0
        } * 60.0;
        let saturation = if spread == 0.0 {
            0.0
        } else {
            spread / (1.0 - (2.0 * light - 1.0).abs())
        };
        let (hue, saturation, light) = (
            hue.round() % 360.0,
            (saturation * 100.0).round(),
            (light * 100.0).round(),
        );
        match self.see_through() {
            Some(alpha) => format!("hsla({hue}, {saturation}%, {light}%, {alpha})"),
            None => format!("hsl({hue}, {saturation}%, {light}%)"),
        }
    }

    pub fn oklch(&self) -> String {
        let [red, green, blue] = [self.red, self.green, self.blue].map(linear);
        let l = (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
        let m = (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
        let s = (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
        let light = 0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s;
        let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
        let b = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
        let chroma = a.hypot(b);
        let hue = if chroma < 1e-4 {
            0.0
        } else {
            b.atan2(a).to_degrees().rem_euclid(360.0)
        };
        let alpha = self
            .see_through()
            .map_or(String::new(), |alpha| format!(" / {alpha}"));
        format!("oklch({:.2}% {chroma:.4} {hue:.2}{alpha})", light * 100.0)
    }

    /// This colour as it is seen on another.
    fn over(self, below: Self) -> Self {
        let share = f64::from(self.alpha) / 255.0;
        let mixed = |top: u8, low: u8| f64::from(top) * share + f64::from(low) * (1.0 - share);
        Self::of(
            [
                mixed(self.red, below.red),
                mixed(self.green, below.green),
                mixed(self.blue, below.blue),
            ],
            255,
        )
    }

    fn brightness(&self) -> f64 {
        0.2126 * linear(self.red) + 0.7152 * linear(self.green) + 0.0722 * linear(self.blue)
    }

    /// How well this colour stands out from the one behind it: 1 (not at
    /// all) to 21 (black on white), as WCAG 2.1 has it.
    pub fn contrast(self, behind: Self) -> f64 {
        const WHITE: Colour = Colour {
            red: 255,
            green: 255,
            blue: 255,
            alpha: 255,
        };
        let behind = behind.over(WHITE);
        let (one, other) = (self.over(behind).brightness(), behind.brightness());
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }
}

/// Two colours with "on" or "vs" between them.
fn pair(typed: &str) -> Option<(Colour, Colour)> {
    [" on ", " vs "].iter().find_map(|word| {
        let (one, other) = typed.split_once(word)?;
        Some((Colour::read(one)?, Colour::read(other)?))
    })
}

/// Every way a colour is written, the usual first; or how well one is
/// read on another.
/// Whether a text is a colour and nothing else. (Its name is a word like
/// any other: that is none here.)
pub fn is_written(text: &str) -> bool {
    let text = text.trim();
    (text.starts_with('#') || text.contains('('))
        && !text.contains('\n')
        && !answers(text).is_empty()
}

pub fn answers(typed: &str) -> Vec<Answer> {
    if let Some((front, behind)) = pair(&typed.to_lowercase()) {
        // (Cut, not rounded: 4.499 is not yet 4.5.)
        let ratio = (front.contrast(behind) * 100.0 + 1e-6).floor() / 100.0;
        let verdict = match ratio {
            7.0.. => "AAA: good for every text",
            4.5.. => "AA: good for text",
            3.0.. => "AA for large text only",
            _ => "too little for text",
        };
        return vec![Answer::new(
            format!("{ratio}:1"),
            format!("{} on {}, {verdict}", front.hex(), behind.hex()),
        )];
    }
    Colour::read(typed).map_or(Vec::new(), |colour| {
        [colour.hex(), colour.rgb(), colour.hsl(), colour.oklch()]
            .map(|text| Answer::new(text, format!("Colour {}", typed.trim())))
            .to_vec()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_written_every_way() {
        let texts: Vec<_> = answers("#1E90FF")
            .into_iter()
            .map(|answer| answer.text)
            .collect();
        assert_eq!(
            texts[..3],
            ["#1E90FF", "rgb(30, 144, 255)", "hsl(210, 100%, 56%)"]
        );
        assert!(texts[3].starts_with("oklch(65."), "{}", texts[3]);
    }

    #[test]
    fn every_way_of_writing_is_read_back_as_the_same_colour() {
        for hex in ["#663399", "#FFFFFF", "#000000", "#40E0D0", "#FF0000"] {
            let colour = Colour::read(hex).unwrap();
            assert_eq!(Colour::read(&colour.rgb()), Some(colour));
            assert_eq!(
                Colour::read(&colour.oklch()),
                Some(colour),
                "{}",
                colour.oklch()
            );
        }
        assert_eq!(Colour::read("rebeccapurple"), Colour::read("#639"));
        assert_eq!(
            Colour::read("rgb(100% 0% 0% / 50%)").unwrap().hex(),
            "#FF000080"
        );
        assert_eq!(
            Colour::read("hsl(0.5turn 100% 50%)").unwrap().hex(),
            "#00FFFF"
        );
    }

    #[test]
    fn black_on_white_is_twenty_one_to_one() {
        assert_eq!(answers("black on white")[0].text, "21:1");
        assert_eq!(answers("white on white")[0].text, "1:1");
        assert_eq!(answers("#777 on white")[0].text, "4.47:1");
    }

    #[test]
    fn what_is_no_colour_is_none() {
        for typed in [
            "#12",
            "#ggg",
            "rgb(300, 0, 0)",
            "redis",
            "rgb(1,2)",
            "hsl(x 1% 1%)",
            "",
            "#é1",
        ] {
            assert!(answers(typed).is_empty(), "{typed}");
        }
    }
}
