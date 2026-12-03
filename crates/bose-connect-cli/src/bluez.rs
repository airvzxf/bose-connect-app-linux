//! Read a device's audio state from BlueZ over the D-Bus system bus.
//!
//! One `GetManagedObjects` call on `org.bluez`: the `org.bluez.Device1`
//! object whose `Address` matches, and the `org.bluez.MediaTransport1`
//! objects whose `Device` is that object. See
//! [`bose_connect::AudioState`].

use std::collections::HashMap;

use anyhow::{Context, Result};
use bose_connect::AudioState;
use zbus::{OwnedObjectPath, OwnedVariant};

type Properties = HashMap<String, OwnedVariant>;
type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, Properties>>;

/// Ask BlueZ for the audio state of the device at `address`
/// (`AA:BB:CC:DD:EE:FF`, any case). Does not touch the device.
pub fn audio_state(address: &str) -> Result<AudioState> {
    Ok(classify(&managed_objects()?, address))
}

/// Address of this computer's Bluetooth adapter (the first
/// `org.bluez.Adapter1` that BlueZ lists).
pub fn adapter_address() -> Result<String> {
    let mut adapters: Vec<_> = managed_objects()?
        .iter()
        .filter_map(|(path, ifaces)| {
            let props = ifaces.get("org.bluez.Adapter1")?;
            Some((path.to_string(), string(props.get("Address")?)?))
        })
        .collect();
    adapters.sort();
    adapters
        .into_iter()
        .next()
        .map(|(_, address)| address)
        .context("BlueZ lists no Bluetooth adapter")
}

/// One `GetManagedObjects` call on `org.bluez` over the system bus.
fn managed_objects() -> Result<ManagedObjects> {
    zbus::block_on(async {
        let conn = zbus::Connection::system()
            .await
            .context("cannot reach the D-Bus system bus")?;
        let reply = conn
            .call_method(
                Some("org.bluez"),
                "/",
                Some("org.freedesktop.DBus.ObjectManager"),
                "GetManagedObjects",
                &(),
            )
            .await
            .context("cannot query BlueZ (is bluetoothd running?)")?;
        reply
            .body()
            .deserialize()
            .context("unexpected GetManagedObjects reply")
    })
}

fn classify(objects: &ManagedObjects, address: &str) -> AudioState {
    let device = objects.iter().find_map(|(path, ifaces)| {
        let props = ifaces.get("org.bluez.Device1")?;
        let addr = string(props.get("Address")?)?;
        addr.eq_ignore_ascii_case(address).then(|| {
            let connected = props.get("Connected").and_then(boolean).unwrap_or(false);
            (path, connected)
        })
    });
    let Some((device_path, connected)) = device else {
        return AudioState::classify::<&str>(None, &[]);
    };
    let transports: Vec<String> = objects
        .values()
        .filter_map(|ifaces| ifaces.get("org.bluez.MediaTransport1"))
        .filter(|props| {
            props
                .get("Device")
                .and_then(|v| OwnedObjectPath::try_from(v.try_clone().ok()?).ok())
                .is_some_and(|p| &p == device_path)
        })
        .map(|props| {
            props
                .get("State")
                .and_then(string)
                .unwrap_or_else(|| "idle".to_string())
        })
        .collect();
    AudioState::classify(Some(connected), &transports)
}

fn string(value: &OwnedVariant) -> Option<String> {
    String::try_from(value.try_clone().ok()?).ok()
}

fn boolean(value: &OwnedVariant) -> Option<bool> {
    bool::try_from(value).ok()
}

/// One-line description for the CLI.
pub fn describe(state: AudioState) -> &'static str {
    match state {
        AudioState::Unknown => "unknown to BlueZ (not paired with this computer)",
        AudioState::Disconnected => "not connected to this computer",
        AudioState::ConnectedWithoutAudio => {
            "connected, but without a working audio stream to this computer"
        }
        AudioState::Idle => "connected, audio ready (not playing)",
        AudioState::Playing => "connected, playing audio from this computer",
    }
}

/// Advice printed after [`describe`] when the state calls for it.
pub const RECONNECT_HINT: &str = "If you expect sound from this computer, disconnect the \
device and connect it again from this computer (for example `bluetoothctl disconnect ADDR` \
and then `bluetoothctl connect ADDR`). When the device starts the connection itself, BlueZ \
can fail to open the audio stream.";
