# Canal

Control a Razer BlackShark V2 Pro from a web page, without Synapse.

Canal is a small program that runs quietly on Windows and makes the headset's settings
(battery, THX Spatial Audio, EQ, mic effects and the rest) available on a local address that
only your own machine can reach. A web page talks to Canal. Nothing else does.

It exists because Synapse stopped starting here, and once it was clear what Synapse actually
does, there was no good reason for it to need hundreds of megabytes of background processes.
Canal does the same job in half a megabyte.

**[Install Canal](#install)**, then open <https://edisonthedev.github.io/canal/>.

It comes in two parts: the bridge, a small Windows program, and a web app that shows the headset
in 3D and puts its settings beside the part they change.

```mermaid
flowchart LR
    page["Web page"] -- "HTTP, 127.0.0.1 only" --> canal
    subgraph pc ["Your PC"]
        canal["Canal"]
        canal -- "USB HID" --> dongle["Headset dongle"]
        canal -- "Razer's THX library" --> fx["THX effects in Windows audio"]
    end
```

## What it controls

| | |
| --- | --- |
| **Sound** | THX Spatial Audio, volume, mute, Bass Boost, normalization, Voice Clarity, 10-band EQ, 268 presets |
| **Microphone** | volume, mute, Vocal Clarity, noise cancel, voice gate, normalization, 10-band EQ, presets |
| **Headset** | battery, sidetone, auto power-off |

All 27 controls have been changed and restored on real hardware, and each change is
confirmed by reading the value back from the device. Reading a value back proves the engine
accepted it, not that the sound changed, so the effects were also checked by ear: switching
THX Spatial Audio, Bass Boost and Sound Normalization through Canal while music played changed
the audio. Which of the three was which was not separated out. Sidetone is written but cannot
be read back.

## How small it is

```mermaid
xychart-beta
    title "Memory in use (MB)"
    x-axis ["Synapse", "Canal with effects", "Canal idle"]
    y-axis "MB" 0 --> 260
    bar [250, 11, 1]
```

The Synapse figure is the rough total of its processes while it is running. The executable is
under 600 KB. It uses no CPU while idle, runs at below-normal priority with
Windows' efficiency hint, and has no window, tray icon, service or telemetry. The THX library is
only loaded the first time an effect is requested.

## Install

You need Windows 10 or 11 (64-bit) and **Razer Synapse, having set up your headset once**. Canal
uses the THX library and audio drivers Synapse installed; Synapse does not have to stay running.
No Razer files are part of Canal. Without them only battery, sidetone and auto power-off work.

1. Download `canal-setup-<version>.exe` from the
   [latest release](https://github.com/edisonthedev/canal/releases/latest) and run it. It installs
   for your account only and needs no administrator rights.
2. Open <https://edisonthedev.github.io/canal/> and press **Connect**.
3. Allow it in Canal's small window. Chrome-based browsers also ask once whether the site may
   reach apps on your device.

Canal starts when you sign in, unless you clear that box during setup. To remove it, use
Settings, Apps, Installed apps.

**Updating.** Run the new setup. It closes the running Canal, replaces it and starts it again, so
you only need to connect the web app once more.

**Stopping and starting.** In the web app, the button at the top right offers **Stop Canal**. To
start it again, press **Start Canal** in the app (your browser asks first), or open **Canal
Headset Bridge** from the Start menu.

The installer is not code signed yet, so Windows may say it protected your PC. Each release lists
checksums, and `gh attestation verify <file> --repo edisonthedev/canal` shows that a file was
built by this repository's workflow.

## Build it yourself

You need the project-local toolchain once (see [development](docs/development.md)), then:

```powershell
. .\env.ps1
cd bridge
cargo build --release
.\target\x86_64-pc-windows-gnullvm\release\canal.exe
```

Open <http://127.0.0.1:47821/> for the built-in test page, which has a control for everything
above. `canalctl.exe` is a small command-line tool for scripting and debugging. A Canal started by
hand only talks to the hosted app if you name it:
`--allow-origin https://edisonthedev.github.io`.

To run the web app yourself instead, start Canal with `--allow-origin http://localhost:5173` and,
with Node and pnpm installed:

```powershell
cd web
pnpm install
pnpm run build
pnpm run preview
```

Then open <http://localhost:5173/> and press Connect.

To let a web page of your own use it, start Canal with `--allow-origin https://<your site>`
(see [security](docs/security.md)).

## Safety

Canal can only change the settings in the table above. It has no code to read microphone
audio, open files or reach the internet, Windows is told not to let it start programs, and it
only answers the page it serves itself, plus one site you name and approve. The headset gets a
short allowlist of commands and nothing else. The details, including what Canal cannot protect
against, are in [security](docs/security.md).

## Repository

```
bridge/    the Rust service and its command-line tool
web/       the web app
installer/ the Windows installer
docs/      architecture, protocol, security and development notes
env.ps1    activates the project-local toolchain for one shell session
```

| Document | What is in it |
| --- | --- |
| [Architecture](docs/architecture.md) | how the pieces fit together and what is Windows-specific |
| [Protocol notes](docs/protocol.md) | the headset's HID protocol and the rules for driving the THX engine |
| [Security](docs/security.md) | threat model, safeguards and known limits |
| [Development](docs/development.md) | setup, testing on hardware, branches and commits |

## Status

Working and tested on the BlackShark V2 Pro (2020, USB `1532:0528`) on Windows 11. Still to
come: a winget package, a per-app volume mixer, and a Linux backend.

Canal is released under the [MIT license](LICENSE).

Canal is a personal project and is not affiliated with or endorsed by Razer. "Razer",
"BlackShark" and "THX" belong to their owners. No vendor files are included in this repository.
