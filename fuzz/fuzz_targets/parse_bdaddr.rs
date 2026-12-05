//! `parse_bdaddr` never panics, accepts only "AA:BB:CC:DD:EE:FF"
//! (hex digits in either case), and `reverse_ba2str` writes the
//! accepted address back as the same text in upper case.
#![no_main]

use bose_connect::address::{parse_bdaddr, reverse_ba2str};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|s: &str| {
    let b = s.as_bytes();
    let valid = b.len() == 17
        && b.iter().enumerate().all(|(i, &c)| {
            if i % 3 == 2 {
                c == b':'
            } else {
                c.is_ascii_hexdigit()
            }
        });
    match parse_bdaddr(s) {
        Some(addr) => {
            assert!(valid, "accepted {s:?}");
            let text = reverse_ba2str(&addr);
            assert_eq!(&text[..17], s.to_ascii_uppercase().as_bytes());
            assert_eq!(text[17], 0);
        }
        None => assert!(!valid, "rejected {s:?}"),
    }
});
