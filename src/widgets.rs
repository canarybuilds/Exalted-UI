use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use crate::config::{config_dir, ensure_dirs};
use crate::map_check::ModSeverity;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HotkeyAction {
    PriceCheck,
    MarketSearch,
    ItemInfo,
    ToggleMenu,
    GearCompare,
    SaveEquipped,
    RunToggle,
    RunEnd,
}

impl HotkeyAction {
    pub const ALL: [HotkeyAction; 8] = [
        Self::PriceCheck,
        Self::MarketSearch,
        Self::ItemInfo,
        Self::ToggleMenu,
        Self::GearCompare,
        Self::SaveEquipped,
        Self::RunToggle,
        Self::RunEnd,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::PriceCheck => "Price Check",
            Self::MarketSearch => "Market Search",
            Self::ItemInfo => "Item & Map Info",
            Self::ToggleMenu => "Open / Hide Menu",
            Self::GearCompare => "Gear Compare",
            Self::SaveEquipped => "Save Equipped",
            Self::RunToggle => "Run Start / Pause",
            Self::RunEnd => "End & Save Run",
        }
    }

    pub fn controller_label(self) -> &'static str {
        match self {
            Self::PriceCheck => "LB + D-Pad ↑",
            Self::MarketSearch => "LB + D-Pad ↓",
            Self::ItemInfo => "LB + D-Pad →",
            Self::ToggleMenu => "LB + Menu",
            Self::GearCompare => "Hold L3",
            Self::SaveEquipped => "LB + Hold L3",
            Self::RunToggle => "LB + D-Pad ←",
            Self::RunEnd => "LB + View",
        }
    }

    pub fn controller_alt_label(self) -> Option<&'static str> {
        match self {
            Self::PriceCheck => Some("RB + Hold L3"),
            _ => None,
        }
    }
}

/// Cross-platform user-configurable keyboard shortcut (empty `key` means unbound/disabled).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyBinding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

impl KeyBinding {
    pub fn new(ctrl: bool, alt: bool, shift: bool, key: &str) -> Self {
        Self {
            ctrl,
            alt,
            shift,
            key: key.to_string(),
        }
    }

    pub fn disabled() -> Self {
        Self::default()
    }

    pub fn is_unbound(&self) -> bool {
        self.key.trim().is_empty()
    }

    /// True if this binding is safe as a global game overlay hotkey (won't hijack plain typing/skills).
    pub fn is_safe_global_hotkey(&self) -> bool {
        let k = self.key.trim();
        if k.is_empty() {
            return true;
        }
        let is_fn_or_nav = matches!(
            k,
            "F1" | "F2"
                | "F3"
                | "F4"
                | "F5"
                | "F6"
                | "F7"
                | "F8"
                | "F9"
                | "F10"
                | "F11"
                | "F12"
                | "Insert"
                | "Home"
                | "End"
                | "PageUp"
                | "PageDown"
        );
        if is_fn_or_nav {
            return true;
        }
        if k.eq_ignore_ascii_case("Space") || k.eq_ignore_ascii_case("Tab") {
            return self.ctrl || self.alt || self.shift;
        }
        self.ctrl || self.alt
    }

    pub fn matches(&self, ctrl: bool, alt: bool, shift: bool, key: &str) -> bool {
        if self.key.is_empty() {
            return false;
        }
        self.ctrl == ctrl
            && self.alt == alt
            && self.shift == shift
            && self.key.eq_ignore_ascii_case(key)
    }

    pub fn display_label(&self) -> String {
        let k = self.key.trim();
        if k.is_empty() {
            return "Unbound".to_string();
        }
        let nice_key = match k {
            "Backtick" => "`",
            "Minus" => "-",
            "Equal" => "=",
            "BracketLeft" => "[",
            "BracketRight" => "]",
            "Semicolon" => ";",
            "Quote" => "'",
            "Comma" => ",",
            "Period" => ".",
            "Slash" => "/",
            "Backslash" => "\\",
            "PageUp" => "PgUp",
            "PageDown" => "PgDn",
            "Insert" => "Ins",
            other => other,
        };
        let mut parts: Vec<&str> = Vec::with_capacity(4);
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(nice_key);
        parts.join("+")
    }
}

/// Type alias matching external callers expecting `HotkeyBinding`.
pub type HotkeyBinding = KeyBinding;

/// All customizable global keyboard shortcuts (saved in `widgets.json` and hot-reloaded live).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomHotkeys {
    pub price_check: KeyBinding,
    pub market_search: KeyBinding,
    pub item_info: KeyBinding,
    pub toggle_menu: KeyBinding,
    pub gear_compare: KeyBinding,
    pub save_equipped: KeyBinding,
    pub run_toggle: KeyBinding,
    pub run_end: KeyBinding,
    /// Optional global shortcut to cycle loot filter strictness (default `None` / unbound).
    #[serde(default)]
    pub cycle_filter_strictness: Option<HotkeyBinding>,
}

impl Default for CustomHotkeys {
    fn default() -> Self {
        Self {
            price_check: KeyBinding::new(true, false, false, "D"),
            market_search: KeyBinding::new(true, false, false, "S"),
            item_info: KeyBinding::new(true, false, false, "W"),
            toggle_menu: KeyBinding::new(false, false, true, "Space"),
            gear_compare: KeyBinding::new(false, false, false, "F9"),
            save_equipped: KeyBinding::new(false, false, false, "F10"),
            run_toggle: KeyBinding::new(false, false, false, "F7"),
            run_end: KeyBinding::new(false, false, false, "F8"),
            cycle_filter_strictness: None,
        }
    }
}

impl CustomHotkeys {
    pub fn get(&self, action: HotkeyAction) -> &KeyBinding {
        match action {
            HotkeyAction::PriceCheck => &self.price_check,
            HotkeyAction::MarketSearch => &self.market_search,
            HotkeyAction::ItemInfo => &self.item_info,
            HotkeyAction::ToggleMenu => &self.toggle_menu,
            HotkeyAction::GearCompare => &self.gear_compare,
            HotkeyAction::SaveEquipped => &self.save_equipped,
            HotkeyAction::RunToggle => &self.run_toggle,
            HotkeyAction::RunEnd => &self.run_end,
        }
    }

    pub fn set(&mut self, action: HotkeyAction, binding: KeyBinding) {
        match action {
            HotkeyAction::PriceCheck => self.price_check = binding,
            HotkeyAction::MarketSearch => self.market_search = binding,
            HotkeyAction::ItemInfo => self.item_info = binding,
            HotkeyAction::ToggleMenu => self.toggle_menu = binding,
            HotkeyAction::GearCompare => self.gear_compare = binding,
            HotkeyAction::SaveEquipped => self.save_equipped = binding,
            HotkeyAction::RunToggle => self.run_toggle = binding,
            HotkeyAction::RunEnd => self.run_end = binding,
        }
    }

    pub fn find_conflict(&self, action: HotkeyAction, candidate: &KeyBinding) -> Option<HotkeyAction> {
        if candidate.is_unbound() {
            return None;
        }
        HotkeyAction::ALL.into_iter().find(|&other| {
            other != action
                && self
                    .get(other)
                    .matches(candidate.ctrl, candidate.alt, candidate.shift, &candidate.key)
        })
    }

    pub fn match_action(
        &self,
        ctrl: bool,
        alt: bool,
        shift: bool,
        key: &str,
    ) -> Option<HotkeyAction> {
        HotkeyAction::ALL
            .into_iter()
            .find(|&act| self.get(act).matches(ctrl, alt, shift, key))
    }

    #[allow(dead_code)]
    pub fn matches_cycle_filter_strictness(
        &self,
        ctrl: bool,
        alt: bool,
        shift: bool,
        key: &str,
    ) -> bool {
        self.cycle_filter_strictness
            .as_ref()
            .is_some_and(|kb| kb.matches(ctrl, alt, shift, key))
    }
}

/// Named PoE2 stash/vendor search regex preset (`< 246` chars to fit in-game search bar).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedStashRegex {
    pub name: String,
    pub regex: String,
}

