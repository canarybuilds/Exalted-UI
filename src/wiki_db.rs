//! Lightweight live Path of Exile 2 item database client backed by `poe2wiki.net` Cargo API.
//!
//! Fetches structured item metadata, exact drop sources (bosses, monsters/mobs, quests, NPCs,
//! zones, league mechanics, and global drop levels) with zero bundled database bloat and an
//! in-memory query + detail cache.

use anyhow::{anyhow, Result};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::actions::url_encode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InfoDbFilter {
    All,
    Unique,
    Gems,
    Quest,
    BossOrMob,
    Reward,
}

impl InfoDbFilter {
    pub const ALL: &'static [InfoDbFilter] = &[
        InfoDbFilter::All,
        InfoDbFilter::Unique,
        InfoDbFilter::Gems,
        InfoDbFilter::Quest,
        InfoDbFilter::BossOrMob,
        InfoDbFilter::Reward,
    ];

    pub fn label(self) -> &'static str {
        match self {
            InfoDbFilter::All => "All",
            InfoDbFilter::Unique => "Uniques",
            InfoDbFilter::Gems => "Gems & Skills",
            InfoDbFilter::Quest => "Quests",
            InfoDbFilter::BossOrMob => "Bosses",
            InfoDbFilter::Reward => "Rewards",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            InfoDbFilter::All => "all",
            InfoDbFilter::Unique => "unique",
            InfoDbFilter::Gems => "gems",
            InfoDbFilter::Quest => "quest",
            InfoDbFilter::BossOrMob => "boss_mob",
            InfoDbFilter::Reward => "reward",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "unique" | "uniques" => InfoDbFilter::Unique,
            "gems" | "gem" => InfoDbFilter::Gems,
            "quest" | "quests" => InfoDbFilter::Quest,
            "boss_mob" | "boss" | "bosses" => InfoDbFilter::BossOrMob,
            "reward" | "rewards" => InfoDbFilter::Reward,
            _ => InfoDbFilter::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DbEntryKind {
    Unique,
    Gem,
    GrantedSkill,
    Quest,
    Boss,
    Reward,
    Item,
}

impl DbEntryKind {
    pub fn id(self) -> &'static str {
        match self {
            DbEntryKind::Unique => "unique",
            DbEntryKind::Gem => "gem",
            DbEntryKind::GrantedSkill => "skill",
            DbEntryKind::Quest => "quest",
            DbEntryKind::Boss => "boss",
            DbEntryKind::Reward => "reward",
            DbEntryKind::Item => "item",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DbEntryKind::Unique => "Unique",
            DbEntryKind::Gem => "Gem",
            DbEntryKind::GrantedSkill => "Skill",
            DbEntryKind::Quest => "Quest",
            DbEntryKind::Boss => "Boss",
            DbEntryKind::Reward => "Reward",
            DbEntryKind::Item => "Item",
        }
    }
}

