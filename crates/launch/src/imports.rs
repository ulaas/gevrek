//! Snippets from elsewhere: what Raycast writes out (JSON), Espanso's match
//! files (YAML, the plain ones), Alfred's and TextExpander's, macOS's text
//! replacements, and any table of them (CSV).

use crate::snippets::Snippet;
use gevrek_model::settings::LauncherLink;
use serde_json::Value;
use std::path::Path;

/// The endings of the files that are read.
pub const KINDS: &[&str] = &[
    "json",
    "yml",
    "yaml",
    "csv",
    "alfredsnippets",
    "textexpander",
    "plist",
    "rayconfig",
];

/// No file of snippets is larger, packed or not.
const LONGEST: usize = 32 << 20;

/// The snippets of a file, by what kind of file it is, and, of Raycast's,
/// the pages opened by a word. `password`: for one of Raycast's that has
/// one; else empty.
pub fn read(file: &Path, password: &str) -> Result<(Vec<Snippet>, Vec<LauncherLink>), String> {
    let kind = file.extension().unwrap_or_default().to_string_lossy();
    let kind = kind.to_ascii_lowercase();
    if !KINDS.contains(&kind.as_str()) {
        return Err(format!("Only these are read: {}", KINDS.join(", ")));
    }
    let bytes = std::fs::read(file).map_err(|error| error.to_string())?;
    if bytes.len() > LONGEST {
        return Err("It is too large for a file of snippets".to_string());
    }
    let mut links = Vec::new();
    let found = if kind == "alfredsnippets" {
        of_alfred(&bytes)?
    } else if kind == "rayconfig" {
        let (snippets, pages) = crate::rayconfig::read(&bytes, password)?;
        links = pages;
        snippets
    } else {
        if bytes.starts_with(b"bplist") {
            return Err("It is a binary list: plutil -convert xml1 writes it as text".to_string());
        }
        let text = String::from_utf8(bytes).map_err(|_| "It is no text".to_string())?;
        match kind.as_str() {
            "json" => {
                let all = serde_json::from_str(&text).unwrap_or_default();
                links = crate::rayconfig::links(&all);
                of_json(&text)?
            }
            "csv" => of_table(&text),
            "textexpander" | "plist" => of_plist(&text)?,
            _ => of_espanso(&text),
        }
    };
    if found.is_empty() && links.is_empty() {
        return Err("There is no snippet in it".to_string());
    }
    Ok((found, links))
}

/// What Alfred writes out: a packed file with a JSON for each, and an
/// `info.plist` with what stands before and after every word.
fn of_alfred(bytes: &[u8]) -> Result<Vec<Snippet>, String> {
    let files = unzipped(bytes).ok_or("It is no file of Alfred's, or a broken one")?;
    let info = files
        .iter()
        .find(|(name, _)| name.ends_with("info.plist"))
        .and_then(|(_, text)| plist(&String::from_utf8_lossy(text)))
        .unwrap_or_default();
    let around = |name: &str| info[name].as_str().unwrap_or("").to_string();
    let (before, after) = (
        around("snippetkeywordprefix"),
        around("snippetkeywordsuffix"),
    );
    let mut found = Vec::new();
    for (name, text) in files.iter().filter(|(name, _)| name.ends_with(".json")) {
        let one: Value =
            serde_json::from_slice(text).map_err(|error| format!("{name}: {error}"))?;
        let one = &one["alfredsnippet"];
        let of = |name: &str| one[name].as_str().unwrap_or("").to_string();
        let (keyword, text) = (of("keyword"), of("snippet"));
        if text.is_empty() {
            continue;
        }
        found.push(Snippet {
            keyword: if keyword.is_empty() {
                keyword
            } else {
                format!("{before}{keyword}{after}")
            },
            name: of("name"),
            text,
        });
    }
    Ok(found)
}

/// The files of a zip, by the list at its end. `None`: it is none, or not
/// one that is whole.
fn unzipped(bytes: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let two = |at: usize| Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?) as usize);
    let four = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?) as usize);
    let end = bytes.windows(4).rposition(|part| part == b"PK\x05\x06")?;
    let (count, mut at) = (two(end + 10)?, four(end + 16)?);
    let mut files = Vec::new();
    let mut room = LONGEST;
    for _ in 0..count {
        if bytes.get(at..at + 4)? != b"PK\x01\x02" {
            return None;
        }
        let (flags, method) = (two(at + 8)?, two(at + 10)?);
        let (packed, length) = (four(at + 20)?, four(at + 24)?);
        let (name, extra, note) = (two(at + 28)?, two(at + 30)?, two(at + 32)?);
        let place = four(at + 42)?;
        let called = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + name)?).into_owned();
        at += 46 + name + extra + note;
        // (1: with a password.)
        if flags & 1 != 0 || length > room {
            return None;
        }
        room -= length;
        let from = place + 30 + two(place + 26)? + two(place + 28)?;
        let data = bytes.get(from..from.checked_add(packed)?)?;
        let data = match method {
            0 => data.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, length).ok()?,
            _ => return None,
        };
        if data.len() != length {
            return None;
        }
        files.push((called, data));
    }
    Some(files)
}

