//! An extension for gevrek's launcher that counts things: `tally coffee`.
//!
//! What goes in and out is described in gevrek's `docs/PLUGINS.md`.

use serde_json::{json, Value};

#[link(wasm_import_module = "gevrek")]
extern "C" {
    /// The one door out: a question in JSON, and where the answer lies.
    fn ask(at: *const u8, length: usize) -> u64;
}

/// Room for a text that gevrek writes into this program's memory. (It is not
/// given back: the memory is gone with the answer.)
#[no_mangle]
pub extern "C" fn gevrek_room(length: usize) -> *mut u8 {
    Box::leak(vec![0; length].into_boxed_slice()).as_mut_ptr()
}

/// A question of gevrek's: where it lies, and where the answer to it does.
#[no_mangle]
pub extern "C" fn gevrek_asked(at: *const u8, length: usize) -> u64 {
    // SAFETY: gevrek wrote `length` bytes into the room it was given there.
    let question = unsafe { std::slice::from_raw_parts(at, length) };
    let question = serde_json::from_slice(question).unwrap_or(Value::Null);
    let answer = answer(&question).unwrap_or_else(|why| json!({"error": why}));
    let text = answer.to_string().into_bytes().leak();
    ((text.as_ptr() as u64) << 32) | text.len() as u64
}

/// Ask gevrek for something that the person agreed to.
fn door(question: Value) -> Result<Value, String> {
    let text = question.to_string();
    // SAFETY: the place and the length are those of `text`, which lives on.
    let both = unsafe { ask(text.as_ptr(), text.len()) };
    let (at, length) = ((both >> 32) as usize, both as u32 as usize);
    // SAFETY: gevrek wrote the answer there, into room of this program's.
    let said = unsafe { std::slice::from_raw_parts(at as *const u8, length) };
    let mut said: Value = serde_json::from_slice(said).map_err(|error| error.to_string())?;
    match said["error"].as_str() {
        Some(why) => Err(why.to_string()),
        None => Ok(said["ok"].take()),
    }
}

fn count(name: &str) -> Result<u64, String> {
    let kept = door(json!({"do": "storage.get", "key": name}))?;
    Ok(kept
        .as_str()
        .and_then(|kept| kept.parse().ok())
        .unwrap_or(0))
}

fn line(name: &str) -> Result<Value, String> {
    let count = count(name)?;
    Ok(json!({
        "title": format!("{name}: {count}"),
        "detail": "One more",
        "run": format!("+{name}"),
        "more": [
            {"title": "Copy the number", "copy": count.to_string()},
            {"title": "Begin anew", "run": format!("-{name}")},
        ],
    }))
}

fn answer(question: &Value) -> Result<Value, String> {
    let typed = question["typed"].as_str().unwrap_or("").trim();
    match question["ask"].as_str() {
        Some("run") => {
            let chosen = question["chosen"].as_str().unwrap_or("");
            if let Some(name) = chosen.strip_prefix('-') {
                door(json!({"do": "storage.remove", "key": name}))?;
                return Ok(json!({"say": format!("{name} is not counted any more")}));
            }
            let name = chosen.trim_start_matches('+');
            let count = (count(name)? + 1).to_string();
            door(json!({"do": "storage.set", "key": name, "value": count}))?;
            Ok(json!({"say": format!("{name}: {count}")}))
        }
        // (`list` as it is typed, and `card` for the card.)
        _ => {
            let names = door(json!({"do": "storage.keys"}))?;
            let names = names.as_array().into_iter().flatten();
            let mut names: Vec<&str> = names
                .filter_map(Value::as_str)
                .filter(|name| name.contains(typed))
                .collect();
            if !typed.is_empty() && !names.contains(&typed) {
                names.push(typed);
            }
            let lines: Result<Vec<Value>, String> = names.into_iter().map(line).collect();
            Ok(json!({"lines": lines?}))
        }
    }
}
