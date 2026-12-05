//! Abstract device service.
//!
//! Two implementations:
//!
//!   - [`RealService`] — RFCOMM against a real `BoseDevice`.
//!   - [`MockService`]  — in-process [`crate::transport`] state.
//!
//! The trait is **sync** so the GUI can dispatch every command
//! through a single `Component::worker`. The real implementation
//! internally hops onto a dedicated thread for the actual socket
//! I/O, so it never blocks the GTK main loop.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use parking_lot::Mutex;

use bose_connect::types::Device as DeviceInfo;
use bose_connect::{
    AudioModeSettings, AudioModeSlot, AutoOff as AutoOffWire, BdAddr, BoseDevice, BoseError,
    BoseResult, DeviceStatus, DeviceStatusReport, Feature, NoiseCancelling, PairedDevice,
    PairedDevices, PartyMode, PromptLanguage, SelfVoice, Support,
};

use crate::services::bluetooth::PairedBose;
use crate::transport::{self, MockHandle};

/// Whether the window shows a feature of the device, from its
/// profile and the "experimental features" preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    /// The product does not have it, or nobody has tested it and the
    /// preference is off.
    Hidden,
    /// Tested on this product.
    Shown,
    /// Nobody has tested it on this product; shown because the
    /// preference is on.
    Experimental,
}

impl Availability {
    /// The availability of `feature` on the product `device_id`.
    pub fn of(device_id: u16, feature: Feature, experimental: bool) -> Self {
        match bose_connect::profile::support(device_id, feature) {
            Support::Supported => Self::Shown,
            Support::Unknown if experimental => Self::Experimental,
            Support::Unknown | Support::Unsupported => Self::Hidden,
        }
    }

    /// Whether the window shows it, tested or not.
    pub fn is_shown(self) -> bool {
        self != Self::Hidden
    }
}

/// Per-device capability table derived from the device id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capability {
    pub noise_cancelling: Availability,
    pub self_voice: Availability,
    pub pairing_toggle: Availability,
    /// Party and stereo mode with a second speaker (SoundLink Color II).
    pub party_mode: Availability,
    /// Audio modes the user creates (QC Ultra).
    pub audio_modes: Availability,
}

impl Capability {
    /// Whether the "Experimental" group has rows: noise cancelling,
    /// self voice and the pairing toggle go there when untested. Party
    /// and audio modes keep their own groups, so they do not count.
    pub fn has_experimental_group(&self) -> bool {
        [self.noise_cancelling, self.self_voice, self.pairing_toggle]
            .contains(&Availability::Experimental)
    }
}

/// The audio modes of a device with custom ones (QC Ultra).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioModes {
    /// Slot of the mode in use.
    pub current: u8,
    /// Every slot, the free ones included.
    pub slots: Vec<AudioModeSlot>,
}

impl AudioModes {
    /// The first slot a new mode can use.
    pub fn free_slot(&self) -> Option<u8> {
        self.slots
            .iter()
            .find(|slot| slot.editable && slot.mode.is_none())
            .map(|slot| slot.index)
    }
}

/// Snapshot of the device's identity and current state.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceSnapshot {
    pub address: BdAddr,
    pub name: String,
    pub firmware: String,
    pub serial: String,
    pub device_id: u16,
    pub battery: u8,
    pub status: DeviceStatusReport,
    pub paired: PairedDevices,
    pub devices: Vec<DeviceInfo>,
    /// The product id of each paired Bose device in `devices`;
    /// phones and computers have none.
    pub products: HashMap<BdAddr, u16>,
    pub capabilities: Capability,
    /// Volume of the active source and the top of the device's scale;
    /// `None` when the device has no source or does not answer.
    pub volume: Option<bose_connect::Volume>,
    pub active_device: Option<BdAddr>,
    pub device_bd_addr: Option<BdAddr>,
    /// How BlueZ sees the audio link to this computer; `None` when
    /// unknown (simulated device, or BlueZ not reachable).
    pub audio: Option<bose_connect::AudioState>,
    /// Party mode; `None` on devices without it, or when the device
    /// did not answer.
    pub party_mode: Option<PartyMode>,
    /// Self-voice level; `None` on devices without it, or when the
    /// device did not answer.
    pub self_voice: Option<SelfVoice>,
    /// Whether the device is in pairing mode; `None` on devices without
    /// the switch, or when the device did not answer.
    pub pairing: Option<bool>,
    /// Audio modes; `None` on devices without custom ones, or when the
    /// device did not answer.
    pub audio_modes: Option<AudioModes>,
    /// Sample rate of the SBC audio link from this computer, when
    /// there is one.
    pub audio_rate: Option<u32>,
    /// Whether an AVRCP media player for this computer is registered
    /// with BlueZ; `None` unless the device is a SoundLink Color II
    /// and this computer is its active source.
    pub avrcp_player: Option<crate::services::mpris::AvrcpPlayer>,
}

/// Concrete boxed service.
pub type DynDeviceService = Arc<dyn DeviceService>;

/// Where the music the device plays comes from, for the playback
/// controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicSource {
    /// A media player on this computer, by MPRIS bus name.
    Computer(String),
    /// Another source (a phone): known and controlled through the
    /// device.
    Device,
}

/// What plays now, from the device (`05 02`) or from this computer's
/// media player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlaying {
    pub source: MusicSource,
    pub state: bose_connect::PlayState,
    /// Seconds into the track when it was read.
    pub position: Option<u32>,
    /// Track length in seconds (this computer's players only).
    pub length: Option<u32>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

impl NowPlaying {
    fn from_device(status: bose_connect::MusicStatus) -> Self {
        Self {
            source: MusicSource::Device,
            state: status.state,
            position: status.position.map(u32::from),
            length: None,
            title: status.title,
            artist: status.artist,
            album: status.album,
        }
    }

    fn from_player(player: crate::services::mpris::PlayerStatus) -> Self {
        use bose_connect::PlayState;
        Self {
            state: if player.playing {
                PlayState::Playing
            } else if player.paused {
                PlayState::Paused
            } else {
                PlayState::Stopped
            },
            source: MusicSource::Computer(player.bus_name),
            position: player.position,
            length: player.length,
            title: player.title,
            artist: player.artist,
            album: player.album,
        }
    }

    /// The device knows nothing about the music.
    fn is_blank(&self) -> bool {
        self.state == bose_connect::PlayState::Stopped && self.title.is_none()
    }
}

