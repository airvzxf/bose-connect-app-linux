//! The GUI's single source of truth — the `AppModel` and `AppMsg`.
//!
//! We follow the Elm/Relm4 pattern: state lives in the model,
//! messages are dispatched into the `update` function, and the
//! view is a pure projection of the model. Components (the
//! individual widgets) talk to the top-level component via
//! `output` messages so we never lock on shared state.
//!
//! Async work goes through Relm4's `Command::future`, which
//! internally sends the result back as another message. We never
//! block the GTK main loop with a `BoseDevice` call.

use std::sync::Arc;
use std::time::Duration;

use bose_connect::{AutoOff as AutoOffWire, NoiseCancelling, PromptLanguage, SelfVoice};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::services::bluetooth::PairedBose;
use crate::services::device::{
    Availability, Capability, DeviceService, DeviceSnapshot, MusicSource, NowPlaying,
};
use crate::services::state::{PersistedState, ProfileName};
use crate::services::tray::TrayCommand;

/// A single entry in the activity log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: DateTime<Utc>,
    pub level: LogLevel,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Info,
    Success,
    Warning,
    Error,
}

/// Connection state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    /// No device chosen, or the user disconnected.
    NotStarted,
    /// User picked an address; waiting for `connect` to complete.
    Connecting(String),
    /// Connected; live data is fresh.
    Connected,
    /// Connection attempt failed; show the error inline.
    Error(String),
    /// The connected device stopped answering (switched itself off,
    /// went out of range) and the connection is closed.
    Lost(LostDevice),
}

/// A device whose connection closed while the window showed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LostDevice {
    /// Its address, `AA:BB:CC:DD:EE:FF`.
    pub address: String,
    /// When the connection closed.
    pub since: std::time::Instant,
    /// BlueZ reported the device not connected at some point since
    /// the connection closed.
    pub link_dropped: bool,
    /// Since when BlueZ reports it connected again after that.
    pub link_back_since: Option<std::time::Instant>,
}

/// How long the Bluetooth link must be back before the window opens
/// its control connection again. A SoundLink Color II locked up twice
/// when the control connection opened less than a minute after its
/// audio connected; two minutes after, it connected fine.
pub const RECONNECT_AFTER_LINK_BACK: Duration = Duration::from_secs(120);

/// How long to wait before opening the control connection again when
/// only that connection closed and the Bluetooth link stayed up.
pub const RECONNECT_AFTER_CLOSE: Duration = Duration::from_secs(45);

impl LostDevice {
    pub fn new(address: String) -> Self {
        Self {
            address,
            since: std::time::Instant::now(),
            link_dropped: false,
            link_back_since: None,
        }
    }

    /// Track BlueZ's view of the link; true when it is time to open
    /// the control connection again.
    pub fn observe(&mut self, connected: bool, now: std::time::Instant) -> bool {
        if !connected {
            self.link_dropped = true;
            self.link_back_since = None;
            return false;
        }
        if !self.link_dropped {
            // Only the control connection closed so far; the link may
            // still be going down, so give BlueZ time to notice.
            return now.duration_since(self.since) >= RECONNECT_AFTER_CLOSE;
        }
        let since = *self.link_back_since.get_or_insert(now);
        now.duration_since(since) >= RECONNECT_AFTER_LINK_BACK
    }
}

/// Identifies which page of the main view the user is looking at.
/// We store it as a string so the persisted state file is
/// human-readable; the actual rendering looks up the matching
/// `Page` value via `Page::from_key`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Overview,
    MyBose,
}

impl Page {
    pub const ALL: &'static [Page] = &[Page::Overview, Page::MyBose];

    pub fn key(self) -> &'static str {
        match self {
            Page::Overview => "overview",
            Page::MyBose => "mybose",
        }
    }

    pub fn from_key(key: &str) -> Option<Page> {
        match key {
            "mybose" => Some(Page::MyBose),
            "overview" => Some(Page::Overview),
            _ => Some(Page::Overview),
        }
    }

    /// Name of the page in logs (not translated).
    pub fn title(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::MyBose => "My Bose devices",
        }
    }

    /// The header bar subtitle, in the desktop language.
    pub fn subtitle(self) -> String {
        match self {
            Page::Overview => crate::t!("page-overview-subtitle"),
            Page::MyBose => crate::t!("page-mybose-subtitle"),
        }
    }
}

