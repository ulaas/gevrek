//! A text written another way: other letters' case, tidied, put into the
//! form an address or a program wants, or in one of Unicode's own styles.

/// A way to write a text, by the name it is found by.
pub struct Way {
    pub name: &'static str,
    /// None: this text cannot be written so (it is no JSON, say).
    pub write: fn(&str) -> Option<String>,
}

/// Every way, in the order they are offered.
pub const WAYS: &[Way] = &[
    Way {
        name: "UPPER CASE",
        write: |text| Some(text.to_uppercase()),
    },
    Way {
        name: "lower case",
        write: |text| Some(text.to_lowercase()),
    },
    Way {
        name: "Title Case",
        write: |text| Some(title(text)),
    },
    Way {
        name: "Sentence case",
        write: |text| Some(sentence(text)),
    },
    Way {
        name: "camelCase",
        write: |text| Some(joined(text, "", Case::Camel)),
    },
    Way {
        name: "PascalCase",
        write: |text| Some(joined(text, "", Case::Pascal)),
    },
    Way {
        name: "snake_case",
        write: |text| Some(joined(text, "_", Case::Lower)),
    },
    Way {
        name: "kebab-case",
        write: |text| Some(joined(text, "-", Case::Lower)),
    },
    Way {
        name: "CONSTANT_CASE",
        write: |text| Some(joined(text, "_", Case::Upper)),
    },
    Way {
        name: "Trim blanks",
        write: |text| Some(trimmed(text)),
    },
    Way {
        name: "On one line",
        write: |text| Some(one_line(text)),
    },
    Way {
        name: "Sort lines",
        write: |text| Some(sorted(text)),
    },
    Way {
        name: "Remove repeated lines",
        write: |text| Some(unique(text)),
    },
    Way {
        name: "Remove tracking from the address",
        write: without_tracking,
    },
    Way {
        name: "Tidy JSON",
        write: tidy_json,
    },
    Way {
        name: "Encode for an address",
        write: |text| Some(address_encoded(text)),
    },
    Way {
        name: "Decode from an address",
        write: address_decoded,
    },
    Way {
        name: "Encode as Base64",
        write: |text| Some(base64(text.as_bytes())),
    },
    Way {
        name: "Decode from Base64",
        write: |text| String::from_utf8(from_base64(text.trim())?).ok(),
    },
];

/// Every way this text can be written that makes it another one.
pub fn written(text: &str) -> Vec<(&'static str, String)> {
    let ways = WAYS
        .iter()
        .filter_map(|way| Some((way.name, (way.write)(text)?)));
    let styles = STYLES.iter().map(|style| (style.name, styled(text, style)));
    ways.chain(styles)
        .filter(|(_, written)| written != text && !written.is_empty())
        .collect()
}

/// The words of a text, also of one written as programs' names are.
fn words(text: &str) -> Vec<String> {
    let letters: Vec<char> = text.chars().collect();
    let mut words = vec![String::new()];
    for (at, &letter) in letters.iter().enumerate() {
        if !letter.is_alphanumeric() {
            // (don't is one word.)
            if !matches!(letter, '\'' | '\u{2019}') {
                words.push(String::new());
            }
            continue;
        }
        let before = at.checked_sub(1).map(|at| letters[at]);
        let after = letters.get(at + 1);
        let begins = letter.is_uppercase()
            && before.is_some_and(|before| {
                before.is_lowercase()
                    || before.is_numeric()
                    || before.is_uppercase() && after.is_some_and(|after| after.is_lowercase())
            });
        if begins {
            words.push(String::new());
        }
        words.last_mut().expect("there is one").push(letter);
    }
    words.retain(|word| !word.is_empty());
    words
}

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Lower,
    Upper,
    Camel,
    Pascal,
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().collect::<String>() + &letters.as_str().to_lowercase()
    })
}

fn joined(text: &str, between: &str, case: Case) -> String {
    words(text)
        .iter()
        .enumerate()
        .map(|(at, word)| match case {
            Case::Upper => word.to_uppercase(),
            Case::Pascal => capital(word),
            Case::Camel if at > 0 => capital(word),
            Case::Camel | Case::Lower => word.to_lowercase(),
        })
        .collect::<Vec<_>>()
        .join(between)
}

fn title(text: &str) -> String {
    let mut inside = false;
    let mut out = String::new();
    for letter in text.chars() {
        if letter.is_alphanumeric() {
            if inside {
                out.extend(letter.to_lowercase());
            } else {
                out.extend(letter.to_uppercase());
            }
            inside = true;
        } else {
            out.push(letter);
            inside = inside && matches!(letter, '\'' | '\u{2019}');
        }
    }
    out
}

fn sentence(text: &str) -> String {
    let mut begins = true;
    let mut out = String::new();
    for letter in text.chars() {
        if letter.is_alphanumeric() {
            if begins {
                out.extend(letter.to_uppercase());
            } else {
                out.extend(letter.to_lowercase());
            }
            begins = false;
        } else {
            out.push(letter);
            begins |= matches!(letter, '.' | '!' | '?' | '\n');
        }
    }
    out
}

fn trimmed(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.join("\n").trim().to_string()
}

pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sorted(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    lines.sort_by_key(|line| line.to_lowercase());
    lines.join("\n")
}

fn unique(text: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let lines: Vec<&str> = text.lines().filter(|line| seen.insert(*line)).collect();
    lines.join("\n")
}

/// What pages add to an address to know where a person came from.
const TRACKING: &[&str] = &[
    "fbclid",
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "twclid",
    "ttclid",
    "igshid",
    "igsh",
    "mc_cid",
    "mc_eid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "oly_anon_id",
    "oly_enc_id",
    "vero_id",
    "si",
    "ref_src",
    "ref_url",
    "s_cid",
];

/// The address without what only tells where it was found. None: it is no
/// address, or there is nothing of the kind in it.
pub fn without_tracking(text: &str) -> Option<String> {
    let text = text.trim();
    if text.contains(char::is_whitespace)
        || !(text.starts_with("https://") || text.starts_with("http://"))
    {
        return None;
    }
    let (address, place) = match text.split_once('#') {
        Some((address, place)) => (address, Some(place)),
        None => (text, None),
    };
    let (page, query) = address.split_once('?')?;
    // (`si` says who shared it on these pages, and may mean anything on
    // another.)
    let host = page.split('/').nth(2).unwrap_or("").to_lowercase();
    let shares = ["youtube.com", "youtu.be", "spotify.com"]
        .iter()
        .any(|known| host == *known || host.ends_with(&format!(".{known}")));
    let kept: Vec<&str> = query
        .split('&')
        .filter(|part| {
            let key = part.split('=').next().unwrap_or("").to_lowercase();
            !(key.starts_with("utm_")
                || TRACKING.contains(&key.as_str()) && (key != "si" || shares))
        })
        .collect();
    if kept.len() == query.split('&').count() {
        return None;
    }
    let mut out = page.to_string();
    if !kept.is_empty() {
        out = format!("{out}?{}", kept.join("&"));
    }
    if let Some(place) = place {
        out = format!("{out}#{place}");
    }
    Some(out)
}

fn tidy_json(text: &str) -> Option<String> {
    let text = text.trim();
    if !text.starts_with(['{', '[']) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    serde_json::to_string_pretty(&value).ok()
}