pub fn default_saved_regexes() -> Vec<SavedStashRegex> {
    vec![
        SavedStashRegex {
            name: "Safe Waystones".to_string(),
            regex: r#"!"max.*res|penetr|cannot (leech|regen)|elemental weakness|reflect|crit.*bonus""#.to_string(),
        },
        SavedStashRegex {
            name: "High Quant/Rarity".to_string(),
            regex: r#""item rarity: \+([6-9]\d|\d{3})%|item quantity: \+([2-9]\d|\d{3})%""#.to_string(),
        },
        SavedStashRegex {
            name: "T14-16 Waystones".to_string(),
            regex: r#""waystone tier: (1[4-6])""#.to_string(),
        },
        SavedStashRegex {
            name: "Socket/Quality Salvage".to_string(),
            regex: r#""sockets:|quality: \+(1[0-9]|2\d)%""#.to_string(),
        },
    ]
}

/// Hard cap on simultaneously enabled rate-limit-safe live search watches.
#[allow(dead_code)]
pub const MAX_LIVE_SEARCH_WATCHES: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveSearchWatch {
    pub id: String,
    pub label: String,
    pub query: SavedMarketSearch,
    pub enabled: bool,
    #[serde(default)]
    pub last_seen_ids: Vec<String>,
    #[serde(default)]
    pub hit_count: u32,
    #[serde(default)]
    pub last_checked_epoch_s: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StashSearchPreset {
    pub name: String,
    pub query: String,
}

/// User-customizable 1-click trade whisper / chat command macro (`1 click = 1 server action` ToS-safe).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TradeQuickMacro {
    pub label: String,
    pub template: String,
    pub auto_dismiss: bool,
    pub is_command: bool,
}

impl TradeQuickMacro {
    pub fn new(label: &str, template: &str, auto_dismiss: bool, is_command: bool) -> Self {
        Self {
            label: label.to_string(),
            template: template.to_string(),
            auto_dismiss,
            is_command,
        }
    }

    /// Expand `{player}`, `{item}`, and `{price}` placeholders for a live trade deal (`<1 µs`).
    #[allow(dead_code)]
    pub fn expand_template(&self, player: &str, item: &str, price: &str) -> String {
        self.template
            .replace("{player}", player.trim())
            .replace("{item}", item.trim())
            .replace("{price}", price.trim())
    }
}

/// Default incoming-whisper (Selling) quick-reply macros (`Wait`, `Sold`, `Still?`, `Thanks`).
pub fn default_selling_quick_macros() -> Vec<TradeQuickMacro> {
    vec![
        TradeQuickMacro::new("Wait", "1m, in map!", false, false),
        TradeQuickMacro::new("Sold", "Sold, sorry!", true, false),
        TradeQuickMacro::new("Still?", "Still interested in {item} ({price})?", false, false),
        TradeQuickMacro::new("Thanks", "Thanks, GL!", false, false),
    ]
}

