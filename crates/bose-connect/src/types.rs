//! Public domain types: enumerations and the `Device` struct.
//!
//! The values are preserved exactly as the reverse-engineered
//! protocol expects them; only the Rust naming follows Rust
//! conventions. The wire representation is unchanged from the
//! original C code.

/// Bose noise-cancelling modes.
///
/// `High` and `Low` are the user-selectable levels; `Dne` ("does
/// not exist") is what the device returns when it has no
/// noise-cancelling hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum NoiseCancelling {
    /// Noise-cancelling off.
    Off = 0x00,
    /// High noise-cancelling level.
    High = 0x01,
    /// Low (lighter) noise-cancelling level.
    Low = 0x03,
    /// Returned by the device when noise-cancelling hardware is not
    /// present (e.g. SoundLink II). Never sent *to* the device.
    Dne = 0xff,
}

impl NoiseCancelling {
    /// Decode the on-wire byte.
    pub fn from_u8(b: u8) -> Option<Self> {
        Some(match b {
            0x00 => Self::Off,
            0x01 => Self::High,
            0x03 => Self::Low,
            0xff => Self::Dne,
            _ => return None,
        })
    }
}

/// The volume of the active source and the top of the device's scale,
/// as `get_volume` and the volume notification report them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Volume {
    /// Current level, `0..=max`.
    pub level: u8,
    /// Top of the device's volume scale: 25 on a QC35 II, 31 on a QC
    /// Ultra, 100 on a SoundLink Color II.
    pub max: u8,
}

/// Noise cancelling of the NC 700 Headphones (`01 05`): a number of
/// steps instead of the QC35's off/low/high.
///
/// The device counts the other way round to the Bose Music app: the raw
/// step `0` is the strongest cancelling and the last step (`10` of 11)
/// is off. [`NoiseCancellingSteps::level`] gives the app's number, where
/// `0` is off and `10` is the strongest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoiseCancellingSteps {
    /// Number of steps the device offers (11 on the NC 700).
    pub steps: u8,
    /// Current raw step, `0..steps`; `0` is the strongest cancelling.
    pub raw: u8,
    /// The enable flag the device reports. The Bose Music app sends it
    /// as `1` for every step.
    pub enabled: bool,
}

impl NoiseCancellingSteps {
    /// The level as the Bose Music app shows it: `0` is off and
    /// `steps - 1` is the strongest.
    pub fn level(&self) -> u8 {
        self.steps.saturating_sub(1).saturating_sub(self.raw)
    }

    /// The raw step for an app level, or `None` if it is out of range.
    pub fn raw_for_level(steps: u8, level: u8) -> Option<u8> {
        (steps > 0 && level < steps).then(|| steps - 1 - level)
    }
}

/// A packet the device sent on its own, for example a button press
/// (`02 0c`) after [`crate::protocol::enable_notifications`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Notification {
    /// Function block.
    pub block: u8,
    /// Function inside the block.
    pub function: u8,
    /// Operator (`3` status, `4` error, `6` result, `7` processing).
    pub operator: u8,
    /// The payload.
    pub payload: Vec<u8>,
}

/// The NC 700's noise-cancelling favourites (`01 0f`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NoiseCancellingFavorites {
    /// Index of the favourite the device is on (`0..raw.len()`).
    pub selected: u8,
    /// The raw step of each favourite; see [`NoiseCancellingSteps`].
    pub raw: Vec<u8>,
}

impl NoiseCancellingFavorites {
    /// The favourites as the Bose Music app shows them, given the step
    /// count of the device.
    pub fn levels(&self, steps: u8) -> Vec<u8> {
        self.raw
            .iter()
            .map(|&r| steps.saturating_sub(1).saturating_sub(r))
            .collect()
    }
}

/// Auto-off timer in minutes. `Never` is a sentinel for "disabled";
/// the device returns `0` to mean "no auto-off".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum AutoOff {
    /// No auto-off.
    Never = 0,
    /// 5 minutes.
    Min5 = 5,
    /// 20 minutes.
    Min20 = 20,
    /// 40 minutes.
    Min40 = 40,
    /// 60 minutes.
    Min60 = 60,
    /// 180 minutes (3 hours).
    Min180 = 180,
    /// 1440 minutes (24 hours). Only on devices with the 3-byte
    /// auto-off layout (QC Ultra); the 1-byte layout cannot hold it.
    Min1440 = 1440,
}

