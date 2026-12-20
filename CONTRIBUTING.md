# Contributing

## Reporting a problem

In the web app, click **CANAL** at the top left and press **Report a bug**. It opens the bug
report form and copies the details that help: the versions of Canal, the web app, Razer's
library, Windows and your browser, and the last error. They never hold a pairing key, a user
name or a folder. Paste them into the form and say what you did and what happened.

Canal is a small project and problems are fixed as they come up.

## Sending a change

For anything bigger than a small fix, open an issue first so the idea can be agreed before you
spend time on it.

To build and test, see [Development](docs/development.md). In short:

```powershell
. .\env.ps1
cd bridge
cargo test --release
cd ..\web
pnpm install
pnpm run check
pnpm run test
pnpm run build
pnpm run size
```

Things that matter to Canal:

- **No test touches the headset.** Tests start Canal with `--no-device`. A test that needs the
  hardware does not belong in the test suite.
- **A new endpoint or argument needs a test that tries to abuse it.** Wrong tokens, foreign
  origins, oversized and malformed input are the usual starting points. Read
  [Security](docs/security.md) first.
- **Canal only listens on this computer and writes nothing to disk.**
- **Send the headset only commands from its allowlist.** No firmware, pairing, reset or generic
  writes. [Protocol notes](docs/protocol.md) has the rules for the headset and for Razer's
  library, including the names it must never be given.
- **Keep Razer's files out of the repository.**
- **Chrome is the browser Canal supports.**

Work on a topic branch (`feat/`, `fix/`, `docs/` and so on) and write commit messages in the
Conventional Commits style, as described under
[Branches and commits](docs/development.md#branches-and-commits).

Write documents and interface text plainly: specific and short, without marketing words or emoji.

## License

By contributing you agree that your work is released under the [MIT license](LICENSE).
