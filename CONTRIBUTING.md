# Contributing

Thanks for your interest! Bug reports, translation fixes and pull requests are welcome.

The repository holds two implementations of BandwidthGuard:

- the original **Python version** in the repository root (v1.x, PySide6), and
- the native **Rust rewrite** in [`rust/`](rust/README.md) (v2.x, egui/eframe).

Both are maintained. Please say in your pull request which version a change affects.

## Development setup – Python version

```bat
git clone https://github.com/bugger0810/BandwidthGuard.git
cd BandwidthGuard
python -m venv .venv
.venv\Scripts\activate
pip install -r requirements.txt -r requirements-dev.txt
python run.py          :: asks for administrator rights (needed for WinDivert)
```

Run the checks before opening a pull request:

```bat
python tools\check_locales.py
python -m pytest
```

## Development setup – Rust version

Requirements: Windows 10/11 x64, Rust 1.75 or newer with the MSVC toolchain
(<https://rustup.rs>), and Inno Setup 6.3+ only for the setup `.exe`.

```bat
cd rust
cargo run --release    :: asks for administrator rights (needed for WinDivert)
```

Run the checks before opening a pull request:

```bat
cd rust
cargo test --locked
cargo build --release --locked
```

`rust\build.bat` does all of this in one step and also builds the setup with Inno Setup.
The engine tests use a fake packet backend and need no Windows driver and no admin rights;
they also run on Linux and macOS. CI and the release workflow run both versions on Windows.

## Project layout

| Path | Content |
|------|---------|
| `src/bandwidthguard/engine.py` | Packet capture, measuring and throttling of several programs (no GUI code) |
| `src/bandwidthguard/pacing.py` | Pure rate-pacing logic (unit-tested) |
| `src/bandwidthguard/main_window.py` | Main window, tray icon |
| `src/bandwidthguard/dialogs.py` | Settings and About dialogs |
| `src/bandwidthguard/widgets.py` | Custom widgets: switch, graph |
| `src/bandwidthguard/rule_card.py` | The card shown for every active limit |
| `src/bandwidthguard/theme.py` | Dark / light palettes and stylesheet |
| `src/bandwidthguard/i18n.py`, `locales/*.json` | Translations |
| `src/bandwidthguard/autostart.py` | Autostart via scheduled task |
| `installer/BandwidthGuard.iss` | Inno Setup script (Python version) |
| `tools/` | Build and maintenance scripts |
| `rust/src/engine.rs` | Rust packet engine, rules, pacer threads, packet parsing (tested with a fake backend) |
| `rust/src/windivert.rs` | Runtime loader/wrapper for `WinDivert.dll` |
| `rust/src/platform.rs` | Process list, Windows port tables, admin rights, theme, autostart |
| `rust/src/app.rs` | egui interface, dialogs, tray handling |
| `rust/locales/*.json` | Translations of the Rust version (embedded at compile time) |
| `rust/assets/` | Icon, DejaVu Sans font and its license, WinDivert DLL/driver and license |
| `rust/installer/BandwidthGuard.iss` | Inno Setup script (Rust version) |

## Translations

Every language is one flat JSON file. The Python version uses
`src/bandwidthguard/locales/`, the Rust version uses `rust/locales/`. Keep both in sync.

**Fix a translation:** edit the text in `<code>.json` and open a pull request.
Keep placeholders such as `{name}` or `{limit}` exactly as they are.

**Add a language (Python):**
1. Copy `en.json` to `<code>.json` (e.g. `sv.json`) and translate the values.
2. Add the language to `LANGUAGES` in `src/bandwidthguard/i18n.py`
   (and to `_PRIMARY_LANG_IDS` if you want Windows language auto-detection).
3. Add a `[Languages]` line and an `AutostartTask` text in `installer/BandwidthGuard.iss`.
4. Run `python tools\check_locales.py`.

**Add a language (Rust):**
1. Copy `rust/locales/en.json` to `<code>.json` and translate the values.
2. Add the language to `LANGUAGES` and `FILES` in `rust/src/i18n.rs`
   (and to `PRIMARY` in `detect_system_language` if you want Windows language auto-detection).
3. Add a `[Languages]` line and an `AutostartTask` text in `rust/installer/BandwidthGuard.iss`.
4. Add the same file to the Python locales as well, or note in the pull request that it is Rust-only.

## Releasing (maintainers)

Python version:
1. Update `__version__` in `src/bandwidthguard/__init__.py` and add an entry to `CHANGELOG.md`.
2. Commit, then create and push a tag: `git tag v1.0.1 && git push origin v1.0.1`.

Rust version:
1. Update `version` in `rust/Cargo.toml`, `version` in `rust/assets/app.manifest` and add an entry
   to `CHANGELOG.md`.
2. Commit, then create and push a tag: `git tag v2.0.0 && git push origin v2.0.0`.

The *Build & Release* workflow builds both installers on Windows and attaches them to the GitHub
Release (`BandwidthGuard-Setup-<version>.exe` from `installer/Output/` and from
`rust/installer/Output/`). If you only changed one version, its installer still gets the version
from its own source file.

## Code style

Python: plain, well-commented code. Explain the *why* in comments, keep functions small,
and keep GUI code and engine code separate.

Rust: keep `unsafe` small and documented, keep the engine free of GUI code, and add a test for
logic that does not need Windows. Check your change with `cargo test` and `cargo build` in `rust/`.
