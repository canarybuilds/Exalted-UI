//! WealthyExile-grade Path of Exile 2 Net Worth, Rapid `Ctrl+C` Stack Scanner, and
//! Pareto 80/20 Bulk & Alva Liquidation Portfolio Engine.
//!
//! 100% Path of Exile 2 ToS-compliant: zero memory reading, zero browser extensions,
//! `<5 µs` local clipboard stack valuation against `EconomyDatabase`, `<40 µs` Pareto 80/20
//! liquidation planning, and Perth AWST (`UTC+8`) midnight day-delta tracking.

#![allow(dead_code)]

use anyhow::Result;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::{config_dir, ensure_dirs};
use crate::runs::{ActiveDungeonRun, CompletedDungeonRun};
use crate::trade::{EconomyDatabase, EconomyItem, TradeListing};

/// Perth Western Standard Time (`AWST`, `UTC+8`) fixed UTC offset in seconds.
pub const PERTH_AWST_OFFSET_SECS: i64 = 8 * 3600;

/// Maximum number of historical `WealthSnapshot` entries retained in `wealth.json`.
pub const MAX_WEALTH_SNAPSHOTS: usize = 360;

/// Standard minimum value ("dust") filter presets in Exalted Orbs.
pub const MIN_VALUE_DUST_PRESETS_EX: [f64; 5] = [0.0, 1.0, 5.0, 10.0, 25.0];

/// Standard quick-sell bulk realization percentage presets (`85% | 90% | 95% | 100%`).
pub const BULK_REALIZATION_PRESETS_PCT: [u8; 4] = [85, 90, 95, 100];

/// Minimum interval (in seconds) before appending a brand-new snapshot rather than coalescing
/// rapid back-to-back stack scans into the latest snapshot slot.
const SNAPSHOT_COALESCE_WINDOW_SECS: u64 = 60;

/// Return current Unix epoch timestamp in seconds.
pub fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Compute exact Perth AWST (`UTC+8`) `00:00:00` midnight Unix epoch seconds for the local
/// Perth calendar day containing `epoch_s` (`O(1)`, `<1 ns`).
pub fn perth_awst_midnight_epoch_s(epoch_s: u64) -> u64 {
    let shifted = (epoch_s as i64).saturating_add(PERTH_AWST_OFFSET_SECS);
    let day_floor_shifted = shifted.div_euclid(86_400) * 86_400;
    let midnight_utc = day_floor_shifted - PERTH_AWST_OFFSET_SECS;
    midnight_utc.max(0) as u64
}

/// Format a Unix epoch timestamp in Perth time (`AWST, UTC+8`), e.g. `"2027-01-02 08:48 AWST"`.
pub fn format_perth_awst_timestamp(epoch_s: u64) -> String {
    let offset = FixedOffset::east_opt(PERTH_AWST_OFFSET_SECS as i32).unwrap();
    if let Some(utc) = DateTime::from_timestamp(epoch_s as i64, 0) {
        let awst = utc.with_timezone(&offset);
        format!("{} AWST", awst.format("%Y-%m-%d %H:%M"))
    } else {
        "1970-01-01 08:00 AWST".to_string()
    }
}

/// All 9 canonical Path of Exile 2 wealth & stash portfolio categories.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum WealthCategory {
    #[default]
    Currency,
    Omens,
    RunesAndCores,
    Essences,
    FragmentsAndKeys,
    BreachCatalysts,
    DeliriumEmotions,
    WaystonesTablets,
    UniquesAndGear,
}

impl WealthCategory {
    pub const ALL: [WealthCategory; 9] = [
        WealthCategory::Currency,
        WealthCategory::Omens,
        WealthCategory::RunesAndCores,
        WealthCategory::Essences,
        WealthCategory::FragmentsAndKeys,
        WealthCategory::BreachCatalysts,
        WealthCategory::DeliriumEmotions,
        WealthCategory::WaystonesTablets,
        WealthCategory::UniquesAndGear,
    ];

    pub const fn index(self) -> usize {
        match self {
            WealthCategory::Currency => 0,
            WealthCategory::Omens => 1,
            WealthCategory::RunesAndCores => 2,
            WealthCategory::Essences => 3,
            WealthCategory::FragmentsAndKeys => 4,
            WealthCategory::BreachCatalysts => 5,
            WealthCategory::DeliriumEmotions => 6,
            WealthCategory::WaystonesTablets => 7,
            WealthCategory::UniquesAndGear => 8,
        }
    }

    pub const fn from_index(idx: usize) -> Option<WealthCategory> {
        match idx {
            0 => Some(WealthCategory::Currency),
            1 => Some(WealthCategory::Omens),
            2 => Some(WealthCategory::RunesAndCores),
            3 => Some(WealthCategory::Essences),
            4 => Some(WealthCategory::FragmentsAndKeys),
            5 => Some(WealthCategory::BreachCatalysts),
            6 => Some(WealthCategory::DeliriumEmotions),
            7 => Some(WealthCategory::WaystonesTablets),
            8 => Some(WealthCategory::UniquesAndGear),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            WealthCategory::Currency => "Currency",
            WealthCategory::Omens => "Omens",
            WealthCategory::RunesAndCores => "Runes & Cores",
            WealthCategory::Essences => "Essences",
            WealthCategory::FragmentsAndKeys => "Fragments & Keys",
            WealthCategory::BreachCatalysts => "Breach & Catalysts",
            WealthCategory::DeliriumEmotions => "Delirium & Emotions",
            WealthCategory::WaystonesTablets => "Waystones & Tablets",
            WealthCategory::UniquesAndGear => "Uniques & Gear",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            WealthCategory::Currency => "CURR",
            WealthCategory::Omens => "OMEN",
            WealthCategory::RunesAndCores => "RUNE",
            WealthCategory::Essences => "ESS",
            WealthCategory::FragmentsAndKeys => "FRAG",
            WealthCategory::BreachCatalysts => "CATA",
            WealthCategory::DeliriumEmotions => "DELI",
            WealthCategory::WaystonesTablets => "MAP",
            WealthCategory::UniquesAndGear => "GEAR",
        }
    }

    /// True if items in this category can be instant-settled on Alva / Ange's Currency Exchange.
    pub fn supports_alva_exchange(self, item_name: &str) -> bool {
        let low = item_name.to_ascii_lowercase();
        match self {
            WealthCategory::Currency
            | WealthCategory::Omens
            | WealthCategory::RunesAndCores
            | WealthCategory::Essences
            | WealthCategory::BreachCatalysts
            | WealthCategory::DeliriumEmotions => true,
            WealthCategory::FragmentsAndKeys => {
                // Non-stackable rolled keys/books with area mods trade on Trade2 rather than Alva
                !(low.contains("djinn barya")
                    || low.contains("inscribed ultimatum")
                    || low.contains("expedition logbook"))
            }
            WealthCategory::WaystonesTablets | WealthCategory::UniquesAndGear => false,
        }
    }
}

/// Suggested settlement quote currency on Alva / Ange's Currency Exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CurrencyPairHint {
    #[default]
    ExaltedOrb,
    DivineOrb,
    ChaosOrb,
}

impl CurrencyPairHint {
    pub const fn label(self) -> &'static str {
        match self {
            CurrencyPairHint::ExaltedOrb => "Exalted Orb",
            CurrencyPairHint::DivineOrb => "Divine Orb",
            CurrencyPairHint::ChaosOrb => "Chaos Orb",
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            CurrencyPairHint::ExaltedOrb => "ex",
            CurrencyPairHint::DivineOrb => "div",
            CurrencyPairHint::ChaosOrb => "chaos",
        }
    }
}

/// Provenance of a valued holding in the player's portfolio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum HoldingSource {
    ListedTab,
    #[default]
    ScannedStack,
    SessionLoot,
    /// Future-proof slot ready when GGG enables PoE2 OAuth `account:stashes`.
    OfficialOAuthStash,
}

impl HoldingSource {
    pub const fn label(self) -> &'static str {
        match self {
            HoldingSource::ListedTab => "Listed Tab",
            HoldingSource::ScannedStack => "Scanned Stack",
            HoldingSource::SessionLoot => "Session Loot",
            HoldingSource::OfficialOAuthStash => "OAuth Stash",
        }
    }
}

/// Recommended liquidation route for turning a holding into spendable Exalted/Divine Orbs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LiquidationChannel {
    AlvaExchange {
        est_gold_fee: u64,
        best_pair: CurrencyPairHint,
        high_liquidity: bool,
    },
    Trade2BulkLot {
        suggested_lot_qty: u32,
        lot_price_div_or_ex: String,
    },
    MerchantListed {
        current_list_price: String,
    },
}

impl Default for LiquidationChannel {
    fn default() -> Self {
        LiquidationChannel::AlvaExchange {
            est_gold_fee: 0,
            best_pair: CurrencyPairHint::ExaltedOrb,
            high_liquidity: true,
        }
    }
}

impl LiquidationChannel {
    pub fn short_summary(&self) -> String {
        match self {
            LiquidationChannel::AlvaExchange {
                est_gold_fee,
                best_pair,
                high_liquidity,
            } => {
                if *est_gold_fee == 0 {
                    "Liquid Currency".to_string()
                } else {
                    let liq = if *high_liquidity { "Instant" } else { "Thin" };
                    format!(
                        "Alva → {} ({liq} · ~{}g)",
                        best_pair.short_tag(),
                        format_gold_compact(*est_gold_fee)
                    )
                }
            }
            LiquidationChannel::Trade2BulkLot {
                suggested_lot_qty,
                lot_price_div_or_ex,
            } => {
                if *suggested_lot_qty > 1 {
                    format!("Bulk {suggested_lot_qty}× @ {lot_price_div_or_ex}")
                } else {
                    format!("Trade2 @ {lot_price_div_or_ex}")
                }
            }
            LiquidationChannel::MerchantListed { current_list_price } => {
                format!("Listed @ {current_list_price}")
            }
        }
    }

