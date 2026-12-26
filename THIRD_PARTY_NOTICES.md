# Third-party software

BandwidthGuard itself is released under the [MIT License](LICENSE).
It uses the following open-source components. Please refer to each project for
the full license text.

The repository contains two implementations. The table in the first section
belongs to the Python version in the repository root; the second section lists
the components of the Rust rewrite in [`rust/`](rust/README.md).

## Python version (v1.x)

| Component | Purpose | License |
|-----------|---------|---------|
| [Qt for Python (PySide6)](https://www.qt.io/qt-for-python) | User interface | LGPL-3.0 |
| [WinDivert](https://reqrypt.org/windivert.html) | Windows packet capture driver | LGPL-3.0 / GPL-2.0 |
| [pydivert](https://github.com/ffalcinelli/pydivert) | Python bindings for WinDivert (ships a WinDivert build) | LGPL-3.0 |
| [psutil](https://github.com/giampaolo/psutil) | Process and connection information | BSD-3-Clause |
| [PyInstaller](https://pyinstaller.org/) | Packaging into an .exe | GPL-2.0 with bootloader exception |
| [Inno Setup](https://jrsoftware.org/isinfo.php) | Installer | Inno Setup License |

**LGPL note:** The Python build is deliberately a *folder* ("one-dir") build, not a single-file
executable. Qt and WinDivert therefore remain separate, replaceable library files next to
`BandwidthGuard.exe`, as the LGPL requires.

## Rust version (v2.x)

| Component | Purpose | License |
|-----------|---------|---------|
| [WinDivert](https://reqrypt.org/windivert.html) 2.2.2 | Windows packet capture driver (DLL + driver) | LGPL-3.0 |
| [egui / eframe / epaint](https://github.com/emilk/egui) and the other egui crates | User interface and OpenGL window | MIT OR Apache-2.0 |
| [tray-icon](https://github.com/tauri-apps/tray-icon) | System tray icon | MIT OR Apache-2.0 |
| [image](https://github.com/image-rs/image) | Loading the icon at start-up | MIT OR Apache-2.0 |
| [serde](https://serde.rs/) / [serde_json](https://github.com/serde-rs/json) | Settings and translation files | MIT OR Apache-2.0 |
| [windows-sys](https://github.com/microsoft/windows-rs) | Windows API bindings | MIT OR Apache-2.0 |
| [winresource](https://github.com/BenjaminRi/winresource) | Embedding icon and manifest (build time only) | MIT |
| [DejaVu Sans](https://dejavu-fonts.github.io/) 2.37 | Font embedded into the executable | Bitstream Vera / Arev license (see below) |
| [Inno Setup](https://jrsoftware.org/isinfo.php) | Installer | Inno Setup License |

The remaining crates pulled in by `rust/Cargo.lock` are transitive dependencies of the
components above. Run `cargo metadata --manifest-path rust/Cargo.toml --format-version 1`
to list them with their license fields; their license texts are available from their
project pages.

**License files included with the Rust build:**

- WinDivert: [`rust/assets/windivert/LICENSE`](rust/assets/windivert/LICENSE) (LGPL-3.0),
  installed as `licenses/WinDivert-LICENSE.txt`.
- DejaVu Sans: [`rust/assets/DejaVu-LICENSE.txt`](rust/assets/DejaVu-LICENSE.txt)
  (Bitstream Vera Fonts Copyright, Arev Fonts Copyright, DejaVu changes in the public domain),
  installed as `licenses/DejaVu-LICENSE.txt`.

**LGPL note (Rust):** `WinDivert.dll` and `WinDivert64.sys` are installed as separate,
replaceable files next to `BandwidthGuard.exe`, as the LGPL requires.
