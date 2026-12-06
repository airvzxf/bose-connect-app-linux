//! Command-line interface for the Bose Connect protocol.
//!
//! This binary is a faithful Rust translation of the original
//! `src/main.c` CLI. Every flag below corresponds to one `case` in
//! the C `getopt_long` loop; the runtime semantics are preserved
//! (one RFCOMM connection per invocation, `init_connection` runs
//! before every command, the connection closes when the command
//! returns).
//!
//! Run `bose-connect-app-linux --help` for the full usage string.

mod bluez;

use std::process::ExitCode;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use bose_connect::profile::{self, Support};
use bose_connect::protocol::language_from_arg;
use bose_connect::{
    AudioModeSettings, AudioModeSlot, AudioState, BdAddr, BoseDevice, BoseError, DeviceStatus,
    DevicesConnected, EqBand, Feature, ImmersiveAudio, MediaKey, NoiseCancelling, PartyMode,
    PromptLanguage, SelfVoice, ShortcutAction, VP_ENABLE_BIT,
};
use clap::builder::styling::{AnsiColor, Styles};
use clap::{ArgGroup, Parser, ValueHint};

/// Colours of the help and error output, the same as Cargo's. Clap
/// drops them when the output is not a terminal or `NO_COLOR` is set.
const STYLES: Styles = Styles::styled()
    .header(AnsiColor::Green.on_default().bold())
    .usage(AnsiColor::Green.on_default().bold())
    .literal(AnsiColor::Cyan.on_default().bold())
    .placeholder(AnsiColor::Cyan.on_default())
    .error(AnsiColor::Red.on_default().bold())
    .valid(AnsiColor::Green.on_default().bold())
    .invalid(AnsiColor::Yellow.on_default().bold());

/// Bose Connect for Linux — control Bose headphones over RFCOMM.
///
/// The CLI is a per-invocation driver: one connection is opened,
/// the protocol handshake runs, the requested command runs, and the
/// connection closes. Use the `--info` flag for a multi-query dump.
#[derive(Debug, Parser)]
#[command(
    name = "bose-connect-app-linux",
    version,
    about,
    long_about = None,
    disable_help_flag = false,
    arg_required_else_help = false,
    styles = STYLES,
)]
#[command(group(
    // At most one command per run; `--channel` combines with any of them.
    ArgGroup::new("command").multiple(false)
))]
struct Cli {
    /// Bluetooth address of the Bose device ("AA:BB:CC:DD:EE:FF").
    #[arg(value_hint = ValueHint::Other, required = true)]
    address: String,

    /// Print all device information.
    #[arg(
        help_heading = "Device information",
        short = 'i',
        long = "info",
        group = "command"
    )]
    info: bool,

    /// Print the device status (name, language, voice-prompts, auto-off, NC).
    #[arg(
        help_heading = "Device information",
        short = 'd',
        long = "device-status",
        group = "command"
    )]
    device_status: bool,

    /// Print the firmware version.
    #[arg(
        help_heading = "Device information",
        short = 'f',
        long = "firmware-version",
        group = "command"
    )]
    firmware_version: bool,

    /// Print the serial number.
    #[arg(
        help_heading = "Device information",
        short = 's',
        long = "serial-number",
        group = "command"
    )]
    serial_number: bool,

    /// Print the battery level as a percent.
    #[arg(
        help_heading = "Device information",
        short = 'b',
        long = "battery-level",
        group = "command"
    )]
    battery_level: bool,

    /// Print the device id and index revision.
    #[arg(
        help_heading = "Device information",
        long = "device-id",
        group = "command"
    )]
    device_id: bool,

    /// Print the device's BT address.
    #[arg(
        help_heading = "Device information",
        long = "device-bd-addr",
        group = "command"
    )]
    device_bd_addr: bool,

    /// Switch the audio mode (QC Ultra, QC45). mode: its name (quiet,
    /// aware, immersion, …) or its slot index.
    #[arg(
        help_heading = "Sound",
        short = 'm',
        long = "audio-mode",
        value_name = "MODE",
        group = "command"
    )]
    audio_mode: Option<String>,

    /// Create or change a custom audio mode (QC Ultra), e.g.
    /// `name=Focus,nc=7,immersive=still,wind=off`. nc: 0..=10 (10 is the
    /// strongest). immersive: off, still, motion. wind: on (needs nc=10), off.
    #[arg(
        help_heading = "Sound",
        long = "save-mode",
        value_name = "SETTINGS",
        group = "command"
    )]
    save_mode: Option<String>,

    /// Delete a custom audio mode (QC Ultra). mode: its name or its slot index.
    #[arg(
        help_heading = "Sound",
        long = "delete-mode",
        value_name = "MODE",
        group = "command"
    )]
    delete_mode: Option<String>,

    /// Change the noise-cancelling level. level: high, low, off. On
    /// the QC Ultra and QC45, use --audio-mode instead. On the NC 700,
    /// level: off, high or 0..=10 (0 is off, as in the Bose Music app).
    #[arg(
        help_heading = "Sound",
        short = 'c',
        long = "noise-cancelling",
        value_name = "LEVEL",
        group = "command"
    )]
    noise_cancelling: Option<String>,

    /// Set equalizer bands (QC Ultra, QC45, NC 700), e.g. `bass=4,mid=0,treble=-3`. Each in -10..=10.
    #[arg(
        help_heading = "Sound",
        long = "equalizer",
        value_name = "BANDS",
        group = "command"
    )]
    equalizer: Option<String>,

    /// Immersive audio (QC Ultra). setting: off, still, motion.
    #[arg(
        help_heading = "Sound",
        long = "immersive-audio",
        value_name = "SETTING",
        group = "command"
    )]
    immersive_audio: Option<String>,

    /// Change the self-voice level. level: high, medium, low, off.
    #[arg(
        help_heading = "Sound",
        short = 'e',
        long = "self-voice",
        value_name = "LEVEL",
        group = "command"
    )]
    self_voice: Option<String>,

    /// Set the volume. The range is device-specific (e.g. 0..=25 on a QC35 II)
    #[arg(
        help_heading = "Playback",
        long = "set-volume",
        value_name = "LEVEL",
        group = "command"
    )]
    set_volume: Option<u8>,

    /// Print the volume of the active source and the device's scale.
    #[arg(help_heading = "Playback", long = "get-volume", group = "command")]
    get_volume: bool,

    /// Send a media key. key: pause (play/pause), pause-only, next, prev
    #[arg(
        help_heading = "Playback",
        long = "send-media-key",
        value_name = "KEY",
        group = "command"
    )]
    send_media_key: Option<String>,

    /// Print the active audio source's BT address.
    #[arg(help_heading = "Playback", long = "active-device", group = "command")]
    active_device: bool,

    /// Print what the music source plays: state, position, title, artist, album
    #[arg(help_heading = "Playback", long = "music-status", group = "command")]
    music_status: bool,

    /// Change the device name.
    #[arg(
        help_heading = "Settings",
        short = 'n',
        long = "name",
        value_name = "NAME",
        group = "command"
    )]
    name: Option<String>,

    /// Change the auto-off time. minutes: never, 5, 20, 40, 60, 180, or 1440
    /// (24 hours, QC Ultra only).
    #[arg(
        help_heading = "Settings",
        short = 'o',
        long = "auto-off",
        value_name = "MINUTES",
        group = "command"
    )]
    auto_off: Option<String>,

    /// Change the prompt language.
    #[arg(
        help_heading = "Settings",
        short = 'l',
        long = "prompt-language",
        value_name = "LANG",
        group = "command"
    )]
    prompt_language: Option<String>,

    /// Toggle voice prompts. switch: on, off.
    #[arg(
        help_heading = "Settings",
        short = 'v',
        long = "voice-prompts",
        value_name = "SWITCH",
        group = "command"
    )]
    voice_prompts: Option<String>,

    /// Print how BlueZ sees the device's audio link to this computer,
    /// without opening a Bose connection.
    #[arg(
        help_heading = "Device information",
        long = "audio-state",
        group = "command"
    )]
    audio_state: bool,

    /// Announce the battery level at power-on (QC Ultra). switch: on, off.
    #[arg(
        help_heading = "Settings",
        long = "battery-prompt",
        value_name = "SWITCH",
        group = "command"
    )]
    battery_prompt: Option<String>,

    /// Pause when the headphones come off and resume when they go on (QC Ultra). switch: on, off.
    #[arg(
        help_heading = "Settings",
        long = "auto-play-pause",
        value_name = "SWITCH",
        group = "command"
    )]
    auto_play_pause: Option<String>,

    /// Answer calls by putting the headphones on (QC Ultra). switch: on, off.
    #[arg(
        help_heading = "Settings",
        long = "auto-answer",
        value_name = "SWITCH",
        group = "command"
    )]
    auto_answer: Option<String>,

    /// Start in the last audio mode used (QC Ultra, QC45) or at the last
    /// noise-cancelling step (NC 700). switch: on, off.
    #[arg(
        help_heading = "Settings",
        long = "remember-mode",
        value_name = "SWITCH",
        group = "command"
    )]
    remember_mode: Option<String>,

    /// Switch off after an hour without motion (NC 700). switch: on, off.
    #[arg(
        help_heading = "Settings",
        long = "motion-auto-off",
        value_name = "SWITCH",
        group = "command"
    )]
    motion_auto_off: Option<String>,

    /// Set the three noise-cancelling favourites (NC 700), e.g. `10,5,0`
    /// (0 is off, 10 is the strongest).
    #[arg(
        help_heading = "Sound",
        long = "nc-favorites",
        value_name = "LEVELS",
        group = "command"
    )]
    nc_favorites: Option<String>,

    /// Print what the device sends on its own (button presses, battery,
    /// setting changes) for this many seconds.
    #[arg(
        help_heading = "Advanced",
        long = "watch",
        value_name = "SECONDS",
        group = "command"
    )]
    watch: Option<u64>,

    /// Touch-and-hold shortcut of the right earcup (QC Ultra, QC45, NC 700). action: battery,
    /// immersive, assistant, spotify, wake-word (NC 700), off.
    #[arg(
        help_heading = "Settings",
        long = "shortcut",
        value_name = "ACTION",
        group = "command"
    )]
    shortcut: Option<String>,

    /// Print the list of paired devices.
    #[arg(
        help_heading = "Paired devices",
        short = 'a',
        long = "paired-devices",
        group = "command"
    )]
    paired_devices: bool,

    /// Connect to the device at the given Bluetooth address.
    #[arg(
        help_heading = "Paired devices",
        long = "connect-device",
        value_name = "ADDRESS",
        group = "command"
    )]
    connect_device: Option<String>,

    /// Disconnect the device at the given Bluetooth address.
    #[arg(
        help_heading = "Paired devices",
        long = "disconnect-device",
        value_name = "ADDRESS",
        group = "command"
    )]
    disconnect_device: Option<String>,

    /// Remove the device at the given Bluetooth address from the pairing list.
    #[arg(
        help_heading = "Paired devices",
        long = "remove-device",
        value_name = "ADDRESS",
        group = "command"
    )]
    remove_device: Option<String>,

    /// Join the SoundLink Color II at the given address to this one
    /// (party mode). The other speaker must be on and paired with this
    /// one. Stop the music for a minute before joining when this
    /// computer is the source; see the README.
    #[arg(
        help_heading = "Party mode (SoundLink Color II)",
        long = "party-join",
        value_name = "SPEAKER",
        group = "command"
    )]
    party_join: Option<String>,

    /// Music source for `--party-join` (default: this computer's
    /// Bluetooth adapter). Give the phone's address when the phone
    /// plays the music.
    #[arg(
        help_heading = "Party mode (SoundLink Color II)",
        long = "party-source",
        value_name = "ADDRESS",
        requires = "party_join"
    )]
    party_source: Option<String>,

    /// Separate the joined speaker at the given address.
    #[arg(
        help_heading = "Party mode (SoundLink Color II)",
        long = "party-leave",
        value_name = "SPEAKER",
        group = "command"
    )]
    party_leave: Option<String>,

    /// Print or switch the party mode. mode: status, party, stereo.
    #[arg(
        help_heading = "Party mode (SoundLink Color II)",
        long = "party-mode",
        value_name = "MODE",
        group = "command"
    )]
    party_mode: Option<String>,

    /// Toggle pairing discoverability. status: on, off.
    #[arg(
        help_heading = "Paired devices",
        short = 'p',
        long = "pairing",
        value_name = "STATUS",
        group = "command"
    )]
    pairing: Option<String>,

    /// RFCOMM channel to use instead of the automatic choice
    /// (8, then 2, then 1).
    #[arg(help_heading = "Advanced", long = "channel", value_name = "CHANNEL")]
    channel: Option<u8>,

    /// Also use the features nobody has tested on this device: setters
    /// warn, and --device-status marks them "(experimental)".
    #[arg(help_heading = "Advanced", long = "experimental")]
    experimental: bool,

    /// Read every feature nobody has tested on this device and print
    /// each request and reply, as evidence for its profile. Only read
    /// requests are sent; nothing on the device changes.
    #[arg(help_heading = "Advanced", long = "probe", group = "command")]
    probe: bool,

    /// Send a raw hex packet (e.g. `0a1b2c3d`) and print the response.
    #[arg(
        help_heading = "Advanced",
        long = "send-packet",
        value_name = "HEX",
        group = "command"
    )]
    send_packet: Option<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match dispatch(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {:#}", e);
            ExitCode::from(1)
        }
    }
}

