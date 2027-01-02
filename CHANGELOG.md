# Changelog

All notable changes to **Exalted-UI** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.0.23] - 2027-01-02

### Added
- **Unidentified Unique Resolver, True-Base Evaluation, Smart Pseudo Rollups & Popup Upgrades (`src/parser.rs`, `src/trade.rs`, `src/map_check.rs`, `src/dashboard.rs`):**
  - Added instant `<8 µs` Unidentified Unique base multi-candidate pricing (`UnidUniqueResolution`), chase-drop alert badges, and 1-click `Price Unid` Trade2 market search in both the minimal beside-item popup (`396×244`) and full Price Check bench.
  - Separated socketed `(rune)` and `(enchant)` stats from natural `base_stats` (`BaseEvalMode::{TrueBase, IncludeAugments, IncludeCorruptImplicit}`), added auto-combined Total Resistance, Total Attributes, and opt-in Effective Life rollups, auto-enabled high-value Vaal corruption implicits, and added 10+ language clipboard header aliases.
  - Surfaced price confidence (`HIGH/MED/LOW · ±X%`), 7-day trend sparklines, 6-bar price micro-histograms, 1-click `Travel` / `PM` buttons directly inside the beside-item popup, and instant build-aware Waystone/Precursor Tablet/Relic safety & Juice Score (`0..=100`) banners on `Ctrl+D`.
- **Native Craft Advisor, Slot-Aware Greater Runes/Soul Cores & Multi-Build Req/Spirit Solver (`src/craft_advisor.rs`, `src/item_editor.rs`, `src/build_profile.rs`, `src/dashboard.rs`):**
  - Added `Ctrl+Alt+C` Prefix/Suffix/Tier/Mod-Tag parsing + 120+ canonical PoE2 affix family tables, Prefix/Suffix occupancy pills (`2/3 Prefixes · 3/3 Suffixes`), `ilvl` tier-ceiling notes, `Omen of Whittling` lowest-`req_ilvl` trap warnings, and an inline `Craft & Compare` drawer with closed-form hit `%` and live Exalt/Divine expected costs for Omens, Greater/Perfect Exalts, Greater Essences, Fracturing Orbs, and Vaal corruptions.
  - Expanded socketable simulation to 35 PoE2 1.0 Greater Runes and slot-aware Vaal Soul Cores with expensive socket-overwrite warnings.
  - Added persistent `SavedBuildLibrary` (up to 16 named PoB2 builds + `<ItemSet>` progression loadouts), dual `Ring 1 | Ring 2` live vs-Equipped stat deltas in Price Check & Listing Inspector, a Str/Dex/Int & Spirit requirement break solver, and overcap-safe resist/attribute floor constraints in `"Shop Slot Upgrade"`.
- **Alva Ratio Optimizer, Flip Scanner, Net Worth 80/20 Portfolio & Enhanced Trade Whisper Manager (`src/trade.rs`, `src/trade_alerts.rs`, `src/wealth.rs`, `src/widgets.rs`, `src/dashboard.rs`):**
  - Upgraded `Market → Catalog` into a 4-mode workbench (`Catalog | Alva Ratio | Flips | Net Worth`): continued-fraction whole-number Alva ratio optimizer with Gold fees, 2/3-leg live arbitrage flip scanner, paginated 100-item rate-safe Merchant Tab valuation, zero-API rapid `Ctrl+C` stack scanning, 9-category wealth breakdown with Perth AWST daily delta & sparkline, dust slider, and Pareto 80/20 bulk liquidation checklist with `Stash` paste & `Sold`/`Undo`.
  - Upgraded Trade Whisper cards with editable quick-reply macros in `Settings → Customisations` (including buyer `/leave` & `Sold` auto-dismiss), ToS-safe 1-click-per-action progressive `Thanks → Kick/Leave` morph, fractional Divine→Exalt 20-stack splits, whisper price-tamper alerts, and persistent `trade_history.json` ledger in `Market → History`.
- **Interactive Campaign Buffs Navigator & MapWatch Session Efficiency (`src/campaign.rs`, `src/client_log.rs`, `src/runs.rs`, `src/dashboard.rs`):**
  - Exposed `Notebook → Campaign Buffs` with interactive per-character completion checkboxes and irreversible quest choices across all 27 permanent buffs, live `Client.txt` zone compass hints, unconsumed Skull/Book reminders, and upcoming Act Boss elemental damage + resist deficit warnings with 1-click stash rune search.
  - Fixed high-level solo death attribution, added AFK-paused MapWatch `Efficiency %` (`Active Map / (Map + Town + Hideout)`), multi-signal + manual `Boss ✓` kill tracking, `New Session` with Undo, borderless `Rankings`/`History` styling, and CSV / Markdown session export.
- **Loot Explosion Simulator, Custom Multi-Condition Rules, 5-Mode `poe2.re` Regex Builder, 7 Pinnacle Cheat Cards & 51 Live-Priced Anoints (`src/loot_filter.rs`, `src/wiki_data.rs`, `src/wiki_db.rs`, `src/dashboard.rs`):**
  - Added 20–24 item Campaign/T15 Breach/Pinnacle Loot Explosion simulations with clutter-reduction KPI and a docked Rule Inspector bar on ground-drop click in `Filters → Preview`, 24h/7d price-mover sorting & mini sparklines in `Filters → Pricing`, and structured multi-condition `CustomFilterRule` composer in `Filters → Customize`.
  - Added permanent `Database → Regex` (`Waystones | Vendor/Gear | Tablets | Relics | Expedition`) with balanced `<= 248`-char multi-chunk splitting, 1-click `Paste to PoE2`, and preset sync to Dungeons.
  - Consolidated all 7 Pinnacle Boss Cheat Cards (with live summed entry-key costs, threat pills, counterplay cues, and verified chase drops) into a quick-access strip on `Database → Search`, expanded Amulet Anoints from 21 to 51 live-priced tiered notables, and added clickable BiS Support/Spirit Gem pairings and Unique meta-demand callouts.

## [0.0.22] - 2027-01-02

### Added
- **Live Economy Pricing in Loot Filters (Default-On + Dedicated `Filters → Pricing` Tab — `src/loot_filter.rs`, `src/dashboard.rs`):**
  - Enabled live economy pricing (`live_economy_auto_tier`) by default across all 5 filter templates with automatic backwards-compatible config migration (`#[serde(default)]`).
  - Added configurable pricing thresholds (`PriceJackpotThreshold`, `PriceHighlightThreshold`, `PriceHideFloor`, `PriceUniqueThreshold`) plus independent currency/league-item and unique/chancing toggles, safe low-value price floor hiding (never hiding quest items, pinnacle keys, jackpot currency, unknown-price drops, or pinned overrides), and per-row diff/Undo support.
  - Added a dedicated **Pricing** sub-tab inside **Filters** showing the live league Divine rate, priced tier counts, 1-click **Refresh prices**, all pricing toggles and threshold pills, and a scrollable live priced items breakdown (**Jackpot**, **Highlight**, **Uniques**, **Hidden**) with formatted prices and 1-click **Hide** / **Show** pinning — plus smart live inline price display in **Filter Preview**.
- **Automatic PoE2 Account Filter Sync & 1-Click PoE2 Site Helper (`src/poe_auth.rs`, `src/loot_filter.rs`, `src/dashboard.rs`):**
  - Added automatic PoE2 account filter syncing (adopt-or-create and update-in-place via the official GGG Item Filter API when authenticated with OAuth, with anti-401-spam guards) triggered on connect, filter install, strictness cycle, and economy refresh, alongside a 1-click **PoE2 Site** button that copies the compiled filter and opens the official Path of Exile 2 Item Filters page.

### Fixed
- **PoE2 Loot Filter BaseType Validation & Compact Line Chunking (`src/poe2_filter_basetypes.rs`, `src/loot_filter.rs`):**
  - Added a verified PoE2 1.0 BaseType allowlist so every emitted `BaseType ==` rule uses only real Path of Exile 2 item bases, and chunked live-economy, unique, and chancing `BaseType ==` rules into `<= 24` items per block so PoE2 parses and loads installed filters cleanly without syntax errors.
