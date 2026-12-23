# Exalted-UI Repository Rules & Feature-Retention Contract

This file defines non-negotiable engineering rules for all contributors and AI agents working in `Exalted-UI`.

## 1. Zero Feature Regressions (Additive-Only Rule)

**NEVER remove, hide, shrink, disable, or revert any existing feature, tab, sub-tab, option, layout upgrade, shortcut, or data field** unless the user explicitly asks to remove it in the current request.

Before modifying any UI view, parser, API query, or config struct:
1. Check the **Protected Feature Inventory** below.
2. Keep every listed control, history list, visual proportion, shortcut, and setting intact.
3. Run the automated regression guard (`cargo test --locked`) — `regression_guard_all_features_and_options_preserved` MUST pass with zero skipped assertions.
4. Whenever you add a new user-facing feature or option, add a matching assertion to `regression_guard_all_features_and_options_preserved` and list it below.

## 2. Protected Feature Inventory

### Global Window & Input
- Single-instance lock (never allow multiple overlapping copies).
- Taskbar icon while running + optional **Minimize → System Tray** (`Tray` button in header + Settings toggle).
- Overlay windows block clicks from passing through into the game underneath.
- `Ctrl + A` selects all text in every text input and editor.
- Draggable & resizable main dashboard window; instant **Dark / Light** theme toggle (`T` in menu & Settings); **`Exit Exalted-UI`** nested inside **Settings → General** (`Preferences`) only (never in the shared global footer).
- Silent background auto-update with SHA-256 verification and top-bar refresh icon (toggleable in **Settings → About**).
- Full **Keyboard + Controller** support (Linux `evdev` + Windows `XInput`) and live-rebindable keyboard shortcuts in **Settings → General**.

### Price Tab (`Price`)
- Full-width shortcut prompt banner (`Ctrl + D` or custom binding) + clickable **Price History** when idle.
- **Stat Filters:** Checkboxes anchored on the **left** of each row, `-` / `+` on the right, `+ Add` custom stat autocomplete (4,053+ official PoE2 stats), and `Smart` / `Strict` / `Base` / `Clear` presets.
- **Augment & Quality Simulator:** `Q20%` toggle, item image on the right side, sockets **hidden by default** behind `+ Add Slots`, searchable Rune/Soul Core dropdown autocomplete (never click-to-cycle).
- **Live Trade2 Listings:** Unified official PoE2 **Trade Status** selector popover right in the Live Trade2 header (`Instant Buyout and In Person`, `Instant Buyout`, `In Person (Online in League)`, `In Person (Online)`, `Any`) with zero duplicate left-hand Buyout chip and zero client-side hiding of offline Merchant's Tab buyouts, outlier-trimmed estimate, **7-day line graph** (not bars), green online / gray offline status dots, item thumbnails in rows, standalone currency filter (`Any` / `div` / `ex` / `chaos`), one-click **`Hideout`** button on Instant Buyout rows only (redirects to `Settings → General` with prompt if disconnected, supports high-demand `"Teleport Anyway"` confirmation), and lazy `Load More`.
- **Single Listing Detail:** **Big left-side item artwork** beside stats (official PoE2 trade layout), **Compare vs Equipped** placed **above** seller info & action buttons (**`Travel to Hideout`** on Instant Buyout listings + `Whisper` / `Copy PM` / `Site` at the very bottom).
- **One-Click Market Handoff:** **`Shop Market →`** button in the Price Check action bar transfers the active item and all currently checked Price filters (category, stats, minimum rolls, item level, sockets, DPS, corrupted, and all 5 Trade Status modes) directly into the Market tab and launches a live Market search.

### Info Tab (`Info`)
- Segmented sub-tabs: **`Search`**, **`Results`**, **`History`** (always accessible even when viewing results/inspect), plus **`Inspect`** when inspecting a hovered item/Waystone.
- **History never lost:** Both Info DB searches (`info_db_history`) and `Ctrl + W` inspected items (`info_history`) persist across restarts and are shown in **both** the `Search` home view (when idle) and the dedicated **`History`** sub-tab.
- Full-width shortcut prompt banner (`Ctrl + W` or custom binding) and category filters (`All`, `Unique`, `Quest`, `Boss / Mob`, `Gems / Skills`, `Currency`).
- **Search-Engine Discovery:** One-keyword full-text search with PoE2 shorthand expansion (`ms`, `es`, `crit`, `armor`, etc.), `✦` match-reason snippets, highlighted matching stats, and one-click **`Shop Market →`**.
- **Big Item Artwork:** Info result detail view MUST display a **large left-side item image** matching Market results (never a tiny inline icon).
- **Complete Item & Skill Info:**
  - Equipment items (armours, gloves, boots, weapons, shields, sceptres, jewellery) MUST display **Granted Skills** (`GRANTS SKILL` from `inherent_skills` with clean skill names & descriptions — never raw wiki module errors) AND base defensive/offensive properties (`Armour`, `Evasion`, `ES`, `Move Speed`, `DPS`, `Spirit`, attribute requirements).
  - Gems & Skills MUST display uncut gem level / Support tier, character level, Spirit/cost, weapon requirements, tags, and exact grant sources (Jewel, Unique, Base weapon, Ascendancy).
  - **`Stats & Effects`** MUST stay above **`Where to Find`**.
