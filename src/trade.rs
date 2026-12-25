use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::Agent;

use crate::actions::{trade_site_url, url_encode};
use crate::config::{config_dir, ensure_dirs};
use crate::item_editor::ItemEditorState;
use crate::parser::{parse_poe2_item, ItemCategory, ParsedPoe2Item, StatId};

const USER_AGENT: &str = "exalted-ui/0.1 (native-rust-poe2)";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomyItem {
    pub name: String,
    pub category: String,
    pub variant: Option<String>,
    pub primary_value_div: f64,
    pub volume_div: f64,
    pub max_volume_currency: String,
    pub max_volume_rate: f64,
    pub sparkline_change: f64,
    pub sparkline: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomyDatabase {
    pub league: String,
    pub fetched_epoch_s: u64,
    pub divine_to_exalted: f64,
    pub divine_to_chaos: f64,
    pub items: Vec<EconomyItem>,
}

impl EconomyDatabase {
    pub fn is_fresh(&self, league: &str) -> bool {
        if !self.league.eq_ignore_ascii_case(league) || self.items.is_empty() {
            return false;
        }
        let now = now_epoch_s();
        now.saturating_sub(self.fetched_epoch_s) < 31 * 60
    }

    pub fn format_price(&self, div_val: f64, core_currency: &str) -> String {
        if div_val >= 0.95 {
            format!("{div_val:.2} div")
        } else if core_currency.eq_ignore_ascii_case("chaos") && self.divine_to_chaos > 1.0 {
            let c = div_val * self.divine_to_chaos;
            if c >= 10.0 {
                format!("{c:.0} chaos")
            } else {
                format!("{c:.1} chaos")
            }
        } else if self.divine_to_exalted > 1.0 {
            let ex = div_val * self.divine_to_exalted;
            if ex >= 10.0 {
                format!("{ex:.0} ex")
            } else {
                format!("{ex:.1} ex")
            }
        } else {
            format!("{div_val:.3} div")
        }
    }

    /// Exact or close name lookup for Currency, Uniques, Gems, Fragments, Runes, Soul Cores, Tablets.
    pub fn find_exact(&self, name: &str, base_type: Option<&str>) -> Option<&EconomyItem> {
        let primary = name.split(" — ").next().unwrap_or(name).trim().to_lowercase();
        let base = base_type
            .map(|b| b.trim().to_lowercase())
            .or_else(|| name.split(" — ").nth(1).map(|b| b.trim().to_lowercase()));

        if let Some(ref b) = base {
            if let Some(hit) = self.items.iter().find(|it| {
                it.name.to_lowercase() == primary
                    && it
                        .variant
                        .as_deref()
                        .is_some_and(|v| v.trim().eq_ignore_ascii_case(b))
            }) {
                return Some(hit);
            }
        }
        if let Some(hit) = self
            .items
            .iter()
            .find(|it| it.name.to_lowercase() == primary)
        {
            return Some(hit);
        }
        if let Some(ref b) = base {
            if let Some(hit) = self.items.iter().find(|it| it.name.to_lowercase() == *b) {
                return Some(hit);
            }
        }
        None
    }

    /// Fast fuzzy search across all cached PoE2 items (powers Exiled Exchange 2 Item Search widget!).
    pub fn fuzzy_search(&self, query: &str, limit: usize) -> Vec<&EconomyItem> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            // Show top high-volume currencies & popular items when search box is empty.
            let mut top: Vec<&EconomyItem> = self.items.iter().collect();
            top.sort_by(|a, b| {
                b.volume_div
                    .partial_cmp(&a.volume_div)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            top.truncate(limit);
            return top;
        }
        let terms: Vec<&str> = q.split_whitespace().collect();
        let mut scored: Vec<(i32, &EconomyItem)> = self
            .items
            .iter()
            .filter_map(|it| {
                let nl = it.name.to_lowercase();
                let cl = it.category.to_lowercase();
                if !terms.iter().all(|t| nl.contains(t) || cl.contains(t)) {
                    return None;
                }
                let mut score = 0i32;
                if nl == q {
                    score += 1000;
                } else if nl.starts_with(&q) {
                    score += 500;
                } else if nl.contains(&q) {
                    score += 250;
                }
                score += (it.volume_div.min(500.0) as i32) / 5;
                Some((score, it))
            })
            .collect();
        scored.sort_by_key(|b| std::cmp::Reverse(b.0));
        scored.into_iter().take(limit).map(|(_, it)| it).collect()
    }
}

#[derive(Debug, Clone)]
pub struct TradeStatFilter {
    pub label: String,
    pub trade_stat_id: Option<String>,
    pub rolled_value: f64,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
    pub enabled: bool,
    pub is_custom: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorruptedFilter {
    Any,
    No,
    Yes,
}

impl CorruptedFilter {
    pub fn cycle(self) -> Self {
        match self {
            CorruptedFilter::Any => CorruptedFilter::No,
            CorruptedFilter::No => CorruptedFilter::Yes,
            CorruptedFilter::Yes => CorruptedFilter::Any,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CorruptedFilter::Any => "Corr: Any",
            CorruptedFilter::No => "Corr: No",
            CorruptedFilter::Yes => "Corr: Yes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterPreset {
    Smart,
    Strict,
    BaseOnly,
    Clear,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct PriceEstimate {
    pub median_div: f64,
    pub median_label: String,
    pub range_label: String,
    pub confidence: &'static str,
    pub price_fixer_suspected: bool,
    pub sample_count: usize,
    pub histogram: Vec<u32>,
    /// Chronological price trend points over the last 7 days (oldest -> newest) for line graph display.
    pub trend_points: Vec<f64>,
    /// Optional 7-day directional change percentage (+ going higher, - going lower).
    pub trend_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingMod {
    pub text: String,
    pub tier: Option<String>,
    #[allow(dead_code)]
    pub stat_id: Option<String>,
}

type WeightedEval = (f64, Vec<(String, f64)>, Vec<f64>);

#[derive(Debug, Clone, PartialEq)]
pub struct ListingSortBadge {
    pub headline: String,
    pub breakdown: Vec<(String, f64)>,
    pub breakdown_weights: Vec<f64>,
    pub is_value_metric: bool,
}

impl ListingSortBadge {
    pub fn weight_at(&self, idx: usize) -> f64 {
        self.breakdown_weights
            .get(idx)
            .copied()
            .map(sanitize_weight)
            .unwrap_or(1.0)
    }

    #[allow(dead_code)]
    pub fn inline_row_text(&self) -> String {
        if self.breakdown.is_empty() {
            return self.headline.clone();
        }
        if !self.is_value_metric && self.breakdown.len() == 1 {
            return self.headline.clone();
        }
        let parts: Vec<String> = self
            .breakdown
            .iter()
            .enumerate()
            .take(3)
            .map(|(i, (lbl, val))| {
                format!(
                    "{} {}",
                    compact_chip_word(lbl),
                    format_weighted_val(*val, self.weight_at(i))
                )
            })
            .collect();
        if parts.is_empty() {
            self.headline.clone()
        } else {
            format!("{} · {}", self.headline, parts.join(" · "))
        }
    }

    /// Compact row readout for tight listing widths:
    /// - Weighted combos: `"Score 144 (52+46×2)"`
    /// - Value metrics: `"880/div (43/45)"` or `"1.4k/div (52/46×2)"` (uses `/` instead of `+` on ratios)
    #[allow(dead_code)]
    pub fn compact_row_text(&self) -> Option<String> {
        if self.breakdown.len() < 2 {
            return None;
        }
        let parts: Vec<String> = self
            .breakdown
            .iter()
            .enumerate()
            .take(3)
            .map(|(i, (_, val))| format_weighted_val(*val, self.weight_at(i)))
            .collect();
        let sep = if self.is_value_metric { "/" } else { "+" };
        Some(format!("{} ({})", self.headline, parts.join(sep)))
    }

    /// Detailed breakdown strip for the Listing Inspector right of `headline`
    /// (e.g. `"·  Str 52  ·  Fire Res 46×2"`).
    #[allow(dead_code)]
    pub fn inspector_detail_text(&self) -> Option<String> {
        if self.breakdown.is_empty() || (!self.is_value_metric && self.breakdown.len() <= 1) {
            return None;
        }
        let parts: Vec<String> = self
            .breakdown
            .iter()
            .enumerate()
            .take(4)
            .map(|(i, (lbl, val))| format!("{lbl} {}", format_weighted_val(*val, self.weight_at(i))))
            .collect();
        if parts.is_empty() {
            None
        } else {
            Some(format!("·  {}", parts.join("  ·  ")))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingProperty {
    pub label: String,
    pub value: String,
    /// PoE2 value color kind: 0=normal, 1=augmented blue, 4=fire, 5=cold, 6=lightning, 7=chaos
    pub value_kind: u8,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TradeListing {
    pub id: String,
    pub price_amount: f64,
    pub price_currency: String,
    pub price_div: f64,
    pub seller_ign: String,
    pub seller_account: String,
    pub indexed_ago: String,
    pub indexed_epoch_s: Option<i64>,
    pub online: bool,
    pub afk: bool,
    pub instant_buyout: bool,
    pub gold_fee: Option<u64>,
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub item_level: u32,
    pub req_level: Option<u32>,
    pub quality: Option<u32>,
    pub sockets: Option<u32>,
    pub corrupted: bool,
    pub fractured: bool,
    pub identified: bool,
    pub dps: Option<f64>,
    pub pdps: Option<f64>,
    pub edps: Option<f64>,
    pub armour: Option<u32>,
    pub evasion: Option<u32>,
    pub energy_shield: Option<u32>,
    pub properties: Vec<ListingProperty>,
    pub enchant_mods: Vec<ListingMod>,
    pub rune_mods: Vec<ListingMod>,
    pub implicit_mods: Vec<ListingMod>,
    pub fractured_mods: Vec<ListingMod>,
    pub explicit_mods: Vec<ListingMod>,
    pub whisper: Option<String>,
    /// Server-signed Path of Exile 2 hideout pass returned on authenticated Instant Buyout fetches.
    pub hideout_token: Option<String>,
    /// Official PoE2 CDN PNG icon URL (`item.icon`) for rendering crisp uncropped item art.
    pub icon_url: Option<String>,
    /// Deterministic rolled stat totals indexed by official Trade2 stat ID (exact + pseudo totals).
    pub stat_values: HashMap<String, f64>,
}

impl TradeListing {
    pub fn display_title(&self) -> String {
        if !self.item_name.is_empty()
            && !self.base_type.is_empty()
            && !self.item_name.eq_ignore_ascii_case(&self.base_type)
        {
            format!("{} — {}", self.item_name, self.base_type)
        } else if !self.item_name.is_empty() {
            self.item_name.clone()
        } else if !self.base_type.is_empty() {
            self.base_type.clone()
        } else {
            "Listed Item".to_string()
        }
    }

    pub fn price_label(&self) -> String {
        if (self.price_amount - self.price_amount.round()).abs() < 0.01 {
            format!("{:.0} {}", self.price_amount, self.price_currency)
        } else {
            format!("{:.1} {}", self.price_amount, self.price_currency)
        }
    }

    pub fn seller_status_label(&self) -> String {
        let presence = if self.online { "Online" } else { "Offline" };
        if self.instant_buyout {
            if let Some(fee) = self.gold_fee {
                if fee >= 1000 {
                    format!("{presence} · Instant Buyout · {:.1}k Gold", fee as f64 / 1000.0)
                } else {
                    format!("{presence} · Instant Buyout · {fee} Gold")
                }
            } else {
                format!("{presence} · Instant Buyout")
            }
        } else if self.online && self.afk {
            "Online (AFK)".to_string()
        } else {
            presence.to_string()
        }
    }

    /// Concise one-line stat highlight for compact market listing rows.
    pub fn highlight_summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(dps) = self.dps.filter(|d| *d >= 5.0) {
            parts.push(format!("{dps:.0} DPS"));
        }
        if let Some(ar) = self.armour.filter(|v| *v > 0) {
            parts.push(format!("AR {ar}"));
        }
        if let Some(ev) = self.evasion.filter(|v| *v > 0) {
            parts.push(format!("EV {ev}"));
        }
        if let Some(es) = self.energy_shield.filter(|v| *v > 0) {
            parts.push(format!("ES {es}"));
        }
        if let Some(soc) = self.sockets.filter(|s| *s > 0) {
            parts.push(format!("{soc} soc"));
        }
        if let Some(first_mod) = self
            .fractured_mods
            .first()
            .or_else(|| self.explicit_mods.first())
            .or_else(|| self.implicit_mods.first())
        {
            if parts.len() < 2 {
                parts.push(first_mod.text.clone());
            }
        }
        if parts.is_empty() {
            format!("iLvl {}", self.item_level)
        } else {
            parts.join(" · ")
        }
    }

    /// Convert a live Trade2 listing into a `ParsedPoe2Item` so Exalted-UI can immediately run
    /// its deterministic Green/Red comparison against the player's currently equipped piece!
    pub fn to_parsed_item(&self) -> ParsedPoe2Item {
        let mut lines = Vec::new();
        if let Some(first_prop) = self.properties.first().filter(|p| p.value.is_empty()) {
            lines.push(format!("Item Class: {}", first_prop.label));
        }
        lines.push(format!("Rarity: {}", self.rarity));
        if !self.item_name.is_empty() {
            lines.push(self.item_name.clone());
        }
        if !self.base_type.is_empty()
            && !self.base_type.eq_ignore_ascii_case(&self.item_name)
        {
            lines.push(self.base_type.clone());
        }
        lines.push("--------".to_string());
        for p in &self.properties {
            if p.value.is_empty() {
                lines.push(p.label.clone());
            } else {
                lines.push(format!("{}: {}", p.label, p.value));
            }
        }
        if self.item_level > 0 {
            lines.push("--------".to_string());
            lines.push(format!("Item Level: {}", self.item_level));
        }
        if let Some(rl) = self.req_level {
            lines.push("--------".to_string());
            lines.push("Requirements:".to_string());
            lines.push(format!("Level: {rl}"));
        }
        if !self.enchant_mods.is_empty() {
            lines.push("--------".to_string());
            for m in &self.enchant_mods {
                lines.push(format!("{} (enchant)", m.text));
            }
        }
        if !self.rune_mods.is_empty() {
            lines.push("--------".to_string());
            for m in &self.rune_mods {
                lines.push(format!("{} (rune)", m.text));
            }
        }
        if !self.implicit_mods.is_empty() {
            lines.push("--------".to_string());
            for m in &self.implicit_mods {
                lines.push(format!("{} (implicit)", m.text));
            }
        }
        if !self.fractured_mods.is_empty() || !self.explicit_mods.is_empty() {
            lines.push("--------".to_string());
            for m in &self.fractured_mods {
                lines.push(m.text.clone());
            }
            for m in &self.explicit_mods {
                lines.push(m.text.clone());
            }
        }
        if self.corrupted {
            lines.push("--------".to_string());
            lines.push("Corrupted".to_string());
        }
        let mut parsed = parse_poe2_item(&lines.join("\n"), Some(&self.rarity));
        if let Some(d) = self.dps {
            parsed.stats.entry(StatId::TotalDps).or_insert(d);
        }
        if let Some(pd) = self.pdps {
            parsed.stats.entry(StatId::PhysDps).or_insert(pd);
        }
        if let Some(ed) = self.edps {
            parsed.stats.entry(StatId::EleDps).or_insert(ed);
        }
        if let Some(ar) = self.armour {
            parsed.stats.entry(StatId::Armour).or_insert(ar as f64);
        }
        if let Some(ev) = self.evasion {
            parsed.stats.entry(StatId::Evasion).or_insert(ev as f64);
        }
        if let Some(es) = self.energy_shield {
            parsed
                .stats
                .entry(StatId::EnergyShield)
                .or_insert(es as f64);
        }
        parsed
    }

    /// Look up the rolled numeric value of an official Trade2 stat ID on this listing.
    /// Checks exact `stat_values`, then cross-domain `stat_<n>` suffix rollup, then deterministic
    /// `to_parsed_item()` fallback for synthetic listings without fetch hashes.
    pub fn stat_value(&self, stat_id: &str) -> Option<f64> {
        let tid = stat_id.trim();
        if tid.is_empty() {
            return None;
        }
        if let Some(&v) = self.stat_values.get(tid) {
            return Some(v);
        }
        if let Some(suffix) = stat_numeric_suffix(tid) {
            let mut sum = 0.0;
            let mut found = false;
            for (k, &v) in &self.stat_values {
                if stat_numeric_suffix(k) == Some(suffix) {
                    sum += v;
                    found = true;
                }
            }
            if found {
                return Some(sum);
            }
        }
        self.parsed_stat_value_fallback(tid)
    }

    fn parsed_stat_value_fallback(&self, tid: &str) -> Option<f64> {
        let parsed = self.to_parsed_item();
        let get = |sid: StatId| parsed.stats.get(&sid).copied().unwrap_or(0.0);
        let non_zero = |v: f64| if v.abs() > 1e-9 { Some(v) } else { None };
        let str_v = get(StatId::Strength);
        let dex_v = get(StatId::Dexterity);
        let int_v = get(StatId::Intelligence);
        let all_attr = get(StatId::AllAttributes);
        let fire_v = get(StatId::FireRes);
        let cold_v = get(StatId::ColdRes);
        let light_v = get(StatId::LightningRes);
        let chaos_v = get(StatId::ChaosRes);
        let all_ele = get(StatId::AllEleRes);

        match tid {
            "pseudo.pseudo_total_strength" => non_zero(str_v + all_attr),
            "pseudo.pseudo_total_dexterity" => non_zero(dex_v + all_attr),
            "pseudo.pseudo_total_intelligence" => non_zero(int_v + all_attr),
            "pseudo.pseudo_total_all_attributes" => non_zero(all_attr),
            "pseudo.pseudo_total_attributes" => non_zero(str_v + dex_v + int_v + 3.0 * all_attr),
            "pseudo.pseudo_total_fire_resistance" => non_zero(fire_v),
            "pseudo.pseudo_total_cold_resistance" => non_zero(cold_v),
            "pseudo.pseudo_total_lightning_resistance" => non_zero(light_v),
            "pseudo.pseudo_total_chaos_resistance" => non_zero(chaos_v),
            "pseudo.pseudo_total_all_elemental_resistances" => non_zero(all_ele),
            "pseudo.pseudo_total_elemental_resistance" => non_zero(parsed.total_ele_res()),
            "pseudo.pseudo_total_resistance" => non_zero(parsed.total_ele_res() + chaos_v),
            "pseudo.pseudo_total_life" => non_zero(parsed.effective_life()),
            "pseudo.pseudo_total_mana" => non_zero(get(StatId::MaxMana) + 2.0 * (int_v + all_attr)),
            "pseudo.pseudo_total_energy_shield" => non_zero(get(StatId::EnergyShield)),
            "pseudo.pseudo_increased_movement_speed" => non_zero(get(StatId::MovementSpeed)),
            _ => match stat_numeric_suffix(tid) {
                Some("stat_4080418644") => non_zero(str_v),
                Some("stat_3261801346") => non_zero(dex_v),
                Some("stat_328541901") => non_zero(int_v),
                Some("stat_1379411836") => non_zero(all_attr),
                Some("stat_3372524247") => non_zero(fire_v),
                Some("stat_4220027924") => non_zero(cold_v),
                Some("stat_1671376347") => non_zero(light_v),
                Some("stat_2923486259") => non_zero(chaos_v),
                Some("stat_2901986750") => non_zero(all_ele),
                Some("stat_3299347043") => non_zero(get(StatId::MaxLife)),
                Some("stat_1050105434") => non_zero(get(StatId::MaxMana)),
                Some("stat_2250533757") => non_zero(get(StatId::MovementSpeed)),
                Some("stat_915769802") => non_zero(get(StatId::StunThreshold)),
                Some("stat_3489782002") | Some("stat_4052037485") => {
                    non_zero(get(StatId::EnergyShield))
                }
                _ => None,
            },
        }
    }

    /// Compute the quiet live score / value badge for Market Result rows and the Listing Inspector
    /// when a single-stat, weighted-combo, or Best Value sort is active.
    pub fn sort_badge(
        &self,
        sort: &MarketSort,
        active_custom_stats: &[MarketStatEntry],
    ) -> Option<ListingSortBadge> {
        match sort {
            MarketSort::StatDesc {
                stat_id,
                label,
                short_label,
            }
            | MarketSort::StatAsc {
                stat_id,
                label,
                short_label,
            } => {
                let val = self.stat_value(stat_id)?;
                let short = resolve_short_label(short_label, label);
                Some(ListingSortBadge {
                    headline: format!("{short} {}", format_stat_num(val)),
                    breakdown: vec![(short, val)],
                    breakdown_weights: vec![1.0],
                    is_value_metric: false,
                })
            }
            MarketSort::WeightedCombo { entries } => {
                let (score, breakdown, breakdown_weights) = self.eval_weighted_entries(entries)?;
                Some(ListingSortBadge {
                    headline: format!("Score {}", format_stat_num(score)),
                    breakdown,
                    breakdown_weights,
                    is_value_metric: false,
                })
            }
            MarketSort::ComboValueDesc { entries } => {
                if !self.price_div.is_finite() || self.price_div <= 0.0 {
                    return None;
                }
                let (score, breakdown, breakdown_weights) =
                    self.eval_value_score(entries, active_custom_stats)?;
                if score <= 0.0 {
                    return None;
                }
                let ratio = score / self.price_div.max(1e-6);
                Some(ListingSortBadge {
                    headline: format_value_per_div(ratio),
                    breakdown,
                    breakdown_weights,
                    is_value_metric: true,
                })
            }
            _ => None,
        }
    }

    fn eval_weighted_entries(&self, entries: &[SortStatWeight]) -> Option<WeightedEval> {
        if entries.is_empty() {
            return None;
        }
        let mut total = 0.0;
        let mut any_hit = false;
        let mut breakdown = Vec::with_capacity(entries.len());
        let mut weights = Vec::with_capacity(entries.len());
        for e in entries {
            let tid = e.stat_id.trim();
            if tid.is_empty() {
                continue;
            }
            let w = sanitize_weight(e.weight);
            let v = self.stat_value(tid).unwrap_or(0.0);
            if v.abs() > 1e-9 {
                any_hit = true;
            }
            total += v * w;
            let short = resolve_short_label(&e.short_label, &e.label);
            breakdown.push((short, v));
            weights.push(w);
        }
        if any_hit {
            Some((total, breakdown, weights))
        } else {
            None
        }
    }

    fn eval_value_score(
        &self,
        entries: &[SortStatWeight],
        active_custom_stats: &[MarketStatEntry],
    ) -> Option<WeightedEval> {
        if !entries.is_empty() {
            return self.eval_weighted_entries(entries);
        }
        let enabled_custom: Vec<&MarketStatEntry> =
            active_custom_stats.iter().filter(|s| s.enabled).collect();
        if !enabled_custom.is_empty() {
            let mut total = 0.0;
            let mut any_hit = false;
            let mut breakdown = Vec::with_capacity(enabled_custom.len());
            for cs in enabled_custom {
                let v = self.stat_value(&cs.trade_stat_id).unwrap_or(0.0);
                if v.abs() > 1e-9 {
                    any_hit = true;
                }
                total += v;
                breakdown.push((shorten_stat_label(&cs.label), v));
            }
            if any_hit && total > 0.0 {
                let weights = vec![1.0; breakdown.len()];
                return Some((total, breakdown, weights));
            }
        }
        // Auto-fallback when sorting Best Value without explicit combo/stat filters:
        // rank weapons by DPS/div, or armour pieces by combined Defence (AR + EV + 2.5*ES)/div.
        if let Some(dps) = self.dps.filter(|&d| d >= 5.0) {
            return Some((dps, vec![("DPS".to_string(), dps)], vec![1.0]));
        }
        let ar = self.armour.unwrap_or(0) as f64;
        let ev = self.evasion.unwrap_or(0) as f64;
        let es = self.energy_shield.unwrap_or(0) as f64;
        let def = ar + ev + 2.5 * es;
        if def > 0.0 {
            let mut bd = Vec::new();
            if ar > 0.0 {
                bd.push(("AR".to_string(), ar));
            }
            if ev > 0.0 {
                bd.push(("EV".to_string(), ev));
            }
            if es > 0.0 {
                bd.push(("ES".to_string(), es));
            }
            let weights = vec![1.0; bd.len()];
            return Some((def, bd, weights));
        }
        None
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TradeSearchResult {
    pub league: String,
    pub total_matches: u64,
    pub query_id: String,
    pub trade_url: String,
    pub listings: Vec<TradeListing>,
    pub all_result_ids: Vec<String>,
    pub fetched_count: usize,
    pub estimate: Option<PriceEstimate>,
    pub cached: bool,
    pub elapsed_ms: u64,
    pub status_note: Option<String>,
}

impl TradeSearchResult {
    pub fn has_more(&self) -> bool {
        self.fetched_count < self.all_result_ids.len()
    }
}

/// Slot / item category selector for Exalted-UI's browser-free Live Market Shop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketCategory {
    Any,
    TwoHandSword,
    OneHandSword,
    TwoHandMace,
    OneHandMace,
    TwoHandAxe,
    Bow,
    Crossbow,
    Quarterstaff,
    Staff,
    Wand,
    Sceptre,
    Spear,
    BodyArmour,
    Helm,
    Gloves,
    Boots,
    Shield,
    Belt,
    Ring,
    Amulet,
    Jewel,
    Waystone,
    Gem,
    Currency,
}

impl MarketCategory {
    pub const ALL: &'static [MarketCategory] = &[
        MarketCategory::Any,
        MarketCategory::TwoHandSword,
        MarketCategory::OneHandSword,
        MarketCategory::TwoHandMace,
        MarketCategory::OneHandMace,
        MarketCategory::TwoHandAxe,
        MarketCategory::Bow,
        MarketCategory::Crossbow,
        MarketCategory::Quarterstaff,
        MarketCategory::Staff,
        MarketCategory::Wand,
        MarketCategory::Sceptre,
        MarketCategory::Spear,
        MarketCategory::BodyArmour,
        MarketCategory::Helm,
        MarketCategory::Gloves,
        MarketCategory::Boots,
        MarketCategory::Shield,
        MarketCategory::Belt,
        MarketCategory::Ring,
        MarketCategory::Amulet,
        MarketCategory::Jewel,
        MarketCategory::Waystone,
        MarketCategory::Gem,
        MarketCategory::Currency,
    ];

    pub fn id(self) -> &'static str {
        match self {
            MarketCategory::Any => "any",
            MarketCategory::TwoHandSword => "weapon.twosword",
            MarketCategory::OneHandSword => "weapon.onesword",
            MarketCategory::TwoHandMace => "weapon.twomace",
            MarketCategory::OneHandMace => "weapon.onemace",
            MarketCategory::TwoHandAxe => "weapon.twoaxe",
            MarketCategory::Bow => "weapon.bow",
            MarketCategory::Crossbow => "weapon.crossbow",
            MarketCategory::Quarterstaff => "weapon.warstaff",
            MarketCategory::Staff => "weapon.staff",
            MarketCategory::Wand => "weapon.wand",
            MarketCategory::Sceptre => "weapon.sceptre",
            MarketCategory::Spear => "weapon.spear",
            MarketCategory::BodyArmour => "armour.chest",
            MarketCategory::Helm => "armour.helmet",
            MarketCategory::Gloves => "armour.gloves",
            MarketCategory::Boots => "armour.boots",
            MarketCategory::Shield => "armour.shield",
            MarketCategory::Belt => "accessory.belt",
            MarketCategory::Ring => "accessory.ring",
            MarketCategory::Amulet => "accessory.amulet",
            MarketCategory::Jewel => "jewel",
            MarketCategory::Waystone => "map.waystone",
            MarketCategory::Gem => "gem",
            MarketCategory::Currency => "currency",
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|c| c.id().eq_ignore_ascii_case(id))
            .unwrap_or(MarketCategory::Any)
    }

    pub fn trade2_option(self) -> Option<&'static str> {
        if self == MarketCategory::Any {
            None
        } else {
            Some(self.id())
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MarketCategory::Any => "Any Slot",
            MarketCategory::TwoHandSword => "2H Sword",
            MarketCategory::OneHandSword => "1H Sword",
            MarketCategory::TwoHandMace => "2H Mace",
            MarketCategory::OneHandMace => "1H Mace",
            MarketCategory::TwoHandAxe => "2H Axe",
            MarketCategory::Bow => "Bow",
            MarketCategory::Crossbow => "Crossbow",
            MarketCategory::Quarterstaff => "Quarterstaff",
            MarketCategory::Staff => "Staff",
            MarketCategory::Wand => "Wand",
            MarketCategory::Sceptre => "Sceptre",
            MarketCategory::Spear => "Spear",
            MarketCategory::BodyArmour => "Body Armour",
            MarketCategory::Helm => "Helm",
            MarketCategory::Gloves => "Gloves",
            MarketCategory::Boots => "Boots",
            MarketCategory::Shield => "Shield",
            MarketCategory::Belt => "Belt",
            MarketCategory::Ring => "Ring",
            MarketCategory::Amulet => "Amulet",
            MarketCategory::Jewel => "Jewel",
            MarketCategory::Waystone => "Waystone",
            MarketCategory::Gem => "Gem",
            MarketCategory::Currency => "Currency",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketRarityFilter {
    Any,
    Rare,
    Unique,
    Magic,
    NonUnique,
}

impl MarketRarityFilter {
    pub fn label(self) -> &'static str {
        match self {
            MarketRarityFilter::Any => "Any",
            MarketRarityFilter::Rare => "Rare",
            MarketRarityFilter::Unique => "Unique",
            MarketRarityFilter::Magic => "Magic",
            MarketRarityFilter::NonUnique => "Non-Unique",
        }
    }

    pub fn trade2_option(self) -> Option<&'static str> {
        match self {
            MarketRarityFilter::Any => None,
            MarketRarityFilter::Rare => Some("rare"),
            MarketRarityFilter::Unique => Some("unique"),
            MarketRarityFilter::Magic => Some("magic"),
            MarketRarityFilter::NonUnique => Some("nonunique"),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            MarketRarityFilter::Any => "any",
            MarketRarityFilter::Rare => "rare",
            MarketRarityFilter::Unique => "unique",
            MarketRarityFilter::Magic => "magic",
            MarketRarityFilter::NonUnique => "nonunique",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "rare" => MarketRarityFilter::Rare,
            "unique" => MarketRarityFilter::Unique,
            "magic" => MarketRarityFilter::Magic,
            "nonunique" => MarketRarityFilter::NonUnique,
            _ => MarketRarityFilter::Any,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SortStatWeight {
    pub stat_id: String,
    pub label: String,
    pub short_label: String,
    pub weight: f64,
}

impl SortStatWeight {
    #[allow(dead_code)]
    pub fn new(stat_id: impl Into<String>, label: impl Into<String>, weight: f64) -> Self {
        let label = label.into();
        let short_label = shorten_stat_label(&label);
        Self {
            stat_id: stat_id.into(),
            label,
            short_label,
            weight: sanitize_weight(weight),
        }
    }

    #[allow(dead_code)]
    pub fn cycle_weight(&mut self) {
        self.weight = if (self.weight - 1.0).abs() < 0.05 {
            2.0
        } else if (self.weight - 2.0).abs() < 0.05 {
            3.0
        } else {
            1.0
        };
    }

    #[allow(dead_code)]
    pub fn weight_label(&self) -> String {
        let w = sanitize_weight(self.weight);
        if (w - w.round()).abs() < 0.05 {
            format!("{:.0}x", w.round())
        } else {
            format!("{w:.1}x")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MarketSort {
    #[default]
    PriceAsc,
    PriceDesc,
    Newest,
    DpsDesc,
    PdpsDesc,
    EdpsDesc,
    ArmourDesc,
    EvasionDesc,
    EsDesc,
    IlvlDesc,
    StatDesc {
        stat_id: String,
        label: String,
        short_label: String,
    },
    StatAsc {
        stat_id: String,
        label: String,
        short_label: String,
    },
    WeightedCombo {
        entries: Vec<SortStatWeight>,
    },
    ComboValueDesc {
        entries: Vec<SortStatWeight>,
    },
}

impl MarketSort {
    #[allow(dead_code)]
    pub fn cycle(&self) -> Self {
        match self {
            MarketSort::PriceAsc => MarketSort::DpsDesc,
            MarketSort::DpsDesc => MarketSort::Newest,
            _ => MarketSort::PriceAsc,
        }
    }

    #[allow(dead_code)]
    pub fn is_default(&self) -> bool {
        matches!(self, MarketSort::PriceAsc)
    }

    pub fn is_custom_or_combo(&self) -> bool {
        matches!(
            self,
            MarketSort::StatDesc { .. }
                | MarketSort::StatAsc { .. }
                | MarketSort::WeightedCombo { .. }
                | MarketSort::ComboValueDesc { .. }
        )
    }

    pub fn short_button_label(&self) -> String {
        match self {
            MarketSort::PriceAsc => "Sort: Price ↑ ▾".to_string(),
            MarketSort::PriceDesc => "Sort: Price ↓ ▾".to_string(),
            MarketSort::Newest => "Sort: Newest ▾".to_string(),
            MarketSort::DpsDesc => "Sort: DPS ↓ ▾".to_string(),
            MarketSort::PdpsDesc => "Sort: pDPS ↓ ▾".to_string(),
            MarketSort::EdpsDesc => "Sort: eDPS ↓ ▾".to_string(),
            MarketSort::ArmourDesc => "Sort: Armour ↓ ▾".to_string(),
            MarketSort::EvasionDesc => "Sort: Evasion ↓ ▾".to_string(),
            MarketSort::EsDesc => "Sort: ES ↓ ▾".to_string(),
            MarketSort::IlvlDesc => "Sort: iLvl ↓ ▾".to_string(),
            MarketSort::StatDesc {
                short_label, label, ..
            } => {
                let s = truncate_chars(&resolve_short_label(short_label, label), 12);
                format!("Sort: {s} ↓ ▾")
            }
            MarketSort::StatAsc {
                short_label, label, ..
            } => {
                let s = truncate_chars(&resolve_short_label(short_label, label), 12);
                format!("Sort: {s} ↑ ▾")
            }
            MarketSort::WeightedCombo { entries } => match entries.len() {
                0 => "Sort: Price ↑ ▾".to_string(),
                1 => {
                    let s = truncate_chars(
                        &resolve_short_label(&entries[0].short_label, &entries[0].label),
                        12,
                    );
                    format!("Sort: {s} ↓ ▾")
                }
                2 => {
                    let a = compact_chip_word(&resolve_short_label(
                        &entries[0].short_label,
                        &entries[0].label,
                    ));
                    let b = compact_chip_word(&resolve_short_label(
                        &entries[1].short_label,
                        &entries[1].label,
                    ));
                    let pair = truncate_chars(&format!("{a} + {b}"), 14);
                    format!("Sort: {pair} ↓ ▾")
                }
                n => {
                    let a = compact_chip_word(&resolve_short_label(
                        &entries[0].short_label,
                        &entries[0].label,
                    ));
                    let head = truncate_chars(&a, 8);
                    format!("Sort: {head} +{} ↓ ▾", n - 1)
                }
            },
            MarketSort::ComboValueDesc { entries } => match entries.len() {
                0 => "Sort: Value ↓ ▾".to_string(),
                1 => {
                    let a = compact_chip_word(&resolve_short_label(
                        &entries[0].short_label,
                        &entries[0].label,
                    ));
                    format!("Sort: {} Val ▾", truncate_chars(&a, 8))
                }
                n => format!("Sort: Value ({n}) ▾"),
            },
        }
    }

    pub fn label(&self) -> String {
        match self {
            MarketSort::PriceAsc => "Sort: Price ↑".to_string(),
            MarketSort::PriceDesc => "Sort: Price ↓".to_string(),
            MarketSort::Newest => "Sort: Newest".to_string(),
            MarketSort::DpsDesc => "Sort: DPS ↓".to_string(),
            MarketSort::PdpsDesc => "Sort: pDPS ↓".to_string(),
            MarketSort::EdpsDesc => "Sort: eDPS ↓".to_string(),
            MarketSort::ArmourDesc => "Sort: Armour ↓".to_string(),
            MarketSort::EvasionDesc => "Sort: Evasion ↓".to_string(),
            MarketSort::EsDesc => "Sort: ES ↓".to_string(),
            MarketSort::IlvlDesc => "Sort: iLvl ↓".to_string(),
            MarketSort::StatDesc {
                short_label, label, ..
            } => format!("Sort: {} ↓", resolve_short_label(short_label, label)),
            MarketSort::StatAsc {
                short_label, label, ..
            } => format!("Sort: {} ↑", resolve_short_label(short_label, label)),
            MarketSort::WeightedCombo { entries } => {
                if entries.is_empty() {
                    "Sort: Price ↑".to_string()
                } else {
                    let joined: Vec<String> = entries
                        .iter()
                        .map(|e| resolve_short_label(&e.short_label, &e.label))
                        .collect();
                    format!("Sort: {} ↓", joined.join(" + "))
                }
            }
            MarketSort::ComboValueDesc { entries } => {
                if entries.is_empty() {
                    "Sort: Best Value".to_string()
                } else {
                    let joined: Vec<String> = entries
                        .iter()
                        .map(|e| resolve_short_label(&e.short_label, &e.label))
                        .collect();
                    format!("Sort: Best Value ({})", joined.join(" + "))
                }
            }
        }
    }

    pub fn id(&self) -> String {
        match self {
            MarketSort::PriceAsc => "price".to_string(),
            MarketSort::PriceDesc => "price_desc".to_string(),
            MarketSort::Newest => "newest".to_string(),
            MarketSort::DpsDesc => "dps".to_string(),
            MarketSort::PdpsDesc => "pdps".to_string(),
            MarketSort::EdpsDesc => "edps".to_string(),
            MarketSort::ArmourDesc => "ar".to_string(),
            MarketSort::EvasionDesc => "ev".to_string(),
            MarketSort::EsDesc => "es".to_string(),
            MarketSort::IlvlDesc => "ilvl".to_string(),
            MarketSort::StatDesc { stat_id, .. } => format!("stat_desc:{stat_id}"),
            MarketSort::StatAsc { stat_id, .. } => format!("stat_asc:{stat_id}"),
            MarketSort::WeightedCombo { .. } => "weighted_combo".to_string(),
            MarketSort::ComboValueDesc { .. } => "combo_value".to_string(),
        }
    }

    pub fn from_id(s: &str) -> Self {
        let trimmed = s.trim();
        if let Some(stat_id) = trimmed.strip_prefix("stat_desc:") {
            let sid = stat_id.trim();
            if !sid.is_empty() {
                let short = fallback_label_from_stat_id(sid);
                return MarketSort::StatDesc {
                    stat_id: sid.to_string(),
                    label: short.clone(),
                    short_label: short,
                };
            }
        }
        if let Some(stat_id) = trimmed.strip_prefix("stat_asc:") {
            let sid = stat_id.trim();
            if !sid.is_empty() {
                let short = fallback_label_from_stat_id(sid);
                return MarketSort::StatAsc {
                    stat_id: sid.to_string(),
                    label: short.clone(),
                    short_label: short,
                };
            }
        }
        match trimmed {
            "price_desc" => MarketSort::PriceDesc,
            "newest" => MarketSort::Newest,
            "dps" => MarketSort::DpsDesc,
            "pdps" => MarketSort::PdpsDesc,
            "edps" => MarketSort::EdpsDesc,
            "ar" | "armour" => MarketSort::ArmourDesc,
            "ev" | "evasion" => MarketSort::EvasionDesc,
            "es" => MarketSort::EsDesc,
            "ilvl" => MarketSort::IlvlDesc,
            "combo_value" => MarketSort::ComboValueDesc {
                entries: Vec::new(),
            },
            _ => MarketSort::PriceAsc,
        }
    }

    pub fn combo_entries(&self) -> &[SortStatWeight] {
        match self {
            MarketSort::WeightedCombo { entries } | MarketSort::ComboValueDesc { entries } => {
                entries.as_slice()
            }
            _ => &[],
        }
    }

    /// True when switching from `prev` to `self` can re-rank the already-fetched listings locally
    /// with ZERO additional Trade2 API calls.
    pub fn can_resort_locally_from(&self, prev: &Self) -> bool {
        match (self, prev) {
            // Switching to Best Value (auto / active search stats) always re-ranks existing results locally.
            (MarketSort::ComboValueDesc { entries }, _) if entries.is_empty() => true,
            // Toggling between a single-stat sort and a 1-entry Best Value sort on the same stat needs 0 API calls.
            (
                MarketSort::ComboValueDesc { entries },
                MarketSort::StatDesc { stat_id, .. } | MarketSort::StatAsc { stat_id, .. },
            )
            | (
                MarketSort::StatDesc { stat_id, .. } | MarketSort::StatAsc { stat_id, .. },
                MarketSort::ComboValueDesc { entries },
            ) => {
                let tid = stat_id.trim();
                !tid.is_empty() && entries.len() == 1 && entries[0].stat_id.trim() == tid
            }
            // Toggling between WeightedCombo and ComboValueDesc with the exact same combo stats needs 0 API calls.
            (
                MarketSort::WeightedCombo { entries: a },
                MarketSort::ComboValueDesc { entries: b },
            )
            | (
                MarketSort::ComboValueDesc { entries: a },
                MarketSort::WeightedCombo { entries: b },
            ) => !a.is_empty() && same_stat_id_set(a, b),
            // Adjusting weights on the same combo without changing the primary highest-weight stat needs 0 API calls.
            (
                MarketSort::WeightedCombo { entries: a },
                MarketSort::WeightedCombo { entries: b },
            ) => {
                !a.is_empty()
                    && same_stat_id_set(a, b)
                    && primary_combo_stat_id(a) == primary_combo_stat_id(b)
            }
            (
                MarketSort::ComboValueDesc { entries: a },
                MarketSort::ComboValueDesc { entries: b },
            ) => !a.is_empty() && same_stat_id_set(a, b),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketSortPreset {
    StrFireRes,
    LifeEleRes,
    TotalEleRes,
    AllAttributes,
}

impl MarketSortPreset {
    #[allow(dead_code)]
    pub const ALL: &'static [MarketSortPreset] = &[
        MarketSortPreset::StrFireRes,
        MarketSortPreset::LifeEleRes,
        MarketSortPreset::TotalEleRes,
        MarketSortPreset::AllAttributes,
    ];

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            MarketSortPreset::StrFireRes => "Str + Fire Res",
            MarketSortPreset::LifeEleRes => "Life + Ele Res",
            MarketSortPreset::TotalEleRes => "Total Ele Res",
            MarketSortPreset::AllAttributes => "All Attributes",
        }
    }
}

/// Compact a verbose PoE2 Trade2 stat description into a clean short chip label
/// (e.g. `"+# total to Strength"` -> `"Str"`, `"+#% total to Fire Resistance"` -> `"Fire Res"`).
pub fn shorten_stat_label(label: &str) -> String {
    let stripped = label
        .trim()
        .trim_start_matches("[Imp]")
        .trim_start_matches("[Pseudo]")
        .trim();
    let low = stripped.to_ascii_lowercase();
    let exact_hit = if low.contains("all elemental resistance")
        || low.contains("total elemental resistance")
    {
        Some("Ele Res")
    } else if low == "+#% total resistance" || low == "#% total resistance" {
        Some("All Res")
    } else if low.contains("to fire resistance") {
        Some("Fire Res")
    } else if low.contains("to cold resistance") {
        Some("Cold Res")
    } else if low.contains("to lightning resistance") {
        Some("Light Res")
    } else if low.contains("to chaos resistance") {
        Some("Chaos Res")
    } else if low.contains("to all attributes")
        || low == "+# total attributes"
        || low == "# total attributes"
    {
        Some("All Attr")
    } else if low.contains("to strength and dexterity") {
        Some("Str+Dex")
    } else if low.contains("to strength and intelligence") {
        Some("Str+Int")
    } else if low.contains("to dexterity and intelligence") {
        Some("Dex+Int")
    } else if low.ends_with("to strength") {
        Some("Str")
    } else if low.ends_with("to dexterity") {
        Some("Dex")
    } else if low.ends_with("to intelligence") {
        Some("Int")
    } else if low.ends_with("maximum life") {
        Some("Life")
    } else if low.ends_with("maximum mana") {
        Some("Mana")
    } else if low.ends_with("to spirit") {
        Some("Spirit")
    } else if low.contains("increased movement speed") {
        Some("Move Spd")
    } else if low.contains("increased attack speed") {
        Some("Atk Spd")
    } else if low.contains("increased cast speed") {
        Some("Cast Spd")
    } else if low.contains("increased spell damage") {
        Some("Spell Dmg")
    } else if low.contains("increased critical hit chance") {
        Some("Crit Chance")
    } else if low.contains("increased critical damage bonus") {
        Some("Crit Dmg")
    } else if low.contains("increased energy shield") {
        Some("% ES")
    } else if low.ends_with("maximum energy shield") {
        Some("Max ES")
    } else if low.contains("to stun threshold") {
        Some("Stun Thr")
    } else if low.contains("rarity of items found") {
        Some("Rarity")
    } else if low.contains("level of all melee skills") {
        Some("+Melee Lv")
    } else if low.contains("level of all fire skills") {
        Some("+Fire Lv")
    } else if low.contains("level of all cold skills") {
        Some("+Cold Lv")
    } else if low.contains("level of all lightning skills") {
        Some("+Light Lv")
    } else if low.contains("level of all minion skills") {
        Some("+Minion Lv")
    } else if low.contains("level of all spell skills") {
        Some("+Spell Lv")
    } else if low.contains("level of all skills") {
        Some("+All Skills")
    } else {
        None
    };
    if let Some(short) = exact_hit {
        return short.to_string();
    }

    let mut clean = stripped.to_string();
    for prefix in [
        "+#% total to ",
        "+#% total ",
        "+# total to ",
        "+# total ",
        "#% total to ",
        "#% total ",
        "# total to ",
        "# total ",
        "+#% to ",
        "+# to ",
        "#% to ",
        "# to ",
        "+#% ",
        "+# ",
        "#% ",
        "# ",
    ] {
        if clean.to_ascii_lowercase().starts_with(prefix) {
            clean = clean[prefix.len()..].trim().to_string();
            break;
        }
    }
    clean = clean
        .replace("Maximum ", "")
        .replace("maximum ", "")
        .replace("Resistance", "Res")
        .replace("resistance", "Res")
        .replace("Increased ", "Inc ")
        .replace("increased ", "Inc ")
        .replace("Reduced ", "Red ")
        .replace("reduced ", "Red ")
        .replace("Elemental", "Ele")
        .replace("elemental", "Ele")
        .replace("Physical", "Phys")
        .replace("physical", "Phys")
        .replace("Damage", "Dmg")
        .replace("damage", "Dmg")
        .replace("Energy Shield", "ES")
        .replace("energy shield", "ES")
        .replace("Movement Speed", "Move Spd")
        .replace("movement speed", "Move Spd")
        .replace("Critical", "Crit")
        .replace("critical", "Crit")
        .replace("Attributes", "Attr")
        .replace("attributes", "Attr");
    let clean = clean.trim();
    if clean.is_empty() {
        return "Stat".to_string();
    }
    let mut chars = clean.chars();
    let capitalized = match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => "Stat".to_string(),
    };
    truncate_chars(&capitalized, 16)
}

/// Resolve a quick PoE2 Market sort preset against `stat_index`, falling back to verified live
/// PoE2 Trade2 stat IDs so presets work immediately even before catalog warmup completes.
pub fn resolve_sort_preset(
    preset: MarketSortPreset,
    stat_index: &HashMap<String, String>,
) -> MarketSort {
    let find = |keys: &[&str], fallback: &str| -> String {
        for k in keys {
            if let Some(id) = stat_index.get(*k) {
                return id.clone();
            }
        }
        fallback.to_string()
    };

    match preset {
        MarketSortPreset::StrFireRes => {
            let str_id = find(
                &["pseudo:+# total to strength", "explicit:+# to strength"],
                "pseudo.pseudo_total_strength",
            );
            let fire_id = find(
                &[
                    "pseudo:+#% total to fire resistance",
                    "explicit:+#% to fire resistance",
                ],
                "pseudo.pseudo_total_fire_resistance",
            );
            MarketSort::WeightedCombo {
                entries: vec![
                    SortStatWeight {
                        stat_id: str_id,
                        label: "+# total to Strength".to_string(),
                        short_label: "Str".to_string(),
                        weight: 1.0,
                    },
                    SortStatWeight {
                        stat_id: fire_id,
                        label: "+#% total to Fire Resistance".to_string(),
                        short_label: "Fire Res".to_string(),
                        weight: 1.0,
                    },
                ],
            }
        }
        MarketSortPreset::LifeEleRes => {
            let life_id = find(
                &["pseudo:+# total maximum life", "explicit:+# to maximum life"],
                "pseudo.pseudo_total_life",
            );
            let ele_id = find(
                &[
                    "pseudo:+#% total elemental resistance",
                    "pseudo:+#% total to all elemental resistances",
                ],
                "pseudo.pseudo_total_elemental_resistance",
            );
            MarketSort::WeightedCombo {
                entries: vec![
                    SortStatWeight {
                        stat_id: life_id,
                        label: "+# total maximum Life".to_string(),
                        short_label: "Life".to_string(),
                        weight: 1.0,
                    },
                    SortStatWeight {
                        stat_id: ele_id,
                        label: "+#% total Elemental Resistance".to_string(),
                        short_label: "Ele Res".to_string(),
                        weight: 1.0,
                    },
                ],
            }
        }
        MarketSortPreset::TotalEleRes => {
            let ele_id = find(
                &[
                    "pseudo:+#% total elemental resistance",
                    "pseudo:+#% total to all elemental resistances",
                ],
                "pseudo.pseudo_total_elemental_resistance",
            );
            MarketSort::StatDesc {
                stat_id: ele_id,
                label: "+#% total Elemental Resistance".to_string(),
                short_label: "Ele Res".to_string(),
            }
        }
        MarketSortPreset::AllAttributes => {
            let attr_id = find(
                &[
                    "pseudo:+# total attributes",
                    "pseudo:+# total to all attributes",
                ],
                "pseudo.pseudo_total_attributes",
            );
            MarketSort::StatDesc {
                stat_id: attr_id,
                label: "+# total Attributes".to_string(),
                short_label: "All Attr".to_string(),
            }
        }
    }
}

/// Deterministically re-rank fetched Market listings locally (used on initial search completion,
/// `Load +10` pagination merges, and zero-API-call local value/weight toggles).
pub fn sort_market_listings_locally(
    listings: &mut [TradeListing],
    sort: &MarketSort,
    active_custom_stats: &[MarketStatEntry],
) {
    let cmp_price_asc = |a: &TradeListing, b: &TradeListing| {
        a.price_div
            .partial_cmp(&b.price_div)
            .unwrap_or(std::cmp::Ordering::Equal)
    };
    let cmp_opt_f64_desc = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(va), Some(vb)) => vb.partial_cmp(&va).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    };
    let cmp_opt_f64_asc = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(va), Some(vb)) => va.partial_cmp(&vb).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    };

    match sort {
        MarketSort::PriceAsc => {
            listings.sort_by(cmp_price_asc);
        }
        MarketSort::PriceDesc => {
            listings.sort_by(|a, b| {
                b.price_div
                    .partial_cmp(&a.price_div)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        MarketSort::Newest => {
            listings.sort_by(|a, b| {
                match (a.indexed_epoch_s, b.indexed_epoch_s) {
                    (Some(ta), Some(tb)) => tb.cmp(&ta),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                }
                .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::DpsDesc => {
            listings.sort_by(|a, b| cmp_opt_f64_desc(a.dps, b.dps).then_with(|| cmp_price_asc(a, b)));
        }
        MarketSort::PdpsDesc => {
            listings
                .sort_by(|a, b| cmp_opt_f64_desc(a.pdps, b.pdps).then_with(|| cmp_price_asc(a, b)));
        }
        MarketSort::EdpsDesc => {
            listings
                .sort_by(|a, b| cmp_opt_f64_desc(a.edps, b.edps).then_with(|| cmp_price_asc(a, b)));
        }
        MarketSort::ArmourDesc => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_desc(a.armour.map(f64::from), b.armour.map(f64::from))
                    .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::EvasionDesc => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_desc(a.evasion.map(f64::from), b.evasion.map(f64::from))
                    .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::EsDesc => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_desc(
                    a.energy_shield.map(f64::from),
                    b.energy_shield.map(f64::from),
                )
                .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::IlvlDesc => {
            listings.sort_by(|a, b| b.item_level.cmp(&a.item_level).then_with(|| cmp_price_asc(a, b)));
        }
        MarketSort::StatDesc { stat_id, .. } => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_desc(a.stat_value(stat_id), b.stat_value(stat_id))
                    .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::StatAsc { stat_id, .. } => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_asc(a.stat_value(stat_id), b.stat_value(stat_id))
                    .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::WeightedCombo { entries } => {
            if entries.is_empty() {
                listings.sort_by(cmp_price_asc);
            } else {
                listings.sort_by(|a, b| {
                    let sa = a.eval_weighted_entries(entries).map(|(s, _, _)| s);
                    let sb = b.eval_weighted_entries(entries).map(|(s, _, _)| s);
                    cmp_opt_f64_desc(sa, sb).then_with(|| cmp_price_asc(a, b))
                });
            }
        }
        MarketSort::ComboValueDesc { entries } => {
            listings.sort_by(|a, b| {
                let va = if a.price_div.is_finite() && a.price_div > 0.0 {
                    a.eval_value_score(entries, active_custom_stats)
                        .filter(|(s, _, _)| *s > 0.0)
                        .map(|(s, _, _)| s / a.price_div.max(1e-6))
                } else {
                    None
                };
                let vb = if b.price_div.is_finite() && b.price_div > 0.0 {
                    b.eval_value_score(entries, active_custom_stats)
                        .filter(|(s, _, _)| *s > 0.0)
                        .map(|(s, _, _)| s / b.price_div.max(1e-6))
                } else {
                    None
                };
                cmp_opt_f64_desc(va, vb).then_with(|| cmp_price_asc(a, b))
            });
        }
    }
}

fn sanitize_weight(w: f64) -> f64 {
    if w.is_finite() && w > 0.0 {
        w
    } else {
        1.0
    }
}

fn resolve_short_label(short_label: &str, label: &str) -> String {
    let s = short_label.trim();
    if !s.is_empty() {
        s.to_string()
    } else {
        shorten_stat_label(label)
    }
}

fn compact_chip_word(short: &str) -> String {
    match short.trim() {
        "Fire Res" => "Fire".to_string(),
        "Cold Res" => "Cold".to_string(),
        "Light Res" => "Light".to_string(),
        "Chaos Res" => "Chaos".to_string(),
        other => other.to_string(),
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let take_n = max_chars.saturating_sub(1);
    let mut out: String = s.chars().take(take_n).collect();
    out.push('…');
    out
}

fn format_stat_num(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v.round())
    } else {
        format!("{v:.1}")
    }
}

fn format_weighted_val(v: f64, w: f64) -> String {
    let base = format_stat_num(v);
    let wc = sanitize_weight(w);
    if (wc - 1.0).abs() < 0.05 {
        base
    } else if (wc - wc.round()).abs() < 0.05 {
        format!("{base}×{:.0}", wc.round())
    } else {
        format!("{base}×{wc:.1}")
    }
}

fn format_value_per_div(v: f64) -> String {
    if v >= 10_000.0 {
        format!("{:.0}k/div", v / 1000.0)
    } else if v >= 1_000.0 {
        format!("{:.1}k/div", v / 1000.0)
    } else if v >= 100.0 || (v - v.round()).abs() < 0.05 {
        format!("{:.0}/div", v.round())
    } else {
        format!("{v:.1}/div")
    }
}

fn fallback_label_from_stat_id(stat_id: &str) -> String {
    match stat_id {
        "pseudo.pseudo_total_strength" => "Str".to_string(),
        "pseudo.pseudo_total_dexterity" => "Dex".to_string(),
        "pseudo.pseudo_total_intelligence" => "Int".to_string(),
        "pseudo.pseudo_total_all_attributes" | "pseudo.pseudo_total_attributes" => {
            "All Attr".to_string()
        }
        "pseudo.pseudo_total_fire_resistance" => "Fire Res".to_string(),
        "pseudo.pseudo_total_cold_resistance" => "Cold Res".to_string(),
        "pseudo.pseudo_total_lightning_resistance" => "Light Res".to_string(),
        "pseudo.pseudo_total_chaos_resistance" => "Chaos Res".to_string(),
        "pseudo.pseudo_total_elemental_resistance"
        | "pseudo.pseudo_total_all_elemental_resistances" => "Ele Res".to_string(),
        "pseudo.pseudo_total_life" => "Life".to_string(),
        "pseudo.pseudo_total_mana" => "Mana".to_string(),
        "pseudo.pseudo_increased_movement_speed" => "Move Spd".to_string(),
        _ => "Stat".to_string(),
    }
}

fn same_stat_id_set(a: &[SortStatWeight], b: &[SortStatWeight]) -> bool {
    let mut set_a: Vec<&str> = a
        .iter()
        .map(|e| e.stat_id.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let mut set_b: Vec<&str> = b
        .iter()
        .map(|e| e.stat_id.trim())
        .filter(|s| !s.is_empty())
        .collect();
    set_a.sort_unstable();
    set_a.dedup();
    set_b.sort_unstable();
    set_b.dedup();
    set_a == set_b
}

fn primary_combo_stat_id(entries: &[SortStatWeight]) -> Option<&str> {
    let mut best: Option<(&str, f64)> = None;
    for e in entries {
        let tid = e.stat_id.trim();
        if tid.is_empty() {
            continue;
        }
        let w = sanitize_weight(e.weight);
        if best.map(|(_, bw)| w > bw).unwrap_or(true) {
            best = Some((tid, w));
        }
    }
    best.map(|(id, _)| id)
}

fn stat_numeric_suffix(stat_id: &str) -> Option<&str> {
    let tail = stat_id.rsplit('.').next()?;
    if tail.starts_with("stat_") && tail.len() > 5 {
        Some(tail)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MarketStatusFilter {
    /// Official PoE2 Trade2 default (`"available"`): Instant Buyout + Online In-Person sellers.
    #[default]
    Available,
    InstantBuyout,
    OnlineLeague,
    Online,
    Any,
}

impl MarketStatusFilter {
    pub const ALL: [Self; 5] = [
        Self::Available,
        Self::InstantBuyout,
        Self::OnlineLeague,
        Self::Online,
        Self::Any,
    ];

    pub fn trade2_option(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::InstantBuyout => "securable",
            Self::OnlineLeague => "onlineleague",
            Self::Online => "online",
            Self::Any => "any",
        }
    }

    pub fn from_trade2_option(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "available" => Some(Self::Available),
            "securable" => Some(Self::InstantBuyout),
            "onlineleague" => Some(Self::OnlineLeague),
            "online" => Some(Self::Online),
            "any" => Some(Self::Any),
            _ => None,
        }
    }

    pub fn official_label(self) -> &'static str {
        match self {
            Self::Available => "Instant Buyout and In Person",
            Self::InstantBuyout => "Instant Buyout",
            Self::OnlineLeague => "In Person (Online in League)",
            Self::Online => "In Person (Online)",
            Self::Any => "Any",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Available => "Merchant tabs + online in-person sellers",
            Self::InstantBuyout => "Merchant tabs only (buy anytime, even offline)",
            Self::OnlineLeague => "Whisper sellers online in this league",
            Self::Online => "Whisper sellers online in any league",
            Self::Any => "All listings, including offline sellers",
        }
    }

    pub fn button_label(self) -> &'static str {
        match self {
            Self::Available => "Buyout + In Person ▾",
            Self::InstantBuyout => "Instant Buyout ▾",
            Self::OnlineLeague => "Online in League ▾",
            Self::Online => "In Person (Online) ▾",
            Self::Any => "Any Status ▾",
        }
    }

    pub fn compact_button_label(self) -> &'static str {
        match self {
            Self::Available => "Buyout + Online ▾",
            Self::InstantBuyout => "Instant Buyout ▾",
            Self::OnlineLeague => "In League ▾",
            Self::Online => "In Person ▾",
            Self::Any => "Any Status ▾",
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Buyout + In Person",
            Self::InstantBuyout => "Instant Buyout",
            Self::OnlineLeague => "Online in League",
            Self::Online => "In Person (Online)",
            Self::Any => "Any Status",
        }
    }

    #[allow(dead_code)]
    pub fn cycle(self) -> Self {
        match self {
            Self::Available => Self::InstantBuyout,
            Self::InstantBuyout => Self::OnlineLeague,
            Self::OnlineLeague => Self::Online,
            Self::Online => Self::Any,
            Self::Any => Self::Available,
        }
    }
}

/// Arbitrary modifier filter chosen from all ~4,053 official Path of Exile 2 Trade2 stats!
#[derive(Debug, Clone)]
pub struct MarketStatEntry {
    pub trade_stat_id: String,
    pub group: String,
    pub label: String,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct MarketQuickStat {
    pub key: &'static str,
    pub label: &'static str,
    pub sid: StatId,
    pub needle: &'static str,
    pub step: f64,
    pub min_value: f64,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct MarketSearchQuery {
    pub league: String,
    pub core_currency: String,
    pub divine_to_exalted: f64,
    pub divine_to_chaos: f64,
    pub name_query: String,
    pub category: MarketCategory,
    pub rarity: MarketRarityFilter,
    /// Optional max budget `(amount, "exalted" | "divine" | "chaos" | "regal")`
    pub max_price: Option<(f64, String)>,
    pub max_price_currency: String,
    pub min_dps: Option<f64>,
    pub min_armour: Option<u32>,
    pub min_evasion: Option<u32>,
    pub min_es: Option<u32>,
    pub min_ilvl: Option<u32>,
    pub min_sockets: Option<u32>,
    pub max_req_level: Option<u32>,
    pub use_my_level: bool,
    pub player_level: Option<u32>,
    pub corrupted: CorruptedFilter,
    pub status: MarketStatusFilter,
    pub sort: MarketSort,
    pub stats: Vec<MarketQuickStat>,
    pub custom_stats: Vec<MarketStatEntry>,
}

impl MarketSearchQuery {
    pub fn default_for(league: String, core_currency: String, player_level: Option<u32>) -> Self {
        Self {
            league,
            core_currency,
            divine_to_exalted: 300.0,
            divine_to_chaos: 25.0,
            name_query: String::new(),
            category: MarketCategory::Any,
            rarity: MarketRarityFilter::Any,
            max_price: None,
            max_price_currency: "any".to_string(),
            min_dps: None,
            min_armour: None,
            min_evasion: None,
            min_es: None,
            min_ilvl: None,
            min_sockets: None,
            max_req_level: None,
            use_my_level: false,
            player_level,
            corrupted: CorruptedFilter::Any,
            status: MarketStatusFilter::Available,
            sort: MarketSort::PriceAsc,
            stats: default_market_quick_stats(),
            custom_stats: Vec::new(),
        }
    }

    pub fn reset_filters(&mut self) {
        self.name_query.clear();
        self.category = MarketCategory::Any;
        self.rarity = MarketRarityFilter::Any;
        self.max_price = None;
        self.max_price_currency = "any".to_string();
        self.min_dps = None;
        self.min_armour = None;
        self.min_evasion = None;
        self.min_es = None;
        self.min_ilvl = None;
        self.min_sockets = None;
        self.max_req_level = None;
        self.use_my_level = false;
        self.corrupted = CorruptedFilter::Any;
        self.status = MarketStatusFilter::Available;
        self.sort = MarketSort::PriceAsc;
        self.custom_stats.clear();
        for s in &mut self.stats {
            s.enabled = false;
        }
    }

    pub fn cycle_budget_currency(&mut self) {
        self.max_price_currency = match self.max_price_currency.as_str() {
            "any" | "" => "divine".to_string(),
            "divine" => "exalted".to_string(),
            "exalted" => "chaos".to_string(),
            "chaos" => "regal".to_string(),
            _ => "any".to_string(),
        };
        if let Some((amt, _)) = self.max_price {
            self.max_price = Some((amt, self.max_price_currency.clone()));
        }
    }

    pub fn short_budget_currency(&self) -> &'static str {
        match self.max_price_currency.as_str() {
            "divine" => "div",
            "exalted" => "ex",
            "chaos" => "chaos",
            "regal" => "regal",
            _ => "Any",
        }
    }

    /// Count active advanced filters (equipment minimums, level/ilvl, sockets, corrupted, or stat filters).
    pub fn advanced_filter_count(&self) -> usize {
        let mut n = 0usize;
        if self.min_dps.is_some_and(|v| v > 0.0) {
            n += 1;
        }
        if self.min_armour.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_evasion.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_es.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_ilvl.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_sockets.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.effective_max_req_level().is_some() {
            n += 1;
        }
        if self.corrupted != CorruptedFilter::Any {
            n += 1;
        }
        n += self.custom_stats.iter().filter(|s| s.enabled).count();
        n += self.stats.iter().filter(|s| s.enabled).count();
        n
    }

    pub fn summary_title(&self) -> String {
        let mut parts = Vec::new();
        if !self.name_query.trim().is_empty() {
            parts.push(self.name_query.trim().to_string());
        } else if self.category != MarketCategory::Any {
            parts.push(self.category.label().to_string());
        } else {
            parts.push("All Items".to_string());
        }
        if self.rarity != MarketRarityFilter::Any {
            parts.push(self.rarity.label().to_string());
        }
        if let Some((a, ref c)) = self.max_price {
            match c.as_str() {
                "divine" => parts.push(format!("≤{a:.0} div")),
                "exalted" => parts.push(format!("≤{a:.0} ex")),
                "chaos" => parts.push(format!("≤{a:.0} c")),
                "regal" => parts.push(format!("≤{a:.0} regal")),
                _ => parts.push(format!("≤{a:.0}")),
            }
        } else {
            match self.max_price_currency.as_str() {
                "divine" => parts.push("div only".to_string()),
                "exalted" => parts.push("ex only".to_string()),
                "chaos" => parts.push("chaos only".to_string()),
                "regal" => parts.push("regal only".to_string()),
                _ => {}
            }
        }
        if let Some(lv) = self.effective_max_req_level() {
            parts.push(format!("Lv≤{lv}"));
        }
        let stat_cnt = self.custom_stats.iter().filter(|s| s.enabled).count()
            + self.stats.iter().filter(|s| s.enabled).count();
        if stat_cnt > 0 {
            parts.push(format!("{stat_cnt} mod{}", if stat_cnt == 1 { "" } else { "s" }));
        }
        parts.join(" · ")
    }

    pub fn effective_max_req_level(&self) -> Option<u32> {
        if self.use_my_level {
            self.player_level.filter(|&l| l > 0)
        } else {
            self.max_req_level.filter(|&l| l > 0)
        }
    }

    /// Populate this Market search from an active Price Check item and its currently enabled filters.
    /// Returns the text to place in the Market search bar (`name_query`).
    pub fn apply_from_price_check(
        &mut self,
        pc: &PriceCheckState,
        stat_index: &HashMap<String, String>,
    ) -> String {
        self.reset_filters();

        if !pc.league.trim().is_empty() {
            self.league = pc.league.clone();
        }
        if !pc.core_currency.trim().is_empty() {
            self.core_currency = pc.core_currency.clone();
        }
        self.divine_to_exalted = pc.divine_to_exalted;
        self.divine_to_chaos = pc.divine_to_chaos;
        self.corrupted = pc.corrupted_filter;
        self.max_price_currency = pc.price_currency.clone();
        self.status = pc.status;

        if pc.filter_ilvl {
            self.min_ilvl = pc.min_ilvl.filter(|&v| v > 0);
        }
        if pc.filter_sockets {
            self.min_sockets = pc.min_sockets.filter(|&v| v > 0);
        }
        if pc.filter_dps {
            self.min_dps = pc.min_dps.filter(|&v| v > 0.0);
        }

        let mut used_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        for f in pc.stat_filters.iter().filter(|f| f.enabled) {
            if self.custom_stats.len() >= 8 {
                break;
            }
            let Some(ref tid) = f.trade_stat_id else {
                continue;
            };
            if !used_ids.insert(tid.clone()) {
                continue;
            }
            let group = match tid.split('.').next().unwrap_or("explicit") {
                "pseudo" => "PSEUDO",
                "implicit" => "IMPLICIT",
                _ => "EXPLICIT",
            }
            .to_string();

            let label = stat_index
                .iter()
                .find(|(_, v)| v.as_str() == tid.as_str())
                .and_then(|(k, _)| k.split_once(':').map(|(_, body)| prettify_stat_label(body)))
                .unwrap_or_else(|| {
                    if f.is_custom {
                        f.label.clone()
                    } else {
                        f.label
                            .split_once(": ")
                            .map(|(head, _)| head.trim().to_string())
                            .unwrap_or_else(|| f.label.clone())
                    }
                });

            self.custom_stats.push(MarketStatEntry {
                trade_stat_id: tid.clone(),
                group,
                label,
                min_value: f.min_value,
                max_value: f.max_value,
                enabled: true,
            });
        }

        let primary_name = pc
            .item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&pc.item.name)
            .trim()
            .to_string();
        let base_type = pc
            .item
            .base_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let is_unique = pc.item.rarity.eq_ignore_ascii_case("unique");
        if is_unique {
            self.rarity = MarketRarityFilter::Unique;
            self.name_query = primary_name;
        } else if matches!(pc.item.category, ItemCategory::Currency | ItemCategory::SkillGem) {
            self.name_query = primary_name;
        } else if pc.item.category == ItemCategory::Waystone {
            self.category = MarketCategory::Waystone;
            if let Some(bt) = base_type {
                self.name_query = bt;
            } else if !pc.item.rarity.eq_ignore_ascii_case("rare") {
                self.name_query = primary_name;
            }
        } else {
            let is_non_shield_offhand = pc.item.slot == "Shield / Offhand"
                && (pc.item.item_class.as_deref().is_some_and(|c| {
                    let lc = c.to_ascii_lowercase();
                    lc.contains("focus") || lc.contains("foci") || lc.contains("quiver")
                }) || base_type.as_deref().is_some_and(|b| {
                    let lb = b.to_ascii_lowercase();
                    lb.contains("focus") || lb.contains("quiver")
                }));
            let mapped_cat = if is_non_shield_offhand {
                MarketCategory::Any
            } else {
                item_to_trade2_category(&pc.item)
                    .map(MarketCategory::from_id)
                    .unwrap_or(MarketCategory::Any)
            };
            self.category = mapped_cat;

            let has_mod_or_stat_filters =
                !self.custom_stats.is_empty() || self.min_dps.is_some();

            if mapped_cat == MarketCategory::Any || !has_mod_or_stat_filters {
                if let Some(bt) = base_type {
                    self.name_query = bt;
                } else if !pc.item.rarity.eq_ignore_ascii_case("rare") {
                    self.name_query = primary_name;
                }
            }
            if has_mod_or_stat_filters {
                self.rarity = MarketRarityFilter::NonUnique;
            }
        }

        self.name_query.clone()
    }
}

/// Fast fuzzy search over all ~4,053 official Path of Exile 2 Trade2 stats for the
/// PoE2 Market-style `+ Add Stat Filter` autocomplete box!
/// Returns `(trade_stat_id, group_badge, pretty_label)`.
pub fn search_stat_index(
    stat_index: &HashMap<String, String>,
    query: &str,
    limit: usize,
) -> Vec<(String, String, String)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() || stat_index.is_empty() {
        return Vec::new();
    }
    let mut terms: Vec<&str> = Vec::new();
    for raw in q.split_whitespace() {
        match raw {
            "str" => terms.push("strength"),
            "dex" => terms.push("dexterity"),
            "int" => terms.push("intelligence"),
            "res" => terms.push("resistance"),
            "ele" => terms.push("elemental"),
            "phys" => terms.push("physical"),
            "crit" => terms.push("critical"),
            "dmg" => terms.push("damage"),
            "spd" => terms.push("speed"),
            "hp" => terms.push("life"),
            "attr" | "attrs" => terms.push("attribute"),
            "ar" => terms.push("armour"),
            "ev" => terms.push("evasion"),
            "es" => {
                terms.push("energy");
                terms.push("shield");
            }
            "ms" => {
                terms.push("movement");
                terms.push("speed");
            }
            "cs" => {
                terms.push("cast");
                terms.push("speed");
            }
            other => terms.push(other),
        }
    }
    let mut scored: Vec<(i32, String, String, String)> = Vec::new();
    let mut seen_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();

    for (raw_key, stat_id) in stat_index {
        let Some((grp, body)) = raw_key.split_once(':') else {
            continue;
        };
        if !matches!(grp, "pseudo" | "explicit" | "implicit") {
            continue;
        }
        if !terms.iter().all(|t| body.contains(t)) {
            continue;
        }
        if !seen_ids.insert(stat_id.as_str()) {
            continue;
        }
        let mut score = match grp {
            "pseudo" => 360,
            "explicit" => 220,
            _ => 150,
        };
        // Prefer crisp direct gear modifiers over passive-tree / jewel-radius / monster lines
        if body.contains("small passive") || body.contains("notable passive") || body.contains("in radius") {
            score -= 220;
        }
        if body.contains("in your presence") || body.contains("monsters ") || body.contains("per equipped") {
            score -= 120;
        }
        if body.starts_with('#') || body.starts_with("+#") {
            score += 45;
        }
        score -= (body.len() as i32).min(120);
        let group_badge = match grp {
            "pseudo" => "PSEUDO",
            "implicit" => "IMPLICIT",
            _ => "EXPLICIT",
        }
        .to_string();
        scored.push((score, stat_id.clone(), group_badge, prettify_stat_label(body)));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.3.len().cmp(&b.3.len())));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, id, g, lbl)| (id, g, lbl))
        .collect()
}

fn prettify_stat_label(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut cap_next = true;
    for ch in body.chars() {
        if cap_next && ch.is_ascii_alphabetic() {
            for uc in ch.to_uppercase() {
                out.push(uc);
            }
            cap_next = false;
        } else {
            out.push(ch);
            if ch == ' ' {
                cap_next = false;
            }
        }
    }
    out.replace(" life", " Life")
        .replace(" mana", " Mana")
        .replace(" spirit", " Spirit")
        .replace(" fire ", " Fire ")
        .replace(" cold ", " Cold ")
        .replace(" lightning ", " Lightning ")
        .replace(" chaos ", " Chaos ")
        .replace(" physical ", " Physical ")
        .replace(" elemental ", " Elemental ")
        .replace(" resistance", " Resistance")
        .replace(" strength", " Strength")
        .replace(" dexterity", " Dexterity")
        .replace(" intelligence", " Intelligence")
        .replace(" armour", " Armour")
        .replace(" evasion", " Evasion")
        .replace(" energy shield", " Energy Shield")
        .replace(" stun threshold", " Stun Threshold")
        .replace(" stun buildup", " Stun Buildup")
        .replace(" movement speed", " Movement Speed")
        .replace(" attack speed", " Attack Speed")
        .replace(" cast speed", " Cast Speed")
        .replace(" critical ", " Critical ")
}

pub fn default_market_quick_stats() -> Vec<MarketQuickStat> {
    vec![
        MarketQuickStat {
            key: "life",
            label: "+Life",
            sid: StatId::MaxLife,
            needle: "to maximum life",
            step: 15.0,
            min_value: 60.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "fres",
            label: "+Fire Res",
            sid: StatId::FireRes,
            needle: "to fire resistance",
            step: 5.0,
            min_value: 25.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "cres",
            label: "+Cold Res",
            sid: StatId::ColdRes,
            needle: "to cold resistance",
            step: 5.0,
            min_value: 25.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "lres",
            label: "+Light Res",
            sid: StatId::LightningRes,
            needle: "to lightning resistance",
            step: 5.0,
            min_value: 25.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "ms",
            label: "+Move Spd",
            sid: StatId::MovementSpeed,
            needle: "increased movement speed",
            step: 5.0,
            min_value: 20.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "spirit",
            label: "+Spirit",
            sid: StatId::Spirit,
            needle: "to spirit",
            step: 10.0,
            min_value: 30.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "str",
            label: "+STR",
            sid: StatId::Strength,
            needle: "to strength",
            step: 5.0,
            min_value: 20.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "melee",
            label: "+Melee Lv",
            sid: StatId::MeleeLevels,
            needle: "to level of all melee skills",
            step: 1.0,
            min_value: 2.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "as",
            label: "+Atk Spd",
            sid: StatId::AttackSpeed,
            needle: "increased attack speed",
            step: 5.0,
            min_value: 15.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "spell",
            label: "+Spell Dmg",
            sid: StatId::SpellDamage,
            needle: "increased spell damage",
            step: 15.0,
            min_value: 45.0,
            enabled: false,
        },
    ]
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct PriceCheckState {
    pub raw_text: String,
    pub item: ParsedPoe2Item,
    pub league: String,
    pub core_currency: String,
    pub divine_to_exalted: f64,
    pub divine_to_chaos: f64,
    pub economy_match: Option<EconomyItem>,
    pub editor: ItemEditorState,
    pub filter_ilvl: bool,
    pub min_ilvl: Option<u32>,
    pub filter_sockets: bool,
    pub min_sockets: Option<u32>,
    pub filter_dps: bool,
    pub min_dps: Option<f64>,
    pub corrupted_filter: CorruptedFilter,
    pub price_currency: String,
    pub status: MarketStatusFilter,
    pub active_preset: Option<FilterPreset>,
    pub stat_filters: Vec<TradeStatFilter>,
    pub trade_result: Option<TradeSearchResult>,
    pub is_searching: bool,
    pub request_id: u64,
    pub error_message: Option<String>,
}

impl PriceCheckState {
    pub fn build(
        raw_text: String,
        item: ParsedPoe2Item,
        league: String,
        core_currency: String,
        economy: Option<&EconomyDatabase>,
        stat_index: &HashMap<String, String>,
    ) -> Self {
        let editor = ItemEditorState::from_item(&item);
        let economy_match = economy.and_then(|db| {
            db.find_exact(&item.name, item.base_type.as_deref())
                .cloned()
        });
        let (div_ex, div_c) = economy
            .map(|db| (db.divine_to_exalted, db.divine_to_chaos))
            .unwrap_or((300.0, 25.0));

        let mut stat_filters = Vec::new();
        let mut seen_stat_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut seen_templates: std::collections::HashSet<String> = std::collections::HashSet::new();

        // 1) High-value aggregated stats first (preferring pseudo total stats for resists/life/attributes).
        let priority_stats = [
            (StatId::MaxLife, "to maximum life", true),
            (StatId::FireRes, "to fire resistance", true),
            (StatId::ColdRes, "to cold resistance", true),
            (StatId::LightningRes, "to lightning resistance", true),
            (StatId::ChaosRes, "to chaos resistance", true),
            (StatId::MovementSpeed, "increased movement speed", true),
            (StatId::Spirit, "to spirit", true),
            (StatId::MeleeLevels, "to level of all melee skills", true),
            (StatId::FireSkillLevels, "to level of all fire skills", true),
            (StatId::AllSkillLevels, "to level of all skills", true),
            (StatId::EleDamageWithAttacks, "increased elemental damage with attacks", true),
            (StatId::CastSpeed, "increased cast speed", true),
            (StatId::SpellDamage, "increased spell damage", true),
            (StatId::Strength, "to strength", false),
            (StatId::Dexterity, "to dexterity", false),
            (StatId::Intelligence, "to intelligence", false),
            (StatId::AttackSpeed, "increased attack speed", false),
            (StatId::CritChance, "increased critical hit chance", false),
            (StatId::CritDamageBonus, "increased critical damage bonus", false),
            (StatId::LifeRegen, "regenerate", false),
            (StatId::ManaRegen, "increased mana regeneration rate", false),
            (StatId::ItemRarity, "increased rarity of items found", false),
            (StatId::StunBuildup, "increased stun buildup", false),
            (StatId::LifeOnKill, "life per enemy killed", false),
            (StatId::ManaOnKill, "mana per enemy killed", false),
        ];

        for (sid, needle, default_on) in priority_stats {
            if let Some(&val) = item.stats.get(&sid) {
                if val > 0.0 {
                    let trade_id = lookup_trade_stat_id(stat_index, sid, needle);
                    if let Some(ref tid) = trade_id {
                        seen_stat_ids.insert(tid.clone());
                    }
                    seen_templates.insert(needle.to_string());
                    // Default stat range: -20% below rolled value (rounded down).
                    let min_v = ((val * 0.80).floor()).max(1.0);
                    stat_filters.push(TradeStatFilter {
                        label: format!("{}: {}", sid.label(), sid.format_val(val)),
                        trade_stat_id: trade_id,
                        rolled_value: val,
                        min_value: Some(min_v),
                        max_value: None,
                        enabled: default_on && stat_filters.len() < 4,
                        is_custom: false,
                    });
                }
            }
        }

        // 2) Walk EVERY real modifier line on the hovered item (explicit, implicit, fractured, rune)
        //    and match directly against all 4,053 official Path of Exile 2 Trade2 stats!
        //    This guarantees mods like "+8 to Stun Threshold", "15% increased Armour and Evasion",
        //    Mana, Accuracy, Thorns, Block, Leech, etc. are NEVER missed!
        for raw_mod in extract_raw_item_mod_lines(&raw_text) {
            let (clean_line, is_implicit) = strip_mod_line_tags(&raw_mod);
            if clean_line.is_empty() {
                continue;
            }
            let (template, nums) = normalize_mod_line_to_template(&clean_line);
            if template.len() < 4 {
                continue;
            }
            // Skip lines already covered by the priority stats above (e.g. "+11 to maximum Life").
            if seen_templates.iter().any(|needle| {
                template == format!("# {needle}")
                    || template == format!("#% {needle}")
                    || template == format!("+# {needle}")
                    || template == format!("+#% {needle}")
                    || (needle == "regenerate" && template.starts_with("regenerate # life per second"))
            }) {
                continue;
            }
            if seen_templates.contains(&template) {
                continue;
            }

            let (trade_id, inverted) =
                match lookup_exact_mod_template_with_sign(stat_index, &template, is_implicit) {
                    Some((id, inv)) => (Some(id), inv),
                    None => (None, false),
                };
            if let Some(ref tid) = trade_id {
                if seen_stat_ids.contains(tid) {
                    continue;
                }
                seen_stat_ids.insert(tid.clone());
            } else if !stat_index.is_empty() {
                // When the full 4,053-stat index is loaded, skip non-mod flavor/metadata text
                // that doesn't match any official Trade2 stat.
                continue;
            }
            seen_templates.insert(template.clone());

            let raw_rolled = if nums.len() >= 2 {
                ((nums[0] + nums[1]) / 2.0).round()
            } else if nums.len() == 1 {
                nums[0]
            } else {
                0.0
            };
            let rolled = if inverted { -raw_rolled } else { raw_rolled };
            let min_v = if rolled > 0.0 {
                Some((rolled * 0.80).floor().max(1.0))
            } else if rolled < 0.0 {
                Some(rolled.floor())
            } else {
                None
            };
            stat_filters.push(TradeStatFilter {
                label: shorten_mod_filter_label(&clean_line, is_implicit),
                trade_stat_id: trade_id,
                rolled_value: rolled,
                min_value: min_v,
                max_value: None,
                enabled: false,
                is_custom: false,
            });
        }

        // Belt Charm Slots property (`Charm Slots: 2 (augmented)`): surface as a filterable stat
        // even when PoE2 prints it in the belt header instead of repeating a `Has # Charm Slots` line.
        if item.slot == "Belt" {
            if let Some(&slots) = item.stats.get(&StatId::CharmSlots) {
                if slots >= 1.0 {
                    let already_has_charm_slot = stat_filters.iter().any(|f| {
                        let low = f.label.to_ascii_lowercase();
                        low.contains("charm slot")
                            || matches!(
                                f.trade_stat_id.as_deref(),
                                Some(
                                    "explicit.stat_2582079000"
                                        | "implicit.stat_1416292992"
                                        | "explicit.stat_554899692"
                                )
                            )
                    });
                    if !already_has_charm_slot {
                        // On PoE2 Trade2, belt Charm Slots (`Has 1-3 Charm Slots`) are indexed as an implicit stat.
                        let trade_id = lookup_exact_mod_template(
                            stat_index,
                            "has # charm slot",
                            true,
                        );
                        if trade_id.is_some() || stat_index.is_empty() {
                            stat_filters.push(TradeStatFilter {
                                label: format!(
                                    "Has {:.0} Charm Slot{}",
                                    slots,
                                    if slots > 1.0 { "s" } else { "" }
                                ),
                                trade_stat_id: trade_id,
                                rolled_value: slots,
                                min_value: Some(slots.floor()),
                                max_value: None,
                                enabled: false,
                                is_custom: false,
                            });
                        }
                    }
                }
            }
        }

        // For Unique items whose value depends heavily on exact unique roll values (e.g. Ingenuity
        // 30%/30% ring bonuses and Charm Slots), auto-enable up to 3 primary positive explicit rolls
        // at their EXACT rolled value so max-roll Uniques don't match 1-10 ex mid-roll copies.
        if item.rarity.eq_ignore_ascii_case("unique")
            && !stat_filters.iter().any(|f| f.enabled)
        {
            let is_drawback_label = |lbl: &str| {
                let low = lbl.to_ascii_lowercase();
                low.contains("red.")
                    || low.contains("reduced")
                    || low.contains("less ")
                    || low.contains("cannot")
                    || low.starts_with('-')
            };
            let mut enabled_unique_rolls = 0usize;
            for f in &mut stat_filters {
                if enabled_unique_rolls >= 3 {
                    break;
                }
                let is_charm_slot = f.label.to_ascii_lowercase().contains("charm slot");
                if f.label.starts_with("[Imp]") && !is_charm_slot {
                    continue;
                }
                if is_charm_slot && f.rolled_value < 2.0 {
                    continue;
                }
                if f.trade_stat_id.is_some()
                    && f.rolled_value > 0.0
                    && !is_drawback_label(&f.label)
                {
                    f.min_value = Some(f.rolled_value.floor().max(1.0));
                    f.enabled = true;
                    enabled_unique_rolls += 1;
                }
            }
            // Fall back to positive implicits only when no explicit unique rolls matched.
            if enabled_unique_rolls == 0 {
                for f in &mut stat_filters {
                    if enabled_unique_rolls >= 2 {
                        break;
                    }
                    if f.trade_stat_id.is_some()
                        && f.rolled_value > 0.0
                        && !is_drawback_label(&f.label)
                    {
                        f.min_value = Some(f.rolled_value.floor().max(1.0));
                        f.enabled = true;
                        enabled_unique_rolls += 1;
                    }
                }
            }
        }

        let dps = item.stats.get(&StatId::TotalDps).copied();
        let filter_dps = item.slot == "Weapon" && dps.map(|d| d > 20.0).unwrap_or(false);
        let min_dps = dps.map(|d| (d * 0.85).floor());

        let default_corrupted = if item.is_corrupted {
            CorruptedFilter::Yes
        } else if matches!(
            item.category,
            ItemCategory::Currency | ItemCategory::Waystone | ItemCategory::QuestItem
        ) {
            CorruptedFilter::Any
        } else {
            CorruptedFilter::No
        };

        Self {
            raw_text,
            min_ilvl: item.item_level,
            filter_ilvl: false,
            min_sockets: item.sockets,
            filter_sockets: false,
            filter_dps,
            min_dps,
            corrupted_filter: default_corrupted,
            price_currency: "any".to_string(),
            status: MarketStatusFilter::Available,
            active_preset: Some(FilterPreset::Smart),
            item,
            league,
            core_currency,
            divine_to_exalted: div_ex,
            divine_to_chaos: div_c,
            economy_match,
            editor,
            stat_filters,
            trade_result: None,
            is_searching: false,
            request_id: 0,
            error_message: None,
        }
    }

    /// Rebuild stat filters when `stat_index` finishes loading after an early Ctrl+D check,
    /// preserving any custom user-added stat filters while restoring official Trade2 stat IDs
    /// and auto-enabled Unique primary roll filters.
    pub fn hydrate_missing_stat_ids(&mut self, stat_index: &HashMap<String, String>) -> bool {
        if stat_index.is_empty()
            || !self.stat_filters.iter().all(|f| f.trade_stat_id.is_none())
        {
            return false;
        }
        let custom: Vec<TradeStatFilter> = self
            .stat_filters
            .iter()
            .filter(|f| f.is_custom)
            .cloned()
            .collect();
        let rebuilt = Self::build(
            self.raw_text.clone(),
            self.item.clone(),
            self.league.clone(),
            self.core_currency.clone(),
            None,
            stat_index,
        );
        let mut next = custom;
        next.extend(rebuilt.stat_filters);
        self.stat_filters = next;
        true
    }

    pub fn cycle_price_currency(&mut self) {
        self.price_currency = match self.price_currency.as_str() {
            "any" | "" => "divine".to_string(),
            "divine" => "exalted".to_string(),
            "exalted" => "chaos".to_string(),
            _ => "any".to_string(),
        };
    }

    pub fn short_price_currency(&self) -> &'static str {
        match self.price_currency.as_str() {
            "divine" => "div",
            "exalted" => "ex",
            "chaos" => "chaos",
            _ => "Any",
        }
    }

    pub fn adjust_filter_min(&mut self, idx: usize, delta: f64) {
        if let Some(f) = self.stat_filters.get_mut(idx) {
            if f.is_custom {
                let cur = f.min_value.unwrap_or(0.0);
                let next = cur + delta;
                if next <= 0.0 {
                    f.min_value = None;
                } else {
                    f.min_value = Some(next);
                }
            } else if f.rolled_value < 0.0 {
                let cur = f.min_value.unwrap_or(f.rolled_value);
                f.min_value = Some(cur + delta);
            } else {
                let cur = f.min_value.unwrap_or(f.rolled_value);
                f.min_value = Some((cur + delta).max(1.0));
            }
        }
    }

    /// Add a user-searched custom Path of Exile 2 stat option directly to this item's Price Check filters!
    pub fn add_custom_stat(&mut self, trade_stat_id: String, group: &str, label: String) -> usize {
        if let Some(pos) = self
            .stat_filters
            .iter()
            .position(|f| f.trade_stat_id.as_deref() == Some(trade_stat_id.as_str()))
        {
            self.stat_filters[pos].enabled = true;
            return pos;
        }
        let clean_lbl = if group.eq_ignore_ascii_case("implicit") {
            format!("[Imp] {label}")
        } else {
            label
        };
        self.stat_filters.insert(
            0,
            TradeStatFilter {
                label: clean_lbl,
                trade_stat_id: Some(trade_stat_id),
                rolled_value: 0.0,
                min_value: None,
                max_value: None,
                enabled: true,
                is_custom: true,
            },
        );
        0
    }

    pub fn remove_stat_filter(&mut self, idx: usize) {
        if idx < self.stat_filters.len() {
            self.stat_filters.remove(idx);
        }
    }

    /// 1-click filter presets: Smart (-20% top stats, -10% on Uniques), Strict (-10% / exact on Uniques), Base Only, or Clear.
    pub fn apply_preset(&mut self, preset: FilterPreset) {
        self.active_preset = Some(preset);
        let is_unique = self.item.rarity.eq_ignore_ascii_case("unique");
        match preset {
            FilterPreset::Smart => {
                self.filter_ilvl = false;
                self.filter_sockets = false;
                self.filter_dps = self.item.slot == "Weapon" && self.min_dps.map(|d| d > 20.0).unwrap_or(false);
                let mult = if is_unique { 0.90 } else { 0.80 };
                for (i, f) in self.stat_filters.iter_mut().enumerate() {
                    if !f.is_custom && f.rolled_value > 0.0 {
                        f.min_value = Some((f.rolled_value * mult).floor().max(1.0));
                    }
                    f.enabled = f.is_custom || (i < 4 && f.rolled_value >= 0.0);
                }
            }
            FilterPreset::Strict => {
                self.filter_ilvl = self.min_ilvl.is_some();
                self.filter_sockets = self.min_sockets.map(|s| s > 0).unwrap_or(false);
                self.filter_dps = self.item.slot == "Weapon" && self.min_dps.is_some();
                let mult = if is_unique { 1.0 } else { 0.90 };
                for f in &mut self.stat_filters {
                    if !f.is_custom && f.rolled_value > 0.0 {
                        f.min_value = Some((f.rolled_value * mult).floor().max(1.0));
                    }
                    f.enabled = true;
                }
            }
            FilterPreset::BaseOnly => {
                self.filter_ilvl = self.min_ilvl.is_some();
                self.filter_sockets = self.min_sockets.map(|s| s > 0).unwrap_or(false);
                self.filter_dps = false;
                for f in &mut self.stat_filters {
                    f.enabled = false;
                }
            }
            FilterPreset::Clear => {
                self.filter_ilvl = false;
                self.filter_sockets = false;
                self.filter_dps = false;
                self.corrupted_filter = CorruptedFilter::Any;
                self.price_currency = "any".to_string();
                for f in &mut self.stat_filters {
                    f.enabled = false;
                }
            }
        }
    }
}

/// Convert a listing amount+currency into Divine Orb equivalent using live league rates.
pub fn listing_to_divines(amount: f64, currency: &str, div_to_ex: f64, div_to_chaos: f64) -> f64 {
    if amount <= 0.0 {
        return 0.0;
    }
    let ex_per_div = div_to_ex.max(1.0);
    let c_per_div = div_to_chaos.max(1.0);
    match currency {
        "div" | "divine" => amount,
        "ex" | "exalted" => amount / ex_per_div,
        "c" | "chaos" => amount / c_per_div,
        "g.ex" | "greater-exalted-orb" => (amount * 5.0) / ex_per_div,
        "p.ex" | "perfect-exalted-orb" => (amount * 20.0) / ex_per_div,
        "g.c" | "greater-chaos-orb" => (amount * 4.0) / c_per_div,
        "p.c" | "perfect-chaos-orb" => (amount * 12.0) / c_per_div,
        "vaal" => (amount * 0.65) / ex_per_div,
        "chance" => (amount * 0.50) / ex_per_div,
        "alch" | "alchemy" => (amount * 0.35) / ex_per_div,
        "regal" => (amount * 0.30) / ex_per_div,
        "aug" | "augmentation" => (amount * 0.03) / ex_per_div,
        "transmute" | "transmutation" => (amount * 0.02) / ex_per_div,
        "annul" => (amount * 12.0) / ex_per_div,
        "frac" | "fracturing-orb" | "fracturing" => amount * 1.5,
        "lock" | "hinekora-lock" => amount * 40.0,
        "mir.sh" | "mirror-shard" => amount * 30.0,
        "mirror" | "mir" => amount * 600.0,
        _ => amount / ex_per_div,
    }
}

pub fn format_div_value(div_val: f64, core_currency: &str, div_to_ex: f64, div_to_chaos: f64) -> String {
    if div_val >= 0.95 {
        format!("{div_val:.2} div")
    } else if core_currency.eq_ignore_ascii_case("chaos") && div_to_chaos > 1.0 {
        let c = div_val * div_to_chaos;
        if c >= 10.0 {
            format!("{c:.0} c")
        } else {
            format!("{c:.1} c")
        }
    } else if div_to_ex > 1.0 {
        let ex = div_val * div_to_ex;
        if ex >= 10.0 {
            format!("{ex:.0} ex")
        } else {
            format!("{ex:.1} ex")
        }
    } else {
        format!("{div_val:.3} div")
    }
}

/// Anti-price-fixer market valuation: deduplicates by seller account, prefers verified
/// Instant Buyout listings over whisper-only bait when available, trims bottom outliers,
/// flags suspected price-fixers (<55% of median), and builds a 6-bucket distribution histogram.
pub fn compute_price_estimate(
    listings: &[TradeListing],
    core_currency: &str,
    div_to_ex: f64,
    div_to_chaos: f64,
) -> Option<PriceEstimate> {
    let valid: Vec<&TradeListing> = listings
        .iter()
        .filter(|l| l.price_div.is_finite() && l.price_div > 0.0)
        .collect();
    if valid.is_empty() {
        return None;
    }

    // Deduplicate by seller account (keeping each account's lowest listing once) whenever multiple
    // sellers are present so one price-fixer spamming fake listings cannot hijack the median.
    let mut per_acct: HashMap<String, &TradeListing> = HashMap::new();
    for &l in &valid {
        let key = if !l.seller_account.trim().is_empty() {
            l.seller_account.trim().to_ascii_lowercase()
        } else {
            l.seller_ign.trim().to_ascii_lowercase()
        };
        per_acct
            .entry(key)
            .and_modify(|cur| {
                if l.price_div < cur.price_div {
                    *cur = l;
                }
            })
            .or_insert(l);
    }
    let pool_listings: Vec<&TradeListing> = if per_acct.len() >= 3 {
        per_acct.into_values().collect()
    } else {
        valid.clone()
    };

    // Overall lowest listing across the pool (used to detect fake 1-3 ex whisper-bait price fixers).
    let mut all_vals: Vec<f64> = pool_listings.iter().map(|l| l.price_div).collect();
    all_vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let lowest = all_vals[0];

    // Prefer Instant Buyout listings when >= 3 exist because Merchant Tab buyouts cannot be
    // price-fixed by whisper-ignoring bots.
    let buyout_vals: Vec<f64> = pool_listings
        .iter()
        .filter(|l| l.instant_buyout)
        .map(|l| l.price_div)
        .collect();
    let vals: Vec<f64> = if buyout_vals.len() >= 3 {
        let mut b = buyout_vals;
        b.sort_by(|a, c| a.partial_cmp(c).unwrap_or(std::cmp::Ordering::Equal));
        b
    } else {
        all_vals.clone()
    };
    let n = vals.len();

    // Trim bottom outliers (1 when >=5, 2 when >=8) and single top outlier so bait listings don't skew.
    let trim_lo = if n >= 8 {
        2
    } else if n >= 5 {
        1
    } else {
        0
    };
    let trim_hi = if n >= 5 { 1 } else { 0 };
    let trimmed: &[f64] = if n > trim_lo + trim_hi {
        &vals[trim_lo..n - trim_hi]
    } else {
        &vals[..]
    };
    let tn = trimmed.len();
    let median = if tn % 2 == 1 {
        trimmed[tn / 2]
    } else {
        (trimmed[tn / 2 - 1] + trimmed[tn / 2]) / 2.0
    };
    let p25 = trimmed[tn / 4];
    let p75 = trimmed[(tn * 3) / 4];
    let price_fixer_suspected = all_vals.len() >= 4 && lowest < median * 0.55;

    let spread_ratio = if median > 0.0 { (p75 - p25) / median } else { 1.0 };
    let confidence = if n >= 7 && spread_ratio <= 0.45 {
        "HIGH"
    } else if n >= 4 && spread_ratio <= 0.90 {
        "MED"
    } else {
        "LOW"
    };

    // Build 6-bucket price histogram across all listings (so price-fixer gaps show visibly on the left!)
    let mut histogram = vec![0u32; 6];
    let lo = all_vals[0];
    let hi = all_vals[all_vals.len() - 1];
    let span = (hi - lo).max(1e-9);
    for &v in &all_vals {
        let idx = (((v - lo) / span) * 5.999).clamp(0.0, 5.0) as usize;
        histogram[idx] += 1;
    }

    let median_label = format_div_value(median, core_currency, div_to_ex, div_to_chaos);
    let range_label = format!(
        "{} – {}",
        format_div_value(p25, core_currency, div_to_ex, div_to_chaos),
        format_div_value(p75, core_currency, div_to_ex, div_to_chaos)
    );

    // Build chronological last-7-days price trend points (oldest -> newest) for clear line graph!
    let now_ts = now_epoch_s() as i64;
    let seven_days_ago = now_ts - 7 * 86_400;
    let mut timed: Vec<(i64, f64)> = pool_listings
        .iter()
        .filter_map(|l| l.indexed_epoch_s.map(|ts| (ts, l.price_div)))
        .filter(|(ts, _)| *ts >= seven_days_ago)
        .collect();
    timed.sort_by_key(|(ts, _)| *ts);
    let trend_points: Vec<f64> = if timed.len() >= 2 {
        // Bucket chronologically into up to 7 points using each bucket's median so 1 outlier never spikes the line!
        let n_buckets = timed.len().min(7);
        let t_min = timed.first().unwrap().0;
        let t_max = timed.last().unwrap().0;
        if t_max > t_min + 60 {
            let mut buckets: Vec<Vec<f64>> = vec![Vec::new(); n_buckets];
            let span_t = (t_max - t_min) as f64;
            for (ts, val) in &timed {
                let bi = (((*ts - t_min) as f64 / span_t) * ((n_buckets - 1) as f64))
                    .round()
                    .clamp(0.0, (n_buckets - 1) as f64) as usize;
                buckets[bi].push(*val);
            }
            let mut pts = Vec::with_capacity(n_buckets);
            for mut b in buckets {
                if !b.is_empty() {
                    b.sort_by(|a, c| a.partial_cmp(c).unwrap_or(std::cmp::Ordering::Equal));
                    pts.push(b[b.len() / 2]);
                }
            }
            if pts.len() >= 2 {
                pts
            } else {
                timed.iter().map(|(_, v)| *v).collect()
            }
        } else {
            timed.iter().map(|(_, v)| *v).collect()
        }
    } else if vals.len() >= 2 {
        // Fallback when timestamps are absent: smooth distribution curve from trimmed values
        trimmed.to_vec()
    } else {
        Vec::new()
    };
    let trend_pct = if trend_points.len() >= 2 {
        let first = trend_points[0];
        let last = *trend_points.last().unwrap();
        if first > 1e-9 {
            Some(((last - first) / first) * 100.0)
        } else {
            None
        }
    } else {
        None
    };

    Some(PriceEstimate {
        median_div: median,
        median_label,
        range_label,
        confidence,
        price_fixer_suspected,
        sample_count: all_vals.len(),
        histogram,
        trend_points,
        trend_pct,
    })
}

/// Canonical PoE2 item catalog loaded from `api/trade2/data/items` (cached 7 days on disk).
/// Resolves all-caps OCR names (`RUSTED GREATHELM`), noisy prefixes (`NG ROUGH GREAVES`),
/// and Magic affix wrappers (`Hale Torn Gloves of Success`) to exact Trade2 Title Case bases.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemCatalog {
    pub fetched_epoch_s: u64,
    pub bases_lower: HashMap<String, String>,
    pub uniques_lower: HashMap<String, String>,
    #[serde(skip)]
    bases_by_len_desc: Vec<(String, String)>,
}

impl ItemCatalog {
    fn rebuild_index(&mut self) {
        let mut pairs: Vec<(String, String)> = self
            .bases_lower
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        pairs.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        self.bases_by_len_desc = pairs;
    }

    pub fn is_fresh(&self) -> bool {
        !self.bases_lower.is_empty()
            && now_epoch_s().saturating_sub(self.fetched_epoch_s) < 7 * 86_400
    }

    pub fn resolve_unique(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let low = trimmed.to_ascii_lowercase();
        if let Some(canon) = self.uniques_lower.get(&low) {
            return Some(canon.clone());
        }
        // Check segments split on " — "
        for seg in trimmed.split(" — ") {
            let s = seg.trim().to_ascii_lowercase();
            if let Some(canon) = self.uniques_lower.get(&s) {
                return Some(canon.clone());
            }
        }
        None
    }

    pub fn resolve_base(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        // 1) Exact / cleaned candidates (including split segments like "HARDWOOD TARGE — TARGE")
        let mut segments: Vec<&str> = vec![trimmed];
        for seg in trimmed.split(" — ") {
            let s = seg.trim();
            if !s.is_empty() && !segments.contains(&s) {
                segments.push(s);
            }
        }
        for seg in &segments {
            for cand in magic_base_candidates(seg) {
                let low = cand.to_ascii_lowercase();
                if let Some(canon) = self.bases_lower.get(&low) {
                    return Some(canon.clone());
                }
            }
        }
        // 2) Whole-word substring / suffix match against longest known PoE2 base types
        //    (recovers "NG ROUGH GREAVES" -> "Rough Greaves" & "Hale Torn Gloves of Success" -> "Torn Gloves")
        if !self.bases_by_len_desc.is_empty() {
            for seg in &segments {
                let cleaned = clean_base_name(seg);
                let no_suffix = strip_magic_of_suffix(cleaned);
                let hay = format!(" {} ", no_suffix.to_ascii_lowercase());
                for (low_base, canon) in &self.bases_by_len_desc {
                    if low_base.len() < 4 {
                        continue;
                    }
                    let needle = format!(" {low_base} ");
                    if hay.contains(&needle) {
                        return Some(canon.clone());
                    }
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StaticIconCache {
    fetched_epoch_s: u64,
    icons: HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RateBucketKind {
    Search,
    Fetch,
    Whisper,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HideoutTravelOutcome {
    /// Character is teleporting to the seller's hideout in Path of Exile 2 (`{"success": true}`).
    Teleported(String),
    /// Listing is in high demand (`{"success": false}` on first press); second click sends `"continue": true`.
    InDemand {
        listing_id: String,
        message: String,
    },
    /// Saved `POESESSID` was confirmed signed out / expired by `pathofexile.com`.
    SessionExpired(String),
    /// Listing was already sold, delisted, or switched to in-person whisper.
    ItemGone(String),
}

#[derive(Debug, Clone)]
pub struct HideoutTravelTarget {
    pub listing_id: String,
    pub query_id: String,
    pub league: String,
    pub seller_account: String,
    pub seller_ign: String,
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub item_level: u32,
    pub price_amount: f64,
    pub price_currency: String,
    pub fallback_token: Option<String>,
}

impl HideoutTravelTarget {
    pub fn from_listing(listing: &TradeListing, query_id: &str, league: &str) -> Self {
        Self {
            listing_id: listing.id.clone(),
            query_id: query_id.to_string(),
            league: league.to_string(),
            seller_account: listing.seller_account.clone(),
            seller_ign: listing.seller_ign.clone(),
            item_name: listing.display_title(),
            base_type: listing.base_type.clone(),
            rarity: listing.rarity.clone(),
            item_level: listing.item_level,
            price_amount: listing.price_amount,
            price_currency: listing.price_currency.clone(),
            fallback_token: listing.hideout_token.clone(),
        }
    }
}

/// Expand a shortened `TradeListing.price_currency` display tag (e.g. `"ex"`, `"div"`, `"c"`)
/// back into the canonical GGG PoE2 Trade2 currency ID (`"exalted"`, `"divine"`, `"chaos"`, ...).
pub fn expand_trade_currency(short_or_raw: &str) -> String {
    match short_or_raw.trim() {
        "ex" => "exalted".to_string(),
        "div" => "divine".to_string(),
        "c" => "chaos".to_string(),
        "g.ex" => "greater-exalted-orb".to_string(),
        "p.ex" => "perfect-exalted-orb".to_string(),
        "g.c" => "greater-chaos-orb".to_string(),
        "p.c" => "perfect-chaos-orb".to_string(),
        "frac" => "fracturing-orb".to_string(),
        "lock" => "hinekora-lock".to_string(),
        "mir.sh" => "mirror-shard".to_string(),
        "mir" => "mirror".to_string(),
        other => other.to_string(),
    }
}

/// Build a narrow single-listing search query (matching seller account, item, price, and iLvl)
/// used strictly as an authenticated fallback when an anonymous `query_id` has lapsed or did not
/// return `hideout_token`.
pub fn build_single_listing_lookup_json(target: &HideoutTravelTarget) -> Value {
    let mut query = json!({ "status": { "option": "any" } });
    let base = target.base_type.trim();
    if !base.is_empty() {
        query["type"] = json!(base);
    }
    if target.rarity.eq_ignore_ascii_case("unique") {
        let name_only = target
            .item_name
            .split(" — ")
            .next()
            .unwrap_or(&target.item_name)
            .trim();
        if !name_only.is_empty() {
            query["name"] = json!(name_only);
        }
    }
    let mut trade_filters = serde_json::Map::new();
    let seller = target.seller_account.trim();
    if !seller.is_empty() {
        trade_filters.insert("account".into(), json!({ "input": seller }));
    }
    let cur = expand_trade_currency(&target.price_currency);
    if target.price_amount > 0.0 && !cur.is_empty() && cur != "?" {
        trade_filters.insert(
            "price".into(),
            json!({
                "option": cur,
                "min": target.price_amount,
                "max": target.price_amount,
            }),
        );
    }
    let mut filters = serde_json::Map::new();
    if !trade_filters.is_empty() {
        filters.insert(
            "trade_filters".into(),
            json!({ "filters": trade_filters }),
        );
    }
    if target.item_level > 0 {
        filters.insert(
            "type_filters".into(),
            json!({
                "filters": {
                    "ilvl": {
                        "min": target.item_level,
                        "max": target.item_level,
                    }
                }
            }),
        );
    }
    if !filters.is_empty() {
        query["filters"] = Value::Object(filters);
    }
    json!({ "query": query, "sort": { "price": "asc" } })
}

struct TradeRateBucket {
    next_allowed_at: Instant,
    min_gap: Duration,
    last_call_at: Instant,
    /// Learned `(max_hits, period_secs)` sliding-window rules from GGG's `X-Rate-Limit-Ip`.
    rules: Vec<(usize, u64)>,
    /// Recent request timestamps in this process for exact sliding-window pacing.
    recent_hits: VecDeque<Instant>,
}

impl TradeRateBucket {
    fn new(min_gap: Duration, default_rules: Vec<(usize, u64)>) -> Self {
        let past = Instant::now() - Duration::from_secs(60);
        Self {
            next_allowed_at: past,
            min_gap,
            last_call_at: past,
            rules: default_rules,
            recent_hits: VecDeque::with_capacity(64),
        }
    }

    fn prune_old(&mut self, now: Instant) {
        let max_period = self
            .rules
            .iter()
            .map(|&(_, p)| p)
            .max()
            .unwrap_or(60)
            .max(60);
        let cutoff = Duration::from_secs(max_period + 5);
        while let Some(&front) = self.recent_hits.front() {
            if now.saturating_duration_since(front) > cutoff {
                self.recent_hits.pop_front();
            } else {
                break;
            }
        }
    }

    fn required_wait(&mut self, now: Instant) -> Duration {
        self.prune_old(now);
        let mut wait = self.next_allowed_at.saturating_duration_since(now);
        let since_last = now.saturating_duration_since(self.last_call_at);
        if since_last < self.min_gap {
            wait = wait.max(self.min_gap - since_last);
        }
        // Enforce every sliding window with 1 request of safety headroom so we NEVER cross GGG's limit!
        for &(max_hits, period_secs) in &self.rules {
            let safe_cap = max_hits.saturating_sub(1).max(1);
            let window = Duration::from_secs(period_secs);
            let in_window: Vec<Instant> = self
                .recent_hits
                .iter()
                .copied()
                .filter(|&t| now.saturating_duration_since(t) < window)
                .collect();
            if in_window.len() >= safe_cap {
                let oldest_idx = in_window.len() - safe_cap;
                let oldest = in_window[oldest_idx];
                let expire_at = oldest + window + Duration::from_millis(350);
                if expire_at > now {
                    wait = wait.max(expire_at - now);
                }
            }
        }
        wait
    }

    fn recent_count_within(&self, now: Instant, window: Duration) -> usize {
        self.recent_hits
            .iter()
            .filter(|&&t| now.saturating_duration_since(t) < window)
            .count()
    }

    fn record_hit(&mut self, now: Instant) {
        self.last_call_at = now;
        self.recent_hits.push_back(now);
        self.prune_old(now);
    }

    fn update_from_headers(
        &mut self,
        limit_hdr: Option<&str>,
        state_hdr: Option<&str>,
        retry_after_hdr: Option<&str>,
    ) -> Option<u64> {
        let now = Instant::now();
        let parsed_rules = parse_ggg_rate_limit_rules(limit_hdr);
        if !parsed_rules.is_empty() {
            self.rules = parsed_rules;
        }
        let (wait, penalty_secs) =
            compute_ggg_rate_limit_wait(limit_hdr, state_hdr, retry_after_hdr);
        if !wait.is_zero() {
            let until = now + wait;
            if until > self.next_allowed_at {
                self.next_allowed_at = until;
            }
        }
        penalty_secs
    }
}

struct GlobalTradeRateLimiter {
    search: TradeRateBucket,
    fetch: TradeRateBucket,
    whisper: TradeRateBucket,
    /// Unix epoch timestamp until which ALL `pathofexile.com` requests must pause (persisted across restarts!).
    ip_cooldown_until_epoch: u64,
    last_meta_call_at: Instant,
}

impl GlobalTradeRateLimiter {
    fn new() -> Self {
        Self {
            // Conservative defaults matching PoE2 Trade2 quotas until real headers refine them.
            search: TradeRateBucket::new(
                Duration::from_millis(1600),
                vec![(5, 10), (12, 60), (24, 300)],
            ),
            fetch: TradeRateBucket::new(
                Duration::from_millis(850),
                vec![(8, 5), (16, 15), (30, 60)],
            ),
            whisper: TradeRateBucket::new(
                Duration::from_millis(900),
                vec![(15, 60), (45, 300)],
            ),
            ip_cooldown_until_epoch: load_persisted_cooldown_epoch(),
            last_meta_call_at: Instant::now() - Duration::from_secs(30),
        }
    }

    fn active_ip_cooldown_secs(&mut self) -> Option<u64> {
        let now_ep = now_epoch_s();
        if self.ip_cooldown_until_epoch > now_ep {
            Some(self.ip_cooldown_until_epoch - now_ep)
        } else {
            if self.ip_cooldown_until_epoch != 0 {
                self.ip_cooldown_until_epoch = 0;
                clear_persisted_cooldown();
            }
            None
        }
    }

    fn record_ip_penalty(&mut self, secs: u64) {
        let clamped = secs.clamp(5, 3600);
        let until_epoch = now_epoch_s().saturating_add(clamped);
        if until_epoch > self.ip_cooldown_until_epoch {
            self.ip_cooldown_until_epoch = until_epoch;
            if clamped > 5 {
                save_persisted_cooldown_epoch(until_epoch);
            }
        }
        let until_inst = Instant::now() + Duration::from_secs(clamped);
        if until_inst > self.search.next_allowed_at {
            self.search.next_allowed_at = until_inst;
        }
        if until_inst > self.fetch.next_allowed_at {
            self.fetch.next_allowed_at = until_inst;
        }
        if until_inst > self.whisper.next_allowed_at {
            self.whisper.next_allowed_at = until_inst;
        }
    }
}

fn global_trade_limiter() -> &'static Mutex<GlobalTradeRateLimiter> {
    static LIMITER: OnceLock<Mutex<GlobalTradeRateLimiter>> = OnceLock::new();
    LIMITER.get_or_init(|| Mutex::new(GlobalTradeRateLimiter::new()))
}

#[cfg(not(test))]
fn cooldown_cache_path() -> PathBuf {
    config_dir().join("trade2_cooldown.json")
}

#[cfg(not(test))]
fn load_persisted_cooldown_epoch() -> u64 {
    let Ok(raw) = fs::read_to_string(cooldown_cache_path()) else {
        return 0;
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return 0;
    };
    let until = v.get("until_epoch").and_then(|x| x.as_u64()).unwrap_or(0);
    let now_ep = now_epoch_s();
    if until > now_ep && until <= now_ep + 3600 {
        until
    } else {
        let _ = fs::remove_file(cooldown_cache_path());
        0
    }
}

#[cfg(test)]
fn load_persisted_cooldown_epoch() -> u64 {
    0
}

#[cfg(not(test))]
fn save_persisted_cooldown_epoch(until_epoch: u64) {
    let _ = ensure_dirs();
    let payload = json!({ "until_epoch": until_epoch });
    let _ = fs::write(cooldown_cache_path(), payload.to_string());
}

#[cfg(test)]
fn save_persisted_cooldown_epoch(_until_epoch: u64) {}

#[cfg(not(test))]
fn clear_persisted_cooldown() {
    let _ = fs::remove_file(cooldown_cache_path());
}

#[cfg(test)]
fn clear_persisted_cooldown() {}

/// Acquire a shared process-wide Trade2 rate-limit slot.
/// Paces short waits (<= 8s) automatically without ever tripping GGG's IP ban; fails fast
/// locally (0 network calls) when a longer GGG cooldown is active!
fn acquire_trade_slot(kind: RateBucketKind, is_background: bool) -> std::result::Result<(), u64> {
    const MAX_AUTO_PACE: Duration = Duration::from_secs(8);
    loop {
        let sleep_dur = {
            let Ok(mut lim) = global_trade_limiter().lock() else {
                return Ok(());
            };
            if let Some(rem) = lim.active_ip_cooldown_secs() {
                return Err(rem);
            }
            let now = Instant::now();
            if is_background && lim.search.recent_count_within(now, Duration::from_secs(12)) >= 2 {
                // Never let background icon lookups steal search quota from interactive searches!
                return Err(12);
            }
            let bucket = match kind {
                RateBucketKind::Search => &mut lim.search,
                RateBucketKind::Fetch => &mut lim.fetch,
                RateBucketKind::Whisper => &mut lim.whisper,
            };
            let wait = bucket.required_wait(now);
            if wait.is_zero() {
                bucket.record_hit(now);
                return Ok(());
            }
            if is_background || wait > MAX_AUTO_PACE {
                return Err(wait.as_secs().max(1));
            }
            wait
        };
        std::thread::sleep(sleep_dur);
    }
}

/// Polite spacing guard for static `/api/trade2/data/*` metadata requests (never fires during a 429 cooldown).
fn acquire_metadata_slot() -> bool {
    let sleep_dur = {
        let Ok(mut lim) = global_trade_limiter().lock() else {
            return true;
        };
        if lim.active_ip_cooldown_secs().is_some() {
            return false;
        }
        let now = Instant::now();
        let gap = Duration::from_millis(450);
        let since = now.saturating_duration_since(lim.last_meta_call_at);
        if since < gap {
            gap - since
        } else {
            lim.last_meta_call_at = now;
            return true;
        }
    };
    std::thread::sleep(sleep_dur);
    if let Ok(mut lim) = global_trade_limiter().lock() {
        if lim.active_ip_cooldown_secs().is_some() {
            return false;
        }
        lim.last_meta_call_at = Instant::now();
    }
    true
}

fn update_trade_rate_headers_with_account(
    kind: RateBucketKind,
    status_code: Option<u16>,
    ip_limit_hdr: Option<&str>,
    ip_state_hdr: Option<&str>,
    acct_limit_hdr: Option<&str>,
    acct_state_hdr: Option<&str>,
    retry_after_hdr: Option<&str>,
) -> Option<u64> {
    let Ok(mut lim) = global_trade_limiter().lock() else {
        return retry_after_hdr.and_then(|s| s.trim().parse::<u64>().ok());
    };
    let bucket = match kind {
        RateBucketKind::Search => &mut lim.search,
        RateBucketKind::Fetch => &mut lim.fetch,
        RateBucketKind::Whisper => &mut lim.whisper,
    };
    let ip_pen = bucket.update_from_headers(ip_limit_hdr, ip_state_hdr, retry_after_hdr);
    let acct_pen = if acct_limit_hdr.is_some() || acct_state_hdr.is_some() {
        bucket.update_from_headers(acct_limit_hdr, acct_state_hdr, retry_after_hdr)
    } else {
        None
    };
    let mut penalty = match (ip_pen, acct_pen) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    if status_code == Some(429) {
        let pen_s = penalty.unwrap_or(30).max(5);
        if kind == RateBucketKind::Whisper && ip_pen.is_none() && acct_pen.is_some() {
            // Account-only whisper limit: hold the whisper bucket without blocking anonymous price searches.
            let until = Instant::now() + Duration::from_secs(pen_s);
            if until > bucket.next_allowed_at {
                bucket.next_allowed_at = until;
            }
        } else {
            lim.record_ip_penalty(pen_s);
        }
        penalty = Some(pen_s);
    } else if let Some(pen_s) = ip_pen {
        if pen_s > 0 {
            lim.record_ip_penalty(pen_s);
        }
    }
    penalty
}

fn update_trade_rate_headers(
    kind: RateBucketKind,
    status_code: Option<u16>,
    limit_hdr: Option<&str>,
    state_hdr: Option<&str>,
    retry_after_hdr: Option<&str>,
) -> Option<u64> {
    update_trade_rate_headers_with_account(
        kind,
        status_code,
        limit_hdr,
        state_hdr,
        None,
        None,
        retry_after_hdr,
    )
}

/// Parse `(max_hits, period_secs)` sliding-window rules from GGG's `X-Rate-Limit-Ip` header.
fn parse_ggg_rate_limit_rules(limit_hdr: Option<&str>) -> Vec<(usize, u64)> {
    let Some(lim) = limit_hdr else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for part in lim.split(',') {
        let nums: Vec<u64> = part
            .trim()
            .split(':')
            .filter_map(|p| p.parse::<u64>().ok())
            .collect();
        if nums.len() >= 2 && nums[0] >= 1 && nums[1] >= 1 {
            out.push((nums[0] as usize, nums[1]));
        }
    }
    out
}

/// Parse GGG's `X-Rate-Limit-Ip` (`max:period:penalty,...`), `X-Rate-Limit-Ip-State`
/// (`cur:period:active_penalty,...`), and `Retry-After` headers into `(pacing_wait, active_penalty_secs)`.
fn compute_ggg_rate_limit_wait(
    limit_hdr: Option<&str>,
    state_hdr: Option<&str>,
    retry_after_hdr: Option<&str>,
) -> (Duration, Option<u64>) {
    let mut wait_secs: f64 = 0.0;
    let mut penalty_secs: Option<u64> = None;

    if let Some(ra) = retry_after_hdr {
        if let Ok(sec) = ra.trim().parse::<u64>() {
            let clamped = sec.clamp(1, 3600);
            wait_secs = wait_secs.max(clamped as f64);
            penalty_secs = Some(penalty_secs.map_or(clamped, |p| p.max(clamped)));
        }
    }
    if let (Some(lim), Some(st)) = (limit_hdr, state_hdr) {
        for (l_part, s_part) in lim.split(',').zip(st.split(',')) {
            let l_nums: Vec<u64> = l_part
                .trim()
                .split(':')
                .filter_map(|p| p.parse::<u64>().ok())
                .collect();
            let s_nums: Vec<u64> = s_part
                .trim()
                .split(':')
                .filter_map(|p| p.parse::<u64>().ok())
                .collect();
            if l_nums.len() >= 2 && s_nums.len() >= 3 {
                let max_hits = l_nums[0];
                let period_secs = l_nums[1];
                let cur_hits = s_nums[0];
                let active_penalty = s_nums[2];
                if active_penalty > 0 {
                    let clamped = active_penalty.min(3600);
                    wait_secs = wait_secs.max(clamped as f64);
                    penalty_secs = Some(penalty_secs.map_or(clamped, |p| p.max(clamped)));
                } else if max_hits >= 2 && cur_hits >= max_hits.saturating_sub(1) {
                    // Leave genuine breathing room proportional to the sliding window period so
                    // we never trip the long 60s/300s penalty bucket!
                    let pace = (period_secs as f64 / max_hits as f64).clamp(2.0, 12.0);
                    wait_secs = wait_secs.max(pace);
                }
            }
        }
    }
    (Duration::from_secs_f64(wait_secs), penalty_secs)
}

/// Convert raw HTTP / Winsock / transport errors into clear everyday messages for players.
pub fn format_friendly_trade_error(
    code: Option<u16>,
    retry_after_secs: Option<u64>,
    detail: &str,
) -> String {
    if let Some(429) = code {
        return match retry_after_secs.filter(|&s| s > 0) {
            Some(s) if s >= 60 => {
                let mins = s / 60;
                let rem = s % 60;
                let dur = if rem == 0 {
                    format!("{mins}m")
                } else {
                    format!("{mins}m {rem}s")
                };
                format!(
                    "PoE2 Trade rate limit reached — ready again in {dur}. Please wait for the timer (retrying early can extend the cooldown)."
                )
            }
            Some(s) => format!(
                "PoE2 Trade rate limit reached — ready again in {s}s. Wait for the timer before clicking Retry."
            ),
            None => "PoE2 Trade rate limit reached — please wait a moment before clicking Retry."
                .to_string(),
        };
    }
    if let Some(c @ 502..=504) = code {
        return format!(
            "PoE2 Trade servers are temporarily busy (HTTP {c}). Please click Retry in a moment."
        );
    }
    if let Some(403) = code {
        return "PoE2 Trade temporarily paused this request (HTTP 403). Please wait a few seconds and click Retry."
            .to_string();
    }
    if let Some(400) = code {
        let low = detail.to_ascii_lowercase();
        if low.contains("too complex") || low.contains("reduce the amount of filters") {
            return "This search has too many combined filters for anonymous PoE2 Trade — remove one filter or combo stat and click Retry."
                .to_string();
        }
        if low.contains("unknown sort") || low.contains("invalid query") {
            return "PoE2 Trade could not run this sort or filter combination — simplify or reset filters and click Retry."
                .to_string();
        }
    }
    if let Some(c) = code {
        return format!("PoE2 Trade returned an error (HTTP {c}). Click Retry to try again.");
    }
    let low = detail.to_ascii_lowercase();
    if low.contains("10060")
        || low.contains("timed out")
        || low.contains("did not properly respond")
        || low.contains("timeout")
    {
        "Connection to PoE2 Trade timed out — servers or your network responded slowly. Click Retry to try again."
            .to_string()
    } else if low.contains("dns") || low.contains("resolve") || low.contains("no such host") {
        "Could not reach PoE2 Trade — check your internet connection and click Retry.".to_string()
    } else {
        "Connection to PoE2 Trade was interrupted. Click Retry to try again.".to_string()
    }
}

/// True when an HTTP 403 body is an official GGG JSON authorization refusal (e.g.
/// `{"error":{"code":6,"message":"Forbidden"}}`) rather than a transient Cloudflare HTML challenge.
fn is_ggg_json_auth_error(body: &str) -> bool {
    let trimmed = body.trim();
    if trimmed.is_empty() || trimmed.starts_with('<') {
        return false;
    }
    serde_json::from_str::<Value>(trimmed)
        .ok()
        .and_then(|v| v.get("error").cloned())
        .is_some()
}

/// Inspect an authenticated `/api/trade2/fetch/{id}` JSON response for `listing_id`:
/// - `Ok(Ok(token))` when GGG issued a fresh `hideout_token`.
/// - `Ok(Err(SessionExpired))` when the listing is still an Instant Buyout (`fee` present) yet
///   `hideout_token` was omitted (GGG answers expired/rejected `POESESSID` cookies anonymously).
/// - `Ok(Err(ItemGone))` when the listing is missing/null or no longer an Instant Buyout.
fn classify_authenticated_fetch_hideout_token(
    body: &str,
    listing_id: &str,
) -> std::result::Result<std::result::Result<String, HideoutTravelOutcome>, String> {
    let root: Value = serde_json::from_str(body)
        .map_err(|_| "Unexpected response from PoE2 Trade2 fetch endpoint.".to_string())?;
    let Some(arr) = root.get("result").and_then(|v| v.as_array()) else {
        return Ok(Err(HideoutTravelOutcome::ItemGone(
            "Item is no longer available (already bought or unlisted).".to_string(),
        )));
    };
    let clean_id = listing_id.trim();
    let found = arr
        .iter()
        .filter(|e| !e.is_null())
        .find(|e| {
            clean_id.is_empty()
                || e.get("id")
                    .and_then(|s| s.as_str())
                    .map(|id| id == clean_id)
                    .unwrap_or(false)
        });
    let Some(entry) = found else {
        return Ok(Err(HideoutTravelOutcome::ItemGone(
            "Item is no longer available (already bought or unlisted).".to_string(),
        )));
    };
    if let Some(tok) = entry
        .pointer("/listing/hideout_token")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(Ok(tok.to_string()));
    }
    let still_buyout = entry
        .pointer("/listing/fee")
        .is_some_and(|v| v.as_u64().is_some());
    if still_buyout {
        Ok(Err(HideoutTravelOutcome::SessionExpired(
            "Your Path of Exile 2 session expired — reconnect in Settings → General.".to_string(),
        )))
    } else {
        Ok(Err(HideoutTravelOutcome::ItemGone(
            "Seller switched this listing to in-person trade — use Whisper instead.".to_string(),
        )))
    }
}

/// Classify an HTTP status + body from `POST /api/trade2/whisper`.
fn classify_whisper_http_result(
    code: u16,
    body: &str,
    retry_s: Option<u64>,
    continue_anyway: bool,
    listing_id: &str,
    seller: &str,
    item_name: &str,
) -> std::result::Result<HideoutTravelOutcome, String> {
    if (200..=299).contains(&code) {
        let succeeded = serde_json::from_str::<Value>(body.trim())
            .ok()
            .and_then(|v| v.get("success").and_then(|b| b.as_bool()))
            .unwrap_or(false);
        if succeeded {
            let who = if seller.trim().is_empty() {
                "seller".to_string()
            } else {
                format!("{seller}'s")
            };
            let label = if item_name.trim().is_empty() {
                format!("Teleporting to {who} hideout in Path of Exile 2...")
            } else {
                format!("Teleporting to {who} hideout ({item_name})...")
            };
            Ok(HideoutTravelOutcome::Teleported(label))
        } else if !continue_anyway {
            let item = if item_name.trim().is_empty() {
                "Listing"
            } else {
                item_name.trim()
            };
            Ok(HideoutTravelOutcome::InDemand {
                listing_id: listing_id.to_string(),
                message: format!(
                    "{item} is in high demand — click Teleport Anyway to travel."
                ),
            })
        } else {
            Ok(HideoutTravelOutcome::ItemGone(
                "Item is no longer available (already bought or seller left).".to_string(),
            ))
        }
    } else if code == 401 || (code == 403 && is_ggg_json_auth_error(body)) {
        Ok(HideoutTravelOutcome::SessionExpired(
            "Your Path of Exile 2 session expired — reconnect in Settings → General.".to_string(),
        ))
    } else if code == 403 {
        Err(
            "Cloudflare temporarily challenged this request (HTTP 403) — wait a moment and retry, or reconnect in Settings → General."
                .to_string(),
        )
    } else if matches!(code, 400 | 404) {
        if let Some(msg) = serde_json::from_str::<Value>(body.trim())
            .ok()
            .and_then(|v| {
                v.pointer("/error/message")
                    .and_then(|m| m.as_str())
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| !s.is_empty())
        {
            let lower = msg.to_ascii_lowercase();
            let looks_gone = lower.contains("not found")
                || lower.contains("no longer")
                || lower.contains("expired")
                || lower.contains("unavailable")
                || lower.contains("invalid token");
            if !looks_gone {
                return Err(msg);
            }
        }
        Ok(HideoutTravelOutcome::ItemGone(
            "Item is no longer available (already bought or unlisted).".to_string(),
        ))
    } else {
        Err(format_friendly_trade_error(Some(code), retry_s, body))
    }
}

/// Official PoE2 Trade2 + Economy client with shared process-wide rate-limit throttling & 120s query cache.
pub struct TradeClient {
    http: Agent,
    pub leagues: Vec<String>,
    pub economy: Option<EconomyDatabase>,
    pub stat_index: HashMap<String, String>,
    pub static_icons: HashMap<String, String>,
    pub item_catalog: ItemCatalog,
    pub poe_session: Option<crate::poe_auth::PoeSession>,
    /// Short-lived (<240s) `(listing_id, hideout_token, fetched_at)` saved only when GGG responds
    /// that an item is in high demand so a second manual click can send `"continue": true`.
    pending_in_demand_hideout: Option<(String, String, Instant)>,
    query_cache: HashMap<String, (Instant, TradeSearchResult)>,
}

impl TradeClient {
    pub fn new() -> Self {
        let http = crate::actions::http_agent_builder()
            .timeout(Duration::from_secs(12))
            .user_agent(USER_AGENT)
            .build();
        let economy = load_economy_cache();
        let stat_index = load_stat_index_cache().unwrap_or_default();
        let static_icons = load_static_icons_cache()
            .map(|c| c.icons)
            .unwrap_or_default();
        let item_catalog = load_item_catalog_cache().unwrap_or_default();
        let poe_session = crate::poe_auth::load_poe_session();
        Self {
            http,
            leagues: vec![
                "Conquerors of Wraeclast".to_string(),
                "HC Conquerors of Wraeclast".to_string(),
                "Standard".to_string(),
                "Hardcore".to_string(),
            ],
            economy,
            stat_index,
            static_icons,
            item_catalog,
            poe_session,
            pending_in_demand_hideout: None,
            query_cache: HashMap::new(),
        }
    }

    pub fn set_poe_session(&mut self, session: Option<crate::poe_auth::PoeSession>) {
        if let Some((_, mut tok, _)) = self.pending_in_demand_hideout.take() {
            crate::poe_auth::zeroize_string(&mut tok);
        }
        self.poe_session = session;
    }

    fn attach_poe_auth_headers(&self, mut req: ureq::Request, url: &str) -> ureq::Request {
        if let Some(ref sess) = self.poe_session {
            if let Some(cookie) = sess.cookie_header_for_url(url) {
                req = req.set("Cookie", &cookie);
                if let Some(ua) = sess.user_agent() {
                    req = req.set("User-Agent", ua);
                }
            }
        }
        req
    }

    fn fetch_authenticated_hideout_token(
        &mut self,
        listing_id: &str,
        query_id: &str,
    ) -> std::result::Result<std::result::Result<String, HideoutTravelOutcome>, String> {
        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Fetch, false) {
            return Err(format_friendly_trade_error(Some(429), Some(wait_s), ""));
        }
        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{}?query={}&realm=poe2",
            url_encode(listing_id.trim()),
            url_encode(query_id.trim())
        );
        let req = self
            .attach_poe_auth_headers(self.http.get(&fetch_url), &fetch_url)
            .set("Accept", "application/json");

        match req.call() {
            Ok(resp) => {
                update_trade_rate_headers_with_account(
                    RateBucketKind::Fetch,
                    Some(200),
                    resp.header("x-rate-limit-ip"),
                    resp.header("x-rate-limit-ip-state"),
                    resp.header("x-rate-limit-account"),
                    resp.header("x-rate-limit-account-state"),
                    resp.header("retry-after"),
                );
                let body = resp
                    .into_string()
                    .map_err(|e| format_friendly_trade_error(None, None, &e.to_string()))?;
                classify_authenticated_fetch_hideout_token(&body, listing_id)
            }
            Err(ureq::Error::Status(code, resp)) => {
                let retry_s = update_trade_rate_headers_with_account(
                    RateBucketKind::Fetch,
                    Some(code),
                    resp.header("x-rate-limit-ip"),
                    resp.header("x-rate-limit-ip-state"),
                    resp.header("x-rate-limit-account"),
                    resp.header("x-rate-limit-account-state"),
                    resp.header("retry-after"),
                );
                let body = resp.into_string().unwrap_or_default();
                match code {
                    401 => Ok(Err(HideoutTravelOutcome::SessionExpired(
                        "Your Path of Exile 2 session expired — reconnect in Settings → General."
                            .to_string(),
                    ))),
                    403 if is_ggg_json_auth_error(&body) => {
                        Ok(Err(HideoutTravelOutcome::SessionExpired(
                            "Your Path of Exile 2 session expired — reconnect in Settings → General."
                                .to_string(),
                        )))
                    }
                    400 | 404 => Ok(Err(HideoutTravelOutcome::ItemGone(
                        "Item is no longer available (already bought or unlisted).".to_string(),
                    ))),
                    _ => Err(format_friendly_trade_error(Some(code), retry_s, &body)),
                }
            }
            Err(ureq::Error::Transport(t)) => {
                Err(format_friendly_trade_error(None, None, &t.to_string()))
            }
        }
    }

    fn authenticated_single_listing_hideout_lookup(
        &mut self,
        target: &HideoutTravelTarget,
    ) -> std::result::Result<std::result::Result<String, HideoutTravelOutcome>, String> {
        let league = map_ssf_to_trade_league(&target.league);
        if league.trim().is_empty() || target.listing_id.trim().is_empty() {
            return Ok(Err(HideoutTravelOutcome::ItemGone(
                "Item is no longer available (already bought or unlisted).".to_string(),
            )));
        }
        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Search, false) {
            return Err(format_friendly_trade_error(Some(429), Some(wait_s), ""));
        }
        let enc_league = url_encode(&league);
        let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");
        let body_json = build_single_listing_lookup_json(target);
        let req = self
            .attach_poe_auth_headers(self.http.post(&search_url), &search_url)
            .set("Accept", "application/json")
            .set("Content-Type", "application/json");
        let resp_body = match req.send_json(body_json) {
            Ok(resp) => {
                update_trade_rate_headers_with_account(
                    RateBucketKind::Search,
                    Some(200),
                    resp.header("x-rate-limit-ip"),
                    resp.header("x-rate-limit-ip-state"),
                    resp.header("x-rate-limit-account"),
                    resp.header("x-rate-limit-account-state"),
                    resp.header("retry-after"),
                );
                resp.into_string()
                    .map_err(|e| format_friendly_trade_error(None, None, &e.to_string()))?
            }
            Err(ureq::Error::Status(code, resp)) => {
                let retry_s = update_trade_rate_headers_with_account(
                    RateBucketKind::Search,
                    Some(code),
                    resp.header("x-rate-limit-ip"),
                    resp.header("x-rate-limit-ip-state"),
                    resp.header("x-rate-limit-account"),
                    resp.header("x-rate-limit-account-state"),
                    resp.header("retry-after"),
                );
                let body = resp.into_string().unwrap_or_default();
                return Err(format_friendly_trade_error(Some(code), retry_s, &body));
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(format_friendly_trade_error(None, None, &t.to_string()));
            }
        };
        let root: Value = serde_json::from_str(&resp_body)
            .map_err(|_| "Unexpected response from PoE2 Trade2 search endpoint.".to_string())?;
        let new_qid = root.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let has_id = root
            .get("result")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str())
                    .any(|id| id == target.listing_id.trim())
            });
        if !has_id || new_qid.is_empty() {
            return Ok(Err(HideoutTravelOutcome::ItemGone(
                "Item is no longer available (already bought or unlisted).".to_string(),
            )));
        }
        self.fetch_authenticated_hideout_token(&target.listing_id, new_qid)
    }

    /// Manually trigger Path of Exile 2's official Instant Buyout Travel to Hideout for one listing.
    ///
    /// Security & protocol design:
    /// - Routine Price Check and Market searches stay 100% anonymous; `POESESSID` is ONLY sent here
    ///   on an explicit user click.
    /// - Fetches a fresh 5-minute `hideout_token` for `listing_id` on demand; if the fast fetch
    ///   omits `hideout_token`, authoritatively checks `/my-account` BEFORE ever treating a session
    ///   as expired, and falls back to an authenticated single-listing lookup when signed in.
    /// - Uses the dedicated `RateBucketKind::Whisper` bucket (`trade-whisper-request-limit`) and
    ///   checks GGG's JSON `{"success": true}` vs `"in demand"` (`{"continue": true}` on second click).
    pub fn travel_to_hideout(
        &mut self,
        target: &HideoutTravelTarget,
    ) -> std::result::Result<HideoutTravelOutcome, String> {
        if self.poe_session.is_none() {
            return Ok(HideoutTravelOutcome::SessionExpired(
                "Your Path of Exile 2 account needs to be connected first in Settings → General."
                    .to_string(),
            ));
        }

        const TOKEN_MAX_AGE: Duration = Duration::from_secs(240);
        let clean_id = target.listing_id.trim();
        let (mut token, continue_anyway) = if let Some((saved_id, saved_tok, ts)) =
            self.pending_in_demand_hideout.take()
        {
            if !clean_id.is_empty() && saved_id == clean_id && ts.elapsed() < TOKEN_MAX_AGE {
                (saved_tok, true)
            } else {
                let mut old = saved_tok;
                crate::poe_auth::zeroize_string(&mut old);
                match self.resolve_fresh_hideout_token(target)? {
                    Ok(tok) => (tok, false),
                    Err(outcome) => return Ok(outcome),
                }
            }
        } else {
            match self.resolve_fresh_hideout_token(target)? {
                Ok(tok) => (tok, false),
                Err(outcome) => return Ok(outcome),
            }
        };

        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Whisper, false) {
            crate::poe_auth::zeroize_string(&mut token);
            return Err(format_friendly_trade_error(Some(429), Some(wait_s), ""));
        }

        const WHISPER_URL: &str = "https://www.pathofexile.com/api/trade2/whisper";
        let req = self
            .attach_poe_auth_headers(self.http.post(WHISPER_URL), WHISPER_URL)
            .set("Accept", "application/json")
            .set("Content-Type", "application/json")
            .set("X-Requested-With", "XMLHttpRequest")
            .set("Origin", "https://www.pathofexile.com")
            .set("Referer", "https://www.pathofexile.com/trade2");

        let payload = if continue_anyway {
            json!({ "token": token, "continue": true })
        } else {
            json!({ "token": token })
        };

        let result = match req.send_json(payload) {
            Ok(resp) => {
                update_trade_rate_headers_with_account(
                    RateBucketKind::Whisper,
                    Some(200),
                    resp.header("x-rate-limit-ip"),
                    resp.header("x-rate-limit-ip-state"),
                    resp.header("x-rate-limit-account"),
                    resp.header("x-rate-limit-account-state"),
                    resp.header("retry-after"),
                );
                let body = resp.into_string().unwrap_or_default();
                classify_whisper_http_result(
                    200,
                    &body,
                    None,
                    continue_anyway,
                    clean_id,
                    &target.seller_ign,
                    &target.item_name,
                )
            }
            Err(ureq::Error::Status(code, resp)) => {
                let retry_s = update_trade_rate_headers_with_account(
                    RateBucketKind::Whisper,
                    Some(code),
                    resp.header("x-rate-limit-ip"),
                    resp.header("x-rate-limit-ip-state"),
                    resp.header("x-rate-limit-account"),
                    resp.header("x-rate-limit-account-state"),
                    resp.header("retry-after"),
                );
                let body = resp.into_string().unwrap_or_default();
                classify_whisper_http_result(
                    code,
                    &body,
                    retry_s,
                    continue_anyway,
                    clean_id,
                    &target.seller_ign,
                    &target.item_name,
                )
            }
            Err(ureq::Error::Transport(t)) => {
                Err(format_friendly_trade_error(None, None, &t.to_string()))
            }
        };

        let result = if matches!(result, Ok(HideoutTravelOutcome::SessionExpired(_))) {
            // Confirm against `/my-account` before ever declaring a connected session expired.
            match self
                .poe_session
                .as_ref()
                .map(crate::poe_auth::verify_poe_session_live)
            {
                Some(Ok(crate::poe_auth::AccountVerifyResult::SignedIn { .. })) => Err(
                    "Path of Exile rejected the Hideout travel request — make sure you are logged in to the game in this league and try again."
                        .to_string(),
                ),
                Some(Err(verify_err)) => Err(verify_err),
                _ => result,
            }
        } else {
            result
        };

        if matches!(result, Ok(HideoutTravelOutcome::InDemand { .. })) && !clean_id.is_empty() {
            self.pending_in_demand_hideout = Some((clean_id.to_string(), token, Instant::now()));
        } else {
            crate::poe_auth::zeroize_string(&mut token);
        }
        result
    }

    fn resolve_fresh_hideout_token(
        &mut self,
        target: &HideoutTravelTarget,
    ) -> std::result::Result<std::result::Result<String, HideoutTravelOutcome>, String> {
        let clean_id = target.listing_id.trim();
        let clean_qid = target.query_id.trim();
        if !clean_id.is_empty() && !clean_qid.is_empty() {
            let first = self.fetch_authenticated_hideout_token(clean_id, clean_qid)?;
            match first {
                Ok(tok) => Ok(Ok(tok)),
                Err(HideoutTravelOutcome::SessionExpired(msg)) => {
                    // Never wipe a saved session on a guess: confirm directly with /my-account!
                    let Some(ref sess) = self.poe_session else {
                        return Ok(Err(HideoutTravelOutcome::SessionExpired(msg)));
                    };
                    match crate::poe_auth::verify_poe_session_live(sess) {
                        Ok(crate::poe_auth::AccountVerifyResult::SignedOut) => {
                            Ok(Err(HideoutTravelOutcome::SessionExpired(msg)))
                        }
                        Err(verify_err) => Err(verify_err),
                        Ok(crate::poe_auth::AccountVerifyResult::SignedIn { .. }) => {
                            // Session IS valid! Re-lookup this single listing authenticated so GGG
                            // issues a session-bound query_id + hideout_token.
                            match self.authenticated_single_listing_hideout_lookup(target)? {
                                Ok(tok) => Ok(Ok(tok)),
                                Err(HideoutTravelOutcome::ItemGone(gone)) => {
                                    Ok(Err(HideoutTravelOutcome::ItemGone(gone)))
                                }
                                Err(_) => Err(
                                    "Path of Exile did not issue a Hideout pass for this listing — try Site or Whisper instead."
                                        .to_string(),
                                ),
                            }
                        }
                    }
                }
                Err(HideoutTravelOutcome::ItemGone(gone)) => {
                    // If an older query_id lapsed on GGG's server, try one authenticated lookup
                    // before declaring the item sold.
                    if !target.seller_account.trim().is_empty() {
                        if let Ok(second) = self.authenticated_single_listing_hideout_lookup(target)
                        {
                            match second {
                                Ok(tok) => return Ok(Ok(tok)),
                                Err(HideoutTravelOutcome::ItemGone(g2)) => {
                                    return Ok(Err(HideoutTravelOutcome::ItemGone(g2)));
                                }
                                Err(_) => {}
                            }
                        }
                    }
                    Ok(Err(HideoutTravelOutcome::ItemGone(gone)))
                }
                Err(other) => Ok(Err(other)),
            }
        } else if let Some(tok) = target
            .fallback_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Ok(Ok(tok.to_string()))
        } else {
            Err("No listing ID available for Hideout travel — click Search to refresh listings."
                .to_string())
        }
    }

    pub fn refresh_leagues(&mut self) -> Result<&[String]> {
        if !acquire_metadata_slot() {
            return Ok(&self.leagues);
        }
        let resp = match self
            .http
            .get("https://www.pathofexile.com/api/trade2/data/leagues")
            .call()
        {
            Ok(r) => r,
            Err(ureq::Error::Status(429, r)) => {
                update_trade_rate_headers(
                    RateBucketKind::Fetch,
                    Some(429),
                    r.header("x-rate-limit-ip"),
                    r.header("x-rate-limit-ip-state"),
                    r.header("retry-after"),
                );
                return Ok(&self.leagues);
            }
            Err(e) => return Err(anyhow!("failed fetching PoE2 leagues: {e}")),
        };
        let v: Value = resp.into_json()?;
        if let Some(arr) = v.get("result").and_then(|r| r.as_array()) {
            let parsed: Vec<String> = arr
                .iter()
                .filter_map(|e| e.get("id").and_then(|s| s.as_str()).map(|s| s.to_string()))
                .collect();
            if !parsed.is_empty() {
                self.leagues = parsed;
            }
        }
        Ok(&self.leagues)
    }

    /// Fetch or return cached live economy overview (`overviewData.json`)!
    pub fn ensure_economy(&mut self, league: &str, force: bool) -> Result<&EconomyDatabase> {
        if !force {
            if let Some(ref db) = self.economy {
                if db.is_fresh(league) {
                    return Ok(self.economy.as_ref().unwrap());
                }
            }
            if let Some(cached) = load_economy_cache().filter(|db| db.is_fresh(league)) {
                self.economy = Some(cached);
                return Ok(self.economy.as_ref().unwrap());
            }
        }
        let enc_league = url_encode(league);
        let url = format!("https://api.exiledexchange2.dev/proxy/{enc_league}/overviewData.json");
        let resp = match self.http.get(&url).call() {
            Ok(r) => r,
            Err(e) => {
                if let Some(ref db) = self.economy {
                    return Ok(db);
                }
                return Err(anyhow!("failed fetching economy overview for {league}: {e}"));
            }
        };
        let v: Value = resp.into_json()?;
        let div_ex = v
            .pointer("/core/rates/exalted")
            .and_then(|x| x.as_f64())
            .unwrap_or(300.0);
        let div_c = v
            .pointer("/core/rates/chaos")
            .and_then(|x| x.as_f64())
            .unwrap_or(25.0);

        let mut items = Vec::new();
        if let Some(overviews) = v.get("itemOverviews").and_then(|x| x.as_array()) {
            for ov in overviews {
                let category = ov
                    .get("type")
                    .and_then(|s| s.as_str())
                    .unwrap_or("Item")
                    .to_string();
                let Some(lines) = ov.get("lines").and_then(|x| x.as_array()) else {
                    continue;
                };
                for ln in lines {
                    let Some(name) = ln.get("name").and_then(|s| s.as_str()) else {
                        continue;
                    };
                    let primary_value_div = ln
                        .get("primaryValue")
                        .and_then(|x| x.as_f64())
                        .unwrap_or(0.0);
                    if primary_value_div <= 0.0 {
                        continue;
                    }
                    let variant = ln
                        .get("variant")
                        .and_then(|s| s.as_str())
                        .map(|s| s.to_string());
                    let volume_div = ln
                        .get("volumePrimaryValue")
                        .and_then(|x| x.as_f64())
                        .unwrap_or(0.0);
                    let max_volume_currency = ln
                        .get("maxVolumeCurrency")
                        .and_then(|s| s.as_str())
                        .unwrap_or("exalted")
                        .to_string();
                    let max_volume_rate = ln
                        .get("maxVolumeRate")
                        .and_then(|x| x.as_f64())
                        .unwrap_or(0.0);
                    let sparkline_change = ln
                        .pointer("/sparkline/totalChange")
                        .and_then(|x| x.as_f64())
                        .unwrap_or(0.0);
                    let sparkline: Vec<f64> = ln
                        .pointer("/sparkline/data")
                        .and_then(|a| a.as_array())
                        .map(|arr| arr.iter().filter_map(|x| x.as_f64()).collect())
                        .unwrap_or_default();
                    items.push(EconomyItem {
                        name: name.to_string(),
                        category: category.clone(),
                        variant,
                        primary_value_div,
                        volume_div,
                        max_volume_currency,
                        max_volume_rate,
                        sparkline_change,
                        sparkline,
                    });
                }
            }
        }

        let db = EconomyDatabase {
            league: league.to_string(),
            fetched_epoch_s: now_epoch_s(),
            divine_to_exalted: div_ex,
            divine_to_chaos: div_c,
            items,
        };
        let _ = save_economy_cache(&db);
        self.economy = Some(db);
        Ok(self.economy.as_ref().unwrap())
    }

    pub fn ensure_stat_index(&mut self) {
        if !self.stat_index.is_empty() {
            return;
        }
        if let Some(cached) = load_stat_index_cache().filter(|m| !m.is_empty()) {
            self.stat_index = cached;
            return;
        }
        if !acquire_metadata_slot() {
            return;
        }
        let resp = match self
            .http
            .get("https://www.pathofexile.com/api/trade2/data/stats")
            .call()
        {
            Ok(r) => r,
            Err(ureq::Error::Status(429, r)) => {
                update_trade_rate_headers(
                    RateBucketKind::Fetch,
                    Some(429),
                    r.header("x-rate-limit-ip"),
                    r.header("x-rate-limit-ip-state"),
                    r.header("retry-after"),
                );
                return;
            }
            Err(_) => return,
        };
        let Ok(v) = resp.into_json::<Value>() else {
            return;
        };
        let mut map = HashMap::new();
        if let Some(groups) = v.get("result").and_then(|r| r.as_array()) {
            for grp in groups {
                let gtype = grp.get("id").and_then(|s| s.as_str()).unwrap_or("");
                if !matches!(gtype, "explicit" | "pseudo" | "implicit") {
                    continue;
                }
                if let Some(entries) = grp.get("entries").and_then(|e| e.as_array()) {
                    for e in entries {
                        if let (Some(id), Some(text)) = (
                            e.get("id").and_then(|s| s.as_str()),
                            e.get("text").and_then(|s| s.as_str()),
                        ) {
                            let key = format!("{gtype}:{}", text.to_lowercase());
                            map.entry(key).or_insert_with(|| id.to_string());
                        }
                    }
                }
            }
        }
        if !map.is_empty() {
            let _ = save_stat_index_cache(&map);
            self.stat_index = map;
        }
    }

    /// Load or fetch official PoE2 Trade2 static PNG icons (673+ Currency, Runes, Soul Cores,
    /// Fragments, Essences, Waystones, Omens) directly from `web.poecdn.com` with zero search rate limit.
    pub fn ensure_static_icons(&mut self) {
        if !self.static_icons.is_empty() {
            return;
        }
        if let Some(cached) = load_static_icons_cache().filter(|c| !c.icons.is_empty()) {
            self.static_icons = cached.icons;
            return;
        }
        if !acquire_metadata_slot() {
            return;
        }
        let resp = match self
            .http
            .get("https://www.pathofexile.com/api/trade2/data/static")
            .call()
        {
            Ok(r) => r,
            Err(ureq::Error::Status(429, r)) => {
                update_trade_rate_headers(
                    RateBucketKind::Fetch,
                    Some(429),
                    r.header("x-rate-limit-ip"),
                    r.header("x-rate-limit-ip-state"),
                    r.header("retry-after"),
                );
                return;
            }
            Err(_) => return,
        };
        let Ok(v) = resp.into_json::<Value>() else {
            return;
        };
        let mut map = HashMap::new();
        if let Some(groups) = v.get("result").and_then(|r| r.as_array()) {
            for grp in groups {
                let Some(entries) = grp.get("entries").and_then(|e| e.as_array()) else {
                    continue;
                };
                for e in entries {
                    let Some(text) = e.get("text").and_then(|s| s.as_str()).map(str::trim) else {
                        continue;
                    };
                    let Some(img) = e.get("image").and_then(|s| s.as_str()).map(str::trim) else {
                        continue;
                    };
                    if text.is_empty() || img.is_empty() {
                        continue;
                    }
                    let full_url = normalize_cdn_icon_url(img);
                    if is_trusted_icon_url(&full_url) {
                        map.entry(text.to_ascii_lowercase()).or_insert(full_url);
                    }
                }
            }
        }
        if !map.is_empty() {
            let _ = save_static_icons_cache(&StaticIconCache {
                fetched_epoch_s: now_epoch_s(),
                icons: map.clone(),
            });
            self.static_icons = map;
        }
    }

    /// Load or fetch official PoE2 canonical item base & unique names (`trade2/data/items`).
    pub fn ensure_item_catalog(&mut self) {
        if self.item_catalog.is_fresh() {
            return;
        }
        if let Some(cached) = load_item_catalog_cache() {
            self.item_catalog = cached;
            return;
        }
        if !acquire_metadata_slot() {
            return;
        }
        let resp = match self
            .http
            .get("https://www.pathofexile.com/api/trade2/data/items")
            .call()
        {
            Ok(r) => r,
            Err(ureq::Error::Status(429, r)) => {
                update_trade_rate_headers(
                    RateBucketKind::Fetch,
                    Some(429),
                    r.header("x-rate-limit-ip"),
                    r.header("x-rate-limit-ip-state"),
                    r.header("retry-after"),
                );
                return;
            }
            Err(_) => return,
        };
        let Ok(v) = resp.into_json::<Value>() else {
            return;
        };
        let mut cat = ItemCatalog {
            fetched_epoch_s: now_epoch_s(),
            bases_lower: HashMap::new(),
            uniques_lower: HashMap::new(),
            bases_by_len_desc: Vec::new(),
        };
        if let Some(groups) = v.get("result").and_then(|r| r.as_array()) {
            for grp in groups {
                let Some(entries) = grp.get("entries").and_then(|e| e.as_array()) else {
                    continue;
                };
                for e in entries {
                    if let Some(ty) = e.get("type").and_then(|s| s.as_str()).map(str::trim) {
                        if !ty.is_empty() {
                            cat.bases_lower
                                .entry(ty.to_ascii_lowercase())
                                .or_insert_with(|| ty.to_string());
                        }
                    }
                    let is_unique = e
                        .pointer("/flags/unique")
                        .and_then(|b| b.as_bool())
                        .unwrap_or(false);
                    if is_unique {
                        if let Some(nm) = e.get("name").and_then(|s| s.as_str()).map(str::trim) {
                            if !nm.is_empty() {
                                cat.uniques_lower
                                    .entry(nm.to_ascii_lowercase())
                                    .or_insert_with(|| nm.to_string());
                            }
                        }
                    }
                }
            }
        }
        if !cat.bases_lower.is_empty() {
            cat.rebuild_index();
            let _ = save_item_catalog_cache(&cat);
            self.item_catalog = cat;
        }
    }

    /// Query official PoE2 Trade2 search + fetch API with 60s instant cache & rate-limit protection!
    pub fn search_trade(&mut self, state: &PriceCheckState) -> Result<TradeSearchResult> {
        let league = map_ssf_to_trade_league(&state.league);
        let query_body = build_trade2_query_json(state);
        self.execute_trade2_search(
            league,
            &state.core_currency,
            state.divine_to_exalted,
            state.divine_to_chaos,
            query_body,
            "No matching listings — try Smart / Base preset or uncheck a filter",
        )
    }

    /// Execute a browser-free Live Market buyer search directly against PoE2 Trade2!
    pub fn search_market(&mut self, q: &MarketSearchQuery) -> Result<TradeSearchResult> {
        let league = map_ssf_to_trade_league(&q.league);
        let query_body = build_market_search_json_with_catalog(
            q,
            &self.stat_index,
            Some(&self.item_catalog),
        );
        let mut res = self.execute_trade2_search(
            league,
            &q.core_currency,
            q.divine_to_exalted,
            q.divine_to_chaos,
            query_body,
            "No items found — loosen budget, level cap, or stat filters",
        )?;
        sort_market_listings_locally(&mut res.listings, &q.sort, &q.custom_stats);
        Ok(res)
    }

    /// Fetch the next batch of up to 10 live listings from an existing search result (pagination).
    pub fn fetch_more_listings(
        &mut self,
        prev: &TradeSearchResult,
        core_currency: &str,
        div_to_ex: f64,
        div_to_chaos: f64,
    ) -> Result<TradeSearchResult> {
        if !prev.has_more() {
            return Ok(prev.clone());
        }
        let start = prev.fetched_count;
        let end = (start + 10).min(prev.all_result_ids.len());
        let batch = &prev.all_result_ids[start..end];
        let more = self.fetch_listings_batch(&prev.query_id, batch, div_to_ex, div_to_chaos)?;
        let mut next = prev.clone();
        next.listings.extend(more);
        next.fetched_count = end;
        next.estimate =
            compute_price_estimate(&next.listings, core_currency, div_to_ex, div_to_chaos);
        Ok(next)
    }

    fn execute_trade2_search(
        &mut self,
        league: String,
        core_currency: &str,
        div_to_ex: f64,
        div_to_chaos: f64,
        query_body: Value,
        empty_note: &str,
    ) -> Result<TradeSearchResult> {
        let t0 = Instant::now();
        let enc_league = url_encode(&league);
        let cache_key = format!("{}::{}::{}", league, core_currency, query_body);

        // Instant <0.1ms cache hit for repeated checks within 120 seconds (cuts GGG API quota use!).
        if let Some((ts, cached_res)) = self.query_cache.get(&cache_key) {
            if ts.elapsed() < Duration::from_secs(120) {
                let mut res = cached_res.clone();
                res.cached = true;
                res.elapsed_ms = 0;
                return Ok(res);
            }
        }

        // Respect shared process-wide GGG search rate-limit bucket (auto-paces short gaps;
        // fails fast locally during active cooldowns so we NEVER extend an IP ban!).
        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Search, false) {
            return Err(anyhow!(format_friendly_trade_error(
                Some(429),
                Some(wait_s),
                ""
            )));
        }

        let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");
        let mut text_opt: Option<String> = None;
        for attempt in 0..2 {
            let mut req = self
                .http
                .post(&search_url)
                .set("Content-Type", "application/json");
            if attempt > 0 {
                req = req.set("Connection", "close");
            }
            match req.send_json(&query_body) {
                Ok(resp) => {
                    update_trade_rate_headers(
                        RateBucketKind::Search,
                        Some(200),
                        resp.header("x-rate-limit-ip"),
                        resp.header("x-rate-limit-ip-state"),
                        resp.header("retry-after"),
                    );
                    text_opt = Some(resp.into_string().unwrap_or_default());
                    break;
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let retry_s = update_trade_rate_headers(
                        RateBucketKind::Search,
                        Some(code),
                        resp.header("x-rate-limit-ip"),
                        resp.header("x-rate-limit-ip-state"),
                        resp.header("retry-after"),
                    );
                    // NEVER auto-retry into an HTTP 429 — retrying early can reset/extend GGG's IP penalty!
                    if matches!(code, 502..=504) && attempt == 0 {
                        std::thread::sleep(Duration::from_millis(700));
                        continue;
                    }
                    let body = resp.into_string().unwrap_or_default();
                    return Err(anyhow!(format_friendly_trade_error(
                        Some(code),
                        retry_s,
                        &body
                    )));
                }
                Err(ureq::Error::Transport(t)) => {
                    if attempt == 0 {
                        std::thread::sleep(Duration::from_millis(550));
                        continue;
                    }
                    return Err(anyhow!(format_friendly_trade_error(
                        None,
                        None,
                        &t.to_string()
                    )));
                }
            }
        }
        let text = text_opt.ok_or_else(|| {
            anyhow!(format_friendly_trade_error(None, None, "empty response"))
        })?;

        let root: Value = serde_json::from_str(&text)?;
        let query_id = root
            .get("id")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        let total = root.get("total").and_then(|n| n.as_u64()).unwrap_or(0);
        let all_ids: Vec<String> = root
            .get("result")
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .take(50)
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let trade_url = trade_site_url(
            &league,
            if query_id.is_empty() {
                None
            } else {
                Some(&query_id)
            },
        );
        if all_ids.is_empty() {
            let res = TradeSearchResult {
                league,
                total_matches: total,
                query_id,
                trade_url,
                listings: Vec::new(),
                all_result_ids: Vec::new(),
                fetched_count: 0,
                estimate: None,
                cached: false,
                elapsed_ms: t0.elapsed().as_millis() as u64,
                status_note: Some(empty_note.to_string()),
            };
            self.query_cache.insert(cache_key, (Instant::now(), res.clone()));
            return Ok(res);
        }

        let first_count = all_ids.len().min(10);
        let mut listings = self
            .fetch_listings_batch(&query_id, &all_ids[..first_count], div_to_ex, div_to_chaos)
            .unwrap_or_default();
        // When sorting by lowest price, re-order the fetched batch by live Divine-equivalent value
        // so stale server-side currency ratios never place 1 div ahead of lower Exalted listings.
        if query_body.pointer("/sort/price").and_then(|v| v.as_str()) == Some("asc") {
            listings.sort_by(|a, b| {
                a.price_div
                    .partial_cmp(&b.price_div)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }

        let estimate =
            compute_price_estimate(&listings, core_currency, div_to_ex, div_to_chaos);
        let res = TradeSearchResult {
            league,
            total_matches: total,
            query_id,
            trade_url,
            listings,
            all_result_ids: all_ids,
            fetched_count: first_count,
            estimate,
            cached: false,
            elapsed_ms: t0.elapsed().as_millis() as u64,
            status_note: None,
        };
        if self.query_cache.len() > 64 {
            self.query_cache.clear();
        }
        self.query_cache.insert(cache_key, (Instant::now(), res.clone()));
        Ok(res)
    }

    fn fetch_listings_batch(
        &mut self,
        query_id: &str,
        ids: &[String],
        div_to_ex: f64,
        div_to_chaos: f64,
    ) -> Result<Vec<TradeListing>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Fetch, false) {
            return Err(anyhow!(format_friendly_trade_error(
                Some(429),
                Some(wait_s),
                ""
            )));
        }

        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{}?query={}&realm=poe2",
            ids.join(","),
            url_encode(query_id)
        );
        let mut fv_opt: Option<Value> = None;
        for attempt in 0..2 {
            let mut req = self.http.get(&fetch_url);
            if attempt > 0 {
                req = req.set("Connection", "close");
            }
            match req.call() {
                Ok(fresp) => {
                    update_trade_rate_headers(
                        RateBucketKind::Fetch,
                        Some(200),
                        fresp.header("x-rate-limit-ip"),
                        fresp.header("x-rate-limit-ip-state"),
                        fresp.header("retry-after"),
                    );
                    fv_opt = Some(fresp.into_json::<Value>()?);
                    break;
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let retry_s = update_trade_rate_headers(
                        RateBucketKind::Fetch,
                        Some(code),
                        resp.header("x-rate-limit-ip"),
                        resp.header("x-rate-limit-ip-state"),
                        resp.header("retry-after"),
                    );
                    if matches!(code, 502..=504) && attempt == 0 {
                        std::thread::sleep(Duration::from_millis(600));
                        continue;
                    }
                    return Err(anyhow!(format_friendly_trade_error(
                        Some(code),
                        retry_s,
                        ""
                    )));
                }
                Err(ureq::Error::Transport(t)) => {
                    if attempt == 0 {
                        std::thread::sleep(Duration::from_millis(500));
                        continue;
                    }
                    return Err(anyhow!(format_friendly_trade_error(
                        None,
                        None,
                        &t.to_string()
                    )));
                }
            }
        }
        let fv = fv_opt.ok_or_else(|| {
            anyhow!(format_friendly_trade_error(None, None, "empty fetch"))
        })?;
        let mut out = Vec::new();
        if let Some(arr) = fv.get("result").and_then(|r| r.as_array()) {
            for entry in arr {
                if let Some(l) = parse_trade2_fetch_entry(entry, div_to_ex, div_to_chaos) {
                    out.push(l);
                }
            }
        }
        Ok(out)
    }
}

/// Clean Path of Exile 2 bracket markup (`[CriticalDamageBonus|Critical Damage Bonus]` -> `Critical Damage Bonus`,
/// `[Attack]` -> `Attack`) so modifiers read identically to the in-game tooltip.
pub fn clean_poe2_mod_markup(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ']') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let display = inner.rsplit('|').next().unwrap_or(&inner);
                out.push_str(display);
                i += rel_end + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn normalize_fetch_stat_hash(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.strip_prefix("stat.").unwrap_or(trimmed).to_string())
}

/// Parse `item.extended.hashes.<domain>` (`[["explicit.stat_...", [0]], ...]`) into a map from
/// mod line index to all matching normalized Trade2 stat IDs.
fn extract_domain_hashes(item: &Value, domain: &str) -> HashMap<usize, Vec<String>> {
    let mut out: HashMap<usize, Vec<String>> = HashMap::new();
    let Some(entries) = item
        .pointer(&format!("/extended/hashes/{domain}"))
        .and_then(|v| v.as_array())
    else {
        return out;
    };
    for pair in entries {
        let Some(pair_arr) = pair.as_array() else {
            continue;
        };
        let Some(raw_id) = pair_arr.first().and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(stat_id) = normalize_fetch_stat_hash(raw_id) else {
            continue;
        };
        let Some(indices) = pair_arr.get(1).and_then(|v| v.as_array()) else {
            continue;
        };
        for idx_val in indices {
            if let Some(idx) = idx_val.as_u64().map(|n| n as usize) {
                let slot = out.entry(idx).or_default();
                if !slot.iter().any(|s| s == &stat_id) {
                    slot.push(stat_id.clone());
                }
            }
        }
    }
    out
}

/// Extract the deterministic numeric roll from a cleaned PoE2 mod line:
/// - Single signed integer/decimal (`"+42 to Strength"` -> `42.0`, `"-10% to Fire Res"` -> `-10.0`, `"Regenerate 12.5 Life"` -> `12.5`)
/// - Damage/value range (`"Adds 14 to 28 Fire Damage"` -> `21.0`)
fn extract_mod_numeric_value(cleaned_text: &str) -> Option<f64> {
    let chars: Vec<char> = cleaned_text.chars().collect();
    let mut nums: Vec<f64> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let is_neg = chars[i] == '-'
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
            && (i == 0 || !chars[i - 1].is_ascii_alphanumeric());
        if is_neg || chars[i].is_ascii_digit() {
            let start = i;
            if is_neg {
                i += 1;
            }
            let mut seen_dot = false;
            while i < chars.len() {
                if chars[i].is_ascii_digit() {
                    i += 1;
                } else if chars[i] == '.' && !seen_dot && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            let slice: String = chars[start..i].iter().collect();
            if let Ok(v) = slice.parse::<f64>() {
                if v.is_finite() {
                    nums.push(v);
                }
            }
            continue;
        }
        i += 1;
    }
    match nums.len() {
        0 => None,
        1 => Some(nums[0]),
        _ => Some((nums[0] + nums[1]) / 2.0),
    }
}

fn parse_mod_array_with_hashes(
    arr: Option<&Vec<Value>>,
    idx_hashes: &HashMap<usize, Vec<String>>,
    stat_values: &mut HashMap<String, f64>,
) -> (Vec<ListingMod>, Vec<ListingMod>) {
    let mut normal = Vec::new();
    let mut fractured = Vec::new();
    let Some(items) = arr else {
        return (normal, fractured);
    };
    for (idx, m) in items.iter().enumerate() {
        let mut all_ids: Vec<String> = Vec::new();
        let (cleaned, tier, is_frac) = if let Some(s) = m.as_str() {
            let cleaned = clean_poe2_mod_markup(s).trim().to_string();
            if cleaned.is_empty() {
                continue;
            }
            (cleaned, None, false)
        } else if let Some(obj) = m.as_object() {
            let Some(desc) = obj.get("description").and_then(|v| v.as_str()) else {
                continue;
            };
            let cleaned = clean_poe2_mod_markup(desc).trim().to_string();
            if cleaned.is_empty() {
                continue;
            }
            if let Some(hash_str) = obj.get("hash").and_then(|v| v.as_str()) {
                if let Some(norm) = normalize_fetch_stat_hash(hash_str) {
                    all_ids.push(norm);
                }
            }
            let tier = obj
                .get("mods")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|first| first.get("tier"))
                .and_then(|t| t.as_str())
                .map(|s| s.to_string());
            let is_frac = obj
                .get("domain")
                .and_then(|d| d.as_str())
                .map(|d| d.eq_ignore_ascii_case("fractured"))
                .unwrap_or(false)
                || m.pointer("/flags/fractured")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false);
            (cleaned, tier, is_frac)
        } else {
            continue;
        };

        if let Some(ext_ids) = idx_hashes.get(&idx) {
            for id in ext_ids {
                if !all_ids.iter().any(|existing| existing == id) {
                    all_ids.push(id.clone());
                }
            }
        }
        if !all_ids.is_empty() {
            if let Some(val) = extract_mod_numeric_value(&cleaned) {
                for id in &all_ids {
                    *stat_values.entry(id.clone()).or_insert(0.0) += val;
                }
            }
        }

        let lm = ListingMod {
            text: cleaned,
            tier,
            stat_id: all_ids.into_iter().next(),
        };
        if is_frac {
            fractured.push(lm);
        } else {
            normal.push(lm);
        }
    }
    (normal, fractured)
}

