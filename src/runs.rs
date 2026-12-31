//! 100% ToS-compliant Path of Exile 2 Dungeon & Map Run Tracker.
//!
//! Uses exclusively plain-text `Client.txt` zone/instance transitions, level-up/death lines,
//! live Market Economy pricing, optional Waystone inspection links, and zero-friction drop
//! logging (auto-captured price checks + 1-click currency buttons). Zero memory reading.

use anyhow::Result;
use chrono::Local;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::config::{config_dir, ensure_dirs};
use crate::map_check::WaystoneReport;
use crate::parser::ParsedPoe2Item;
use crate::trade::EconomyDatabase;
use crate::widgets::calc_xp_penalty;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DungeonCategory {
    Campaign,
    EndgameMap,
    Trial,
    PinnacleBoss,
}

impl DungeonCategory {
    pub fn label(self) -> &'static str {
        match self {
            DungeonCategory::Campaign => "CAMPAIGN",
            DungeonCategory::EndgameMap => "MAP",
            DungeonCategory::Trial => "TRIAL",
            DungeonCategory::PinnacleBoss => "BOSS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DropKind {
    Currency,
    Unique,
    Waystone,
    RareGear,
    Other,
}

impl DropKind {
    pub fn label(self) -> &'static str {
        match self {
            DropKind::Currency => "CURRENCY",
            DropKind::Unique => "UNIQUE",
            DropKind::Waystone => "WAYSTONE",
            DropKind::RareGear => "RARE",
            DropKind::Other => "ITEM",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RunLootEntry {
    pub name: String,
    pub kind: DropKind,
    pub quantity: u32,
    pub unit_value_ex: f64,
    /// Optional deduplication key for auto-logged Ctrl+D price checks
    pub source_hash: Option<u64>,
}

impl Default for RunLootEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: DropKind::Other,
            quantity: 1,
            unit_value_ex: 0.0,
            source_hash: None,
        }
    }
}

