# Changelog

All notable changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/), versions follow [SemVer](https://semver.org/).

## [Unreleased]

### Added
- **Linux support.** The app now compiles and runs on Linux:
  - Packet filter backend based on Netfilter queues (**NFQUEUE**, `libnetfilter_queue.so.1`
    loaded at run time) with two `nftables` rules and a `bypass` flag; the table is removed when
    a limit session ends (`src/nfqueue.rs`).
  - Program list and port ownership from `/proc` (executable names, TCP/UDP sockets, socket
    inodes -> process ids).
  - Root or `CAP_NET_ADMIN` is enough; `pkexec` is used to request rights, and an error message
    explains how to start with rights when that fails.
  - Autostart through an XDG `.desktop` entry, single instance through a lock file, language
    from `LC_ALL`/`LANG`, theme from `GTK_THEME`/`gsettings`, settings in
    `~/.config/bandwidthguard/settings.json`.
  - Linux texts for the autostart option, the about dialog and the missing-rights message in all
    10 languages.
- New `PacketBackend::drop_packet` hook so dropped packets get a proper NF_DROP verdict on Linux.
- CI runs the tests on Linux too; README and README.de.md describe the Linux build.

### Changed
- `main.rs` reads settings and language before the rights check, and shows a message with exit
  code 1 when the app cannot get rights (before, it exited silently with 0).

## [2.0.1]

### Fixed
- The installer's finish-page launch option now starts BandwidthGuard with administrator
  rights. Before, it failed with Windows error 740 ("CreateProcess failed; code 740"),
  because Inno Setup runs `[Run]` entries without elevation by default. The option text now
  says that the program runs as administrator, in all installer languages.
- The same elevation fix applies to creating the autostart task during setup and to the
  cleanup step during uninstallation.

## [2.0.0] – Rust rewrite

### Added
- **Native Rust implementation** (egui/eframe, OpenGL): one executable plus the WinDivert
  DLL/driver, no Python, PySide6 or PyInstaller needed.
- **Rust is now the main version of the repository.** Sources, build script, installer and tests
  live in the repository root. The Python version (v1.x) stays in the git history and in the old
  releases.
- Port ownership is read directly from the Windows TCP/UDP tables (`GetExtendedTcpTable` /
  `GetExtendedUdpTable`), separate for TCP and UDP; the map is refreshed every 250 ms.
- The engine is generic over the packet backend, so the multi-program and stop/restart tests run
  without Windows (`cargo test`).
- CI and the release workflow test and build the Rust version; a tag like `v2.0.0` attaches
  `BandwidthGuard-Setup-2.0.0.exe` to a GitHub Release.
- License files for the embedded DejaVu Sans font and a list of the Rust crates in
  `THIRD_PARTY_NOTICES.md`.

### Changed
- Rust interface with dark / light / system theme, custom toggle switches, live 60-second graph
  per limit, program badges, modal dialogs and a native dark title bar.
- Settings are validated and clamped after loading; invalid limits (`NaN`, negative, too large)
  and empty program names are rejected by the engine.
- A hidden start (`--minimized`, "Start minimized") only happens when a tray icon was created;
  otherwise the window is shown.

### Fixed
- Stopping and immediately starting the packet filter can no longer leak a thread or show a false
  crash message: each filter session owns its threads and is joined before the filter is closed.
- A failed start in the engine leaves no half-created rule, thread or filter session behind.
- IPv4 and IPv6 packets with unparseable headers (fragments, extension headers) pass through
  untouched instead of blocking the connection.

## [1.0.1]

### Added
- **Limit several programs at the same time**, each with its own independent limit, live speed,
  totals and graph ("Active limits" list). A limit can be changed on the fly ("Update limit").
- Programs with an active limit are highlighted in the program list.

### Changed
- The tray tooltip shows the combined speed of all active limits; the tray menu stops all limits at once.

### Fixed
- Controls (limit field, unit buttons, Start button, ...) could be cut off right after opening the window.
  The window now never gets smaller than its content needs.
- Windows notifications showed "bugger0810.BandwidthGuard" as the app name; they now show "BandwidthGuard".

## [1.0.0] – Initial release

### Added
- Limit the **download speed of a single program** (e.g. 13 Mbit/s on a 16 Mbit/s line).
- Live **traffic monitor** (download / upload, totals, 60-second graph); "measure only" mode.
- Modern Qt interface with **dark / light / system** theme.
- Program list with search, icons and connection counts.
- **System tray** icon; optional "keep running when the window is closed".
- **Autostart with Windows** (via an elevated scheduled task – no UAC prompt at logon).
- **10 languages**: DE, EN, FR, ES, IT, NL, PL, TR, PT, RU. Default follows Windows.
- Settings are remembered between runs.
- Windows installer (Inno Setup) with language selection and optional desktop icon / autostart.
- GitHub Actions workflows for CI and automatic release builds.
