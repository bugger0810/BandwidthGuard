<div align="center">

<img src="assets/icon.png" width="110" alt="BandwidthGuard Logo">

# BandwidthGuard

**Bandbreite einzelner Programme unter Windows und Linux begrenzen und überwachen.**

[![CI](https://github.com/bugger0810/BandwidthGuard/actions/workflows/ci.yml/badge.svg)](https://github.com/bugger0810/BandwidthGuard/actions/workflows/ci.yml)
[![Lizenz: MIT](https://img.shields.io/badge/lizenz-MIT-blue.svg)](LICENSE)
![Plattform: Windows 10/11, Linux](https://img.shields.io/badge/plattform-Windows%2010%2F11%20%7C%20Linux-0078d4)
![Rust](https://img.shields.io/badge/Rust-1.75%2B-orange?logo=rust)

[English](README.md) · Deutsch

</div>

> 🤖 **Vibe-coded.** Dieses Projekt wurde per KI-gestütztem „Vibe Coding“ erstellt. Der Code ist
> kommentiert und offen einsehbar – Feedback und Pull Requests sind willkommen.

BandwidthGuard ist eine native **Rust**-Anwendung (egui/OpenGL). Seit v2.0 ist die Rust-Fassung die
Hauptversion dieses Repositories; die alte Python-Fassung bleibt in der Git-Geschichte und in den
v1.x-Releases verfügbar.

## Wozu?

Windows kann pro Programm von Haus aus nur den *Upload* drosseln. BandwidthGuard schließt diese Lücke:
Programm auswählen, Limit setzen (z. B. **13 Mbit/s** bei einer 16-Mbit/s-Leitung) – der Rest deiner
Leitung bleibt für alles andere frei.

## Funktionen

- 🎯 **Download-Limit pro Programm** (Mbit/s oder MB/s)
- 🧩 **Mehrere Programme gleichzeitig, jedes mit eigenem, unabhängigem Limit** (z. B. Programm X mit 10 Mbit/s, Programm Y mit 11 Mbit/s)
- 📊 **Live-Traffic-Anzeige** mit Download/Upload, Gesamtmenge und 60-Sekunden-Diagramm
- 👀 **„Nur messen“-Modus**, um zu sehen, was ein Programm wirklich zieht
- 🔎 Programmliste mit **Suche und Verbindungsanzahl**
- 🌗 Modernes Design mit **Dunkel / Hell / System** und dunkler Titelleiste
- 🪟 **Infobereich (Tray)** unter Windows, optionaler **Autostart** unter Windows und Linux
- 🌍 **10 Sprachen** (Setup und Programm starten in deiner Windows-Sprache)
- 💾 Einstellungen werden gespeichert
- 📦 Eine kleine `.exe` plus die zwei WinDivert-Dateien – kein Python, keine Laufzeit nötig

## Installation

1. `BandwidthGuard-Setup-<Version>.exe` von der [Releases](../../releases)-Seite herunterladen.
2. Starten, Sprache wählen, dem Assistenten folgen.

> **SmartScreen-Warnung?** Das Setup ist nicht code-signiert (Zertifikate kosten Geld). Klicke bei
> „Der Computer wurde durch Windows geschützt“ auf **Weitere Informationen → Trotzdem ausführen**.

BandwidthGuard braucht **Administratorrechte**, da es einen Paketfilter-Treiber nutzt.

### Linux

Linux wird ab dem Quellcode unterstützt. Nötig sind Rust 1.75 oder neuer, die üblichen
egui/eframe-Baubibliotheken, `nft` (nftables) und `libnetfilter_queue`:

```sh
# Debian/Ubuntu
sudo apt install build-essential pkg-config libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libxkbcommon-dev libgtk-3-dev nft libnetfilter-queue1
cargo build --release
sudo ./target/release/BandwidthGuard
```

Starte es als root oder gib der Datei einmalig die nötige Fähigkeit, damit ein normaler Benutzer
es starten kann:

```sh
sudo setcap cap_net_admin+eip target/release/BandwidthGuard
./target/release/BandwidthGuard
```

`setcap` muss nach jedem Neubauen oder Verschieben der Datei erneut gesetzt werden. Startest du
das Programm stattdessen als root, liegen die Einstellungen in `/root/.config/bandwidthguard/`.

Hinweise für Linux:

- Es gibt kein Tray-Symbol. Beim Schließen des Fensters beendet sich das Programm (die
  Tray-Einstellung hat keine Wirkung). Die Tray-Meldung gibt es nur unter Windows.
- Installiere `zenity` oder `kdialog`, wenn du die Dialoge sehen willst, die beim Start auftreten
  können (z. B. fehlende Rechte oder ein zweiter Programmlauf).
- Autostart schreibt `~/.config/autostart/bandwidthguard.desktop`. Einstellungen liegen in
  `~/.config/bandwidthguard/settings.json`.

## Benutzung

1. BandwidthGuard starten und ein Programm in der Liste auswählen.
2. Limit eingeben (z. B. `13`) und Einheit wählen.
3. **Start** klicken. Das Programm erscheint unter **Aktive Begrenzungen** mit eigener Live-Anzeige und eigenem Diagramm.
4. Beliebig viele weitere Programme hinzufügen – jedes Limit arbeitet unabhängig.
5. Mit **Stopp** auf der Karte eines Programms ist dessen Limit sofort beendet. Wählst du ein begrenztes Programm erneut aus, kannst du sein Limit ändern (**Limit ändern**).

Unter Windows läuft das Programm beim Schließen des Fensters im Infobereich weiter (in den
Einstellungen änderbar). Unter Linux beendet sich das Programm beim Schließen.

## So funktioniert's

BandwidthGuard nutzt [WinDivert](https://reqrypt.org/windivert.html) 2.2, um Netzwerkpakete abzufangen.
Die Ports der Programme werden alle 250 ms direkt aus den Windows-TCP/UDP-Tabellen gelesen
(`GetExtendedTcpTable` / `GetExtendedUdpTable`), getrennt nach TCP und UDP. Eingehende Pakete eines
begrenzten Programms werden mit der eingestellten Rate freigegeben; überschüssige Pakete werden
verworfen, wodurch TCP den Sender von selbst bremst. Details stehen in [`src/engine.rs`](src/engine.rs)
und [`src/windivert.rs`](src/windivert.rs).

Unter Linux nutzt dieselbe Engine **NFQUEUE** (Netfilter) statt WinDivert. Zwei `nftables`-Regeln
schicken TCP/UDP-Pakete mit dem `bypass`-Flag an Warteschlange 4242, damit der Verkehr nie blockiert
wird, solange das Programm nicht läuft. Die Portzuordnung kommt aus `/proc/net/*` und
`/proc/<pid>/fd`. Siehe [`src/nfqueue.rs`](src/nfqueue.rs).

## Bekannte Einschränkungen

- Die Genauigkeit liegt bei wenigen Prozent Abweichung (inkl. Paket-Header).
- Neue Verbindungen eines Programms werden nach etwa 250–500 ms erkannt.
- IPv4- und IPv6-Pakete, die nicht gelesen werden können (Fragmente, IPv6-Erweiterungs-Header, andere Protokolle), werden unverändert und ohne Begrenzung durchgelassen.
- Die Zuordnung gilt pro Programmname, nicht pro Dateipfad. Zwei Programme mit gleichem Dateinamen teilen sich ein Limit.
- Loopback-Verkehr (localhost) wird nicht begrenzt.
- **Nicht zusammen mit Spielen mit Anti-Cheat verwenden.**
- Manche Virenscanner melden WinDivert-Tools fälschlich – ggf. Ausnahme hinzufügen.
- Windows 10/11 (64 Bit) und Linux. Unter Linux kein Tray-Symbol.

## Selbst bauen

Nötig sind Windows 10/11 x64, Rust 1.75 oder neuer mit MSVC-Toolchain (<https://rustup.rs>) und
[Inno Setup 6.3+](https://jrsoftware.org/isdl.php) (nur für das Setup).

```bat
git clone https://github.com/bugger0810/BandwidthGuard.git
cd BandwidthGuard
build.bat
```

`build.bat` baut die Release-EXE, kopiert `WinDivert.dll` und `WinDivert64.sys` dazu, führt die Tests
aus und erstellt – falls Inno Setup installiert ist – `installer\Output\BandwidthGuard-Setup-<Version>.exe`.

Manuell:

```bat
cargo build --release
copy assets\windivert\WinDivert.dll target\release\
copy assets\windivert\WinDivert64.sys target\release\
cargo test --features no-resource
```

`--features no-resource` lässt das eingebettete Manifest weg (das Adminrechte verlangt), damit die
Tests aus einer normalen Shell laufen. Zum Starten aus dem Quellcode: `cargo run --release`.

Unter Linux: `cargo test --features no-resource` führt alle Tests aus, inklusive der `/proc`-Tests.
`cargo build --release` erzeugt `target/release/BandwidthGuard`. Das Programm braucht `nft`,
`libnetfilter-queue1` und root oder `CAP_NET_ADMIN`, um ein Limit zu starten.

### Automatische Releases

Sobald du einen Tag wie `v2.0.0` pushst, testet und baut der
[Release-Workflow](.github/workflows/release.yml) Programm und Setup auf GitHub und hängt
`BandwidthGuard-Setup-<Version>.exe` an ein Release. Siehe [CONTRIBUTING.md](CONTRIBUTING.md).

## Einstellungen & Deinstallation

Einstellungen: `%APPDATA%\BandwidthGuard\settings.json` (Windows) oder
`~/.config/bandwidthguard/settings.json` (Linux). Die Deinstallation entfernt Programm und
Autostart-Eintrag; den Einstellungsordner kannst du bei Bedarf manuell löschen.

## Übersetzungen

Die Übersetzungen wurden mit KI-Hilfe erstellt und nicht von Muttersprachlern geprüft. Korrekturen sind
willkommen – jede Sprache ist eine einzelne JSON-Datei in [`locales`](locales).
Siehe [CONTRIBUTING.md](CONTRIBUTING.md#translations).

## Lizenz

[MIT](LICENSE) © 2026 bugger0810 · Drittkomponenten: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)