/// TextExpander's group of snippets (`snippetsTE2`), or macOS's own text
/// replacements, dragged out of its settings (`phrase` and `shortcut`).
fn of_plist(text: &str) -> Result<Vec<Snippet>, String> {
    let list = plist(text).ok_or("It is no property list")?;
    let of = |one: &Value, name: &str| one[name].as_str().unwrap_or("").to_string();
    let theirs = list["snippetsTE2"].as_array().into_iter().flatten();
    let theirs = theirs.map(|one| {
        (
            of(one, "abbreviation"),
            of(one, "label"),
            of(one, "plainText"),
        )
    });
    let own = list.as_array().into_iter().flatten();
    let own = own.map(|one| (of(one, "shortcut"), String::new(), of(one, "phrase")));
    let all = theirs.chain(own).filter(|(.., text)| !text.is_empty());
    Ok(all
        .map(|(keyword, name, text)| Snippet {
            name: if name.is_empty() {
                keyword.clone()
            } else {
                name
            },
            keyword,
            text,
        })
        .collect())
}

/// A property list as Apple's programs write it, in XML.
fn plist(text: &str) -> Option<Value> {
    let start = text.find("<plist")?;
    let mut rest = &text[start + text[start..].find('>')? + 1..];
    plist_value(&mut rest, 0)
}

fn plist_value(rest: &mut &str, deep: usize) -> Option<Value> {
    if deep > 32 {
        return None;
    }
    /// The next mark (`<dict>` is `dict`).
    fn mark<'a>(rest: &mut &'a str) -> Option<&'a str> {
        loop {
            let after = rest.trim_start().strip_prefix('<')?;
            if let Some(note) = after.strip_prefix("!--") {
                *rest = &note[note.find("-->")? + 3..];
                continue;
            }
            let end = after.find('>')?;
            *rest = &after[end + 1..];
            return Some(after[..end].trim());
        }
    }
    /// The letters up to the end of the mark that was begun.
    fn letters(rest: &mut &str) -> Option<String> {
        let (text, after) = rest.split_once('<')?;
        *rest = &after[after.find('>')? + 1..];
        Some(unmarked(text))
    }
    Some(match mark(rest)? {
        "dict" => {
            let mut all = serde_json::Map::new();
            loop {
                match mark(rest)? {
                    "/dict" => break Value::Object(all),
                    "key" => {
                        let name = letters(rest)?;
                        all.insert(name, plist_value(rest, deep + 1)?);
                    }
                    _ => return None,
                }
            }
        }
        "array" => {
            let mut all = Vec::new();
            loop {
                let mut ahead = *rest;
                if mark(&mut ahead)? == "/array" {
                    *rest = ahead;
                    break Value::Array(all);
                }
                all.push(plist_value(rest, deep + 1)?);
            }
        }
        "true/" => Value::Bool(true),
        "false/" => Value::Bool(false),
        one if one.ends_with('/') => Value::String(String::new()),
        // (Numbers and days are not needed here: as they are written.)
        "string" | "integer" | "real" | "date" | "data" => Value::String(letters(rest)?),
        _ => return None,
    })
}

