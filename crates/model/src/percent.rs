//! Letters written `%41` in an address: read back and written.

/// The bytes a text with `%XX` in it stands for. `None` where a `%` is not
/// followed by two hexadecimal digits: such a text is no address, and
/// guessing at it could name another file.
pub fn decoded(text: &str) -> Option<Vec<u8>> {
    let digit = |byte: u8| (byte as char).to_digit(16);
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let (high, low) = (digit(rest.next()?)?, digit(rest.next()?)?);
        out.push((high * 16 + low) as u8);
    }
    Some(out)
}

/// The same as a text. `None` also where the bytes are none.
pub fn decoded_text(text: &str) -> Option<String> {
    String::from_utf8(decoded(text)?).ok()
}

/// Bytes with each that does not stand for itself (`stands`) as `%XX`.
pub fn encoded(bytes: &[u8], stands: impl Fn(u8) -> bool) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        if stands(byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back() {
        let name = "a b/ü%41\u{1f469}";
        let written = encoded(name.as_bytes(), |byte| {
            byte.is_ascii_alphanumeric() || byte == b'/'
        });
        assert!(written.starts_with("a%20b/%C3%BC%2541"), "{written}");
        assert_eq!(decoded_text(&written).as_deref(), Some(name));
    }

    #[test]
    fn what_is_no_address_is_refused() {
        for text in ["%", "%4", "%4g", "%+1", "a%ü", "% 1"] {
            assert_eq!(decoded(text), None, "{text}");
        }
        assert_eq!(decoded("%ff"), Some(vec![0xff]));
        assert_eq!(decoded_text("%ff"), None);
    }
}
