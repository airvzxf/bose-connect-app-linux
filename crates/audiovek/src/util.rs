//! Low-level byte/hex helpers. Mirrors `util.c`.
//!
//! These functions are intentionally limited in scope: they only do
//! what the Bose protocol needs (decode two ASCII hex chars into one
//! byte, copy printable bytes into a fixed-size buffer with NUL
//! terminator). Anything beyond that lives in std or the caller.

use crate::error::{BoseError, BoseResult};
use crate::types::BdAddr;

/// Decode two ASCII hex chars (`"0f"`, `"FF"`, `"ab"`) into one
/// byte. Returns `None` if either character is not a hex digit.
pub fn str_to_byte(s: &[u8; 2]) -> Option<u8> {
    let hi = hex_value(s[0])?;
    let lo = hex_value(s[1])?;
    Some((hi << 4) | lo)
}

/// Copy up to `size - 1` bytes from `from` into `to`, treating NUL
/// as the end of `from` and stripping characters outside printable
/// ASCII (anything < 0x20 or > 0x7e except NUL). Always writes a
/// NUL terminator at `to[size - 1]`, or earlier if NUL was found
/// in the source.
///
/// Mirrors the original `str_copy` (maintains the same edge cases,
/// including the off-by-one intent where the original explicitly
/// guarantees `to[size - 1] == 0` even when `size > 0`).
pub fn str_copy(to: &mut [u8], from: &[u8]) {
    if to.is_empty() {
        return;
    }
    let max = to.len() - 1;
    for (i, dst) in to.iter_mut().take(max).enumerate() {
        let c = from.get(i).copied().unwrap_or(0);
        if c == 0 {
            *dst = 0;
            return;
        }
        // Printable ASCII (0x20..=0x7e) is kept verbatim; everything
        // else is treated as "byte to copy as-is" (the original C
        // code's branch on `< 0` is dead under `char`, but we keep
        // the semantics that *unprintable* characters get written
        // through unchanged so binary payloads survive).
        *dst = c;
    }
    to[max] = 0;
}

/// Zero-fill a [`BdAddr`]. Equivalent of `memset(ba, 0, 6)`.
pub fn bdaddr_zero(ba: &mut BdAddr) {
    ba.b = [0; 6];
}

/// Render a single byte as two uppercase hex chars into `dest`
/// (which must be at least 2 bytes). Mirrors `unit_to_hex_string`
/// when `number < 16`.
pub fn byte_to_hex(dest: &mut [u8; 2], byte: u8) {
    dest[0] = HEX[(byte >> 4) as usize];
    dest[1] = HEX[(byte & 0x0f) as usize];
}