impl RunLootEntry {
    pub fn total_value_ex(&self) -> f64 {
        self.unit_value_ex * self.quantity as f64
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkedWaystoneMeta {
    pub title: String,
    pub tier: Option<u32>,
    pub item_rarity_pct: Option<u32>,
    pub pack_size_pct: Option<u32>,
    pub waystone_drop_pct: Option<u32>,
}

impl LinkedWaystoneMeta {
    pub fn from_report(rep: &WaystoneReport) -> Self {
        Self {
            title: rep.title.clone(),
            tier: rep.tier,
            item_rarity_pct: rep.item_rarity_pct,
            pack_size_pct: rep.pack_size_pct,
            waystone_drop_pct: rep.waystone_drop_pct,
        }
    }

    pub fn short_label(&self) -> String {
        let mut parts = Vec::new();
        if let Some(t) = self.tier {
            parts.push(format!("T{t}"));
        }
        if let Some(r) = self.item_rarity_pct.filter(|&v| v > 0) {
            parts.push(format!("+{r}% Rarity"));
        }
        if let Some(p) = self.pack_size_pct.filter(|&v| v > 0) {
            parts.push(format!("+{p}% Pack"));
        }
        if parts.is_empty() {
            self.title.clone()
        } else {
            parts.join(" · ")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Running,
    PausedTown,
    PausedManual,
    PausedAfk,
}

#[derive(Debug, Clone)]
pub struct ActiveDungeonRun {
    pub zone_code: String,
    pub zone_name: String,
    pub area_level: u32,
    pub player_level_start: u32,
    pub instance_id: Option<u64>,
    pub seed: Option<u64>,
    pub category: DungeonCategory,
    pub status: RunStatus,
    pub started_at_label: String,
    pub active_accum: Duration,
    pub active_started: Option<Instant>,
    pub town_accum: Duration,
    pub town_started: Option<Instant>,
    pub loading_secs: f64,
    pub portals_used: u32,
    pub deaths: u32,
    pub level_ups: u32,
    pub xp_mult_pct: f64,
    pub waystone: Option<LinkedWaystoneMeta>,
    pub loot: Vec<RunLootEntry>,
}

impl ActiveDungeonRun {
    pub fn active_duration(&self) -> Duration {
        let raw = match (self.status, self.active_started) {
            (RunStatus::Running, Some(t)) => self.active_accum + t.elapsed(),
            _ => self.active_accum,
        };
        let load = Duration::from_secs_f64(self.loading_secs.max(0.0));
        raw.saturating_sub(load)
    }

    pub fn town_duration(&self) -> Duration {
        match (self.status, self.town_started) {
            (RunStatus::PausedTown, Some(t)) => self.town_accum + t.elapsed(),
            _ => self.town_accum,
        }
    }

    pub fn active_secs(&self) -> f64 {
        self.active_duration().as_secs_f64()
    }

    pub fn town_secs(&self) -> f64 {
        self.town_duration().as_secs_f64()
    }

    pub fn total_value_ex(&self) -> f64 {
        self.loot.iter().map(RunLootEntry::total_value_ex).sum()
    }

    /// Total value of drops meeting the optional liquid minimum unit value (`unit_value_ex >= liquid_min`).
    #[allow(dead_code)]
    pub fn liquid_value_ex(&self, liquid_min: f64) -> f64 {
        let min_v = liquid_min.max(0.0);
        self.loot
            .iter()
            .filter(|e| min_v <= 0.0 || e.unit_value_ex >= min_v)
            .map(RunLootEntry::total_value_ex)
            .sum()
    }

    /// Net profit in Exalted Orbs after deducting `entry_cost_ex` (Waystone/Tablets/Gold) and
    /// optionally filtering out illiquid drops below `liquid_min`.
    #[allow(dead_code)]
    pub fn net_profit_ex_with_cost(&self, entry_cost_ex: f64, liquid_min: f64) -> f64 {
        self.liquid_value_ex(liquid_min) - entry_cost_ex.max(0.0)
    }

    /// Net Exalted/hour after deducting `entry_cost_ex` and applying `liquid_min`.
    #[allow(dead_code)]
    pub fn net_ex_per_hour_with_cost(&self, entry_cost_ex: f64, liquid_min: f64) -> f64 {
        let secs = self.active_secs();
        if secs < 3.0 {
            0.0
        } else {
            self.net_profit_ex_with_cost(entry_cost_ex, liquid_min) * (3600.0 / secs)
        }
    }

    pub fn ex_per_hour(&self) -> f64 {
        let secs = self.active_secs();
        if secs < 3.0 {
            0.0
        } else {
            self.total_value_ex() * (3600.0 / secs)
        }
    }

    pub fn total_drop_count(&self) -> u32 {
        self.loot.iter().map(|l| l.quantity).sum()
    }

    pub fn pause(&mut self, reason: RunStatus) {
        if self.status == RunStatus::Running {
            if let Some(t) = self.active_started.take() {
                self.active_accum += t.elapsed();
            }
        }
        if self.status == RunStatus::PausedTown && reason != RunStatus::PausedTown {
            if let Some(t) = self.town_started.take() {
                self.town_accum += t.elapsed();
            }
        }
        if reason == RunStatus::PausedTown && self.town_started.is_none() {
            self.town_started = Some(Instant::now());
        }
        self.status = reason;
    }

    pub fn resume(&mut self) {
        if let Some(t) = self.town_started.take() {
            self.town_accum += t.elapsed();
        }
        if self.status != RunStatus::Running {
            self.active_started = Some(Instant::now());
            self.status = RunStatus::Running;
        }
    }

    pub fn same_instance(&self, instance_id: Option<u64>, zone_code: &str, seed: Option<u64>) -> bool {
        if let (Some(a), Some(b)) = (self.instance_id, instance_id) {
            if a != 0 && b != 0 {
                return a == b;
            }
        }
        if !self.zone_code.is_empty() && self.zone_code == zone_code {
            if let (Some(sa), Some(sb)) = (self.seed, seed) {
                if sa > 1 && sb > 1 {
                    return sa == sb;
                }
            }
        }
        false
    }

    pub fn add_loot(&mut self, name: &str, kind: DropKind, qty: u32, unit_ex: f64, source_hash: Option<u64>) -> bool {
        if let Some(h) = source_hash {
            if self.loot.iter().any(|e| e.source_hash == Some(h)) {
                return false;
            }
        }
        if source_hash.is_none() {
            if let Some(existing) = self
                .loot
                .iter_mut()
                .find(|e| e.kind == kind && e.name.eq_ignore_ascii_case(name) && e.source_hash.is_none())
            {
                existing.quantity = existing.quantity.saturating_add(qty);
                if unit_ex > 0.0 {
                    existing.unit_value_ex = unit_ex;
                }
                return true;
            }
        }
        self.loot.insert(
            0,
            RunLootEntry {
                name: name.to_string(),
                kind,
                quantity: qty.max(1),
                unit_value_ex: unit_ex.max(0.0),
                source_hash,
            },
        );
        true
    }

    pub fn to_completed(&self) -> CompletedDungeonRun {
        let active_s = self.active_secs().max(1.0);
        let town_s = self.town_secs();
        let total_ex = self.total_value_ex();
        let ex_hr = if active_s >= 3.0 {
            total_ex * (3600.0 / active_s)
        } else {
            0.0
        };
        CompletedDungeonRun {
            id: Local::now().timestamp_millis() as u64,
            zone_code: self.zone_code.clone(),
            zone_name: self.zone_name.clone(),
            area_level: self.area_level,
            player_level: self.player_level_start,
            category: self.category,
            started_at: self.started_at_label.clone(),
            ended_at: Local::now().format("%b %d %H:%M").to_string(),
            active_secs: active_s,
            town_secs: town_s,
            portals_used: self.portals_used,
            deaths: self.deaths,
            level_ups: self.level_ups,
            xp_mult_pct: self.xp_mult_pct,
            total_value_ex: total_ex,
            ex_per_hour: ex_hr,
            waystone: self.waystone.clone(),
            loot: self.loot.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CompletedDungeonRun {
    pub id: u64,
    pub zone_code: String,
    pub zone_name: String,
    pub area_level: u32,
    pub player_level: u32,
    pub category: DungeonCategory,
    pub started_at: String,
    pub ended_at: String,
    pub active_secs: f64,
    pub town_secs: f64,
    pub portals_used: u32,
    pub deaths: u32,
    pub level_ups: u32,
    pub xp_mult_pct: f64,
    pub total_value_ex: f64,
    pub ex_per_hour: f64,
    pub waystone: Option<LinkedWaystoneMeta>,
    pub loot: Vec<RunLootEntry>,
}

impl Default for CompletedDungeonRun {
    fn default() -> Self {
        Self {
            id: 0,
            zone_code: String::new(),
            zone_name: "Unknown".to_string(),
            area_level: 1,
            player_level: 1,
            category: DungeonCategory::Campaign,
            started_at: String::new(),
            ended_at: String::new(),
            active_secs: 0.0,
            town_secs: 0.0,
            portals_used: 0,
            deaths: 0,
            level_ups: 0,
            xp_mult_pct: 100.0,
            total_value_ex: 0.0,
            ex_per_hour: 0.0,
            waystone: None,
            loot: Vec::new(),
        }
    }
}

impl CompletedDungeonRun {
    pub fn total_drops(&self) -> u32 {
        self.loot.iter().map(|l| l.quantity).sum()
    }

    /// Total drop value meeting the `liquid_min` unit value floor (falls back to `total_value_ex`
    /// when `loot` is empty and `liquid_min <= 0.0`).
    #[allow(dead_code)]
    pub fn liquid_value_ex(&self, liquid_min: f64) -> f64 {
        let min_v = liquid_min.max(0.0);
        if self.loot.is_empty() {
            return if min_v <= 0.0 { self.total_value_ex } else { 0.0 };
        }
        self.loot
            .iter()
            .filter(|e| min_v <= 0.0 || e.unit_value_ex >= min_v)
            .map(RunLootEntry::total_value_ex)
            .sum()
    }

    /// Net profit in Exalted Orbs after subtracting `entry_cost_ex` and filtering by `liquid_min`.
    #[allow(dead_code)]
    pub fn net_profit_ex_with_cost(&self, entry_cost_ex: f64, liquid_min: f64) -> f64 {
        self.liquid_value_ex(liquid_min) - entry_cost_ex.max(0.0)
    }

    /// Net Exalted/hour after subtracting `entry_cost_ex` and filtering by `liquid_min`.
    #[allow(dead_code)]
    pub fn net_ex_per_hour_with_cost(&self, entry_cost_ex: f64, liquid_min: f64) -> f64 {
        if self.active_secs < 3.0 {
            0.0
        } else {
            self.net_profit_ex_with_cost(entry_cost_ex, liquid_min) * (3600.0 / self.active_secs)
        }
    }

    pub fn loot_summary_line(&self) -> String {
        if self.loot.is_empty() {
            return "No drops logged".to_string();
        }
        let mut parts: Vec<String> = self
            .loot
            .iter()
            .take(3)
            .map(|e| {
                if e.quantity > 1 {
                    format!("{}× {}", e.quantity, short_drop_name(&e.name))
                } else {
                    short_drop_name(&e.name)
                }
            })
            .collect();
        if self.loot.len() > 3 {
            parts.push(format!("+{} more", self.loot.len() - 3));
        }
        parts.join(", ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankingSort {
    ProfitPerHour,
    FastestClear,
    XpEfficiency,
    TotalLoot,
    MostRuns,
}

impl RankingSort {
    pub const ALL: &'static [RankingSort] = &[
        RankingSort::ProfitPerHour,
        RankingSort::FastestClear,
        RankingSort::XpEfficiency,
        RankingSort::TotalLoot,
        RankingSort::MostRuns,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RankingSort::ProfitPerHour => "Value / hr",
            RankingSort::FastestClear => "Fastest",
            RankingSort::XpEfficiency => "Best XP",
            RankingSort::TotalLoot => "Total Loot",
            RankingSort::MostRuns => "Most Runs",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DungeonRankRow {
    pub zone_name: String,
    pub category: DungeonCategory,
    pub last_area_level: u32,
    pub runs_count: usize,
    pub avg_active_secs: f64,
    pub best_active_secs: f64,
    pub total_value_ex: f64,
    pub avg_value_ex: f64,
    pub ex_per_hour: f64,
    pub total_drops: u32,
    pub avg_xp_mult_pct: f64,
    pub total_level_ups: u32,
    pub total_deaths: u32,
}

#[derive(Debug, Clone, Default)]
pub struct DungeonWinners {
    pub best_farming: Option<DungeonRankRow>,
    pub fastest_clear: Option<DungeonRankRow>,
    pub best_xp: Option<DungeonRankRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RunHistoryStore {
    pub auto_detect: bool,
    pub auto_log_price_checks: bool,
    pub completed: Vec<CompletedDungeonRun>,
}

impl Default for RunHistoryStore {
    fn default() -> Self {
        Self {
            auto_detect: true,
            auto_log_price_checks: true,
            completed: Vec::new(),
        }
    }
}

pub fn runs_store_path() -> PathBuf {
    config_dir().join("runs.json")
}

pub fn runs_meta_path() -> PathBuf {
    config_dir().join("runs_meta.json")
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct RunMetaStore {
    liquid_only_min_ex: f64,
    completed_entry_costs: HashMap<u64, f64>,
}

fn load_run_meta_store() -> RunMetaStore {
    if let Ok(raw) = fs::read_to_string(runs_meta_path()) {
        if let Ok(meta) = serde_json::from_str::<RunMetaStore>(&raw) {
            return meta;
        }
    }
    RunMetaStore::default()
}

fn save_run_meta_store(meta: &RunMetaStore) -> Result<()> {
    ensure_dirs()?;
    fs::write(runs_meta_path(), serde_json::to_string_pretty(meta)?)?;
    Ok(())
}

pub fn load_run_store() -> RunHistoryStore {
    let path = runs_store_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(store) = serde_json::from_str::<RunHistoryStore>(&raw) {
            return store;
        }
    }
    RunHistoryStore::default()
}

pub fn save_run_store(store: &RunHistoryStore) -> Result<()> {
    ensure_dirs()?;
    fs::write(runs_store_path(), serde_json::to_string_pretty(store)?)?;
    Ok(())
}

/// Quick-log PoE2 farming drops for 1-click logging during any dungeon run!
#[derive(Debug, Clone, Copy)]
pub struct QuickDropPreset {
    pub short_label: &'static str,
    pub economy_name: &'static str,
    pub kind: DropKind,
    pub fallback_ex: f64,
}

pub const QUICK_DROP_PRESETS: &[QuickDropPreset] = &[
    QuickDropPreset { short_label: "Divine", economy_name: "Divine Orb", kind: DropKind::Currency, fallback_ex: 120.0 },
    QuickDropPreset { short_label: "Exalted", economy_name: "Exalted Orb", kind: DropKind::Currency, fallback_ex: 1.0 },
    QuickDropPreset { short_label: "Chaos", economy_name: "Chaos Orb", kind: DropKind::Currency, fallback_ex: 2.0 },
    QuickDropPreset { short_label: "Regal", economy_name: "Regal Orb", kind: DropKind::Currency, fallback_ex: 0.25 },
    QuickDropPreset { short_label: "Vaal", economy_name: "Vaal Orb", kind: DropKind::Currency, fallback_ex: 0.6 },
    QuickDropPreset { short_label: "Alch", economy_name: "Orb of Alchemy", kind: DropKind::Currency, fallback_ex: 0.35 },
    QuickDropPreset { short_label: "Annul", economy_name: "Orb of Annulment", kind: DropKind::Currency, fallback_ex: 8.0 },
    QuickDropPreset { short_label: "Chance", economy_name: "Orb of Chance", kind: DropKind::Currency, fallback_ex: 3.5 },
    QuickDropPreset { short_label: "Waystone", economy_name: "Waystone Drop", kind: DropKind::Waystone, fallback_ex: 1.0 },
    QuickDropPreset { short_label: "Unique", economy_name: "Unique Drop", kind: DropKind::Unique, fallback_ex: 2.0 },
];

pub fn lookup_preset_ex_value(preset: &QuickDropPreset, eco: Option<&EconomyDatabase>) -> f64 {
    if preset.economy_name.eq_ignore_ascii_case("Exalted Orb") {
        return 1.0;
    }
    if let Some(db) = eco {
        if preset.economy_name.eq_ignore_ascii_case("Divine Orb") && db.divine_to_exalted > 0.0 {
            return db.divine_to_exalted;
        }
        if let Some(item) = db.find_exact(preset.economy_name, None) {
            let ex = item.primary_value_div * db.divine_to_exalted.max(1.0);
            if ex > 0.01 {
                return (ex * 100.0).round() / 100.0;
            }
        }
    }
    preset.fallback_ex
}

pub fn classify_item_drop_kind(item: &ParsedPoe2Item) -> DropKind {
    if item.rarity.eq_ignore_ascii_case("Unique") {
        DropKind::Unique
    } else if item.category == crate::parser::ItemCategory::Currency {
        DropKind::Currency
    } else if item.category == crate::parser::ItemCategory::Waystone {
        DropKind::Waystone
    } else if item.rarity.eq_ignore_ascii_case("Rare") {
        DropKind::RareGear
    } else {
        DropKind::Other
    }
}

pub fn hash_item_text(raw: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in raw.trim().as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn format_duration_mmss(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let hrs = total / 3600;
    let mins = (total % 3600) / 60;
    let s = total % 60;
    if hrs > 0 {
        format!("{hrs}:{mins:02}:{s:02}")
    } else {
        format!("{mins:02}:{s:02}")
    }
}

pub fn format_duration_live(d: Duration) -> String {
    let total = d.as_secs();
    let hrs = total / 3600;
    let mins = (total % 3600) / 60;
    let s = total % 60;
    let tenths = d.subsec_millis() / 100;
    if hrs > 0 {
        format!("{hrs:02}:{mins:02}:{s:02}.{tenths}")
    } else {
        format!("{mins:02}:{s:02}.{tenths}")
    }
}

pub fn format_ex_value(ex: f64, div_to_ex: f64) -> String {
    let d2e = if div_to_ex > 10.0 { div_to_ex } else { 120.0 };
    if ex >= d2e {
        format!("{:.2} div", ex / d2e)
    } else if ex >= 10.0 {
        format!("{:.0} ex", ex)
    } else if ex >= 0.1 {
        format!("{:.1} ex", ex)
    } else if ex > 0.0 {
        format!("{:.2} ex", ex)
    } else {
        "0 ex".to_string()
    }
}

/// Convert a Trade2 estimate label like `"2.5 div"`, `"18 ex"`, or `"6 c"` into Exalted Orbs.
pub fn parse_estimate_label_to_ex(label: &str, div_to_ex: f64, div_to_chaos: f64) -> f64 {
    let mut parts = label.split_whitespace();
    let Some(num_s) = parts.next() else {
        return 0.0;
    };
    let Ok(val) = num_s.replace(',', "").parse::<f64>() else {
        return 0.0;
    };
    if !val.is_finite() || val <= 0.0 {
        return 0.0;
    }
    let unit = parts.next().unwrap_or("ex").to_ascii_lowercase();
    let d2e = if div_to_ex > 1.0 { div_to_ex } else { 120.0 };
    let d2c = if div_to_chaos > 1.0 { div_to_chaos } else { 60.0 };
    if unit.starts_with("div") {
        val * d2e
    } else if unit == "c" || unit.starts_with("chao") {
        val * (d2e / d2c)
    } else if unit.starts_with("mir") {
        val * d2e * 500.0
    } else {
        val
    }
}

fn short_drop_name(name: &str) -> String {
    name.replace(" Orb", "").replace("Orb of ", "")
}

/// True if this PoE2 area is a town, refuge, caravan, or hideout (pauses active dungeon runs!).
pub fn is_safe_town_or_hideout(zone_code: &str, zone_name: &str) -> bool {
    let c = zone_code.to_ascii_lowercase();
    let n = zone_name.to_ascii_lowercase();
    c.contains("_town")
        || c.starts_with("hideout")
        || c.contains("hideout")
        || c.contains("refuge")
        || c.contains("caravan")
        || c.contains("kingsmarch")
        || n.contains("hideout")
        || n.contains("encampment")
        || n.contains("caravan")
        || n.contains("ziggurat refuge")
        || n.contains("kingsmarch")
}

pub fn classify_dungeon_category(zone_code: &str, zone_name: &str, area_level: u32) -> DungeonCategory {
    let c = zone_code.to_ascii_lowercase();
    let n = zone_name.to_ascii_lowercase();
    if n.contains("trial of")
        || c.contains("sanctum")
        || c.contains("ultimatum")
        || c.contains("sekhema")
        || c.contains("chaostrial")
    {
        DungeonCategory::Trial
    } else if n.contains("crux of nothingness")
        || n.contains("burning monolith")
        || n.contains("simulacrum")
        || n.contains("twisted domain")
        || c.contains("pinnacle")
        || c.contains("uberboss")
    {
        DungeonCategory::PinnacleBoss
    } else if c.starts_with("map") || c.contains("endgame") || area_level >= 65 {
        DungeonCategory::EndgameMap
    } else {
        DungeonCategory::Campaign
    }
}

pub fn is_ignored_scene_name(name: &str) -> bool {
    let s = name.trim();
    if s.is_empty()
        || s == "(null)"
        || s == "(unknown)"
        || s.eq_ignore_ascii_case("login")
        || s.eq_ignore_ascii_case("character select")
    {
        return true;
    }
    let low = s.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "act 1" | "act 2" | "act 3" | "act 4" | "act 5" | "act 6" | "endgame" | "atlas"
    )
}

pub fn pretty_zone_fallback(zone_code: &str) -> String {
    match zone_code {
        "G1_town" => "Clearfell Encampment".to_string(),
        "G2_town" => "The Ardura Caravan".to_string(),
        "G3_town" => "Ziggurat Encampment".to_string(),
        "G4_town" => "Kingsmarch".to_string(),
        other => other.to_string(),
    }
}

/// Live Dungeon Run Tracker engine — consumes incremental `Client.txt` lines cleanly.
pub struct DungeonRunTracker {
    pub store: RunHistoryStore,
    pub active: Option<ActiveDungeonRun>,
    pub last_discarded: Option<ActiveDungeonRun>,
    /// Entry investment cost (Waystone + Precursor Tablets + Alva Gold fee, in Exalted Orbs) for the active run.
    pub active_entry_cost_ex: f64,
    /// Minimum unit drop value (in Exalted Orbs) counted when Liquid-Only filtering is enabled (`0.0` = all drops).
    pub liquid_only_min_ex: f64,
    /// Persisted per-run entry cost map keyed by `CompletedDungeonRun::id`.
    pub completed_entry_costs: HashMap<u64, f64>,
    pub current_zone_code: String,
    pub current_zone_name: String,
    pub current_area_level: u32,
    pub in_safe_zone: bool,
    pub persist: bool,
    pending_instance_id: Option<u64>,
    pending_waystone: Option<(Instant, LinkedWaystoneMeta)>,
    last_player_level: u32,
}

impl DungeonRunTracker {
    pub fn new(store: RunHistoryStore) -> Self {
        let meta = load_run_meta_store();
        Self {
            store,
            active: None,
            last_discarded: None,
            active_entry_cost_ex: 0.0,
            liquid_only_min_ex: meta.liquid_only_min_ex.max(0.0),
            completed_entry_costs: meta.completed_entry_costs,
            current_zone_code: String::new(),
            current_zone_name: "Unknown".to_string(),
            current_area_level: 1,
            in_safe_zone: true,
            persist: true,
            pending_instance_id: None,
            pending_waystone: None,
            last_player_level: 1,
        }
    }

    #[cfg(test)]
    pub fn new_in_memory(store: RunHistoryStore) -> Self {
        Self {
            store,
            active: None,
            last_discarded: None,
            active_entry_cost_ex: 0.0,
            liquid_only_min_ex: 0.0,
            completed_entry_costs: HashMap::new(),
            current_zone_code: String::new(),
            current_zone_name: "Unknown".to_string(),
            current_area_level: 1,
            in_safe_zone: true,
            persist: false,
            pending_instance_id: None,
            pending_waystone: None,
            last_player_level: 1,
        }
    }

    /// Set the map/tablet/gold entry cost (in Exalted Orbs) for the currently active run.
    #[allow(dead_code)]
    pub fn set_active_run_entry_cost(&mut self, cost_ex: f64) {
        self.active_entry_cost_ex = if cost_ex.is_finite() {
            cost_ex.max(0.0)
        } else {
            0.0
        };
    }

    #[allow(dead_code)]
    pub fn active_run_entry_cost(&self) -> f64 {
        self.active_entry_cost_ex
    }

    /// Update the Liquid-Only minimum Exalt value threshold and persist it.
    #[allow(dead_code)]
    pub fn set_liquid_only_min_ex(&mut self, min_ex: f64) {
        self.liquid_only_min_ex = if min_ex.is_finite() {
            min_ex.max(0.0)
        } else {
            0.0
        };
        self.persist_meta();
    }

    #[allow(dead_code)]
    pub fn completed_entry_cost(&self, run_id: u64) -> f64 {
        self.completed_entry_costs
            .get(&run_id)
            .copied()
            .unwrap_or(0.0)
    }

    #[allow(dead_code)]
    pub fn set_completed_entry_cost(&mut self, run_id: u64, cost_ex: f64) {
        let clean = if cost_ex.is_finite() {
            cost_ex.max(0.0)
        } else {
            0.0
        };
        if clean > 0.0 {
            self.completed_entry_costs.insert(run_id, clean);
        } else {
            self.completed_entry_costs.remove(&run_id);
        }
        self.persist_meta();
    }

    /// Net profit (in Exalted Orbs) for the active run after entry cost and liquid-only threshold.
    #[allow(dead_code)]
    pub fn net_profit_ex(&self, liquid_min: f64) -> f64 {
        self.active
            .as_ref()
            .map(|r| r.net_profit_ex_with_cost(self.active_entry_cost_ex, liquid_min))
            .unwrap_or(0.0)
    }

    /// Net Exalted/hour for the active run after entry cost and liquid-only threshold.
    #[allow(dead_code)]
    pub fn net_ex_per_hour(&self, liquid_min: f64) -> f64 {
        self.active
            .as_ref()
            .map(|r| r.net_ex_per_hour_with_cost(self.active_entry_cost_ex, liquid_min))
            .unwrap_or(0.0)
    }

    /// Net profit (in Exalted Orbs) for a completed run using its stored entry cost.
    #[allow(dead_code)]
    pub fn completed_net_profit_ex(&self, run: &CompletedDungeonRun, liquid_min: f64) -> f64 {
        run.net_profit_ex_with_cost(self.completed_entry_cost(run.id), liquid_min)
    }

    /// Net Exalted/hour for a completed run using its stored entry cost.
    #[allow(dead_code)]
    pub fn completed_net_ex_per_hour(&self, run: &CompletedDungeonRun, liquid_min: f64) -> f64 {
        run.net_ex_per_hour_with_cost(self.completed_entry_cost(run.id), liquid_min)
    }

    /// Aggregate net profit (in Exalted Orbs) across all completed runs plus any active run.
    #[allow(dead_code)]
    pub fn session_net_profit_ex(&self, liquid_min: f64) -> f64 {
        let completed_net: f64 = self
            .store
            .completed
            .iter()
            .map(|r| self.completed_net_profit_ex(r, liquid_min))
            .sum();
        completed_net + self.net_profit_ex(liquid_min)
    }

    /// Aggregate net Exalted/hour across all completed runs plus any active run.
    #[allow(dead_code)]
    pub fn session_net_ex_per_hour(&self, liquid_min: f64) -> f64 {
        let completed_secs: f64 = self
            .store
            .completed
            .iter()
            .map(|r| r.active_secs.max(0.0))
            .sum();
        let active_secs = self.active.as_ref().map(|r| r.active_secs()).unwrap_or(0.0);
        let total_secs = completed_secs + active_secs;
        if total_secs < 3.0 {
            0.0
        } else {
            self.session_net_profit_ex(liquid_min) * (3600.0 / total_secs)
        }
    }

    fn persist_meta(&self) {
        if self.persist {
            let meta = RunMetaStore {
                liquid_only_min_ex: self.liquid_only_min_ex,
                completed_entry_costs: self.completed_entry_costs.clone(),
            };
            let _ = save_run_meta_store(&meta);
        }
    }

    pub fn is_running(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|r| r.status == RunStatus::Running)
    }

    pub fn note_inspected_waystone(&mut self, rep: &WaystoneReport) {
        self.pending_waystone = Some((Instant::now(), LinkedWaystoneMeta::from_report(rep)));
    }

    pub fn set_player_level(&mut self, level: u32) {
        self.last_player_level = level.max(1);
        if let Some(ref mut run) = self.active {
            run.xp_mult_pct = calc_xp_penalty(self.last_player_level, run.area_level).exp_multiplier_pct;
        }
    }

    /// Feed freshly appended `Client.txt` lines. Returns `true` if visible run state changed.
    pub fn feed_log_lines(&mut self, lines: &[String], player_level: u32, char_name: Option<&str>) -> bool {
        static INST_RE: OnceLock<Regex> = OnceLock::new();
        static GEN_RE: OnceLock<Regex> = OnceLock::new();
        static SCENE_RE: OnceLock<Regex> = OnceLock::new();
        static LOAD_RE: OnceLock<Regex> = OnceLock::new();
        static LVL_RE: OnceLock<Regex> = OnceLock::new();

        let inst_re = INST_RE
            .get_or_init(|| Regex::new(r"Client-Safe Instance ID = (\d+)").unwrap());
        let gen_re = GEN_RE.get_or_init(|| {
            Regex::new(r#"Generating level (\d+) area "([^"]+)"(?: with seed (\d+))?"#).unwrap()
        });
        let scene_re = SCENE_RE
            .get_or_init(|| Regex::new(r"\[SCENE\] Set Source \[([^\]]+)\]").unwrap());
        let load_re = LOAD_RE.get_or_init(|| {
            Regex::new(r"\[LOADING SCREEN\] \(([^)]+)\) Duration = ([0-9.]+) seconds").unwrap()
        });
        let lvl_re = LVL_RE.get_or_init(|| {
            Regex::new(r":\s*([^\s:]+)\s*\(([^)]+)\)\s+is now level\s+(\d+)").unwrap()
        });

        self.last_player_level = player_level.max(1);
        let mut changed = false;

        for line in lines {
            if let Some(caps) = inst_re.captures(line) {
                if let Some(id) = caps.get(1).and_then(|m| m.as_str().parse::<u64>().ok()) {
                    self.pending_instance_id = Some(id);
                }
                continue;
            }

            if let Some(caps) = gen_re.captures(line) {
                let area_lvl = caps
                    .get(1)
                    .and_then(|m| m.as_str().parse::<u32>().ok())
                    .unwrap_or(1);
                let code = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
                let seed = caps.get(3).and_then(|m| m.as_str().parse::<u64>().ok());
                let inst_id = self.pending_instance_id.take();
                self.on_area_generated(&code, area_lvl, inst_id, seed);
                changed = true;
                continue;
            }

            if let Some(caps) = scene_re.captures(line) {
                let scene = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                if !is_ignored_scene_name(scene) {
                    let safe = is_safe_town_or_hideout(&self.current_zone_code, scene);
                    if self.current_zone_name != scene {
                        self.current_zone_name = scene.to_string();
                        changed = true;
                    }
                    if !safe {
                        if let Some(ref mut run) = self.active {
                            if run.zone_code == self.current_zone_code && run.zone_name != scene {
                                run.zone_name = scene.to_string();
                                run.category = classify_dungeon_category(
                                    &run.zone_code,
                                    &run.zone_name,
                                    run.area_level,
                                );
                                changed = true;
                            }
                        }
                    }
                }
                continue;
            }

            if let Some(caps) = load_re.captures(line) {
                let scene = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                let secs = caps
                    .get(2)
                    .and_then(|m| m.as_str().parse::<f64>().ok())
                    .unwrap_or(0.0);
                if !scene.is_empty() && !is_safe_town_or_hideout(&self.current_zone_code, scene) {
                    if let Some(ref mut run) = self.active {
                        if run.zone_code == self.current_zone_code {
                            run.loading_secs += secs.min(45.0);
                            if run.zone_name == run.zone_code || run.zone_name == "Unknown" {
                                run.zone_name = scene.to_string();
                            }
                            changed = true;
                        }
                    }
                }
                continue;
            }

            if let Some(caps) = lvl_re.captures(line) {
                if let Some(nlvl) = caps.get(3).and_then(|m| m.as_str().parse::<u32>().ok()) {
                    self.last_player_level = nlvl;
                    if let Some(ref mut run) = self.active {
                        run.level_ups = run.level_ups.saturating_add(1);
                        run.xp_mult_pct =
                            calc_xp_penalty(nlvl, run.area_level).exp_multiplier_pct;
                        changed = true;
                    }
                }
                continue;
            }

            if line.contains("] : AFK mode is now ON.") {
                if self.store.auto_detect {
                    if let Some(ref mut run) = self.active {
                        if run.status == RunStatus::Running {
                            run.pause(RunStatus::PausedAfk);
                            changed = true;
                        }
                    }
                }
                continue;
            }

            if line.contains("] : AFK mode is now OFF.") {
                if self.store.auto_detect {
                    if let Some(ref mut run) = self.active {
                        if run.status == RunStatus::PausedAfk && !self.in_safe_zone {
                            run.resume();
                            changed = true;
                        }
                    }
                }
                continue;
            }

            if line.contains(" has been slain.") || line.contains("] : You have been slain.") {
                let matches_self = line.contains("] : You have been slain.")
                    || char_name.is_some_and(|nm| line.contains(&format!("] : {nm} has been slain.")));
                if matches_self {
                    if let Some(ref mut run) = self.active {
                        run.deaths = run.deaths.saturating_add(1);
                        changed = true;
                    }
                }
            }
        }

        changed
    }

    fn on_area_generated(
        &mut self,
        zone_code: &str,
        area_level: u32,
        instance_id: Option<u64>,
        seed: Option<u64>,
    ) {
        let fallback_name = pretty_zone_fallback(zone_code);
        let safe = is_safe_town_or_hideout(zone_code, &fallback_name);
        self.current_zone_code = zone_code.to_string();
        self.current_zone_name = fallback_name.clone();
        self.current_area_level = area_level;
        self.in_safe_zone = safe;

        if !self.store.auto_detect {
            return;
        }

        if safe {
            if let Some(ref mut run) = self.active {
                if run.status == RunStatus::Running {
                    run.pause(RunStatus::PausedTown);
                }
            }
            return;
        }

        // Entering a combat dungeon / map!
        if let Some(ref mut existing) = self.active {
            if existing.same_instance(instance_id, zone_code, seed) {
                // Re-entered the exact same instance after a town/hideout pit-stop -> auto-resume!
                if existing.status == RunStatus::PausedTown {
                    existing.portals_used = existing.portals_used.saturating_add(1);
                    existing.resume();
                } else if existing.status == RunStatus::PausedAfk {
                    existing.resume();
                }
                return;
            }
        }

        // Different dungeon/instance -> cleanly archive previous run (if meaningful) & start fresh!
        if let Some(prev) = self.active.take() {
            let prev_cost = std::mem::take(&mut self.active_entry_cost_ex);
            if prev.active_secs() >= 5.0
                || !prev.loot.is_empty()
                || prev.deaths > 0
                || prev.level_ups > 0
            {
                let done = prev.to_completed();
                if prev_cost > 0.0 {
                    self.completed_entry_costs.insert(done.id, prev_cost);
                }
                self.archive_completed(done);
            }
        }

        let category = classify_dungeon_category(zone_code, &fallback_name, area_level);
        let linked_ws = if category == DungeonCategory::EndgameMap {
            self.pending_waystone
                .take()
                .filter(|(ts, _)| ts.elapsed() < Duration::from_secs(180))
                .map(|(_, m)| m)
        } else {
            None
        };
        let xp_pct = calc_xp_penalty(self.last_player_level, area_level).exp_multiplier_pct;

        self.active = Some(ActiveDungeonRun {
            zone_code: zone_code.to_string(),
            zone_name: fallback_name,
            area_level,
            player_level_start: self.last_player_level,
            instance_id,
            seed,
            category,
            status: RunStatus::Running,
            started_at_label: Local::now().format("%b %d %H:%M").to_string(),
            active_accum: Duration::ZERO,
            active_started: Some(Instant::now()),
            town_accum: Duration::ZERO,
            town_started: None,
            loading_secs: 0.0,
            portals_used: 0,
            deaths: 0,
            level_ups: 0,
            xp_mult_pct: xp_pct,
            waystone: linked_ws,
            loot: Vec::new(),
        });
    }

    pub fn manual_start_or_toggle(&mut self, fallback_zone: &str, area_level: u32, player_level: u32) {
        self.last_player_level = player_level.max(1);
        if let Some(ref mut run) = self.active {
            if run.status == RunStatus::Running {
                run.pause(RunStatus::PausedManual);
            } else {
                run.resume();
            }
            return;
        }

        let zname = if !self.current_zone_name.is_empty() && self.current_zone_name != "Unknown" {
            self.current_zone_name.clone()
        } else if !fallback_zone.is_empty() && fallback_zone != "Unknown" {
            fallback_zone.to_string()
        } else {
            "Manual Dungeon Run".to_string()
        };
        let zcode = if self.current_zone_code.is_empty() {
            zname.clone()
        } else {
            self.current_zone_code.clone()
        };
        let alvl = area_level.max(self.current_area_level).max(1);
        let category = classify_dungeon_category(&zcode, &zname, alvl);
        let xp_pct = calc_xp_penalty(self.last_player_level, alvl).exp_multiplier_pct;

        self.active = Some(ActiveDungeonRun {
            zone_code: zcode,
            zone_name: zname,
            area_level: alvl,
            player_level_start: self.last_player_level,
            instance_id: None,
            seed: None,
            category,
            status: RunStatus::Running,
            started_at_label: Local::now().format("%b %d %H:%M").to_string(),
            active_accum: Duration::ZERO,
            active_started: Some(Instant::now()),
            town_accum: Duration::ZERO,
            town_started: None,
            loading_secs: 0.0,
            portals_used: 0,
            deaths: 0,
            level_ups: 0,
            xp_mult_pct: xp_pct,
            waystone: None,
            loot: Vec::new(),
        });
    }

    /// Manually finish and save the active run to permanent history. Returns the saved run if any.
    pub fn end_and_save_run(&mut self) -> Option<CompletedDungeonRun> {
        let mut run = self.active.take()?;
        let entry_cost = std::mem::take(&mut self.active_entry_cost_ex);
        self.last_discarded = None;
        run.pause(RunStatus::PausedManual);
        let done = run.to_completed();
        if entry_cost > 0.0 {
            self.completed_entry_costs.insert(done.id, entry_cost);
        }
        self.archive_completed(done.clone());
        Some(done)
    }

    pub fn discard_active_run(&mut self) {
        if let Some(mut run) = self.active.take() {
            run.pause(RunStatus::PausedManual);
            self.last_discarded = Some(run);
        }
    }

    /// Restore the most recently discarded run (optimistic Undo per AS-W04).
    pub fn undo_discard_run(&mut self) -> bool {
        if let Some(mut prev) = self.last_discarded.take() {
            prev.resume();
            self.active = Some(prev);
            true
        } else {
            false
        }
    }

    fn archive_completed(&mut self, done: CompletedDungeonRun) {
        self.store.completed.insert(0, done);
        self.store.completed.truncate(400);
        if self.persist {
            let _ = save_run_store(&self.store);
            self.persist_meta();
        }
    }

    pub fn log_quick_drop(&mut self, preset_idx: usize, eco: Option<&EconomyDatabase>, fallback_zone: &str, area_level: u32, player_level: u32) -> Option<String> {
        let preset = QUICK_DROP_PRESETS.get(preset_idx)?;
        if self.active.is_none() {
            self.manual_start_or_toggle(fallback_zone, area_level, player_level);
        }
        let unit_ex = lookup_preset_ex_value(preset, eco);
        if let Some(ref mut run) = self.active {
            run.add_loot(preset.economy_name, preset.kind, 1, unit_ex, None);
            return Some(format!(
                "Logged +1 {} ({:.1} ex)",
                preset.short_label, unit_ex
            ));
        }
        None
    }

    pub fn adjust_active_loot_qty(&mut self, idx: usize, delta: i32) {
        if let Some(ref mut run) = self.active {
            if let Some(item) = run.loot.get_mut(idx) {
                let next = item.quantity as i32 + delta;
                if next <= 0 {
                    run.loot.remove(idx);
                } else {
                    item.quantity = next as u32;
                }
            }
        }
    }

    pub fn remove_active_loot(&mut self, idx: usize) {
        if let Some(ref mut run) = self.active {
            if idx < run.loot.len() {
                run.loot.remove(idx);
            }
        }
    }

    /// Automatically log a price-checked item (from Ctrl+D) into the active run if appropriate!
    pub fn maybe_auto_log_price_checked_item(
        &mut self,
        raw_text: &str,
        item: &ParsedPoe2Item,
        estimated_ex: f64,
    ) -> bool {
        if !self.store.auto_log_price_checks {
            return false;
        }
        let Some(ref mut run) = self.active else {
            return false;
        };
        let kind = classify_item_drop_kind(item);
        // Only auto-log drops worth noting (currency, uniques, waystones, or valued gear >= 0.5 ex)
        if !matches!(kind, DropKind::Currency | DropKind::Unique | DropKind::Waystone)
            && estimated_ex < 0.5
        {
            return false;
        }
        let hash = hash_item_text(raw_text);
        run.add_loot(&item.display_title(), kind, 1, estimated_ex, Some(hash))
    }

    pub fn update_auto_logged_item_value(&mut self, raw_text: &str, estimated_ex: f64) {
        if estimated_ex <= 0.0 {
            return;
        }
        let hash = hash_item_text(raw_text);
        if let Some(ref mut run) = self.active {
            if let Some(entry) = run.loot.iter_mut().find(|e| e.source_hash == Some(hash)) {
                entry.unit_value_ex = estimated_ex;
            }
        }
    }

    pub fn delete_completed_run(&mut self, idx: usize) {
        if idx < self.store.completed.len() {
            let removed = self.store.completed.remove(idx);
            self.completed_entry_costs.remove(&removed.id);
            if self.persist {
                let _ = save_run_store(&self.store);
                self.persist_meta();
            }
        }
    }

    pub fn clear_completed_runs(&mut self) {
        self.store.completed.clear();
        self.completed_entry_costs.clear();
        if self.persist {
            let _ = save_run_store(&self.store);
            self.persist_meta();
        }
    }

    pub fn save_settings(&self) {
        if self.persist {
            let _ = save_run_store(&self.store);
            self.persist_meta();
        }
    }

    /// Aggregate all completed runs by dungeon/map name so players can immediately see which
    /// dungeon is best for currency farming, speed-clearing, or leveling/XP!
    pub fn compute_rankings(&self, sort: RankingSort) -> (Vec<DungeonRankRow>, DungeonWinners) {
        let mut by_zone: HashMap<String, Vec<&CompletedDungeonRun>> = HashMap::new();
        for r in &self.store.completed {
            let key = r.zone_name.trim().to_ascii_lowercase();
            by_zone.entry(key).or_default().push(r);
        }

        let mut rows: Vec<DungeonRankRow> = by_zone
            .into_values()
            .map(|list| {
                let first = list[0];
                let count = list.len();
                let total_secs: f64 = list.iter().map(|r| r.active_secs.max(1.0)).sum();
                let best_secs = list
                    .iter()
                    .map(|r| r.active_secs.max(1.0))
                    .fold(f64::INFINITY, f64::min);
                let total_ex: f64 = list.iter().map(|r| r.total_value_ex).sum();
                let total_drops: u32 = list.iter().map(|r| r.total_drops()).sum();
                let avg_xp: f64 =
                    list.iter().map(|r| r.xp_mult_pct).sum::<f64>() / count as f64;
                let total_lvls: u32 = list.iter().map(|r| r.level_ups).sum();
                let total_deaths: u32 = list.iter().map(|r| r.deaths).sum();
                DungeonRankRow {
                    zone_name: first.zone_name.clone(),
                    category: first.category,
                    last_area_level: first.area_level,
                    runs_count: count,
                    avg_active_secs: total_secs / count as f64,
                    best_active_secs: best_secs,
                    total_value_ex: total_ex,
                    avg_value_ex: total_ex / count as f64,
                    ex_per_hour: if total_secs >= 3.0 {
                        total_ex * (3600.0 / total_secs)
                    } else {
                        0.0
                    },
                    total_drops,
                    avg_xp_mult_pct: avg_xp,
                    total_level_ups: total_lvls,
                    total_deaths,
                }
            })
            .collect();

        let winners = DungeonWinners {
            best_farming: rows
                .iter()
                .filter(|r| r.total_value_ex > 0.0)
                .max_by(|a, b| a.ex_per_hour.total_cmp(&b.ex_per_hour))
                .cloned(),
            fastest_clear: rows
                .iter()
                .min_by(|a, b| a.avg_active_secs.total_cmp(&b.avg_active_secs))
                .cloned(),
            best_xp: rows
                .iter()
                .max_by(|a, b| {
                    a.avg_xp_mult_pct
                        .total_cmp(&b.avg_xp_mult_pct)
                        .then_with(|| a.total_level_ups.cmp(&b.total_level_ups))
                        .then_with(|| a.last_area_level.cmp(&b.last_area_level))
                })
                .cloned(),
        };

        rows.sort_by(|a, b| match sort {
            RankingSort::ProfitPerHour => b
                .ex_per_hour
                .total_cmp(&a.ex_per_hour)
                .then_with(|| b.total_value_ex.total_cmp(&a.total_value_ex)),
            RankingSort::FastestClear => a.avg_active_secs.total_cmp(&b.avg_active_secs),
            RankingSort::XpEfficiency => b
                .avg_xp_mult_pct
                .total_cmp(&a.avg_xp_mult_pct)
                .then_with(|| b.total_level_ups.cmp(&a.total_level_ups))
                .then_with(|| b.last_area_level.cmp(&a.last_area_level)),
            RankingSort::TotalLoot => b.total_value_ex.total_cmp(&a.total_value_ex),
            RankingSort::MostRuns => b
                .runs_count
                .cmp(&a.runs_count)
                .then_with(|| b.ex_per_hour.total_cmp(&a.ex_per_hour)),
        });

        (rows, winners)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_starts_pauses_in_town_resumes_same_portal_and_archives_next_dungeon() {
        let mut t = DungeonRunTracker::new_in_memory(RunHistoryStore::default());

        // 1) Enter Mausoleum of the Praetor (Instance 1001)
        let enter_lines = vec![
            r#"2026/12/21 18:50:05 1 1 [DEBUG Client 256] Client-Safe Instance ID = 1001"#.into(),
            r#"2026/12/21 18:50:05 1 1 [DEBUG Client 256] Generating level 9 area "G1_8" with seed 999"#.into(),
            r#"2026/12/21 18:50:05 1 1 [INFO Client 256] [SCENE] Set Source [Mausoleum of the Praetor]"#.into(),
            r#"2026/12/21 18:50:06 1 1 [INFO Client 256] [LOADING SCREEN] (Mausoleum of the Praetor) Duration = 1.50 seconds"#.into(),
        ];
        assert!(t.feed_log_lines(&enter_lines, 9, Some("Hero")));
        let run = t.active.as_ref().expect("run should auto-start");
        assert_eq!(run.zone_name, "Mausoleum of the Praetor");
        assert_eq!(run.area_level, 9);
        assert_eq!(run.status, RunStatus::Running);
        assert!((run.xp_mult_pct - 100.0).abs() < 0.1);

        // Log a drop + level-up inside the run
        t.log_quick_drop(1, None, "Mausoleum of the Praetor", 9, 9);
        t.feed_log_lines(
            &[r#"2026/12/21 18:51:00 1 1 [INFO Client 256] : Hero (Warrior) is now level 10"#.into()],
            9,
            Some("Hero"),
        );
        assert_eq!(t.active.as_ref().unwrap().level_ups, 1);

        // 2) Portal back to Clearfell Encampment -> MUST pause (NOT end!)
        let town_lines = vec![
            r#"2026/12/21 18:52:00 1 1 [DEBUG Client 256] Client-Safe Instance ID = 2002"#.into(),
            r#"2026/12/21 18:52:00 1 1 [DEBUG Client 256] Generating level 15 area "G1_town" with seed 1"#.into(),
            r#"2026/12/21 18:52:00 1 1 [INFO Client 256] [SCENE] Set Source [Clearfell Encampment]"#.into(),
        ];
        t.feed_log_lines(&town_lines, 10, Some("Hero"));
        assert_eq!(t.active.as_ref().unwrap().status, RunStatus::PausedTown);
        assert!(t.store.completed.is_empty());

        // 3) Re-enter the EXACT same Mausoleum portal (Instance 1001) -> MUST resume & count portal!
        let reenter = vec![
            r#"2026/12/21 18:52:20 1 1 [DEBUG Client 256] Client-Safe Instance ID = 1001"#.into(),
            r#"2026/12/21 18:52:20 1 1 [DEBUG Client 256] Generating level 9 area "G1_8" with seed 999"#.into(),
            r#"2026/12/21 18:52:20 1 1 [INFO Client 256] [SCENE] Set Source [Mausoleum of the Praetor]"#.into(),
        ];
        t.feed_log_lines(&reenter, 10, Some("Hero"));
        let r_resumed = t.active.as_ref().unwrap();
        assert_eq!(r_resumed.status, RunStatus::Running);
        assert_eq!(r_resumed.portals_used, 1);
        assert_eq!(r_resumed.loot.len(), 1);

        // 4) Enter a BRAND NEW dungeon (The Grim Tangle, Instance 3003) -> archives Mausoleum & starts new!
        let next_dungeon = vec![
            r#"2026/12/21 18:55:00 1 1 [DEBUG Client 256] Client-Safe Instance ID = 3003"#.into(),
            r#"2026/12/21 18:55:00 1 1 [DEBUG Client 256] Generating level 11 area "G1_6" with seed 555"#.into(),
            r#"2026/12/21 18:55:00 1 1 [INFO Client 256] [SCENE] Set Source [The Grim Tangle]"#.into(),
        ];
        t.feed_log_lines(&next_dungeon, 10, Some("Hero"));
        assert_eq!(t.active.as_ref().unwrap().zone_name, "The Grim Tangle");
        assert_eq!(t.store.completed.len(), 1);
        assert_eq!(t.store.completed[0].zone_name, "Mausoleum of the Praetor");
        assert_eq!(t.store.completed[0].total_value_ex, 1.0);
    }

    #[test]
    fn computes_best_farming_fastest_and_best_xp_dungeon_rankings() {
        let store = RunHistoryStore {
            completed: vec![
                CompletedDungeonRun {
                    zone_name: "Savannah".into(),
                    area_level: 79,
                    category: DungeonCategory::EndgameMap,
                    active_secs: 180.0,
                    xp_mult_pct: 100.0,
                    total_value_ex: 130.0,
                    ex_per_hour: 2600.0,
                    level_ups: 1,
                    ..Default::default()
                },
                CompletedDungeonRun {
                    zone_name: "Steaming Springs".into(),
                    area_level: 76,
                    category: DungeonCategory::EndgameMap,
                    active_secs: 110.0,
                    xp_mult_pct: 92.0,
                    total_value_ex: 22.0,
                    ex_per_hour: 720.0,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let t = DungeonRunTracker::new_in_memory(store);
        let (rows, winners) = t.compute_rankings(RankingSort::ProfitPerHour);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].zone_name, "Savannah");
        assert_eq!(winners.best_farming.unwrap().zone_name, "Savannah");
        assert_eq!(winners.fastest_clear.unwrap().zone_name, "Steaming Springs");
        assert_eq!(winners.best_xp.unwrap().zone_name, "Savannah");
    }

    #[test]
    fn computes_net_of_cost_liquid_profit_and_per_hour() {
        let mut t = DungeonRunTracker::new_in_memory(RunHistoryStore::default());
        t.active = Some(ActiveDungeonRun {
            zone_code: "MapSavannah".into(),
            zone_name: "Savannah".into(),
            area_level: 80,
            player_level_start: 85,
            instance_id: Some(1234),
            seed: Some(99),
            category: DungeonCategory::EndgameMap,
            status: RunStatus::PausedManual,
            started_at_label: "Dec 31 12:00".into(),
            active_accum: Duration::from_secs(180), // 3 minutes = 20 runs/hr
            active_started: None,
            town_accum: Duration::ZERO,
            town_started: None,
            loading_secs: 0.0,
            portals_used: 0,
            deaths: 0,
            level_ups: 0,
            xp_mult_pct: 100.0,
            waystone: None,
            loot: vec![
                RunLootEntry {
                    name: "Divine Orb".into(),
                    kind: DropKind::Currency,
                    quantity: 1,
                    unit_value_ex: 120.0,
                    source_hash: None,
                },
                RunLootEntry {
                    name: "Exalted Orb".into(),
                    kind: DropKind::Currency,
                    quantity: 10,
                    unit_value_ex: 1.0,
                    source_hash: None,
                },
                RunLootEntry {
                    name: "Regal Orb".into(),
                    kind: DropKind::Currency,
                    quantity: 20,
                    unit_value_ex: 0.25,
                    source_hash: None,
                },
            ],
        });
        // Gross = 120 + 10 + 5 = 135 ex; Entry cost = 15 ex
        t.set_active_run_entry_cost(15.0);
        t.set_liquid_only_min_ex(2.0);
        assert!((t.net_profit_ex(0.0) - 120.0).abs() < 1e-6);
        // Liquid (>= 2 ex): only Divine (120) -> 120 - 15 = 105 ex; over 180s -> 2100 ex/hr
        assert!((t.net_profit_ex(2.0) - 105.0).abs() < 1e-6);
        assert!((t.net_ex_per_hour(2.0) - 2100.0).abs() < 1e-3);

        let done = t.end_and_save_run().expect("saved run");
        assert!((t.completed_entry_cost(done.id) - 15.0).abs() < 1e-6);
        assert!((t.completed_net_profit_ex(&done, 2.0) - 105.0).abs() < 1e-6);
        assert!((t.completed_net_ex_per_hour(&done, 2.0) - 2100.0).abs() < 1e-3);
        assert!((t.session_net_profit_ex(2.0) - 105.0).abs() < 1e-6);
        assert!((t.session_net_ex_per_hour(2.0) - 2100.0).abs() < 1e-3);
        t.set_completed_entry_cost(done.id, 20.0);
        assert!((t.completed_net_profit_ex(&done, 2.0) - 100.0).abs() < 1e-6);
        assert!((t.active_run_entry_cost() - 0.0).abs() < 1e-6);
    }
}
