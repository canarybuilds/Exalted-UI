# What's New in Exalted-UI

## [0.0.23] - 2027-01-02

### New
- **Unidentified Unique Pricing, True-Base Evaluation & Upgraded Beside-Item Popup:** Copying an unidentified Unique now shows every possible Unique on that base with its price range, chase-drop alerts, and one-click unidentified market search. Price Check now strips socketed rune inflation for true base pricing, combines total resistances, attributes, and effective life automatically, displays confidence, 7-day trend sparklines, one-click Travel/Whisper buttons, and instant Waystone/Tablet safety and juice verdicts right in the beside-item popup — plus supports 10+ game languages.
- **Native Craft Advisor, Greater Runes/Soul Cores & Multi-Build Gear Deltas:** See open Prefix/Suffix slots, item-level tier ceilings, Omen of Whittling trap warnings, and ranked Next Best Craft steps with live expected currency costs right inside Price Check. Switch between up to 16 saved Path of Building 2 builds and loadouts, preview live Life, ES, Resistance, and Weapon DPS differences against your equipped gear (including Ring 1 vs Ring 2), and get instant warnings if an item swap would break your Attribute or Spirit requirements.
- **Alva Ratio Calculator, Flip Scanner, Net Worth 80/20 Portfolio & Enhanced Trade Macros:** Open **Market → Catalog** to access clean whole-number Alva exchange ratios with Gold fees, a live 2/3-step currency flip scanner, and a full **Net Worth** portfolio combining up to 100 listed merchant items with rapid copy-to-scan currency stacks, daily wealth deltas, category breakdowns, and an 80/20 bulk liquidation checklist. Trade whisper cards now support customizable quick replies (including buyer `/leave` and `Sold`), one-click progressive post-trade button morphing, Divine-to-Exalt stack splits, scam tamper alerts, and a persistent completed-trade history log.
- **Interactive Campaign Buffs Navigator & MapWatch Mapping Efficiency:** Open **Notebook → Campaign Buffs** for a per-character checklist of all 27 permanent buffs and irreversible quest choices, live zone layout hints, inventory reminder alerts, and Act Boss elemental resistance warnings. **Dungeons** now tracks MapWatch Mapping Efficiency (auto-pausing while AFK), boss kills, reliable high-level deaths, resettable sessions with Undo, and one-click CSV or Markdown export.
- **Loot Explosion Simulator, Custom Filter Rules, 5-Mode Regex Builder & Pinnacle Boss Cheat Cards:** Simulate realistic 24-item Campaign, Breach, and Pinnacle loot explosions in **Filters → Preview** with clutter-reduction stats and a click-to-inspect Rule bar, sort **Filters → Pricing** by 24-hour or 7-day movers with sparklines, and build multi-condition custom filter rules. Open **Database → Regex** for a five-category stash and vendor regex builder with one-click paste into Path of Exile 2, browse 7 one-click Pinnacle Boss Cheat Cards with live entry-key costs, and view 51 live-priced Amulet anoint tiers alongside clickable best-in-slot Support and Spirit Gem links.

## [0.0.22] - 2027-01-02

### New
- **Live Economy Pricing in Loot Filters (enabled by default + new Pricing tab):** Live league pricing is now turned on by default for every filter template, automatically highlighting valuable currency, omens, runes, tablets, catalysts, fragments, uniques, and chancing bases as league prices move. Open **Filters → Pricing** to adjust Jackpot, Highlight, Low-Value Hide Floor, and Unique cutoffs, toggle categories, refresh live rates, inspect every priced item by tier with one-click Hide/Show pins, and preview smart item prices inside **Filter Preview**.
- **Automatic PoE2 Account Filter Sync + PoE2 Site Helper:** When signed in to your Path of Exile 2 account, Exalted-UI automatically keeps your online filter updated on install, strictness switch, and economy refresh, with a one-click **PoE2 Site** button to copy your compiled filter and jump straight to your Path of Exile 2 Item Filters page.

### Fixed
- **Loot filter load reliability in Path of Exile 2:** Validated every emitted item base against Path of Exile 2's real base-type list and split long live-economy rules into compact blocks so Path of Exile 2 loads your filter cleanly without errors.
- **Linux mouse clickability & controller shortcut visibility:** Fixed Exalted-UI windows and Price Check popups not accepting mouse clicks over Steam Proton or remote streaming (Moonlight/Sunshine), fixed virtual keyboards being misdetected as gamepads, and surfaced controller Price Check shortcuts directly in Settings.

