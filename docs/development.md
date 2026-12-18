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
validation rule.

## Branches and commits

`main` always builds and passes its tests. Work happens on a topic branch and is merged with a
merge commit that explains the change, so the history reads as a list of finished pieces of
work.

| Branch prefix | For |
| --- | --- |
| `feature/` | new behaviour |
| `fix/` | bug fixes |
| `security/` | hardening and safeguards |
| `refactor/` | restructuring with no behaviour change |
| `docs/` | documentation only |

Commit messages follow Conventional Commits (`feat(thx): ...`, `fix(controls): ...`,
`docs: ...`). The subject says what changed in the imperative. The body says why, and what was
checked.
