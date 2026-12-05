//! `parse_hex_packet` never panics, accepts only an even run of hex
//! digits (after trimming), and decodes it to bytes that re-encode to
//! the same text.
#![no_main]

use bose_connect::util::parse_hex_packet;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|s: &str| {
    let trimmed = s.trim();
    let valid = trimmed.len() % 2 == 0 && trimmed.bytes().all(|c| c.is_ascii_hexdigit());
    match parse_hex_packet(s) {
        Ok(bytes) => {
            assert!(valid, "accepted {s:?}");
            assert_eq!(bytes.len() * 2, trimmed.len());
            let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, trimmed.to_ascii_lowercase());
        }
        Err(_) => assert!(!valid, "rejected {s:?}"),
    }
});
