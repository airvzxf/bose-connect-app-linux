//! # bose-connect
//!
//! Rust library for controlling Bose Bluetooth headphones over
//! RFCOMM (the reverse-engineered Bose Connect protocol).
//!
//! Two surfaces are exposed:
//!
//! 1. **Pure-Rust API** for application developers — see the
//!    [`protocol`] and [`types`] modules. The recommended entry
//!    point is [`BoseDevice`]: it owns a [`Connection`] and runs
//!    the init handshake, so callers don't have to manage socket
//!    lifetimes themselves.
//!
//! 2. **C ABI** for FFI consumers — see the [`ffi`] module. The
//!    generated `bose_connect.h` header (built by `cbindgen` from
//!    `cbindgen.toml`) is the canonical declaration. C/C++ projects
//!    link against `libbose_connect.so`; Python/Ruby/Go consumers
//!    use their language's C-FFI shim.
//!
//! ## Wire protocol fidelity
//!
//! Every public function in this crate that has a counterpart in the
//! original `library/based.c` preserves its packet byte sequences and
//! short-read / short-write semantics verbatim.
//! If the original code sends `[0x01, 0x02, 0x02, ANY]`, the Rust code
//! sends exactly the same bytes in the same order.
//!
//! The media / volume / addressing commands (`set_volume`,
//! `send_media_key`, `active_device`, `device_bd_addr`) have no C
//! counterpart. Their packets come from `docs/protocol.md` and from live
//! captures against a Bose SoundLink Color II (firmware 4.0.1).
//!
//! Replies are the exception: they are parsed from their own
//! length header instead of fixed-size ACKs, so the variable-length
//! payloads of the QC Ultra Headphones are accepted. The audio-mode
//! functions have no C counterpart; see the "Block 1f: audio modes"
//! section of `docs/protocol.md`.
//!
//! ## Quick start
//!
//! ```no_run
//! use bose_connect::{BoseDevice, PromptLanguage};
//!
//! let mut device = BoseDevice::open("AA:BB:CC:DD:EE:FF").unwrap();
//! println!("Battery: {}%", device.battery_level().unwrap());
//! device.set_language_keep_voice_prompts(PromptLanguage::En).unwrap();
//! ```

#![warn(missing_docs)]
#![warn(rust_2018_idioms)]
#![warn(unreachable_pub)]

pub mod address;
pub mod audio_state;
pub mod connection;
pub mod error;
pub mod io;
pub mod profile;
pub mod protocol;
pub mod types;
pub mod util;

#[cfg(feature = "ffi")]
pub mod ffi;

pub use crate::audio_state::AudioState;
pub use crate::connection::Connection;
pub use crate::error::{BoseError, BoseResult};
pub use crate::io::BoseIo;
pub use crate::profile::{Feature, Profile, Support};
pub use crate::protocol::{
    enable_notifications, get_active_device, get_audio_mode, get_audio_mode_name,
    get_audio_mode_slot, get_audio_modes, get_auto_answer_calls, get_auto_play_pause,
    get_battery_level, get_battery_prompt, get_device_bd_addr, get_device_id, get_device_info,
    get_device_status, get_equalizer, get_firmware_version, get_immersive_audio,
    get_motion_auto_off, get_music_status, get_noise_cancelling_favorites,
    get_noise_cancelling_steps, get_paired_device, get_paired_devices, get_pairing, get_party_mode,
    get_remember_audio_mode, get_remember_noise_cancelling, get_self_voice, get_serial_number,
    get_shortcut, get_volume, has_audio_modes, has_auto_answer, has_auto_play_pause,
    has_battery_prompt, has_custom_audio_modes, has_equalizer, has_immersive_audio,
    has_nc_settings, has_noise_cancelling, has_noise_cancelling_steps, has_pairing_toggle,
    has_party_mode, has_self_voice, has_shortcut, join_party, read_notification, reset_audio_mode,
    send_media_key, set_audio_mode, set_auto_answer_calls, set_auto_off, set_auto_play_pause,
    set_battery_prompt, set_equalizer_band, set_immersive_audio, set_language_keep_prompts,
    set_motion_auto_off, set_name, set_noise_cancelling, set_noise_cancelling_favorites,
    set_noise_cancelling_level, set_pairing, set_party_mode, set_prompt_language,
    set_remember_audio_mode, set_remember_noise_cancelling, set_self_voice, set_shortcut,
    set_shortcut_event, set_voice_prompts, set_volume, shortcut_event, take_volume_change,
    write_audio_mode, DeviceStatusReport, PairedDevice, PairedDevices,
};
pub use crate::types::{
    AudioModeSettings, AudioModeSlot, AutoOff, BdAddr, Device as DeviceInfo, DeviceStatus,
    DevicesConnected, EqBand, EqualizerBand, ImmersiveAudio, MediaKey, MusicStatus,
    NoiseCancelling, NoiseCancellingFavorites, NoiseCancellingSteps, Notification, Pairing,
    PartyMode, PlayState, PromptLanguage, SelfVoice, ShortcutAction, Volume, BOSE_CHANNEL,
    BOSE_FALLBACK_CHANNELS, LANGUAGE_CODE_MASK, MAX_AUDIO_MODES, MAX_BT_PACK_LEN, MAX_NAME_LEN,
    MAX_NUM_DEVICES, MAX_SERIAL_SIZE, VER_STR_LEN, VP_ENABLE_BIT, VP_MASK,
};

