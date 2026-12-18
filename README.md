# HeadsetBridge

A tiny, quiet local bridge that controls a Razer BlackShark V2 Pro (2020, USB `1532:0528`)
without Razer Synapse. It does one job: expose the headset's settings to a local web app
through a locked-down `127.0.0.1` API.

> Personal project, not affiliated with or endorsed by Razer. "Razer", "BlackShark" and
> "THX" are trademarks of their respective owners. No vendor binaries are included.

## Status

Early but working. All 27 controls have been exercised on real hardware through the
HTTP API, with read-back verification and restore (see `docs/protocol.md`).

| Area | Controls |
| --- | --- |
| Sound | THX Spatial Audio, volume, mute, Bass Boost, normalization, Voice Clarity, 10-band EQ, 268 presets |
| Microphone | volume, mute, Vocal Clarity, noise cancel, voice gate, normalization, 10-band EQ, presets |
| Headset | battery, sidetone, auto power-off |

## Design goals

- **Forget it is there.** ~0.5 MB executable, ~1 MB RAM idle (~11 MB once the THX engine
  is loaded), 0% CPU idle, below-normal priority and Windows EcoQoS. No service, no tray
  icon, no window, no telemetry, no installer.
- **One job, small attack surface.** A fixed table of controls with validated ranges is the
  only thing the API can do. No file, process, or network access is exposed.
- **Portable core.** Protocol, control table and server are OS-independent; Windows-only
  pieces (the THX engine) sit behind one module.

## Layout

```
src/bsbridge/          Rust crate (two binaries)
  src/main.rs          bsbridge: the quiet background service
  src/bin/bsctl.rs     bsctl: developer CLI (battery, sleep, sidetone, THX dump)
  src/headset.rs       HID protocol (battery, sidetone, auto power-off)
  src/thx.rs           THX engine access through Razer's signed DLL
  src/controls.rs      data-driven control table + read-back verified setters
  src/server.rs        locked-down HTTP API
  src/index.html       built-in test page generated from /api/controls
docs/                  protocol notes and design records
env.ps1                activates the project-local toolchain for one shell session
```

## Build

The toolchain lives entirely inside `toolchain/` (git-ignored, ~1.6 GB). Nothing touches
PATH or the registry. Install Rust and llvm-mingw there once, then:

```powershell
. .\env.ps1
cd src\bsbridge
cargo build --release
```

## Run

```powershell
.\src\bsbridge\target\x86_64-pc-windows-gnullvm\release\bsbridge.exe
```

Then open <http://127.0.0.1:47821/> for the built-in test page. `bsctl.exe` offers the
same controls from the command line.

THX controls need the THX components that Synapse installs (the Windows audio drivers and
Razer's `ThxV3Native` library). Synapse itself does not need to be running.

## Security model

See `docs/security.md` for the threat model. In short: loopback-only bind, Host / Origin /
Sec-Fetch checks, per-run random token, JSON-only requests with small size and time limits,
strict value validation, and no way to reach anything outside the control table.
