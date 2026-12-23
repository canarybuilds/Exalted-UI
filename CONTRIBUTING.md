# Contributing to Exalted-UI

Thank you for your interest in contributing to **Exalted-UI**! We welcome bug reports, feature suggestions, documentation improvements, and pull requests.

## Non-Negotiable Project Principles

Before submitting code, please make sure your contribution follows all four core principles:

1. **100% Path of Exile 2 ToS Compliance:**
   - **Never** add process memory reading, DLL injection, packet sniffing, or multi-action gameplay automation/macros.
   - Only use plain-text `Client.txt` log parsing, clipboard item text, on-screen visual inspection, and official public web APIs.
2. **Ultra-Lightweight Native Performance:**
   - Keep RAM usage, binary size, and idle CPU minimal (no browser runtimes, no heavy background polling loops).
   - Reuse HTTP/TLS clients and compile regexes once via `OnceLock`.
3. **Cross-Platform Parity (Linux X11 & Windows Win32):**
   - Platform-specific code should stay cleanly gated behind `#[cfg(target_os = "linux")]` / `#[cfg(target_os = "windows")]` and compile cleanly on both targets.
4. **Privacy & Security Hygiene:**
   - Never commit personal hostnames, usernames, local IP addresses, API keys, or secrets.
   - Validate external URLs, sanitize filesystem cache keys, and never invoke shell interpreters (`cmd /C`, `sh -c`) with untrusted input.
5. **Zero Feature Regressions (Additive-Only Contract):**
   - Never remove, hide, or downgrade existing features, tabs, history views, item artwork layouts, or settings without explicit approval.
   - Read [AGENTS.md](AGENTS.md) for the complete protected feature inventory and ensure `regression_guard_all_features_and_options_preserved` passes on every PR.
6. **Documentation, Website, Tutorial & Dual-Changelog Sync:**
   - Keep **`CHANGELOG.md`** as the only technically detailed changelog for GitHub releases, while keeping both the website changelog (**`docs/changelog.html`**) and the in-app changelog (**`assets/user-changelog.md`**) written in matching plain, easy-to-read language for players.
   - Never use internal workflow jargon (such as "anti-slop") in public changelogs, release notes, or docs — simply say "enhanced" or describe the visual improvement plainly.
   - Whenever any user-facing feature, setting, shortcut, or UI view changes, update **`docs/tutorial.html`**, **`docs/index.html`**, **`README.md`**, and both dark & light screenshots (`docs/images/` and `docs/images/light/`) in the same PR/release, preserving clean mobile responsiveness across all website pages.

---

## Development Setup

### Prerequisites
- Rust stable toolchain (`rustup`)
- **Linux:** `libcairo2-dev`, `libpango1.0-dev`, `pkg-config`
- **Windows:** MSYS2 MinGW64 (`mingw-w64-x86_64-cairo`, `mingw-w64-x86_64-pango`, `mingw-w64-x86_64-pkgconf`) + `x86_64-pc-windows-gnu` Rust target

### Running Checks Locally

Every pull request must pass tests and strict Clippy with zero warnings:

```bash
# Run full unit & headless render test suite
cargo test

# Strict Linux lint check (must pass with 0 warnings)
cargo clippy --all-targets -- -D warnings

# Optional: cross-check Windows target from Linux (requires x86_64-pc-windows-gnu rustup target)
PKG_CONFIG_ALLOW_CROSS=1 cargo clippy --target x86_64-pc-windows-gnu -- -D warnings
```

### Visual UI Previews

Dashboard, overlay, and trade chat tests support headless PNG rendering without a display server:

```bash
EXALTED_UI_DASH_PREVIEW_DIR=/tmp/exalted-previews \
EXALTED_UI_TRADE_PREVIEW_DIR=/tmp/exalted-previews \
EXALTED_UI_PREVIEW_DIR=/tmp/exalted-previews \
cargo test
```

Inspect the generated PNGs in `/tmp/exalted-previews` whenever modifying UI layout or themes.

---

## Submitting a Pull Request

1. Fork the repository and create a focused branch (`git checkout -b feat/my-improvement` or `fix/issue-summary`).
2. Keep changes scoped and clean; add unit tests for new parsers, filters, or state transitions.
3. Run `cargo test` and `cargo clippy --all-targets -- -D warnings`.
4. Open a Pull Request describing **what** changed, **why**, and include before/after screenshots for UI changes.

## Questions & Community

- Website: [https://canarybuilds.com](https://canarybuilds.com)
- Issues & Feature Requests: [GitHub Issues](https://github.com/canarybuilds/Exalted-UI/issues)
