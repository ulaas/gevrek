//! The way to another machine: encrypted, to the machine it is known to be
//! and no other, and signed in.

use crate::machines::Machine;
use anyhow::{bail, ensure, Context, Result};
use gevrek_model::remote::DESKTOP_IS_SHOWN;
use gevrek_remote::line::{encrypt_as_viewer, halves, Reader, Writer};
use gevrek_remote::security::fingerprint;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REACHED: Duration = Duration::from_secs(5);
/// Longer without a word, and the line is taken to be gone.
pub const PATIENCE: Duration = Duration::from_secs(20);

/// Notes the certificate. That the other side has its key is checked here;
/// whether it is the right one is looked at before anything is said.
#[derive(Debug)]
struct Notes {
    provider: Arc<CryptoProvider>,
    seen: Mutex<Option<String>>,
}

impl ServerCertVerifier for Notes {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *gevrek_remote::screen::locked(&self.seen) = Some(fingerprint(certificate));
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let known = &self.provider.signature_verification_algorithms;
        verify_tls12_signature(message, certificate, signed, known)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let known = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signed, known)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// An encrypted line to a machine that was told nothing yet.
pub struct Reached {
    reader: Reader,
    writer: Writer,
    pub fingerprint: String,
}

fn connect(address: &str) -> Result<TcpStream> {
    let port = gevrek_model::remote::RemoteConfig::default().port;
    let mut last = None;
    // (With a port, or without one.)
    let places: Vec<_> = match address.to_socket_addrs() {
        Ok(places) => places.collect(),
        Err(_) => (address.trim_matches(['[', ']']), port)
            .to_socket_addrs()
            .with_context(|| format!("{address} is not found"))?
            .collect(),
    };
    for place in places {
        match TcpStream::connect_timeout(&place, REACHED) {
            Ok(socket) => return Ok(socket),
            Err(error) => last = Some(error),
        }
    }
    match last {
        Some(error) => Err(error).with_context(|| format!("{address} does not answer")),
        None => bail!("{address} is not found"),
    }
}

pub fn reach(address: &str) -> Result<Reached> {
    let socket = connect(address)?;
    socket.set_nodelay(true)?;
    let (mut reader, mut writer) = halves(socket)?;
    reader.patience(Some(PATIENCE))?;
    ensure!(
        &reader.bytes::<12>()? == b"RFB 003.008\n",
        "what answers at {address} is no remote desktop of gevrek"
    );
    writer.send(b"RFB 003.008\n")?;
    let count = usize::from(reader.u8()?);
    if count == 0 {
        return Err(NotLetIn(reason(&mut reader)?).into());
    }
    let other = "what answers at that address has no encryption that gevrek knows";
    ensure!(reader.block(count, 255)?.contains(&19), other);
    writer.send(&[19])?;
    ensure!(reader.bytes::<2>()? == [0, 2], other);
    writer.send(&[0, 2])?;
    ensure!(reader.u8()? == 0, other);
    const X509_PLAIN: u32 = 262;
    let count = reader.u8()?;
    let mut offered = false;
    for _ in 0..count {
        offered |= reader.u32()? == X509_PLAIN;
    }
    ensure!(offered, other);
    writer.send(&X509_PLAIN.to_be_bytes())?;
    ensure!(reader.u8()? == 1, other);
    // (See the server's side for why this provider.)
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let notes = Arc::new(Notes {
        provider: Arc::clone(&provider),
        seen: Mutex::new(None),
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::clone(&notes) as _)
        .with_no_client_auth();
    encrypt_as_viewer(&mut reader, &mut writer, Arc::new(config))
        .context("the line could not be encrypted")?;
    let fingerprint = gevrek_remote::screen::locked(&notes.seen)
        .take()
        .context("the other side showed no certificate")?;
    Ok(Reached {
        reader,
        writer,
        fingerprint,
    })
}

fn reason(reader: &mut Reader) -> Result<String> {
    let length = reader.u32()? as usize;
    Ok(String::from_utf8_lossy(&reader.block(length, 4096)?).into_owned())
}

/// It was reached, and does not want this one. (Trying again is no use.)
#[derive(Debug)]
pub struct NotLetIn(pub String);

impl std::fmt::Display for NotLetIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for NotLetIn {}

impl NotLetIn {
    /// It would be let in later: the whole desktop is shown meanwhile.
    pub fn passes(&self) -> bool {
        self.0.ends_with(DESKTOP_IS_SHOWN)
    }
}

impl Reached {
    /// Say the password; `name` says what is wanted.
    pub fn sign_in(mut self, name: &str, password: &str) -> Result<(Reader, Writer)> {
        let mut message = Vec::new();
        message.extend((name.len() as u32).to_be_bytes());
        message.extend((password.len() as u32).to_be_bytes());
        message.extend(name.as_bytes());
        message.extend(password.as_bytes());
        self.writer.send(&message)?;
        if self.reader.u32()? != 0 {
            let why = reason(&mut self.reader)?;
            return Err(NotLetIn(format!("It does not let this machine in: {why}")).into());
        }
        Ok((self.reader, self.writer))
    }
}

/// To a machine that is known.
pub fn sign_in(machine: &Machine, name: &str) -> Result<(Reader, Writer)> {
    let reached = reach(&machine.address)?;
    if reached.fingerprint != machine.fingerprint {
        return Err(NotLetIn(format!(
            "{} shows another certificate than it did when it was added. Either its remote \
             desktop was set up anew, or something else answers in its place. The password was \
             not sent. If you know why, add the machine again. It shows now:\n{}",
            machine.address, reached.fingerprint
        ))
        .into());
    }
    reached.sign_in(name, &machine.password)
}