fn dispatch(cli: Cli) -> Result<()> {
    // Read BlueZ before opening the Bose connection: that connection
    // brings the Bluetooth link up by itself, and on a SoundLink Color
    // II it counts towards the speaker's connection limit.
    if cli.audio_state {
        let state = bluez::audio_state(&cli.address)?;
        println!("Audio: {}", bluez::describe(state));
        if state.needs_reconnect_hint() {
            println!("{}", bluez::RECONNECT_HINT);
        }
        return Ok(());
    }
    let audio = cli.info.then(|| bluez::audio_state(&cli.address));
    let x = cli.experimental;

    let device = match cli.channel {
        Some(channel) => BoseDevice::open_channel(&cli.address, channel),
        None => BoseDevice::open(&cli.address),
    };
    let mut device =
        device.with_context(|| format!("failed to open Bose device at {}", cli.address))?;

    // Mirror the C `do_get_information` retry/back-off pattern: each
    // sub-query gets up to 3 attempts, with a 1-second sleep between
    // failures. This survives the occasional dropped packet Bose
    // headphones emit during sustained polling.
    if cli.info {
        run_info(&mut device, x)?;
        match audio {
            Some(Ok(state)) => {
                println!("Audio: {}", bluez::describe(state));
                if state.needs_reconnect_hint() {
                    println!("{}", bluez::RECONNECT_HINT);
                }
            }
            Some(Err(e)) => println!("Audio: unavailable ({e:#})"),
            None => {}
        }
        return Ok(());
    }

    if cli.device_status {
        do_device_status(&mut device, x)?;
    } else if cli.firmware_version {
        do_firmware_version(&mut device)?;
    } else if cli.serial_number {
        do_serial_number(&mut device)?;
    } else if cli.battery_level {
        do_battery_level(&mut device)?;
    } else if cli.paired_devices {
        do_paired_devices(&mut device)?;
    } else if cli.device_id {
        do_device_id(&mut device)?;
    } else if let Some(name) = cli.name.as_deref() {
        device
            .set_name(name)
            .with_context(|| format!("setting name to {name:?}"))?;
    } else if let Some(minutes) = cli.auto_off.as_deref() {
        let parsed = parse_auto_off(minutes)?;
        device.set_auto_off(parsed)?;
    } else if let Some(level) = cli.noise_cancelling.as_deref() {
        // Re-fetch the device id so we can refuse early on devices
        // that have no NC hardware. The C code's behaviour.
        let (device_id, _) = device.device_id()?;
        if bose_connect::has_noise_cancelling_steps(device_id) {
            device.set_noise_cancelling_level(parse_noise_cancelling_level(level)?)?;
        } else {
            let parsed = parse_noise_cancelling(level)?;
            if bose_connect::has_audio_modes(device_id) {
                bail!(
                    "this device uses audio modes instead of noise-cancelling levels; use --audio-mode"
                );
            }
            check_feature(device_id, Feature::NoiseCancelling, x)?;
            device.set_noise_cancelling(parsed)?;
        }
    } else if let Some(lang) = cli.prompt_language.as_deref() {
        let parsed = language_from_arg(lang)
            .ok_or_else(|| anyhow::anyhow!("invalid prompt language argument: {lang}"))?;
        device.set_language_keep_voice_prompts(parsed)?;
    } else if let Some(switch) = cli.voice_prompts.as_deref() {
        let on = parse_voice_prompts(switch)?;
        device.set_voice_prompts(on)?;
    } else if let Some(status) = cli.pairing.as_deref() {
        let on = parse_pairing(status)?;
        // Pre-flight: refuse early on devices that don't
        // implement the pairing-toggle command. Without this
        // check the protocol would waste ~3 s (1 s per retry)
        // waiting for a response that never comes before
        // surfacing AckMismatch. The C version does not
        // short-circuit here.
        require(&mut device, Feature::PairingToggle, x)?;
        device.set_pairing(on)?;
    } else if let Some(level) = cli.self_voice.as_deref() {
        let parsed = parse_self_voice(level)?;
        // Pre-flight: refuse early on devices that don't
        // implement the self-voice command. Without this the
        // protocol would waste ~3 s (1 s per retry) waiting for
        // a response that never comes. Same rationale as the
        // pairing-toggle check above.
        require(&mut device, Feature::SelfVoice, x)?;
        device.set_self_voice(parsed)?;
    } else if let Some(addr) = cli.connect_device.as_deref() {
        let addr = parse_address(addr)?;
        do_paired_op_verify(&mut device, "connect", addr, |d, a| d.connect_device(a))?;
    } else if let Some(addr) = cli.disconnect_device.as_deref() {
        let addr = parse_address(addr)?;
        let reopen = || match cli.channel {
            Some(channel) => BoseDevice::open_channel(&cli.address, channel),
            None => BoseDevice::open(&cli.address),
        };
        do_disconnect_verify(&mut device, addr, &cli.address, reopen)?;
    } else if let Some(addr) = cli.remove_device.as_deref() {
        let addr = parse_address(addr)?;
        do_paired_op_verify(&mut device, "remove", addr, |d, a| d.remove_device(a))?;
    } else if let Some(peer) = cli.party_join.as_deref() {
        let peer = parse_address(peer)?;
        let source = match cli.party_source.as_deref() {
            Some(addr) => parse_address(addr)?,
            None => parse_address(&bluez::adapter_address()?)?,
        };
        require(&mut device, Feature::PartyMode, x)?;
        device.join_party(peer, source)?;
        println!("Joined {}; party mode", format_address(&peer));
    } else if let Some(peer) = cli.party_leave.as_deref() {
        let peer = parse_address(peer)?;
        require(&mut device, Feature::PartyMode, x)?;
        device.leave_party(peer)?;
        println!("Separated {}", format_address(&peer));
    } else if let Some(mode) = cli.party_mode.as_deref() {
        require(&mut device, Feature::PartyMode, x)?;
        match mode {
            "status" => {}
            "party" => device.set_party_mode(PartyMode::Party)?,
            "stereo" => device.set_party_mode(PartyMode::Stereo)?,
            other => bail!("invalid party mode: {other} (status, party, stereo)"),
        }
        println!("Party mode: {}", party_mode_name(device.party_mode()?));
    } else if let Some(mode) = cli.audio_mode.as_deref() {
        do_set_audio_mode(&mut device, mode, x)?;
    } else if let Some(settings) = cli.save_mode.as_deref() {
        do_save_mode(&mut device, settings, x)?;
    } else if let Some(mode) = cli.delete_mode.as_deref() {
        do_delete_mode(&mut device, mode, x)?;
    } else if let Some(hex) = cli.send_packet.as_deref() {
        do_send_packet(&mut device, hex)?;
    } else if cli.probe {
        do_probe(&mut device)?;
    } else if let Some(level) = cli.set_volume {
        let max = device.set_volume(level)?;
        println!("Volume: {} (device scale max {})", level, max);
    } else if cli.get_volume {
        let volume = device.volume()?;
        println!("Volume: {} (device scale max {})", volume.level, volume.max);
    } else if let Some(key) = cli.send_media_key.as_deref() {
        let parsed = parse_media_key(key)?;
        if matches!(parsed, MediaKey::Pause | MediaKey::PauseOnly) {
            let (device_id, _) = device.device_id()?;
            if profile::is_unsupported(device_id, Feature::PauseKey) {
                bail!(
                    "pause is refused on this device: it never completes on a QC Ultra or a \
                     QC45; on a QC Ultra it locks media control, the phone's included, until \
                     the phone reconnects, and on a QC45 it reaches some sources and not others"
                );
            }
        }
        device.send_media_key(parsed)?;
        println!("Sent media key: {:?}", parsed);
    } else if cli.active_device {
        let addr = device.active_device()?;
        println!("Active device: {}", format_address(&addr));
    } else if cli.music_status {
        print!("{}", describe_music(&device.music_status()?));
    } else if cli.device_bd_addr {
        let addr = device.device_bd_addr()?;
        println!("Device BD addr: {}", format_address(&addr));
    } else if let Some(bands) = cli.equalizer.as_deref() {
        require(&mut device, Feature::Equalizer, x)?;
        for (band, value) in parse_equalizer(bands)? {
            device
                .set_equalizer_band(band, value)
                .with_context(|| format!("setting {band:?} to {value}"))?;
        }
    } else if let Some(setting) = cli.immersive_audio.as_deref() {
        require(&mut device, Feature::ImmersiveAudio, x)?;
        device.set_immersive_audio(parse_immersive_audio(setting)?)?;
    } else if let Some(switch) = cli.battery_prompt.as_deref() {
        require(&mut device, Feature::BatteryPrompt, x)?;
        device.set_battery_prompt(parse_switch("battery-prompt", switch)?)?;
    } else if let Some(switch) = cli.auto_play_pause.as_deref() {
        require(&mut device, Feature::AutoPlayPause, x)?;
        device.set_auto_play_pause(parse_switch("auto-play-pause", switch)?)?;
    } else if let Some(switch) = cli.auto_answer.as_deref() {
        require(&mut device, Feature::AutoAnswer, x)?;
        device.set_auto_answer_calls(parse_switch("auto-answer", switch)?)?;
    } else if let Some(switch) = cli.remember_mode.as_deref() {
        let on = parse_switch("remember-mode", switch)?;
        let (device_id, _) = device.device_id()?;
        if bose_connect::has_nc_settings(device_id) {
            device.set_remember_noise_cancelling(on)?;
        } else {
            check_feature(device_id, Feature::AudioModes, x)?;
            device.set_remember_audio_mode(on)?;
        }
    } else if let Some(switch) = cli.motion_auto_off.as_deref() {
        require(&mut device, Feature::NcSettings, x)?;
        device.set_motion_auto_off(parse_switch("motion-auto-off", switch)?)?;
    } else if let Some(seconds) = cli.watch {
        do_watch(&mut device, seconds)?;
    } else if let Some(levels) = cli.nc_favorites.as_deref() {
        require(&mut device, Feature::NcSettings, x)?;
        device.set_noise_cancelling_favorites(&parse_nc_favorites(levels)?)?;
    } else if let Some(action) = cli.shortcut.as_deref() {
        let action = parse_shortcut(action)?;
        let device_id = require(&mut device, Feature::Shortcut, x)?;
        device.set_shortcut_event(bose_connect::shortcut_event(device_id), action)?;
    } else {
        // No command flag. The C code prints the usage on bare
        // invocation; mirror that.
        use clap::CommandFactory;
        let mut cmd = Cli::command();
        cmd.print_help().ok();
        println!();
        return Ok(());
    }

    Ok(())
}