#[derive(Debug, Clone)]
pub struct QuestDetails {
    pub act_label: String,
    pub act_id: u8,
    pub optional: bool,
    pub quest_giver: String,
    pub zone: String,
    pub quest_item: Option<String>,
    pub reward_title: String,
    pub reward_lines: Vec<String>,
    pub is_irreversible_choice: bool,
    pub walkthrough_steps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BossDropEntry {
    pub name: String,
    pub base_type: String,
}

#[derive(Debug, Clone)]
pub struct BossDetails {
    pub category: String,
    pub arena: String,
    pub access_key: String,
    pub damage_types: String,
    pub mechanics: String,
    pub campaign_encounter_note: Option<String>,
    pub signature_drops: Vec<BossDropEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceCategory {
    Quest,
    MobOrBoss,
    Mechanic,
    GlobalDrop,
    Gemcutting,
    GrantedSkill,
    Reward,
    VendorOrSpecial,
}

impl SourceCategory {
    pub fn badge(self) -> &'static str {
        match self {
            SourceCategory::Quest => "QUEST",
            SourceCategory::MobOrBoss => "BOSS / MOB",
            SourceCategory::Mechanic => "ACTIVITY",
            SourceCategory::GlobalDrop => "WORLD DROP",
            SourceCategory::Gemcutting => "GEMCUTTING",
            SourceCategory::GrantedSkill => "GRANTED SKILL",
            SourceCategory::Reward => "REWARD",
            SourceCategory::VendorOrSpecial => "SPECIAL",
        }
    }
}

/// Rich Path of Exile 2 gem & granted-skill details (uncut gem tier, character level, Spirit cost,
/// support multiplier, weapon requirements, tags, and Jewel / Unique / Ascendancy sources).
#[derive(Debug, Clone)]
pub struct GemSkillDetails {
    pub kind_label: String,
    pub uncut_gem_requirement: Option<String>,
    pub gem_tier: Option<u32>,
    pub min_char_level: Option<u32>,
    pub primary_attribute: Option<String>,
    pub spirit_reservation: Option<u32>,
    pub cost_multiplier: Option<u32>,
    pub cast_time: Option<String>,
    pub max_level: Option<u32>,
    pub weapon_restriction: Option<String>,
    pub tags: Vec<String>,
    pub description: Option<String>,
    pub skill_id: Option<String>,
    pub granted_by: Vec<String>,
}

/// Official Path of Exile 2 Uncut Skill / Spirit Gem level → minimum character level required.
pub fn poe2_skill_gem_char_level(uncut_level: u32) -> u32 {
    match uncut_level {
        0 | 1 => 1,
        2 => 3,
        3 => 6,
        4 => 10,
        5 => 14,
        6 => 18,
        7 => 22,
        8 => 26,
        9 => 31,
        10 => 36,
        11 => 41,
        12 => 46,
        13 => 52,
        14 => 58,
        15 => 64,
        16 => 66,
        17 => 72,
        18 => 78,
        19 => 84,
        _ => 90,
    }
}

pub fn poe2_support_gem_tier_note(tier: u32) -> &'static str {
    match tier {
        1 => "Tier 1 Uncut Support Gem (Act 1+)",
        2 => "Tier 2 Uncut Support Gem (Act 2–3+)",
        3 => "Tier 3 Uncut Support Gem (Act 3–4+)",
        4 => "Tier 4 Uncut Support Gem (Endgame Maps)",
        5 => "Tier 5 Uncut Support Gem (High-Tier Maps)",
        _ => "Uncut Support Gem",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantedSkillInfo {
    /// Clean display header, e.g. `"Grants Skill: Level (1-20) Candlemaker's Incinerate"`
    pub header: String,
    /// Concise summary of what the granted skill does (resolved from the `skill` table)
    pub description: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WikiDbEntry {
    pub page_name: String,
    pub name: String,
    pub item_class: String,
    pub rarity: String,
    pub entry_kind: DbEntryKind,
    pub buyable: bool,
    pub base_item: Option<String>,
    pub required_level: Option<u32>,
    pub drop_level: Option<u32>,
    pub source_category: SourceCategory,
    pub source_short: String,
    pub where_to_find: Vec<String>,
    pub equipment_props: Vec<String>,
    pub granted_skills: Vec<GrantedSkillInfo>,
    pub stat_lines: Vec<String>,
    pub help_text: Option<String>,
    pub icon_url: Option<String>,
    pub icon_cache_key: Option<String>,
    pub wiki_url: String,
    pub poe2db_url: String,
    pub extra_notes: Option<String>,
    pub skill_details: Option<GemSkillDetails>,
    pub quest_details: Option<QuestDetails>,
    pub boss_details: Option<BossDetails>,
    pub match_reason: Option<String>,
}

impl WikiDbEntry {
    pub fn is_gem_or_skill(&self) -> bool {
        matches!(self.entry_kind, DbEntryKind::Gem | DbEntryKind::GrantedSkill)
            || self.skill_details.is_some()
            || self.item_class.contains("Gem")
            || self.item_class.contains("Skill")
    }

    pub fn is_local_world_entry(&self) -> bool {
        self.quest_details.is_some() || self.boss_details.is_some()
    }

    /// Merge resolved Jewel / Unique / Weapon / Ascendancy / Passive sources into this skill entry.
    pub fn apply_granted_sources(&mut self, sources: Vec<String>) {
        if sources.is_empty() {
            return;
        }
        let is_cuttable = self
            .skill_details
            .as_ref()
            .and_then(|d| d.uncut_gem_requirement.as_ref())
            .is_some();

        if let Some(ref mut det) = self.skill_details {
            for s in &sources {
                if !det.granted_by.iter().any(|x| x == s) {
                    det.granted_by.push(s.clone());
                }
            }
        }

        if is_cuttable {
            let line = format!("Also granted by: {}", sources.join(" · "));
            if !self.where_to_find.iter().any(|l| l == &line) {
                self.where_to_find.push(line);
            }
        } else {
            // Standalone / granted skill (not cut from an uncut gem): show exact sources prominently!
            self.source_category = SourceCategory::GrantedSkill;
            self.entry_kind = DbEntryKind::GrantedSkill;
            self.item_class = "Granted Skill".to_string();
            self.buyable = sources
                .iter()
                .any(|s| s.starts_with("Unique ") || s.starts_with("Jewel: ") || s.starts_with("Base "));
            if let Some(ref mut det) = self.skill_details {
                det.kind_label = if det.kind_label.contains("Meta") {
                    "Granted Meta Skill".to_string()
                } else {
                    "Granted Skill".to_string()
                };
            }
            if let Some(first) = sources.first() {
                self.source_short = first.clone();
            }
            let mut next_where = vec![
                "Not a cuttable gem — granted directly by:".to_string(),
            ];
            for s in sources {
                next_where.push(s);
            }
            self.where_to_find = next_where;
        }
    }
}

#[derive(Debug, Clone)]
pub struct WikiDbSearchResult {
    pub query: String,
    pub filter: InfoDbFilter,
    pub entries: Vec<WikiDbEntry>,
    pub elapsed_ms: u64,
    pub from_cache: bool,
}

pub struct WikiDbClient {
    http: ureq::Agent,
    search_cache: HashMap<(String, InfoDbFilter), (Instant, WikiDbSearchResult)>,
    detail_cache: HashMap<String, (Instant, String)>,
    skill_source_cache: HashMap<String, (Instant, Vec<String>)>,
    gem_enrich_cache: HashMap<String, (Instant, GemEnrichRecord)>,
    equip_enrich_cache: HashMap<String, (Instant, EquipEnrichRecord)>,
    skill_meta_cache: HashMap<String, (Instant, (String, Option<String>))>,
}

#[derive(Debug, Clone)]
struct GemEnrichRecord {
    gem_row: Option<Value>,
    skill_row: Option<Value>,
    level0_row: Option<Value>,
}

#[derive(Debug, Clone)]
struct EquipEnrichRecord {
    inherent_row: Option<Value>,
}

#[derive(Debug, Clone, Default)]
pub struct EquipmentDetailProps {
    pub equipment_props: Vec<String>,
    pub granted_skills: Vec<GrantedSkillInfo>,
}

impl WikiDbClient {
    pub fn new() -> Self {
        let http = crate::actions::http_agent_builder()
            .timeout(Duration::from_secs(10))
            .user_agent(&format!(
                "Exalted-UI/{} (https://github.com/canarybuilds/Exalted-UI)",
                env!("CARGO_PKG_VERSION")
            ))
            .build();
        Self {
            http,
            search_cache: HashMap::new(),
            detail_cache: HashMap::new(),
            skill_source_cache: HashMap::new(),
            gem_enrich_cache: HashMap::new(),
            equip_enrich_cache: HashMap::new(),
            skill_meta_cache: HashMap::new(),
        }
    }

    fn cargo_query(
        &self,
        tables: &str,
        join_on: Option<&str>,
        fields: &str,
        where_clause: &str,
        limit: usize,
    ) -> Result<Vec<Value>> {
        cargo_query_with(&self.http, tables, join_on, fields, where_clause, limit)
    }

    /// Search the live `poe2wiki.net` database like a search engine:
    /// a single keyword (or multi-word combo + PoE2 shorthand like `ms`, `es`, `crit`, `armor`)
    /// matches item names, classes, bases, stats/effects, skill descriptions, gem tags,
    /// quests, bosses, and mobs — ranked by relevance with "why it matched" snippets!
    pub fn search(&mut self, raw_query: &str, filter: InfoDbFilter) -> Result<WikiDbSearchResult> {
        let q = raw_query.trim();
        let cache_key = (q.to_ascii_lowercase(), filter);
        if let Some((ts, cached)) = self.search_cache.get(&cache_key) {
            if ts.elapsed() < Duration::from_secs(600) {
                let mut res = cached.clone();
                res.from_cache = true;
                res.elapsed_ms = 0;
                return Ok(res);
            }
        }

        let t0 = Instant::now();
        let tokens = tokenize_search_query(q);
        let local_hits = search_local_catalog(q, filter);

        // Rewards are 100% local (all 27 permanent POE2_ACT_REWARDS entries), and browsing
        // Quests or Bosses with an empty query returns the complete curated catalog instantly!
        if filter == InfoDbFilter::Reward
            || (tokens.is_empty() && matches!(filter, InfoDbFilter::Quest | InfoDbFilter::BossOrMob))
        {
            let mut entries = local_hits;
            rank_and_annotate_entries(&mut entries, q, &tokens);
            let result = WikiDbSearchResult {
                query: q.to_string(),
                filter,
                entries,
                elapsed_ms: t0.elapsed().as_millis() as u64,
                from_cache: false,
            };
            if self.search_cache.len() >= 48 {
                self.search_cache.clear();
            }
            self.search_cache
                .insert(cache_key, (Instant::now(), result.clone()));
            return Ok(result);
        }

        let fields = "_pageName=page,name,class,rarity,base_item,drop_enabled,is_drop_restricted,drop_level,required_level,required_strength,required_dexterity,required_intelligence,drop_text,help_text,stat_text,flavour_text,inventory_icon";

        let mut all_item_rows: Vec<Value> = Vec::new();
        let mut skill_rows: Vec<Value> = Vec::new();

        if tokens.is_empty() {
            let where_clause = build_cargo_where(q, filter);
            match self.cargo_query("items", None, fields, &where_clause, 45) {
                Ok(rows) => all_item_rows = rows,
                Err(e) if local_hits.is_empty() => return Err(e),
                Err(_) => {}
            }
        } else {
            // Lean 2-query parallel burst (keeps poe2wiki.net happy with zero 429 rate limits!):
            // 1) Full-text discovery across names, classes, bases, stats, effects, drops, help text
            // 2) Standalone granted skills (`skill` table) when searching All / Gems
            let w_full =
                build_cargo_where_tiered(q, filter, CargoSearchTier::FullTextDiscovery, true);
            let search_skills = matches!(filter, InfoDbFilter::All | InfoDbFilter::Gems);
            let w_skill = if search_skills {
                build_skill_table_where(&tokens, true)
            } else {
                String::new()
            };
            let sk_fields = "_pageName=page,active_skill_name,skill_id,description,stat_text,cast_time,item_class_restriction,max_level,skill_icon";

            let http_ref = &self.http;
            let (res_full, res_sk) = std::thread::scope(|s| {
                let h_full = s.spawn(|| {
                    cargo_query_with(http_ref, "items", None, fields, &w_full, 65)
                });
                let h_sk = s.spawn(|| {
                    if search_skills && !w_skill.is_empty() {
                        cargo_query_with(http_ref, "skill", None, sk_fields, &w_skill, 20)
                    } else {
                        Ok(Vec::new())
                    }
                });
                (
                    h_full.join().unwrap_or_else(|_| Ok(Vec::new())),
                    h_sk.join().unwrap_or_else(|_| Ok(Vec::new())),
                )
            });

            let full_hit_ceiling = match res_full {
                Ok(rows) => {
                    let ceiling = rows.len() >= 65;
                    all_item_rows.extend(rows);
                    ceiling
                }
                Err(e) => {
                    if res_sk.is_err() && local_hits.is_empty() {
                        return Err(e);
                    }
                    false
                }
            };
            if let Ok(rows) = res_sk {
                skill_rows = rows;
            }

            // Only run a follow-up A-Z Title/Base/Drop query when:
            // - the broad query hit the 65-row alphabetical cap (so late-alphabet names like
            //   `Fireball` or `Zarokh` never get cut off), OR
            // - broad discovery returned very few hits (e.g. searching a white base item name!).
            if full_hit_ceiling || all_item_rows.len() < 8 {
                let w_title =
                    build_cargo_where_tiered(q, filter, CargoSearchTier::TitleAndSource, true);
                if let Ok(rows) = self.cargo_query("items", None, fields, &w_title, 45) {
                    all_item_rows.extend(rows);
                }
            }

            // If searching Gems/All by a gem tag (e.g. `slam`, `warcry`, `minion`, `herald`) and
            // few gems surfaced yet, also query `skill_gems.gem_tags HOLDS LIKE`.
            let gem_count = all_item_rows
                .iter()
                .filter(|r| {
                    r.pointer("/title/class")
                        .and_then(|v| v.as_str())
                        .is_some_and(|c| c.contains("Gem"))
                })
                .count();
            if search_skills && gem_count < 6 {
                let w_gem_tags = build_gem_tags_join_where(&tokens, true);
                if !w_gem_tags.is_empty() {
                    let gem_join_fields = "items._pageName=page,items.name=name,items.class=class,items.rarity=rarity,items.base_item=base_item,items.drop_enabled=drop_enabled,items.is_drop_restricted=is_drop_restricted,items.drop_level=drop_level,items.required_level=required_level,items.required_strength=required_strength,items.required_dexterity=required_dexterity,items.required_intelligence=required_intelligence,items.drop_text=drop_text,items.help_text=help_text,items.stat_text=stat_text,items.flavour_text=flavour_text,items.inventory_icon=inventory_icon";
                    if let Ok(rows) = self.cargo_query(
                        "skill_gems,items",
                        Some("skill_gems._pageID=items._pageID"),
                        gem_join_fields,
                        &w_gem_tags,
                        20,
                    ) {
                        all_item_rows.extend(rows);
                    }
                }
            }

            // Also discover armours/weapons/uniques whose `inherent_skills` grant a skill matching
            // the query (e.g. searching `incinerate`, `herald`, `decompose`, `solar orb`, `flamewalker`)
            // ONLY when few equipment hits surfaced already (keeps poe2wiki request count ultra-lean!).
            if matches!(filter, InfoDbFilter::All | InfoDbFilter::Unique)
                && tokens.len() <= 2
                && all_item_rows.len() < 16
            {
                let w_inh = build_inherent_skills_join_where(&tokens, filter);
                if !w_inh.is_empty() {
                    let inh_join_fields = "items._pageName=page,items.name=name,items.class=class,items.rarity=rarity,items.base_item=base_item,items.drop_enabled=drop_enabled,items.is_drop_restricted=is_drop_restricted,items.drop_level=drop_level,items.required_level=required_level,items.required_strength=required_strength,items.required_dexterity=required_dexterity,items.required_intelligence=required_intelligence,items.drop_text=drop_text,items.help_text=help_text,items.stat_text=stat_text,items.flavour_text=flavour_text,items.inventory_icon=inventory_icon";
                    if let Ok(rows) = self.cargo_query(
                        "inherent_skills,items",
                        Some("inherent_skills._pageID=items._pageID"),
                        inh_join_fields,
                        &w_inh,
                        15,
                    ) {
                        all_item_rows.extend(rows);
                    }
                }
            }

            // Relaxed multi-keyword OR fallback if strict AND came up almost empty!
            if tokens.len() >= 2 && all_item_rows.len() + skill_rows.len() < 3 {
                let w_or =
                    build_cargo_where_tiered(q, filter, CargoSearchTier::FullTextDiscovery, false);
                if let Ok(rows) = self.cargo_query("items", None, fields, &w_or, 40) {
                    all_item_rows.extend(rows);
                }
            }
        }

        let mut entries = parse_and_merge_cargo_rows(&all_item_rows);
        if !skill_rows.is_empty() {
            merge_standalone_skill_rows(&mut entries, &skill_rows);
        }
        // Merge curated first-class Quests, Bosses & Campaign Rewards without duplicating names
        for local in local_hits {
            if !entries.iter().any(|e| {
                e.name.eq_ignore_ascii_case(&local.name) && e.entry_kind == local.entry_kind
            }) {
                entries.push(local);
            }
        }

        rank_and_annotate_entries(&mut entries, q, &tokens);
        entries.truncate(40);

        // Enrich all returned Skill/Spirit/Support/Meta gems with uncut gem tier, char level, Spirit & tags!
        self.enrich_gem_entries(&mut entries);

        // Enrich all returned Armours, Weapons & Equipment with granted skills (`inherent_skills`)
        // plus base Armour/Evasion/ES/DPS/Spirit properties so granted skills are NEVER missing!
        self.enrich_equipment_entries(&mut entries);

        // Re-annotate any entries that gained granted skills, equipment props, or gem details during enrichment
        if !tokens.is_empty() {
            for e in &mut entries {
                if e.match_reason.is_none() {
                    e.match_reason = build_match_reason_snippet(e, &tokens);
                }
            }
        }

        let result = WikiDbSearchResult {
            query: q.to_string(),
            filter,
            entries,
            elapsed_ms: t0.elapsed().as_millis() as u64,
            from_cache: false,
        };
        if self.search_cache.len() >= 48 {
            self.search_cache.clear();
        }
        self.search_cache
            .insert(cache_key, (Instant::now(), result.clone()));
        Ok(result)
    }

    fn enrich_gem_entries(&mut self, entries: &mut [WikiDbEntry]) {
        let gem_pages: Vec<String> = entries
            .iter()
            .filter(|e| {
                matches!(
                    e.item_class.as_str(),
                    "Skill Gem" | "Support Gem" | "Meta Skill Gem"
                )
            })
            .take(18)
            .map(|e| e.page_name.clone())
            .collect();
        if gem_pages.is_empty() {
            return;
        }

        let mut gem_rows: Vec<Value> = Vec::new();
        let mut skill_rows: Vec<Value> = Vec::new();
        let mut level0_rows: Vec<Value> = Vec::new();
        let mut missing_pages: Vec<String> = Vec::new();

        for page in &gem_pages {
            let key = page.to_ascii_lowercase();
            if let Some((ts, rec)) = self.gem_enrich_cache.get(&key) {
                if ts.elapsed() < Duration::from_secs(900) {
                    if let Some(ref r) = rec.gem_row {
                        gem_rows.push(r.clone());
                    }
                    if let Some(ref r) = rec.skill_row {
                        skill_rows.push(r.clone());
                    }
                    if let Some(ref r) = rec.level0_row {
                        level0_rows.push(r.clone());
                    }
                    continue;
                }
            }
            missing_pages.push(page.clone());
        }

        if !missing_pages.is_empty() {
            let in_list = build_cargo_in_list(&missing_pages);
            if !in_list.is_empty() {
                let where_in = format!("_pageName IN ({in_list})");
                let where_lv0 = format!("{where_in} AND level=0");
                let http_ref = &self.http;

                let (f_gem, f_sk, f_lv0) = std::thread::scope(|s| {
                    let h_gem = s.spawn(|| {
                        cargo_query_with(
                            http_ref,
                            "skill_gems",
                            None,
                            "_pageName=page,gem_tier,gem_tags,primary_attribute,gem_description",
                            &where_in,
                            40,
                        )
                        .unwrap_or_default()
                    });
                    let h_sk = s.spawn(|| {
                        cargo_query_with(
                            http_ref,
                            "skill",
                            None,
                            "_pageName=page,skill_id,cast_time,item_class_restriction,max_level,skill_icon,description",
                            &where_in,
                            40,
                        )
                        .unwrap_or_default()
                    });
                    let h_lv0 = s.spawn(|| {
                        cargo_query_with(
                            http_ref,
                            "skill_levels",
                            None,
                            "_pageName=page,spirit_reservation_flat,cost_multiplier,cooldown",
                            &where_lv0,
                            40,
                        )
                        .unwrap_or_default()
                    });
                    (
                        h_gem.join().unwrap_or_default(),
                        h_sk.join().unwrap_or_default(),
                        h_lv0.join().unwrap_or_default(),
                    )
                });

                if self.gem_enrich_cache.len() >= 180 {
                    self.gem_enrich_cache.clear();
                }
                let now = Instant::now();
                for page in &missing_pages {
                    let pk = page.to_ascii_lowercase();
                    let gr = f_gem
                        .iter()
                        .find(|r| {
                            r.pointer("/title/page")
                                .and_then(|v| v.as_str())
                                .is_some_and(|p| p.eq_ignore_ascii_case(page))
                        })
                        .cloned();
                    let sr = f_sk
                        .iter()
                        .find(|r| {
                            r.pointer("/title/page")
                                .and_then(|v| v.as_str())
                                .is_some_and(|p| p.eq_ignore_ascii_case(page))
                        })
                        .cloned();
                    let lr = f_lv0
                        .iter()
                        .find(|r| {
                            r.pointer("/title/page")
                                .and_then(|v| v.as_str())
                                .is_some_and(|p| p.eq_ignore_ascii_case(page))
                        })
                        .cloned();
                    self.gem_enrich_cache.insert(
                        pk,
                        (
                            now,
                            GemEnrichRecord {
                                gem_row: gr,
                                skill_row: sr,
                                level0_row: lr,
                            },
                        ),
                    );
                }

                gem_rows.extend(f_gem);
                skill_rows.extend(f_sk);
                level0_rows.extend(f_lv0);
            }
        }

        apply_batched_gem_enrichment(entries, &gem_rows, &skill_rows, &level0_rows);
    }

    /// Enrich top returned armours, weapons, shields, jewellery, and uniques with their granted
    /// skills (`inherent_skills` + resolved `skill` descriptions) using ONLY 1 lean batched query
    /// (and never caching on transient HTTP/429 errors!). Base Armour/Evasion/ES/Weapon DPS props
    /// are loaded lazily on-demand for the inspected item via `fetch_equipment_base_props` so
    /// searching stays snappy and never triggers `poe2wiki.net` 429 rate-limits.
    fn enrich_equipment_entries(&mut self, entries: &mut [WikiDbEntry]) {
        let equip_pages: Vec<String> = entries
            .iter()
            .filter(|e| !e.is_gem_or_skill() && !e.is_local_world_entry() && is_equipment_item_class(&e.item_class))
            .take(16)
            .map(|e| e.page_name.clone())
            .collect();
        if equip_pages.is_empty() {
            return;
        }

        let mut inherent_rows: Vec<Value> = Vec::new();
        let mut missing_pages: Vec<String> = Vec::new();

        for page in &equip_pages {
            let key = page.to_ascii_lowercase();
            if let Some((ts, rec)) = self.equip_enrich_cache.get(&key) {
                if ts.elapsed() < Duration::from_secs(900) {
                    if let Some(ref r) = rec.inherent_row {
                        inherent_rows.push(r.clone());
                    }
                    continue;
                }
            }
            missing_pages.push(page.clone());
        }

        if !missing_pages.is_empty() {
            let in_list = build_cargo_in_list(&missing_pages);
            if !in_list.is_empty() {
                let where_in = format!("_pageName IN ({in_list})");
                if let Ok(f_inh) = self.cargo_query(
                    "inherent_skills",
                    None,
                    "_pageName=page,inherent_skills_ids,inherent_skills_text",
                    &where_in,
                    40,
                ) {
                    if self.equip_enrich_cache.len() >= 220 {
                        self.equip_enrich_cache.clear();
                    }
                    let now = Instant::now();
                    for page in &missing_pages {
                        let pk = page.to_ascii_lowercase();
                        let ir = f_inh
                            .iter()
                            .find(|r| {
                                r.pointer("/title/page")
                                    .and_then(|v| v.as_str())
                                    .is_some_and(|p| p.eq_ignore_ascii_case(page))
                            })
                            .cloned();
                        self.equip_enrich_cache
                            .insert(pk, (now, EquipEnrichRecord { inherent_row: ir }));
                    }
                    inherent_rows.extend(f_inh);
                }
            }
        }

        let skill_meta = self.resolve_skill_ids_metadata(&inherent_rows);
        apply_batched_equipment_enrichment(entries, &inherent_rows, &[], &[], &skill_meta);
    }

    fn resolve_skill_ids_metadata(
        &mut self,
        inherent_rows: &[Value],
    ) -> HashMap<String, (String, Option<String>)> {
        let mut skill_meta: HashMap<String, (String, Option<String>)> = HashMap::new();
        let mut missing_skill_ids: Vec<String> = Vec::new();
        for row in inherent_rows {
            if let Some(t) = row.get("title").and_then(|v| v.as_object()) {
                let ids_raw = cargo_str(t, "inherent skills ids");
                for raw_id in ids_raw.split(',') {
                    let sid = raw_id.trim();
                    if sid.is_empty() {
                        continue;
                    }
                    let lk = sid.to_ascii_lowercase();
                    if skill_meta.contains_key(&lk) {
                        continue;
                    }
                    if let Some((ts, cached)) = self.skill_meta_cache.get(&lk) {
                        if ts.elapsed() < Duration::from_secs(900) {
                            skill_meta.insert(lk, cached.clone());
                            continue;
                        }
                    }
                    if !missing_skill_ids.iter().any(|x| x.eq_ignore_ascii_case(sid)) {
                        missing_skill_ids.push(sid.to_string());
                    }
                }
            }
        }

        if !missing_skill_ids.is_empty() {
            let in_ids = build_cargo_in_list(&missing_skill_ids);
            if !in_ids.is_empty() {
                let where_sk = format!("skill_id IN ({in_ids})");
                if let Ok(rows) = self.cargo_query(
                    "skill",
                    None,
                    "_pageName=page,skill_id,active_skill_name,description",
                    &where_sk,
                    40,
                ) {
                    if self.skill_meta_cache.len() >= 200 {
                        self.skill_meta_cache.clear();
                    }
                    let now = Instant::now();
                    for row in rows {
                        if let Some(t) = row.get("title").and_then(|v| v.as_object()) {
                            let sid = cargo_str(t, "skill id");
                            if sid.is_empty() {
                                continue;
                            }
                            let active = cargo_str(t, "active skill name");
                            let page = cargo_str(t, "page");
                            let nm = if !active.is_empty() { active } else { page };
                            let desc = t
                                .get("description")
                                .and_then(|v| v.as_str())
                                .map(clean_poe2wiki_markup)
                                .filter(|s| !s.is_empty());
                            if !nm.is_empty() {
                                let lk = sid.to_ascii_lowercase();
                                let pair = (nm, desc);
                                self.skill_meta_cache.insert(lk.clone(), (now, pair.clone()));
                                skill_meta.insert(lk, pair);
                            }
                        }
                    }
                }
            }
        }
        skill_meta
    }

    /// Lazily fetch base Armour/Evasion/ES/Move Speed or Weapon DPS/APS/Crit/Spirit (plus retry
    /// `inherent_skills` if needed) for ONE selected equipment item!
    pub fn fetch_equipment_detail_props(
        &mut self,
        page_name: &str,
        item_class: &str,
        needs_granted_skills: bool,
    ) -> EquipmentDetailProps {
        let mut out = EquipmentDetailProps::default();
        if page_name.trim().is_empty() || !is_equipment_item_class(item_class) {
            return out;
        }
        let in_list = build_cargo_in_list(&[page_name.to_string()]);
        if in_list.is_empty() {
            return out;
        }
        let where_in = format!("_pageName IN ({in_list})");
        let cls_low = item_class.to_ascii_lowercase();
        let is_armour = cls_low.contains("armour")
            || cls_low.contains("gloves")
            || cls_low.contains("boots")
            || cls_low.contains("helmet")
            || cls_low.contains("shield")
            || cls_low.contains("buckler")
            || cls_low.contains("focus");
        let is_weapon = !is_armour
            && !cls_low.contains("ring")
            && !cls_low.contains("amulet")
            && !cls_low.contains("belt")
            && !cls_low.contains("quiver")
            && !cls_low.contains("jewel");

        if is_armour {
            if let Ok(rows) = self.cargo_query(
                "armours",
                None,
                "_pageName=page,armour_range_text,evasion_range_text,energy_shield_range_text,movement_speed",
                &where_in,
                4,
            ) {
                if let Some(t) = rows
                    .first()
                    .and_then(|r| r.get("title"))
                    .and_then(|v| v.as_object())
                {
                    let ar = cargo_str(t, "armour range text");
                    let ev = cargo_str(t, "evasion range text");
                    let es = cargo_str(t, "energy shield range text");
                    let ms = cargo_str(t, "movement speed");
                    if is_nonzero_stat_str(&ar) {
                        out.equipment_props.push(format!("Armour {ar}"));
                    }
                    if is_nonzero_stat_str(&ev) {
                        out.equipment_props.push(format!("Evasion {ev}"));
                    }
                    if is_nonzero_stat_str(&es) {
                        out.equipment_props.push(format!("ES {es}"));
                    }
                    if is_nonzero_stat_str(&ms) {
                        let pct = if ms.ends_with('%') { ms } else { format!("{ms}%") };
                        out.equipment_props.push(format!("Move {pct}"));
                    }
                }
            }
        } else if is_weapon {
            if let Ok(rows) = self.cargo_query(
                "weapons",
                None,
                "_pageName=page,dps_range_text,attack_speed,critical_strike_chance,spirit_range_text",
                &where_in,
                4,
            ) {
                if let Some(t) = rows
                    .first()
                    .and_then(|r| r.get("title"))
                    .and_then(|v| v.as_object())
                {
                    let dps = cargo_str(t, "dps range text");
                    let aps = cargo_str(t, "attack speed");
                    let crit = cargo_str(t, "critical strike chance");
                    let sp = cargo_str(t, "spirit range text");
                    if is_nonzero_stat_str(&dps) {
                        out.equipment_props.push(format!("DPS {dps}"));
                    }
                    if is_nonzero_stat_str(&aps) {
                        out.equipment_props.push(format!("APS {aps}"));
                    }
                    if is_nonzero_stat_str(&crit) {
                        let pct = if crit.ends_with('%') { crit } else { format!("{crit}%") };
                        out.equipment_props.push(format!("Crit {pct}"));
                    }
                    if is_nonzero_stat_str(&sp) {
                        out.equipment_props.push(format!("Spirit {sp}"));
                    }
                }
            }
        }

        if needs_granted_skills {
            if let Ok(inh_rows) = self.cargo_query(
                "inherent_skills",
                None,
                "_pageName=page,inherent_skills_ids,inherent_skills_text",
                &where_in,
                4,
            ) {
                let skill_meta = self.resolve_skill_ids_metadata(&inh_rows);
                if let Some(t) = inh_rows
                    .first()
                    .and_then(|r| r.get("title"))
                    .and_then(|v| v.as_object())
                {
                    out.granted_skills = parse_granted_skills_from_row(t, &skill_meta);
                }
            }
        }

        out
    }

    /// Resolve exact grant sources for a Skill or Gem (Jewels, Unique Items, Base Weapons,
    /// Ascendancy Notables, or Passive Tree Skills).
    pub fn fetch_skill_sources(
        &mut self,
        skill_name: &str,
        skill_id: Option<&str>,
    ) -> Vec<String> {
        let key = format!(
            "{}::{}",
            skill_name.trim().to_ascii_lowercase(),
            skill_id.unwrap_or("")
        );
        if let Some((ts, cached)) = self.skill_source_cache.get(&key) {
            if ts.elapsed() < Duration::from_secs(900) {
                return cached.clone();
            }
        }

        let mut sources: Vec<String> = Vec::new();
        let mut push_unique = |s: String| {
            if !s.is_empty() && !sources.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
                sources.push(s);
            }
        };

        let safe_name = escape_cargo_like(skill_name);
        let safe_id = skill_id.map(escape_cargo_like).unwrap_or_default();

        // 1) Items & Jewels granting this skill inherently (`inherent_skills` JOIN `items`)
        if !safe_id.is_empty() || !safe_name.is_empty() {
            let where_inh = if !safe_id.is_empty() && !safe_name.is_empty() {
                format!(
                    "items.is_in_game=1 AND (inherent_skills.inherent_skills_ids HOLDS '{safe_id}' OR inherent_skills.inherent_skills_text LIKE '%{safe_name}%')"
                )
            } else if !safe_id.is_empty() {
                format!(
                    "items.is_in_game=1 AND inherent_skills.inherent_skills_ids HOLDS '{safe_id}'"
                )
            } else {
                format!(
                    "items.is_in_game=1 AND inherent_skills.inherent_skills_text LIKE '%{safe_name}%'"
                )
            };
            if let Ok(rows) = self.cargo_query(
                "inherent_skills,items",
                Some("inherent_skills._pageID=items._pageID"),
                "items.name=name,items.class=class,items.rarity=rarity",
                &where_inh,
                12,
            ) {
                for row in rows {
                    if let Some(t) = row.get("title").and_then(|v| v.as_object()) {
                        let nm = cargo_str(t, "name");
                        let cls = cargo_str(t, "class");
                        let rar = cargo_str(t, "rarity");
                        if nm.is_empty() {
                            continue;
                        }
                        let formatted = format_item_grant_source(&nm, &cls, &rar);
                        push_unique(formatted);
                    }
                }
            }
        }

        // 2) Jewels referencing or granting this specific skill in `items`
        if !safe_name.is_empty() {
            let where_jewel = format!(
                "is_in_game=1 AND class LIKE '%Jewel%' AND stat_text LIKE '%{safe_name}%'"
            );
            if let Ok(rows) =
                self.cargo_query("items", None, "name,class,rarity", &where_jewel, 8)
            {
                for row in rows {
                    if let Some(t) = row.get("title").and_then(|v| v.as_object()) {
                        let nm = cargo_str(t, "name");
                        let rar = cargo_str(t, "rarity");
                        if !nm.is_empty() {
                            push_unique(format_item_grant_source(&nm, "Jewel", &rar));
                        }
                    }
                }
            }
        }

        // 3) Ascendancy Notables & Passive Tree Skills (`passive_skills`)
        if !safe_name.is_empty() {
            let where_pass = format!(
                "stat_text LIKE '%Grants Skill%' AND stat_text LIKE '%{safe_name}%'"
            );
            if let Ok(rows) = self.cargo_query(
                "passive_skills",
                None,
                "name,ascendancy_class,is_keystone",
                &where_pass,
                8,
            ) {
                for row in rows {
                    if let Some(t) = row.get("title").and_then(|v| v.as_object()) {
                        let nm = cargo_str(t, "name");
                        let asc = cargo_str(t, "ascendancy class");
                        let is_ks = cargo_str(t, "is keystone") == "1";
                        if nm.is_empty() {
                            continue;
                        }
                        if !asc.is_empty() {
                            push_unique(format!("Ascendancy ({asc}): {nm}"));
                        } else if is_ks {
                            push_unique(format!(
                                "Keystone Passive: {nm} (Passive Tree or Keystone Jewel)"
                            ));
                        } else {
                            push_unique(format!(
                                "Passive Notable: {nm} (Passive Tree or Notable Jewel)"
                            ));
                        }
                    }
                }
            }
        }

        sources.truncate(8);
        if self.skill_source_cache.len() >= 64 {
            self.skill_source_cache.clear();
        }
        self.skill_source_cache
            .insert(key, (Instant::now(), sources.clone()));
        sources
    }

    /// Lazily fetch concise quest / acquisition / usage notes from the item's wiki page when selected.
    pub fn fetch_page_notes(&mut self, page_name: &str) -> Option<String> {
        let key = page_name.trim().to_string();
        if key.is_empty() {
            return None;
        }
        if let Some((ts, cached)) = self.detail_cache.get(&key) {
            if ts.elapsed() < Duration::from_secs(900) {
                return if cached.is_empty() {
                    None
                } else {
                    Some(cached.clone())
                };
            }
        }

        let url = format!(
            "https://www.poe2wiki.net/w/api.php?action=query&titles={}&prop=extracts&explaintext=1&exsectionformat=plain&exchars=900&format=json",
            url_encode(&key),
        );
        let resp = self.http.get(&url).call().ok()?;
        let mut raw_body = Vec::with_capacity(8 * 1024);
        resp.into_reader()
            .take(512 * 1024)
            .read_to_end(&mut raw_body)
            .ok()?;
        let val: Value = serde_json::from_slice(&raw_body).ok()?;
        let pages = val.get("query")?.get("pages")?.as_object()?;
        let raw_ext = pages
            .values()
            .next()
            .and_then(|p| p.get("extract"))
            .and_then(|e| e.as_str())
            .unwrap_or("");
        let cleaned = extract_concise_wiki_notes(raw_ext);
        if self.detail_cache.len() >= 64 {
            self.detail_cache.clear();
        }
        self.detail_cache
            .insert(key, (Instant::now(), cleaned.clone()));
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned)
        }
    }
}

