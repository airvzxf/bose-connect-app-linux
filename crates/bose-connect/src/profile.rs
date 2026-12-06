//! Device profiles: what is known about each Bose product.
//!
//! Every command has one implementation in [`crate::protocol`]. A
//! profile records only how a product differs from the common
//! behaviour:
//!
//! * which [`Feature`]s it has, in three states ([`Support`]);
//! * the few parameters that differ (the shortcut event byte, the
//!   number of audio-mode slots);
//! * quirks clients must respect (volume changes sent only after a
//!   subscription, a local media player needed for the volume).
//!
//! A product without a profile is not an error: [`support`] answers
//! [`Support::Unknown`] for every feature. Identify a product by the
//! id it reports ([`crate::protocol::get_device_id`]), never by its
//! name, which the user can change.
//!
//! An entry is [`Support::Supported`] or [`Support::Unsupported`] only
//! with a hardware capture behind it (see `docs/protocol.md`).
//! Anything not listed is [`Support::Unknown`].
//!
//! See `docs/ideas/device-profiles.md`: the `has_*` predicates of
//! [`crate::protocol`] read this table, and so do the CLI and the GUI
//! for the media keys, the audio-mode slots and the quirks.

use crate::types::{
    MAX_AUDIO_MODES, NC700_HEADPHONES, NOISE_CANCELLING_0C, NOISE_CANCELLING_14,
    NOISE_CANCELLING_20, QC45_HEADPHONES, QC_ULTRA_HEADPHONES, SOUNDLINK_COLOR_II,
};

/// Whether a product has a feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Support {
    /// Verified on hardware: the device answers the feature's packets.
    Supported,
    /// Verified on hardware: the device rejects or ignores them.
    Unsupported,
    /// Never tested on this product. Not the same as unsupported.
    Unknown,
}

/// A feature that only some products have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Feature {
    /// Noise cancelling levels of `01 06` (QC35 series).
    NoiseCancelling,
    /// Stepped noise cancelling of `01 05` (NC 700).
    NoiseCancellingSteps,
    /// Remembered step, favourites and motion auto-off (`01 0e`,
    /// `01 0f`, `01 14`).
    NcSettings,
    /// Self voice (`01 0b`).
    SelfVoice,
    /// Named audio modes of block `1f`.
    AudioModes,
    /// Writable audio-mode slots (`1f 06` set, `1f 09`).
    CustomAudioModes,
    /// Equalizer (`01 07`).
    Equalizer,
    /// Battery-level prompt at power-on (last byte of `01 03`).
    BatteryPrompt,
    /// Immersive audio (`05 0f`).
    ImmersiveAudio,
    /// Automatic play and pause (`01 18`).
    AutoPlayPause,
    /// Automatic call answering (`01 1b`).
    AutoAnswer,
    /// Earcup or button shortcut (`01 09`).
    Shortcut,
    /// Pairing mode on and off (`04 08`).
    PairingToggle,
    /// Party and stereo mode with a second speaker (`04 01`, `04 0b`).
    PartyMode,
    /// The play/pause and pause media keys (`05 03 05 01 01` and `02`).
    /// `Unsupported` means the device must not be sent them: on a QC
    /// Ultra the key never completes and locks media control until the
    /// phone reconnects (see [`crate::MediaKey`]).
    PauseKey,
}