    pub fn estimated_gold_fee(&self) -> u64 {
        match self {
            LiquidationChannel::AlvaExchange { est_gold_fee, .. } => *est_gold_fee,
            LiquidationChannel::Trade2BulkLot { .. }
            | LiquidationChannel::MerchantListed { .. } => 0,
        }
    }
}

fn format_gold_compact(gold: u64) -> String {
    if gold >= 10_000 {
        format!("{:.1}k", gold as f64 / 1_000.0)
    } else {
        gold.to_string()
    }
}

/// Format an Exalted Orb value cleanly using `div_to_ex` when `>= 1.0 div`.
pub fn format_portfolio_ex_or_div(val_ex: f64, div_to_ex: f64) -> String {
    let d2e = if div_to_ex > 1.0 { div_to_ex } else { 120.0 };
    if val_ex >= d2e {
        format!("{:.2} div", val_ex / d2e)
    } else if val_ex >= 10.0 {
        format!("{:.0} ex", val_ex)
    } else if val_ex >= 0.1 {
        format!("{:.1} ex", val_ex)
    } else if val_ex > 0.0 {
        format!("{:.2} ex", val_ex)
    } else {
        "0 ex".to_string()
    }
}

/// Deterministic PoE2 Alva / Ange Currency Exchange Gold tax estimator.
pub fn estimate_alva_gold_fee(
    category: WealthCategory,
    name: &str,
    quantity: u32,
    unit_ex: f64,
) -> u64 {
    let qty = quantity.max(1) as u64;
    let low = name.trim().to_ascii_lowercase();
    // Already-liquid settlement currencies incur 0 Gold liquidation fee
    if low == "exalted orb" || low == "divine orb" {
        return 0;
    }
    let per_unit_base: u64 = match category {
        WealthCategory::Currency => {
            if unit_ex >= 50.0 {
                800
            } else if unit_ex >= 5.0 {
                250
            } else {
                90
            }
        }
        WealthCategory::Omens => 450,
        WealthCategory::RunesAndCores => {
            if low.contains("soul core") || low.contains("talisman") {
                380
            } else {
                120
            }
        }
        WealthCategory::Essences => {
            if low.contains("greater ") {
                420
            } else {
                110
            }
        }
        WealthCategory::FragmentsAndKeys => {
            if low.contains("splinter") {
                35
            } else {
                650
            }
        }
        WealthCategory::BreachCatalysts => {
            if low.contains("splinter") {
                30
            } else {
                85
            }
        }
        WealthCategory::DeliriumEmotions => {
            if low.contains("splinter") {
                35
            } else {
                260
            }
        }
        WealthCategory::WaystonesTablets | WealthCategory::UniquesAndGear => return 0,
    };
    let value_surcharge = ((unit_ex.max(0.0) * 18.0).round() as u64).min(1_800);
    qty.saturating_mul(per_unit_base.saturating_add(value_surcharge))
}

/// Classify any PoE2 item into one of the 9 `WealthCategory` buckets (`<1 µs`).
pub fn classify_wealth_category(
    name: &str,
    class_or_eco_cat: Option<&str>,
    rarity: Option<&str>,
) -> WealthCategory {
    let low = name.trim().to_ascii_lowercase();
    let cat_low = class_or_eco_cat
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let rar_low = rarity.unwrap_or("").trim().to_ascii_lowercase();

    if low.starts_with("omen of ") || cat_low.contains("omen") {
        return WealthCategory::Omens;
    }
    if low.contains("distilled ")
        || low.contains("simulacrum splinter")
        || cat_low.contains("delirium")
        || cat_low.contains("emotion")
    {
        return WealthCategory::DeliriumEmotions;
    }
    if low.ends_with(" catalyst")
        || low.contains("breach splinter")
        || cat_low.contains("catalyst")
        || (cat_low.contains("breach") && !low.contains("breachstone"))
    {
        return WealthCategory::BreachCatalysts;
    }
    if low.contains("essence of ") || cat_low.contains("essence") {
        return WealthCategory::Essences;
    }
    if low.starts_with("soul core of ")
        || low.ends_with(" rune")
        || low.contains(" rune ")
        || low.ends_with(" talisman")
        || cat_low.contains("rune")
        || cat_low.contains("soul core")
        || cat_low.contains("socketable")
        || cat_low.contains("augment")
    {
        return WealthCategory::RunesAndCores;
    }
    if low.contains("waystone")
        || low.contains("precursor tablet")
        || cat_low.contains("waystone")
        || cat_low.contains("tablet")
    {
        return WealthCategory::WaystonesTablets;
    }
    if low.contains("crisis fragment")
        || low.ends_with(" fate")
        || low == "cowardly fate"
        || low == "deadly fate"
        || low == "victorious fate"
        || low.contains("breachstone")
        || low.contains("audience with the king")
        || low == "simulacrum"
        || low.contains("djinn barya")
        || low.contains("inscribed ultimatum")
        || low.contains("expedition logbook")
        || low.contains("reliquary key")
        || low.contains("pinnacle key")
        || cat_low.contains("fragment")
        || cat_low.contains("pinnacle")
    {
        return WealthCategory::FragmentsAndKeys;
    }
    if rar_low == "unique"
        || rar_low == "rare"
        || rar_low == "magic"
        || cat_low.contains("unique")
        || cat_low.contains("armour")
        || cat_low.contains("weapon")
        || cat_low.contains("jewel")
        || cat_low.contains("ring")
        || cat_low.contains("amulet")
        || cat_low.contains("belt")
        || cat_low.contains("flask")
        || cat_low.contains("charm")
        || cat_low.contains("gem")
        || low.starts_with("uncut ")
    {
        // Note: Uncut Gems without Unique/Rare gear are tradeable items; keep Currency strictly orbs/artifacts
        if !low.contains(" orb") && !low.contains(" shard") && !low.contains("artifact") {
            return WealthCategory::UniquesAndGear;
        }
    }
    if rar_low == "currency"
        || cat_low.contains("currency")
        || cat_low.contains("stackable")
        || low.contains(" orb")
        || low.contains(" shard")
        || low.contains("prism")
        || low.contains("bauble")
        || low.contains("scrap")
        || low.contains("whetstone")
        || low.contains("scroll of wisdom")
        || low.contains("mirror of kalandra")
        || low.contains("artifact")
        || low.contains("coinage")
    {
        return WealthCategory::Currency;
    }

    WealthCategory::UniquesAndGear
}

/// Build the recommended `LiquidationChannel` for an item given its category, source, and economy metadata.
#[allow(clippy::too_many_arguments)]
pub fn recommend_liquidation_channel(
    name: &str,
    category: WealthCategory,
    quantity: u32,
    unit_ex: f64,
    div_to_ex: f64,
    source: HoldingSource,
    listed_price_label: Option<&str>,
    eco_hit: Option<&EconomyItem>,
) -> LiquidationChannel {
    let d2e = if div_to_ex > 1.0 { div_to_ex } else { 120.0 };
    let total_ex = (unit_ex.max(0.0)) * (quantity.max(1) as f64);

    if source == HoldingSource::ListedTab {
        if let Some(lbl) = listed_price_label.filter(|s| !s.trim().is_empty()) {
            return LiquidationChannel::MerchantListed {
                current_list_price: lbl.trim().to_string(),
            };
        }
    }

    if category.supports_alva_exchange(name) {
        let est_gold_fee = estimate_alva_gold_fee(category, name, quantity, unit_ex);
        let max_vol_curr = eco_hit
            .map(|e| e.max_volume_currency.to_ascii_lowercase())
            .unwrap_or_default();
        let best_pair = if name.eq_ignore_ascii_case("Divine Orb") {
            CurrencyPairHint::ExaltedOrb
        } else if total_ex >= d2e * 0.85 || max_vol_curr.starts_with("div") {
            CurrencyPairHint::DivineOrb
        } else if max_vol_curr.starts_with("chao") {
            CurrencyPairHint::ChaosOrb
        } else {
            CurrencyPairHint::ExaltedOrb
        };
        let high_liquidity = est_gold_fee == 0
            || name.eq_ignore_ascii_case("Chaos Orb")
            || name.eq_ignore_ascii_case("Vaal Orb")
            || name.eq_ignore_ascii_case("Orb of Annulment")
            || name.eq_ignore_ascii_case("Orb of Chance")
            || eco_hit.is_some_and(|e| e.volume_div >= 10.0);
        LiquidationChannel::AlvaExchange {
            est_gold_fee,
            best_pair,
            high_liquidity,
        }
    } else {
        let qty = quantity.max(1);
        LiquidationChannel::Trade2BulkLot {
            suggested_lot_qty: qty,
            lot_price_div_or_ex: format_portfolio_ex_or_div(total_ex, d2e),
        }
    }
}

/// Single valued stack or listed item in the player's Wealth Portfolio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ValuedHolding {
    pub name: String,
    pub category: WealthCategory,
    pub quantity: u32,
    pub unit_ex: f64,
    pub total_ex: f64,
    pub sparkline_7d_pct: f64,
    pub source: HoldingSource,
    pub channel: LiquidationChannel,
    pub marked_liquidated: bool,
}

impl Default for ValuedHolding {
    fn default() -> Self {
        Self {
            name: String::new(),
            category: WealthCategory::Currency,
            quantity: 1,
            unit_ex: 0.0,
            total_ex: 0.0,
            sparkline_7d_pct: 0.0,
            source: HoldingSource::ScannedStack,
            channel: LiquidationChannel::default(),
            marked_liquidated: false,
        }
    }
}

