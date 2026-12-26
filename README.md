<div align="center">

<img src="assets/icon.png" width="110" alt="BandwidthGuard logo">

# BandwidthGuard

**Limit and monitor the bandwidth of individual programs on Windows.**

[![CI](https://github.com/bugger0810/BandwidthGuard/actions/workflows/ci.yml/badge.svg)](https://github.com/bugger0810/BandwidthGuard/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Windows 10/11](https://img.shields.io/badge/platform-Windows%2010%2F11-0078d4)
![Rust](https://img.shields.io/badge/Rust-1.75%2B-orange?logo=rust)

English · [Deutsch](README.de.md)

</div>

> 🤖 **Vibe-coded.** This project was created through AI-assisted "vibe coding". The code is
> commented and open for review – feedback and pull requests are very welcome.

BandwidthGuard is a native **Rust** application (egui/OpenGL). Since v2.0 the Rust version is the
main version of this repository; the old Python version stays available in the git history and in
the v1.x releases.

## Why?

Windows can only throttle *upload* traffic per program out of the box. BandwidthGuard
fills the gap: pick a program, set a limit such as **13 Mbit/s** on your 16 Mbit/s line,
and the rest of your connection stays free for everything else.

## Features

- 🎯 **Per-program download limit** (Mbit/s or MB/s)
- 🧩 **Several programs at once, each with its own independent limit** (e.g. program X at 10 Mbit/s, program Y at 11 Mbit/s)
- 📊 **Live traffic monitor** – download/upload speed, totals and a 60-second graph
- 👀 **"Measure only" mode** to see what a program really uses, without limiting it
- 🔎 Program list with **search and connection counts**
- 🌗 Modern interface with **dark / light / system** theme and a native dark title bar
- 🪟 **System tray** support, optional **autostart with Windows**
- 🌍 **10 languages** – Deutsch, English, Français, Español, Italiano, Nederlands, Polski, Português, Русский, Türkçe
  (the installer and the app default to your Windows language)
- 💾 Remembers your settings
- 📦 One small `.exe` plus the two WinDivert files – no Python, no runtime to install

## Installation

1. Download `BandwidthGuard-Setup-<version>.exe` from the [Releases](../../releases) page.
2. Run it, choose your language and follow the wizard.

> **Windows SmartScreen warning?** The installer is not code-signed (certificates cost money), so
> Windows may show "Windows protected your PC". Click **More info → Run anyway**.
> You can inspect the complete source code here and even build the installer yourself.

BandwidthGuard needs **administrator rights** because it uses a packet-filter driver.

## Usage

1. Start BandwidthGuard.
2. Select a program in the list (use the search box; programs without network activity are hidden by default).
3. Enter the limit (e.g. `13`) and pick the unit.
4. Click **Start**. The program appears under **Active limits** with its own live speed and graph.
5. Repeat for as many programs as you like – every limit works independently.
6. Click **Stop** on a program's card to end its limit. Select a limited program again to change its limit (**Update limit**).

Closing the window keeps BandwidthGuard running in the system tray (can be changed in *Settings*).

## How it works

BandwidthGuard uses [WinDivert](https://reqrypt.org/windivert.html) 2.2 to intercept network packets.
Port ownership is read directly from the Windows TCP/UDP tables (`GetExtendedTcpTable` /
`GetExtendedUdpTable`) every 250 ms, separate for TCP and UDP. Incoming packets of a limited program
are released at the configured rate; excess packets are dropped, which makes TCP slow the sender down
on its own. Details are in [`src/engine.rs`](src/engine.rs) and [`src/windivert.rs`](src/windivert.rs).

## Known limitations

- Accuracy is "good", not "exact": expect a few percent deviation, measured including packet headers.
- A program's new connections are detected within about 250–500 ms.
- IPv4 and IPv6 packets that cannot be parsed (fragments, IPv6 extension headers, other protocols) are passed through without throttling.
- Programs are matched by executable name, not by full path. Two programs with the same file name share one limit.
- Loopback traffic (localhost) is not limited.
- **Do not use it together with games that have anti-cheat software.** Packet-filter drivers can trigger it.
- Some antivirus programs flag WinDivert-based tools (false positive). Add an exception if needed.
- Windows 10 / 11, 64-bit only.

## Build from source

Requirements: Windows 10/11 x64, Rust 1.75 or newer with the MSVC toolchain (<https://rustup.rs>),
and [Inno Setup 6.3+](https://jrsoftware.org/isdl.php) only for the setup `.exe`.

```bat
git clone https://github.com/bugger0810/BandwidthGuard.git
cd BandwidthGuard
build.bat
```

`build.bat` builds the release executable, copies `WinDivert.dll` and `WinDivert64.sys` next to it,
runs the tests and – if Inno Setup is installed – creates
`installer\Output\BandwidthGuard-Setup-<version>.exe`.

Manual build:

```bat
cargo build --release
copy assets\windivert\WinDivert.dll target\release\
copy assets\windivert\WinDivert64.sys target\release\
cargo test --features no-resource
```

`--features no-resource` skips the embedded manifest (which requires administrator rights), so the
tests can run from a normal shell. To run from source: `cargo run --release`.

### Automatic releases

Push a tag like `v2.0.0` and the [release workflow](.github/workflows/release.yml) runs the tests,
builds the program and the installer on GitHub and attaches `BandwidthGuard-Setup-<version>.exe`
to a release. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Settings & uninstall

Settings live in `%APPDATA%\BandwidthGuard\settings.json`. Uninstalling via *Apps & features* removes the
program and the autostart entry; delete that folder as well if you want to remove your settings.

## Translations

Translations were written with AI assistance and are not reviewed by native speakers.
Corrections are very welcome – every language is a single JSON file in
[`locales`](locales). See [CONTRIBUTING.md](CONTRIBUTING.md#translations).

## License

[MIT](LICENSE) © 2026 bugger0810. Third-party components: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
