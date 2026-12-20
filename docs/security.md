# Security

Canal changes settings on real hardware, so it is built to do as little as possible and to
refuse anything it does not recognise.

## What it can and cannot do

It can change the 27 settings in the control table, read the headset's battery and tell a page
holding a token its own version, the version of Razer's library it loaded and the Windows version,
as plain numbers. That is the whole surface. It has no code to read microphone audio, open arbitrary files, make outbound
network requests or run commands, and Windows is told not to let the process start other programs.

## Threats and what stops them

| Threat | What stops it |
| --- | --- |
| A website you visit tries to call the bridge | Only `127.0.0.1` is listened on. Every request must carry the right `Host`, any `Origin` must be Canal's own (or the one site you named with `--allow-origin`), other cross-site fetches are refused, and POSTs must be JSON, which makes a browser ask permission first. Canal grants that permission to nobody else. |
| DNS rebinding (a site points its name at 127.0.0.1) | The `Host` header must be exactly `127.0.0.1:port` or `localhost:port`. |
| Another program poses as the bridge on the same port | The port is bound exclusively, so a second listener is refused. |
| A website starts Canal through a `canal:` link | The browser asks you first. Canal reads nothing from the link, so it can only start as installed, and starting it changes no setting. |
| A tool on your network reaches it | It listens on loopback only, and connections from other addresses are dropped. |
| A malformed or oversized request | Headers are capped at 8 KB and bodies at 4 KB, sockets time out after 3 seconds, and at most 8 connections are handled at once. |
| A bad value reaches the hardware | Every value is range-checked, names must come from the engine's own list, and EQ values are limited to plus or minus 12 dB. |
| A client hammers the headset or audio stack | Every control has a grace time after each change, during which it is not touched again: 80 ms for audio sliders, 150 ms for the equalizer, 500 ms for switches, 800 ms for THX Spatial Audio, 1 s for presets, headset-stored settings and the equalizer reset. Switches and presets share a budget of 12 per 5 seconds, and all changes together are capped at 12 per second. A client that keeps changing things faster than a person using the app does is slowed step by step, then held altogether for 8 seconds, and hammering a hold does not stretch it. After three engine failures in a row the engine is left alone for 10 seconds. A throttled request gets HTTP 429 with `retry_after_ms`. Refused and invalid requests cost nothing, so hammering a control cannot keep it locked. These numbers can be tuned only by whoever starts Canal (`--tune`), only within hard safe ranges, and never while it runs. |
| A profile carries something it should not | `POST /api/apply` checks every entry first and refuses the whole profile if one is unknown, out of range, listed twice or not allowed in a profile (volume, mutes, headset settings). It is paced by what it moves, so switching non-stop is slowed and then held, and it leaves the engine alone once it has failed three times. |
| Bug details give something private away | The details a person copies hold three version numbers, the browser's name and major version, and the last error. Canal reports its versions only as digits and dots (anything else is dropped, whatever the library or system returns), and names Razer's library by file name, never by folder. The web app checks every version again and scrubs the error before it keeps it: folders, anything shaped like a key, and line breaks are removed. Nothing is sent anywhere. The person copies the text, or opens the issue form, themselves. |
| A bug or hostile request writes something dangerous to the headset | Only three commands can ever be sent (battery read, auto power-off, sidetone), each with limits, enforced in one place. There is no firmware, wireless pairing, reset or generic write. |
| A tampered or swapped Razer library is loaded | The library must carry a valid signature from Razer USA Ltd. It cannot be changed between the check and the load, and it is loaded from its own folder and System32 only. |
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

Be clear about the limit: **a program already running on this computer can use Canal.** The
token is handed to the page Canal serves, and a program can fetch that page and read it. That
includes programs under another Windows account on the same PC, since a loopback port is shared
by everyone signed in. Treat Canal as belonging to a PC whose other users you trust. What Canal does is keep the damage small. A program that gets in can change your
headset settings, which is annoying and reversible, and it cannot use Canal to listen to the
microphone, read files or run commands. It could do none of that worse than it already can on
its own.

## Why plain HTTP

Canal speaks HTTP on `127.0.0.1`. That traffic never leaves the computer, and reading it needs
administrator rights, which would already give away everything else. TLS would mean adding a
certificate authority of Canal's own to your machine's trust store, a far bigger risk than the
one it removes. The hosted web app itself is served over HTTPS.

## Pairing a hosted web page

A page served from somewhere else (GitHub Pages) can be allowed in, but only if Canal is started
naming it:

```powershell
canal.exe --allow-origin https://example.github.io
```

