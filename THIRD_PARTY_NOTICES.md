# Third-party software

BandwidthGuard itself is released under the [MIT License](LICENSE).
It uses the following open-source components. Please refer to each project for
the full license text.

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

The remaining crates pulled in by `Cargo.lock` are transitive dependencies of the
components above. Run `cargo metadata --format-version 1` to list them with their
license fields; their license texts are available from their project pages.

**License files included with the build:**

- WinDivert: [`assets/windivert/LICENSE`](assets/windivert/LICENSE) (LGPL-3.0),
  installed as `licenses/WinDivert-LICENSE.txt`.
- DejaVu Sans: [`assets/DejaVu-LICENSE.txt`](assets/DejaVu-LICENSE.txt)
  (Bitstream Vera Fonts Copyright, Arev Fonts Copyright, DejaVu changes in the public domain),
  installed as `licenses/DejaVu-LICENSE.txt`.

**LGPL note:** `WinDivert.dll` and `WinDivert64.sys` are installed as separate,
replaceable files next to `BandwidthGuard.exe`, as the LGPL requires.

**Older Python releases (v1.x):** the Python version used PySide6 (LGPL-3.0), pydivert (LGPL-3.0),
psutil (BSD-3-Clause) and PyInstaller (GPL-2.0 with bootloader exception). Those releases are still
available in the git history and in the v1.x releases; their notices are in the files of those tags.