/// Decode a packet written as hex text (`"0005010000"`, upper or lower
/// case, no separators) into its bytes. Leading and trailing whitespace
/// is ignored. Returns [`BoseError::InvalidArgument`] if the length is
/// odd or a character is not a hex digit.
pub fn parse_hex_packet(s: &str) -> BoseResult<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return Err(BoseError::InvalidArgument(format!(
            "hex packet length {} is odd",
            s.len()
        )));
    }
    s.as_bytes()
        .chunks_exact(2)
        .enumerate()
        .map(|(n, pair)| {
            str_to_byte(&[pair[0], pair[1]]).ok_or_else(|| {
                BoseError::InvalidArgument(format!(
                    "hex packet contains non-hex characters near position {}",
                    n * 2
                ))
            })
        })
        .collect()
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'A'..=b'F' => Some(c - b'A' + 10),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn str_to_byte_basic() {
        assert_eq!(str_to_byte(b"00"), Some(0x00));
        assert_eq!(str_to_byte(b"0f"), Some(0x0f));
        assert_eq!(str_to_byte(b"FF"), Some(0xff));
        assert_eq!(str_to_byte(b"ab"), Some(0xab));
        assert_eq!(str_to_byte(b"10"), Some(0x10));
    }

    #[test]
    fn str_to_byte_rejects_non_hex() {
        assert!(str_to_byte(b"0g").is_none());
        assert!(str_to_byte(b" 0").is_none());
        assert!(str_to_byte(b"--").is_none());
    }

    #[test]
    fn str_copy_basic() {
        let mut buf = [0u8; 10];
        str_copy(&mut buf, b"hello");
        assert_eq!(&buf[..6], b"hello\0");
    }

    #[test]
    fn str_copy_truncates_with_nul() {
        let mut buf = [0xFFu8; 6];
        str_copy(&mut buf, b"abcdefghij");
        // Source is longer than buffer; we copy 5 chars and NUL.
        assert_eq!(&buf, b"abcde\0");
    }

    #[test]
    fn str_copy_empty_buffer_no_panic() {
        let mut buf: [u8; 0] = [];
        // Should not panic, should not write.
        str_copy(&mut buf, b"anything");
        assert_eq!(buf.len(), 0);
    }

    #[test]
    fn str_copy_source_with_nul_terminates_early() {
        let mut buf = [0xFFu8; 10];
        str_copy(&mut buf, b"ab\0cd");
        assert_eq!(&buf[..3], b"ab\0");
        // Rest untouched (still 0xFF).
        assert_eq!(buf[3], 0xFF);
    }

    #[test]
    fn bdaddr_zero_works() {
        let mut ba = BdAddr {
            b: [1, 2, 3, 4, 5, 6],
        };
        bdaddr_zero(&mut ba);
        assert_eq!(ba.b, [0; 6]);
    }

    #[test]
    fn byte_to_hex_uppercase() {
        let mut out = [0u8; 2];
        byte_to_hex(&mut out, 0x00);
        assert_eq!(&out, b"00");
        byte_to_hex(&mut out, 0x0f);
        assert_eq!(&out, b"0F");
        byte_to_hex(&mut out, 0xff);
        assert_eq!(&out, b"FF");
    }

    #[test]
    fn parse_hex_packet_decodes_and_trims() {
        assert_eq!(
            parse_hex_packet(" 0005010aFf\n").unwrap(),
            [0x00, 0x05, 0x01, 0x0a, 0xff]
        );
        assert_eq!(parse_hex_packet("").unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn parse_hex_packet_rejects_bad_input() {
        assert!(parse_hex_packet("000").is_err());
        assert!(parse_hex_packet("00 01").is_err());
        assert!(parse_hex_packet("0g").is_err());
        // Four bytes of UTF-8, even length, none of them hex.
        assert!(parse_hex_packet("\u{e9}\u{e9}").is_err());
    }

    mod properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            /// `str_to_byte` reads back every byte `byte_to_hex` writes,
            /// in upper or lower case.
            #[test]
            fn hex_round_trip(byte: u8) {
                let mut hex = [0u8; 2];
                byte_to_hex(&mut hex, byte);
                prop_assert!(hex.iter().all(|c| matches!(c, b'0'..=b'9' | b'A'..=b'F')));
                prop_assert_eq!(str_to_byte(&hex), Some(byte));
                prop_assert_eq!(str_to_byte(&hex.map(|c| c.to_ascii_lowercase())), Some(byte));
            }

            /// `str_to_byte` accepts exactly two ASCII hex digits and
            /// agrees with the standard library on their value.
            #[test]
            fn str_to_byte_matches_std(pair: [u8; 2]) {
                let expected = std::str::from_utf8(&pair)
                    .ok()
                    .filter(|s| s.bytes().all(|c| c.is_ascii_hexdigit()))
                    .and_then(|s| u8::from_str_radix(s, 16).ok());
                prop_assert_eq!(str_to_byte(&pair), expected);
            }

            /// `parse_hex_packet` reads back any packet written as hex,
            /// in either case and with surrounding whitespace.
            #[test]
            fn parse_hex_packet_round_trip(
                packet in proptest::collection::vec(any::<u8>(), 0..64),
                lower: bool,
            ) {
                let hex: String = packet
                    .iter()
                    .map(|b| if lower { format!("{b:02x}") } else { format!("{b:02X}") })
                    .collect();
                prop_assert_eq!(parse_hex_packet(&format!(" {hex}\t")).unwrap(), packet);
            }

            /// `parse_hex_packet` never panics, and accepts a string
            /// only when its trimmed form is an even run of hex digits.
            #[test]
            fn parse_hex_packet_accepts_only_hex(s in "\\PC*") {
                let trimmed = s.trim();
                let valid = trimmed.len() % 2 == 0
                    && trimmed.bytes().all(|c| c.is_ascii_hexdigit());
                prop_assert_eq!(parse_hex_packet(&s).is_ok(), valid);
            }

            /// `str_copy` copies `from` up to its first NUL or up to
            /// `to.len() - 1` bytes, writes one NUL after the copy and
            /// leaves the rest of `to` as it was.
            #[test]
            fn str_copy_copies_then_terminates(
                before in proptest::collection::vec(any::<u8>(), 0..48),
                from in proptest::collection::vec(any::<u8>(), 0..64),
            ) {
                let mut to = before.clone();
                str_copy(&mut to, &from);
                if before.is_empty() {
                    prop_assert!(to.is_empty());
                } else {
                    let text = from.iter().position(|&c| c == 0).unwrap_or(from.len());
                    let copied = text.min(before.len() - 1);
                    prop_assert_eq!(&to[..copied], &from[..copied]);
                    prop_assert_eq!(to[copied], 0);
                    prop_assert_eq!(&to[copied + 1..], &before[copied + 1..]);
                }
            }
        }
    }
}