/// The function blocks the Bose Music app subscribes to.
const WATCH_BLOCKS: [u8; 8] = [0, 1, 2, 4, 5, 9, 16, 18];

/// Subscribe to notifications and print every packet the device sends
/// for `seconds`, with the time since the start.
fn do_watch(device: &mut BoseDevice, seconds: u64) -> Result<()> {
    device.enable_notifications(&WATCH_BLOCKS)?;
    println!("Watching for {seconds} s; press buttons or change settings.");
    let start = std::time::Instant::now();
    let end = start + std::time::Duration::from_secs(seconds);
    while std::time::Instant::now() < end {
        if let Some(n) = device.read_notification()? {
            let hex: Vec<String> = n.payload.iter().map(|b| format!("{b:02x}")).collect();
            println!(
                "+{:>5.1}s  {:02x} {:02x}  op {}  [{}]  {}",
                start.elapsed().as_secs_f32(),
                n.block,
                n.function,
                n.operator,
                hex.join(" "),
                notification_label(n.block, n.function)
            );
        }
    }
    Ok(())
}

/// A name for the notifications seen so far; empty for the others.
fn notification_label(block: u8, function: u8) -> &'static str {
    match (block, function) {
        (0x02, 0x02) => "battery",
        (0x02, 0x0c) => "button",
        (0x01, 0x05) => "noise cancelling",
        (0x01, 0x0f) => "noise cancelling favourites",
        (0x01, 0x09) => "shortcut",
        (0x01, 0x07) => "equalizer",
        (0x05, 0x05) => "volume",
        (0x04, 0x04) => "paired devices",
        _ => "",
    }
}

