//! Bluetooth discovery over BlueZ's D-Bus interface.
//!
//! BlueZ exposes adapters as `org.bluez.Adapter1` and devices as
//! `org.bluez.Device1`. We talk to it directly through `gio::DBus`
//! (already in the dependency tree via `glib 0.22`) instead of
//! pulling in a full `zbus` dependency. The surface we use is:
//!
//! - One-shot `GetManagedObjects` on `org.freedesktop.DBus.ObjectManager`
//!   to seed the discover list with already-known devices.
//! - Signal subscription on
//!   `org.freedesktop.DBus.ObjectManager.{InterfacesAdded,InterfacesRemoved}`
//!   for live updates as the kernel brings devices up / down.
//! - `PropertiesChanged` of `org.bluez.Device1` and
//!   `org.bluez.MediaTransport1`, for devices that connect or
//!   disconnect and audio that starts or stops.
//!
//! The service is **optional**: when BlueZ is not running (the
//! common case in `cargo check` smoke tests and CI), `connect()`
//! returns a handle whose `available()` is `false` and the GUI
//! continues without a discover list.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;
use gtk::glib::prelude::{FromVariant, ToVariant};
use gtk::glib::VariantDict;
use parking_lot::Mutex;
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub enum DiscoveryEvent {
    AdapterPowered(bool),
    DeviceFound(DiscoveredDevice),
    DeviceRemoved(String), // D-Bus object path
    /// A device connected, disconnected or was renamed, or its audio
    /// link to this computer changed.
    LinkChanged,
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveredDevice {
    pub path: String,
    pub address: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
    /// True when BlueZ's `Modalias` names Bose as the vendor
    /// (`bluetooth:v009E…`), or the device lists a Bose UUID.
    pub is_bose: bool,
}

/// Bose Connect service UUID.
pub const BOSE_UUID: &str = "0000fddd-0000-1000-8000-00805f9b34fb";

/// Bluetooth SIG member UUID of Bose Corporation (`0xfebe`). Of the
/// QC Ultra, QC35 II and SoundLink Color II, only the QC35 II lists
/// it, and none lists [`BOSE_UUID`]; all three have a `Modalias` with
/// vendor `009E` (Bose), product = the device id, and the firmware
/// version (`bluetooth:v009Ep4066d0167` for a QC Ultra on 1.6.7).
pub const BOSE_COMPANY_UUID: &str = "0000febe-0000-1000-8000-00805f9b34fb";

/// True when a BlueZ `Modalias` (`bluetooth:vVVVVpPPPPdDDDD`) has
/// the Bose vendor id `009E`.
pub fn is_bose_modalias(modalias: &str) -> bool {
    bose_connect::audio_state::product_id_from_modalias(modalias).is_some()
}

/// BlueZ bus name and object root.
const BLUEZ_BUS_NAME: &str = "org.bluez";
const BLUEZ_OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
const OBJECT_MANAGER_OBJECT_PATH: &str = "/";
const BLUEZ_DEVICE_INTERFACE: &str = "org.bluez.Device1";
const BLUEZ_TRANSPORT_INTERFACE: &str = "org.bluez.MediaTransport1";
const BLUEZ_ADAPTER_INTERFACE: &str = "org.bluez.Adapter1";

/// Manager for `org.bluez` device discovery. Holds the system-bus
/// connection so the GUI can call into BlueZ from the glib main
/// thread, and forwards incoming `InterfacesAdded` /
/// `InterfacesRemoved` signals onto the mpsc the GUI consumes.
pub struct BluetoothDiscovery {
    conn: Option<gtk::gio::DBusConnection>,
    #[allow(dead_code)]
    subscriptions: Vec<gtk::gio::SignalSubscription>,
    tx: mpsc::UnboundedSender<DiscoveryEvent>,
    snapshot: Arc<Mutex<Vec<DiscoveredDevice>>>,
}

impl BluetoothDiscovery {
    /// Construct an empty discovery handle (no BlueZ
    /// connection). The mpsc receiver stays silent until
    /// `spawn_simulated_events` is called externally.
    pub fn empty() -> Self {
        let (tx, _rx) = mpsc::unbounded_channel::<DiscoveryEvent>();
        Self {
            conn: None,
            subscriptions: Vec::new(),
            tx,
            snapshot: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Connect to the system bus and start listening on the
    /// BlueZ ObjectManager. When BlueZ isn't running, this
    /// returns a handle with `available() == false`; the GUI
    /// keeps working but the discovery panel stays empty.
    pub async fn connect() -> Result<(Self, mpsc::UnboundedReceiver<DiscoveryEvent>)> {
        let (tx, rx) = mpsc::unbounded_channel::<DiscoveryEvent>();
        let conn =
            match gtk::gio::bus_get_sync(gtk::gio::BusType::System, None::<&gtk::gio::Cancellable>)
            {
                Ok(c) => c,
                Err(err) => {
                    tracing::warn!(
                        target: "bluez",
                        "system bus unavailable: {err}; running without discovery",
                    );
                    return Ok((
                        Self {
                            conn: None,
                            subscriptions: Vec::new(),
                            tx,
                            snapshot: Arc::new(Mutex::new(Vec::new())),
                        },
                        rx,
                    ));
                }
            };

        let mut discovery = Self {
            conn: Some(conn.clone()),
            subscriptions: Vec::new(),
            tx: tx.clone(),
            snapshot: Arc::new(Mutex::new(Vec::new())),
        };

        // Subscribe to InterfacesAdded / InterfacesRemoved on
        // the ObjectManager. The handler runs on the glib main
        // thread; we forward into the mpsc so the GUI consumer
        // doesn't need to be on that thread.
        let tx_added = tx.clone();
        let snap_added = Arc::clone(&discovery.snapshot);
        discovery.subscriptions.push(conn.subscribe_to_signal(
            Some(BLUEZ_BUS_NAME),
            Some(BLUEZ_OBJECT_MANAGER),
            Some("InterfacesAdded"),
            None,
            None,
            gtk::gio::DBusSignalFlags::NONE,
            move |signal| {
                handle_interfaces_added(signal.parameters, &tx_added, &snap_added);
            },
        ));
        let tx_removed = tx.clone();
        let snap_removed = Arc::clone(&discovery.snapshot);
        discovery.subscriptions.push(conn.subscribe_to_signal(
            Some(BLUEZ_BUS_NAME),
            Some(BLUEZ_OBJECT_MANAGER),
            Some("InterfacesRemoved"),
            None,
            None,
            gtk::gio::DBusSignalFlags::NONE,
            move |signal| {
                handle_interfaces_removed(signal.parameters, &tx_removed, &snap_removed);
            },
        ));

        for interface in [BLUEZ_DEVICE_INTERFACE, BLUEZ_TRANSPORT_INTERFACE] {
            let tx_changed = tx.clone();
            discovery.subscriptions.push(conn.subscribe_to_signal(
                Some(BLUEZ_BUS_NAME),
                Some("org.freedesktop.DBus.Properties"),
                Some("PropertiesChanged"),
                None,
                Some(interface),
                gtk::gio::DBusSignalFlags::NONE,
                move |signal| {
                    if affects_link(signal.parameters) {
                        let _ = tx_changed.send(DiscoveryEvent::LinkChanged);
                    }
                },
            ));
        }

        // Seed the discover list with the current set of
        // devices so the user sees them even without an active
        // scan.
        if let Err(err) = discovery.seed_from_managed_objects() {
            tracing::warn!(target: "bluez", "seed: {err}");
        }

        Ok((discovery, rx))
    }

    /// True when the system bus connection succeeded and BlueZ
    /// is reachable.
    pub fn available(&self) -> bool {
        self.conn.is_some()
    }

    /// Snapshot of known devices, useful for tests / GUI that
    /// needs the current list without consuming the mpsc.
    pub fn snapshot(&self) -> Vec<DiscoveredDevice> {
        self.snapshot.lock().clone()
    }

    /// Filter helper: true when the supplied UUID string matches
    /// the Bose Connect service UUID.
    pub fn is_bose_uuid(uuid: &str) -> bool {
        uuid.eq_ignore_ascii_case(BOSE_UUID)
    }

    /// Run `GetManagedObjects` once at startup, walking the
    /// returned `a{oa{sa{sv}}}` to find every
    /// `org.bluez.Device1`.
    fn seed_from_managed_objects(&mut self) -> Result<()> {
        let Some(conn) = &self.conn else {
            return Ok(());
        };
        let body = conn.call_sync(
            Some(BLUEZ_BUS_NAME),
            OBJECT_MANAGER_OBJECT_PATH,
            BLUEZ_OBJECT_MANAGER,
            "GetManagedObjects",
            None,
            None,
            gtk::gio::DBusCallFlags::NONE,
            1_500,
            None::<&gtk::gio::Cancellable>,
        )?;
        walk_managed_objects(&body, &self.tx, &self.snapshot);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// signal + initial-state walkers
// ---------------------------------------------------------------------------

/// Whether a `PropertiesChanged(interface, changed, invalidated)` of
/// a device or its audio transport touches what the window shows.
/// Signal strength (while scanning) and volume changes do not.
fn affects_link(parameters: &gtk::glib::Variant) -> bool {
    let interface = parameters.try_child_value(0);
    let shown: &[&str] = match interface.as_ref().and_then(|v| v.str()) {
        Some(BLUEZ_DEVICE_INTERFACE) => &["Connected", "Paired", "Alias", "Name", "Modalias"],
        Some(BLUEZ_TRANSPORT_INTERFACE) => &["State"],
        _ => return false,
    };
    // `VariantDict::new` panics on anything but a{sv}.
    let Some(changed) = parameters
        .try_child_value(1)
        .filter(|c| c.is_type(gtk::glib::VariantTy::VARDICT))
    else {
        return false;
    };
    let changed = VariantDict::new(Some(&changed));
    shown.iter().any(|key| changed.contains(key))
}

/// Decode `InterfacesAdded` body. The signature is
/// `(oa{sa{sv}})` — first the new object path, then a
/// dict-of-{interface → dict-of-{prop → variant}}.
fn handle_interfaces_added(
    body: &gtk::glib::Variant,
    tx: &mpsc::UnboundedSender<DiscoveryEvent>,
    snapshot: &Arc<Mutex<Vec<DiscoveredDevice>>>,
) {
    let path_v = body.try_child_value(0);
    let path: Option<String> = path_v.as_ref().and_then(|v| v.str().map(str::to_owned));
    let Some(path) = path else { return };

    let iface_v = match body.try_child_value(1) {
        Some(v) => v,
        None => return,
    };

    // The audio link to a device came up.
    if interface_props(&iface_v, BLUEZ_TRANSPORT_INTERFACE).is_some() {
        let _ = tx.send(DiscoveryEvent::LinkChanged);
    }

    // `iface_v` is the `a{sa{sv}}` dict of
    // interface-name → props; only the `a{sv}` props fit a
    // `VariantDict`.
    let Some(dev_props_v) = interface_props(&iface_v, BLUEZ_DEVICE_INTERFACE) else {
        return;
    };

    let dev_dict = VariantDict::new(Some(&dev_props_v));
    let Some(dev) = decode_device(&path, &dev_dict) else {
        return;
    };

    let mut snap = snapshot.lock();
    if let Some(slot) = snap.iter_mut().find(|d| d.path == dev.path) {
        *slot = dev.clone();
    } else {
        snap.push(dev.clone());
    }
    let _ = tx.send(DiscoveryEvent::DeviceFound(dev));
}

/// Decode `InterfacesRemoved` body. The signature is
/// `(oas)` — the object path and a list of interface names.
fn handle_interfaces_removed(
    body: &gtk::glib::Variant,
    tx: &mpsc::UnboundedSender<DiscoveryEvent>,
    snapshot: &Arc<Mutex<Vec<DiscoveredDevice>>>,
) {
    let path_v = body.try_child_value(0);
    let path: Option<String> = path_v.as_ref().and_then(|v| v.str().map(str::to_owned));
    let Some(path) = path else { return };

    // The audio link to a device went down.
    let interfaces: Vec<String> = body
        .try_child_value(1)
        .and_then(|v| v.get())
        .unwrap_or_default();
    if interfaces.iter().any(|i| i == BLUEZ_TRANSPORT_INTERFACE) {
        let _ = tx.send(DiscoveryEvent::LinkChanged);
    }

    let mut snap = snapshot.lock();
    let before = snap.len();
    snap.retain(|d| d.path != path);
    if snap.len() != before {
        let _ = tx.send(DiscoveryEvent::DeviceRemoved(path));
    }
}

/// Walk the body of `GetManagedObjects` (`a{oa{sa{sv}}}`)
/// and emit one `DeviceFound` event for every
/// `org.bluez.Device1` object that has the `Address`
/// property set.
fn walk_managed_objects(
    body: &gtk::glib::Variant,
    tx: &mpsc::UnboundedSender<DiscoveryEvent>,
    snapshot: &Arc<Mutex<Vec<DiscoveredDevice>>>,
) {
    // The reply is a tuple holding the `a{oa{sa{sv}}}` dict.
    let body = &body.try_child_value(0).unwrap_or_else(|| body.clone());
    let n = body.n_children();
    for i in 0..n {
        let entry = match body.try_child_value(i) {
            Some(v) => v,
            None => continue,
        };
        // Each element of the outer array is a dict-entry
        // `{oa{sa{sv}}}`; the key is the object path and the
        // value is the `a{sa{sv}}` interface dict.
        let path_v = entry.try_child_value(0);
        let path: Option<String> = path_v.as_ref().and_then(|v| v.str().map(str::to_owned));
        let Some(path) = path else { continue };
        let iface_v = match entry.try_child_value(1) {
            Some(v) => v,
            None => continue,
        };
        let Some(dev_props_v) = interface_props(&iface_v, BLUEZ_DEVICE_INTERFACE) else {
            continue;
        };
        let dev_dict = VariantDict::new(Some(&dev_props_v));
        let Some(dev) = decode_device(&path, &dev_dict) else {
            continue;
        };
        let mut snap = snapshot.lock();
        if let Some(slot) = snap.iter_mut().find(|d| d.path == dev.path) {
            *slot = dev.clone();
        } else {
            snap.push(dev.clone());
        }
        let _ = tx.send(DiscoveryEvent::DeviceFound(dev));
    }
}

/// Extract a `DiscoveredDevice` from an `org.bluez.Device1`
/// props dict.
fn decode_device(path: &str, device_dict: &VariantDict) -> Option<DiscoveredDevice> {
    // `VariantDict::lookup::<T>("key")` returns
    // `Result<Option<T>, ...>`. We collapse both errors to
    // `None` with `.ok().and_then(|inner| inner)`.
    fn dict_lookup<T>(dict: &VariantDict, key: &str) -> Option<T>
    where
        T: FromVariant,
    {
        match dict.lookup::<T>(key) {
            Ok(Some(v)) => Some(v),
            _ => None,
        }
    }
    let address: String = dict_lookup(device_dict, "Address")?;
    let name: String = dict_lookup(device_dict, "Name").unwrap_or_default();
    let paired: bool = dict_lookup(device_dict, "Paired").unwrap_or(false);
    let connected: bool = dict_lookup(device_dict, "Connected").unwrap_or(false);
    let uuids: Vec<String> = dict_lookup(device_dict, "UUIDs").unwrap_or_default();
    let modalias: String = dict_lookup(device_dict, "Modalias").unwrap_or_default();
    let is_bose = is_bose_modalias(&modalias)
        || uuids.iter().any(|u| {
            BOSE_UUID.eq_ignore_ascii_case(u) || BOSE_COMPANY_UUID.eq_ignore_ascii_case(u)
        });

    Some(DiscoveredDevice {
        path: path.to_string(),
        address,
        name,
        paired,
        connected,
        is_bose,
    })
}

/// Product id of the SoundLink Color II, the only speaker among the
/// supported devices; the GUI shows a speaker icon for it.
const SOUNDLINK_COLOR_II: u16 = 0x400d;

/// A Bose device paired with this computer, as BlueZ lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedBose {
    /// Canonical `AA:BB:CC:DD:EE:FF` address.
    pub address: String,
    /// The name the desktop shows (BlueZ `Alias`, else `Name`).
    pub name: String,
    /// True while BlueZ has a link to it.
    pub connected: bool,
    /// The product id from the `Modalias` (`bluetooth:v009EpPPPP…`).
    pub product_id: u16,
}

impl PairedBose {
    /// Build one from the `org.bluez.Device1` properties; `None`
    /// unless it is paired and its `Modalias` names Bose (`v009E`).
    pub fn from_properties(
        address: &str,
        name: &str,
        paired: bool,
        connected: bool,
        modalias: &str,
    ) -> Option<Self> {
        let product_id = bose_connect::audio_state::product_id_from_modalias(modalias)?;
        paired.then(|| Self {
            address: address.to_ascii_uppercase(),
            name: if name.is_empty() {
                address.to_ascii_uppercase()
            } else {
                name.to_owned()
            },
            connected,
            product_id,
        })
    }

    /// True for a speaker, false for headphones.
    pub fn is_speaker(&self) -> bool {
        self.product_id == SOUNDLINK_COLOR_II
    }
}

/// Every object BlueZ manages: `(object path, a{sa{sv}} interfaces)`.
/// Blocking (one `GetManagedObjects`, 1.5 s timeout). `None` when the
/// system bus or BlueZ is not reachable.
fn managed_objects() -> Option<Vec<(String, gtk::glib::Variant)>> {
    let conn =
        gtk::gio::bus_get_sync(gtk::gio::BusType::System, None::<&gtk::gio::Cancellable>).ok()?;
    let body = conn
        .call_sync(
            Some(BLUEZ_BUS_NAME),
            OBJECT_MANAGER_OBJECT_PATH,
            BLUEZ_OBJECT_MANAGER,
            "GetManagedObjects",
            None,
            None,
            gtk::gio::DBusCallFlags::NONE,
            1_500,
            None::<&gtk::gio::Cancellable>,
        )
        .ok()?;
    // The reply is a tuple holding the `a{oa{sa{sv}}}` dict.
    let objects = body.try_child_value(0).unwrap_or(body);
    let mut entries = Vec::new();
    for i in 0..objects.n_children() {
        let Some(entry) = objects.try_child_value(i) else {
            continue;
        };
        let path = entry
            .try_child_value(0)
            .and_then(|v| v.str().map(str::to_owned));
        let Some(path) = path else { continue };
        let Some(ifaces) = entry.try_child_value(1) else {
            continue;
        };
        // `ifaces` is `a{sa{sv}}`; only its `a{sv}` values fit a
        // `VariantDict`.
        entries.push((path, ifaces));
    }
    Some(entries)
}

/// The Bose devices paired with this computer, sorted by name.
/// Blocking; `None` when BlueZ is not reachable.
pub fn paired_bose_devices() -> Option<Vec<PairedBose>> {
    let mut devices: Vec<PairedBose> = managed_objects()?
        .iter()
        .filter_map(|(_, ifaces)| {
            let props = VariantDict::new(Some(&interface_props(ifaces, BLUEZ_DEVICE_INTERFACE)?));
            let text = |key: &str| props.lookup::<String>(key).ok().flatten();
            let flag = |key: &str| props.lookup::<bool>(key).ok().flatten().unwrap_or(false);
            let name = text("Alias").or_else(|| text("Name")).unwrap_or_default();
            PairedBose::from_properties(
                &text("Address")?,
                &name,
                flag("Paired"),
                flag("Connected"),
                &text("Modalias").unwrap_or_default(),
            )
        })
        .collect();
    devices.sort_by(|a, b| a.name.cmp(&b.name).then(a.address.cmp(&b.address)));
    Some(devices)
}

/// How BlueZ sees the audio link to the device at `address`: its
/// `org.bluez.Device1` and the `org.bluez.MediaTransport1` objects
/// that point at it. Blocking (one `GetManagedObjects`, 1.5 s
/// timeout); safe to call off the main thread. `None` when the
/// system bus or BlueZ is not reachable.
pub fn audio_state(address: &str) -> Option<bose_connect::AudioState> {
    let entries = managed_objects()?;
    let device = entries.iter().find_map(|(path, ifaces)| {
        let props = VariantDict::new(Some(&interface_props(ifaces, BLUEZ_DEVICE_INTERFACE)?));
        let addr: String = props.lookup("Address").ok().flatten()?;
        addr.eq_ignore_ascii_case(address).then(|| {
            let connected: bool = props.lookup("Connected").ok().flatten().unwrap_or(false);
            (path.clone(), connected)
        })
    });
    let Some((device_path, connected)) = device else {
        return Some(bose_connect::AudioState::classify::<&str>(None, &[]));
    };
    let transports: Vec<String> = entries
        .iter()
        .filter_map(|(_, ifaces)| {
            let props =
                VariantDict::new(Some(&interface_props(ifaces, BLUEZ_TRANSPORT_INTERFACE)?));
            let device = props.lookup_value("Device", None)?;
            if device.str() != Some(device_path.as_str()) {
                return None;
            }
            Some(
                props
                    .lookup::<String>("State")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| "idle".to_owned()),
            )
        })
        .collect();
    Some(bose_connect::AudioState::classify(
        Some(connected),
        &transports,
    ))
}

/// Audio profiles this computer drops before a party-mode join with
/// another music source: A2DP sink, AVRCP target and controller, HFP.
const AUDIO_PROFILE_UUIDS: [&str; 4] = [
    "0000110b-0000-1000-8000-00805f9b34fb",
    "0000110c-0000-1000-8000-00805f9b34fb",
    "0000110e-0000-1000-8000-00805f9b34fb",
    "0000111e-0000-1000-8000-00805f9b34fb",
];

/// Disconnect this computer's audio profiles from the device at
/// `address` (`org.bluez.Device1.DisconnectProfile`), keeping the
/// Bluetooth link the open control connection uses. Returns how many
/// profiles BlueZ disconnected. Blocking.
pub fn disconnect_audio_profiles(address: &str) -> Result<usize> {
    let entries = managed_objects().ok_or_else(|| anyhow::anyhow!("BlueZ is not reachable"))?;
    let path = entries
        .iter()
        .find_map(|(path, ifaces)| {
            let props = VariantDict::new(Some(&interface_props(ifaces, BLUEZ_DEVICE_INTERFACE)?));
            let addr: String = props.lookup("Address").ok().flatten()?;
            addr.eq_ignore_ascii_case(address).then(|| path.clone())
        })
        .ok_or_else(|| anyhow::anyhow!("BlueZ does not know {address}"))?;
    let conn = gtk::gio::bus_get_sync(gtk::gio::BusType::System, None::<&gtk::gio::Cancellable>)?;
    let mut disconnected = 0;
    for uuid in AUDIO_PROFILE_UUIDS {
        let result = conn.call_sync(
            Some(BLUEZ_BUS_NAME),
            &path,
            BLUEZ_DEVICE_INTERFACE,
            "DisconnectProfile",
            Some(&(uuid,).to_variant()),
            None,
            gtk::gio::DBusCallFlags::NONE,
            5_000,
            None::<&gtk::gio::Cancellable>,
        );
        match result {
            Ok(_) => disconnected += 1,
            // "Not connected" and the like: nothing to drop.
            Err(e) => tracing::debug!(target: "bluez", "DisconnectProfile {uuid}: {e}"),
        }
    }
    Ok(disconnected)
}

/// Address of this computer's Bluetooth adapter (the first
/// `org.bluez.Adapter1` by object path), as `AA:BB:CC:DD:EE:FF`.
/// Blocking; `None` when BlueZ is not reachable or lists no adapter.
pub fn adapter_address() -> Option<String> {
    let mut adapters: Vec<(String, String)> = managed_objects()?
        .iter()
        .filter_map(|(path, ifaces)| {
            let props = VariantDict::new(Some(&interface_props(ifaces, BLUEZ_ADAPTER_INTERFACE)?));
            let address: String = props.lookup("Address").ok().flatten()?;
            Some((path.clone(), address.to_ascii_uppercase()))
        })
        .collect();
    adapters.sort();
    adapters.into_iter().next().map(|(_, address)| address)
}

/// Sample rate of the SBC audio link from this computer to the
/// device at `address`, read from the `Configuration` of its
/// `org.bluez.MediaTransport1`. Blocking; `None` when there is no
/// SBC transport (or BlueZ is not reachable).
pub fn audio_sample_rate(address: &str) -> Option<u32> {
    let entries = managed_objects()?;
    let device_path = entries.iter().find_map(|(path, ifaces)| {
        let props = VariantDict::new(Some(&interface_props(ifaces, BLUEZ_DEVICE_INTERFACE)?));
        let addr: String = props.lookup("Address").ok().flatten()?;
        addr.eq_ignore_ascii_case(address).then(|| path.clone())
    })?;
    entries.iter().find_map(|(_, ifaces)| {
        let props = VariantDict::new(Some(&interface_props(ifaces, BLUEZ_TRANSPORT_INTERFACE)?));
        let device = props.lookup_value("Device", None)?;
        if device.str() != Some(device_path.as_str()) {
            return None;
        }
        let codec: u8 = props.lookup("Codec").ok().flatten()?;
        let config: Vec<u8> = props.lookup("Configuration").ok().flatten()?;
        crate::services::audio::sbc_sample_rate(codec, &config)
    })
}

/// Set the AVRCP absolute volume (`org.bluez.MediaTransport1.Volume`,
/// `0..=127`) of this computer's audio link to the device at
/// `address`. The desktop's volume follows it, and BlueZ sends it to
/// the device. Blocking. `Ok(false)` when no transport to the device
/// has a `Volume` (no audio link from this computer, or no absolute
/// volume on it).
pub fn set_transport_volume(address: &str, volume: u16) -> Result<bool> {
    let entries = managed_objects().ok_or_else(|| anyhow::anyhow!("BlueZ is not reachable"))?;
    let Some(device_path) = entries.iter().find_map(|(path, ifaces)| {
        let props = VariantDict::new(Some(&interface_props(ifaces, BLUEZ_DEVICE_INTERFACE)?));
        let addr: String = props.lookup("Address").ok().flatten()?;
        addr.eq_ignore_ascii_case(address).then(|| path.clone())
    }) else {
        return Ok(false);
    };
    let Some(transport) = entries.iter().find_map(|(path, ifaces)| {
        let props = VariantDict::new(Some(&interface_props(ifaces, BLUEZ_TRANSPORT_INTERFACE)?));
        let device = props.lookup_value("Device", None)?;
        let has_volume = props.lookup_value("Volume", None).is_some();
        (device.str() == Some(device_path.as_str()) && has_volume).then(|| path.clone())
    }) else {
        return Ok(false);
    };
    let conn = gtk::gio::bus_get_sync(gtk::gio::BusType::System, None::<&gtk::gio::Cancellable>)?;
    conn.call_sync(
        Some(BLUEZ_BUS_NAME),
        &transport,
        "org.freedesktop.DBus.Properties",
        "Set",
        Some(&(BLUEZ_TRANSPORT_INTERFACE, "Volume", volume.to_variant()).to_variant()),
        None,
        gtk::gio::DBusCallFlags::NONE,
        1_500,
        None::<&gtk::gio::Cancellable>,
    )?;
    tracing::debug!(target: "bluez", "{transport} Volume = {volume}");
    Ok(true)
}

/// A level on the device's scale (`0..=max`) as an AVRCP absolute
/// volume (`0..=127`). Rounded, so the device's own rounding back to
/// its scale gives the same level.
pub fn avrcp_volume(level: u8, max: u8) -> u16 {
    if max == 0 {
        return 0;
    }
    let level = u32::from(level.min(max));
    ((level * 127 + u32::from(max) / 2) / u32::from(max)) as u16
}

/// The `a{sv}` properties of `interface` in an `a{sa{sv}}`
/// interface dict.
fn interface_props(ifaces: &gtk::glib::Variant, interface: &str) -> Option<gtk::glib::Variant> {
    (0..ifaces.n_children()).find_map(|i| {
        let entry = ifaces.try_child_value(i)?;
        (entry.try_child_value(0)?.str()? == interface)
            .then(|| entry.try_child_value(1))
            .flatten()
    })
}

/// Convenience map keyed by path — used by tests that walk
/// the discovery state.
#[allow(dead_code)]
pub fn indexed_snapshot(devices: &[DiscoveredDevice]) -> HashMap<String, DiscoveredDevice> {
    devices
        .iter()
        .map(|d| (d.path.clone(), d.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        affects_link, avrcp_volume, is_bose_modalias, PairedBose, BLUEZ_DEVICE_INTERFACE,
        BLUEZ_TRANSPORT_INTERFACE,
    };
    use gtk::glib::prelude::ToVariant;

    #[test]
    fn only_shown_properties_affect_the_link() {
        let signal = |interface: &str, key: &str| {
            let changed = gtk::glib::VariantDict::new(None);
            changed.insert(key, true);
            let signal = gtk::glib::Variant::tuple_from_iter([
                interface.to_variant(),
                changed.end(),
                Vec::<String>::new().to_variant(),
            ]);
            assert_eq!(signal.type_().as_str(), "(sa{sv}as)");
            signal
        };
        assert!(affects_link(&signal(BLUEZ_DEVICE_INTERFACE, "Connected")));
        assert!(affects_link(&signal(BLUEZ_TRANSPORT_INTERFACE, "State")));
        assert!(!affects_link(&signal(BLUEZ_DEVICE_INTERFACE, "RSSI")));
        assert!(!affects_link(&signal(BLUEZ_TRANSPORT_INTERFACE, "Volume")));
        assert!(!affects_link(&signal("org.bluez.Battery1", "State")));
        assert!(!affects_link(&("x",).to_variant()));
    }

    #[test]
    fn avrcp_volume_rounds_back_to_the_same_level() {
        assert_eq!(avrcp_volume(0, 31), 0);
        assert_eq!(avrcp_volume(31, 31), 127);
        assert_eq!(avrcp_volume(50, 100), 64);
        assert_eq!(avrcp_volume(40, 0), 0);
        assert_eq!(avrcp_volume(40, 25), 127);
        // A SoundLink Color II reports `round(volume * 100 / 127)`;
        // every scale up to 127 maps back to the level it came from.
        for max in [25u8, 31, 100] {
            for level in 0..=max {
                let volume = u32::from(avrcp_volume(level, max));
                let back = (volume * u32::from(max) + 63) / 127;
                assert_eq!(back, u32::from(level), "level {level} of {max}");
            }
        }
    }

    #[test]
    fn paired_bose_needs_paired_and_the_bose_vendor() {
        let qc = PairedBose::from_properties(
            "bc:87:fa:00:00:01",
            "My QC Ultra",
            true,
            true,
            "bluetooth:v009Ep4066d0167",
        )
        .expect("paired Bose device");
        assert_eq!(qc.address, "BC:87:FA:00:00:01");
        assert_eq!(qc.product_id, 0x4066);
        assert!(qc.connected);
        assert!(!qc.is_speaker());

        let speaker = PairedBose::from_properties(
            "02:00:00:00:00:05",
            "",
            true,
            false,
            "bluetooth:v009Ep400Dd0401",
        )
        .expect("paired Bose speaker");
        assert!(speaker.is_speaker());
        assert_eq!(
            speaker.name, "02:00:00:00:00:05",
            "falls back to the address"
        );

        // Seen nearby but not paired, and a paired non-Bose device.
        assert!(PairedBose::from_properties(
            "02:00:00:00:00:06",
            "x",
            false,
            false,
            "bluetooth:v009Ep4066d0167"
        )
        .is_none());
        assert!(PairedBose::from_properties(
            "02:00:00:00:00:07",
            "Keyboard",
            true,
            true,
            "usb:v05ACp0257d0001"
        )
        .is_none());
    }

    #[test]
    fn bose_modalias() {
        assert!(is_bose_modalias("bluetooth:v009Ep4066d0167"));
        assert!(is_bose_modalias("bluetooth:v009ep400Dd0401"));
        assert!(!is_bose_modalias("usb:v05ACp0257d0001"));
        assert!(!is_bose_modalias(""));
    }
}
