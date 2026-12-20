# Canal

Control a Razer BlackShark V2 Pro from a web page, without Synapse.

![The headset in Canal, with profiles along the bottom](docs/img/home.png)

Canal is a small Windows program and a web app. The program talks to the headset. The web app
shows the headset in 3D and puts each setting next to the part it changes. Open the app, press
Connect, and change what you like.

## Install

You need Windows 10 or 11 (64-bit), Chrome, and **Razer Synapse, with your headset set up in it
once**. Canal uses the THX library and audio drivers that Synapse installed. Synapse does not
have to keep running, and no Razer files are part of Canal. Without them only battery, sidetone
and auto power-off work.

1. Download `canal-setup-<version>.exe` from the
   [latest release](https://github.com/edisonthedev/canal/releases/latest) and run it. It
   installs for your account only and needs no administrator rights.
2. Open <https://edisonthedev.github.io/canal/> and press **Connect**.
3. Allow it in Canal's small window. Chrome also asks once whether the site may reach apps on
   your device.

Canal starts when you sign in, unless you clear that box during setup.

**Updating.** Run the new setup. It closes the running Canal, replaces it and starts it again, so
you only need to connect the web app once more. The web app tells you when a newer Canal is out.

**Stopping and starting.** The button at the top right of the web app offers **Stop Canal**. To
start it again, press **Start Canal** in the app (Chrome asks first), or open **Canal Headset
Bridge** from the Start menu.

**Removing it.** Use Settings, Apps, Installed apps. That takes away the program, the Start menu
entries and the sign-in entry.

The installer is not code signed yet, so Windows may say it protected your PC. Each release lists
checksums, and `gh attestation verify <file> --repo edisonthedev/canal` shows that a file was
built by this repository's workflow.

## What you can do

| | |
| --- | --- |
| **Sound** | THX Spatial Audio, volume, mute, Bass Boost, normalization, Voice Clarity, a 10-band equalizer, 268 presets |
| **Microphone** | volume, mute, Vocal Clarity, noise cancel, voice gate, normalization, a 10-band equalizer, presets |
| **Headset** | battery, sidetone, auto power-off |

![Sound settings](docs/img/sound.png)

![Microphone settings](docs/img/microphone.png)

### Profiles

Save your sound and microphone setup under a name, such as Game, Music or Call, and switch
between them in one click.

![Three profiles](docs/img/profiles.png)

A profile holds every sound and microphone setting, both equalizers included. It leaves headset
volume and the two mutes alone. Profiles are kept in your browser, so Canal writes nothing to
disk, and they need Canal 0.10.0 or newer.

Switching sends a lot of changes to the headset, so Canal does it as one action and only changes
what differs. A switch takes a few seconds, shown by a light running round the chosen profile. If
profiles are switched back and forth without a pause, Canal slows down and then holds off for a
few seconds to protect the headset.

## How it works

```mermaid
flowchart LR
    page["Web page"] -- "HTTP, 127.0.0.1 only" --> canal
    subgraph pc ["Your PC"]
        canal["Canal"]
        canal -- "USB HID" --> dongle["Headset dongle"]
        canal -- "Razer's THX library" --> fx["THX effects in Windows audio"]
    end
```

Canal listens on your own computer only. The web page asks it to change a setting, and Canal
passes that to the headset's USB dongle, or to Razer's THX library for the sound and microphone
effects. Every change is read back from the device to confirm it.

Canal is under 600 KB. It uses about 1 MB of memory and no CPU while idle, and about 11 MB with
the effects loaded, where Synapse uses roughly 250 MB. It has no window, tray icon, service or
telemetry.

Every control has been changed and restored on a real headset. THX Spatial Audio, Bass Boost and
Sound Normalization were checked by ear, and the microphone effects were confirmed on the
headset too.

## Safety

- Canal only answers your own computer, and only the page it serves itself plus the one site it
  was started for, and only after you click Allow in its window.
- It can only change the settings listed above. The headset gets a short list of commands and
  nothing else: no firmware, pairing or reset.
- It has no code to read microphone audio, open files or reach the internet, and Windows is told
  not to let it start other programs.
- It writes nothing to disk. Pairing is not kept when Canal restarts, so you connect again then.

What Canal cannot protect against is in [Security](docs/security.md).

## If something goes wrong

Canal is a small project and problems are fixed as they come up. In the web app, click **CANAL**
at the top left and press **Report a bug**. It copies the versions that help (Canal, the web app,
Razer's library, Windows and your browser) and the last error, and never a pairing key, a user
name or a folder. Paste them into the report.

## For developers

| Document | What is in it |
| --- | --- |
| [Development](docs/development.md) | building from source, testing, releasing, branches and commits |
| [Architecture](docs/architecture.md) | how the pieces fit together and what is Windows-specific |
| [Protocol notes](docs/protocol.md) | the headset's HID protocol and the rules for driving the THX engine |
| [Security](docs/security.md) | threat model, safeguards and known limits |
| [Contributing](CONTRIBUTING.md) | reporting problems and sending changes |
| [Changelog](CHANGELOG.md) | what changed in each release |

```
bridge/    the Rust program and its command-line tool
web/       the web app
installer/ the Windows installer
docs/      the documents above
```

## About

Canal is tested on the BlackShark V2 Pro (2020, USB `1532:0528`) on Windows 11. It is released
under the [MIT license](LICENSE).

Canal is a personal project and is not affiliated with or endorsed by Razer. "Razer",
"BlackShark" and "THX" belong to their owners. No vendor files are included in this repository.