pub trait DeviceService: Send + Sync + 'static {
    /// Open / wake the device.
    fn connect(&self, address: &str) -> Result<DeviceSnapshot>;

    /// Re-derive every get_* and return the latest snapshot.
    fn refresh(&self) -> Result<DeviceSnapshot>;

    /// Close the connection, so the device is free for another
    /// client (a phone app, the CLI).
    fn disconnect(&self);

    /// Whether the control connection is open. A failed command that
    /// leaves it closed means the device went away.
    fn is_open(&self) -> bool {
        true
    }

    /// The Bose devices paired with this computer.
    fn known_devices(&self) -> Result<Vec<PairedBose>>;

    /// How BlueZ sees the audio link to the current device now;
    /// `None` when it is not known.
    fn audio_state(&self) -> Option<bose_connect::AudioState> {
        None
    }

    fn set_name(&self, name: &str) -> Result<DeviceSnapshot>;
    fn set_noise_cancelling(&self, level: NoiseCancelling) -> Result<DeviceSnapshot>;
    fn set_self_voice(&self, level: SelfVoice) -> Result<DeviceSnapshot>;
    fn set_auto_off(&self, minutes: AutoOffWire) -> Result<DeviceSnapshot>;
    fn set_language(&self, lang: PromptLanguage, voice: bool) -> Result<DeviceSnapshot>;
    /// Toggle voice prompts, keeping the current language.
    fn set_voice_prompts(&self, on: bool) -> Result<DeviceSnapshot>;
    fn set_pairing(&self, on: bool) -> Result<DeviceSnapshot>;
    fn connect_device(&self, addr: BdAddr) -> Result<DeviceSnapshot>;
    fn disconnect_device(&self, addr: BdAddr) -> Result<DeviceSnapshot>;
    fn remove_device(&self, addr: BdAddr) -> Result<DeviceSnapshot>;
    /// Set the volume of the active source. Returns the level set and
    /// the top of the device's scale, without reading the whole
    /// snapshot again: the slider sends one per keyboard step.
    fn set_volume(&self, level: u8) -> Result<bose_connect::Volume>;
    /// The newest volume the device sent by itself (its own buttons,
    /// or the source's) since the last request, if any. Returns at once
    /// when another call is using the connection.
    fn take_volume_change(&self) -> Option<bose_connect::Volume> {
        None
    }
    fn send_media_key(&self, key: bose_connect::MediaKey) -> Result<()>;

    /// What plays now; `None` when the device cannot tell.
    fn now_playing(&self) -> Result<Option<NowPlaying>>;

    /// Play/pause (`MediaKey::Pause`), pause (`PauseOnly`), next or
    /// previous, sent to the
    /// music's source: this computer's player directly, otherwise the
    /// device's media key.
    fn playback(&self, source: &MusicSource, key: bose_connect::MediaKey) -> Result<()> {
        match source {
            MusicSource::Computer(bus_name) => crate::services::mpris::command(
                bus_name,
                match key {
                    bose_connect::MediaKey::Pause => "PlayPause",
                    bose_connect::MediaKey::PauseOnly => "Pause",
                    bose_connect::MediaKey::Next => "Next",
                    bose_connect::MediaKey::Previous => "Previous",
                },
            ),
            MusicSource::Device => self.send_media_key(key),
        }
    }

    /// Join the speaker `peer` to this one (party mode). `source` is
    /// the music source; `None` means this computer.
    fn join_party(&self, peer: BdAddr, source: Option<BdAddr>) -> Result<DeviceSnapshot>;
    /// Separate the speaker `peer` from this one.
    fn leave_party(&self, peer: BdAddr) -> Result<DeviceSnapshot>;
    /// Switch two joined speakers between party and stereo mode.
    fn set_party_mode(&self, mode: PartyMode) -> Result<DeviceSnapshot>;
    /// Switch to the audio mode in slot `index`.
    fn set_audio_mode(&self, index: u8) -> Result<DeviceSnapshot>;
    /// Change the audio mode in `slot`, or with `None` create it in the
    /// first free slot.
    fn save_audio_mode(&self, slot: Option<u8>, mode: &AudioModeSettings)
        -> Result<DeviceSnapshot>;
    /// Delete the audio mode in slot `index`; refused for the mode in use.
    fn delete_audio_mode(&self, index: u8) -> Result<DeviceSnapshot>;
    /// Restart this computer's audio stream to the device, which a
    /// SoundLink Color II needs after every party-mode change. `false`
    /// when this computer is not sending it audio.
    fn restart_audio_stream(&self) -> Result<bool>;

    /// Show and read the features nobody has tested on the device
    /// (the "experimental features" preference).
    fn set_experimental(&self, on: bool);
}

// ---------------------------------------------------------------------------
// Mock
// ---------------------------------------------------------------------------

/// What the simulated computer has paired: lets tests and
/// screenshots reach every state of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockScenario {
    /// The simulated headset is paired and connected; a simulated
    /// speaker is paired but off.
    Connected,
    /// Both are paired, neither is connected.
    Disconnected,
    /// No Bose device is paired.
    NoDevices,
    /// The simulated device is a SoundLink Color II, and a second
    /// one is paired and connected (party mode).
    Speaker,
    /// The simulated device is a QC Ultra (audio modes).
    QcUltra,
    /// Like `Connected`, but every setting fails after a while.
    Failing,
}

impl MockScenario {
    /// Parse the value of `BOSE_CONNECT_GUI_SIMULATOR`.
    pub fn from_env_value(value: &str) -> Option<Self> {
        match value {
            "1" | "connected" => Some(Self::Connected),
            "disconnected" => Some(Self::Disconnected),
            "no-devices" => Some(Self::NoDevices),
            "speaker" => Some(Self::Speaker),
            "qc-ultra" => Some(Self::QcUltra),
            "failing" => Some(Self::Failing),
            _ => None,
        }
    }
}

pub struct MockService {
    handle: MockHandle,
    scenario: MockScenario,
    experimental: AtomicBool,
}

impl MockService {
    pub fn new(handle: MockHandle) -> Self {
        Self::with_scenario(handle, MockScenario::Connected)
    }

    pub fn with_scenario(handle: MockHandle, scenario: MockScenario) -> Self {
        Self {
            handle,
            scenario,
            experimental: AtomicBool::new(false),
        }
    }

    fn experimental(&self) -> bool {
        self.experimental.load(Ordering::Relaxed)
    }

    fn capabilities(&self, device_id: u16) -> Capability {
        capability_for(device_id, self.experimental())
    }

    /// Fail like a device that does not answer, in that scenario.
    fn answer(&self) -> Result<()> {
        if self.scenario == MockScenario::Failing {
            std::thread::sleep(Duration::from_secs(3));
            bail!("no answer (simulated)");
        }
        Ok(())
    }

    fn snapshot(&self) -> DeviceSnapshot {
        self.snapshot_from(&self.handle.read())
    }