impl Feature {
    /// A short English name, for messages.
    pub fn name(self) -> &'static str {
        match self {
            Feature::NoiseCancelling => "noise cancelling",
            Feature::NoiseCancellingSteps => "stepped noise cancelling",
            Feature::NcSettings => "noise-cancelling settings",
            Feature::SelfVoice => "self voice",
            Feature::AudioModes => "audio modes",
            Feature::CustomAudioModes => "custom audio modes",
            Feature::Equalizer => "equalizer",
            Feature::BatteryPrompt => "battery prompt",
            Feature::ImmersiveAudio => "immersive audio",
            Feature::AutoPlayPause => "automatic play and pause",
            Feature::AutoAnswer => "automatic call answering",
            Feature::Shortcut => "shortcut",
            Feature::PairingToggle => "pairing toggle",
            Feature::PartyMode => "party mode",
            Feature::PauseKey => "pause key",
        }
    }

    /// Every feature, in the order of the C API numbers
    /// (`BOSE_CONNECT_FEATURE_*`).
    pub const ALL: [Feature; 15] = [
        Feature::NoiseCancelling,
        Feature::NoiseCancellingSteps,
        Feature::NcSettings,
        Feature::SelfVoice,
        Feature::AudioModes,
        Feature::CustomAudioModes,
        Feature::Equalizer,
        Feature::BatteryPrompt,
        Feature::ImmersiveAudio,
        Feature::AutoPlayPause,
        Feature::AutoAnswer,
        Feature::Shortcut,
        Feature::PairingToggle,
        Feature::PartyMode,
        Feature::PauseKey,
    ];

    /// The `block, function` pairs a probe reads to test the feature,
    /// each with the read request `<block> <function> 01 00`
    /// ([`crate::protocol::probe`]).
    ///
    /// The battery prompt shares `01 03` with the prompt language, which
    /// every product answers: there the clue is the reply's length, the
    /// prompt being the last byte of the longer payload.
    ///
    /// Empty when no read answers the question: custom audio modes are
    /// a write, and the pause key is an action that can lock media
    /// control (see [`Feature::PauseKey`]), so neither is ever probed.
    pub fn probe_functions(self) -> &'static [(u8, u8)] {
        match self {
            Feature::NoiseCancelling => &[(0x01, 0x06)],
            Feature::NoiseCancellingSteps => &[(0x01, 0x05)],
            Feature::NcSettings => &[(0x01, 0x0e), (0x01, 0x0f), (0x01, 0x14)],
            Feature::SelfVoice => &[(0x01, 0x0b)],
            Feature::AudioModes => &[(0x1f, 0x03)],
            Feature::Equalizer => &[(0x01, 0x07)],
            Feature::BatteryPrompt => &[(0x01, 0x03)],
            Feature::ImmersiveAudio => &[(0x05, 0x0f)],
            Feature::AutoPlayPause => &[(0x01, 0x18)],
            Feature::AutoAnswer => &[(0x01, 0x1b)],
            Feature::Shortcut => &[(0x01, 0x09)],
            Feature::PairingToggle => &[(0x04, 0x08)],
            Feature::PartyMode => &[(0x04, 0x0b)],
            Feature::CustomAudioModes | Feature::PauseKey => &[],
        }
    }
}

/// What is known about one product.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// Product id, as [`crate::protocol::get_device_id`] reports it.
    pub product_id: u16,
    /// Product name, for messages only.
    pub name: &'static str,
    /// Features verified on hardware, supported or not. A feature not
    /// listed is [`Support::Unknown`].
    pub features: &'static [(Feature, Support)],
    /// Event byte of the `01 09` shortcut, when it is not the common
    /// `09`.
    pub shortcut_event: Option<u8>,
    /// Number of audio-mode slots of block `1f`, when known. Reading a
    /// slot past the last one is answered with an ERROR.
    pub audio_mode_slots: Option<u8>,
    /// The device sends its volume changes only after
    /// [`crate::protocol::enable_notifications`] for block `05`.
    pub volume_subscription: bool,
    /// The device follows this computer's volume only when a local
    /// AVRCP media player is registered with BlueZ.
    pub avrcp_player: bool,
    /// A speaker, not headphones.
    pub speaker: bool,
}

/// A profile with nothing verified, the base of every entry.
const BASE: Profile = Profile {
    product_id: 0,
    name: "",
    features: &[],
    shortcut_event: None,
    audio_mode_slots: None,
    volume_subscription: false,
    avrcp_player: false,
    speaker: false,
};

impl Profile {
    /// Whether this product has `feature`.
    pub fn support(&self, feature: Feature) -> Support {
        self.features
            .iter()
            .find(|(f, _)| *f == feature)
            .map_or(Support::Unknown, |(_, s)| *s)
    }
}

use Feature as F;
use Support::{Supported as YES, Unsupported as NO};

const QC35_FEATURES: &[(Feature, Support)] = &[
    (F::NoiseCancelling, YES),
    (F::SelfVoice, YES),
    (F::PairingToggle, YES),
];