Without that option there is no pairing and no cross-origin access of any kind. With it:

```mermaid
sequenceDiagram
    participant A as Web app (allowed origin)
    participant W as Pairing window (served by Canal)
    participant C as Canal

    A->>W: opens /pair in a small window
    C-->>W: page with a single-use ticket (60 s)
    W->>A: hello, delivered only to the allowed origin
    A->>W: ready
    Note over W: Allow becomes clickable
    W->>C: you click Allow: ticket
    C-->>W: app token
    W->>A: token, delivered only to the allowed origin
    A->>C: control requests with the token
```

- A different site can open the window, but it never receives the hello, so it cannot enable
  Allow, and the token is never addressed to it. The window cannot be framed, so nothing can be
  laid over the button.
- The app token is separate from the built-in page's token. It works only with the allowed
  `Origin`, only on the control routes and to stop Canal, and not for reading Canal's own page or
  granting a pairing.
- Pairing again replaces the token. The app can also end it (`POST /api/unpair`), and it is gone
  when Canal exits. Canal writes nothing to disk.
- The web app keeps the token in the tab's session storage, so reloading the page stays
  connected. Closing the tab or disconnecting discards it. A browser may save that storage with
  the tab to restore it later; the token stops working when Canal exits. Another page on the
  same origin, opened later in that tab, could read it: the same trust as below.
- Profiles are kept in the browser's local storage for the app's origin, so another page on that
  origin could read or alter them. Canal checks a profile like any other request.
- The app refuses to start inside another site's frame, loads nothing from third parties, and
  may talk only to its own host and `127.0.0.1:47821`. After the first visit it opens without a
  connection, from files kept by its own service worker, which never touches requests to Canal.

Know what you are trusting:

- **An origin is a whole host, not a path.** Every GitHub Pages project under one account shares
  `https://<account>.github.io`, so any of them could ask to pair. Only publish pages there that
  you trust, or give the app its own domain.
- **The page you allow is trusted with these settings.** If it is compromised (a bad dependency,
  a stolen account), it can change them for as long as it stays paired. It can do nothing beyond
  the control table, except close Canal.

## The installer

It installs for one user and asks for no administrator rights. It puts `canal.exe` in
`%LOCALAPPDATA%\Programs\Canal`, adds two Start menu entries, registers `canal:` links for your
account and, unless you clear the box, adds one value under your account's `Run` key so Canal
starts at sign-in. Removing it takes all of that away. It contains no vendor files and downloads
nothing.

A link is written by whoever made the page it is on, so Canal is registered as
`canal.exe --allow-origin <site> --link "<the link>"` and stops reading its command line at
`--link`. Nothing in a link can become an option, however it is quoted.

The installed Canal is started with `--allow-origin https://edisonthedev.github.io`. An origin is
a host, not a path, so this covers every page published on that GitHub account, not only the app.
Pairing still needs your click in Canal's window.

Releases are built by GitHub Actions from a tagged commit, with checksums and a build
attestation. They are not code signed yet.

## What was checked

- Unit tests for the command allowlist (every module and register is swept), the governor and
  the signature check.
- On the running service: missing or wrong token, foreign Origin, cross-site fetch, wrong
  `Host` and wrong method are each rejected; a port squatter is refused; the 13th request in a
  second is refused; bad requests are answered without touching the device.
- Pairing, against the real program: it does not exist without the option; the window opens only
  by navigation and only for the named site; a ticket works once and only from the window;
  look-alike origins, swapped tokens and unlisted routes are refused; a new pairing or an unpair
  ends the old token; only a paired page holding the token can stop Canal.
- What Canal says about the machine: only three plain numbers, checked against the real program
  (no folder, user name, computer name or pairing key anywhere in the reply, and nothing a request
  sends changes it). A hostile library version is dropped, and the library's file name appears in
  errors without its folder. In the web app, folders and keys are removed from the last error
  whatever shape they come in, and a version that is not a version is not shown.
- Options placed after `--link` are ignored, and on a clean machine a `canal:` link starts the
  installed Canal.
- Raw hostile requests against the running program: forged `Host` and `Origin` headers, guessed
  and reused tokens and tickets, smuggling and oversized framing, broken JSON, about a thousand
  randomly damaged requests and held-open connections. It stayed up with flat memory.
- Process mitigations were read back from Windows for the running process.
- All 27 controls were changed and restored on hardware and compared with a snapshot. This
  shows the settings round-trip, not that every effect is audible; see the protocol notes.

## Reporting a problem

This is a personal project. If you find a problem, open an issue in the repository.