/// Top-level GUI state.
pub struct AppModel {
    /// The Bose device service.
    pub service: Arc<dyn DeviceService>,
    /// The persisted user state (loaded once at startup).
    pub persisted: PersistedState,
    /// Most recent successful device snapshot (or `None` if not connected).
    pub snapshot: Option<DeviceSnapshot>,
    /// The connection state machine.
    pub connection: ConnectionState,
    /// In-flight async ops; the reducer uses this to gate optimistic UI.
    pub in_flight: Vec<String>,
    /// A party-mode command is waiting for the speaker's answer: the
    /// party controls stay disabled until it arrives.
    pub party_busy: bool,
    /// Why the last party-mode command failed, until the next one.
    pub party_error: Option<String>,
    /// Why the last audio-mode command failed, until the next one.
    pub modes_error: Option<String>,
    /// A command the user gave is waiting for the device's answer:
    /// the controls stay disabled until it arrives.
    pub device_busy: bool,
    /// The snapshot with the values the user picked, shown while
    /// `device_busy`; see [`AppModel::shown_snapshot`].
    pub asked: Option<DeviceSnapshot>,
    /// The last command that failed, for the window to show once.
    pub command_error: Option<String>,
    /// `mpris-proxy` is being started.
    pub avrcp_player_busy: bool,
    /// The window is opening the connection to a lost device again by
    /// itself; if that fails, the device stays lost.
    pub auto_reconnect: Option<String>,
    /// What plays now, and when it was read (to advance the position
    /// shown while it plays).
    pub music: Option<NowPlaying>,
    pub music_read_at: Option<std::time::Instant>,
    /// Activity log; newest first.
    pub log: Vec<LogEntry>,
    /// Whether the user has enabled Quiet Mode for the running session.
    pub quiet_mode: bool,
    /// The last battery readings, for the low-battery notifications.
    pub history: Vec<u8>,
    /// The Bose devices paired with this computer (BlueZ); `None`
    /// until the first read, or when BlueZ is not reachable.
    pub host_devices: Option<Vec<PairedBose>>,
    /// Currently selected page in the sidebar.
    pub current_page: Page,
    /// True when the app runs against the simulated device
    /// (developers only); nothing about it is persisted.
    pub simulator: bool,
}

impl AppModel {
    pub fn new(service: Arc<dyn DeviceService>) -> Self {
        Self {
            service,
            persisted: PersistedState::load(),
            snapshot: None,
            connection: ConnectionState::NotStarted,
            in_flight: Vec::new(),
            party_busy: false,
            party_error: None,
            modes_error: None,
            device_busy: false,
            asked: None,
            command_error: None,
            avrcp_player_busy: false,
            auto_reconnect: None,
            music: None,
            music_read_at: None,
            log: vec![LogEntry {
                timestamp: Utc::now(),
                level: LogLevel::Info,
                message: "Welcome to Bose Connect for Linux".into(),
            }],
            quiet_mode: false,
            history: Vec::new(),
            host_devices: None,
            current_page: Page::Overview,
            simulator: false,
        }
    }

