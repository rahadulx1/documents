# Documents

A fast PDF reader and editor for Windows and Mac. Your files stay on your
computer: the app never goes online by itself.

**This is a preview.** See [CHANGELOG.md](CHANGELOG.md) for what works and what
is still to come, [limitations](docs/limitations.md) for what it can't do, and
[shortcuts](docs/shortcuts.md) for the keys.

## Install

Take the file for your system from the Releases page.

- **Windows:** run `documents-…-setup.exe`, or unpack `documents-…-windows-x86_64.zip` and start
  `documents.exe` without installing. Windows may say it protected your PC,
  because the installer isn't signed: choose *More info*, then *Run anyway*.
- **Mac:** open the `.dmg` and drag Documents to Applications. The first time, macOS
  refuses to open it: go to *System Settings → Privacy & Security* and choose
  *Open Anyway*.

## Build

Needs [Rust](https://rustup.rs); the right version is chosen by itself.

    cargo run --release -p documents
    cargo test --workspace

Installers: `tools/bundle/macos.sh --dmg` and `tools/bundle/windows.sh`.

## Credits

The PDF engine comes from [Darkline](https://github.com/anomalyco/darkline) and
the window from GPUI, both open source. [NOTICE](NOTICE) names everything else.
MIT or Apache-2.0, as you choose.