    /// Build a snapshot from a state the caller already holds; a
    /// setter holding the write guard must not call
    /// [`Self::snapshot`], which would deadlock on the read lock.
    fn snapshot_from(&self, state: &transport::MockState) -> DeviceSnapshot {
        let status = transport::snapshot_report(state);
        let paired = transport::paired_devices_snapshot(state);
        let devices: Vec<DeviceInfo> = state
            .paired
            .iter()
            .map(|(addr, name, st)| transport::make_device_info(*addr, name, *st))
            .collect();
        let products = state
            .paired
            .iter()
            .filter_map(|(addr, _, _)| {
                (BdAddr::from_canonical(transport::demo::SPEAKER) == Some(*addr))
                    .then_some((*addr, 0x400d))
            })
            .collect();
        let capabilities = capability_for(state.device_id, self.experimental());
        DeviceSnapshot {
            address: state.address,
            name: state.name.clone(),
            firmware: state.firmware.clone(),
            serial: state.serial.clone(),
            device_id: state.device_id,
            battery: state.battery,
            status,
            paired,
            devices,
            products,
            capabilities,
            volume: Some(bose_connect::Volume {
                level: state.volume,
                max: state.volume_max,
            }),
            active_device: state.active_device,
            device_bd_addr: state.device_bd_addr,
            audio: None,
            party_mode: capabilities
                .party_mode
                .is_shown()
                .then_some(state.party_mode),
            self_voice: capabilities
                .self_voice
                .is_shown()
                .then_some(state.self_voice),
            pairing: capabilities
                .pairing_toggle
                .is_shown()
                .then_some(state.pairing_on),
            audio_modes: capabilities
                .audio_modes
                .is_shown()
                .then(|| state.audio_modes.clone()),
            audio_rate: None,
            avrcp_player: None,
        }
    }
}

impl DeviceService for MockService {
    fn connect(&self, address: &str) -> Result<DeviceSnapshot> {
        // Only the simulated headset answers; the simulated speaker
        // is "switched off", like a real device out of range.
        if !address.eq_ignore_ascii_case(transport::demo::DEVICE)
            || self.scenario == MockScenario::NoDevices
        {
            bail!("connect {address}: Host is down (simulated)");
        }
        let mut state = self.handle.write();
        state.connected = true;
        Ok(self.snapshot_from(&state))
    }

    fn disconnect(&self) {
        self.handle.write().connected = false;
    }

    fn known_devices(&self) -> Result<Vec<PairedBose>> {
        let connected = matches!(
            self.scenario,
            MockScenario::Connected
                | MockScenario::Speaker
                | MockScenario::QcUltra
                | MockScenario::Failing
        );
        let peer_on = self.scenario == MockScenario::Speaker;
        Ok(match self.scenario {
            MockScenario::NoDevices => Vec::new(),
            _ => vec![
                PairedBose {
                    address: transport::demo::DEVICE.to_owned(),
                    name: self.handle.read().name.clone(),
                    connected,
                    product_id: self.handle.read().device_id,
                },
                PairedBose {
                    address: transport::demo::SPEAKER.to_owned(),
                    name: "Bose SoundLink Color II".to_owned(),
                    connected: peer_on,
                    product_id: 0x400d,
                },
            ],
        })
    }

    fn refresh(&self) -> Result<DeviceSnapshot> {
        Ok(self.snapshot())
    }

    fn set_name(&self, name: &str) -> Result<DeviceSnapshot> {
        self.answer()?;
        transport::validate_name(name).map_err(|e| anyhow!(e))?;
        let mut state = self.handle.write();
        state.name = name.to_string();
        Ok(self.snapshot_from(&state))
    }

    fn set_noise_cancelling(&self, level: NoiseCancelling) -> Result<DeviceSnapshot> {
        self.answer()?;
        let mut state = self.handle.write();
        if self
            .capabilities(state.device_id)
            .noise_cancelling
            .is_shown()
        {
            state.noise_cancelling = level;
            Ok(self.snapshot_from(&state))
        } else {
            bail!("this device does not have noise cancelling");
        }
    }

    fn set_self_voice(&self, level: SelfVoice) -> Result<DeviceSnapshot> {
        self.answer()?;
        let mut state = self.handle.write();
        if self.capabilities(state.device_id).self_voice.is_shown() {
            state.self_voice = level;
            Ok(self.snapshot_from(&state))
        } else {
            bail!("this device does not support self-voice");
        }
    }

    fn set_auto_off(&self, minutes: AutoOffWire) -> Result<DeviceSnapshot> {
        self.answer()?;
        let mut state = self.handle.write();
        state.auto_off = minutes;
        Ok(self.snapshot_from(&state))
    }

    fn set_language(&self, lang: PromptLanguage, voice: bool) -> Result<DeviceSnapshot> {
        self.answer()?;
        let mut state = self.handle.write();
        state.language = lang;
        state.voice_prompts_on = voice;
        Ok(self.snapshot_from(&state))
    }

    fn set_voice_prompts(&self, on: bool) -> Result<DeviceSnapshot> {
        self.answer()?;
        let mut state = self.handle.write();
        state.voice_prompts_on = on;
        Ok(self.snapshot_from(&state))
    }

    fn set_pairing(&self, on: bool) -> Result<DeviceSnapshot> {
        self.answer()?;
        let mut state = self.handle.write();
        if self.capabilities(state.device_id).pairing_toggle.is_shown() {
            state.pairing_on = on;
            Ok(self.snapshot_from(&state))
        } else {
            bail!("this device does not support pairing-toggle");
        }
    }

    fn connect_device(&self, addr: BdAddr) -> Result<DeviceSnapshot> {
        self.answer()?;
        let mut state = self.handle.write();
        if let Some(slot) = state.paired.iter_mut().find(|(a, _, _)| *a == addr) {
            slot.2 = DeviceStatus::Connected;
        }
        Ok(self.snapshot_from(&state))
    }

    fn disconnect_device(&self, addr: BdAddr) -> Result<DeviceSnapshot> {
        self.answer()?;
        let mut state = self.handle.write();
        if let Some(slot) = state.paired.iter_mut().find(|(a, _, _)| *a == addr) {
            slot.2 = DeviceStatus::Disconnected;
        }
        Ok(self.snapshot_from(&state))
    }

    fn remove_device(&self, addr: BdAddr) -> Result<DeviceSnapshot> {
        self.answer()?;
        let mut state = self.handle.write();
        state.paired.retain(|(a, _, _)| *a != addr);
        Ok(self.snapshot_from(&state))
    }

    fn set_volume(&self, level: u8) -> Result<bose_connect::Volume> {
        self.answer()?;
        let mut state = self.handle.write();
        state.volume = level.min(state.volume_max);
        Ok(bose_connect::Volume {
            level: state.volume,
            max: state.volume_max,
        })
    }