## [0.0.21] - 2026-12-31

### Improved
- **Cleaner Hide & Pin-on-Top header controls:** Replaced the minimize, restore, and close buttons in the top-right corner with a **Hide** button (minimizes Exalted-UI straight to the taskbar) and a **Pin** button right beside it.
- **No longer stuck on top of everything:** By default (Pin off), Exalted-UI stays over Path of Exile 2 while playing, steps cleanly behind your browser or other apps when you switch away, and pops right back up whenever you press a shortcut keystroke or click the taskbar. Click **Pin** anytime to keep it pinned above all windows.

## [0.0.20] - 2026-12-31

### New
- **Smarter Price Checks (Roll Quality, Crafted Potential, Alva Bulk & Mute Seller):** See exact modifier roll tiers and perfection percentages (`P1 · 94%`), preview maxed `Q20 + Runes` weapon/armour potential with a one-click Match Potential search, scroll or drag stat minimum boxes smoothly, check Alva Exchange stack prices with Gold fees and liquidity badges, pin or hide a base in your loot filter in one click, spot multi-listing lowballers, and mute spammy sellers locally.
- **Live Search Watches, Saved Folders & Offline PoB2 Build Import:** Organize saved Market searches into shareable folders, turn on up to 3 rate-safe Live Search Watches that pop up with a one-click Hideout teleport when a new match appears, and paste any Path of Building 2 code to load your equipped gear, check missing resistances, and shop instant slot upgrades.
- **Upgraded Loot Filters (Chancing Hunter, Split Mechanics, Diff/Undo, Voice Callouts & Cloud Sync):** Search filter rules and filter to modified settings with per-row Undo, automatically keep your installed filter synced when league prices shift, highlight profitable Chancing bases with live unique previews, tune Ritual/Delirium/Breach/Expedition separately, pick from all 7 defense combinations or Sync from Build, test drop sounds (including Voice Callouts), sync to PoE2 Cloud when signed in, and optionally bind a quick strictness-cycle shortcut.
- **Dungeons Net Div/Hr, Stash Cell Highlight & Gamepad Popup Controls:** Subtract map entry costs and filter to Liquid Div/Hr in Live Runs, value your listed merchant tabs in one click, paste saved stash regexes straight into PoE2, see a click-through box highlighting the exact `12×12` or `24×24 Quad` stash slot when selling an item, and navigate the beside-item Price Check popup directly with controller `A/X/B/D-Pad`.

## [0.0.19] - 2026-12-30

### New
- **Built-in PoE2 Loot Filter System (new Filters tab with one-click install):** Create, customize, preview, and install Path of Exile 2 loot filters directly inside Exalted-UI without opening a browser or hunting for game folders.
- **5 predesigned templates + build focus & saved copies:** Start immediately with Campaign & Leveling, Early Waystones, Endgame Mapper, Uber Juice & Speed, or Self-Found & Crafter, optionally tailor drops to your Armor/Evasion/ES defense and weapon type, duplicate any preset into your own saved filter, or import an existing filter from your PoE2 folder to add quick show/hide pins on top.
- **Simple customization, 6 visual themes & live ground preview:** Adjust Gold cutoffs, Currency tiers, automatic live league economy highlighting, Runes & Soul Cores, Omens/Emotions/Catalysts, Waystone minimum tiers, Tier 3+ unidentified rares, Salvage socket/quality gear, Uncut Gem levels, and pinned items using clean toggles — pick from 6 built-in visual themes and built-in PoE2 drop sounds, test any item copied in-game, and install in one click on Windows (including OneDrive Documents) or Linux Steam Proton.

## [0.0.18] - 2026-12-27