impl AutoOff {
    /// Parse a CLI argument (`never`, `5`, `20`, …). Mirrors the C
    /// `do_set_auto_off` parser.
    pub fn from_arg(s: &str) -> Option<Self> {
        Some(match s {
            "never" => Self::Never,
            _ => match s.parse::<u16>().ok()? {
                5 => Self::Min5,
                20 => Self::Min20,
                40 => Self::Min40,
                60 => Self::Min60,
                180 => Self::Min180,
                1440 => Self::Min1440,
                _ => return None,
            },
        })
    }
}

/// Voice-prompt language. The Bose protocol packs the language code
/// in the lower 5 bits of the byte (with bit 5 carrying the
/// voice-prompts on/off flag, see [`crate::VP_ENABLE_BIT`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PromptLanguage {
    /// English.
    En = 0x21,
    /// French.
    Fr = 0x22,
    /// Italian.
    It = 0x23,
    /// German.
    De = 0x24,
    /// Spanish.
    Es = 0x26,
    /// Portuguese.
    Pt = 0x27,
    /// Chinese.
    Zh = 0x28,
    /// Korean.
    Ko = 0x29,
    /// Russian.
    Ru = 0x2a,
    /// Polish.
    Pl = 0x2b,
    /// Dutch.
    Nl = 0x2e,
    /// Japanese.
    Ja = 0x2f,
    /// Swedish.
    Sv = 0x32,
}

impl PromptLanguage {
    /// Parse a CLI argument (`en`, `fr`, …).
    pub fn from_arg(s: &str) -> Option<Self> {
        Some(match s {
            "en" => Self::En,
            "fr" => Self::Fr,
            "it" => Self::It,
            "de" => Self::De,
            "es" => Self::Es,
            "pt" => Self::Pt,
            "zh" => Self::Zh,
            "ko" => Self::Ko,
            "ru" => Self::Ru,
            "pl" => Self::Pl,
            "nl" => Self::Nl,
            "ja" => Self::Ja,
            "sv" => Self::Sv,
            _ => return None,
        })
    }

    /// Decode the on-wire byte. The Bose protocol masks the language
    /// in the lower 5 bits and uses bit 5 (`VP_ENABLE_BIT`) as the
    /// voice-prompts flag, so callers should AND the byte with
    /// [`VP_MASK`] before calling this.
    pub fn from_u8(b: u8) -> Option<Self> {
        Some(match b {
            0x21 => Self::En,
            0x22 => Self::Fr,
            0x23 => Self::It,
            0x24 => Self::De,
            0x26 => Self::Es,
            0x27 => Self::Pt,
            0x28 => Self::Zh,
            0x29 => Self::Ko,
            0x2a => Self::Ru,
            0x2b => Self::Pl,
            0x2e => Self::Nl,
            0x2f => Self::Ja,
            0x32 => Self::Sv,
            _ => return None,
        })
    }

    /// Decode the language of a prompt-language status byte as the
    /// device reports it, whatever its flag bits: only the low 5 bits
    /// are the language. A SoundLink Color II sets bit 7; a QC Ultra
    /// on firmware 1.6.7 reported `e1` (bits 7 and 6) in English and
    /// `a6` (bit 7) in Spanish. Bit 5 is the voice-prompts flag, which
    /// may be off.
    pub fn from_status_byte(b: u8) -> Option<Self> {
        Self::from_u8((b & LANGUAGE_CODE_MASK) | VP_ENABLE_BIT)
    }

    /// 2-letter canonical string for printing (`EN`, `FR`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::Fr => "FR",
            Self::It => "IT",
            Self::De => "DE",
            Self::Es => "ES",
            Self::Pt => "PT",
            Self::Zh => "ZH",
            Self::Ko => "KO",
            Self::Ru => "RU",
            Self::Pl => "PL",
            Self::Nl => "NL",
            Self::Ja => "JA",
            Self::Sv => "SV",
        }
    }
}

/// Pairing discoverability mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Pairing {
    /// Pairing discoverability off.
    Off = 0x00,
    /// Pairing discoverability on.
    On = 0x01,
}

impl Pairing {
    /// Parse a CLI argument (`off`, `on`).
    pub fn from_arg(s: &str) -> Option<Self> {
        Some(match s {
            "off" => Self::Off,
            "on" => Self::On,
            _ => return None,
        })
    }
}