fn run_info(device: &mut BoseDevice, experimental: bool) -> Result<()> {
    // C equivalent: `do_get_information` with up to 3 retries and a
    // 1-second sleep between attempts. We replicate the structure
    // here so the operator-facing log output matches the C version.
    const MAX_RETRIES: usize = 3;
    const SLEEP: Duration = Duration::from_secs(1);

    // Each sub-query prints its own banner (mirrors the C
    // `do_get_*` helpers); the retries only print on failure, so
    // successful runs are quiet between banners.
    let (id, index) =
        retry(MAX_RETRIES, SLEEP, || device.device_id()).context("getting device id")?;
    println!("Device ID: 0x{:04x} | Index: {}", id, index);
    std::thread::sleep(SLEEP);

    let serial =
        retry(MAX_RETRIES, SLEEP, || device.serial_number()).context("getting serial number")?;
    println!("Serial number: {}", serial);
    std::thread::sleep(SLEEP);

    let fw = retry(MAX_RETRIES, SLEEP, || device.firmware_version())
        .context("getting firmware version")?;
    println!("Firmware version: {}", fw);
    std::thread::sleep(SLEEP);

    let batt =
        retry(MAX_RETRIES, SLEEP, || device.battery_level()).context("getting battery level")?;
    println!("Battery level: {}", batt);
    std::thread::sleep(SLEEP);

    // device_status and paired_devices have multi-line printers in
    // the C `do_*` helpers. Reuse them so the operator-facing
    // format matches the C version byte-for-byte.
    retry(MAX_RETRIES, SLEEP, || {
        do_device_status(device, experimental)
    })
    .context("getting device status")?;
    std::thread::sleep(SLEEP);

    retry(MAX_RETRIES, SLEEP, || do_paired_devices(device)).context("getting paired devices")?;

    Ok(())
}

fn retry<T, E, F>(max: usize, sleep: Duration, mut f: F) -> Result<T, E>
where
    F: FnMut() -> Result<T, E>,
    E: std::fmt::Display,
{
    for attempt in 1..=max {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) if attempt < max => {
                eprintln!("attempt {attempt}/{max} failed: {e}; sleeping {sleep:?}");
                std::thread::sleep(sleep);
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!("loop always returns")
}

fn do_device_status(device: &mut BoseDevice, experimental: bool) -> Result<()> {
    let status = device.device_status()?;
    println!("Status:");
    println!("\tName: {}", status.name);

    // The Bose SLC II echoes the prompt-language byte with bit 7
    // set as a status indicator and the QC Ultra also sets bit 6;
    // only the low 5 bits are the language. Same workaround the C
    // code applies (commit 56917d5).
    if let Some(pl) = PromptLanguage::from_status_byte(status.language) {
        println!("\tLanguage: {}", pl.as_str());
    } else {
        println!("\tLanguage: Unknown [0x{:02x}]", status.language);
    }
    println!(
        "\tVoice Prompts: {}",
        if status.language & VP_ENABLE_BIT != 0 {
            "on"
        } else {
            "off"
        }
    );
    match status.minutes {
        Some(0) => println!("\tAuto-Off: never"),
        Some(minutes) => println!("\tAuto-Off: {}", minutes),
        None => println!("\tAuto-Off: unknown"),
    }
    if status.level != NoiseCancelling::Dne {
        let s = match status.level {
            NoiseCancelling::High => "high",
            NoiseCancelling::Low => "low",
            NoiseCancelling::Off => "off",
            NoiseCancelling::Dne => unreachable!(),
        };
        println!("\tNoise Cancelling: {}", s);
    }
    let id = status.device_id;
    let x = experimental;
    show(device, id, Feature::AudioModes, x, |device| {
        let modes = device.audio_modes()?;
        let current = device.audio_mode()?;
        let name = modes.iter().find(|(index, _)| *index == current).map_or(
            // `ff`: the current mode was changed away from its slot,
            // e.g. its immersive-audio setting.
            if current == 0xff {
                "modified"
            } else {
                "unknown"
            },
            |(_, name)| name.as_str(),
        );
        let names: Vec<&str> = modes.iter().map(|(_, name)| name.as_str()).collect();
        Ok(vec![
            ("Audio Mode", name.to_owned()),
            ("Audio Modes Available", names.join(", ")),
            ("Remember Mode", on_off(device.remember_audio_mode()?)),
        ])
    })?;
    print_settings(device, id, x)
}

fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.to_owned()
}

/// Print a feature's lines, read by `read`, when the device has the
/// feature. With `--experimental`, also when nobody has tested it on
/// this device: the lines are then marked, and a failed read is shown
/// instead of stopping the status.
fn show(
    device: &mut BoseDevice,
    device_id: u16,
    feature: Feature,
    experimental: bool,
    read: impl FnOnce(&mut BoseDevice) -> Result<Vec<(&'static str, String)>>,
) -> Result<()> {
    match profile::support(device_id, feature) {
        Support::Supported => {
            for (label, value) in read(device)? {
                println!("\t{label}: {value}");
            }
        }
        Support::Unknown if experimental => match read(device) {
            Ok(lines) => {
                for (label, value) in lines {
                    println!("\t{label}: {value} (experimental)");
                }
            }
            Err(e) => println!("\tExperimental {}: no answer ({e:#})", feature.name()),
        },
        _ => {}
    }
    Ok(())
}

/// The settings decoded on the QC Ultra (firmware 1.6.7) and the NC 700
/// (firmware 1.8.2), each printed only on the devices known to have it.
fn print_settings(device: &mut BoseDevice, id: u16, x: bool) -> Result<()> {
    show(device, id, Feature::Equalizer, x, |device| {
        let bands: Vec<String> = device
            .equalizer()?
            .iter()
            .map(|b| format!("{}={}", eq_band_name(b.band), b.value))
            .collect();
        Ok(vec![("Equalizer", bands.join(", "))])
    })?;
    show(device, id, Feature::ImmersiveAudio, x, |device| {
        let immersive = match device.immersive_audio()? {
            ImmersiveAudio::Off => "off",
            ImmersiveAudio::Still => "still",
            ImmersiveAudio::Motion => "motion",
        };
        Ok(vec![("Immersive Audio", immersive.to_owned())])
    })?;
    show(device, id, Feature::BatteryPrompt, x, |device| {
        Ok(vec![("Battery Prompt", on_off(device.battery_prompt()?))])
    })?;
    show(device, id, Feature::AutoPlayPause, x, |device| {
        Ok(vec![("Auto Play/Pause", on_off(device.auto_play_pause()?))])
    })?;
    show(device, id, Feature::AutoAnswer, x, |device| {
        Ok(vec![(
            "Auto Answer Calls",
            on_off(device.auto_answer_calls()?),
        )])
    })?;
    show(device, id, Feature::Shortcut, x, |device| {
        let shortcut = match device.shortcut()? {
            ShortcutAction::BatteryLevel => "battery",
            ShortcutAction::ImmersiveAudio => "immersive",
            ShortcutAction::VoiceAssistant => "assistant",
            ShortcutAction::Spotify => "spotify",
            ShortcutAction::ToggleWakeWord => "wake-word",
            ShortcutAction::Off => "off",
        };
        Ok(vec![("Shortcut", shortcut.to_owned())])
    })?;
    show(device, id, Feature::NoiseCancellingSteps, x, |device| {
        let nc = device.noise_cancelling_steps()?;
        let favorites: Vec<String> = device
            .noise_cancelling_favorites()?
            .levels(nc.steps)
            .iter()
            .map(u8::to_string)
            .collect();
        Ok(vec![
            (
                "Noise Cancelling",
                format!("{}/{}", nc.level(), nc.steps.saturating_sub(1)),
            ),
            ("Noise Cancelling Favorites", favorites.join(",")),
        ])
    })?;
    show(device, id, Feature::NcSettings, x, |device| {
        Ok(vec![
            (
                "Remember Last Noise Cancelling",
                on_off(device.remember_noise_cancelling()?),
            ),
            ("Motion Auto-Off", on_off(device.motion_auto_off()?)),
        ])
    })
}

/// Check that `feature` may be used on this device and return its
/// product id; see [`check_feature`].
fn require(device: &mut BoseDevice, feature: Feature, experimental: bool) -> Result<u16> {
    let (device_id, _) = device.device_id()?;
    check_feature(device_id, feature, experimental)?;
    Ok(device_id)
}

/// Refuse a feature the device is known not to have, and one nobody
/// has tested on it unless `--experimental` was given; warn when it
/// was.
fn check_feature(device_id: u16, feature: Feature, experimental: bool) -> Result<()> {
    let product = profile::product_name(device_id);
    let name = feature.name();
    match profile::support(device_id, feature) {
        Support::Supported => {}
        Support::Unsupported => bail!("the {product} does not support {name}"),
        Support::Unknown if experimental => {
            eprintln!("warning: {name} is not verified on the {product}; trying it (experimental)");
        }
        Support::Unknown => {
            bail!("{name} is not verified on the {product}; pass --experimental to try it")
        }
    }
    Ok(())
}

fn eq_band_name(band: EqBand) -> &'static str {
    match band {
        EqBand::Bass => "bass",
        EqBand::Mid => "mid",
        EqBand::Treble => "treble",
    }
}