### New
- **Clickable in-app wiki links across Database and Marketplace:** Recognized skills, mechanics, keystones, runes, soul cores, crafting currencies, bosses, and item bases inside both Database descriptions and Market / Price Check item modifiers are now clickable right inside Exalted-UI. Clicking any linked word opens its Database entry immediately with Back, Forward, breadcrumb history, and a one-click Back to Market / Back to Price Check button.
- **Complete 298-entry offline PoE2 Database & Inspect tools:** Browse and search Uniques, Gems & Skills, PoE2 Mechanics, Runes & Soul Cores, Omens/Catalysts/Essences/Emotions, 21 Amulet Anoint recipes, Ascendancies & Keystones, Quests, Permanent Campaign Rewards, Bosses, and Item Bases with instant acronym and reverse-stat lookup — plus a Build-Archetype Waystone Safety Checker and one-click Stash & Vendor Search Regex generator inside Database -> Inspect.
- **Better-than-Trade Market filtering, sorting & price-fixer guard:** Type quick shorthand queries directly in Market Search, use All / Exclude / Count / Weighted stat modes and one-click Smart Presets (Effective Life, Elemental Resistance, All + Chaos Res, MS+Res Boots, Caster Gems), cap item requirements to your character level, collapse duplicate sellers, spot suspicious Low outlier bait listings automatically, and re-sort results instantaneously by Best Value, Score, normalized Exalt Price, DPS, Defense, or Newest without extra server requests.

### Fixed
- **Fixed Market & Price Check returning zero matches on normal rare items:** Fixed a bug where Life Regeneration modifiers queried Rage Regeneration instead of Life Regeneration, fixed percentage Life Regen and specific Skill Level modifiers being misread, fixed local vs global Armour/Evasion/ES/Weapon stat lookups, stopped caching zero-result or failed searches, and added one-click Broaden search / Loosen filters / Try Base recovery buttons.
- **Fixed Database searches sometimes showing no results or stalling:** Moved Database lookups to a dedicated background worker so startup tasks never block searches, prevented failed wiki queries from being cached as empty, added missing normal base items and automatic rare-base extraction, fixed 1-2 letter typing glitches and scroll resets, and added resilient live wiki + Trade2 catalog fallbacks.

## [0.0.17] - 2026-12-25

### Fixed
- **Path of Exile 2 sign-in now works reliably with Steam and all login methods:** Fixed a bug where connecting your Path of Exile 2 account via Steam (or Epic, PlayStation, Xbox, or email) left the temporary browser open and stayed stuck on Connect PoE2. Sign-in now detects your account immediately across all login providers, closes the temporary browser automatically, and brings you right back to Exalted-UI connected.

### Improved
- **Unmistakable rarity header in Price Check:** The entire Price Check item title block now tints clearly to match the item's rarity (gold for Rare, blue for Magic, copper-orange for Unique, teal for Gems) so you can tell rarity at a single glance in both Dark and Light modes.
- **Top-level item filters:** Moved the item level, corrupted, currency, quality, and rune slot controls right to the top of Price Check for immediate visibility.
- **Click-to-type stat minimums:** Click directly on any stat filter's minimum value box to type an exact number (and press Enter to search) instead of relying only on the minus and plus buttons.

## [0.0.16] - 2026-12-25

### Fixed
- **Click the Floating Top Bar to open the menu right away:** Restored the compact clickable Exalted-UI top bar by default (and automatically re-enabled it for anyone upgrading from v0.0.15) so clicking the top bar immediately opens the main menu instead of needing to click from the taskbar, while keeping pinned XP, timer, notes, and rewards info hidden until you choose to pin them.

## [0.0.15] - 2026-12-25

### New
- **Complete Aperture Interface Redesign:** Exalted-UI now features a modern left sidebar navigation tree (Market, Database, Dungeons, Notebook, and Settings) with crisp icons that collapse cleanly into an icon-only rail when you want a smaller window, freeing up vertical space by removing the old top tab bars.
- **Visual Dark & Light Themes + 7 Accent Colors:** Open Settings -> Customisations to switch between Dark and Light modes using visual preview cards and personalize the app with 7 accent colors (Blue, Champagne, Violet, Rose, Amber, Emerald, and Graphite).
- **Complete PoE2 Database (Items, Gems, Quests, Bosses & Campaign Rewards):** Database now opens immediately ready to browse and search across Uniques, Gems & Skills, Quests, Bosses, and permanent Campaign Rewards with color-coded badges, a side detail panel, full quest walkthroughs, and one-click Shop Market -> buttons on tradeable items.
- **Spacious 1-Column Price Check & Live Dungeon Monitor:** Price Check now merges cleanly under Market with an uncluttered full-width estimate card, 7-day price trend sparkline, inline Q20% and Rune Slot simulators, and readable full-word filters with zero cut-off labels. Live Dungeons features a clean focal timer, reversible Undo Discard banner, and streamlined 1-row loot logging.

