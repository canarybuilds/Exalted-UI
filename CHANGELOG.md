# Changelog

All notable changes to **Exalted-UI** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.0.1] - 2026-12-21

### Initial Open-Source Release
- **Native Rust Cross-Platform Overlay:** Ultra-lightweight native Cairo + Pango overlay for Linux (X11) and Windows (Win32) with zero memory reading (~9–30 MB RAM, 0% idle CPU).
- **Live Price Check (`Ctrl + D` / `LB + D-Pad Up`):**
  - Outlier-trimmed fair value estimates and 7-day price trend line graphs.
  - Smart / Strict / Base / Clear presets, custom stat filter autocomplete across 4,053+ official PoE2 stats, and lazy-loaded listings.
  - Interactive Augment & Quality Simulator with searchable Rune / Soul Core slot dropdowns and exact in-game item art caching.
- **Browser-Free Live Market Search (`Ctrl + S` / `LB + D-Pad Down`):**
  - Full item category, rarity, equipment, requirement, buyout, and stat filtering with saved searches and search history.
  - Built-in Item & Seller Inspector with side-by-side Equipped Gear Comparison and 1-click in-game buy whispers.
- **Live PoE2 Item Database & Waystone Checker (`Info` Tab / `Ctrl + W` / `LB + D-Pad Right`):**
  - Lightweight live database search showing exact drop sources (quests, NPCs, bosses, monsters, zones, activities, and drop area levels).
  - Hardcore Waystone danger checker with customizable mod tags and safe-map stash regex builder.
- **Automatic Dungeon Run Tracker (`Runs` Tab / `F7` & `F8` / `LB + D-Pad Left` & `LB + Back`):**
  - Auto-starts on combat dungeon/map entry, auto-pauses in town/hideout or AFK, and auto-resumes when re-entering the same portal.
  - Tracks XP efficiency, level-ups, deaths, linked Waystones, auto-valued price-checked drops, and 1-click currency logging.
  - Dungeon Farming Rankings crowning Best for Farming, Fastest Clear, and Best for XP, plus complete run history.
- **Independent Floating Trade Chat:**
  - Trade-only whisper filter with per-user stacked minimized pills, online/AFK status dots, chat history, stash location, and quick action buttons.
- **Gameplay Helpers & Customization:**
  - Stash Helper presets + `Ctrl + Mouse Wheel` stash tab scrolling, permanent Act 1–4 + Interlude campaign reward checklist, drive-backed Notes, Dark/Light themes, resizable/draggable windows, slide-up chevron hide, and full Linux/Windows controller shortcuts.
- **Security Hardening:**
  - Zero shell command execution on external URLs, strict HTTPS host allowlists, SHA-256 checksum verification for self-updates, Zip-Slip archive protection, and atomic `0600` API key storage.