fn do_set_audio_mode(device: &mut BoseDevice, mode: &str, experimental: bool) -> Result<()> {
    require(device, Feature::AudioModes, experimental)?;
    let modes = device.audio_modes()?;
    let (index, name) = modes
        .iter()
        .find(|(index, name)| name.eq_ignore_ascii_case(mode) || index.to_string() == mode)
        .ok_or_else(|| {
            let names: Vec<&str> = modes.iter().map(|(_, name)| name.as_str()).collect();
            anyhow::anyhow!(
                "unknown audio mode {mode:?}; available: {}",
                names.join(", ")
            )
        })?;
    device.set_audio_mode(*index)?;
    println!("Audio mode: {}", name);
    Ok(())
}

/// Every audio-mode slot, on a device with custom audio modes.
fn custom_mode_slots(device: &mut BoseDevice, experimental: bool) -> Result<Vec<AudioModeSlot>> {
    let device_id = require(device, Feature::CustomAudioModes, experimental)?;
    (0..profile::audio_mode_slots(device_id))
        .map(|index| Ok(device.audio_mode_slot(index)?))
        .collect()
}

fn do_save_mode(device: &mut BoseDevice, settings: &str, experimental: bool) -> Result<()> {
    let changes = parse_mode_settings(settings)?;
    let slots = custom_mode_slots(device, experimental)?;
    let existing = slots.iter().find(|slot| {
        slot.mode
            .as_ref()
            .is_some_and(|mode| mode.name.eq_ignore_ascii_case(&changes.name))
    });
    let slot = match existing {
        Some(slot) if !slot.editable => {
            bail!("{} is a built-in mode and cannot be changed", changes.name)
        }
        Some(slot) => slot,
        None => slots
            .iter()
            .find(|slot| slot.editable && slot.mode.is_none())
            .context("every audio mode slot is in use; delete one with --delete-mode")?,
    };
    let mode = changes.apply(slot.mode.as_ref());
    device.write_audio_mode(slot.index, &mode)?;
    println!("Saved audio mode: {} (slot {})", mode.name, slot.index);
    Ok(())
}

fn do_delete_mode(device: &mut BoseDevice, wanted: &str, experimental: bool) -> Result<()> {
    let slots = custom_mode_slots(device, experimental)?;
    let (slot, mode) = slots
        .iter()
        .filter_map(|slot| Some((slot, slot.mode.as_ref()?)))
        .find(|(slot, mode)| {
            mode.name.eq_ignore_ascii_case(wanted) || slot.index.to_string() == wanted
        })
        .with_context(|| format!("unknown audio mode {wanted:?}"))?;
    if !slot.editable {
        bail!("{} is a built-in mode and cannot be deleted", mode.name);
    }
    if device.audio_mode()? == slot.index {
        bail!(
            "{} is the current mode; switch to another one first (--audio-mode)",
            mode.name
        );
    }
    device.reset_audio_mode(slot.index)?;
    println!("Deleted audio mode: {}", mode.name);
    Ok(())
}

fn do_firmware_version(device: &mut BoseDevice) -> Result<()> {
    let v = device.firmware_version()?;
    println!("Firmware version: {}", v);
    Ok(())
}

fn do_serial_number(device: &mut BoseDevice) -> Result<()> {
    let s = device.serial_number()?;
    println!("Serial number: {}", s);
    Ok(())
}

fn do_battery_level(device: &mut BoseDevice) -> Result<()> {
    let level = device.battery_level()?;
    println!("Battery level: {}", level);
    Ok(())
}

fn do_paired_devices(device: &mut BoseDevice) -> Result<()> {
    // Retry budget for each per-device query. The Bose SLC II
    // occasionally takes more than the 1 s `SO_RCVTIMEO` to
    // reply to one of the `GET_DEVICE_INFO` packets (especially
    // for the currently-connected device, which is busy serving
    // A2DP audio at the same time). Three retries per device
    // with a 500 ms back-off is enough in practice; the original
    // C code has no per-device retry and surfaces the EAGAIN as
    // a hard failure on `--paired-devices`.
    const PER_DEVICE_RETRIES: usize = 3;
    const PER_DEVICE_BACKOFF: Duration = Duration::from_millis(500);

    let pd = device.paired_devices()?;
    println!("Paired devices: {}", pd.num_devices);
    let count = pd.connected.count().ok_or_else(|| {
        anyhow::anyhow!(
            "unknown device-connected count: 0x{:02x}",
            pd.connected as u8
        )
    })?;
    println!("\tConnected: {}", count);

    for (i, &address) in pd.addresses.iter().take(pd.num_devices).enumerate() {
        // Retry the per-device query up to PER_DEVICE_RETRIES
        // times. We log to stderr so the operator can see why
        // the second/third attempt fired.
        let info = {
            let mut last_err: Option<bose_connect::BoseError> = None;
            let mut result: Option<bose_connect::DeviceInfo> = None;
            for attempt in 1..=PER_DEVICE_RETRIES {
                match device.device_info(address) {
                    Ok(info) => {
                        result = Some(info);
                        break;
                    }
                    Err(e) => {
                        if attempt < PER_DEVICE_RETRIES {
                            eprintln!(
                                "[paired-devices] device {} attempt {}/{} failed: {e}; retrying in {:?}",
                                i, attempt, PER_DEVICE_RETRIES, PER_DEVICE_BACKOFF
                            );
                            std::thread::sleep(PER_DEVICE_BACKOFF);
                        }
                        last_err = Some(e);
                    }
                }
            }
            result.ok_or_else(|| {
                anyhow::anyhow!(
                    "device_info for paired device {} failed after {} attempts: {}",
                    i,
                    PER_DEVICE_RETRIES,
                    last_err.expect("loop either sets result or last_err")
                )
            })?
        };

        let canonical = bose_connect::address::reverse_ba2str(&info.address);
        let s = std::str::from_utf8(&canonical[..17]).unwrap_or("??:??:??:??:??:??");
        let glyph = match info.status {
            DeviceStatus::This => '!',
            DeviceStatus::Connected => '*',
            DeviceStatus::Disconnected => ' ',
        };
        let name = std::str::from_utf8(&info.name[..info.name_len]).unwrap_or("");
        println!("\tDevice: {} | {} | {}", glyph, s, name);
    }

    println!("\t[!] Indicates the current device.");
    println!("\t[*] Indicates other connected devices.");

    // Suppress unused warning for the DevicesConnected enum import
    // (kept here so future log lines can reference it without a new
    // import).
    let _: Option<DevicesConnected> = None;
    Ok(())
}

