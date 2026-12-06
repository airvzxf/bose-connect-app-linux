# Idea: device profiles

> **Status: spike done, the rest is an idea.** The first step exists:
> the library's `profile` module holds the per-product feature table
> (see "Spike findings" at the end). The rest of this page is still a
> sketch, not a spec.

## Why think about this at all

Bose devices speak one family of packet protocol, but each product and
firmware bends it differently. A single hardware session on 2026-10-05
with three devices found differences in almost every area:

Devices: QC35 II (product `0x4020`, fw 4.8.1), QC Ultra (`0x4066`,
fw 1.6.7) and SoundLink Color II (`0x400d`, fw 4.0.1).

| Area                | QC35 II       | QC Ultra        | SoundLink Color II |
| ------------------- | ------------- | --------------- | ------------------ |
| RFCOMM channel      | 8             | 2               | 8                  |
| Device status       | extra packets | other layout    | as in the C code   |
| Volume scale byte   | 25, accepted  | 31, clamps over | 100, max is 99     |
| Media keys          | work          | rejected (`0c`) | work               |
| Audio modes         | no            | yes             | no                 |
| Connection limit    | none seen     | none seen       | off after the 9th  |

The library today mostly assumes one behaviour and patches differences
in place (`has_noise_cancelling(device_id)`, "refused on the QC Ultra"
checks in the CLI). That works for three devices, but every new product
adds more scattered `if` checks.

## The idea in one sentence

Ask the device who it is, look up what is known about that product,
and let that knowledge decide which commands are offered and how the
few differing ones behave, while every command keeps **one** shared
implementation.

## Business rules

1. **Identity comes from the device, never from its name.** The device
   reports its product id and index (`get_device_id`, `00 03 01 00`)
   and its firmware version. Names are user-editable ("Bose QC35 II 🐺")
   and must not be used to identify a product.
2. **One implementation per command.** There is a single
   "set volume", a single "get battery", and so on, written against the
   common protocol. A product never gets its own full copy of the
   command set. (A previous attempt duplicated every command per device,
   including the generic ones, and became unmaintainable. That is the
   failure mode to avoid.)