/// Self-voice (sidetone) level. Mirrors `enum SelfVoice` in the
/// original C header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SelfVoice {
    /// Self-voice off (no sidetone).
    Off = 0x0,
    /// High self-voice level.
    High = 0x1,
    /// Medium self-voice level.
    Medium = 0x2,
    /// Low self-voice level.
    Low = 0x3,
}

impl SelfVoice {
    /// Decode the on-wire byte.
    pub fn from_u8(b: u8) -> Option<Self> {
        Some(match b {
            0x0 => Self::Off,
            0x1 => Self::High,
            0x2 => Self::Medium,
            0x3 => Self::Low,
            _ => return None,
        })
    }

    /// Parse a CLI argument (`off`, `high`, `medium`, `low`).
    pub fn from_arg(s: &str) -> Option<Self> {
        Some(match s {
            "off" => Self::Off,
            "high" => Self::High,
            "medium" => Self::Medium,
            "low" => Self::Low,
            _ => return None,
        })
    }
}

/// Media transport key. Mirrors the `xx` byte sent in the Bose
/// `send_media_key` packet (`05 03 05 01 0n`).
///
/// Named `Pause` because that's what the operator-facing CLI flag
/// calls it. On the wire `0x01` is "play/pause": a computer's player
/// toggles, but a SoundLink Color II (firmware 4.0.1) only resumes a
/// paused phone with it and does nothing while the phone plays
/// (2026-11-25). `0x02` ([`MediaKey::PauseOnly`]) is the pause there.
///
/// Works on the SoundLink Color II (4.0.1) and the QC35 II (4.8.1).
///
/// On the QC Ultra (1.6.7, captured 2026-10-07) `Next` works while the
/// phone is playing (PROCESSING `05 03 07 01 03`, then RESULT
/// `05 03 06 01 03`). `Pause` is answered with PROCESSING only and
/// never completes; after it every key returns the ERROR packet
/// `05 03 04 01 0c`, and the phone's own player controls stopped
/// responding too, until the phone reconnected. Do not send `Pause`
/// to a QC Ultra. Connecting the laptop does not cause the lock-up
/// (tested 2026-10-29).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MediaKey {
    /// Toggle play / pause (Bose wire byte 0x01). The CLI exposes
    /// this as `pause`; the actual effect is play↔pause.
    Pause = 0x01,
    /// Pause (Bose wire byte 0x02). On a SoundLink Color II (4.0.1) it
    /// paused a phone playing Spotify (2026-11-02 and 2026-11-25), but
    /// a computer's player saw nothing unless the speaker knew it was
    /// playing. Untested on a QC Ultra; refuse it there like `Pause`.
    PauseOnly = 0x02,
    /// Skip to next track.
    Next = 0x03,
    /// Skip to previous track.
    Previous = 0x04,
}

impl MediaKey {
    /// Parse a CLI argument (`pause`, `next`, `prev`).
    pub fn from_arg(s: &str) -> Option<Self> {
        Some(match s {
            "pause" => Self::Pause,
            "pause-only" => Self::PauseOnly,
            "next" => Self::Next,
            "prev" | "previous" => Self::Previous,
            _ => return None,
        })
    }
}

/// Per-device status byte returned by the paired-devices query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum DeviceStatus {
    /// Device is paired but not currently connected.
    Disconnected = 0x00,
    /// Device is connected to the headphone.
    Connected = 0x01,
    /// "This" device — the one the user is currently talking to.
    This = 0x03,
}

impl DeviceStatus {
    /// Decode the on-wire byte.
    pub fn from_u8(b: u8) -> Option<Self> {
        Some(match b {
            0x00 => Self::Disconnected,
            0x01 => Self::Connected,
            0x03 => Self::This,
            _ => return None,
        })
    }

    /// One-char CLI glyph (`!` for this, `*` for connected, ` `
    /// for disconnected).
    pub fn glyph(self) -> char {
        match self {
            Self::This => '!',
            Self::Connected => '*',
            Self::Disconnected => ' ',
        }
    }
}

/// Number of devices currently connected to the headphone's A2DP
/// sink. The byte has one bit per listed device, so "two devices" is
/// `0x03`; one device is `0x01`, or `0x02` when only the second listed
/// device is connected; `0x00` is none (a QC35 II, firmware 4.8.1, after
/// its only audio source was disconnected).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum DevicesConnected {
    /// No device has an audio link.
    Zero = 0x00,
    /// One device connected.
    One = 0x01,
    /// Two devices connected.
    Two = 0x03,
    /// The device returned an out-of-range byte.
    Unknown,
}