/// Default outgoing-whisper (Buying) quick-action macros (`Hideout`, `Trade`, `Thanks`, `Leave`).
pub fn default_buying_quick_macros() -> Vec<TradeQuickMacro> {
    vec![
        TradeQuickMacro::new("Hideout", "/hideout {player}", false, true),
        TradeQuickMacro::new("Trade", "/tradewith {player}", false, true),
        TradeQuickMacro::new("Thanks", "Thanks, GL!", false, false),
        TradeQuickMacro::new("Leave", "/leave", true, true),
    ]
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemHistoryEntry {
    pub title: String,
    pub base_type: String,
    pub rarity: String,
    pub slot: String,
    pub summary: String,
    pub timestamp: String,
    pub raw_text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct InfoDbHistoryEntry {
    pub query: String,
    pub filter_id: String,
    pub label: String,
    pub summary: String,
    pub timestamp: String,
    /// Optional exact entry kind (`"Unique"`, `"Skill"`, `"Quest"`, `"Boss"`, `"Reward"`, `"Item"`).
    pub entry_kind: String,
    /// Optional exact page / entry identifier for 1-click reopening.
    pub entry_id: String,
}

pub type SavedCustomStat = (String, String, String, Option<f64>, Option<f64>);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedMarketSearch {
    pub label: String,
    pub timestamp: String,
    pub name_query: String,
    pub category_id: String,
    pub rarity: String,
    pub max_price: Option<f64>,
    pub max_price_currency: String,
    pub use_my_level: bool,
    pub max_req_level: Option<u32>,
    pub min_ilvl: Option<u32>,
    pub min_sockets: Option<u32>,
    pub min_dps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_pdps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_edps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_aps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_crit: Option<f64>,
    pub min_armour: Option<u32>,
    pub min_evasion: Option<u32>,
    pub min_es: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_block: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_spirit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_str: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_dex: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_int: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_open_prefixes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_open_suffixes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed_age_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapse_by_account: Option<bool>,
    pub instant_buyout_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_id: Option<String>,
    pub sort_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_spec: Option<crate::trade::MarketSort>,
    pub active_stats: Vec<(String, f64)>,
    pub custom_stats: Vec<SavedCustomStat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_stats: Vec<SavedCustomStat>,
}

impl SavedMarketSearch {
    #[allow(dead_code)]
    pub fn resolved_sort(&self) -> crate::trade::MarketSort {
        self.sort_spec
            .clone()
            .unwrap_or_else(|| crate::trade::MarketSort::from_id(&self.sort_id))
    }

    #[allow(dead_code)]
    pub fn resolved_status(&self) -> crate::trade::MarketStatusFilter {
        self.status_id
            .as_deref()
            .and_then(crate::trade::MarketStatusFilter::from_trade2_option)
            .unwrap_or(if self.instant_buyout_only {
                crate::trade::MarketStatusFilter::InstantBuyout
            } else {
                crate::trade::MarketStatusFilter::Available
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HudOrientation {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HudBarButtonKind {
    Brand,
    LeagueRate,
    Price,
    Info,
    Market,
    Runs,
    Notes,
    Settings,
    Menu,
    OpacitySlider,
    HideButton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HudBarPreset {
    Minimal,
    Trader,
    FullDock,
}

/// Customizable elements & shortcut buttons displayed on the floating Top Bar / HUD Tray.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudBarButtons {
    pub show_brand: bool,
    pub show_league_rate: bool,
    pub show_price_btn: bool,
    pub show_info_btn: bool,
    pub show_market_btn: bool,
    pub show_runs_btn: bool,
    pub show_notes_btn: bool,
    pub show_settings_btn: bool,
    pub show_menu_btn: bool,
    pub show_opacity_slider: bool,
    pub show_hide_btn: bool,
}

impl Default for HudBarButtons {
    fn default() -> Self {
        Self {
            show_brand: true,
            show_league_rate: false,
            show_price_btn: false,
            show_info_btn: false,
            show_market_btn: false,
            show_runs_btn: false,
            show_notes_btn: false,
            show_settings_btn: false,
            show_menu_btn: true,
            show_opacity_slider: true,
            show_hide_btn: true,
        }
    }
}

impl HudBarButtons {
    pub fn toggle(&mut self, kind: HudBarButtonKind) -> bool {
        let field = match kind {
            HudBarButtonKind::Brand => &mut self.show_brand,
            HudBarButtonKind::LeagueRate => &mut self.show_league_rate,
            HudBarButtonKind::Price => &mut self.show_price_btn,
            HudBarButtonKind::Info => &mut self.show_info_btn,
            HudBarButtonKind::Market => &mut self.show_market_btn,
            HudBarButtonKind::Runs => &mut self.show_runs_btn,
            HudBarButtonKind::Notes => &mut self.show_notes_btn,
            HudBarButtonKind::Settings => &mut self.show_settings_btn,
            HudBarButtonKind::Menu => &mut self.show_menu_btn,
            HudBarButtonKind::OpacitySlider => &mut self.show_opacity_slider,
            HudBarButtonKind::HideButton => &mut self.show_hide_btn,
        };
        *field = !*field;
        *field
    }
}

/// Persistent state for Exalted-UI widgets (saved at `~/.config/exalted-ui/widgets.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsConfig {
    /// Trade league for Price Check & Economy cache (auto-synced or editable in Settings).
    pub trade_league: String,
    /// Preferred core currency for prices: "exalted" or "chaos"
    pub core_currency: String,
    /// Enable `Ctrl + Mouse Wheel` stash tab scrolling
    pub stash_scroll_enabled: bool,
    /// Enable floating trade-only deal tracker window for incoming/outgoing trade whispers
    pub trade_whisper_enabled: bool,
    /// Show smart inline economy/evaluated prices next to identified tradeable item names (enabled by default)
    #[serde(default = "default_true")]
    pub show_inline_item_prices: bool,
    /// Appearance mode: `true` = Dark mode (default), `false` = Light mode
    pub dark_mode: bool,
    /// Selected Aperture accent preset (Blue, Champagne, Violet, Rose, Amber/Orange, Emerald, Graphite/Slate)
    #[serde(default)]
    pub accent: crate::theme::ThemeAccent,
    /// When true, left navigation sidebar collapses into a slim icon-only rail
    #[serde(default)]
    pub sidebar_collapsed: bool,
    /// Tracks UI layout migrations (2 = v0.0.15 Aperture 960x620 sidebar redesign)
    #[serde(default)]
    pub ui_layout_version: u32,
    /// Automatically check and install verified updates on startup (toggleable in Settings -> About)
    pub auto_update_enabled: bool,
    /// When true, hiding Exalted-UI minimizes it into the system tray instead of keeping a taskbar entry
    pub minimize_to_tray: bool,
    /// When true, always keep Exalted-UI visible in the taskbar even when the main window is hidden (default: false = only show in taskbar while window is open)
    pub show_in_taskbar_always: bool,
    /// When true, keep Exalted-UI pinned on top of all windows; when false (default), stay above Path of Exile 2 only and drop behind other apps until popped up by a hotkey
    #[serde(default)]
    pub pin_on_top: bool,
    /// User-customizable global keyboard shortcuts (hot-reloaded live with zero restart)
    pub hotkeys: CustomHotkeys,
    /// Show clickable floating launcher bar at the top of PoE2 (no keyboard needed!)
    pub floating_tab_enabled: bool,
    /// When true, the minimized bar slides up leaving only a small clickable chevron sticking out
    pub floating_bar_hidden: bool,
    /// When true, pinned HUD widgets (XP, Timer, Notes, Rewards) are collapsed until expanded again
    pub pinned_hud_collapsed: bool,
    /// Remembered interactive Dashboard window size & position (resizable and draggable!)
    pub window_width: i32,
    pub window_height: i32,
    pub window_pos_x: Option<i32>,
    pub window_pos_y: Option<i32>,
    /// Remembered minimized floating bar / pinned HUD screen position (draggable!)
    pub hud_pos_x: Option<i32>,
    pub hud_pos_y: Option<i32>,
    /// Pinned HUD background transparency (0.20 = very transparent .. 1.00 = opaque)
    pub hud_opacity: f64,
    /// Top Bar / floating tray orientation (Horizontal or Vertical)
    pub hud_orientation: HudOrientation,
    /// Top Bar / floating tray scale factor (0.75 ..= 1.60, default 1.0)
    pub hud_scale: f64,
    /// Optional user-resized custom width & height for the floating Top Bar
    pub hud_custom_width: Option<i32>,
    pub hud_custom_height: Option<i32>,
    /// Customizable quick-launch buttons and controls displayed on the Top Bar
    pub hud_buttons: HudBarButtons,
    /// Built-in PoE2 Campaign Rewards filter (0=All, 1=Act 1, 2=Act 2, 3=Act 3, 4=Act 4, 5=Interludes)
    pub sheet_act_filter: u8,

    /// Pinned HUD toggles (visible click-through during gameplay!)
    pub xp_pinned: bool,
    pub stopwatch_pinned: bool,
    pub notepad_pinned: bool,
    pub stash_search_pinned: bool,
    pub image_strip_pinned: bool,

    /// XP Tracker manual level override (None = automatic from live Client.txt)
    pub xp_manual_level: Option<u32>,

    /// Overlay Notepad body & font size (0 = small, 1 = medium, 2 = large)
    pub notepad_text: String,
    pub notepad_font_size: u8,

    /// Quick Stash Search preset buttons
    pub stash_presets: Vec<StashSearchPreset>,

    /// Custom Waystone/Map danger overrides (mod rule key -> Deadly / Caution / Good / Ignore)
    pub waystone_rules: BTreeMap<String, ModSeverity>,

    /// Saved browser-free Live Market upgrade searches for 1-click re-runs
    pub saved_market_searches: Vec<SavedMarketSearch>,

    /// Optional folder grouping for saved market searches (`search_label -> folder_name`)
    #[serde(default)]
    pub saved_search_folders: BTreeMap<String, String>,

    /// Named PoE2 stash/vendor search regex presets (`< 246` chars each)
    #[serde(default = "default_saved_regexes")]
    pub saved_regexes: Vec<SavedStashRegex>,

    /// Budgeted rate-limit-safe Live Search sniper watches (max `MAX_LIVE_SEARCH_WATCHES` active)
    #[serde(default)]
    pub live_watches: Vec<LiveSearchWatch>,

    /// Locally muted seller accounts / IGNs (hidden from listings when filtered)
    #[serde(default)]
    pub muted_sellers: Vec<String>,

    /// Persistent recent history for Price Check, Info / Waystones, Info DB Search, and Market Search
    pub price_history: Vec<ItemHistoryEntry>,
    pub info_history: Vec<ItemHistoryEntry>,
    pub info_db_history: Vec<InfoDbHistoryEntry>,
    pub market_history: Vec<SavedMarketSearch>,

    /// Built-in Path of Exile 2 Loot Filter profiles, overrides, theme, and install state
    #[serde(default)]
    pub loot_filters: crate::loot_filter::LootFilterStore,

    /// Customizable 1-click macro templates for incoming (Selling) trade cards
    #[serde(default = "default_selling_quick_macros")]
    pub selling_quick_macros: Vec<TradeQuickMacro>,

    /// Customizable 1-click macro templates for outgoing (Buying) trade cards (includes `/leave`)
    #[serde(default = "default_buying_quick_macros")]
    pub buying_quick_macros: Vec<TradeQuickMacro>,

    /// When true, `Ctrl+C` copies on stackable currencies/items auto-upsert into the Wealth Portfolio
    #[serde(default)]
    pub wealth_stack_scan_enabled: bool,

    /// Preferred Wealth Portfolio table mode (`false` = All Categories, `true` = 80/20 Bulk Sell)
    #[serde(default)]
    pub wealth_pareto_view: bool,

    /// When true, Campaign Buffs & Pinned Campaign HUD auto-follow the active Act from `Client.txt`
    #[serde(default = "default_true")]
    pub campaign_auto_act_filter: bool,

    /// When true, Pinned Campaign HUD automatically hides buffs already ticked complete
    #[serde(default = "default_true")]
    pub campaign_hide_completed_hud: bool,

    /// Show upcoming Act Boss elemental damage & resist deficit warnings when entering boss zones
    #[serde(default = "default_true")]
    pub campaign_boss_warnings_enabled: bool,

    /// Enable opt-in `Client.txt` boss death dialogue voice-line verification in Dungeons telemetry
    #[serde(default = "default_true")]
    pub runs_dialogue_boss_kills_enabled: bool,
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            trade_league: "Conquerors of Wraeclast".to_string(),
            core_currency: "exalted".to_string(),
            stash_scroll_enabled: true,
            trade_whisper_enabled: true,
            show_inline_item_prices: true,
            dark_mode: true,
            accent: crate::theme::ThemeAccent::Blue,
            sidebar_collapsed: false,
            ui_layout_version: 3,
            auto_update_enabled: true,
            minimize_to_tray: false,
            show_in_taskbar_always: false,
            pin_on_top: false,
            hotkeys: CustomHotkeys::default(),
            floating_tab_enabled: true,
            floating_bar_hidden: false,
            pinned_hud_collapsed: false,
            window_width: 960,
            window_height: 620,
            window_pos_x: None,
            window_pos_y: None,
            hud_pos_x: None,
            hud_pos_y: None,
            hud_opacity: 0.92,
            hud_orientation: HudOrientation::Horizontal,
            hud_scale: 1.0,
            hud_custom_width: None,
            hud_custom_height: None,
            hud_buttons: HudBarButtons::default(),
            sheet_act_filter: 0,
            xp_pinned: false,
            stopwatch_pinned: false,
            notepad_pinned: false,
            stash_search_pinned: false,
            image_strip_pinned: false,
            xp_manual_level: None,
            notepad_text: "PoE2 HC Checklist:\n• Cap Fire Res (Coal Stoker = 2× ele res!)\n• Lv 23: Cyclone + Fire Spell on Hit (Detonate Dead)\n• Never vendor Rares — Identify free -> Disenchant for Regal Shards\n• Salvage items with Sockets or Quality".to_string(),
            notepad_font_size: 1,
            stash_presets: vec![
                StashSearchPreset { name: "Sockets".into(), query: "sockets".into() },
                StashSearchPreset { name: "Quality".into(), query: "quality".into() },
                StashSearchPreset { name: "Move Spd".into(), query: "movement speed".into() },
                StashSearchPreset { name: "Fire Res".into(), query: "fire resistance".into() },
                StashSearchPreset { name: "Max Life".into(), query: "maximum life".into() },
                StashSearchPreset { name: "2H Sword".into(), query: "two hand sword".into() },
                StashSearchPreset { name: "Rare".into(), query: "rarity: rare".into() },
                StashSearchPreset { name: "Runes".into(), query: "rune".into() },
                StashSearchPreset { name: "Charms".into(), query: "charm".into() },
            ],
            waystone_rules: BTreeMap::new(),
            saved_market_searches: Vec::new(),
            saved_search_folders: BTreeMap::new(),
            saved_regexes: default_saved_regexes(),
            live_watches: Vec::new(),
            muted_sellers: Vec::new(),
            price_history: Vec::new(),
            info_history: Vec::new(),
            info_db_history: Vec::new(),
            market_history: Vec::new(),
            loot_filters: crate::loot_filter::LootFilterStore::default(),
            selling_quick_macros: default_selling_quick_macros(),
            buying_quick_macros: default_buying_quick_macros(),
            wealth_stack_scan_enabled: false,
            wealth_pareto_view: false,
            campaign_auto_act_filter: true,
            campaign_hide_completed_hud: true,
            campaign_boss_warnings_enabled: true,
            runs_dialogue_boss_kills_enabled: true,
        }
    }
}

fn default_true() -> bool {
    true
}

#[allow(dead_code)]
impl WidgetsConfig {
    /// Return the assigned folder name for a saved search label (empty string = ungrouped/"All").
    pub fn saved_search_folder(&self, search_label: &str) -> &str {
        self.saved_search_folders
            .get(search_label)
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    /// Assign (or clear when `folder` is blank) a saved search's folder grouping.
    pub fn set_saved_search_folder(&mut self, search_label: &str, folder: &str) {
        let key = search_label.trim();
        if key.is_empty() {
            return;
        }
        let f = folder.trim();
        if f.is_empty() {
            self.saved_search_folders.remove(key);
        } else {
            self.saved_search_folders
                .insert(key.to_string(), f.to_string());
        }
    }

    /// Distinct non-empty folder names across saved market searches, sorted alphabetically.
    pub fn saved_search_folder_names(&self) -> Vec<String> {
        let mut set: BTreeSet<String> = BTreeSet::new();
        for s in &self.saved_market_searches {
            let f = self.saved_search_folder(&s.label).trim();
            if !f.is_empty() {
                set.insert(f.to_string());
            }
        }
        for f in self.saved_search_folders.values() {
            let t = f.trim();
            if !t.is_empty() {
                set.insert(t.to_string());
            }
        }
        set.into_iter().collect()
    }

    /// Return all saved market searches belonging to `folder` (case-insensitive; empty = all).
    pub fn searches_in_folder(&self, folder: &str) -> Vec<&SavedMarketSearch> {
        let target = folder.trim();
        if target.is_empty() || target.eq_ignore_ascii_case("all") {
            return self.saved_market_searches.iter().collect();
        }
        self.saved_market_searches
            .iter()
            .filter(|s| self.saved_search_folder(&s.label).eq_ignore_ascii_case(target))
            .collect()
    }

    /// Count how many live search watches are currently enabled.
    pub fn active_live_watch_count(&self) -> usize {
        self.live_watches.iter().filter(|w| w.enabled).count()
    }

    /// Add a new live search watch. Automatically enables it when fewer than
    /// `MAX_LIVE_SEARCH_WATCHES` watches are currently active; otherwise stores it paused.
    pub fn add_live_watch(&mut self, label: String, query: SavedMarketSearch) -> String {
        let id = format!(
            "watch-{}-{}",
            chrono::Local::now().timestamp_millis(),
            self.live_watches.len()
        );
        let enabled = self.active_live_watch_count() < MAX_LIVE_SEARCH_WATCHES;
        self.live_watches.push(LiveSearchWatch {
            id: id.clone(),
            label,
            query,
            enabled,
            last_seen_ids: Vec::new(),
            hit_count: 0,
            last_checked_epoch_s: 0,
        });
        id
    }

    /// Toggle a live watch on/off, enforcing `MAX_LIVE_SEARCH_WATCHES` simultaneously active.
    pub fn toggle_live_watch(&mut self, id: &str) -> Result<bool> {
        let active_now = self.active_live_watch_count();
        let Some(watch) = self.live_watches.iter_mut().find(|w| w.id == id) else {
            return Err(anyhow!("Live search watch '{id}' not found"));
        };
        if !watch.enabled && active_now >= MAX_LIVE_SEARCH_WATCHES {
            return Err(anyhow!(
                "At most {MAX_LIVE_SEARCH_WATCHES} live search watches may be active at once"
            ));
        }
        watch.enabled = !watch.enabled;
        Ok(watch.enabled)
    }

    /// Toggle local mute status for a seller account/IGN (case-insensitive). Returns `true` if now muted.
    pub fn toggle_mute_seller(&mut self, account: &str) -> bool {
        let clean = account.trim();
        if clean.is_empty() {
            return false;
        }
        if let Some(pos) = self
            .muted_sellers
            .iter()
            .position(|m| m.eq_ignore_ascii_case(clean))
        {
            self.muted_sellers.remove(pos);
            false
        } else {
            self.muted_sellers.push(clean.to_string());
            true
        }
    }

    /// True if `account` matches any locally muted seller (case-insensitive).
    pub fn is_seller_muted(&self, account: &str) -> bool {
        let clean = account.trim();
        if clean.is_empty() {
            return false;
        }
        self.muted_sellers
            .iter()
            .any(|m| m.eq_ignore_ascii_case(clean))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
struct SavedFolderSharePayload {
    v: u8,
    #[serde(default)]
    folder: String,
    searches: Vec<SavedMarketSearch>,
}

/// Export a folder of saved market searches as a compact share string (`exui1:<base64-json>`).
#[allow(dead_code)]
pub fn export_saved_folder_string(folder: &str, searches: &[SavedMarketSearch]) -> String {
    let payload = SavedFolderSharePayload {
        v: 1,
        folder: folder.trim().to_string(),
        searches: searches.to_vec(),
    };
    let json = serde_json::to_vec(&payload).unwrap_or_default();
    format!("exui1:{}", base64url_encode(&json))
}

/// Import a shared saved-search folder string (`exui1:<base64-json>`), returning `(folder_name, searches)`.
#[allow(dead_code)]
pub fn import_saved_folder_bundle(raw: &str) -> Result<(String, Vec<SavedMarketSearch>)> {
    let trimmed = raw.trim();
    let encoded = trimmed
        .strip_prefix("exui1:")
        .ok_or_else(|| anyhow!("Invalid saved-search share string (expected 'exui1:' prefix)"))?;
    if encoded.len() > 256 * 1024 {
        return Err(anyhow!("Saved-search share string is too large"));
    }
    let bytes = base64url_decode(encoded)?;
    let payload: SavedFolderSharePayload = serde_json::from_slice(&bytes)
        .map_err(|e| anyhow!("Corrupted saved-search folder payload: {e}"))?;
    if payload.v != 1 {
        return Err(anyhow!("Unsupported saved-search folder format v{}", payload.v));
    }
    Ok((payload.folder, payload.searches))
}

/// Import a shared saved-search folder string (`exui1:<base64-json>`), returning the contained searches.
#[allow(dead_code)]
pub fn import_saved_folder_string(raw: &str) -> Result<Vec<SavedMarketSearch>> {
    import_saved_folder_bundle(raw).map(|(_, searches)| searches)
}

#[allow(dead_code)]
fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
        i += 3;
    }
    match input.len() - i {
        1 => {
            let n = (input[i] as u32) << 16;
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        }
        2 => {
            let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        }
        _ => {}
    }
    out
}

#[allow(dead_code)]
fn base64url_decode(input: &str) -> Result<Vec<u8>> {
    let mut vals: Vec<u8> = Vec::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return Err(anyhow!("Invalid base64 character in share string")),
        };
        vals.push(v);
    }
    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    let mut i = 0;
    while i + 4 <= vals.len() {
        let n = ((vals[i] as u32) << 18)
            | ((vals[i + 1] as u32) << 12)
            | ((vals[i + 2] as u32) << 6)
            | (vals[i + 3] as u32);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
        out.push((n & 0xff) as u8);
        i += 4;
    }
    match vals.len() - i {
        0 => {}
        1 => return Err(anyhow!("Truncated base64 share string")),
        2 => {
            let n = ((vals[i] as u32) << 18) | ((vals[i + 1] as u32) << 12);
            out.push(((n >> 16) & 0xff) as u8);
        }
        3 => {
            let n = ((vals[i] as u32) << 18)
                | ((vals[i + 1] as u32) << 12)
                | ((vals[i + 2] as u32) << 6);
            out.push(((n >> 16) & 0xff) as u8);
            out.push(((n >> 8) & 0xff) as u8);
        }
        _ => unreachable!(),
    }
    Ok(out)
}

pub fn widgets_config_path() -> PathBuf {
    config_dir().join("widgets.json")
}

pub fn images_dir() -> PathBuf {
    config_dir().join("images")
}

/// Human-readable plain-text Notes file saved directly on the user's drive
/// (`~/Documents/Exalted-UI/notes.txt`, falling back to config dir if Documents is unavailable).
pub fn notes_file_path() -> PathBuf {
    dirs::document_dir()
        .unwrap_or_else(config_dir)
        .join("Exalted-UI")
        .join("notes.txt")
}

pub fn notes_display_path() -> String {
    let path = notes_file_path();
    if let Some(home) = dirs::home_dir() {
        if let Ok(rel) = path.strip_prefix(&home) {
            return format!("~/{}", rel.display());
        }
    }
    path.display().to_string()
}

pub fn save_notes_to_drive(text: &str) -> Result<PathBuf> {
    let path = notes_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, text)?;
    Ok(path)
}

pub fn load_notes_from_drive(fallback: &str) -> String {
    let path = notes_file_path();
    if let Ok(existing) = fs::read_to_string(&path) {
        return existing;
    }
    // First run: seed the drive file cleanly from existing config notes so nothing is lost!
    let _ = save_notes_to_drive(fallback);
    fallback.to_string()
}

pub fn load_widgets_config() -> WidgetsConfig {
    let path = widgets_config_path();
    let mut cfg = if let Ok(raw) = fs::read_to_string(&path) {
        serde_json::from_str::<WidgetsConfig>(&raw).unwrap_or_default()
    } else {
        WidgetsConfig::default()
    };
    cfg.core_currency = "exalted".to_string();
    // Upgrade legacy pre-v0.0.15 saved window sizes (760x560) cleanly into the spacious Aperture shell.
    if cfg.ui_layout_version < 2 {
        cfg.window_width = cfg.window_width.max(960);
        cfg.window_height = cfg.window_height.max(620);
        cfg.sidebar_collapsed = false;
    }
    // Restore clickable floating top bar launcher (v0.0.16) while keeping pinned XP/Notes/Timer off by default.
    if cfg.ui_layout_version < 3 {
        cfg.floating_tab_enabled = true;
        cfg.floating_bar_hidden = false;
        cfg.ui_layout_version = 3;
    }
    cfg.window_width = cfg.window_width.clamp(680, 1440);
    cfg.window_height = cfg.window_height.clamp(520, 980);
    cfg.hud_opacity = cfg.hud_opacity.clamp(0.20, 1.0);
    cfg.notepad_text = load_notes_from_drive(&cfg.notepad_text);
    let _ = save_widgets_config(&cfg);
    cfg
}

pub fn save_widgets_config(cfg: &WidgetsConfig) -> Result<()> {
    ensure_dirs()?;
    let _ = save_notes_to_drive(&cfg.notepad_text);
    fs::write(widgets_config_path(), serde_json::to_string_pretty(cfg)?)?;
    Ok(())
}

/// Exact Exiled Exchange 2 `WidgetXpTracker.vue` formulas!
#[derive(Debug, Clone, Copy)]
pub struct XpPenaltyStats {
    pub player_level: u32,
    pub area_level: u32,
    pub safe_zone: i32,
    pub over_ideal: i32,
    pub exp_multiplier_pct: f64,
    pub has_high_level_caveat: bool,
}

pub fn calc_xp_penalty(player_level: u32, area_level: u32) -> XpPenaltyStats {
    let pl = player_level.clamp(1, 100) as i32;
    let ml = area_level.clamp(1, 100) as i32;
    let safe_zone = (pl / 16) + 3;
    let over_ideal = safe_zone - (ml - pl);

    // PoE2 safe zone `floor(level / 16) + 3` applies symmetrically around player level.
    let effective_diff = ((ml - pl).abs() - safe_zone).max(0) as f64;
    let pf = pl as f64;
    let exp_mult = if effective_diff <= 0.0 {
        1.0
    } else {
        ((pf + 5.0) / (pf + 5.0 + effective_diff.powf(2.5)))
            .powf(1.3)
            .max(0.01)
    };
    XpPenaltyStats {
        player_level,
        area_level,
        safe_zone,
        over_ideal,
        exp_multiplier_pct: exp_mult * 100.0,
        has_high_level_caveat: area_level > 70 || player_level >= 95,
    }
}

#[derive(Debug, Clone)]
pub struct CheatSheetImage {
    pub name: String,
    /// `None` = built-in live-themed PoE2 Campaign Act Rewards sheet; `Some(path)` = user PNG image.
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy)]
pub struct ActRewardEntry {
    pub zone: &'static str,
    pub objective: &'static str,
    pub reward: &'static str,
    pub is_choice: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ActRewardSection {
    pub id: u8,
    pub short_tab: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub entries: &'static [ActRewardEntry],
}

pub const POE2_ACT_REWARDS: &[ActRewardSection] = &[
    ActRewardSection {
        id: 1,
        short_tab: "Act 1",
        title: "ACT 1 — CLEARFELL & OGHAM",
        summary: "+4 Passives · +30 Spirit · +10% Cold Res · +20 Life",
        entries: &[
            ActRewardEntry {
                zone: "Clearfell",
                objective: "Kill Beira of the Rotten Pack",
                reward: "+10% Cold Resistance",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Hunting Grounds",
                objective: "Kill The Crowbell (Pit Arena)",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Freythorn",
                objective: "Rituals & King in the Mists",
                reward: "+30 Spirit (Gembloom Skull)",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Ogham Farmlands",
                objective: "Return Una's Lute to Una",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Ogham Village",
                objective: "Return Renly's Smithing Tools",
                reward: "Unlocks Salvaging Bench",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Ogham Manor",
                objective: "Kill Candlemass, The Living Rite",
                reward: "+20 Maximum Life",
                is_choice: false,
            },
        ],
    },
    ActRewardSection {
        id: 2,
        short_tab: "Act 2",
        title: "ACT 2 — VASTIRI DESERT",
        summary: "+4 Passives · +10% Lightning Res · +1 Charm Slot",
        entries: &[
            ActRewardEntry {
                zone: "Keth",
                objective: "Kill Kabala, Constrictor Queen",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Valley of the Titans",
                objective: "Ancient Vows (Clan Relics)",
                reward: "+1 Charm · +30% Charm Chg / +15% Mana",
                is_choice: true,
            },
            ActRewardEntry {
                zone: "Deshar",
                objective: "The Final Letter (Deliver to Shambrin)",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Spires of Deshar",
                objective: "Sisters of Garukhan Shrine",
                reward: "+10% Lightning Resistance",
                is_choice: false,
            },
        ],
    },
    ActRewardSection {
        id: 3,
        short_tab: "Act 3",
        title: "ACT 3 — ZIGGURAT & VAAL",
        summary: "+4 Passives · +30 Spirit · +10% Fire Res · Venom Buff",
        entries: &[
            ActRewardEntry {
                zone: "Jungle Ruins",
                objective: "Kill Mighty Silverfist",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "The Azak Bog",
                objective: "Kill Ignagduk, The Bog Witch",
                reward: "+30 Spirit (Gemcrust Skull)",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "The Venom Crypts",
                objective: "Servi's Venom Draught",
                reward: "Pick 1: +25% Stun / +30% Ailment / +25% Mana",
                is_choice: true,
            },
            ActRewardEntry {
                zone: "Jiquani's Machinarium",
                objective: "Kill Blackjaw, The Remnant",
                reward: "+10% Fire Resistance",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Aggorat",
                objective: "Sacrificial Heart Altar",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
        ],
    },
    ActRewardSection {
        id: 4,
        short_tab: "Act 4",
        title: "ACT 4 — KARUI ISLANDS (KINGSMARCH)",
        summary: "+6 Passives · +5% Mana · Flask · Lesson · 3 Tattoos",
        entries: &[
            ActRewardEntry {
                zone: "Journey's End",
                objective: "Defeat Omniphobia (Dark Mists)",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Isle of Kin",
                objective: "Slay The Blind Beast",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Eye of Hinekora",
                objective: "Reach Navali's Rest",
                reward: "+5% Increased Maximum Mana",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Abandoned Prison",
                objective: "Goddess of Justice (Swappable)",
                reward: "+30% Life OR Mana Flask Recovery",
                is_choice: true,
            },
            ActRewardEntry {
                zone: "Whakapanu Island",
                objective: "Great White One (Tribal Med.)",
                reward: "Kaom (+30% AR/EV/ES) OR Rakiata (Ele/ES)",
                is_choice: true,
            },
            ActRewardEntry {
                zone: "Halls of the Dead",
                objective: "3 Ancestral Trials (Permanent)",
                reward: "3× Pick: +5 Attr OR +5% Res (F/C/L)",
                is_choice: true,
            },
            ActRewardEntry {
                zone: "Trail of the Ancestors",
                objective: "Yama the White & Hinekora",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
        ],
    },
    ActRewardSection {
        id: 5,
        short_tab: "Interludes",
        title: "INTERLUDES — ACT 5 TRANSITIONS TO ENDGAME",
        summary: "+6 Passives · +40 Spirit · +5% Max Life",
        entries: &[
            ActRewardEntry {
                zone: "Wolvenhold (Interlude 1)",
                objective: "Defeat Zone Boss",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Khari Crossing (Interlude 2)",
                objective: "Molten One's Gift (Find Seals)",
                reward: "+5% Increased Maximum Life",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Howling Caves (Interlude 3)",
                objective: "Slay The Abominable Yeti",
                reward: "+2 Weapon Set Passives",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "Blighted Crypt / Templar",
                objective: "Complete Encounter (Gemcrust Skull)",
                reward: "+40 Maximum Spirit (100 Total)",
                is_choice: false,
            },
            ActRewardEntry {
                zone: "The Hooded One",
                objective: "Complete All 3 Interludes",
                reward: "+2 Weapon Set Passives + Endgame Maps",
                is_choice: false,
            },
        ],
    },
];

/// Load the built-in live-themed PoE2 Campaign Act Rewards sheet first, followed by any custom
/// user `.png` sheets placed in `~/.config/exalted-ui/images/`.
pub fn load_cheat_sheet_images() -> Vec<CheatSheetImage> {
    let dir = images_dir();
    let _ = fs::create_dir_all(&dir);

    // Clean up legacy outdated static brown PNG now replaced by our live-themed native sheet.
    let legacy_png = dir.join("poe2-act-rewards-cheatsheet.png");
    if legacy_png.exists() {
        let _ = fs::remove_file(&legacy_png);
    }

    let mut out = vec![CheatSheetImage {
        name: "Campaign Rewards".to_string(),
        path: None,
    }];
    out.extend(list_pngs(&dir));
    out
}

fn list_pngs(dir: &PathBuf) -> Vec<CheatSheetImage> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("png"))
            .unwrap_or(false)
        {
            let name = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Sheet")
                .to_string();
            out.push(CheatSheetImage {
                name,
                path: Some(p),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xp_penalty_matches_poe2_safe_zone_rules() {
        // Lv 7 in Lv 6 zone -> safeZone = 3 -> 100.0% XP!
        let s1 = calc_xp_penalty(7, 6);
        assert_eq!(s1.safe_zone, 3);
        assert!((s1.exp_multiplier_pct - 100.0).abs() < 0.01);

        // Lv 20 in Lv 10 zone -> safeZone = 4, diff = 10, effective = 6 -> significant XP penalty!
        let s2 = calc_xp_penalty(20, 10);
        assert_eq!(s2.safe_zone, 4);
        assert!(s2.exp_multiplier_pct < 40.0);

        // Lv 10 in Lv 20 zone -> overIdeal = 4 - 10 = -6 (underleveled!)
        let s3 = calc_xp_penalty(10, 20);
        assert!(s3.over_ideal < 0);
        assert!(s3.exp_multiplier_pct < 30.0);
    }

    #[test]
    fn custom_hotkeys_validate_detect_conflicts_and_roundtrip() {
        let mut hk = CustomHotkeys::default();
        assert_eq!(hk.match_action(true, false, false, "D"), Some(HotkeyAction::PriceCheck));
        assert_eq!(hk.match_action(false, false, true, "Space"), Some(HotkeyAction::ToggleMenu));
        assert_eq!(hk.match_action(false, false, false, "F9"), Some(HotkeyAction::GearCompare));

        // Bare letter/digit/space must be rejected so game skills/typing stay safe
        assert!(!KeyBinding::new(false, false, false, "D").is_safe_global_hotkey());
        assert!(!KeyBinding::new(false, false, true, "D").is_safe_global_hotkey());
        assert!(!KeyBinding::new(false, false, false, "Space").is_safe_global_hotkey());
        assert!(KeyBinding::new(false, true, false, "D").is_safe_global_hotkey());
        assert!(KeyBinding::new(false, false, false, "F2").is_safe_global_hotkey());
        assert!(KeyBinding::disabled().is_safe_global_hotkey());

        // Duplicate conflict detection
        assert_eq!(
            hk.find_conflict(HotkeyAction::PriceCheck, &KeyBinding::new(true, false, false, "S")),
            Some(HotkeyAction::MarketSearch)
        );
        assert_eq!(
            hk.find_conflict(HotkeyAction::PriceCheck, &KeyBinding::new(false, true, false, "Q")),
            None
        );

        // Rebind + unbind + JSON persistence roundtrip
        hk.set(HotkeyAction::PriceCheck, KeyBinding::new(false, true, false, "Q"));
        hk.set(HotkeyAction::RunEnd, KeyBinding::disabled());
        assert_eq!(hk.price_check.display_label(), "Alt+Q");
        assert_eq!(hk.run_end.display_label(), "Unbound");
        assert_eq!(hk.match_action(true, false, false, "D"), None);
        assert_eq!(hk.match_action(false, true, false, "Q"), Some(HotkeyAction::PriceCheck));
        assert_eq!(hk.match_action(false, false, false, "F8"), None);

        let raw = serde_json::to_string(&hk).unwrap();
        let parsed: CustomHotkeys = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed, hk);
    }

    #[test]
    fn saved_market_search_preserves_legacy_configs_and_persists_combo_sorts() {
        use crate::trade::{MarketSort, SortStatWeight};

        // 1) Legacy widgets.json SavedMarketSearch without `sort_spec` must deserialize cleanly
        let legacy_json = r#"{
            "label": "2H Sword · Rare · ≤25 ex",
            "timestamp": "Dec 21 18:41",
            "name_query": "",
            "category_id": "weapon.twosword",
            "rarity": "rare",
            "max_price": 25.0,
            "max_price_currency": "exalted",
            "sort_id": "dps",
            "custom_stats": [["pseudo.pseudo_total_life", "PSEUDO", "+# Life", 60.0, null]]
        }"#;
        let legacy: SavedMarketSearch = serde_json::from_str(legacy_json).unwrap();
        assert!(legacy.sort_spec.is_none());
        assert_eq!(legacy.sort_id, "dps");
        assert_eq!(legacy.resolved_sort(), MarketSort::DpsDesc);

        // Missing both sort_id and sort_spec defaults safely to PriceAsc
        let minimal: SavedMarketSearch = serde_json::from_str(r#"{"label":"Any"}"#).unwrap();
        assert_eq!(minimal.resolved_sort(), MarketSort::PriceAsc);

        // 2) New WeightedCombo sort persists losslessly via `sort_spec`
        let combo = MarketSort::WeightedCombo {
            entries: vec![
                SortStatWeight::new("pseudo.pseudo_total_strength", "+# total to Strength", 1.0),
                SortStatWeight::new(
                    "pseudo.pseudo_total_fire_resistance",
                    "+#% total to Fire Resistance",
                    2.0,
                ),
            ],
        };
        let saved = SavedMarketSearch {
            label: "Boots · Str + Fire Res".to_string(),
            category_id: "armour.boots".to_string(),
            sort_id: combo.id(),
            sort_spec: Some(combo.clone()),
            ..Default::default()
        };
        let encoded = serde_json::to_string(&saved).unwrap();
        assert!(encoded.contains("\"weighted_combo\""));
        let decoded: SavedMarketSearch = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.resolved_sort(), combo);
        assert_eq!(decoded.sort_spec, Some(combo));

        // 3) StatDesc & ComboValueDesc also roundtrip cleanly, and `sort_spec: None` is omitted
        let value_sort = MarketSort::ComboValueDesc {
            entries: vec![SortStatWeight::new(
                "pseudo.pseudo_total_life",
                "+# total maximum Life",
                1.0,
            )],
        };
        let saved_val = SavedMarketSearch {
            sort_id: value_sort.id(),
            sort_spec: Some(value_sort.clone()),
            ..Default::default()
        };
        let decoded_val: SavedMarketSearch =
            serde_json::from_str(&serde_json::to_string(&saved_val).unwrap()).unwrap();
        assert_eq!(decoded_val.resolved_sort(), value_sort);

        let plain = SavedMarketSearch {
            sort_id: "price".to_string(),
            sort_spec: None,
            ..Default::default()
        };
        let plain_json = serde_json::to_string(&plain).unwrap();
        assert!(!plain_json.contains("sort_spec"));

        // 4) Full WidgetsConfig with legacy saved_market_searches loads with zero error
        let legacy_cfg = r#"{"saved_market_searches":[{"label":"Old","sort_id":"newest"}]}"#;
        let cfg: WidgetsConfig = serde_json::from_str(legacy_cfg).unwrap();
        assert_eq!(cfg.saved_market_searches.len(), 1);
        assert_eq!(
            cfg.saved_market_searches[0].resolved_sort(),
            MarketSort::Newest
        );
    }

    #[test]
    fn saved_market_search_resolved_status_legacy_and_five_mode_roundtrip() {
        use crate::trade::MarketStatusFilter;

        // 1) Legacy JSON without `status_id` falls back to `instant_buyout_only`
        let legacy_default: SavedMarketSearch =
            serde_json::from_str(r#"{"label":"Legacy Default","instant_buyout_only":false}"#)
                .unwrap();
        assert!(legacy_default.status_id.is_none());
        assert_eq!(legacy_default.resolved_status(), MarketStatusFilter::Available);

        let legacy_omitted: SavedMarketSearch =
            serde_json::from_str(r#"{"label":"Legacy Minimal"}"#).unwrap();
        assert_eq!(legacy_omitted.resolved_status(), MarketStatusFilter::Available);

        let legacy_buyout: SavedMarketSearch =
            serde_json::from_str(r#"{"label":"Legacy Buyout","instant_buyout_only":true}"#)
                .unwrap();
        assert!(legacy_buyout.status_id.is_none());
        assert_eq!(
            legacy_buyout.resolved_status(),
            MarketStatusFilter::InstantBuyout
        );

        // Unknown `status_id` falls back safely to `instant_buyout_only`
        let unknown_status: SavedMarketSearch = serde_json::from_str(
            r#"{"label":"Unknown","instant_buyout_only":true,"status_id":"bogus"}"#,
        )
        .unwrap();
        assert_eq!(
            unknown_status.resolved_status(),
            MarketStatusFilter::InstantBuyout
        );

        // Case-insensitive `status_id` overrides legacy `instant_buyout_only`
        let upper_status: SavedMarketSearch = serde_json::from_str(
            r#"{"label":"Case","instant_buyout_only":true,"status_id":"OnlineLeague"}"#,
        )
        .unwrap();
        assert_eq!(
            upper_status.resolved_status(),
            MarketStatusFilter::OnlineLeague
        );

        // 2) All 5 modes round-trip cleanly via `status_id`, and `status_id: None` is omitted
        for mode in MarketStatusFilter::ALL {
            let saved = SavedMarketSearch {
                label: format!("Mode {}", mode.trade2_option()),
                instant_buyout_only: mode == MarketStatusFilter::InstantBuyout,
                status_id: (mode != MarketStatusFilter::Available)
                    .then(|| mode.trade2_option().to_string()),
                ..Default::default()
            };
            let encoded = serde_json::to_string(&saved).unwrap();
            if mode == MarketStatusFilter::Available {
                assert!(!encoded.contains("status_id"));
            } else {
                assert!(encoded.contains(mode.trade2_option()));
            }
            let decoded: SavedMarketSearch = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded.resolved_status(), mode);
        }

        // Explicit `"available"` `status_id` also round-trips cleanly
        let explicit_avail = SavedMarketSearch {
            label: "Explicit Available".to_string(),
            instant_buyout_only: false,
            status_id: Some("available".to_string()),
            ..Default::default()
        };
        let decoded_avail: SavedMarketSearch =
            serde_json::from_str(&serde_json::to_string(&explicit_avail).unwrap()).unwrap();
        assert_eq!(decoded_avail.resolved_status(), MarketStatusFilter::Available);
    }

    #[test]
    fn widgets_config_accent_roundtrip_and_aperture_palettes() {
        use crate::theme::{ThemeAccent, ThemePalette};

        assert_eq!(ThemeAccent::ALL.len(), 7);
        for &acc in ThemeAccent::ALL {
            let cfg = WidgetsConfig {
                accent: acc,
                ..Default::default()
            };
            let raw = serde_json::to_string(&cfg).unwrap();
            let parsed: WidgetsConfig = serde_json::from_str(&raw).unwrap();
            assert_eq!(parsed.accent, acc);

            let dark = ThemePalette::for_theme(true, acc);
            let light = ThemePalette::for_theme(false, acc);
            assert!(dark.is_dark());
            assert!(!light.is_dark());
        }
        // Legacy JSON missing `accent` defaults cleanly to Blue
        let legacy: WidgetsConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.accent, ThemeAccent::Blue);
        assert!(
            legacy.show_inline_item_prices,
            "show_inline_item_prices must default to true when absent in widgets.json"
        );
    }

    #[test]
    fn widgets_config_show_inline_item_prices_defaults_true_and_roundtrips() {
        let def = WidgetsConfig::default();
        assert!(def.show_inline_item_prices);

        let from_empty: WidgetsConfig = serde_json::from_str("{}").unwrap();
        assert!(from_empty.show_inline_item_prices);

        let mut off = WidgetsConfig {
            show_inline_item_prices: false,
            ..Default::default()
        };
        let raw_off = serde_json::to_string(&off).unwrap();
        let parsed_off: WidgetsConfig = serde_json::from_str(&raw_off).unwrap();
        assert!(!parsed_off.show_inline_item_prices);

        off.show_inline_item_prices = true;
        let raw_on = serde_json::to_string(&off).unwrap();
        let parsed_on: WidgetsConfig = serde_json::from_str(&raw_on).unwrap();
        assert!(parsed_on.show_inline_item_prices);
    }

    #[test]
    fn saved_folders_stash_regexes_live_watches_muted_sellers_and_strictness_hotkey() {
        let mut cfg = WidgetsConfig::default();

        // 1) Pre-seeded 4 PoE2 stash regexes, each strictly < 246 chars
        assert_eq!(cfg.saved_regexes.len(), 4);
        for rx in &cfg.saved_regexes {
            assert!(rx.regex.len() < 246, "regex '{}' exceeds 246 chars", rx.name);
        }
        assert!(cfg.saved_regexes.iter().any(|r| r.name == "Safe Waystones"));
        assert!(cfg.saved_regexes.iter().any(|r| r.name == "High Quant/Rarity"));
        assert!(cfg.saved_regexes.iter().any(|r| r.name == "T14-16 Waystones"));
        assert!(cfg.saved_regexes.iter().any(|r| r.name == "Socket/Quality Salvage"));

        // 2) Saved search folder grouping + exui1: share roundtrip
        let s1 = SavedMarketSearch {
            label: "Act 3 Boots".into(),
            category_id: "armour.boots".into(),
            max_price: Some(10.0),
            max_price_currency: "exalted".into(),
            ..Default::default()
        };
        let s2 = SavedMarketSearch {
            label: "Endgame 2H Sword".into(),
            category_id: "weapon.twosword".into(),
            min_dps: Some(450.0),
            ..Default::default()
        };
        cfg.saved_market_searches.push(s1.clone());
        cfg.saved_market_searches.push(s2.clone());
        cfg.set_saved_search_folder(&s1.label, "Leveling");
        cfg.set_saved_search_folder(&s2.label, "Endgame");
        assert_eq!(cfg.saved_search_folder("Act 3 Boots"), "Leveling");
        assert_eq!(cfg.saved_search_folder_names(), vec!["Endgame", "Leveling"]);
        assert_eq!(cfg.searches_in_folder("Leveling").len(), 1);

        let exported = export_saved_folder_string("Endgame", std::slice::from_ref(&s2));
        assert!(exported.starts_with("exui1:"));
        let (folder_name, imported) = import_saved_folder_bundle(&exported).unwrap();
        assert_eq!(folder_name, "Endgame");
        assert_eq!(imported, vec![s2.clone()]);
        assert_eq!(import_saved_folder_string(&exported).unwrap(), vec![s2.clone()]);
        assert!(import_saved_folder_string("bogus:abc").is_err());

        // 3) Live search watch cap (MAX_LIVE_SEARCH_WATCHES = 3)
        let id1 = cfg.add_live_watch("Watch 1".into(), s1.clone());
        let id2 = cfg.add_live_watch("Watch 2".into(), s1.clone());
        let id3 = cfg.add_live_watch("Watch 3".into(), s2.clone());
        let id4 = cfg.add_live_watch("Watch 4".into(), s2.clone());
        assert_eq!(cfg.active_live_watch_count(), 3);
        assert!(cfg.toggle_live_watch(&id4).is_err(), "4th active watch must be blocked");
        assert!(!cfg.toggle_live_watch(&id1).unwrap());
        assert!(cfg.toggle_live_watch(&id4).unwrap());
        assert_eq!(cfg.active_live_watch_count(), 3);
        assert_ne!(id2, id3);

        // 4) Local seller mute toggle + case-insensitive matching
        assert!(!cfg.is_seller_muted("PriceFixer#1234"));
        assert!(cfg.toggle_mute_seller("PriceFixer#1234"));
        assert!(cfg.is_seller_muted("pricefixer#1234"));
        assert!(!cfg.toggle_mute_seller("PRICEFIXER#1234"));
        assert!(!cfg.is_seller_muted("PriceFixer#1234"));

        // 5) Optional filter strictness hotkey defaults to None (unbound) and roundtrips cleanly
        assert!(cfg.hotkeys.cycle_filter_strictness.is_none());
        assert!(!cfg.hotkeys.matches_cycle_filter_strictness(true, true, false, "F"));
        cfg.hotkeys.cycle_filter_strictness = Some(HotkeyBinding::new(true, true, false, "F"));
        assert!(cfg.hotkeys.matches_cycle_filter_strictness(true, true, false, "F"));

        let rt: WidgetsConfig =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(rt.saved_regexes.len(), 4);
        assert_eq!(rt.live_watches.len(), 4);
        assert_eq!(
            rt.hotkeys.cycle_filter_strictness,
            Some(HotkeyBinding::new(true, true, false, "F"))
        );
    }

    #[test]
    fn widgets_config_trade_quick_macros_wealth_and_campaign_prefs_default_and_roundtrip() {
        // Empty legacy JSON `{}` MUST populate all new defaults without breaking existing configs
        let legacy: WidgetsConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.selling_quick_macros.len(), 4);
        assert_eq!(legacy.buying_quick_macros.len(), 4);
        assert_eq!(legacy.selling_quick_macros[1].label, "Sold");
        assert!(legacy.selling_quick_macros[1].auto_dismiss);
        assert_eq!(legacy.buying_quick_macros[3].label, "Leave");
        assert_eq!(legacy.buying_quick_macros[3].template, "/leave");
        assert!(legacy.buying_quick_macros[3].is_command);
        assert!(!legacy.wealth_stack_scan_enabled);
        assert!(!legacy.wealth_pareto_view);
        assert!(legacy.campaign_auto_act_filter);
        assert!(legacy.campaign_hide_completed_hud);
        assert!(legacy.campaign_boss_warnings_enabled);
        assert!(legacy.runs_dialogue_boss_kills_enabled);

        assert_eq!(
            legacy.selling_quick_macros[2].expand_template("ExileBuyer", "Stellar Amulet", "2 div"),
            "Still interested in Stellar Amulet (2 div)?"
        );

        let mut custom = WidgetsConfig {
            wealth_stack_scan_enabled: true,
            wealth_pareto_view: true,
            campaign_auto_act_filter: false,
            ..Default::default()
        };
        custom.selling_quick_macros[0].template = "2m, finishing boss!".to_string();
        let encoded = serde_json::to_string(&custom).unwrap();
        let decoded: WidgetsConfig = serde_json::from_str(&encoded).unwrap();
        assert!(decoded.wealth_stack_scan_enabled);
        assert!(decoded.wealth_pareto_view);
        assert!(!decoded.campaign_auto_act_filter);
        assert_eq!(decoded.selling_quick_macros[0].template, "2m, finishing boss!");
    }
}
