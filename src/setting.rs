//! `gevrek set` and `gevrek unsaved`: one setting of the running
//! configuration, by its place in the file, and what runs without being in
//! the file.

use serde_json::Value;

/// A setting's place as the file has it, from how it is written by hand:
/// `desktop.focus.history_size`, `/desktop/focus/history_size`, and both
/// without the `desktop` most of them begin with.
pub fn place(said: &str, config: &Value) -> Option<String> {
    let steps: Vec<&str> = said
        .split(['.', '/'])
        .map(str::trim)
        .filter(|step| !step.is_empty())
        .collect();
    if steps.is_empty() {
        return None;
    }
    let whole = format!("/{}", steps.join("/"));
    [whole.clone(), format!("/desktop{whole}")]
        .into_iter()
        .find(|place| config.pointer(place).is_some() || is_known(place))
}

/// Whether the schema has a setting of this place (one that is not said is
/// not always in the file). Places in lists are not in it.
fn is_known(place: &str) -> bool {
    gevrek_schema::catalogue()
        .iter()
        .any(|setting| setting.pointer == place)
}

/// The settings a mistyped one may have meant: those that end as it does,
/// or have its last word in them.
pub fn meant(said: &str) -> Vec<String> {
    let last = said
        .rsplit(['.', '/'])
        .find(|step| !step.trim().is_empty())
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    if last.len() < 3 {
        return Vec::new();
    }
    let mut found: Vec<String> = gevrek_schema::catalogue()
        .iter()
        .map(|setting| setting.pointer.clone())
        .filter(|pointer| {
            pointer
                .rsplit('/')
                .next()
                .is_some_and(|name| name.contains(&last))
        })
        .collect();
    if found.is_empty() {
        // The last word is the mistyped one: what there is beside it.
        let steps: Vec<&str> = said
            .split(['.', '/'])
            .filter(|step| !step.trim().is_empty())
            .collect();
        if let [.., within, _] = steps[..] {
            let within = format!("/{}/", within.trim());
            found = gevrek_schema::catalogue()
                .iter()
                .map(|setting| setting.pointer.clone())
                .filter(|pointer| {
                    pointer
                        .rfind('/')
                        .is_some_and(|end| pointer[..=end].ends_with(&within))
                })
                .collect();
        }
    }
    found.sort_by_key(|pointer| (!pointer.ends_with(&format!("/{last}")), pointer.len()));
    found.truncate(8);
    found
}

/// A value as it is written by hand: JSON where it is that, `on` and `off`
/// where a switch is there now, and words without quotes else.
pub fn value(said: &str, now: Option<&Value>) -> Value {
    if matches!(now, Some(Value::Bool(_))) {
        match said.trim().to_lowercase().as_str() {
            "on" | "yes" => return Value::Bool(true),
            "off" | "no" => return Value::Bool(false),
            _ => {}
        }
    }
    // (A text that reads as a number stays one: `"12"` is a name there.)
    if matches!(now, Some(Value::String(_))) && !said.trim_start().starts_with('"') {
        return Value::String(said.to_string());
    }
    serde_json::from_str(said).unwrap_or_else(|_| Value::String(said.to_string()))
}

/// Put `value` at `place` (`/desktop/focus/history_size`). Its parents are
/// made where they are not written. False: there is no such place (beyond
/// the end of a list, under a number).
pub fn put(config: &mut Value, place: &str, value: Value) -> bool {
    let mut at = config;
    for step in place.split('/').skip(1) {
        if at.is_null() {
            *at = Value::Object(Default::default());
        }
        at = match at {
            Value::Object(fields) => fields.entry(step.to_string()).or_insert(Value::Null),
            Value::Array(items) => match step
                .parse::<usize>()
                .ok()
                .and_then(|index| items.get_mut(index))
            {
                Some(item) => item,
                None => return false,
            },
            _ => return false,
        };
    }
    *at = value;
    true
}

/// What is otherwise in `now` than in `before`, each place with what it was
/// and what it is. A list of another length is told as a whole.
pub fn differences(before: &Value, now: &Value) -> Vec<(String, Value, Value)> {
    fn walk(at: String, before: &Value, now: &Value, found: &mut Vec<(String, Value, Value)>) {
        match (before, now) {
            (Value::Object(one), Value::Object(other)) => {
                let mut names: Vec<&String> = one.keys().chain(other.keys()).collect();
                names.sort();
                names.dedup();
                for name in names {
                    walk(
                        format!("{at}/{name}"),
                        one.get(name).unwrap_or(&Value::Null),
                        other.get(name).unwrap_or(&Value::Null),
                        found,
                    );
                }
            }
            (Value::Array(one), Value::Array(other)) if one.len() == other.len() => {
                for (index, (one, other)) in one.iter().zip(other).enumerate() {
                    walk(format!("{at}/{index}"), one, other, found);
                }
            }
            _ if before != now => found.push((at, before.clone(), now.clone())),
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(String::new(), before, now, &mut found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> Value {
        serde_json::to_value(gevrek_model::Config::new()).expect("a configuration")
    }

    #[test]
    fn a_setting_is_found_however_its_place_is_written() {
        let config = config();
        let wanted = Some("/desktop/focus/history_size".to_string());
        for said in [
            "desktop.focus.history_size",
            "/desktop/focus/history_size",
            "focus.history_size",
            "focus/history_size",
        ] {
            assert_eq!(place(said, &config), wanted, "{said}");
        }
        assert_eq!(place("focus.histroy_size", &config), None);
        assert_eq!(place(" ", &config), None);
        assert!(meant("focus.history")
            .iter()
            .any(|place| place == "/desktop/focus/history_size"));
        assert!(meant("focus.histroy_size")
            .iter()
            .any(|place| place == "/desktop/focus/history_size"));
    }

    #[test]
    fn a_value_is_read_as_what_is_there() {
        assert_eq!(value("on", Some(&json!(false))), json!(true));
        assert_eq!(value("on", Some(&json!("off"))), json!("on"));
        assert_eq!(value("12", Some(&json!(3))), json!(12));
        assert_eq!(value("12", Some(&json!("name"))), json!("12"));
        assert_eq!(value("\"12\"", Some(&json!("name"))), json!("12"));
        assert_eq!(value("[1, 2]", None), json!([1, 2]));
        assert_eq!(value("two words", None), json!("two words"));
    }

    #[test]
    fn what_is_put_is_the_one_difference() {
        let before = config();
        let mut now = before.clone();
        assert!(put(&mut now, "/desktop/focus/history_size", json!(77)));
        let found = differences(&before, &now);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, "/desktop/focus/history_size");
        assert_eq!(found[0].2, json!(77));
        assert!(gevrek_model::Config::from_json(&now.to_string()).is_ok());

        let mut list = json!({ "of": [1, 2] });
        assert!(put(&mut list, "/of/1", json!(5)));
        assert!(!put(&mut list, "/of/2", json!(5)));
        assert!(!put(&mut list, "/of/0/more", json!(5)));
        assert_eq!(
            differences(&json!({ "of": [1, 2] }), &list),
            [("/of/1".to_string(), json!(2), json!(5))]
        );
    }
}
