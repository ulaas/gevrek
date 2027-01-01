//! What the windows of other programs can be told to do on Linux: the items
//! of their menus, and their tabs, by what programs tell screen readers
//! (AT-SPI, on a message bus of its own). `controls.rs` of the system's part
//! does the same on Windows.
//!
//! Programs say nothing until the session wants it (`org.a11y.Status`):
//! switching that on is offered where nothing was found, and never done
//! without being asked. The page a browser shows is not looked into, and
//! GTK 4 says nothing of what is in a menu that is closed.

use futures_util::future::join_all;
use gevrek_launch::tools::{Pressed, Window};
use std::time::{Duration, Instant};
use zbus::Connection;
use zbus::{OwnedObjectPath, OwnedVariant};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ACTION: &str = "org.a11y.atspi.Action";
const SELECTION: &str = "org.a11y.atspi.Selection";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

const ITEM: u8 = 0;
const TAB: u8 = 2;

/// One thing of a program's: its connection, and its place there.
type Thing = (String, OwnedObjectPath);

/// How long a program may take to answer, and how long all of it may take.
const ANSWERS: Duration = Duration::from_millis(1500);
const ALL: Duration = Duration::from_secs(4);
/// So many things of a window are looked at.
const MOST: usize = 4000;

// The roles of things, by the numbers of `AtspiRole`.
const MENU: u32 = 33;
const ITEMS: [u32; 3] = [35, 8, 45];
const PAGE_TAB: u32 = 37;
const PASSWORD: u32 = 40;
/// What is in a window and has neither: tables, trees, lists, texts,
/// terminals, documents and pages.
const CONTENT: [u32; 8] = [55, 66, 65, 61, 60, 82, 95, 31];
/// The bit of the state of a thing that can be used.
const SENSITIVE: u32 = 24;
/// The bit of the one that has the keyboard.
const FOCUSED: u32 = 12;
/// So long the field that is typed into may take to be found.
const FIELD: Duration = Duration::from_millis(250);

async fn call<B, A>(
    bus: &Connection,
    of: &Thing,
    interface: &str,
    method: &str,
    body: &B,
) -> Option<A>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
    A: serde::de::DeserializeOwned + zbus::zvariant::Type,
{
    let answer = bus
        .call_method(Some(of.0.as_str()), &of.1, Some(interface), method, body)
        .await
        .ok()?;
    answer.body().deserialize().ok()
}

async fn text(bus: &Connection, of: &Thing, name: &str) -> String {
    let value: Option<OwnedVariant> = call(bus, of, PROPERTIES, "Get", &(ACCESSIBLE, name)).await;
    value
        .and_then(|value| String::try_from(value).ok())
        .unwrap_or_default()
}

async fn children(bus: &Connection, of: &Thing) -> Vec<Thing> {
    call(bus, of, ACCESSIBLE, "GetChildren", &())
        .await
        .unwrap_or_default()
}

/// The bus the programs tell it on.
async fn connect() -> zbus::Result<Connection> {
    let session = Connection::session().await?;
    let answer = session
        .call_method(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.a11y.Bus"),
            "GetAddress",
            &(),
        )
        .await?;
    let address: String = answer.body().deserialize()?;
    zbus::connection::Builder::address(address.as_str())
        .method_timeout(ANSWERS)
        .build()
        .await
}

fn thing(name: &str, path: &str) -> Option<Thing> {
    Some((name.to_string(), OwnedObjectPath::try_from(path).ok()?))
}

/// What a program says of this window: by its process, or else (a program
/// in a sandbox speaks through another) by its title alone.
async fn frames(bus: &Connection, window: &Window) -> Vec<Thing> {
    let Some(registry) = thing("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root") else {
        return Vec::new();
    };
    let Some(itself) = thing("org.freedesktop.DBus", "/org/freedesktop/DBus") else {
        return Vec::new();
    };
    let programs = children(bus, &registry).await;
    let asked = programs.iter().map(|program| async {
        let process: Option<u32> = call(
            bus,
            &itself,
            "org.freedesktop.DBus",
            "GetConnectionUnixProcessID",
            &(program.0.as_str(),),
        )
        .await;
        let frames = children(bus, program).await;
        let named = frames.into_iter().map(|frame| async {
            let name = text(bus, &frame, "Name").await;
            (frame, name == window.title)
        });
        (process == Some(window.process), join_all(named).await)
    });
    let all = join_all(asked).await;
    chosen(all)
}