/// Populate verified PoE2 `pseudo.*` total stats from exact domain-level `stat_<n>` values
/// (summing across `explicit`, `implicit`, `fractured`, `rune`, `enchant`, and `desecrated`).
fn compute_pseudo_stat_totals(stat_values: &mut HashMap<String, f64>) {
    if stat_values.is_empty() {
        return;
    }
    let sum_suffix = |suffix: &str| -> f64 {
        stat_values
            .iter()
            .filter(|(k, _)| stat_numeric_suffix(k) == Some(suffix))
            .map(|(_, &v)| v)
            .sum()
    };

    let str_only = sum_suffix("stat_4080418644");
    let dex_only = sum_suffix("stat_3261801346");
    let int_only = sum_suffix("stat_328541901");
    let str_dex = sum_suffix("stat_538848803");
    let str_int = sum_suffix("stat_1535626285");
    let dex_int = sum_suffix("stat_2300185227");
    let all_attr = sum_suffix("stat_1379411836");

    let total_str = str_only + str_dex + str_int + all_attr;
    let total_dex = dex_only + str_dex + dex_int + all_attr;
    let total_int = int_only + str_int + dex_int + all_attr;
    let total_attrs = total_str + total_dex + total_int;

    let fire_only = sum_suffix("stat_3372524247");
    let cold_only = sum_suffix("stat_4220027924");
    let light_only = sum_suffix("stat_1671376347");
    let chaos_only = sum_suffix("stat_2923486259");
    let fire_cold = sum_suffix("stat_2915988346");
    let fire_light = sum_suffix("stat_3441501978");
    let cold_light = sum_suffix("stat_4277795662");
    let all_ele = sum_suffix("stat_2901986750");

    let total_fire = fire_only + fire_cold + fire_light + all_ele;
    let total_cold = cold_only + fire_cold + cold_light + all_ele;
    let total_light = light_only + fire_light + cold_light + all_ele;
    let total_ele = total_fire + total_cold + total_light;
    let total_res = total_ele + chaos_only;

    let flat_life = sum_suffix("stat_3299347043");
    let total_life = flat_life + 2.0 * total_str;
    let flat_mana = sum_suffix("stat_1050105434");
    let total_mana = flat_mana + 2.0 * total_int;

    let total_es = sum_suffix("stat_3489782002") + sum_suffix("stat_4052037485");
    let inc_es = sum_suffix("stat_2482852589");
    let inc_ms = sum_suffix("stat_2250533757");

    let mut set_nz = |key: &str, val: f64| {
        if val.abs() > 1e-9 {
            stat_values.insert(key.to_string(), val);
        }
    };
    set_nz("pseudo.pseudo_total_strength", total_str);
    set_nz("pseudo.pseudo_total_dexterity", total_dex);
    set_nz("pseudo.pseudo_total_intelligence", total_int);
    set_nz("pseudo.pseudo_total_all_attributes", all_attr);
    set_nz("pseudo.pseudo_total_attributes", total_attrs);

    set_nz("pseudo.pseudo_total_fire_resistance", total_fire);
    set_nz("pseudo.pseudo_total_cold_resistance", total_cold);
    set_nz("pseudo.pseudo_total_lightning_resistance", total_light);
    set_nz("pseudo.pseudo_total_chaos_resistance", chaos_only);
    set_nz("pseudo.pseudo_total_all_elemental_resistances", all_ele);
    set_nz("pseudo.pseudo_total_elemental_resistance", total_ele);
    set_nz("pseudo.pseudo_total_resistance", total_res);

    set_nz("pseudo.pseudo_total_life", total_life);
    set_nz("pseudo.pseudo_total_mana", total_mana);
    set_nz("pseudo.pseudo_total_energy_shield", total_es);
    set_nz("pseudo.pseudo_increased_energy_shield", inc_es);
    set_nz("pseudo.pseudo_increased_movement_speed", inc_ms);
}