/// High-level driver: owns a `Connection` and exposes every
/// protocol command as a method. This is the recommended entry
/// point for Rust callers — it runs `init_connection` exactly once
/// at construction time and closes the socket on drop.
///
/// Named `BoseDevice` (rather than `Device`) to leave room for
/// [`crate::types::Device`] (the wire-format struct returned by
/// `get_device_info`) to also be re-exported under its natural
/// name in the future.
#[derive(Debug)]
pub struct BoseDevice {
    conn: Connection,
}

impl BoseDevice {
    /// Open a new connection to `address` and run the protocol
    /// handshake.
    ///
    /// # Errors
    ///
    /// Returns [`BoseError::InvalidAddress`] if `address` is not a
    /// canonical "AA:BB:CC:DD:EE:FF" string, or any of the socket
    /// / handshake errors on transport failure.
    pub fn open(address: &str) -> BoseResult<Self> {
        Ok(Self {
            conn: Connection::open(address)?,
        })
    }

    /// Same as [`BoseDevice::open`], on a fixed RFCOMM `channel`
    /// instead of the automatic channel selection.
    pub fn open_channel(address: &str, channel: u8) -> BoseResult<Self> {
        Ok(Self {
            conn: Connection::open_channel(address, channel)?,
        })
    }

    /// Borrow the underlying [`Connection`]. Most callers will not
    /// need this; the methods on [`BoseDevice`] cover the entire
    /// protocol surface. It exists for FFI shims and tests that
    /// need direct socket access.
    pub fn connection(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Fetch the device id and index revision.
    pub fn device_id(&mut self) -> BoseResult<(u16, u8)> {
        get_device_id(&mut self.conn)
    }

    /// Fetch the firmware version string (5 ASCII chars).
    pub fn firmware_version(&mut self) -> BoseResult<String> {
        get_firmware_version(&mut self.conn)
    }

    /// Fetch the serial number string.
    pub fn serial_number(&mut self) -> BoseResult<String> {
        get_serial_number(&mut self.conn)
    }

    /// Fetch the battery level (0..=100).
    pub fn battery_level(&mut self) -> BoseResult<u8> {
        get_battery_level(&mut self.conn)
    }

    /// Fetch the full device status (name, language, auto-off,
    /// noise-cancelling level).
    pub fn device_status(&mut self) -> BoseResult<DeviceStatusReport> {
        get_device_status(&mut self.conn)
    }

    /// Fetch the paired-devices list.
    pub fn paired_devices(&mut self) -> BoseResult<PairedDevices> {
        get_paired_devices(&mut self.conn)
    }

    /// Fetch info for a single paired device.
    pub fn device_info(&mut self, address: BdAddr) -> BoseResult<DeviceInfo> {
        get_device_info(&mut self.conn, address)
    }

    /// Same as [`BoseDevice::device_info`], also returning the product
    /// id when the paired device is a Bose device.
    pub fn paired_device(&mut self, address: BdAddr) -> BoseResult<PairedDevice> {
        get_paired_device(&mut self.conn, address)
    }

    /// Change the device name. `name` must be at most
    /// [`MAX_NAME_LEN`] - 1 (31) ASCII chars.
    pub fn set_name(&mut self, name: &str) -> BoseResult<()> {
        set_name(&mut self.conn, name)
    }

    /// Set the prompt language. The byte carries both the
    /// language code (low 5 bits) and the voice-prompts on/off
    /// flag (`VP_ENABLE_BIT`, bit 5). For the convenience helpers
    /// see [`BoseDevice::set_voice_prompts`] and
    /// [`BoseDevice::set_language_keep_voice_prompts`].
    pub fn set_prompt_language(&mut self, language_byte: u8) -> BoseResult<()> {
        set_prompt_language(&mut self.conn, language_byte)
    }

    /// Set the prompt language while preserving the current
    /// voice-prompts on/off state and the other bits of the byte. The
    /// QC Ultra also keeps its battery prompt.
    pub fn set_language_keep_voice_prompts(&mut self, language: PromptLanguage) -> BoseResult<()> {
        let (device_id, _) = self.device_id()?;
        if has_battery_prompt(device_id) {
            return set_language_keep_prompts(&mut self.conn, language);
        }
        let status = self.device_status()?;
        self.set_prompt_language(crate::protocol::language_byte(status.language, language))
    }

    /// Toggle voice prompts without changing the language.
    pub fn set_voice_prompts(&mut self, on: bool) -> BoseResult<()> {
        set_voice_prompts(&mut self.conn, on)
    }

    /// Change the auto-off timer.
    pub fn set_auto_off(&mut self, minutes: AutoOff) -> BoseResult<()> {
        set_auto_off(&mut self.conn, minutes)
    }

    /// Change the noise-cancelling level.
    pub fn set_noise_cancelling(&mut self, level: NoiseCancelling) -> BoseResult<()> {
        set_noise_cancelling(&mut self.conn, level)
    }

    /// Read the NC 700 noise cancelling (`01 05`).
    pub fn noise_cancelling_steps(&mut self) -> BoseResult<NoiseCancellingSteps> {
        get_noise_cancelling_steps(&mut self.conn)
    }

    /// Set the NC 700 noise cancelling to an app level (`0` off, `10`
    /// strongest).
    pub fn set_noise_cancelling_level(&mut self, level: u8) -> BoseResult<()> {
        set_noise_cancelling_level(&mut self.conn, level)
    }

    /// Subscribe to notifications of function blocks, see
    /// [`enable_notifications`].
    pub fn enable_notifications(&mut self, blocks: &[u8]) -> BoseResult<()> {
        enable_notifications(&mut self.conn, blocks)
    }

    /// Wait up to a second for one packet the device sends on its own.
    pub fn read_notification(&mut self) -> BoseResult<Option<Notification>> {
        read_notification(&mut self.conn)
    }

    /// The newest volume the device sent by itself since the last
    /// request, see [`take_volume_change`]. Does not wait.
    pub fn take_volume_change(&mut self) -> BoseResult<Option<Volume>> {
        take_volume_change(&mut self.conn)
    }

    /// Whether the device is in pairing mode.
    pub fn pairing(&mut self) -> BoseResult<bool> {
        get_pairing(&mut self.conn)
    }

    /// Toggle pairing discoverability.
    pub fn set_pairing(&mut self, on: bool) -> BoseResult<()> {
        set_pairing(&mut self.conn, if on { Pairing::On } else { Pairing::Off })
    }

    /// Fetch the current audio-mode index (QC Ultra, QC45).
    pub fn audio_mode(&mut self) -> BoseResult<u8> {
        get_audio_mode(&mut self.conn)
    }

    /// Fetch every configured audio mode as `(index, name)`.
    pub fn audio_modes(&mut self) -> BoseResult<Vec<(u8, String)>> {
        get_audio_modes(&mut self.conn)
    }

    /// Switch to the audio mode in slot `index`.
    pub fn set_audio_mode(&mut self, index: u8) -> BoseResult<()> {
        set_audio_mode(&mut self.conn, index)
    }

    /// Fetch everything stored in audio-mode slot `index` (QC Ultra).
    pub fn audio_mode_slot(&mut self, index: u8) -> BoseResult<AudioModeSlot> {
        get_audio_mode_slot(&mut self.conn, index)
    }

    /// Create or replace the custom audio mode in slot `index` (QC Ultra).
    pub fn write_audio_mode(&mut self, index: u8, mode: &AudioModeSettings) -> BoseResult<()> {
        write_audio_mode(&mut self.conn, index, mode)
    }

    /// Delete the custom audio mode in slot `index` (QC Ultra).
    pub fn reset_audio_mode(&mut self, index: u8) -> BoseResult<()> {
        reset_audio_mode(&mut self.conn, index)
    }

    /// Fetch the self-voice (sidetone) level.
    pub fn self_voice(&mut self) -> BoseResult<SelfVoice> {
        get_self_voice(&mut self.conn)
    }

    /// Set the self-voice (sidetone) level.
    pub fn set_self_voice(&mut self, level: SelfVoice) -> BoseResult<()> {
        set_self_voice(&mut self.conn, level)
    }

    /// Set the device's local volume level. Returns the top of the
    /// device's volume scale (25 on a QC35 II, 31 on a QC Ultra, 100
    /// on a SoundLink Color II, which accepts at most 99). An
    /// out-of-range level fails with [`BoseError::DeviceError`], or
    /// [`BoseError::UnconfirmedValue`] on a device that clamps it.
    pub fn set_volume(&mut self, level: u8) -> BoseResult<u8> {
        set_volume(&mut self.conn, level)
    }

    /// Read the volume of the active source and the top of the device's
    /// scale. Fails with [`BoseError::DeviceError`] when no source is
    /// connected: each source has its own volume.
    pub fn volume(&mut self) -> BoseResult<Volume> {
        get_volume(&mut self.conn)
    }

    /// Send a media key (pause toggle, next, previous). The `pause`
    /// variant is a play↔pause toggle on the Bose wire.
    pub fn send_media_key(&mut self, key: MediaKey) -> BoseResult<()> {
        send_media_key(&mut self.conn, key)
    }

    /// What the music source plays now: play state, position and,
    /// when the source sends them, title, artist and album. See
    /// [`get_music_status`].
    pub fn music_status(&mut self) -> BoseResult<MusicStatus> {
        get_music_status(&mut self.conn)
    }

    /// Fetch the BT address of the device currently feeding audio to
    /// the speaker's A2DP sink. Returns
    /// [`BoseError::AckMismatch`] if no source is connected.
    pub fn active_device(&mut self) -> BoseResult<BdAddr> {
        get_active_device(&mut self.conn)
    }

    /// Fetch the speaker's *own* Bluetooth address. Useful when more
    /// than one speaker is paired and you need to disambiguate which
    /// physical device a given socket is bound to.
    pub fn device_bd_addr(&mut self) -> BoseResult<BdAddr> {
        get_device_bd_addr(&mut self.conn)
    }

    /// Connect to a paired device.
    pub fn connect_device(&mut self, address: BdAddr) -> BoseResult<()> {
        protocol::connect_device(&mut self.conn, address)
    }

    /// Disconnect a paired device.
    pub fn disconnect_device(&mut self, address: BdAddr) -> BoseResult<()> {
        protocol::disconnect_device(&mut self.conn, address)
    }

    /// Join the speaker `peer` to this one (party mode), with `source`
    /// as the music source (SoundLink Color II).
    pub fn join_party(&mut self, peer: BdAddr, source: BdAddr) -> BoseResult<()> {
        join_party(&mut self.conn, peer, source)
    }

    /// Separate the speaker `peer` from this one, ending party or
    /// stereo mode. The same request as [`BoseDevice::disconnect_device`].
    pub fn leave_party(&mut self, peer: BdAddr) -> BoseResult<()> {
        protocol::disconnect_device(&mut self.conn, peer)
    }

    /// Party mode: off, party or stereo (SoundLink Color II).
    pub fn party_mode(&mut self) -> BoseResult<PartyMode> {
        get_party_mode(&mut self.conn)
    }

    /// Switch two joined speakers between party and stereo mode.
    pub fn set_party_mode(&mut self, mode: PartyMode) -> BoseResult<()> {
        set_party_mode(&mut self.conn, mode)
    }

    /// Remove a paired device from the pairing list.
    pub fn remove_device(&mut self, address: BdAddr) -> BoseResult<()> {
        protocol::remove_device(&mut self.conn, address)
    }

    /// Whether the battery level is announced at power-on (QC Ultra).
    pub fn battery_prompt(&mut self) -> BoseResult<bool> {
        get_battery_prompt(&mut self.conn)
    }

    /// Turn the battery-level prompt at power-on on or off (QC Ultra).
    pub fn set_battery_prompt(&mut self, on: bool) -> BoseResult<()> {
        set_battery_prompt(&mut self.conn, on)
    }

    /// Equalizer bands with their ranges (QC Ultra, QC45).
    pub fn equalizer(&mut self) -> BoseResult<Vec<EqualizerBand>> {
        get_equalizer(&mut self.conn)
    }

    /// Set one equalizer band (QC Ultra, QC45). Values outside the range the
    /// device reports are refused before anything is sent.
    pub fn set_equalizer_band(&mut self, band: EqBand, value: i8) -> BoseResult<()> {
        set_equalizer_band(&mut self.conn, band, value)
    }

    /// Immersive-audio setting (QC Ultra).
    pub fn immersive_audio(&mut self) -> BoseResult<ImmersiveAudio> {
        get_immersive_audio(&mut self.conn)
    }

    /// Change the immersive-audio setting (QC Ultra).
    pub fn set_immersive_audio(&mut self, setting: ImmersiveAudio) -> BoseResult<()> {
        set_immersive_audio(&mut self.conn, setting)
    }

    /// Whether playback pauses and resumes with on-head detection (QC
    /// Ultra).
    pub fn auto_play_pause(&mut self) -> BoseResult<bool> {
        get_auto_play_pause(&mut self.conn)
    }

    /// Turn automatic play/pause on or off (QC Ultra).
    pub fn set_auto_play_pause(&mut self, on: bool) -> BoseResult<()> {
        set_auto_play_pause(&mut self.conn, on)
    }

    /// Whether calls are answered by putting the headphones on (QC
    /// Ultra).
    pub fn auto_answer_calls(&mut self) -> BoseResult<bool> {
        get_auto_answer_calls(&mut self.conn)
    }

    /// Turn automatic call answering on or off (QC Ultra).
    pub fn set_auto_answer_calls(&mut self, on: bool) -> BoseResult<()> {
        set_auto_answer_calls(&mut self.conn, on)
    }

    /// Whether the headphones start in the last audio mode used (QC
    /// Ultra, QC45).
    pub fn remember_audio_mode(&mut self) -> BoseResult<bool> {
        get_remember_audio_mode(&mut self.conn)
    }

    /// Turn "remember my mode" on or off (QC Ultra, QC45).
    pub fn set_remember_audio_mode(&mut self, on: bool) -> BoseResult<()> {
        set_remember_audio_mode(&mut self.conn, on)
    }

    /// Shortcut action of the right earcup (QC Ultra, QC45).
    pub fn shortcut(&mut self) -> BoseResult<ShortcutAction> {
        get_shortcut(&mut self.conn)
    }

    /// Change the shortcut action (QC Ultra, QC45).
    pub fn set_shortcut(&mut self, action: ShortcutAction) -> BoseResult<()> {
        set_shortcut(&mut self.conn, action)
    }

    /// Change the shortcut action with the device's own event byte, see
    /// [`shortcut_event`] (the NC 700 uses `05`).
    pub fn set_shortcut_event(&mut self, event: u8, action: ShortcutAction) -> BoseResult<()> {
        set_shortcut_event(&mut self.conn, event, action)
    }

    /// Whether the NC 700 starts at its last noise-cancelling step.
    pub fn remember_noise_cancelling(&mut self) -> BoseResult<bool> {
        get_remember_noise_cancelling(&mut self.conn)
    }

    /// Turn "remember my last setting" on or off (NC 700).
    pub fn set_remember_noise_cancelling(&mut self, on: bool) -> BoseResult<()> {
        set_remember_noise_cancelling(&mut self.conn, on)
    }

    /// Whether the NC 700 switches off after an hour without motion.
    pub fn motion_auto_off(&mut self) -> BoseResult<bool> {
        get_motion_auto_off(&mut self.conn)
    }

    /// Turn the NC 700 motion auto-off on or off.
    pub fn set_motion_auto_off(&mut self, on: bool) -> BoseResult<()> {
        set_motion_auto_off(&mut self.conn, on)
    }

    /// The NC 700 noise-cancelling favourites.
    pub fn noise_cancelling_favorites(&mut self) -> BoseResult<NoiseCancellingFavorites> {
        get_noise_cancelling_favorites(&mut self.conn)
    }

    /// Set the NC 700 favourites to app levels (`0` off, `10` strongest).
    pub fn set_noise_cancelling_favorites(&mut self, levels: &[u8]) -> BoseResult<()> {
        set_noise_cancelling_favorites(&mut self.conn, levels)
    }
}