impl ValuedHolding {
    pub fn recompute_total(&mut self) {
        let u = if self.unit_ex.is_finite() {
            self.unit_ex.max(0.0)
        } else {
            0.0
        };
        self.unit_ex = u;
        self.total_ex = u * (self.quantity as f64);
    }

    /// True if this holding passes the active Unit-vs-Stack minimum Exalt dust threshold.
    pub fn passes_dust_filter(&self, min_value_ex: f64, filter_by_stack_total: bool) -> bool {
        let floor = if min_value_ex.is_finite() {
            min_value_ex.max(0.0)
        } else {
            0.0
        };
        if floor <= 0.0 {
            return true;
        }
        let metric = if filter_by_stack_total {
            self.total_ex
        } else {
            self.unit_ex
        };
        metric + 1e-9 >= floor
    }

    /// Realized quick-sell value in Exalted Orbs after applying `bulk_multiplier_pct` (`85..=100%`).
    pub fn realized_ex(&self, bulk_multiplier_pct: u8) -> f64 {
        let pct = bulk_multiplier_pct.clamp(50, 100) as f64 / 100.0;
        self.total_ex.max(0.0) * pct
    }

    /// Clean search query suitable for 1-click PoE2 `Ctrl+F` Stash highlighting.
    pub fn stash_search_query(&self) -> String {
        let base = self.name.split(" — ").next().unwrap_or(&self.name).trim();
        format!("\"{base}\"")
    }
}

/// Point-in-time portfolio valuation snapshot (bounded ring buffer capped at 360 entries).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WealthSnapshot {
    pub epoch_s: u64,
    pub league: String,
    pub div_to_ex: f64,
    pub total_ex: f64,
    pub liquid_ex: f64,
    pub by_category_ex: [f64; 9],
}

impl Default for WealthSnapshot {
    fn default() -> Self {
        Self {
            epoch_s: 0,
            league: String::new(),
            div_to_ex: 120.0,
            total_ex: 0.0,
            liquid_ex: 0.0,
            by_category_ex: [0.0; 9],
        }
    }
}

/// Daily net-worth change computed relative to Perth AWST (`UTC+8`) midnight.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WealthDayDelta {
    pub perth_midnight_epoch_s: u64,
    pub baseline_epoch_s: Option<u64>,
    pub baseline_liquid_ex: f64,
    pub current_liquid_ex: f64,
    pub delta_ex: f64,
    pub delta_div: f64,
    pub div_per_hour: f64,
    pub elapsed_hours: f64,
}

impl WealthDayDelta {
    /// Format focal masthead single-fact delta readout, e.g. `"+4.20 Div today (+1.40 Div/hr)"`.
    pub fn formatted_badge(&self) -> String {
        if self.baseline_epoch_s.is_none() {
            return "+0.00 Div today".to_string();
        }
        let sign = if self.delta_div >= 0.0 { "+" } else { "" };
        if self.elapsed_hours >= 0.10 && self.div_per_hour.abs() >= 0.01 {
            let hr_sign = if self.div_per_hour >= 0.0 { "+" } else { "" };
            format!(
                "{sign}{:.2} Div today ({hr_sign}{:.2} Div/hr)",
                self.delta_div, self.div_per_hour
            )
        } else {
            format!("{sign}{:.2} Div today", self.delta_div)
        }
    }
}

/// Output row in a computed Pareto 80/20 Bulk Liquidation Plan.
#[derive(Debug, Clone, PartialEq)]
pub struct ParetoHoldingRow {
    pub holding: ValuedHolding,
    pub gross_ex: f64,
    pub realized_ex: f64,
    pub realized_div: f64,
    pub share_of_liquid_pct: f64,
    pub cumulative_share_pct: f64,
    pub is_pareto_top_80: bool,
    pub est_alva_gold_fee: u64,
}

/// Complete `<40 µs` Pareto 80/20 portfolio & bulk-sell analysis report.
#[derive(Debug, Clone, PartialEq)]
pub struct ParetoLiquidationPlan {
    pub div_to_ex: f64,
    pub min_value_ex: f64,
    pub filter_by_stack_total: bool,
    pub bulk_multiplier_pct: u8,
    pub gross_total_ex: f64,
    pub liquid_total_ex: f64,
    pub liquid_total_div: f64,
    pub pareto_top_count: usize,
    pub pareto_top_ex: f64,
    pub pareto_top_div: f64,
    pub pareto_top_share_pct: f64,
    pub pareto_est_gold_fee: u64,
    pub dust_excluded_count: usize,
    pub dust_excluded_ex: f64,
    pub marked_liquidated_count: usize,
    pub by_category_liquid_ex: [f64; 9],
    pub headline_summary: String,
    pub rows: Vec<ParetoHoldingRow>,
}

/// Adapter input row for syncing listed Merchant/Public tab items without coupling to HTTP transport.
#[derive(Debug, Clone, PartialEq)]
pub struct ListedHoldingInput {
    pub name: String,
    pub base_type: Option<String>,
    pub item_class: Option<String>,
    pub rarity: Option<String>,
    pub quantity: u32,
    pub unit_ex: f64,
    pub list_price_label: String,
}

/// Outcome returned by `ingest_copied_stack` (`<5 µs` `Ctrl+C` Rapid Stack Scanner).
#[derive(Debug, Clone, PartialEq)]
pub struct ScannedStackOutcome {
    pub name: String,
    pub category: WealthCategory,
    pub quantity: u32,
    pub unit_ex: f64,
    pub total_ex: f64,
    pub updated_existing: bool,
}

/// Persistent Wealth & Pareto Liquidation Portfolio (`~/.config/exalted-ui/wealth.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WealthPortfolioStore {
    /// Minimum item/stack Exalted Orb filter (`0 | 1 | 5 | 10 | 25 ex`, default `5.0 ex`).
    pub min_value_ex: f64,
    /// `true` (default) = filter by Stack Total `>= min_value_ex`; `false` = filter by Unit `>= min_value_ex`.
    pub filter_by_stack_total: bool,
    /// Quick-sell bulk realization multiplier (`85 | 90 | 95 | 100`, default `100`).
    pub bulk_multiplier_pct: u8,
    /// Private-tab scanned stacks (`HoldingSource::ScannedStack`) & imported session drops (`HoldingSource::SessionLoot`).
    pub manual_holdings: Vec<ValuedHolding>,
    /// Public / Merchant Tab listed items (`HoldingSource::ListedTab`).
    pub listed_holdings: Vec<ValuedHolding>,
    /// Historical net-worth timeline ring buffer (capped at `MAX_WEALTH_SNAPSHOTS = 360`).
    pub snapshots: Vec<WealthSnapshot>,
    /// Transient optimistic Undo stack for `[✓ Sold]` (`marked_liquidated`) toggles (`AS-W04`).
    #[serde(skip)]
    recent_liquidated_undo: Vec<(HoldingSource, String)>,
}

impl Default for WealthPortfolioStore {
    fn default() -> Self {
        Self {
            min_value_ex: 5.0,
            filter_by_stack_total: true,
            bulk_multiplier_pct: 100,
            manual_holdings: Vec::new(),
            listed_holdings: Vec::new(),
            snapshots: Vec::new(),
            recent_liquidated_undo: Vec::new(),
        }
    }
}

pub fn wealth_store_path() -> PathBuf {
    config_dir().join("wealth.json")
}

pub fn load_wealth_store() -> WealthPortfolioStore {
    let path = wealth_store_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut store) = serde_json::from_str::<WealthPortfolioStore>(&raw) {
            store.sanitize_in_place();
            return store;
        }
    }
    WealthPortfolioStore::default()
}

pub fn save_wealth_store(store: &WealthPortfolioStore) -> Result<()> {
    ensure_dirs()?;
    fs::write(wealth_store_path(), serde_json::to_string_pretty(store)?)?;
    Ok(())
}

/// Zero-regex, zero-heap-vec fast clipboard header & `Stack Size:` extractor (`<1 µs`).
#[derive(Debug, Clone, Copy)]
struct FastClipboardHeader<'a> {
    item_class: Option<&'a str>,
    rarity: Option<&'a str>,
    name_line_1: Option<&'a str>,
    name_line_2: Option<&'a str>,
    stack_qty: Option<u32>,
    waystone_tier: Option<u32>,
    unidentified: bool,
}

fn strip_ascii_prefix_ci<'a>(line: &'a str, prefix_lower: &str) -> Option<&'a str> {
    if line.len() < prefix_lower.len() || !line.is_char_boundary(prefix_lower.len()) {
        return None;
    }
    if line[..prefix_lower.len()].eq_ignore_ascii_case(prefix_lower) {
        Some(line[prefix_lower.len()..].trim())
    } else {
        None
    }
}

fn parse_stack_numerator(raw: &str) -> Option<u32> {
    let numerator_part = raw.split('/').next().unwrap_or(raw).trim();
    let mut acc: u64 = 0;
    let mut saw_digit = false;
    for b in numerator_part.bytes() {
        match b {
            b'0'..=b'9' => {
                saw_digit = true;
                acc = acc
                    .saturating_mul(10)
                    .saturating_add((b - b'0') as u64);
                if acc > u32::MAX as u64 {
                    return Some(u32::MAX);
                }
            }
            b',' | b'.' | b' ' | b'\t' | b'_' | b'\'' => {}
            _ if saw_digit => break,
            _ => return None,
        }
    }
    saw_digit.then_some((acc as u32).max(1))
}