/// The frames of a window out of each program's: whether it is the window's
/// program, and its frames, each with whether it has the window's title.
fn chosen<T>(all: Vec<(bool, Vec<(T, bool)>)>) -> Vec<T> {
    let (own, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|(own, _)| *own);
    let of = |all: Vec<(bool, Vec<(T, bool)>)>| all.into_iter().flat_map(|(_, frames)| frames);
    let own: Vec<(T, bool)> = of(own).collect();
    if own.is_empty() {
        let named = of(others).filter(|(_, named)| *named);
        return named.map(|(frame, _)| frame).take(1).collect();
    }
    // (Of several windows of one program the one of that title.)
    let any = own.iter().any(|(_, named)| *named);
    let fits = own.into_iter().filter(|(_, named)| *named || !any);
    fits.map(|(frame, _)| frame).collect()
}

/// Something that is looked at: the menus on the way to it, and its place
/// among the others.
struct Seen {
    thing: Thing,
    way: Vec<String>,
    place: Vec<usize>,
    in_menu: bool,
}

/// The items of a window's menus, or its tabs, each with what it is there;
/// nothing where its program does not say a word.
async fn found(bus: &Connection, window: &Window, kind: u8) -> Option<Vec<(Thing, Pressed)>> {
    let begun = Instant::now();
    let start = frames(bus, window).await;
    if start.is_empty() {
        return None;
    }
    let start = start.into_iter().enumerate();
    let mut level: Vec<Seen> = start
        .map(|(at, thing)| Seen {
            thing,
            way: Vec::new(),
            place: vec![at],
            in_menu: false,
        })
        .collect();
    let (mut looked, mut all) = (0, Vec::new());
    while !level.is_empty() && looked < MOST && begun.elapsed() < ALL {
        level.truncate(MOST - looked);
        looked += level.len();
        let asked = level.into_iter().map(|seen| look(bus, seen, kind));
        level = Vec::new();
        for (next, one) in join_all(asked).await {
            level.extend(next);
            all.extend(one);
        }
    }
    all.sort_by(|(one, ..), (other, ..)| one.cmp(other));
    let all = all.into_iter().map(|(_, thing, one)| (thing, one));
    Some(all.collect())
}

/// One thing: what is in it, and what it is where that is looked for.
async fn look(
    bus: &Connection,
    seen: Seen,
    kind: u8,
) -> (Vec<Seen>, Option<(Vec<usize>, Thing, Pressed)>) {
    let role: u32 = call(bus, &seen.thing, ACCESSIBLE, "GetRole", &())
        .await
        .unwrap_or_default();
    let is_item = ITEMS.contains(&role);
    if CONTENT.contains(&role) || (kind == TAB && (role == MENU || is_item)) {
        return (Vec::new(), None);
    }
    let in_menu = seen.in_menu || role == MENU || is_item;
    let mut way = seen.way;
    if role == MENU || is_item || role == PAGE_TAB {
        let name = text(bus, &seen.thing, "Name").await;
        if !name.trim().is_empty() {
            way.push(name.trim().to_string());
        }
    }
    let wanted = match kind {
        TAB => role == PAGE_TAB,
        _ => is_item,
    };
    let within = match role {
        // (What a tab shows is under it: tabs in that are its own.)
        PAGE_TAB if kind == TAB => Vec::new(),
        _ => children(bus, &seen.thing).await,
    };
    if wanted && within.is_empty() {
        let one = pressable(bus, &seen.thing, way, kind).await;
        return (Vec::new(), one.map(|one| (seen.place, seen.thing, one)));
    }
    let way = match in_menu {
        true => way,
        false => Vec::new(),
    };
    let next = within.into_iter().enumerate().map(|(at, thing)| Seen {
        thing,
        way: way.clone(),
        place: seen.place.iter().copied().chain([at]).collect(),
        in_menu,
    });
    (next.collect(), None)
}

