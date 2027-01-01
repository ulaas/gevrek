//! A machine is added by a code that was read off the other one's screen.
//!
//! The code is short, so it is never sent, not even encrypted: whoever
//! stands in between would have it. Each side shows that it knows the code
//! by a number worked out from it, from the certificate as that side sees
//! it, and from letters nobody had before. In between there is another
//! certificate, so what comes from one side is of no use at the other. The
//! number takes long to work out: trying every code takes far longer than
//! one is of use for.

use crate::security::fingerprint_bytes;
use anyhow::{anyhow, bail, Result};
use gevrek_system::remote_pairing::{self, plain};
use ring::{hmac, pbkdf2};
use std::num::NonZeroU32;

const ROUNDS: NonZeroU32 = NonZeroU32::new(200_000).expect("more than none");
const COMES: &[u8] = b"gevrek pairing: the machine that comes";
const IS_THERE: &[u8] = b"gevrek pairing: the machine that is there";

/// What both sides work out from a code.
pub struct Shared(hmac::Key);

impl Shared {
    fn of(code: &str, fingerprint: &str, once: &[u8]) -> Result<Self> {
        let mut salt = once.to_vec();
        salt.extend(fingerprint_bytes(fingerprint).ok_or_else(|| anyhow!("no fingerprint"))?);
        let mut key = [0; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ROUNDS,
            &salt,
            plain(code).as_bytes(),
            &mut key,
        );
        Ok(Self(hmac::Key::new(hmac::HMAC_SHA256, &key)))
    }

    fn shows(&self, who: &[u8]) -> String {
        hex(hmac::sign(&self.0, who).as_ref())
    }

    fn is_shown(&self, who: &[u8], shown: &str) -> bool {
        unhex(shown).is_some_and(|shown| hmac::verify(&self.0, who, &shown).is_ok())
    }

    /// Whether the other machine knows the code too, by what it says.
    pub fn is_there(&self, shown: &str) -> bool {
        self.is_shown(IS_THERE, shown)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    let byte = |pair: &[u8; 2]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
    rest.is_empty()
        .then(|| pairs.iter().map(byte).collect())
        .flatten()
}

/// What the machine that comes signs in with, where a password would stand,
/// and what the answer is checked by.
pub fn come(code: &str, fingerprint: &str) -> Result<(String, Shared)> {
    if plain(code).len() < 8 {
        bail!("A pairing code has eight letters and digits");
    }
    let mut once = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut once)
        .map_err(|_| anyhow!("the system has no random numbers"))?;
    let shared = Shared::of(code, fingerprint, &once)?;
    Ok((format!("{}:{}", hex(&once), shared.shows(COMES)), shared))
}

/// Somebody signs in by a code. What it is answered with, where the code is
/// the one on the screen here.
pub fn of_code(given: &[u8], fingerprint: &str) -> Option<String> {
    let (code, _) = remote_pairing::current()?;
    let answer = answer(given, &code, fingerprint);
    if answer.is_none() {
        if let Err(error) = remote_pairing::was_wrong() {
            log::warn!("a wrong pairing code is not noted: {error}");
        }
    }
    answer
}

/// The same with a code that is given.
pub fn answer(given: &[u8], code: &str, fingerprint: &str) -> Option<String> {
    let (once, shown) = std::str::from_utf8(given).ok()?.split_once(':')?;
    let once = unhex(once).filter(|once| once.len() == 16)?;
    let shared = Shared::of(code, fingerprint, &once).ok()?;
    shared
        .is_shown(COMES, shown)
        .then(|| shared.shows(IS_THERE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::fingerprint;

    #[test]
    fn who_knows_the_code_is_known_and_nobody_in_between() {
        let (own, between) = (fingerprint(b"own"), fingerprint(b"between"));
        let (said, shared) = come("k7qf 2mxd", &own).unwrap();
        let answered = answer(said.as_bytes(), "K7QF-2MXD", &own).expect("let in");
        assert!(shared.is_there(&answered));
        // (What was said cannot be given back as an answer.)
        assert!(!shared.is_there(said.split_once(':').unwrap().1));
        assert!(!shared.is_there("") && !shared.is_there("zz"));
        assert!(answer(said.as_bytes(), "K7QF-2MXE", &own).is_none());
        // Somebody in between shows a certificate of their own.
        let (said, _) = come("K7QF-2MXD", &between).unwrap();
        assert!(answer(said.as_bytes(), "K7QF-2MXD", &own).is_none());
        assert!(answer(b"nonsense", "K7QF-2MXD", &own).is_none());
        assert!(come("123", &own).is_err());
    }
}
