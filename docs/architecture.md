# Architecture

Canal is one process with two kinds of thread: a thread per connection that only speaks HTTP,
and a single worker that owns every device. Keeping the hardware on one thread removes a whole
class of problems. Two requests can never talk to the headset at once, and the THX library
(which needs COM) always runs on the thread that initialised it.

```mermaid
flowchart TB
    page["Web page"] --> srv
    subgraph canal ["canal.exe"]
        srv["Connection threads<br/>parse HTTP, check Host, Origin, token, size"]
        srv -- "one job at a time" --> worker
        subgraph worker ["Worker thread"]
            gov["Governor<br/>rate limits, cool-down"]
            tbl["Control table<br/>27 controls, ranges, validation"]
            gov --> tbl
        end
        tbl --> hid["headset.rs<br/>HID + allowlist"]
        tbl --> thx["thx.rs<br/>signed Razer library"]
    end
    hid --> dongle["Headset dongle"]
    thx --> fx["THX audio effects"]
```

## What happens on a change

Every write is confirmed by reading the value back, and the page is shown what the device
reports, not what was asked for. Some of the engine's setters return success even when they
ignore the value, so the echo would otherwise be a lie.

```mermaid
sequenceDiagram
    participant P as Web page
    participant S as Connection thread
    participant W as Worker
    participant D as Headset / THX

    P->>S: POST /api/set {id, value}
    S->>S: Host, Origin, fetch-site, token, size
    S->>W: job
    W->>W: validate value, then governor (grace time, budget)
    W->>D: apply
    W->>D: read back
    D-->>W: value now held
    W-->>S: result
    S-->>P: {ok, value}, or 429 with retry_after_ms
```

A profile (`POST /api/apply`) is one job for the worker: it checks every value, then walks them
with presets first, reading each setting just before its turn and writing only what differs. The
governor weighs it by what it moved. Nothing else runs on the device until it is done, which takes a
few seconds when presets or Spatial Audio move.

## Modules

| File | Responsibility | Windows-only? |
| --- | --- | --- |
| `server.rs` | HTTP parsing, request checks, routing, exclusive socket | partly (socket flags) |
| `controls.rs` | the control table, validation, read-back, governor | no |
| `tuning.rs` | every pacing limit and its safe range | no |
| `pairing.rs`, `pair.html` | letting one hosted web page in, and the window that asks you | no |
| `headset.rs` | HID frames, register map, command allowlist | no |
| `thx.rs` | loads and calls Razer's THX library, signature check | yes |
| `json.rs` | the small JSON reader and writer the API needs | no |
| `main.rs` | process setup, mitigations, priority | yes |
| `index.html` | built-in test page, built from `/api/controls` | no |

The control table is the single description of what Canal can do. The API, the test page and
any future front end all read it, so adding a control means adding one row.

## Porting

The HID layer, control table, JSON and HTTP code do not care about the operating system. On
Linux the `hidapi` crate switches to the hidraw backend, and the headset commands are the same
bytes. What does not carry over is the THX engine: its processing lives in Windows audio
objects and Razer's library is a Windows DLL. A Linux build would implement the same small
interface in `thx.rs` on top of PipeWire (EQ and effects through a filter chain) and offer a
different spatial effect in place of THX.

Chrome and Edge also offer WebHID, which might let a page reach the headset's HID interface
directly and cover battery, sidetone and auto power-off without Canal. That has not been
tried here, Firefox and Safari do not support it, and the THX controls need Canal either way.

## Footprint

Measured on Windows 11 with the release build.

| State | Private memory | CPU |
| --- | --- | --- |
| Idle, nothing requested yet | about 1 MB | none |
| After the first THX request | about 11 MB | none while idle |

Nothing runs in the background: no polling, no timers and no log files. The listener and the
worker sit blocked until a request arrives, and a connection thread exists only while its
request is being handled.