impl DevicesConnected {
    /// Decode the on-wire byte. Returns [`Self::Unknown`] for any
    /// out-of-range value (callers should treat as an error).
    pub fn from_u8(b: u8) -> Option<Self> {
        Some(match b {
            // `02` is the second listed device alone: the NC 700 sets one
            // bit per listed device (`03` when the phone and the laptop
            // are both connected, `02` after the phone was disconnected).
            0x00 => Self::Zero,
            0x01 | 0x02 => Self::One,
            0x03 => Self::Two,
            _ => return None,
        })
    }

    /// Numeric count for printing (`0`, `1` or `2`). Returns `None` for
    /// [`Self::Unknown`].
    pub fn count(self) -> Option<u8> {
        Some(match self {
            Self::Zero => 0,
            Self::One => 1,
            Self::Two => 2,
            Self::Unknown => return None,
        })
    }
}

/// A device in the paired-devices list.
///
/// Layout is fixed for FFI compatibility; the order matches the
/// original `struct Device`. The address, status, and name are
/// populated by [`crate::protocol::get_device_info`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// 6-byte Bluetooth device address, MSB first as the device
    /// emits it (i.e. the order is the opposite of how BlueZ's
    /// `bdaddr_t` stores bytes for some platforms).
    pub address: BdAddr,
    /// Connection status byte.
    pub status: DeviceStatus,
    /// UTF-8 / ASCII device name. Fixed-size to mirror the C struct.
    pub name: [u8; MAX_NAME_LEN],
    /// Number of valid bytes in `name` (always written by the
    /// library on a successful read; convenience for printing).
    pub name_len: usize,
}

/// Six-byte Bluetooth device address stored in **canonical** byte
/// order: `b[0]` is the most-significant byte of the address as
/// printed in "AA:BB:CC:DD:EE:FF" form. The Bose device emits
/// addresses in this same canonical order, so no byte swapping is
/// needed when round-tripping through the protocol. The historical
/// `reverse_ba2str` / `reverse_str2ba` names in the C codebase are
/// misleading: both functions operate on the canonical MSB-first
/// representation; the `reverse_` prefix refers to them being the
/// inverse of each other, not to any byte reversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct BdAddr {
    /// Six address bytes, MSB first.
    pub b: [u8; 6],
}

impl BdAddr {
    /// All-zero address (BDADDR_ANY equivalent).
    pub const ANY: Self = Self { b: [0; 6] };

    /// Build from a canonical "AA:BB:CC:DD:EE:FF" string. Returns
    /// `None` if the input is not a valid address.
    pub fn from_canonical(s: &str) -> Option<Self> {
        crate::address::parse_bdaddr(s)
    }
}

/// Maximum bytes for a Bose device name. Mirrors `MAX_NAME_LEN`.
pub const MAX_NAME_LEN: usize = 0x20;

/// Maximum number of devices in the paired-devices list. Mirrors
/// `MAX_NUM_DEVICES`.
pub const MAX_NUM_DEVICES: usize = 8;

/// Maximum payload size for `send_packet` / `init_connection` garbage
/// reads. Mirrors `MAX_BT_PACK_LEN`.
pub const MAX_BT_PACK_LEN: usize = 0x1000;

/// Length of the firmware-version string buffer including the
/// trailing NUL. Mirrors `VER_STR_LEN`.
pub const VER_STR_LEN: usize = 6;

/// Maximum bytes for the serial-number buffer including NUL.
/// Mirrors `MAX_SERIAL_SIZE`.
pub const MAX_SERIAL_SIZE: usize = 0x100;

/// RFCOMM channel the Bose Connect service listens on. Mirrors
/// `BOSE_CHANNEL`.
pub const BOSE_CHANNEL: u8 = 8;

/// Channels tried, in order, when the connection on
/// [`BOSE_CHANNEL`] is refused. The QC Ultra Headphones expose the
/// same protocol on the serial-port channels 2 and 1, one client each;
/// the phone's Bose app holds one of them, whichever it got first
/// (observed on firmware 1.6.7, 2026-10-07).
pub const BOSE_FALLBACK_CHANNELS: [u8; 2] = [2, 1];

/// Maximum number of audio-mode slots on devices with audio modes.
/// The QC Ultra answers slots 0..=9 and returns an error for slot 10;
/// the QC45 answers slots 0..=3 and returns an error from slot 4 on.
pub const MAX_AUDIO_MODES: u8 = 10;