/// Run one of the paired-device operations (connect / remove) and
/// verify the effect took place by re-querying
/// `get_paired_devices` afterwards. This is the A4 layer: the
/// header-based reply check at the protocol level (A2) tells us the
/// device didn't return an error, but the device may have
/// silently rejected the command (e.g. it doesn't support
/// `REMOVE_DEVICE` while in party-mode). The verification step
/// closes that gap by checking the Bose's own view of the world.
fn do_paired_op_verify<F>(
    device: &mut BoseDevice,
    op: &str,
    address: BdAddr,
    mut action: F,
) -> Result<()>
where
    F: FnMut(&mut BoseDevice, BdAddr) -> Result<(), bose_connect::BoseError>,
{
    const MAX_ATTEMPTS: usize = 3;
    const RETRY_BACKOFF: Duration = Duration::from_secs(1);

    // Snapshot paired devices BEFORE the operation, so we know
    // whether the address was already in the list (in which
    // case connect is a no-op verify, and remove is the only
    // operation with a clear before/after diff).
    let before = snapshot_paired_addresses(device)?;

    let canonical = format_address(&address);
    eprintln!("[paired-op:{op}] target = {canonical}");

    for attempt in 1..=MAX_ATTEMPTS {
        match action(device, address) {
            Ok(()) => {
                eprintln!("[paired-op:{op}] attempt {attempt}/{MAX_ATTEMPTS}: protocol OK");
            }
            // The NC 700 sends no final result for a remove: the state
            // check below is the test, and waiting again would only
            // repeat the 15 s.
            Err(BoseError::Io(ref io)) if io.kind() == std::io::ErrorKind::TimedOut => {
                eprintln!(
                    "[paired-op:{op}] attempt {attempt}/{MAX_ATTEMPTS}: no final result; checking the device"
                );
            }
            Err(e) => {
                // An ERROR packet is the device's answer; asking again
                // gets the same one. A lost link cannot carry a retry.
                if attempt < MAX_ATTEMPTS
                    && !matches!(e, BoseError::DeviceError { .. })
                    && !is_link_lost(&e)
                {
                    eprintln!(
                        "[paired-op:{op}] attempt {attempt}/{MAX_ATTEMPTS}: protocol error: {e}; retrying in {RETRY_BACKOFF:?}"
                    );
                    std::thread::sleep(RETRY_BACKOFF);
                    continue;
                }
                return Err(anyhow::anyhow!(
                    "{op} {canonical} failed after {MAX_ATTEMPTS} attempts: {e}"
                ));
            }
        }

        // Protocol said OK — verify the device's internal state
        // actually changed.
        let after = snapshot_paired_addresses(device)?;
        if op == "connect" && !wait_for_status(device, address, true).unwrap_or(false) {
            if attempt < MAX_ATTEMPTS {
                eprintln!(
                    "[paired-op:{op}] attempt {attempt}/{MAX_ATTEMPTS}: protocol OK but the device is not connected; retrying"
                );
                std::thread::sleep(RETRY_BACKOFF);
                continue;
            }
            return Err(anyhow::anyhow!(
                "connect {canonical}: the device acknowledged the request but is not connected"
            ));
        }
        let op_result = verify_paired_change(op, &before, &after, &address);
        match op_result {
            Ok(()) => {
                eprintln!(
                    "[paired-op:{op}] verified state change after {attempt}/{MAX_ATTEMPTS} attempts"
                );
                return Ok(());
            }
            Err(verify_err) => {
                if attempt < MAX_ATTEMPTS {
                    eprintln!(
                        "[paired-op:{op}] attempt {attempt}/{MAX_ATTEMPTS}: protocol OK but state unchanged ({verify_err}); retrying"
                    );
                    std::thread::sleep(RETRY_BACKOFF);
                    continue;
                }
                return Err(anyhow::anyhow!(
                    "{op} {canonical}: protocol returned OK but the device state never changed ({verify_err}). \
                     The command was likely rejected silently. Check the device's pairing list manually."
                ));
            }
        }
    }
    unreachable!("loop returns or continues")
}