### Improved
- **Clean Window Defaults & Unpinned Floating Top Bar:** Existing installations automatically upgrade to the spacious 960x620 layout with the expanded sidebar visible and the floating top bar hidden by default until you choose to pin or preview it in Settings -> Customisations.
- **Streamlined Trade Actions:** Removed the unused Copy PM button from Market and Price Check in favor of direct Travel and Whisper actions.

## [0.0.14] - 2026-12-24

### New
- **Official PoE2 Trade Status menu across Price Check & Market:** Pick any of Path of Exile 2's 5 official trade status filters right from a single pop-up menu in Price Check, Market Search, Advanced Filters, and Market Results: Instant Buyout and In Person (default), Instant Buyout only, In Person (Online in League), In Person (Online), or Any (including offline sellers). Switching modes keeps your recent searches cached for fast back-and-forth checks, carries straight over when you click Shop Market ->, and saves cleanly with your Saved Searches.
- **Smart Market sorting & multi-stat combinations:** Click the new Sort menu on Market Results to sort by Lowest or Highest Price, Newest, Best Value, DPS/pDPS/eDPS, Armour, Evasion, Energy Shield, Item Level, or any of your active search stats in one click. Looking for the strongest Strength + Fire Resistance upgrade? Search any of the 4,053+ PoE2 stats right inside the Sort menu, combine multiple stats with 1x / 2x / 3x priority weights (or pick a one-click Quick Combo), and see live score and value-per-Divine readouts directly on each listing row and in the item detail panel. Compatible sorts re-rank instantly without extra server requests, and custom sorts save cleanly with your Saved Searches.
- **One-click Hideout travel for Instant Buyout items:** Instant Buyout (Merchant Tab) listings in both Price Check and Market Results now include a direct Hideout button (plus Travel to Hideout in the item detail panel) so you can teleport straight to offline or online sellers' hideouts without opening a web browser. If an item is in high demand, clicking Teleport Anyway confirms travel just like the official trade site, and older anonymous search results automatically refresh that individual listing when needed.
- **Optional PoE2 Account connection with full privacy protection:** Connect your Path of Exile 2 account anytime in Settings -> General (100% optional — normal Price Checks and Market Searches continue to work anonymously without signing in). Clicking Connect PoE2 Account always shows a clear Privacy & Security Notice first before opening a temporary official pathofexile.com sign-in window that verifies your account live and closes right after login (with a masked Manual Session Paste option for minimal setups, encrypted local-only storage, and one-click Disconnect). Clicking Hideout before connecting brings you straight to Settings -> General and returns you to your item once connected.