- **Linux X11 / Proton Clickability & Virtual Input Classification (`src/dashboard.rs`, `src/input.rs`, `src/capture.rs`, `src/main.rs`):**
  - Fixed Exalted-UI windows and minimal beside-item Price Check popups failing to receive mouse clicks when running over Path of Exile 2 on Linux X11 / Steam Proton / Moonlight remote streaming.
  - Fixed virtual keyboards (Sunshine/uinput) being misclassified as controllers in Linux evdev detection and surfaced controller Price Check shortcuts clearly in **Settings**.

## [0.0.21] - 2026-12-31

### Changed
- **Clean Hide-to-Taskbar & Pin-on-Top Header Controls (`src/dashboard.rs`, `src/widgets.rs`, `dev/ui-workbench/`):**
  - Replaced the top-right minimize, restore/maximize, and close buttons with a clean **Hide** button (always minimizes Exalted-UI to the taskbar) and a **Pin** on-top toggle button right beside it (`WidgetsConfig::pin_on_top`, default `false`).
- **Smart PoE2-Only Z-Order & Hotkey Pop-Up (`src/win32_overlay.rs`, `src/dashboard.rs`, `src/main.rs`):**
  - Exalted-UI is no longer forced always-on-top over every desktop application: when **Pin** is off (default), it stays above Path of Exile 2 during gameplay, automatically drops behind other apps (browser, Discord, etc.) when you switch away, hides the floating bar outside Path of Exile 2, and pops straight back to the front whenever a shortcut keystroke or taskbar click fires. Activating **Pin** keeps Exalted-UI pinned on top of all windows until unpinned.

## [0.0.20] - 2026-12-31

### Added
- **Smart Price Check, Roll-Perfection Badges, Potential DPS, Alva Dual-Quote & Seller Mute (`src/parser.rs`, `src/item_editor.rs`, `src/trade.rs`, `src/dashboard.rs`):**
  - Added right-aligned **Roll-Perfection & Best-Tier badges** (`P1 · 94%`, `S1 · 100%`) across Price Check `Show More` stat rows and the Listing Inspector (accent-tinted only on top-tier or `>= 90%` rolls).
  - Added **Base → Max Crafted Potential (`Q20 + Runes`)** readout with 1-click **`Match Potential`** Trade2 re-search toggle, **mouse-wheel hover stepping (`±1`, `Shift ±5`) + horizontal drag-scrub** with **450ms debounce** on stat minimum controls, and smart Waystone/Tablet auto-presets.
  - Added **Alva Currency Exchange** stack multiplier pills (`1× | 10× | 20× | Stack`) with total payout, **Est. Gold Fee**, and **Liquidity** badge on stackable items, quiet **`Filter: Pin / Hide`** base micro-actions, 1-click **`Mute Seller`** filtering, and `"Nx lowball listings from 1 acct"` cluster warnings.
- **Market Saved Folders, Share/Import, Live Search Watches (Max 3) & Offline PoB2 Importer (`src/build_profile.rs`, `src/widgets.rs`, `src/trade.rs`, `src/dashboard.rs`, `src/trade_alerts.rs`):**
  - Added **Saved Search Folders**, clipboard **`Share / Import Folder`** (`exui1:` codes), and rate-safe background **Live Search Watches** (strictly capped at `3` simultaneously active, ~75s poll cadence) delivering floating `[WATCH]` hit pills with 1-click `Hideout` teleport and `Whisper`.
  - Added a pure-Rust offline **PoB2 Code Importer** (`Import PoB2 Code` — URL-safe/standard Base64 + RFC 1950 zlib/DEFLATE or XML) that saves equipped gear, flags uncapped resistance deficits, and populates 1-click **`Shop Slot Upgrade`** weighted market searches.
- **Next-Gen Loot Filters (`src/loot_filter.rs`, `src/poe_auth.rs`, `src/dashboard.rs`):**
  - Added faithful PoE2 `.filter` **AST drop evaluation** (`rule_summary` works even on imported `.filter` files), **Chancing Bases** (`Off | Top Chase | All Profitable`) with live unique target previews (`Stellar Amulet → Astramentis`), all **7 Defense Focuses** (`All | Armour | Evasion | ES | AR+EV | AR+ES | EV+ES`), 1-click **`Sync from Build`**, and opt-in **`Cloud Sync`** when connected to PoE2.
  - Added `Customize` live rule search (`>= 3:1` border), **`"N modified"`** diff filter chip with per-row **`Undo`**, **`Auto-update installed filter when league prices shift`**, split league mechanic rows (**Ritual Omens**, **Delirium Emotions**, **Breach Splinters & Catalysts**, **Expedition Logbooks & Artifacts**), `Tier 4–5` rares, **`SalvageMode`** (`Off | 2S/18%+ | 1S/10%+ | Frame Only`), **`Auto Waystone zone floor`**, rarity-scoped Pins (`Any | Chance | Unique/Rare`), **Voice Callouts** WAV sound pack with **`▶ Test`** audition, and optional **`Cycle Filter Strictness`** global hotkey (`Settings -> General`).
- **Dungeons Net-of-Cost Liquid Div/Hr, Stash Cell Highlight Beacon & Controller Popup Nav (`src/runs.rs`, `src/overlay.rs`, `src/trade_alerts.rs`, `src/input.rs`, `src/main.rs`):**
  - Added **Net-of-Cost `Liquid Div/Hr`** (`Run Cost` stepper/chips + `Liquid Only` toggle), 1-click **`My Tabs Value`** listed merchant tab valuation, and 1-click **Saved Stash Regex** paste chips in Dungeons.
  - Added click-through **PoE2 Stash Cell Highlight** (`12×12` & `24×24 Quad` toggle) on Selling trade cards (auto-triggering on buyer arrival), plus `popup_active`-gated controller `A/X/B/D-Pad` navigation for the minimal beside-item Price Check popup.

## [0.0.19] - 2026-12-30