/// Bitmask for the voice-prompt language bits of the prompt-language
/// response byte (low 5 bits hold the language, bit 7 is an echo
/// status flag). Mirrors `VP_MASK`.
pub const VP_MASK: u8 = 0x7f;

/// Low 5 bits of the prompt-language byte: the language code.
pub const LANGUAGE_CODE_MASK: u8 = 0x1f;

/// Bit that, when set, indicates "voice-prompts on" in the
/// prompt-language response byte (bit 5). Mirrors `VP_ENABLE_BIT`.
pub const VP_ENABLE_BIT: u8 = 0x20;

/// Device IDs known to support hardware noise-cancelling. Mirrors
/// the `NOISE_CANCELLING_*` macros in `based.c`.
pub(crate) const NOISE_CANCELLING_14: u16 = 0x4014;
/// Device ID 0x4020 — QC35 II series. Mirrors `NOISE_CANCELLING_20`.
pub(crate) const NOISE_CANCELLING_20: u16 = 0x4020;
/// Device ID 0x400c — SoundLink II? Mirrors `NOISE_CANCELLING_0C`.
pub(crate) const NOISE_CANCELLING_0C: u16 = 0x400c;
/// Device ID 0x400d — Bose SoundLink Color II.
pub(crate) const SOUNDLINK_COLOR_II: u16 = 0x400d;
/// Device ID 0x4066 — Bose QC Ultra Headphones.
pub(crate) const QC_ULTRA_HEADPHONES: u16 = 0x4066;
/// Device ID 0x4039 — Bose QuietComfort 45 headphones.
pub(crate) const QC45_HEADPHONES: u16 = 0x4039;
/// Device ID 0x4024 — Bose NC 700 Headphones (`goodyear`).
pub(crate) const NC700_HEADPHONES: u16 = 0x4024;

/// `CN_BASE_PACK_LEN + MAX_NAME_LEN - 1` — the worst-case length of
/// a `SET_NAME` packet (4-byte prefix plus 31 name bytes). Re-exported
/// here so any drift in the constants above shows up as a compile
/// error at the definition site.
pub const MAX_NAME_PACK_LEN_HELPER: usize = 4 + MAX_NAME_LEN - 1;

/// Equalizer band of the QC Ultra and the QC45 (`01 07`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EqBand {
    /// Bass.
    Bass = 0x00,
    /// Mid.
    Mid = 0x01,
    /// Treble.
    Treble = 0x02,
}

impl EqBand {
    /// Decode the band byte of an equalizer reply.
    pub fn from_u8(b: u8) -> Option<Self> {
        Some(match b {
            0x00 => Self::Bass,
            0x01 => Self::Mid,
            0x02 => Self::Treble,
            _ => return None,
        })
    }
}

/// One equalizer band as the device reports it: its range and current
/// value. The QC Ultra (1.6.7) reports `-10..=10` for every band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EqualizerBand {
    /// Which band.
    pub band: EqBand,
    /// Lowest accepted value.
    pub min: i8,
    /// Highest accepted value.
    pub max: i8,
    /// Current value.
    pub value: i8,
}

/// Immersive (spatial) audio of the QC Ultra (`05 0f`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ImmersiveAudio {
    /// Off.
    Off = 0x00,
    /// "Still" (Bose app in Spanish: "Fijo"): the sound stays in front
    /// of the listener when the head turns.
    Still = 0x01,
    /// "Motion" ("Movimiento"): the sound follows the head.
    Motion = 0x02,
}

impl ImmersiveAudio {
    /// Decode the setting byte.
    pub fn from_u8(b: u8) -> Option<Self> {
        Some(match b {
            0x00 => Self::Off,
            0x01 => Self::Still,
            0x02 => Self::Motion,
            _ => return None,
        })
    }
}

/// One audio-mode slot of the QC Ultra (`1f 06`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioModeSlot {
    /// Slot index.
    pub index: u8,
    /// Whether the slot holds a user's mode (or is free for one). The
    /// built-in modes cannot be changed.
    pub editable: bool,
    /// The stored mode, or `None` if the slot is free.
    pub mode: Option<AudioModeSettings>,
}

