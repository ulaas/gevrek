//! Who is let in, and how the line is made safe.
//!
//! By itself VNC's password check is weak: eight letters count, and all
//! that follows can be read on the way. So a viewer is asked for VeNCrypt
//! with a certificate (TigerVNC, Remmina, bVNC and others have it): the
//! line is encrypted first, and the whole password goes through it. The
//! old check is offered only where the configuration allows it.
//!
//! An address that guesses wrong is made to wait, longer each time.

use crate::line::{encrypt, Reader, Writer};
use crate::screen::locked;
use anyhow::{bail, Context, Result};
use des::cipher::{Array, BlockCipherEncrypt, KeyInit};
use gevrek_model::remote::{RemoteReach, CODE_IS_WRONG, PAIR_NAME};
use gevrek_system::remote_clients::{counted, Client};
use gevrek_system::remote_secret;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::ServerConfig;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const VNC: u8 = 2;
const VENCRYPT: u8 = 19;
const X509_VNC: u32 = 261;
const X509_PLAIN: u32 = 262;

/// The certificate this machine shows, and its SHA-256.
pub struct Identity {
    pub config: Arc<ServerConfig>,
    pub fingerprint: String,
}

const CERTIFICATE: &str = "certificate";
const KEY: &str = "certificate-key";

impl Identity {
    /// The one that is kept, or a new one: a viewer remembers it, so it
    /// stays the same.
    pub fn load() -> Result<Self> {
        if let (Some(certificate), Some(key)) =
            (remote_secret::kept(CERTIFICATE), remote_secret::kept(KEY))
        {
            match Self::of(certificate, key) {
                Ok(identity) => return Ok(identity),
                Err(error) => log::warn!("the certificate is made anew: {error:#}"),
            }
        }
        let (certificate, key) = Self::make()?;
        remote_secret::keep(KEY, &key).context("the certificate's key cannot be kept")?;
        remote_secret::keep(CERTIFICATE, &certificate).context("the certificate cannot be kept")?;
        Self::of(certificate, key)
    }

    pub fn make() -> Result<(Vec<u8>, Vec<u8>)> {
        let mut parameters = rcgen::CertificateParams::new(vec!["gevrek".to_string()])?;
        parameters
            .distinguished_name
            .push(rcgen::DnType::CommonName, "gevrek remote desktop");
        let key = rcgen::KeyPair::generate()?;
        let certificate = parameters.self_signed(&key)?;
        Ok((certificate.der().to_vec(), key.serialize_der()))
    }

    pub fn of(certificate: Vec<u8>, key: Vec<u8>) -> Result<Self> {
        let fingerprint = fingerprint(&certificate);
        // (Deprecated for having no exchange of keys that a quantum computer
        // could not undo. The viewers have none either, and the other
        // provider needs CMake and NASM to be built.)
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(certificate)],
                PrivatePkcs8KeyDer::from(key).into(),
            )?;
        Ok(Self {
            config: Arc::new(config),
            fingerprint,
        })
    }
}

/// Whether an address may connect at all. `own` is the address of this
/// machine it connected to.
pub fn may_knock(reach: RemoteReach, peer: IpAddr, own: IpAddr) -> bool {
    let (peer, own) = (peer.to_canonical(), own.to_canonical());
    match reach {
        RemoteReach::Anywhere => true,
        RemoteReach::ThisMachine => peer.is_loopback(),
        RemoteReach::LocalNetwork => match peer {
            IpAddr::V4(v4) => {
                v4.is_loopback() || v4.is_private() || v4.is_link_local() || is_shared(v4)
            }
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unique_local()
                    || v6.is_unicast_link_local()
                    // (Machines of one network have public addresses that
                    // begin the same.)
                    || matches!(own, IpAddr::V6(own) if own.octets()[..8] == v6.octets()[..8])
            }
        },
    }
}

/// 100.64.0.0/10: what VPNs such as Tailscale give out.
fn is_shared(address: Ipv4Addr) -> bool {
    let [a, b, ..] = address.octets();
    a == 100 && (64..128).contains(&b)
}