async fn pressable(bus: &Connection, of: &Thing, path: Vec<String>, kind: u8) -> Option<Pressed> {
    path.last()?;
    if kind == TAB {
        let keys = String::new();
        return Some(Pressed { kind, path, keys });
    }
    let states: Vec<u32> = call(bus, of, ACCESSIBLE, "GetState", &()).await?;
    if states.first()? & (1 << SENSITIVE) == 0 {
        return None;
    }
    let keys: Option<String> = call(bus, of, ACTION, "GetKeyBinding", &(0i32,)).await;
    let keys = keys_of(&keys.unwrap_or_default());
    Some(Pressed { kind, path, keys })
}

/// The keys of an item as they are read: of `s;<Alt>f:s;<Control><Shift>s`
/// (its letter, the way to it by letters, its own keys) the last.
fn keys_of(said: &str) -> String {
    let mut parts = said.split(';');
    let last = match (parts.next(), parts.next(), parts.next()) {
        (Some(_), Some(_), Some(keys)) => keys,
        // (Qt's programs say the keys alone.)
        (Some(keys), None, None) if keys.contains('+') => keys,
        _ => return String::new(),
    };
    let mut keys = Vec::new();
    let mut rest = last.trim();
    while let Some((name, after)) = rest.strip_prefix('<').and_then(|rest| rest.split_once('>')) {
        keys.push(match name {
            "Control" | "Primary" | "Ctrl" => "Ctrl".to_string(),
            other => other.to_string(),
        });
        rest = after;
    }
    if !rest.is_empty() {
        let mut letters = rest.chars();
        keys.push(match (letters.next(), letters.next()) {
            (Some(one), None) => one.to_uppercase().collect(),
            _ => rest.to_string(),
        });
    }
    keys.join("+")
}

/// Whether the session wants programs to tell what they have.
async fn is_wanted(session: &Connection) -> Option<bool> {
    let status = thing("org.a11y.Bus", "/org/a11y/bus")?;
    let asked = &("org.a11y.Status", "IsEnabled");
    let value: OwnedVariant = call(session, &status, PROPERTIES, "Get", asked).await?;
    bool::try_from(value).ok()
}

fn all_of(window: &Window, kind: u8) -> Vec<Pressed> {
    zbus::block_on(async {
        let bus = connect()
            .await
            .map_err(|error| log::debug!("what programs tell cannot be asked: {error}"))
            .ok()?;
        let all = found(&bus, window, kind).await;
        if all.is_none() {
            let session = Connection::session().await.ok()?;
            if is_wanted(&session).await == Some(false) {
                return Some(vec![Pressed {
                    kind: Pressed::ALLOW,
                    path: vec!["Let programs say what they have".to_string()],
                    keys: String::new(),
                }]);
            }
        }
        Some(all?.into_iter().map(|(_, one)| one).collect())
    })
    .unwrap_or_default()
}

pub fn menu(window: &Window) -> Vec<Pressed> {
    all_of(window, ITEM)
}

pub fn tabs(window: &Window) -> Vec<Pressed> {
    all_of(window, TAB)
}