/// A text as it may stand in an address (RFC 3986).
pub fn address_encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The other way round. None: nothing in it is encoded, or not well.
pub fn address_decoded(text: &str) -> Option<String> {
    if !text.contains('%') {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let pair = bytes.get(at + 1..at + 3)?;
            if !pair.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let all = part
            .iter()
            .fold(0u32, |all, byte| all << 8 | u32::from(*byte))
            << (8 * (3 - part.len()));
        for digit in 0..4 {
            if digit <= part.len() {
                out.push(DIGITS[(all >> (18 - 6 * digit) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// What a Base64 text holds, in either of its alphabets, with or without
/// the signs at its end.
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    if text.is_empty() || text.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::new();
    let (mut all, mut bits) = (0u32, 0);
    for byte in text.bytes() {
        let digit = match byte {
            b'-' => 62,
            b'_' => 63,
            _ => DIGITS.iter().position(|digit| *digit == byte)? as u32,
        };
        all = all << 6 | digit;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((all >> bits) as u8);
            all &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// One of Unicode's own alphabets, which stay as they are wherever they
/// are pasted: where its A, its a and its 0 are, and the letters that
/// stand somewhere else because they were there before.
pub struct Style {
    pub name: &'static str,
    capital: u32,
    small: u32,
    digit: Option<u32>,
    others: &'static [(char, char)],
}

pub const STYLES: &[Style] = &[
    Style {
        name: "Bold",
        capital: 0x1D400,
        small: 0x1D41A,
        digit: Some(0x1D7CE),
        others: &[],
    },
    Style {
        name: "Italic",
        capital: 0x1D434,
        small: 0x1D44E,
        digit: None,
        others: &[('h', '\u{210E}')],
    },
    Style {
        name: "Bold italic",
        capital: 0x1D468,
        small: 0x1D482,
        digit: None,
        others: &[],
    },
    Style {
        name: "Script",
        capital: 0x1D49C,
        small: 0x1D4B6,
        digit: None,
        others: &[
            ('B', '\u{212C}'),
            ('E', '\u{2130}'),
            ('F', '\u{2131}'),
            ('H', '\u{210B}'),
            ('I', '\u{2110}'),
            ('L', '\u{2112}'),
            ('M', '\u{2133}'),
            ('R', '\u{211B}'),
            ('e', '\u{212F}'),
            ('g', '\u{210A}'),
            ('o', '\u{2134}'),
        ],
    },
    Style {
        name: "Bold script",
        capital: 0x1D4D0,
        small: 0x1D4EA,
        digit: None,
        others: &[],
    },
    Style {
        name: "Fraktur",
        capital: 0x1D504,
        small: 0x1D51E,
        digit: None,
        others: &[
            ('C', '\u{212D}'),
            ('H', '\u{210C}'),
            ('I', '\u{2111}'),
            ('R', '\u{211C}'),
            ('Z', '\u{2128}'),
        ],
    },
    Style {
        name: "Bold fraktur",
        capital: 0x1D56C,
        small: 0x1D586,
        digit: None,
        others: &[],
    },
    Style {
        name: "Double-struck",
        capital: 0x1D538,
        small: 0x1D552,
        digit: Some(0x1D7D8),
        others: &[
            ('C', '\u{2102}'),
            ('H', '\u{210D}'),
            ('N', '\u{2115}'),
            ('P', '\u{2119}'),
            ('Q', '\u{211A}'),
            ('R', '\u{211D}'),
            ('Z', '\u{2124}'),
        ],
    },
    Style {
        name: "Sans",
        capital: 0x1D5A0,
        small: 0x1D5BA,
        digit: Some(0x1D7E2),
        others: &[],
    },
    Style {
        name: "Bold sans",
        capital: 0x1D5D4,
        small: 0x1D5EE,
        digit: Some(0x1D7EC),
        others: &[],
    },
    Style {
        name: "Monospace",
        capital: 0x1D670,
        small: 0x1D68A,
        digit: Some(0x1D7F6),
        others: &[],
    },
];

pub fn styled(text: &str, style: &Style) -> String {
    text.chars()
        .map(|letter| {
            if let Some((_, other)) = style.others.iter().find(|(plain, _)| *plain == letter) {
                return *other;
            }
            let code = match letter {
                'A'..='Z' => style.capital + (letter as u32 - 'A' as u32),
                'a'..='z' => style.small + (letter as u32 - 'a' as u32),
                '0'..='9' => match style.digit {
                    Some(digit) => digit + (letter as u32 - '0' as u32),
                    None => return letter,
                },
                _ => return letter,
            };
            char::from_u32(code).unwrap_or(letter)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by(name: &str, text: &str) -> Option<String> {
        (WAYS.iter().find(|way| way.name == name).unwrap().write)(text)
    }

    #[test]
    fn a_name_is_written_as_programs_write_names() {
        for text in [
            "parse HTTP response",
            "parseHTTPResponse",
            "parse_http-response",
        ] {
            assert_eq!(by("snake_case", text).unwrap(), "parse_http_response");
            assert_eq!(by("camelCase", text).unwrap(), "parseHttpResponse");
            assert_eq!(by("PascalCase", text).unwrap(), "ParseHttpResponse");
            assert_eq!(by("kebab-case", text).unwrap(), "parse-http-response");
            assert_eq!(by("CONSTANT_CASE", text).unwrap(), "PARSE_HTTP_RESPONSE");
        }
    }

    #[test]
    fn titles_and_sentences_keep_their_signs() {
        assert_eq!(title("don't STOP, élan"), "Don't Stop, Élan");
        assert_eq!(
            sentence("HELLO there. how ARE you"),
            "Hello there. How are you"
        );
    }

    #[test]
    fn only_what_tracks_is_taken_out_of_an_address() {
        assert_eq!(
            without_tracking("https://a.org/x?utm_source=b&id=3&fbclid=9#top").as_deref(),
            Some("https://a.org/x?id=3#top")
        );
        assert_eq!(
            without_tracking("https://youtu.be/abc?si=xyz").as_deref(),
            Some("https://youtu.be/abc")
        );
        // The same word means something else on another page.
        assert_eq!(without_tracking("https://a.org/?si=1"), None);
        assert_eq!(without_tracking("https://notyoutube.com/?si=1"), None);
        assert_eq!(without_tracking("no address ?utm_source=b"), None);
    }

    #[test]
    fn base64_goes_there_and_back() {
        for (plain, coded) in [
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
        ] {
            assert_eq!(base64(plain.as_bytes()), coded);
            assert_eq!(from_base64(coded).unwrap(), plain.as_bytes());
        }
        assert_eq!(from_base64("a"), None);
        assert_eq!(from_base64("a b="), None);
    }

    #[test]
    fn an_encoded_text_is_decoded_or_left() {
        assert_eq!(address_encoded("a b&ç"), "a%20b%26%C3%A7");
        assert_eq!(address_decoded("a%20b%26%C3%A7").as_deref(), Some("a b&ç"));
        assert_eq!(address_decoded("100%"), None);
        assert_eq!(address_decoded("%+1"), None);
        assert_eq!(address_decoded("%ff"), None);
    }

    #[test]
    fn letters_that_stand_elsewhere_are_found_there() {
        let style = |name: &str| STYLES.iter().find(|style| style.name == name).unwrap();
        assert_eq!(
            styled("Ab1!", style("Bold")),
            "\u{1D400}\u{1D41B}\u{1D7CF}!"
        );
        assert_eq!(styled("h", style("Italic")), "\u{210E}");
        assert_eq!(styled("RZ", style("Double-struck")), "\u{211D}\u{2124}");
    }

    #[test]
    fn a_way_that_changes_nothing_is_not_offered() {
        let names: Vec<_> = written("plain").into_iter().map(|(name, _)| name).collect();
        assert!(!names.contains(&"lower case"));
        assert!(!names.contains(&"Tidy JSON"));
        assert!(names.contains(&"UPPER CASE"));
        assert!(written("").is_empty());
    }
}