fn cargo_query_with(
    http: &ureq::Agent,
    tables: &str,
    join_on: Option<&str>,
    fields: &str,
    where_clause: &str,
    limit: usize,
) -> Result<Vec<Value>> {
    let mut url = format!(
        "https://www.poe2wiki.net/w/api.php?action=cargoquery&tables={}&fields={}&where={}&limit={}&format=json",
        url_encode(tables),
        url_encode(fields),
        url_encode(where_clause),
        limit,
    );
    if let Some(j) = join_on {
        url.push_str("&join_on=");
        url.push_str(&url_encode(j));
    }
    let resp = match http.get(&url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(429, _)) => {
            std::thread::sleep(Duration::from_millis(650));
            http.get(&url).call().map_err(|e| match e {
                ureq::Error::Status(429, _) => {
                    anyhow!("PoE2 Wiki is busy for a moment — please wait a second and try again.")
                }
                other => anyhow!("Could not reach PoE2 Wiki database: {other}"),
            })?
        }
        Err(e) => return Err(anyhow!("Could not reach PoE2 Wiki database: {e}")),
    };
    let mut raw_body = Vec::with_capacity(32 * 1024);
    resp.into_reader()
        .take(2 * 1024 * 1024)
        .read_to_end(&mut raw_body)
        .map_err(|e| anyhow!("Failed reading PoE2 Wiki response: {e}"))?;
    let val: Value = serde_json::from_slice(&raw_body)
        .map_err(|e| anyhow!("Invalid PoE2 Wiki JSON response: {e}"))?;
    Ok(val
        .get("cargoquery")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchTokenGroup {
    pub raw: String,
    pub variants: Vec<String>,
}

fn expand_poe2_keyword(tok: &str) -> Vec<String> {
    let low = tok.to_ascii_lowercase();
    let expanded: &[&str] = match low.as_str() {
        "armor" => &["armor", "armour"],
        "armour" => &["armour"],
        "chest" => &["body armour"],
        "ms" => &["movement speed"],
        "es" => &["energy shield"],
        "hp" => &["life"],
        "mf" | "iir" => &["rarity of items"],
        "res" | "resist" | "resists" => &["resistance"],
        "crit" | "crits" => &["critical"],
        "ele" => &["elemental"],
        "phys" => &["physical"],
        "dps" | "dmg" => &["damage"],
        "str" => &["strength"],
        "dex" => &["dexterity"],
        "int" => &["intelligence"],
        "ias" | "as" => &["attack speed"],
        "fcr" | "cs" => &["cast speed"],
        "aoe" => &["area of effect", "aoe"],
        "dot" => &["damage over time"],
        "cdr" | "cd" => &["cooldown"],
        "burn" | "burning" => &["burn", "ignite"],
        "bleed" | "bleeding" => &["bleed"],
        "poison" | "poisoned" => &["poison"],
        "shock" | "shocked" => &["shock"],
        "freeze" | "frozen" => &["freeze", "frozen"],
        "chill" | "chilled" => &["chill"],
        "stun" | "stunned" => &["stun"],
        "summon" | "summoner" | "skeleton" | "skeletons" => &[tok, "minion"],
        "map" | "maps" => &["waystone"],
        "2h" => &["two hand"],
        "1h" => &["one hand"],
        "ring" | "rings" => &["ring"],
        "boot" | "boots" => &["boots"],
        "glove" | "gloves" => &["gloves"],
        "helm" | "helmet" | "helmets" => &["helmet"],
        "belt" | "belts" => &["belt"],
        "amulet" | "amulets" => &["amulet"],
        "shield" | "shields" => &["shield"],
        "quiver" | "quivers" => &["quiver"],
        "wand" | "wands" => &["wand"],
        "staff" | "staves" => &["staff"],
        "bow" | "bows" => &["bow"],
        "crossbow" | "crossbows" => &["crossbow"],
        "mace" | "maces" => &["mace"],
        "spear" | "spears" => &["spear"],
        "sword" | "swords" => &["sword"],
        "axe" | "axes" => &["axe"],
        "dagger" | "daggers" => &["dagger"],
        "claw" | "claws" => &["claw"],
        "sceptre" | "sceptres" | "scepter" | "scepters" => &["sceptre"],
        "jewel" | "jewels" => &["jewel"],
        "charm" | "charms" => &["charm"],
        "flask" | "flasks" => &["flask"],
        "rune" | "runes" => &["rune"],
        "omen" | "omens" => &["omen"],
        "essence" | "essences" => &["essence"],
        "orb" | "orbs" => &["orb"],
        "gem" | "gems" => &["gem"],
        "skill" | "skills" => &["skill"],
        "support" | "supports" => &["support"],
        "unique" | "uniques" => &["unique"],
        "quest" | "quests" => &["quest"],
        "boss" | "bosses" => &["boss", "drops from"],
        "minions" => &["minion"],
        "curses" => &["curse"],
        "totems" => &["totem"],
        "warcry" | "warcries" => &["warcry"],
        "slams" => &["slam"],
        "heralds" => &["herald"],
        "charges" => &["charge"],
        _ => &[tok],
    };
    let mut out = Vec::new();
    for v in expanded {
        let s = v.trim().to_string();
        if !s.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(&s)) {
            out.push(s);
        }
    }
    out
}

/// Tokenize a free-text query into search-engine keyword groups (supporting quoted phrases,
/// plural normalization, stopword trimming, and common PoE2 abbreviations like `ms`, `es`, `crit`).
pub fn tokenize_search_query(query: &str) -> Vec<SearchTokenGroup> {
    const STOPWORDS: &[&str] = &[
        "for", "with", "the", "of", "in", "from", "on", "a", "an", "to", "by", "and",
    ];
    let mut raw_tokens: Vec<String> = Vec::new();
    let mut chars = query.trim().chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            chars.next();
            let mut phrase = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                phrase.push(c);
            }
            let p = phrase.trim().to_string();
            if !p.is_empty() {
                raw_tokens.push(p);
            }
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || c == '"' {
                    break;
                }
                word.push(c);
                chars.next();
            }
            let cleaned = word
                .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-' && c != '+')
                .to_string();
            if !cleaned.is_empty() {
                raw_tokens.push(cleaned);
            }
        }
    }

    let has_content_word = raw_tokens
        .iter()
        .any(|t| !STOPWORDS.contains(&t.to_ascii_lowercase().as_str()));
    let mut groups: Vec<SearchTokenGroup> = Vec::new();
    for tok in raw_tokens {
        let low = tok.to_ascii_lowercase();
        if has_content_word && STOPWORDS.contains(&low.as_str()) {
            continue;
        }
        let variants = if tok.contains(' ') {
            vec![tok.clone()]
        } else {
            expand_poe2_keyword(&tok)
        };
        if !variants.is_empty() {
            groups.push(SearchTokenGroup { raw: tok, variants });
            if groups.len() >= 4 {
                break;
            }
        }
    }
    groups
}

