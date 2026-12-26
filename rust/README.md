# BandwidthGuard (Rust rewrite)

Native Rust rewrite of BandwidthGuard for Windows 10/11 (x64). It limits the
download speed of individual programs with the WinDivert 2.2 packet filter.

The Python version stays in the repository root for reference. This folder is a
complete, stand-alone implementation.

## What is new compared to the Python version

- **Native executable** (egui/eframe, OpenGL). No Python, no PySide6, no
  PyInstaller. One small `.exe` plus the two WinDivert files.
- **Fixed engine concurrency.** Each filter session owns its threads. Stopping
  always marks the session as stopped first, wakes the receiver, joins the
  receiver and the port scanner, flushes the pacer queues and only then closes
  the filter. A fast stop/start cycle can no longer produce a false crash
  message or leak a background thread.
- **Exact port ownership from Windows itself.** Ports are read with
  `GetExtendedTcpTable` / `GetExtendedUdpTable` instead of asking every process
  with `psutil`. The map is refreshed every 250 ms and also separates TCP from
  UDP, so TCP and UDP ports with the same number do not collide.
- **Hardened inputs.** Settings are validated and clamped after loading.
  Limits and program names are checked before a rule is created. Packets that
  cannot be parsed (fragments, other protocols) pass through untouched.
- **Minimal `unsafe`.** WinDivert is loaded at run time with
  `LoadLibraryW`/`GetProcAddress`; the file is taken from the folder of the
  executable. Unsafe blocks are small and documented. No C compiler is needed.
- **Integrated resources.** Icon, font (DejaVu Sans, covers Latin and Cyrillic),
  all 10 translations and the manifest (administrator rights, DPI awareness)
  are embedded into the executable.
- **Modern interface.** Dark/light/system theme, custom-drawn toggle switches,
  live 60-second graph per limit, coloured program badges, modal dialogs and a
  native dark title bar.
- **Tests without Windows.** The engine is generic over a packet backend, so
  the multi-program throttling test and the stop/restart test run on every
  operating system (`cargo test`).

## Requirements

- Windows 10/11 x64
- Rust 1.75 or newer with the MSVC toolchain (https://rustup.rs)
- Inno Setup 6.3+ (only to create the setup `.exe`)

## Build

```bat
build.bat
```

`build.bat` runs `cargo build --release`, copies `WinDivert.dll` and
`WinDivert64.sys` next to the executable, runs the tests and – if Inno Setup is
installed – creates `installer\Output\BandwidthGuard-Setup-2.0.0.exe`.

Manual build:

```bat
cargo build --release
copy assets\windivert\WinDivert.dll target\release\
copy assets\windivert\WinDivert64.sys target\release\
cargo test
```

To run from source: `cargo run --release`.

## Layout

| Path | Content |
|------|---------|
| `src/main.rs` | Entry point, command-line switches, single instance, admin check |
| `src/app.rs` | egui interface, dialogs, tray handling |
| `src/engine.rs` | Packet engine, rules, pacer threads, packet parsing |
| `src/windivert.rs` | Safe loader/wrapper for `WinDivert.dll` |
| `src/platform.rs` | Process list, port tables, admin, theme, autostart |
| `src/pacing.rs` | Pure rate pacing (unit-tested) |
| `src/formatting.rs` | Number and unit helpers (unit-tested) |
| `src/settings.rs` | JSON settings with validation |
| `src/i18n.rs`, `locales/` | Translations (embedded, 10 languages) |
| `src/theme.rs`, `src/widgets.rs` | Colours, style, custom widgets |
| `assets/windivert/` | WinDivert 2.2.2 x64 DLL, driver and license (LGPLv3) |
| `assets/DejaVuSans.ttf` | Font (free license, see DejaVu license terms) |

## Security notes

- The app needs administrator rights because of the packet filter driver. The
  manifest requests them; Windows shows the normal UAC prompt.
- `WinDivert.dll` is loaded only from the folder of `BandwidthGuard.exe`. Keep
  that folder writable only by administrators (the installer installs to
  `Program Files`).
- The autostart task runs the executable with highest privileges at logon
  (standard Windows scheduled task, no UAC prompt).
- No network connections are made by the app itself, and no telemetry exists.
- Settings are stored as JSON in `%APPDATA%\BandwidthGuard\settings.json`.

## Third-party components

- WinDivert 2.2.2 (LGPLv3) – `assets/windivert/LICENSE`
- egui / eframe (MIT/Apache-2.0)
- DejaVu Sans (Bitstream Vera / DejaVu license)
- Other crates: see `Cargo.lock` and `cargo metadata`.
