//! `protocol::probe` sends `<block> <function> 01 00` and returns the
//! whole reply packet, ERROR packets included, skipping notifications
//! of other functions and PROCESSING packets.
//!
//! The replies are synthetic, in the shape of the captures in
//! `docs/protocol.md`.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::thread;

use bose_connect::profile::Feature;
use bose_connect::protocol::probe;

/// Probe `block.function` against a fake device that checks the request
/// and answers `reply`.
fn probe_with_reply(block: u8, function: u8, reply: &'static [u8]) -> Vec<u8> {
    let (mut client, mut device) = UnixStream::pair().expect("UnixStream::pair");
    let fake = thread::spawn(move || {
        let mut request = [0u8; 4];
        device.read_exact(&mut request).expect("read request");
        assert_eq!(request, [block, function, 0x01, 0x00]);
        device.write_all(reply).expect("write reply");
    });
    let result = probe(&mut client, block, function).expect("probe");
    fake.join().expect("the fake device panicked");
    result
}

#[test]
fn a_status_reply_is_returned_whole() {
    let reply = probe_with_reply(0x01, 0x18, &[0x01, 0x18, 0x03, 0x01, 0x01]);
    assert_eq!(reply, [0x01, 0x18, 0x03, 0x01, 0x01]);
}

#[test]
fn an_error_packet_is_returned_not_raised() {
    let reply = probe_with_reply(0x01, 0x06, &[0x01, 0x06, 0x04, 0x01, 0x05]);
    assert_eq!(reply, [0x01, 0x06, 0x04, 0x01, 0x05]);
}

#[test]
fn notifications_and_processing_packets_are_skipped() {
    let reply = probe_with_reply(
        0x04,
        0x0b,
        &[
            0x05, 0x05, 0x03, 0x03, 0x1f, 0x0a, 0x00, // volume notification
            0x04, 0x0b, 0x07, 0x00, // PROCESSING
            0x04, 0x0b, 0x03, 0x01, 0x00,
        ],
    );
    assert_eq!(reply, [0x04, 0x0b, 0x03, 0x01, 0x00]);
}

#[test]
fn no_answer_is_an_error() {
    let (mut client, device) = UnixStream::pair().expect("UnixStream::pair");
    drop(device);
    assert!(probe(&mut client, 0x01, 0x0b).is_err());
}

#[test]
fn actions_and_writes_are_never_probed() {
    assert!(Feature::PauseKey.probe_functions().is_empty());
    assert!(Feature::CustomAudioModes.probe_functions().is_empty());
}

#[test]
fn every_other_feature_has_a_read_to_probe() {
    for feature in Feature::ALL {
        if matches!(feature, Feature::PauseKey | Feature::CustomAudioModes) {
            continue;
        }
        assert!(!feature.probe_functions().is_empty(), "{feature:?}");
    }
}
