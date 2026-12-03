//! How BlueZ sees a device's audio link on this computer.
//!
//! The Bose protocol runs on its own RFCOMM channel and says nothing
//! about whether this computer has an audio stream to the device. That
//! comes from BlueZ over D-Bus: `org.bluez.Device1.Connected`, and the
//! `org.bluez.MediaTransport1` objects whose `Device` property is that
//! device. This module only classifies those facts; the CLI and the
//! GUI read them from D-Bus.
//!
//! Why it matters: on some Linux systems, when the headphones start the
//! connection, BlueZ starts its own audio (A2DP) connection at the same
//! time, the two collide (`a2dp-sink profile connect failed: Device or
//! resource busy`), and the device ends up connected with no working
//! audio stream. Disconnecting and reconnecting from this computer
//! fixes it (QC Ultra on CachyOS, 2026-10-29: 0 of 6 headphone-started
//! connections played, 5 of 5 computer-started ones did).
//!
//! In that failure BlueZ 5.87 still created a media transport, as a
//! direct child of the device (`/org/bluez/hci0/dev_XX/fd0`) instead of
//! a child of one of its stream endpoints (`dev_XX/sep6/fd0`). That path
//! only means that the device started the audio stream, so it is not
//! used to detect the failure: such a transport played on a QC35 II
//! (firmware 4.8.1, 2026-11-03) and, with BlueZ 5.88, on a QC Ultra
//! (firmware 1.6.7, 2026-12-02: 3 of 3 connections).

/// Audio link between this computer and a device, as BlueZ reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioState {
    /// BlueZ does not know the device (not paired with this computer).
    Unknown,
    /// Known to BlueZ but not connected.
    Disconnected,
    /// Connected, but without a media transport: this computer cannot
    /// send audio to the device.
    ConnectedWithoutAudio,
    /// Connected with a media transport that is not streaming.
    Idle,
    /// Connected and streaming (or about to: BlueZ state `pending`).
    Playing,
}

impl AudioState {
    /// Classify the BlueZ facts. `device` is `None` when BlueZ has no
    /// `Device1` object for the address, else its `Connected`
    /// property. `transports` are the `State` (`idle`, `pending`,
    /// `active`, `broadcasting`) of the device's `MediaTransport1`
    /// objects.
    pub fn classify<S: AsRef<str>>(device: Option<bool>, transports: &[S]) -> Self {
        match device {
            None => Self::Unknown,
            Some(false) => Self::Disconnected,
            Some(true) if transports.is_empty() => Self::ConnectedWithoutAudio,
            Some(true) => {
                let playing = transports
                    .iter()
                    .any(|s| matches!(s.as_ref(), "active" | "pending" | "broadcasting"));
                if playing {
                    Self::Playing
                } else {
                    Self::Idle
                }
            }
        }
    }

    /// True when the device is connected but has no audio stream to
    /// this computer, the state worth a hint to the user.
    pub fn needs_reconnect_hint(self) -> bool {
        self == Self::ConnectedWithoutAudio
    }
}

/// The Bose product id in a BlueZ `Modalias`
/// (`bluetooth:v009Ep4066d0167` → `0x4066`), or `None` when the vendor
/// is not Bose (`009E`) or the string has another shape.
pub fn product_id_from_modalias(modalias: &str) -> Option<u16> {
    let rest = modalias.strip_prefix("bluetooth:v")?;
    let (vendor, rest) = rest.split_at_checked(4)?;
    if !vendor.eq_ignore_ascii_case("009E") {
        return None;
    }
    let product = rest.strip_prefix('p').or_else(|| rest.strip_prefix('P'))?;
    u16::from_str_radix(product.get(..4)?, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::{product_id_from_modalias, AudioState};

    const NONE: [&str; 0] = [];

    #[test]
    fn unknown_and_disconnected() {
        assert_eq!(AudioState::classify(None, &NONE), AudioState::Unknown);
        assert_eq!(
            AudioState::classify(Some(false), &["active"]),
            AudioState::Disconnected
        );
    }

    #[test]
    fn connected_without_transport_needs_a_hint() {
        let state = AudioState::classify(Some(true), &NONE);
        assert_eq!(state, AudioState::ConnectedWithoutAudio);
        assert!(state.needs_reconnect_hint());
    }

    #[test]
    fn transport_states() {
        assert_eq!(
            AudioState::classify(Some(true), &["idle"]),
            AudioState::Idle
        );
        assert_eq!(
            AudioState::classify(Some(true), &["idle", "active"]),
            AudioState::Playing
        );
        assert_eq!(
            AudioState::classify(Some(true), &["pending"]),
            AudioState::Playing
        );
        assert!(!AudioState::Idle.needs_reconnect_hint());
    }

    #[test]
    fn modalias() {
        assert_eq!(
            product_id_from_modalias("bluetooth:v009Ep4066d0167"),
            Some(0x4066)
        );
        assert_eq!(
            product_id_from_modalias("bluetooth:v009EP400Dd0401"),
            Some(0x400d)
        );
        assert_eq!(product_id_from_modalias("usb:v05ACp0257d0001"), None);
        assert_eq!(product_id_from_modalias("bluetooth:v004Cp0001d0001"), None);
        assert_eq!(product_id_from_modalias(""), None);
    }
}
