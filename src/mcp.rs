//! `gevrek mcp`: gevrek for an assistant, by the Model Context Protocol
//! (JSON-RPC 2.0, one message a line, on the standard input and output).
//!
//! The assistant's program starts it, and it does what the command line
//! does, no more: what cannot be taken back is only shown in the launcher,
//! for the person to choose. What is said here is made from what was asked;
//! the asking of gevrek itself is handed in.

use serde_json::{json, Value};

/// The versions of the protocol that are spoken, the newest first.
const VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// What can be asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The displays, workspaces and windows.
    State,
    /// What the launcher's tools answer to a text.
    Find(String),
    /// The launcher with a text in it; `run`: its first line at once.
    Launcher {
        typed: String,
        run: bool,
    },
    Notify {
        title: String,
        text: String,
    },
    Snippets,
    KeepSnippet {
        keyword: String,
        name: String,
        text: String,
    },
}

fn tools() -> Value {
    let tool = |name: &str, about: &str, fields: Value, needed: Value| {
        json!({
            "name": name,
            "description": about,
            "inputSchema": {
                "type": "object",
                "properties": fields,
                "required": needed,
                "additionalProperties": false,
            },
        })
    };
    let text = |about: &str| json!({"type": "string", "description": about});
    json!([
        tool(
            "gevrek_state",
            "The displays, workspaces and windows of the desktop, as JSON",
            json!({}),
            json!([]),
        ),
        tool(
            "gevrek_find",
            "What gevrek's launcher answers to a text: sums, units, files, bookmarks, emoji and its other tools (\"files report\", \"weather oslo\"). Nothing is carried out.",
            json!({"text": text("What is typed into the launcher")}),
            json!(["text"]),
        ),
        tool(
            "gevrek_launcher",
            "Open the launcher with a text in it, or (run) carry out the first line it finds: start a program, go to a window. A line that cannot be taken back is only shown.",
            json!({"text": text("What is typed into the launcher"), "run": {"type": "boolean"}}),
            json!(["text"]),
        ),
        tool(
            "gevrek_notify",
            "Show a notification on the desktop",
            json!({"title": text("Its title"), "text": text("What it says")}),
            json!(["title"]),
        ),
        tool(
            "gevrek_snippets",
            "The person's snippets: texts kept to be put in again",
            json!({}),
            json!([]),
        ),
        tool(
            "gevrek_keep_snippet",
            "Keep a text as a snippet; one with the same keyword is replaced",
            json!({
                "keyword": text("The word it is found by, such as ;sig"),
                "name": text("Its name"),
                "text": text("The text"),
            }),
            json!(["name", "text"]),
        ),
    ])
}

/// What a tool's name and what it was given ask for.
fn asked(name: &str, given: &Value) -> Result<Asked, String> {
    let known: &[&str] = match name {
        "gevrek_state" | "gevrek_snippets" => &[],
        "gevrek_find" => &["text"],
        "gevrek_launcher" => &["text", "run"],
        "gevrek_notify" => &["title", "text"],
        "gevrek_keep_snippet" => &["keyword", "name", "text"],
        _ => return Err(format!("there is no tool {name}")),
    };
    for field in given.as_object().into_iter().flat_map(|all| all.keys()) {
        if !known.contains(&field.as_str()) {
            return Err(format!("{name} knows no {field}"));
        }
    }
    let maybe = |field: &str| match &given[field] {
        Value::Null => Ok(String::new()),
        Value::String(text) => Ok(text.clone()),
        _ => Err(format!("{field} has to be a text")),
    };
    let text = |field: &str| match maybe(field)? {
        text if text.is_empty() => Err(format!("{field} is missing")),
        text => Ok(text),
    };
    Ok(match name {
        "gevrek_state" => Asked::State,
        "gevrek_find" => Asked::Find(text("text")?),
        "gevrek_launcher" => Asked::Launcher {
            typed: maybe("text")?,
            run: match &given["run"] {
                Value::Null => false,
                Value::Bool(run) => *run,
                _ => return Err("run has to be true or false".to_string()),
            },
        },
        "gevrek_notify" => Asked::Notify {
            title: text("title")?,
            text: maybe("text")?,
        },
        "gevrek_snippets" => Asked::Snippets,
        _ => Asked::KeepSnippet {
            keyword: maybe("keyword")?,
            name: text("name")?,
            text: text("text")?,
        },
    })
}