/// Returns true if `text` matches any expanded search keyword in `query` (case-insensitive).
pub fn text_matches_search_query(text: &str, query: &str) -> bool {
    let tokens = tokenize_search_query(query);
    if tokens.is_empty() {
        return false;
    }
    let low = text.to_ascii_lowercase();
    tokens.iter().any(|g| {
        g.variants
            .iter()
            .any(|v| low.contains(&v.to_ascii_lowercase()))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CargoSearchTier {
    /// High-precision title, base item, class, and drop source match (A–Z complete!).
    TitleAndSource,
    /// Full-text search-engine discovery across stats, effects, help text, classes, and drops.
    FullTextDiscovery,
}

fn escape_cargo_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\'' | '"' | '\\' | '%' | '_' | ';' => {
                if ch == '\'' {
                    out.push_str("\\'");
                } else if ch == ' ' {
                    out.push(' ');
                }
            }
            c if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn build_token_predicate(group: &SearchTokenGroup, cols: &[&str]) -> Option<String> {
    let mut alts: Vec<String> = Vec::new();
    for v in &group.variants {
        let safe = escape_cargo_like(v);
        if safe.is_empty() {
            continue;
        }
        for col in cols {
            alts.push(format!("{col} LIKE '%{safe}%'"));
        }
    }
    if alts.is_empty() {
        None
    } else {
        Some(format!("({})", alts.join(" OR ")))
    }
}

fn build_skill_table_where(tokens: &[SearchTokenGroup], require_all: bool) -> String {
    let cols = ["active_skill_name", "_pageName", "description", "stat_text"];
    let clauses: Vec<String> = tokens
        .iter()
        .filter_map(|g| build_token_predicate(g, &cols))
        .collect();
    if clauses.is_empty() {
        return String::new();
    }
    let joiner = if require_all { " AND " } else { " OR " };
    format!("({})", clauses.join(joiner))
}

fn build_gem_tags_join_where(tokens: &[SearchTokenGroup], require_all: bool) -> String {
    let mut clauses: Vec<String> = Vec::new();
    for g in tokens {
        let mut alts: Vec<String> = Vec::new();
        for v in &g.variants {
            let safe = escape_cargo_like(v);
            if safe.is_empty() {
                continue;
            }
            alts.push(format!("skill_gems.gem_tags HOLDS LIKE '%{safe}%'"));
            alts.push(format!("skill_gems.gem_description LIKE '%{safe}%'"));
        }
        if !alts.is_empty() {
            clauses.push(format!("({})", alts.join(" OR ")));
        }
    }
    if clauses.is_empty() {
        return String::new();
    }
    let joiner = if require_all { " AND " } else { " OR " };
    format!("items.is_in_game=1 AND ({})", clauses.join(joiner))
}

fn build_inherent_skills_join_where(
    tokens: &[SearchTokenGroup],
    filter: InfoDbFilter,
) -> String {
    let mut clauses: Vec<String> = Vec::new();
    for g in tokens {
        let mut alts: Vec<String> = Vec::new();
        for v in &g.variants {
            let safe = escape_cargo_like(v);
            if safe.is_empty() {
                continue;
            }
            alts.push(format!(
                "inherent_skills.inherent_skills_text LIKE '%{safe}%'"
            ));
            alts.push(format!(
                "inherent_skills.inherent_skills_ids LIKE '%{safe}%'"
            ));
        }
        if !alts.is_empty() {
            clauses.push(format!("({})", alts.join(" OR ")));
        }
    }
    if clauses.is_empty() {
        return String::new();
    }
    let mut parts = vec!["items.is_in_game=1".to_string()];
    if filter == InfoDbFilter::Unique {
        parts.push("items.rarity='Unique'".to_string());
    }
    parts.push(format!("({})", clauses.join(" AND ")));
    parts.join(" AND ")
}

fn build_cargo_where_tiered(
    query: &str,
    filter: InfoDbFilter,
    tier: CargoSearchTier,
    require_all: bool,
) -> String {
    let mut parts: Vec<String> = vec![
        "is_in_game=1".to_string(),
        "class != 'Cosmetic Item'".to_string(),
        "class != 'Microtransaction'".to_string(),
        "class != 'Hideout Doodad'".to_string(),
    ];

    match filter {
        InfoDbFilter::All => {
            if tier == CargoSearchTier::FullTextDiscovery {
                // Prioritize Uniques, Gems, Currency, Jewels, Runes, Omens, and Quest items so
                // 1-word stat searches (`spirit`, `ms`, `fire`, `thorns`, `crit`) surface iconic
                // build-defining gear & gems instead of 60 white normal base types!
                parts.push(
                    "(rarity='Unique' OR class IN ('Skill Gem','Support Gem','Meta Skill Gem','Uncut Skill Gem','Uncut Spirit Gem','Uncut Support Gem','Currency Item','Augment','Omen','Socketable','Quest Item','Jewel'))"
                        .to_string(),
                );
            }
        }
        InfoDbFilter::Unique => parts.push("rarity='Unique'".to_string()),
        InfoDbFilter::Quest => parts.push(
            "(class='Quest Item' OR drop_text LIKE '%quest%' OR drop_text LIKE '%Obtained from%' OR drop_text LIKE '%speaking to%')"
                .to_string(),
        ),
        InfoDbFilter::BossOrMob => parts.push(
            "(drop_text LIKE '%Drops from%' OR drop_text LIKE '%drop randomly from%' OR drop_text LIKE '%defeating%' OR is_drop_restricted=1)"
                .to_string(),
        ),
        InfoDbFilter::Gems => parts.push(
            "(class='Skill Gem' OR class='Support Gem' OR class='Meta Skill Gem' OR class='Uncut Skill Gem' OR class='Uncut Spirit Gem' OR class='Uncut Support Gem')"
                .to_string(),
        ),
        InfoDbFilter::Reward => parts.push("class='Quest Item'".to_string()),
    }

    let tokens = tokenize_search_query(query);
    if !tokens.is_empty() {
        let cols: &[&str] = match tier {
            CargoSearchTier::TitleAndSource => &["name", "base_item", "class", "drop_text"],
            CargoSearchTier::FullTextDiscovery => &[
                "name",
                "base_item",
                "class",
                "rarity",
                "stat_text",
                "drop_text",
                "help_text",
            ],
        };
        let clauses: Vec<String> = tokens
            .iter()
            .filter_map(|g| build_token_predicate(g, cols))
            .collect();
        if !clauses.is_empty() {
            let joiner = if require_all { " AND " } else { " OR " };
            parts.push(format!("({})", clauses.join(joiner)));
        }
    } else if filter == InfoDbFilter::All {
        // Default discovery when clicking Search with empty query: show notable drop-restricted & quest items!
        parts.push("(drop_text IS NOT NULL AND drop_text != '')".to_string());
    }

    parts.join(" AND ")
}

pub fn build_cargo_where(query: &str, filter: InfoDbFilter) -> String {
    build_cargo_where_tiered(query, filter, CargoSearchTier::FullTextDiscovery, true)
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// Strip MediaWiki hoverboxes, `[[File:...]]`, HTML spans, and wiki links into clean plain text.
pub fn clean_poe2wiki_markup(raw: &str) -> String {
    static HOVER_DISPLAY_RE: OnceLock<Regex> = OnceLock::new();
    static FILE_LINK_RE: OnceLock<Regex> = OnceLock::new();
    static WIKI_PIPE_RE: OnceLock<Regex> = OnceLock::new();
    static WIKI_SIMPLE_RE: OnceLock<Regex> = OnceLock::new();
    static BR_RE: OnceLock<Regex> = OnceLock::new();
    static HTML_TAG_RE: OnceLock<Regex> = OnceLock::new();

    let mut text = decode_html_entities(raw);

    // Remove verbose item hoverbox tooltips embedded inside drop_text (keep only activator item name!)
    let hover_re = HOVER_DISPLAY_RE.get_or_init(|| {
        Regex::new(r#"(?s)<span[^>]*class="[^"]*hoverbox__display[^"]*"[^>]*>.*?</span>\s*</span>\s*</span>"#)
            .unwrap()
    });
    text = hover_re.replace_all(&text, "").into_owned();

    // If any hoverbox__display still remains up to the next File icon inside hoverbox, strip cleanly
    if let Some(pos) = text.find("hoverbox__display") {
        if let Some(tag_start) = text[..pos].rfind('<') {
            if let Some(after) = text[pos..].find("</span></span></span>") {
                text.replace_range(tag_start..pos + after + "</span></span></span>".len(), "");
            } else if let Some(after) = text[pos..].find("class=\"item-icon\"") {
                if let Some(end_sp) = text[pos + after..].find("</span>") {
                    text.replace_range(tag_start..pos + after + end_sp + 7, "");
                }
            }
        }
    }

    let br_re = BR_RE.get_or_init(|| {
        Regex::new(r#"(?i)<br\s*/?>|<span[^>]*item-stat-separator[^>]*></span>"#).unwrap()
    });
    text = br_re.replace_all(&text, "\n").into_owned();

    let file_re = FILE_LINK_RE.get_or_init(|| Regex::new(r"\[\[File:[^\]]+\]\]").unwrap());
    text = file_re.replace_all(&text, "").into_owned();

    let pipe_re = WIKI_PIPE_RE.get_or_init(|| Regex::new(r"\[\[[^\]|]+\|([^\]]+)\]\]").unwrap());
    text = pipe_re.replace_all(&text, "$1").into_owned();

    let simple_re = WIKI_SIMPLE_RE.get_or_init(|| Regex::new(r"\[\[([^\]]+)\]\]").unwrap());
    text = simple_re.replace_all(&text, "$1").into_owned();

    let tag_re = HTML_TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    text = tag_re.replace_all(&text, "").into_owned();

    // Collapse horizontal whitespace while preserving intentional newlines
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n")
}

fn classify_source(
    drop_text: &str,
    item_class: &str,
    drop_enabled: bool,
    is_drop_restricted: bool,
    drop_level: Option<u32>,
) -> (SourceCategory, String, Vec<String>) {
    let dt = drop_text.trim();
    let low = dt.to_ascii_lowercase();

    if !dt.is_empty() {
        let cat = if low.contains("quest")
            || low.contains("speaking to")
            || (low.contains("obtained from") && !low.contains("defeating"))
        {
            SourceCategory::Quest
        } else if low.contains("drops from")
            || low.contains("drop randomly from")
            || low.contains("drops randomly from")
            || low.contains("chance to drop from")
            || low.contains("defeating")
            || low.contains("boss")
            || low.contains("enemies")
            || low.contains("monster")
        {
            SourceCategory::MobOrBoss
        } else if low.contains("trial of")
            || low.contains("ritual")
            || low.contains("breach")
            || low.contains("delirium")
            || low.contains("expedition")
            || low.contains("strongbox")
            || low.contains("simulacrum")
            || low.contains("abyss")
        {
            SourceCategory::Mechanic
        } else if item_class.eq_ignore_ascii_case("Quest Item") {
            SourceCategory::Quest
        } else {
            SourceCategory::VendorOrSpecial
        };

        let short = summarize_source_line(dt);
        let mut lines = vec![dt.to_string()];
        if let Some(dl) = drop_level.filter(|&v| v > 1) {
            lines.push(format!("Minimum drop area level: {dl}"));
        }
        return (cat, short, lines);
    }

    if item_class.eq_ignore_ascii_case("Quest Item") {
        return (
            SourceCategory::Quest,
            "Campaign quest item".to_string(),
            vec!["Obtained during the Path of Exile 2 campaign questline.".to_string()],
        );
    }

    if item_class.eq_ignore_ascii_case("Skill Gem")
        || item_class.eq_ignore_ascii_case("Support Gem")
        || item_class.eq_ignore_ascii_case("Meta Skill Gem")
    {
        let lv_note = drop_level
            .filter(|&v| v > 1)
            .map(|v| format!(" (Area Level {v}+)"))
            .unwrap_or_default();
        return (
            SourceCategory::Gemcutting,
            format!("Uncut Gem / Gemcutting{lv_note}"),
            vec![format!(
                "Engrave from an Uncut {} dropped anywhere from enemies, bosses, or quest rewards{lv_note}.",
                item_class
            )],
        );
    }

    if drop_enabled && !is_drop_restricted {
        let short = match drop_level.filter(|&v| v > 1) {
            Some(dl) => format!("World drop (Area Lv {dl}+)"),
            None => "World drop (anywhere)".to_string(),
        };
        let detail = match drop_level.filter(|&v| v > 1) {
            Some(dl) => format!(
                "Global drop — can drop randomly from any monster, chest, or boss starting at Area Level {dl}+."
            ),
            None => "Global drop — can drop randomly from any monster, chest, or boss anywhere."
                .to_string(),
        };
        return (SourceCategory::GlobalDrop, short, vec![detail]);
    }

    (
        SourceCategory::VendorOrSpecial,
        "Restricted / Special source".to_string(),
        vec![
            "Restricted acquisition — obtained via specific boss, quest, vendor, or league activity."
                .to_string(),
        ],
    )
}

fn summarize_source_line(dt: &str) -> String {
    let first = dt.split('.').next().unwrap_or(dt).trim();
    let trimmed = first
        .trim_start_matches("Drops from ")
        .trim_start_matches("Drops randomly from ")
        .trim_start_matches("Can drop randomly from ")
        .trim_start_matches("Has a chance to drop from ")
        .trim_start_matches("Can appear as a reward in ")
        .trim_start_matches("Obtained from ")
        .trim_start_matches("Obtained by ");
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > 46 {
        format!("{}…", chars[..45].iter().collect::<String>())
    } else {
        trimmed.to_string()
    }
}

/// Pure-Rust RFC 1321 MD5 digest used strictly to compute MediaWiki's hashed static image path
/// (`/images/<h0>/<h01>/<Filename>`), avoiding dynamic `Special:FilePath` redirects.
fn mediawiki_md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_le_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (i, slot) in m.iter_mut().enumerate() {
            *slot = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let tmp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = String::with_capacity(32);
    for w in [a0, b0, c0, d0] {
        for byte in w.to_le_bytes() {
            use std::fmt::Write as _;
            let _ = write!(out, "{byte:02x}");
        }
    }
    out
}

/// Build direct `poe2wiki.net` static image URL (`/images/<h0>/<h01>/<Filename>`) with HTML
/// entities properly decoded (fixes apostrophes like `Alchemist&#039;s Boon` and avoids redirects).
pub fn poe2wiki_static_icon_url(raw_icon: &str) -> Option<String> {
    let decoded = decode_html_entities(raw_icon);
    let trimmed = decoded.trim();
    let stripped = trimmed
        .strip_prefix("File:")
        .or_else(|| trimmed.strip_prefix("file:"))
        .unwrap_or(trimmed)
        .trim();
    if stripped.is_empty() {
        return None;
    }
    let underscored = stripped.replace(' ', "_");
    let mut chars = underscored.chars();
    let first = chars.next()?;
    let canonical = format!("{}{}", first.to_uppercase(), chars.as_str());
    let h = mediawiki_md5_hex(canonical.as_bytes());
    Some(format!(
        "https://www.poe2wiki.net/images/{}/{}/{}",
        &h[0..1],
        &h[0..2],
        url_encode(&canonical)
    ))
}

/// Candidate direct `poe2wiki.net` static PNG URLs for a canonical PoE2 item or base name.
pub fn poe2wiki_fallback_icon_urls(primary_name: Option<&str>, base_type: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_name = |nm: &str| {
        let trimmed = nm.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(u) = poe2wiki_static_icon_url(&format!("{trimmed} inventory icon.png")) {
            if !out.contains(&u) {
                out.push(u);
            }
        }
    };
    if let Some(p) = primary_name {
        push_name(p);
    }
    if let Some(b) = base_type {
        push_name(b);
    }
    out
}

fn icon_url_and_key(raw_icon: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(raw) = raw_icon.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, None);
    };
    let Some(url) = poe2wiki_static_icon_url(raw) else {
        return (None, None);
    };
    let decoded = decode_html_entities(raw);
    let filename = decoded
        .trim()
        .strip_prefix("File:")
        .or_else(|| decoded.trim().strip_prefix("file:"))
        .unwrap_or(decoded.trim())
        .trim();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in filename.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let key = format!("wiki_{h:016x}");
    (Some(url), Some(key))
}

fn parse_and_merge_cargo_rows(rows: &[Value]) -> Vec<WikiDbEntry> {
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<WikiDbEntry> = Vec::new();

    for row in rows {
        let Some(t) = row.get("title").and_then(|v| v.as_object()) else {
            continue;
        };
        let get_s = |k: &str| -> String {
            t.get(k)
                .and_then(|v| v.as_str())
                .map(decode_html_entities)
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let name = get_s("name");
        if name.is_empty() {
            continue;
        }
        let page_name = {
            let p = get_s("page");
            if p.is_empty() { name.clone() } else { p }
        };
        let item_class = {
            let c = get_s("class");
            if c.is_empty() { "Item".to_string() } else { c }
        };
        let rarity = {
            let r = get_s("rarity");
            if r.is_empty() { "Normal".to_string() } else { r }
        };
        let base_item = {
            let b = get_s("base item");
            if b.is_empty() || b.eq_ignore_ascii_case(&name) {
                None
            } else {
                Some(b)
            }
        };
        let drop_enabled = get_s("drop enabled") == "1";
        let is_drop_restricted = get_s("is drop restricted") == "1";
        let drop_level = get_s("drop level").parse::<u32>().ok();
        let required_level = get_s("required level").parse::<u32>().ok().filter(|&v| v > 1);
        let req_str = get_s("required strength").parse::<u32>().ok().filter(|&v| v > 0);
        let req_dex = get_s("required dexterity").parse::<u32>().ok().filter(|&v| v > 0);
        let req_int = get_s("required intelligence").parse::<u32>().ok().filter(|&v| v > 0);
        let mut equipment_props: Vec<String> = Vec::new();
        let mut req_bits: Vec<String> = Vec::new();
        if let Some(v) = req_str {
            req_bits.push(format!("{v} Str"));
        }
        if let Some(v) = req_dex {
            req_bits.push(format!("{v} Dex"));
        }
        if let Some(v) = req_int {
            req_bits.push(format!("{v} Int"));
        }
        if !req_bits.is_empty() {
            equipment_props.push(format!("Req: {}", req_bits.join(" · ")));
        }
        let raw_drop = t
            .get("drop text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let clean_drop = clean_poe2wiki_markup(raw_drop);
        let (source_category, source_short, where_to_find) = classify_source(
            &clean_drop,
            &item_class,
            drop_enabled,
            is_drop_restricted,
            drop_level,
        );

        let merge_key = format!(
            "{}::{}",
            name.to_ascii_lowercase(),
            item_class.to_ascii_lowercase()
        );
        if let Some(&existing_idx) = by_key.get(&merge_key) {
            // Merge alternate quest/boss sources onto the same item card (e.g. Book of Specialisation!)
            if !clean_drop.is_empty() {
                let dst = &mut out[existing_idx];
                if !dst.where_to_find.iter().any(|l| l == &clean_drop) {
                    dst.where_to_find.push(clean_drop);
                }
            }
            continue;
        }

        let stat_lines: Vec<String> = t
            .get("stat text")
            .and_then(|v| v.as_str())
            .map(clean_poe2wiki_markup)
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .take(12)
            .collect();
        let help_text = t
            .get("help text")
            .and_then(|v| v.as_str())
            .map(clean_poe2wiki_markup)
            .filter(|s| !s.is_empty());
        let raw_icon_str = t
            .get("inventory icon")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let synthesized_icon = if raw_icon_str.is_none() {
            Some(format!("{name} inventory icon.png"))
        } else {
            None
        };
        let (icon_url, icon_cache_key) =
            icon_url_and_key(raw_icon_str.or(synthesized_icon.as_deref()));

        let wiki_slug = page_name.replace(' ', "_");
        let wiki_url = format!("https://www.poe2wiki.net/wiki/{}", url_encode(&wiki_slug));
        let poe2db_slug = name.replace(' ', "_");
        let poe2db_url = format!("https://poe2db.tw/us/{}", url_encode(&poe2db_slug));

        let entry_kind = if rarity.eq_ignore_ascii_case("unique") {
            DbEntryKind::Unique
        } else if item_class.contains("Gem") {
            DbEntryKind::Gem
        } else if item_class.eq_ignore_ascii_case("Quest Item") {
            DbEntryKind::Quest
        } else {
            DbEntryKind::Item
        };
        let buyable = !item_class.eq_ignore_ascii_case("Quest Item");

        let idx = out.len();
        by_key.insert(merge_key, idx);
        out.push(WikiDbEntry {
            page_name,
            name,
            item_class,
            rarity,
            entry_kind,
            buyable,
            base_item,
            required_level,
            drop_level,
            source_category,
            source_short,
            where_to_find,
            equipment_props,
            granted_skills: Vec::new(),
            stat_lines,
            help_text,
            icon_url,
            icon_cache_key,
            wiki_url,
            poe2db_url,
            extra_notes: None,
            skill_details: None,
            quest_details: None,
            boss_details: None,
            match_reason: None,
        });
    }

    out
}

fn cargo_str(t: &serde_json::Map<String, Value>, key: &str) -> String {
    t.get(key)
        .and_then(|v| v.as_str())
        .map(decode_html_entities)
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn build_cargo_in_list(pages: &[String]) -> String {
    let mut quoted: Vec<String> = Vec::new();
    for p in pages {
        let safe = p.replace('\\', "").replace('\'', "\\'");
        if !safe.is_empty() {
            let item = format!("'{safe}'");
            if !quoted.contains(&item) {
                quoted.push(item);
            }
        }
    }
    quoted.join(",")
}

fn format_attribute_label(raw: &str) -> Option<String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "strength" | "str" => Some("Strength".to_string()),
        "dexterity" | "dex" => Some("Dexterity".to_string()),
        "intelligence" | "int" => Some("Intelligence".to_string()),
        _ => None,
    }
}

fn format_cast_time(raw: &str) -> Option<String> {
    let v = raw.trim().parse::<f64>().ok()?;
    if v <= 0.0 {
        Some("Instant".to_string())
    } else if (v - v.round()).abs() < 0.01 {
        Some(format!("{:.1}s", v))
    } else {
        Some(format!("{v:.2}s").trim_end_matches('0').to_string() + "s")
    }
}

fn format_item_grant_source(name: &str, item_class: &str, rarity: &str) -> String {
    let cls_low = item_class.to_ascii_lowercase();
    if cls_low.contains("jewel") {
        if rarity.eq_ignore_ascii_case("unique") {
            format!("Unique Jewel: {name}")
        } else {
            format!("Jewel: {name}")
        }
    } else if rarity.eq_ignore_ascii_case("unique") {
        format!("Unique {item_class}: {name}")
    } else {
        format!("Base {item_class}: {name}")
    }
}

/// Merge standalone `skill` table rows (Ascendancy, Jewel, Unique, or Weapon-granted skills that
/// are not listed in the `items` table) into search results.
fn merge_standalone_skill_rows(entries: &mut Vec<WikiDbEntry>, skill_rows: &[Value]) {
    let existing_pages: std::collections::HashSet<String> = entries
        .iter()
        .map(|e| e.page_name.to_ascii_lowercase())
        .collect();
    let existing_names: std::collections::HashSet<String> = entries
        .iter()
        .map(|e| e.name.to_ascii_lowercase())
        .collect();

    for row in skill_rows {
        let Some(t) = row.get("title").and_then(|v| v.as_object()) else {
            continue;
        };
        let page_name = cargo_str(t, "page");
        let active_name = cargo_str(t, "active skill name");
        let name = if !active_name.is_empty() {
            active_name
        } else {
            page_name.clone()
        };
        if name.is_empty() {
            continue;
        }
        // Skip monster/internal skills that lack a clean active skill name or icon
        let skill_id = cargo_str(t, "skill id");
        let raw_icon = cargo_str(t, "skill icon");
        if raw_icon.is_empty() && skill_id.is_empty() {
            continue;
        }
        if existing_pages.contains(&page_name.to_ascii_lowercase())
            || existing_names.contains(&name.to_ascii_lowercase())
        {
            continue;
        }

        let description = t
            .get("description")
            .and_then(|v| v.as_str())
            .map(clean_poe2wiki_markup)
            .filter(|s| !s.is_empty());
        let stat_lines: Vec<String> = t
            .get("stat text")
            .and_then(|v| v.as_str())
            .map(clean_poe2wiki_markup)
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .take(10)
            .collect();
        let cast_time = format_cast_time(&cargo_str(t, "cast time"));
        let weapon_restriction = {
            let w = cargo_str(t, "item class restriction");
            if w.is_empty() { None } else { Some(w) }
        };
        let max_level = cargo_str(t, "max level").parse::<u32>().ok().filter(|&v| v > 0);
        let icon_candidate = if !raw_icon.is_empty() {
            Some(raw_icon)
        } else {
            Some(format!("{name} skill icon.png"))
        };
        let (icon_url, icon_cache_key) = icon_url_and_key(icon_candidate.as_deref());

        let wiki_slug = page_name.replace(' ', "_");
        let wiki_url = format!("https://www.poe2wiki.net/wiki/{}", url_encode(&wiki_slug));
        let poe2db_slug = name.replace(' ', "_");
        let poe2db_url = format!("https://poe2db.tw/us/{}", url_encode(&poe2db_slug));

        entries.push(WikiDbEntry {
            page_name,
            name,
            item_class: "Granted Skill".to_string(),
            rarity: "Gem".to_string(),
            entry_kind: DbEntryKind::GrantedSkill,
            buyable: false,
            base_item: None,
            required_level: None,
            drop_level: None,
            source_category: SourceCategory::GrantedSkill,
            source_short: "Granted by Item, Jewel, or Ascendancy".to_string(),
            where_to_find: vec![
                "Granted skill (not cut from an uncut gem) — loading exact Jewel, Item, Weapon, or Ascendancy sources..."
                    .to_string(),
            ],
            equipment_props: Vec::new(),
            granted_skills: Vec::new(),
            stat_lines,
            help_text: None,
            icon_url,
            icon_cache_key,
            wiki_url,
            poe2db_url,
            extra_notes: None,
            skill_details: Some(GemSkillDetails {
                kind_label: "Granted Skill".to_string(),
                uncut_gem_requirement: None,
                gem_tier: None,
                min_char_level: None,
                primary_attribute: None,
                spirit_reservation: None,
                cost_multiplier: None,
                cast_time,
                max_level,
                weapon_restriction,
                tags: Vec::new(),
                description,
                skill_id: if skill_id.is_empty() { None } else { Some(skill_id) },
                granted_by: Vec::new(),
            }),
            quest_details: None,
            boss_details: None,
            match_reason: None,
        });
    }
}

fn apply_batched_gem_enrichment(
    entries: &mut [WikiDbEntry],
    gem_rows: &[Value],
    skill_rows: &[Value],
    level0_rows: &[Value],
) {
    let mut gem_map: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
    for r in gem_rows {
        if let Some(t) = r.get("title").and_then(|v| v.as_object()) {
            let p = cargo_str(t, "page").to_ascii_lowercase();
            if !p.is_empty() {
                gem_map.entry(p).or_insert(t);
            }
        }
    }
    let mut skill_map: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
    for r in skill_rows {
        if let Some(t) = r.get("title").and_then(|v| v.as_object()) {
            let p = cargo_str(t, "page").to_ascii_lowercase();
            if !p.is_empty() {
                skill_map.entry(p).or_insert(t);
            }
        }
    }
    let mut lv0_map: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
    for r in level0_rows {
        if let Some(t) = r.get("title").and_then(|v| v.as_object()) {
            let p = cargo_str(t, "page").to_ascii_lowercase();
            if !p.is_empty() {
                lv0_map.entry(p).or_insert(t);
            }
        }
    }

    for entry in entries.iter_mut() {
        let pk = entry.page_name.to_ascii_lowercase();
        let g = gem_map.get(&pk).copied();
        let s = skill_map.get(&pk).copied();
        let l0 = lv0_map.get(&pk).copied();
        if g.is_none() && s.is_none() && l0.is_none() {
            continue;
        }

        let gem_tier = g
            .and_then(|t| cargo_str(t, "gem tier").parse::<u32>().ok())
            .filter(|&v| v > 0);
        let tags: Vec<String> = g
            .map(|t| {
                cargo_str(t, "gem tags")
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let primary_attribute = g.and_then(|t| format_attribute_label(&cargo_str(t, "primary attribute")));
        let description = g
            .and_then(|t| t.get("gem description").and_then(|v| v.as_str()))
            .or_else(|| s.and_then(|t| t.get("description").and_then(|v| v.as_str())))
            .map(clean_poe2wiki_markup)
            .filter(|d| !d.is_empty());

        let skill_id = s
            .map(|t| cargo_str(t, "skill id"))
            .filter(|v| !v.is_empty());
        let cast_time = s.and_then(|t| format_cast_time(&cargo_str(t, "cast time")));
        let weapon_restriction = s
            .map(|t| cargo_str(t, "item class restriction"))
            .filter(|v| !v.is_empty());
        let max_level = s
            .and_then(|t| cargo_str(t, "max level").parse::<u32>().ok())
            .filter(|&v| v > 0);
        let spirit_reservation = l0
            .and_then(|t| cargo_str(t, "spirit reservation flat").parse::<u32>().ok())
            .filter(|&v| v > 0);
        let cost_multiplier = l0
            .and_then(|t| cargo_str(t, "cost multiplier").parse::<u32>().ok())
            .filter(|&v| v > 0 && v != 100);

        // Prefer real skill icon if inventory_icon was missing
        if entry.icon_url.is_none() {
            if let Some(sk_icon) = s.map(|t| cargo_str(t, "skill icon")).filter(|v| !v.is_empty()) {
                let (u, k) = icon_url_and_key(Some(&sk_icon));
                entry.icon_url = u;
                entry.icon_cache_key = k;
            }
        }

        let is_support = entry.item_class.eq_ignore_ascii_case("Support Gem");
        let is_meta = entry.item_class.eq_ignore_ascii_case("Meta Skill Gem");
        let is_lineage = tags.iter().any(|t| t.eq_ignore_ascii_case("Lineage"));
        let is_persistent = is_meta
            || spirit_reservation.is_some()
            || tags.iter().any(|t| t.eq_ignore_ascii_case("Persistent"));

        let kind_label = if is_support && is_lineage {
            "Lineage Support Gem".to_string()
        } else if is_support {
            "Support Gem".to_string()
        } else if is_meta {
            "Meta Spirit Gem".to_string()
        } else if is_persistent {
            "Spirit Gem".to_string()
        } else {
            "Skill Gem".to_string()
        };

        let mut uncut_gem_requirement: Option<String> = None;
        let mut min_char_level: Option<u32> = None;

        if is_support && !is_lineage {
            if let Some(tier) = gem_tier {
                uncut_gem_requirement = Some(format!("Uncut Support Gem — Tier {tier}"));
                let tier_note = poe2_support_gem_tier_note(tier);
                if matches!(
                    entry.source_category,
                    SourceCategory::Gemcutting | SourceCategory::GlobalDrop | SourceCategory::VendorOrSpecial
                ) {
                    entry.source_category = SourceCategory::Gemcutting;
                    entry.source_short = format!("Uncut Support Gem · Tier {tier}");
                    let mult_note = cost_multiplier
                        .map(|m| format!(" (Cost Multiplier {m}%)"))
                        .unwrap_or_default();
                    entry.where_to_find = vec![
                        format!("Cut from: {tier_note}{mult_note}."),
                        "Drops from enemies, bosses, and campaign quests; engrave via right-clicking an Uncut Support Gem."
                            .to_string(),
                    ];
                }
            }
        } else if !is_support {
            if let Some(tier) = gem_tier {
                let char_lv = poe2_skill_gem_char_level(tier);
                min_char_level = Some(char_lv);
                entry.required_level = Some(char_lv);
                let uncut_kind = if is_persistent {
                    "Uncut Spirit Gem"
                } else {
                    "Uncut Skill Gem"
                };
                uncut_gem_requirement = Some(format!("{uncut_kind} — Level {tier}+"));
                if matches!(
                    entry.source_category,
                    SourceCategory::Gemcutting | SourceCategory::GlobalDrop | SourceCategory::VendorOrSpecial
                ) {
                    entry.source_category = SourceCategory::Gemcutting;
                    let spirit_short = spirit_reservation
                        .map(|sp| format!(" · {sp} Spirit"))
                        .unwrap_or_default();
                    entry.source_short =
                        format!("{uncut_kind} Lv {tier}+ (Char Lv {char_lv}+{spirit_short})");
                    let spirit_detail = spirit_reservation
                        .map(|sp| format!(", reserves {sp} Spirit"))
                        .unwrap_or_default();
                    let max_note = max_level
                        .map(|m| format!(" · scales up to Gem Lv {m}"))
                        .unwrap_or_default();
                    entry.where_to_find = vec![
                        format!(
                            "Cut from: {uncut_kind} Level {tier}+ (Min Character Level {char_lv}{spirit_detail}{max_note})."
                        ),
                        if is_persistent {
                            "Uncut Spirit Gems drop from bosses, quests (e.g. King in the Mists), and endgame enemies."
                                .to_string()
                        } else {
                            "Uncut Skill Gems drop anywhere from monsters, bosses, and campaign quests at matching area levels."
                                .to_string()
                        },
                    ];
                }
            }
        }

        entry.skill_details = Some(GemSkillDetails {
            kind_label,
            uncut_gem_requirement,
            gem_tier,
            min_char_level,
            primary_attribute,
            spirit_reservation,
            cost_multiplier,
            cast_time,
            max_level,
            weapon_restriction,
            tags,
            description,
            skill_id,
            granted_by: Vec::new(),
        });
    }
}

fn contains_whole_word(haystack_low: &str, needle_low: &str) -> bool {
    if needle_low.is_empty() {
        return false;
    }
    for (idx, _) in haystack_low.match_indices(needle_low) {
        let before_ok = idx == 0
            || !haystack_low[..idx]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
        let after_idx = idx + needle_low.len();
        let after_ok = after_idx >= haystack_low.len()
            || !haystack_low[after_idx..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

fn token_hits_text(group: &SearchTokenGroup, text_low: &str) -> bool {
    group
        .variants
        .iter()
        .any(|v| text_low.contains(&v.to_ascii_lowercase()))
}

fn truncate_snippet(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > max_chars {
        format!("{}…", chars[..max_chars.saturating_sub(1)].iter().collect::<String>())
    } else {
        trimmed.to_string()
    }
}

fn is_equipment_item_class(cls: &str) -> bool {
    let low = cls.to_ascii_lowercase();
    !low.contains("gem")
        && !low.contains("currency")
        && !low.contains("quest")
        && !low.contains("omen")
        && !low.contains("waystone")
        && !low.contains("tablet")
        && !low.contains("map")
        && !low.contains("rune")
        && !low.contains("soul core")
        && !low.contains("augment")
        && !low.contains("socketable")
        && !low.contains("flask")
        && !low.contains("charm")
}

/// Convert an internal PoE2 skill ID like `CandlemakersIncineratePlayer` or `FlamewalkerPlayer`
/// into a clean human-readable skill name if the wiki template had a broken module link.
fn humanize_skill_id(raw_id: &str) -> String {
    let mut s = raw_id.trim();
    for suffix in ["Player", "Skill", "Triggered", "Unique"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            if !stripped.is_empty() {
                s = stripped;
            }
        }
    }
    for prefix in ["UniqueBreach", "Unique"] {
        if let Some(stripped) = s.strip_prefix(prefix) {
            if !stripped.is_empty() {
                s = stripped;
            }
        }
    }
    let mut out = String::with_capacity(s.len() + 6);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && ch.is_ascii_uppercase() {
            out.push(' ');
        }
        out.push(ch);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_granted_skills_from_row(
    t: &serde_json::Map<String, Value>,
    skill_meta: &HashMap<String, (String, Option<String>)>,
) -> Vec<GrantedSkillInfo> {
    let ids_raw = cargo_str(t, "inherent skills ids");
    let skill_ids: Vec<&str> = ids_raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let raw_text = t
        .get("inherent skills text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let cleaned_lines: Vec<String> = clean_poe2wiki_markup(raw_text)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();

    let mut out: Vec<GrantedSkillInfo> = Vec::new();
    let count = cleaned_lines.len().max(skill_ids.len());
    for i in 0..count {
        let sid_opt = skill_ids.get(i).copied();
        let meta = sid_opt.and_then(|sid| skill_meta.get(&sid.to_ascii_lowercase()));
        let line_opt = cleaned_lines.get(i).map(String::as_str);

        let header = match line_opt {
            Some(line) if !line.contains("Module Error") && !line.contains("broken skill links") => {
                line.to_string()
            }
            Some(broken_line) => {
                // Wiki Lua template failed (e.g. Candlemaker / Birth of Fury): keep level prefix
                // and substitute the real skill name from `skill` table or humanized skill_id!
                let prefix = broken_line
                    .split("Module Error")
                    .next()
                    .unwrap_or("Grants Skill:")
                    .trim()
                    .trim_end_matches(':')
                    .trim();
                let resolved_name = meta
                    .map(|(nm, _)| nm.clone())
                    .or_else(|| sid_opt.map(humanize_skill_id))
                    .unwrap_or_else(|| "Inherent Skill".to_string());
                if prefix.is_empty() || prefix.eq_ignore_ascii_case("Grants Skill") {
                    format!("Grants Skill: {resolved_name}")
                } else {
                    format!("{prefix} {resolved_name}")
                }
            }
            None => {
                let resolved_name = meta
                    .map(|(nm, _)| nm.clone())
                    .or_else(|| sid_opt.map(humanize_skill_id))
                    .unwrap_or_default();
                if resolved_name.is_empty() {
                    continue;
                }
                format!("Grants Skill: {resolved_name}")
            }
        };

        let description = meta.and_then(|(_, d)| d.clone());
        if !out
            .iter()
            .any(|g| g.header.eq_ignore_ascii_case(&header))
        {
            out.push(GrantedSkillInfo {
                header,
                description,
            });
        }
    }
    out
}

fn is_nonzero_stat_str(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t != "0" && t != "0.0" && t != "0%"
}

/// Apply batched `inherent_skills`, `armours`, and `weapons` Cargo rows onto returned equipment entries.
fn apply_batched_equipment_enrichment(
    entries: &mut [WikiDbEntry],
    inherent_rows: &[Value],
    armour_rows: &[Value],
    weapon_rows: &[Value],
    skill_meta: &HashMap<String, (String, Option<String>)>,
) {
    let mut inh_by_page: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
    for r in inherent_rows {
        if let Some(t) = r.get("title").and_then(|v| v.as_object()) {
            let p = cargo_str(t, "page").to_ascii_lowercase();
            if !p.is_empty() {
                inh_by_page.insert(p, t);
            }
        }
    }
    let mut arm_by_page: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
    for r in armour_rows {
        if let Some(t) = r.get("title").and_then(|v| v.as_object()) {
            let p = cargo_str(t, "page").to_ascii_lowercase();
            if !p.is_empty() {
                arm_by_page.insert(p, t);
            }
        }
    }
    let mut weap_by_page: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
    for r in weapon_rows {
        if let Some(t) = r.get("title").and_then(|v| v.as_object()) {
            let p = cargo_str(t, "page").to_ascii_lowercase();
            if !p.is_empty() {
                weap_by_page.insert(p, t);
            }
        }
    }

    for entry in entries.iter_mut() {
        if entry.is_gem_or_skill() {
            continue;
        }
        let pk = entry.page_name.to_ascii_lowercase();

        // 1) Granted skills (`inherent_skills`)
        if let Some(it) = inh_by_page.get(&pk) {
            let parsed = parse_granted_skills_from_row(it, skill_meta);
            for gs in parsed {
                if !entry
                    .granted_skills
                    .iter()
                    .any(|x| x.header.eq_ignore_ascii_case(&gs.header))
                {
                    entry.granted_skills.push(gs);
                }
            }
        }

        // 2) Base Armour / Evasion / ES / Move Speed + Weapon DPS / APS / Crit / Spirit
        let mut combat_props: Vec<String> = Vec::new();
        if let Some(at) = arm_by_page.get(&pk) {
            let ar = cargo_str(at, "armour range text");
            let ev = cargo_str(at, "evasion range text");
            let es = cargo_str(at, "energy shield range text");
            let ms = cargo_str(at, "movement speed");
            if is_nonzero_stat_str(&ar) {
                combat_props.push(format!("Armour {ar}"));
            }
            if is_nonzero_stat_str(&ev) {
                combat_props.push(format!("Evasion {ev}"));
            }
            if is_nonzero_stat_str(&es) {
                combat_props.push(format!("ES {es}"));
            }
            if is_nonzero_stat_str(&ms) {
                let pct = if ms.ends_with('%') {
                    ms
                } else {
                    format!("{ms}%")
                };
                combat_props.push(format!("Move {pct}"));
            }
        }
        if let Some(wt) = weap_by_page.get(&pk) {
            let dps = cargo_str(wt, "dps range text");
            let aps = cargo_str(wt, "attack speed");
            let crit = cargo_str(wt, "critical strike chance");
            let sp = cargo_str(wt, "spirit range text");
            if is_nonzero_stat_str(&dps) {
                combat_props.push(format!("DPS {dps}"));
            }
            if is_nonzero_stat_str(&aps) {
                combat_props.push(format!("APS {aps}"));
            }
            if is_nonzero_stat_str(&crit) {
                let pct = if crit.ends_with('%') {
                    crit
                } else {
                    format!("{crit}%")
                };
                combat_props.push(format!("Crit {pct}"));
            }
            if is_nonzero_stat_str(&sp) {
                combat_props.push(format!("Spirit {sp}"));
            }
        }
        if !combat_props.is_empty() {
            let existing = std::mem::take(&mut entry.equipment_props);
            for p in existing {
                if !combat_props.iter().any(|x| x == &p) {
                    combat_props.push(p);
                }
            }
            entry.equipment_props = combat_props;
        }
    }
}

/// Build a concise "why it matched" snippet for the results list (e.g., matching stat mod,
/// granted skill, boss/quest source, or skill tag/effect) so 1-keyword searches show instant context!
fn build_match_reason_snippet(e: &WikiDbEntry, tokens: &[SearchTokenGroup]) -> Option<String> {
    if tokens.is_empty() {
        return None;
    }
    // 0) Matching granted skill on an armour/weapon/unique!
    for gs in &e.granted_skills {
        let low = format!(
            "{} {}",
            gs.header,
            gs.description.as_deref().unwrap_or("")
        )
        .to_ascii_lowercase();
        if tokens.iter().any(|g| token_hits_text(g, &low)) {
            return Some(truncate_snippet(&gs.header, 56));
        }
    }
    // 1) Best matching stat line (huge UX win for `spirit`, `ms`, `thorns`, `ignite`, `crit`, `fire`!)
    let mut best_stat: Option<(usize, &str)> = None;
    for line in &e.stat_lines {
        let low = line.to_ascii_lowercase();
        let hits = tokens.iter().filter(|g| token_hits_text(g, &low)).count();
        if hits > 0 && best_stat.is_none_or(|(bh, _)| hits > bh) {
            best_stat = Some((hits, line.as_str()));
        }
    }
    if let Some((_, line)) = best_stat {
        return Some(truncate_snippet(line, 56));
    }

    // 2) Matching skill description or gem tags
    if let Some(ref sd) = e.skill_details {
        if let Some(ref desc) = sd.description {
            let low = desc.to_ascii_lowercase();
            if tokens.iter().any(|g| token_hits_text(g, &low)) {
                return Some(truncate_snippet(desc, 56));
            }
        }
        let matching_tags: Vec<&str> = sd
            .tags
            .iter()
            .filter(|t| {
                let low = t.to_ascii_lowercase();
                tokens.iter().any(|g| token_hits_text(g, &low))
            })
            .map(String::as_str)
            .collect();
        if !matching_tags.is_empty() {
            return Some(format!("Tags: {}", matching_tags.join(", ")));
        }
    }

    // 3) Matching drop / boss / quest line
    for w in &e.where_to_find {
        let low = w.to_ascii_lowercase();
        if tokens.iter().any(|g| token_hits_text(g, &low)) {
            return Some(truncate_snippet(w, 56));
        }
    }

    // 4) Matching Quest / Campaign Reward / Boss details
    if let Some(ref qd) = e.quest_details {
        let fields = [
            qd.reward_title.as_str(),
            qd.zone.as_str(),
            qd.quest_giver.as_str(),
            qd.act_label.as_str(),
        ];
        for f in fields {
            let low = f.to_ascii_lowercase();
            if tokens.iter().any(|g| token_hits_text(g, &low)) {
                return Some(truncate_snippet(
                    &format!("{} — {}", qd.act_label, qd.reward_title),
                    56,
                ));
            }
        }
        for step in &qd.walkthrough_steps {
            let low = step.to_ascii_lowercase();
            if tokens.iter().any(|g| token_hits_text(g, &low)) {
                return Some(truncate_snippet(step, 56));
            }
        }
    }
    if let Some(ref bd) = e.boss_details {
        for drop in &bd.signature_drops {
            let low = format!("{} {}", drop.name, drop.base_type).to_ascii_lowercase();
            if tokens.iter().any(|g| token_hits_text(g, &low)) {
                return Some(truncate_snippet(
                    &format!("{} — drops {}", bd.category, drop.name),
                    56,
                ));
            }
        }
        let meta = format!("{} {} {}", bd.arena, bd.access_key, bd.mechanics).to_ascii_lowercase();
        if tokens.iter().any(|g| token_hits_text(g, &meta)) {
            return Some(truncate_snippet(&format!("{} — {}", bd.category, bd.arena), 56));
        }
    }

    // 5) Matching help text
    if let Some(ref help) = e.help_text {
        let low = help.to_ascii_lowercase();
        if tokens.iter().any(|g| token_hits_text(g, &low)) {
            return Some(truncate_snippet(help, 56));
        }
    }

    None
}

fn score_search_entry(e: &WikiDbEntry, ql: &str, tokens: &[SearchTokenGroup]) -> i32 {
    let name_low = e.name.to_ascii_lowercase();
    let class_low = e.item_class.to_ascii_lowercase();
    let base_low = e
        .base_item
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let rar_low = e.rarity.to_ascii_lowercase();
    let mut extra_world_blob = String::new();
    if let Some(ref qd) = e.quest_details {
        extra_world_blob.push_str(&format!(
            " {} {} {} {} {} {} {}",
            qd.act_label,
            qd.quest_giver,
            qd.zone,
            qd.quest_item.as_deref().unwrap_or(""),
            qd.reward_title,
            qd.reward_lines.join(" "),
            qd.walkthrough_steps.join(" ")
        ));
    }
    if let Some(ref bd) = e.boss_details {
        let drop_names = bd
            .signature_drops
            .iter()
            .map(|d| format!("{} {}", d.name, d.base_type))
            .collect::<Vec<_>>()
            .join(" ");
        extra_world_blob.push_str(&format!(
            " {} {} {} {} {} {} {}",
            bd.category,
            bd.arena,
            bd.access_key,
            bd.damage_types,
            bd.mechanics,
            bd.campaign_encounter_note.as_deref().unwrap_or(""),
            drop_names
        ));
    }
    let drop_low = format!("{} {}", e.where_to_find.join(" "), extra_world_blob).to_ascii_lowercase();
    let granted_low = e
        .granted_skills
        .iter()
        .map(|g| format!("{} {}", g.header, g.description.as_deref().unwrap_or("")))
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let stat_low = format!("{} {}", e.stat_lines.join(" "), granted_low).to_ascii_lowercase();
    let help_low = e
        .help_text
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let desc_low = e
        .skill_details
        .as_ref()
        .and_then(|d| d.description.as_deref())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    let mut score: i32 = 0;

    if !ql.is_empty() {
        if name_low == ql {
            score += 1200;
        } else if name_low.starts_with(ql) {
            score += 820;
        } else if contains_whole_word(&name_low, ql) {
            score += 620;
        } else if name_low.contains(ql) {
            score += 460;
        }
    }

    let mut matched_tokens = 0usize;
    for g in tokens {
        let mut hit_this = false;
        let mut best_tok_pts = 0i32;

        for v in &g.variants {
            let vl = v.to_ascii_lowercase();
            if name_low == vl {
                best_tok_pts = best_tok_pts.max(440);
                hit_this = true;
            } else if name_low.starts_with(&vl) {
                best_tok_pts = best_tok_pts.max(350);
                hit_this = true;
            } else if contains_whole_word(&name_low, &vl) {
                best_tok_pts = best_tok_pts.max(300);
                hit_this = true;
            } else if name_low.contains(&vl) {
                // Mid-word substring (e.g. "Soa[ring]" for "ring") ranks below real class/stat hits!
                best_tok_pts = best_tok_pts.max(95);
                hit_this = true;
            }
            if class_low == vl || base_low == vl || rar_low == vl {
                best_tok_pts = best_tok_pts.max(270);
                hit_this = true;
            } else if contains_whole_word(&class_low, &vl) || contains_whole_word(&base_low, &vl) {
                best_tok_pts = best_tok_pts.max(230);
                hit_this = true;
            } else if class_low.contains(&vl) || base_low.contains(&vl) {
                best_tok_pts = best_tok_pts.max(150);
                hit_this = true;
            }
            if contains_whole_word(&drop_low, &vl) {
                best_tok_pts = best_tok_pts.max(185);
                hit_this = true;
            } else if drop_low.contains(&vl) {
                best_tok_pts = best_tok_pts.max(130);
                hit_this = true;
            }
            if contains_whole_word(&stat_low, &vl) {
                best_tok_pts = best_tok_pts.max(195);
                hit_this = true;
            } else if stat_low.contains(&vl) || desc_low.contains(&vl) || help_low.contains(&vl) {
                best_tok_pts = best_tok_pts.max(125);
                hit_this = true;
            }
        }
        if hit_this {
            matched_tokens += 1;
            score += best_tok_pts;
        }
    }

    if tokens.len() >= 2 && matched_tokens == tokens.len() {
        score += 280;
    }

    // Quality / player-utility tiebreaker: build-defining Uniques, Gems, Quests, Bosses & Rewards
    // naturally float above generic white base items!
    if matches!(e.entry_kind, DbEntryKind::Quest | DbEntryKind::Boss | DbEntryKind::Reward) {
        score += 62;
    } else if e.rarity.eq_ignore_ascii_case("unique") {
        score += 65;
    } else if e.is_gem_or_skill() {
        score += 55;
    } else if matches!(
        e.item_class.as_str(),
        "Currency Item" | "Augment" | "Omen" | "Socketable" | "Jewel"
    ) {
        score += 42;
    } else if matches!(
        e.source_category,
        SourceCategory::MobOrBoss | SourceCategory::Quest | SourceCategory::Mechanic | SourceCategory::Reward
    ) {
        score += 36;
    }

    score
}

fn world_entry_wiki_urls(wiki_title: &str, poe2db_title: &str) -> (String, String) {
    let wiki_slug = wiki_title.replace(' ', "_");
    let poe2db_slug = poe2db_title.replace(' ', "_");
    (
        format!("https://www.poe2wiki.net/wiki/{}", url_encode(&wiki_slug)),
        format!("https://poe2db.tw/us/{}", url_encode(&poe2db_slug)),
    )
}

#[allow(clippy::too_many_arguments)]
fn make_quest_entry(
    name: &str,
    act_label: &str,
    act_id: u8,
    optional: bool,
    quest_giver: &str,
    zone: &str,
    quest_item: Option<&str>,
    reward_title: &str,
    reward_lines: &[&str],
    is_irreversible_choice: bool,
    walkthrough_steps: &[&str],
    wiki_title: &str,
) -> WikiDbEntry {
    let (wiki_url, poe2db_url) = world_entry_wiki_urls(wiki_title, wiki_title);
    let source_short = format!("{act_label} {zone} — {reward_title}");
    let mut where_to_find = vec![format!("Quest giver: {quest_giver} · Zone: {zone} ({act_label})")];
    if let Some(qi) = quest_item {
        where_to_find.push(format!("Quest item: {qi}"));
    }
    for rl in reward_lines {
        where_to_find.push((*rl).to_string());
    }
    WikiDbEntry {
        page_name: wiki_title.to_string(),
        name: name.to_string(),
        item_class: if optional {
            format!("{act_label} Optional Quest")
        } else {
            format!("{act_label} Story Quest")
        },
        rarity: "Quest".to_string(),
        entry_kind: DbEntryKind::Quest,
        buyable: false,
        base_item: Some(zone.to_string()),
        required_level: None,
        drop_level: None,
        source_category: SourceCategory::Quest,
        source_short,
        where_to_find,
        equipment_props: Vec::new(),
        granted_skills: Vec::new(),
        stat_lines: reward_lines.iter().map(|s| (*s).to_string()).collect(),
        help_text: None,
        icon_url: None,
        icon_cache_key: None,
        wiki_url,
        poe2db_url,
        extra_notes: None,
        skill_details: None,
        quest_details: Some(QuestDetails {
            act_label: act_label.to_string(),
            act_id,
            optional,
            quest_giver: quest_giver.to_string(),
            zone: zone.to_string(),
            quest_item: quest_item.map(str::to_string),
            reward_title: reward_title.to_string(),
            reward_lines: reward_lines.iter().map(|s| (*s).to_string()).collect(),
            is_irreversible_choice,
            walkthrough_steps: walkthrough_steps.iter().map(|s| (*s).to_string()).collect(),
        }),
        boss_details: None,
        match_reason: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn make_boss_entry(
    name: &str,
    category: &str,
    arena: &str,
    access_key: &str,
    damage_types: &str,
    mechanics: &str,
    campaign_encounter_note: Option<&str>,
    signature_drops: &[(&str, &str)],
    wiki_title: &str,
) -> WikiDbEntry {
    let (wiki_url, poe2db_url) = world_entry_wiki_urls(wiki_title, wiki_title);
    let drop_summary = signature_drops
        .first()
        .map(|(n, _)| format!("{category} — drops {n}"))
        .unwrap_or_else(|| format!("{category} — {arena}"));
    let mut where_to_find = vec![
        format!("Arena: {arena} ({category})"),
        format!("Access key: {access_key}"),
    ];
    if let Some(note) = campaign_encounter_note {
        where_to_find.push(note.to_string());
    }
    WikiDbEntry {
        page_name: wiki_title.to_string(),
        name: name.to_string(),
        item_class: category.to_string(),
        rarity: "Boss".to_string(),
        entry_kind: DbEntryKind::Boss,
        buyable: false,
        base_item: Some(arena.to_string()),
        required_level: None,
        drop_level: None,
        source_category: SourceCategory::MobOrBoss,
        source_short: drop_summary,
        where_to_find,
        equipment_props: Vec::new(),
        granted_skills: Vec::new(),
        stat_lines: vec![
            format!("Damage types: {damage_types}"),
            format!("Mechanics: {mechanics}"),
        ],
        help_text: None,
        icon_url: None,
        icon_cache_key: None,
        wiki_url,
        poe2db_url,
        extra_notes: None,
        skill_details: None,
        quest_details: None,
        boss_details: Some(BossDetails {
            category: category.to_string(),
            arena: arena.to_string(),
            access_key: access_key.to_string(),
            damage_types: damage_types.to_string(),
            mechanics: mechanics.to_string(),
            campaign_encounter_note: campaign_encounter_note.map(str::to_string),
            signature_drops: signature_drops
                .iter()
                .map(|(n, b)| BossDropEntry {
                    name: (*n).to_string(),
                    base_type: (*b).to_string(),
                })
                .collect(),
        }),
        match_reason: None,
    }
}

/// Complete curated Path of Exile 2 World Catalog covering first-class Quests, Pinnacle &
/// Campaign Bosses, and all 27 permanent Campaign Rewards from `POE2_ACT_REWARDS`.
pub fn local_world_catalog() -> Vec<WikiDbEntry> {
    let mut out = vec![
        // ── FIRST-CLASS POE2 QUESTS (ACTS 1–4 & INTERLUDES) ──
        make_quest_entry(
            "Ominous Altars",
            "Act 1",
            1,
            true,
            "Finn (Clearfell Encampment)",
            "Freythorn via Hunting Grounds",
            Some("Gembloom Skull"),
            "Permanent reward — +30 Maximum Spirit",
            &["Consume the Gembloom Skull from your inventory for permanent +30 Maximum Spirit."],
            false,
            &[
                "Enter Freythorn from the Hunting Grounds and speak with Finn",
                "Activate and clear all three Ritual Altars across the forest",
                "Defeat The King in the Mists at the final altar to loot Gembloom Skull",
                "Consume Gembloom Skull from inventory for permanent +30 Spirit",
            ],
            "Ominous Altars",
        ),
        make_quest_entry(
            "The Mysterious Shade — Beira of the Rotten Pack",
            "Act 1",
            1,
            true,
            "Clearfell Optional Boss",
            "Clearfell",
            None,
            "Permanent reward — +10% Cold Resistance",
            &["Defeating Beira of the Rotten Pack permanently grants +10% to Cold Resistance."],
            false,
            &[
                "Explore the northern edge of Clearfell outside Clearfell Encampment",
                "Find the frozen clearing guarded by Beira of the Rotten Pack",
                "Defeat Beira to receive permanent +10% Cold Resistance immediately",
            ],
            "Beira of the Rotten Pack",
        ),
        make_quest_entry(
            "The Crowbell (Hunting Grounds)",
            "Act 1",
            1,
            true,
            "Hunting Grounds Pit Arena",
            "Hunting Grounds",
            Some("Book of Specialisation"),
            "Permanent reward — +2 Weapon Set Passive Points",
            &["Consume the Book of Specialisation dropped by The Crowbell for +2 Weapon Set Passive Points."],
            false,
            &[
                "Search the Hunting Grounds for the sunken Pit Arena",
                "Chase The Crowbell across the three arena gates and defeat it",
                "Loot and use Book of Specialisation for +2 Weapon Set Passives",
            ],
            "The Crowbell",
        ),
        make_quest_entry(
            "The Lost Lute (Una's Lute)",
            "Act 1",
            1,
            true,
            "Una (Clearfell Encampment)",
            "Ogham Farmlands",
            Some("Una's Lute"),
            "Permanent reward — +2 Weapon Set Passive Points",
            &["Return Una's Lute to Una in Clearfell Encampment for a Book of Specialisation (+2 Weapon Set Passives)."],
            false,
            &[
                "Enter Ogham Farmlands and locate the ruined hut containing Una's Lute",
                "Loot Una's Lute from the lute box inside the hut",
                "Return to Una in Clearfell Encampment and consume Book of Specialisation",
            ],
            "The Lost Lute",
        ),
        make_quest_entry(
            "Finding the Forge (Renly's Tools)",
            "Act 1",
            1,
            true,
            "Renly (Clearfell Encampment)",
            "Ogham Village",
            Some("Renly's Smithing Tools"),
            "Permanent unlock — Salvaging Bench",
            &["Unlocks the Salvaging Bench in towns and hideouts to salvage socketed and quality gear."],
            false,
            &[
                "Enter Ogham Village and locate Renly's Workshop",
                "Loot Renly's Smithing Tools from the workbench",
                "Return to Renly in Clearfell Encampment to unlock the Salvaging Bench",
            ],
            "Finding the Forge",
        ),
        make_quest_entry(
            "Candlemass, The Living Rite",
            "Act 1",
            1,
            true,
            "Ogham Manor Chapel",
            "Ogham Manor",
            Some("Candlemass' Essence"),
            "Permanent reward — +20 Maximum Life",
            &["Consume Candlemass' Essence for permanent +20 to Maximum Life."],
            false,
            &[
                "Explore Ogham Manor First Floor to find the candlelit altar room",
                "Interact with the altar to summon Candlemass, The Living Rite",
                "Defeat Candlemass and consume Candlemass' Essence for +20 Maximum Life",
            ],
            "Candlemass, The Living Rite",
        ),
        make_quest_entry(
            "Ancient Vows (Clan Relics)",
            "Act 2",
            2,
            true,
            "Valley of the Titans Medallion",
            "Valley of the Titans",
            Some("Sun Clan Relic & Kabala Clan Relic"),
            "Permanent reward — +1 Charm Slot + Swappable Relic Buff",
            &[
                "Socket both relics into the Valley of the Titans altar for +1 Charm Slot.",
                "Choose +30% Charm Charges gained OR +15% Mana Recovery from Flasks (swappable later).",
            ],
            false,
            &[
                "Loot Sun Clan Relic in The Bone Pits and Kabala Clan Relic in Keth",
                "Travel to Valley of the Titans and locate the Ancient Altar near the waypoint",
                "Insert both relics and choose your Charm or Mana Flask buff",
            ],
            "Ancient Vows",
        ),
        make_quest_entry(
            "The Final Letter",
            "Act 2",
            2,
            true,
            "Shambrin (Ardura Caravan)",
            "Deshar",
            Some("Final Letter"),
            "Permanent reward — +2 Weapon Set Passive Points",
            &["Deliver the Final Letter from a Fallen Dekhara in Deshar to Shambrin for +2 Weapon Set Passives."],
            false,
            &[
                "Explore Deshar and loot the Final Letter from a Fallen Dekhara corpse",
                "Return to the Ardura Caravan and speak with Shambrin",
                "Consume the Book of Specialisation reward for +2 Weapon Set Passives",
            ],
            "The Final Letter",
        ),
        make_quest_entry(
            "Sisters of Garukhan",
            "Act 2",
            2,
            true,
            "Spires of Deshar Shrine",
            "Spires of Deshar",
            None,
            "Permanent reward — +10% Lightning Resistance",
            &["Interact with the Sisters of Garukhan Shrine in Spires of Deshar for permanent +10% Lightning Resistance."],
            false,
            &[
                "Enter Spires of Deshar from Path of Mourning",
                "Find the Sisters of Garukhan Shrine along the spire walkways",
                "Interact with the shrine for permanent +10% Lightning Resistance",
            ],
            "Sisters of Garukhan",
        ),
        make_quest_entry(
            "The Slithering Dead",
            "Act 3",
            3,
            true,
            "Servi (Ziggurat Encampment)",
            "The Venom Crypts via Jungle Ruins",
            Some("Corpse-Snake Venom"),
            "Permanent campaign choice (irreversible)",
            &["Turn in Corpse-Snake Venom to Servi and pick 1 permanent draught: +25% Stun Threshold, +30% Elemental Ailment Threshold, or +25% Mana Regeneration."],
            true,
            &[
                "Enter The Venom Crypts from Jungle Ruins in Act 3",
                "Locate the venomous corpse chamber and loot Corpse-Snake Venom",
                "Return to Servi in Ziggurat Encampment and select your permanent draught carefully",
            ],
            "The Slithering Dead",
        ),
        make_quest_entry(
            "Ignagduk, The Bog Witch",
            "Act 3",
            3,
            true,
            "The Azak Bog",
            "The Azak Bog",
            Some("Gemcrust Skull"),
            "Permanent reward — +30 Maximum Spirit",
            &["Defeat Ignagduk, The Bog Witch and consume the Gemcrust Skull for permanent +30 Maximum Spirit."],
            false,
            &[
                "Enter The Azak Bog from Infested Barrens in Act 3",
                "Follow the lit torches to Ignagduk's ritual arena",
                "Defeat Ignagduk and consume Gemcrust Skull for +30 Maximum Spirit",
            ],
            "Ignagduk, The Bog Witch",
        ),
        make_quest_entry(
            "Blackjaw, The Remnant",
            "Act 3",
            3,
            true,
            "Jiquani's Machinarium",
            "Jiquani's Machinarium",
            Some("Flame Core"),
            "Permanent reward — +10% Fire Resistance",
            &["Defeat Blackjaw, The Remnant in Jiquani's Machinarium to claim permanent +10% Fire Resistance."],
            false,
            &[
                "Collect Small Soul Cores inside Jiquani's Machinarium to power the side vault",
                "Open Blackjaw's chamber and defeat Blackjaw, The Remnant",
                "Consume the Flame Core drop for permanent +10% Fire Resistance",
            ],
            "Blackjaw, The Remnant",
        ),
        make_quest_entry(
            "Sacrificial Heart",
            "Act 3",
            3,
            true,
            "Aggorat Blood Altar",
            "Utzaal & Aggorat",
            Some("Sacrificial Heart"),
            "Permanent reward — +2 Weapon Set Passive Points",
            &["Stab the Sacrificial Heart on the Aggorat altar with the Sacrificial Dagger for +2 Weapon Set Passives."],
            false,
            &[
                "Slay Vaal enemies in Utzaal or Aggorat until Sacrificial Heart drops",
                "Locate the Blood Altar and Sacrificial Dagger in Aggorat",
                "Place and stab the heart on the altar for +2 Weapon Set Passive Points",
            ],
            "Sacrificial Heart",
        ),
        make_quest_entry(
            "Halls of the Dead — Ancestral Trials",
            "Act 4",
            4,
            true,
            "Karui Ancestors (Halls of the Dead)",
            "Halls of the Dead (Karui Islands)",
            None,
            "Permanent campaign choices (3× irreversible)",
            &["Complete all three Ancestral Trials and pick 3 permanent tattoos (+5 Attribute OR +5% Fire / Cold / Lightning Resistance each)."],
            true,
            &[
                "Sail to the Halls of the Dead from Kingsmarch in Act 4",
                "Complete all three Ancestral Trials across the island tombs",
                "Select each permanent Karui tattoo carefully — choices cannot be changed",
            ],
            "Halls of the Dead",
        ),
        make_quest_entry(
            "Molten One's Gift",
            "Interludes",
            5,
            true,
            "Khari Crossing Seals",
            "Khari Crossing (Interlude 2)",
            None,
            "Permanent reward — +5% Increased Maximum Life",
            &["Break the Molten One seals in Khari Crossing to claim permanent +5% Increased Maximum Life."],
            false,
            &[
                "Enter Khari Crossing during Interlude 2",
                "Locate and unlock the Molten One's Gift vault seals",
                "Claim the Molten One's Gift for permanent +5% Increased Maximum Life",
            ],
            "Molten One's Gift",
        ),
        // ── FIRST-CLASS POE2 BOSSES (PINNACLE & CAMPAIGN) ──
        make_boss_entry(
            "The King in the Mists",
            "Ritual Pinnacle",
            "Crux of Nothingness",
            "An Audience with the King",
            "Physical, Cold, Chaos",
            "Follow Wisp maze; stop moving on purple debuff, keep moving on red debuff",
            Some("Also encountered in Freythorn during Act 1 Ominous Altars (+30 Permanent Spirit)."),
            &[
                ("Ingenuity", "Utility Belt"),
                ("From Nothing", "Diamond Jewel"),
                ("The Burden of Shadows", "Chiming Staff"),
            ],
            "The King in the Mists",
        ),
        make_boss_entry(
            "Xesht, We That Are One",
            "Breach Pinnacle",
            "Twisted Domain",
            "Breachstone (300 Breach Splinters)",
            "Physical, Cold, Lightning, Chaos",
            "Dodge expanding hand slams and clear Breach lane timer before reaching arena",
            None,
            &[
                ("Hand of Wisdom and Action", "Furtive Wraps"),
                ("Controlled Metamorphosis", "Diamond Jewel"),
                ("Beyond Reach", "Visceral Quiver"),
            ],
            "Xesht, We That Are One",
        ),
        make_boss_entry(
            "Olroth, Origin of the Fall",
            "Expedition Pinnacle",
            "Expedition Logbook Boss Arena",
            "Expedition Logbook (Area Level 79+)",
            "Physical, Cold",
            "Destroy Ward sword totems during immune shield phase and dodge sweeping frost crescents",
            None,
            &[
                ("Olroth's Resolve", "Ultimate Life Flask"),
                ("Svalinn", "Crucible Tower Shield"),
                ("Heroic Tragedy", "Timeless Jewel"),
            ],
            "Olroth, Origin of the Fall",
        ),
        make_boss_entry(
            "The Arbiter of Ash",
            "Atlas Pinnacle",
            "The Burning Monolith",
            "3 Crisis Fragments (Iron, Copper, Faded)",
            "Fire, Physical",
            "Stand inside falling flame circles to survive corridor blasts; dodge-roll delayed meteor slams",
            None,
            &[
                ("Morior Invictus", "Grand Regalia"),
                ("Ab Aeterno", "Grand Cuisses"),
                ("Sine Aequo", "Grand Visage"),
            ],
            "The Arbiter of Ash",
        ),
        make_boss_entry(
            "Zarokh, the Temporal",
            "Sekhemas Pinnacle",
            "Trial of the Sekhemas (Floor 4)",
            "Djinn Barya (4 Trials, Area Lv 75+)",
            "Lightning, Physical",
            "Collect all hourglass orbs during the time-stop phase before the arena detonates",
            None,
            &[
                ("Temporalis", "Silk Robe"),
                ("Sandstorm Visage", "Lace Hood"),
                ("The Last Flame", "Incense Relic"),
            ],
            "Zarokh, the Temporal",
        ),
        make_boss_entry(
            "The Trialmaster",
            "Chaos Pinnacle",
            "Temple of Chaos",
            "3 Fate Fragments (Cowardly, Deadly, Victorious)",
            "Physical, Chaos",
            "Avoid red time-freeze rings and break tether distance before blood slam detonation",
            None,
            &[
                ("Mahuxotl's Machination", "Omen Crest Shield"),
                ("The Adorned", "Diamond Jewel"),
                ("Hateforge", "Moulded Mitts"),
            ],
            "The Trialmaster",
        ),
        make_boss_entry(
            "Count Geonor",
            "Act 1 Boss",
            "Ogham Manor (Roof)",
            "Act 1 Campaign Story",
            "Physical, Cold, Bleed",
            "In wolf mist phase listen for the end of each verse and dodge-roll the lunging dash",
            Some("Final boss of Act 1 — unlocks Act 2 Vastiri Desert."),
            &[("The Hammer of Faith", "Giant Maul")],
            "Count Geonor",
        ),
        make_boss_entry(
            "Jamanra, the Abomination",
            "Act 2 Boss",
            "The Dreadnought Vanguard",
            "Act 2 Campaign Story",
            "Lightning, Physical",
            "Stand strictly behind Asala's golden shield during the sandstorm phase; kite lightning pylons",
            Some("Final boss of Act 2 — unlocks Act 3 Ziggurat Encampment."),
            &[],
            "Jamanra, the Abomination",
        ),
        make_boss_entry(
            "Doryani, Royal Thaumaturge",
            "Act 3 Boss",
            "The Black Chambers",
            "Act 3 Campaign Story",
            "Fire, Cold, Lightning, Chaos",
            "Rotate behind Doryani's Triumph mech during sweeping laser beams and step out of slam rings",
            Some("Final boss of Act 3 — unlocks Act 4 Kingsmarch."),
            &[],
            "Doryani, Royal Thaumaturge",
        ),
    ];

    // ── ALL 27 PERMANENT CAMPAIGN REWARDS FROM `crate::widgets::POE2_ACT_REWARDS` ──
    for sec in crate::widgets::POE2_ACT_REWARDS {
        for rew in sec.entries {
            let is_venom = rew.zone.eq_ignore_ascii_case("The Venom Crypts");
            let name = if is_venom {
                "Venom Crypts Draught".to_string()
            } else {
                format!("{} — {}", rew.zone, rew.reward)
            };
            let quest_giver = if is_venom {
                "Servi (Ziggurat Encampment)".to_string()
            } else {
                format!("{} ({})", rew.zone, sec.short_tab)
            };
            let quest_item = if is_venom {
                Some("Corpse-Snake Venom".to_string())
            } else if rew.reward.contains("Gembloom Skull") {
                Some("Gembloom Skull".to_string())
            } else if rew.objective.contains("Gemcrust Skull") || rew.reward.contains("Gemcrust Skull") {
                Some("Gemcrust Skull".to_string())
            } else if rew.objective.contains("Una's Lute") {
                Some("Una's Lute".to_string())
            } else if rew.objective.contains("Renly's Smithing Tools") {
                Some("Renly's Smithing Tools".to_string())
            } else if rew.objective.contains("Final Letter") {
                Some("Final Letter".to_string())
            } else if rew.objective.contains("Clan Relics") {
                Some("Sun & Kabala Clan Relics".to_string())
            } else if rew.objective.contains("Sacrificial Heart") {
                Some("Sacrificial Heart".to_string())
            } else {
                None
            };
            let reward_title = if rew.is_choice {
                format!("Permanent campaign choice — {}", rew.reward)
            } else {
                format!("Permanent reward — {}", rew.reward)
            };
            let reward_lines = if is_venom {
                vec![
                    "Select one permanent bonus from Servi: +25% Stun Threshold, +30% Elemental Ailment Threshold, or +25% Mana Regeneration (irreversible).".to_string(),
                ]
            } else if rew.is_choice {
                vec![format!("{} · Choice bonus: {}.", rew.objective, rew.reward)]
            } else {
                vec![format!("{} in {} permanently grants {}.", rew.objective, rew.zone, rew.reward)]
            };
            let walkthrough_steps = if is_venom {
                vec![
                    "Enter The Venom Crypts inside Jungle Ruins in Act 3".to_string(),
                    "Loot the Corpse-Snake Venom phial from the crypt chamber".to_string(),
                    "Return to Servi in Ziggurat Encampment and select your permanent draught".to_string(),
                ]
            } else {
                vec![
                    format!("Travel to {} ({})", rew.zone, sec.short_tab),
                    format!("Complete objective: {}", rew.objective),
                    format!("Claim permanent reward: {}", rew.reward),
                ]
            };
            let (wiki_url, poe2db_url) = world_entry_wiki_urls(rew.zone, rew.zone);
            let source_short = if is_venom {
                "Act 3 permanent choice — Stun, Ailment, or Mana".to_string()
            } else {
                format!("{} {} — {}", sec.short_tab, rew.zone, rew.reward)
            };
            out.push(WikiDbEntry {
                page_name: name.clone(),
                name,
                item_class: format!("{} Campaign Reward", sec.short_tab),
                rarity: "Reward".to_string(),
                entry_kind: DbEntryKind::Reward,
                buyable: false,
                base_item: Some(rew.zone.to_string()),
                required_level: None,
                drop_level: None,
                source_category: SourceCategory::Reward,
                source_short,
                where_to_find: vec![
                    format!("{} · Zone: {}", sec.short_tab, rew.zone),
                    format!("Objective: {}", rew.objective),
                    format!("Reward: {}", rew.reward),
                ],
                equipment_props: Vec::new(),
                granted_skills: Vec::new(),
                stat_lines: reward_lines.clone(),
                help_text: None,
                icon_url: None,
                icon_cache_key: None,
                wiki_url,
                poe2db_url,
                extra_notes: None,
                skill_details: None,
                quest_details: Some(QuestDetails {
                    act_label: sec.short_tab.to_string(),
                    act_id: sec.id,
                    optional: true,
                    quest_giver,
                    zone: rew.zone.to_string(),
                    quest_item,
                    reward_title,
                    reward_lines,
                    is_irreversible_choice: rew.is_choice,
                    walkthrough_steps,
                }),
                boss_details: None,
                match_reason: None,
            });
        }
    }

    out
}

/// Instant offline search across the curated PoE2 Quests, Bosses, and Campaign Rewards catalog.
pub fn search_local_catalog(raw_query: &str, filter: InfoDbFilter) -> Vec<WikiDbEntry> {
    let q = raw_query.trim();
    let tokens = tokenize_search_query(q);
    let catalog = local_world_catalog();

    catalog
        .into_iter()
        .filter(|e| {
            let kind_ok = match filter {
                InfoDbFilter::All => true,
                InfoDbFilter::Quest => e.entry_kind == DbEntryKind::Quest,
                InfoDbFilter::BossOrMob => e.entry_kind == DbEntryKind::Boss,
                InfoDbFilter::Reward => e.entry_kind == DbEntryKind::Reward,
                InfoDbFilter::Unique | InfoDbFilter::Gems => false,
            };
            if !kind_ok {
                return false;
            }
            if tokens.is_empty() {
                return true;
            }
            let mut hay = format!(
                "{} {} {} {} {}",
                e.name,
                e.item_class,
                e.source_short,
                e.where_to_find.join(" "),
                e.stat_lines.join(" ")
            );
            if let Some(ref qd) = e.quest_details {
                hay.push_str(&format!(
                    " {} {} {} {} {} {}",
                    qd.act_label,
                    qd.quest_giver,
                    qd.zone,
                    qd.quest_item.as_deref().unwrap_or(""),
                    qd.reward_title,
                    qd.walkthrough_steps.join(" ")
                ));
            }
            if let Some(ref bd) = e.boss_details {
                let drops = bd
                    .signature_drops
                    .iter()
                    .map(|d| format!("{} {}", d.name, d.base_type))
                    .collect::<Vec<_>>()
                    .join(" ");
                hay.push_str(&format!(
                    " {} {} {} {} {} {} {}",
                    bd.category,
                    bd.arena,
                    bd.access_key,
                    bd.damage_types,
                    bd.mechanics,
                    bd.campaign_encounter_note.as_deref().unwrap_or(""),
                    drops
                ));
            }
            let hay_low = hay.to_ascii_lowercase();
            tokens.iter().all(|g| token_hits_text(g, &hay_low))
        })
        .collect()
}

fn rank_and_annotate_entries(
    entries: &mut [WikiDbEntry],
    query: &str,
    tokens: &[SearchTokenGroup],
) {
    let ql = query.trim().to_ascii_lowercase();
    for e in entries.iter_mut() {
        let name_exact = !ql.is_empty() && e.name.to_ascii_lowercase() == ql;
        e.match_reason = if name_exact {
            None
        } else {
            build_match_reason_snippet(e, tokens)
        };
    }
    entries.sort_by(|a, b| {
        let sa = score_search_entry(a, &ql, tokens);
        let sb = score_search_entry(b, &ql, tokens);
        sb.cmp(&sa)
            .then_with(|| a.name.len().cmp(&b.name.len()))
            .then_with(|| a.name.cmp(&b.name))
    });
}

fn strip_inline_wiki_tooltip_blob(line: &str) -> String {
    // MediaWiki `explaintext=1` flattens inline PoE2 item hoverboxes right into prose, e.g.:
    // "Pragmatism is a unique Maji PlatemailMaji PlatemailArmour: 303Evasion: 276...Requires Level 65."
    const MARKERS: &[&str] = &[
        "Armour:",
        "Evasion:",
        "Energy Shield:",
        "Physical Damage:",
        "Elemental Damage:",
        "Critical Hit Chance:",
        "Attacks per Second:",
        "Quality:",
        "Block chance:",
        "Movement Speed:",
        "Requires Level",
        "Charm Slots:",
        "Item Level:",
    ];
    let mut earliest: Option<usize> = None;
    for marker in MARKERS {
        if let Some(pos) = line.find(marker) {
            if pos > 12 && line[..pos].ends_with(|c: char| c.is_ascii_alphanumeric() || c == ')') {
                earliest = Some(earliest.map_or(pos, |e| e.min(pos)));
            }
        }
    }
    let Some(pos) = earliest else {
        return line.to_string();
    };
    let mut before = line[..pos].trim_end();
    // Strip duplicated hoverbox header glued onto the base item name ("Maji PlatemailMaji Platemail").
    let max_half = (before.len() / 2).min(48);
    for len in (3..=max_half).rev() {
        let mid = before.len() - len;
        let start = mid - len;
        if !before.is_char_boundary(start) || !before.is_char_boundary(mid) {
            continue;
        }
        let starts_at_word = start == 0
            || before[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace());
        if starts_at_word && before[start..mid].eq_ignore_ascii_case(&before[mid..]) {
            before = before[..mid].trim_end();
            break;
        }
    }
    if before.is_empty() {
        return String::new();
    }
    if before.ends_with(['.', '!', '?']) {
        before.to_string()
    } else {
        format!("{before}.")
    }
}

fn extract_concise_wiki_notes(raw_extract: &str) -> String {
    let mut picked: Vec<String> = Vec::new();
    for raw_line in raw_extract.lines().map(str::trim) {
        if raw_line.is_empty() {
            continue;
        }
        let low = raw_line.to_ascii_lowercase();
        if low == "version history"
            || low == "references"
            || low == "see also"
            || low == "gallery"
            || low == "patch notes"
        {
            break;
        }
        if low == "item acquisition" || low == "mechanics" {
            continue;
        }
        let line = strip_inline_wiki_tooltip_blob(raw_line);
        if line.is_empty() {
            continue;
        }
        if line.len() > 260 {
            let trimmed: String = line.chars().take(240).collect();
            picked.push(format!("{trimmed}…"));
        } else {
            picked.push(line);
        }
        if picked.len() >= 3 {
            break;
        }
    }
    picked.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_poe2wiki_hoverboxes_and_classifies_quest_and_boss_drops() {
        let raw = r#"Drops from [[Zarokh, the Temporal]] when completing a Level 80+ [[Trial of the Sekhemas]] run using &lt;span class=&quot;hoverbox c-item-hoverbox&quot;&gt;&lt;span class=&quot;hoverbox__activator&quot;&gt;[[File:The Last Flame.png|16px]][[The Last Flame|The Last Flame]]&lt;/span&gt;&lt;span class=&quot;hoverbox__display&quot;&gt;&lt;span class=&quot;item-box&quot;&gt;NOISY TOOLTIP&lt;/span&gt;&lt;/span&gt;&lt;/span&gt;."#;
        let clean = clean_poe2wiki_markup(raw);
        assert!(clean.contains("Zarokh, the Temporal"), "got: {clean}");
        assert!(clean.contains("The Last Flame"), "got: {clean}");
        assert!(!clean.contains("NOISY TOOLTIP"), "must strip hoverbox display: {clean}");
        assert!(!clean.contains("[["), "must strip wiki brackets: {clean}");

        let (cat, short, _) = classify_source(&clean, "Body Armour", true, true, Some(80));
        assert_eq!(cat, SourceCategory::MobOrBoss);
        assert!(short.contains("Zarokh"));

        let quest_raw = "Obtained from [[Servi]] as a possible quest reward for completing [[The Slithering Dead]].";
        let qclean = clean_poe2wiki_markup(quest_raw);
        let (qcat, _, _) = classify_source(&qclean, "Quest Item", false, true, Some(1));
        assert_eq!(qcat, SourceCategory::Quest);

        let mob_raw = "Can drop randomly from [[Sun Clan Scavenger]] enemies in [[The Bone Pits]].";
        let mclean = clean_poe2wiki_markup(mob_raw);
        let (mcat, _, _) = classify_source(&mclean, "Quest Item", true, true, Some(1));
        assert_eq!(mcat, SourceCategory::MobOrBoss);
    }

    #[test]
    fn merges_multiple_quest_sources_for_same_item() {
        let rows = vec![
            serde_json::json!({
                "title": {
                    "page": "Book of Specialisation",
                    "name": "Book of Specialisation",
                    "class": "Quest Item",
                    "rarity": "Normal",
                    "drop enabled": "0",
                    "is drop restricted": "1",
                    "drop text": "Obtained by defeating [[The Abominable Yeti]] then speaking to [[Hilda]]."
                }
            }),
            serde_json::json!({
                "title": {
                    "page": "Book of Specialisation",
                    "name": "Book of Specialisation",
                    "class": "Quest Item",
                    "rarity": "Normal",
                    "drop enabled": "0",
                    "is drop restricted": "1",
                    "drop text": "Obtained from [[The Hooded One]] at [[Kingsmarch]] after completing all three [[Interlude]] areas."
                }
            }),
        ];
        let merged = parse_and_merge_cargo_rows(&rows);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].where_to_find.len(), 2);
        assert!(merged[0].where_to_find[0].contains("The Abominable Yeti"));
        assert!(merged[0].where_to_find[1].contains("The Hooded One"));
    }

    #[test]
    fn builds_direct_mediawiki_static_icon_url_and_decodes_entities() {
        assert_eq!(
            poe2wiki_static_icon_url("File:Ab Aeterno inventory icon.png").as_deref(),
            Some("https://www.poe2wiki.net/images/c/cd/Ab_Aeterno_inventory_icon.png")
        );
        assert_eq!(
            poe2wiki_static_icon_url("File:Alchemist&#039;s Boon inventory icon.png").as_deref(),
            Some("https://www.poe2wiki.net/images/7/7a/Alchemist%27s_Boon_inventory_icon.png")
        );
        let noisy = "Pragmatism is a unique Maji PlatemailMaji PlatemailArmour: 303Evasion: 276Movement Speed: -4.0%Requires Level 65, 67 Str, 67 Dex.\nGrants Wildwood Empowerment Bonuses based on your Charms.";
        let cleaned = extract_concise_wiki_notes(noisy);
        assert!(cleaned.starts_with("Pragmatism is a unique Maji Platemail."), "got: {cleaned}");
        assert!(!cleaned.contains("PlatemailMaji"), "got: {cleaned}");
        assert!(cleaned.contains("Wildwood Empowerment"), "got: {cleaned}");
    }

    #[test]
    fn enriches_skill_spirit_support_and_granted_skills_accurately() {
        let item_rows = vec![
            serde_json::json!({
                "title": {
                    "page": "Hammer of the Gods",
                    "name": "Hammer of the Gods",
                    "class": "Skill Gem",
                    "rarity": "Normal",
                    "drop enabled": "0",
                    "is drop restricted": "0"
                }
            }),
            serde_json::json!({
                "title": {
                    "page": "Herald of Ash",
                    "name": "Herald of Ash",
                    "class": "Skill Gem",
                    "rarity": "Normal",
                    "drop enabled": "0",
                    "is drop restricted": "0"
                }
            }),
            serde_json::json!({
                "title": {
                    "page": "Brutality II",
                    "name": "Brutality II",
                    "class": "Support Gem",
                    "rarity": "Normal",
                    "drop enabled": "0",
                    "is drop restricted": "0"
                }
            }),
        ];
        let mut entries = parse_and_merge_cargo_rows(&item_rows);
        let gem_rows = vec![
            serde_json::json!({"title": {"page": "Hammer of the Gods", "gem tier": "13", "gem tags": "Attack,AoE,Melee,Slam", "primary attribute": "strength", "gem description": "Call down a massive hammer."}}),
            serde_json::json!({"title": {"page": "Herald of Ash", "gem tier": "4", "gem tags": "Buff,Persistent,Fire,Herald", "primary attribute": "strength", "gem description": "Overkill explosions ignite nearby foes."}}),
            serde_json::json!({"title": {"page": "Brutality II", "gem tier": "2", "gem tags": "Support,Physical", "primary attribute": "strength", "gem description": "Boosts Physical damage."}}),
        ];
        let skill_rows = vec![
            serde_json::json!({"title": {"page": "Hammer of the Gods", "skill id": "HammerOfTheGodsPlayer", "cast time": "1", "item class restriction": "One Hand Mace,Two Hand Mace", "max level": "20"}}),
            serde_json::json!({"title": {"page": "Herald of Ash", "skill id": "HeraldOfAshPlayer", "cast time": "0", "max level": "20"}}),
        ];
        let lv0_rows = vec![
            serde_json::json!({"title": {"page": "Herald of Ash", "spirit reservation flat": "30"}}),
            serde_json::json!({"title": {"page": "Brutality II", "cost multiplier": "120"}}),
        ];
        apply_batched_gem_enrichment(&mut entries, &gem_rows, &skill_rows, &lv0_rows);

        let hotg = entries.iter().find(|e| e.name == "Hammer of the Gods").unwrap();
        let hd = hotg.skill_details.as_ref().unwrap();
        assert_eq!(hd.kind_label, "Skill Gem");
        assert_eq!(hd.uncut_gem_requirement.as_deref(), Some("Uncut Skill Gem — Level 13+"));
        assert_eq!(hd.min_char_level, Some(52));
        assert_eq!(hotg.required_level, Some(52));
        assert_eq!(hotg.source_category, SourceCategory::Gemcutting);

        let hoa = entries.iter().find(|e| e.name == "Herald of Ash").unwrap();
        let had = hoa.skill_details.as_ref().unwrap();
        assert_eq!(had.kind_label, "Spirit Gem");
        assert_eq!(had.uncut_gem_requirement.as_deref(), Some("Uncut Spirit Gem — Level 4+"));
        assert_eq!(had.min_char_level, Some(10));
        assert_eq!(had.spirit_reservation, Some(30));

        let brut = entries.iter().find(|e| e.name == "Brutality II").unwrap();
        let bd = brut.skill_details.as_ref().unwrap();
        assert_eq!(bd.kind_label, "Support Gem");
        assert_eq!(bd.uncut_gem_requirement.as_deref(), Some("Uncut Support Gem — Tier 2"));
        assert_eq!(bd.cost_multiplier, Some(120));

        // Standalone Granted Skill (e.g. Jewel / Unique / Ascendancy)
        let standalone_rows = vec![serde_json::json!({
            "title": {
                "page": "Fire Spell on Hit",
                "active skill name": "Fire Spell on Melee Hit",
                "skill id": "MetaCastFireSpellOnHitPlayer",
                "description": "Triggers socketed [[Fire]] spells on Melee Hit.",
                "cast time": "0",
                "skill icon": "File:Fire Spell on Melee Hit skill icon.png"
            }
        })];
        merge_standalone_skill_rows(&mut entries, &standalone_rows);
        let fsoh = entries.iter_mut().find(|e| e.page_name == "Fire Spell on Hit").unwrap();
        assert_eq!(fsoh.source_category, SourceCategory::GrantedSkill);
        fsoh.apply_granted_sources(vec![
            "Ascendancy (Smith of Kitava): Heat of the Forge".to_string(),
            "Unique Jewel: Example Skill Jewel".to_string(),
        ]);
        assert!(fsoh.where_to_find.iter().any(|l| l.contains("Smith of Kitava")));
        assert!(fsoh.where_to_find.iter().any(|l| l.contains("Unique Jewel")));
    }

    #[test]
    fn search_engine_expands_single_keywords_ranks_and_extracts_match_reasons() {
        let ms_toks = tokenize_search_query("ms");
        assert_eq!(ms_toks.len(), 1);
        assert!(ms_toks[0].variants.iter().any(|v| v == "movement speed"));

        let armor_toks = tokenize_search_query("fire armor for rings");
        assert_eq!(armor_toks.len(), 3); // stopword "for" dropped
        assert!(armor_toks[1].variants.iter().any(|v| v == "armour"));
        assert!(armor_toks[2].variants.iter().any(|v| v == "ring"));

        assert!(text_matches_search_query("+25% increased Movement Speed", "ms"));
        assert!(text_matches_search_query("+100 to Spirit", "spirit"));
        assert!(!text_matches_search_query("+50 to maximum Life", "spirit"));

        let w = build_cargo_where("fire ring", InfoDbFilter::All);
        assert!(w.contains("stat_text LIKE '%fire%'"));
        assert!(w.contains("class LIKE '%ring%'"));

        // Ranking puts exact name first, then stat-matched Unique above white normal item, with snippet!
        let rows = vec![
            serde_json::json!({
                "title": {
                    "page": "Plain Stick",
                    "name": "Plain Stick",
                    "class": "Wand",
                    "rarity": "Normal",
                    "stat text": "+10 to Spirit",
                    "drop enabled": "1"
                }
            }),
            serde_json::json!({
                "title": {
                    "page": "Alpha's Howl",
                    "name": "Alpha's Howl",
                    "class": "Helmet",
                    "rarity": "Unique",
                    "base item": "Armoured Cap",
                    "stat text": "+100 to Spirit<br>Presence Area of Effect is doubled",
                    "drop enabled": "1"
                }
            }),
            serde_json::json!({
                "title": {
                    "page": "Uncut Spirit Gem",
                    "name": "Uncut Spirit Gem",
                    "class": "Uncut Spirit Gem",
                    "rarity": "Normal",
                    "drop enabled": "1"
                }
            }),
        ];
        let mut entries = parse_and_merge_cargo_rows(&rows);
        let toks = tokenize_search_query("spirit");
        rank_and_annotate_entries(&mut entries, "spirit", &toks);
        assert_eq!(entries[0].name, "Uncut Spirit Gem");
        assert_eq!(entries[1].name, "Alpha's Howl");
        assert_eq!(entries[1].match_reason.as_deref(), Some("+100 to Spirit"));
    }

    #[test]
    fn enriches_armours_and_weapons_with_granted_skills_and_base_defences() {
        let item_rows = vec![
            serde_json::json!({
                "title": {
                    "page": "The Coming Calamity",
                    "name": "The Coming Calamity",
                    "class": "Body Armour",
                    "rarity": "Unique",
                    "base item": "Heroic Armour",
                    "required level": "52",
                    "required strength": "60",
                    "required dexterity": "60",
                    "stat text": "+(30-40)% to all [[Elemental]] [[Resistances]]<br>[[Herald]] Skills deal (50-100)% increased Damage",
                    "drop enabled": "1"
                }
            }),
            serde_json::json!({
                "title": {
                    "page": "Candlemaker",
                    "name": "Candlemaker",
                    "class": "Gloves",
                    "rarity": "Unique",
                    "base item": "Sombre Gloves",
                    "stat text": "(50-80)% increased [[Energy Shield]]<br>(20-40)% increased [[Fire]] Damage",
                    "drop enabled": "1"
                }
            }),
        ];
        let mut entries = parse_and_merge_cargo_rows(&item_rows);
        let inherent_rows = vec![
            serde_json::json!({
                "title": {
                    "page": "The Coming Calamity",
                    "inherent skills ids": "HeraldOfAshPlayer,HeraldOfIcePlayer,HeraldOfThunderPlayer",
                    "inherent skills text": "Grants Skill: Level (14-20) [[Herald of Ash|Herald of Ash]]<br>Grants Skill: Level (14-20) [[Herald of Ice|Herald of Ice]]<br>Grants Skill: Level (14-20) [[Herald of Thunder|Herald of Thunder]]"
                }
            }),
            serde_json::json!({
                "title": {
                    "page": "Candlemaker",
                    "inherent skills ids": "CandlemakersIncineratePlayer",
                    "inherent skills text": "Grants Skill: Level (1-20) <strong class=\"error\"><span class=\"module-error\">Module Error: No skills found with q_where = skill.skill_id=\"CandlemakersIncineratePlayer\"[[Category:Pages with broken skill links]]</span></strong>"
                }
            }),
        ];
        let armour_rows = vec![
            serde_json::json!({
                "title": {
                    "page": "The Coming Calamity",
                    "armour range text": "257",
                    "evasion range text": "234",
                    "energy shield range text": "0",
                    "movement speed": "-4"
                }
            }),
            serde_json::json!({
                "title": {
                    "page": "Candlemaker",
                    "armour range text": "0",
                    "evasion range text": "0",
                    "energy shield range text": "(22-27)",
                    "movement speed": "0"
                }
            }),
        ];
        let mut skill_meta = HashMap::new();
        skill_meta.insert(
            "candlemakersincinerateplayer".to_string(),
            (
                "Candlemaker's Incinerate".to_string(),
                Some("Conjure a torrent of Fire from your hand, Igniting enemies in front of you.".to_string()),
            ),
        );

        apply_batched_equipment_enrichment(&mut entries, &inherent_rows, &armour_rows, &[], &skill_meta);

        let cal = entries.iter().find(|e| e.name == "The Coming Calamity").unwrap();
        assert_eq!(cal.granted_skills.len(), 3);
        assert!(cal.granted_skills[0].header.contains("Herald of Ash"));
        assert!(cal.granted_skills[1].header.contains("Herald of Ice"));
        assert!(cal.granted_skills[2].header.contains("Herald of Thunder"));
        assert!(cal.equipment_props.iter().any(|p| p == "Armour 257"));
        assert!(cal.equipment_props.iter().any(|p| p == "Evasion 234"));
        assert!(cal.equipment_props.iter().any(|p| p == "Move -4%"));
        assert!(cal.equipment_props.iter().any(|p| p.contains("60 Str")));

        let cm = entries.iter().find(|e| e.name == "Candlemaker").unwrap();
        assert_eq!(cm.granted_skills.len(), 1);
        assert_eq!(
            cm.granted_skills[0].header,
            "Grants Skill: Level (1-20) Candlemaker's Incinerate"
        );
        assert!(!cm.granted_skills[0].header.contains("Module Error"));
        assert!(cm.granted_skills[0]
            .description
            .as_deref()
            .unwrap()
            .contains("torrent of Fire"));
        assert!(cm.equipment_props.iter().any(|p| p == "ES (22-27)"));

        let toks = tokenize_search_query("incinerate");
        assert_eq!(
            build_match_reason_snippet(cm, &toks).as_deref(),
            Some("Grants Skill: Level (1-20) Candlemaker's Incinerate")
        );
    }

    #[test]
    fn local_world_catalog_covers_quests_bosses_and_all_27_campaign_rewards() {
        let quests = search_local_catalog("", InfoDbFilter::Quest);
        assert!(quests.len() >= 15, "expected >=15 curated quests, got {}", quests.len());
        let ominous = search_local_catalog("ominous altars", InfoDbFilter::Quest);
        assert_eq!(ominous.len(), 1);
        assert_eq!(ominous[0].entry_kind, DbEntryKind::Quest);
        assert_eq!(ominous[0].entry_kind.label(), "Quest");
        assert!(!ominous[0].buyable);
        let qd = ominous[0].quest_details.as_ref().expect("quest details");
        assert_eq!(qd.act_id, 1);
        assert!(qd.quest_giver.contains("Finn"));
        assert_eq!(qd.quest_item.as_deref(), Some("Gembloom Skull"));
        assert_eq!(qd.walkthrough_steps.len(), 4);

        let bosses = search_local_catalog("", InfoDbFilter::BossOrMob);
        assert!(bosses.len() >= 9, "expected >=9 curated bosses, got {}", bosses.len());
        let king = search_local_catalog("ingenuity", InfoDbFilter::BossOrMob);
        assert_eq!(king.len(), 1);
        assert_eq!(king[0].name, "The King in the Mists");
        assert_eq!(king[0].entry_kind, DbEntryKind::Boss);
        assert!(!king[0].buyable);
        let bd = king[0].boss_details.as_ref().expect("boss details");
        assert_eq!(bd.arena, "Crux of Nothingness");
        assert!(bd.signature_drops.iter().any(|d| d.name == "Ingenuity"));

        let rewards = search_local_catalog("", InfoDbFilter::Reward);
        let expected_rewards: usize = crate::widgets::POE2_ACT_REWARDS
            .iter()
            .map(|s| s.entries.len())
            .sum();
        assert_eq!(rewards.len(), expected_rewards, "all POE2_ACT_REWARDS must be searchable");
        assert!(rewards.iter().all(|r| r.entry_kind == DbEntryKind::Reward && !r.buyable));
        let venom = search_local_catalog("venom", InfoDbFilter::Reward);
        assert_eq!(venom.len(), 1);
        assert_eq!(venom[0].name, "Venom Crypts Draught");
        assert!(venom[0].quest_details.as_ref().unwrap().is_irreversible_choice);
    }

    #[test]
    #[ignore]
    fn live_poe2wiki_smoke() {
        let mut client = WikiDbClient::new();
        for (q, filter) in [
            ("spirit", InfoDbFilter::All),
            ("ms", InfoDbFilter::All),
            ("thorns", InfoDbFilter::All),
            ("fire ring", InfoDbFilter::All),
            ("ignite", InfoDbFilter::All),
            ("Ingenuity", InfoDbFilter::All),
            ("Candlemaker", InfoDbFilter::All),
            ("The Coming Calamity", InfoDbFilter::All),
            ("Hammer of the Gods", InfoDbFilter::Gems),
            ("Fire Spell on Hit", InfoDbFilter::Gems),
        ] {
            std::thread::sleep(Duration::from_millis(900));
            let res = client.search(q, filter).expect("live poe2wiki query failed");
            assert!(
                !res.entries.is_empty(),
                "expected matches for query={q} filter={filter:?}"
            );
            if q == "Candlemaker" {
                let cm = res
                    .entries
                    .iter()
                    .find(|e| e.name.eq_ignore_ascii_case("Candlemaker"))
                    .expect("expected Candlemaker entry");
                assert!(
                    cm.granted_skills
                        .iter()
                        .any(|g| g.header.contains("Incinerate") && !g.header.contains("Module Error")),
                    "expected Candlemaker to show clean Candlemaker's Incinerate granted skill, got {:?}",
                    cm.granted_skills
                );
                let det = client.fetch_equipment_detail_props(&cm.page_name, &cm.item_class, false);
                assert!(
                    det.equipment_props.iter().any(|p| p.contains("ES")),
                    "expected Candlemaker ES defence prop, got {:?}",
                    det.equipment_props
                );
            }
            if q == "The Coming Calamity" {
                let cal = res
                    .entries
                    .iter()
                    .find(|e| e.name.eq_ignore_ascii_case("The Coming Calamity"))
                    .expect("expected The Coming Calamity entry");
                assert!(
                    cal.granted_skills.len() >= 3
                        && cal.granted_skills.iter().any(|g| g.header.contains("Herald of Ash")),
                    "expected The Coming Calamity to show all 3 granted Heralds, got {:?}",
                    cal.granted_skills
                );
            }
            let top3: Vec<String> = res
                .entries
                .iter()
                .take(3)
                .map(|e| format!("{} [{}] ({:?})", e.name, e.item_class, e.match_reason))
                .collect();
            eprintln!(
                "[LIVE] '{q}' ({} hits in {}ms) -> {}",
                res.entries.len(),
                res.elapsed_ms,
                top3.join(" | ")
            );
        }
    }
}
