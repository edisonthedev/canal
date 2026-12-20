# Development

## Toolchain

Everything needed to build lives in `toolchain/` inside the repository (git-ignored, about
1.6 GB). Nothing is written to PATH or the registry, and deleting the folder removes it all.

- Rust, with the `x86_64-pc-windows-gnullvm` target
- llvm-mingw as the linker

Each shell session opts in with:

```powershell
. .\env.ps1
```

## Build and test

```powershell
cd bridge
cargo build --release      # canal.exe and canalctl.exe
cargo test --release       # unit and end-to-end tests, no hardware needed
```

The unit tests cover the logic that protects the hardware (command allowlist, governor,
signature check) and the JSON reader, including a seeded fuzz run of 300,000 inputs.

`tests/service.rs` starts the real `canal.exe` and attacks it over a socket: wrong or missing
tokens, foreign Host and Origin headers, odd methods and paths, malformed and oversized
requests, duplicate headers, slow and stalled clients, connection floods, 900 parallel
requests, single instance, and quit. It takes about 7 seconds.

These tests start Canal with `--no-device`, which makes it refuse to open the headset or the
THX engine. No test can change a real headset's settings, even by accident. Keep it that way:
a test that needs the hardware does not belong in `cargo test`.

## Running it from source

```powershell
. .\env.ps1
cd bridge
cargo build --release
.\target\x86_64-pc-windows-gnullvm\release\canal.exe
```

