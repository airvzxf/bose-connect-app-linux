//! Connects to a device, prints what it reports and, when a volume is
//! given, sets it and reads it back.
//!
//! ```bash
//! cargo run -p bose-connect --example device_tour -- AA:BB:CC:DD:EE:FF [volume]
//! ```

use std::error::Error;

use bose_connect::{BoseDevice, BoseError};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let address = args.next().ok_or("usage: device_tour <address> [volume]")?;
    let new_volume: Option<u8> = args.next().map(|v| v.parse()).transpose()?;

    // One connection serves every request; it closes on drop.
    let mut device = BoseDevice::open(&address)?;

    let (device_id, _) = device.device_id()?;
    println!("Name:     {}", device.device_status()?.name);
    println!("Device:   0x{device_id:04x}");
    println!("Firmware: {}", device.firmware_version()?);
    println!("Battery:  {}%", device.battery_level()?);

    if let Some(level) = new_volume {
        device.set_volume(level)?;
    }
    match device.volume() {
        Ok(volume) => println!("Volume:   {}/{}", volume.level, volume.max),
        // The device refuses a request it cannot serve now: each music
        // source has its own volume, so there is none without a source.
        Err(BoseError::DeviceError { .. }) => println!("Volume:   no music source"),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
