//! Who may come to this machine's remote desktop besides by its password:
//! the machines that were added, each with a key of its own, so that one can
//! be refused without another password for all; and the addresses that are
//! not let in whatever they know.
//!
//! `gevrek-remote` gives the keys out and looks here at each sign-in; the
//! studio renames, refuses and removes. Both may do so at once: what is
//! changed is read, changed and written while a lock is held.

use crate::remote_secret;
use serde::{Deserialize, Serialize};
use std::io;
use std::net::IpAddr;
use std::time::SystemTime;

const KEPT: &str = "clients";
/// The longest name one has, in letters.
pub const LONGEST: usize = 40;

/// A machine that was added.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Client {
    pub id: String,
    /// What it is called here: what it called itself, until it is renamed.
    pub name: String,
    /// The digest of its key. (The key itself only that machine has.)
    pub key: String,
    /// When it was added and when it last came, in seconds since 1970, and
    /// where from.
    pub added: u64,
    pub seen: u64,
    pub address: String,
    /// It is not let in, until it is switched on again.
    pub off: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub clients: Vec<Client>,
    /// Addresses that are not let in.
    pub blocked: Vec<String>,
    /// Connections that are to end now, by the numbers they are told of with
    /// (`RemoteViewer::number`). Whoever ends them takes them out.
    pub dismissed: Vec<u64>,
}

impl Book {
    pub fn client(&mut self, id: &str) -> Option<&mut Client> {
        self.clients.iter_mut().find(|client| client.id == id)
    }

    /// `name` as it can be used: on one line, not too long, and with a number
    /// behind it where another client has it. (`own`: the one it is for.)
    pub fn free_name(&self, name: &str, own: Option<&str>) -> String {
        let mut name: String = name
            .chars()
            .filter(|letter| !letter.is_control())
            .take(LONGEST)
            .collect::<String>()
            .trim()
            .to_string();
        if name.is_empty() {
            name = "A machine".to_string();
        }
        let taken = |name: &str| {
            self.clients
                .iter()
                .any(|one| Some(one.id.as_str()) != own && one.name.eq_ignore_ascii_case(name))
        };
        if !taken(&name) {
            return name;
        }
        (2..)
            .map(|number| format!("{name} ({number})"))
            .find(|name| !taken(name))
            .unwrap_or(name)
    }

    pub fn blocks(&self, address: IpAddr) -> bool {
        self.blocked
            .iter()
            .filter_map(|blocked| blocked.parse().ok())
            .any(|blocked| counted(blocked) == counted(address))
    }
}

/// The address that stands for a machine: it has a whole network of IPv6
/// addresses to itself.
pub fn counted(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => {
            let mut octets = v6.octets();
            octets[8..].fill(0);
            IpAddr::from(octets)
        }
        v4 => v4,
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The book as it is. (One that cannot be read is an empty one: nobody comes
/// in by it.)
pub fn read() -> Book {
    remote_secret::kept(KEPT)
        .and_then(|kept| serde_json::from_slice(&kept).ok())
        .unwrap_or_default()
}

/// When it was last changed. (Cheap: to be asked again and again.)
pub fn changed_at() -> Option<SystemTime> {
    remote_secret::kept_at(KEPT)
}

/// Change the book; nobody else changes it meanwhile.
pub fn change<T>(how: impl FnOnce(&mut Book) -> T) -> io::Result<T> {
    let _held = remote_secret::hold(KEPT)?;
    let before = read();
    let mut book = before.clone();
    let made = how(&mut book);
    if book != before {
        remote_secret::keep(KEPT, &serde_json::to_vec(&book)?)?;
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_line_and_no_others() {
        let client = |id: &str, name: &str| Client {
            id: id.to_string(),
            name: name.to_string(),
            ..Default::default()
        };
        let book = Book {
            clients: vec![client("a", "laptop"), client("b", "laptop (2)")],
            ..Default::default()
        };
        assert_eq!(book.free_name(" desk\n", None), "desk");
        assert_eq!(book.free_name("Laptop", None), "Laptop (3)");
        assert_eq!(book.free_name("laptop", Some("a")), "laptop");
        assert_eq!(book.free_name("\u{7}", None), "A machine");
        assert_eq!(
            book.free_name(&"x".repeat(200), None).chars().count(),
            LONGEST
        );
    }

    #[test]
    fn a_machine_is_blocked_by_any_of_its_addresses() {
        let book = Book {
            blocked: vec!["10.0.0.9".into(), "2001:db8::1".into(), "nonsense".into()],
            ..Default::default()
        };
        let blocks = |address: &str| book.blocks(address.parse().unwrap());
        assert!(blocks("10.0.0.9") && blocks("::ffff:10.0.0.9") && blocks("2001:db8::77"));
        assert!(!blocks("10.0.0.8") && !blocks("2001:db8:1::1"));
    }

    #[test]
    fn two_that_change_it_at_once_lose_nothing() {
        let added: Vec<String> = (0..8)
            .map(|n| format!("test-{n}-{}", std::process::id()))
            .collect();
        std::thread::scope(|scope| {
            for id in &added {
                scope.spawn(move || {
                    change(|book| {
                        book.clients.push(Client {
                            id: id.clone(),
                            ..Default::default()
                        })
                    })
                    .unwrap();
                });
            }
        });
        let there = read();
        assert!(added
            .iter()
            .all(|id| there.clients.iter().any(|one| one.id == *id)));
        assert!(changed_at().is_some());
        change(|book| book.clients.retain(|one| !added.contains(&one.id))).unwrap();
    }
}