    /// Push a log entry. Use this from the reducer rather than
    /// formatting strings by hand so the log is consistent.
    pub fn log_info<S: Into<String>>(&mut self, s: S) {
        self.log.push(LogEntry {
            timestamp: Utc::now(),
            level: LogLevel::Info,
            message: s.into(),
        });
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    pub fn log_success<S: Into<String>>(&mut self, s: S) {
        self.log.push(LogEntry {
            timestamp: Utc::now(),
            level: LogLevel::Success,
            message: s.into(),
        });
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    pub fn log_error<S: Into<String>>(&mut self, s: S) {
        let message = s.into();
        tracing::warn!(target: "app", "{message}");
        self.log.push(LogEntry {
            timestamp: Utc::now(),
            level: LogLevel::Error,
            message,
        });
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    /// Log a failed command the user gave, and keep it for the window
    /// to show. `command` names it in the log, `what` on screen.
    pub fn command_failed(&mut self, command: &str, what: &str, error: &anyhow::Error) {
        self.log_error(format!("{command}: {error}"));
        self.asked = None;
        self.command_error = Some(crate::t!(
            "command-failed",
            what = what,
            error = error.to_string()
        ));
    }

    /// What the settings show: the values the user picked while the
    /// device has not answered, else what the device reported.
    pub fn shown_snapshot(&self) -> Option<&DeviceSnapshot> {
        let reported = self.snapshot.as_ref()?;
        Some(
            self.asked
                .as_ref()
                .filter(|_| self.device_busy)
                .unwrap_or(reported),
        )
    }

    /// Keep the value behind `msg` on screen until the device answers.
    pub fn ask(&mut self, msg: &AppMsg) {
        let pending = self.asked.take().filter(|_| self.device_busy);
        let Some(mut asked) = pending.or_else(|| self.snapshot.clone()) else {
            return;
        };
        let status = &mut asked.status;
        match msg {
            AppMsg::SetNoiseCancelling(level) => status.level = *level,
            AppMsg::SetAutoOff(minutes) => status.minutes = Some(*minutes as u16),
            AppMsg::SetVoicePrompts(true) => status.language |= bose_connect::VP_ENABLE_BIT,
            AppMsg::SetVoicePrompts(false) => status.language &= !bose_connect::VP_ENABLE_BIT,
            AppMsg::SetLanguage { language, .. } => {
                // The low 5 bits are the language; the rest are flags.
                status.language = (status.language & !0x1f) | (*language as u8 & 0x1f);
            }
            AppMsg::SetSelfVoice(level) => asked.self_voice = Some(*level),
            AppMsg::SetPairing(on) => asked.pairing = Some(*on),
            AppMsg::SetName(name) => asked.name.clone_from(name),
            AppMsg::SetAudioMode(slot) => {
                if let Some(modes) = asked.audio_modes.as_mut() {
                    modes.current = *slot;
                }
            }
            _ => {}
        }
        self.asked = Some(asked);
    }

    /// The address the GUI is connected or connecting to.
    pub fn active_address(&self) -> Option<String> {
        match &self.connection {
            ConnectionState::Connecting(address) => Some(address.clone()),
            ConnectionState::Connected => self
                .snapshot
                .as_ref()
                .map(|s| crate::i18n::format_address(s.address)),
            _ => None,
        }
    }

    /// The display name of a paired device, else its address.
    pub fn device_name(&self, address: &str) -> String {
        self.host_devices
            .iter()
            .flatten()
            .find(|d| d.address.eq_ignore_ascii_case(address))
            .map_or_else(|| address.to_owned(), |d| d.name.clone())
    }

    /// True when BlueZ answered and lists no paired Bose device.
    pub fn no_paired_devices(&self) -> bool {
        self.host_devices.as_ref().is_some_and(Vec::is_empty)
    }

    /// Capabilities snapshot.
    pub fn capabilities(&self) -> Capability {
        match &self.snapshot {
            Some(s) => s.capabilities,
            None => Capability {
                noise_cancelling: Availability::Shown,
                self_voice: Availability::Shown,
                pairing_toggle: Availability::Shown,
                party_mode: Availability::Hidden,
                audio_modes: Availability::Hidden,
            },
        }
    }
}

/// A useful "ignored" event we sometimes want to emit when a
/// command resolves without changing state.
pub struct Ignored;

/// All updates that the top-level component can produce. Every
/// UI event is dispatched as one of these. We group them by
/// their source (user action vs. async result) for legibility.
#[derive(Debug)]
pub enum AppMsg {
    /// Cold start: attempt to connect to the persisted address,
    /// or show the discovery screen if there isn't one.
    InitialConnect,

    /// User picked an address from discovery.
    Connect(String),

    /// Result of a successful Connect (incl. the
    /// `BoseDevice::open` round-trip).
    SnapshotReady(DeviceSnapshot),
    SnapshotError(String),

    /// Close the connection to the current device.
    Disconnect,

    /// Re-read the Bose devices paired with this computer.
    ReloadDevices,

    /// Manual refresh — re-issues every get_* on the device.
    Refresh,
    /// Show the features nobody has tested on the device, and read
    /// them (the "experimental features" preference).
    SetExperimental(bool),
    Refreshed(DeviceSnapshot),
    RefreshFailed(String),

    /// Noise-cancelling change.
    SetNoiseCancelling(NoiseCancelling),
    SelfVoice(SelfVoice),
    SetSelfVoice(SelfVoice),
    SetAutoOff(AutoOffWire),
    SetLanguage {
        language: PromptLanguage,
        voice_prompts: bool,
    },
    SetVoicePrompts(bool),
    SetPairing(bool),
    SetName(String),
    SetVolume(u8),
    SendMediaKey(bose_connect::MediaKey),
    /// Re-read what plays now.
    RefreshMusic,
    /// Play/pause, next or previous, sent to the music's source.
    Playback {
        source: MusicSource,
        key: bose_connect::MediaKey,
    },

    /// Party mode (SoundLink Color II): join the speaker `peer`, with
    /// `source` as the music source (`None`: this computer).
    JoinParty {
        peer: bose_connect::BdAddr,
        source: Option<bose_connect::BdAddr>,
    },
    /// Separate the joined speaker.
    LeaveParty(bose_connect::BdAddr),
    /// Switch two joined speakers between party and stereo mode.
    SetPartyMode(bose_connect::PartyMode),
    /// Audio modes (QC Ultra): switch to the one in this slot.
    SetAudioMode(u8),
    /// Change the mode in `slot`, or create it (`None`).
    SaveAudioMode {
        slot: Option<u8>,
        mode: bose_connect::AudioModeSettings,
    },
    /// Delete the mode in this slot.
    DeleteAudioMode(u8),
    /// Make PipeWire open Bluetooth audio links at 44.1 kHz.
    Use44100,
    /// Start BlueZ's `mpris-proxy` now and at every login, so the
    /// device's volume changes reach this computer.
    EnableAvrcpPlayer,

    /// Profile selection.
    ApplyProfile(ProfileName),

    /// Quiet mode toggle.
    ToggleQuietMode,

    /// Paired-device actions.
    PairedConnect(bose_connect::BdAddr),
    PairedDisconnect(bose_connect::BdAddr),
    PairedRemove(bose_connect::BdAddr),

    /// Tray-related outputs.
    TrayEvent(TrayCommand),

    /// Connection-state change with a reason (used by
    /// initialConnect / disconnectAll / timeouts).
    SetConnection(ConnectionState),

    /// Periodic battery tick — pushed from a worker.
    BatteryTick(u8),

    /// Dismiss an error or warning.
    Acknowledge,

    /// Navigate to a different sidebar page. Persisted so the
    /// next launch reopens on the same view.
    NavigateTo(Page),
}

/// The unified view-state projected from the model. We don't keep
/// this in `AppModel`; the `view` fn computes it. Keep it pure:
/// every member must be derivable from the model.
pub mod view {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum BatteryBand {
        Critical,
        Low,
        Ok,
        Full,
    }

    pub fn battery_band(battery: u8) -> BatteryBand {
        match battery {
            0..=5 => BatteryBand::Critical,
            6..=25 => BatteryBand::Low,
            26..=80 => BatteryBand::Ok,
            _ => BatteryBand::Full,
        }
    }

    pub fn safe_band_for(battery: u8) -> BatteryBand {
        battery_band(battery)
    }

    /// True when a command is in flight *for the given tag*.
    pub fn is_in_flight(model: &AppModel, tag: &str) -> bool {
        model.in_flight.iter().any(|t| t == tag)
    }
}

/// The outcome of running one async command. Internal helper —
/// the reducer matches on it to decide whether to short-circuit a
/// re-render.
pub async fn run<F, S, T>(label: &str, f: F) -> (S, Result<T, anyhow::Error>)
where
    F: std::future::Future<Output = anyhow::Result<T>>,
    S: Default,
{
    let _ = label;
    let result = f.await;
    (S::default(), result)
}

/// `Option`-shaped helper that ignores the `_outcome` side-channel.
pub fn outcome_changed(_o: ()) -> bool {
    true
}

/// Number of milliseconds we space background ticks by.
pub const TICK_INTERVAL_MS: u64 = 4_000;

/// Discovery scan cooldown; we re-emit a fresh scan after this
/// much user-idle.
pub const DISCOVERY_REFRESH_MS: u64 = 60_000;

/// A constant used to gate debouncing of the name-editor input.
pub const NAME_DEBOUNCE_MS: u64 = 350;

/// Convenience trait alias for the layers that want to be able to
/// `clone()` and stay `Send` regardless of the underlying service.
pub trait CloneableSend: Send + Sync {
    fn clone_box(&self) -> Box<dyn CloneableSend>;
}

#[allow(dead_code)]
fn _ensure_duration_compiles() -> Duration {
    Duration::from_millis(TICK_INTERVAL_MS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_lost_device_waits_for_its_link() {
        let t0 = Instant::now();
        let mut lost = LostDevice::new("02:00:00:00:00:01".to_owned());
        lost.since = t0;
        // The link is still up: wait before trying again.
        assert!(!lost.observe(true, t0));
        assert!(lost.observe(true, t0 + RECONNECT_AFTER_CLOSE));

        let mut lost = LostDevice::new("02:00:00:00:00:01".to_owned());
        lost.since = t0;
        assert!(!lost.observe(false, t0 + Duration::from_secs(60)));
        let back = t0 + Duration::from_secs(120);
        assert!(!lost.observe(true, back));
        assert!(!lost.observe(true, back + Duration::from_secs(60)));
        assert!(lost.observe(true, back + RECONNECT_AFTER_LINK_BACK));
        // Dropping again restarts the wait.
        assert!(!lost.observe(false, back + Duration::from_secs(200)));
        assert!(!lost.observe(true, back + Duration::from_secs(210)));
    }
}
