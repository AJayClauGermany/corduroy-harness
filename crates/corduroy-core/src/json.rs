//! The little JSON the core writes: a string literal, and bytes as base64.
//!
//! Event payloads are JSON by convention so they can cross the add-on boundary, but the core
//! has no dependencies and never needs to parse them. It writes the payloads whose shape is
//! the record's contract and that more than one crate records (a `tool/result`:
//! [`tool::result_payload`](crate::tool::result_payload)).

use alloc::string::String;
use alloc::string::ToString;
use core::fmt::{self, Write as _};

/// Render `value` as a JSON string literal, quotes included.
#[must_use]
pub fn string(value: &str) -> String {
    Literal(value).to_string()
}

/// `data` in base64 with the standard alphabet and padding: how a payload holds bytes, such
/// as an image's.
#[must_use]
pub fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut written = String::with_capacity(data.len().div_ceil(3).saturating_mul(4));
    for chunk in data.chunks(3) {
        let [first, second, third] = match *chunk {
            [one] => [one, 0, 0],
            [one, two] => [one, two, 0],
            [one, two, three] => [one, two, three],
            _ => continue,
        };
        let bits = (u32::from(first) << 16) | (u32::from(second) << 8) | u32::from(third);
        let sextets = [bits >> 18, bits >> 12, bits >> 6, bits];
        for (place, sextet) in sextets.into_iter().enumerate() {
            if place > chunk.len() {
                written.push('=');
            } else {
                let index = usize::try_from(sextet & 0x3f).unwrap_or_default();
                written.push(ALPHABET.get(index).copied().map_or('=', char::from));
            }
        }
    }
    written
}

struct Literal<'a>(&'a str);

impl fmt::Display for Literal<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;
        for character in self.0.chars() {
            match character {
                '"' => f.write_str("\\\"")?,
                '\\' => f.write_str("\\\\")?,
                '\n' => f.write_str("\\n")?,
                '\r' => f.write_str("\\r")?,
                '\t' => f.write_str("\\t")?,
                control if control.is_control() => write!(f, "\\u{:04x}", u32::from(control))?,
                other => f.write_char(other)?,
            }
        }
        f.write_char('"')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_quotes_backslashes_and_control_characters() {
        assert_eq!(string("plain"), "\"plain\"");
        assert_eq!(string("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(string("line\nbreak\ttab"), "\"line\\nbreak\\ttab\"");
        assert_eq!(string("\u{1}"), "\"\\u0001\"");
        assert_eq!(string("ünï"), "\"ünï\"");
    }

    #[test]
    fn writes_base64_with_padding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0x89, b'P', b'N', b'G', 0xff]), "iVBOR/8=");
    }
}