    fn send_media_key(&self, _key: bose_connect::MediaKey) -> Result<()> {
        self.answer()?;
        Ok(())
    }

    fn now_playing(&self) -> Result<Option<NowPlaying>> {
        Ok(Some(NowPlaying {
            source: MusicSource::Device,
            state: bose_connect::PlayState::Playing,
            position: Some(75),
            length: None,
            title: Some("Mediterráneo".to_owned()),
            artist: Some("Joan Manuel Serrat".to_owned()),
            album: Some("Mediterráneo".to_owned()),
        }))
    }

    fn join_party(&self, peer: BdAddr, _source: Option<BdAddr>) -> Result<DeviceSnapshot> {
        let mut state = self.handle.write();
        if !self.capabilities(state.device_id).party_mode.is_shown() {
            bail!("this device does not support party mode");
        }
        if peer == state.address {
            bail!("a speaker cannot join itself");
        }
        state.party_mode = PartyMode::Party;
        Ok(self.snapshot_from(&state))
    }

    fn leave_party(&self, _peer: BdAddr) -> Result<DeviceSnapshot> {
        let mut state = self.handle.write();
        state.party_mode = PartyMode::Off;
        Ok(self.snapshot_from(&state))
    }

    fn set_party_mode(&self, mode: PartyMode) -> Result<DeviceSnapshot> {
        let mut state = self.handle.write();
        if state.party_mode == PartyMode::Off || mode == PartyMode::Off {
            bail!("join a speaker first");
        }
        state.party_mode = mode;
        Ok(self.snapshot_from(&state))
    }

    fn set_audio_mode(&self, index: u8) -> Result<DeviceSnapshot> {
        let mut state = self.handle.write();
        let used = |slot: &AudioModeSlot| slot.index == index && slot.mode.is_some();
        if !state.audio_modes.slots.iter().any(used) {
            bail!("audio mode slot {index} is free");
        }
        state.audio_modes.current = index;
        Ok(self.snapshot_from(&state))
    }

    fn save_audio_mode(
        &self,
        slot: Option<u8>,
        mode: &AudioModeSettings,
    ) -> Result<DeviceSnapshot> {
        let mut state = self.handle.write();
        let modes = &mut state.audio_modes;
        let index = slot
            .or_else(|| modes.free_slot())
            .ok_or_else(|| anyhow!(NO_FREE_SLOT))?;
        editable_slot(modes, index)?.mode = Some(mode.clone());
        Ok(self.snapshot_from(&state))
    }

    fn delete_audio_mode(&self, index: u8) -> Result<DeviceSnapshot> {
        let mut state = self.handle.write();
        let modes = &mut state.audio_modes;
        if modes.current == index {
            bail!(MODE_IN_USE);
        }
        editable_slot(modes, index)?.mode = None;
        Ok(self.snapshot_from(&state))
    }

    fn restart_audio_stream(&self) -> Result<bool> {
        Ok(false)
    }

    fn set_experimental(&self, on: bool) {
        self.experimental.store(on, Ordering::Relaxed);
    }
}

/// The slot of a simulated user's mode, or a free one.
fn editable_slot(modes: &mut AudioModes, index: u8) -> Result<&mut AudioModeSlot> {
    modes
        .slots
        .iter_mut()
        .find(|slot| slot.index == index && slot.editable)
        .ok_or_else(|| anyhow!("audio mode slot {index} holds a built-in mode"))
}

const NO_FREE_SLOT: &str = "every audio mode slot is in use";
const MODE_IN_USE: &str = "the audio mode is in use; switch to another one first";

// ---------------------------------------------------------------------------
// Real RFCOMM
// ---------------------------------------------------------------------------

/// Retries for one `get_device_info` while building a snapshot. A
/// SoundLink Color II sometimes misses the 1 s receive timeout for
/// the source it is playing from; the CLI uses the same budget.
const DEVICE_INFO_RETRIES: usize = 3;
const DEVICE_INFO_BACKOFF: Duration = Duration::from_millis(500);

/// One persistent RFCOMM connection to a real device.
///
/// The connection is opened by [`DeviceService::connect`] and kept
/// for every later call, so the GUI does not open a connection per
/// command (a SoundLink Color II switches itself off after its 9th
/// RFCOMM connection since power-on; see `docs/protocol.md`). A
/// transport error drops it; the next call opens a new one.
///
/// Every method blocks on socket I/O, so callers must run them off
/// the GTK main thread.
pub struct RealService {
    inner: Mutex<RealInner>,
    /// The "experimental features" preference.
    experimental: AtomicBool,
}

#[derive(Default)]
struct RealInner {
    address: Option<String>,
    device: Option<BoseDevice>,
    /// Requests in a row that got no reply in time.
    timeouts: u32,
    /// Top of the device's volume scale when this computer is its
    /// active source, from the last snapshot: the slider then sets
    /// the volume of this computer's audio link instead.
    local_source_max: Option<u8>,
    /// The device sent a volume at the last look: its volume may still
    /// be changing.
    volume_settling: bool,
}

impl Default for RealService {
    fn default() -> Self {
        Self::new()
    }
}