/// Settings of an audio mode of the QC Ultra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioModeSettings {
    /// Name, 1 to 31 bytes.
    pub name: String,
    /// Bytes 1 and 2 of the slot, different in every built-in mode.
    /// `00 00` works for a new mode; keep them when changing a mode.
    pub prompt: [u8; 2],
    /// Noise cancelling, `0` (hears the surroundings) to `10`
    /// (strongest).
    pub noise_cancelling: u8,
    /// Immersive audio.
    pub immersive_audio: ImmersiveAudio,
    /// Wind block. The device only keeps it with the strongest noise
    /// cancelling.
    pub wind_block: bool,
}

/// Party mode of a SoundLink Color II (`04 0b`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PartyMode {
    /// Not joined to another speaker.
    Off = 0x00,
    /// Joined; both speakers play both channels.
    Party = 0x01,
    /// Joined; the speaker that was asked plays the left channel and
    /// the other one the right channel.
    Stereo = 0x02,
}

impl PartyMode {
    /// Decode the mode byte.
    pub fn from_u8(b: u8) -> Option<Self> {
        Some(match b {
            0x00 => Self::Off,
            0x01 => Self::Party,
            0x02 => Self::Stereo,
            _ => return None,
        })
    }
}

/// Action of the shortcut (`01 09`): touch and hold the volume strip of
/// the QC Ultra's right earcup, or press and hold the QC45's button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ShortcutAction {
    /// Start the phone's voice assistant.
    VoiceAssistant = 0x01,
    /// Announce the battery level.
    BatteryLevel = 0x03,
    /// Spotify Tap.
    Spotify = 0x10,
    /// Turn the voice assistant's wake word on or off (NC 700).
    ToggleWakeWord = 0x07,
    /// Cycle the immersive-audio setting.
    ImmersiveAudio = 0x13,
    /// Shortcut turned off. When the app turns it back on, the device
    /// reports [`ShortcutAction::BatteryLevel`] whatever it was before.
    Off = 0x0e,
}

impl ShortcutAction {
    /// Decode the action byte.
    pub fn from_u8(b: u8) -> Option<Self> {
        Some(match b {
            0x01 => Self::VoiceAssistant,
            0x03 => Self::BatteryLevel,
            0x10 => Self::Spotify,
            0x07 => Self::ToggleWakeWord,
            0x13 => Self::ImmersiveAudio,
            0x0e => Self::Off,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_language_from_status_byte_ignores_the_flag_bits() {
        // QC Ultra, firmware 1.6.7: bits 7 and 6 set, English.
        assert_eq!(
            PromptLanguage::from_status_byte(0xe1),
            Some(PromptLanguage::En)
        );
        // QC Ultra, firmware 1.6.7, Spanish; and with bit 6 as well.
        assert_eq!(
            PromptLanguage::from_status_byte(0xa6),
            Some(PromptLanguage::Es)
        );
        assert_eq!(
            PromptLanguage::from_status_byte(0xe6),
            Some(PromptLanguage::Es)
        );
        // Voice prompts off.
        assert_eq!(
            PromptLanguage::from_status_byte(0x06),
            Some(PromptLanguage::Es)
        );
        // Plain QC35 byte, and a code with no language.
        assert_eq!(
            PromptLanguage::from_status_byte(PromptLanguage::Sv as u8),
            Some(PromptLanguage::Sv)
        );
        assert_eq!(PromptLanguage::from_status_byte(0x25), None);
    }
}

/// Play state of the music source, from the device's `05 04` packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PlayState {
    /// `00`: stopped, or the source tells the device nothing (a
    /// computer without an AVRCP media player, for example).
    #[default]
    Stopped,
    /// `01`.
    Playing,
    /// `02`.
    Paused,
    /// A value not seen on a device yet.
    Other(u8),
}

impl From<u8> for PlayState {
    fn from(raw: u8) -> Self {
        match raw {
            0x00 => Self::Stopped,
            0x01 => Self::Playing,
            0x02 => Self::Paused,
            other => Self::Other(other),
        }
    }
}

/// What the music source plays now, as the device knows it
/// ([`crate::protocol::get_music_status`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MusicStatus {
    /// Playing, paused or stopped.
    pub state: PlayState,
    /// Seconds into the track when the device answered; `None` when
    /// the source does not report it (`ffff`).
    pub position: Option<u16>,
    /// Track title, when the source sends metadata.
    pub title: Option<String>,
    /// Artist.
    pub artist: Option<String>,
    /// Album.
    pub album: Option<String>,
}