/// `&lt;` and the like as what they stand for.
fn unmarked(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let read = rest.find(';').and_then(|end| {
            let letter = match &rest[1..end] {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                other => {
                    let number = other.strip_prefix('#')?;
                    let number = match number.strip_prefix('x') {
                        Some(number) => u32::from_str_radix(number, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(number)?
                }
            };
            Some((letter, end + 1))
        });
        let (letter, length) = read.unwrap_or(('&', 1));
        out.push(letter);
        rest = &rest[length..];
    }
    out + rest
}

/// Raycast's (`name`, `text`, `keyword`), and gevrek's own.
fn of_json(text: &str) -> Result<Vec<Snippet>, String> {
    let all: Vec<Snippet> = serde_json::from_str(text).map_err(|error| error.to_string())?;
    Ok(all.into_iter().filter(|one| !one.text.is_empty()).collect())
}

/// `trigger` and `replace` of each match. One with variables (`{{name}}`)
/// is left out: what fills them is a program of Espanso's.
fn of_espanso(text: &str) -> Vec<Snippet> {
    let mut found: Vec<Snippet> = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let part = line.trim_start().trim_start_matches("- ").trim_start();
        if let Some(word) = part.strip_prefix("trigger:") {
            let keyword = unquoted(word.trim());
            found.push(Snippet {
                name: keyword.clone(),
                keyword,
                text: String::new(),
            });
        } else if let Some(put) = part.strip_prefix("replace:") {
            let Some(snippet) = found.last_mut() else {
                continue;
            };
            let put = put.trim();
            if !put.starts_with(['|', '>']) {
                snippet.text = unquoted(put);
                continue;
            }
            // The lines after it that stand further in.
            let blanks = |line: &str| line.len() - line.trim_start().len();
            let of = line.find("replace:").unwrap_or(0);
            let mut block: Vec<&str> = Vec::new();
            while let Some(next) = lines.next_if(|next| next.trim().is_empty() || blanks(next) > of)
            {
                block.push(next);
            }
            let least = block
                .iter()
                .filter(|line| !line.trim().is_empty())
                .map(|line| blanks(line))
                .min()
                .unwrap_or(0);
            let block: Vec<&str> = block
                .iter()
                .map(|line| line.get(least..).unwrap_or(""))
                .collect();
            let by = if put.starts_with('>') { " " } else { "\n" };
            snippet.text = block.join(by).trim_end().to_string();
        }
    }
    found.retain(|one| !one.text.is_empty() && !one.keyword.is_empty() && !one.text.contains("{{"));
    found
}

fn unquoted(text: &str) -> String {
    if let Some(inner) = text
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
    {
        // (A text in double quotes is written as JSON writes one.)
        return serde_json::from_str(text).unwrap_or_else(|_| inner.to_string());
    }
    text.strip_prefix('\'')
        .and_then(|text| text.strip_suffix('\''))
        .map_or(text.to_string(), |inner| inner.replace("''", "'"))
}

/// A table: by the names in its first line, else name, text, keyword.
fn of_table(text: &str) -> Vec<Snippet> {
    let mut rows = rows(text).into_iter().peekable();
    let place = |row: &[String], names: &[&str]| {
        row.iter()
            .position(|cell| names.contains(&cell.trim().to_lowercase().as_str()))
    };
    let first = rows.peek().cloned().unwrap_or_default();
    let texts = place(&first, &["text", "snippet", "content", "replace"]);
    let (name, text, keyword) = match texts {
        Some(texts) => {
            rows.next();
            (
                place(&first, &["name", "title", "label"]),
                texts,
                place(&first, &["keyword", "trigger", "abbreviation", "shortcut"]),
            )
        }
        None => (Some(0), 1, Some(2)),
    };
    rows.filter_map(|row| {
        let cell = |at: Option<usize>| at.and_then(|at| row.get(at)).cloned().unwrap_or_default();
        let snippet = Snippet {
            keyword: cell(keyword).trim().to_string(),
            name: cell(name).trim().to_string(),
            text: cell(Some(text)),
        };
        (!snippet.text.is_empty()).then_some(snippet)
    })
    .collect()
}

