<div align="center">

<img src="assets/icon.png" width="110" alt="BandwidthGuard logo">

# BandwidthGuard

**Limit and monitor the bandwidth of individual programs on Windows and Linux.**

[![CI](https://github.com/bugger0810/BandwidthGuard/actions/workflows/ci.yml/badge.svg)](https://github.com/bugger0810/BandwidthGuard/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Windows 10/11, Linux](https://img.shields.io/badge/platform-Windows%2010%2F11%20%7C%20Linux-0078d4)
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
- 🪟 **System tray** on Windows, optional **autostart** on Windows and Linux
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

### Linux

Linux is supported from source. You need Rust 1.75 or newer, the usual egui/eframe build
libraries, `nft` (nftables) and `libnetfilter_queue`:

```sh
# Debian/Ubuntu
sudo apt install build-essential pkg-config libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libxkbcommon-dev libgtk-3-dev nft libnetfilter-queue1
cargo build --release
sudo ./target/release/BandwidthGuard
```

Start it as root or give the binary the needed capability once, so a normal user can run it:

```sh
sudo setcap cap_net_admin+eip target/release/BandwidthGuard
./target/release/BandwidthGuard
```

`setcap` must be applied again after every rebuild or move of the binary. When you start it as
root instead, settings go to `/root/.config/bandwidthguard/`.

Notes for Linux:

- There is no tray icon, so closing the window quits the program (the tray setting has no effect).
  The tray notification is Windows only.
- Install `zenity` or `kdialog` if you want the dialogs that appear when the app cannot start
  (for example, missing rights or a second instance).
- Autostart writes `~/.config/autostart/bandwidthguard.desktop`. Settings are stored in
  `~/.config/bandwidthguard/settings.json`.

## Usage

1. Start BandwidthGuard.
2. Select a program in the list (use the search box; programs without network activity are hidden by default).
3. Enter the limit (e.g. `13`) and pick the unit.
4. Click **Start**. The program appears under **Active limits** with its own live speed and graph.
5. Repeat for as many programs as you like – every limit works independently.
6. Click **Stop** on a program's card to end its limit. Select a limited program again to change its limit (**Update limit**).

On Windows, closing the window keeps BandwidthGuard running in the system tray (can be changed in
*Settings*). On Linux, closing the window quits the program.

## How it works

BandwidthGuard uses [WinDivert](https://reqrypt.org/windivert.html) 2.2 to intercept network packets.
Port ownership is read directly from the Windows TCP/UDP tables (`GetExtendedTcpTable` /
`GetExtendedUdpTable`) every 250 ms, separate for TCP and UDP. Incoming packets of a limited program
are released at the configured rate; excess packets are dropped, which makes TCP slow the sender down
on its own. Details are in [`src/engine.rs`](src/engine.rs) and [`src/windivert.rs`](src/windivert.rs).

On Linux the same engine uses **NFQUEUE** (Netfilter) instead of WinDivert. Two `nftables` rules
send TCP/UDP packets to queue 4242 with the `bypass` flag, so traffic is never blocked while the app
is not running. Port ownership is read from `/proc/net/*` and `/proc/<pid>/fd`. See
[`src/nfqueue.rs`](src/nfqueue.rs).

## Known limitations

- Accuracy is "good", not "exact": expect a few percent deviation, measured including packet headers.
- A program's new connections are detected within about 250–500 ms.
- IPv4 and IPv6 packets that cannot be parsed (fragments, IPv6 extension headers, other protocols) are passed through without throttling.
- Programs are matched by executable name, not by full path. Two programs with the same file name share one limit.
- Loopback traffic (localhost) is not limited.
- **Do not use it together with games that have anti-cheat software.** Packet-filter drivers can trigger it.
- Some antivirus programs flag WinDivert-based tools (false positive). Add an exception if needed.
- Windows 10 / 11 (64-bit) and Linux. No tray icon on Linux.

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

On Linux: `cargo test --features no-resource` runs all tests, including the `/proc` parsing tests.
`cargo build --release` creates `target/release/BandwidthGuard`. The app needs `nft`,
`libnetfilter-queue1` and root or `CAP_NET_ADMIN` to start a limit.

### Automatic releases

Push a tag like `v2.0.0` and the [release workflow](.github/workflows/release.yml) runs the tests,
builds the program and the installer on GitHub and attaches `BandwidthGuard-Setup-<version>.exe`
to a release. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Settings & uninstall

Settings live in `%APPDATA%\BandwidthGuard\settings.json` (Windows) or
`~/.config/bandwidthguard/settings.json` (Linux). Uninstalling via *Apps & features* removes the
program and the autostart entry; delete that folder as well if you want to remove your settings.

## Translations

Translations were written with AI assistance and are not reviewed by native speakers.
Corrections are very welcome – every language is a single JSON file in
[`locales`](locales). See [CONTRIBUTING.md](CONTRIBUTING.md#translations).

## License

[MIT](LICENSE) © 2026 bugger0810. Third-party components: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