### Added
- **Built-In Native Path of Exile 2 Loot Filter System (`Filters` Tab — `src/loot_filter.rs`, `src/dashboard.rs`, `src/widgets.rs`, `dev/ui-workbench/`):**
  - Added a new top-level **Filters** sidebar tab with a persistent **One-Click Install / Update to PoE2** action bar and 4 clean horizontal option tabs (**Templates**, **Customize**, **Style & Sound**, **Preview**).
  - **5 Predesigned PoE2 1.0 Templates + Optional Build Focus:** *Campaign & Leveling* (Soft), *Early Waystones* (Semi-Strict), *Endgame Mapper* (Strict), *Uber Juice & Speed* (Uber Strict), and *Self-Found & Crafter* (SSF), plus optional 1-click Defense (`Armour`, `Evasion`, `ES`, `Hybrid`) and Weapon (`Bows`, `Wands & Staves`, `Quarterstaves`, `Maces`, `Crossbows`, `Swords & Daggers`, `Sceptres & Spears`) focus, profile duplication, and existing `.filter` file import (wrapping user Pinned Overrides cleanly on top).
  - **Plain-English Rule Customization & Live Economy Auto-Tiering:** Streamlined single-column controls for Gold cutoffs, Currency tiers, automatic live league economy promotion (using Exalted-UI's cached exchange rates), Runes & Vaal Soul Cores, Omens/Emotions/Catalysts/Essences, Waystone tier cutoff (`1..=15`), Tablets & Trials, PoE2 `UnidentifiedItemTier` tiered rares, Salvage Bench socket/quality toggles, Uncut Gem levels, Uniques, and searchable Pinned Item Overrides.
  - **6 Visual Themes, Built-In PoE2 Drop Sounds & Live Ground Preview:** *Aperture*, *Classic Wraeclast*, *Stealth Dark*, *Cobalt*, *Vaal Crimson*, and *Zen Minimal* with live mini drop-plate swatches, Label Size, Light Beams, Minimap Icons, and zero-bloat built-in PoE2 `PlayAlertSound 1..=16` presets — plus a live dark Wraeclast ground simulator with *Hold Alt (show hidden)* toggle and *Test Copied Item* clipboard evaluation with 1-click pin buttons.
  - **Strict PoE2 Syntax Validator & Atomic Cross-Platform Installer:** Compiles in `<2 ms`, validates all 47 live PoE2 1.0 classes, 27 conditions, color/font bounds, and bans legacy PoE1 keywords before writing atomically with `.bak` backup into auto-detected Windows (`Documents` + OneDrive) or Linux / Steam Proton (`compatdata/2694490`) filter folders.

### Fixed
- **Windows Release CI Migration (`.github/workflows/build.yml`):** Migrated Windows MSYS2 build pipeline from retired `MINGW64` Pango packages to modern `UCRT64` (`mingw-w64-ucrt-x86_64-*` and `/ucrt64/bin` DLL collection).

## [0.0.18] - 2026-12-27

### Added
- **In-App Clickable Wiki Hyperlinks & Navigation History Across Database and Market (`src/wiki_links.rs`, `src/dashboard.rs`, `src/theme.rs`):**
  - Added a sub-millisecond word-boundary, longest-match entity linker (`link_wiki_text_cached` / `link_wiki_lines_cached` / `resolve_wiki_link`, ~15–27 µs uncached, `O(1)` cached) with first-occurrence-per-block restraint and anti-self-linking across both Database descriptions/stats/drops/anoints and Market/Price Check item headers and modifier lines.
  - Added `WikiNavHistory` breadcrumbs (`← Back`, `→`, clickable trail, and one-click `← Back to Market` / `← Back to Price Check` origin restoration) so clicking any game term inside a trade listing or database entry works like an instant in-app wiki without opening a web browser.
- **Expanded 298-Entry Offline PoE2 1.0 Knowledge Base, Waystone Archetype Safety & Stash Regex Builder (`src/wiki_data.rs`, `src/wiki_db.rs`, `src/dashboard.rs`):**
  - Expanded the built-in offline index to 298 PoE2 1.0 entries across 10 categories (`Uniques`, `Gems`, `Mechanics`, `Socketables`, `Crafting`, `Passives` [Keystones & Ascendancies], `Quests`, `Rewards`, `Bosses`, `Bases`) plus 21 ordered 3-Emotion Amulet Anoint recipes, instant acronym & reverse-stat search (~0.26 ms), Build-Archetype Waystone lethal combo checker (`HC`, `CI`, `Life`, `Armour`, `EV / Crit`, `MoM`), and 10-preset `<=248`-char PoE2 Stash & Vendor Regex generator.
- **Next-Gen Trade2 Filtering, Shorthand Search, 0-HTTP Multi-Sort, Price-Fixer Guard & 4-Tier Rate-Limit Pacer (`src/trade.rs`, `src/dashboard.rs`, `src/widgets.rs`):**
  - Added inline shorthand Market query parsing (`belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65`), `AND` / `NOT` / `COUNT` / `WEIGHT` stat groups (with anonymous-safe `count` lowering + local weighted-sum filtering), 1-click Smart Weight Presets (`Eff. Life`, `Ele Res`, `All Res`, `MS+Res`, `Caster`), progressive Offense/Defense/Equippability filters (`pDPS`/`eDPS`/`DPS`/`APS`/`Crit`, `AR`/`EV`/`ES`/`Block`/`Spirit`, `Max Lv/Str/Dex/Int`, `Open P/S`, `Listed Age`, `Collapse Sellers`), `P1`/`S1` mod tier badges, and `<0.1ms` zero-HTTP local re-sorting (`Best Value Score/ex`, `Score`, Exalt-normalized `Price`, `DPS`, `Defense`, `Newest`).
  - Added Instant-Buyout + log-IQR price-fixer outlier detection (`Low outlier` badge & deprioritization), dynamic 4-tier `X-Rate-Limit-Ip`/`Account` pacing, bounded TTL LRU search/fetch caches + in-flight deduplication, strict `https://` allowlists, bounded HTTP response readers, and credential scrubbing.

### Fixed
- **Market & Price Check Missing/Zero Results (`src/parser.rs`, `src/trade.rs`, `src/dashboard.rs`):**
  - Fixed `StatId::LifeRegen` falling back to `"Regenerate # Rage per second"` (`explicit.stat_2853314994`) instead of PoE2 `# Life Regeneration per second` (`explicit.stat_3325883026`), separated `% of Maximum Life per second` from flat Life Regeneration, and stopped `+Spell/+Projectile/... Skills` from collapsing into `AllSkillLevels`.
  - Fixed `find_stat_template_direct` resolving Global Armour/Evasion/ES/Block/Weapon stat IDs before `(Local)` IDs (which produced 0 matches on rare armour/weapons), preserved `{ Implicit Modifier }` blocks, fixed SkillGem `quality` & `ilvl` filter placement (`type_filters`), protected real PoE2 names (`Waystone (Tier 15)`, `Ring Mail`, `Body Rune`, `Shield Charge`) from shorthand mangling, banned caching 0-match/0-listing responses, stopped swallowing batch-fetch errors, synced obsolete saved leagues against live GGG leagues, and added 1-click zero-match recovery actions (`Broaden search`, `Try Base`, `Loosen filters`, `Retry`).
- **Database Search Missing Results & Live Wiki Stalls (`src/wiki_db.rs`, `src/dashboard.rs`):**
  - Fixed `cargo_query_with` silently treating MediaWiki HTTP-200 JSON errors as empty results and caching 0-match/failed searches for 10 minutes; added a 4-stage live fallback chain (Cargo → rare/prefixed base extraction → MediaWiki search + redirects/missing-apostrophe matching → official PoE2 Trade2 `ItemCatalog`), Cloudflare/429 circuit breaker, normal base item coverage (`Ornate Plate`, `Linen Belt`, `Dualstring Bow`), 1–2 char prefix typing indexing, dedicated `exalted-ui-wiki` background worker with request coalescing, non-destructive offline+live result merging, stale-sequence guard, and scroll resets.

## [0.0.17] - 2026-12-25

### Fixed
- **Path of Exile 2 Account Sign-In Across Steam, Epic, PlayStation, Xbox & GGG Email (`src/poe_auth.rs`, `src/dashboard.rs`):**
  - Fixed `parse_my_account_response` & `verify_raw_cookie_live` to recognize `HTTP 302` redirects from `/my-account` straight to `/account/view-profile/<AccountSlug>` (and follow at most 1 strictly same-origin `www.pathofexile.com` hop) as confirmed `SignedIn` instead of looping on an unexpected redirect error.
  - Replaced `--app=` browser mode with an isolated `--new-window` + `--disable-popup-blocking` + `--remote-allow-origins=*` profile so external OAuth providers (Steam, Epic Games, PlayStation, Xbox) never get hijacked into the user's regular browser profile or blocked.
  - Upgraded the loopback CDP client to read exact `Content-Length` framing (eliminating keep-alive timeouts and proxy interference), reassemble fragmented RFC 6455 WebSocket frames + reply to Pings, query browser-level `Storage.getCookies` across all domains/tabs/OAuth popups, verify signed-in status inside the browser when Cloudflare challenges Rust's HTTP stack, and cleanly shut down every browser window via CDP `Browser.close` immediately upon login.

### Improved
- **Price Check Rarity Title Block, Prominent Top Filters & Editable Stat Minimums (`src/dashboard.rs`, `dev/ui-workbench/`):**
  - Styled the entire Price Check title masthead with a full-width rarity-tinted block (Rare gold, Magic blue, Unique copper, Gem teal, Currency champagne) and bordered rarity pill so item rarity is unmistakable at a glance in both Dark and Light themes.
  - Moved item constraint filters (`iLvl`, `DPS`/`Sockets`, `Corrupted`, `Currency`, `Q20%`, `+ Add Slots`) directly into the top masthead strip right above the estimate card.
  - Made every Price Check stat filter minimum box (`≥75`, `≥30`, etc.) directly click-to-type editable alongside `−` / `+` steppers (supporting digits, decimals, negative rolls, copy/paste, and pressing `Enter` to search immediately).

## [0.0.16] - 2026-12-25

### Fixed
- **Restored One-Click Floating Top Bar Launcher (`src/widgets.rs`, `src/dashboard.rs`):**
  - Restored `WidgetsConfig::floating_tab_enabled = true` by default (with automatic `ui_layout_version` v3 migration for users upgrading from v0.0.15) while keeping pinned telemetry widgets (`xp_pinned`, `stopwatch_pinned`, `notepad_pinned`, `image_strip_pinned`) hidden by default.
  - Clicking the floating top bar now immediately opens the Exalted-UI menu right away without needing to restore from the taskbar, including right after minimizing or closing to tray even before Path of Exile 2 is launched.

## [0.0.15] - 2026-12-25

### Added
- **Full Aperture UI Redesign (`src/theme.rs`, `src/dashboard.rs`, `src/widgets.rs`):**
  - Rebuilt the entire desktop shell around a clean collapsible left sidebar tree (`188px` expanded with crisp vector sub-item icons, collapsing to a `52px` icon rail with direct sub-item icons and zero horizontal top sub-tab bars), a flush `38px` top bar displaying the active league and Divine ratio, and a quiet `28px` shortcut footer.
  - Added 7 live Aperture accent colors (`Blue`, `Champagne`, `Violet`, `Rose`, `Amber`, `Emerald`, `Graphite`), visual Dark / Light preview tiles, pill toggle switches, and clean progressive disclosure for the Floating Top Bar (unpinned by default; expands Size, Presets, and 14 Widget toggles when pinned or previewed).
  - Rebuilt Price Check (`Market → Price Check`) into a spacious 1-column Appraisal Bench with an open masthead, full-width elevated Estimate + 7-day sparkline + horizontal-only Trade2 listing sheet, and full-word Stat Filters with inline `Q20%` and `+ Add Slots` rune simulators (removing the legacy Copy PM action).
  - Unified the PoE2 Database (`Database → Search`) around instant color-coded results across Uniques, Gems & Skills, Quests, Bosses, and Campaign Rewards (`src/wiki_db.rs`), pre-populated locally on startup with a side inspector showing walkthrough steps, permanent rewards, signature drops, and contextual `Shop Market →` / `Pin Quest HUD` / `Pin Rewards HUD` actions.
  - Rebuilt Dungeons (`Dungeons → Live Run`) into a clean 1-column live monitor with focal monospace timer, reversible `Undo discard`, 3-metric KPI strip, 1-row quick-drop toolbar, and horizontal-only loot table.
  - Added automatic `ui_layout_version` migration (`v2`) in `load_widgets_config()` so upgrading users smoothly transition from legacy `760×560` saved configs to the spacious `960×620` Aperture layout with expanded sidebar and unpinned top bar by default.

## [0.0.14] - 2026-12-24

### Added
- **Official PoE2 5-Mode Trade Status Selector & Live Parser Fixes (`src/trade.rs`, `src/widgets.rs`, `src/dashboard.rs`):**
  - Expanded `MarketStatusFilter` to all 5 live-verified PoE2 Trade2 status IDs in official order (`"available"` / *Instant Buyout and In Person*, `"securable"` / *Instant Buyout*, `"onlineleague"` / *In Person (Online in League)*, `"online"` / *In Person (Online)*, `"any"` / *Any*), unified `PriceCheckState::status` and `MarketSearchQuery::status` (removing redundant `instant_buyout_only` and legacy client-side `online_only` / `market_online_only` filters that wrongly hid offline Merchant's Tab Instant Buyout listings), and transferred all 5 modes losslessly across `Shop Market →` (`MarketSearchQuery::apply_from_price_check`).
  - Added a unified, solid opaque, viewport-clamped Trade Status floating popover (`render_status_popover`, `StatusPopoverTarget::PriceCheck | Market`, concentric `10/8/4px` radii, `4px` grid, automatic upward flip on Market Search Home / Advanced Filters, `Esc` / click-outside / wheel & key guards) replacing the duplicate Price Check left-hand Buyout button and legacy `Online Only` buttons with compact adaptive labels fitting `760×560` and `680×520`. Re-clicking the active status is a 0-API no-op; switching status re-queries Price Check / Market Results (backed by the 120s `query_cache` keyed on `query.status.option`) and updates filters without prematurely firing a search on Market Filters.
  - Added backward-compatible `SavedMarketSearch::status_id` and `SavedMarketSearch::resolved_status()` in `src/widgets.rs` so legacy `widgets.json` entries fall back cleanly to `instant_buyout_only` while all 5 modes round-trip cleanly.
  - Fixed two live GGG Trade2 `/fetch` parser bugs in `src/trade.rs`: `parse_trade2_fetch_entry` now parses boolean `"online": false` as offline (`online = false`) instead of online, and both `parse_trade2_fetch_entry` and `classify_authenticated_fetch_hideout_token` require numeric `/listing/fee` or `hideout_token` instead of falling back on `"method": "psapi"` (preventing false `instant_buyout` flags and bogus `Hideout` buttons on In-Person listings).
- **Market Results Smart Sorting, Multi-Stat Weighted Combinations & Live Score Readouts (`src/trade.rs`, `src/widgets.rs`, `src/dashboard.rs`):**
  - Replaced the basic cycling sort control with a one-click **`Sort: ... ▾`** floating popover (`render_market_sort_popover`) on Market Results & Filters (solid opaque, viewport-clamped with `28px` footer clearance down to `680×520`, concentric `10/8/4px` radii, strict `4px` grid, keyboard `Esc`/`Enter`/`Ctrl+A/C/X/V`/`Backspace`/`Delete`, synced wheel scrolling via `market_sort_popover_match_cap`, and click-outside dismissal).
  - Expanded `MarketSort` to 11 core sorts (`PriceAsc`, `PriceDesc`, `Newest`, `ComboValueDesc` / Best Value, `DpsDesc`, `PdpsDesc`, `EdpsDesc`, `ArmourDesc`, `EvasionDesc`, `EsDesc`, `IlvlDesc`), 1-click **Active search stats** (`StatDesc`/`StatAsc` with direction flip), and multi-stat weighted combinations (`WeightedCombo` / `ComboValueDesc` via `SortStatWeight` with `1x`/`2x`/`3x` priority multipliers).
  - Added inline **Combine stats** autocomplete across all 4,053+ official PoE2 stats (upgrading `search_stat_index` with shorthand expansion for `str`, `dex`, `int`, `res`, `ele`, `ms`, `es`, `hp`, `ar`, `ev`, `crit`, `phys`, `dmg`, `spd`, `attr`), high-contrast vector checkboxes, 4 one-click **Quick Combos** (`MarketSortPreset`: Strength + Fire Res, Life + Ele Res, Total Ele Res, All Attributes — hidden automatically when a custom draft is active), and **`Apply combo`** / **`Best value`** triggers.
  - Extended `TradeListing` (`stat_values: HashMap<String, f64>`, `ListingMod.stat_id`, and weight-aware `ListingSortBadge` helpers `inline_row_text`, `compact_row_text`, `inspector_detail_text`) to extract raw mod rolls and verified PoE2 `pseudo.*` rollups across explicit, implicit, fractured, rune, enchant, and desecrated mods, rendering adaptive tabular mono score readouts (`Score 144 (52+46×2)`, `880/div (43/45)`) on Market Results rows and a dedicated rank strip in `render_listing_inspector`.
  - Added anonymous-safe hybrid Trade2 query generation (`build_market_search_json_with_catalog` & `build_market_search_json_with_options`: verified built-in sort keys, single-stat `stat.<id>` with `and` injection preserving user min/max, 2-stat `and` / 3+-stat `count min:2` hybrid filters, `price: asc` for Best Value, and optional server-side `type: weight` + `statgroup.1` support), keeping routine Market searches 100% anonymous on the shared `GlobalTradeRateLimiter`.
  - Added zero-API local re-ranking (`MarketSort::can_resort_locally_from` + `sort_market_listings_locally`, including single-stat ↔ Best Value switches, `Load +10` merge re-ranking preserving selection, and stale `market_error` recovery) plus backward-compatible `SavedMarketSearch::sort_spec` persistence in `widgets.json`.
- **Optional Path of Exile 2 Account Connection & One-Click Instant Buyout `Hideout` Travel (`src/poe_auth.rs`, `src/trade.rs`, `src/dashboard.rs`):**
  - Added an isolated, auditable `src/poe_auth.rs` module implementing `PoeSession` (redacted `Debug`, volatile memory zeroization on `Drop`, strict `is_poe_session_allowed_url` domain lock to `https://www.pathofexile.com/api/trade2/...`, authoritative live verification via `verify_poe_session_live` against `https://www.pathofexile.com/my-account` with redirects disabled, RFC 6265 `cf_clearance` preservation, Windows user-bound DPAPI `CryptProtectData`/`CryptUnprotectData` encryption, and Linux Secret Service keyring / `0600` storage).
  - Added an on-demand ephemeral official sign-in launcher (`launch_ephemeral_poe_login` with `Arc<AtomicBool>` cancellation: ephemeral WebKit2 helper on Linux + isolated `--app=https://www.pathofexile.com/login` Chromium/Edge loopback CDP fallback on Windows/Linux, each verified live against `/my-account`) alongside a masked (`••••`) **Manual Session Paste** fallback that verifies live against `/my-account`, blocks clipboard copy, and zeroizes buffers on close.
  - Added **PoE2 Account** controls in `Settings → General` (`Connect PoE2 Account`, `Waiting for Sign-In · Cancel`, `● Connected · Disconnect`) gated behind a mandatory **Privacy & Security Notice** consent modal (`render_poe_consent_popup`) requiring explicit **I Agree & Connect** / **I Agree & Save** before any login window opens or session is stored.
  - Added **Hideout** / **Travel to Hideout** buttons on Instant Buyout (Merchant Tab) listings across Price Check rows, Market Results rows, and the single-item Listing Inspector:
    - Keeps routine Price Check and Market searches 100% anonymous; `POESESSID` is only sent on an explicit manual `Hideout` click (`GET /api/trade2/fetch/{id}` for a fresh 5-minute `hideout_token` + `POST /api/trade2/whisper`).
    - Dedicated `RateBucketKind::Whisper` rate-limit bucket parsing both `x-rate-limit-ip` and `x-rate-limit-account` headers so whisper traffic never corrupts `Fetch` limits.
    - Full `POST /api/trade2/whisper` protocol handling: checks `{"success": true}`, handles high-demand listings (`{"success": false}` → prompts **Teleport Anyway** and sends `"continue": true` only on a second click), authoritatively verifies against `/my-account` before ever treating a connected session as expired, falls back to an authenticated single-listing lookup (`build_single_listing_lookup_json` + `authenticated_single_listing_hideout_lookup`) when an anonymous `query_id` lapses or omits `hideout_token` (while preserving saved sessions across transient Cloudflare HTML `403` challenges), and redirects unconnected clicks to `Settings → General` with automatic tab return after connecting.
- **Settings → About `Website` Button & CanaryBuilds Maintainer Footer (`src/actions.rs`, `src/dashboard.rs`):**
  - Added `EXALTED_UI_WEBSITE_URL` (`https://canarybuilds.github.io/Exalted-UI/`) and `CANARYBUILDS_ORG_URL` (`https://canarybuilds.com`), added a **`Website`** link button beside `Releases` / `Report Bug` / `Feature Request` in `Settings → About`, and added a clickable **`Developed and maintained by CanaryBuilds · https://canarybuilds.com`** maintainer footer scoped cleanly inside `Settings → About`.
- **GitHub Release Build Provenance Attestations (`.github/workflows/build.yml`):**
  - Scoped default workflow permissions to `contents: read` and added `actions/attest-build-provenance@v2` (`id-token: write`, `attestations: write`) on tag releases for `.tar.gz`, `.exe`, and `.zip` artifacts.

### Changed
- **Nested `Exit Exalted-UI` Inside `Settings → General` Only (`src/dashboard.rs`):**
  - Removed the global bottom-right `Exit` button from the shared window footer across tabs and placed `Exit Exalted-UI` cleanly inside Card 1 (`Preferences`) of `Settings → General`, with zero-layout-shift inline prompt placement and a `520px` minimum dashboard height floor so all 8 shortcut rows remain visible.

## [0.0.13] - 2026-12-23

### Added
- **Standalone Price Currency Filtering in Price Check & Market Search (`src/trade.rs`, `src/dashboard.rs`):**
  - Added `PriceCheckState.price_currency` (`"any"` default, cycling `"divine"` / `"exalted"` / `"chaos"`) with a compact currency selector directly on the Price Check filter row (`UiAction::CyclePriceCurrency`) that emits `trade_filters.filters.price.option` and transfers into Market Search via `Shop Market →`.
  - Updated `MarketSearchQuery.max_price_currency` to default to `"any"` and emit `trade_filters.filters.price.option` even when `max_price` is empty (preserving backward compatibility for legacy saved searches).

### Changed
- **Simplified `Settings → General` Preferences (`src/dashboard.rs`, `src/widgets.rs`):** Removed the redundant `Currency` display toggle (`UiAction::ToggleCoreCurrency`), normalized sub-Divine estimate formatting to Exalted Orbs in `load_widgets_config()`, and tightened Card 1 (`Preferences`) from 3 rows (`204px`) to a balanced 2-row grid (`170px`).

### Fixed
- **Windows `Restart to apply update` Self-Termination Bug (`packaging/windows/exalted-ui.iss`, `src/actions.rs`):**
  - Removed the `/T` (process-tree kill) switch from `StopRunningExaltedUI()` (`taskkill.exe /F /IM exalted-ui.exe` only) so silent self-updates spawned as a child of `exalted-ui.exe` never terminate themselves before copying files.
  - Added `WaitForExaltedMutexClear()` during `WizardSilent` installs inside `PrepareToInstall()` so an exiting older `exalted-ui.exe` (v0.0.11/v0.0.12) releases `Local\Exalted-UI-SingleInstance-v1` cleanly before `CleanPreviousInstallForRoot()` invokes any older `unins000.exe` that still carried `/T`.
  - Switched `apply_staged_update_and_restart()` on Windows to exit immediately (`std::process::exit(0)`) after verifying spawn success, added a `ShellExecuteW` fallback (`win32_shell_execute` + `CommandLineToArgvW`-compliant `quote_win32_shell_arg`) for `CreateProcess` elevation errors (OS error 740), and added a regression test asserting `exalted-ui.iss` never uses `/T`.
- **Unique Price Check Exact Rolls, Missing Belt Mods & UI Visibility (`src/trade.rs`, `src/dashboard.rs`):**
  - Upgraded `lookup_exact_mod_template_with_sign()` to match singular/plural PoE2 unit nouns (`Has 2 Charm Slots` → `has # charm slot`), parenthetical Trade2 qualifiers (`(global)`, `(local)`, `(armour)`, `(weapons)`, `(jewellery)`, `(jewel)`, `(charm)`, `(flask)`), and polarity-inverted negative rolls (`reduced` ↔ `increased`, `more` ↔ `less`) with negated `rolled_value`.
  - Surfaced belt `Charm Slots: N` properties as filterable `implicit.stat_1416292992` (`Has # Charm Slots`) stat filters and updated Unique auto-filtering to enable up to 3 primary positive rolls (including 2+ Charm Slots) at their **exact** rolled value instead of `-10%`.
  - Pinned the minimum value badge (`≥30`) right-aligned inside Price Check stat rows so long modifier labels never ellipsize it away, and switched `−`/`+` buttons to smart stepping (`1.0` for values `<= 40`, `5.0` above) with negative-value adjustment support.
- **Fresh-Install `item_catalog` & Early `Ctrl+D` Stat Hydration (`src/trade.rs`, `src/dashboard.rs`):**
  - Made `ensure_economy()`, `ensure_stat_index()`, `ensure_static_icons()`, and `ensure_item_catalog()` check local disk cache before contacting GGG so `exalted-ui-trade` immediately shares metadata downloaded by `exalted-ui-bg` with zero extra API calls.
  - Added `client.ensure_item_catalog()` to `TradeWorkReq::SearchMarket` so fresh installs resolve exact Unique names (`"name": "<Unique>"`) on their very first session.
  - Added `PriceCheckState::hydrate_missing_stat_ids()` for both `TradeWorkReq::SearchTrade` and `TradeWorkResp::EconomySynced`, replacing misaligned `.zip()` stat-ID copying so early `Ctrl+D` checks cleanly restore official Trade2 stat IDs and auto-enabled Unique rolls.
- **Short Top Bar Pinned Telemetry Overflow (`src/dashboard.rs`):**
  - Added `build_hud_telemetry_parts()` (full + compact modes), `measure_hud_telemetry_span()`, hard rounded-interior Cairo clipping, strict bounds checks on all right/top-anchored controls, and single-line ellipsized Pango rendering so compact Horizontal and Vertical Top Bars never overflow past their bounds when multiple readouts are pinned, backed by a regression test.

## [0.0.12] - 2026-12-23

### Changed
- **Plain-English In-App Changelog (`Settings → About → Changelog`):** Switched `EMBEDDED_CHANGELOG` to embed `assets/user-changelog.md` matching `docs/changelog.html`, keeping `CHANGELOG.md` on GitHub as the sole technical changelog.

### Fixed
- **Windows Round Loading Cursor (`IDC_APPSTARTING`) After Fresh Install or Update:**
  - Added `win32_overlay::dismiss_startup_cursor()` at process startup in `src/main.rs` to initialize the main GUI thread's Win32 message queue and signal input-idle immediately (`PeekMessageW` + `PostThreadMessageW(WM_NULL)` + `GetMessageW`), clearing Windows' app-starting cursor in `<1ms`.
  - Assigned `LoadCursorW(NULL, IDC_ARROW)` to both `ExaltedUiLayeredOverlayClass` and `ExaltedUITaskbarHost` `WNDCLASSEXW` registrations and explicitly handled `WM_SETCURSOR` in `overlay_wnd_proc`.
  - Added a real Win32 message pump (`pump_messages()` + `wait_for_messages()` + `wake_thread()`) to the Windows gear-verdict overlay thread in `src/overlay.rs` so its top-level `HWND` responds immediately to Windows/Explorer/installer broadcasts instead of timing out.
  - Pinned `PANGOCAIRO_BACKEND=win32` before thread creation on Windows so Pango always uses Windows' native font backend without Fontconfig disk scans.
  - Switched `packaging/windows/exalted-ui.iss` compression to `lzma2/fast`, eliminated redundant `taskkill` + `Sleep` pauses when no running copy exists, and switched in-app update launches from invisible `/VERYSILENT` to automatic `/SILENT` with a compact progress bar.
- **Pricing Accuracy & Anti-Price-Fixer Protection (`src/trade.rs`, `src/dashboard.rs`):**
  - Enabled `"collapse": { "option": "true" }` in `trade_filters` on both Price Check and Market Search so one seller account cannot flood the first page with fake low-price listings.
  - Upgraded `compute_price_estimate` to deduplicate by seller account, prioritize verified Instant Buyout listings whenever >= 3 are present, and trim bottom bait outliers.
  - Defaulted clean uncorrupted items in Price Check to `CorruptedFilter::No` (excluding bricked Vaal'd 1 ex copies) and auto-enabled up to 2 primary positive numeric roll filters (`-10%` floor) on Unique items when no generic priority stats matched.
  - Added `build_market_search_json_with_catalog` so exact Unique queries in Market Search resolve to `"name": "<CanonicalUnique>"` instead of fuzzy `"term"`.
  - Fixed live Divine-equivalent sorting on fetched `PriceAsc` batches, added currency valuations for Greater/Perfect Exalted & Chaos Orbs, Fracturing Orbs, Mirror Shards, and Hinekora's Lock, matched exact base variants in `EconomyDatabase::find_exact`, clarified the Price Check Buyout toggle label, and updated the base-value card to display the active league and warn when filtered roll value exceeds the unrolled floor.
- **Shared Process-Wide Trade2 Rate-Limit Protection (`src/trade.rs`, `src/dashboard.rs`):**
  - Replaced separate per-thread `TradeRateBucket` instances with a shared `GlobalTradeRateLimiter` enforcing multi-window sliding-window headroom across all threads (interactive searches, metadata warmup, fetch, and background icon lookups).
  - Respected full `Retry-After` cooldown durations (up to 3600s instead of clamping at 120s), persisted active IP cooldowns to `trade2_cooldown.json` across restarts, stopped auto-retrying into HTTP 429 responses, sequenced startup `/api/trade2/data/*` requests politely, coalesced rapid queued search clicks in `exalted-ui-trade`, extended query cache TTL to 120s, and formatted multi-minute countdowns clearly.
- **`Restart to apply update` Exiting Without Relaunching (`src/actions.rs`, `src/dashboard.rs`):**
  - Stored the clean target binary path in `StagedUpdate` on Linux and stripped Linux's `" (deleted)"` `/proc/self/exe` suffix after atomic binary replacement so relaunch always targets the live executable.
  - Spawned the replacement process synchronously and verified launch success before exiting the old process (on both Linux and Windows, using `CREATE_NEW_PROCESS_GROUP` on Windows), increased `EXALTED_UI_RESTARTING` lock retry headroom to 3.6s, and set `EXALTED_UI_JUST_UPDATED=1` so Exalted-UI visibly reopens with a version confirmation banner after updating.
- **`Settings → About` Up-to-Date Version Display:** Displayed the installed `APP_VERSION` instead of the remote release tag when the installed build is equal to or newer than the latest published release.

## [0.0.11] - 2026-12-23

### Added
- **One-Click `Shop Market →` Handoff in Price Check Tab (`UiAction::ShopPriceCheckInMarket`):**
  - Added **`Shop Market →`** directly in the bottom action bar of the **Price** tab alongside `Search Trade2` and `Stash`, matching the **Info** tab's Market handoff workflow.
  - Added `MarketSearchQuery::apply_from_price_check` to transfer the active price-checked item and all currently checked filters into **Market** and launch a live Trade2 search immediately:
    - **Uniques, Currency & Skill Gems:** Transfers the canonical item name (plus `MarketRarityFilter::Unique` for uniques) alongside any checked modifier/socket/ilvl/corrupted/online filters.
    - **Rare, Magic & Normal Gear:** Maps the item's slot to `MarketCategory` (with Focus/Quiver offhand guards so they are never misclassified as Shields), transfers up to 8 enabled stat filters with canonical catalog labels and minimum rolls, carries over checked `ilvl`, `sockets`, `dps`, `corrupted`, and `online`/`buyout` filters, and uses the canonical `base_type` (never random rare names) for base-only or uncategorized searches.
- **True Slim Bottom-to-Top Vertical Top Bar (`HudOrientation::Vertical`):**
  - Rebuilt the Vertical floating bar to match the Horizontal bar's exact slim thickness (`32px` at `100%`, scaling cleanly `75%–160%`), replacing the old wide rectangular vertical panel.
  - Flows **bottom-to-top** (`-90°` CCW rotated typography facing right, matching desktop vertical toolbar UX conventions): 6-dot drag grip and Exalted Orb at the bottom, quick-launch buttons and live XP/Run telemetry reading straight upward, a true **vertical opacity slider** (`◐` icon cleanly at the bottom start of the track, dragging up to `100%` and down to `20%` with zero knob overlap), `Menu`, and a right-facing **`>`** hide chevron at the top that tucks cleanly into the right screen/game edge (with a right-edge `<` restore tab).
  - Symmetric edge drag-resizing: drag the bottom edge to adjust vertical length, drag the right edge or corner to scale thickness (`hud_scale`), or double-click the corner to reset.
- **Standalone Real-Time `Preview` Tickbox (`Settings → Top Bar & Tray`):**
  - Added a **`Preview`** checkbox (`UiAction::ToggleHudPreview`, default unchecked) that spawns a real click-through topmost floating overlay window (`X11` XFixes empty input region / `Win32` `Win32LayeredWindow`) showing the actual Top Bar live at its real on-screen position while Settings is open.
  - Applies every change to orientation, scale, opacity, buttons, presets, and Light/Dark theme live in real time and hides automatically when unticked, when leaving `Settings → Top Bar & Tray`, or when closing Settings so at most one top bar is ever visible.

### Changed
- **Enhanced UI for `Settings → Top Bar & Tray` & Floating Top Bar:**
  - Replaced stacked bordered cards with borderless tonal surfaces (`draw_tonal_surface`, `r = 6px`) separated by clean `4px`-grid spacing, concentric inner controls (`r = 4px` / `r = 2px` segmented thumbs), crisp high-contrast vector checkboxes (`≥ 3:1` borders replacing Unicode ballot glyphs), quiet borderless inactive toggle chips vs. state-bordered active chips, and drawn vector chevrons.

## [0.0.10] - 2026-12-22

### Added
- **Resizable & Customizable Floating Top Bar (`Settings → Top Bar & Tray`):**
  - Directly resize the floating top bar by dragging its right edge, bottom edge, or bottom-right corner (double-click the corner to reset).
  - Switch between **Horizontal** and **Vertical** dock orientations with pixel-accurate X11 `XFixes` and Win32 `WM_NCHITTEST` `TopBarRect(w, h)` click-through regions around pinned Notes and Campaign Rewards.
  - Customize bar size (`S` 85% / `M` 100% / `L` 120% / `XL` 140% or `−`/`+` 5% steps from `75%` to `160%`), opacity slider, one-click presets (**Minimal**, **Trader**, **Full Dock**), and 14 individual toggleable buttons & readouts (`Icon`, `Menu`, `Price`, `Info`, `Market`, `Runs`, `Notes`, `Settings`, `Div Rate`, `XP`, `Timer`, `Opacity`, `Hide`, `Rewards`).
- **Always-On System Tray Notification Icon & Taskbar Visibility Control:**
  - Keeps a native notification icon docked in the system tray at all times while running (`Shell_NotifyIconW` on Windows with `TaskbarCreated` recovery; XEmbed `_NET_SYSTEM_TRAY` with native Cairo right-click context menu on Linux).
  - Right-click tray menu includes **Open Exalted-UI**, **Show / Hide Top Bar**, **Price Check**, **Market Search**, **Item Info DB**, **Settings**, **Show in Taskbar Always** (live checkmark), **Check for Updates**, and **Exit Exalted-UI**.
  - Added **Show in taskbar always** checkbox in **Settings → Top Bar & Tray** (defaults to unchecked: taskbar entry appears only while the main overlay window is open and hides cleanly back into the system tray when closed).
- **Friend Request & Expanded Party Alerts in Trade Chat:**
  - Parses Path of Exile 2 `Client.txt` friend request / friend add events (including `#1234` account discriminator normalization) and expanded party request/invite lines strictly for active/recent trade contacts.
  - Renders highlighted **Purple** (`MessageKind::PartyEvent`) and **Cyan** (`MessageKind::FriendEvent`) banner cards right inside chat history and switches minimized pills to distinct colors (**Purple `PARTY`**, **Cyan `FRIEND`**) separate from bright orange unread replies.
- **In-App Changelog Modal (`Settings → About → Changelog`):** Embeds `CHANGELOG.md` directly into the binary with scrollable dark/light modal viewer (`Up`/`Down`/`PageUp`/`PageDown`/wheel/`Esc`) and a direct **GitHub Releases** button.
- **Info DB Granted Skills, Base Defences, Large Artwork & Dedicated `History` Tab:** Enriches armours, gloves, boots, weapons, and uniques from PoE2 Wiki Cargo (`inherent_skills`, `skill`, `armours`, `weapons`) even when wiki Lua hover templates error, renders large left-side PoE2 artwork matching Market Results, and adds a dedicated **`History`** sub-tab alongside recent history on `Search` home.
- **Slow-Loading Notices & Modern Skeleton Loaders:** Displays live elapsed **"Taking longer than usual (Xs)…"** banners after 4 seconds on Price, Market, Info, and background artwork downloads (preserving 0.0% idle CPU via conditional `280ms` wakeups only during active loading), and replaces all hollow diamond/wireframe placeholders with rounded animated shimmer skeleton loaders.
- **Automated Anti-Regression & Docs-Sync Guard (`AGENTS.md` + `regression_guard_all_features_and_options_preserved`):** Enforces zero feature regressions across all tabs/settings/HUD states and verifies `CHANGELOG.md`, `README.md`, `docs/index.html`, `docs/tutorial.html`, and `docs/changelog.html` remain synchronized with `Cargo.toml`.

### Changed
- **Trade Chat Starts Open + Warm Trade Orange Styling:** Restored open-by-default trade chat windows on outgoing buy whispers, incoming buyer whispers, and sent replies (manual minimize via `−`). Styled expanded trade windows, incoming messages, and online minimized pills in warm **Trade Orange** with visible **`N new`** unread badges in both open headers and bright glowing orange minimized pills.
- **Dedicated Website Player Changelog (`docs/changelog.html`) & Mobile Website Fixes:** Added plain-English release notes on the project website while keeping GitHub changelogs technically detailed, and overhauled responsive CSS (mobile menu drawer, stacked shortcut cards, zero horizontal overflow at `360px–430px`).

### Fixed
- **HTTP 429 Rate-Limit Errors & 6-Minute Windows Load Stalls (`os error 10060`):**
  - Replaced single background worker serialization with `TradeWorkRouter` isolating interactive Trade2 queries (`exalted-ui-trade`), parallelized 5-way `Warmup` + `WikiDb` (`exalted-ui-bg`), update checks/downloads (`exalted-ui-updater`), and a 4-thread icon worker pool (`ICON_WORKER_THREADS = 4`).
  - Added `TradeRateBucket` parsing GGG `X-Rate-Limit-Ip`, `X-Rate-Limit-Ip-State`, and `Retry-After` headers for proactive pacing, automatic retries on short `429` (`<= 6s`) / `502..=504` / transient socket drops (with `Connection: close`), tight connect/read/write HTTP timeouts (`5s`/`10s`/`6s`), and `poe2wiki.net`-first exact icon lookups to halve Trade2 search quota usage.
  - Replaced raw JSON / Winsock error strings with friendly plain-English error cards and 1-click **↻ Retry** buttons across Price, Market, and Info.
- **Missing Currency & Listing Icons (e.g. `Divine Orb`):** Added fallback icon resolution through `static_icons` and PoE2 Wiki URLs when listing CDN icons fail, queued visible icons immediately upon `EconomySynced`, and shortened failed-icon retry cooldown from `25s` to `6s` with automatic event-loop retries.

## [0.0.9] - 2026-12-22

### Added
- **Auto-Minimize Trade Chat on Send:** Sending an outgoing buy whisper, replying inside Trade Chat, clicking quick-reply buttons (*One sec* / *Thanks*), or sending a whisper in-game automatically minimizes that player's chat window cleanly into the corner pill stack so your screen stays clear during gameplay.
- **High-Visibility Unread Reply Alerts & Party Notifications:** Minimized pills with unread replies now stand out in bright luminous amber-gold with a left glow bar and solid counter badge (in both Dark & Light themes). Active trade contacts who invite/join party in logs or message in Party Chat light up in vivid violet-purple with a **PARTY** badge (unrelated party chatter remains ignored).
- **Grayish Offline Styling + Direct `×` Close Button:** Offline trade players fade to a clean muted gray (pill, dot, `Off` / `Offline` badge, and dimmed name) and include a direct **×** button right on the minimized pill so you can dismiss them in one click without opening the chat window.
- **Up to 24 Simultaneous Trade Chats with Multi-Column Stacking:** Raised the active trade chat cap from 8 to 24 with automatic multi-column wrapping from the bottom-right so minimized chats never disappear after 8 (and prioritizes clearing old offline/finished trades before active online ones).

### Fixed
- **Live PoE2 Offline Detection (`<Player> is not online.` & `That character is not online.`):** Added detection for Path of Exile 2's exact offline whisper error log formats so offline sellers immediately turn gray with the direct **×** close button.

## [0.0.8] - 2026-12-22

### Added
- **Search-Engine Style Info Tab (Single-Keyword Discovery → 1-Click Market):** Type any single keyword (`spirit`, `fire`, `ignite`, `thorns`, `stun`, `bleed`, `minion`, `ring`, `boots`, `quiver`, `breach`, `king`) or PoE2 shorthand (`ms`, `es`, `hp`, `crit`, `mf`, `res`, `armor`, `burn`, `2h`) or multi-word combo (`fire ring`, `unique boots`) to match across item names, item types, stats & effects, skill descriptions, gem tags, bosses, mobs, and quests — ranked by relevance (up to 40 results) with `✦` "why it matched" snippets, highlighted matching stats in the inspector, parallelized + cached gem enrichment, and 1-click **Shop Market →** handoff (including shopping for the Unique/Jewel item that grants a Granted Skill).

### Fixed
- **Trade Whisper Name Stacking (`@OldPlayer @NewPlayer`) on Linux & Windows:** Always releases held modifiers and wipes any pre-filled `@PreviousPlayer` prefix in Path of Exile 2's in-game chat box with **Ctrl + A → Backspace** (twice for sticky prefix chips / frame drops) before pasting a new whisper, removes the old chat-history recall after sending, explicitly focuses Path of Exile 2 before sending (and pauses hover-focus stealing while sending), and prevents duplicate `@Player @Player` prefixes or multi-line breaks in outgoing trade PMs.

## [0.0.7] - 2026-12-22

### Added
- **Full Desktop Text Editor for My Notes:** Upgraded **My Notes** with real cursor navigation (**Arrow keys** with preserved column memory, **Home / End**, **Page Up / Page Down**, **Ctrl + Left / Right** word jumps, **Ctrl + Home / End**), selection (**Shift + Arrows / Home / End / Page Up / Page Down**, **Ctrl + A**, click & drag, **Shift + Click**, double-click word select, triple-click line select), clipboard & history (**Ctrl + C**, **Ctrl + X**, **Ctrl + V** across Notes and search inputs, **Ctrl + Z** undo, **Ctrl + Y** / **Ctrl + Shift + Z** redo), **Ctrl + Backspace / Delete**, **Tab / Shift + Tab** multi-line indent/unindent, pixel-accurate multi-line highlighting, blinking vertical caret, and a live line/column/selection status bar.
- **Taskbar Entry & Minimize to System Tray (Windows & Linux):** Shows a real taskbar entry with the Exalted-UI icon while running, adds a quick **Tray** button in the top bar plus a **Minimize: Taskbar | System Tray** preference in **Settings → General**, and supports left-click restore and a native tray right-click menu.
- **Single-Instance Guard:** Prevents duplicate Exalted-UI instances from launching simultaneously on both Windows and Linux; starting a second copy cleanly brings the running overlay forward instead.
- **Clean Previous-Install Cleanup:** The Windows `.exe` installer and Linux install script stop any running instance and wipe old install binaries and stale update caches before installing (while preserving your settings, hotkeys, run history, and drive-backed notes).
- **Rich Gems & Skills Breakdown in Info (`Gems / Skills`):** Displays exact uncut gem type & tier (Uncut Skill / Spirit / Support Gem), character level requirements, granted skill sources (Jewels, Unique items, Ascendancy/Passives), mechanics (mana/spirit/cast time/crit), attribute requirements, and tags.
- **Dedicated Tutorial Page on the Website:** Added a step-by-step interactive **Tutorial** page (`docs/tutorial.html`) and refreshed dark & light screenshots across the project site.

### Changed
- **Minimalist Market Search:** Focused the **Market → Search** screen on a clean centered search bar with 4 basic options and a tucked **▸ Advanced Filters** toggle; **Recent Market Searches** and **Saved Searches** now live exclusively in the **History** tab.
- **Info Tab Details Layout:** Moved the **Where to Find** source card cleanly below **Stats & Effects** so item/gem stats are always readable first.

### Fixed
- **Window Click-Blocking Over Path of Exile 2:** Clicking anywhere inside an open Exalted-UI window (left, right, middle, or side clicks) now properly absorbs input and focuses the overlay instead of clicking items or ground inside the game behind it.
- **`Ctrl + A` Select All Across All Inputs:** Selecting all text with visual highlight and instant replace/copy/cut/paste now works across Info Search, Market Search, Stat Filters, Numeric boxes, Notes, and Trade Chat reply boxes.

## [0.0.6] - 2026-12-22

### Changed
- **Minimalist Market Search with Tucked Advanced Filters:** Streamlined the Market tab to show the search bar and core filters (**Category**, **Rarity**, **Max Price**, **Sale Type**, **Sort**) alongside Saved & Recent Searches by default, while tucking all equipment stats, level/socket requirements, and 4,053+ modifier filters neatly behind a one-click **▸ Advanced Filters** toggle (showing an active filter count badge when used).
- **Clear Shortcut Banners on Price & Info Tabs:** Added a full-width top prompt row in both **Price** (above Recent Price Checks) and **Info** (above Quick Filters & History) showing the player's actual configured keyboard shortcut (default `Ctrl + D` / `Ctrl + W`) and controller chord.
- **Cleaner Main Window Chrome:** Moved the **Exit** button to the bottom-right footer beside the resize corner and hid the **Stash Helper** tab for a cleaner 6-tab navigation bar.

## [0.0.5] - 2026-12-22

### Added
- **Silent Background Auto-Updates + Refresh Icon (`↻`):** Downloads and SHA-256 verifies updates quietly in the background without interrupting gameplay, then displays a small green refresh icon in the main header bar and minimized floating bar with a **"Restart to apply update"** hover tooltip.
- **Exit Button in Main Window:** Added a clean **Exit** button right beside **Hide** in the main header bar for one-click clean shutdown.

### Fixed
- **Full PoE2 Market & Price Check Coverage (`available` default):** Switched both Market Search and Price Check default status from legacy in-person `"online"` to Path of Exile 2's official `"available"` (**Buyout + Online**), returning all Merchant's Tab Instant Buyout listings alongside online in-person sellers (e.g., 1,677+ listings for *Pragmatism* instead of 2).

## [0.0.4] - 2026-12-22

### Added
- **Custom Keyboard Shortcuts (`Settings → General`):** Click any of the 8 global shortcuts (**Price Check**, **Market Search**, **Item & Map Info**, **Open / Hide Menu**, **Gear Compare**, **Save Equipped**, **Run Start / Pause**, **End & Save Run**) to rebind live without restarting, press **Backspace**/**Delete** to unbind, or click **Reset Defaults**. Includes automatic conflict checks, safe-key guardrails, live hot-reload on both Windows and Linux, and dynamic shortcut hints across the UI.

## [0.0.3] - 2026-12-21

### Fixed
- **Windows Native HTTPS / TLS Support:** Explicitly attached Windows Schannel (`native-tls`) to every HTTP client across Price Check, Live Market Search, Item Artwork downloads, Info Database, Auto-Updater, and AI Advisor — fixing the `"cannot make HTTPS request because no TLS backend is configured"` error on Windows.
- **Price Check Header Layout:** Kept the `LIVE TRADE2 LISTINGS` league header cleanly on a single line so it never wraps onto messages below it.

## [0.0.2] - 2026-12-21

### Added
- **Windows `.exe` Installer (`Exalted-UI-Setup-x86_64.exe`):** Per-user Inno Setup installer (no admin prompt) with Start Menu & optional Desktop / auto-start shortcuts, uninstaller, and embedded multi-resolution golden Exalted-UI app icon.
- **Automatic Verified Updates:** Silently checks GitHub Releases on startup, verifies SHA-256 checksums, installs updates in place, and relaunches automatically — enabled by default with a **✓ Auto-install updates** toggle in **Settings → About**.
- **Online Only Filters & Status Indicators:** Green/gray Online/Offline indicators across Price Check, Market Results, and the Item Inspector, plus one-click **Online Only** filter toggles on both Price Check and Market Results.
- **Pinned HUD Transparency Slider:** Smooth draggable opacity slider right on the HUD bar (20%–100%, saved across restarts).

### Changed
- **PoE2 Trade Style Single-Item Layout:** Moved single-item artwork in Price Check and Market Results to a tall uncropped frame on the left side of the properties and modifiers, below a full-width rarity banner.
- **Minimalist Single-Line Pinned HUD:** Removed the `HUD ▴/▾` chevron menu from single-line indicator strips (Area / Level / XP / Runs); it now appears only when expandable Notes or Campaign Rewards panels are pinned.

### Fixed
- **Windows `Ctrl + D` Reliability:** Upgraded Windows hotkeys to an instant `WH_KEYBOARD_LL` hook with UIPI-safe fallback, accurate `POEWindowClass` game-window targeting, hardware-scancode `Ctrl + C` synthesis with retry, fast clipboard-first capture, automatic refocus from Exalted-UI, and a clear prompt if Path of Exile 2 is running elevated as Administrator.
- **Windows Console, Native Fonts & Wiki Text:** Hid the background Windows CMD console window, mapped Linux fonts to native Windows `Segoe UI` and `Consolas`, and stripped inline MediaWiki hoverbox stat blobs from Info DB summaries.
- **Missing Item Art:** Fixed canonical PoE2 item catalog lookup, static icon matching, MediaWiki MD5 URL decoding, parallel icon loading, and bounded LRU icon caching so item artwork loads reliably across all tabs.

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
