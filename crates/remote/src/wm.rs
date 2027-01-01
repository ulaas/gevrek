//! The gevrek of this machine, asked to do what only it can: a window that is
//! shown on another machine floats, so that it can have the size it has there.

use crate::screen::locked;
use gevrek_link::{Event, Link, Request};
use serde_json::Value;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// So long an answer is waited for. (Without one it is done without.)
const ANSWERS: Duration = Duration::from_secs(1);

fn link() -> &'static Mutex<Link> {
    static LINK: OnceLock<Mutex<Link>> = OnceLock::new();
    LINK.get_or_init(|| {
        let address = gevrek_protocol::DEFAULT_WM_ENDPOINT.to_string();
        Mutex::new(Link::start(address, || {}))
    })
}

/// Have a command done, and wait until it is. Whether it was.
pub fn dispatch(command: &Value) -> bool {
    let link = locked(link());
    link.poll();
    link.send(Request::Dispatch(command.to_string()));
    answer(&link, |event| match event {
        Event::Dispatched { error, .. } => {
            if let Some(error) = &error {
                log::debug!("gevrek did not do {command}: {error}");
            }
            Some(error.is_none())
        }
        _ => None,
    })
    .unwrap_or(false)
}

/// What gevrek says there is (`gevrek state --json`).
pub fn state() -> Option<Value> {
    let link = locked(link());
    link.poll();
    link.send(Request::State);
    answer(&link, |event| match event {
        Event::State(state) => Some(state),
        _ => None,
    })
}

fn answer<T>(link: &Link, mut is: impl FnMut(Event) -> Option<T>) -> Option<T> {
    let began = Instant::now();
    while began.elapsed() < ANSWERS {
        if let Some(answer) = link.poll().into_iter().find_map(&mut is) {
            return Some(answer);
        }
        // (The line is read by looking; the answer is a moment away.)
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

/// Every window a state tells of, wherever in it.
pub fn windows(state: &Value) -> Vec<&Value> {
    let mut found = Vec::new();
    let mut look = vec![state];
    while let Some(value) = look.pop() {
        match value {
            Value::Object(fields) => {
                if fields.contains_key("window_id") && fields.contains_key("is_tiled") {
                    found.push(value);
                }
                look.extend(fields.values());
            }
            Value::Array(items) => look.extend(items),
            _ => {}
        }
    }
    found
}

/// A window that floats for as long as this is there, where it was tiled.
pub struct Floats(u64);

impl Floats {
    /// `is` says which window it is, by gevrek's number. `None` where it
    /// floats already, or gevrek does not have it.
    pub fn begin(is: impl Fn(u64) -> bool) -> Option<Self> {
        let state = state()?;
        let (id, tiled) = windows(&state).into_iter().find_map(|window| {
            let id = window["window_id"].as_u64().filter(|id| is(*id))?;
            Some((id, window["is_tiled"] == true))
        })?;
        (tiled && floating(id, true)).then_some(Self(id))
    }
}

impl Drop for Floats {
    fn drop(&mut self) {
        floating(self.0, false);
    }
}

fn floating(id: u64, enabled: bool) -> bool {
    dispatch(&serde_json::json!({
        "command": "set_window_floating",
        "selector": {"kind": "handle", "value": id},
        "enabled": enabled,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_window_of_a_state_is_found() {
        let window = |id: u64| json!({"window_id": id, "is_tiled": true});
        let state = json!({"monitors": [
            {"workspaces": [{"windows": [window(1), window(2)]}, {"windows": []}]},
            {"workspaces": [{"windows": [window(3)]}]},
        ]});
        let mut ids: Vec<u64> = windows(&state)
            .iter()
            .filter_map(|window| window["window_id"].as_u64())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 2, 3]);
    }

    /// The command is one the model has, written as a binding is.
    #[test]
    fn the_command_is_a_command() {
        let command = json!({
            "command": "set_window_floating",
            "selector": {"kind": "handle", "value": 7},
            "enabled": true,
        });
        serde_json::from_value::<gevrek_model::command::DispatchCommand>(command).unwrap();
    }
}
