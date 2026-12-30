//! The line to a viewer, plain or encrypted, read by one thread and
//! written by another.

use crate::screen::locked;
use rustls::{ClientConfig, ClientConnection, Connection, ServerConfig, ServerConnection};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};

type Tls = Arc<Mutex<Connection>>;

pub struct Reader {
    socket: TcpStream,
    tls: Option<Tls>,
    /// What came and is not read yet, and how far it was read.
    came: Vec<u8>,
    at: usize,
}

pub struct Writer {
    socket: TcpStream,
    tls: Option<Tls>,
    out: Vec<u8>,
}

/// End a line, whatever other threads do with it.
pub fn end(socket: &TcpStream) {
    let _ = socket.shutdown(Shutdown::Both);
    // (On Windows a thread that waits for the other side's next word is not
    // woken by that, but only once the other side hangs up as well.)
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::IO::CancelIoEx;
        // SAFETY: the socket is open for as long as it is lent; what is
        // called off fails where it was begun, as on a line that went.
        let _ = unsafe { CancelIoEx(HANDLE(socket.as_raw_socket() as *mut _), None) };
    }
}

/// Both halves of a new connection, not encrypted yet.
pub fn halves(socket: TcpStream) -> io::Result<(Reader, Writer)> {
    let other = socket.try_clone()?;
    Ok((
        Reader {
            socket,
            tls: None,
            came: Vec::new(),
            at: 0,
        },
        Writer {
            socket: other,
            tls: None,
            out: Vec::new(),
        },
    ))
}

/// Encrypt the line from here on.
pub fn encrypt(
    reader: &mut Reader,
    writer: &mut Writer,
    config: Arc<ServerConfig>,
) -> io::Result<()> {
    let tls = ServerConnection::new(config).map_err(io::Error::other)?;
    begin(reader, writer, tls.into())
}

/// The same from the viewer's side.
pub fn encrypt_as_viewer(
    reader: &mut Reader,
    writer: &mut Writer,
    config: Arc<ClientConfig>,
) -> io::Result<()> {
    // (The name is not what it is known by: the certificate is.)
    let name = "gevrek".try_into().map_err(io::Error::other)?;
    let tls = ClientConnection::new(config, name).map_err(io::Error::other)?;
    begin(reader, writer, tls.into())
}

fn begin(reader: &mut Reader, writer: &mut Writer, mut tls: Connection) -> io::Result<()> {
    // (Reading ahead of what is plain would take the greeting's first
    // bytes: whatever was read already goes in first.)
    let mut early = &reader.came[reader.at..];
    while !early.is_empty() {
        tls.read_tls(&mut early)?;
        tls.process_new_packets().map_err(io::Error::other)?;
    }
    (reader.came, reader.at) = (Vec::new(), 0);
    while tls.is_handshaking() {
        tls.complete_io(&mut reader.socket)?;
    }
    while tls.wants_write() {
        tls.write_tls(&mut reader.socket)?;
    }
    // What the viewer sent right behind its greeting.
    let state = tls.process_new_packets().map_err(io::Error::other)?;
    let mut waiting = vec![0; state.plaintext_bytes_to_read()];
    tls.reader().read_exact(&mut waiting)?;
    reader.came = waiting;
    let tls = Arc::new(Mutex::new(tls));
    reader.tls = Some(Arc::clone(&tls));
    writer.tls = Some(tls);
    Ok(())
}

impl Reader {
    /// How long something is waited for before that is an error. `None`: for
    /// ever.
    pub fn patience(&self, most: Option<std::time::Duration>) -> io::Result<()> {
        self.socket.set_read_timeout(most)
    }

    fn more(&mut self) -> io::Result<()> {
        self.came.clear();
        self.at = 0;
        let mut raw = [0u8; 16 * 1024];
        while self.came.is_empty() {
            let count = self.socket.read(&mut raw)?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let Some(tls) = &self.tls else {
                self.came.extend_from_slice(&raw[..count]);
                continue;
            };
            let mut tls = locked(tls);
            let mut raw = &raw[..count];
            while !raw.is_empty() {
                tls.read_tls(&mut raw)?;
                let state = tls.process_new_packets().map_err(io::Error::other)?;
                let start = self.came.len();
                self.came.resize(start + state.plaintext_bytes_to_read(), 0);
                tls.reader().read_exact(&mut self.came[start..])?;
                if state.peer_has_closed() && self.came.is_empty() {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
            }
        }
        Ok(())
    }

    pub fn bytes<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.read_exact(&mut bytes)?;
        Ok(bytes)
    }
    pub fn u8(&mut self) -> io::Result<u8> {
        Ok(self.bytes::<1>()?[0])
    }
    pub fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_be_bytes(self.bytes()?))
    }
    pub fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.bytes()?))
    }
    pub fn i32(&mut self) -> io::Result<i32> {
        Ok(i32::from_be_bytes(self.bytes()?))
    }

    /// So many bytes, which the other side said it sends: refused above
    /// `most`, and room is made only for what comes.
    pub fn block(&mut self, length: usize, most: usize) -> io::Result<Vec<u8>> {
        if length > most {
            return Err(io::Error::other("more is sent than is taken"));
        }
        let mut block = Vec::new();
        self.take(length as u64).read_to_end(&mut block)?;
        if block.len() < length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(block)
    }

    pub fn skip(&mut self, length: u64) -> io::Result<()> {
        io::copy(&mut self.take(length), &mut io::sink()).map(|_| ())
    }

    pub fn close(&self) {
        end(&self.socket);
    }
}

impl Read for Reader {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.at == self.came.len() {
            self.more()?;
        }
        let count = into.len().min(self.came.len() - self.at);
        into[..count].copy_from_slice(&self.came[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

/// Ends a line from another thread.
pub struct Ender(TcpStream);

impl Ender {
    pub fn end(&self) {
        end(&self.0);
    }
}

impl Writer {
    pub fn ender(&self) -> io::Result<Ender> {
        self.socket.try_clone().map(Ender)
    }

    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        let Some(tls) = &self.tls else {
            return self.socket.write_all(bytes);
        };
        // (Not held while the socket takes it: the viewer's keys are read
        // meanwhile.)
        for part in bytes.chunks(48 * 1024) {
            self.out.clear();
            {
                let mut tls = locked(tls);
                tls.writer().write_all(part)?;
                while tls.wants_write() {
                    tls.write_tls(&mut self.out)?;
                }
            }
            self.socket.write_all(&self.out)?;
        }
        Ok(())
    }

    pub fn close(&self) {
        end(&self.socket);
    }
}