- Hardcore Waystone danger checker with customizable mod severities and safe-map stash regex.

### Market Tab (`Market`)
- Minimalist default **`Search`** home: centered search bar, four core options, **`Advanced Filters`** tucked toggle, and **no** Saved/Recent clutter on Search home.
- Dedicated **`History`** sub-tab for both Recent Searches and Saved Searches, plus **`Results`** and **`Catalog`** sub-tabs.
- **Official 5-Mode Trade Status Popover (`Buyout + In Person ▾`):** Synced across Market Search Home, Advanced Filters, and Results (`Instant Buyout and In Person`, `Instant Buyout`, `In Person (Online in League)`, `In Person (Online)`, `Any`) with zero client-side hiding of offline Merchant's Tab buyouts, 120s per-mode query caching, and `SavedMarketSearch` persistence — alongside standalone currency filter, **big left-side item artwork** beside stats, **Compare vs Equipped** above seller info, one-click **`Hideout`** / **`Travel to Hideout`** on Instant Buyout listings only, and one-click in-game whisper buttons.
- **Smart Sort & Stat-Combo Popover (`Sort: ... ▾`) + Live Score Badges:** One-click popover on Market Results & Filters exposing 11 Core sorts (`Price ↑`/`↓`, `Newest`, `Best Value`, `DPS`/`pDPS`/`eDPS`, `Armour`/`Evasion`/`ES`, `iLvl`), 1-click **Active search stats** (desc/asc flip), inline 4,053+ PoE2 stat search with shorthand expansion, weighted multi-stat combinations (`1x`/`2x`/`3x` weights, Quick Combos, `Apply combo` / `Best value`), live tabular score & value-per-Divine readouts on listing rows and in the Listing Inspector, anonymous-safe hybrid queries, zero-API local re-ranking, and `SavedMarketSearch` persistence.

### Runs Tab (`Runs`)
- Automatic dungeon/map entry detection from `Client.txt`, auto-pause in town/hideout, auto-resume same portal, manual start/pause (`F7`) and end/save (`F8`).
- Live Run monitor (timer, XP safe-zone %, linked Waystone, quick currency/drop logging, auto-log price-checked drops).
- **`Rankings`** leaderboard (`Value / hr`, `Fastest`, `Best XP`, `Total Loot`, `Most Runs`) and **`History`**.

### Campaign & Notes Tab (`Campaign & Notes`)
- **`Campaign Rewards`** checklist covering Acts 1–4 + Interludes with act filters and `Pin HUD`.
- **`My Notes`** full desktop text editor (arrow navigation, `Shift + Arrow` selection, `Ctrl + A/C/X/V/Z/Y`, word jumps, click & drag selection, undo/redo, read-only until Edit so focus is never stolen, saved directly to disk, `Pin HUD`).

### Trade-Only Floating Chat
- Strictly trade-related whispers and trade-partner party/friend events only (zero global/public chat clutter).
- **Independent per-player windows** (never tabbed together) that **start open (not minimized)** by default, styled in warm **Trade Orange** matching the website showcase, with clean formatted chat history, stash location, online/AFK/hideout status, visible unread badges (`N new` when open & counter badge when minimized), and quick actions (`Invite`, `Wait`, `Trade`, `Thanks`, `Kick`).
- Clean whisper name clearing prevents `@OldPlayer @NewPlayer` stacking.
- Party invites/requests and friend requests from active trade contacts display highlighted banner cards right inside chat (**Purple** for Party, **Cyan** for Friend) and change the minimized pill to a distinct color different from normal orange replies: **Purple `PARTY`**, **Cyan `FRIEND`**, **Bright Orange** unread reply, **Emerald `HO`** hideout, warm **Orange** normal online, and **grayish offline** pills with a direct **`×`** close button.
- Supports up to **24 active trade chats** with multi-column pill wrapping (never capped at 8).