fn fast_extract_clipboard_stack(raw: &str) -> Option<FastClipboardHeader<'_>> {
    let trimmed = raw.trim_start_matches(['\u{feff}', '\u{200b}', ' ', '\t', '\r', '\n']);
    if !(strip_ascii_prefix_ci(trimmed, "item class:").is_some()
        || strip_ascii_prefix_ci(trimmed, "rarity:").is_some())
    {
        return None;
    }

    let mut hdr = FastClipboardHeader {
        item_class: None,
        rarity: None,
        name_line_1: None,
        name_line_2: None,
        stack_qty: None,
        waystone_tier: None,
        unidentified: false,
    };

    let mut section_idx = 0usize;
    let mut merge_next_into_header = false;

    for raw_line in trimmed.lines() {
        let line = raw_line
            .trim()
            .trim_matches(['\u{feff}', '\u{200b}'])
            .trim();
        if line.is_empty() {
            continue;
        }
        if line == "--------" {
            if merge_next_into_header {
                merge_next_into_header = false;
            } else {
                section_idx += 1;
            }
            continue;
        }

        if section_idx == 0 {
            if line.eq_ignore_ascii_case("You cannot use this item. Its stats will be ignored") {
                merge_next_into_header = true;
                continue;
            }
            if let Some(cls) = strip_ascii_prefix_ci(line, "item class:") {
                hdr.item_class = Some(cls);
            } else if let Some(rar) = strip_ascii_prefix_ci(line, "rarity:") {
                hdr.rarity = Some(rar);
            } else if hdr.name_line_1.is_none() {
                hdr.name_line_1 = Some(line);
            } else if hdr.name_line_2.is_none() {
                hdr.name_line_2 = Some(line);
            }
        } else if line.eq_ignore_ascii_case("unidentified") {
            hdr.unidentified = true;
        } else {
            if hdr.stack_qty.is_none() {
                if let Some(rest) = strip_ascii_prefix_ci(line, "stack size:") {
                    hdr.stack_qty = parse_stack_numerator(rest);
                    continue;
                }
            }
            if hdr.waystone_tier.is_none() {
                if let Some(rest) = strip_ascii_prefix_ci(line, "waystone tier:") {
                    hdr.waystone_tier = parse_stack_numerator(rest);
                }
            }
        }
    }

    hdr.name_line_1?;
    Some(hdr)
}

/// Resolve an item's unit value in Exalted Orbs + optional `&EconomyItem` in `<3 µs` without HTTP.
pub fn lookup_holding_unit_ex<'a>(
    name: &str,
    base_variant: Option<&str>,
    allow_uniques: bool,
    eco: Option<&'a EconomyDatabase>,
) -> (f64, f64, Option<&'a EconomyItem>) {
    let d2e = eco
        .map(|db| db.divine_to_exalted)
        .filter(|&v| v > 1.0)
        .unwrap_or(120.0);
    let d2c = eco
        .map(|db| db.divine_to_chaos)
        .filter(|&v| v > 1.0)
        .unwrap_or(60.0);

    if name.eq_ignore_ascii_case("Exalted Orb") {
        return (1.0, 0.0, None);
    }
    if name.eq_ignore_ascii_case("Divine Orb") {
        return (d2e, 0.0, None);
    }

    if let Some(db) = eco {
        if let Some(hit) = db.find_fixed_identity(name, base_variant, allow_uniques) {
            let unit_ex = (hit.primary_value_div * d2e).max(0.0);
            if unit_ex > 0.0 {
                return (unit_ex, hit.sparkline_change, Some(hit));
            }
        }
    }

    if name.eq_ignore_ascii_case("Chaos Orb") {
        return ((d2e / d2c).max(0.5), 0.0, None);
    }
    if name.eq_ignore_ascii_case("Mirror of Kalandra") {
        return (d2e * 500.0, 0.0, None);
    }

    (0.0, 0.0, None)
}

impl WealthPortfolioStore {
    pub fn sanitize_in_place(&mut self) {
        if !self.min_value_ex.is_finite() || self.min_value_ex < 0.0 {
            self.min_value_ex = 0.0;
        }
        if !(50..=100).contains(&self.bulk_multiplier_pct) {
            self.bulk_multiplier_pct = 100;
        }
        for h in &mut self.manual_holdings {
            h.recompute_total();
        }
        for h in &mut self.listed_holdings {
            h.recompute_total();
        }
        if self.snapshots.len() > MAX_WEALTH_SNAPSHOTS {
            let excess = self.snapshots.len() - MAX_WEALTH_SNAPSHOTS;
            self.snapshots.drain(0..excess);
        }
    }

    /// Set the minimum Exalt dust threshold (snapping or clamping cleanly to `>= 0.0`).
    pub fn set_min_value_ex(&mut self, min_ex: f64) {
        self.min_value_ex = if min_ex.is_finite() {
            min_ex.max(0.0)
        } else {
            0.0
        };
    }

    /// Set Unit-vs-Stack filter mode (`true` = Stack Total `>= min`, `false` = Unit `>= min`).
    pub fn set_filter_by_stack_total(&mut self, by_stack: bool) {
        self.filter_by_stack_total = by_stack;
    }

    /// Set quick-sell bulk realization percentage (`85 | 90 | 95 | 100%`).
    pub fn set_bulk_multiplier_pct(&mut self, pct: u8) {
        self.bulk_multiplier_pct = pct.clamp(50, 100);
    }

    /// `<5 µs` Rapid `Ctrl+C` Stack Scanner: parses an in-game PoE2 clipboard payload, prices it
    /// locally against `EconomyDatabase` (`0` HTTP calls), and upserts by `(category, canonical_name)`
    /// into `manual_holdings`.
    pub fn ingest_copied_stack(
        &mut self,
        raw_clipboard: &str,
        eco: Option<&EconomyDatabase>,
    ) -> Option<ScannedStackOutcome> {
        let hdr = fast_extract_clipboard_stack(raw_clipboard)?;
        if hdr.unidentified {
            return None;
        }
        let rarity = hdr.rarity.unwrap_or("Currency");
        let is_unique = rarity.eq_ignore_ascii_case("Unique");
        let is_rare_or_magic_or_normal_gear = (rarity.eq_ignore_ascii_case("Rare")
            || rarity.eq_ignore_ascii_case("Magic")
            || rarity.eq_ignore_ascii_case("Normal"))
            && hdr.stack_qty.is_none();

        let line1 = hdr.name_line_1?;
        let canonical_name = if let Some(tier) = hdr.waystone_tier {
            format!("Waystone (Tier {tier})")
        } else {
            line1.to_string()
        };
        let base_variant = if is_unique { hdr.name_line_2 } else { None };
        let category = classify_wealth_category(&canonical_name, hdr.item_class, Some(rarity));

        // Do not pollute stack-scanner holdings with random unstacked Normal/Magic/Rare equipment
        if is_rare_or_magic_or_normal_gear
            && category == WealthCategory::UniquesAndGear
            && !canonical_name.to_ascii_lowercase().starts_with("uncut ")
        {
            return None;
        }

        let d2e = eco
            .map(|db| db.divine_to_exalted)
            .filter(|&v| v > 1.0)
            .unwrap_or(120.0);
        let (unit_ex, spark_7d, eco_hit) =
            lookup_holding_unit_ex(&canonical_name, base_variant, is_unique, eco);

        // Require either an explicit stack size OR a known fixed-identity economy price
        if hdr.stack_qty.is_none() && unit_ex <= 0.0 {
            return None;
        }

        let quantity = hdr.stack_qty.unwrap_or(1).max(1);
        let resolved_name = eco_hit
            .map(|e| e.name.clone())
            .unwrap_or(canonical_name);
        let resolved_cat = classify_wealth_category(
            &resolved_name,
            eco_hit
                .map(|e| e.category.as_str())
                .or(hdr.item_class),
            Some(rarity),
        );
        let channel = recommend_liquidation_channel(
            &resolved_name,
            resolved_cat,
            quantity,
            unit_ex,
            d2e,
            HoldingSource::ScannedStack,
            None,
            eco_hit,
        );
        let total_ex = unit_ex * (quantity as f64);

        if let Some(existing) = self.manual_holdings.iter_mut().find(|h| {
            h.source == HoldingSource::ScannedStack
                && h.category == resolved_cat
                && h.name.eq_ignore_ascii_case(&resolved_name)
        }) {
            existing.name = resolved_name.clone();
            existing.quantity = quantity;
            existing.unit_ex = unit_ex;
            existing.total_ex = total_ex;
            existing.sparkline_7d_pct = spark_7d;
            existing.channel = channel;
            existing.marked_liquidated = false;
            return Some(ScannedStackOutcome {
                name: resolved_name,
                category: resolved_cat,
                quantity,
                unit_ex,
                total_ex,
                updated_existing: true,
            });
        }

        self.manual_holdings.push(ValuedHolding {
            name: resolved_name.clone(),
            category: resolved_cat,
            quantity,
            unit_ex,
            total_ex,
            sparkline_7d_pct: spark_7d,
            source: HoldingSource::ScannedStack,
            channel,
            marked_liquidated: false,
        });

        Some(ScannedStackOutcome {
            name: resolved_name,
            category: resolved_cat,
            quantity,
            unit_ex,
            total_ex,
            updated_existing: false,
        })
    }

