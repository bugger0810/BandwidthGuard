# Contributing

Thanks for your interest! Bug reports, translation fixes and pull requests are welcome.

BandwidthGuard is a native **Rust** application (egui/eframe). The old Python version (v1.x) is no
longer maintained on `main`; it stays available in the git history and in the v1.x releases.

## Development setup

Requirements: Windows 10/11 x64, Rust 1.75 or newer with the MSVC toolchain
(<https://rustup.rs>), and Inno Setup 6.3+ only for the setup `.exe`.

```bat
git clone https://github.com/bugger0810/BandwidthGuard.git
cd BandwidthGuard
cargo run --release    :: asks for administrator rights (needed for WinDivert)
```

Run the checks before opening a pull request:

```bat
cargo test --locked --features no-resource
cargo build --release --locked
```

`--features no-resource` skips the embedded icon/manifest (the manifest requires administrator
rights), so the tests can run from a normal shell. `build.bat` does build, driver copy, tests and
the Inno Setup installer in one step.

The engine tests use a fake packet backend and need no Windows driver and no admin rights; they
run on every operating system. CI runs the tests and the release build on Windows.

## Project layout

| Path | Content |
|------|---------|
| `src/main.rs` | Entry point, command-line switches, single instance, admin check |
| `src/app.rs` | egui interface, dialogs, tray handling |
| `src/engine.rs` | Packet engine, rules, pacer threads, packet parsing (tested with a fake backend) |
| `src/windivert.rs` | Runtime loader/wrapper for `WinDivert.dll` |
| `src/platform.rs` | Process list, Windows port tables, admin rights, theme, autostart |
| `src/pacing.rs` | Pure rate pacing (unit-tested) |
| `src/formatting.rs` | Number and unit helpers (unit-tested) |
| `src/settings.rs` | JSON settings with validation |
| `src/i18n.rs`, `locales/*.json` | Translations (embedded at compile time, 10 languages) |
| `src/theme.rs`, `src/widgets.rs`, `src/tray.rs` | Colours, style, custom widgets, tray icon |
| `assets/` | Icon, DejaVu Sans font and its license, WinDivert DLL/driver and license |
| `installer/BandwidthGuard.iss` | Inno Setup script |
| `build.bat`, `build.rs` | One-click build and resource embedding (icon/manifest) |

## Translations

Every language is one flat JSON file in `locales/`.

**Fix a translation:** edit the text in `<code>.json` and open a pull request.
Keep placeholders such as `{name}` or `{limit}` exactly as they are.

**Add a language:**
1. Copy `locales/en.json` to `<code>.json` (e.g. `sv.json`) and translate the values.
2. Add the language to `LANGUAGES` and `FILES` in `src/i18n.rs`
   (and to `PRIMARY` in `detect_system_language` if you want Windows language auto-detection).
3. Add a `[Languages]` line and an `AutostartTask` text in `installer/BandwidthGuard.iss`.
4. Run `cargo test --features no-resource`; the i18n test checks that all languages have the same keys.

## Releasing (maintainers)

1. Update `version` in `Cargo.toml`, the version in `assets/app.manifest`, and add an entry
   to `CHANGELOG.md`.
2. Commit, then create and push a tag: `git tag v2.0.0 && git push origin v2.0.0`.
3. The *Build & Release* workflow runs the tests, builds `BandwidthGuard.exe` and the installer on
   Windows, and attaches `BandwidthGuard-Setup-<version>.exe` to a GitHub Release.

## Code style

Keep `unsafe` small and documented, keep the engine free of GUI code, and add a test for logic that
does not need Windows. Check your change with `cargo test --features no-resource` and
`cargo build --release`.
