//! Snippets from elsewhere: what Raycast writes out (JSON), Espanso's match
//! files (YAML, the plain ones), and any table of them (CSV).

use crate::snippets::Snippet;
use std::path::Path;

/// The snippets of a file, by what kind of file it is.
pub fn read(file: &Path) -> Result<Vec<Snippet>, String> {
    let text = std::fs::read_to_string(file).map_err(|error| error.to_string())?;
    let kind = file.extension().unwrap_or_default().to_string_lossy();
    let found = match kind.to_ascii_lowercase().as_str() {
        "json" => of_json(&text)?,
        "yml" | "yaml" => of_espanso(&text),
        "csv" => of_table(&text),
        _ => return Err("Only .json, .yml and .csv files are read".to_string()),
    };
    if found.is_empty() {
        return Err("There is no snippet in it".to_string());
    }
    Ok(found)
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