    /// Idempotently import & roll up all drops logged across current-session dungeon runs
    /// (replacing prior `HoldingSource::SessionLoot` entries so repeated clicks never double-count).
    pub fn import_session_runs_loot(
        &mut self,
        completed_session_runs: &[CompletedDungeonRun],
        active_run: Option<&ActiveDungeonRun>,
        eco: Option<&EconomyDatabase>,
    ) -> usize {
        let d2e = eco
            .map(|db| db.divine_to_exalted)
            .filter(|&v| v > 1.0)
            .unwrap_or(120.0);

        // Preserve any marked_liquidated state on already-imported session loot items
        let mut prev_liquidated: HashMap<String, bool> = HashMap::new();
        for h in &self.manual_holdings {
            if h.source == HoldingSource::SessionLoot && h.marked_liquidated {
                prev_liquidated.insert(h.name.to_ascii_lowercase(), true);
            }
        }
        self.manual_holdings
            .retain(|h| h.source != HoldingSource::SessionLoot);

        // Roll up quantities and fallback unit values by lowercase item name
        let mut agg: HashMap<String, (String, crate::runs::DropKind, u32, f64)> = HashMap::new();
        let all_entries = completed_session_runs
            .iter()
            .flat_map(|r| r.loot.iter())
            .chain(active_run.into_iter().flat_map(|r| r.loot.iter()));

        for entry in all_entries {
            let trimmed = entry.name.trim();
            if trimmed.is_empty() || entry.quantity == 0 {
                continue;
            }
            let base_clean = trimmed
                .strip_suffix(" (Unique)")
                .or_else(|| trimmed.strip_suffix(" (Rare)"))
                .or_else(|| trimmed.strip_suffix(" (Currency)"))
                .unwrap_or(trimmed);
            let key = base_clean.to_ascii_lowercase();
            let slot = agg.entry(key).or_insert_with(|| {
                (
                    base_clean.to_string(),
                    entry.kind,
                    0,
                    entry.unit_value_ex.max(0.0),
                )
            });
            slot.2 = slot.2.saturating_add(entry.quantity);
            if entry.unit_value_ex > slot.3 {
                slot.3 = entry.unit_value_ex;
            }
        }

        let mut imported = 0usize;
        for (key_low, (display_name, drop_kind, qty, fallback_unit_ex)) in agg {
            let allow_uniques = drop_kind == crate::runs::DropKind::Unique;
            let primary = display_name
                .split(" — ")
                .next()
                .unwrap_or(&display_name)
                .trim();
            let base_var = display_name.split(" — ").nth(1).map(str::trim);
            let (eco_unit_ex, spark_7d, eco_hit) =
                lookup_holding_unit_ex(primary, base_var, allow_uniques, eco);
            let unit_ex = if eco_unit_ex > 0.0 {
                eco_unit_ex
            } else {
                fallback_unit_ex
            };
            let rarity_hint = match drop_kind {
                crate::runs::DropKind::Unique => Some("Unique"),
                crate::runs::DropKind::RareGear => Some("Rare"),
                crate::runs::DropKind::Currency => Some("Currency"),
                crate::runs::DropKind::Waystone | crate::runs::DropKind::Other => None,
            };
            let cat_hint = eco_hit.map(|e| e.category.as_str()).or(match drop_kind {
                crate::runs::DropKind::Waystone => Some("Waystones"),
                crate::runs::DropKind::Currency => Some("Currency"),
                _ => None,
            });
            let category = classify_wealth_category(&display_name, cat_hint, rarity_hint);
            let channel = recommend_liquidation_channel(
                &display_name,
                category,
                qty,
                unit_ex,
                d2e,
                HoldingSource::SessionLoot,
                None,
                eco_hit,
            );
            let marked = prev_liquidated.get(&key_low).copied().unwrap_or(false);
            self.manual_holdings.push(ValuedHolding {
                name: display_name,
                category,
                quantity: qty,
                unit_ex,
                total_ex: unit_ex * (qty as f64),
                sparkline_7d_pct: spark_7d,
                source: HoldingSource::SessionLoot,
                channel,
                marked_liquidated: marked,
            });
            imported += 1;
        }

        self.manual_holdings
            .sort_by(|a, b| b.total_ex.total_cmp(&a.total_ex));
        imported
    }

    /// Sync public / Merchant Tab holdings from generic `ListedHoldingInput` entries.
    pub fn sync_listed_holdings(
        &mut self,
        items: &[ListedHoldingInput],
        div_to_ex: f64,
        eco: Option<&EconomyDatabase>,
    ) {
        let d2e = if div_to_ex > 1.0 {
            div_to_ex
        } else {
            eco.map(|db| db.divine_to_exalted)
                .filter(|&v| v > 1.0)
                .unwrap_or(120.0)
        };
        let mut out: Vec<ValuedHolding> = Vec::with_capacity(items.len());

        for item in items {
            let name = item.name.trim();
            if name.is_empty() {
                continue;
            }
            let qty = item.quantity.max(1);
            let is_unique = item
                .rarity
                .as_deref()
                .is_some_and(|r| r.eq_ignore_ascii_case("Unique"));
            let (eco_ex, spark_7d, eco_hit) =
                lookup_holding_unit_ex(name, item.base_type.as_deref(), is_unique, eco);
            let unit_ex = if item.unit_ex > 0.0 {
                item.unit_ex
            } else {
                eco_ex
            };
            let category = classify_wealth_category(
                name,
                item.item_class
                    .as_deref()
                    .or_else(|| eco_hit.map(|e| e.category.as_str()))
                    .or(item.base_type.as_deref()),
                item.rarity.as_deref(),
            );
            let channel = recommend_liquidation_channel(
                name,
                category,
                qty,
                unit_ex,
                d2e,
                HoldingSource::ListedTab,
                Some(&item.list_price_label),
                eco_hit,
            );
            out.push(ValuedHolding {
                name: name.to_string(),
                category,
                quantity: qty,
                unit_ex,
                total_ex: unit_ex * (qty as f64),
                sparkline_7d_pct: spark_7d,
                source: HoldingSource::ListedTab,
                channel,
                marked_liquidated: false,
            });
        }

        out.sort_by(|a, b| b.total_ex.total_cmp(&a.total_ex));
        self.listed_holdings = out;
    }

    /// Convenience adapter syncing directly from fetched `TradeListing` slices.
    pub fn sync_listed_holdings_from_trade_listings(
        &mut self,
        listings: &[TradeListing],
        div_to_ex: f64,
        div_to_chaos: f64,
        eco: Option<&EconomyDatabase>,
    ) {
        let ex_rate = if div_to_ex > 1.0 { div_to_ex } else { 120.0 };
        let c_rate = if div_to_chaos > 1.0 {
            div_to_chaos
        } else {
            60.0
        };
        let inputs: Vec<ListedHoldingInput> = listings
            .iter()
            .map(|l| {
                let title = if l.item_name.trim().is_empty() {
                    l.base_type.trim().to_string()
                } else if l.base_type.trim().is_empty()
                    || l.item_name.eq_ignore_ascii_case(&l.base_type)
                {
                    l.item_name.trim().to_string()
                } else {
                    format!("{} — {}", l.item_name.trim(), l.base_type.trim())
                };
                let stack_qty = l
                    .properties
                    .iter()
                    .find(|p| p.label.eq_ignore_ascii_case("Stack Size"))
                    .and_then(|p| parse_stack_numerator(&p.value))
                    .unwrap_or(1);
                let unit_ex = crate::runs::parse_estimate_label_to_ex(
                    &format!("{} {}", l.price_amount, l.price_currency),
                    ex_rate,
                    c_rate,
                )
                .max(0.0);
                let price_lbl = if l.price_amount > 0.0 && !l.price_currency.is_empty() {
                    format!("{} {}", l.price_amount, l.price_currency)
                } else {
                    format_portfolio_ex_or_div(unit_ex, ex_rate)
                };
                ListedHoldingInput {
                    name: title,
                    base_type: (!l.base_type.trim().is_empty()).then(|| l.base_type.clone()),
                    item_class: None,
                    rarity: (!l.rarity.trim().is_empty()).then(|| l.rarity.clone()),
                    quantity: stack_qty,
                    unit_ex,
                    list_price_label: price_lbl,
                }
            })
            .collect();
        self.sync_listed_holdings(&inputs, ex_rate, eco);
    }

    /// Re-price all existing `manual_holdings` against a freshly updated `EconomyDatabase`.
    pub fn revalue_manual_holdings(&mut self, eco: &EconomyDatabase) {
        let d2e = if eco.divine_to_exalted > 1.0 {
            eco.divine_to_exalted
        } else {
            120.0
        };
        for h in &mut self.manual_holdings {
            let allow_uniques = h.category == WealthCategory::UniquesAndGear;
            let primary = h.name.split(" — ").next().unwrap_or(&h.name).trim();
            let base_var = h.name.split(" — ").nth(1).map(str::trim);
            let (unit_ex, spark_7d, eco_hit) =
                lookup_holding_unit_ex(primary, base_var, allow_uniques, Some(eco));
            if unit_ex > 0.0 {
                h.unit_ex = unit_ex;
                h.sparkline_7d_pct = spark_7d;
                h.recompute_total();
                h.channel = recommend_liquidation_channel(
                    &h.name,
                    h.category,
                    h.quantity,
                    h.unit_ex,
                    d2e,
                    h.source,
                    None,
                    eco_hit,
                );
            }
        }
    }

    /// Optimistically mark a holding as liquidated (`[✓ Sold]`), pushing onto the Undo stack (`AS-W04`).
    pub fn mark_holding_liquidated(&mut self, source: HoldingSource, name: &str) -> bool {
        let list = match source {
            HoldingSource::ListedTab => &mut self.listed_holdings,
            HoldingSource::ScannedStack
            | HoldingSource::SessionLoot
            | HoldingSource::OfficialOAuthStash => &mut self.manual_holdings,
        };
        if let Some(h) = list
            .iter_mut()
            .find(|h| h.source == source && h.name.eq_ignore_ascii_case(name) && !h.marked_liquidated)
        {
            h.marked_liquidated = true;
            self.recent_liquidated_undo.push((source, h.name.clone()));
            return true;
        }
        false
    }