const QC35_II_FEATURES: &[(Feature, Support)] = &[
    (F::NoiseCancelling, YES),
    (F::SelfVoice, YES),
    (F::PairingToggle, YES),
    // Firmware 4.8.1.
    (F::PauseKey, YES),
];

/// The known products. The evidence for each entry is in
/// `docs/protocol.md` and in the doc comments of the `has_*`
/// predicates of [`crate::protocol`].
pub static PROFILES: &[Profile] = &[
    Profile {
        product_id: NOISE_CANCELLING_14,
        name: "QuietComfort 35",
        features: QC35_FEATURES,
        ..BASE
    },
    Profile {
        product_id: NOISE_CANCELLING_20,
        name: "QuietComfort 35 II",
        features: QC35_II_FEATURES,
        ..BASE
    },
    Profile {
        // Listed with noise cancelling in the original C code; no
        // capture of it exists.
        product_id: NOISE_CANCELLING_0C,
        name: "Bose product 0x400c",
        features: &[(F::NoiseCancelling, YES)],
        ..BASE
    },
    Profile {
        // Firmware 4.0.1.
        product_id: SOUNDLINK_COLOR_II,
        name: "SoundLink Color II",
        features: &[
            (F::SelfVoice, NO),
            (F::PairingToggle, YES),
            (F::PartyMode, YES),
            (F::PauseKey, YES),
        ],
        // A QC Ultra sends its volume changes without a local player.
        avrcp_player: true,
        speaker: true,
        ..BASE
    },
    Profile {
        // Firmware 1.6.7.
        product_id: QC_ULTRA_HEADPHONES,
        name: "QuietComfort Ultra Headphones",
        features: &[
            (F::SelfVoice, YES),
            (F::AudioModes, YES),
            (F::CustomAudioModes, YES),
            (F::Equalizer, YES),
            (F::BatteryPrompt, YES),
            (F::ImmersiveAudio, YES),
            (F::AutoPlayPause, YES),
            (F::AutoAnswer, YES),
            (F::Shortcut, YES),
            // Never completes; locks media control (2026-10-07).
            (F::PauseKey, NO),
        ],
        // Slot 10 is answered with ERROR `08`.
        audio_mode_slots: Some(10),
        // It sends no volume change without the subscription.
        volume_subscription: true,
        ..BASE
    },
    Profile {
        // Firmware 4.0.4. Writing the battery-prompt byte is ignored.
        product_id: QC45_HEADPHONES,
        name: "QuietComfort 45",
        features: &[
            (F::SelfVoice, YES),
            (F::AudioModes, YES),
            (F::Equalizer, YES),
            (F::BatteryPrompt, NO),
            (F::Shortcut, YES),
            // Never completes; reaches some sources and not others.
            (F::PauseKey, NO),
        ],
        // Slot 4 is answered with ERROR `06`.
        audio_mode_slots: Some(4),
        ..BASE
    },
    Profile {
        // Firmware 1.8.2. `01 06` is answered with ERROR `04`.
        product_id: NC700_HEADPHONES,
        name: "Noise Cancelling Headphones 700",
        features: &[
            (F::NoiseCancelling, NO),
            (F::NoiseCancellingSteps, YES),
            (F::NcSettings, YES),
            (F::SelfVoice, YES),
            (F::Equalizer, YES),
            (F::Shortcut, YES),
            (F::PairingToggle, YES),
        ],
        shortcut_event: Some(crate::protocol::SHORTCUT_EVENT_NC700),
        volume_subscription: true,
        ..BASE
    },
];

/// The profile of a product, or `None` for a product nobody has
/// described yet.
pub fn lookup(product_id: u16) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.product_id == product_id)
}

/// Whether a product has `feature`: [`Support::Unknown`] for a
/// product without a profile.
pub fn support(product_id: u16, feature: Feature) -> Support {
    lookup(product_id).map_or(Support::Unknown, |p| p.support(feature))
}

/// The product's name for messages: the profile's, else its id in
/// hex (`Bose product 0x4099`).
pub fn product_name(product_id: u16) -> String {
    lookup(product_id).map_or_else(
        || format!("Bose product 0x{product_id:04x}"),
        |p| p.name.to_owned(),
    )
}

