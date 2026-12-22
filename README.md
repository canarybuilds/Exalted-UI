<div align="center">

<img src="assets/exalted-icon-256.png" alt="Exalted-UI Logo" width="96" height="96" />

# Exalted-UI

**Native Rust overlay for Path of Exile 2 on Linux (X11) and Windows (Win32)**

[![License: MIT](https://img.shields.io/badge/License-MIT-d4a64a.svg)](LICENSE)
[![Version](https://img.shields.io/badge/Version-0.0.9-2f6feb.svg)](CHANGELOG.md)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20X11%20%7C%20Windows%20Win32-2ea043.svg)](#installation)
[![ToS Compliant](https://img.shields.io/badge/PoE2%20ToS-Zero%20Memory%20Reading-2ea043.svg)](SECURITY.md)

[Website](https://canarybuilds.github.io/Exalted-UI/) · [Releases](https://github.com/canarybuilds/Exalted-UI/releases) · [Report a Bug](https://github.com/canarybuilds/Exalted-UI/issues/new?template=bug_report.md) · [Request a Feature](https://github.com/canarybuilds/Exalted-UI/issues/new?template=feature_request.md)

</div>

---

## Why Exalted-UI?

Most desktop game overlays run a full embedded web browser under the hood, using **100 MB to 600 MB+ of RAM**, taking seconds to launch, and consuming background CPU while you play.

**Exalted-UI** is written from scratch in native Rust with direct Cairo + Pango rendering over X11 and Win32 — no Electron, no Chromium, and no memory reading.

### Performance & Footprint Comparison

| Metric | Exalted-UI (Native Rust) | Typical Browser-Based Overlays |
| :--- | :--- | :--- |
| **RAM usage** | **~9 MB** startup · **~30 MB** active | 100 MB – 600 MB+ |
| **Download size** | **~2.9 MB** (Linux) · **~9 MB** (Windows installer) | 80 MB – 200 MB+ |
| **Executable size** | **~6 MB** native binary | Bundled browser engine + JS runtime |
| **Startup speed** | **Instant (< 0.1 s)** | 2 – 5 seconds |
| **Idle CPU usage** | **0%** (sleeps during combat) | 1% – 5% background runtime |
| **UI repaint speed** | **~2–5 ms** native Cairo/Pango frame | Browser DOM + compositor overhead |
| **Live market search** | Built-in native Trade2 UI (no alt-tab) | External browser or heavy webview |
| **Controller support** | Built-in Linux (`evdev`) & Windows (`XInput`) | Keyboard-only or partial |
| **Memory reading** | **None** (clipboard, `Client.txt` & public APIs only) | None |

---

## Screenshots (Dark & Light Themes)

Exalted-UI includes both **Dark** and **Light** native themes (`T` to toggle anytime inside the menu).

### Price Check, Augment Simulator & 7-Day Trend
Outlier-trimmed median estimates, 7-day price trend line graphs, custom stat filter autocomplete across 4,053+ official PoE2 stats, and a searchable Rune / Soul Core & Q20% simulator.

| Dark Theme | Light Theme |
| :---: | :---: |
| ![Price Check Dark](docs/images/price-check.png) | ![Price Check Light](docs/images/light/price-check.png) |

### Browser-Free Live Market Search & Equipped Gear Comparison
Starts with a clean, search-first home bar and four basic options while tucking all 4,053+ Trade2 stat filters behind **Advanced Filters**. Search live listings directly inside the overlay, compare seller items against your equipped gear, save reusable upgrade queries, and whisper sellers in one click without alt-tabbing.

| Market Home (Dark) | Market Home (Light) |
| :---: | :---: |
| ![Market Home Dark](docs/images/market-home.png) | ![Market Home Light](docs/images/light/market-home.png) |

| Market Results (Dark) | Market Results (Light) |
| :---: | :---: |
| ![Market Search Dark](docs/images/market-search.png) | ![Market Search Light](docs/images/light/market-search.png) |

### PoE2 Search-Engine Info Database & Waystone Checker (`Info` Tab)
Type any single keyword (including shorthand like `ring`, `ms`, `es`, `crit`, or `spirit`) to search across uniques, skills, gems, stats, bosses, quests, and monsters—complete with highlighted matching stats, `✦` match-reason snippets, **Where to Find** drop sources below stats, one-click **Shop Market →**, and instant Waystone danger checking (`Ctrl + W`).

| Dark Theme | Light Theme |
| :---: | :---: |
| ![Info Database Dark](docs/images/info-database.png) | ![Info Database Light](docs/images/light/info-database.png) |

### Automatic Dungeon Run Tracker (`Runs` Tab)
Detects dungeon and map entries automatically from `Client.txt`, pauses in town or hideout, resumes on portal re-entry, tracks XP efficiency, links inspected Waystones, logs price-checked drops and currency, and ranks your best farming zones.

| Live Run Monitor (Dark) | Live Run Monitor (Light) |
| :---: | :---: |
| ![Live Dungeon Run Dark](docs/images/runs-live.png) | ![Live Dungeon Run Light](docs/images/light/runs-live.png) |

| Farming Rankings (Dark) | Farming Rankings (Light) |
| :---: | :---: |
| ![Dungeon Rankings Dark](docs/images/runs-rankings.png) | ![Dungeon Rankings Light](docs/images/light/runs-rankings.png) |

### Independent Trade-Only Floating Chat
Extracts incoming and outgoing trade whispers into independent per-player windows with stash location, formatted chat history, and one-click Invite / Wait / Trade / Thanks / Kick buttons. Sending a reply auto-minimizes the window into a compact corner pill—supporting up to 24 active trades across multi-column stacks with **purple `PARTY`** invite/join alerts, **bright amber-gold** unread badges, and **grayish offline** pills with a direct `×` close button.

| Dark Theme | Light Theme |
| :---: | :---: |
| ![Floating Trade Chat Dark](docs/images/trade-chat.png) | ![Floating Trade Chat Light](docs/images/light/trade-chat.png) |

### Campaign Rewards, Desktop Notes Editor & Settings
Built-in Act 1–4 + Interlude permanent campaign reward checklist alongside a full desktop **My Notes** editor (arrow navigation, `Shift + Arrow` selection, `Ctrl + A/C/X/V/Z/Y`, mouse click & drag, saved directly to your drive), plus clean settings for themes, taskbar/system tray minimizing, pinned HUD widgets, custom shortcuts, and SHA-256 verified updates.

| Campaign Rewards (Dark) | Campaign Rewards (Light) |
| :---: | :---: |
| ![Campaign Rewards Dark](docs/images/campaign-rewards.png) | ![Campaign Rewards Light](docs/images/light/campaign-rewards.png) |

| My Notes Editor (Dark) | My Notes Editor (Light) |
| :---: | :---: |
| ![My Notes Editor Dark](docs/images/notes-editor.png) | ![My Notes Editor Light](docs/images/light/notes-editor.png) |

| Settings (Dark) | Settings (Light) |
| :---: | :---: |
| ![Settings Dark](docs/images/settings.png) | ![Settings Light](docs/images/light/settings.png) |

---

## Key Features

- **Live Price Check (`Ctrl + D` / `LB + D-Pad Up`):** Outlier-trimmed fair value estimates, 7-day trend graphs, Smart/Strict/Base presets, custom stat filter autocomplete, lazy-loaded seller listings, and a searchable Augment & Q20% simulator.
- **Browser-Free Live Market (`Ctrl + S` / `LB + D-Pad Down`):** Clean search bar & basic filters by default with 4,053+ PoE2 Trade2 stat modifiers tucked into one-click Advanced Filters, saved searches, search history, item comparison vs. equipped gear, and one-click in-game whisper.
- **PoE2 Search-Engine Info DB & Waystone Checker (`Ctrl + W` / `LB + D-Pad Right`):** One-keyword full-text search across uniques, skills, gems, stats, bosses, and quests with PoE2 shorthand expansion, highlighted stats, `✦` match snippets, cached official icons, one-click `Shop Market →`, and Hardcore Waystone danger tagging.
- **Automatic Dungeon Run Tracker (`Runs` Tab):** Auto-starts on combat zone entry, auto-pauses in town/hideout or AFK, auto-resumes same portal instances, tracks XP efficiency, deaths, level-ups, linked Waystones, 1-click currency logging, and dungeon farming leaderboards.
- **Trade-Only Floating Chat:** Strictly filters trade whispers only (zero global/public clutter), auto-minimizes on send into up to 24 multi-column stacked pills, with bright amber-gold unread alerts, purple `PARTY` invite/join notifications, grayish offline pills with direct `×` close, and full chat history.
- **Campaign Rewards, Desktop Notes & Stash Scroll:** Complete Act 1–4 + Interlude permanent campaign reward checklist, drive-backed desktop Notes editor (arrows, selection, copy/paste, undo/redo), `Ctrl + Mouse Wheel` stash tab scrolling, and collapsible/hideable pinned HUD bar.
- **Dark & Light Themes + Auto-Updates:** Instant theme switching (`T`), taskbar & system tray minimizing, click-blocking overlay windows, draggable & resizable layout, and built-in automatic updates with SHA-256 checksum verification (toggleable anytime in **Settings → About**).

---

## Keyboard & Controller Shortcuts

Exalted-UI supports both **Keyboard + Mouse** and **Controllers** (Xbox, PlayStation, Steam Deck, and 8BitDo via Linux `evdev` and Windows `XInput`):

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

- **Windows Installer (`Exalted-UI-Setup-x86_64.exe` — Recommended):** Run the installer for Start Menu, Desktop shortcut, optional auto-start, and seamless auto-updates (no admin prompt required). A portable **`Exalted-UI-windows-x86_64.zip`** is also provided if you prefer extract-and-run.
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
