<div align="center">

<img src="assets/exalted-icon-256.png" alt="Exalted-UI Logo" width="96" height="96" />

# Exalted-UI

### Blazing-Fast Native Rust Overlay for Path of Exile 2

**Instant price checks, browser-free live market search, search-engine item & skill lookups, automatic dungeon run tracking, and trade-only floating chat — built from scratch in pure Rust for zero bloat and razor-sharp visuals.**

[![License: MIT](https://img.shields.io/badge/License-MIT-d4a64a.svg)](LICENSE)
[![Version](https://img.shields.io/badge/Version-0.0.16-2f6feb.svg)](CHANGELOG.md)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20X11%20%7C%20Windows%20Win32-2ea043.svg)](#installation)
[![ToS Compliant](https://img.shields.io/badge/PoE2%20ToS-Zero%20Memory%20Reading-2ea043.svg)](SECURITY.md)

[Website](https://canarybuilds.github.io/Exalted-UI/) · [Tutorial](https://canarybuilds.github.io/Exalted-UI/tutorial.html) · [What's New](https://canarybuilds.github.io/Exalted-UI/changelog.html) · [Download Latest Release](https://github.com/canarybuilds/Exalted-UI/releases) · [Report a Bug](https://github.com/canarybuilds/Exalted-UI/issues/new?template=bug_report.md)

</div>

---

## Built for Speed. Zero Bloat. Native Quality.

Most game overlays ship an entire embedded web browser just to draw a popup window — burning **100–600 MB of RAM**, taking seconds to start, and competing with your game for frames.

**Exalted-UI** skips the browser completely. It renders natively in Rust using direct Cairo + Pango graphics over **X11** and **Win32** — launching instantaneously, sleeping at **0% CPU** during combat, and matching Path of Exile 2's clean visual clarity in both **Dark** and **Light** themes.

| | | |
| :--- | :--- | :--- |
| **Memory** | **`9–30 MB`** | vs. `100–600 MB` browser overlays |
| **Binary** | **`~6 MB`** | single native executable |
| **Idle CPU** | **`0%`** | sleeps during gameplay |
| **Memory reading** | **`None`** | clipboard, `Client.txt` & API only |
| **Platforms** | **`Linux & Windows`** | X11 & Win32, MIT license |

### How Native Rust Stacks Up

| Metric | Exalted-UI (Native Rust) | Typical Browser-Based Overlays |
| :--- | :--- | :--- |
| **RAM usage** | **~9 MB** startup · **~30 MB** active | 100 MB – 600 MB+ |
| **Download size** | **~2.9 MB** (Linux) · **~9 MB** (Windows installer) | 80 MB – 200 MB+ |
| **Executable** | **~6 MB** single native binary | Bundled browser engine + JS runtime |
| **Startup time** | **Instant (< 0.1 s)** | 2 – 5 seconds |
| **Idle CPU** | **0%** (zero background drain) | 1% – 5% background runtime |
| **Frame repaint** | **~2–5 ms** native Cairo/Pango | Browser DOM + compositor overhead |
| **Live market** | **Built-in native Trade2 UI** (zero alt-tab) | External browser or heavy webview |
| **Controllers** | **Native Linux (`evdev`) & Windows (`XInput`)** | Keyboard-only or partial |
| **ToS safety** | **Zero memory reading** (clipboard, `Client.txt` & public APIs) | None |

---

## Everything You Need In-Game — Without Alt-Tabbing

### Instant Price Checks, 7-Day Trends, Augment Simulator & Market Handoff (`Ctrl + D`)
Price check any hovered item in milliseconds with outlier-trimmed fair value estimates, 7-day trend line graphs, 4,053+ searchable stat filters, Divine/Exalted/Chaos currency filters, all 5 official PoE2 **Trade Status** modes (*Instant Buyout and In Person*, *Instant Buyout*, *In Person (Online in League)*, *In Person (Online)*, and *Any*), one-click **Hideout** teleport on Instant Buyout sellers, lazy-loaded seller listings, a live Quality 20% + Rune/Soul Core simulator, and one-click **Shop Market →** handoff carrying your active filters and trade status straight into live Market search.

| Dark Theme | Light Theme |
| :---: | :---: |
| ![Price Check Dark](docs/images/price-check.png) | ![Price Check Light](docs/images/light/price-check.png) |

### Browser-Free Live Market Search, Smart Sorting & Equipped Gear Diff (`Ctrl + S`)
Clean search bar and core filters up front (including Path of Exile 2's full 5-mode **Trade Status** menu synced across Search, Advanced Filters, and Results), with 4,053+ Trade2 modifiers tucked behind **Advanced Filters**. Open the one-click **Sort** menu on results to rank by Price, Newest, **Best Value**, DPS/pDPS/eDPS, Armour/Evasion/ES, Item Level, active search stats, or custom weighted multi-stat combinations (such as Strength + Fire Resistance with 1x/2x/3x weights and Quick Combos) with live score readouts on rows and in the inspector — re-ranking compatible views locally with zero extra API calls. Inspect listings with full PoE2 item art beside stats, compare upgrades directly against your equipped gear, save reusable searches (including custom sorts and trade status), teleport straight to Instant Buyout sellers via one-click **Hideout**, or whisper in-person sellers in one click — without opening Chrome.

| Market Home (Dark) | Market Home (Light) |
| :---: | :---: |
| ![Market Home Dark](docs/images/market-home.png) | ![Market Home Light](docs/images/light/market-home.png) |

| Market Results (Dark) | Market Results (Light) |
| :---: | :---: |
| ![Market Search Dark](docs/images/market-search.png) | ![Market Search Light](docs/images/light/market-search.png) |

### Search-Engine PoE2 Info DB & Waystone Checker (`Ctrl + W`)
Type any single keyword (including PoE2 shorthand like `herald`, `incinerate`, `ms`, `es`, `crit`, or `spirit`) to search across uniques, skills, gems, bosses, and quests. View **large official PoE2 artwork**, **granted skills on armours & weapons**, base defences, uncut gem levels, highlighted matching stats, **Where to Find** drop sources, one-click **Shop Market →**, full **Search & Inspect History**, and Hardcore Waystone danger flags.

| Dark Theme | Light Theme |
| :---: | :---: |
| ![Info Database Dark](docs/images/info-database.png) | ![Info Database Light](docs/images/light/info-database.png) |

### Automatic Dungeon Run Tracker & Farming Rankings (`Runs` Tab)
Know which maps actually pay. Automatically starts when you enter a map or combat zone, pauses in town or hideout, resumes on portal re-entry, tracks XP efficiency and linked Waystones, logs drops, and ranks your best farming zones by value/hr, clear speed, and XP/hr.

| Live Run Monitor (Dark) | Live Run Monitor (Light) |
| :---: | :---: |
| ![Live Dungeon Run Dark](docs/images/runs-live.png) | ![Live Dungeon Run Light](docs/images/light/runs-live.png) |

| Farming Rankings (Dark) | Farming Rankings (Light) |
| :---: | :---: |
| ![Dungeon Rankings Dark](docs/images/runs-rankings.png) | ![Dungeon Rankings Light](docs/images/light/runs-rankings.png) |

### Orange Trade-Only Floating Chat — Never Miss a Buyer, Party, or Friend Request
Filters strictly trade whispers and active trade-partner party/friend events into independent warm-orange per-player windows that start open by default (zero global chat noise). Displays visible unread indicators (`1 new` in open headers and bright glowing orange minimized pills), highlighted **Purple** party invite and **Cyan** friend request banners right inside chat, and up to **24 stacked minimized pills** with distinct colors (**Cyan `FRIEND`**, **Purple `PARTY`**, **Bright Orange** unread, **Emerald `HO`** hideout, warm **Orange** online, and **Grayish offline** with one-click `×` close).

| Dark Theme | Light Theme |
| :---: | :---: |
| ![Floating Trade Chat Dark](docs/images/trade-chat.png) | ![Floating Trade Chat Light](docs/images/light/trade-chat.png) |

### Slim Horizontal/Vertical Top Bar, Live Preview, Always-On System Tray & Clean Settings
Customize your floating Top Bar in **Settings → Top Bar & Tray** (drag edges to resize live, switch between Horizontal and true slim bottom-to-top Vertical layouts with a real vertical opacity slider, tick **Preview** to watch changes live on your actual bar on screen, and pick size presets & buttons), access quick tabs and actions anytime from the always-on system tray icon (with optional **Show in taskbar always** tick box, unchecked by default), track permanent Act 1–4 + Interlude campaign rewards, write drive-backed notes in a full desktop **My Notes** editor, browse the in-app **Changelog** and quick **Website** link in **Settings → About**, and stay current with SHA-256 verified silent background updates.

| Top Bar & Tray Customization (Dark) | Top Bar & Tray Customization (Light) |
| :---: | :---: |
| ![Top Bar & Tray Dark](docs/images/topbar-settings.png) | ![Top Bar & Tray Light](docs/images/light/topbar-settings.png) |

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

## Keyboard & Controller Shortcuts

Rebind any keyboard shortcut live in **Settings → General** (zero restart). Native controller chords work out of the box for Xbox, PlayStation, Steam Deck, and 8BitDo via Linux `evdev` and Windows `XInput`:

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

- **Windows Installer (`Exalted-UI-Setup-x86_64.exe` — Recommended):** Cleanly stops any earlier copy, installs Start Menu & Desktop shortcuts, preserves all your settings/notes/history, and enables silent SHA-256 verified updates (no admin prompt required). A portable **`Exalted-UI-windows-x86_64.zip`** is also included.
  - *Note:* Until commercial code signing is active, Windows SmartScreen may warn on unsigned open-source binaries — click **More info → Run anyway**.
- **Linux (`exalted-ui-linux-x86_64.tar.gz`):** Extract and run `./install.sh` (or `./exalted-ui` directly).

### Build from Source

#### Linux (Ubuntu / Debian / Arch / Fedora)
```bash
# Ubuntu / Debian
sudo apt install libcairo2-dev libpango1.0-dev pkg-config

# Build & run
git clone https://github.com/canarybuilds/Exalted-UI.git
cd Exalted-UI
cargo build --release
./target/release/exalted-ui
```

> **Linux controller/hotkey tip:** Add your user to the `input` group (`sudo usermod -aG input "$USER"`, then log out/in) so `evdev` can listen for global hotkeys and controller chords without root.

#### Windows (MSYS2 MinGW64)
```powershell
git clone https://github.com/canarybuilds/Exalted-UI.git
cd Exalted-UI
powershell -ExecutionPolicy Bypass -File packaging/windows/build-windows.ps1
```

---

## Privacy & ToS Compliance

- **Zero memory reading, zero injection, zero macros:** Strictly complies with Grinding Gear Games' third-party tool guidelines (one user action = one game action).
- **Zero telemetry:** No analytics, no tracking, no background phone-home. Network requests occur only for official PoE2 Trade API queries, public PoE2 economy/wiki lookups, GitHub release checks, or an optional user-configured AI advisor endpoint.
- **Local-first storage & optional encrypted PoE2 Hideout sign-in:** Settings, notes, history, and run logs stay on your drive (`~/.config/exalted-ui/` on Linux, `%APPDATA%\exalted-ui\` on Windows). Routine Price Checks and Market Searches run 100% anonymously; if you opt in to **Connect PoE2 Account** in **Settings → General** for one-click Instant Buyout **Hideout** travel, your session is encrypted locally via Windows DPAPI / Linux keyring (`0600`), locked strictly to official `https://www.pathofexile.com/api/trade2/` requests, and wiped anytime with **Disconnect**. Official release binaries also include verifiable GitHub Actions build provenance attestations.

See [SECURITY.md](SECURITY.md) for security details and vulnerability reporting.

---

## Contributing

Contributions, bug reports, and feature ideas are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md), [AGENTS.md](AGENTS.md), and our [Code of Conduct](CODE_OF_CONDUCT.md) before opening a pull request.

---

## License

Licensed under the **[MIT License](LICENSE)** — Copyright (c) 2026 [CanaryBuilds](https://canarybuilds.com).

---

*Path of Exile 2 is a registered trademark of Grinding Gear Games. Exalted-UI is an independent, unofficial open-source community project by [CanaryBuilds](https://canarybuilds.com).*