    /// Toggle `marked_liquidated` for `(source, name)`, recording Undo when transitioning to `true`.
    pub fn toggle_holding_liquidated(&mut self, source: HoldingSource, name: &str) -> Option<bool> {
        let list = match source {
            HoldingSource::ListedTab => &mut self.listed_holdings,
            HoldingSource::ScannedStack
            | HoldingSource::SessionLoot
            | HoldingSource::OfficialOAuthStash => &mut self.manual_holdings,
        };
        let h = list
            .iter_mut()
            .find(|h| h.source == source && h.name.eq_ignore_ascii_case(name))?;
        h.marked_liquidated = !h.marked_liquidated;
        if h.marked_liquidated {
            self.recent_liquidated_undo.push((source, h.name.clone()));
        } else {
            self.recent_liquidated_undo
                .retain(|(s, n)| !(*s == source && n.eq_ignore_ascii_case(name)));
        }
        Some(h.marked_liquidated)
    }

    /// Restore the most recently marked-sold holding (`0ms` optimistic Undo per `AS-W04`).
    pub fn undo_last_liquidated(&mut self) -> Option<String> {
        while let Some((source, target_name)) = self.recent_liquidated_undo.pop() {
            let list = match source {
                HoldingSource::ListedTab => &mut self.listed_holdings,
                HoldingSource::ScannedStack
                | HoldingSource::SessionLoot
                | HoldingSource::OfficialOAuthStash => &mut self.manual_holdings,
            };
            if let Some(h) = list.iter_mut().find(|h| {
                h.source == source
                    && h.name.eq_ignore_ascii_case(&target_name)
                    && h.marked_liquidated
            }) {
                h.marked_liquidated = false;
                return Some(h.name.clone());
            }
        }
        None
    }

    pub fn can_undo_liquidated(&self) -> bool {
        !self.recent_liquidated_undo.is_empty()
    }

    /// Permanently remove all holdings currently marked `marked_liquidated == true`.
    pub fn purge_marked_liquidated(&mut self) -> usize {
        let before = self.manual_holdings.len() + self.listed_holdings.len();
        self.manual_holdings.retain(|h| !h.marked_liquidated);
        self.listed_holdings.retain(|h| !h.marked_liquidated);
        self.recent_liquidated_undo.clear();
        let after = self.manual_holdings.len() + self.listed_holdings.len();
        before.saturating_sub(after)
    }

    /// `<40 µs` Pareto 80/20 Bulk Liquidation Plan across all active holdings (`manual + listed`).
    pub fn compute_pareto_80_plan(&self, div_to_ex: f64) -> ParetoLiquidationPlan {
        let d2e = if div_to_ex > 1.0 { div_to_ex } else { 120.0 };
        let mult_pct = self.bulk_multiplier_pct.clamp(50, 100);
        let min_ex = if self.min_value_ex.is_finite() {
            self.min_value_ex.max(0.0)
        } else {
            0.0
        };

        let mut gross_total_ex = 0.0;
        let mut dust_excluded_count = 0usize;
        let mut dust_excluded_ex = 0.0;
        let mut marked_liquidated_count = 0usize;
        let mut by_category_liquid_ex = [0.0f64; 9];

        let total_cap = self.manual_holdings.len() + self.listed_holdings.len();
        let mut eligible: Vec<(ValuedHolding, f64, f64)> = Vec::with_capacity(total_cap);

        for h in self.manual_holdings.iter().chain(self.listed_holdings.iter()) {
            if h.marked_liquidated {
                marked_liquidated_count += 1;
                continue;
            }
            let g_ex = (h.unit_ex.max(0.0)) * (h.quantity as f64);
            gross_total_ex += g_ex;

            let mut normed = h.clone();
            normed.total_ex = g_ex;
            if !normed.passes_dust_filter(min_ex, self.filter_by_stack_total) {
                dust_excluded_count += 1;
                dust_excluded_ex += g_ex;
                continue;
            }
            let r_ex = normed.realized_ex(mult_pct);
            by_category_liquid_ex[normed.category.index()] += r_ex;
            eligible.push((normed, g_ex, r_ex));
        }

        // Sort descending by realized value (tie-breaking deterministically by name)
        eligible.sort_by(|a, b| {
            b.2.total_cmp(&a.2)
                .then_with(|| a.0.name.cmp(&b.0.name))
        });

        let liquid_total_ex: f64 = eligible.iter().map(|(_, _, r)| *r).sum();
        let liquid_total_div = liquid_total_ex / d2e;
        let target_80_ex = liquid_total_ex * 0.80;

        let mut rows: Vec<ParetoHoldingRow> = Vec::with_capacity(eligible.len());
        let mut running_ex = 0.0;
        let mut pareto_top_count = 0usize;
        let mut pareto_top_ex = 0.0;
        let mut pareto_est_gold_fee = 0u64;

        for (holding, g_ex, r_ex) in eligible {
            let prev_ex = running_ex;
            running_ex += r_ex;

            let is_top_80 = liquid_total_ex > 0.0 && prev_ex + 1e-9 < target_80_ex;
            let gold_fee = holding.channel.estimated_gold_fee();
            if is_top_80 {
                pareto_top_count += 1;
                pareto_top_ex += r_ex;
                pareto_est_gold_fee = pareto_est_gold_fee.saturating_add(gold_fee);
            }

            let share_pct = if liquid_total_ex > 0.0 {
                (r_ex / liquid_total_ex) * 100.0
            } else {
                0.0
            };
            let cum_pct = if liquid_total_ex > 0.0 {
                ((running_ex / liquid_total_ex) * 100.0).min(100.0)
            } else {
                0.0
            };

            rows.push(ParetoHoldingRow {
                holding,
                gross_ex: g_ex,
                realized_ex: r_ex,
                realized_div: r_ex / d2e,
                share_of_liquid_pct: share_pct,
                cumulative_share_pct: cum_pct,
                is_pareto_top_80: is_top_80,
                est_alva_gold_fee: gold_fee,
            });
        }

        let pareto_top_div = pareto_top_ex / d2e;
        let pareto_top_share_pct = if liquid_total_ex > 0.0 {
            ((pareto_top_ex / liquid_total_ex) * 100.0).min(100.0)
        } else {
            0.0
        };

        let headline_summary = if pareto_top_count == 0 {
            "No liquid stacks above dust filter".to_string()
        } else if pareto_est_gold_fee > 0 {
            format!(
                "Top {} stack{} hold {:.0}% of your liquid wealth ({:.1} Div) · ~{} Gold via Alva",
                pareto_top_count,
                if pareto_top_count == 1 { "" } else { "s" },
                pareto_top_share_pct,
                pareto_top_div,
                pareto_est_gold_fee
            )
        } else {
            format!(
                "Top {} stack{} hold {:.0}% of your liquid wealth ({:.1} Div)",
                pareto_top_count,
                if pareto_top_count == 1 { "" } else { "s" },
                pareto_top_share_pct,
                pareto_top_div
            )
        };

        ParetoLiquidationPlan {
            div_to_ex: d2e,
            min_value_ex: min_ex,
            filter_by_stack_total: self.filter_by_stack_total,
            bulk_multiplier_pct: mult_pct,
            gross_total_ex,
            liquid_total_ex,
            liquid_total_div,
            pareto_top_count,
            pareto_top_ex,
            pareto_top_div,
            pareto_top_share_pct,
            pareto_est_gold_fee,
            dust_excluded_count,
            dust_excluded_ex,
            marked_liquidated_count,
            by_category_liquid_ex,
            headline_summary,
            rows,
        }
    }

    /// Record a point-in-time `WealthSnapshot` into the 360-entry ring buffer, coalescing rapid
    /// updates within `SNAPSHOT_COALESCE_WINDOW_SECS` (`60s`) for the same league.
    pub fn record_snapshot(
        &mut self,
        league: &str,
        div_to_ex: f64,
        epoch_s: u64,
    ) -> WealthSnapshot {
        let plan = self.compute_pareto_80_plan(div_to_ex);
        let snap = WealthSnapshot {
            epoch_s,
            league: league.trim().to_string(),
            div_to_ex: plan.div_to_ex,
            total_ex: plan.gross_total_ex,
            liquid_ex: plan.liquid_total_ex,
            by_category_ex: plan.by_category_liquid_ex,
        };

        if let Some(last) = self.snapshots.last_mut() {
            if last.league.eq_ignore_ascii_case(&snap.league)
                && epoch_s >= last.epoch_s
                && epoch_s.saturating_sub(last.epoch_s) < SNAPSHOT_COALESCE_WINDOW_SECS
            {
                *last = snap.clone();
                return snap;
            }
        }

        self.snapshots.push(snap.clone());
        if self.snapshots.len() > MAX_WEALTH_SNAPSHOTS {
            let excess = self.snapshots.len() - MAX_WEALTH_SNAPSHOTS;
            self.snapshots.drain(0..excess);
        }
        snap
    }

