//! The machines that were added (`gevrek_system::remote_clients`): the keys
//! they are given and sign in by.

use anyhow::{Context, Result};
use gevrek_model::remote::{CLIENT_IS_GONE, CLIENT_IS_OFF, CLIENT_KEY};
use gevrek_system::remote_clients::{self as book, Client};
use gevrek_system::remote_secret;
use std::net::IpAddr;

/// How exactly it is written down when one was last here, in seconds.
const EXACT: u64 = 60;

fn digest(key: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, key.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The client whose key this is. `None`: it is no key, but a password.
/// `Err`: it is one, and does not let in; why, as a sentence.
pub fn of_key(given: &[u8]) -> Option<Result<Client, String>> {
    let given = std::str::from_utf8(given).ok()?.strip_prefix(CLIENT_KEY)?;
    let id = given.split(':').next()?;
    // (The digests are compared, whose time says nothing of the key.)
    let own = digest(given);
    let known = book::read().clients.into_iter();
    Some(
        match known.into_iter().find(|one| one.id == id && one.key == own) {
            None => Err(CLIENT_IS_GONE.to_string()),
            Some(client) if client.off => Err(CLIENT_IS_OFF.to_string()),
            Some(client) => Ok(client),
        },
    )
}

/// Give a machine that knows the password a key of its own. `before`: the one
/// it had, which is this one's no longer.
pub fn add(name: &str, before: Option<&str>, address: IpAddr) -> Result<String> {
    let made = || remote_secret::made_up().context("no key can be made up");
    let id = made()?[..8].to_string();
    let key = format!("{id}:{}{}", made()?, made()?);
    let before = before
        .and_then(|before| before.strip_prefix(CLIENT_KEY))
        .map(digest);
    let client = Client {
        id,
        key: digest(&key),
        added: book::now(),
        seen: book::now(),
        address: address.to_string(),
        ..Client::default()
    };
    book::change(|book| {
        // (Added again it keeps its place, and the name it was given here.)
        let old = before.and_then(|key| book.clients.iter().position(|one| one.key == key));
        match old {
            Some(at) => {
                let name = std::mem::take(&mut book.clients[at].name);
                book.clients[at] = Client { name, ..client };
            }
            None => {
                let name = book.free_name(name, None);
                book.clients.push(Client { name, ..client });
            }
        }
    })
    .context("the key cannot be kept")?;
    Ok(format!("{CLIENT_KEY}{key}"))
}

/// It came: note when and where from.
pub fn came(id: &str, address: IpAddr) {
    let (now, address) = (book::now(), address.to_string());
    let known = book::read()
        .client(id)
        .is_none_or(|one| one.address == address && now.saturating_sub(one.seen) < EXACT);
    if known {
        return;
    }
    let noted = book::change(|book| {
        if let Some(client) = book.client(id) {
            (client.seen, client.address) = (now, address);
        }
    });
    if let Err(error) = noted {
        log::warn!("it is not noted when a client came: {error}");
    }
}

pub fn remove(id: &str) -> Result<()> {
    book::change(|book| book.clients.retain(|one| one.id != id))
        .context("it cannot be taken off the list")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_lets_in_until_it_is_switched_off_or_removed() {
        let from = "10.0.0.7".parse().unwrap();
        assert!(of_key(b"a password").is_none());
        assert_eq!(
            of_key(format!("{CLIENT_KEY}none:at-all").as_bytes()),
            Some(Err(CLIENT_IS_GONE.to_string()))
        );
        let key = add("clients-test", None, from).unwrap();
        let client = of_key(key.as_bytes()).unwrap().unwrap();
        assert_eq!(client.name, "clients-test");
        assert!(!client.key.is_empty() && !key.contains(&client.key));
        assert!(of_key(&key.as_bytes()[..key.len() - 1]).unwrap().is_err());

        let off = |off| book::change(|book| book.client(&client.id).unwrap().off = off).unwrap();
        off(true);
        assert_eq!(of_key(key.as_bytes()), Some(Err(CLIENT_IS_OFF.to_string())));
        off(false);

        // Added again: another key, the same entry with the name it has here.
        book::change(|book| book.client(&client.id).unwrap().name = "renamed-test".into()).unwrap();
        let again = add("clients-test", Some(&key), from).unwrap();
        assert!(of_key(key.as_bytes()).unwrap().is_err());
        let client = of_key(again.as_bytes()).unwrap().unwrap();
        assert_eq!(client.name, "renamed-test");
        remove(&client.id).unwrap();
        assert!(of_key(again.as_bytes()).unwrap().is_err());
    }
}
