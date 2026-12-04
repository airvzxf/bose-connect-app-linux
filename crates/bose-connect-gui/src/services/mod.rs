//! Service layer for the GUI.

pub mod assets;
pub mod audio;
pub mod bluetooth;
pub mod device;
pub mod icon;
pub mod media_player;
pub mod mpris;
pub mod notifications;
pub mod sandbox;
pub mod state;
pub mod tray;

pub use bluetooth::{BluetoothDiscovery, DiscoveryEvent, BOSE_UUID};
pub use device::{
    Capability, DeviceService, DeviceSnapshot, DynDeviceService, MockService, MusicSource,
    NowPlaying, RealService,
};
pub use icon::APP_ID;
pub use media_player::MediaPlayerService;
pub use notifications::{NotificationLevel, Notifications};
pub use state::{PersistedState, ProfileName, ProfileSettings, Profiles};
pub use tray::{TrayCommand, TrayService, TrayServiceHandle, TraySnapshot};
