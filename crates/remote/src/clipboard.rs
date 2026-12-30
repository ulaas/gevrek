//! VNC's clipboard for every letter ("extended clipboard"): one side says
//! that it has a text, the other asks for it, and it is sent compressed.

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

const TEXT: u32 = 1;
const CAPS: u32 = 1 << 24;
const REQUEST: u32 = 1 << 25;
const PEEK: u32 = 1 << 26;
const NOTIFY: u32 = 1 << 27;
const PROVIDE: u32 = 1 << 28;
/// The longest text that is taken or given.
pub const LONGEST: usize = 8 << 20;

pub enum Said {
    /// It has a text.
    Has,
    /// It asks for ours.
    Asks,
    Text(String),
}

fn message(flags: u32, more: &[u8]) -> Vec<u8> {
    let mut message = vec![3, 0, 0, 0];
    message.extend((-(more.len() as i32 + 4)).to_be_bytes());
    message.extend(flags.to_be_bytes());
    message.extend(more);
    message
}

/// What can be done here: texts, and none is sent without being asked for.
pub fn hello() -> Vec<u8> {
    message(
        CAPS | REQUEST | PEEK | NOTIFY | PROVIDE | TEXT,
        &0u32.to_be_bytes(),
    )
}

pub fn has() -> Vec<u8> {
    message(NOTIFY | TEXT, &[])
}

pub fn ask() -> Vec<u8> {
    message(REQUEST | TEXT, &[])
}

pub fn text(text: &str) -> Vec<u8> {
    // (Its lines end as the protocol has them, and a nought ends it.)
    let mut plain = vec![0; 4];
    if text.len() <= LONGEST {
        plain.extend(text.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes());
    }
    plain.push(0);
    let length = (plain.len() - 4) as u32;
    plain[..4].copy_from_slice(&length.to_be_bytes());
    let mut packed = Vec::with_capacity(plain.len() + 128);
    let mut zlib = Compress::new(Compression::fast(), true);
    while let Ok(status) = zlib.compress_vec(
        &plain[zlib.total_in() as usize..],
        &mut packed,
        FlushCompress::Finish,
    ) {
        if status == Status::StreamEnd {
            break;
        }
        packed.reserve(plain.len() / 2 + 128);
    }
    message(PROVIDE | TEXT, &packed)
}

/// What a message says that means something here.
pub fn read(message: &[u8]) -> Option<Said> {
    let (flags, rest) = message.split_first_chunk::<4>()?;
    let flags = u32::from_be_bytes(*flags);
    if flags & CAPS != 0 {
        return None;
    }
    if flags & PEEK != 0 {
        return None;
    }
    if flags & TEXT == 0 {
        return None;
    }
    if flags & REQUEST != 0 {
        return Some(Said::Asks);
    }
    if flags & NOTIFY != 0 {
        return Some(Said::Has);
    }
    if flags & PROVIDE == 0 {
        return None;
    }
    let plain = unpack(rest)?;
    let (length, text) = plain.split_first_chunk::<4>()?;
    let text = text.get(..u32::from_be_bytes(*length) as usize)?;
    let text = text.strip_suffix(&[0]).unwrap_or(text);
    Some(Said::Text(
        String::from_utf8_lossy(text).replace("\r\n", "\n"),
    ))
}

fn unpack(packed: &[u8]) -> Option<Vec<u8>> {
    let mut zlib = Decompress::new(true);
    let mut plain = Vec::with_capacity(packed.len() * 3 + 256);
    loop {
        let before = (zlib.total_in(), zlib.total_out());
        let status = zlib
            .decompress_vec(
                &packed[zlib.total_in() as usize..],
                &mut plain,
                FlushDecompress::Sync,
            )
            .ok()?;
        if status == Status::StreamEnd || (zlib.total_in(), zlib.total_out()) == before {
            return Some(plain);
        }
        // (A few bytes can say a great many: not without end.)
        if plain.len() > LONGEST + 64 {
            return None;
        }
        plain.reserve(plain.len().max(256));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_arrives_with_every_letter() {
        for original in [
            "",
            "İğne ile kuyu kazmak\nşöyle 漢字 🙂",
            &"uzun ".repeat(50_000),
        ] {
            let sent = text(original);
            let length = i32::from_be_bytes(sent[4..8].try_into().unwrap());
            assert_eq!(length, -(sent.len() as i32 - 8));
            let Some(Said::Text(came)) = read(&sent[8..]) else {
                panic!("no text");
            };
            assert_eq!(came, original);
        }
    }

    #[test]
    fn what_is_broken_or_enormous_is_not_taken() {
        assert!(read(&[]).is_none());
        assert!(read(&(PROVIDE | TEXT).to_be_bytes()).is_none());
        let mut broken = (PROVIDE | TEXT).to_be_bytes().to_vec();
        broken.extend(b"no zlib at all");
        assert!(read(&broken).is_none());
        let mut bomb = Vec::with_capacity(1 << 20);
        let zeros = vec![0u8; 64 << 20];
        Compress::new(Compression::fast(), true)
            .compress_vec(&zeros, &mut bomb, FlushCompress::Finish)
            .unwrap();
        assert!(unpack(&bomb).is_none());
    }
}