/// Whether a product has `feature`, verified on hardware. Unknown
/// counts as no.
pub fn is_supported(product_id: u16, feature: Feature) -> bool {
    support(product_id, feature) == Support::Supported
}

/// Whether a product was seen to reject or mishandle `feature`. Unknown
/// counts as no: use it to refuse a command that harms the device.
pub fn is_unsupported(product_id: u16, feature: Feature) -> bool {
    support(product_id, feature) == Support::Unsupported
}

/// Number of audio-mode slots to read: the profile's, else
/// [`MAX_AUDIO_MODES`].
pub fn audio_mode_slots(product_id: u16) -> u8 {
    lookup(product_id)
        .and_then(|p| p.audio_mode_slots)
        .unwrap_or(MAX_AUDIO_MODES)
}

/// The profile's value of a quirk, `false` for a product without a
/// profile.
pub fn quirk(product_id: u16, quirk: fn(&Profile) -> bool) -> bool {
    lookup(product_id).is_some_and(quirk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_ids_are_unique() {
        for (i, a) in PROFILES.iter().enumerate() {
            for b in &PROFILES[i + 1..] {
                assert_ne!(a.product_id, b.product_id, "{}", a.name);
            }
        }
    }

    #[test]
    fn a_feature_is_listed_once_per_product() {
        for p in PROFILES {
            for (i, (a, _)) in p.features.iter().enumerate() {
                assert!(
                    p.features[i + 1..].iter().all(|(b, _)| a != b),
                    "{} lists {a:?} twice",
                    p.name
                );
            }
        }
    }

    #[test]
    fn an_unknown_product_has_every_feature_unknown() {
        assert_eq!(lookup(0x0000), None);
        assert_eq!(support(0x0000, Feature::SelfVoice), Support::Unknown);
    }

    #[test]
    fn pause_is_refused_only_where_a_capture_shows_it_fails() {
        assert!(is_unsupported(QC_ULTRA_HEADPHONES, Feature::PauseKey));
        assert!(is_unsupported(QC45_HEADPHONES, Feature::PauseKey));
        assert!(!is_unsupported(SOUNDLINK_COLOR_II, Feature::PauseKey));
        assert!(!is_unsupported(NC700_HEADPHONES, Feature::PauseKey));
        assert!(!is_unsupported(0x0000, Feature::PauseKey));
    }

    #[test]
    fn audio_mode_slots_fall_back_to_the_maximum() {
        assert_eq!(audio_mode_slots(QC_ULTRA_HEADPHONES), 10);
        assert_eq!(audio_mode_slots(QC45_HEADPHONES), 4);
        assert_eq!(audio_mode_slots(0x0000), MAX_AUDIO_MODES);
    }

    #[test]
    fn quirks_match_the_products_seen_to_need_them() {
        let with = |q: fn(&Profile) -> bool| -> Vec<u16> {
            PROFILES
                .iter()
                .filter(|p| q(p))
                .map(|p| p.product_id)
                .collect()
        };
        assert_eq!(
            with(|p| p.volume_subscription),
            [QC_ULTRA_HEADPHONES, NC700_HEADPHONES]
        );
        assert_eq!(with(|p| p.avrcp_player), [SOUNDLINK_COLOR_II]);
        assert_eq!(with(|p| p.speaker), [SOUNDLINK_COLOR_II]);
        assert!(!quirk(0x0000, |p| p.speaker));
    }

    #[test]
    fn features_have_names() {
        assert_eq!(Feature::SelfVoice.name(), "self voice");
        assert_eq!(Feature::PauseKey.name(), "pause key");
    }

    #[test]
    fn an_unknown_product_is_named_by_its_id() {
        assert_eq!(product_name(0x4099), "Bose product 0x4099");
        assert_eq!(
            product_name(QC_ULTRA_HEADPHONES),
            "QuietComfort Ultra Headphones"
        );
    }

    #[test]
    fn an_unlisted_feature_is_unknown() {
        assert_eq!(
            support(QC_ULTRA_HEADPHONES, Feature::PartyMode),
            Support::Unknown
        );
        assert_eq!(
            support(SOUNDLINK_COLOR_II, Feature::SelfVoice),
            Support::Unsupported
        );
    }
}