impl RealService {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(RealInner::default()),
            experimental: AtomicBool::new(false),
        }
    }

    /// Run `f` on the open connection, opening it first if needed.
    /// A transport error closes the connection so the next call
    /// reconnects; the command itself is not retried, because a
    /// write that reached the device must not be sent twice.
    fn with_device<T>(&self, f: impl FnOnce(&mut BoseDevice) -> BoseResult<T>) -> Result<T> {
        let mut inner = self.inner.lock();
        if inner.device.is_none() {
            let address = inner
                .address
                .clone()
                .ok_or_else(|| anyhow!("no device address; connect first"))?;
            let mut device = BoseDevice::open(&address)?;
            subscribe_to_volume(&mut device);
            inner.device = Some(device);
        }
        let device = inner.device.as_mut().expect("opened above");
        let result = f(device);
        match &result {
            Ok(_) => inner.timeouts = 0,
            Err(e) if is_transport_error(e) => {
                tracing::warn!(target: "device", "closing the connection after: {e}");
                inner.device = None;
                inner.timeouts = 0;
            }
            Err(e) if is_timeout_error(e) => {
                inner.timeouts += 1;
                if inner.timeouts >= TIMEOUTS_BEFORE_CLOSING {
                    tracing::warn!(target: "device", "closing the connection after {} late replies: {e}", inner.timeouts);
                    inner.device = None;
                    inner.timeouts = 0;
                } else {
                    tracing::warn!(target: "device", "no reply in time ({}/{TIMEOUTS_BEFORE_CLOSING}), keeping the connection: {e}", inner.timeouts);
                }
            }
            Err(_) => {}
        }
        Ok(result?)
    }

    /// Every getter a snapshot needs, over one connection.
    fn read_snapshot(&self) -> Result<DeviceSnapshot> {
        let address = self.inner.lock().address.clone().unwrap_or_default();
        let audio = crate::services::bluetooth::audio_state(&address);
        let audio_rate = crate::services::bluetooth::audio_sample_rate(&address);
        let address = BdAddr::from_canonical(&address).unwrap_or(BdAddr::ANY);
        let mut local_source_max = None;
        let experimental = self.experimental.load(Ordering::Relaxed);
        let snapshot = self.with_device(|dev| {
            let (device_id, _index) = dev.device_id()?;
            let status = dev.device_status()?;
            let firmware = dev.firmware_version()?;
            let serial = dev.serial_number()?;
            let battery = dev.battery_level()?;
            let paired = dev.paired_devices()?;
            let mut devices = Vec::with_capacity(paired.num_devices);
            let mut products = HashMap::new();
            for &addr in &paired.addresses[..paired.num_devices] {
                let info = device_info_with_retry(dev, addr)?;
                if let Some(product_id) = info.product_id {
                    products.insert(addr, product_id);
                }
                devices.push(info.device);
            }
            // Not every product answers these two (an ERROR packet,
            // or no source connected); the snapshot shows them as
            // unknown instead of failing.
            let active_device = optional(dev.active_device())?;
            let device_bd_addr = optional(dev.device_bd_addr())?;
            let volume = optional(dev.volume())?;
            tracing::debug!(target: "device", "volume read: {volume:?}");
            let local = crate::services::bluetooth::adapter_address()
                .as_deref()
                .and_then(BdAddr::from_canonical);
            let capabilities = capability_for(device_id, experimental);
            let party_mode = read_feature(capabilities.party_mode, || dev.party_mode())?;
            let pairing = read_feature(capabilities.pairing_toggle, || dev.pairing())?;
            let self_voice = read_feature(capabilities.self_voice, || dev.self_voice())?;
            let audio_modes = read_feature(capabilities.audio_modes, || {
                read_audio_modes(dev, device_id)
            })?;
            let local_source = local.is_some() && active_device == local;
            local_source_max = volume.filter(|_| local_source).map(|v| v.max);
            // The profile says which products need it.
            // A Flatpak sandbox hides whether `mpris-proxy` runs.
            let avrcp_player = (local_source
                && bose_connect::profile::quirk(device_id, |p| p.avrcp_player)
                && !crate::services::sandbox::is_flatpak())
            .then(crate::services::mpris::avrcp_player);
            Ok(DeviceSnapshot {
                address,
                name: status.name.clone(),
                firmware,
                serial,
                device_id,
                battery,
                status,
                paired,
                devices,
                products,
                capabilities,
                volume,
                active_device,
                device_bd_addr,
                audio,
                party_mode,
                self_voice,
                pairing,
                audio_modes,
                audio_rate,
                avrcp_player,
            })
        })?;
        self.inner.lock().local_source_max = local_source_max;
        Ok(snapshot)
    }

    /// Run a setter, then return a fresh snapshot.
    fn set_and_read(
        &self,
        f: impl FnOnce(&mut BoseDevice) -> BoseResult<()>,
    ) -> Result<DeviceSnapshot> {
        self.with_device(f)?;
        self.read_snapshot()
    }
}

/// Errors after which the socket can no longer be trusted.
/// Requests in a row without a reply in time before the connection is
/// taken for gone and closed (see [`is_transport_error`]).
const TIMEOUTS_BEFORE_CLOSING: u32 = 3;

/// True when the connection is gone. A reply that did not arrive in
/// time is not, at first: the device was busy (a SoundLink Color II answered
/// late while another device connected to it), and the next request
/// discards whatever arrives late. Closing the connection then would
/// be worse than the late reply: in party mode with a phone as the
/// source, a SoundLink Color II accepts no new connection.
fn is_transport_error(e: &BoseError) -> bool {
    match e {
        BoseError::Io(io) => !is_timeout(io),
        BoseError::Closed | BoseError::ShortRead { .. } | BoseError::ShortWrite { .. } => true,
        _ => false,
    }
}

/// A reply that did not arrive within the receive timeout.
fn is_timeout_error(e: &BoseError) -> bool {
    matches!(e, BoseError::Io(io) if is_timeout(io))
}