/// Addresses that guessed wrong, and until when they wait.
#[derive(Default)]
pub struct Guard {
    wrong: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

/// So many wrong passwords are a person's own mistakes.
const FREE: u32 = 5;
const FORGET: Duration = Duration::from_secs(3600);

impl Guard {
    /// How long the address has to wait still.
    pub fn waits(&self, address: IpAddr) -> Option<Duration> {
        let mut wrong = locked(&self.wrong);
        wrong.retain(|_, (_, until)| until.elapsed() < FORGET);
        let (count, until) = wrong.get(&counted(address))?;
        (*count >= FREE)
            .then(|| until.checked_duration_since(Instant::now()))
            .flatten()
    }

    pub fn was_wrong(&self, address: IpAddr) {
        let mut wrong = locked(&self.wrong);
        let entry = wrong.entry(counted(address)).or_insert((0, Instant::now()));
        entry.0 += 1;
        // 10 seconds after the fifth, doubled each time, an hour at most.
        let wait = 10u64 << entry.0.saturating_sub(FREE).min(9);
        entry.1 = Instant::now() + Duration::from_secs(wait.min(3600));
    }

    pub fn was_right(&self, address: IpAddr) {
        locked(&self.wrong).remove(&counted(address));
    }
}

/// Compare without telling by the time it takes how much was right.
fn same(one: &[u8], other: &[u8]) -> bool {
    // (Both as digests: their length tells nothing either.)
    let digest = |bytes| ring::digest::digest(&ring::digest::SHA256, bytes);
    digest(one)
        .as_ref()
        .iter()
        .zip(digest(other).as_ref())
        .fold(0, |differs, (a, b)| differs | (a ^ b))
        == 0
}

/// What the old check answers to a challenge: DES with the password's
/// first eight letters, the bits of each turned round.
pub fn vnc_answer(password: &[u8], challenge: &[u8; 16]) -> [u8; 16] {
    let mut key = [0u8; 8];
    for (key, letter) in key.iter_mut().zip(password) {
        *key = letter.reverse_bits();
    }
    let cipher = des::Des::new(&Array(key));
    let mut answer = *challenge;
    for half in answer.as_chunks_mut::<8>().0 {
        let mut block = Array([0u8; 8]);
        block.copy_from_slice(half);
        cipher.encrypt_block(&mut block);
        half.copy_from_slice(&block);
    }
    answer
}

type WhoseKey<'a> = dyn Fn(&[u8]) -> Option<Result<Client, String>> + 'a;
type MayCome<'a> = dyn Fn(&str, Option<&Client>) -> Result<(), String> + 'a;

pub struct Rules<'a> {
    pub identity: &'a Identity,
    pub allow_unencrypted: bool,
    pub password: &'a str,
    /// Whose key this is, given where the password would be: a client's.
    /// `None`: it is no key. `Err`: it lets nobody in, and why.
    pub client: &'a WhoseKey<'a>,
    /// What one that comes by a pairing code is answered, where it is right.
    pub pair: &'a dyn Fn(&[u8]) -> Option<String>,
    /// Asked once the password or the key was right, with the name it signed
    /// in by. `Err`: it is not let in all the same, and is told why.
    pub admit: &'a MayCome<'a>,
}

/// Who came in, and how.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Came {
    pub encrypted: bool,
    /// The name it signed in by. Only an encrypted sign-in has one, so what
    /// is asked for by a name is never sent in the open.
    pub name: String,
    /// The machine that was added and is this one.
    pub client: Option<Client>,
    /// It came by a pairing code, and is to be told this.
    pub paired: Option<String>,
}

/// What a certificate is known by.
pub fn fingerprint(certificate: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, certificate)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// The digest in a fingerprint.
pub fn fingerprint_bytes(fingerprint: &str) -> Option<Vec<u8>> {
    let byte = |part: &str| u8::from_str_radix(part, 16).ok();
    fingerprint.trim().split(':').map(byte).collect()
}