fn rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = vec![vec![String::new()]];
    let mut quoted = false;
    let mut letters = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(letter) = letters.next() {
        let row = rows.last_mut().expect("there is always one");
        let cell = row.last_mut().expect("there is always one");
        match letter {
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                cell.push('"');
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            ',' if !quoted => row.push(String::new()),
            '\r' if !quoted => {}
            '\n' if !quoted => rows.push(vec![String::new()]),
            other => cell.push(other),
        }
    }
    rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(keyword: &str, name: &str, text: &str) -> Snippet {
        Snippet {
            keyword: keyword.to_string(),
            name: name.to_string(),
            text: text.to_string(),
        }
    }

    /// A zip with these files, each as it is or packed.
    fn zipped(files: &[(&str, &str, bool)]) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (name, text, pack) in files {
            let data = if *pack {
                miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6)
            } else {
                text.as_bytes().to_vec()
            };
            let place = out.len() as u32;
            let mut about = Vec::new();
            about.extend([0u8, 0]);
            about.extend((if *pack { 8u16 } else { 0 }).to_le_bytes());
            about.extend([0; 8]);
            about.extend((data.len() as u32).to_le_bytes());
            about.extend((text.len() as u32).to_le_bytes());
            about.extend((name.len() as u16).to_le_bytes());
            about.extend([0, 0]);
            out.extend(b"PK\x03\x04\x14\0");
            out.extend(&about);
            out.extend(name.as_bytes());
            out.extend(data);
            list.extend(b"PK\x01\x02\x14\0\x14\0");
            list.extend(&about);
            list.extend([0; 10]);
            list.extend(place.to_le_bytes());
            list.extend(name.as_bytes());
        }
        let place = out.len() as u32;
        out.extend(&list);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((list.len() as u32).to_le_bytes());
        out.extend(place.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn what_alfred_writes_out_is_read() {
        let info = "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>snippetkeywordprefix</key><string>!</string><key>snippetkeywordsuffix</key><string/></dict></plist>";
        let one = |text: &str, keyword: &str| {
            format!(
                r#"{{"alfredsnippet":{{"snippet":"{text}","uid":"1","name":"Sign","keyword":"{keyword}"}}}}"#
            )
        };
        let long = "Best ".repeat(50);
        let packed = zipped(&[
            ("Sign [1].json", &one(&long, "sig"), true),
            ("None [2].json", &one("x", ""), false),
            ("info.plist", info, true),
        ]);
        assert_eq!(
            of_alfred(&packed).unwrap(),
            [one_of("!sig", &long), one_of("", "x")]
        );
        for length in [0, 10, packed.len() / 2, packed.len() - 1] {
            // (Whatever is broken is refused, and nothing falls over.)
            let _ = of_alfred(&packed[..length]);
        }
        assert!(of_alfred(b"PK").is_err());
    }

    fn one_of(keyword: &str, text: &str) -> Snippet {
        one(keyword, "Sign", text)
    }

    #[test]
    fn apples_lists_are_read_textexpanders_and_macoss_own() {
        let theirs = "<plist version=\"1.0\">\n<dict><!-- a note --><key>name</key><string>Mine</string><key>on</key><true/>\n<key>snippetsTE2</key><array><dict><key>abbreviation</key><string>;a</string><key>label</key><string>A &amp; B</string><key>plainText</key><string>1 &lt; 2 &#65;&#x42; &no;</string><key>snippetType</key><integer>0</integer></dict></array></dict></plist>";
        assert_eq!(
            of_plist(theirs).unwrap(),
            [one(";a", "A & B", "1 < 2 AB &no;")]
        );
        let own = "<plist version=\"1.0\"><array><dict><key>phrase</key><string>On my way!</string><key>shortcut</key><string>omw</string></dict></array></plist>";
        assert_eq!(of_plist(own).unwrap(), [one("omw", "omw", "On my way!")]);
        for text in ["", "<plist>", "<plist><dict>", "<plist><dict><key>a</dict>"] {
            assert!(of_plist(text).is_err(), "{text}");
        }
        let deep = format!("<plist>{}", "<array>".repeat(100_000));
        assert!(of_plist(&deep).is_err());
    }

    #[test]
    fn what_raycast_writes_out_is_read() {
        let text = r#"[{"name":"Sign","text":"Best,\nMe","keyword":";s"},{"name":"No word","text":"x"},{"name":"Empty"}]"#;
        assert_eq!(
            of_json(text).unwrap(),
            [one(";s", "Sign", "Best,\nMe"), one("", "No word", "x")]
        );
        assert!(of_json("{").is_err());
    }

    #[test]
    fn espansos_plain_matches_are_read_and_those_with_variables_are_not() {
        let text = "matches:\n  - trigger: \":hi\"\n    replace: \"Hello\\nyou\"\n  - trigger: ':it'\n    replace: 'it''s'\n  - trigger: :sig\n    replace: |\n      Best,\n        Me\n\n  - trigger: \":now\"\n    replace: \"{{now}}\"\n    vars:\n      - name: now\n";
        assert_eq!(
            of_espanso(text),
            [
                one(":hi", ":hi", "Hello\nyou"),
                one(":it", ":it", "it's"),
                one(":sig", ":sig", "Best,\n  Me"),
            ]
        );
    }

    #[test]
    fn a_table_is_read_by_its_heading_or_in_the_usual_order() {
        let headed = "\u{feff}Keyword,Text,Name\r\n;a,\"one, \"\"two\"\"\nthree\",A\r\n\r\n";
        assert_eq!(of_table(headed), [one(";a", "A", "one, \"two\"\nthree")]);
        assert_eq!(
            of_table("A,first,;a\nB,second"),
            [one(";a", "A", "first"), one("", "B", "second")]
        );
    }
}