fn is_timeout(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

/// Map a "this device does not answer that" reply to `None`; keep
/// transport errors, which mean the connection is gone.
fn optional<T>(result: BoseResult<T>) -> BoseResult<Option<T>> {
    match result {
        Ok(v) => Ok(Some(v)),
        Err(e) if is_transport_error(&e) || is_timeout_error(&e) => Err(e),
        Err(e) => {
            tracing::debug!(target: "device", "optional getter failed: {e}");
            Ok(None)
        }
    }
}

/// Ask for the volume changes of devices that do not send them by
/// themselves (see [`DeviceService::take_volume_change`]).
fn subscribe_to_volume(device: &mut BoseDevice) {
    let wanted = device
        .device_id()
        .is_ok_and(|(id, _)| bose_connect::profile::quirk(id, |p| p.volume_subscription));
    if wanted {
        let result = device.enable_notifications(&[MEDIA_BLOCK]);
        tracing::debug!(target: "device", "subscribe to the volume: {result:?}");
    }
}

/// The function block of the volume and the media controls.
const MEDIA_BLOCK: u8 = 5;

fn device_info_with_retry(dev: &mut BoseDevice, addr: BdAddr) -> BoseResult<PairedDevice> {
    let mut attempt = 1;
    loop {
        match dev.paired_device(addr) {
            Ok(info) => return Ok(info),
            Err(e) if attempt < DEVICE_INFO_RETRIES && !is_transport_error(&e) => {
                tracing::debug!(target: "device", "device_info attempt {attempt} failed: {e}");
                std::thread::sleep(DEVICE_INFO_BACKOFF);
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

fn read_audio_modes(dev: &mut BoseDevice, device_id: u16) -> BoseResult<AudioModes> {
    Ok(AudioModes {
        current: dev.audio_mode()?,
        slots: (0..bose_connect::profile::audio_mode_slots(device_id))
            .map(|index| dev.audio_mode_slot(index))
            .collect::<BoseResult<_>>()?,
    })
}

/// Read a feature the window shows. A feature nobody has tested on
/// the product may get no answer at all: a late reply then leaves it
/// unknown instead of failing the whole snapshot, and the next
/// request discards whatever arrives late.
fn read_feature<T>(
    availability: Availability,
    read: impl FnOnce() -> BoseResult<T>,
) -> BoseResult<Option<T>> {
    match availability {
        Availability::Hidden => Ok(None),
        Availability::Shown => optional(read()),
        Availability::Experimental => match read() {
            Err(e) if is_timeout_error(&e) => {
                tracing::info!(target: "device", "experimental feature did not answer: {e}");
                Ok(None)
            }
            result => optional(result),
        },
    }
}

fn capability_for(device_id: u16, experimental: bool) -> Capability {
    let of = |feature| Availability::of(device_id, feature, experimental);
    Capability {
        noise_cancelling: of(Feature::NoiseCancelling),
        self_voice: of(Feature::SelfVoice),
        pairing_toggle: of(Feature::PairingToggle),
        party_mode: of(Feature::PartyMode),
        audio_modes: of(Feature::CustomAudioModes),
    }
}

impl DeviceService for RealService {
    fn connect(&self, address: &str) -> Result<DeviceSnapshot> {
        if BdAddr::from_canonical(address).is_none() {
            bail!("invalid Bluetooth address: {address}");
        }
        {
            let mut inner = self.inner.lock();
            if inner.address.as_deref() != Some(address) {
                inner.device = None;
                inner.address = Some(address.to_string());
            }
        }
        self.read_snapshot()
    }

    fn refresh(&self) -> Result<DeviceSnapshot> {
        self.read_snapshot()
    }

    fn is_open(&self) -> bool {
        self.inner.lock().device.is_some()
    }

    fn disconnect(&self) {
        let mut inner = self.inner.lock();
        // Dropping the device closes the socket.
        inner.device = None;
        inner.address = None;
    }

    fn known_devices(&self) -> Result<Vec<PairedBose>> {
        crate::services::bluetooth::paired_bose_devices()
            .ok_or_else(|| anyhow!("BlueZ is not reachable over the system bus"))
    }

    fn audio_state(&self) -> Option<bose_connect::AudioState> {
        let address = self.inner.lock().address.clone()?;
        crate::services::bluetooth::audio_state(&address)
    }

    fn set_name(&self, name: &str) -> Result<DeviceSnapshot> {
        transport::validate_name(name).map_err(|e| anyhow!(e))?;
        self.set_and_read(|dev| dev.set_name(name))
    }

    fn set_noise_cancelling(&self, level: NoiseCancelling) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| dev.set_noise_cancelling(level))
    }

    fn set_self_voice(&self, level: SelfVoice) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| dev.set_self_voice(level))
    }

    fn set_auto_off(&self, minutes: AutoOffWire) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| dev.set_auto_off(minutes))
    }

    fn set_language(&self, lang: PromptLanguage, _voice: bool) -> Result<DeviceSnapshot> {
        // Keeps the voice-prompts bit and the device's other settings.
        self.set_and_read(|dev| dev.set_language_keep_voice_prompts(lang))
    }

    fn set_voice_prompts(&self, on: bool) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| dev.set_voice_prompts(on))
    }

    fn set_pairing(&self, on: bool) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| dev.set_pairing(on))
    }

    fn connect_device(&self, addr: BdAddr) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| dev.connect_device(addr))
    }

    fn disconnect_device(&self, addr: BdAddr) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| dev.disconnect_device(addr))
    }

    fn remove_device(&self, addr: BdAddr) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| dev.remove_device(addr))
    }

    fn set_volume(&self, level: u8) -> Result<bose_connect::Volume> {
        let (address, local_max) = {
            let inner = self.inner.lock();
            (
                inner.address.clone().unwrap_or_default(),
                inner.local_source_max,
            )
        };
        if let Some(max) = local_max {
            // This computer is the source: set its link's absolute
            // volume, so the desktop's volume and the device's stay
            // the same (the device's own SET does not reach the
            // desktop without an AVRCP player registered with BlueZ).
            let level = level.min(max);
            let volume = crate::services::bluetooth::avrcp_volume(level, max);
            match crate::services::bluetooth::set_transport_volume(&address, volume) {
                Ok(true) => return Ok(bose_connect::Volume { level, max }),
                Ok(false) => {
                    tracing::debug!(target: "device", "no audio link with a volume; setting it on the device")
                }
                Err(e) => tracing::warn!(target: "device", "set the audio link's volume: {e}"),
            }
        }
        let max = self.with_device(|dev| dev.set_volume(level))?;
        Ok(bose_connect::Volume { level, max })
    }

    fn take_volume_change(&self) -> Option<bose_connect::Volume> {
        let mut inner = self.inner.try_lock()?;
        let settling = std::mem::take(&mut inner.volume_settling);
        let device = inner.device.as_mut()?;
        // A broken connection is left for the next command to report.
        let changed = device
            .take_volume_change()
            .inspect_err(|e| tracing::trace!(target: "device", "waiting packets: {e}"))
            .ok()?;
        let volume = match changed {
            Some(volume) => {
                inner.volume_settling = true;
                volume
            }
            // The changes stopped. A SoundLink Color II does not always
            // send the last step of a held button: read where it ended.
            None if settling => device
                .volume()
                .inspect_err(|e| tracing::debug!(target: "device", "settled volume: {e}"))
                .ok()?,
            None => return None,
        };
        tracing::debug!(target: "device", "volume changed on the device: {volume:?} (settled: {})", changed.is_none());
        Some(volume)
    }

    fn now_playing(&self) -> Result<Option<NowPlaying>> {
        use bose_connect::AudioState;
        let address = self.inner.lock().address.clone().unwrap_or_default();
        let audio = crate::services::bluetooth::audio_state(&address);
        // This computer streams to the device: its player is the source.
        let player = || {
            crate::services::mpris::current_player()
                .ok()
                .flatten()
                .map(NowPlaying::from_player)
        };
        if audio == Some(AudioState::Playing) {
            if let Some(music) = player() {
                return Ok(Some(music));
            }
        }
        let music = NowPlaying::from_device(self.with_device(|dev| dev.music_status())?);
        // The device knows nothing, but this computer is connected
        // for audio: a paused player here is the likely source.
        if music.is_blank() && audio == Some(AudioState::Idle) {
            if let Some(local) = player() {
                return Ok(Some(local));
            }
        }
        Ok(Some(music))
    }

    fn send_media_key(&self, key: bose_connect::MediaKey) -> Result<()> {
        self.with_device(|dev| {
            if matches!(
                key,
                bose_connect::MediaKey::Pause | bose_connect::MediaKey::PauseOnly
            ) {
                let (device_id, _) = dev.device_id()?;
                if bose_connect::profile::is_unsupported(device_id, Feature::PauseKey) {
                    // Same guard as the CLI: on a QC Ultra, pause never
                    // completes and locks media control, the phone's
                    // included, until the phone reconnects.
                    return Err(BoseError::InvalidArgument(
                        "pause is refused on this device (QC Ultra media-control lock)".into(),
                    ));
                }
            }
            dev.send_media_key(key)
        })
    }

    fn set_audio_mode(&self, index: u8) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| dev.set_audio_mode(index))
    }

    fn save_audio_mode(
        &self,
        slot: Option<u8>,
        mode: &AudioModeSettings,
    ) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| {
            // Look for the free slot now: the phone's app may have used
            // the one in the last snapshot.
            let index = match slot {
                Some(index) => index,
                None => {
                    let (device_id, _) = dev.device_id()?;
                    read_audio_modes(dev, device_id)?
                }
                .free_slot()
                .ok_or_else(|| BoseError::InvalidArgument(NO_FREE_SLOT.into()))?,
            };
            dev.write_audio_mode(index, mode)
        })
    }

    fn delete_audio_mode(&self, index: u8) -> Result<DeviceSnapshot> {
        self.set_and_read(|dev| {
            // The headphones' own button may have switched to it.
            if dev.audio_mode()? == index {
                return Err(BoseError::InvalidArgument(MODE_IN_USE.into()));
            }
            dev.reset_audio_mode(index)
        })
    }

    fn join_party(&self, peer: BdAddr, source: Option<BdAddr>) -> Result<DeviceSnapshot> {
        let source = match source {
            Some(source) => {
                // With another source, the speaker dropped this
                // computer's whole link (control connection included)
                // at the join while this computer had an audio link
                // too; without the audio profiles the link survives.
                let address = self.inner.lock().address.clone().unwrap_or_default();
                match crate::services::bluetooth::disconnect_audio_profiles(&address) {
                    Ok(0) => {}
                    Ok(n) => {
                        tracing::info!(target: "party", "dropped {n} audio profiles before the join");
                        std::thread::sleep(PROFILE_DROP_SETTLE);
                    }
                    Err(e) => tracing::warn!(target: "party", "drop the audio profiles: {e}"),
                }
                source
            }
            None => crate::services::bluetooth::adapter_address()
                .as_deref()
                .and_then(BdAddr::from_canonical)
                .ok_or_else(|| anyhow!("cannot read this computer's Bluetooth address"))?,
        };
        let experimental = self.experimental.load(Ordering::Relaxed);
        self.set_and_read(|dev| {
            require_party_mode(dev, experimental)?;
            let own = retry_late(|| dev.device_bd_addr())?;
            if peer == source || own == peer {
                // A speaker asked to connect to itself or to the
                // source drops another link.
                return Err(BoseError::InvalidArgument(
                    "the other speaker's address is this speaker's or the source's".into(),
                ));
            }
            dev.join_party(peer, source)
        })
    }

    fn leave_party(&self, peer: BdAddr) -> Result<DeviceSnapshot> {
        let experimental = self.experimental.load(Ordering::Relaxed);
        self.set_and_read(|dev| {
            require_party_mode(dev, experimental)?;
            dev.leave_party(peer)
        })
    }

    fn set_party_mode(&self, mode: PartyMode) -> Result<DeviceSnapshot> {
        let experimental = self.experimental.load(Ordering::Relaxed);
        self.set_and_read(|dev| {
            require_party_mode(dev, experimental)?;
            dev.set_party_mode(mode)
        })
    }

    fn restart_audio_stream(&self) -> Result<bool> {
        let address = self
            .inner
            .lock()
            .address
            .clone()
            .ok_or_else(|| anyhow!("no device address; connect first"))?;
        crate::services::audio::restart_stream(&address)
    }

    fn set_experimental(&self, on: bool) {
        self.experimental.store(on, Ordering::Relaxed);
    }
}