### Fixed
- **Accurate online dots & Hideout buttons on In-Person listings:** Replaced the old Online Only toggle (which could wrongly hide offline Merchant's Tab buyouts) with the official Trade Status selector, fixed offline in-person sellers showing as online under Any status, and ensured Hideout buttons appear strictly on real Instant Buyout listings.

### Improved
- **Website link in About & cleaner window footer:** Added a quick Website button and clickable CanaryBuilds maintainer link inside Settings -> About, moved Exit Exalted-UI cleanly inside the Preferences section of Settings -> General instead of showing an Exit button in the bottom corner of every tab, and added cryptographic GitHub build provenance verification on official release downloads.

## [0.0.13] - 2026-12-23

### Fixed
- **Windows Restart to apply update now installs cleanly:** Fixed a Windows installer bug where clicking Restart to apply update closed the app without running the update. The app now hands off immediately to the installer, safely finishes upgrading even from older versions (v0.0.11 and v0.0.12), and includes a Windows permission fallback.
- **Exact Unique rolls & missing belt mods in Price Check:** Unique price checks now auto-filter using your exact rolled values (so a 30% / 30% Ingenuity searches 30% / 30% instead of loosening to 27%), and belt Charm Slots, negative Charm Charge rolls, and other plural or tagged Path of Exile 2 modifiers now appear properly in the stat filter list instead of getting skipped.
- **First-session Market Search & early Price Check accuracy:** Fixed a fresh-install bug where the first session could fall back to broad keyword searches for Uniques or miss Unique roll filters if you price-checked right after opening the app.
- **Short Top Bar overflow with pinned info:** Resizing the Top Bar short with extra pinned readouts enabled now keeps all buttons and stats cleanly inside the bar without spilling past the border in both Horizontal and Vertical layouts.

### Improved
- **One-click Currency filter in Price Check & Market Search:** Pick Any, Divine, Exalted, or Chaos right on the Price Check filter row or beside Max Price in Market Search — even without typing a max price — so you can view Divine-only listings in a single click.
- **Always-visible stat minimums & 1-point stepping:** Each stat filter row in Price Check now pins its minimum value (such as >=30) cleanly on the right so long mod names never cut it off, and the minus/plus buttons step by 1 on small-range rolls.
- **Cleaner Settings -> General:** Removed the redundant Currency display toggle (defaulting sub-Divine estimates cleanly to Exalted Orbs) for a tidier two-row preferences layout.

## [0.0.12] - 2026-12-23

### Improved
- **More accurate prices & stronger price-fixer protection:** Collapsed duplicate spam listings per seller account on both Price Check and Market Search, prioritized verified Instant Buyout listings in price estimates, locked exact Unique names in Market Search to the Unique item itself, defaulted clean uncorrupted items in Price Check to uncorrupted-only, auto-checked key positive rolls on Unique items, fixed Exalted/Divine sorting and high-tier currency valuations, and clearly labeled the active league and unrolled base floor in Price Check.
- **Smarter rate-limit protection:** One shared traffic limiter now paces all searches, icon lookups, and startup data across Path of Exile 2's short and long limits, skips superseded rapid filter clicks, keeps recent searches cached for 2 minutes, remembers active cooldowns even after restarting, and shows clear minutes-and-seconds countdowns without retrying early.
- **Plain-English in-app changelogs:** Settings -> About -> Changelog now shows the same easy-to-read player release notes as the website.

### Fixed
- **Windows spinning loading cursor after install or update:** Launching Exalted-UI on Windows now clears the round loading cursor right away, keeps a clean arrow pointer over all overlay windows, prevents background overlay stalls, locks text rendering to Windows' fast built-in font system, unpacks installer updates faster, and shows a compact automatic progress bar during in-app updates.
- **Restart to apply update now relaunches reliably:** Fixed a bug where clicking Restart to apply update closed the app without starting the updated version, and automatically shows the app back on screen with an updated version banner once it restarts.
- **Settings -> About version display:** Fixed About showing an older release version when your installed copy was already up to date or newer.

## [0.0.11] - 2026-12-23

### New
- **One-click Shop Market in Price tab:** Click Shop Market -> right from any Price Check to jump straight into the Market tab and start a live search with your checked item and active filters (stats, minimum rolls, item level, sockets, DPS, corrupted, and online status) already filled in.
- **Real-time standalone Preview tickbox:** Tick Preview in Settings -> Top Bar & Tray to keep your real floating bar visible right where it sits on screen while you customize it — every layout, size, opacity, button, and theme tweak updates live in front of you.

### Improved
- **True slim Vertical Top Bar:** The Vertical layout is now just as slim as the Horizontal bar instead of a wide box. Everything flows cleanly from bottom to top — drag handle and orb at the bottom, buttons and live stats reading upward, a real up-and-down vertical transparency slider, Menu, and a right-facing hide chevron at the top that tucks neatly into the right edge of your screen.
- **Enhanced Top Bar & Tray settings layout:** Cleaner spacing, crisp drawn checkboxes, calmer borderless sections, and sharper vector controls in both Dark and Light themes.

## [0.0.10] - 2026-12-22

### New
- **Resizable & customizable Top Bar:** Drag any edge or corner of the floating bar to resize it, or open Settings -> Top Bar & Tray to switch between Horizontal and Vertical layouts, pick size presets, adjust opacity, and choose exactly which buttons and readouts appear.
- **Always-on system tray icon & taskbar option:** Exalted-UI stays cleanly in your system tray while running with right-click shortcuts to open tabs, toggle the top bar, check for updates, or exit. By default, the taskbar entry only shows while the window is open — tick Show in taskbar always in Settings if you prefer it pinned.
- **Party & Friend requests inside Trade Chat:** When a player you're trading with sends a party invite or friend request, a highlighted banner appears right inside their chat history, and their minimized pill turns Purple (PARTY) or Cyan (FRIEND) so you can tell it apart from normal replies at a glance.
- **Granted skills, large artwork & History tab in Info:** Armours, gloves, boots, and weapons now display their granted skills and base defences beside large item artwork, and your search & inspect history has its own dedicated History tab.
- **In-app Changelog viewer & smooth skeleton loaders:** Click Changelog in Settings -> About to read release notes right inside the overlay, with smooth animated loaders and a clear "Taking longer than usual..." notice if game servers are slow.

### Improved
- **Trade chat starts open in warm Trade Orange:** Trade windows now open and stay open until you minimize them, styled in warm orange with clearly visible unread badges both in the open header and on glowing orange minimized pills.

### Fixed
- **No more rate-limit errors, long stalls, or missing currency icons:** Searches pace requests automatically, never wait behind background updates, retry smoothly on server hiccups with a one-click Retry button, and load missing icons like Divine Orbs reliably.

## [0.0.9] - 2026-12-22

### New
- **Up to 24 active trade chats:** Minimized chat pills wrap neatly into extra columns instead of dropping older trades after 8.
- **One-click offline dismissal:** Sellers who go offline turn muted gray and show a direct x button on their minimized pill so you can close them without reopening.

### Fixed
- **Live offline detection:** Correctly catches Path of Exile 2's offline whisper notices right away.

## [0.0.8] - 2026-12-22

### New
- **Search-engine Info tab:** Search any single word or PoE2 shorthand like spirit, ms, es, crit, or fire ring to discover uniques, gems, skills, bosses, and quests with match highlights and one-click Shop Market handoff.

### Fixed
- **Clean trade whispers:** Fixed a bug where sending multiple whispers could stack previous player names in PoE2 chat.

## [0.0.7] - 2026-12-22

### New
- **Real text editor for My Notes:** Full arrow-key navigation, Shift selection, copy/paste, undo/redo, and drag selection saved directly to your drive.
- **Richer Gem & Skill cards:** Shows uncut gem level, Support tier, character requirements, Spirit cost, tags, and where granted skills come from.
- **Single-instance protection & clean installs:** Prevents duplicate copies from running and cleanly replaces old files on reinstall while keeping your settings and notes safe.

### Fixed
- **Overlay blocks clicks to the game:** Clicking inside Exalted-UI no longer clicks items or the ground behind it, and Ctrl + A works in every search and text field.

## [0.0.6] - 2026-12-22

### Improved
- **Minimalist Market home:** Focused the Market screen on a clean search bar and core options, tucking deep stats and modifiers neatly under Advanced Filters.
- **Clear shortcut hints:** Added full-width shortcut reminder bars on Price and Info tabs so you always know which key checks hovered items.

## [0.0.5] - 2026-12-22

### New
- **Silent background updates:** Downloads and verifies new versions quietly while you play, then shows a small refresh icon to restart whenever you're ready.

### Fixed
- **Full Market & Price results:** Switched default searches to include Merchant's Tab Instant Buyout listings alongside online sellers so popular uniques return full results.

## [0.0.4] - 2026-12-22

### New
- **Custom shortcuts in Settings:** Click any shortcut in Settings -> General to rebind it live with no restart, unbind with Backspace, or restore defaults in one click.

## [0.0.3] - 2026-12-21

### Fixed
- **Windows live searches:** Fixed a secure connection error that prevented Price Check, Market, and Info lookups from loading on Windows.

## [0.0.2] - 2026-12-21

### New
- **Windows installer & auto-updates:** Added a one-click Windows setup installer, Online Only toggles with green/gray dots, and a smooth HUD transparency slider.

### Improved
- **PoE2 Trade item layout:** Placed tall item artwork cleanly on the left side of stats and modifiers just like the official trade site.

### Fixed
- **Windows hotkeys & clean window launch:** Improved Ctrl + D reliability on Windows, hid the background command window, and fixed missing item artwork.

## [0.0.1] - 2026-12-21

### New
- **First open-source release:** Instant Price Checks with 7-day trends & Augment Simulator, browser-free Market Search, Info & Waystone Checker, automatic Dungeon Run Tracker & Rankings, Trade-only Chat windows, Campaign Rewards checklist, Notes, Dark/Light themes, and native Controller support for Linux and Windows.