pub fn parse_trade2_fetch_entry(
    entry: &Value,
    div_to_ex: f64,
    div_to_chaos: f64,
) -> Option<TradeListing> {
    let amount = entry
        .pointer("/listing/price/amount")
        .and_then(|n| n.as_f64())
        .unwrap_or(0.0);
    if amount <= 0.0 {
        return None;
    }
    let id = entry
        .get("id")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let currency = entry
        .pointer("/listing/price/currency")
        .and_then(|s| s.as_str())
        .unwrap_or("?")
        .to_string();
    let whisper = entry
        .pointer("/listing/whisper")
        .and_then(|s| s.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let whisper_target = whisper
        .as_deref()
        .and_then(|w| w.strip_prefix('@'))
        .and_then(|r| r.split_whitespace().next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.contains('#'));
    let raw_account = entry
        .pointer("/listing/account/name")
        .and_then(|s| s.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let seller_ign = entry
        .pointer("/listing/account/lastCharacterName")
        .and_then(|s| s.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or(whisper_target)
        .or_else(|| {
            raw_account.map(|a| a.split('#').next().unwrap_or(a).trim().to_string())
        })
        .unwrap_or_else(|| "Unknown".to_string());
    let seller_account = raw_account
        .map(|s| s.to_string())
        .unwrap_or_else(|| seller_ign.clone());
    let indexed_iso = entry.pointer("/listing/indexed").and_then(|s| s.as_str());
    let indexed_ago = indexed_iso
        .map(format_relative_iso_time)
        .unwrap_or_else(|| "now".to_string());
    let indexed_epoch_s = indexed_iso
        .and_then(|iso| chrono::DateTime::parse_from_rfc3339(iso).ok())
        .map(|dt| dt.timestamp());
    let online_val = entry.pointer("/listing/account/online");
    let online = online_val.is_some_and(|v| v.is_object() || v.as_bool() == Some(true));
    let afk = online_val
        .and_then(|v| v.get("status"))
        .and_then(|s| s.as_str())
        .map(|s| s.eq_ignore_ascii_case("afk"))
        .unwrap_or(false);
    let gold_fee = entry.pointer("/listing/fee").and_then(|n| n.as_u64());
    let hideout_token = entry
        .pointer("/listing/hideout_token")
        .and_then(|s| s.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let instant_buyout = gold_fee.is_some() || hideout_token.is_some();

    let item = entry.get("item")?;
    let item_name = clean_poe2_mod_markup(
        item.get("name").and_then(|s| s.as_str()).unwrap_or(""),
    )
    .trim()
    .to_string();
    let base_type = clean_poe2_mod_markup(
        item.get("baseType")
            .or_else(|| item.get("typeLine"))
            .and_then(|s| s.as_str())
            .unwrap_or(""),
    )
    .trim()
    .to_string();
    let rarity = item
        .get("rarity")
        .and_then(|s| s.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            match item.get("frameType").and_then(|n| n.as_u64()).unwrap_or(0) {
                1 => "Magic".to_string(),
                2 => "Rare".to_string(),
                3 => "Unique".to_string(),
                4 => "Gem".to_string(),
                5 => "Currency".to_string(),
                _ => "Normal".to_string(),
            }
        });
    let item_level = item.get("ilvl").and_then(|n| n.as_u64()).unwrap_or(0) as u32;
    let icon_url = item
        .get("icon")
        .and_then(|v| v.as_str())
        .map(normalize_cdn_icon_url)
        .filter(|s| is_trusted_icon_url(s));
    let corrupted = item
        .get("corrupted")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let fractured_flag = item
        .get("fractured")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let identified = item
        .get("identified")
        .and_then(|b| b.as_bool())
        .unwrap_or(true);
    let sockets = item
        .get("sockets")
        .and_then(|a| a.as_array())
        .map(|a| a.len() as u32)
        .filter(|&n| n > 0);

    let mut req_level: Option<u32> = None;
    if let Some(reqs) = item.get("requirements").and_then(|a| a.as_array()) {
        for r in reqs {
            let rname = clean_poe2_mod_markup(r.get("name").and_then(|s| s.as_str()).unwrap_or(""));
            if rname.eq_ignore_ascii_case("level") {
                req_level = r
                    .pointer("/values/0/0")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<u32>().ok());
            }
        }
    }

    let mut properties = Vec::new();
    let mut quality: Option<u32> = None;
    if let Some(props) = item.get("properties").and_then(|a| a.as_array()) {
        for p in props {
            let label = clean_poe2_mod_markup(p.get("name").and_then(|s| s.as_str()).unwrap_or(""))
                .trim()
                .to_string();
            if label.is_empty() {
                continue;
            }
            let vals = p.get("values").and_then(|a| a.as_array());
            let (val_str, kind) = if let Some(vs) = vals {
                if vs.is_empty() {
                    (String::new(), 0u8)
                } else {
                    let joined: Vec<String> = vs
                        .iter()
                        .filter_map(|pair| pair.get(0).and_then(|s| s.as_str()).map(|s| s.to_string()))
                        .collect();
                    let k = vs
                        .first()
                        .and_then(|pair| pair.get(1))
                        .and_then(|n| n.as_u64())
                        .unwrap_or(0) as u8;
                    (joined.join(", "), k)
                }
            } else {
                (String::new(), 0u8)
            };
            if label.eq_ignore_ascii_case("quality") {
                let digits: String = val_str.chars().filter(|c| c.is_ascii_digit()).collect();
                quality = digits.parse::<u32>().ok();
            }
            properties.push(ListingProperty {
                label,
                value: val_str,
                value_kind: kind,
            });
        }
    }

    let dps = item.pointer("/extended/dps").and_then(|n| n.as_f64());
    let pdps = item.pointer("/extended/pdps").and_then(|n| n.as_f64());
    let edps = item.pointer("/extended/edps").and_then(|n| n.as_f64());
    let armour = item
        .pointer("/extended/ar")
        .and_then(|n| n.as_u64())
        .map(|v| v as u32);
    let evasion = item
        .pointer("/extended/ev")
        .and_then(|n| n.as_u64())
        .map(|v| v as u32);
    let energy_shield = item
        .pointer("/extended/es")
        .and_then(|n| n.as_u64())
        .map(|v| v as u32);

    let mut stat_values: HashMap<String, f64> = HashMap::new();
    let enchant_hashes = extract_domain_hashes(item, "enchant");
    let rune_hashes = extract_domain_hashes(item, "rune");
    let implicit_hashes = extract_domain_hashes(item, "implicit");
    let fractured_hashes = extract_domain_hashes(item, "fractured");
    let explicit_hashes = extract_domain_hashes(item, "explicit");
    let desecrated_hashes = extract_domain_hashes(item, "desecrated");

    let (enchant_mods, _) = parse_mod_array_with_hashes(
        item.get("enchantMods").and_then(|a| a.as_array()),
        &enchant_hashes,
        &mut stat_values,
    );
    let (rune_mods, _) = parse_mod_array_with_hashes(
        item.get("runeMods").and_then(|a| a.as_array()),
        &rune_hashes,
        &mut stat_values,
    );
    let (implicit_mods, _) = parse_mod_array_with_hashes(
        item.get("implicitMods").and_then(|a| a.as_array()),
        &implicit_hashes,
        &mut stat_values,
    );
    let (mut fractured_mods, _) = parse_mod_array_with_hashes(
        item.get("fracturedMods").and_then(|a| a.as_array()),
        &fractured_hashes,
        &mut stat_values,
    );
    let (explicit_mods, extra_frac) = parse_mod_array_with_hashes(
        item.get("explicitMods").and_then(|a| a.as_array()),
        &explicit_hashes,
        &mut stat_values,
    );
    fractured_mods.extend(extra_frac);
    let _ = parse_mod_array_with_hashes(
        item.get("desecratedMods").and_then(|a| a.as_array()),
        &desecrated_hashes,
        &mut stat_values,
    );
    compute_pseudo_stat_totals(&mut stat_values);

    let short_cur = shorten_currency(&currency);
    let price_div = listing_to_divines(amount, &short_cur, div_to_ex, div_to_chaos);
    Some(TradeListing {
        id,
        price_amount: amount,
        price_currency: short_cur,
        price_div,
        seller_ign,
        seller_account,
        indexed_ago,
        indexed_epoch_s,
        online,
        afk,
        instant_buyout,
        gold_fee,
        item_name,
        base_type,
        rarity,
        item_level,
        req_level,
        quality,
        sockets,
        corrupted,
        fractured: fractured_flag || !fractured_mods.is_empty(),
        identified,
        dps,
        pdps,
        edps,
        armour,
        evasion,
        energy_shield,
        properties,
        enchant_mods,
        rune_mods,
        implicit_mods,
        fractured_mods,
        explicit_mods,
        whisper,
        hideout_token,
        icon_url,
        stat_values,
    })
}

/// Normalize relative PoE CDN icon paths (`/gen/image/...`) to full `https://web.poecdn.com/...` URLs.
fn normalize_cdn_icon_url(raw: &str) -> String {
    let s = raw.trim();
    if s.starts_with('/') {
        format!("https://web.poecdn.com{s}")
    } else {
        s.to_string()
    }
}

/// Strip quality/prefix adjectives (`Superior`, `Exceptional`, `Synthesised`, case-insensitively).
fn clean_base_name(raw: &str) -> &str {
    let mut s = raw.trim();
    loop {
        let low = s.to_ascii_lowercase();
        let mut stripped = false;
        for pref in ["superior ", "exceptional ", "synthesised "] {
            if low.starts_with(pref) {
                s = s[pref.len()..].trim();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    s
}

fn strip_magic_of_suffix(raw: &str) -> &str {
    let low = raw.to_ascii_lowercase();
    if let Some(idx) = low.find(" of ") {
        raw[..idx].trim()
    } else {
        raw.trim()
    }
}

/// Smart PoE2 Title Case fallback for all-caps OCR base names when the item catalog isn't cached yet
/// (e.g. `RUSTED GREATHELM` -> `Rusted Greathelm`, `TOME OF THE DAMNED` -> `Tome of the Damned`).
fn to_poe2_title_case(raw: &str) -> String {
    let small = ["of", "the", "and", "in", "to", "from", "with", "for", "on", "at"];
    raw.split_whitespace()
        .enumerate()
        .map(|(i, word)| {
            let low = word.to_ascii_lowercase();
            if i > 0 && small.contains(&low.as_str()) {
                low
            } else {
                let mut chars = low.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn fnv1a_64_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Stable cache key for a non-unique item's base type (e.g. `Chain Mail` -> `b_chain_mail`).
pub fn base_icon_cache_key(base_type: &str) -> String {
    sanitize_icon_key(&format!("b_{}", clean_base_name(base_type)))
}

/// Stable filename-safe cache key for an item's official PoE2 icon PNG.
pub fn icon_cache_key(item: &ParsedPoe2Item) -> String {
    let raw = if item.rarity.eq_ignore_ascii_case("unique") {
        let primary = item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&item.name)
            .trim();
        format!("u_{primary}")
    } else {
        let base = item
            .base_type
            .as_deref()
            .unwrap_or_else(|| item.name.split(" — ").last().unwrap_or(&item.name));
        format!("b_{}", clean_base_name(base))
    };
    sanitize_icon_key(&raw)
}

/// Exact disk/memory cache key for a live Trade2 listing's official PoE2 CDN icon.
/// Hashes the exact `icon_url` whenever present so alternate arts, uniques, or different bases
/// NEVER collide with each other!
pub fn listing_icon_cache_key(listing: &TradeListing) -> String {
    if let Some(ref url) = listing.icon_url {
        return format!("url_{}", fnv1a_64_hex(url));
    }
    let raw = if listing.rarity.eq_ignore_ascii_case("unique") && !listing.item_name.is_empty() {
        format!("u_{}", listing.item_name)
    } else if !listing.base_type.is_empty() {
        format!("b_{}", clean_base_name(&listing.base_type))
    } else {
        format!("b_{}", clean_base_name(&listing.item_name))
    };
    sanitize_icon_key(&raw)
}

fn sanitize_icon_key(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

/// Candidate base-type strings for matching Magic / OCR / quality-prefixed items cleanly.
fn magic_base_candidates(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_unique = |s: &str| {
        let t = s.trim();
        if !t.is_empty() && !out.iter().any(|c: &String| c.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    };
    for seg in raw.split(" — ") {
        let cleaned = clean_base_name(seg);
        if cleaned.is_empty() {
            continue;
        }
        push_unique(cleaned);
        let no_suffix = strip_magic_of_suffix(cleaned);
        push_unique(no_suffix);
        // Strip up to 2 leading Magic/OCR prefix words (e.g. "Robust Chain Mail" -> "Chain Mail")
        let mut cur = no_suffix;
        for _ in 0..2 {
            if let Some((_, rest)) = cur.split_once(' ') {
                let rest = rest.trim();
                if rest.contains(' ') || !rest.is_empty() {
                    push_unique(rest);
                }
                cur = rest;
            } else {
                break;
            }
        }
    }
    out
}

/// Pick the EXACT matching official PoE2 CDN icon URL from live Trade2 search listings.
/// NEVER falls back to an unrelated base item's art (prevents mismatched icons!).
pub fn pick_best_icon_url(item: &ParsedPoe2Item, res: &TradeSearchResult) -> Option<String> {
    let is_unique = item.rarity.eq_ignore_ascii_case("unique");
    if is_unique {
        if !item.identified {
            let want_base = clean_base_name(
                item.base_type
                    .as_deref()
                    .unwrap_or_else(|| item.name.split(" — ").last().unwrap_or(&item.name)),
            );
            return res.listings.iter().find_map(|l| {
                if l.rarity.eq_ignore_ascii_case("unique")
                    && clean_base_name(&l.base_type).eq_ignore_ascii_case(want_base)
                {
                    l.icon_url.clone()
                } else {
                    None
                }
            });
        }
        let primary = item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&item.name)
            .trim();
        return res.listings.iter().find_map(|l| {
            if l.rarity.eq_ignore_ascii_case("unique")
                && l.item_name.eq_ignore_ascii_case(primary)
            {
                l.icon_url.clone()
            } else {
                None
            }
        });
    }
    let raw_base = item
        .base_type
        .as_deref()
        .unwrap_or_else(|| item.name.split(" — ").last().unwrap_or(&item.name));
    let mut candidates = magic_base_candidates(raw_base);
    if !item.name.eq_ignore_ascii_case(raw_base) {
        for c in magic_base_candidates(&item.name) {
            if !candidates.iter().any(|x| x.eq_ignore_ascii_case(&c)) {
                candidates.push(c);
            }
        }
    }
    if candidates.is_empty() {
        return None;
    }
    res.listings.iter().find_map(|l| {
        if l.rarity.eq_ignore_ascii_case("unique") {
            return None;
        }
        let lb = clean_base_name(&l.base_type);
        if candidates.iter().any(|c| lb.eq_ignore_ascii_case(c)) {
            l.icon_url.clone()
        } else {
            None
        }
    })
}

impl TradeClient {
    fn query_icon_by_exact_spec(
        &mut self,
        league: &str,
        unique_name: Option<&str>,
        base_type: &str,
        want_unique: bool,
    ) -> Option<String> {
        let mut query = serde_json::Map::new();
        query.insert("status".to_string(), json!({ "option": "any" }));
        if let Some(nm) = unique_name {
            query.insert("name".to_string(), json!(nm));
            if !base_type.is_empty() {
                query.insert("type".to_string(), json!(base_type));
            }
        } else {
            query.insert("type".to_string(), json!(base_type));
            query.insert(
                "filters".to_string(),
                json!({
                    "type_filters": {
                        "filters": {
                            "rarity": { "option": if want_unique { "unique" } else { "nonunique" } }
                        }
                    }
                }),
            );
        }

        let payload = json!({
            "query": Value::Object(query),
            "sort": { "price": "asc" }
        });

        let trade_league = map_ssf_to_trade_league(league);
        let enc_league = url_encode(&trade_league);
        let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");
        if acquire_trade_slot(RateBucketKind::Search, true).is_err() {
            return None;
        }
        let sresp = match self
            .http
            .post(&search_url)
            .set("Content-Type", "application/json")
            .send_json(payload)
        {
            Ok(r) => {
                update_trade_rate_headers(
                    RateBucketKind::Search,
                    Some(200),
                    r.header("x-rate-limit-ip"),
                    r.header("x-rate-limit-ip-state"),
                    r.header("retry-after"),
                );
                r
            }
            Err(ureq::Error::Status(code, r)) => {
                update_trade_rate_headers(
                    RateBucketKind::Search,
                    Some(code),
                    r.header("x-rate-limit-ip"),
                    r.header("x-rate-limit-ip-state"),
                    r.header("retry-after"),
                );
                return None;
            }
            Err(_) => return None,
        };
        let search_val: Value = sresp.into_json().ok()?;

        let qid = search_val.get("id")?.as_str()?;
        let ids: Vec<String> = search_val
            .get("result")
            .and_then(|v| v.as_array())?
            .iter()
            .take(2)
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect();
        if ids.is_empty() {
            return None;
        }

        if acquire_trade_slot(RateBucketKind::Fetch, true).is_err() {
            return None;
        }
        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{}?query={qid}&realm=poe2",
            ids.join(",")
        );
        let fresp = match self.http.get(&fetch_url).call() {
            Ok(r) => {
                update_trade_rate_headers(
                    RateBucketKind::Fetch,
                    Some(200),
                    r.header("x-rate-limit-ip"),
                    r.header("x-rate-limit-ip-state"),
                    r.header("retry-after"),
                );
                r
            }
            Err(ureq::Error::Status(code, r)) => {
                update_trade_rate_headers(
                    RateBucketKind::Fetch,
                    Some(code),
                    r.header("x-rate-limit-ip"),
                    r.header("x-rate-limit-ip-state"),
                    r.header("retry-after"),
                );
                return None;
            }
            Err(_) => return None,
        };
        let fetch_val: Value = fresp.into_json().ok()?;
        let entries = fetch_val.get("result").and_then(|v| v.as_array())?;
        for entry in entries {
            let it = entry.get("item")?;
            let url = it
                .get("icon")
                .and_then(|v| v.as_str())
                .map(normalize_cdn_icon_url)
                .filter(|s| is_trusted_icon_url(s))?;
            let bt = it
                .get("baseType")
                .or_else(|| it.get("typeLine"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let nm = it.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(want_nm) = unique_name {
                if nm.eq_ignore_ascii_case(want_nm) {
                    return Some(url);
                }
            } else if clean_base_name(bt).eq_ignore_ascii_case(base_type) {
                return Some(url);
            }
        }
        None
    }

    /// Instant lookup in official `trade2/data/static` (`web.poecdn.com` PNG icons, 0 API calls).
    pub fn lookup_static_icon_url(&self, item: &ParsedPoe2Item) -> Option<String> {
        let primary = item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&item.name)
            .trim();
        if let Some(u) = self.static_icons.get(&primary.to_ascii_lowercase()) {
            return Some(u.clone());
        }
        if let Some(ref bt) = item.base_type {
            if let Some(u) = self.static_icons.get(&clean_base_name(bt).to_ascii_lowercase()) {
                return Some(u.clone());
            }
            if let Some(canon) = self.item_catalog.resolve_base(bt) {
                if let Some(u) = self.static_icons.get(&canon.to_ascii_lowercase()) {
                    return Some(u.clone());
                }
            }
        }
        None
    }

    /// Multi-tier guaranteed item icon resolver:
    /// 0) Official static icon catalog (`web.poecdn.com`, zero search rate limit)
    /// 1) Canonical Title-Case Trade2 lookup (fixes all-caps OCR, Magic affixes, noisy prefixes)
    /// 2) Direct `poe2wiki.net` static PNG fallback (works even if 0 listings exist or Trade2 429s)
    pub fn fetch_exact_item_icon_bytes(
        &mut self,
        league: &str,
        cache_key: &str,
        item: &ParsedPoe2Item,
    ) -> Option<Vec<u8>> {
        if let Some(cached) = load_cached_item_icon(cache_key) {
            return Some(cached);
        }
        self.ensure_static_icons();
        self.ensure_item_catalog();

        // Tier 0: Official static icon map (Currency, Runes, Soul Cores, Fragments, Waystones, etc.)
        if let Some(url) = self.lookup_static_icon_url(item) {
            if let Some(bytes) = fetch_and_cache_item_icon(cache_key, &url) {
                return Some(bytes);
            }
        }

        let is_unique = item.rarity.eq_ignore_ascii_case("unique");
        let raw_primary = item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&item.name)
            .trim();
        let raw_base = item
            .base_type
            .as_deref()
            .unwrap_or_else(|| item.name.split(" — ").last().unwrap_or(&item.name));

        let canon_unique = if is_unique && item.identified {
            self.item_catalog
                .resolve_unique(raw_primary)
                .or_else(|| self.item_catalog.resolve_unique(&item.name))
                .or_else(|| {
                    if !raw_primary.is_empty() {
                        Some(to_poe2_title_case(raw_primary))
                    } else {
                        None
                    }
                })
        } else {
            None
        };

        let canon_base = self
            .item_catalog
            .resolve_base(raw_base)
            .or_else(|| self.item_catalog.resolve_base(&item.name));

        // Reuse an already-cached canonical base/unique PNG if OCR/Magic produced a noisy cache key!
        let canon_alias = if is_unique {
            canon_unique.as_deref().map(|u| sanitize_icon_key(&format!("u_{u}")))
        } else {
            canon_base.as_deref().map(|b| sanitize_icon_key(&format!("b_{b}")))
        };
        if let Some(ref alias) = canon_alias {
            if let Some(bytes) = load_cached_item_icon(alias) {
                write_icon_cache_atomic(cache_key, &bytes);
                return Some(bytes);
            }
        }

        // Tier 1: Direct `poe2wiki.net` static PNG FIRST (ZERO Trade2 search rate-limit usage,
        // prevents Price Check artwork from ever triggering GGG HTTP 429 bans!)
        let fallback_primary = if is_unique {
            canon_unique.as_deref()
        } else {
            None
        };
        let fallback_base_owned = canon_base.clone().or_else(|| {
            let cleaned = clean_base_name(raw_base);
            if cleaned.is_empty() {
                None
            } else {
                Some(to_poe2_title_case(strip_magic_of_suffix(cleaned)))
            }
        });
        for wiki_url in crate::wiki_db::poe2wiki_fallback_icon_urls(
            fallback_primary,
            fallback_base_owned.as_deref(),
        ) {
            if let Some(bytes) = fetch_and_cache_item_icon(cache_key, &wiki_url) {
                return Some(bytes);
            }
        }

        // Tier 2: Canonical Title-Case Trade2 fallback (only if wiki didn't have the PNG)
        let trade_url = if is_unique {
            if let Some(ref u_nm) = canon_unique {
                self.query_icon_by_exact_spec(
                    league,
                    Some(u_nm),
                    canon_base.as_deref().unwrap_or(""),
                    true,
                )
            } else if let Some(ref b_nm) = canon_base {
                self.query_icon_by_exact_spec(league, None, b_nm, true)
            } else {
                None
            }
        } else if let Some(ref b_nm) = canon_base {
            self.query_icon_by_exact_spec(league, None, b_nm, false)
        } else {
            let mut found = None;
            for cand in magic_base_candidates(raw_base) {
                let titled = to_poe2_title_case(&cand);
                if let Some(u) = self.query_icon_by_exact_spec(league, None, &titled, false) {
                    found = Some(u);
                    break;
                }
            }
            found
        };

        if let Some(url) = trade_url {
            if let Some(bytes) = fetch_and_cache_item_icon(cache_key, &url) {
                return Some(bytes);
            }
        }
        None
    }
}

fn icon_cache_path(cache_key: &str) -> Option<std::path::PathBuf> {
    let base = dirs::cache_dir().or_else(dirs::config_dir)?;
    let safe_key = sanitize_icon_key(cache_key);
    Some(
        base.join("exalted-ui")
            .join("icons_v2")
            .join(format!("{safe_key}.png")),
    )
}

fn is_valid_png_bytes(bytes: &[u8]) -> bool {
    bytes.len() > 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

fn is_trusted_icon_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let Some((host, path)) = rest.split_once('/') else {
        return false;
    };
    if host.contains('@') || url.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return false;
    }
    host.eq_ignore_ascii_case("web.poecdn.com")
        || host.eq_ignore_ascii_case("cdn.poecdn.com")
        || host.eq_ignore_ascii_case("www.pathofexile.com")
        || (host.eq_ignore_ascii_case("www.poe2wiki.net")
            && (path.starts_with("images/") || path.starts_with("wiki/Special:FilePath/")))
}

/// Instant (<0.2ms) disk cache lookup for an already-cached PoE2 item PNG icon.
pub fn load_cached_item_icon(cache_key: &str) -> Option<Vec<u8>> {
    let path = icon_cache_path(cache_key)?;
    let bytes = std::fs::read(&path).ok()?;
    if is_valid_png_bytes(&bytes) {
        Some(bytes)
    } else {
        None
    }
}

fn write_icon_cache_atomic(cache_key: &str, bytes: &[u8]) {
    let Some(path) = icon_cache_path(cache_key) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!("png.tmp.{}", std::process::id()));
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Seed a secondary base-item cache alias (e.g. `b_chain_mail`) from an already-downloaded listing icon
/// so future Price Checks on that exact base type hit disk in <0.2ms with zero extra network calls.
pub fn cache_item_icon_alias(alias_key: &str, bytes: &[u8]) {
    if !is_valid_png_bytes(bytes) || load_cached_item_icon(alias_key).is_some() {
        return;
    }
    write_icon_cache_atomic(alias_key, bytes);
}

fn pace_wiki_icon_host() {
    static LAST_WIKI_ICON: std::sync::OnceLock<std::sync::Mutex<Instant>> =
        std::sync::OnceLock::new();
    let lock = LAST_WIKI_ICON
        .get_or_init(|| std::sync::Mutex::new(Instant::now() - Duration::from_secs(5)));
    if let Ok(mut last) = lock.lock() {
        let gap = Duration::from_millis(350);
        let elapsed = last.elapsed();
        if elapsed < gap {
            std::thread::sleep(gap - elapsed);
        }
        *last = Instant::now();
    }
}

fn download_png_with_retries(agent: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    let is_wiki = url.starts_with("https://www.poe2wiki.net/");
    for attempt in 0..3 {
        if is_wiki {
            pace_wiki_icon_host();
        }
        let mut req = agent.get(url).set("Accept", "image/png,*/*;q=0.8");
        if attempt > 0 {
            req = req.set("Connection", "close");
        }
        match req.call() {
            Ok(resp) => {
                let mut bytes = Vec::with_capacity(32_768);
                use std::io::Read as _;
                if resp
                    .into_reader()
                    .take(512 * 1024)
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && is_valid_png_bytes(&bytes)
                {
                    return Some(bytes);
                }
                return None;
            }
            Err(ureq::Error::Status(code, resp)) if (code == 429 || code == 503) && attempt < 2 => {
                let wait_secs = resp
                    .header("Retry-After")
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .unwrap_or(if code == 429 { 2 } else { 1 })
                    .clamp(1, 4);
                std::thread::sleep(Duration::from_secs(wait_secs));
            }
            Err(ureq::Error::Transport(_)) if attempt < 1 => {
                std::thread::sleep(Duration::from_millis(350));
            }
            Err(_) => return None,
        }
    }
    None
}

/// Download a PoE2 CDN or PoE2Wiki item icon PNG on a background worker thread and cache to disk.
pub fn fetch_and_cache_item_icon(cache_key: &str, url: &str) -> Option<Vec<u8>> {
    if let Some(cached) = load_cached_item_icon(cache_key) {
        return Some(cached);
    }
    if !is_trusted_icon_url(url) {
        return None;
    }
    static ICON_HTTP_AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    let agent = ICON_HTTP_AGENT.get_or_init(|| {
        crate::actions::http_agent_builder()
            .timeout_connect(Duration::from_secs(4))
            .timeout_read(Duration::from_secs(6))
            .timeout(Duration::from_secs(9))
            .user_agent(&format!(
                "Exalted-UI/{} (native-rust-poe2-overlay)",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
    });
    let mut bytes = download_png_with_retries(agent, url);
    // If a direct MediaWiki `/images/<h0>/<h01>/<Filename>` URL 404s (e.g. wiki file redirect),
    // fall back once to `Special:FilePath/<Filename>`.
    if bytes.is_none() {
        if let Some(rest) = url.strip_prefix("https://www.poe2wiki.net/images/") {
            if let Some(fname) = rest.rsplit('/').next().filter(|s| !s.is_empty()) {
                let fallback = format!("https://www.poe2wiki.net/wiki/Special:FilePath/{fname}");
                if is_trusted_icon_url(&fallback) {
                    bytes = download_png_with_retries(agent, &fallback);
                }
            }
        }
    }
    let bytes = bytes?;
    write_icon_cache_atomic(cache_key, &bytes);
    Some(bytes)
}

#[cfg(test)]
pub fn build_market_search_json(
    q: &MarketSearchQuery,
    stat_index: &HashMap<String, String>,
) -> Value {
    build_market_search_json_with_catalog(q, stat_index, None)
}

pub fn build_market_search_json_with_catalog(
    q: &MarketSearchQuery,
    stat_index: &HashMap<String, String>,
    catalog: Option<&ItemCatalog>,
) -> Value {
    build_market_search_json_with_options(q, stat_index, catalog, false)
}

/// Build an official PoE2 Trade2 search payload.
/// - `use_server_weight == false` (default for anonymous searches): emits anonymous-safe `and` /
///   `count` stat groups + `stat.<primary>` (or `price: asc` for Best Value) so GGG never rejects
///   anonymous searches for weight-group complexity, followed by deterministic local combo ranking.
/// - `use_server_weight == true`: emits official GGG Trade2 `stats[0]` (`and`) + `stats[1]`
///   (`"type": "weight"`, `"value": {"min": 1}`) + flat `"sort": {"statgroup.<idx>": "desc"}`
///   without clobbering existing `and` min/max filters.
#[allow(dead_code)]
pub fn build_market_search_json_with_options(
    q: &MarketSearchQuery,
    stat_index: &HashMap<String, String>,
    catalog: Option<&ItemCatalog>,
    use_server_weight: bool,
) -> Value {
    let mut query = serde_json::Map::new();
    query.insert(
        "status".to_string(),
        json!({ "option": q.status.trade2_option() }),
    );

    let term = q.name_query.trim();
    if !term.is_empty() {
        // When the query matches an exact official PoE2 Unique name (e.g. "ingenuity" -> "Ingenuity"),
        // send `"name"` just like the trade site's dropdown so Support Gems and unrelated Rares don't mix in.
        if let Some(canon_unique) = catalog.and_then(|c| c.resolve_unique(term)) {
            query.insert("name".to_string(), json!(canon_unique));
        } else {
            query.insert("term".to_string(), json!(term));
        }
    }

    let mut filters = serde_json::Map::new();
    let mut type_filters = serde_json::Map::new();
    if let Some(cat) = q.category.trade2_option() {
        type_filters.insert("category".to_string(), json!({ "option": cat }));
    }
    if let Some(rar) = q.rarity.trade2_option() {
        type_filters.insert("rarity".to_string(), json!({ "option": rar }));
    }
    if let Some(ilvl) = q.min_ilvl.filter(|&v| v > 0) {
        type_filters.insert("ilvl".to_string(), json!({ "min": ilvl }));
    }
    if !type_filters.is_empty() {
        filters.insert("type_filters".to_string(), json!({ "filters": type_filters }));
    }

    if let Some(lvl) = q.effective_max_req_level() {
        filters.insert(
            "req_filters".to_string(),
            json!({ "filters": { "lvl": { "max": lvl } } }),
        );
    }

    let mut trade_filters = serde_json::Map::new();
    // Always collapse duplicate listings per seller account so one price-fixer cannot flood the page.
    trade_filters.insert("collapse".to_string(), json!({ "option": "true" }));
    let mut price_obj = serde_json::Map::new();
    let cur_opt = q
        .max_price
        .as_ref()
        .map(|(_, c)| c.as_str())
        .unwrap_or(q.max_price_currency.as_str());
    if matches!(cur_opt, "divine" | "exalted" | "chaos" | "regal") {
        price_obj.insert("option".to_string(), json!(cur_opt));
    }
    if let Some((max_amt, _)) = q.max_price {
        if max_amt > 0.0 {
            price_obj.insert("max".to_string(), json!(max_amt));
        }
    }
    if !price_obj.is_empty() {
        trade_filters.insert("price".to_string(), Value::Object(price_obj));
    }
    filters.insert(
        "trade_filters".to_string(),
        json!({ "filters": trade_filters }),
    );

    let mut equip_filters = serde_json::Map::new();
    if let Some(dps) = q.min_dps.filter(|&d| d > 0.0) {
        equip_filters.insert("dps".to_string(), json!({ "min": dps }));
    }
    if let Some(ar) = q.min_armour.filter(|&v| v > 0) {
        equip_filters.insert("ar".to_string(), json!({ "min": ar }));
    }
    if let Some(ev) = q.min_evasion.filter(|&v| v > 0) {
        equip_filters.insert("ev".to_string(), json!({ "min": ev }));
    }
    if let Some(es) = q.min_es.filter(|&v| v > 0) {
        equip_filters.insert("es".to_string(), json!({ "min": es }));
    }
    if let Some(soc) = q.min_sockets.filter(|&v| v > 0) {
        equip_filters.insert("rune_sockets".to_string(), json!({ "min": soc }));
    }
    if !equip_filters.is_empty() {
        filters.insert(
            "equipment_filters".to_string(),
            json!({ "filters": equip_filters }),
        );
    }

    let mut misc_filters = serde_json::Map::new();
    match q.corrupted {
        CorruptedFilter::Yes => {
            misc_filters.insert("corrupted".to_string(), json!({ "option": "true" }));
        }
        CorruptedFilter::No => {
            misc_filters.insert("corrupted".to_string(), json!({ "option": "false" }));
        }
        CorruptedFilter::Any => {}
    }
    if !misc_filters.is_empty() {
        filters.insert("misc_filters".to_string(), json!({ "filters": misc_filters }));
    }

    if !filters.is_empty() {
        query.insert("filters".to_string(), Value::Object(filters));
    }

    let mut stat_entries: Vec<Value> = Vec::new();
    let mut used_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    // 1) Arbitrary custom stat filters picked from the 4,053-stat PoE2 Market search box!
    for cs in q.custom_stats.iter().filter(|s| s.enabled) {
        if used_ids.insert(cs.trade_stat_id.clone()) {
            let mut val_obj = serde_json::Map::new();
            if let Some(mn) = cs.min_value {
                val_obj.insert("min".to_string(), json!(mn));
            }
            if let Some(mx) = cs.max_value {
                val_obj.insert("max".to_string(), json!(mx));
            }
            stat_entries.push(json!({ "id": cs.trade_stat_id, "value": val_obj }));
        }
    }
    // 2) Quick stat chips (backward compatible)
    for s in q.stats.iter().filter(|s| s.enabled) {
        if let Some(id) = lookup_trade_stat_id(stat_index, s.sid, s.needle) {
            if used_ids.insert(id.clone()) {
                stat_entries.push(json!({ "id": id, "value": { "min": s.min_value } }));
            }
        }
    }

    let sanitize_combo = |entries: &[SortStatWeight]| -> Vec<(String, f64)> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for e in entries {
            let tid = e.stat_id.trim();
            if tid.is_empty() || !seen.insert(tid.to_string()) {
                continue;
            }
            out.push((tid.to_string(), sanitize_weight(e.weight)));
        }
        out
    };
    let weight_num_json = |w: f64| -> Value {
        if (w - w.round()).abs() < 1e-6 {
            json!(w.round() as i64)
        } else {
            json!(w)
        }
    };

    let mut extra_groups: Vec<Value> = Vec::new();
    let sort_obj = match &q.sort {
        MarketSort::PriceAsc => json!({ "price": "asc" }),
        MarketSort::PriceDesc => json!({ "price": "desc" }),
        MarketSort::Newest => json!({ "indexed": "desc" }),
        MarketSort::DpsDesc => json!({ "dps": "desc" }),
        MarketSort::PdpsDesc => json!({ "pdps": "desc" }),
        MarketSort::EdpsDesc => json!({ "edps": "desc" }),
        MarketSort::ArmourDesc => json!({ "ar": "desc" }),
        MarketSort::EvasionDesc => json!({ "ev": "desc" }),
        MarketSort::EsDesc => json!({ "es": "desc" }),
        MarketSort::IlvlDesc => json!({ "ilvl": "desc" }),
        MarketSort::StatDesc { stat_id, .. } | MarketSort::StatAsc { stat_id, .. } => {
            let tid = stat_id.trim();
            if tid.is_empty() {
                json!({ "price": "asc" })
            } else {
                if used_ids.insert(tid.to_string()) {
                    stat_entries.push(json!({ "id": tid, "value": {} }));
                }
                let dir = if matches!(q.sort, MarketSort::StatDesc { .. }) {
                    "desc"
                } else {
                    "asc"
                };
                json!({ format!("stat.{tid}"): dir })
            }
        }
        MarketSort::WeightedCombo { entries } => {
            let clean = sanitize_combo(entries);
            if clean.is_empty() {
                json!({ "price": "asc" })
            } else if use_server_weight {
                let weight_filters: Vec<Value> = clean
                    .iter()
                    .map(|(id, w)| json!({ "id": id, "value": { "weight": weight_num_json(*w) } }))
                    .collect();
                let weight_idx = 1 + extra_groups.len();
                extra_groups.push(json!({
                    "type": "weight",
                    "value": { "min": 1 },
                    "filters": weight_filters
                }));
                json!({ format!("statgroup.{weight_idx}"): "desc" })
            } else if clean.len() <= 2 {
                for (id, _) in &clean {
                    if used_ids.insert(id.clone()) {
                        stat_entries.push(json!({ "id": id, "value": {} }));
                    }
                }
                let primary = primary_combo_stat_id(entries).unwrap_or(&clean[0].0);
                json!({ format!("stat.{primary}"): "desc" })
            } else {
                let count_filters: Vec<Value> = clean
                    .iter()
                    .map(|(id, _)| json!({ "id": id, "value": {} }))
                    .collect();
                extra_groups.push(json!({
                    "type": "count",
                    "value": { "min": 2 },
                    "filters": count_filters
                }));
                let primary = primary_combo_stat_id(entries).unwrap_or(&clean[0].0);
                json!({ format!("stat.{primary}"): "desc" })
            }
        }
        MarketSort::ComboValueDesc { entries } => {
            let clean = sanitize_combo(entries);
            if !clean.is_empty() {
                if use_server_weight {
                    let weight_filters: Vec<Value> = clean
                        .iter()
                        .map(|(id, w)| {
                            json!({ "id": id, "value": { "weight": weight_num_json(*w) } })
                        })
                        .collect();
                    extra_groups.push(json!({
                        "type": "weight",
                        "value": { "min": 1 },
                        "filters": weight_filters
                    }));
                } else if clean.len() <= 2 {
                    for (id, _) in &clean {
                        if used_ids.insert(id.clone()) {
                            stat_entries.push(json!({ "id": id, "value": {} }));
                        }
                    }
                } else {
                    let count_filters: Vec<Value> = clean
                        .iter()
                        .map(|(id, _)| json!({ "id": id, "value": {} }))
                        .collect();
                    extra_groups.push(json!({
                        "type": "count",
                        "value": { "min": 2 },
                        "filters": count_filters
                    }));
                }
            }
            json!({ "price": "asc" })
        }
    };

    let mut stat_groups = Vec::with_capacity(1 + extra_groups.len());
    stat_groups.push(json!({ "type": "and", "filters": stat_entries }));
    stat_groups.extend(extra_groups);
    query.insert("stats".to_string(), Value::Array(stat_groups));

    json!({
        "query": Value::Object(query),
        "sort": sort_obj
    })
}

/// Map SSF league names (like "HC SSF Conquerors of Wraeclast") to their trade league counterpart
/// so price-checking still shows real market value!
pub fn map_ssf_to_trade_league(league: &str) -> String {
    let trimmed = league.trim();
    if trimmed.is_empty() {
        return "Conquerors of Wraeclast".to_string();
    }
    let cleaned = trimmed
        .replace("HC SSF ", "HC ")
        .replace("SSF ", "");
    if cleaned.eq_ignore_ascii_case("hc") {
        "Hardcore".to_string()
    } else {
        cleaned
    }
}

/// Exact Exiled Exchange 2 `CATEGORY_TO_TRADE_ID` mapping!
pub fn item_to_trade2_category(item: &ParsedPoe2Item) -> Option<&'static str> {
    if let Some(ref wc) = item.weapon_class {
        return Some(match wc.as_str() {
            "Two Hand Sword" => "weapon.twosword",
            "One Hand Sword" => "weapon.onesword",
            "Two Hand Mace" => "weapon.twomace",
            "One Hand Mace" => "weapon.onemace",
            "Two Hand Axe" => "weapon.twoaxe",
            "One Hand Axe" => "weapon.oneaxe",
            "Bow" => "weapon.bow",
            "Crossbow" => "weapon.crossbow",
            "Quarterstaff" => "weapon.warstaff",
            "Staff" => "weapon.staff",
            "Wand" => "weapon.wand",
            "Sceptre" => "weapon.sceptre",
            "Dagger" => "weapon.dagger",
            "Claw" => "weapon.claw",
            "Spear" => "weapon.spear",
            "Flail" => "weapon.flail",
            "Talisman" => "weapon.talisman",
            _ => "weapon",
        });
    }
    match item.category {
        ItemCategory::Waystone => return Some("map.waystone"),
        ItemCategory::SkillGem => return Some("gem"),
        ItemCategory::Currency => return Some("currency"),
        _ => {}
    }
    match item.slot.as_str() {
        "Body Armour" => Some("armour.chest"),
        "Helm" => Some("armour.helmet"),
        "Gloves" => Some("armour.gloves"),
        "Boots" => Some("armour.boots"),
        "Belt" => Some("accessory.belt"),
        "Amulet" => Some("accessory.amulet"),
        "Ring" => Some("accessory.ring"),
        "Flask" => Some("flask"),
        "Charm" => Some("flask.charm"),
        "Jewel" => Some("jewel"),
        "Shield / Offhand" => Some("armour.shield"),
        _ => None,
    }
}

pub fn build_trade2_query_json(state: &PriceCheckState) -> Value {
    let mut query = serde_json::Map::new();
    query.insert(
        "status".to_string(),
        json!({ "option": state.status.trade2_option() }),
    );

    let is_unique = state.item.rarity.eq_ignore_ascii_case("unique");
    if is_unique || matches!(state.item.category, ItemCategory::Currency | ItemCategory::SkillGem) {
        let primary_name = state
            .item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&state.item.name)
            .trim();
        if is_unique {
            query.insert("name".to_string(), json!(primary_name));
            if let Some(ref bt) = state.item.base_type {
                query.insert("type".to_string(), json!(bt));
            }
        } else {
            query.insert("type".to_string(), json!(primary_name));
        }
    }

    let mut filters = serde_json::Map::new();
    let mut type_filters = serde_json::Map::new();
    if let Some(cat) = item_to_trade2_category(&state.item) {
        type_filters.insert("category".to_string(), json!({ "option": cat }));
    }
    if state.filter_ilvl {
        if let Some(ilvl) = state.min_ilvl {
            type_filters.insert("ilvl".to_string(), json!({ "min": ilvl }));
        }
    }
    if !type_filters.is_empty() {
        filters.insert("type_filters".to_string(), json!({ "filters": type_filters }));
    }

    let mut equip_filters = serde_json::Map::new();
    if state.filter_dps {
        if let Some(dps) = state.min_dps {
            equip_filters.insert("dps".to_string(), json!({ "min": dps }));
        }
    }
    if state.filter_sockets {
        if let Some(s) = state.min_sockets {
            equip_filters.insert("rune_sockets".to_string(), json!({ "min": s }));
        }
    }
    if !equip_filters.is_empty() {
        filters.insert(
            "equipment_filters".to_string(),
            json!({ "filters": equip_filters }),
        );
    }

    let mut misc_filters = serde_json::Map::new();
    match state.corrupted_filter {
        CorruptedFilter::Yes => {
            misc_filters.insert("corrupted".to_string(), json!({ "option": "true" }));
        }
        CorruptedFilter::No => {
            misc_filters.insert("corrupted".to_string(), json!({ "option": "false" }));
        }
        CorruptedFilter::Any => {}
    }
    if state.item.category == ItemCategory::SkillGem {
        if let Some(gl) = state.item.gem_level {
            misc_filters.insert("gem_level".to_string(), json!({ "min": gl }));
        }
        if let Some(q) = state.item.quality {
            if q > 0 {
                misc_filters.insert("quality".to_string(), json!({ "min": q }));
            }
        }
    }
    if !misc_filters.is_empty() {
        filters.insert("misc_filters".to_string(), json!({ "filters": misc_filters }));
    }

    // Collapse duplicate listings per seller account so 1 price-fixer cannot flood Price Check.
    let mut trade_filters = serde_json::Map::new();
    trade_filters.insert("collapse".to_string(), json!({ "option": "true" }));
    if matches!(state.price_currency.as_str(), "divine" | "exalted" | "chaos") {
        trade_filters.insert(
            "price".to_string(),
            json!({ "option": state.price_currency }),
        );
    }
    filters.insert(
        "trade_filters".to_string(),
        json!({ "filters": trade_filters }),
    );

    if !filters.is_empty() {
        query.insert("filters".to_string(), Value::Object(filters));
    }

    let stat_entries: Vec<Value> = state
        .stat_filters
        .iter()
        .filter(|f| f.enabled)
        .filter_map(|f| {
            let id = f.trade_stat_id.as_ref()?;
            let mut val_obj = serde_json::Map::new();
            if let Some(mn) = f.min_value {
                val_obj.insert("min".to_string(), json!(mn));
            }
            if let Some(mx) = f.max_value {
                val_obj.insert("max".to_string(), json!(mx));
            }
            Some(json!({ "id": id, "value": val_obj }))
        })
        .collect();

    query.insert(
        "stats".to_string(),
        json!([{ "type": "and", "filters": stat_entries }]),
    );

    json!({
        "query": Value::Object(query),
        "sort": { "price": "asc" }
    })
}

fn lookup_trade_stat_id(
    stat_index: &HashMap<String, String>,
    sid: StatId,
    needle: &str,
) -> Option<String> {
    // 1) Prefer pseudo total stats for resists/life/attributes just like EE2!
    let pseudo_candidates: &[&str] = match sid {
        StatId::FireRes => &["pseudo:+#% total to fire resistance"],
        StatId::ColdRes => &["pseudo:+#% total to cold resistance"],
        StatId::LightningRes => &["pseudo:+#% total to lightning resistance"],
        StatId::ChaosRes => &["pseudo:+#% total to chaos resistance"],
        StatId::MaxLife => &["pseudo:+# total maximum life"],
        StatId::Strength => &["pseudo:+# total to strength"],
        StatId::Dexterity => &["pseudo:+# total to dexterity"],
        StatId::Intelligence => &["pseudo:+# total to intelligence"],
        _ => &[],
    };
    for p in pseudo_candidates {
        if let Some(id) = stat_index.get(*p) {
            return Some(id.clone());
        }
    }

    // 2) Exact explicit template match (prevents accidentally hitting jewel radius / monster / pen mods!)
    let n = needle.to_lowercase();
    for exact in [
        format!("explicit:# {n}"),
        format!("explicit:#% {n}"),
        format!("explicit:+# {n}"),
        format!("explicit:+#% {n}"),
        "explicit:regenerate # life per second".to_string(),
    ] {
        if exact.contains(&n) {
            if let Some(id) = stat_index.get(&exact) {
                return Some(id.clone());
            }
        }
    }

    // 3) Shortest clean explicit match (filtering out jewel radius / enemy / monster / penetrate variants).
    let mut best: Option<(&str, &String)> = None;
    for (k, v) in stat_index {
        if !k.starts_with("explicit:") || !k.contains(&n) {
            continue;
        }
        if (k.contains("small passive") && !n.contains("passive"))
            || (k.contains("notable passive") && !n.contains("passive"))
            || (k.contains("in your presence") && !n.contains("presence"))
            || (k.contains("penetrate") && !n.contains("penetrate"))
            || (k.contains("monster") && !n.contains("monster"))
            || (k.contains("per equipped") && !n.contains("equipped"))
            || (k.contains("while ") && !n.contains("while"))
        {
            continue;
        }
        if best.map(|(bk, _)| k.len() < bk.len()).unwrap_or(true) {
            best = Some((k.as_str(), v));
        }
    }
    best.map(|(_, v)| v.clone())
}

/// Exact lookup of any normalized mod template (e.g. `# to stun threshold`, `#% increased armour and evasion`)
/// against all ~4,053 official Path of Exile 2 Trade2 stats!
fn find_stat_template_direct(
    stat_index: &HashMap<String, String>,
    cand: &str,
    is_implicit: bool,
) -> Option<String> {
    let prefixes = if is_implicit {
        ["implicit:", "explicit:"]
    } else {
        ["explicit:", "implicit:"]
    };
    for pref in prefixes {
        let k1 = format!("{pref}{cand}");
        if let Some(id) = stat_index.get(&k1) {
            return Some(id.clone());
        }
        let k2 = format!("{pref}+{cand}");
        if let Some(id) = stat_index.get(&k2) {
            return Some(id.clone());
        }
        for qual in [
            "(global)",
            "(local)",
            "(armour)",
            "(weapons)",
            "(jewellery)",
            "(jewel)",
            "(charm)",
            "(flask)",
        ] {
            let q1 = format!("{pref}{cand} {qual}");
            if let Some(id) = stat_index.get(&q1) {
                return Some(id.clone());
            }
            let q2 = format!("{pref}+{cand} {qual}");
            if let Some(id) = stat_index.get(&q2) {
                return Some(id.clone());
            }
        }
    }
    None
}

fn singularize_mod_template(template: &str) -> Option<String> {
    let mut changed = false;
    let words: Vec<&str> = template
        .split(' ')
        .map(|w| {
            let next = match w {
                "slots" => "slot",
                "charges" => "charge",
                "seconds" => "second",
                "targets" => "target",
                "stacks" => "stack",
                "sockets" => "socket",
                "projectiles" => "projectile",
                "times" => "time",
                "uses" => "use",
                "levels" => "level",
                _ => w,
            };
            if next != w {
                changed = true;
            }
            next
        })
        .collect();
    if changed {
        Some(words.join(" "))
    } else {
        None
    }
}

fn invert_mod_polarity(template: &str) -> Option<String> {
    if template.contains("increased ") {
        Some(template.replacen("increased ", "reduced ", 1))
    } else if template.contains("reduced ") {
        Some(template.replacen("reduced ", "increased ", 1))
    } else if template.contains("more ") {
        Some(template.replacen("more ", "less ", 1))
    } else if template.contains("less ") {
        Some(template.replacen("less ", "more ", 1))
    } else {
        None
    }
}

/// Match a normalized PoE2 modifier template against the official Trade2 stat index, handling
/// plural/singular forms (`Has 2 Charm Slots` -> `has # charm slot`), parenthetical qualifiers
/// (`(global)`, `(local)`, etc.), and polarity-inverted negative rolls (`reduced` <-> `increased`).
/// Returns `(trade_stat_id, inverted)` where `inverted == true` means the roll sign should be negated.
pub fn lookup_exact_mod_template_with_sign(
    stat_index: &HashMap<String, String>,
    template: &str,
    is_implicit: bool,
) -> Option<(String, bool)> {
    if let Some(id) = find_stat_template_direct(stat_index, template, is_implicit) {
        return Some((id, false));
    }
    let singular = singularize_mod_template(template);
    if let Some(ref s) = singular {
        if let Some(id) = find_stat_template_direct(stat_index, s, is_implicit) {
            return Some((id, false));
        }
    }
    if let Some(inv) = invert_mod_polarity(template) {
        if let Some(id) = find_stat_template_direct(stat_index, &inv, is_implicit) {
            return Some((id, true));
        }
        if let Some(inv_s) = singularize_mod_template(&inv) {
            if let Some(id) = find_stat_template_direct(stat_index, &inv_s, is_implicit) {
                return Some((id, true));
            }
        }
    }
    None
}

pub fn lookup_exact_mod_template(
    stat_index: &HashMap<String, String>,
    template: &str,
    is_implicit: bool,
) -> Option<String> {
    lookup_exact_mod_template_with_sign(stat_index, template, is_implicit).map(|(id, _)| id)
}

/// Extract modifier lines from raw Path of Exile 2 item text (skipping header, properties,
/// requirements, item level, sockets, corrupted/unidentified banners, and flavor text).
fn extract_raw_item_mod_lines(raw_text: &str) -> Vec<String> {
    let sections: Vec<Vec<&str>> = raw_text
        .split("--------")
        .map(|sec| {
            sec.lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|s| !s.is_empty())
        .collect();

    if sections.len() <= 1 {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (idx, sec) in sections.iter().enumerate() {
        if idx == 0 {
            // Item Class / Rarity / Name / Base section
            continue;
        }
        let first = sec[0].to_lowercase();
        if first.starts_with("requirements:")
            || first.starts_with("item level:")
            || first.starts_with("sockets:")
            || first.starts_with("armour:")
            || first.starts_with("evasion rating:")
            || first.starts_with("energy shield:")
            || first.starts_with("physical damage:")
            || first.starts_with("elemental damage:")
            || first.starts_with("chaos damage:")
            || first.starts_with("critical hit chance:")
            || first.starts_with("attacks per second:")
            || first.starts_with("quality:")
            || first.starts_with("charm slots:")
            || first.starts_with("block chance:")
            || first.starts_with("waystone tier:")
            || first.starts_with("monster level:")
            || first.starts_with("note:")
            || first == "corrupted"
            || first == "unidentified"
            || first == "mirrored"
            || first.starts_with("place into ")
            || first.starts_with("right click ")
        {
            continue;
        }
        for &line in sec {
            let l = line.trim();
            if l.is_empty()
                || l.eq_ignore_ascii_case("corrupted")
                || l.eq_ignore_ascii_case("unidentified")
                || l.starts_with("Item Level:")
                || l.starts_with("Requirements:")
                || l.starts_with("Note:")
                || l.starts_with('{')
            {
                continue;
            }
            out.push(l.to_string());
        }
    }
    out
}

/// Strip trailing PoE2 section tags (`(implicit)`, `(fractured)`, `(rune)`, `(enchant)`) and
/// optional Alt-inspect tier range parens (`+8(6-11) to Stun Threshold` -> `+8 to Stun Threshold`).
fn strip_mod_line_tags(line: &str) -> (String, bool) {
    let mut s = line.trim().to_string();
    let mut is_implicit = false;
    for tag in ["(implicit)", "(fractured)", "(enchant)", "(rune)", "(desecrated)", "(augmented)"] {
        if let Some(pos) = s.to_lowercase().rfind(tag) {
            if tag == "(implicit)" {
                is_implicit = true;
            }
            s.replace_range(pos..pos + tag.len(), "");
            s = s.trim().to_string();
        }
    }
    // Strip inline Alt-inspect numeric roll ranges like `(10-19)` or `(6-11)` attached to numbers!
    let mut cleaned = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '(' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ')') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let is_roll_range = !inner.is_empty()
                    && inner
                        .chars()
                        .all(|c| c.is_ascii_digit() || c == '-' || c == '.' || c == ' ');
                if is_roll_range && inner.contains('-') {
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        cleaned.push(chars[i]);
        i += 1;
    }
    (cleaned.trim().to_string(), is_implicit)
}

/// Convert a cleaned mod line (e.g. `+8 to Stun Threshold`, `15% increased Armour and Evasion`)
/// into its canonical lowercase Trade2 template (`# to stun threshold`, `#% increased armour and evasion`)
/// plus extracted numeric values.
pub fn normalize_mod_line_to_template(line: &str) -> (String, Vec<f64>) {
    let mut tpl = String::with_capacity(line.len());
    let mut nums = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // Drop leading `+` immediately before a digit (`+8 to ...` -> `# to ...`)
        if chars[i] == '+' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            i += 1;
            continue;
        }
        if chars[i].is_ascii_digit()
            || (chars[i] == '-' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())
        {
            let start = i;
            if chars[i] == '-' {
                i += 1;
            }
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let num_str: String = chars[start..i].iter().collect();
            if let Ok(v) = num_str.parse::<f64>() {
                nums.push(v);
            }
            tpl.push('#');
            continue;
        }
        for lc in chars[i].to_lowercase() {
            tpl.push(lc);
        }
        i += 1;
    }
    let normalized = tpl.split_whitespace().collect::<Vec<_>>().join(" ");
    (normalized, nums)
}

fn shorten_mod_filter_label(clean_line: &str, is_implicit: bool) -> String {
    let s = clean_line
        .replace("increased ", "inc. ")
        .replace("reduced ", "red. ")
        .replace("Resistance", "Res")
        .replace("Maximum ", "Max ")
        .replace("maximum ", "Max ");
    if is_implicit {
        format!("[Imp] {s}")
    } else {
        s
    }
}

fn shorten_currency(c: &str) -> String {
    match c {
        "exalted" => "ex".to_string(),
        "divine" => "div".to_string(),
        "chaos" => "c".to_string(),
        "greater-exalted-orb" => "g.ex".to_string(),
        "perfect-exalted-orb" => "p.ex".to_string(),
        "greater-chaos-orb" => "g.c".to_string(),
        "perfect-chaos-orb" => "p.c".to_string(),
        "fracturing-orb" => "frac".to_string(),
        "hinekora-lock" => "lock".to_string(),
        "mirror-shard" => "mir.sh".to_string(),
        "regal" => "regal".to_string(),
        "alch" | "alchemy" => "alch".to_string(),
        "aug" | "augmentation" => "aug".to_string(),
        "transmute" | "transmutation" => "transmute".to_string(),
        "vaal" => "vaal".to_string(),
        "chance" => "chance".to_string(),
        "annul" => "annul".to_string(),
        "mirror" | "mir" => "mir".to_string(),
        other => other.to_string(),
    }
}

fn format_relative_iso_time(iso: &str) -> String {
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(iso) {
        let secs = (chrono::Utc::now() - dt.with_timezone(&chrono::Utc))
            .num_seconds()
            .max(0);
        if secs < 60 {
            format!("{secs}s")
        } else if secs < 3600 {
            format!("{}m", secs / 60)
        } else if secs < 86400 {
            format!("{}h", secs / 3600)
        } else {
            format!("{}d", secs / 86400)
        }
    } else {
        "recent".to_string()
    }
}

fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn economy_cache_path() -> PathBuf {
    config_dir().join("economy_cache.json")
}

fn stat_index_cache_path() -> PathBuf {
    config_dir().join("trade2_stats.json")
}

fn static_icons_cache_path() -> PathBuf {
    config_dir().join("trade2_static_icons.json")
}

fn item_catalog_cache_path() -> PathBuf {
    config_dir().join("trade2_items.json")
}

fn load_economy_cache() -> Option<EconomyDatabase> {
    let raw = fs::read_to_string(economy_cache_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_economy_cache(db: &EconomyDatabase) -> Result<()> {
    ensure_dirs()?;
    fs::write(economy_cache_path(), serde_json::to_string(db)?)?;
    Ok(())
}

fn load_stat_index_cache() -> Option<HashMap<String, String>> {
    let raw = fs::read_to_string(stat_index_cache_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_stat_index_cache(map: &HashMap<String, String>) -> Result<()> {
    ensure_dirs()?;
    fs::write(stat_index_cache_path(), serde_json::to_string(map)?)?;
    Ok(())
}

fn load_static_icons_cache() -> Option<StaticIconCache> {
    let raw = fs::read_to_string(static_icons_cache_path()).ok()?;
    let parsed: StaticIconCache = serde_json::from_str(&raw).ok()?;
    if !parsed.icons.is_empty() && now_epoch_s().saturating_sub(parsed.fetched_epoch_s) < 7 * 86_400
    {
        Some(parsed)
    } else {
        None
    }
}

fn save_static_icons_cache(cache: &StaticIconCache) -> Result<()> {
    ensure_dirs()?;
    fs::write(static_icons_cache_path(), serde_json::to_string(cache)?)?;
    Ok(())
}

fn load_item_catalog_cache() -> Option<ItemCatalog> {
    let raw = fs::read_to_string(item_catalog_cache_path()).ok()?;
    let mut cat: ItemCatalog = serde_json::from_str(&raw).ok()?;
    if cat.is_fresh() {
        cat.rebuild_index();
        Some(cat)
    } else {
        None
    }
}

fn save_item_catalog_cache(cat: &ItemCatalog) -> Result<()> {
    ensure_dirs()?;
    fs::write(item_catalog_cache_path(), serde_json::to_string(cat)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_poe2_item;

    #[test]
    fn maps_ssf_league_and_builds_trade2_query() {
        assert_eq!(
            map_ssf_to_trade_league("HC SSF Conquerors of Wraeclast"),
            "HC Conquerors of Wraeclast"
        );
        let clip = "\
Item Class: Belts
Rarity: Rare
Bramble Bond
Linen Belt
--------
Charm Slots: 1
--------
Item Level: 60
--------
+80 to Maximum Life
+35% to Fire Resistance";
        let item = parse_poe2_item(clip, None);
        let mut idx = HashMap::new();
        idx.insert(
            "pseudo:+# total maximum life".to_string(),
            "pseudo.pseudo_total_life".to_string(),
        );
        idx.insert(
            "pseudo:+#% total to fire resistance".to_string(),
            "pseudo.pseudo_total_fire_resistance".to_string(),
        );
        let state = PriceCheckState::build(
            clip.to_string(),
            item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &idx,
        );
        let q = build_trade2_query_json(&state);
        assert_eq!(
            q.pointer("/query/status/option").and_then(|v| v.as_str()),
            Some("available")
        );
        assert_eq!(
            q.pointer("/query/filters/type_filters/filters/category/option")
                .and_then(|v| v.as_str()),
            Some("accessory.belt")
        );
        let stats = q
            .pointer("/query/stats/0/filters")
            .and_then(|v| v.as_array())
            .unwrap();
        assert_eq!(stats.len(), 2);

        // Market Search must also default to PoE2's `"available"` (Instant Buyout + Online)
        // so Merchant's Tab listings like Pragmatism return the full market instead of 2 legacy hits.
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
        );
        mq.name_query = "Pragmatism".to_string();
        let mjson = build_market_search_json(&mq, &idx);
        assert_eq!(
            mjson.pointer("/query/status/option").and_then(|v| v.as_str()),
            Some("available")
        );
        assert_eq!(
            mjson.pointer("/query/term").and_then(|v| v.as_str()),
            Some("Pragmatism")
        );
    }

    #[test]
    fn economy_fuzzy_search_and_price_formatting() {
        let db = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: now_epoch_s(),
            divine_to_exalted: 300.0,
            divine_to_chaos: 25.0,
            items: vec![
                EconomyItem {
                    name: "Exalted Orb".to_string(),
                    category: "Currency".to_string(),
                    variant: None,
                    primary_value_div: 0.00333,
                    volume_div: 15000.0,
                    max_volume_currency: "divine".to_string(),
                    max_volume_rate: 300.0,
                    sparkline_change: -12.5,
                    sparkline: vec![0.0, -5.0, -12.5],
                },
                EconomyItem {
                    name: "Headhunter".to_string(),
                    category: "UniqueAccessories".to_string(),
                    variant: None,
                    primary_value_div: 65.0,
                    volume_div: 900.0,
                    max_volume_currency: "divine".to_string(),
                    max_volume_rate: 65.0,
                    sparkline_change: 8.2,
                    sparkline: vec![0.0, 4.0, 8.2],
                },
            ],
        };
        assert_eq!(db.format_price(65.0, "exalted"), "65.00 div");
        assert_eq!(db.format_price(0.10, "exalted"), "30 ex");
        assert_eq!(db.format_price(0.10, "chaos"), "2.5 chaos");
        let hits = db.fuzzy_search("head", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Headhunter");

        // Anti-price-fixer outlier rejection test: 1 fake 5ex listing + 6 real 95-115ex listings!
        let make_l = |ex: f64| TradeListing {
            id: "x".to_string(),
            price_amount: ex,
            price_currency: "ex".to_string(),
            price_div: listing_to_divines(ex, "ex", 300.0, 25.0),
            seller_ign: "Seller".to_string(),
            seller_account: "Seller#1234".to_string(),
            indexed_ago: "2m".to_string(),
            indexed_epoch_s: None,
            online: true,
            afk: false,
            instant_buyout: false,
            gold_fee: None,
            item_name: "Test Item".to_string(),
            base_type: "Linen Belt".to_string(),
            rarity: "Rare".to_string(),
            item_level: 75,
            req_level: Some(40),
            quality: None,
            sockets: None,
            corrupted: false,
            fractured: false,
            identified: true,
            dps: None,
            pdps: None,
            edps: None,
            armour: None,
            evasion: None,
            energy_shield: None,
            properties: Vec::new(),
            enchant_mods: Vec::new(),
            rune_mods: Vec::new(),
            implicit_mods: Vec::new(),
            fractured_mods: Vec::new(),
            explicit_mods: Vec::new(),
            whisper: None,
            hideout_token: None,
            icon_url: None,
            stat_values: HashMap::new(),
        };
        let listings = vec![
            make_l(5.0),
            make_l(95.0),
            make_l(100.0),
            make_l(100.0),
            make_l(105.0),
            make_l(110.0),
            make_l(115.0),
        ];
        let est = compute_price_estimate(&listings, "exalted", 300.0, 25.0).unwrap();
        assert!(est.price_fixer_suspected);
        assert_eq!(est.confidence, "HIGH");
        assert_eq!(est.median_label, "100 ex");
        assert_eq!(est.histogram.len(), 6);

        // Real-world PoE2 price-fixer scenario: 3 fake in-person 1-3 ex whisper-bait listings
        // + 4 real Instant Buyout 5 div listings -> must estimate 5.00 div & flag price fixer!
        let make_seller = |acct: &str, amt: f64, cur: &str, buyout: bool| {
            let mut l = make_l(amt);
            l.seller_account = acct.to_string();
            l.seller_ign = acct.to_string();
            l.price_amount = amt;
            l.price_currency = cur.to_string();
            l.price_div = listing_to_divines(amt, cur, 300.0, 25.0);
            l.instant_buyout = buyout;
            l
        };
        let bait_plus_buyout = vec![
            make_seller("FixerA#1", 1.0, "ex", false),
            make_seller("FixerA#1", 1.0, "ex", false),
            make_seller("FixerB#2", 2.0, "ex", false),
            make_seller("FixerC#3", 3.0, "ex", false),
            make_seller("Real1#10", 5.0, "div", true),
            make_seller("Real2#20", 5.0, "div", true),
            make_seller("Real3#30", 5.2, "div", true),
            make_seller("Real4#40", 5.5, "div", true),
        ];
        let est2 = compute_price_estimate(&bait_plus_buyout, "exalted", 300.0, 25.0).unwrap();
        assert!(est2.price_fixer_suspected);
        assert!(est2.median_div >= 4.9, "median_div={}", est2.median_div);
        assert!(est2.median_label.contains("div"), "label={}", est2.median_label);
    }

    #[test]
    fn cleans_poe2_mod_markup_and_parses_rich_trade2_listing_with_tiers() {
        assert_eq!(
            clean_poe2_mod_markup("+11% to [CriticalDamageBonus|Critical Damage Bonus]"),
            "+11% to Critical Damage Bonus"
        );
        assert_eq!(
            clean_poe2_mod_markup("10% increased [Attack] Speed"),
            "10% increased Attack Speed"
        );

        let sample = json!({
            "id": "abc123",
            "listing": {
                "method": "psapi",
                "fee": 14200,
                "hideout_token": "jwt_hideout_demo_token_xyz",
                "indexed": "2026-12-21T03:00:00Z",
                "price": { "amount": 45, "currency": "exalted" },
                "account": { "name": "ForgeMaster#9911", "lastCharacterName": "ForgeLord", "online": {} },
                "whisper": "@ForgeLord Hi, I would like to buy your Grim Edge listed for 45 exalted"
            },
            "item": {
                "name": "Grim Edge",
                "typeLine": "Expert Greatsword",
                "rarity": "Rare",
                "ilvl": 72,
                "identified": true,
                "fractured": true,
                "requirements": [{ "name": "Level", "values": [["58", 0]] }],
                "properties": [
                    { "name": "[Sword|Two Hand Sword]", "values": [] },
                    { "name": "[Physical] Damage", "values": [["180-310", 1]] },
                    { "name": "Quality", "values": [["+20%", 1]] }
                ],
                "extended": { "dps": 412.5, "pdps": 355.0, "edps": 57.5 },
                "explicitMods": [
                    {
                        "description": "18% increased [Attack] Speed",
                        "domain": "fractured",
                        "flags": { "fractured": true },
                        "mods": [{ "tier": "S1" }]
                    },
                    {
                        "description": "+95 to maximum [Life]",
                        "domain": "explicit",
                        "mods": [{ "tier": "P2" }]
                    }
                ]
            }
        });

        let l = parse_trade2_fetch_entry(&sample, 300.0, 25.0).expect("must parse listing");
        assert_eq!(l.seller_ign, "ForgeLord");
        assert!(l.instant_buyout);
        assert_eq!(l.gold_fee, Some(14200));
        assert_eq!(l.hideout_token.as_deref(), Some("jwt_hideout_demo_token_xyz"));
        assert_eq!(l.req_level, Some(58));
        assert_eq!(l.quality, Some(20));
        assert_eq!(l.dps, Some(412.5));
        assert_eq!(l.fractured_mods.len(), 1);
        assert_eq!(l.fractured_mods[0].text, "18% increased Attack Speed");
        assert_eq!(l.fractured_mods[0].tier.as_deref(), Some("S1"));
        assert_eq!(l.explicit_mods.len(), 1);
        assert_eq!(l.explicit_mods[0].text, "+95 to maximum Life");
        assert_eq!(l.explicit_mods[0].tier.as_deref(), Some("P2"));
        assert!(l.whisper.is_some());

        let parsed = l.to_parsed_item();
        assert_eq!(parsed.slot, "Weapon");
        assert_eq!(parsed.stats.get(&StatId::MaxLife).copied(), Some(95.0));

        // Verify browser-free MarketSearchQuery JSON generation
        let mut idx = HashMap::new();
        idx.insert(
            "pseudo:+# total maximum life".to_string(),
            "pseudo.pseudo_total_life".to_string(),
        );
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            Some(42),
        );
        mq.category = MarketCategory::Boots;
        mq.max_price = Some((50.0, "exalted".to_string()));
        mq.use_my_level = true;
        mq.stats[0].enabled = true;
        let body = build_market_search_json(&mq, &idx);
        assert_eq!(
            body.pointer("/query/filters/type_filters/filters/category/option")
                .and_then(|v| v.as_str()),
            Some("armour.boots")
        );
        assert_eq!(
            body.pointer("/query/filters/req_filters/filters/lvl/max")
                .and_then(|v| v.as_u64()),
            Some(42)
        );
        assert_eq!(
            body.pointer("/query/filters/trade_filters/filters/price/max")
                .and_then(|v| v.as_f64()),
            Some(50.0)
        );
    }

    #[test]
    fn extracts_all_item_mods_including_stun_threshold_and_local_armour() {
        let clip = "\
Item Class: Body Armours
Rarity: Rare
Apocalypse Jack
Chain Mail
--------
Armour: 29 (augmented)
Evasion Rating: 18 (augmented)
--------
Item Level: 4
--------
+11 to maximum Life
15% increased Armour and Evasion
+8 to Stun Threshold
+10% to Fire Resistance
+9% to Cold Resistance";
        let item = parse_poe2_item(clip, None);
        let mut idx = HashMap::new();
        idx.insert("pseudo:+# total maximum life".into(), "pseudo.pseudo_total_life".into());
        idx.insert("pseudo:+#% total to fire resistance".into(), "pseudo.pseudo_total_fire_resistance".into());
        idx.insert("pseudo:+#% total to cold resistance".into(), "pseudo.pseudo_total_cold_resistance".into());
        idx.insert("explicit:# to stun threshold".into(), "explicit.stat_915769802".into());
        idx.insert("explicit:#% increased armour and evasion".into(), "explicit.stat_2451402625".into());
        idx.insert("explicit:# to maximum life".into(), "explicit.stat_3299347043".into());
        idx.insert("explicit:#% to fire resistance".into(), "explicit.stat_3372524247".into());
        idx.insert("explicit:#% to cold resistance".into(), "explicit.stat_4220027924".into());

        let pc = PriceCheckState::build(
            clip.to_string(),
            item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &idx,
        );
        // Must include ALL 5 mods from Apocalypse Jack with ZERO duplicates!
        assert_eq!(pc.stat_filters.len(), 5, "filters={:?}", pc.stat_filters);
        assert!(pc
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_915769802")
                && f.rolled_value == 8.0));
        assert!(pc
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_2451402625")
                && f.rolled_value == 15.0));

        // Verify PoE2 Market-style 4,053-stat fuzzy search + full query builder!
        let hits = search_stat_index(&idx, "stun threshold", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "explicit.stat_915769802");

        let mut mq = MarketSearchQuery::default_for("Conquerors of Wraeclast".into(), "exalted".into(), Some(35));
        mq.category = MarketCategory::BodyArmour;
        mq.min_armour = Some(200);
        mq.min_sockets = Some(2);
        mq.min_ilvl = Some(30);
        mq.sort = MarketSort::Newest;
        mq.custom_stats.push(MarketStatEntry {
            trade_stat_id: "explicit.stat_915769802".into(),
            group: "EXPLICIT".into(),
            label: "# to Stun Threshold".into(),
            min_value: Some(8.0),
            max_value: Some(25.0),
            enabled: true,
        });
        let body = build_market_search_json(&mq, &idx);
        assert_eq!(body.pointer("/query/filters/equipment_filters/filters/ar/min").and_then(|v| v.as_u64()), Some(200));
        assert_eq!(body.pointer("/query/filters/equipment_filters/filters/rune_sockets/min").and_then(|v| v.as_u64()), Some(2));
        assert_eq!(body.pointer("/query/filters/type_filters/filters/ilvl/min").and_then(|v| v.as_u64()), Some(30));
        assert_eq!(body.pointer("/query/stats/0/filters/0/id").and_then(|v| v.as_str()), Some("explicit.stat_915769802"));
        assert_eq!(body.pointer("/sort/indexed").and_then(|v| v.as_str()), Some("desc"));
    }

    #[test]
    fn pick_best_icon_url_refuses_mismatched_base_types() {
        let clip = "Item Class: Body Armours
Rarity: Rare
Apocalypse Jack
Chain Mail
--------
Armour: 29
Item Level: 4";
        let item = parse_poe2_item(clip, None);
        let mk_listing = |base: &str, url: &str| TradeListing {
            id: "id".into(),
            price_amount: 1.0,
            price_currency: "exalted".into(),
            price_div: 0.01,
            seller_ign: "Seller".into(),
            seller_account: "Acc".into(),
            indexed_ago: "1m".into(),
            indexed_epoch_s: None,
            online: true,
            afk: false,
            instant_buyout: false,
            gold_fee: None,
            item_name: "Other Chest".into(),
            base_type: base.into(),
            rarity: "Rare".into(),
            item_level: 10,
            req_level: None,
            quality: None,
            sockets: None,
            corrupted: false,
            fractured: false,
            identified: true,
            armour: None,
            evasion: None,
            energy_shield: None,
            dps: None,
            pdps: None,
            edps: None,
            properties: vec![],
            implicit_mods: vec![],
            explicit_mods: vec![],
            enchant_mods: vec![],
            rune_mods: vec![],
            fractured_mods: vec![],
            whisper: None,
            hideout_token: None,
            icon_url: Some(url.into()),
            stat_values: HashMap::new(),
        };

        // Category results contain ONLY wrong bases -> MUST return None (never show wrong art!)
        let wrong_res = TradeSearchResult {
            query_id: "q1".into(),
            league: "Standard".into(),
            trade_url: String::new(),
            total_matches: 2,
            all_result_ids: vec![],
            fetched_count: 2,
            listings: vec![
                mk_listing("Linen Coat", "https://web.poecdn.com/linen_coat.png"),
                mk_listing("Waxed Jacket", "https://web.poecdn.com/waxed_jacket.png"),
            ],
            estimate: None,
            cached: false,
            elapsed_ms: 10,
            status_note: None,
        };
        assert_eq!(pick_best_icon_url(&item, &wrong_res), None);

        // Once exact Chain Mail listing exists, MUST match exact URL & hash each listing uniquely!
        let mut right_res = wrong_res.clone();
        right_res.listings.push(mk_listing(
            "Superior Chain Mail",
            "https://web.poecdn.com/chain_mail.png",
        ));
        assert_eq!(
            pick_best_icon_url(&item, &right_res).as_deref(),
            Some("https://web.poecdn.com/chain_mail.png")
        );
        assert_ne!(
            listing_icon_cache_key(&right_res.listings[0]),
            listing_icon_cache_key(&right_res.listings[2])
        );
    }

    #[test]
    fn resolves_all_caps_ocr_and_magic_base_names_via_catalog() {
        let mut cat = ItemCatalog {
            fetched_epoch_s: now_epoch_s(),
            bases_lower: HashMap::new(),
            uniques_lower: HashMap::new(),
            bases_by_len_desc: Vec::new(),
        };
        for base in [
            "Rusted Greathelm",
            "Hardwood Targe",
            "Rough Greaves",
            "Torn Gloves",
            "Chain Mail",
        ] {
            cat.bases_lower
                .insert(base.to_ascii_lowercase(), base.to_string());
        }
        cat.rebuild_index();

        assert_eq!(cat.resolve_base("RUSTED GREATHELM").as_deref(), Some("Rusted Greathelm"));
        assert_eq!(cat.resolve_base("HARDWOOD TARGE — TARGE").as_deref(), Some("Hardwood Targe"));
        assert_eq!(cat.resolve_base("NG ROUGH GREAVES").as_deref(), Some("Rough Greaves"));
        assert_eq!(
            cat.resolve_base("Hale Torn Gloves of Success").as_deref(),
            Some("Torn Gloves")
        );
        assert_eq!(cat.resolve_base("SUPERIOR CHAIN MAIL").as_deref(), Some("Chain Mail"));

        assert!(is_trusted_icon_url("https://web.poecdn.com/gen/image/abc.png"));
        assert!(is_trusted_icon_url("https://cdn.poecdn.com/gen/image/abc.png"));
        assert!(is_trusted_icon_url("https://www.poe2wiki.net/images/c/cd/Test.png"));
        assert!(is_trusted_icon_url("https://www.poe2wiki.net/wiki/Special:FilePath/Test.png"));
        assert!(!is_trusted_icon_url("https://evil.example/icon.png"));
    }

    #[test]
    fn parses_ggg_rate_limits_and_formats_friendly_errors() {
        // Proactive pacing right before hitting GGG's 5-per-10s bucket
        let (w1, p1) = compute_ggg_rate_limit_wait(
            Some("5:10:60,15:60:300"),
            Some("4:10:0,4:60:0"),
            None,
        );
        assert!(w1 >= Duration::from_millis(1500) && w1 <= Duration::from_secs(4));
        assert!(p1.is_none());

        // Active penalty or Retry-After header respected cleanly (including long multi-minute bans!)
        let (w2, p2) = compute_ggg_rate_limit_wait(
            Some("5:10:60"),
            Some("5:10:42"),
            Some("45"),
        );
        assert_eq!(w2, Duration::from_secs(45));
        assert_eq!(p2, Some(45));

        let (w3, p3) = compute_ggg_rate_limit_wait(None, None, Some("460"));
        assert_eq!(w3, Duration::from_secs(460));
        assert_eq!(p3, Some(460));

        // Sliding-window bucket enforces 1-request safety headroom before hitting GGG's window cap.
        let mut bucket = TradeRateBucket::new(Duration::from_millis(100), vec![(5, 10)]);
        let t0 = Instant::now();
        for _ in 0..4 {
            bucket.record_hit(t0);
        }
        assert!(bucket.required_wait(t0 + Duration::from_millis(500)) >= Duration::from_secs(9));

        // Friendly errors NEVER leak raw JSON or Windows Winsock error codes!
        let e429 = format_friendly_trade_error(Some(429), Some(18), "{\"error\":{\"code\":3}}");
        assert!(e429.contains("rate limit") && e429.contains("18s"));
        assert!(!e429.contains("code\":3"));

        let e429_long = format_friendly_trade_error(Some(429), Some(460), "");
        assert!(e429_long.contains("7m 40s") && e429_long.contains("retrying early"));

        let e10060 = format_friendly_trade_error(
            None,
            None,
            "Network Error: A connection attempt failed... (os error 10060)",
        );
        assert!(e10060.contains("timed out") && e10060.contains("Retry"));
        assert!(!e10060.contains("10060"));
    }

    #[test]
    fn market_query_handoff_from_price_check_preserves_item_and_filters() {
        let mut stat_index = HashMap::new();
        stat_index.insert(
            "pseudo:+# total maximum life".to_string(),
            "pseudo.pseudo_total_life".to_string(),
        );
        stat_index.insert(
            "pseudo:+#% total to cold resistance".to_string(),
            "pseudo.pseudo_total_cold_resistance".to_string(),
        );

        // 1) Rare armour with active stat filters + iLvl -> searches Body Armour (Non-Unique) with stats, NOT random Rare name
        let raw_rare = "Item Class: Body Armours\nRarity: Rare\nHavoc Curtain\nWyrmscale Coat\n--------\nItem Level: 82\n--------\n+120 to maximum Life\n+33% to Cold Resistance";
        let rare_item = parse_poe2_item(raw_rare, None);
        let mut pc_rare = PriceCheckState::build(
            raw_rare.to_string(),
            rare_item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &stat_index,
        );
        pc_rare.filter_ilvl = true;
        pc_rare.status = MarketStatusFilter::Online;

        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            Some(80),
        );
        let q_rare = mq.apply_from_price_check(&pc_rare, &stat_index);
        assert!(q_rare.is_empty(), "Rare stat search should not put random rare name in search bar");
        assert_eq!(mq.category, MarketCategory::BodyArmour);
        assert_eq!(mq.rarity, MarketRarityFilter::NonUnique);
        assert_eq!(mq.min_ilvl, Some(82));
        assert_eq!(mq.status, MarketStatusFilter::Online);
        assert_eq!(mq.custom_stats.len(), 2);
        assert!(mq.custom_stats.iter().all(|s| s.enabled && s.min_value.is_some()));

        // 2) Base-only preset -> puts canonical base type in Market search bar
        pc_rare.apply_preset(FilterPreset::BaseOnly);
        let q_base = mq.apply_from_price_check(&pc_rare, &stat_index);
        assert_eq!(q_base, "Wyrmscale Coat");
        assert_eq!(mq.category, MarketCategory::BodyArmour);
        assert_eq!(mq.rarity, MarketRarityFilter::Any);
        assert!(mq.custom_stats.is_empty());

        // 3) Unique item -> searches exact Unique name + Unique rarity
        let raw_unique = "Item Class: Body Armours\nRarity: Unique\nPragmatism\nMaji Platemail\n--------\nItem Level: 75\n--------\n+17% to Chaos Resistance";
        let unique_item = parse_poe2_item(raw_unique, None);
        let pc_unique = PriceCheckState::build(
            raw_unique.to_string(),
            unique_item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &stat_index,
        );
        let q_unique = mq.apply_from_price_check(&pc_unique, &stat_index);
        assert_eq!(q_unique, "Pragmatism");
        assert_eq!(mq.rarity, MarketRarityFilter::Unique);
        assert_eq!(mq.category, MarketCategory::Any);

        // 4) Non-shield offhand (Focus) -> never misclassified as Shield
        let mut focus_item = parse_poe2_item(
            "Item Class: Foci\nRarity: Rare\nMind Ward\nSiphoning Focus\n--------\nItem Level: 80",
            None,
        );
        focus_item.slot = "Shield / Offhand".to_string();
        focus_item.base_type = Some("Siphoning Focus".to_string());
        let pc_focus = PriceCheckState::build(
            String::new(),
            focus_item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &stat_index,
        );
        let q_focus = mq.apply_from_price_check(&pc_focus, &stat_index);
        assert_eq!(q_focus, "Siphoning Focus");
        assert_eq!(mq.category, MarketCategory::Any);
    }

    #[test]
    fn unique_price_check_auto_enables_primary_rolls_uncorrupted_and_collapse() {
        let raw = "\
Item Class: Belts
Rarity: Unique
Ingenuity
Utility Belt
--------
Charm Slots: 2 (augmented)
--------
Item Level: 81
--------
20% of Flask Recovery applied Instantly (implicit)
--------
12% reduced Charm Charges gained
8% increased Charm Charges used
30% increased bonuses gained from left Equipped Ring
30% increased bonuses gained from right Equipped Ring";
        let item = parse_poe2_item(raw, None);
        let mut idx = HashMap::new();
        idx.insert(
            "implicit:#% of flask recovery applied instantly".to_string(),
            "implicit.stat_462041840".to_string(),
        );
        idx.insert(
            "implicit:has # charm slot".to_string(),
            "implicit.stat_1416292992".to_string(),
        );
        idx.insert(
            "explicit:#% increased charm charges gained".to_string(),
            "explicit.stat_3585532255".to_string(),
        );
        idx.insert(
            "explicit:#% reduced charm charges used".to_string(),
            "explicit.stat_1570770415".to_string(),
        );
        idx.insert(
            "explicit:#% increased bonuses gained from left equipped ring".to_string(),
            "explicit.stat_513747733".to_string(),
        );
        idx.insert(
            "explicit:#% increased bonuses gained from right equipped ring".to_string(),
            "explicit.stat_3885501357".to_string(),
        );

        let mut pc = PriceCheckState::build(
            raw.to_string(),
            item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &idx,
        );
        // Clean uncorrupted Unique must default to Uncorrupted Only (excludes bricked 1ex copies).
        assert_eq!(pc.corrupted_filter, CorruptedFilter::No);
        // All 6 mods (implicit flask, 2 inverted charm charge mods, 2 ring bonuses, + Charm Slots) must appear!
        assert_eq!(pc.stat_filters.len(), 6, "filters={:?}", pc.stat_filters);
        let gained = pc
            .stat_filters
            .iter()
            .find(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_3585532255"))
            .expect("inverted charm charges gained matched");
        assert_eq!(gained.rolled_value, -12.0);
        assert!(!gained.enabled);
        let used = pc
            .stat_filters
            .iter()
            .find(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_1570770415"))
            .expect("inverted charm charges used matched");
        assert_eq!(used.rolled_value, -8.0);
        assert!(!used.enabled);

        // Must auto-enable exact primary explicit rolls (30% left, 30% right, 2 Charm Slots) and skip drawbacks/implicit!
        let enabled: Vec<&TradeStatFilter> =
            pc.stat_filters.iter().filter(|f| f.enabled).collect();
        assert_eq!(enabled.len(), 3, "enabled={enabled:?}");
        assert!(enabled.iter().any(|f| f.min_value == Some(30.0)));
        assert!(enabled.iter().any(|f| f.min_value == Some(2.0)));

        let q = build_trade2_query_json(&pc);
        assert_eq!(
            q.pointer("/query/filters/misc_filters/filters/corrupted/option")
                .and_then(|v| v.as_str()),
            Some("false")
        );
        assert_eq!(
            q.pointer("/query/filters/trade_filters/filters/collapse/option")
                .and_then(|v| v.as_str()),
            Some("true")
        );
        assert!(
            q.pointer("/query/filters/trade_filters/filters/price")
                .is_none()
        );
        pc.cycle_price_currency();
        assert_eq!(pc.price_currency, "divine");
        let q_div = build_trade2_query_json(&pc);
        assert_eq!(
            q_div
                .pointer("/query/filters/trade_filters/filters/price/option")
                .and_then(|v| v.as_str()),
            Some("divine")
        );

        // Market Search with item catalog resolves exact Unique name ("ingenuity" -> name: "Ingenuity")
        let mut cat = ItemCatalog::default();
        cat.uniques_lower
            .insert("ingenuity".to_string(), "Ingenuity".to_string());
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
        );
        mq.name_query = "ingenuity".to_string();
        let mjson = build_market_search_json_with_catalog(&mq, &idx, Some(&cat));
        assert_eq!(
            mjson.pointer("/query/name").and_then(|v| v.as_str()),
            Some("Ingenuity")
        );
        assert!(mjson.pointer("/query/term").is_none());
        assert_eq!(
            mjson
                .pointer("/query/filters/trade_filters/filters/collapse/option")
                .and_then(|v| v.as_str()),
            Some("true")
        );
        assert!(
            mjson
                .pointer("/query/filters/trade_filters/filters/price")
                .is_none(),
            "default Any currency with no max must omit price filter"
        );

        // Selecting Divine currency without a max budget must filter strictly to Divine listings
        mq.max_price_currency = "divine".to_string();
        let mjson_div = build_market_search_json_with_catalog(&mq, &idx, Some(&cat));
        assert_eq!(
            mjson_div
                .pointer("/query/filters/trade_filters/filters/price/option")
                .and_then(|v| v.as_str()),
            Some("divine")
        );
        assert!(
            mjson_div
                .pointer("/query/filters/trade_filters/filters/price/max")
                .is_none()
        );

        // Early Ctrl+D before stat_index loads must recover Unique roll filters once hydrated
        let empty_idx = HashMap::new();
        let mut early_pc = PriceCheckState::build(
            raw.to_string(),
            parse_poe2_item(raw, None),
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &empty_idx,
        );
        assert!(early_pc.stat_filters.iter().all(|f| !f.enabled));
        assert!(early_pc.hydrate_missing_stat_ids(&idx));
        let hydrated_enabled: Vec<&TradeStatFilter> =
            early_pc.stat_filters.iter().filter(|f| f.enabled).collect();
        assert_eq!(hydrated_enabled.len(), 3);
        assert!(hydrated_enabled.iter().any(|f| f.min_value == Some(30.0)));
    }

    #[test]
    fn classifies_hideout_fetch_and_whisper_protocol_edge_cases() {
        // 1) Authenticated fetch with hideout_token -> Ok(token)
        let ok_fetch = r#"{"result":[{"id":"abc","listing":{"fee":9500,"hideout_token":"jwt.tok.123"}}]}"#;
        assert_eq!(
            classify_authenticated_fetch_hideout_token(ok_fetch, "abc"),
            Ok(Ok("jwt.tok.123".to_string()))
        );

        // 2) Authenticated fetch where GGG ignored an expired POESESSID (fee present, hideout_token absent) -> SessionExpired!
        let lapsed_fetch = r#"{"result":[{"id":"abc","listing":{"fee":9500}}]}"#;
        assert!(matches!(
            classify_authenticated_fetch_hideout_token(lapsed_fetch, "abc"),
            Ok(Err(HideoutTravelOutcome::SessionExpired(_)))
        ));

        // 3) Null / bought listing -> ItemGone
        let gone_fetch = r#"{"result":[null]}"#;
        assert!(matches!(
            classify_authenticated_fetch_hideout_token(gone_fetch, "abc"),
            Ok(Err(HideoutTravelOutcome::ItemGone(_)))
        ));

        // 4) Whisper HTTP 200 {"success": true} -> Teleported
        assert!(matches!(
            classify_whisper_http_result(200, r#"{"success":true}"#, None, false, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::Teleported(_))
        ));

        // 5) Whisper HTTP 200 {"success": false} on 1st click -> InDemand; on 2nd click (continue:true) -> ItemGone
        assert!(matches!(
            classify_whisper_http_result(200, r#"{"success":false}"#, None, false, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::InDemand { ref listing_id, .. }) if listing_id == "abc"
        ));
        assert!(matches!(
            classify_whisper_http_result(200, r#"{"success":false}"#, None, true, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::ItemGone(_))
        ));

        // 6) GGG JSON 401/403 -> SessionExpired, whereas Cloudflare HTML 403 preserves session!
        assert!(matches!(
            classify_whisper_http_result(401, r#"{"error":{"code":8,"message":"Unauthorized"}}"#, None, false, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::SessionExpired(_))
        ));
        assert!(matches!(
            classify_whisper_http_result(403, r#"{"error":{"code":6,"message":"Forbidden"}}"#, None, false, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::SessionExpired(_))
        ));
        assert!(
            classify_whisper_http_result(403, "<!DOCTYPE html><title>Just a moment...</title>", None, false, "abc", "Exile", "Ingenuity").is_err(),
            "Cloudflare HTML 403 must return transient Err rather than wiping saved session"
        );

        // 7) HTTP 400 with actionable GGG game-client message surfaces directly instead of ItemGone
        let not_in_game = classify_whisper_http_result(
            400,
            r#"{"error":{"code":6,"message":"You must be logged in to the game to use this feature"}}"#,
            None,
            false,
            "abc",
            "Exile",
            "Ingenuity",
        );
        assert_eq!(
            not_in_game.err().as_deref(),
            Some("You must be logged in to the game to use this feature")
        );
        assert!(matches!(
            classify_whisper_http_result(
                404,
                r#"{"error":{"code":1,"message":"Resource not found; item is no longer available"}}"#,
                None,
                false,
                "abc",
                "Exile",
                "Ingenuity"
            ),
            Ok(HideoutTravelOutcome::ItemGone(_))
        ));

        // 8) Single-listing lookup expands short display currency tags back into Trade2 API IDs
        assert_eq!(expand_trade_currency("ex"), "exalted");
        assert_eq!(expand_trade_currency("div"), "divine");
        assert_eq!(expand_trade_currency("c"), "chaos");
        assert_eq!(expand_trade_currency("mir"), "mirror");
        assert_eq!(expand_trade_currency("exalted"), "exalted");

        let unique_target = HideoutTravelTarget {
            listing_id: "id_unique".into(),
            query_id: "q1".into(),
            league: "Conquerors of Wraeclast".into(),
            seller_account: "Exile#7756".into(),
            seller_ign: "Exile".into(),
            item_name: "Ingenuity — Utility Belt".into(),
            base_type: "Utility Belt".into(),
            rarity: "Unique".into(),
            item_level: 82,
            price_amount: 5.0,
            price_currency: "div".into(),
            fallback_token: None,
        };
        let uq = build_single_listing_lookup_json(&unique_target);
        assert_eq!(uq.pointer("/query/type").and_then(|v| v.as_str()), Some("Utility Belt"));
        assert_eq!(uq.pointer("/query/name").and_then(|v| v.as_str()), Some("Ingenuity"));
        assert_eq!(
            uq.pointer("/query/filters/trade_filters/filters/account/input").and_then(|v| v.as_str()),
            Some("Exile#7756")
        );
        assert_eq!(
            uq.pointer("/query/filters/trade_filters/filters/price/option").and_then(|v| v.as_str()),
            Some("divine")
        );
        assert_eq!(
            uq.pointer("/query/filters/type_filters/filters/ilvl/min").and_then(|v| v.as_u64()),
            Some(82)
        );

        let rare_target = HideoutTravelTarget {
            rarity: "Rare".into(),
            item_name: "Havoc Curtain — Wyrmscale Coat".into(),
            base_type: "Wyrmscale Coat".into(),
            price_currency: "ex".into(),
            ..unique_target
        };
        let rq = build_single_listing_lookup_json(&rare_target);
        assert!(rq.pointer("/query/name").is_none(), "Rare single-listing lookup must not send random rare name");
        assert_eq!(
            rq.pointer("/query/filters/trade_filters/filters/price/option").and_then(|v| v.as_str()),
            Some("exalted")
        );
    }

    #[test]
    fn market_sort_core_keys_use_verified_trade2_names() {
        let idx = HashMap::new();
        let cases: &[(MarketSort, &str, &str)] = &[
            (MarketSort::PriceAsc, "price", "asc"),
            (MarketSort::PriceDesc, "price", "desc"),
            (MarketSort::Newest, "indexed", "desc"),
            (MarketSort::DpsDesc, "dps", "desc"),
            (MarketSort::PdpsDesc, "pdps", "desc"),
            (MarketSort::EdpsDesc, "edps", "desc"),
            (MarketSort::ArmourDesc, "ar", "desc"),
            (MarketSort::EvasionDesc, "ev", "desc"),
            (MarketSort::EsDesc, "es", "desc"),
            (MarketSort::IlvlDesc, "ilvl", "desc"),
        ];
        for (sort, expected_key, expected_dir) in cases {
            let mut mq = MarketSearchQuery::default_for(
                "Conquerors of Wraeclast".into(),
                "exalted".into(),
                None,
            );
            mq.sort = sort.clone();
            let body = build_market_search_json(&mq, &idx);
            let sort_obj = body.get("sort").and_then(|v| v.as_object()).unwrap();
            assert_eq!(sort_obj.len(), 1, "sort={sort:?}");
            assert_eq!(
                sort_obj.get(*expected_key).and_then(|v| v.as_str()),
                Some(*expected_dir),
                "expected {expected_key}:{expected_dir} for {sort:?}, got {sort_obj:?}"
            );
            // Must never emit invalid Trade2 keys `"armour"` or `"evasion"`
            assert!(sort_obj.get("armour").is_none());
            assert!(sort_obj.get("evasion").is_none());
        }
    }

    #[test]
    fn market_sort_single_stat_injects_or_preserves_and_filters() {
        let idx = HashMap::new();
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
        );
        mq.sort = MarketSort::StatDesc {
            stat_id: "pseudo.pseudo_total_strength".into(),
            label: "+# total to Strength".into(),
            short_label: "Str".into(),
        };
        let body = build_market_search_json(&mq, &idx);
        assert_eq!(
            body.pointer("/sort/stat.pseudo.pseudo_total_strength")
                .and_then(|v| v.as_str()),
            Some("desc")
        );
        let and_filters = body
            .pointer("/query/stats/0/filters")
            .and_then(|v| v.as_array())
            .unwrap();
        assert_eq!(and_filters.len(), 1);
        assert_eq!(
            and_filters[0].get("id").and_then(|v| v.as_str()),
            Some("pseudo.pseudo_total_strength")
        );
        assert_eq!(
            and_filters[0].get("value").and_then(|v| v.as_object()).map(|o| o.len()),
            Some(0)
        );

        // When the stat is ALREADY filtered by the user, keep their min/max and never duplicate it!
        mq.custom_stats.push(MarketStatEntry {
            trade_stat_id: "pseudo.pseudo_total_strength".into(),
            group: "PSEUDO".into(),
            label: "+# total to Strength".into(),
            min_value: Some(30.0),
            max_value: Some(60.0),
            enabled: true,
        });
        mq.sort = MarketSort::StatAsc {
            stat_id: "pseudo.pseudo_total_strength".into(),
            label: "+# total to Strength".into(),
            short_label: "Str".into(),
        };
        let body_asc = build_market_search_json(&mq, &idx);
        assert_eq!(
            body_asc
                .pointer("/sort/stat.pseudo.pseudo_total_strength")
                .and_then(|v| v.as_str()),
            Some("asc")
        );
        let and_filters2 = body_asc
            .pointer("/query/stats/0/filters")
            .and_then(|v| v.as_array())
            .unwrap();
        assert_eq!(and_filters2.len(), 1);
        assert_eq!(
            and_filters2[0].pointer("/value/min").and_then(|v| v.as_f64()),
            Some(30.0)
        );
        assert_eq!(
            and_filters2[0].pointer("/value/max").and_then(|v| v.as_f64()),
            Some(60.0)
        );
    }

    #[test]
    fn market_sort_weighted_combo_emits_server_weight_and_anonymous_hybrid() {
        let idx = HashMap::new();
        let str_w = SortStatWeight::new("pseudo.pseudo_total_strength", "+# total to Strength", 1.0);
        let fire_w = SortStatWeight::new(
            "pseudo.pseudo_total_fire_resistance",
            "+#% total to Fire Resistance",
            2.0,
        );
        let cold_w = SortStatWeight::new(
            "pseudo.pseudo_total_cold_resistance",
            "+#% total to Cold Resistance",
            1.0,
        );

        // 1) Official server-side weighted mode WITH existing `and` min/max filters:
        //    must keep `and` at index 0 untouched, append `weight` at index 1, and sort `statgroup.1: desc`!
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
        );
        mq.custom_stats.push(MarketStatEntry {
            trade_stat_id: "pseudo.pseudo_total_life".into(),
            group: "PSEUDO".into(),
            label: "+# total maximum Life".into(),
            min_value: Some(80.0),
            max_value: None,
            enabled: true,
        });
        mq.sort = MarketSort::WeightedCombo {
            entries: vec![str_w.clone(), fire_w.clone()],
        };

        let weighted = build_market_search_json_with_options(&mq, &idx, None, true);
        assert_eq!(
            weighted.pointer("/query/stats/0/type").and_then(|v| v.as_str()),
            Some("and")
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/0/filters/0/id")
                .and_then(|v| v.as_str()),
            Some("pseudo.pseudo_total_life")
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/0/filters/0/value/min")
                .and_then(|v| v.as_f64()),
            Some(80.0)
        );
        assert_eq!(
            weighted.pointer("/query/stats/1/type").and_then(|v| v.as_str()),
            Some("weight")
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/1/value/min")
                .and_then(|v| v.as_u64()),
            Some(1)
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/1/filters/0/id")
                .and_then(|v| v.as_str()),
            Some("pseudo.pseudo_total_strength")
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/1/filters/0/value/weight")
                .and_then(|v| v.as_f64()),
            Some(1.0)
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/1/filters/1/value/weight")
                .and_then(|v| v.as_f64()),
            Some(2.0)
        );
        assert_eq!(
            weighted.pointer("/sort/statgroup.1").and_then(|v| v.as_str()),
            Some("desc")
        );

        // 2) Server-side weighted mode WITHOUT existing `and` filters still indexes cleanly at statgroup.1
        let mut mq_no_and = mq.clone();
        mq_no_and.custom_stats.clear();
        let weighted_empty_and =
            build_market_search_json_with_options(&mq_no_and, &idx, None, true);
        assert_eq!(
            weighted_empty_and
                .pointer("/query/stats/0/filters")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(0)
        );
        assert_eq!(
            weighted_empty_and
                .pointer("/query/stats/1/type")
                .and_then(|v| v.as_str()),
            Some("weight")
        );
        assert_eq!(
            weighted_empty_and
                .pointer("/sort/statgroup.1")
                .and_then(|v| v.as_str()),
            Some("desc")
        );

        // 3) Default anonymous-safe mode (2-stat combo): NEVER emits `type: weight`, injects missing
        //    combo stats into `and` without clobbering existing filters, and sorts by highest-weight stat!
        mq.custom_stats.push(MarketStatEntry {
            trade_stat_id: "pseudo.pseudo_total_fire_resistance".into(),
            group: "PSEUDO".into(),
            label: "+#% total to Fire Resistance".into(),
            min_value: Some(25.0),
            max_value: None,
            enabled: true,
        });
        let anon_two = build_market_search_json(&mq, &idx);
        assert_eq!(
            anon_two
                .pointer("/query/stats")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(1)
        );
        let anon_filters = anon_two
            .pointer("/query/stats/0/filters")
            .and_then(|v| v.as_array())
            .unwrap();
        // Life >= 80, Fire Res >= 25 (preserved!), Strength {} (injected!)
        assert_eq!(anon_filters.len(), 3);
        assert!(anon_filters.iter().any(|f| {
            f.get("id").and_then(|v| v.as_str()) == Some("pseudo.pseudo_total_fire_resistance")
                && f.pointer("/value/min").and_then(|v| v.as_f64()) == Some(25.0)
        }));
        assert!(anon_filters.iter().any(|f| {
            f.get("id").and_then(|v| v.as_str()) == Some("pseudo.pseudo_total_strength")
        }));
        // Fire has weight 2.0 > Str 1.0 -> sorts by Fire Res descending!
        assert_eq!(
            anon_two
                .pointer("/sort/stat.pseudo.pseudo_total_fire_resistance")
                .and_then(|v| v.as_str()),
            Some("desc")
        );

        // 4) Default anonymous-safe mode (3-stat combo): keeps `and` at 0, appends `count` (min: 2) at 1!
        mq.sort = MarketSort::WeightedCombo {
            entries: vec![str_w, fire_w, cold_w],
        };
        let anon_three = build_market_search_json(&mq, &idx);
        assert_eq!(
            anon_three.pointer("/query/stats/0/type").and_then(|v| v.as_str()),
            Some("and")
        );
        assert_eq!(
            anon_three.pointer("/query/stats/1/type").and_then(|v| v.as_str()),
            Some("count")
        );
        assert_eq!(
            anon_three
                .pointer("/query/stats/1/value/min")
                .and_then(|v| v.as_u64()),
            Some(2)
        );
        assert_eq!(
            anon_three
                .pointer("/query/stats/1/filters")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(3)
        );
        assert_eq!(
            anon_three
                .pointer("/sort/stat.pseudo.pseudo_total_fire_resistance")
                .and_then(|v| v.as_str()),
            Some("desc")
        );
    }

    #[test]
    fn market_sort_presets_labels_shorthands_and_error_formatting() {
        let mut idx = HashMap::new();
        idx.insert(
            "pseudo:+# total to strength".into(),
            "pseudo.pseudo_total_strength".into(),
        );
        idx.insert(
            "pseudo:+#% total to fire resistance".into(),
            "pseudo.pseudo_total_fire_resistance".into(),
        );
        idx.insert(
            "pseudo:+#% total elemental resistance".into(),
            "pseudo.pseudo_total_elemental_resistance".into(),
        );
        idx.insert(
            "pseudo:+# total maximum life".into(),
            "pseudo.pseudo_total_life".into(),
        );
        idx.insert(
            "pseudo:+# total attributes".into(),
            "pseudo.pseudo_total_attributes".into(),
        );
        idx.insert(
            "explicit:#% increased movement speed".into(),
            "explicit.stat_2250533757".into(),
        );

        // Shorthand queries in search_stat_index work seamlessly
        let str_hits = search_stat_index(&idx, "str", 5);
        assert_eq!(
            str_hits.first().map(|h| h.0.as_str()),
            Some("pseudo.pseudo_total_strength")
        );
        let fire_hits = search_stat_index(&idx, "fire res", 5);
        assert_eq!(
            fire_hits.first().map(|h| h.0.as_str()),
            Some("pseudo.pseudo_total_fire_resistance")
        );
        let ele_hits = search_stat_index(&idx, "ele res", 5);
        assert_eq!(
            ele_hits.first().map(|h| h.0.as_str()),
            Some("pseudo.pseudo_total_elemental_resistance")
        );
        let ms_hits = search_stat_index(&idx, "ms", 5);
        assert_eq!(
            ms_hits.first().map(|h| h.0.as_str()),
            Some("explicit.stat_2250533757")
        );

        // Presets resolve cleanly both WITH stat_index and with an empty stat_index
        let empty = HashMap::new();
        for preset in MarketSortPreset::ALL {
            let s1 = resolve_sort_preset(*preset, &idx);
            let s2 = resolve_sort_preset(*preset, &empty);
            assert_eq!(s1, s2);
            assert!(s1.is_custom_or_combo());
        }
        let str_fire = resolve_sort_preset(MarketSortPreset::StrFireRes, &idx);
        assert_eq!(str_fire.short_button_label(), "Sort: Str + Fire ↓ ▾");
        assert_eq!(str_fire.combo_entries().len(), 2);

        // ComboValueDesc emits price: asc + stat filters and allows 0-API-call local toggle!
        let val_same = MarketSort::ComboValueDesc {
            entries: str_fire.combo_entries().to_vec(),
        };
        assert!(val_same.can_resort_locally_from(&str_fire));
        assert!(str_fire.can_resort_locally_from(&val_same));
        assert!(MarketSort::ComboValueDesc { entries: vec![] }
            .can_resort_locally_from(&MarketSort::PriceAsc));
        assert!(!val_same.can_resort_locally_from(&MarketSort::PriceAsc));
        assert!(!MarketSort::PriceDesc.can_resort_locally_from(&MarketSort::PriceAsc));

        // Single-stat <-> 1-entry ComboValueDesc with same stat_id must also re-sort locally (0 API calls)!
        let stat_str_desc = MarketSort::StatDesc {
            stat_id: "pseudo.pseudo_total_strength".into(),
            label: "+# total to Strength".into(),
            short_label: "Str".into(),
        };
        let stat_str_asc = MarketSort::StatAsc {
            stat_id: "pseudo.pseudo_total_strength".into(),
            label: "+# total to Strength".into(),
            short_label: "Str".into(),
        };
        let val_str_only = MarketSort::ComboValueDesc {
            entries: vec![SortStatWeight::new(
                "pseudo.pseudo_total_strength",
                "+# total to Strength",
                1.0,
            )],
        };
        let val_fire_only = MarketSort::ComboValueDesc {
            entries: vec![SortStatWeight::new(
                "pseudo.pseudo_total_fire_resistance",
                "+#% total to Fire Resistance",
                1.0,
            )],
        };
        assert!(val_str_only.can_resort_locally_from(&stat_str_desc));
        assert!(stat_str_desc.can_resort_locally_from(&val_str_only));
        assert!(val_str_only.can_resort_locally_from(&stat_str_asc));
        assert!(stat_str_asc.can_resort_locally_from(&val_str_only));
        assert!(!val_fire_only.can_resort_locally_from(&stat_str_desc));
        assert!(!val_same.can_resort_locally_from(&stat_str_desc));
        assert!(!stat_str_asc.can_resort_locally_from(&stat_str_desc));

        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
        );
        mq.sort = val_same;
        let val_json = build_market_search_json(&mq, &idx);
        assert_eq!(
            val_json.pointer("/sort/price").and_then(|v| v.as_str()),
            Some("asc")
        );
        assert_eq!(
            val_json
                .pointer("/query/stats/0/filters")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(2)
        );
        mq.reset_filters();
        assert_eq!(mq.sort, MarketSort::PriceAsc);

        // Weight cycling & short labels
        let mut w = SortStatWeight::new("pseudo.pseudo_total_strength", "+# total to Strength", 1.0);
        assert_eq!(w.short_label, "Str");
        assert_eq!(w.weight_label(), "1x");
        w.cycle_weight();
        assert_eq!(w.weight_label(), "2x");
        w.cycle_weight();
        assert_eq!(w.weight_label(), "3x");
        w.cycle_weight();
        assert_eq!(w.weight_label(), "1x");

        // HTTP 400 too-complex friendly error never leaks raw JSON
        let friendly = format_friendly_trade_error(
            Some(400),
            None,
            r#"{"error":{"code":2,"message":"Query is too complex. Please reduce the amount of filters used."}}"#,
        );
        assert!(friendly.contains("too many combined filters"));
        assert!(!friendly.contains("code\":2"));
    }

    #[test]
    fn fetch_entry_extracts_stat_values_pseudo_totals_badges_and_value_ranking() {
        // 1) Rich PoE2 object-style mods with `"hash": "stat.<domain>.stat_<n>"`, hybrid attributes,
        //    dual/all resists, fractured mod, and `Adds X to Y` range average!
        let rich_entry = json!({
            "id": "item_rich",
            "listing": {
                "indexed": "2026-12-23T01:00:00Z",
                "price": { "amount": 30, "currency": "exalted" },
                "account": { "name": "Crafter#1", "lastCharacterName": "Crafter", "online": {} }
            },
            "item": {
                "name": "Titan Band",
                "baseType": "Ruby Ring",
                "rarity": "Rare",
                "ilvl": 82,
                "implicitMods": [
                    {
                        "description": "+20% to [Fire] Resistance",
                        "hash": "stat.implicit.stat_3372524247"
                    }
                ],
                "explicitMods": [
                    {
                        "description": "+25 to [Strength]",
                        "hash": "stat.explicit.stat_4080418644",
                        "domain": "fractured",
                        "flags": { "fractured": true }
                    },
                    {
                        "description": "+10 to [Strength] and [Dexterity]",
                        "hash": "stat.explicit.stat_538848803"
                    },
                    {
                        "description": "+8 to all Attributes",
                        "hash": "stat.explicit.stat_1379411836"
                    },
                    {
                        "description": "+15% to [Fire] and [Cold] Resistances",
                        "hash": "stat.explicit.stat_2915988346"
                    },
                    {
                        "description": "+10% to all Elemental Resistances",
                        "hash": "stat.explicit.stat_2901986750"
                    },
                    {
                        "description": "+50 to maximum [Life]",
                        "hash": "stat.explicit.stat_3299347043"
                    },
                    {
                        "description": "Adds 14 to 28 [Fire] Damage to Attacks",
                        "hash": "stat.explicit.stat_1573130764"
                    }
                ]
            }
        });
        let rich = parse_trade2_fetch_entry(&rich_entry, 300.0, 25.0).unwrap();
        assert_eq!(
            rich.implicit_mods[0].stat_id.as_deref(),
            Some("implicit.stat_3372524247")
        );
        // Str = 25 + 10 + 8 = 43; Dex = 10 + 8 = 18; Int = 8; Total Attrs = 69
        assert_eq!(rich.stat_value("pseudo.pseudo_total_strength"), Some(43.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_dexterity"), Some(18.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_intelligence"), Some(8.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_attributes"), Some(69.0));
        // Fire = 20 (imp) + 15 (F+C) + 10 (All) = 45; Cold = 15 + 10 = 25; Light = 10; Ele = 80
        assert_eq!(rich.stat_value("pseudo.pseudo_total_fire_resistance"), Some(45.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_cold_resistance"), Some(25.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_lightning_resistance"), Some(10.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_elemental_resistance"), Some(80.0));
        // Total Life = 50 flat + 2 * 43 Str = 136
        assert_eq!(rich.stat_value("pseudo.pseudo_total_life"), Some(136.0));
        // Adds 14 to 28 -> average 21.0
        assert_eq!(rich.stat_value("explicit.stat_1573130764"), Some(21.0));

        // 2) String-array mods with `extended.hashes` fallback (legacy/string shape)
        let string_entry = json!({
            "id": "item_whale",
            "listing": {
                "indexed": "2026-12-23T00:00:00Z",
                "price": { "amount": 5, "currency": "divine" },
                "account": { "name": "Whale#2", "lastCharacterName": "Whale", "online": {} }
            },
            "item": {
                "name": "Goliath Band",
                "baseType": "Iron Ring",
                "rarity": "Rare",
                "ilvl": 84,
                "explicitMods": [
                    "+55 to Strength",
                    "+45% to Fire Resistance"
                ],
                "extended": {
                    "hashes": {
                        "explicit": [
                            ["explicit.stat_4080418644", [0]],
                            ["explicit.stat_3372524247", [1]]
                        ]
                    }
                }
            }
        });
        let whale = parse_trade2_fetch_entry(&string_entry, 300.0, 25.0).unwrap();
        assert_eq!(whale.stat_value("pseudo.pseudo_total_strength"), Some(55.0));
        assert_eq!(whale.stat_value("pseudo.pseudo_total_fire_resistance"), Some(45.0));

        // 3) Synthetic listing with empty `stat_values` falls back cleanly via `to_parsed_item()`
        let mut synthetic = whale.clone();
        synthetic.id = "item_synth".into();
        synthetic.stat_values.clear();
        assert_eq!(synthetic.stat_value("pseudo.pseudo_total_strength"), Some(55.0));
        assert_eq!(
            synthetic.stat_value("pseudo.pseudo_total_fire_resistance"),
            Some(45.0)
        );

        // 4) WeightedCombo vs ComboValueDesc local ranking + badge readouts!
        //    `rich`: Str 43 + Fire 45 = Score 88 @ 30 ex (0.10 div) -> 880/div!
        //    `whale`: Str 55 + Fire 45 = Score 100 @ 5.00 div -> 20/div!
        let combo = resolve_sort_preset(MarketSortPreset::StrFireRes, &HashMap::new());
        let badge_rich = rich.sort_badge(&combo, &[]).unwrap();
        assert_eq!(badge_rich.headline, "Score 88");
        assert_eq!(badge_rich.inline_row_text(), "Score 88 · Str 43 · Fire 45");
        assert!(!badge_rich.is_value_metric);

        let mut list = vec![rich.clone(), whale.clone()];
        sort_market_listings_locally(&mut list, &combo, &[]);
        assert_eq!(list[0].id, "item_whale", "WeightedCombo puts Score 100 ahead of Score 88");
        assert_eq!(list[1].id, "item_rich");

        let value_sort = MarketSort::ComboValueDesc {
            entries: combo.combo_entries().to_vec(),
        };
        let val_badge = rich.sort_badge(&value_sort, &[]).unwrap();
        assert!(val_badge.is_value_metric);
        assert_eq!(val_badge.headline, "880/div");
        assert_eq!(val_badge.inline_row_text(), "880/div · Str 43 · Fire 45");
        assert_eq!(
            val_badge.compact_row_text().as_deref(),
            Some("880/div (43/45)"),
            "value metric compact mode must use `/` rather than `+`"
        );
        assert_eq!(
            val_badge.inspector_detail_text().as_deref(),
            Some("·  Str 43  ·  Fire Res 45")
        );

        // 4b) Boosted 2x weight must surface clearly (`×2`) across inline, compact, and inspector readouts!
        //     `rich`: Str 43×1 + Fire 45×2 = 133 @ 0.10 div -> 1.3k/div
        let weighted_2x = MarketSort::WeightedCombo {
            entries: vec![
                SortStatWeight::new("pseudo.pseudo_total_strength", "+# total to Strength", 1.0),
                SortStatWeight::new(
                    "pseudo.pseudo_total_fire_resistance",
                    "+#% total to Fire Resistance",
                    2.0,
                ),
            ],
        };
        let badge_2x = rich.sort_badge(&weighted_2x, &[]).unwrap();
        assert_eq!(badge_2x.headline, "Score 133");
        assert_eq!(badge_2x.breakdown_weights, vec![1.0, 2.0]);
        assert_eq!(badge_2x.inline_row_text(), "Score 133 · Str 43 · Fire 45×2");
        assert_eq!(
            badge_2x.compact_row_text().as_deref(),
            Some("Score 133 (43+45×2)")
        );
        assert_eq!(
            badge_2x.inspector_detail_text().as_deref(),
            Some("·  Str 43  ·  Fire Res 45×2")
        );

        let val_2x = MarketSort::ComboValueDesc {
            entries: weighted_2x.combo_entries().to_vec(),
        };
        let val_badge_2x = rich.sort_badge(&val_2x, &[]).unwrap();
        assert_eq!(val_badge_2x.headline, "1.3k/div");
        assert_eq!(val_badge_2x.inline_row_text(), "1.3k/div · Str 43 · Fire 45×2");
        assert_eq!(
            val_badge_2x.compact_row_text().as_deref(),
            Some("1.3k/div (43/45×2)")
        );
        assert_eq!(
            val_badge_2x.inspector_detail_text().as_deref(),
            Some("·  Str 43  ·  Fire Res 45×2")
        );

        sort_market_listings_locally(&mut list, &value_sort, &[]);
        assert_eq!(
            list[0].id, "item_rich",
            "Best Value puts 880/div bargain ahead of 20/div expensive item!"
        );
        assert_eq!(list[1].id, "item_whale");

        // 5) Best Value with empty entries falls back cleanly to active custom_stats or DPS/Defence!
        let custom_filters = vec![MarketStatEntry {
            trade_stat_id: "pseudo.pseudo_total_fire_resistance".into(),
            group: "PSEUDO".into(),
            label: "+#% total to Fire Resistance".into(),
            min_value: Some(20.0),
            max_value: None,
            enabled: true,
        }];
        let auto_val = MarketSort::ComboValueDesc { entries: vec![] };
        let auto_badge = rich.sort_badge(&auto_val, &custom_filters).unwrap();
        assert_eq!(auto_badge.headline, "450/div");
        assert!(auto_badge.is_value_metric);
    }

    #[test]
    fn market_status_filter_all_five_modes_queries_transfer_and_live_parser_fixes() {
        // 1) Official PoE2 Trade2 status order, defaults, option round-trips, labels, and 5-way cycle
        assert_eq!(MarketStatusFilter::default(), MarketStatusFilter::Available);
        assert_eq!(
            MarketStatusFilter::ALL,
            [
                MarketStatusFilter::Available,
                MarketStatusFilter::InstantBuyout,
                MarketStatusFilter::OnlineLeague,
                MarketStatusFilter::Online,
                MarketStatusFilter::Any,
            ]
        );

        let expected = [
            (
                MarketStatusFilter::Available,
                "available",
                "Instant Buyout and In Person",
                "Merchant tabs + online in-person sellers",
                "Buyout + In Person ▾",
                "Buyout + Online ▾",
                "Buyout + In Person",
                MarketStatusFilter::InstantBuyout,
            ),
            (
                MarketStatusFilter::InstantBuyout,
                "securable",
                "Instant Buyout",
                "Merchant tabs only (buy anytime, even offline)",
                "Instant Buyout ▾",
                "Instant Buyout ▾",
                "Instant Buyout",
                MarketStatusFilter::OnlineLeague,
            ),
            (
                MarketStatusFilter::OnlineLeague,
                "onlineleague",
                "In Person (Online in League)",
                "Whisper sellers online in this league",
                "Online in League ▾",
                "In League ▾",
                "Online in League",
                MarketStatusFilter::Online,
            ),
            (
                MarketStatusFilter::Online,
                "online",
                "In Person (Online)",
                "Whisper sellers online in any league",
                "In Person (Online) ▾",
                "In Person ▾",
                "In Person (Online)",
                MarketStatusFilter::Any,
            ),
            (
                MarketStatusFilter::Any,
                "any",
                "Any",
                "All listings, including offline sellers",
                "Any Status ▾",
                "Any Status ▾",
                "Any Status",
                MarketStatusFilter::Available,
            ),
        ];

        for (mode, opt, official, desc, btn, compact, lbl, next_mode) in expected {
            assert_eq!(mode.trade2_option(), opt);
            assert_eq!(MarketStatusFilter::from_trade2_option(opt), Some(mode));
            assert_eq!(
                MarketStatusFilter::from_trade2_option(&format!("  {}  ", opt.to_ascii_uppercase())),
                Some(mode)
            );
            assert_eq!(mode.official_label(), official);
            assert_eq!(mode.description(), desc);
            assert_eq!(mode.button_label(), btn);
            assert_eq!(mode.compact_button_label(), compact);
            assert_eq!(mode.label(), lbl);
            assert_eq!(mode.cycle(), next_mode);

            let serialized = serde_json::to_string(&mode).unwrap();
            let roundtrip: MarketStatusFilter = serde_json::from_str(&serialized).unwrap();
            assert_eq!(roundtrip, mode);
        }
        assert_eq!(MarketStatusFilter::from_trade2_option("unknown"), None);
        assert_eq!(MarketStatusFilter::from_trade2_option(""), None);

        // 2) All 5 modes emit exact Trade2 `query.status.option` in Price Check, Market Search,
        //    and transfer losslessly via `apply_from_price_check`.
        let raw_item = "Item Class: Belts\nRarity: Unique\nIngenuity\nUtility Belt\n--------\nItem Level: 80";
        let parsed = parse_poe2_item(raw_item, None);
        let stat_index = HashMap::new();
        let mut pc = PriceCheckState::build(
            raw_item.to_string(),
            parsed,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &stat_index,
        );
        assert_eq!(pc.status, MarketStatusFilter::Available);

        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            Some(80),
        );
        for mode in MarketStatusFilter::ALL {
            pc.status = mode;
            let pc_json = build_trade2_query_json(&pc);
            assert_eq!(
                pc_json.pointer("/query/status/option").and_then(|v| v.as_str()),
                Some(mode.trade2_option())
            );

            mq.apply_from_price_check(&pc, &stat_index);
            assert_eq!(mq.status, mode);

            let mq_json = build_market_search_json(&mq, &stat_index);
            assert_eq!(
                mq_json.pointer("/query/status/option").and_then(|v| v.as_str()),
                Some(mode.trade2_option())
            );
        }

        // 3) Live GGG API parser bug fixes:
        //    - `"online": false` must parse as offline (`false`), not `true`.
        //    - `"method": "psapi"` without `fee`/`hideout_token` must NOT set `instant_buyout = true`.
        let offline_in_person = json!({
            "id": "inperson_offline_1",
            "listing": {
                "method": "psapi",
                "fee": null,
                "indexed": "2026-12-21T03:00:00Z",
                "price": { "amount": 10, "currency": "exalted" },
                "account": {
                    "name": "OfflineExile#1111",
                    "lastCharacterName": "OfflineChar",
                    "online": false
                },
                "whisper": "@OfflineChar Hi, I would like to buy your item"
            },
            "item": {
                "name": "Pragmatism",
                "baseType": "Maji Platemail",
                "rarity": "Unique",
                "ilvl": 75,
                "identified": true
            }
        });
        let parsed_offline =
            parse_trade2_fetch_entry(&offline_in_person, 300.0, 25.0).expect("must parse offline in-person");
        assert!(!parsed_offline.online, "`online: false` must parse as offline");
        assert!(!parsed_offline.afk);
        assert!(
            !parsed_offline.instant_buyout,
            "`method: psapi` with `fee: null` and no hideout_token must NOT be instant_buyout"
        );
        assert_eq!(parsed_offline.gold_fee, None);
        assert_eq!(parsed_offline.hideout_token, None);

        // Online in-person listing (`method: "psapi"`, no `fee`, `online: {league, status: "afk"}`)
        let online_in_person_afk = json!({
            "id": "inperson_online_afk",
            "listing": {
                "method": "psapi",
                "indexed": "2026-12-21T03:00:00Z",
                "price": { "amount": 12, "currency": "exalted" },
                "account": {
                    "name": "LeagueExile#2222",
                    "lastCharacterName": "LeagueChar",
                    "online": { "league": "Conquerors of Wraeclast", "status": "afk" }
                },
                "whisper": "@LeagueChar Hi"
            },
            "item": {
                "name": "Pragmatism",
                "baseType": "Maji Platemail",
                "rarity": "Unique",
                "ilvl": 75,
                "identified": true
            }
        });
        let parsed_online_afk =
            parse_trade2_fetch_entry(&online_in_person_afk, 300.0, 25.0).expect("must parse online afk");
        assert!(parsed_online_afk.online);
        assert!(parsed_online_afk.afk);
        assert!(!parsed_online_afk.instant_buyout);

        // Instant Buyout listing with offline seller (`online: null`, `fee: 14200`, no `hideout_token`)
        let buyout_offline_seller = json!({
            "id": "buyout_anon_1",
            "listing": {
                "method": "psapi",
                "fee": 14200,
                "indexed": "2026-12-21T03:00:00Z",
                "price": { "amount": 1, "currency": "divine" },
                "account": {
                    "name": "MerchantTab#3333",
                    "lastCharacterName": "MerchantChar",
                    "online": null
                }
            },
            "item": {
                "name": "Pragmatism",
                "baseType": "Maji Platemail",
                "rarity": "Unique",
                "ilvl": 75,
                "identified": true
            }
        });
        let parsed_buyout =
            parse_trade2_fetch_entry(&buyout_offline_seller, 300.0, 25.0).expect("must parse buyout");
        assert!(!parsed_buyout.online);
        assert!(parsed_buyout.instant_buyout);
        assert_eq!(parsed_buyout.gold_fee, Some(14200));

        // 4) `classify_authenticated_fetch_hideout_token` must treat `"method": "psapi"` without
        //    a numeric `fee` (absent or `null`) as switched to in-person (`ItemGone`), NOT `SessionExpired`.
        let psapi_null_fee = r#"{"result":[{"id":"abc","listing":{"method":"psapi","fee":null}}]}"#;
        assert!(matches!(
            classify_authenticated_fetch_hideout_token(psapi_null_fee, "abc"),
            Ok(Err(HideoutTravelOutcome::ItemGone(_)))
        ));
        let psapi_no_fee = r#"{"result":[{"id":"abc","listing":{"method":"psapi"}}]}"#;
        assert!(matches!(
            classify_authenticated_fetch_hideout_token(psapi_no_fee, "abc"),
            Ok(Err(HideoutTravelOutcome::ItemGone(_)))
        ));
    }

    #[test]
    #[ignore]
    fn live_icon_resolution_smoke_for_ocr_magic_and_static_items() {
        let mut client = TradeClient::new();
        client.ensure_static_icons();
        client.ensure_item_catalog();
        assert!(client.static_icons.len() > 200, "expected static icons loaded");
        assert!(client.item_catalog.bases_lower.len() > 500, "expected item catalog loaded");

        let cases = [
            ("RUSTED GREATHELM", Some("RUSTED GREATHELM"), "Normal"),
            ("HARDWOOD TARGE — TARGE", Some("HARDWOOD TARGE — TARGE"), "Magic"),
            ("VA, OBLIVION SPARK D — NG ROUGH GREAVES", Some("NG ROUGH GREAVES"), "Rare"),
            ("Hale Torn Gloves of Success", Some("Hale Torn Gloves of Success"), "Magic"),
            ("Divine Orb", Some("Divine Orb"), "Currency"),
            ("Lesser Desert Rune", Some("Lesser Desert Rune"), "Currency"),
        ];
        for (name, base, rarity) in cases {
            let mut item = parse_poe2_item(name, Some(rarity));
            item.name = name.to_string();
            item.base_type = base.map(|s| s.to_string());
            item.rarity = rarity.to_string();
            let key = icon_cache_key(&item);
            let bytes = client
                .fetch_exact_item_icon_bytes("Conquerors of Wraeclast", &key, &item)
                .unwrap_or_else(|| panic!("expected real PNG icon for {name} (base={base:?})"));
            assert!(is_valid_png_bytes(&bytes), "invalid PNG for {name}");
            eprintln!("[LIVE ICON OK] {name} -> key={key} ({} bytes)", bytes.len());
        }
    }
}