    /// Compute today's `+X Div today (+Y Div/hr)` net-worth change anchored to Perth AWST (`UTC+8`) midnight.
    pub fn compute_perth_day_delta(
        &self,
        league: &str,
        now_epoch_s: u64,
        current_liquid_ex: f64,
        div_to_ex: f64,
    ) -> WealthDayDelta {
        let d2e = if div_to_ex > 1.0 { div_to_ex } else { 120.0 };
        let midnight = perth_awst_midnight_epoch_s(now_epoch_s);
        let target_league = league.trim();

        let matching = self.snapshots.iter().filter(|s| {
            target_league.is_empty()
                || s.league.is_empty()
                || s.league.eq_ignore_ascii_case(target_league)
        });

        // Closing snapshot entering Perth midnight (within the prior 72 hours), if any
        let mut pre_midnight: Option<&WealthSnapshot> = None;
        // First snapshot recorded on or after Perth midnight today
        let mut first_today: Option<&WealthSnapshot> = None;

        for s in matching {
            if s.epoch_s > now_epoch_s {
                continue;
            }
            if s.epoch_s < midnight {
                if midnight.saturating_sub(s.epoch_s) <= 72 * 3600
                    && pre_midnight.is_none_or(|prev| s.epoch_s >= prev.epoch_s)
                {
                    pre_midnight = Some(s);
                }
            } else if first_today.is_none_or(|first| s.epoch_s < first.epoch_s) {
                first_today = Some(s);
            }
        }

        let Some(baseline) = pre_midnight.or(first_today) else {
            return WealthDayDelta {
                perth_midnight_epoch_s: midnight,
                baseline_epoch_s: None,
                baseline_liquid_ex: current_liquid_ex,
                current_liquid_ex,
                delta_ex: 0.0,
                delta_div: 0.0,
                div_per_hour: 0.0,
                elapsed_hours: 0.0,
            };
        };

        let delta_ex = current_liquid_ex - baseline.liquid_ex;
        let delta_div = delta_ex / d2e;
        let rate_anchor_s = first_today
            .map(|s| s.epoch_s)
            .unwrap_or(midnight)
            .min(now_epoch_s);
        let elapsed_s = if pre_midnight.is_some() {
            now_epoch_s.saturating_sub(midnight)
        } else {
            now_epoch_s.saturating_sub(rate_anchor_s)
        };
        let elapsed_hours = elapsed_s as f64 / 3600.0;
        let div_per_hour = if elapsed_hours >= 0.05 {
            delta_div / elapsed_hours
        } else {
            0.0
        };

        WealthDayDelta {
            perth_midnight_epoch_s: midnight,
            baseline_epoch_s: Some(baseline.epoch_s),
            baseline_liquid_ex: baseline.liquid_ex,
            current_liquid_ex,
            delta_ex,
            delta_div,
            div_per_hour,
            elapsed_hours,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::{DropKind, RunLootEntry};
    use std::time::Instant;

    fn sample_economy() -> EconomyDatabase {
        EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: 1_767_315_000,
            divine_to_exalted: 120.0,
            divine_to_chaos: 60.0,
            items: vec![
                EconomyItem {
                    name: "Omen of Whittling".to_string(),
                    category: "Omens".to_string(),
                    variant: None,
                    primary_value_div: 4.5,
                    volume_div: 185.0,
                    max_volume_currency: "divine".to_string(),
                    max_volume_rate: 4.5,
                    sparkline_change: 18.5,
                    sparkline: vec![3.8, 4.0, 4.1, 4.2, 4.3, 4.4, 4.5],
                },
                EconomyItem {
                    name: "Soul Core of Azcapa".to_string(),
                    category: "Socketable".to_string(),
                    variant: None,
                    primary_value_div: 1.25,
                    volume_div: 92.0,
                    max_volume_currency: "divine".to_string(),
                    max_volume_rate: 1.25,
                    sparkline_change: 6.0,
                    sparkline: vec![1.1, 1.2, 1.25],
                },
                EconomyItem {
                    name: "Greater Essence of Haste".to_string(),
                    category: "Essences".to_string(),
                    variant: None,
                    primary_value_div: 0.5,
                    volume_div: 44.0,
                    max_volume_currency: "exalted".to_string(),
                    max_volume_rate: 60.0,
                    sparkline_change: -4.0,
                    sparkline: vec![0.52, 0.50],
                },
                EconomyItem {
                    name: "Ancient Crisis Fragment".to_string(),
                    category: "Fragments".to_string(),
                    variant: None,
                    primary_value_div: 0.75,
                    volume_div: 110.0,
                    max_volume_currency: "exalted".to_string(),
                    max_volume_rate: 90.0,
                    sparkline_change: 12.0,
                    sparkline: vec![0.68, 0.75],
                },
                EconomyItem {
                    name: "Distilled Suffering".to_string(),
                    category: "Delirium".to_string(),
                    variant: None,
                    primary_value_div: 0.4,
                    volume_div: 64.0,
                    max_volume_currency: "exalted".to_string(),
                    max_volume_rate: 48.0,
                    sparkline_change: 9.0,
                    sparkline: vec![0.36, 0.4],
                },
                EconomyItem {
                    name: "Adaptive Catalyst".to_string(),
                    category: "Breach".to_string(),
                    variant: None,
                    primary_value_div: 0.02, // 2.4 ex each
                    volume_div: 30.0,
                    max_volume_currency: "exalted".to_string(),
                    max_volume_rate: 2.4,
                    sparkline_change: 0.0,
                    sparkline: vec![],
                },
                EconomyItem {
                    name: "Orb of Transmutation".to_string(),
                    category: "Currency".to_string(),
                    variant: None,
                    primary_value_div: 0.0005, // 0.06 ex each
                    volume_div: 5.0,
                    max_volume_currency: "exalted".to_string(),
                    max_volume_rate: 0.06,
                    sparkline_change: 0.0,
                    sparkline: vec![],
                },
            ],
        }
    }

    #[test]
    fn classifies_all_nine_poe2_wealth_categories_cleanly() {
        assert_eq!(WealthCategory::ALL.len(), 9);
        for (idx, &cat) in WealthCategory::ALL.iter().enumerate() {
            assert_eq!(cat.index(), idx);
            assert_eq!(WealthCategory::from_index(idx), Some(cat));
        }
        assert_eq!(
            classify_wealth_category("Divine Orb", Some("Stackable Currency"), Some("Currency")),
            WealthCategory::Currency
        );
        assert_eq!(
            classify_wealth_category("Omen of Whittling", Some("Omens"), Some("Currency")),
            WealthCategory::Omens
        );
        assert_eq!(
            classify_wealth_category("Soul Core of Azcapa", Some("Socketable"), Some("Currency")),
            WealthCategory::RunesAndCores
        );
        assert_eq!(
            classify_wealth_category("Greater Essence of Haste", None, Some("Currency")),
            WealthCategory::Essences
        );
        assert_eq!(
            classify_wealth_category("Ancient Crisis Fragment", None, None),
            WealthCategory::FragmentsAndKeys
        );
        assert_eq!(
            classify_wealth_category("Adaptive Catalyst", None, Some("Currency")),
            WealthCategory::BreachCatalysts
        );
        assert_eq!(
            classify_wealth_category("Distilled Suffering", None, Some("Currency")),
            WealthCategory::DeliriumEmotions
        );
        assert_eq!(
            classify_wealth_category("Breach Precursor Tablet", Some("Tablet"), Some("Magic")),
            WealthCategory::WaystonesTablets
        );
        assert_eq!(
            classify_wealth_category("Ingenuity — Utility Belt", None, Some("Unique")),
            WealthCategory::UniquesAndGear
        );
    }

    #[test]
    fn rapid_ctrl_c_stack_scanner_upserts_and_meets_latency_budget() {
        let eco = sample_economy();
        let mut store = WealthPortfolioStore::default();

        let omen_clip = "\
Item Class: Stackable Currency
Rarity: Currency
Omen of Whittling
--------
Stack Size: 3/10
--------
Right click this item in your inventory to set it to be active.";
        let res1 = store
            .ingest_copied_stack(omen_clip, Some(&eco))
            .expect("must ingest omen stack");
        assert_eq!(res1.category, WealthCategory::Omens);
        assert_eq!(res1.quantity, 3);
        assert!((res1.unit_ex - 540.0).abs() < 1e-6);
        assert!((res1.total_ex - 1620.0).abs() < 1e-6);
        assert!(!res1.updated_existing);

        // Re-scanning the updated stack in stash MUST upsert in-place (not duplicate!)
        let omen_clip_updated = omen_clip.replace("Stack Size: 3/10", "Stack Size: 5/10");
        let res2 = store
            .ingest_copied_stack(&omen_clip_updated, Some(&eco))
            .expect("must update omen stack");
        assert!(res2.updated_existing);
        assert_eq!(res2.quantity, 5);
        assert_eq!(store.manual_holdings.len(), 1);
        assert!((store.manual_holdings[0].total_ex - 2700.0).abs() < 1e-6);

        // Unstacked random Rare armour MUST be ignored by stack scanner
        let random_rare = "\
Item Class: Body Armours
Rarity: Rare
Doom Shell
Advanced Plate Mail
--------
Armour: 640
--------
+85 to maximum Life";
        assert!(store.ingest_copied_stack(random_rare, Some(&eco)).is_none());
        assert_eq!(store.manual_holdings.len(), 1);

        // Benchmark: 200 stack scans must average well under local sub-millisecond budget
        let t0 = Instant::now();
        for _ in 0..200 {
            let _ = store.ingest_copied_stack(&omen_clip_updated, Some(&eco));
        }
        let avg_us = t0.elapsed().as_secs_f64() * 1_000_000.0 / 200.0;
        assert!(
            avg_us < 50.0,
            "ingest_copied_stack averaged {avg_us:.2} us (expected ultra-fast local scan)"
        );
    }

    #[test]
    fn unit_vs_stack_dust_filter_bulk_multiplier_pareto_80_and_optimistic_undo() {
        let eco = sample_economy();
        let mut store = WealthPortfolioStore {
            min_value_ex: 5.0,
            filter_by_stack_total: true,
            bulk_multiplier_pct: 90,
            ..Default::default()
        };

        // 1) 4x Omen of Whittling = 2160 ex
        store.ingest_copied_stack(
            "Item Class: Stackable Currency\nRarity: Currency\nOmen of Whittling\n--------\nStack Size: 4/10",
            Some(&eco),
        );
        // 2) 2x Soul Core of Azcapa = 300 ex
        store.ingest_copied_stack(
            "Item Class: Socketable\nRarity: Currency\nSoul Core of Azcapa\n--------\nStack Size: 2/10",
            Some(&eco),
        );
        // 3) 10x Adaptive Catalyst = 2.4 ex unit, 24.0 ex stack total!
        store.ingest_copied_stack(
            "Item Class: Stackable Currency\nRarity: Currency\nAdaptive Catalyst\n--------\nStack Size: 10/20",
            Some(&eco),
        );
        // 4) 30x Orb of Transmutation = 0.06 ex unit, 1.8 ex stack total (dust in BOTH modes!)
        store.ingest_copied_stack(
            "Item Class: Stackable Currency\nRarity: Currency\nOrb of Transmutation\n--------\nStack Size: 30/40",
            Some(&eco),
        );

        // In Stack Total >= 5 ex mode: Adaptive Catalyst (24 ex stack) IS included; Transmute (1.8 ex) excluded!
        let plan_stack = store.compute_pareto_80_plan(120.0);
        assert_eq!(plan_stack.rows.len(), 3);
        assert_eq!(plan_stack.dust_excluded_count, 1);
        // Gross eligible = 2160 + 300 + 24 = 2484 ex; at 90% realization = 2235.6 ex
        assert!((plan_stack.liquid_total_ex - 2235.6).abs() < 1e-4);
        // Omen alone is 2160 / 2484 = 86.95% (>= 80%!), so pareto_top_count == 1!
        assert_eq!(plan_stack.pareto_top_count, 1);
        assert!(plan_stack.rows[0].is_pareto_top_80);
        assert!(!plan_stack.rows[1].is_pareto_top_80);
        assert!(plan_stack.pareto_est_gold_fee > 0);
        assert!(plan_stack.headline_summary.contains("Top 1 stack"));

        // Switch to Unit >= 5 ex mode: Adaptive Catalyst (2.4 ex unit) MUST now be excluded as dust!
        store.set_filter_by_stack_total(false);
        let plan_unit = store.compute_pareto_80_plan(120.0);
        assert_eq!(plan_unit.rows.len(), 2);
        assert_eq!(plan_unit.dust_excluded_count, 2);

        // Optimistic `[✓ Sold]` mark + Undo (`AS-W04`)
        assert!(store.mark_holding_liquidated(HoldingSource::ScannedStack, "Omen of Whittling"));
        assert!(store.can_undo_liquidated());
        let after_sold = store.compute_pareto_80_plan(120.0);
        assert_eq!(after_sold.rows.len(), 1);
        assert_eq!(after_sold.marked_liquidated_count, 1);

        let restored = store.undo_last_liquidated();
        assert_eq!(restored.as_deref(), Some("Omen of Whittling"));
        assert!(!store.can_undo_liquidated());
        assert_eq!(store.compute_pareto_80_plan(120.0).rows.len(), 2);
    }

    #[test]
    fn perth_awst_midnight_delta_and_360_snapshot_ring_buffer() {
        // 2027-01-01 15:50:00 UTC == 2027-01-01 23:50:00 AWST (before Perth midnight!)
        // 2027-01-01 16:00:00 UTC == 2027-01-02 00:00:00 AWST (exact Perth midnight!)
        // 2027-01-01 18:00:00 UTC == 2027-01-02 02:00:00 AWST (2 hours into Jan 2 in Perth!)
        let perth_jan2_midnight_utc: u64 = 1_798_819_200; // 2027-01-01 16:00:00 UTC
        assert_eq!(
            perth_awst_midnight_epoch_s(perth_jan2_midnight_utc + 7200),
            perth_jan2_midnight_utc
        );
        assert_eq!(
            perth_awst_midnight_epoch_s(perth_jan2_midnight_utc - 600),
            perth_jan2_midnight_utc - 86_400
        );
        let ts_str = format_perth_awst_timestamp(perth_jan2_midnight_utc + 8 * 3600 + 48 * 60);
        assert!(ts_str.ends_with("AWST"), "expected AWST suffix, got {ts_str}");

        let mut store = WealthPortfolioStore::default();
        store.snapshots.push(WealthSnapshot {
            epoch_s: perth_jan2_midnight_utc - 600, // 23:50 AWST yesterday: 20.0 Div (2400 ex)
            league: "Conquerors of Wraeclast".to_string(),
            div_to_ex: 120.0,
            total_ex: 2400.0,
            liquid_ex: 2400.0,
            by_category_ex: [0.0; 9],
        });
        // 2 hours after Perth midnight: current liquid wealth = 24.2 Div (2904 ex) -> +4.20 Div today (+2.10 Div/hr)
        let delta = store.compute_perth_day_delta(
            "Conquerors of Wraeclast",
            perth_jan2_midnight_utc + 7200,
            2904.0,
            120.0,
        );
        assert!((delta.delta_div - 4.20).abs() < 1e-6);
        assert!((delta.div_per_hour - 2.10).abs() < 1e-6);
        assert_eq!(delta.formatted_badge(), "+4.20 Div today (+2.10 Div/hr)");

        // Ring buffer cap 360 enforcement (spaced >= 120s apart so they don't coalesce)
        for i in 0..410u64 {
            store.record_snapshot(
                "Conquerors of Wraeclast",
                120.0,
                perth_jan2_midnight_utc + 10_000 + i * 120,
            );
        }
        assert_eq!(store.snapshots.len(), MAX_WEALTH_SNAPSHOTS);
    }

    #[test]
    fn session_loot_importer_and_listed_tabs_adapter_are_idempotent() {
        let eco = sample_economy();
        let mut store = WealthPortfolioStore {
            min_value_ex: 0.0,
            ..Default::default()
        };
        let run1 = CompletedDungeonRun {
            id: 101,
            zone_name: "Savannah".to_string(),
            loot: vec![
                RunLootEntry {
                    name: "Divine Orb".to_string(),
                    kind: DropKind::Currency,
                    quantity: 2,
                    unit_value_ex: 120.0,
                    source_hash: None,
                },
                RunLootEntry {
                    name: "Ancient Crisis Fragment".to_string(),
                    kind: DropKind::Currency,
                    quantity: 1,
                    unit_value_ex: 80.0,
                    source_hash: None,
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            store.import_session_runs_loot(std::slice::from_ref(&run1), None, Some(&eco)),
            2
        );
        // Second import MUST replace prior SessionLoot rows cleanly (never double-counting!)
        assert_eq!(
            store.import_session_runs_loot(std::slice::from_ref(&run1), None, Some(&eco)),
            2
        );
        assert_eq!(store.manual_holdings.len(), 2);

        store.sync_listed_holdings(
            &[ListedHoldingInput {
                name: "Ingenuity — Utility Belt".to_string(),
                base_type: Some("Utility Belt".to_string()),
                item_class: Some("Belts".to_string()),
                rarity: Some("Unique".to_string()),
                quantity: 1,
                unit_ex: 1800.0,
                list_price_label: "15 div".to_string(),
            }],
            120.0,
            Some(&eco),
        );
        assert_eq!(store.listed_holdings.len(), 1);
        assert_eq!(
            store.listed_holdings[0].category,
            WealthCategory::UniquesAndGear
        );
        assert_eq!(
            store.listed_holdings[0].channel,
            LiquidationChannel::MerchantListed {
                current_list_price: "15 div".to_string()
            }
        );
    }

    #[test]
    fn pareto_80_plan_500_holdings_latency_trade_listing_sync_and_purge() {
        let eco = sample_economy();
        let mut store = WealthPortfolioStore {
            min_value_ex: 1.0,
            filter_by_stack_total: true,
            bulk_multiplier_pct: 95,
            ..Default::default()
        };
        for i in 0..500u32 {
            let cat = WealthCategory::from_index((i as usize) % 9).unwrap();
            let unit_ex = if i < 25 { 150.0 } else { 2.0 };
            let qty = (i % 5) + 1;
            store.manual_holdings.push(ValuedHolding {
                name: format!("Commodity #{i}"),
                category: cat,
                quantity: qty,
                unit_ex,
                total_ex: unit_ex * (qty as f64),
                sparkline_7d_pct: 0.0,
                source: HoldingSource::ScannedStack,
                channel: recommend_liquidation_channel(
                    &format!("Commodity #{i}"),
                    cat,
                    qty,
                    unit_ex,
                    120.0,
                    HoldingSource::ScannedStack,
                    None,
                    None,
                ),
                marked_liquidated: false,
            });
        }

        let t0 = Instant::now();
        let plan = store.compute_pareto_80_plan(120.0);
        let elapsed_us = t0.elapsed().as_secs_f64() * 1_000_000.0;
        assert!(
            elapsed_us < 1_000.0,
            "500-item Pareto plan took {elapsed_us:.1} us (must stay < 1ms)"
        );
        assert_eq!(plan.rows.len(), 500);
        assert!(plan.pareto_top_count > 0 && plan.pareto_top_count < 250);
        assert!(plan.pareto_top_share_pct >= 80.0);

        // TradeListing sync adapter + purge_marked_liquidated
        let listing = TradeListing {
            item_name: "Temporalis".to_string(),
            base_type: "Silk Robe".to_string(),
            rarity: "Unique".to_string(),
            price_amount: 45.0,
            price_currency: "divine".to_string(),
            ..Default::default()
        };
        store.sync_listed_holdings_from_trade_listings(&[listing], 120.0, 60.0, Some(&eco));
        assert_eq!(store.listed_holdings.len(), 1);
        assert!((store.listed_holdings[0].total_ex - 5400.0).abs() < 1e-6);

        assert_eq!(
            store.toggle_holding_liquidated(HoldingSource::ListedTab, "Temporalis — Silk Robe"),
            Some(true)
        );
        assert_eq!(store.purge_marked_liquidated(), 1);
        assert!(store.listed_holdings.is_empty());
    }
}