/// Say hello and check the password.
/// `Err`: it is not let in; [`WrongPassword`] where that is why.
pub fn let_in(reader: &mut Reader, writer: &mut Writer, rules: &Rules) -> Result<Came> {
    writer.send(b"RFB 003.008\n")?;
    let version = reader.bytes::<12>()?;
    if &version[..8] != b"RFB 003." {
        bail!("it is no VNC viewer");
    }
    let minor: u32 = std::str::from_utf8(&version[8..11])?.parse()?;
    // (3.5 was never one; it is taken for 3.3, as the protocol says.)
    if minor < 7 {
        if !rules.allow_unencrypted {
            let why = b"This desktop asks for an encrypted connection";
            writer.send(&[&[0, 0, 0, 0], &(why.len() as u32).to_be_bytes()[..], why].concat())?;
            bail!("the viewer is too old to encrypt");
        }
        writer.send(&u32::from(VNC).to_be_bytes())?;
        return check_vnc(reader, writer, rules, false).map(|()| Came::default());
    }
    let kinds: &[u8] = if rules.allow_unencrypted {
        &[VENCRYPT, VNC]
    } else {
        &[VENCRYPT]
    };
    writer.send(&[&[kinds.len() as u8], kinds].concat())?;
    let chosen = reader
        .u8()
        .context("the viewer has no way to sign in that is allowed here (it cannot encrypt)")?;
    match chosen {
        VNC if rules.allow_unencrypted => {
            check_vnc(reader, writer, rules, minor >= 8).map(|()| Came::default())
        }
        VENCRYPT => {
            writer.send(&[0, 2])?;
            if reader.bytes::<2>()? != [0, 2] {
                writer.send(&[1])?;
                bail!("the viewer has another VeNCrypt");
            }
            writer.send(&[0])?;
            let mut kinds = vec![X509_PLAIN];
            if rules.allow_unencrypted {
                kinds.push(X509_VNC);
            }
            let mut message = vec![kinds.len() as u8];
            message.extend(kinds.iter().flat_map(|kind| kind.to_be_bytes()));
            writer.send(&message)?;
            let kind = reader.u32()?;
            if !kinds.contains(&kind) {
                writer.send(&[0])?;
                bail!("the viewer chose what was not offered");
            }
            writer.send(&[1])?;
            encrypt(reader, writer, Arc::clone(&rules.identity.config))
                .context("the line could not be encrypted")?;
            if kind == X509_VNC {
                return check_vnc(reader, writer, rules, minor >= 8).map(|()| Came {
                    encrypted: true,
                    ..Came::default()
                });
            }
            let (name, password) = (reader.u32()? as usize, reader.u32()? as usize);
            // (One person's desktop: whatever name is given is theirs. Some
            // names ask for something else than the displays.)
            let name = String::from_utf8_lossy(&reader.block(name, 1024)?).into_owned();
            let password = reader.block(password, 1024)?;
            let paired = (name == PAIR_NAME).then(|| (rules.pair)(&password));
            let given = match (rules.client)(&password) {
                _ if paired.is_some() => match &paired {
                    Some(Some(_)) => Given::Code,
                    _ => Given::NoCode,
                },
                Some(Ok(client)) => Given::Key(client),
                Some(Err(why)) => Given::NoKey(why),
                None if same(&password, rules.password.as_bytes()) => Given::Password,
                None => Given::Wrong,
            };
            let client = answer(writer, rules, given, &name, minor >= 8)?;
            Ok(Came {
                encrypted: true,
                name,
                client,
                paired: paired.flatten(),
            })
        }
        _ => bail!("the viewer chose what was not offered"),
    }
}

#[derive(Debug)]
pub struct WrongPassword;

impl std::fmt::Display for WrongPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the password is wrong")
    }
}
impl std::error::Error for WrongPassword {}

fn check_vnc(
    reader: &mut Reader,
    writer: &mut Writer,
    rules: &Rules,
    says_why: bool,
) -> Result<()> {
    let mut challenge = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut challenge)
        .map_err(|_| anyhow::anyhow!("the system has no random numbers"))?;
    writer.send(&challenge)?;
    let given = reader.bytes::<16>()?;
    let given = if same(&given, &vnc_answer(rules.password.as_bytes(), &challenge)) {
        Given::Password
    } else {
        Given::Wrong
    };
    answer(writer, rules, given, "", says_why).map(|_| ())
}

/// What somebody signed in by.
enum Given {
    Password,
    Key(Client),
    /// A key that is of no use (any more), and why.
    NoKey(String),
    /// The pairing code, or what is none.
    Code,
    NoCode,
    Wrong,
}

/// Tell somebody at the door why nobody is spoken to now, in the place where
/// the ways to sign in would be named.
pub fn turn_away(reader: &mut Reader, writer: &mut Writer, why: &str) -> Result<()> {
    reader.patience(Some(Duration::from_secs(5)))?;
    writer.send(b"RFB 003.008\n")?;
    reader.bytes::<12>()?;
    writer.send(&[&[0], &(why.len() as u32).to_be_bytes()[..], why.as_bytes()].concat())?;
    // (Until the other side has it and goes.)
    let _ = reader.skip(1 << 10);
    Ok(())
}