/// Disconnect `address` from the headphones at `headset` and check that
/// it really dropped.
///
/// When `address` is this computer, the headphones close the control
/// link as soon as they obey (QC35 II, firmware 4.8.1: the read fails
/// with "connection reset by peer" 0.1 s after the request). That reset
/// is the expected outcome, not an error: BlueZ is asked instead,
/// because reopening the link would connect this computer again.
///
/// For any other address, the headphones' own view is polled with
/// `device_info` until the address reads as disconnected. A QC35 II
/// (firmware 4.8.1) whose link to this computer was opened shortly
/// before also resets that link about 50 ms after disconnecting another
/// source; the link is then opened again with `reopen` for the check.
fn do_disconnect_verify<R>(
    device: &mut BoseDevice,
    address: BdAddr,
    headset: &str,
    reopen: R,
) -> Result<()>
where
    R: Fn() -> Result<BoseDevice, BoseError>,
{
    const MAX_ATTEMPTS: usize = 3;
    const RETRY_BACKOFF: Duration = Duration::from_secs(1);

    let canonical = format_address(&address);
    eprintln!("[paired-op:disconnect] target = {canonical}");

    if device.device_info(address)?.status == DeviceStatus::This {
        match device.disconnect_device(address) {
            Ok(()) => eprintln!("[paired-op:disconnect] protocol OK"),
            Err(e) if is_link_lost(&e) => {
                eprintln!("[paired-op:disconnect] the headphones closed the link to this computer")
            }
            Err(e) => bail!("disconnect {canonical} failed: {e}"),
        }
        for _ in 0..10 {
            if matches!(bluez::audio_state(headset), Ok(AudioState::Disconnected)) {
                eprintln!("[paired-op:disconnect] verified: BlueZ reports {headset} disconnected");
                return Ok(());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        bail!("disconnect {canonical}: the request was sent but BlueZ still reports {headset} connected");
    }

    for attempt in 1..=MAX_ATTEMPTS {
        match device.disconnect_device(address) {
            Ok(()) => {
                eprintln!("[paired-op:disconnect] attempt {attempt}/{MAX_ATTEMPTS}: protocol OK");
            }
            Err(BoseError::Io(ref io)) if io.kind() == std::io::ErrorKind::TimedOut => {
                eprintln!(
                    "[paired-op:disconnect] attempt {attempt}/{MAX_ATTEMPTS}: no final result; checking the device"
                );
            }
            Err(e) => {
                if attempt < MAX_ATTEMPTS
                    && !matches!(e, BoseError::DeviceError { .. })
                    && !is_link_lost(&e)
                {
                    eprintln!(
                        "[paired-op:disconnect] attempt {attempt}/{MAX_ATTEMPTS}: protocol error: {e}; retrying in {RETRY_BACKOFF:?}"
                    );
                    std::thread::sleep(RETRY_BACKOFF);
                    continue;
                }
                bail!("disconnect {canonical} failed: {e}");
            }
        }
        let mut disconnected = wait_for_status(device, address, false);
        if let Err(ref e) = disconnected {
            eprintln!("[paired-op:disconnect] the link closed ({e}); opening it again to check");
            *device = reopen().with_context(|| format!("failed to open {headset} again"))?;
            disconnected = wait_for_status(device, address, false);
        }
        if disconnected? {
            eprintln!(
                "[paired-op:disconnect] verified state change after {attempt}/{MAX_ATTEMPTS} attempts"
            );
            return Ok(());
        }
        if attempt < MAX_ATTEMPTS {
            eprintln!(
                "[paired-op:disconnect] attempt {attempt}/{MAX_ATTEMPTS}: protocol OK but the device is still connected; retrying"
            );
            std::thread::sleep(RETRY_BACKOFF);
        }
    }
    bail!("disconnect {canonical}: the device acknowledged the request but is still connected")
}

/// The control link itself is gone: the same socket cannot carry a
/// retry or any further request.
fn is_link_lost(e: &BoseError) -> bool {
    use std::io::ErrorKind;
    match e {
        BoseError::Io(io) => matches!(
            io.kind(),
            ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::NotConnected
                | ErrorKind::BrokenPipe
                | ErrorKind::UnexpectedEof
        ),
        BoseError::ShortRead { .. } => true,
        _ => false,
    }
}

/// Poll the headphones' own view of `address` for a few seconds until it
/// reads as connected (`connected`) or disconnected (the NC 700 never
/// sends a final result for a connect). Stops at once with the error
/// when the link itself is lost.
fn wait_for_status(
    device: &mut BoseDevice,
    address: BdAddr,
    connected: bool,
) -> Result<bool, BoseError> {
    for _ in 0..5 {
        match device.device_info(address) {
            Ok(info) if (info.status != DeviceStatus::Disconnected) == connected => {
                return Ok(true)
            }
            Err(e) if is_link_lost(&e) => return Err(e),
            _ => {}
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Ok(false)
}

fn snapshot_paired_addresses(
    device: &mut BoseDevice,
) -> Result<std::collections::BTreeSet<[u8; 6]>> {
    let pd = device.paired_devices()?;
    Ok(pd.addresses[..pd.num_devices]
        .iter()
        .map(|bd| bd.b)
        .collect())
}

fn verify_paired_change(
    op: &str,
    _before: &std::collections::BTreeSet<[u8; 6]>,
    after: &std::collections::BTreeSet<[u8; 6]>,
    address: &BdAddr,
) -> Result<(), &'static str> {
    match op {
        "connect" => {
            if after.contains(&address.b) {
                Ok(())
            } else {
                Err("connect accepted by protocol but address is not in the post-snapshot")
            }
        }
        "remove" => {
            if !after.contains(&address.b) {
                Ok(())
            } else {
                Err("remove accepted by protocol but address is still in the post-snapshot")
            }
        }
        _ => Err("unknown paired-op"),
    }
}

fn format_address(address: &BdAddr) -> String {
    let canonical = bose_connect::address::reverse_ba2str(address);
    std::str::from_utf8(&canonical[..17])
        .unwrap_or("??:??:??:??:??:??")
        .to_string()
}

fn do_device_id(device: &mut BoseDevice) -> Result<()> {
    let (id, index) = device.device_id()?;
    println!("Device ID: 0x{:04x} | Index: {}", id, index);
    Ok(())
}

fn do_send_packet(device: &mut BoseDevice, hex: &str) -> Result<()> {
    let bytes = bose_connect::util::parse_hex_packet(hex)?;
    let received = bose_connect::protocol::send_packet(device.connection(), &bytes)?;
    print!("Received package:\n\t");
    for b in &received {
        print!("{:02x} ", b);
    }
    println!();
    Ok(())
}

/// Send the read requests of every feature whose support on this
/// product is unknown, and print each request with the reply, an ERROR
/// code or the lack of an answer. Features already verified are not
/// asked again.
fn do_probe(device: &mut BoseDevice) -> Result<()> {
    let (id, _) = device.device_id()?;
    let firmware = device.firmware_version()?;
    // An unknown product's name already carries its id.
    let product = match profile::lookup(id) {
        Some(p) => format!("{} (0x{id:04x})", p.name),
        None => profile::product_name(id),
    };
    println!("Probe of {product}, firmware {firmware}:");
    let mut unknown = 0;
    for feature in Feature::ALL {
        if profile::support(id, feature) != Support::Unknown {
            continue;
        }
        unknown += 1;
        let functions = feature.probe_functions();
        if functions.is_empty() {
            println!("\t{}: not probed (no read request)", feature.name());
            continue;
        }
        for &(block, function) in functions {
            let result = bose_connect::protocol::probe(device.connection(), block, function);
            println!(
                "\t{}: {}",
                feature.name(),
                describe_probe(block, function, &result)
            );
        }
    }
    if unknown == 0 {
        println!("\tEvery feature is verified on this product; nothing to probe.");
    }
    Ok(())
}

/// One probe result as `> request < reply`, with the ERROR code
/// spelled out, or `no answer` with the reason.
fn describe_probe(block: u8, function: u8, result: &bose_connect::BoseResult<Vec<u8>>) -> String {
    let request = format!("> {block:02x} {function:02x} 01 00");
    match result {
        Ok(reply) => {
            let hex: Vec<String> = reply.iter().map(|b| format!("{b:02x}")).collect();
            let mut line = format!("{request} < {}", hex.join(" "));
            if reply.get(2) == Some(&0x04) {
                let code = reply.get(4).copied().unwrap_or(0);
                line.push_str(&format!(" (error 0x{code:02x})"));
            }
            line
        }
        Err(bose_connect::BoseError::Io(e))
            if matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) =>
        {
            format!("{request}: no answer")
        }
        Err(e) => format!("{request}: no answer ({e})"),
    }
}

// ---------------------------------------------------------------------------
// Parsing helpers. Mirror the C `do_set_*` argument parsers so the
// operator-facing error messages match the original CLI.
// ---------------------------------------------------------------------------

fn parse_auto_off(s: &str) -> Result<bose_connect::AutoOff> {
    bose_connect::AutoOff::from_arg(s)
        .ok_or_else(|| anyhow::anyhow!("invalid auto-off argument: {s}"))
}

fn parse_noise_cancelling(s: &str) -> Result<NoiseCancelling> {
    Ok(match s {
        "high" => NoiseCancelling::High,
        "low" => NoiseCancelling::Low,
        "off" => NoiseCancelling::Off,
        _ => bail!("invalid noise cancelling argument: {s}"),
    })
}

/// The NC 700 level as the Bose Music app shows it: `0` (off) to `10`
/// (strongest). `off` and `high` are the two ends.
fn parse_noise_cancelling_level(s: &str) -> Result<u8> {
    match s {
        "off" => Ok(0),
        "high" => Ok(10),
        _ => match s.parse::<u8>() {
            Ok(level) if level <= 10 => Ok(level),
            _ => {
                bail!("invalid noise cancelling argument: {s} (off, high or 0..=10 on this device)")
            }
        },
    }
}

/// `10,5,0`: the NC 700 favourites as the Bose Music app shows them.
fn parse_nc_favorites(s: &str) -> Result<Vec<u8>> {
    s.split(',')
        .map(|part| {
            part.trim()
                .parse::<u8>()
                .map_err(|_| anyhow::anyhow!("invalid noise cancelling favourite: {part:?}"))
        })
        .collect()
}

fn parse_voice_prompts(s: &str) -> Result<bool> {
    Ok(match s {
        "on" => true,
        "off" => false,
        _ => bail!("invalid voice prompt argument: {s}"),
    })
}

fn parse_switch(flag: &str, s: &str) -> Result<bool> {
    Ok(match s {
        "on" => true,
        "off" => false,
        _ => bail!("invalid {flag} argument: {s} (expected on or off)"),
    })
}

/// `bass=4,mid=0,treble=-3` (any subset, any order).
fn parse_equalizer(s: &str) -> Result<Vec<(EqBand, i8)>> {
    s.split(',')
        .map(|pair| {
            let (band, value) = pair.split_once('=').ok_or_else(|| {
                anyhow::anyhow!("invalid equalizer band {pair:?}: use band=value")
            })?;
            let band = match band.trim() {
                "bass" => EqBand::Bass,
                "mid" => EqBand::Mid,
                "treble" => EqBand::Treble,
                other => bail!("invalid equalizer band {other:?}: use bass, mid or treble"),
            };
            let value: i8 = value
                .trim()
                .parse()
                .with_context(|| format!("invalid equalizer value {value:?}"))?;
            Ok((band, value))
        })
        .collect()
}

/// The settings named in a `--save-mode` argument.
#[derive(Debug, Default, PartialEq)]
struct ModeChanges {
    name: String,
    noise_cancelling: Option<u8>,
    immersive_audio: Option<ImmersiveAudio>,
    wind_block: Option<bool>,
}

impl ModeChanges {
    /// The mode to store: what was not named keeps the value of
    /// `current`, or in a new mode is the strongest noise cancelling
    /// with the rest off.
    fn apply(self, current: Option<&AudioModeSettings>) -> AudioModeSettings {
        AudioModeSettings {
            name: self.name,
            prompt: current.map_or([0, 0], |mode| mode.prompt),
            noise_cancelling: self
                .noise_cancelling
                .unwrap_or_else(|| current.map_or(10, |mode| mode.noise_cancelling)),
            immersive_audio: self.immersive_audio.unwrap_or_else(|| {
                current.map_or(ImmersiveAudio::Off, |mode| mode.immersive_audio)
            }),
            wind_block: self
                .wind_block
                .unwrap_or_else(|| current.is_some_and(|mode| mode.wind_block)),
        }
    }
}

/// `name=Focus,nc=7,immersive=still,wind=off` (only the name is required).
fn parse_mode_settings(s: &str) -> Result<ModeChanges> {
    let mut changes = ModeChanges::default();
    for pair in s.split(',') {
        let (key, value) = pair
            .split_once('=')
            .with_context(|| format!("invalid mode setting {pair:?}: use setting=value"))?;
        let value = value.trim();
        match key.trim() {
            "name" => changes.name = value.to_owned(),
            "nc" => {
                changes.noise_cancelling = Some(
                    value
                        .parse()
                        .with_context(|| format!("invalid nc value {value:?}"))?,
                );
            }
            "immersive" => changes.immersive_audio = Some(parse_immersive_audio(value)?),
            "wind" => changes.wind_block = Some(parse_switch("wind", value)?),
            other => {
                bail!("invalid mode setting {other:?}: use name, nc, immersive or wind")
            }
        }
    }
    if changes.name.is_empty() {
        bail!("the mode needs a name: name=Focus");
    }
    Ok(changes)
}

fn parse_immersive_audio(s: &str) -> Result<ImmersiveAudio> {
    Ok(match s {
        "off" => ImmersiveAudio::Off,
        "still" => ImmersiveAudio::Still,
        "motion" => ImmersiveAudio::Motion,
        _ => bail!("invalid immersive-audio argument: {s} (expected off, still or motion)"),
    })
}

fn parse_shortcut(s: &str) -> Result<ShortcutAction> {
    Ok(match s {
        "battery" => ShortcutAction::BatteryLevel,
        "immersive" => ShortcutAction::ImmersiveAudio,
        "assistant" => ShortcutAction::VoiceAssistant,
        "spotify" => ShortcutAction::Spotify,
        "wake-word" => ShortcutAction::ToggleWakeWord,
        "off" => ShortcutAction::Off,
        _ => bail!(
            "invalid shortcut argument: {s} (expected battery, immersive, assistant, spotify, wake-word or off)"
        ),
    })
}

fn parse_pairing(s: &str) -> Result<bool> {
    Ok(match s {
        "on" => true,
        "off" => false,
        _ => bail!("invalid pairing argument: {s}"),
    })
}

fn parse_self_voice(s: &str) -> Result<SelfVoice> {
    bose_connect::SelfVoice::from_arg(s)
        .ok_or_else(|| anyhow::anyhow!("invalid self voice argument: {s}"))
}

fn parse_media_key(s: &str) -> Result<bose_connect::MediaKey> {
    bose_connect::MediaKey::from_arg(s)
        .ok_or_else(|| anyhow::anyhow!("invalid media key argument: {s}"))
}

fn party_mode_name(mode: PartyMode) -> &'static str {
    match mode {
        PartyMode::Off => "off",
        PartyMode::Party => "party",
        PartyMode::Stereo => "stereo (this speaker left, the other right)",
    }
}

fn parse_address(s: &str) -> Result<BdAddr> {
    BdAddr::from_canonical(s).ok_or_else(|| anyhow::anyhow!("invalid bluetooth address: {s}"))
}

/// The `--music-status` report, one field per line.
fn describe_music(status: &bose_connect::MusicStatus) -> String {
    use bose_connect::PlayState;
    let state = match status.state {
        PlayState::Playing => "playing".to_owned(),
        PlayState::Paused => "paused".to_owned(),
        PlayState::Stopped => "stopped (or the source reports nothing)".to_owned(),
        PlayState::Other(raw) => format!("unknown (0x{raw:02x})"),
    };
    let mut out = format!("Music: {state}\n");
    if let Some(seconds) = status.position {
        out += &format!("\tPosition: {}:{:02}\n", seconds / 60, seconds % 60);
    }
    for (label, value) in [
        ("Title", &status.title),
        ("Artist", &status.artist),
        ("Album", &status.album),
    ] {
        if let Some(value) = value {
            out += &format!("\t{label}: {value}\n");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn features_are_checked_in_three_states() {
        use bose_connect::Feature;
        const QC_ULTRA_HEADPHONES: u16 = 0x4066;
        const SOUNDLINK_COLOR_II: u16 = 0x400d;
        let err = |id, f, x| super::check_feature(id, f, x).unwrap_err().to_string();
        // Supported: allowed without the flag.
        assert!(super::check_feature(QC_ULTRA_HEADPHONES, Feature::SelfVoice, false).is_ok());
        // Unsupported: refused, even with the flag.
        assert_eq!(
            err(SOUNDLINK_COLOR_II, Feature::SelfVoice, true),
            "the SoundLink Color II does not support self voice"
        );
        // Unknown: refused without the flag, allowed with it.
        assert_eq!(
            err(0x4099, Feature::Equalizer, false),
            "equalizer is not verified on the Bose product 0x4099; \
             pass --experimental to try it"
        );
        assert!(super::check_feature(0x4099, Feature::Equalizer, true).is_ok());
    }

    #[test]
    fn link_lost_errors_are_not_retried() {
        use std::io::{Error, ErrorKind};
        for kind in [
            ErrorKind::ConnectionReset,
            ErrorKind::NotConnected,
            ErrorKind::BrokenPipe,
        ] {
            assert!(is_link_lost(&BoseError::Io(Error::from(kind))), "{kind:?}");
        }
        assert!(!is_link_lost(&BoseError::Io(Error::from(
            ErrorKind::TimedOut
        ))));
        assert!(!is_link_lost(&BoseError::AckMismatch));
    }

    #[test]
    fn mode_settings() {
        let changes = parse_mode_settings("name=My focus, nc=7,immersive=still").unwrap();
        let current = AudioModeSettings {
            name: "my focus".into(),
            prompt: [0, 0x22],
            noise_cancelling: 10,
            immersive_audio: ImmersiveAudio::Off,
            wind_block: false,
        };
        assert_eq!(
            changes.apply(Some(&current)),
            AudioModeSettings {
                name: "My focus".into(),
                noise_cancelling: 7,
                immersive_audio: ImmersiveAudio::Still,
                ..current
            }
        );
        for bad in ["nc=7", "name=", "name=a,nc=x", "name=a,wind=maybe", "Focus"] {
            assert!(parse_mode_settings(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn music_status_report() {
        let status = bose_connect::MusicStatus {
            state: bose_connect::PlayState::Paused,
            position: Some(115),
            title: Some("Tio Alberto".into()),
            artist: Some("Joan Manuel Serrat".into()),
            album: None,
        };
        assert_eq!(
            super::describe_music(&status),
            "Music: paused\n\tPosition: 1:55\n\tTitle: Tio Alberto\n\tArtist: Joan Manuel Serrat\n"
        );
    }

    use super::*;

    #[test]
    fn describe_probe_shows_the_request_the_reply_and_the_error_code() {
        let ok = Ok(vec![0x01, 0x18, 0x03, 0x01, 0x01]);
        assert_eq!(
            super::describe_probe(0x01, 0x18, &ok),
            "> 01 18 01 00 < 01 18 03 01 01"
        );
        let error = Ok(vec![0x01, 0x06, 0x04, 0x01, 0x05]);
        assert_eq!(
            super::describe_probe(0x01, 0x06, &error),
            "> 01 06 01 00 < 01 06 04 01 05 (error 0x05)"
        );
        let none = Err(bose_connect::BoseError::AckMismatch);
        assert!(super::describe_probe(0x01, 0x0b, &none).starts_with("> 01 0b 01 00: no answer ("));
        let timeout = Err(bose_connect::BoseError::Io(
            std::io::ErrorKind::WouldBlock.into(),
        ));
        assert_eq!(
            super::describe_probe(0x01, 0x07, &timeout),
            "> 01 07 01 00: no answer"
        );
    }
    use clap::CommandFactory;

    const ADDRESS: &str = "AA:BB:CC:DD:EE:FF";

    /// One example invocation per command flag.
    fn commands() -> Vec<Vec<&'static str>> {
        let mut cmd = Cli::command();
        // Resolves `#[arg(group = ...)]` into the group's members.
        cmd.build();
        let group = cmd
            .get_groups()
            .find(|g| g.get_id() == "command")
            .expect("command group");
        group
            .get_args()
            .map(|id| {
                let arg = cmd.get_arguments().find(|a| a.get_id() == id).unwrap();
                let flag: &'static str = format!("--{}", arg.get_long().unwrap()).leak();
                if arg.get_action().takes_values() {
                    vec![flag, "1"]
                } else {
                    vec![flag]
                }
            })
            .collect()
    }

    #[test]
    fn every_command_flag_is_in_the_command_group() {
        let mut cmd = Cli::command();
        cmd.build();
        let in_group = commands().len();
        // Every argument except the address, the modifiers --channel,
        // --experimental and --party-source, --help and --version.
        let all = cmd
            .get_arguments()
            .filter(|a| {
                !matches!(
                    a.get_id().as_str(),
                    "address" | "channel" | "experimental" | "party_source" | "help" | "version"
                )
            })
            .count();
        assert_eq!(in_group, all);
    }

    #[test]
    fn two_commands_are_refused() {
        let commands = commands();
        for (i, a) in commands.iter().enumerate() {
            for b in &commands[i + 1..] {
                let args = [&["prog", ADDRESS][..], a, b].concat();
                assert!(Cli::try_parse_from(&args).is_err(), "accepted {args:?}");
            }
        }
    }

    #[test]
    fn channel_combines_with_any_command() {
        for command in commands() {
            let args = [&["prog", ADDRESS, "--channel", "2"][..], &command].concat();
            assert!(Cli::try_parse_from(&args).is_ok(), "refused {args:?}");
        }
    }
}