/// Wait after dropping this computer's audio profiles, before a join.
const PROFILE_DROP_SETTLE: Duration = Duration::from_secs(2);

/// Same guard as the CLI: party-mode commands only on the speakers
/// that have them.
/// Run a getter again when its reply came late (a busy SoundLink
/// Color II in party mode): a getter changes nothing on the device, so
/// it can be sent twice, unlike a setter.
fn retry_late<T>(mut get: impl FnMut() -> BoseResult<T>) -> BoseResult<T> {
    let mut attempt = 1;
    loop {
        match get() {
            Err(e) if is_timeout_error(&e) && attempt < LATE_GETTER_ATTEMPTS => {
                tracing::debug!(target: "device", "late reply, asking again: {e}");
                attempt += 1;
            }
            result => return result,
        }
    }
}

/// How many times [`retry_late`] sends a getter.
const LATE_GETTER_ATTEMPTS: u32 = 3;

fn require_party_mode(dev: &mut BoseDevice, experimental: bool) -> BoseResult<()> {
    let (device_id, _) = retry_late(|| dev.device_id())?;
    if Availability::of(device_id, Feature::PartyMode, experimental).is_shown() {
        Ok(())
    } else {
        Err(BoseError::InvalidArgument(
            "this device does not support party mode (SoundLink Color II only)".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bose_connect::VP_ENABLE_BIT;

    use std::sync::mpsc;

    #[test]
    fn a_late_getter_is_asked_again() {
        use std::io::Error;
        let mut calls = 0;
        let got = retry_late(|| {
            calls += 1;
            if calls < 3 {
                Err(BoseError::Io(Error::from_raw_os_error(11)))
            } else {
                Ok(7u8)
            }
        });
        assert_eq!(got.unwrap(), 7);
        // A refusal is not asked again.
        let mut calls = 0;
        let got: BoseResult<u8> = retry_late(|| {
            calls += 1;
            Err(BoseError::AckMismatch)
        });
        assert!(got.is_err());
        assert_eq!(calls, 1);
    }

    #[test]
    fn a_late_reply_keeps_the_connection() {
        use std::io::{Error, ErrorKind};
        // A receive timeout on Linux: EAGAIN (11).
        let late = BoseError::Io(Error::from_raw_os_error(11));
        assert!(!is_transport_error(&late));
        assert!(!is_transport_error(&BoseError::Io(
            ErrorKind::TimedOut.into()
        )));
        // A link that is gone.
        assert!(is_transport_error(&BoseError::Io(
            ErrorKind::ConnectionReset.into()
        )));
        // EHOSTDOWN (112).
        assert!(is_transport_error(&BoseError::Io(
            Error::from_raw_os_error(112)
        )));
        assert!(is_transport_error(&BoseError::Closed));
        // A late reply still fails the snapshot instead of showing
        // the setting as unsupported.
        assert!(optional::<u8>(Err(BoseError::Io(Error::from_raw_os_error(11)))).is_err());
    }

    /// Run `f` on another thread and fail instead of hanging if it
    /// does not return.
    fn within_timeout<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(Duration::from_secs(5))
            .expect("call did not return: deadlock?")
    }

    fn mock_service() -> MockService {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let (handle, ticker) = rt.block_on(async { transport::spawn(None, None) });
        drop(ticker);
        MockService::new(handle)
    }

    /// Every mock setter used to call `snapshot()` (a read lock)
    /// while holding the write lock, which deadlocks on
    /// `parking_lot::RwLock` and froze the GUI on the first change.
    #[test]
    fn mock_setters_return_instead_of_deadlocking() {
        let svc = mock_service();
        within_timeout(move || {
            svc.set_auto_off(AutoOffWire::Min20).expect("auto-off");
            svc.set_noise_cancelling(NoiseCancelling::Low).expect("nc");
            svc.set_self_voice(SelfVoice::High).expect("self-voice");
            svc.set_language(PromptLanguage::Es, true)
                .expect("language");
            svc.set_voice_prompts(false).expect("voice prompts");
            svc.set_name("Desk").expect("name");
            // Clamped to the top of the simulated QC35 II scale.
            assert_eq!(
                svc.set_volume(30).expect("volume"),
                bose_connect::Volume { level: 25, max: 25 }
            );
            svc.connect(transport::demo::DEVICE).expect("connect");
            let snap = svc.refresh().expect("refresh");
            assert_eq!(snap.status.minutes, Some(AutoOffWire::Min20 as u16));
            assert_eq!(snap.name, "Desk");
            // Clamped to the top of the simulated QC35 II scale.
            assert_eq!(
                snap.volume,
                Some(bose_connect::Volume { level: 25, max: 25 })
            );
        });
    }

    #[test]
    fn mock_voice_prompts_keep_the_language() {
        let svc = mock_service();
        within_timeout(move || {
            svc.set_language(PromptLanguage::Es, true)
                .expect("language");
            let snap = svc.set_voice_prompts(false).expect("voice prompts");
            // `PromptLanguage` values carry the voice-prompts bit.
            assert_eq!(
                snap.status.language,
                PromptLanguage::Es as u8 & !VP_ENABLE_BIT
            );
        });
    }

    #[test]
    fn mock_scenarios_list_their_devices() {
        let svc = mock_service();
        let devices = svc.known_devices().expect("devices");
        assert_eq!(devices.len(), 2);
        assert!(devices[0].connected && !devices[1].connected);
        assert!(svc.connect(transport::demo::SPEAKER).is_err());

        let (handle, scenario) = (svc.handle.clone(), MockScenario::NoDevices);
        let empty = MockService::with_scenario(handle, scenario);
        assert!(empty.known_devices().expect("devices").is_empty());
        assert!(empty.connect(transport::demo::DEVICE).is_err());

        assert_eq!(
            MockScenario::from_env_value("1"),
            Some(MockScenario::Connected)
        );
        assert_eq!(MockScenario::from_env_value("0"), None);
    }

    #[test]
    fn real_service_disconnect_forgets_the_address() {
        let svc = RealService::new();
        svc.disconnect();
        let err = svc.refresh().expect_err("no address after disconnect");
        assert!(err.to_string().contains("connect first"), "{err}");
    }

    #[test]
    fn real_service_needs_an_address_before_any_call() {
        let svc = RealService::new();
        let err = svc.refresh().expect_err("no address yet");
        assert!(err.to_string().contains("connect first"), "{err}");
    }

    #[test]
    fn real_service_rejects_a_malformed_address_without_io() {
        let svc = RealService::new();
        let err = svc.connect("not-an-address").expect_err("malformed");
        assert!(
            err.to_string().contains("invalid Bluetooth address"),
            "{err}"
        );
    }

    #[test]
    fn only_socket_failures_close_the_connection() {
        assert!(is_transport_error(&BoseError::Closed));
        assert!(is_transport_error(&BoseError::ShortRead {
            expected: 4,
            actual: 0
        }));
        assert!(!is_transport_error(&BoseError::AckMismatch));
        assert!(!is_transport_error(&BoseError::InvalidArgument("x".into())));
    }

    #[test]
    fn optional_getters_hide_device_refusals_but_not_transport_errors() {
        assert_eq!(optional::<u8>(Err(BoseError::AckMismatch)).unwrap(), None);
        assert!(optional::<u8>(Err(BoseError::Closed)).is_err());
        assert_eq!(optional(Ok(7u8)).unwrap(), Some(7));
    }

    #[test]
    fn untested_features_show_only_with_the_preference() {
        // QC Ultra Headphones: self voice tested, party mode untested,
        // the pause key refused.
        let of = |feature, on| Availability::of(0x4066, feature, on);
        assert_eq!(of(Feature::SelfVoice, false), Availability::Shown);
        assert_eq!(of(Feature::SelfVoice, true), Availability::Shown);
        assert_eq!(of(Feature::PartyMode, false), Availability::Hidden);
        assert_eq!(of(Feature::PartyMode, true), Availability::Experimental);
        assert_eq!(of(Feature::PauseKey, true), Availability::Hidden);
        // Its untested noise cancelling fills the "Experimental" group.
        assert!(!capability_for(0x4066, false).has_experimental_group());
        assert!(capability_for(0x4066, true).has_experimental_group());
        // An unknown product: everything is untested.
        assert_eq!(
            Availability::of(0xffff, Feature::NoiseCancelling, true),
            Availability::Experimental
        );
    }

    #[test]
    fn the_preference_shows_and_reads_the_untested_features() {
        // The simulated QC 35 II has no tested party or audio modes.
        let svc = mock_service();
        let before = svc.refresh().expect("refresh");
        assert_eq!(before.capabilities.party_mode, Availability::Hidden);
        assert!(!before.capabilities.has_experimental_group());
        assert_eq!(before.party_mode, None);
        assert!(svc.join_party(BdAddr::ANY, None).is_err());

        svc.set_experimental(true);
        let after = svc.refresh().expect("refresh");
        assert_eq!(after.capabilities.party_mode, Availability::Experimental);
        assert_eq!(after.capabilities.audio_modes, Availability::Experimental);
        assert_eq!(after.capabilities.self_voice, Availability::Shown);
        // Party and audio modes keep their own groups: no empty
        // "Experimental" group.
        assert!(!after.capabilities.has_experimental_group());
        assert!(after.party_mode.is_some());
        assert!(after.audio_modes.is_some());
    }

    #[test]
    fn an_untested_feature_that_does_not_answer_is_left_unknown() {
        use std::io::{Error, ErrorKind};
        let late = || Err::<u8, _>(BoseError::Io(Error::from(ErrorKind::TimedOut)));
        assert_eq!(
            read_feature(Availability::Experimental, late).unwrap(),
            None
        );
        assert!(read_feature(Availability::Shown, late).is_err());
        assert_eq!(read_feature(Availability::Hidden, late).unwrap(), None);
        assert!(read_feature(Availability::Experimental, || {
            Err::<u8, _>(BoseError::Closed)
        })
        .is_err());
    }
}