3. **A profile describes only differences.** For each known product, a
   profile records:
   * **capabilities**: which features exist (audio modes, noise
     cancelling, media keys, …);
   * **parameters**: values that differ (RFCOMM channel, how the volume
     scale byte is interpreted, payload layouts already decoded);
   * **quirks**: behaviour clients must respect (for example, "keep one
     connection open; it switches off after 9 connections").

   Anything a profile does not mention falls back to the common
   behaviour.
4. **A feature has three states, not two:** *supported* (verified on
   hardware), *unsupported* (verified that the device rejects it), and
   *unknown* (never tested). Unknown is not the same as unsupported. A
   client may offer an unknown feature, clearly marked as experimental.
5. **Unknown devices still work.** A product with no profile gets the
   common behaviour with every feature *unknown*, not an error.
6. **Evidence over assumption.** A profile entry is only "supported" or
   "unsupported" with a hardware capture behind it (device, firmware,
   date), in the spirit of `docs/protocol.md`. Firmware matters: a
   profile can narrow an entry to a firmware range when behaviour
   changes between versions.
7. **Device errors are information.** When a device answers with an
   ERROR packet, the client shows a clear "not supported by this
   device" message instead of a generic failure, and the result is
   worth recording as evidence for the profile.

## Process flow

```text
 user picks a device (CLI address / GUI list)
        │
        ▼
 connect ──► channel from profile if known, else try the common ones
        │
        ▼
 identify ─► product id + index + firmware, asked from the device
        │
        ▼
 resolve profile
   exact product + firmware range ─► known profile
   product only                   ─► known profile, firmware unverified
   nothing                        ─► "generic": everything unknown
        │
        ▼
 present ──► CLI: flags for unsupported features fail early, with a
             clear message
             GUI: show supported, hide unsupported, mark unknown
        │
        ▼
 run a command
   shared implementation
     + parameters from the profile (e.g. volume scale meaning)
     + quirks respected (e.g. reuse the open connection)
        │
        ▼
 read the reply (header-based, as in #60)
   success      ─► result
   ERROR packet ─► "not supported here" + evidence for the profile
```

## Data that would flow

* **From the device**: product id, index, firmware version, and the
  replies themselves (including ERROR codes).
* **From the profile catalogue**: capabilities, parameters, quirks, and
  the evidence behind each.
* **To the user**: only what this device can do, and honest messages
  when it cannot.
* **Back into the catalogue** (manually, through PRs): new captures
  that turn *unknown* into *supported* or *unsupported*.

## Open questions for the spike

* Where does the catalogue live: Rust code, a data file compiled in, or
  something users can extend without rebuilding?
* How fine-grained are firmware ranges in practice? Do we need them
  now, or only product-level profiles?
* Can identification happen before the first real command on every
  device? (The QC Ultra only listens on channels 2 and 1, so "connect" may
  itself need a guess.)
* How do connection quirks (the 9-connection limit) shape the CLI,
  which today opens one connection per invocation?
* Should "unknown" features be probed automatically? Probing costs
  connections and can upset fragile devices, so probably not by
  default.
* How does this map onto the C FFI, which exposes plain functions
  today?

## What already exists to build on

* `get_device_id` reads the product id and index from the device.
* `has_noise_cancelling`, `has_self_voice`, `has_pairing_toggle` (and,
  with #60, `has_audio_modes`, `has_legacy_settings`) are per-product
  capability checks, scattered: a natural seed for a capability table.
* #60's header-based reply reader turns ERROR packets into
  `BoseError::DeviceError`, which is what rule 7 needs.
* `docs/protocol.md` already records captures per device and firmware:
  the evidence rule 6 asks for.

## Spike findings

The spike moved the 14 `has_*` predicates of `protocol.rs` into one
table, `crates/bose-connect/src/profile.rs`, without changing who gets
a feature: `tests/capability_matrix.rs` pins every predicate against
every known product and a few unknown ids, before and after the move.

What exists now:

* `Feature`: one variant per `has_*` predicate.
* `Support`: `Supported`, `Unsupported`, `Unknown` (rule 4).
* `Profile`: product id, name, the features verified on hardware and
  the shortcut event byte, the only parameter that moved so far.
* `lookup(id)`, `support(id, feature)` and `is_supported(id, feature)`.
  An unknown product gets `Unknown` for everything (rule 5).
* The `has_*` predicates are `is_supported(id, Feature::…)`, so
  `Unknown` still counts as no, as before. Only three entries are
  `Unsupported`, each with a capture behind it: self voice on the
  SoundLink Color II, the `01 06` noise cancelling on the NC 700 and
  the battery prompt on the QC45. The rest of what the predicates
  denied is now `Unknown`.

Answers to the open questions:

* **Where the catalogue lives.** Rust code, compiled in. It is small
  (7 products), every entry needs a capture and a review anyway, and a
  data file would add a parser and a format to keep stable. A file
  users can extend can come later if people ask for it.
* **Firmware ranges.** Not needed for this step. Each profile notes,
  in a comment, the firmware it was verified on; a range can be added
  when two versions of one product are seen to behave differently.
* **Identify before the first command.** The channel cannot come from
  the profile: the connection is opened before the id is known.
  `Connection::open` already tries 8, then 2, then 1, which covers
  every product tested so far, so the profile does not need a channel.
  Identifying costs one request (`00 03 01 00`) on the open connection;
  the GUI already does it first in every snapshot.
* **Connection quirks in the CLI.** The CLI opens one connection per
  run and reads the id only when a command needs it. The SoundLink
  Color II limit (off after the 9th connection) is a reason to batch
  requests, not to change the CLI: one run is one connection. The quirk
  belongs in the profile as data for clients that reconnect, such as
  the GUI.
* **Probing unknown features.** Not by default: a probe costs a
  request and can upset a fragile device. An explicit command could do
  it and print the result as evidence for a profile.
* **C API.** `bose_connect_feature_support(id, feature)` returns the
  three states as an integer (`BOSE_CONNECT_SUPPORT_*`), with one
  `BOSE_CONNECT_FEATURE_*` number per feature. The numbers are part of
  the ABI: new features get new numbers at the end.

The next step moved the differences that were still scattered:

* Media keys: `Feature::PauseKey` is `Unsupported` on the QC Ultra and
  the QC45, so the CLI and the GUI refuse `Pause` and `PauseOnly`
  there (`is_unsupported`). They used `has_audio_modes` as the test
  before. An unknown product is not refused, as before.
* Audio-mode slots: `audio_mode_slots` is 10 on the QC Ultra and 4 on
  the QC45; `profile::audio_mode_slots(id)` falls back to
  `MAX_AUDIO_MODES`.
* Quirks, read with `profile::quirk(id, |p| p.…)`:
  `volume_subscription` (QC Ultra, NC 700), `avrcp_player` (the GUI's
  local media player, SoundLink Color II) and `speaker` (the GUI's
  speaker icon, SoundLink Color II).

The CLI then used the three states:

* A setter checks its feature with `check_feature`: `Supported` runs,
  `Unsupported` is refused (`the <product> does not support
  <feature>`), and `Unknown` is refused unless `--experimental` is
  given, when it runs with a warning on stderr.
* `--device-status` prints a `Supported` setting as before and skips an
  `Unsupported` one. With `--experimental` it also reads the `Unknown`
  ones, marks them `(experimental)`, and prints a failed read as
  `no answer` instead of stopping.
* Setters that had no check before (equalizer, immersive audio, battery
  prompt, automatic play and pause, automatic call answering, shortcut)
  now have one, so an unknown product needs `--experimental` for them.
* `Feature::name()` and `profile::product_name()` give the messages
  their words.

The GUI then used them too:

* "Experimental features", a check box in the app menu, off by default,
  saved in `state.json`.
* Each feature the window shows (noise cancelling, self voice, the
  pairing switch, party mode, audio modes) is `Hidden`, `Shown` or
  `Experimental`. `Unknown` is `Experimental` with the preference on,
  `Hidden` otherwise; `Unsupported` is always `Hidden`.
* Experimental rows go to an "Experimental" group with an explanation;
  the party-mode and audio-mode groups keep their place, with
  "(experimental)" in their title.
* The service reads an experimental setting on every snapshot; a late
  reply leaves it empty instead of counting as a lost connection.
* The list of speakers to join in party mode still offers only the
  products where party mode was tested.

Then the explicit probe the spike suggested:

* `--probe` sends the read request (`<block> <function> 01 00`) of
  every function behind an `Unknown` feature
  (`Feature::probe_functions`) on one connection, and prints each
  request with the whole reply packet, the ERROR code or `no answer`.
  `protocol::probe` returns ERROR packets instead of failing, since
  they are the evidence.
* Custom audio modes (a write) and the pause key (an action that can
  lock media control) have no read request and are never probed.
* The output is a hint, not a verdict: a profile entry still needs a
  capture of the feature working or being refused.