### Pinned HUD, Top Bar & Settings
- Floating Top Bar / Tray is **draggable**, **directly resizable** (drag edge to resize length, cross-edge or corner to scale thickness; double-click corner to reset), supports **Horizontal & true slim Vertical** layouts with **identical thickness** (`90°`-rotated vertical menus/readouts + true vertical up/down opacity slider), live size scaling (`75%–160%`), customizable quick-launch buttons & readouts, **opacity slider**, **collapsible** expanded widgets, and a **slide-up / side-tuck hide chevron** (no HUD chevron menu on compact single-line HUDs unless an expandable widget is pinned).
- **Always-on System Tray Notification Icon** (Windows `Shell_NotifyIconW` + Linux XEmbed) with right-click context menu options (Open, Show/Hide Top Bar, quick tabs, Show in Taskbar Always toggle, Check for Updates, Exit).
- **Show in taskbar always** tick box in **Settings → Top Bar & Tray** (defaults to **unchecked** = taskbar icon appears only while the main Exalted-UI window is open, hiding cleanly into the system tray when closed).
- **Settings → General:** League, Theme (Light/Dark), Stash Scroll (`Ctrl + Wheel`), Minimize (`Taskbar` / `System Tray`), optional **PoE2 Account** connection (`Connect PoE2 Account` / `Waiting for Sign-In · Cancel` / `● Connected · Disconnect`, gated behind a mandatory **Privacy & Security Notice** popup with explicit **I Agree & Connect** + masked **Manual Session Paste** fallback), nested **`Exit Exalted-UI`** inside `Preferences`, Pinned Overlay Widgets, and live-rebindable Keyboard Shortcuts + `Reset Defaults`.
- **Settings → Top Bar & Tray:** Orientation (`Horizontal` / `Vertical`), **Live `Preview` tickbox** (spawns a real standalone 1:1 floating preview bar outside Settings that updates in real time on Linux X11 & Windows Win32 and hides cleanly when unchecked or leaving the tab), Bar Size presets & fine `-`/`+`, Opacity slider, customizable button & readout toggles + presets (`Minimal` / `Trader` / `Full Dock`), `Reset`, and `Show in taskbar always` checkbox — enhanced layout with borderless tonal surfaces, clean 4px grid spacing, concentric radii, and vector checkboxes.
- **Settings → About:** Version, Check/Install Updates, Auto-Update toggle, in-app **Changelog** popup button, **Website**, **Releases**, Bug Report & Feature Request links, and a clickable **Developed and maintained by CanaryBuilds** footer link (kept inside Settings only).
- **Resilient Loading & Error UX:** Dedicated worker isolation (Trade2 vs. Warmup/Wiki vs. Updater vs. Icon pool), proactive GGG rate-limit header pacing, friendly plain-English errors with 1-click **Retry** buttons (never raw JSON or Winsock codes), live **"Taking longer than usual…"** notice after 4 seconds, and modern **skeleton loaders** replacing all hollow diamond/wireframe placeholders.

## 3. Mandatory Documentation, Website, Tutorial & Dual-Changelog Sync Rule

Whenever a change adds, updates, renames, or fixes any user-facing feature, UI layout, setting, shortcut, workflow, or release version, **you MUST keep every documentation and website artifact in sync in the same change/release**:

1. **Dual-Audience Changelogs & Clean Copy:**
   - **`CHANGELOG.md` (GitHub technical changelog):** The **only** technically detailed changelog — document exact subsystems, API/log handling, worker architecture, settings, and bugfix mechanics.
   - **`docs/changelog.html` (Website player changelog) & `assets/user-changelog.md` (In-app Changelog modal):** Both MUST stay **plain, everyday, easy-to-read** release notes for Path of Exile 2 players — highlight what is new, enhanced, or fixed in clear language with zero code jargon, internal identifiers, file paths, or internal workflow buzzwords (never write "anti-slop" in changelogs, docs, or UI copy — just say "enhanced" or describe the improvement plainly).
2. **Website, Tutorial & README Sync:**
   - Update **`docs/tutorial.html`**, **`docs/index.html`**, and **`README.md`** whenever controls, settings, shortcuts, install behavior, or feature descriptions change.
   - Refresh matching **Dark & Light screenshots** under `docs/images/` and `docs/images/light/` whenever UI tabs, overlays, or trade windows visually change.
   - Keep `docs/index.html`, `docs/tutorial.html`, `docs/changelog.html`, `assets/user-changelog.md`, `README.md`, and `CHANGELOG.md` strictly synchronized with the current `Cargo.toml` version (`APP_VERSION` — enforced automatically by `regression_guard_all_features_and_options_preserved`).
3. **Mobile-First Website Hygiene:**
   - Every page under `docs/` (`index.html`, `tutorial.html`, `changelog.html`) MUST stay cleanly usable on mobile viewports (`360px–430px`) with zero horizontal page overflow, unbroken sticky scrolling (never apply `overflow-x: clip` to `html` or `body` — keep it on `main` only), cache-busted `style.css?v=...` links whenever CSS changes, responsive navigation, readable stacked tables/cards, and touch-friendly controls.

## 4. Quality, Performance & Compliance Gates

- **Zero memory reading, zero injection, zero macros** (100% PoE2 ToS compliant).
- **No bloat:** Keep native Rust + Cairo + Pango footprint minimal (no browser engines, no heavy background polling).
- **Verification before commit:**
  - `cargo test --locked` (must stay 100% offline, fast, and pass all regression guards)
  - `cargo clippy --all-targets --locked -- -D warnings`
  - `PKG_CONFIG_ALLOW_CROSS=1 cargo clippy --all-targets --locked --target x86_64-pc-windows-gnu -- -D warnings`
- **Privacy hygiene:** Never commit private hostnames, local usernames, LAN IPs, or secrets.