/// Press it, looked for again: it may have gone since.
pub fn press(window: &Window, what: &Pressed) -> Result<(), String> {
    zbus::block_on(async {
        if what.kind == Pressed::ALLOW {
            let session = Connection::session().await?;
            let on = zbus::Variant::from(true);
            session
                .call_method(
                    Some("org.a11y.Bus"),
                    "/org/a11y/bus",
                    Some(PROPERTIES),
                    "Set",
                    &("org.a11y.Status", "IsEnabled", on),
                )
                .await?;
            return Ok(true);
        }
        let bus = connect().await?;
        let all = found(&bus, window, what.kind).await;
        let Some((thing, _)) = all
            .into_iter()
            .flatten()
            .find(|(_, one)| one.path == what.path)
        else {
            return Ok(false);
        };
        if what.kind == TAB && select(&bus, &thing).await == Some(true) {
            return Ok(true);
        }
        let done: Option<bool> = call(&bus, &thing, ACTION, "DoAction", &(0i32,)).await;
        Ok(done == Some(true))
    })
    .map_err(|error: zbus::Error| format!("The window does not answer: {error}"))
    .and_then(|done| match done {
        true => Ok(()),
        false => Err("It is not there any more, or cannot be pressed".to_string()),
    })
}

/// Whether what is typed into a window goes into a password's field, as far
/// as its program says so: a terminal does not, for one. What does not
/// answer soon counts as no.
pub fn in_password(window: &Window) -> bool {
    let (tell, told) = std::sync::mpsc::channel();
    let window = window.clone();
    std::thread::spawn(move || {
        let _ = tell.send(zbus::block_on(password_has_keys(&window)));
    });
    told.recv_timeout(FIELD) == Ok(true)
}

async fn password_has_keys(window: &Window) -> bool {
    let Ok(bus) = connect().await else {
        return false;
    };
    let begun = Instant::now();
    let mut level = frames(&bus, window).await;
    while !level.is_empty() && begun.elapsed() < FIELD {
        let asked = level.iter().map(|thing| async {
            let role: u32 = call(&bus, thing, ACCESSIBLE, "GetRole", &())
                .await
                .unwrap_or_default();
            if role == PASSWORD {
                let states: Option<Vec<u32>> = call(&bus, thing, ACCESSIBLE, "GetState", &()).await;
                let first = states.and_then(|all| all.first().copied());
                return (first.unwrap_or_default() & (1 << FOCUSED) != 0, Vec::new());
            }
            (false, children(&bus, thing).await)
        });
        let all = join_all(asked).await;
        if all.iter().any(|(is, _)| *is) {
            return true;
        }
        level = all.into_iter().flat_map(|(_, within)| within).collect();
    }
    false
}

/// A tab is chosen among the others of its row.
async fn select(bus: &Connection, tab: &Thing) -> Option<bool> {
    let value: OwnedVariant = call(bus, tab, PROPERTIES, "Get", &(ACCESSIBLE, "Parent")).await?;
    let row = Thing::try_from(value).ok()?;
    let at: i32 = call(bus, tab, ACCESSIBLE, "GetIndexInParent", &()).await?;
    call(bus, &row, SELECTION, "SelectChild", &(at,)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_of_an_item_are_read() {
        for (said, keys) in [
            ("s;<Alt>f:s;<Control><Shift>s", "Ctrl+Shift+S"),
            ("q;<Alt>f:q;<Primary>q", "Ctrl+Q"),
            ("a;<Alt>h:a;", ""),
            (";;F1", "F1"),
            ("Ctrl+S", "Ctrl+S"),
            ("s", ""),
            ("", ""),
        ] {
            assert_eq!(keys_of(said), keys, "{said}");
        }
    }

    #[test]
    fn a_window_is_found_by_its_process_and_its_title() {
        let all = |all: &[(bool, &[(u8, bool)])]| {
            chosen(all.iter().map(|(own, all)| (*own, all.to_vec())).collect())
        };
        // Of two windows of its program, the one of that title.
        let other = (false, &[(9, true)][..]);
        assert_eq!(all(&[other, (true, &[(1, false), (2, true)])]), [2]);
        // Its title changed meanwhile.
        assert_eq!(all(&[other, (true, &[(1, false)])]), [1]);
        // A program in a sandbox is known by another process.
        assert_eq!(all(&[(false, &[(1, false)]), other]), [9]);
        assert!(all(&[(false, &[(1, false)])]).is_empty());
    }
}
