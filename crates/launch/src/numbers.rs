//! A whole number in another base: `255 in hex`, `0xff`, `0b1010 in
//! decimal`.

use crate::Answer;

const BASES: &[(u32, &str, &str, &[&str])] = &[
    (
        16,
        "0x",
        "hexadecimal",
        &["hex", "hexadecimal", "base 16", "base16"],
    ),
    (10, "", "decimal", &["dec", "decimal", "base 10", "base10"]),
    (8, "0o", "octal", &["oct", "octal", "base 8", "base8"]),
    (2, "0b", "binary", &["bin", "binary", "base 2", "base2"]),
];

/// The number and the base it is written in.
fn read(text: &str) -> Option<(u128, u32)> {
    let text = text.trim().replace('_', "");
    let (base, digits) = BASES
        .iter()
        .filter(|(_, mark, ..)| !mark.is_empty())
        .find_map(|(base, mark, ..)| Some((*base, text.strip_prefix(mark)?)))
        .unwrap_or((10, &text));
    // (`from_str_radix` takes a plus before the digits.)
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(base)) {
        return None;
    }
    Some((u128::from_str_radix(digits, base).ok()?, base))
}

fn write(value: u128, base: u32) -> String {
    match base {
        16 => format!("{value:#x}"),
        8 => format!("{value:#o}"),
        2 => format!("{value:#b}"),
        _ => value.to_string(),
    }
}

pub fn answer(typed: &str) -> Option<Answer> {
    let text = typed.trim().to_lowercase();
    for word in [" in ", " to ", " as "] {
        let Some((number, wanted)) = text.split_once(word) else {
            continue;
        };
        let (value, _) = read(number)?;
        let (base, _, name, _) = BASES
            .iter()
            .find(|(.., names)| names.contains(&wanted.trim()))?;
        return Some(Answer::new(
            write(value, *base),
            format!("{} in {name}", number.trim()),
        ));
    }
    // Alone: only what is plainly written in a base of its own.
    let (value, base) = read(&text)?;
    (base != 10).then(|| Answer::new(value.to_string(), format!("{text} in decimal")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(typed: &str) -> Option<String> {
        answer(typed).map(|answer| answer.text)
    }

    #[test]
    fn a_number_is_written_in_another_base() {
        assert_eq!(text("255 in hex").as_deref(), Some("0xff"));
        assert_eq!(text("0xFF").as_deref(), Some("255"));
        assert_eq!(text("0b1010 to octal").as_deref(), Some("0o12"));
        assert_eq!(text("1_000 as binary").as_deref(), Some("0b1111101000"));
    }

    #[test]
    fn what_is_no_number_of_its_base_is_no_question() {
        for typed in [
            "255",
            "0b12",
            "0x",
            "0x+1",
            "12 in cm",
            "hello in hex",
            "-1 in hex",
        ] {
            assert_eq!(text(typed), None, "{typed}");
        }
    }
}
