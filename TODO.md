# To-do list

Open work only. Finished items are in `CHANGELOG.md` and the git
history; the captures behind each protocol item are in
[`docs/protocol.md`](docs/protocol.md).

## Features

- [ ] QC Ultra (firmware 1.6.7) on KDE Plasma, CachyOS: after it
      connects to this computer, music usually does not play until
      the headphones are disconnected and connected again; sometimes
      it works the first time. With BlueZ 5.88 a test tone was heard
      on 3 of 3 connections; whether BlueZ, PipeWire or the kernel
      fixed it is unknown. Close this if it does not come back.

## Protocol questions (need hardware; batch them with the party-mode session)

- [ ] QC Ultra media keys: play/pause (`01`) never completes and
      locks every key and the phone's own controls until the phone
      reconnects. The CLI and the GUI refuse it there.

## Portability

- [ ] macOS and Windows: only `connection.rs` (the BlueZ RFCOMM
      socket) and the BlueZ audio state need a platform shim.

## Ideas (not decisions)

- [x] Device profiles: spike
      [`docs/ideas/device-profiles.md`](docs/ideas/device-profiles.md):
      the `profile` module holds the feature table.
- [x] Device profiles: the CLI uses the three states (`--experimental`
      for unknown features, a clear message for unsupported ones).
- [x] Device profiles: the GUI uses the three states (an "experimental"
      preference, off by default, shows unknown features in their own
      group; unsupported ones stay hidden).
- [x] Device profiles: move the other per-product differences (media
      keys, audio-mode slot count, volume notifications, local media
      player, speaker icon) into the profile.

## Decisions

- The GUI redraws the whole page when the device snapshot changes,
  instead of updating widgets in place or per section (2026-11-03).
  Every setter reads the device back and the page is drawn from that
  snapshot, so it never shows a stale value; per-section updates can
  miss an input (an audio mode also changes other settings) and leave
  old data on screen, as the phone app does. The cost is a visible
  redraw when the user changes a setting.
- BlueZ is not patched or worked around: when the headphones start
  the connection and BlueZ collides with them, the CLI and the GUI
  show it and suggest reconnecting from this computer.
