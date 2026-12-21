<div align="center">

<img src="assets/exalted-icon-256.png" alt="Exalted-UI Logo" width="96" height="96" />

# Exalted-UI

**Ultra-lightweight native Rust overlay for Path of Exile 2 on Linux (X11) and Windows (Win32)**

[![License: MIT](https://img.shields.io/badge/License-MIT-d4a64a.svg)](LICENSE)
[![Version](https://img.shields.io/badge/Version-0.0.1-2f6feb.svg)](CHANGELOG.md)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20X11%20%7C%20Windows%20Win32-2ea043.svg)](#installation)
[![ToS Compliant](https://img.shields.io/badge/PoE2%20ToS-Zero%20Memory%20Reading-2ea043.svg)](SECURITY.md)

[Website](https://canarybuilds.github.io/Exalted-UI/) · [CanaryBuilds](https://canarybuilds.com) · [Releases](https://github.com/canarybuilds/Exalted-UI/releases) · [Report a Bug](https://github.com/canarybuilds/Exalted-UI/issues/new?template=bug_report.md) · [Request a Feature](https://github.com/canarybuilds/Exalted-UI/issues/new?template=feature_request.md)

</div>

---

## Why Exalted-UI?

Most desktop game overlays run a full embedded browser engine under the hood, consuming **100 MB to 600 MB+ of RAM** and spiking frame times mid-combat.

**Exalted-UI** is written from scratch in pure native Rust with hardware-friendly Cairo + Pango rendering directly over X11 and Win32:

- **Ultra-small footprint:** **~9 MB RAM at startup** (~30 MB active with live market caches) and a **~6 MB single binary** — **5× to 20× lighter** than typical 100–600 MB browser-based overlays.
- **0% idle CPU:** Completely sleeps when minimized or paused; zero frame drops in Path of Exile 2.
- **100% ToS-compliant:** Strictly **zero memory reading**, **zero DLL injection**, **zero packet sniffing**, and **zero combat automation**. Uses only clipboard item text, `Client.txt`, and official public APIs.
- **Full Keyboard & Controller Support:** Seamless shortcuts on Linux (`evdev`) and Windows (`XInput`) for Xbox, PlayStation, Steam Deck, and 8BitDo gamepads.

---

## Screenshots

### Live Price Check, Augment Simulator & 7-Day Trend
Instantly price-check hovered items with outlier-trimmed median estimates, 7-day price trend line graphs, custom stat filter autocomplete across 4,053+ official PoE2 stats, and a searchable Rune / Soul Core & Q20% simulator.

![Exalted-UI Price Check](docs/images/price-check.png)

### Browser-Free Live Market Search & Item Inspector
Filter, inspect, compare against your equipped gear, and send in-game buy whispers directly inside the overlay — no alt-tabbing to a web browser required.

![Exalted-UI Market Search](docs/images/market-search.png)

### Live PoE2 Item Database (`Info` Tab)
Search any item, quest, boss, or monster to see **exactly where to find it** (specific quests, NPCs, bosses, monsters, zones, and minimum drop area levels), alongside instant Waystone danger checking (`Ctrl + W`).

![Exalted-UI Info Database](docs/images/info-database.png)

### Automatic Dungeon Run Tracker & Farming Rankings (`Runs` Tab)
Automatically detects dungeon and map entries, pauses in town/hideout, resumes on portal re-entry, tracks XP efficiency, links inspected Waystones, auto-values price-checked drops, and crowns your **Best for Farming**, **Fastest Clear**, and **Best for XP** dungeons.

| Live Dungeon Monitor | Dungeon Farming Rankings |
| :---: | :---: |
| ![Live Dungeon Run](docs/images/runs-live.png) | ![Dungeon Rankings](docs/images/runs-rankings.png) |

### Independent Trade-Only Chat Windows & Campaign Rewards
Never miss a trade whisper buried in global chat. Each buyer or seller gets an independent floating trade window with online/AFK indicators, chat history, stash location, and one-click Invite / Trade / Thanks / Kick buttons.

| Floating Trade Chat | Permanent Campaign Rewards & Notes |
| :---: | :---: |
| ![Floating Trade Chat](docs/images/trade-chat.png) | ![Campaign Rewards](docs/images/campaign-rewards.png) |

---

## Key Features

- **Live Price Check (`Ctrl + D` / `LB + D-Pad Up`):** Outlier-trimmed fair value estimates, 7-day trend graphs, Smart/Strict/Base presets, custom stat filter autocomplete, lazy-loaded seller listings, and a searchable Augment & Q20% simulator.
- **Browser-Free Live Market (`Ctrl + S` / `LB + D-Pad Down`):** Full PoE2 Trade2 filtering, saved searches, search history, item comparison vs. equipped gear, and one-click in-game whisper.
- **PoE2 Item Database & Waystone Checker (`Ctrl + W` / `LB + D-Pad Right`):** Live quest/NPC/boss/mob drop source search with cached official icons, plus Hardcore Waystone mod danger tagging and safe-map stash regex generation.
- **Automatic Dungeon Run Tracker (`Runs` Tab):** Auto-starts on combat zone entry, auto-pauses in town/hideout or AFK, auto-resumes same portal instances, tracks XP efficiency, deaths, level-ups, linked Waystones, 1-click currency logging, and dungeon farming leaderboards.
- **Trade-Only Floating Chat:** Strictly filters trade whispers only (zero global/public clutter), independent stacked minimized pills with online/AFK status dots, built-in reply bar, and full chat history.
- **Stash Helper & Campaign Reference:** Quick stash search presets, `Ctrl + Mouse Wheel` stash tab scrolling, complete Act 1–4 + Interlude permanent campaign reward checklist, drive-backed editable Notes, and collapsible/hideable pinned HUD bar.
- **Dark & Light Themes + Resizable Windows:** Instant theme switching (`T`), draggable & resizable windows, and built-in GitHub update checker with SHA-256 checksum verification.

---

## Keyboard & Controller Shortcuts

Exalted-UI works seamlessly with both **Keyboard + Mouse** and **Controllers** (Linux `evdev` and Windows `XInput`):

| Action | Keyboard | Controller |
| :--- | :--- | :--- |
| **Live Price Check** | `Ctrl + D` | `LB + D-Pad Up` *(or `RB + Hold L3`)* |
| **Live Market Search** | `Ctrl + S` | `LB + D-Pad Down` |
| **Item DB / Waystone Info** | `Ctrl + W` | `LB + D-Pad Right` |
| **Open / Hide Main Menu** | `Shift + Space` | `LB + Start (Menu)` |
| **Gear Compare / Evaluate** | `F9` | `Hold L3` *(Left Stick Press)* |
| **Save Equipped Gear** | `F10` | `LB + Hold L3` |
| **Start / Pause Run Timer** | `F7` | `LB + D-Pad Left` |
| **End & Save Dungeon Run** | `F8` | `LB + Select (Back)` |
| **Stash Tab Scroll** | `Ctrl + Mouse Wheel` | — |
| **Toggle Dark / Light Theme** | `T` *(in menu)* | — |
| **Dismiss Hover Card** | `Esc` | `B` / `Circle` |

> Run Path of Exile 2 in **Windowed Fullscreen** or **Windowed** mode so native overlays render cleanly above the game.

---

## Installation

### Download Prebuilt Releases (Recommended)
Grab the latest Linux or Windows package from **[GitHub Releases](https://github.com/canarybuilds/Exalted-UI/releases)**:

- **Windows (`Exalted-UI-windows-x86_64.zip`):** Extract anywhere and run `exalted-ui.exe`.
  - *Note:* Until code signing is active, Windows SmartScreen may show "Windows protected your PC" on unsigned open-source apps — click **More info → Run anyway**.
- **Linux (`exalted-ui-linux-x86_64.tar.gz`):** Extract and run `./exalted-ui`.

### Build from Source

#### Linux (Ubuntu / Debian / Arch / Fedora)
Install Cairo and Pango development libraries, then build with Cargo:

```bash
# Ubuntu / Debian
sudo apt install libcairo2-dev libpango1.0-dev pkg-config

# Build & run
git clone https://github.com/canarybuilds/Exalted-UI.git
cd Exalted-UI
cargo build --release
./target/release/exalted-ui
```

> **Linux controller/hotkey note:** Add your user to the `input` group (`sudo usermod -aG input "$USER"`, then log out/in) so `evdev` can listen for global hotkeys and controller chords without root privileges.

#### Windows (MSYS2 MinGW64)
```powershell
git clone https://github.com/canarybuilds/Exalted-UI.git
cd Exalted-UI
powershell -ExecutionPolicy Bypass -File packaging/windows/build-windows.ps1
```

---

## Privacy & ToS Compliance

- **Zero memory reading, zero injection, zero macros:** Complies strictly with Grinding Gear Games' third-party tool guidelines (one user action = one game action).
- **Zero telemetry:** Exalted-UI never tracks users or collects analytics. Network requests occur only for official PoE2 Trade API queries, public PoE2 economy/wiki lookups, GitHub release checks, or an optional user-configured AI advisor endpoint.
- **Local storage:** Settings, notes, and run history stay locally on your machine (`~/.config/exalted-ui/` on Linux, `%APPDATA%\exalted-ui\` on Windows). Optional API keys are stored with strict owner-only file permissions (`0600` on Unix).

See [SECURITY.md](SECURITY.md) for full security details and vulnerability reporting.

---

## Contributing

Contributions, bug reports, and feature ideas are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md) before opening a pull request.

---

## License

Licensed under the **[MIT License](LICENSE)** — Copyright (c) 2026 [CanaryBuilds](https://canarybuilds.com).

---

*Path of Exile 2 is a registered trademark of Grinding Gear Games. Exalted-UI is an independent, unofficial open-source community project by [CanaryBuilds](https://canarybuilds.com).*
