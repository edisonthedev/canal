# Security

Canal changes settings on real hardware, so it is built to do as little as possible and to
refuse anything it does not recognise.

## What it can and cannot do

It can change the 27 settings in the control table and read the headset's battery. That is the
whole surface. It has no code to read microphone audio, open arbitrary files, make outbound
network requests or run commands, and Windows is told not to let the process start other programs.

## Threats and what stops them

| Threat | What stops it |
| --- | --- |
| A website you visit tries to call the bridge | Only `127.0.0.1` is listened on. Every request must carry the right `Host`, any `Origin` must be Canal's own, cross-site fetches are refused, and POSTs must be JSON, which makes a browser ask permission first. Canal never grants that permission. |
| DNS rebinding (a site points its name at 127.0.0.1) | The `Host` header must be exactly `127.0.0.1:port` or `localhost:port`. |
| Another program poses as the bridge on the same port | The port is bound exclusively, so a second listener is refused. |
| A tool on your network reaches it | It listens on loopback only, and connections from other addresses are dropped. |
| A malformed or oversized request | Headers are capped at 8 KB and bodies at 4 KB, sockets time out after 3 seconds, and at most 8 connections are handled at once. |
| A bad value reaches the hardware | Every value is range-checked, names must come from the engine's own list, and EQ values are limited to plus or minus 12 dB. |
| A client hammers the headset or audio stack | Every control has a grace time after each change, during which it is not touched again: 80 ms for audio sliders, 150 ms for the equalizer, 500 ms for switches, 800 ms for THX Spatial Audio, 1 s for presets, headset-stored settings and the equalizer reset. Switches and presets share a budget of 8 per 5 seconds, and all changes together are capped at 12 per second. After three engine failures in a row the engine is left alone for 10 seconds. A throttled request gets HTTP 429 with `retry_after_ms`. Refused and invalid requests cost nothing, so hammering a control cannot keep it locked. These numbers can be tuned only by whoever starts Canal (`--tune`), only within hard safe ranges, and never while it runs. |
| A bug or hostile request writes something dangerous to the headset | Only three commands can ever be sent (battery read, auto power-off, sidetone), each with limits, enforced in one place. There is no firmware, pairing, reset or generic write. |
| A tampered or swapped Razer library is loaded | The library's signature is verified before loading, and it is loaded from its own folder and System32 only. |
| The bridge is exploited and used to run something | Child-process creation is disabled, remote and low-integrity images are blocked, and legacy extension points are off. |

```mermaid
flowchart LR
    req["Request"] --> a["Host, Origin,<br/>fetch-site"]
    a --> b["Token"]
    b --> c["Size and<br/>content type"]
    c --> d["Value<br/>validation"]
    d --> e["Governor"]
    e --> f["Command<br/>allowlist"]
    f --> hw["Headset /<br/>THX"]
```

A request has to get through every stage, in order, to reach the hardware.

## What it cannot protect against

Be clear about the limit: **a program already running as you can use Canal.** The token is
handed to the page Canal serves, and anything on your account can fetch that page and read it.
This is true of every local service, and there is no honest way around it from inside the
process. What Canal does is keep the damage small. A program that gets in can change your
headset settings, which is annoying and reversible, and it cannot use Canal to listen to the
microphone, read files or run commands. It could do none of that worse than it already can on
its own.

The web app planned for GitHub Pages needs a way to be allowed in from another origin. That
will be an explicit pairing step that you approve, with no change to the defaults above.
Until then Canal refuses every cross-origin request.

## What was checked

- Unit tests for the command allowlist (every module and register is swept), the governor and
  the signature check.
- On the running service: missing or wrong token, foreign Origin, cross-site fetch, wrong
  `Host` and wrong method are each rejected; a port squatter is refused; the 13th request in a
  second is refused; bad requests are answered without touching the device.
- Process mitigations were read back from Windows for the running process.
- All 27 controls were changed and restored on hardware and compared with a snapshot. This
  shows the settings round-trip, not that every effect is audible; see the protocol notes.

## Reporting a problem

This is a personal project. If you find a problem, open an issue in the repository.