fn answer(
    writer: &mut Writer,
    rules: &Rules,
    given: Given,
    name: &str,
    says_why: bool,
) -> Result<Option<Client>> {
    let mut refuse = |why: &str| {
        let mut message = vec![0, 0, 0, 1];
        if says_why {
            message.extend((why.len() as u32).to_be_bytes());
            message.extend(why.as_bytes());
        }
        writer.send(&message)
    };
    let client = match given {
        Given::Password | Given::Code => None,
        Given::Key(client) => Some(client),
        // (A moment, so that guessing is slow on one connection too. A key
        // is too long to be guessed: nobody has to wait for longer for one
        // that was right once.)
        Given::NoKey(why) => {
            std::thread::sleep(Duration::from_secs(1));
            refuse(&why)?;
            bail!("it is not let in: {why}");
        }
        Given::Wrong | Given::NoCode => {
            std::thread::sleep(Duration::from_secs(1));
            refuse(if matches!(given, Given::NoCode) {
                CODE_IS_WRONG
            } else {
                "The password is wrong"
            })?;
            return Err(WrongPassword.into());
        }
    };
    if let Err(why) = (rules.admit)(name, client.as_ref()) {
        refuse(&why)?;
        bail!("it is not let in: {why}");
    }
    writer.send(&[0; 4])?;
    Ok(client)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_network_is_local() {
        let own4: IpAddr = "192.168.1.5".parse().unwrap();
        let own6: IpAddr = "2001:db8:1:2::5".parse().unwrap();
        let near =
            |peer: &str, own| may_knock(RemoteReach::LocalNetwork, peer.parse().unwrap(), own);
        for peer in [
            "127.0.0.1",
            "192.168.1.9",
            "10.4.0.1",
            "172.16.9.9",
            "100.101.1.1",
            "::1",
        ] {
            assert!(near(peer, own4), "{peer}");
        }
        assert!(near("::ffff:192.168.1.9", own4));
        for peer in ["8.8.8.8", "100.12.0.1", "172.32.0.1", "::ffff:8.8.8.8"] {
            assert!(!near(peer, own4), "{peer}");
        }
        assert!(near("2001:db8:1:2:ffff::9", own6) && near("fe80::1", own6));
        assert!(!near("2001:db8:1:3::9", own6));
        let here = |peer: &str| may_knock(RemoteReach::ThisMachine, peer.parse().unwrap(), own4);
        assert!(here("127.0.0.1") && !here("192.168.1.9"));
        assert!(may_knock(
            RemoteReach::Anywhere,
            "8.8.8.8".parse().unwrap(),
            own4
        ));
    }

    #[test]
    fn who_guesses_is_made_to_wait_and_nobody_else() {
        let guard = Guard::default();
        let (bad, good) = ("10.0.0.1".parse().unwrap(), "10.0.0.2".parse().unwrap());
        for _ in 0..FREE - 1 {
            guard.was_wrong(bad);
            assert!(guard.waits(bad).is_none());
        }
        guard.was_wrong(bad);
        let first = guard.waits(bad).expect("it waits");
        guard.was_wrong(bad);
        assert!(guard.waits(bad).unwrap() > first);
        assert!(guard.waits(good).is_none());
        guard.was_right(bad);
        assert!(guard.waits(bad).is_none());
        // An IPv6 network is one machine.
        for host in 1..=FREE {
            guard.was_wrong(format!("2001:db8::{host}").parse().unwrap());
        }
        assert!(guard.waits("2001:db8::99".parse().unwrap()).is_some());
    }

    #[test]
    fn the_old_check_answers_as_every_viewer_does() {
        // (Worked out with OpenSSL: des-ecb, the key's bits turned round.)
        let mut challenge = [0; 16];
        challenge[8..].copy_from_slice(&[0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77]);
        assert_eq!(
            vnc_answer(b"password", &challenge),
            [
                0xff, 0x97, 0x50, 0x2e, 0x94, 0x22, 0xf0, 0x89, 0xb7, 0xb9, 0xc8, 0x77, 0x77, 0x66,
                0x1a, 0x7a
            ]
        );
        let answer = vnc_answer(b"password", &[0; 16]);
        assert_eq!(answer, vnc_answer(b"password-and-more", &[0; 16]));
        assert_ne!(answer, vnc_answer(b"passwore", &[0; 16]));
    }
}