Open <http://127.0.0.1:47821/> for the built-in test page, which has a control for everything
Canal can change. `canalctl.exe` is a small command-line tool for scripting and debugging. A
Canal started by hand only talks to the hosted web app if you name it:
`--allow-origin https://edisonthedev.github.io`. To let a web page of your own use it, start
Canal with `--allow-origin https://<your site>` (see [security](security.md)). Running the web
app itself is described under [Web app](#web-app).

## One-command quality check

```powershell
.\scripts\qa.ps1                # build, all tests, 6,000-request load run, leak check
.\scripts\qa.ps1 -Soak 10       # plus ten minutes of steady load with leak sampling
.\scripts\qa.ps1 -Hardware      # plus read-only battery and state reads on the real headset
```

The leak check samples the process's private memory, handle count and thread count after a
warm-up and again at the end. It fails if memory grows by more than 512 KB, handles by more
than 4, or threads by more than 2. The script exits non-zero on any failure, so it can gate a
commit. It never writes to the headset; `-Hardware` only reads, and compares the full state
before and after to prove that.

## Trying it on the headset

`canalctl` is the quickest way to poke at the device:

```powershell
canalctl battery
canalctl thx dump          # reads every THX value, changes nothing
```

When testing changes on real hardware, follow these rules. They exist because the headset is
in daily use.

1. Take a snapshot of every value first (`GET /api/state`).
2. Warn whoever is listening before anything audible changes.
3. Restore each control right after checking it, and diff against the snapshot at the end.
4. Never pass the THX library a name it did not list. It throws a C++ exception that ends the
   process. Validate against the engine's lists, as `controls.rs` does.
5. Read `docs/protocol.md` before adding a call to the THX library. Several of its rules are
   not obvious (bare-array EQ payloads, 32-bit booleans, setters that report success when
   ignored).

## Adding a control

Add one entry to the `CONTROLS` table in `bridge/src/controls.rs`: an id, a group, a label, the
kind (toggle, slider, choice or EQ) with its range, and the engine getter and setter. The API
and the test page pick it up with no other change. Add a unit test if the control has a new
validation rule. A new control gets its grace time from its kind (see below); give it a special
one in `limits()` only if it needs it, as Spatial Audio does.

## Tuning the pacing limits

All the numbers that pace changes live in one table, `bridge/src/tuning.rs`. Each has a default
and a hard range, and any of them can be adjusted when Canal starts:

```powershell
canal.exe --tune spatial_ms=1200 --tune switch_ms=400
```

| Setting | Default | Range | What it paces |
| --- | --- | --- | --- |
| `slider_ms` | 80 | 40 - 500 | grace time after an audio slider change (volume, levels) |
| `eq_ms` | 150 | 60 - 1000 | equalizer bands |
| `switch_ms` | 500 | 250 - 3000 | switches (bass boost, mute, mic effects) |
| `spatial_ms` | 800 | 400 - 5000 | THX Spatial Audio, which reloads the room and effect chain |
| `preset_ms` | 1000 | 600 - 5000 | sound and mic presets |
| `hid_ms` | 1000 | 600 - 10000 | settings stored in the headset (sidetone, auto power-off) |
| `eq_reset_ms` | 1000 | 600 - 5000 | the equalizer reset |
| `switches_per_window` | 12 | 2 - 20 | switches and presets accepted per window, across all controls |
| `switch_window_s` | 5 | 2 - 30 | length of that window, in seconds |
| `changes_per_second` | 12 | 4 - 24 | all changes together |
| `failures_before_rest` | 3 | 2 - 10 | engine failures in a row before it is left alone |
| `rest_s` | 10 | 5 - 60 | how long it is left alone, in seconds |
| `cool_per_min` | 60 | 30 - 120 | how fast the ladder's heat drains, per minute |
| `warm_at` | 12 | 10 - 15 | heat at which heavy changes are first spaced out |
| `hot_at` | 18 | 16 - 23 | heat at which they are spaced out further |
| `hold_at` | 28 | 24 - 60 | heat at which everything is held |
| `warm_gap_ms` | 1200 | 600 - 5000 | space between heavy changes, first step |
| `hot_gap_ms` | 2000 | 1200 - 8000 | space between heavy changes, second step |
| `hold_s` | 8 | 3 - 30 | how long a hold lasts, in seconds |
| `eager_ms` | 600 | 300 - 1500 | how soon after a wait another change counts as pushing |

The ranges are the safety floor and ceiling. A value outside its range, an unknown name, a
repeat or anything that is not plain digits makes Canal exit with code 2 instead of starting
(it has no console, so check `$LASTEXITCODE` when starting it from a terminal). Limits are fixed
for the life of the process and no request can change them. `GET /api/controls` reports the grace
time in effect for every control as `settle_ms`.

To tune by feel, restart Canal with different values and try the toggles from the web app. When
a value settles, change its default in the table; the unit test that pins the defaults will tell
you which other tests to update.

### The ladder

The grace times above apply to everyone. The ladder is for someone who will not stop, and ordinary
use should never meet it. Each change adds heat that drains away steadily: a switch adds 1, a
preset or a headset setting 1.5, a slider move 0.1. "Heavy" changes (switches, presets, headset
settings, equalizer reset) are the ones it spaces out. Someone slowed who presses again as soon as
they are let is pushing: the change adds two or three times as much and the wait drains nothing.
Someone who pauses first cools as anyone does.

The simulated people in `controls.rs` are the specification. Some look around, compare a sound,
try presets, fidget or drag sliders, plus two thousand random sessions, and none of them may
reach the first step. So must anyone unhurried (a switch every 1.2 s or a preset every 1.5 s, for
as long as they like), and someone slowed who eases off must be let go. Others mash buttons and
must be held within 50 seconds. Change a default
and these tests say who it now affects.

A profile is on the same ladder, weighed by what it turns out to move: the switch itself 1.5, each
preset another 1.5, Spatial Audio 1 and every other setting 0.1, or nothing when nothing differs.
The next one waits `switch_ms` after it has finished, and the ladder's gaps are counted from that
moment too. Comparing two very different profiles every few seconds never meets it; picking the
next one the moment the last is done is slowed after a few and then held.

A reply to a change carries `"pace":{"level":1,"hold_ms":1200}` only while the ladder is pressing:
level 1 or 2 means heavy controls wait `hold_ms`, level 3 means nothing is accepted for that long.
`GET /api/controls` marks heavy controls with `"heavy":true`.

## Web app

The app in `web/` is Svelte 5, built with Vite and checked with TypeScript 7. It needs Node and
pnpm. Packages, the pnpm store and the cache all stay inside `web/`, so deleting that folder's
`node_modules`, `.pnpm-store` and `.pnpm-cache` removes them.

```powershell
cd web
pnpm install
pnpm run check   # types
pnpm run test    # unit tests, no bridge or headset needed
pnpm run build   # static site in dist/
```

To try it against a real bridge, start Canal naming the local origin, then serve the built site:

```powershell
canal.exe --allow-origin http://localhost:5173
```

```powershell
pnpm run preview
```

Pushing to `main` publishes the built site to GitHub Pages, once the checks pass.

`preview` serves the built site with its content security policy, which `pnpm run dev` leaves
out. The port is fixed because Canal has to be told the exact origin.

To work on the look without Canal or a headset, run `pnpm run dev` and open
<http://localhost:5173/?demo>, or `?demo&off` for one that is switched off. It shows a pretend
headset, and is left out of the built site.

The headset is drawn only while there is one to control. Otherwise a red power sign says why:
not connected, switched off, or Canal not answering. The app looks every 10 seconds while the
headset is on and every 4 while waiting for it, and not at all while the page is hidden.

A lost connection sorts itself out. Whatever could have made the screen untrue (an unanswered
request, the headset switched off, a long absence) marks it stale, and everything is read again
as soon as that is possible. If Canal was restarted, the app says so and asks to connect again.
Reloading the tab keeps the pairing. The built site also keeps its own files with a service
worker, so it opens without internet; to see a new build, reload once with a connection.

The headset in the picture is an original model with no logos or textures. The Sound menu keeps
the right ear cup solid and the Microphone menu keeps the mic; the rest of the headset turns to
outlines. Each feature has an effect that shows only while its menu is open. The picture is drawn
only while something is moving, and the effects come to rest a few seconds after the page was last
touched.

The whole model is `web/model/headset.full.glb`. The site ships `src/assets/headset.glb`, the same
model without the triangles that no camera in the app can show, since the headset cannot be turned
by hand, and with its normals stored in a byte per axis. After changing the model or the camera views, rewrite it with:

```sh
pnpm run trim
```

`scripts/trim-model.test.mjs` fails if the two no longer draw the same from the app's views.

A replacement for the full model has to be a plain glTF binary (the content security policy rules out the
Draco, meshopt and KTX2 decoders), stay under the size budget that `pnpm run size` checks, and
keep these names, which `src/scene/model.test.ts` verifies:

| Name | What the app does with it |
| --- | --- |
| `anchor_sound`, `anchor_mic`, `anchor_headset` | places the three markers |
| `fx_cup_L`, `fx_cup_R`, `fx_mic` | centres the effects on the cups and the mic |
| material `light_cup` | the ring on each cup, red when the sound is muted |
| material `light_mic` | the mic collar, red when the mic is muted |

Its nodes may only be moved, not turned or scaled, which the trim relies on. It faces +z with y up, is about 2.2 units tall, and the wearer's left (the mic) is +x.

## Profiles

A profile is a named set of sound and microphone settings kept in the browser's local storage.
`POST /api/apply` takes `{"values":{id: value}}` and answers with what changed, what each of
those settings now holds, and any it could not apply:

```json
{"ok":true,"value":{"changed":["preset"],"values":{"preset":"Music"},"errors":{}}}
```

The whole profile is checked before anything is touched. Presets are applied first, because
choosing one replaces other settings, then only what differs. Headset volume, both mutes and the
headset's own settings are never part of one, so applying a profile writes nothing to the
headset's memory.

While the ladder is pressing the app sends no profile. The outline round the chosen one empties
as the wait runs out, the others are dimmed, and a click on one of them only tugs at it.

## About card and bug details

The CANAL name top left opens a small card: Canal's version, the web app's, a link to the
changelog, "Report a bug" and "Copy details". The card works when nothing is connected, since that
is when people most need to report something. The web app's version is the commit it was built
from (`scripts/build-id.mjs`, shown as "dev" without git). The changelog link goes to
`CHANGELOG.md` on GitHub. "Report a bug" opens a new issue from the bug report form
(`.github/ISSUE_TEMPLATE/bug_report.yml`) and copies the details first, so they can be pasted
into it.

The details are plain lines, and a line is left out when it is not known:

```text
Canal: 0.10.0
Web app: 1f4cac0
Razer library: 1.1.42.1
Windows: 10.0.26300
Browser: Chrome 131
Last error: none
```

Canal supplies the Razer library's and Windows' versions in `GET /api/state` (`razer`, `windows`;
`razer` only once the engine has loaded). Canal 0.9.0 sends neither, and the card and the details
then simply omit them. `lib/about.ts` is the one place that decides what may be shown: a version
must be digits and dots, the browser is reduced to its name and major version, and the last error is
scrubbed of folders and key-shaped text before it is kept. `about.test.ts` and the bridge's
`service.rs` try to smuggle a path, a user name, a pairing key and a computer name through.

Canal's own messages name Razer's library by file name only, because its folder holds the Windows
user's name. A name that stands alone in an error cannot be told from any other word, so keep new
messages free of them.

In the dev server `?demo&fault` gives one setting a hostile error (a path with a user name, and a
key), to see that the copied details hold neither.

## Releasing

1. Set the version in `bridge/Cargo.toml`, run `cargo build` so `Cargo.lock` follows, add the
   release to `CHANGELOG.md` (rename "Unreleased" and give it the date), and merge to `main`.
2. Tag that commit `v<version>` and push the tag.
3. The release workflow tests and builds Canal, installs and removes the installer on a clean
   machine, and drafts a release. Read the draft, then publish it.
4. Once it is published, set `LATEST` in `web/src/lib/version.ts` to the new version and merge.
   That is what shows "Update Canal" to everyone on an older one, so never do it before the
   download exists.

Before 1.0, a release with new features raises the middle number (0.9.0 to 0.10.0) and one with
only fixes raises the last.

The web app reaches everyone, including people on an older Canal, so anything that needs a newer
Canal is hidden there, never shown broken. Ask Canal what it can do rather than comparing
versions: `GET /api/controls` marks the controls a profile holds with `"profile":true`, and the
app shows profiles only when it sees one. The version, sent in `GET /api/state` (0.9.0 sends
none), is for the update notice and for bug reports, which also take the Razer library's and
Windows' versions from the same reply.

Releases are built with the MSVC toolchain, so the installer is made and tested in CI. To build one
locally you need [Inno Setup](https://jrsoftware.org/isinfo.php):
`ISCC /DVersion=0.9.0 /DExe=<path to canal.exe> installer\canal.iss`.
`scripts/test-installer.ps1` installs and removes it for real, so it only runs in CI.

The icon, `bridge/assets/canal.ico`, is the mark in `web/public/favicon.svg` drawn at eight sizes,
with heavier strokes for the small ones.

## Branches and commits

`main` always builds and passes its tests. Work happens on a topic branch and is merged with a
merge commit that explains the change, so the history reads as a list of finished pieces of
work.

| Branch prefix | For |
| --- | --- |
| `feat/` | new behaviour |
| `fix/` | bug fixes |
| `security/` | hardening and safeguards |
| `refactor/` | restructuring with no behaviour change |
| `docs/` | documentation only |

Commit messages follow Conventional Commits (`feat(thx): ...`, `fix(controls): ...`,
`docs: ...`). The subject says what changed in the imperative. The body says why, and what was
checked.