/// What comes of one message.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// Nothing is said to it.
    Nothing,
    /// This is said.
    Say(Value),
    /// This is to be done, and what comes of it said with [`done`].
    Do(Value, Asked),
}

fn wrong(id: Value, code: i32, why: &str) -> Next {
    Next::Say(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": why}}))
}

/// Read a message, and say what is to come of it.
pub fn heard(line: &str) -> Next {
    let message: Value = match serde_json::from_str(line) {
        Ok(message) => message,
        Err(error) => return wrong(Value::Null, -32700, &error.to_string()),
    };
    let Some(method) = message["method"].as_str() else {
        // (An answer to something that was never asked, or no message.)
        return match message.get("result").or(message.get("error")) {
            Some(_) => Next::Nothing,
            None => wrong(Value::Null, -32600, "there is no method"),
        };
    };
    // (Without a number it is told, not asked: nothing is said to it.)
    let id = match message.get("id") {
        Some(id) if id.is_string() || id.is_number() => id.clone(),
        _ => return Next::Nothing,
    };
    let say =
        |id: Value, result: Value| Next::Say(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    match method {
        "initialize" => {
            let wanted = message["params"]["protocolVersion"].as_str();
            let version = wanted
                .filter(|wanted| VERSIONS.contains(wanted))
                .unwrap_or(VERSIONS[0]);
            say(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "gevrek", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
        }
        "ping" => say(id, json!({})),
        "tools/list" => say(id, json!({"tools": tools()})),
        "tools/call" => {
            let params = &message["params"];
            let name = params["name"].as_str().unwrap_or("");
            match asked(name, &params["arguments"]) {
                Ok(asked) => Next::Do(id, asked),
                Err(why) => wrong(id, -32602, &why),
            }
        }
        other => wrong(id, -32601, &format!("{other} is not known here")),
    }
}

/// What is said once something was done, or could not be.
pub fn done(id: Value, came: Result<String, String>) -> Value {
    let (text, wrong) = match came {
        Ok(text) => (text, false),
        Err(why) => (why, true),
    };
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {"content": [{"type": "text", "text": text}], "isError": wrong},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(line: &str) -> Value {
        match heard(line) {
            Next::Say(said) => said,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_assistant_is_greeted_and_told_what_there_is() {
        let hello = |version: &str| {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": version}});
            said(&line.to_string())["result"]["protocolVersion"].clone()
        };
        assert_eq!(hello("2024-11-05"), "2024-11-05");
        assert_eq!(hello("1999-01-01"), VERSIONS[0]);
        let list = said(r#"{"jsonrpc":"2.0","id":"a","method":"tools/list"}"#);
        assert_eq!(list["id"], "a");
        let list = list["result"]["tools"].as_array().unwrap().clone();
        for tool in &list {
            // (Each that is offered is one that is known.)
            let name = tool["name"].as_str().unwrap();
            let why = asked(name, &json!({"nothing": 1})).unwrap_err();
            assert!(why.contains("knows no"), "{name}: {why}");
        }
        assert_eq!(list.len(), 6);
    }

    #[test]
    fn what_is_asked_for_is_read_whole_or_refused() {
        let call = |name: &str, given: Value| {
            let params = json!({"name": name, "arguments": given});
            let line = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": params});
            heard(&line.to_string())
        };
        assert_eq!(
            call("gevrek_launcher", json!({"text": "firefox", "run": true})),
            Next::Do(
                json!(7),
                Asked::Launcher {
                    typed: "firefox".to_string(),
                    run: true
                }
            )
        );
        assert_eq!(
            call("gevrek_state", Value::Null),
            Next::Do(json!(7), Asked::State)
        );
        for (name, given) in [
            ("gevrek_find", json!({})),
            ("gevrek_find", json!({"text": 5})),
            ("gevrek_launcher", json!({"text": "a", "run": "yes"})),
            ("gevrek_format", json!({})),
        ] {
            assert!(
                matches!(call(name, given), Next::Say(said) if said["error"]["code"] == -32602),
                "{name}"
            );
        }
    }

    #[test]
    fn what_is_told_gets_no_answer_and_what_is_broken_is_said() {
        let told = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert_eq!(heard(told), Next::Nothing);
        assert_eq!(said("{")["error"]["code"], -32700);
        assert_eq!(said("[]")["error"]["code"], -32600);
        let other = r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#;
        assert_eq!(said(other)["error"]["code"], -32601);
        assert_eq!(done(json!(1), Err("no".into()))["result"]["isError"], true);
    }
}
