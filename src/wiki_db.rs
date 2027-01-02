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
#[allow(unused_imports)]
pub use crate::wiki_data::{
    anoint_recipes, canonical_slug, lookup_gem_synergies, lookup_pinnacle_cheat_card,
    lookup_static_entry, lookup_unique_demand_note, pinnacle_cheat_cards, search_anoint_recipes,
    static_archetype_synergies, static_unique_demand_notes, static_wiki_entries, AnointBudgetTier,
    AnointBuildArchetype, AnointRecipe, DamageElement, DamageThreat, GemSynergyPair,
    PinnacleDropSpec, StaticArchetypeSynergy, StaticBossMeta, StaticGemMeta,
    StaticPinnacleCheatCard, StaticQuestMeta, StaticUniqueDemandNote, StaticWikiEntry,
    WikiCategory,
};
#[allow(unused_imports)]
pub use crate::wiki_links::{
    link_wiki_lines_cached, link_wiki_text, link_wiki_text_cached, resolve_wiki_link,
    MarketOriginMarker, OwnedWikiTextSegment, WikiLinkSession, WikiNavHistory, WikiNavTarget,
    WikiTextSegment,
};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InfoDbFilter {
    All,
    Unique,
    Gems,
    Quest,
    BossOrMob,
    Reward,
}

#[allow(dead_code)]
impl InfoDbFilter {
    #[allow(dead_code)]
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

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct BossDetails {
    pub category: String,
    pub arena: String,
    pub access_key: String,
    pub damage_types: String,
    pub mechanics: String,
    pub campaign_encounter_note: Option<String>,
    pub signature_drops: Vec<BossDropEntry>,
    pub pinnacle_card: Option<&'static StaticPinnacleCheatCard>,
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
        self.quest_details.is_some()
            || self.boss_details.is_some()
            || (self.icon_url.is_none()
                && (crate::wiki_data::lookup_static_entry(&self.page_name).is_some()
                    || crate::wiki_data::lookup_static_entry(&self.name).is_some()))
    }

    #[allow(dead_code)]
    pub fn canonical_id(&self) -> String {
        if let Some(st) = self.static_entry() {
            return st.id.to_string();
        }
        crate::wiki_data::canonical_slug(&self.name)
    }

    #[allow(dead_code)]
    pub fn static_entry(&self) -> Option<&'static StaticWikiEntry> {
        crate::wiki_data::lookup_static_entry(&self.page_name)
            .or_else(|| crate::wiki_data::lookup_static_entry(&self.name))
    }

    #[allow(dead_code)]
    pub fn wiki_category(&self) -> WikiCategory {
        if let Some(st) = self.static_entry() {
            return st.category;
        }
        match self.entry_kind {
            DbEntryKind::Unique => WikiCategory::Unique,
            DbEntryKind::Gem | DbEntryKind::GrantedSkill => WikiCategory::Gem,
            DbEntryKind::Quest | DbEntryKind::Reward => WikiCategory::Quest,
            DbEntryKind::Boss => WikiCategory::Boss,
            DbEntryKind::Item => {
                let cls = self.item_class.to_ascii_lowercase();
                if cls.contains("keystone") {
                    WikiCategory::Keystone
                } else if cls.contains("ascendancy") {
                    WikiCategory::Ascendancy
                } else if cls.contains("rune")
                    || cls.contains("soul core")
                    || cls.contains("socketable")
                    || cls.contains("augment")
                    || cls.contains("talisman")
                    || cls.contains("idol")
                {
                    WikiCategory::Socketable
                } else if cls.contains("currency")
                    || cls.contains("omen")
                    || cls.contains("essence")
                    || cls.contains("catalyst")
                    || cls.contains("distilled")
                    || cls.contains("anoint")
                    || cls.contains("liquid")
                    || cls.contains("waystone")
                    || cls.contains("tablet")
                    || cls.contains("splinter")
                    || cls.contains("breachstone")
                    || cls.contains("trial coin")
                    || cls.contains("pinnacle key")
                    || cls.contains("map fragment")
                    || cls.contains("logbook")
                    || cls.contains("ultimatum")
                {
                    WikiCategory::Crafting
                } else if cls.contains("mechanic")
                    || cls.contains("glossary")
                    || cls.contains("zone")
                    || cls.contains("area")
                    || cls.contains("wiki page")
                    || cls.contains("passive")
                {
                    WikiCategory::Mechanic
                } else {
                    WikiCategory::ItemBase
                }
            }
        }
    }

    #[allow(dead_code)]
    pub fn related_entries(&self) -> Vec<&'static StaticWikiEntry> {
        let Some(st) = self.static_entry() else {
            return Vec::new();
        };
        st.see_also
            .iter()
            .filter_map(|id| crate::wiki_data::lookup_static_entry(id))
            .collect()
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
    disk_item_catalog: Option<crate::trade::ItemCatalog>,
    disk_catalog_checked: bool,
    cargo_cooldown_until: Option<Instant>,
    wiki_cooldown_until: Option<Instant>,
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
            disk_item_catalog: None,
            disk_catalog_checked: false,
            cargo_cooldown_until: None,
            wiki_cooldown_until: None,
        }
    }

    fn is_wiki_cooled_down(&self) -> bool {
        self.wiki_cooldown_until
            .is_some_and(|until| Instant::now() < until)
    }

    fn is_cargo_cooled_down(&self) -> bool {
        self.is_wiki_cooled_down()
            || self
                .cargo_cooldown_until
                .is_some_and(|until| Instant::now() < until)
    }

    fn note_cargo_result<T>(&mut self, res: Result<T>) -> Result<T> {
        if let Err(ref e) = res {
            if is_cloudflare_challenge_error(e) {
                let until = Instant::now() + Duration::from_secs(60);
                self.wiki_cooldown_until = Some(until);
                self.cargo_cooldown_until = Some(until);
            } else if is_rate_limit_error(e) {
                self.cargo_cooldown_until = Some(Instant::now() + Duration::from_secs(10));
            }
        }
        res
    }

    fn note_wiki_result<T>(&mut self, res: Result<T>) -> Result<T> {
        if let Err(ref e) = res {
            if is_cloudflare_challenge_error(e) {
                let until = Instant::now() + Duration::from_secs(60);
                self.wiki_cooldown_until = Some(until);
                self.cargo_cooldown_until = Some(until);
            }
        }
        res
    }

    fn ensure_disk_item_catalog(&mut self) -> Option<&crate::trade::ItemCatalog> {
        if !self.disk_catalog_checked {
            self.disk_catalog_checked = true;
            let path = crate::config::config_dir().join("trade2_items.json");
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(cat) = serde_json::from_str::<crate::trade::ItemCatalog>(&raw) {
                    if !cat.bases_lower.is_empty() || !cat.uniques_lower.is_empty() {
                        self.disk_item_catalog = Some(cat);
                    }
                }
            }
        }
        self.disk_item_catalog.as_ref()
    }

    fn cargo_query(
        &mut self,
        tables: &str,
        join_on: Option<&str>,
        fields: &str,
        where_clause: &str,
        limit: usize,
    ) -> Result<Vec<Value>> {
        if self.is_cargo_cooled_down() {
            return Err(anyhow!(
                "PoE2 Wiki is busy for a moment — please wait a second and try again."
            ));
        }
        let res = cargo_query_with(&self.http, tables, join_on, fields, where_clause, limit);
        self.note_cargo_result(res)
    }

    /// Search the live `poe2wiki.net` database like a search engine:
    /// a single keyword (or multi-word combo + PoE2 shorthand like `ms`, `es`, `crit`, `armor`)
    /// matches item names, classes, bases, stats/effects, skill descriptions, gem tags,
    /// quests, bosses, and mobs — ranked by relevance with "why it matched" snippets!
    ///
    /// Uses a resilient multi-stage fallback chain:
    /// 1) Structured Cargo queries (`items`, `skill`, `skill_gems`, `inherent_skills`, `passive_skills`)
    /// 2) Rare-item base extraction (`"Woe Wrap — Ornate Plate"` -> `"Ornate Plate"`)
    /// 3) MediaWiki full-site search (`action=query&list=search`) + Cargo hydration + page extracts
    ///    (resolves missing apostrophes like `Atziris Disdain`, renamed items like `Scattershot` -> `Multishot I`,
    ///    and non-item pages like campaign bosses/zones/quests)
    /// 4) Official PoE2 Trade2 `ItemCatalog` fallback if `poe2wiki.net` is temporarily unreachable.
    ///
    /// Never caches 0-result or degraded/errored responses!
    pub fn search(&mut self, raw_query: &str, filter: InfoDbFilter) -> Result<WikiDbSearchResult> {
        self.search_with_catalog(raw_query, filter, None)
    }

    /// Same resilient search pipeline as [`WikiDbClient::search`], optionally using an already-loaded
    /// Trade2 [`crate::trade::ItemCatalog`] directly without re-reading disk.
    #[allow(dead_code)]
    pub fn search_with_catalog(
        &mut self,
        raw_query: &str,
        filter: InfoDbFilter,
        catalog: Option<&crate::trade::ItemCatalog>,
    ) -> Result<WikiDbSearchResult> {
        let q = raw_query.trim();
        let rare_candidate = extract_rare_item_base_candidate(q);
        // When the input has an explicit rare-item title separator (`"Woe Wrap — Ornate Plate"`),
        // search the canonical base candidate directly so we don't burn Cargo queries on random rare names!
        let has_explicit_sep = q.contains(" — ")
            || q.contains(" – ")
            || q.contains(" - ")
            || q.contains('—')
            || q.contains('–')
            || q.contains('\n')
            || q.contains('|');
        let search_q = if has_explicit_sep {
            rare_candidate.as_deref().unwrap_or(q)
        } else {
            q
        };
        let cache_key = (q.to_ascii_lowercase(), filter);
        let alt_cache_key = (search_q.to_ascii_lowercase(), filter);
        for key in [&cache_key, &alt_cache_key] {
            if let Some((ts, cached)) = self.search_cache.get(key) {
                if ts.elapsed() < Duration::from_secs(600) && !cached.entries.is_empty() {
                    let mut res = cached.clone();
                    res.query = q.to_string();
                    res.from_cache = true;
                    res.elapsed_ms = 0;
                    return Ok(res);
                }
            }
        }

        let t0 = Instant::now();
        let tokens = tokenize_search_query(search_q);
        let local_hits = search_local_catalog(q, filter);

        // Rewards are 100% local (all 27 permanent POE2_ACT_REWARDS entries), and browsing
        // Quests or Bosses with an empty query returns the complete curated catalog instantly!
        if filter == InfoDbFilter::Reward
            || (tokens.is_empty() && matches!(filter, InfoDbFilter::Quest | InfoDbFilter::BossOrMob))
        {
            let mut entries = local_hits;
            rank_and_annotate_entries(&mut entries, search_q, &tokens);
            let result = WikiDbSearchResult {
                query: q.to_string(),
                filter,
                entries,
                elapsed_ms: t0.elapsed().as_millis() as u64,
                from_cache: false,
            };
            if !result.entries.is_empty() {
                if self.search_cache.len() >= 64 {
                    self.search_cache.clear();
                }
                self.search_cache
                    .insert(cache_key, (Instant::now(), result.clone()));
            }
            return Ok(result);
        }

        let fields = "_pageName=page,name,class,rarity,base_item,drop_enabled,is_drop_restricted,drop_level,required_level,required_strength,required_dexterity,required_intelligence,drop_text,help_text,stat_text,description,flavour_text,inventory_icon";

        let mut all_item_rows: Vec<Value> = Vec::new();
        let mut skill_rows: Vec<Value> = Vec::new();
        let mut passive_entries: Vec<WikiDbEntry> = Vec::new();
        let mut mw_extra_entries: Vec<WikiDbEntry> = Vec::new();
        let mut redirect_notes: HashMap<String, String> = HashMap::new();
        let mut had_live_error = false;
        let mut last_live_error: Option<anyhow::Error> = None;

        if tokens.is_empty() {
            let where_clause = build_cargo_where(search_q, filter);
            match self.cargo_query("items", None, fields, &where_clause, 45) {
                Ok(rows) => all_item_rows = rows,
                Err(e) => {
                    had_live_error = true;
                    last_live_error = Some(e);
                }
            }
        } else {
            // Ultra-lean request planner (keeps typical live searches to 1-3 requests so we stay fast
            // and never trip poe2wiki.net's burst 429 rate-limiter!):
            // - For 2+ word queries or Boss/Quest filters: query `TitleAndSource` FIRST (unrestricted
            //   classes, so normal bases like `Ornate Plate` / `Linen Belt` / `Dualstring Bow` AND
            //   uniques like `Atziri's Disdain` / `The Coming Calamity` hit on request #1!).
            // - For 1-word queries (`spirit`, `ms`, `thorns`, `ignite`, `Candlemaker`): query
            //   `FullTextDiscovery` first so reverse-stat discovery surfaces build-defining gear & gems!
            let title_first =
                tokens.len() >= 2 || matches!(filter, InfoDbFilter::BossOrMob | InfoDbFilter::Quest);
            let primary_tier = if title_first {
                CargoSearchTier::TitleAndSource
            } else {
                CargoSearchTier::FullTextDiscovery
            };
            let w_primary = build_cargo_where_tiered(search_q, filter, primary_tier, true);
            let run_skill_in_burst =
                filter == InfoDbFilter::Gems || (filter == InfoDbFilter::All && !title_first);
            let w_skill = if run_skill_in_burst {
                build_skill_table_where(&tokens, true)
            } else {
                String::new()
            };
            let sk_fields = "_pageName=page,active_skill_name,skill_id,description,stat_text,cast_time,item_class_restriction,max_level,skill_icon";

            let http_ref = &self.http;
            let cargo_blocked_start = self.is_cargo_cooled_down();
            let (res_primary, res_sk) = if cargo_blocked_start {
                (
                    Err(anyhow!(
                        "PoE2 Wiki is busy for a moment — please wait a second and try again."
                    )),
                    Ok(Vec::new()),
                )
            } else {
                std::thread::scope(|s| {
                    let h_primary = s.spawn(|| {
                        cargo_query_with(http_ref, "items", None, fields, &w_primary, 65)
                    });
                    let h_sk = s.spawn(|| {
                        if run_skill_in_burst && !w_skill.is_empty() {
                            cargo_query_with(http_ref, "skill", None, sk_fields, &w_skill, 20)
                        } else {
                            Ok(Vec::new())
                        }
                    });
                    (
                        h_primary
                            .join()
                            .unwrap_or_else(|_| Err(anyhow!("Wiki worker thread panicked"))),
                        h_sk.join()
                            .unwrap_or_else(|_| Err(anyhow!("Wiki skill thread panicked"))),
                    )
                })
            };

            let primary_hit_ceiling = match self.note_cargo_result(res_primary) {
                Ok(rows) => {
                    let ceiling = rows.len() >= 65;
                    all_item_rows.extend(rows);
                    ceiling
                }
                Err(e) => {
                    had_live_error = true;
                    last_live_error = Some(e);
                    false
                }
            };
            match self.note_cargo_result(res_sk) {
                Ok(rows) => skill_rows = rows,
                Err(e) => {
                    if run_skill_in_burst && !w_skill.is_empty() {
                        had_live_error = true;
                        if last_live_error.is_none() {
                            last_live_error = Some(e);
                        }
                    }
                }
            }

            let title_match_q = rare_candidate.as_deref().unwrap_or(search_q);
            let mut has_strong_cargo_hit = has_strong_cargo_title_match(&all_item_rows, search_q)
                || rare_candidate
                    .as_deref()
                    .is_some_and(|cand| has_strong_cargo_title_match(&all_item_rows, cand));

            // Prefixed / legacy base fallback FIRST (e.g. `"Expert Dualstring Bow"` -> `"Dualstring Bow"`)
            // before burning extra broad Cargo queries on the obsolete prefix!
            if !self.is_cargo_cooled_down() {
                if let Some(ref cand) = rare_candidate {
                    if !cand.eq_ignore_ascii_case(search_q) && !has_strong_cargo_hit {
                        let w_base = build_cargo_where_tiered(
                            cand,
                            filter,
                            CargoSearchTier::TitleAndSource,
                            true,
                        );
                        if let Ok(rows) = self.cargo_query("items", None, fields, &w_base, 30) {
                            all_item_rows.extend(rows);
                            has_strong_cargo_hit = has_strong_cargo_title_match(&all_item_rows, cand);
                        }
                    }
                }
            }

            // Secondary Cargo pass ONLY when Cargo isn't rate-limited AND primary pass didn't nail the query:
            let need_secondary = !self.is_cargo_cooled_down()
                && if title_first {
                    !has_strong_cargo_hit
                        && all_item_rows.len() < 6
                        && !matches!(filter, InfoDbFilter::BossOrMob | InfoDbFilter::Quest)
                } else {
                    primary_hit_ceiling || (!has_strong_cargo_hit && all_item_rows.len() < 8)
                };
            if need_secondary {
                let secondary_tier = if title_first {
                    CargoSearchTier::FullTextDiscovery
                } else {
                    CargoSearchTier::TitleAndSource
                };
                let w_sec = build_cargo_where_tiered(search_q, filter, secondary_tier, true);
                match self.cargo_query("items", None, fields, &w_sec, 45) {
                    Ok(rows) => {
                        all_item_rows.extend(rows);
                        has_strong_cargo_hit = has_strong_cargo_title_match(&all_item_rows, search_q)
                            || rare_candidate
                                .as_deref()
                                .is_some_and(|cand| has_strong_cargo_title_match(&all_item_rows, cand));
                    }
                    Err(e) => {
                        had_live_error = true;
                        if last_live_error.is_none() {
                            last_live_error = Some(e);
                        }
                    }
                }
            }

            // Lazy `skill` lookup for 2+ word `All` queries ONLY when Cargo is healthy & no strong item matched
            if !self.is_cargo_cooled_down()
                && filter == InfoDbFilter::All
                && !run_skill_in_burst
                && !has_strong_cargo_hit
                && all_item_rows.len() < 4
            {
                let w_sk_lazy = build_skill_table_where(&tokens, true);
                if !w_sk_lazy.is_empty() {
                    if let Ok(rows) = self.cargo_query("skill", None, sk_fields, &w_sk_lazy, 15) {
                        skill_rows = rows;
                    }
                }
            }

            // Gem tag join (`skill_gems.gem_tags HOLDS LIKE`) ONLY when Cargo is healthy & searching a 1-word tag
            let search_skills = matches!(filter, InfoDbFilter::All | InfoDbFilter::Gems);
            let gem_count = all_item_rows
                .iter()
                .filter(|r| {
                    r.pointer("/title/class")
                        .and_then(|v| v.as_str())
                        .is_some_and(|c| c.contains("Gem"))
                })
                .count();
            if !self.is_cargo_cooled_down()
                && search_skills
                && gem_count < 6
                && (!has_strong_cargo_hit || filter == InfoDbFilter::Gems)
                && tokens.len() == 1
            {
                let w_gem_tags = build_gem_tags_join_where(&tokens, true);
                if !w_gem_tags.is_empty() {
                    let gem_join_fields = "items._pageName=page,items.name=name,items.class=class,items.rarity=rarity,items.base_item=base_item,items.drop_enabled=drop_enabled,items.is_drop_restricted=is_drop_restricted,items.drop_level=drop_level,items.required_level=required_level,items.required_strength=required_strength,items.required_dexterity=required_dexterity,items.required_intelligence=required_intelligence,items.drop_text=drop_text,items.help_text=help_text,items.stat_text=stat_text,items.description=description,items.flavour_text=flavour_text,items.inventory_icon=inventory_icon";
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

            // Inherent skills join ONLY when Cargo is healthy, few hits surfaced & no exact title matched yet
            if !self.is_cargo_cooled_down()
                && matches!(filter, InfoDbFilter::All | InfoDbFilter::Unique)
                && !has_strong_cargo_hit
                && tokens.len() <= 2
                && all_item_rows.len() < 8
            {
                let w_inh = build_inherent_skills_join_where(&tokens, filter);
                if !w_inh.is_empty() {
                    let inh_join_fields = "items._pageName=page,items.name=name,items.class=class,items.rarity=rarity,items.base_item=base_item,items.drop_enabled=drop_enabled,items.is_drop_restricted=is_drop_restricted,items.drop_level=drop_level,items.required_level=required_level,items.required_strength=required_strength,items.required_dexterity=required_dexterity,items.required_intelligence=required_intelligence,items.drop_text=drop_text,items.help_text=help_text,items.stat_text=stat_text,items.description=description,items.flavour_text=flavour_text,items.inventory_icon=inventory_icon";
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

            // Stage 1b: Passive Skills Cargo fallback ONLY when Cargo is healthy & still empty!
            let has_strong_now = has_strong_cargo_hit
                || has_strong_skill_title_match(&skill_rows, title_match_q);
            if !self.is_cargo_cooled_down()
                && filter == InfoDbFilter::All
                && !has_strong_now
                && all_item_rows.len() + skill_rows.len() < 2
            {
                if let Ok(passives) = self.query_passive_skills_cargo(&tokens) {
                    passive_entries = passives;
                }
            }

            // Stage 2: Resilient MediaWiki full-site search (`action=query&list=search`) + Cargo hydration!
            // Uses MediaWiki's independent search endpoint, so it succeeds EVEN when Cargo is 429-throttled!
            let has_strong_after_stage1 = has_strong_now
                || passive_entries
                    .iter()
                    .any(|e| entry_strongly_matches_query(e, title_match_q));
            let need_mediawiki_fallback = !has_strong_after_stage1
                && (all_item_rows.len() + skill_rows.len() + passive_entries.len() < 3
                    || had_live_error
                    || matches!(filter, InfoDbFilter::BossOrMob | InfoDbFilter::Quest));

            if need_mediawiki_fallback && !self.is_wiki_cooled_down() {
                let mw_res = mediawiki_list_search(&self.http, search_q, 6);
                let mut mw_hits = match self.note_wiki_result(mw_res) {
                    Ok(h) => h,
                    Err(e) => {
                        had_live_error = true;
                        if last_live_error.is_none() {
                            last_live_error = Some(e);
                        }
                        Vec::new()
                    }
                };
                if mw_hits.is_empty() && !self.is_wiki_cooled_down() {
                    if let Some(ref cand) = rare_candidate {
                        if !cand.eq_ignore_ascii_case(search_q) {
                            let mw_res2 = mediawiki_list_search(&self.http, cand, 6);
                            if let Ok(h) = self.note_wiki_result(mw_res2) {
                                mw_hits = h;
                            }
                        }
                    }
                }
                if !mw_hits.is_empty() {
                    let candidate_titles: Vec<String> = mw_hits
                        .iter()
                        .take(6)
                        .map(|h| h.title.clone())
                        .collect();
                    for h in &mw_hits {
                        if let Some(ref redir) = h.redirect_title {
                            redirect_notes.insert(
                                h.title.to_ascii_lowercase(),
                                format!("Redirected from {redir}"),
                            );
                        }
                    }
                    let mut hydrated_pages: std::collections::HashSet<String> =
                        std::collections::HashSet::new();
                    // Hydrate item cards from Cargo ONLY when Cargo is not 429-throttled & filter wants items
                    if !self.is_cargo_cooled_down()
                        && !matches!(filter, InfoDbFilter::BossOrMob | InfoDbFilter::Quest)
                    {
                        let in_list = build_cargo_in_list(&candidate_titles);
                        if !in_list.is_empty() {
                            let mut wh = format!("_pageName IN ({in_list})");
                            if filter == InfoDbFilter::Unique {
                                wh.push_str(" AND rarity='Unique'");
                            } else if filter == InfoDbFilter::Gems {
                                wh.push_str(" AND class IN ('Skill Gem','Support Gem','Meta Skill Gem','Uncut Skill Gem','Uncut Spirit Gem','Uncut Support Gem')");
                            }
                            if let Ok(hydrated_rows) =
                                self.cargo_query("items", None, fields, &wh, 12)
                            {
                                for r in &hydrated_rows {
                                    if let Some(p) =
                                        r.pointer("/title/page").and_then(|v| v.as_str())
                                    {
                                        hydrated_pages
                                            .insert(decode_html_entities(p).to_ascii_lowercase());
                                    }
                                }
                                all_item_rows.extend(hydrated_rows);
                            }
                        }
                    }

                    // For non-item pages (or Cargo-throttled pages!), fetch intro extracts in ONE batched call!
                    let non_item_hits: Vec<&MediaWikiSearchHit> = mw_hits
                        .iter()
                        .filter(|h| !hydrated_pages.contains(&h.title.to_ascii_lowercase()))
                        .take(5)
                        .collect();
                    if !non_item_hits.is_empty() {
                        let titles_for_ext: Vec<String> =
                            non_item_hits.iter().map(|h| h.title.clone()).collect();
                        let extracts =
                            mediawiki_batch_intro_extracts(&self.http, &titles_for_ext)
                                .unwrap_or_default();
                        for hit in non_item_hits {
                            let ext = extracts
                                .get(&hit.title.to_ascii_lowercase())
                                .map(String::as_str)
                                .unwrap_or("");
                            if let Some(entry) =
                                build_mediawiki_fallback_entry(hit, ext, filter)
                            {
                                mw_extra_entries.push(entry);
                            }
                        }
                    }
                }
            }

            // Relaxed multi-keyword OR fallback ONLY if Cargo is healthy AND strict AND + MediaWiki returned 0!
            if !self.is_cargo_cooled_down()
                && tokens.len() >= 2
                && all_item_rows.is_empty()
                && skill_rows.is_empty()
                && passive_entries.is_empty()
                && mw_extra_entries.is_empty()
            {
                let w_or = build_cargo_where_tiered(
                    search_q,
                    filter,
                    CargoSearchTier::FullTextDiscovery,
                    false,
                );
                if let Ok(rows) = self.cargo_query("items", None, fields, &w_or, 40) {
                    all_item_rows.extend(rows);
                }
            }
        }

        let mut entries = parse_and_merge_cargo_rows(&all_item_rows);
        if !skill_rows.is_empty() {
            merge_standalone_skill_rows(&mut entries, &skill_rows);
        }
        // Attach redirect annotations (e.g. `"Redirected from Scattershot"` on `"Multishot I"`)
        if !redirect_notes.is_empty() {
            for e in &mut entries {
                if let Some(note) = redirect_notes.get(&e.page_name.to_ascii_lowercase()) {
                    if e.match_reason.is_none() {
                        e.match_reason = Some(note.clone());
                    }
                }
            }
        }
        for pe in passive_entries {
            if !entries.iter().any(|e| e.name.eq_ignore_ascii_case(&pe.name)) {
                entries.push(pe);
            }
        }
        for me in mw_extra_entries {
            if !entries.iter().any(|e| {
                e.page_name.eq_ignore_ascii_case(&me.page_name)
                    || e.name.eq_ignore_ascii_case(&me.name)
            }) {
                entries.push(me);
            }
        }
        // Merge curated first-class offline entries without duplicating names (comparing base title before `(` too!)
        for local in local_hits {
            let local_base = local.name.split('(').next().unwrap_or(&local.name).trim();
            if !entries.iter().any(|e| {
                let eb = e.name.split('(').next().unwrap_or(&e.name).trim();
                (e.name.eq_ignore_ascii_case(&local.name) || eb.eq_ignore_ascii_case(local_base))
                    && e.entry_kind == local.entry_kind
            }) {
                entries.push(local);
            }
        }

        // Stage 3: Official PoE2 Trade2 ItemCatalog fallback when offline+live yielded 0 entries
        // OR live wiki errored/cooled-down without finding a strong match for the player's query!
        let has_strong_entry = entries.iter().any(|e| {
            entry_strongly_matches_query(e, search_q)
                || rare_candidate
                    .as_deref()
                    .is_some_and(|c| entry_strongly_matches_query(e, c))
        });
        let used_catalog_fallback = if (entries.is_empty() || (had_live_error && !has_strong_entry))
            && !q.is_empty()
        {
            let cat_hits = if let Some(cat) = catalog {
                search_trade_item_catalog(cat, search_q, rare_candidate.as_deref(), filter, 20)
            } else if let Some(cat) = self.ensure_disk_item_catalog() {
                search_trade_item_catalog(cat, search_q, rare_candidate.as_deref(), filter, 20)
            } else {
                Vec::new()
            };
            let mut added = false;
            for ch in cat_hits {
                if !entries.iter().any(|e| e.name.eq_ignore_ascii_case(&ch.name)) {
                    entries.push(ch);
                    added = true;
                }
            }
            added
        } else {
            false
        };

        // If every live path errored and we still have 0 entries, surface the error cleanly instead of
        // silently returning `Ok(0 matches)` and poisoning the cache!
        if entries.is_empty() && had_live_error {
            return Err(last_live_error
                .unwrap_or_else(|| anyhow!("Could not reach PoE2 Wiki database — please retry.")));
        }

        let rank_q = rare_candidate
            .as_deref()
            .filter(|cand| entries.iter().any(|e| entry_strongly_matches_query(e, cand)))
            .unwrap_or(q);
        let rank_tokens = if rank_q == q {
            tokens
        } else {
            tokenize_search_query(rank_q)
        };
        rank_and_annotate_entries(&mut entries, rank_q, &rank_tokens);
        // Preserve explicit redirect reasons (e.g. `"Redirected from Scattershot"`) after ranking
        if !redirect_notes.is_empty() {
            for e in &mut entries {
                if let Some(note) = redirect_notes.get(&e.page_name.to_ascii_lowercase()) {
                    if e.match_reason.is_none() {
                        e.match_reason = Some(note.clone());
                    }
                }
            }
        }
        entries.truncate(40);

        // Enrich returned Gems, Equipment & Augments ONLY when Cargo is not 429-throttled!
        if !self.is_cargo_cooled_down() {
            self.enrich_gem_entries(&mut entries);
            self.enrich_equipment_entries(&mut entries);
            self.enrich_augment_entries(&mut entries);
        }

        // Re-annotate any entries that gained granted skills, equipment props, or gem details during enrichment
        if !rank_tokens.is_empty() {
            for e in &mut entries {
                if e.match_reason.is_none() {
                    e.match_reason = build_match_reason_snippet(e, &rank_tokens);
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
        // NEVER cache 0-result, errored, or degraded catalog-only fallback responses!
        if !result.entries.is_empty() && !had_live_error && !used_catalog_fallback {
            if self.search_cache.len() >= 64 {
                self.search_cache.clear();
            }
            let now = Instant::now();
            self.search_cache.insert(cache_key, (now, result.clone()));
            if alt_cache_key.0 != q.to_ascii_lowercase() {
                self.search_cache.insert(alt_cache_key, (now, result.clone()));
            }
        }
        Ok(result)
    }

    fn query_passive_skills_cargo(&mut self, tokens: &[SearchTokenGroup]) -> Result<Vec<WikiDbEntry>> {
        let cols = ["name", "ascendancy_class", "stat_text"];
        let clauses: Vec<String> = tokens
            .iter()
            .filter_map(|g| build_token_predicate(g, &cols))
            .collect();
        if clauses.is_empty() {
            return Ok(Vec::new());
        }
        let where_clause = format!("({})", clauses.join(" AND "));
        let rows = self.cargo_query(
            "passive_skills",
            None,
            "_pageName=page,name,ascendancy_class,is_keystone,is_notable,stat_text,icon",
            &where_clause,
            12,
        )?;
        let mut out = Vec::new();
        for row in rows {
            let Some(t) = row.get("title").and_then(|v| v.as_object()) else {
                continue;
            };
            let name = cargo_str(t, "name");
            if name.is_empty() {
                continue;
            }
            let page_name = {
                let p = cargo_str(t, "page");
                if p.is_empty() { name.clone() } else { p }
            };
            let asc = cargo_str(t, "ascendancy class");
            let is_ks = cargo_str(t, "is keystone") == "1";
            let is_not = cargo_str(t, "is notable") == "1";
            let item_class = if is_ks {
                "Keystone Passive".to_string()
            } else if !asc.is_empty() {
                format!("Ascendancy Passive ({asc})")
            } else if is_not {
                "Passive Notable".to_string()
            } else {
                "Passive Skill".to_string()
            };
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
            let raw_icon = cargo_str(t, "icon");
            let (icon_url, icon_cache_key) =
                icon_url_and_key((!raw_icon.is_empty()).then_some(raw_icon.as_str()));
            let (wiki_url, poe2db_url) = world_entry_wiki_urls(&page_name, &name);
            let source_short = if !asc.is_empty() {
                format!("Ascendancy Tree ({asc})")
            } else if is_ks {
                "Passive Skill Tree Keystone".to_string()
            } else {
                "Passive Skill Tree".to_string()
            };
            if out
                .iter()
                .any(|e: &WikiDbEntry| e.name.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            out.push(WikiDbEntry {
                page_name,
                name,
                item_class,
                rarity: "Normal".to_string(),
                entry_kind: DbEntryKind::Item,
                buyable: false,
                base_item: (!asc.is_empty()).then_some(asc),
                required_level: None,
                drop_level: None,
                source_category: SourceCategory::VendorOrSpecial,
                source_short: source_short.clone(),
                where_to_find: vec![source_short],
                equipment_props: Vec::new(),
                granted_skills: Vec::new(),
                stat_lines,
                help_text: None,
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
        Ok(out)
    }

    fn enrich_augment_entries(&mut self, entries: &mut [WikiDbEntry]) {
        let aug_pages: Vec<String> = entries
            .iter()
            .filter(|e| {
                (e.item_class.eq_ignore_ascii_case("Augment")
                    || e.item_class.eq_ignore_ascii_case("Socketable"))
                    && (e.stat_lines.is_empty()
                        || (e.stat_lines.len() == 1
                            && e.stat_lines[0].eq_ignore_ascii_case("Socket-bound")))
            })
            .take(12)
            .map(|e| e.page_name.clone())
            .collect();
        if aug_pages.is_empty() {
            return;
        }
        let in_list = build_cargo_in_list(&aug_pages);
        if in_list.is_empty() {
            return;
        }
        let where_in = format!("_pageName IN ({in_list})");
        if let Ok(rows) = self.cargo_query(
            "augments",
            None,
            "_pageName=page,stat_text",
            &where_in,
            40,
        ) {
            for row in rows {
                let Some(t) = row.get("title").and_then(|v| v.as_object()) else {
                    continue;
                };
                let page = cargo_str(t, "page");
                let raw_st = t.get("stat text").and_then(|v| v.as_str()).unwrap_or("");
                let lines: Vec<String> = clean_poe2wiki_markup(raw_st)
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                if lines.is_empty() {
                    continue;
                }
                for entry in entries.iter_mut() {
                    if entry.page_name.eq_ignore_ascii_case(&page) {
                        for l in &lines {
                            if !entry.stat_lines.iter().any(|x| x.eq_ignore_ascii_case(l)) {
                                entry.stat_lines.push(l.clone());
                            }
                        }
                    }
                }
            }
        }
    }

    fn enrich_gem_entries(&mut self, entries: &mut [WikiDbEntry]) {
        let gem_pages: Vec<String> = entries
            .iter()
            .filter(|e| {
                e.skill_details.is_none()
                    && matches!(
                        e.item_class.as_str(),
                        "Skill Gem" | "Support Gem" | "Meta Skill Gem"
                    )
            })
            .take(12)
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

        if !missing_pages.is_empty() && !self.is_cargo_cooled_down() {
            let in_list = build_cargo_in_list(&missing_pages);
            if !in_list.is_empty() {
                let where_in = format!("_pageName IN ({in_list})");
                let where_lv0 = format!("{where_in} AND level=0");
                let http_ref = &self.http;

                let (res_gem, res_sk, res_lv0) = std::thread::scope(|s| {
                    let h_gem = s.spawn(|| {
                        cargo_query_with(
                            http_ref,
                            "skill_gems",
                            None,
                            "_pageName=page,gem_tier,gem_tags,primary_attribute,gem_description",
                            &where_in,
                            40,
                        )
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
                    });
                    (
                        h_gem
                            .join()
                            .unwrap_or_else(|_| Err(anyhow!("gem enrich thread panicked"))),
                        h_sk.join()
                            .unwrap_or_else(|_| Err(anyhow!("skill enrich thread panicked"))),
                        h_lv0
                            .join()
                            .unwrap_or_else(|_| Err(anyhow!("skill_levels enrich thread panicked"))),
                    )
                });

                let res_gem = self.note_cargo_result(res_gem);
                let res_sk = self.note_cargo_result(res_sk);
                let res_lv0 = self.note_cargo_result(res_lv0);
                let all_ok = res_gem.is_ok() && res_sk.is_ok() && res_lv0.is_ok();
                let f_gem = res_gem.unwrap_or_default();
                let f_sk = res_sk.unwrap_or_default();
                let f_lv0 = res_lv0.unwrap_or_default();

                // Only cache gem enrichment when ALL 3 Cargo queries succeeded (never cache
                // `(None, None, None)` after a transient 429/Cloudflare/network error!).
                if all_ok {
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
            .filter(|e| {
                !e.is_gem_or_skill()
                    && !e.is_local_world_entry()
                    && e.granted_skills.is_empty()
                    && is_equipment_item_class(&e.item_class)
            })
            .take(8)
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
        let mut any_query_ok = false;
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
                any_query_ok = true;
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
                any_query_ok = true;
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
                any_query_ok = true;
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
        if any_query_ok || !sources.is_empty() {
            if self.skill_source_cache.len() >= 64 {
                self.skill_source_cache.clear();
            }
            self.skill_source_cache
                .insert(key, (Instant::now(), sources.clone()));
        }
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

        if self.is_wiki_cooled_down() {
            return None;
        }
        let url = format!(
            "https://www.poe2wiki.net/w/api.php?action=query&titles={}&prop=extracts&explaintext=1&exsectionformat=plain&exchars=900&format=json",
            url_encode(&key),
        );
        let val = self
            .note_wiki_result(http_get_json_with_retry(&self.http, &url))
            .ok()?;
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

fn is_cloudflare_challenge_error(err: &anyhow::Error) -> bool {
    let msg = err.to_string().to_ascii_lowercase();
    msg.contains("cloudflare") || msg.contains("cf-mitigated")
}

fn is_rate_limit_error(err: &anyhow::Error) -> bool {
    let msg = err.to_string().to_ascii_lowercase();
    msg.contains("429")
        || msg.contains("busy for a moment")
        || msg.contains("rate limit")
        || msg.contains("rate-limiting")
}

fn http_get_bytes_with_retry(http: &ureq::Agent, url: &str) -> Result<Vec<u8>> {
    let mut attempt = 0u8;
    let resp = loop {
        match http.get(url).call() {
            Ok(r) => break r,
            // Never retry Cloudflare challenge responses — back off respectfully immediately!
            Err(ureq::Error::Status(403 | 429 | 503, r)) if r.header("cf-mitigated").is_some() => {
                return Err(anyhow!(
                    "PoE2 Wiki is temporarily rate-limiting requests (Cloudflare) — please try again in a minute."
                ));
            }
            Err(ureq::Error::Status(code @ (429 | 502 | 503 | 504), r)) if attempt < 1 => {
                let retry_after_ms = r
                    .header("retry-after")
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .map(|secs| secs.saturating_mul(1000).clamp(600, 2200));
                let default_ms = if code == 429 { 900 } else { 450 };
                std::thread::sleep(Duration::from_millis(retry_after_ms.unwrap_or(default_ms)));
                attempt += 1;
            }
            Err(ureq::Error::Status(429, _)) => {
                return Err(anyhow!(
                    "PoE2 Wiki is busy for a moment — please wait a second and try again."
                ));
            }
            Err(e) => return Err(anyhow!("Could not reach PoE2 Wiki database: {e}")),
        }
    };
    let mut raw_body = Vec::with_capacity(32 * 1024);
    resp.into_reader()
        .take(2 * 1024 * 1024)
        .read_to_end(&mut raw_body)
        .map_err(|e| anyhow!("Failed reading PoE2 Wiki response: {e}"))?;
    Ok(raw_body)
}

fn parse_mediawiki_json_checked(raw_body: &[u8]) -> Result<Value> {
    let val: Value = serde_json::from_slice(raw_body)
        .map_err(|e| anyhow!("Invalid PoE2 Wiki JSON response: {e}"))?;
    if let Some(err_obj) = val.get("error") {
        let code = err_obj
            .get("code")
            .and_then(|v| v.as_str())
            .unwrap_or("api_error");
        let info = err_obj
            .get("info")
            .and_then(|v| v.as_str())
            .unwrap_or("PoE2 Wiki query failed");
        return Err(anyhow!("PoE2 Wiki API error ({code}): {info}"));
    }
    Ok(val)
}

fn http_get_json_with_retry(http: &ureq::Agent, url: &str) -> Result<Value> {
    let raw_body = http_get_bytes_with_retry(http, url)?;
    parse_mediawiki_json_checked(&raw_body)
}

fn parse_cargo_response_json(raw_body: &[u8]) -> Result<Vec<Value>> {
    let val = parse_mediawiki_json_checked(raw_body)?;
    Ok(val
        .get("cargoquery")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default())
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
    let raw_body = http_get_bytes_with_retry(http, &url)?;
    parse_cargo_response_json(&raw_body)
}

#[derive(Debug, Clone)]
struct MediaWikiSearchHit {
    title: String,
    snippet: String,
    redirect_title: Option<String>,
}

fn is_noisy_wiki_meta_page(title: &str) -> bool {
    let t = title.trim();
    t.starts_with("Version ")
        || t.starts_with("Patch ")
        || t.starts_with("List of ")
        || t.starts_with("Timeline of ")
        || t.starts_with("Category:")
        || t.starts_with("Template:")
        || t.starts_with("File:")
        || t.starts_with("User:")
        || t.starts_with("Help:")
        || t.starts_with("PoE2Wiki:")
        || t.starts_with("Module:")
}

fn parse_mediawiki_search_json(val: &Value) -> Vec<MediaWikiSearchHit> {
    let Some(arr) = val.pointer("/query/search").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let all: Vec<MediaWikiSearchHit> = arr
        .iter()
        .filter_map(|item| {
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .map(decode_html_entities)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())?;
            let snippet = item
                .get("snippet")
                .and_then(|v| v.as_str())
                .map(clean_poe2wiki_markup)
                .unwrap_or_default();
            let redirect_title = item
                .get("redirecttitle")
                .and_then(|v| v.as_str())
                .map(decode_html_entities)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            Some(MediaWikiSearchHit {
                title,
                snippet,
                redirect_title,
            })
        })
        .collect();
    let content_only: Vec<MediaWikiSearchHit> = all
        .iter()
        .filter(|h| !is_noisy_wiki_meta_page(&h.title))
        .cloned()
        .collect();
    if content_only.is_empty() {
        all
    } else {
        content_only
    }
}

fn mediawiki_list_search(
    http: &ureq::Agent,
    query: &str,
    limit: usize,
) -> Result<Vec<MediaWikiSearchHit>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "https://www.poe2wiki.net/w/api.php?action=query&list=search&srsearch={}&srlimit={}&srprop=snippet|redirecttitle&format=json",
        url_encode(q),
        limit.clamp(1, 12),
    );
    let val = http_get_json_with_retry(http, &url)?;
    Ok(parse_mediawiki_search_json(&val))
}

fn mediawiki_batch_intro_extracts(
    http: &ureq::Agent,
    titles: &[String],
) -> Result<HashMap<String, String>> {
    if titles.is_empty() {
        return Ok(HashMap::new());
    }
    let joined = titles.join("|");
    let url = format!(
        "https://www.poe2wiki.net/w/api.php?action=query&titles={}&prop=extracts&exintro=1&explaintext=1&exchars=520&redirects=1&format=json",
        url_encode(&joined),
    );
    let val = http_get_json_with_retry(http, &url)?;
    let mut out = HashMap::new();
    if let Some(pages) = val.pointer("/query/pages").and_then(|v| v.as_object()) {
        for page in pages.values() {
            let Some(title) = page.get("title").and_then(|v| v.as_str()) else {
                continue;
            };
            let ext = page
                .get("extract")
                .and_then(|v| v.as_str())
                .map(extract_concise_wiki_notes)
                .unwrap_or_default();
            if !ext.is_empty() {
                out.insert(title.to_ascii_lowercase(), ext);
            }
        }
    }
    Ok(out)
}

fn build_mediawiki_fallback_entry(
    hit: &MediaWikiSearchHit,
    extract: &str,
    filter: InfoDbFilter,
) -> Option<WikiDbEntry> {
    let title = hit.title.trim();
    if title.is_empty() {
        return None;
    }
    let ext_clean = extract.trim();
    let combined_low = format!("{} {} {}", title, ext_clean, hit.snippet).to_ascii_lowercase();

    let is_boss = combined_low.contains("unique boss")
        || combined_low.contains("act boss")
        || combined_low.contains("pinnacle boss")
        || combined_low.contains("is a boss")
        || combined_low.contains("is a unique monster")
        || combined_low.contains("map boss")
        || combined_low.contains("optional boss")
        || combined_low.contains("arena boss")
        || combined_low.contains("final boss");
    let is_quest = combined_low.contains("is a quest")
        || combined_low.contains("optional quest")
        || combined_low.contains("campaign quest")
        || combined_low.contains("quest in act");
    let is_gem = combined_low.contains("skill gem")
        || combined_low.contains("support gem")
        || combined_low.contains("meta gem")
        || combined_low.contains("spirit gem")
        || combined_low.contains("is an active skill");
    let is_unique = combined_low.contains("is a unique ");
    let is_keystone = combined_low.contains("is a keystone");
    let is_ascendancy = combined_low.contains("ascendancy class")
        || combined_low.contains("ascendancy passive");
    let is_notable = combined_low.contains("notable passive");
    let is_zone = combined_low.contains("is an area")
        || combined_low.contains("is a zone")
        || combined_low.contains("town in act");

    match filter {
        InfoDbFilter::Unique if !is_unique => return None,
        InfoDbFilter::Gems if !is_gem && !combined_low.contains("skill") => return None,
        InfoDbFilter::BossOrMob
            if !is_boss
                && !combined_low.contains("boss")
                && !combined_low.contains("monster")
                && !combined_low.contains("enemy") =>
        {
            return None;
        }
        InfoDbFilter::Quest
            if !is_quest
                && !combined_low.contains("quest")
                && !combined_low.contains("reward")
                && !combined_low.contains("act ") =>
        {
            return None;
        }
        InfoDbFilter::Reward => return None,
        _ => {}
    }

    let (entry_kind, item_class, rarity, source_category, buyable) = if is_boss
        || filter == InfoDbFilter::BossOrMob
    {
        (
            DbEntryKind::Boss,
            "PoE2 Boss / Monster".to_string(),
            "Boss".to_string(),
            SourceCategory::MobOrBoss,
            false,
        )
    } else if is_quest || filter == InfoDbFilter::Quest {
        (
            DbEntryKind::Quest,
            "PoE2 Quest".to_string(),
            "Quest".to_string(),
            SourceCategory::Quest,
            false,
        )
    } else if is_gem || filter == InfoDbFilter::Gems {
        (
            DbEntryKind::Gem,
            "Skill / Support Gem".to_string(),
            "Gem".to_string(),
            SourceCategory::Gemcutting,
            true,
        )
    } else if is_unique || filter == InfoDbFilter::Unique {
        (
            DbEntryKind::Unique,
            "Unique Item".to_string(),
            "Unique".to_string(),
            SourceCategory::GlobalDrop,
            true,
        )
    } else if is_keystone {
        (
            DbEntryKind::Item,
            "Keystone Passive".to_string(),
            "Normal".to_string(),
            SourceCategory::VendorOrSpecial,
            false,
        )
    } else if is_ascendancy {
        (
            DbEntryKind::Item,
            "Ascendancy".to_string(),
            "Normal".to_string(),
            SourceCategory::VendorOrSpecial,
            false,
        )
    } else if is_notable {
        (
            DbEntryKind::Item,
            "Passive Notable".to_string(),
            "Normal".to_string(),
            SourceCategory::VendorOrSpecial,
            false,
        )
    } else if is_zone {
        (
            DbEntryKind::Item,
            "PoE2 Zone / Area".to_string(),
            "Normal".to_string(),
            SourceCategory::Mechanic,
            false,
        )
    } else {
        (
            DbEntryKind::Item,
            "PoE2 Wiki Page".to_string(),
            "Normal".to_string(),
            SourceCategory::Mechanic,
            false,
        )
    };

    let summary_text = if !ext_clean.is_empty() {
        ext_clean.to_string()
    } else if !hit.snippet.trim().is_empty() {
        hit.snippet.trim().to_string()
    } else {
        format!("Live PoE2 Wiki page for {title}.")
    };
    let stat_lines: Vec<String> = summary_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(4)
        .map(str::to_string)
        .collect();
    let source_short = truncate_snippet(
        stat_lines.first().map(String::as_str).unwrap_or("PoE2 Wiki"),
        54,
    );
    let mut where_to_find = vec![format!("Live PoE2 Wiki article: {title}")];
    if let Some(ref redir) = hit.redirect_title {
        where_to_find.insert(0, format!("Redirected from: {redir}"));
    }
    let (wiki_url, poe2db_url) = world_entry_wiki_urls(title, title);
    let match_reason = hit
        .redirect_title
        .as_ref()
        .map(|r| format!("Redirected from {r}"))
        .or_else(|| {
            (!hit.snippet.trim().is_empty()).then(|| truncate_snippet(&hit.snippet, 56))
        });

    Some(WikiDbEntry {
        page_name: title.to_string(),
        name: title.to_string(),
        item_class,
        rarity,
        entry_kind,
        buyable,
        base_item: None,
        required_level: None,
        drop_level: None,
        source_category,
        source_short,
        where_to_find,
        equipment_props: Vec::new(),
        granted_skills: Vec::new(),
        stat_lines,
        help_text: None,
        icon_url: None,
        icon_cache_key: None,
        wiki_url,
        poe2db_url,
        extra_notes: (!ext_clean.is_empty()).then(|| ext_clean.to_string()),
        skill_details: None,
        quest_details: None,
        boss_details: None,
        match_reason,
    })
}

/// Extract a clean PoE2 base-type / item lookup candidate from pasted rare/magic item titles
/// (`"Woe Wrap — Ornate Plate"` -> `"Ornate Plate"`, `"Expert Dualstring Bow"` -> `"Dualstring Bow"`,
/// `"Rare Ornate Plate"` -> `"Ornate Plate"`).
pub fn extract_rare_item_base_candidate(raw_query: &str) -> Option<String> {
    let trimmed = raw_query.trim();
    if trimmed.is_empty() {
        return None;
    }
    // 1) Explicit clipboard/display separator (`"Woe Wrap — Ornate Plate"`, `"Woe Wrap - Ornate Plate"`, multiline)
    for sep in [" — ", " – ", " - ", "—", "–", "\n", "|"] {
        if let Some((_, rhs)) = trimmed.split_once(sep) {
            let cand = rhs
                .trim()
                .trim_end_matches("(Rare)")
                .trim_end_matches("(Magic)")
                .trim_end_matches("(Normal)")
                .trim_end_matches("(Unique)")
                .trim();
            if cand.len() >= 3 && !cand.eq_ignore_ascii_case(trimmed) {
                return Some(cand.to_string());
            }
        }
    }
    // 2) Leading rarity / legacy PoE2 tier prefixes (`"Rare Ornate Plate"`, `"Expert Dualstring Bow"`, `"Advanced Silk Robe"`)
    let low = trimmed.to_ascii_lowercase();
    for prefix in [
        "rare ",
        "magic ",
        "normal ",
        "corrupted ",
        "mirrored ",
        "superior ",
        "synthesised ",
        "fractured ",
        "expert ",
        "advanced ",
    ] {
        if low.starts_with(prefix) {
            let rest = trimmed[prefix.len()..].trim();
            if rest.len() >= 3 {
                return Some(rest.to_string());
            }
        }
    }
    // 3) Trailing rarity parenthetical (`"Ornate Plate (Rare)"`)
    for suffix in ["(rare)", "(magic)", "(normal)", "(unique)"] {
        if low.ends_with(suffix) {
            let rest = trimmed[..trimmed.len() - suffix.len()].trim();
            if rest.len() >= 3 {
                return Some(rest.to_string());
            }
        }
    }
    None
}

/// Choose the cleanest canonical Database search query for a PoE2 item so Rare/Magic items like
/// `"Woe Wrap — Ornate Plate"` look up their real base type (`"Ornate Plate"`) or item class
/// instead of a randomly generated rare name!
#[allow(dead_code)]
pub fn canonical_lookup_query_for_item(
    name: &str,
    base_type: Option<&str>,
    rarity: Option<&str>,
    item_class: Option<&str>,
) -> String {
    let rar_low = rarity.unwrap_or("").trim().to_ascii_lowercase();
    let is_rare_or_magic = rar_low == "rare" || rar_low == "magic";
    let base_clean = base_type
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let class_clean = item_class
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let name_clean = name.trim();

    if is_rare_or_magic {
        if let Some(bt) = base_clean {
            return extract_rare_item_base_candidate(bt).unwrap_or_else(|| bt.to_string());
        }
        if let Some(cand) = extract_rare_item_base_candidate(name_clean) {
            return cand;
        }
        if let Some(cls) = class_clean {
            return cls.to_string();
        }
    }

    if !name_clean.is_empty() {
        if rar_low == "unique" {
            // For `"Ingenuity — Utility Belt"`, prefer the Unique name `"Ingenuity"`.
            for sep in [" — ", " – ", " - "] {
                if let Some((lhs, _)) = name_clean.split_once(sep) {
                    let l = lhs.trim();
                    if !l.is_empty() {
                        return l.to_string();
                    }
                }
            }
        }
        return name_clean.to_string();
    }
    base_clean
        .or(class_clean)
        .unwrap_or("")
        .to_string()
}

/// Convenience wrapper for [`canonical_lookup_query_for_item`] on a [`crate::parser::ParsedPoe2Item`]
/// (powers `Ctrl+W` / Inspect `"Where to Find"` lookups for Rare/Magic/Unique/Gem/Waystone items!).
#[allow(dead_code)]
pub fn lookup_query_for_parsed_item(item: &crate::parser::ParsedPoe2Item) -> String {
    canonical_lookup_query_for_item(
        &item.name,
        item.base_type.as_deref(),
        Some(item.rarity.as_str()),
        item.item_class.as_deref(),
    )
}

fn normalize_title_cmp(s: &str) -> String {
    s.trim()
        .replace(['’', '‘'], "'")
        .to_ascii_lowercase()
        .replace('\'', "")
}

fn entry_strongly_matches_query(e: &WikiDbEntry, query: &str) -> bool {
    let qn = normalize_title_cmp(query);
    if qn.len() < 2 {
        return false;
    }
    let name_n = normalize_title_cmp(&e.name);
    let base_n = normalize_title_cmp(e.name.split('(').next().unwrap_or(&e.name));
    name_n == qn
        || base_n == qn
        || name_n.starts_with(&qn)
        || base_n.starts_with(&qn)
        || (qn.len() >= 4 && contains_whole_word(&name_n, &qn))
}

fn has_strong_cargo_title_match(rows: &[Value], query: &str) -> bool {
    let qn = normalize_title_cmp(query);
    if qn.len() < 2 {
        return false;
    }
    rows.iter().any(|r| {
        let Some(t) = r.get("title").and_then(|v| v.as_object()) else {
            return false;
        };
        let nm = normalize_title_cmp(&cargo_str(t, "name"));
        let pg = normalize_title_cmp(&cargo_str(t, "page"));
        nm == qn
            || pg == qn
            || nm.starts_with(&qn)
            || (qn.len() >= 4 && contains_whole_word(&nm, &qn))
    })
}

fn has_strong_skill_title_match(rows: &[Value], query: &str) -> bool {
    let qn = normalize_title_cmp(query);
    if qn.len() < 2 {
        return false;
    }
    rows.iter().any(|r| {
        let Some(t) = r.get("title").and_then(|v| v.as_object()) else {
            return false;
        };
        let nm = normalize_title_cmp(&cargo_str(t, "active skill name"));
        let pg = normalize_title_cmp(&cargo_str(t, "page"));
        nm == qn || pg == qn || nm.starts_with(&qn)
    })
}

/// Offline resilience fallback against the official PoE2 Trade2 `ItemCatalog` (`trade2/data/items`),
/// ensuring every canonical PoE2 Unique, Base Item, Gem, Currency, Waystone, Rune, Soul Core, and
/// Omen is STILL searchable even if `poe2wiki.net` is temporarily unreachable or rate-limiting!
pub fn search_trade_item_catalog(
    catalog: &crate::trade::ItemCatalog,
    raw_query: &str,
    rare_candidate: Option<&str>,
    filter: InfoDbFilter,
    limit: usize,
) -> Vec<WikiDbEntry> {
    if matches!(
        filter,
        InfoDbFilter::Quest | InfoDbFilter::BossOrMob | InfoDbFilter::Reward
    ) {
        return Vec::new();
    }
    let eff_q = rare_candidate.unwrap_or(raw_query).trim();
    if eff_q.is_empty() {
        return Vec::new();
    }
    let q_norm = normalize_title_cmp(eff_q);
    let toks: Vec<String> = tokenize_search_query(eff_q)
        .into_iter()
        .map(|g| normalize_title_cmp(&g.raw))
        .filter(|s| !s.is_empty())
        .collect();
    if q_norm.is_empty() && toks.is_empty() {
        return Vec::new();
    }

    let score_name = |canon: &str, is_unique: bool| -> Option<i32> {
        let cn = normalize_title_cmp(canon);
        let mut sc = 0i32;
        if cn == q_norm {
            sc += 1200;
        } else if cn.starts_with(&q_norm) {
            sc += 820;
        } else if contains_whole_word(&cn, &q_norm) {
            sc += 620;
        } else if cn.contains(&q_norm) {
            sc += 420;
        } else if !toks.is_empty() && toks.iter().all(|t| cn.contains(t.as_str())) {
            sc += 340;
        } else {
            return None;
        }
        if is_unique {
            sc += 55;
        }
        Some(sc)
    };

    let mut scored: Vec<(i32, String, bool)> = Vec::new();
    if matches!(filter, InfoDbFilter::All | InfoDbFilter::Unique) {
        for canon in catalog.uniques_lower.values() {
            if let Some(sc) = score_name(canon, true) {
                scored.push((sc, canon.clone(), true));
            }
        }
    }
    if matches!(filter, InfoDbFilter::All | InfoDbFilter::Gems) {
        for canon in catalog.bases_lower.values() {
            if filter == InfoDbFilter::Gems {
                let low = canon.to_ascii_lowercase();
                if !low.contains("gem") && !low.contains("support") && !low.contains("skill") {
                    continue;
                }
            }
            if let Some(sc) = score_name(canon, false) {
                scored.push((sc, canon.clone(), false));
            }
        }
    }

    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.len().cmp(&b.1.len()))
            .then_with(|| a.1.cmp(&b.1))
    });

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (_, canon, is_unique) in scored {
        if out.len() >= limit.max(1) {
            break;
        }
        if !seen.insert(canon.to_ascii_lowercase()) {
            continue;
        }
        let low = canon.to_ascii_lowercase();
        let (entry_kind, item_class, rarity, source_cat) = if is_unique {
            (
                DbEntryKind::Unique,
                "Unique Item".to_string(),
                "Unique".to_string(),
                SourceCategory::GlobalDrop,
            )
        } else if low.contains("gem") {
            (
                DbEntryKind::Gem,
                "Skill / Support Gem".to_string(),
                "Gem".to_string(),
                SourceCategory::Gemcutting,
            )
        } else if low.contains("rune") || low.contains("soul core") || low.contains("talisman") {
            (
                DbEntryKind::Item,
                "Augment".to_string(),
                "Currency".to_string(),
                SourceCategory::GlobalDrop,
            )
        } else if low.contains("orb")
            || low.contains("omen")
            || low.contains("essence")
            || low.contains("catalyst")
            || low.contains("distilled")
            || low.contains("waystone")
            || low.contains("tablet")
        {
            (
                DbEntryKind::Item,
                "Currency Item".to_string(),
                "Currency".to_string(),
                SourceCategory::GlobalDrop,
            )
        } else {
            (
                DbEntryKind::Item,
                "Item Base".to_string(),
                "Normal".to_string(),
                SourceCategory::GlobalDrop,
            )
        };
        let (icon_url, icon_cache_key) =
            icon_url_and_key(Some(&format!("{canon} inventory icon.png")));
        let (wiki_url, poe2db_url) = world_entry_wiki_urls(&canon, &canon);
        out.push(WikiDbEntry {
            page_name: canon.clone(),
            name: canon,
            item_class,
            rarity,
            entry_kind,
            buyable: true,
            base_item: None,
            required_level: None,
            drop_level: None,
            source_category: source_cat,
            source_short: "Official PoE2 Catalog (Trade2)".to_string(),
            where_to_find: vec![
                "Verified official Path of Exile 2 Trade2 catalog entry (open PoE2 Wiki or Market for full mods & listings).".to_string(),
            ],
            equipment_props: Vec::new(),
            granted_skills: Vec::new(),
            stat_lines: Vec::new(),
            help_text: Some(
                "Returned from the local PoE2 Trade2 item catalog while live wiki details are unavailable.".to_string(),
            ),
            icon_url,
            icon_cache_key,
            wiki_url,
            poe2db_url,
            extra_notes: None,
            skill_details: None,
            quest_details: None,
            boss_details: None,
            match_reason: Some("Official PoE2 Item Catalog".to_string()),
        });
    }
    out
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
        "ar" => &["armour"],
        "ev" => &["evasion"],
        "chest" => &["body armour"],
        "ms" => &["movement speed"],
        "es" => &["energy shield"],
        "hp" => &["life"],
        "ehp" => &["energy shield", "maximum life", "honour"],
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
        "hoa" => &["herald of ash", "hoa"],
        "hoi" => &["herald of ice", "hoi"],
        "hot" => &["herald of thunder", "hot"],
        "hob" => &["herald of blood", "hob"],
        "hop" => &["herald of plague", "hop"],
        "srs" => &["raging spirits", "srs"],
        "hotg" => &["hammer of the gods", "hotg"],
        "ci" => &["chaos inoculation", "ci"],
        "mom" => &["mind over matter", "mom"],
        "eb" => &["eldritch battery", "eb"],
        "gb" => &["giant's blood", "giants blood", "glancing blows", "gb"],
        "pa" => &["pain attunement", "pa"],
        "ir" => &["iron reflexes", "ir"],
        "aof" => &["avatar of fire", "aof"],
        "zo" => &["zealot's oath", "zealots oath", "zo"],
        "bm" => &["blood magic", "bm"],
        "vp" => &["vaal pact", "vp"],
        "rt" => &["resolute technique", "rt"],
        "wod" => &["whispers of doom", "wod"],
        "hpt" => &["hollow palm technique", "hpt"],
        "ey" => &["eternal youth", "ey"],
        "us" => &["unwavering stance", "us"],
        "pb" => &["point blank", "pb"],
        "ab" => &["ancestral bond", "ab"],
        "ee" => &["elemental equilibrium", "ee"],
        "howa" => &["hand of wisdom and action", "howa"],
        "coea" => &["cast on elemental ailment", "coea"],
        "cos" => &["cast on elemental ailment", "cast on shock", "cos"],
        "cof" => &["cast on elemental ailment", "cast on freeze", "cof"],
        "coi" => &["cast on elemental ailment", "cast on ignite", "coi"],
        "coc" => &["cast on critical", "coc"],
        "hh" => &["headhunter", "hh"],
        "gcp" => &["gemcutter's prism", "gemcutters prism", "gcp"],
        "cull" | "culling" => &["culling strike", "culling"],
        "anoint" | "anoints" | "instill" => &["anoint", "instill", "distilled", "liquid"],
        "sekhema" | "sekhemas" | "sanctum" => &["sekhemas", "honour"],
        "ultimatum" => &["trial of chaos", "ultimatum"],
        "cores" => &["soul core"],
        "catalysts" | "catalyst" => &["catalyst"],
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
/// plural normalization, hyphen/dash splitting, apostrophe normalization, stopword trimming,
/// and common PoE2 abbreviations like `ms`, `es`, `crit`).
pub fn tokenize_search_query(query: &str) -> Vec<SearchTokenGroup> {
    const STOPWORDS: &[&str] = &[
        "for", "with", "the", "of", "in", "from", "on", "a", "an", "to", "by", "and",
    ];
    let normalized = query.trim().replace(['’', '‘'], "'");
    let mut raw_tokens: Vec<String> = Vec::new();
    let mut chars = normalized.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() || matches!(ch, '—' | '–' | '/' | '·' | '|' | ',' | ';' | ':') {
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
                if c.is_whitespace()
                    || c == '"'
                    || matches!(c, '—' | '–' | '/' | '·' | '|' | ',' | ';' | ':')
                {
                    break;
                }
                word.push(c);
                chars.next();
            }
            // Split hyphenated terms like `"heavy-stun"`, `"soul-core"`, `"two-hand"` cleanly!
            for sub in word.split('-') {
                let cleaned = sub
                    .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '+')
                    .to_string();
                if !cleaned.is_empty() {
                    raw_tokens.push(cleaned);
                }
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
            if groups.len() >= 5 {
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
            '\'' | '’' | '‘' => out.push_str("\\'"),
            '"' | '\\' | '%' | '_' | ';' => {}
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
        "class != 'Hideout Decoration'".to_string(),
    ];

    match filter {
        InfoDbFilter::All => {
            if tier == CargoSearchTier::FullTextDiscovery {
                // Prioritize Uniques, Gems, Currency, Jewels, Runes/Soul Cores, Omens, Waystones,
                // Tablets, Trial Coins, Pinnacle Keys, Charms, Relics, Talismans, and Quest items
                // while TitleAndSource queries ALL classes (including Normal armour/weapon bases!).
                parts.push(
                    "(rarity='Unique' OR class IN ('Skill Gem','Support Gem','Meta Skill Gem','Uncut Skill Gem','Uncut Spirit Gem','Uncut Support Gem','Currency Item','Augment','Omen','Socketable','Quest Item','Jewel','Waystone','Tablet','Trial Coin','Pinnacle Key','Breachstone','Map Fragment','Expedition Logbook','Inscribed Ultimatum','Relic','Charm','Talisman','Vault Key'))"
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
                "description",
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

        let mut stat_lines: Vec<String> = t
            .get("stat text")
            .and_then(|v| v.as_str())
            .map(clean_poe2wiki_markup)
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .take(12)
            .collect();
        // Currencies, Catalysts, Essences, Omens & Liquid Emotions store their crafting text in
        // `items.description` while leaving `items.stat_text` empty on poe2wiki.net!
        if let Some(desc_clean) = t
            .get("description")
            .and_then(|v| v.as_str())
            .map(clean_poe2wiki_markup)
            .filter(|s| !s.is_empty())
        {
            for dl in desc_clean.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if stat_lines.len() >= 12 {
                    break;
                }
                if !stat_lines.iter().any(|x| x.eq_ignore_ascii_case(dl)) {
                    stat_lines.push(dl.to_string());
                }
            }
        }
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
    if trimmed.len() <= max_chars {
        return trimmed.to_string();
    }
    if let Some((byte_idx, _)) = trimmed.char_indices().nth(max_chars.saturating_sub(1)) {
        if trimmed[byte_idx..].chars().count() > 1 {
            return format!("{}…", &trimmed[..byte_idx]);
        }
    }
    trimmed.to_string()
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
    if e.match_reason
        .as_deref()
        .is_some_and(|r| r.starts_with("Redirected from "))
    {
        score += 750;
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
            pinnacle_card: None,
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
        // ── FIRST-CLASS CAMPAIGN ACT BOSSES (PINNACLES LOADED UNIFORMLY FROM `.RODATA`) ──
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

    // ── ALL 7 CORE ENDGAME & PINNACLE BOSS CHEAT CARDS FROM `.RODATA` `STATIC_WIKI_ENTRIES` ──
    for st in crate::wiki_data::static_wiki_entries() {
        if st.boss_meta.is_some_and(|bm| bm.pinnacle_card.is_some()) {
            out.push(static_entry_to_wiki_db_entry(st));
        }
    }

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

/// Instant `<0.5ms` offline search across the entire built-in Path of Exile 2 Database
/// (Uniques, Gems & Skills, Mechanics & Glossary, Runes & Soul Cores, Crafting/Omens/Anoints,
/// Keystones, Ascendancies, Quests, Bosses & Trials, Campaign Rewards, and Item Bases).
pub fn search_local_catalog(raw_query: &str, filter: InfoDbFilter) -> Vec<WikiDbEntry> {
    let limit = if raw_query.trim().is_empty() { 120 } else { 60 };
    let opts = WikiSearchOptions {
        category: None,
        legacy_filter: filter,
        tradeable_only: false,
        sort: WikiSortMode::Relevance,
        limit,
    };
    search_wiki_instant(raw_query, &opts).entries
}

// ═══════════════════════════════════════════════════════════════════════════════
// SUB-MILLISECOND (`<0.5ms`) OFFLINE SEARCH, ACRONYM, FUZZY & REVERSE-STAT ENGINE
// ═══════════════════════════════════════════════════════════════════════════════

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WikiSortMode {
    #[default]
    Relevance,
    LevelAsc,
    LevelDesc,
    TierDesc,
    NameAsc,
}

#[allow(dead_code)]
impl WikiSortMode {
    pub const ALL: &'static [WikiSortMode] = &[
        WikiSortMode::Relevance,
        WikiSortMode::LevelAsc,
        WikiSortMode::LevelDesc,
        WikiSortMode::TierDesc,
        WikiSortMode::NameAsc,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            WikiSortMode::Relevance => "Relevance",
            WikiSortMode::LevelAsc => "Level ↑",
            WikiSortMode::LevelDesc => "Level ↓",
            WikiSortMode::TierDesc => "Tier ↓",
            WikiSortMode::NameAsc => "Name A–Z",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WikiSearchOptions {
    pub category: Option<WikiCategory>,
    pub legacy_filter: InfoDbFilter,
    pub tradeable_only: bool,
    pub sort: WikiSortMode,
    pub limit: usize,
}

impl Default for WikiSearchOptions {
    fn default() -> Self {
        Self {
            category: None,
            legacy_filter: InfoDbFilter::All,
            tradeable_only: false,
            sort: WikiSortMode::Relevance,
            limit: 50,
        }
    }
}

#[allow(dead_code)]
impl WikiSearchOptions {
    pub fn for_category(category: Option<WikiCategory>) -> Self {
        Self {
            category,
            ..Self::default()
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WikiInstantSearchResult {
    pub query: String,
    pub entries: Vec<WikiDbEntry>,
    pub total_matches: usize,
    pub elapsed_us: u64,
    pub category_counts: Vec<(WikiCategory, usize)>,
}

struct IndexedWikiDoc {
    id_low: String,
    name_low: String,
    base_name_low: String,
    name_folded: String,
    base_name_folded: String,
    name_words: Vec<String>,
    acronym: String,
    aliases_low: Vec<String>,
    subtitle_low: String,
    tags_low: Vec<String>,
    reason_lines_orig: Vec<String>,
    reason_lines_low: Vec<String>,
    full_blob_low: String,
    category: WikiCategory,
    entry_kind: DbEntryKind,
    tradeable: bool,
    sort_level: u32,
    sort_tier: u32,
    entry: WikiDbEntry,
}

const DOC_MASK_WORDS: usize = 8; // Supports up to 512 static docs in 64 bytes on stack!
type DocBitMask = [u64; DOC_MASK_WORDS];

struct StaticWikiIndex {
    docs: Vec<IndexedWikiDoc>,
    by_id: HashMap<String, usize>,
    prefix1_masks: [DocBitMask; 128],
    bigram_masks: HashMap<[u8; 2], DocBitMask>,
    word_prefix2_masks: HashMap<[u8; 2], DocBitMask>,
    trigram_masks: HashMap<[u8; 3], DocBitMask>,
    word_masks: HashMap<String, DocBitMask>,
}

pub fn static_entry_to_wiki_db_entry(st: &'static StaticWikiEntry) -> WikiDbEntry {
    let (wiki_url, poe2db_url) = world_entry_wiki_urls(st.wiki_page, st.name);
    let (icon_url, icon_cache_key) = icon_url_and_key(st.icon_file);

    let (entry_kind, source_category) = match st.category {
        WikiCategory::Unique => {
            let sc = if st.source_short.to_ascii_lowercase().contains("drop")
                && !st.source_short.to_ascii_lowercase().contains("world drop")
            {
                SourceCategory::MobOrBoss
            } else {
                SourceCategory::GlobalDrop
            };
            (DbEntryKind::Unique, sc)
        }
        WikiCategory::Gem => {
            let is_granted = st
                .gem_meta
                .as_ref()
                .is_some_and(|gm| gm.uncut_req.is_none());
            if is_granted {
                (DbEntryKind::GrantedSkill, SourceCategory::GrantedSkill)
            } else {
                (DbEntryKind::Gem, SourceCategory::Gemcutting)
            }
        }
        WikiCategory::Quest => {
            let is_rew = st
                .quest_meta
                .as_ref()
                .is_some_and(|qm| qm.is_reward_entry);
            if is_rew {
                (DbEntryKind::Reward, SourceCategory::Reward)
            } else {
                (DbEntryKind::Quest, SourceCategory::Quest)
            }
        }
        WikiCategory::Boss => (DbEntryKind::Boss, SourceCategory::MobOrBoss),
        WikiCategory::Mechanic => (DbEntryKind::Item, SourceCategory::Mechanic),
        WikiCategory::Socketable | WikiCategory::Crafting => {
            let sc = if st.tags.iter().any(|t| {
                matches!(
                    *t,
                    "Trial of Chaos" | "Ritual" | "Breach" | "Delirium" | "Expedition"
                )
            }) {
                SourceCategory::Mechanic
            } else {
                SourceCategory::GlobalDrop
            };
            (DbEntryKind::Item, sc)
        }
        WikiCategory::Keystone | WikiCategory::Ascendancy => {
            (DbEntryKind::Item, SourceCategory::VendorOrSpecial)
        }
        WikiCategory::ItemBase => (DbEntryKind::Item, SourceCategory::GlobalDrop),
    };

    let skill_details = st.gem_meta.map(|gm| GemSkillDetails {
        kind_label: gm.kind_label.to_string(),
        uncut_gem_requirement: gm.uncut_req.map(str::to_string),
        gem_tier: gm.gem_tier,
        min_char_level: gm.min_char_level,
        primary_attribute: gm.primary_attr.map(str::to_string),
        spirit_reservation: gm.spirit_reservation,
        cost_multiplier: gm.cost_multiplier,
        cast_time: gm.cast_time.map(str::to_string),
        max_level: Some(20),
        weapon_restriction: gm.weapon_restriction.map(str::to_string),
        tags: st.tags.iter().map(|s| (*s).to_string()).collect(),
        description: Some(st.summary.to_string()),
        skill_id: Some(st.id.to_string()),
        granted_by: Vec::new(),
    });

    let quest_details = st.quest_meta.map(|qm| QuestDetails {
        act_label: qm.act_label.to_string(),
        act_id: qm.act_id,
        optional: qm.optional,
        quest_giver: qm.quest_giver.to_string(),
        zone: qm.zone.to_string(),
        quest_item: qm.quest_item.map(str::to_string),
        reward_title: qm.reward_title.to_string(),
        reward_lines: st.stats.iter().map(|s| (*s).to_string()).collect(),
        is_irreversible_choice: qm.is_irreversible_choice,
        walkthrough_steps: qm.walkthrough_steps.iter().map(|s| (*s).to_string()).collect(),
    });

    let boss_details = st.boss_meta.map(|bm| BossDetails {
        category: bm.category.to_string(),
        arena: bm.arena.to_string(),
        access_key: bm.access_key.to_string(),
        damage_types: bm.damage_types.to_string(),
        mechanics: bm.mechanics.to_string(),
        campaign_encounter_note: bm.campaign_note.map(str::to_string),
        signature_drops: bm
            .signature_drops
            .iter()
            .map(|(n, b)| BossDropEntry {
                name: (*n).to_string(),
                base_type: (*b).to_string(),
            })
            .collect(),
        pinnacle_card: bm.pinnacle_card,
    });

    let help_text = if skill_details.is_none()
        && quest_details.is_none()
        && boss_details.is_none()
        && !st.summary.is_empty()
        && st.summary != st.source_short
    {
        Some(st.summary.to_string())
    } else {
        None
    };

    WikiDbEntry {
        page_name: st.wiki_page.replace('_', " "),
        name: st.name.to_string(),
        item_class: st.subtitle.to_string(),
        rarity: st.rarity.to_string(),
        entry_kind,
        buyable: st.tradeable,
        base_item: st.base_item.map(str::to_string),
        required_level: st.required_level,
        drop_level: st.required_level,
        source_category,
        source_short: st.source_short.to_string(),
        where_to_find: st.acquisition.iter().map(|s| (*s).to_string()).collect(),
        equipment_props: st.properties.iter().map(|s| (*s).to_string()).collect(),
        granted_skills: st
            .granted_skills
            .iter()
            .map(|(h, d)| GrantedSkillInfo {
                header: (*h).to_string(),
                description: if d.is_empty() {
                    None
                } else {
                    Some((*d).to_string())
                },
            })
            .collect(),
        stat_lines: st.stats.iter().map(|s| (*s).to_string()).collect(),
        help_text,
        icon_url,
        icon_cache_key,
        wiki_url,
        poe2db_url,
        extra_notes: None,
        skill_details,
        quest_details,
        boss_details,
        match_reason: None,
    }
}

fn compute_acronym(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .filter_map(|w| w.chars().next())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn index_doc_from_entry(
    entry: WikiDbEntry,
    id_slug: String,
    category: WikiCategory,
    aliases: &[&str],
    tags: &[&str],
    tier_opt: Option<u32>,
) -> IndexedWikiDoc {
    let name_low = entry.name.to_ascii_lowercase();
    let base_name_low = entry
        .name
        .split('(')
        .next()
        .unwrap_or(&entry.name)
        .trim()
        .to_ascii_lowercase();
    let name_folded = name_low.replace('\'', "");
    let base_name_folded = base_name_low.replace('\'', "");
    let mut name_words: Vec<String> = name_low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 2)
        .map(str::to_string)
        .collect();
    // Also index apostrophe-folded words (`"Atziri's"` -> `"atziris"`, `"Giant's"` -> `"giants"`)
    if name_low.contains('\'') {
        for w in name_folded
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 2)
        {
            if !name_words.iter().any(|x| x == w) {
                name_words.push(w.to_string());
            }
        }
    }
    let acronym = compute_acronym(&base_name_low);
    let mut aliases_low: Vec<String> = aliases
        .iter()
        .map(|a| a.replace(['’', '‘'], "'").to_ascii_lowercase())
        .collect();
    let extra_folded_aliases: Vec<String> = aliases_low
        .iter()
        .filter(|a| a.contains('\''))
        .map(|a| a.replace('\'', ""))
        .filter(|a| !a.is_empty())
        .collect();
    for fa in extra_folded_aliases {
        if !aliases_low.contains(&fa) {
            aliases_low.push(fa);
        }
    }
    let subtitle_low = format!(
        "{} {} {}",
        entry.item_class,
        entry.base_item.as_deref().unwrap_or(""),
        entry.rarity
    )
    .to_ascii_lowercase();
    let tags_low: Vec<String> = tags.iter().map(|t| t.to_ascii_lowercase()).collect();

    let mut reason_lines_orig: Vec<String> = Vec::new();
    for gs in &entry.granted_skills {
        reason_lines_orig.push(gs.header.clone());
        if let Some(ref d) = gs.description {
            reason_lines_orig.push(d.clone());
        }
    }
    for p in &entry.equipment_props {
        reason_lines_orig.push(p.clone());
    }
    for s in &entry.stat_lines {
        reason_lines_orig.push(s.clone());
    }
    if let Some(ref sd) = entry.skill_details {
        if let Some(ref d) = sd.description {
            reason_lines_orig.push(d.clone());
        }
    }
    if let Some(ref h) = entry.help_text {
        reason_lines_orig.push(h.clone());
    }
    if let Some(ref qd) = entry.quest_details {
        reason_lines_orig.push(format!("{} — {}", qd.act_label, qd.reward_title));
        for step in &qd.walkthrough_steps {
            reason_lines_orig.push(step.clone());
        }
    }
    if let Some(ref bd) = entry.boss_details {
        for drop in &bd.signature_drops {
            reason_lines_orig.push(format!("{} — drops {} ({})", bd.category, drop.name, drop.base_type));
        }
        reason_lines_orig.push(format!("{} — {}", bd.category, bd.arena));
    }
    for w in &entry.where_to_find {
        reason_lines_orig.push(w.clone());
    }

    let reason_lines_low: Vec<String> = reason_lines_orig
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let mut acq_parts = entry.where_to_find.join(" ");
    if let Some(ref qd) = entry.quest_details {
        acq_parts.push_str(&format!(
            " {} {} {} {}",
            qd.act_label,
            qd.quest_giver,
            qd.zone,
            qd.quest_item.as_deref().unwrap_or("")
        ));
    }
    if let Some(ref bd) = entry.boss_details {
        acq_parts.push_str(&format!(
            " {} {} {} {}",
            bd.category,
            bd.arena,
            bd.access_key,
            bd.campaign_encounter_note.as_deref().unwrap_or("")
        ));
    }
    let acquisition_low = acq_parts.to_ascii_lowercase();

    let folded_extra = if name_low.contains('\'') || subtitle_low.contains('\'') {
        format!(" {} {}", name_folded, subtitle_low.replace('\'', ""))
    } else {
        String::new()
    };
    let full_blob_low = format!(
        "{} {} {} {} {} {} {} {}{}",
        id_slug,
        name_low,
        acronym,
        aliases_low.join(" "),
        subtitle_low,
        tags_low.join(" "),
        reason_lines_low.join(" "),
        acquisition_low,
        folded_extra
    );

    let sort_level = entry
        .required_level
        .or(entry.drop_level)
        .or(tier_opt)
        .unwrap_or(0);
    let sort_tier = tier_opt.or(entry.required_level).unwrap_or(0);
    let entry_kind = entry.entry_kind;
    let tradeable = entry.buyable;

    IndexedWikiDoc {
        id_low: id_slug,
        name_low,
        base_name_low,
        name_folded,
        base_name_folded,
        name_words,
        acronym,
        aliases_low,
        subtitle_low,
        tags_low,
        reason_lines_orig,
        reason_lines_low,
        full_blob_low,
        category,
        entry_kind,
        tradeable,
        sort_level,
        sort_tier,
        entry,
    }
}

fn global_static_index() -> &'static StaticWikiIndex {
    static INDEX: OnceLock<StaticWikiIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut docs: Vec<IndexedWikiDoc> = Vec::with_capacity(320);
        let mut by_id: HashMap<String, usize> = HashMap::with_capacity(640);
        let mut seen_kind_keys: std::collections::HashSet<(String, DbEntryKind)> =
            std::collections::HashSet::with_capacity(320);

        // 1) Load all curated `local_world_catalog()` Quests, Bosses, and all 27 POE2_ACT_REWARDS
        // first so exact campaign walkthroughs/arenas & reward counts remain 100% preserved.
        for world_entry in local_world_catalog() {
            let slug = crate::wiki_data::canonical_slug(&world_entry.name);
            let page_slug = crate::wiki_data::canonical_slug(&world_entry.page_name);
            let cat = match world_entry.entry_kind {
                DbEntryKind::Boss => WikiCategory::Boss,
                _ => WikiCategory::Quest,
            };
            let st_match = crate::wiki_data::lookup_static_entry(&world_entry.name)
                .or_else(|| crate::wiki_data::lookup_static_entry(&world_entry.page_name));
            let aliases = st_match.map(|s| s.aliases).unwrap_or(&[]);
            let tags = st_match.map(|s| s.tags).unwrap_or(&[]);
            let tier = world_entry
                .quest_details
                .as_ref()
                .map(|q| q.act_id as u32)
                .or_else(|| st_match.and_then(|s| s.tier));

            seen_kind_keys.insert((slug.clone(), world_entry.entry_kind));
            if !page_slug.is_empty() {
                seen_kind_keys.insert((page_slug.clone(), world_entry.entry_kind));
            }

            let idx = docs.len();
            by_id.entry(slug.clone()).or_insert(idx);
            if !page_slug.is_empty() {
                by_id.entry(page_slug).or_insert(idx);
            }
            by_id
                .entry(world_entry.name.to_ascii_lowercase())
                .or_insert(idx);
            if let Some(st) = st_match {
                let st_id_low = st.id.to_ascii_lowercase();
                seen_kind_keys.insert((st_id_low.clone(), world_entry.entry_kind));
                by_id.entry(st_id_low).or_insert(idx);
                for &al in st.aliases {
                    by_id.entry(al.to_ascii_lowercase()).or_insert(idx);
                }
            }
            docs.push(index_doc_from_entry(
                world_entry,
                slug,
                cat,
                aliases,
                tags,
                tier,
            ));
        }

        // 2) Load all StaticWikiEntry items (Uniques, Gems, Mechanics, Runes, Soul Cores,
        // Currencies, Omens, Catalysts, Essences, Distilled Emotions & Anoints, Keystones,
        // Ascendancies, Simulacrum & Trial Cheat Sheets, and Item Bases) without duplicating
        // quests/bosses already inserted above.
        for st in crate::wiki_data::static_wiki_entries() {
            let entry = static_entry_to_wiki_db_entry(st);
            let name_slug = crate::wiki_data::canonical_slug(&entry.name);
            let id_slug = st.id.to_ascii_lowercase();
            if seen_kind_keys.contains(&(name_slug.clone(), entry.entry_kind))
                || seen_kind_keys.contains(&(id_slug.clone(), entry.entry_kind))
            {
                continue;
            }
            seen_kind_keys.insert((name_slug.clone(), entry.entry_kind));
            seen_kind_keys.insert((id_slug.clone(), entry.entry_kind));

            let idx = docs.len();
            let base_title = st.name.split('(').next().unwrap_or(st.name).trim();
            by_id.insert(id_slug.clone(), idx);
            by_id.entry(name_slug).or_insert(idx);
            by_id.entry(st.name.to_ascii_lowercase()).or_insert(idx);
            if !base_title.is_empty() {
                by_id.entry(base_title.to_ascii_lowercase()).or_insert(idx);
                by_id
                    .entry(crate::wiki_data::canonical_slug(base_title))
                    .or_insert(idx);
            }
            by_id
                .entry(st.wiki_page.to_ascii_lowercase())
                .or_insert(idx);
            by_id
                .entry(st.wiki_page.replace('_', " ").to_ascii_lowercase())
                .or_insert(idx);
            for &al in st.aliases {
                by_id.entry(al.to_ascii_lowercase()).or_insert(idx);
            }

            docs.push(index_doc_from_entry(
                entry,
                id_slug,
                st.category,
                st.aliases,
                st.tags,
                st.tier,
            ));
        }

        // 3) Build 64-byte bitwise prefix, bigram, trigram & exact-word posting masks so 1-char,
        // 2-char, and multi-token queries narrow 298+ docs in <5 µs with zero dead-zones!
        let mut prefix1_masks: [DocBitMask; 128] = [[0u64; DOC_MASK_WORDS]; 128];
        let mut bigram_masks: HashMap<[u8; 2], DocBitMask> = HashMap::with_capacity(1024);
        let mut word_prefix2_masks: HashMap<[u8; 2], DocBitMask> = HashMap::with_capacity(512);
        let mut trigram_masks: HashMap<[u8; 3], DocBitMask> = HashMap::with_capacity(4096);
        let mut word_masks: HashMap<String, DocBitMask> = HashMap::with_capacity(2048);
        for (doc_i, doc) in docs.iter().enumerate() {
            if doc_i >= DOC_MASK_WORDS * 64 {
                break;
            }
            let w_slot = doc_i / 64;
            let bit = 1u64 << (doc_i % 64);
            let bytes = doc.full_blob_low.as_bytes();
            if bytes.len() >= 2 {
                for win in bytes.windows(2) {
                    if win[0].is_ascii_alphanumeric() && win[1].is_ascii_alphanumeric() {
                        bigram_masks.entry([win[0], win[1]]).or_default()[w_slot] |= bit;
                    }
                }
            }
            if bytes.len() >= 3 {
                for win in bytes.windows(3) {
                    let tri = [win[0], win[1], win[2]];
                    trigram_masks.entry(tri).or_default()[w_slot] |= bit;
                }
            }
            for word in doc
                .full_blob_low
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|w| !w.is_empty() && w.len() <= 24)
            {
                let wb = word.as_bytes();
                if wb[0] < 128 {
                    prefix1_masks[wb[0] as usize][w_slot] |= bit;
                }
                if wb.len() >= 2 {
                    word_prefix2_masks.entry([wb[0], wb[1]]).or_default()[w_slot] |= bit;
                }
                if word.len() <= 16 {
                    if let Some(m) = word_masks.get_mut(word) {
                        m[w_slot] |= bit;
                    } else {
                        let mut m = [0u64; DOC_MASK_WORDS];
                        m[w_slot] |= bit;
                        word_masks.insert(word.to_string(), m);
                    }
                }
            }
        }

        StaticWikiIndex {
            docs,
            by_id,
            prefix1_masks,
            bigram_masks,
            word_prefix2_masks,
            trigram_masks,
            word_masks,
        }
    })
}

/// Instant `O(1)` lookup of any Database entry by canonical ID (`"heavy-stun"`), title
/// (`"Heavy Stun"`), alias (`"hoa"`), compound title (`"Woe Wrap — Breach Ring"`), or `page_name`
/// — powers 1-click inline wiki link navigation!
#[allow(dead_code)]
pub fn get_wiki_entry_by_id(id_or_name: &str) -> Option<WikiDbEntry> {
    let trimmed = id_or_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let idx_db = global_static_index();
    let resolve_one = |s: &str| -> Option<usize> {
        let low = s.replace(['’', '‘'], "'").to_ascii_lowercase();
        idx_db
            .by_id
            .get(&low)
            .copied()
            .or_else(|| idx_db.by_id.get(&crate::wiki_data::canonical_slug(s)).copied())
    };
    if let Some(doc_idx) = resolve_one(trimmed) {
        return Some(idx_db.docs[doc_idx].entry.clone());
    }
    // Also support compound titles like `"Ingenuity — Utility Belt"` or `"Woe Wrap — Breach Ring"`.
    for sep in [" — ", " – ", " - "] {
        if trimmed.contains(sep) {
            for seg in trimmed.split(sep) {
                let s = seg.trim();
                if !s.is_empty() {
                    if let Some(doc_idx) = resolve_one(s) {
                        return Some(idx_db.docs[doc_idx].entry.clone());
                    }
                }
            }
        }
    }
    None
}

/// Returns entry counts grouped by [`WikiCategory`] across the built-in offline PoE2 Database.
#[allow(dead_code)]
pub fn wiki_category_counts() -> Vec<(WikiCategory, usize)> {
    let idx_db = global_static_index();
    WikiCategory::ALL
        .iter()
        .map(|&cat| {
            let count = idx_db.docs.iter().filter(|d| d.category == cat).count();
            (cat, count)
        })
        .collect()
}

/// Bounded Damerau-Levenshtein distance (`<= max_dist`) on short ASCII words for typo-tolerant search
/// (e.g. `"temporallis"` -> `"temporalis"`, `"ingenuety"` -> `"ingenuity"`, `"innoculation"` -> `"inoculation"`).
fn within_edit_distance(a: &str, b: &str, max_dist: usize) -> bool {
    let alen = a.len();
    let blen = b.len();
    if alen.abs_diff(blen) > max_dist {
        return false;
    }
    if !a.is_ascii() || !b.is_ascii() || alen > 28 || blen > 28 {
        return a == b;
    }
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut prev_prev = [0usize; 30];
    let mut prev = [0usize; 30];
    let mut curr = [0usize; 30];
    for (j, slot) in prev.iter_mut().enumerate().take(blen + 1) {
        *slot = j;
    }
    for i in 1..=alen {
        curr[0] = i;
        let mut row_min = curr[0];
        for j in 1..=blen {
            let cost = usize::from(ab[i - 1] != bb[j - 1]);
            let mut best = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && ab[i - 1] == bb[j - 2] && ab[i - 2] == bb[j - 1] {
                best = best.min(prev_prev[j - 2] + 1);
            }
            curr[j] = best;
            row_min = row_min.min(best);
        }
        if row_min > max_dist {
            return false;
        }
        prev_prev[..=blen].copy_from_slice(&prev[..=blen]);
        prev[..=blen].copy_from_slice(&curr[..=blen]);
    }
    prev[blen] <= max_dist
}

fn legacy_filter_matches_doc(filter: InfoDbFilter, doc: &IndexedWikiDoc) -> bool {
    match filter {
        InfoDbFilter::All => true,
        InfoDbFilter::Unique => doc.entry_kind == DbEntryKind::Unique,
        InfoDbFilter::Gems => matches!(doc.entry_kind, DbEntryKind::Gem | DbEntryKind::GrantedSkill),
        InfoDbFilter::Quest => doc.entry_kind == DbEntryKind::Quest,
        InfoDbFilter::BossOrMob => doc.entry_kind == DbEntryKind::Boss,
        InfoDbFilter::Reward => doc.entry_kind == DbEntryKind::Reward,
    }
}

/// Normalize multi-word PoE2 shorthand phrases before tokenizing (`"ele res"` -> `"elemental resistance"`).
fn normalize_multiword_poe2_shorthand(raw: &str) -> String {
    let mut s = format!(" {} ", raw.trim().to_ascii_lowercase());
    for (pat, rep) in [
        (" ele res ", " \"elemental resistance\" "),
        (" all res ", " \"all elemental resistances\" "),
        (" chaos res ", " \"chaos resistance\" "),
        (" fire res ", " \"fire resistance\" "),
        (" cold res ", " \"cold resistance\" "),
        (" light res ", " \"lightning resistance\" "),
        (" lightning res ", " \"lightning resistance\" "),
        (" move speed ", " \"movement speed\" "),
        (" max life ", " \"maximum life\" "),
        (" max mana ", " \"maximum mana\" "),
        (" max es ", " \"maximum energy shield\" "),
        (" crit chance ", " \"critical hit chance\" "),
        (" crit bonus ", " \"critical damage bonus\" "),
        (" crit multi ", " \"critical damage bonus\" "),
    ] {
        if s.contains(pat) {
            s = s.replace(pat, rep);
        }
    }
    s.trim().to_string()
}

struct PreparedSearchToken {
    raw_low: String,
    raw_not_in_variants: bool,
    variants_low: Vec<String>,
    fuzzy_dist: usize,
}

#[inline]
fn contains_whole_word_fast(haystack_low: &str, needle_low: &str) -> bool {
    if needle_low.is_empty() {
        return false;
    }
    let hb = haystack_low.as_bytes();
    let nlen = needle_low.len();
    for (idx, _) in haystack_low.match_indices(needle_low) {
        let before_ok = idx == 0 || !hb[idx - 1].is_ascii_alphanumeric();
        let after_idx = idx + nlen;
        let after_ok = after_idx >= hb.len() || !hb[after_idx].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

#[inline]
fn contains_word_prefix_fast(haystack_low: &str, prefix_low: &str) -> bool {
    if prefix_low.is_empty() {
        return false;
    }
    let hb = haystack_low.as_bytes();
    for (idx, _) in haystack_low.match_indices(prefix_low) {
        if idx == 0 || !hb[idx - 1].is_ascii_alphanumeric() {
            return true;
        }
    }
    false
}

#[inline]
fn fuzzy_candidate_matches(raw_low: &str, target_low: &str, max_dist: usize) -> bool {
    let rlen = raw_low.len();
    let tlen = target_low.len();
    if tlen < 4 || rlen.abs_diff(tlen) > max_dist {
        return false;
    }
    let rb = raw_low.as_bytes();
    let tb = target_low.as_bytes();
    // For short 4-char tokens require matching 1st byte to prevent noisy unrelated fuzzy hits;
    // for 5+ char tokens require 1st or 2nd byte match so non-similar words reject in 1 ns!
    if rlen <= 4 {
        if rb[0] != tb[0] {
            return false;
        }
    } else if rb[0] != tb[0] && (rlen < 2 || tlen < 2 || rb[1] != tb[1]) {
        return false;
    }
    within_edit_distance(raw_low, target_low, max_dist)
}

fn score_indexed_doc(
    doc: &IndexedWikiDoc,
    ql: &str,
    ql_folded: &str,
    tokens: &[PreparedSearchToken],
    allow_fuzzy: bool,
) -> Option<i32> {
    if tokens.is_empty() {
        // Default curated browse order when query is empty
        let base = match doc.category {
            WikiCategory::Mechanic => 95,
            WikiCategory::Boss => 92,
            WikiCategory::Quest => {
                if doc.entry_kind == DbEntryKind::Reward {
                    78
                } else {
                    90
                }
            }
            WikiCategory::Unique => 88,
            WikiCategory::Socketable => 86,
            WikiCategory::Crafting => 84,
            WikiCategory::Keystone => 83,
            WikiCategory::Ascendancy => 82,
            WikiCategory::Gem => 80,
            WikiCategory::ItemBase => 76,
        };
        return Some(base);
    }

    let mut score: i32 = 0;

    let ql_has_apos = ql != ql_folded;
    // 1) Whole-query phrase / exact / acronym boost (supports apostrophe-free queries like `"atziris"`)
    if !ql.is_empty()
        && (doc.full_blob_low.contains(ql)
            || (ql_has_apos && doc.full_blob_low.contains(ql_folded)))
    {
        if doc.name_low == ql
            || doc.base_name_low == ql
            || doc.name_folded == ql_folded
            || doc.base_name_folded == ql_folded
            || doc.id_low == ql
        {
            score += 1800;
        } else if (doc.acronym == ql || (ql_has_apos && doc.acronym == ql_folded)) && ql.len() >= 2 {
            score += 1550;
        } else if doc
            .aliases_low
            .iter()
            .any(|a| a == ql || (ql_has_apos && a == ql_folded))
        {
            score += 1500;
        } else if doc.base_name_low.starts_with(ql)
            || doc.name_low.starts_with(ql)
            || doc.base_name_folded.starts_with(ql_folded)
            || doc.name_folded.starts_with(ql_folded)
        {
            score += 1050;
        } else if contains_whole_word_fast(&doc.name_low, ql)
            || (ql_has_apos && contains_whole_word_fast(&doc.name_folded, ql_folded))
        {
            score += 820;
        } else if doc.aliases_low.iter().any(|a| {
            a.starts_with(ql)
                || contains_whole_word_fast(a, ql)
                || (ql_has_apos && a.starts_with(ql_folded))
        }) {
            score += 760;
        } else if ql.len() >= 3
            && (doc.name_low.contains(ql)
                || (ql_has_apos && doc.name_folded.contains(ql_folded)))
        {
            score += 560;
        }
    }

    // 2) Per-token matching across Name, Acronym, Aliases, Tags, Class/Base, Stats/Effects & Drops
    let mut matched_tokens = 0usize;
    for g in tokens {
        let mut best_pts = 0i32;
        for vl in &g.variants_low {
            // Fast 1-pass substring gate: if `vl` is nowhere in `full_blob_low`, skip all sub-fields!
            if !doc.full_blob_low.contains(vl.as_str()) {
                continue;
            }
            let short_prefix_only = vl.len() <= 2;

            if doc.name_low == *vl
                || doc.base_name_low == *vl
                || doc.name_folded == *vl
                || doc.base_name_folded == *vl
                || doc.id_low == *vl
            {
                best_pts = best_pts.max(620);
                break;
            } else if doc.acronym == *vl && vl.len() >= 2 {
                best_pts = best_pts.max(580);
            } else if doc.aliases_low.iter().any(|a| a == vl) {
                best_pts = best_pts.max(560);
            } else if doc.name_low.starts_with(vl.as_str())
                || doc.name_folded.starts_with(vl.as_str())
            {
                best_pts = best_pts.max(460);
            } else if contains_whole_word_fast(&doc.name_low, vl)
                || contains_whole_word_fast(&doc.name_folded, vl)
            {
                best_pts = best_pts.max(410);
            } else if doc.name_words.iter().any(|w| w.starts_with(vl.as_str())) {
                best_pts = best_pts.max(360);
            } else if doc
                .aliases_low
                .iter()
                .any(|a| a.starts_with(vl.as_str()) || contains_whole_word_fast(a, vl))
            {
                best_pts = best_pts.max(340);
            } else if !short_prefix_only
                && (doc.name_low.contains(vl.as_str()) || doc.name_folded.contains(vl.as_str()))
            {
                best_pts = best_pts.max(150);
            }

            if best_pts < 310 {
                if doc.tags_low.iter().any(|t| t == vl) {
                    best_pts = best_pts.max(310);
                } else if doc.tags_low.iter().any(|t| {
                    if short_prefix_only {
                        t.starts_with(vl.as_str())
                    } else {
                        t.contains(vl.as_str())
                    }
                }) {
                    best_pts = best_pts.max(220);
                }
            }

            if best_pts < 280 && doc.subtitle_low.contains(vl.as_str()) {
                if contains_whole_word_fast(&doc.subtitle_low, vl) {
                    best_pts = best_pts.max(280);
                } else if !short_prefix_only || contains_word_prefix_fast(&doc.subtitle_low, vl) {
                    best_pts = best_pts.max(190);
                }
            }

            if best_pts < 255 {
                let whole_in_stat = doc
                    .reason_lines_low
                    .iter()
                    .any(|line| line.contains(vl.as_str()) && contains_whole_word_fast(line, vl));
                if whole_in_stat {
                    best_pts = best_pts.max(255);
                } else if !short_prefix_only {
                    best_pts = best_pts.max(175);
                } else if doc
                    .reason_lines_low
                    .iter()
                    .any(|line| contains_word_prefix_fast(line, vl))
                {
                    best_pts = best_pts.max(145);
                }
            }
        }

        // Shorthand prefix fallback (e.g. typing `"ar"` matches BOTH Armour AND Arbiter/Archmage,
        // `"as"` matches BOTH Attack Speed AND Astramentis/Ash/Ascendancy, `"res"` matches BOTH
        // Resistance AND Resolute Technique — strictly word-prefix so zero mid-word noise!)
        if best_pts == 0 && g.raw_not_in_variants {
            let rl = g.raw_low.as_str();
            if doc.base_name_low.starts_with(rl) || doc.base_name_folded.starts_with(rl) {
                best_pts = 420;
            } else if doc.name_words.iter().any(|w| w.starts_with(rl)) {
                best_pts = 350;
            } else if doc
                .aliases_low
                .iter()
                .any(|a| a.starts_with(rl) || contains_word_prefix_fast(a, rl))
            {
                best_pts = 320;
            } else if doc.tags_low.iter().any(|t| t.starts_with(rl)) {
                best_pts = 240;
            } else if contains_word_prefix_fast(&doc.subtitle_low, rl) {
                best_pts = 185;
            }
        }

        // 3) Typo-tolerant fuzzy fallback (invoked ONLY on Pass 2 when exact/substring hits are sparse!)
        if best_pts == 0 && allow_fuzzy && g.fuzzy_dist > 0 {
            let fuzzy_hit = fuzzy_candidate_matches(&g.raw_low, &doc.base_name_low, g.fuzzy_dist)
                || fuzzy_candidate_matches(&g.raw_low, &doc.base_name_folded, g.fuzzy_dist)
                || doc
                    .name_words
                    .iter()
                    .any(|w| fuzzy_candidate_matches(&g.raw_low, w, g.fuzzy_dist))
                || doc
                    .aliases_low
                    .iter()
                    .any(|a| fuzzy_candidate_matches(&g.raw_low, a, g.fuzzy_dist));
            if fuzzy_hit {
                best_pts = 210;
            }
        }

        if best_pts == 0 {
            // Early exit as soon as any required token fails on this doc!
            return None;
        }
        matched_tokens += 1;
        score += best_pts;
    }

    if matched_tokens < tokens.len() {
        return None;
    }
    if tokens.len() >= 2 {
        score += 320;
    }

    score += match doc.category {
        WikiCategory::Mechanic => 48,
        WikiCategory::Keystone | WikiCategory::Ascendancy => 46,
        WikiCategory::Unique => 45,
        WikiCategory::Gem => 44,
        WikiCategory::Socketable | WikiCategory::Crafting => 43,
        WikiCategory::Boss | WikiCategory::Quest => 42,
        WikiCategory::ItemBase => 38,
    };

    Some(score)
}

fn pick_fast_match_reason(
    doc: &IndexedWikiDoc,
    ql: &str,
    ql_folded: &str,
    tokens: &[PreparedSearchToken],
) -> Option<String> {
    if tokens.is_empty()
        || (!ql.is_empty()
            && (doc.name_low == ql
                || doc.base_name_low == ql
                || doc.name_folded == ql_folded
                || doc.base_name_folded == ql_folded))
    {
        return None;
    }
    let mut best: Option<(usize, &str)> = None;
    for (orig, low) in doc.reason_lines_orig.iter().zip(doc.reason_lines_low.iter()) {
        let mut hits = 0usize;
        for g in tokens {
            if g.variants_low.iter().any(|vl| low.contains(vl.as_str())) {
                hits += 1;
            }
        }
        if hits > 0 && best.is_none_or(|(bh, _)| hits > bh) {
            best = Some((hits, orig.as_str()));
            if hits == tokens.len() {
                break;
            }
        }
    }
    best.map(|(_, line)| truncate_snippet(line, 58))
}

#[inline]
fn lookup_token_bitmask(idx_db: &StaticWikiIndex, vl: &str) -> Option<DocBitMask> {
    let vb = vl.as_bytes();
    if vb.len() >= 3 {
        let first_tri = [vb[0], vb[1], vb[2]];
        let last_tri = [vb[vb.len() - 3], vb[vb.len() - 2], vb[vb.len() - 1]];
        match (
            idx_db.trigram_masks.get(&first_tri),
            idx_db.trigram_masks.get(&last_tri),
        ) {
            (Some(m1), Some(m2)) => {
                let mut both = [0u64; DOC_MASK_WORDS];
                if vb.len() >= 6 {
                    let mid = vb.len() / 2;
                    let mid_tri = [vb[mid - 1], vb[mid], vb[mid + 1]];
                    if let Some(mm) = idx_db.trigram_masks.get(&mid_tri) {
                        for i in 0..DOC_MASK_WORDS {
                            both[i] = m1[i] & m2[i] & mm[i];
                        }
                    }
                } else {
                    for i in 0..DOC_MASK_WORDS {
                        both[i] = m1[i] & m2[i];
                    }
                }
                Some(both)
            }
            _ => None,
        }
    } else if vb.len() == 2 {
        idx_db
            .bigram_masks
            .get(&[vb[0], vb[1]])
            .copied()
            .or_else(|| idx_db.word_masks.get(vl).copied())
    } else if vb.len() == 1 && vb[0] < 128 {
        Some(idx_db.prefix1_masks[vb[0] as usize])
    } else {
        idx_db.word_masks.get(vl).copied()
    }
}

/// Blazing-fast `<0.5ms` offline search across all 10 [`WikiCategory`] domains with multi-token
/// 1/2/3+ char prefix, apostrophe-folded, substring, fuzzy, PoE2 acronym, reverse-stat search,
/// rare-item base fallback, tradeable filtering, faceted category counts, and multi-mode sorting.
pub fn search_wiki_instant(raw_query: &str, opts: &WikiSearchOptions) -> WikiInstantSearchResult {
    let t0 = Instant::now();
    let trimmed = raw_query.trim();
    let ql = trimmed.replace(['’', '‘'], "'").to_ascii_lowercase();
    let ql_folded = ql.replace('\'', "");
    let normalized_q = normalize_multiword_poe2_shorthand(trimmed);
    let raw_tokens = tokenize_search_query(&normalized_q);
    let tokens: Vec<PreparedSearchToken> = raw_tokens
        .into_iter()
        .map(|g| {
            let raw_low = g.raw.replace(['’', '‘'], "'").to_ascii_lowercase();
            let fuzzy_dist = if raw_low.len() >= 8 {
                2
            } else if raw_low.len() >= 4 {
                1
            } else {
                0
            };
            let mut variants_low: Vec<String> = g
                .variants
                .into_iter()
                .map(|v| v.replace(['’', '‘'], "'").to_ascii_lowercase())
                .filter(|v| !v.is_empty())
                .collect();
            if raw_low.contains('\'') {
                let folded = raw_low.replace('\'', "");
                if !folded.is_empty() && !variants_low.contains(&folded) {
                    variants_low.push(folded);
                }
            }
            let raw_not_in_variants = !raw_low.is_empty()
                && !variants_low.iter().any(|v| v == &raw_low);
            PreparedSearchToken {
                raw_low,
                raw_not_in_variants,
                variants_low,
                fuzzy_dist,
            }
        })
        .collect();

    let idx_db = global_static_index();
    let mut cat_counts = [0usize; 10];
    let cat_slot = |c: WikiCategory| -> usize {
        match c {
            WikiCategory::Unique => 0,
            WikiCategory::Gem => 1,
            WikiCategory::Mechanic => 2,
            WikiCategory::Socketable => 3,
            WikiCategory::Crafting => 4,
            WikiCategory::Keystone => 5,
            WikiCategory::Ascendancy => 6,
            WikiCategory::Quest => 7,
            WikiCategory::Boss => 8,
            WikiCategory::ItemBase => 9,
        }
    };

    let mut hits: Vec<(usize, i32)> = Vec::with_capacity(64);
    if tokens.is_empty() {
        for (doc_i, doc) in idx_db.docs.iter().enumerate() {
            if opts.tradeable_only && !doc.tradeable {
                continue;
            }
            if !legacy_filter_matches_doc(opts.legacy_filter, doc) {
                continue;
            }
            let Some(score) = score_indexed_doc(doc, &ql, &ql_folded, &tokens, false) else {
                continue;
            };
            cat_counts[cat_slot(doc.category)] += 1;
            if let Some(req_cat) = opts.category {
                if doc.category != req_cat {
                    continue;
                }
            }
            hits.push((doc_i, score));
        }
    } else {
        // Compute bitwise intersection of per-token prefix/bigram/trigram/word masks in <5 µs!
        let mut candidate_mask = [u64::MAX; DOC_MASK_WORDS];
        for tok in &tokens {
            let mut tok_mask = [0u64; DOC_MASK_WORDS];
            for vl in &tok.variants_low {
                if let Some(vm) = lookup_token_bitmask(idx_db, vl) {
                    for i in 0..DOC_MASK_WORDS {
                        tok_mask[i] |= vm[i];
                    }
                }
            }
            if tok.raw_not_in_variants {
                let rb = tok.raw_low.as_bytes();
                let raw_vm = if rb.len() >= 3 {
                    lookup_token_bitmask(idx_db, &tok.raw_low)
                } else if rb.len() == 2 {
                    idx_db.word_prefix2_masks.get(&[rb[0], rb[1]]).copied()
                } else if rb.len() == 1 && rb[0] < 128 {
                    Some(idx_db.prefix1_masks[rb[0] as usize])
                } else {
                    None
                };
                if let Some(vm) = raw_vm {
                    for i in 0..DOC_MASK_WORDS {
                        tok_mask[i] |= vm[i];
                    }
                }
            }
            for i in 0..DOC_MASK_WORDS {
                candidate_mask[i] &= tok_mask[i];
            }
        }

        let docs_len = idx_db.docs.len();
        for (word_i, &mut_bits) in candidate_mask.iter().enumerate() {
            let mut bits = mut_bits;
            while bits != 0 {
                let tz = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let doc_i = word_i * 64 + tz;
                if doc_i >= docs_len {
                    break;
                }
                let doc = &idx_db.docs[doc_i];
                if opts.tradeable_only && !doc.tradeable {
                    continue;
                }
                if !legacy_filter_matches_doc(opts.legacy_filter, doc) {
                    continue;
                }
                let Some(score) = score_indexed_doc(doc, &ql, &ql_folded, &tokens, false) else {
                    continue;
                };
                cat_counts[cat_slot(doc.category)] += 1;
                if let Some(req_cat) = opts.category {
                    if doc.category != req_cat {
                        continue;
                    }
                }
                hits.push((doc_i, score));
            }
        }
    }

    // Pass 2: Typo-tolerant Damerau-Levenshtein fallback ONLY when exact/prefix pass found no strong match!
    let best_exact_score = hits.iter().map(|&(_, s)| s).max().unwrap_or(0);
    if (hits.is_empty() || (hits.len() < 2 && best_exact_score < 600))
        && tokens.iter().any(|t| t.fuzzy_dist > 0)
    {
        let pass1_cat_counts = cat_counts;
        hits.clear();
        cat_counts = [0usize; 10];
        for (doc_i, doc) in idx_db.docs.iter().enumerate() {
            if opts.tradeable_only && !doc.tradeable {
                continue;
            }
            if !legacy_filter_matches_doc(opts.legacy_filter, doc) {
                continue;
            }
            let Some(score) = score_indexed_doc(doc, &ql, &ql_folded, &tokens, true) else {
                continue;
            };
            cat_counts[cat_slot(doc.category)] += 1;
            if let Some(req_cat) = opts.category {
                if doc.category != req_cat {
                    continue;
                }
            }
            hits.push((doc_i, score));
        }
        // Preserve exact-hit category counts in other tabs when Pass 2 ran for an empty category pill!
        for i in 0..10 {
            cat_counts[i] = cat_counts[i].max(pass1_cat_counts[i]);
        }
    }

    // Rare/prefixed item fallback (`"Woe Wrap — Breach Ring"`, `"Rare Breach Ring"`, `"Expert Dualstring Bow"`):
    // if full pasted title matched 0 offline entries, retry cleanly on the extracted base candidate!
    if hits.is_empty() && !trimmed.is_empty() {
        if let Some(cand) = extract_rare_item_base_candidate(trimmed) {
            if !cand.eq_ignore_ascii_case(trimmed) {
                let mut fb = search_wiki_instant(&cand, opts);
                fb.query = trimmed.to_string();
                fb.elapsed_us = t0.elapsed().as_micros() as u64;
                return fb;
            }
        }
    }

    hits.sort_by(|&(ia, sa), &(ib, sb)| {
        let da = &idx_db.docs[ia];
        let db = &idx_db.docs[ib];
        match opts.sort {
            WikiSortMode::Relevance => sb
                .cmp(&sa)
                .then_with(|| da.base_name_low.len().cmp(&db.base_name_low.len()))
                .then_with(|| da.entry.name.cmp(&db.entry.name)),
            WikiSortMode::LevelAsc => da
                .sort_level
                .cmp(&db.sort_level)
                .then_with(|| sb.cmp(&sa))
                .then_with(|| da.entry.name.cmp(&db.entry.name)),
            WikiSortMode::LevelDesc => db
                .sort_level
                .cmp(&da.sort_level)
                .then_with(|| sb.cmp(&sa))
                .then_with(|| da.entry.name.cmp(&db.entry.name)),
            WikiSortMode::TierDesc => db
                .sort_tier
                .cmp(&da.sort_tier)
                .then_with(|| sb.cmp(&sa))
                .then_with(|| da.entry.name.cmp(&db.entry.name)),
            WikiSortMode::NameAsc => da.entry.name.cmp(&db.entry.name),
        }
    });

    let total_matches = hits.len();
    let take_n = opts.limit.max(1);
    let entries: Vec<WikiDbEntry> = hits
        .into_iter()
        .take(take_n)
        .map(|(doc_i, _)| {
            let doc = &idx_db.docs[doc_i];
            let mut e = doc.entry.clone();
            e.match_reason = pick_fast_match_reason(doc, &ql, &ql_folded, &tokens);
            e
        })
        .collect();

    let category_counts = WikiCategory::ALL
        .iter()
        .map(|&c| (c, cat_counts[cat_slot(c)]))
        .collect();

    WikiInstantSearchResult {
        query: trimmed.to_string(),
        entries,
        total_matches,
        elapsed_us: t0.elapsed().as_micros() as u64,
        category_counts,
    }
}

/// Returns `true` when the UI should also dispatch a background live `poe2wiki.net` search to
/// supplement or fill in offline results (e.g. 0 offline hits, OR only sparse tangential/fuzzy
/// hits without a strong exact/prefix title match for the player's query!).
#[allow(dead_code)]
pub fn should_fetch_live_wiki(query: &str, instant: &WikiInstantSearchResult) -> bool {
    let trimmed = query.trim();
    if trimmed.len() < 2 {
        return false;
    }
    if instant.entries.is_empty() {
        return true;
    }
    let check_q = extract_rare_item_base_candidate(trimmed).unwrap_or_else(|| trimmed.to_string());
    let has_strong_title = instant
        .entries
        .iter()
        .take(5)
        .any(|e| entry_strongly_matches_query(e, &check_q));
    !has_strong_title && instant.entries.len() < 6
}

/// Non-destructively merge instant offline Database hits with live `poe2wiki.net` / Trade2 results:
/// - Never wipes instant hits when live search returns supplementary results
/// - Deduplicates by canonical title/page (enriching offline entries with live icons/stats/granted skills)
/// - Ranks exact live matches (e.g. `Ornate Plate`, `Atziri's Disdain`, `Viper Napuatzi`) above
///   tangential offline description mentions!
#[allow(dead_code)]
#[allow(clippy::too_many_arguments)]
pub fn merge_wiki_results(
    instant: Vec<WikiDbEntry>,
    live: Vec<WikiDbEntry>,
    query: &str,
    category: Option<WikiCategory>,
    legacy_filter: InfoDbFilter,
    tradeable_only: bool,
    sort: WikiSortMode,
    limit: usize,
) -> Vec<WikiDbEntry> {
    let mut merged: Vec<WikiDbEntry> = Vec::with_capacity(instant.len() + live.len());

    let passes_filters = |e: &WikiDbEntry| -> bool {
        if tradeable_only && !e.buyable {
            return false;
        }
        match legacy_filter {
            InfoDbFilter::All => {}
            InfoDbFilter::Unique => {
                if e.entry_kind != DbEntryKind::Unique {
                    return false;
                }
            }
            InfoDbFilter::Gems => {
                if !e.is_gem_or_skill() {
                    return false;
                }
            }
            InfoDbFilter::Quest => {
                if e.entry_kind != DbEntryKind::Quest {
                    return false;
                }
            }
            InfoDbFilter::BossOrMob => {
                if e.entry_kind != DbEntryKind::Boss
                    && e.source_category != SourceCategory::MobOrBoss
                {
                    return false;
                }
            }
            InfoDbFilter::Reward => {
                if e.entry_kind != DbEntryKind::Reward {
                    return false;
                }
            }
        }
        if let Some(req_cat) = category {
            if e.wiki_category() != req_cat {
                return false;
            }
        }
        true
    };

    for e in instant {
        if passes_filters(&e) {
            merged.push(e);
        }
    }

    for le in live {
        if !passes_filters(&le) {
            continue;
        }
        let le_base = normalize_title_cmp(le.name.split('(').next().unwrap_or(&le.name));
        if let Some(existing) = merged.iter_mut().find(|e| {
            let eb = normalize_title_cmp(e.name.split('(').next().unwrap_or(&e.name));
            (e.page_name.eq_ignore_ascii_case(&le.page_name)
                || e.name.eq_ignore_ascii_case(&le.name)
                || (!le_base.is_empty() && eb == le_base))
                && e.entry_kind == le.entry_kind
        }) {
            if existing.icon_url.is_none() && le.icon_url.is_some() {
                existing.icon_url = le.icon_url;
                existing.icon_cache_key = le.icon_cache_key;
            }
            if existing.stat_lines.is_empty() && !le.stat_lines.is_empty() {
                existing.stat_lines = le.stat_lines;
            }
            if existing.granted_skills.is_empty() && !le.granted_skills.is_empty() {
                existing.granted_skills = le.granted_skills;
            }
            if existing.equipment_props.is_empty() && !le.equipment_props.is_empty() {
                existing.equipment_props = le.equipment_props;
            }
            if existing.extra_notes.is_none() && le.extra_notes.is_some() {
                existing.extra_notes = le.extra_notes;
            }
        } else {
            merged.push(le);
        }
    }

    let trimmed = query.trim();
    let rank_q = extract_rare_item_base_candidate(trimmed)
        .filter(|cand| merged.iter().any(|e| entry_strongly_matches_query(e, cand)))
        .unwrap_or_else(|| trimmed.to_string());
    let ql = rank_q.to_ascii_lowercase();
    let tokens = tokenize_search_query(&rank_q);

    match sort {
        WikiSortMode::Relevance => {
            merged.sort_by(|a, b| {
                let sa = score_search_entry(a, &ql, &tokens);
                let sb = score_search_entry(b, &ql, &tokens);
                sb.cmp(&sa)
                    .then_with(|| a.name.len().cmp(&b.name.len()))
                    .then_with(|| a.name.cmp(&b.name))
            });
        }
        WikiSortMode::LevelAsc => {
            merged.sort_by(|a, b| {
                let la = a.required_level.or(a.drop_level).unwrap_or(0);
                let lb = b.required_level.or(b.drop_level).unwrap_or(0);
                la.cmp(&lb).then_with(|| a.name.cmp(&b.name))
            });
        }
        WikiSortMode::LevelDesc | WikiSortMode::TierDesc => {
            merged.sort_by(|a, b| {
                let la = a.required_level.or(a.drop_level).unwrap_or(0);
                let lb = b.required_level.or(b.drop_level).unwrap_or(0);
                lb.cmp(&la).then_with(|| a.name.cmp(&b.name))
            });
        }
        WikiSortMode::NameAsc => {
            merged.sort_by(|a, b| a.name.cmp(&b.name));
        }
    }

    merged.truncate(limit.max(1));
    merged
}

// ═══════════════════════════════════════════════════════════════════════════════
// `poe2.re`-GRADE 5-MODE INTERACTIVE REGEX BUILDER (`<= 248` CHARS + MULTI-CHUNK)
// ═══════════════════════════════════════════════════════════════════════════════

/// Path of Exile 2's in-game search bar silently truncates at 250 chars; cap strictly at 248.
pub const POE2_STASH_REGEX_MAX_CHARS: usize = 248;

/// Interactive `poe2.re`-class regex tool categories under `Database -> Regex`.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegexToolTab {
    #[default]
    Waystones,
    VendorAndGear,
    PrecursorTablets,
    SekhemasRelics,
    Expedition,
}

#[allow(dead_code)]
impl RegexToolTab {
    pub const ALL: &'static [RegexToolTab] = &[
        Self::Waystones,
        Self::VendorAndGear,
        Self::PrecursorTablets,
        Self::SekhemasRelics,
        Self::Expedition,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Waystones => "waystones",
            Self::VendorAndGear => "vendor_and_gear",
            Self::PrecursorTablets => "precursor_tablets",
            Self::SekhemasRelics => "sekhemas_relics",
            Self::Expedition => "expedition",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Waystones => "Waystones",
            Self::VendorAndGear => "Vendor & Gear",
            Self::PrecursorTablets => "Precursor Tablets",
            Self::SekhemasRelics => "Sekhemas Relics",
            Self::Expedition => "Expedition",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Waystones => "Waystones",
            Self::VendorAndGear => "Vendor/Gear",
            Self::PrecursorTablets => "Tablets",
            Self::SekhemasRelics => "Relics",
            Self::Expedition => "Expedition",
        }
    }
}

/// 4-way modifier selection state for interactive regex builder toggles.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriModState {
    #[default]
    Off,
    IncludeAny,
    IncludeAll,
    Exclude,
}

#[allow(dead_code)]
impl TriModState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::IncludeAny => "Match Any (OR)",
            Self::IncludeAll => "Require (AND)",
            Self::Exclude => "Exclude (!)",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::Off => "",
            Self::IncludeAny => "OR",
            Self::IncludeAll => "AND",
            Self::Exclude => "NOT",
        }
    }

    /// Ergonomic 1-click cycling respecting whether the row defaults to `Exclude` (danger/immunity)
    /// or `IncludeAny` / `IncludeAll` (loot/juice).
    pub const fn cycle_for_default(self, default_on: Self) -> Self {
        match (default_on, self) {
            (Self::Exclude, Self::Off) => Self::Exclude,
            (Self::Exclude, Self::Exclude) => Self::IncludeAny,
            (Self::Exclude, _) => Self::Off,
            (Self::IncludeAll, Self::Off) => Self::IncludeAll,
            (Self::IncludeAll, Self::IncludeAll) => Self::IncludeAny,
            (Self::IncludeAll, Self::IncludeAny) => Self::Exclude,
            (Self::IncludeAll, Self::Exclude) => Self::Off,
            (_, Self::Off) => Self::IncludeAny,
            (_, Self::IncludeAny) => Self::IncludeAll,
            (_, Self::IncludeAll) => Self::Exclude,
            (_, Self::Exclude) => Self::Off,
        }
    }
}

/// Compile-time curated shortest-token regex entry for one of the 5 [`RegexToolTab`] categories.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaticRegexModOption {
    pub id: &'static str,
    pub tab: RegexToolTab,
    pub group: &'static str,
    pub label: &'static str,
    /// Shortest verified PoE2 stash/vendor search regex token (unquoted).
    pub token: &'static str,
    pub default_state: TriModState,
    pub detail: &'static str,
}

static STATIC_REGEX_MOD_OPTIONS: &[StaticRegexModOption] = &[
    // ── 1. WAYSTONES (Juice + Deadly Rip Exclusions) ──
    StaticRegexModOption {
        id: "ws-tier-15-16",
        tab: RegexToolTab::Waystones,
        group: "Tier & Quantified Juice",
        label: "Tier 15–16",
        token: "tier: 1[56]",
        default_state: TriModState::IncludeAll,
        detail: "Matches Pinnacle Waystone Tiers 15 and 16.",
    },
    StaticRegexModOption {
        id: "ws-tier-14-plus",
        tab: RegexToolTab::Waystones,
        group: "Tier & Quantified Juice",
        label: "Tier 14+",
        token: "tier: 1[4-6]",
        default_state: TriModState::IncludeAll,
        detail: "Matches high Red Waystone Tiers 14, 15, and 16.",
    },
    StaticRegexModOption {
        id: "ws-pack-20",
        tab: RegexToolTab::Waystones,
        group: "Tier & Quantified Juice",
        label: "Pack Size +20%+",
        token: "pack.*\\+[2-9]\\d",
        default_state: TriModState::IncludeAny,
        detail: "+20% to +99% Monster Pack Size.",
    },
    StaticRegexModOption {
        id: "ws-drop-100",
        tab: RegexToolTab::Waystones,
        group: "Tier & Quantified Juice",
        label: "Waystone Drop +100%+",
        token: "op ch.*\\+[1-9]\\d\\d",
        default_state: TriModState::IncludeAny,
        detail: "+100%+ increased Waystone Drop Chance.",
    },
    StaticRegexModOption {
        id: "ws-rare-30",
        tab: RegexToolTab::Waystones,
        group: "Tier & Quantified Juice",
        label: "Rare Mobs +30%+",
        token: "re mo.*\\+[3-9]\\d",
        default_state: TriModState::IncludeAny,
        detail: "+30%+ increased number of Rare Monsters.",
    },
    StaticRegexModOption {
        id: "ws-magic-40",
        tab: RegexToolTab::Waystones,
        group: "Tier & Quantified Juice",
        label: "Magic Mobs +40%+",
        token: "ic mo.*\\+[4-9]\\d",
        default_state: TriModState::IncludeAny,
        detail: "+40%+ increased Magic Monsters.",
    },
    StaticRegexModOption {
        id: "ws-rarity-50",
        tab: RegexToolTab::Waystones,
        group: "Tier & Quantified Juice",
        label: "Item Rarity +50%+",
        token: "rar.*it.*\\+[5-9]\\d",
        default_state: TriModState::IncludeAny,
        detail: "+50%+ increased Rarity of Items found.",
    },
    StaticRegexModOption {
        id: "ws-avoid-max-res",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "-Max Player Res",
        token: "max.*res",
        default_state: TriModState::Exclude,
        detail: "Players have -% to all Maximum Player Resistances.",
    },
    StaticRegexModOption {
        id: "ws-avoid-ele-weak",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Elemental Weakness",
        token: "ele.*weak",
        default_state: TriModState::Exclude,
        detail: "Players are Cursed with Elemental Weakness.",
    },
    StaticRegexModOption {
        id: "ws-avoid-penetr",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Monster Penetration",
        token: "penetr",
        default_state: TriModState::Exclude,
        detail: "Monster Damage Penetrates Elemental Resistances.",
    },
    StaticRegexModOption {
        id: "ws-avoid-recov",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Less Recovery Rate",
        token: "recov",
        default_state: TriModState::Exclude,
        detail: "Players have less Recovery Rate of Life and Energy Shield.",
    },
    StaticRegexModOption {
        id: "ws-avoid-no-regen",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Cannot Regenerate",
        token: "t reg",
        default_state: TriModState::Exclude,
        detail: "Players cannot Regenerate Life, Mana or Energy Shield.",
    },
    StaticRegexModOption {
        id: "ws-avoid-no-leech",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Cannot Leech",
        token: "t lee",
        default_state: TriModState::Exclude,
        detail: "Players cannot Leech Life or Mana.",
    },
    StaticRegexModOption {
        id: "ws-avoid-extra-chaos",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Extra Chaos Dmg",
        token: "tra ch",
        default_state: TriModState::Exclude,
        detail: "Monsters deal % of Damage as Extra Chaos (FREE on CI!).",
    },
    StaticRegexModOption {
        id: "ws-avoid-crit",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Monster Crit / Multi",
        token: "tical",
        default_state: TriModState::Exclude,
        detail: "Monsters have increased Critical Hit Chance & Bonus.",
    },
    StaticRegexModOption {
        id: "ws-avoid-temp",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Temporal Chains",
        token: "temp",
        default_state: TriModState::Exclude,
        detail: "Players are Cursed with Temporal Chains action slow.",
    },
    StaticRegexModOption {
        id: "ws-avoid-corr-blood",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Corrupted Blood / Bleed",
        token: "corr.*bl|bleed",
        default_state: TriModState::Exclude,
        detail: "Corrupted Blood or Monsters Bleed on Hit.",
    },
    StaticRegexModOption {
        id: "ws-avoid-proj",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "+2 Monster Projectiles",
        token: "al pr",
        default_state: TriModState::Exclude,
        detail: "Monsters fire additional Projectiles.",
    },
    StaticRegexModOption {
        id: "ws-avoid-stun",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Monster Stun Buildup",
        token: "stun b",
        default_state: TriModState::Exclude,
        detail: "Monsters cause increased Stun Buildup.",
    },
    StaticRegexModOption {
        id: "ws-avoid-armour-break",
        tab: RegexToolTab::Waystones,
        group: "Deadly Mods to Exclude",
        label: "Break Player Armour",
        token: "ak arm",
        default_state: TriModState::Exclude,
        detail: "Monsters Break Armour equal to % of Physical Damage.",
    },

    // ── 2. VENDOR & STASH GEAR (Move Speed, Spirit, +Skill Levels, Salvage, Chancing) ──
    StaticRegexModOption {
        id: "vg-ms-10",
        tab: RegexToolTab::VendorAndGear,
        group: "Boots Movement Speed",
        label: "10–35% Move Speed",
        token: "[1-3]\\d% i.*mov",
        default_state: TriModState::IncludeAny,
        detail: "Any Campaign or Endgame Movement Speed boots (10%+).",
    },
    StaticRegexModOption {
        id: "vg-ms-20",
        tab: RegexToolTab::VendorAndGear,
        group: "Boots Movement Speed",
        label: "20%+ Move Speed",
        token: "(2\\d|3\\d)% i.*mov",
        default_state: TriModState::IncludeAny,
        detail: "20% to 35% Movement Speed boots.",
    },
    StaticRegexModOption {
        id: "vg-ms-25",
        tab: RegexToolTab::VendorAndGear,
        group: "Boots Movement Speed",
        label: "25%+ Move Speed",
        token: "(2[5-9]|3\\d)% i.*mov",
        default_state: TriModState::IncludeAny,
        detail: "25%, 30%, or 35% Movement Speed boots.",
    },
    StaticRegexModOption {
        id: "vg-ms-30",
        tab: RegexToolTab::VendorAndGear,
        group: "Boots Movement Speed",
        label: "30–35% Move Speed",
        token: "3[05]% i.*mov",
        default_state: TriModState::IncludeAny,
        detail: "Endgame T2 (30%) and T1 (35%) Movement Speed boots.",
    },
    StaticRegexModOption {
        id: "vg-ms-35",
        tab: RegexToolTab::VendorAndGear,
        group: "Boots Movement Speed",
        label: "35% Move Speed (T1)",
        token: "35% i.*mov",
        default_state: TriModState::IncludeAny,
        detail: "iLvl 82 T1 35% Movement Speed boots.",
    },
    StaticRegexModOption {
        id: "vg-spirit-any",
        tab: RegexToolTab::VendorAndGear,
        group: "Spirit & +Skill Levels",
        label: "+Spirit (Any)",
        token: "\\+\\d+ to spirit",
        default_state: TriModState::IncludeAny,
        detail: "Any explicit or implicit +Spirit roll on Body/Amulet/Sceptre.",
    },
    StaticRegexModOption {
        id: "vg-spirit-40",
        tab: RegexToolTab::VendorAndGear,
        group: "Spirit & +Skill Levels",
        label: "+40+ Spirit",
        token: "\\+[4-9]\\d to spirit",
        default_state: TriModState::IncludeAny,
        detail: "High +40 to +99 Spirit rolls.",
    },
    StaticRegexModOption {
        id: "vg-lvl-all",
        tab: RegexToolTab::VendorAndGear,
        group: "Spirit & +Skill Levels",
        label: "+Level of All Skills",
        token: "vel of all",
        default_state: TriModState::IncludeAny,
        detail: "Matches +1 to +7 Level of All Spell/Projectile/Melee/Minion Skills.",
    },
    StaticRegexModOption {
        id: "vg-lvl-spell",
        tab: RegexToolTab::VendorAndGear,
        group: "Spirit & +Skill Levels",
        label: "+Spell Skill Levels",
        token: "all spell",
        default_state: TriModState::IncludeAny,
        detail: "+Level of all Spell Skills (Wand/Staff/Focus/Amulet).",
    },
    StaticRegexModOption {
        id: "vg-lvl-proj",
        tab: RegexToolTab::VendorAndGear,
        group: "Spirit & +Skill Levels",
        label: "+Projectile Skill Levels",
        token: "all proj",
        default_state: TriModState::IncludeAny,
        detail: "+Level of all Projectile Skills (Bow/Quiver/Amulet).",
    },
    StaticRegexModOption {
        id: "vg-lvl-melee",
        tab: RegexToolTab::VendorAndGear,
        group: "Spirit & +Skill Levels",
        label: "+Melee Skill Levels",
        token: "all mel",
        default_state: TriModState::IncludeAny,
        detail: "+Level of all Melee Skills (Quarterstaff/Mace/Gloves/Amulet).",
    },
    StaticRegexModOption {
        id: "vg-lvl-minion",
        tab: RegexToolTab::VendorAndGear,
        group: "Spirit & +Skill Levels",
        label: "+Minion Skill Levels",
        token: "all min",
        default_state: TriModState::IncludeAny,
        detail: "+Level of all Minion Skills (Sceptre/Helmet/Amulet).",
    },
    StaticRegexModOption {
        id: "vg-salvage-2s",
        tab: RegexToolTab::VendorAndGear,
        group: "Salvage & Chancing Bases",
        label: "2+ Augment Sockets",
        token: "sockets: s s",
        default_state: TriModState::IncludeAny,
        detail: "2-socket vendor/stash items for high Artificer's Shard salvage.",
    },
    StaticRegexModOption {
        id: "vg-salvage-q10",
        tab: RegexToolTab::VendorAndGear,
        group: "Salvage & Chancing Bases",
        label: "Quality +10%+",
        token: "quality: \\+[12]\\d",
        default_state: TriModState::IncludeAny,
        detail: "Superior +10% to +20% Quality salvage fuel.",
    },
    StaticRegexModOption {
        id: "vg-chance-bases",
        tab: RegexToolTab::VendorAndGear,
        group: "Salvage & Chancing Bases",
        label: "Chase Chancing Bases",
        token: "stellar am|heavy be|utility be",
        default_state: TriModState::IncludeAny,
        detail: "Stellar Amulet (Astramentis), Heavy Belt (Headhunter) & Utility Belt.",
    },

    // ── 3. PRECURSOR TABLETS (Bases + High-Roll Atlas Juice) ──
    StaticRegexModOption {
        id: "pt-base-breach",
        tab: RegexToolTab::PrecursorTablets,
        group: "Tablet Bases",
        label: "Breach Tablet",
        token: "breach tab",
        default_state: TriModState::IncludeAny,
        detail: "Breach Precursor Tablet base.",
    },
    StaticRegexModOption {
        id: "pt-base-ritual",
        tab: RegexToolTab::PrecursorTablets,
        group: "Tablet Bases",
        label: "Ritual Tablet",
        token: "ritual tab",
        default_state: TriModState::IncludeAny,
        detail: "Ritual Precursor Tablet base.",
    },
    StaticRegexModOption {
        id: "pt-base-delirium",
        tab: RegexToolTab::PrecursorTablets,
        group: "Tablet Bases",
        label: "Delirium Tablet",
        token: "delirium tab",
        default_state: TriModState::IncludeAny,
        detail: "Delirium Precursor Tablet base.",
    },
    StaticRegexModOption {
        id: "pt-base-expedition",
        tab: RegexToolTab::PrecursorTablets,
        group: "Tablet Bases",
        label: "Expedition Tablet",
        token: "expedition tab",
        default_state: TriModState::IncludeAny,
        detail: "Expedition Precursor Tablet base.",
    },
    StaticRegexModOption {
        id: "pt-base-overseer",
        tab: RegexToolTab::PrecursorTablets,
        group: "Tablet Bases",
        label: "Overseer Tablet",
        token: "overseer tab",
        default_state: TriModState::IncludeAny,
        detail: "Map Boss Overseer Precursor Tablet base.",
    },
    StaticRegexModOption {
        id: "pt-base-irradiated",
        tab: RegexToolTab::PrecursorTablets,
        group: "Tablet Bases",
        label: "Irradiated Tablet",
        token: "irradiated tab",
        default_state: TriModState::IncludeAny,
        detail: "+1 Monster Level Irradiated Precursor Tablet base.",
    },
    StaticRegexModOption {
        id: "pt-mod-pack",
        tab: RegexToolTab::PrecursorTablets,
        group: "High-Roll Tablet Mods",
        label: "Pack Size 5–7%",
        token: "[5-7]% i.*pack",
        default_state: TriModState::IncludeAny,
        detail: "Top-roll 5% to 7% increased Pack Size in Radiated Maps.",
    },
    StaticRegexModOption {
        id: "pt-mod-rare",
        tab: RegexToolTab::PrecursorTablets,
        group: "High-Roll Tablet Mods",
        label: "Rare Mobs 25%+",
        token: "(2[5-9]|[3-9]\\d)% i.*rare mo",
        default_state: TriModState::IncludeAny,
        detail: "25%+ increased Rare Monsters in Radiated Maps.",
    },
    StaticRegexModOption {
        id: "pt-mod-quant",
        tab: RegexToolTab::PrecursorTablets,
        group: "High-Roll Tablet Mods",
        label: "Waystone / Item Quant",
        token: "quant.*it|wayst.*f",
        default_state: TriModState::IncludeAny,
        detail: "Increased Quantity of Items or Waystones found.",
    },
    StaticRegexModOption {
        id: "pt-mod-breach-extra",
        tab: RegexToolTab::PrecursorTablets,
        group: "High-Roll Tablet Mods",
        label: "Add. Breach / Splinters",
        token: "additional br|breach sp",
        default_state: TriModState::IncludeAny,
        detail: "Chance for Additional Breaches or increased Breach Splinters.",
    },
    StaticRegexModOption {
        id: "pt-mod-ritual-reroll",
        tab: RegexToolTab::PrecursorTablets,
        group: "High-Roll Tablet Mods",
        label: "Reroll Favours / Tribute",
        token: "reroll|tribute|defer",
        default_state: TriModState::IncludeAny,
        detail: "Reduced Ritual Reroll/Deferral cost or increased Tribute.",
    },
    StaticRegexModOption {
        id: "pt-mod-delirium-fog",
        tab: RegexToolTab::PrecursorTablets,
        group: "High-Roll Tablet Mods",
        label: "Delirium Fog / Rewards",
        token: "fog|delirium rew",
        default_state: TriModState::IncludeAny,
        detail: "Slower Delirium Fog dissipation or faster Reward progress.",
    },

    // ── 4. SEKHEMAS RELICS (Honour Res, Merchant +Choices, Move Speed, Water) ──
    StaticRegexModOption {
        id: "sr-honour-res",
        tab: RegexToolTab::SekhemasRelics,
        group: "Honour & Survival",
        label: "Honour Resistance",
        token: "to honour res",
        default_state: TriModState::IncludeAny,
        detail: "+% to Honour Resistance (cap 75% first!).",
    },
    StaticRegexModOption {
        id: "sr-max-honour-res",
        tab: RegexToolTab::SekhemasRelics,
        group: "Honour & Survival",
        label: "+Max Honour Res",
        token: "max.*honour res",
        default_state: TriModState::IncludeAny,
        detail: "+% to Maximum Honour Resistance.",
    },
    StaticRegexModOption {
        id: "sr-max-honour",
        tab: RegexToolTab::SekhemasRelics,
        group: "Honour & Survival",
        label: "Maximum Honour",
        token: "maximum hon",
        default_state: TriModState::IncludeAny,
        detail: "% increased Maximum Honour.",
    },
    StaticRegexModOption {
        id: "sr-merch-choices",
        tab: RegexToolTab::SekhemasRelics,
        group: "Merchant, Speed & Rooms",
        label: "Merchant +Choices",
        token: "additional ch",
        default_state: TriModState::IncludeAny,
        detail: "Balbala Merchant offers +2/+3 additional Boon Choices (#1 BiS!).",
    },
    StaticRegexModOption {
        id: "sr-merch-prices",
        tab: RegexToolTab::SekhemasRelics,
        group: "Merchant, Speed & Rooms",
        label: "Reduced Merchant Prices",
        token: "reduced pr",
        default_state: TriModState::IncludeAny,
        detail: "Merchant Sacred Water prices reduced.",
    },
    StaticRegexModOption {
        id: "sr-move-speed",
        tab: RegexToolTab::SekhemasRelics,
        group: "Merchant, Speed & Rooms",
        label: "7–10% Move Speed",
        token: "([7-9]|10)% i.*mov",
        default_state: TriModState::IncludeAny,
        detail: "7% to 10% increased Movement Speed (crucial for Zarokh Hourglasses!).",
    },
    StaticRegexModOption {
        id: "sr-sacred-water",
        tab: RegexToolTab::SekhemasRelics,
        group: "Merchant, Speed & Rooms",
        label: "Sacred Water",
        token: "sacred wa",
        default_state: TriModState::IncludeAny,
        detail: "Gain Sacred Water at Trial start or per Room.",
    },
    StaticRegexModOption {
        id: "sr-rooms-revealed",
        tab: RegexToolTab::SekhemasRelics,
        group: "Merchant, Speed & Rooms",
        label: "Rooms Revealed",
        token: "room.*rev",
        default_state: TriModState::IncludeAny,
        detail: "Additional Trial Map Rooms are Revealed.",
    },
    StaticRegexModOption {
        id: "sr-relic-quant",
        tab: RegexToolTab::SekhemasRelics,
        group: "Merchant, Speed & Rooms",
        label: "Relic Drop Quantity",
        token: "relics dr",
        default_state: TriModState::IncludeAny,
        detail: "Increased quantity of Relics dropped by Zarokh (+Unique Relic chance!).",
    },

    // ── 5. EXPEDITION (Immunity Excluder + Logbook/Remnant Juice + Vendor Sniper) ──
    StaticRegexModOption {
        id: "ex-imm-fire",
        tab: RegexToolTab::Expedition,
        group: "Elemental Immunity Excluder",
        label: "Immune to Fire",
        token: "immune to fire",
        default_state: TriModState::Exclude,
        detail: "Exclude Remnants making monsters Immune to Fire Damage.",
    },
    StaticRegexModOption {
        id: "ex-imm-cold",
        tab: RegexToolTab::Expedition,
        group: "Elemental Immunity Excluder",
        label: "Immune to Cold",
        token: "immune to cold",
        default_state: TriModState::Exclude,
        detail: "Exclude Remnants making monsters Immune to Cold Damage.",
    },
    StaticRegexModOption {
        id: "ex-imm-light",
        tab: RegexToolTab::Expedition,
        group: "Elemental Immunity Excluder",
        label: "Immune to Lightning",
        token: "immune to light",
        default_state: TriModState::Exclude,
        detail: "Exclude Remnants making monsters Immune to Lightning Damage.",
    },
    StaticRegexModOption {
        id: "ex-imm-phys",
        tab: RegexToolTab::Expedition,
        group: "Elemental Immunity Excluder",
        label: "Immune to Physical",
        token: "immune to phys",
        default_state: TriModState::Exclude,
        detail: "Exclude Remnants making monsters Immune to Physical Damage.",
    },
    StaticRegexModOption {
        id: "ex-imm-chaos",
        tab: RegexToolTab::Expedition,
        group: "Elemental Immunity Excluder",
        label: "Immune to Chaos",
        token: "immune to chaos",
        default_state: TriModState::Exclude,
        detail: "Exclude Remnants making monsters Immune to Chaos Damage.",
    },
    StaticRegexModOption {
        id: "ex-imm-crit",
        tab: RegexToolTab::Expedition,
        group: "Elemental Immunity Excluder",
        label: "Cannot Be Crit",
        token: "critical hits",
        default_state: TriModState::Exclude,
        detail: "Exclude Remnants preventing monsters from taking Critical Hits.",
    },
    StaticRegexModOption {
        id: "ex-runic-mobs",
        tab: RegexToolTab::Expedition,
        group: "Logbook & Vendor Juice",
        label: "Runic Monsters",
        token: "runic m",
        default_state: TriModState::IncludeAny,
        detail: "Increased Runic Monster Markers or Duplicated Runic Monsters.",
    },
    StaticRegexModOption {
        id: "ex-logbooks",
        tab: RegexToolTab::Expedition,
        group: "Logbook & Vendor Juice",
        label: "Logbook Quantity",
        token: "logb",
        default_state: TriModState::IncludeAny,
        detail: "Increased Expedition Logbooks dropped by Runic Monsters.",
    },
    StaticRegexModOption {
        id: "ex-artifacts",
        tab: RegexToolTab::Expedition,
        group: "Logbook & Vendor Juice",
        label: "Artifact Quantity",
        token: "artif",
        default_state: TriModState::IncludeAny,
        detail: "Increased Quantity of Expedition Artifacts.",
    },
    StaticRegexModOption {
        id: "ex-knights-sun",
        tab: RegexToolTab::Expedition,
        group: "Logbook & Vendor Juice",
        label: "Knights of the Sun (Olroth)",
        token: "knights of the sun|olroth",
        default_state: TriModState::IncludeAny,
        detail: "Logbook site containing Knights of the Sun & Olroth boss tomb!",
    },
    StaticRegexModOption {
        id: "ex-vendor-sniper",
        tab: RegexToolTab::Expedition,
        group: "Logbook & Vendor Juice",
        label: "Gwennen/Rog Top Bases",
        token: "stellar am|heavy be|grand reg|dualstring",
        default_state: TriModState::IncludeAny,
        detail: "Snipes S-tier Chancing & Crafting bases in Expedition vendor windows.",
    },
];

#[allow(dead_code)]
pub fn all_regex_mod_options() -> &'static [StaticRegexModOption] {
    STATIC_REGEX_MOD_OPTIONS
}

#[allow(dead_code)]
pub fn regex_mod_options_for_tab(tab: RegexToolTab) -> Vec<&'static StaticRegexModOption> {
    STATIC_REGEX_MOD_OPTIONS
        .iter()
        .filter(|m| m.tab == tab)
        .collect()
}

#[allow(dead_code)]
pub fn lookup_regex_mod_option(id: &str) -> Option<&'static StaticRegexModOption> {
    STATIC_REGEX_MOD_OPTIONS
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(id.trim()))
}

/// Returns the curated Waystone deadly-mod exclusion IDs for a [`WaystoneBuildArchetype`]
/// (e.g. `ChaosInoculation` never wastes regex budget excluding `Extra Chaos Damage`!).
#[allow(dead_code)]
pub fn archetype_waystone_danger_mod_ids(
    archetype: WaystoneBuildArchetype,
) -> &'static [&'static str] {
    match archetype {
        WaystoneBuildArchetype::GeneralHardcore => &[
            "ws-avoid-max-res",
            "ws-avoid-penetr",
            "ws-avoid-ele-weak",
            "ws-avoid-extra-chaos",
            "ws-avoid-crit",
            "ws-avoid-recov",
        ],
        WaystoneBuildArchetype::ChaosInoculation => &[
            "ws-avoid-max-res",
            "ws-avoid-penetr",
            "ws-avoid-no-regen",
            "ws-avoid-recov",
            "ws-avoid-stun",
        ],
        WaystoneBuildArchetype::BloodMageLifeCost => &[
            "ws-avoid-no-leech",
            "ws-avoid-no-regen",
            "ws-avoid-recov",
            "ws-avoid-max-res",
            "ws-avoid-corr-blood",
        ],
        WaystoneBuildArchetype::ArmourMelee => &[
            "ws-avoid-armour-break",
            "ws-avoid-max-res",
            "ws-avoid-penetr",
            "ws-avoid-crit",
            "ws-avoid-temp",
        ],
        WaystoneBuildArchetype::EvasionEsCaster => &[
            "ws-avoid-stun",
            "ws-avoid-proj",
            "ws-avoid-max-res",
            "ws-avoid-penetr",
            "ws-avoid-no-regen",
        ],
        WaystoneBuildArchetype::ArchmageMindOverMatter => &[
            "ws-avoid-no-regen",
            "ws-avoid-recov",
            "ws-avoid-no-leech",
            "ws-avoid-max-res",
            "ws-avoid-penetr",
        ],
    }
}

/// User-saved custom regex preset (syncable between `Database -> Regex` and `Dungeons -> Live Run`).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedRegexPreset {
    pub name: String,
    pub tab: RegexToolTab,
    pub chunks: Vec<String>,
}

/// Stateful pure-Rust 5-mode Regex Builder (`< 20 µs` compilation, zero allocations when idle).
#[allow(dead_code)]
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RegexBuilderState {
    pub active_tab: RegexToolTab,
    pub mod_states: std::collections::BTreeMap<String, TriModState>,
    pub min_waystone_tier: Option<u32>,
    pub custom_include: String,
    pub custom_exclude: String,
    pub saved_presets: Vec<SavedRegexPreset>,
}

#[allow(dead_code)]
impl RegexBuilderState {
    pub fn state_for(&self, mod_id: &str) -> TriModState {
        self.mod_states
            .get(mod_id)
            .copied()
            .unwrap_or(TriModState::Off)
    }

    pub fn set_mod_state(&mut self, mod_id: &str, state: TriModState) {
        if state == TriModState::Off {
            self.mod_states.remove(mod_id);
        } else {
            self.mod_states.insert(mod_id.to_string(), state);
        }
    }

    pub fn toggle_mod(&mut self, mod_id: &str) -> TriModState {
        let default_on = lookup_regex_mod_option(mod_id)
            .map(|m| m.default_state)
            .unwrap_or(TriModState::IncludeAny);
        let next = self.state_for(mod_id).cycle_for_default(default_on);
        self.set_mod_state(mod_id, next);
        next
    }

    pub fn clear_active_tab(&mut self) {
        let tab = self.active_tab;
        for opt in STATIC_REGEX_MOD_OPTIONS.iter().filter(|m| m.tab == tab) {
            self.mod_states.remove(opt.id);
        }
        if tab == RegexToolTab::Waystones {
            self.min_waystone_tier = None;
        }
    }

    pub fn clear_all(&mut self) {
        self.mod_states.clear();
        self.min_waystone_tier = None;
        self.custom_include.clear();
        self.custom_exclude.clear();
    }

    /// 1-click prefill of `Waystones` exclusions tailored to `archetype`.
    pub fn apply_archetype_prefill(&mut self, archetype: WaystoneBuildArchetype) {
        self.active_tab = RegexToolTab::Waystones;
        for opt in STATIC_REGEX_MOD_OPTIONS
            .iter()
            .filter(|m| m.tab == RegexToolTab::Waystones && m.default_state == TriModState::Exclude)
        {
            self.mod_states.remove(opt.id);
        }
        for &id in archetype_waystone_danger_mod_ids(archetype) {
            self.mod_states.insert(id.to_string(), TriModState::Exclude);
        }
    }

    /// Compiles the active tab's selections + custom tokens into a [`StashRegexSpec`].
    pub fn to_spec_for_tab(&self, tab: RegexToolTab) -> StashRegexSpec {
        let mut include_any = Vec::new();
        let mut include_all = Vec::new();
        let mut exclude_any = Vec::new();

        for opt in STATIC_REGEX_MOD_OPTIONS.iter().filter(|m| m.tab == tab) {
            match self.state_for(opt.id) {
                TriModState::Off => {}
                TriModState::IncludeAny => include_any.push(opt.token.to_string()),
                TriModState::IncludeAll => include_all.push(opt.token.to_string()),
                TriModState::Exclude => exclude_any.push(opt.token.to_string()),
            }
        }
        for tok in self
            .custom_include
            .split(['|', ','])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            include_any.push(tok.to_string());
        }
        for tok in self
            .custom_exclude
            .split(['|', ','])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            exclude_any.push(tok.to_string());
        }

        StashRegexSpec {
            include_any,
            include_all,
            exclude_any,
            min_waystone_tier: if tab == RegexToolTab::Waystones {
                self.min_waystone_tier
            } else {
                None
            },
            max_chars: POE2_STASH_REGEX_MAX_CHARS,
        }
    }

    pub fn build(&self) -> StashRegexResult {
        build_poe2_stash_regex(&self.to_spec_for_tab(self.active_tab))
    }

    pub fn save_current_preset(&mut self, name: &str) -> Option<SavedRegexPreset> {
        let clean = name.trim();
        if clean.is_empty() {
            return None;
        }
        let built = self.build();
        if built.chunks.is_empty() {
            return None;
        }
        let preset = SavedRegexPreset {
            name: clean.to_string(),
            tab: self.active_tab,
            chunks: built.chunks,
        };
        if let Some(existing) = self
            .saved_presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(clean))
        {
            *existing = preset.clone();
        } else {
            self.saved_presets.push(preset.clone());
        }
        Some(preset)
    }

    pub fn remove_preset(&mut self, idx: usize) -> bool {
        if idx < self.saved_presets.len() {
            self.saved_presets.remove(idx);
            true
        } else {
            false
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StashRegexPreset {
    VendorBootsMoveSpeed10,
    VendorBootsMoveSpeed20,
    VendorPlusSkillLevels,
    VendorSpiritGear,
    SalvageFuelSocketsOrQuality,
    SafeHcWaystones,
    SafeJuicedWaystones,
    HighValuePrecursorTablets,
    BisSekhemasRelics,
    ValuableJewels,
}

#[allow(dead_code)]
impl StashRegexPreset {
    pub const ALL: &'static [StashRegexPreset] = &[
        StashRegexPreset::VendorBootsMoveSpeed10,
        StashRegexPreset::VendorBootsMoveSpeed20,
        StashRegexPreset::VendorPlusSkillLevels,
        StashRegexPreset::VendorSpiritGear,
        StashRegexPreset::SalvageFuelSocketsOrQuality,
        StashRegexPreset::SafeHcWaystones,
        StashRegexPreset::SafeJuicedWaystones,
        StashRegexPreset::HighValuePrecursorTablets,
        StashRegexPreset::BisSekhemasRelics,
        StashRegexPreset::ValuableJewels,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            StashRegexPreset::VendorBootsMoveSpeed10 => "Boots: 10–35% Move Speed",
            StashRegexPreset::VendorBootsMoveSpeed20 => "Boots: 20%+ Move Speed",
            StashRegexPreset::VendorPlusSkillLevels => "Gear: +Level of All Skills",
            StashRegexPreset::VendorSpiritGear => "Gear: +Spirit",
            StashRegexPreset::SalvageFuelSocketsOrQuality => "Salvage Bench: Sockets & Quality",
            StashRegexPreset::SafeHcWaystones => "Waystones: HC Safe (No Rip Mods)",
            StashRegexPreset::SafeJuicedWaystones => "Waystones: Safe + High Juice",
            StashRegexPreset::HighValuePrecursorTablets => "Tablets: Breach/Delirium/Ritual",
            StashRegexPreset::BisSekhemasRelics => "Relics: Honour Res & Merchant",
            StashRegexPreset::ValuableJewels => "Jewels: Crit / Speed / ES / Spirit",
        }
    }

    pub fn regex(self) -> String {
        match self {
            StashRegexPreset::VendorBootsMoveSpeed10 => "\"[1-3]\\d% i.*mov\"".to_string(),
            StashRegexPreset::VendorBootsMoveSpeed20 => "\"(2[05]|3[05])% i.*mov\"".to_string(),
            StashRegexPreset::VendorPlusSkillLevels => "\"\\+\\d to level of all\"".to_string(),
            StashRegexPreset::VendorSpiritGear => "\"\\+\\d+ to spirit\"".to_string(),
            StashRegexPreset::SalvageFuelSocketsOrQuality => "\"sockets: s|quality: \\+\"".to_string(),
            StashRegexPreset::SafeHcWaystones => {
                crate::map_check::build_safe_waystone_regex(&std::collections::BTreeMap::new(), false)
            }
            StashRegexPreset::SafeJuicedWaystones => {
                let spec = StashRegexSpec {
                    include_any: vec![
                        "pack size: \\+[2-9]\\d".to_string(),
                        "waystone drop.*\\+[1-9]\\d\\d".to_string(),
                    ],
                    exclude_any: vec![
                        "maximum player resistances".to_string(),
                        "penetrate".to_string(),
                        "less recovery rate".to_string(),
                        "cannot regenerate".to_string(),
                        "cannot leech".to_string(),
                        "extra chaos damage".to_string(),
                        "critical hit chance".to_string(),
                        "elemental weakness".to_string(),
                    ],
                    ..Default::default()
                };
                build_poe2_stash_regex(&spec).regex
            }
            StashRegexPreset::HighValuePrecursorTablets => {
                "\"breach|delirium|ritual|expedition|irradiated\" \"rare monsters|pack size|additional|splinter\""
                    .to_string()
            }
            StashRegexPreset::BisSekhemasRelics => {
                "\"honour res|maximum honour|merchant|sacred water|movement speed\"".to_string()
            }
            StashRegexPreset::ValuableJewels => {
                "\"critical|attack speed|cast speed|maximum energy|rage|spirit|ailment\"".to_string()
            }
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct StashRegexSpec {
    pub include_any: Vec<String>,
    pub include_all: Vec<String>,
    pub exclude_any: Vec<String>,
    pub min_waystone_tier: Option<u32>,
    pub max_chars: usize,
}

impl Default for StashRegexSpec {
    fn default() -> Self {
        Self {
            include_any: Vec::new(),
            include_all: Vec::new(),
            exclude_any: Vec::new(),
            min_waystone_tier: None,
            max_chars: POE2_STASH_REGEX_MAX_CHARS,
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashRegexResult {
    pub regex: String,
    pub char_len: usize,
    pub truncated: bool,
    pub chunks: Vec<String>,
}

fn compact_poe2_regex_token(raw: &str) -> String {
    let low = raw.trim().to_ascii_lowercase();
    if low.is_empty() {
        return String::new();
    }
    match low.as_str() {
        "movement speed" | "ms" => "i.*mov.*spe".to_string(),
        "spirit" => "\\+\\d+ to spirit".to_string(),
        "maximum life" | "life" => "m lif".to_string(),
        "maximum mana" | "mana" => "m man".to_string(),
        "energy shield" | "es" => "gy sh".to_string(),
        "fire resistance" | "fire res" => "fire res".to_string(),
        "cold resistance" | "cold res" => "cold res".to_string(),
        "lightning resistance" | "lightning res" => "light.*res".to_string(),
        "chaos resistance" | "chaos res" => "chaos res".to_string(),
        "all elemental resistances" | "ele res" | "all res" => "all ele.*res".to_string(),
        "rarity of items" | "iir" | "mf" => "rar.*item".to_string(),
        "attack speed" | "ias" => "att.*spe".to_string(),
        "cast speed" | "fcr" => "cast spe".to_string(),
        "critical hit chance" => "crit.*hit".to_string(),
        "critical damage bonus" => "crit.*bon".to_string(),
        "skill levels" | "+gem levels" | "gem levels" => "vel of all".to_string(),
        "sockets" => "sockets: s".to_string(),
        "quality" => "quality: \\+".to_string(),
        "maximum player resistances" | "-max res" => "max.*res".to_string(),
        "elemental weakness" => "ele.*weak".to_string(),
        "penetrate" | "penetration" => "penetr".to_string(),
        "less recovery rate" => "recov".to_string(),
        "cannot regenerate" | "no regen" => "regen".to_string(),
        "cannot leech" | "no leech" => "leech".to_string(),
        "extra chaos damage" => "extra ch".to_string(),
        "temporal chains" => "temp.*ch".to_string(),
        "corrupted blood" => "corr.*bl".to_string(),
        "stun buildup" => "stun b".to_string(),
        other => other.replace('"', ""),
    }
}

fn format_waystone_tier_regex(min_tier: u32) -> Option<String> {
    let t = min_tier.clamp(1, 16);
    let pat = match t {
        1 => return None,
        16 => "tier: 16".to_string(),
        15 => "tier: 1[56]".to_string(),
        10..=14 => format!("tier: 1[{}-6]", t - 10),
        2..=9 => format!("tier: ([{t}-9]|1\\d)"),
        _ => return None,
    };
    Some(format!("\"{pat}\""))
}

fn clamp_single_regex_token(tok: &str, max_inner_len: usize) -> (String, bool) {
    if max_inner_len == 0 {
        return (String::new(), !tok.is_empty());
    }
    let count = tok.chars().count();
    if count <= max_inner_len {
        return (tok.to_string(), false);
    }
    // Avoid ending on a dangling escape backslash `\` when clamping an extreme custom token
    let mut out: String = tok.chars().take(max_inner_len).collect();
    if out.ends_with('\\') {
        out.pop();
    }
    (out, true)
}

fn partition_or_tokens_into_clauses(
    tokens: &[String],
    negated: bool,
    max_clause_len: usize,
) -> (Vec<String>, bool) {
    let wrap_overhead = if negated { 3usize } else { 2usize }; // `!"..."` vs `"..."`
    let max_inner = max_clause_len.saturating_sub(wrap_overhead);
    let mut clauses = Vec::new();
    let mut cur = String::new();
    let mut cur_chars = 0usize;
    let mut any_clamped = false;

    for raw_tok in tokens {
        if raw_tok.is_empty() {
            continue;
        }
        let (tok, clamped) = clamp_single_regex_token(raw_tok, max_inner);
        if clamped {
            any_clamped = true;
        }
        if tok.is_empty() {
            continue;
        }
        let t_len = tok.chars().count();
        let needed = if cur.is_empty() { t_len } else { t_len + 1 };
        if !cur.is_empty() && cur_chars + needed > max_inner {
            clauses.push(if negated {
                format!("!\"{cur}\"")
            } else {
                format!("\"{cur}\"")
            });
            cur.clear();
            cur_chars = 0;
        }
        if !cur.is_empty() {
            cur.push('|');
            cur_chars += 1;
        }
        cur.push_str(&tok);
        cur_chars += t_len;
    }

    if !cur.is_empty() {
        clauses.push(if negated {
            format!("!\"{cur}\"")
        } else {
            format!("\"{cur}\"")
        });
    }
    (clauses, any_clamped)
}

/// Build a guaranteed `<= 248`-char PoE2 Stash / Vendor / Waystone / Tablet / Relic regex with
/// balanced quotes (never emitting a broken 251-char unclosed quote!), while cleanly partitioning
/// any overflow past `248` chars into balanced-quote `chunks: Vec<String>` so zero selected
/// modifiers are ever silently lost.
pub fn build_poe2_stash_regex(spec: &StashRegexSpec) -> StashRegexResult {
    let cap = spec.max_chars.clamp(24, POE2_STASH_REGEX_MAX_CHARS);
    let tier_clause = spec.min_waystone_tier.and_then(format_waystone_tier_regex);

    let mut mandatory_clauses: Vec<String> = Vec::new();
    if let Some(ref tc) = tier_clause {
        mandatory_clauses.push(tc.clone());
    }
    let mut token_clamped = false;
    for req in &spec.include_all {
        let tok = compact_poe2_regex_token(req);
        if !tok.is_empty() {
            let (clean, clamped) = clamp_single_regex_token(&tok, cap.saturating_sub(2));
            if clamped {
                token_clamped = true;
            }
            if !clean.is_empty() {
                mandatory_clauses.push(format!("\"{clean}\""));
            }
        }
    }

    let inc_tokens: Vec<String> = spec
        .include_any
        .iter()
        .map(|s| compact_poe2_regex_token(s))
        .filter(|s| !s.is_empty())
        .fold(Vec::new(), |mut acc, t| {
            if !acc.contains(&t) {
                acc.push(t);
            }
            acc
        });

    let exc_tokens: Vec<String> = spec
        .exclude_any
        .iter()
        .map(|s| compact_poe2_regex_token(s))
        .filter(|s| !s.is_empty())
        .fold(Vec::new(), |mut acc, t| {
            if !acc.contains(&t) {
                acc.push(t);
            }
            acc
        });

    // Build Chunk 1 (`regex`) greedily up to `cap`, tracking exact remaining tokens for Chunks 2..N!
    let mut chunk1_clauses: Vec<String> = Vec::new();
    let mut used_chars = 0usize;
    let mut overflow_mandatory: Vec<String> = Vec::new();

    let try_push_clause = |clause: String, clauses: &mut Vec<String>, used: &mut usize| -> bool {
        let sep = usize::from(!clauses.is_empty());
        let c_len = clause.chars().count();
        if *used + sep + c_len <= cap {
            *used += sep + c_len;
            clauses.push(clause);
            true
        } else {
            false
        }
    };

    for mc in mandatory_clauses {
        if !try_push_clause(mc.clone(), &mut chunk1_clauses, &mut used_chars) {
            overflow_mandatory.push(mc);
        }
    }

    // Reserve budget for first exclusion block if both include_any and exclude_any are requested
    let exc_reserve = if !exc_tokens.is_empty() && !inc_tokens.is_empty() {
        (cap / 2).min(116)
    } else {
        0
    };

    let mut remaining_inc: Vec<String> = Vec::new();
    if !inc_tokens.is_empty() {
        let sep = usize::from(!chunk1_clauses.is_empty());
        let inc_cap = cap.saturating_sub(used_chars + sep + exc_reserve);
        let mut inner = String::new();
        for tok in &inc_tokens {
            let add = if inner.is_empty() {
                tok.chars().count()
            } else {
                tok.chars().count() + 1
            };
            if inc_cap >= 3 && inner.chars().count() + add + 2 <= inc_cap {
                if !inner.is_empty() {
                    inner.push('|');
                }
                inner.push_str(tok);
            } else {
                remaining_inc.push(tok.clone());
            }
        }
        if !inner.is_empty() {
            let _ = try_push_clause(format!("\"{inner}\""), &mut chunk1_clauses, &mut used_chars);
        }
    }

    let mut remaining_exc: Vec<String> = Vec::new();
    if !exc_tokens.is_empty() {
        let sep = usize::from(!chunk1_clauses.is_empty());
        let exc_cap = cap.saturating_sub(used_chars + sep);
        let mut inner = String::new();
        for tok in &exc_tokens {
            let add = if inner.is_empty() {
                tok.chars().count()
            } else {
                tok.chars().count() + 1
            };
            if exc_cap >= 4 && inner.chars().count() + add + 3 <= exc_cap {
                if !inner.is_empty() {
                    inner.push('|');
                }
                inner.push_str(tok);
            } else {
                remaining_exc.push(tok.clone());
            }
        }
        if !inner.is_empty() {
            let _ = try_push_clause(format!("!\"{inner}\""), &mut chunk1_clauses, &mut used_chars);
        }
    }

    let mut chunks: Vec<String> = Vec::new();
    if !chunk1_clauses.is_empty() {
        chunks.push(chunk1_clauses.join(" "));
    }

    // Partition ALL overflow mandatory, include_any, and exclude_any clauses across Chunks 2..N (`<= cap` each!)
    let mut overflow_clauses: Vec<String> = overflow_mandatory;
    // Keep Waystone tier prefix available for overflow include chunks when space permits
    let tier_prefix = tier_clause.filter(|tc| tc.chars().count() + 12 <= cap);
    let max_with_tier = tier_prefix
        .as_ref()
        .map(|tc| cap.saturating_sub(tc.chars().count() + 1))
        .unwrap_or(cap);

    if !remaining_inc.is_empty() {
        let (inc_clauses, cl) =
            partition_or_tokens_into_clauses(&remaining_inc, false, max_with_tier);
        if cl {
            token_clamped = true;
        }
        for ic in inc_clauses {
            if let Some(tc) = tier_prefix
                .as_ref()
                .filter(|tc| tc.chars().count() + 1 + ic.chars().count() <= cap)
            {
                overflow_clauses.push(format!("{tc} {ic}"));
                continue;
            }
            overflow_clauses.push(ic);
        }
    }
    if !remaining_exc.is_empty() {
        let (exc_clauses, cl) = partition_or_tokens_into_clauses(&remaining_exc, true, cap);
        if cl {
            token_clamped = true;
        }
        overflow_clauses.extend(exc_clauses);
    }

    let mut cur_chunk_clauses: Vec<String> = Vec::new();
    let mut cur_len = 0usize;
    for oc in overflow_clauses {
        let sep = usize::from(!cur_chunk_clauses.is_empty());
        let oc_len = oc.chars().count();
        if !cur_chunk_clauses.is_empty() && cur_len + sep + oc_len > cap {
            chunks.push(cur_chunk_clauses.join(" "));
            cur_chunk_clauses.clear();
            cur_len = 0;
        }
        let sep2 = usize::from(!cur_chunk_clauses.is_empty());
        if cur_len + sep2 + oc_len <= cap {
            cur_len += sep2 + oc_len;
            cur_chunk_clauses.push(oc);
        }
    }
    if !cur_chunk_clauses.is_empty() {
        chunks.push(cur_chunk_clauses.join(" "));
    }

    let regex = chunks.first().cloned().unwrap_or_default();
    let char_len = regex.chars().count();
    let truncated = chunks.len() > 1 || token_clamped;

    StashRegexResult {
        regex,
        char_len,
        truncated,
        chunks,
    }
}

/// Generate a clean 1-click PoE2 stash search filter for any inspected [`WikiDbEntry`].
#[allow(dead_code)]
pub fn build_stash_regex_for_entry(entry: &WikiDbEntry) -> String {
    let clean_name = entry.name.split('(').next().unwrap_or(&entry.name).trim();
    let mut parts: Vec<String> = vec![clean_name.to_ascii_lowercase().replace('"', "")];
    if entry.entry_kind == DbEntryKind::Unique {
        if let Some(ref base) = entry.base_item {
            let b = base.trim().to_ascii_lowercase().replace('"', "");
            if !b.is_empty() && b != parts[0] && parts[0].len() + b.len() + 5 <= POE2_STASH_REGEX_MAX_CHARS {
                parts.push(b);
            }
        }
    }
    let joined = parts.join("|");
    let capped: String = joined.chars().take(POE2_STASH_REGEX_MAX_CHARS - 2).collect();
    format!("\"{capped}\"")
}

// ═══════════════════════════════════════════════════════════════════════════════
// LIVE-PRICED PINNACLE BOSS ENTRY COST, ANOINT ADVISOR & META DEMAND ENGINE
// ═══════════════════════════════════════════════════════════════════════════════

/// Key cost line `(key_name, quantity, live_total_ex)`.
#[allow(dead_code)]
pub type PinnacleKeyBreakdownRow = (&'static str, u32, Option<f64>);

/// Live-summed Pinnacle Boss entry cost across 1–3 entry keys (plus optional 300-splinter fallback).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct PinnacleEntryCost {
    pub boss_id: &'static str,
    pub boss_name: &'static str,
    pub short_chip_label: &'static str,
    pub total_ex: f64,
    pub total_div: f64,
    pub key_breakdown: Vec<PinnacleKeyBreakdownRow>,
    pub splinter_alt_ex: Option<f64>,
    pub priced: bool,
    /// Compact badge for Search Home quick-strip chips, e.g. `"Arbiter · 185 ex"` or `"Arbiter"`.
    pub chip_label: String,
    /// Compact price-only tag, e.g. `"185 ex"` or `"1.2 div"`.
    pub short_price_label: String,
    /// Full Boss Inspector banner, e.g. `"Entry: 185 ex (~0.9 div)"`.
    pub summary_label: String,
}

fn format_compact_ex_or_div(ex: f64, div_ex: f64) -> String {
    let div = ex / div_ex.max(20.0);
    if div >= 10.0 {
        format!("{div:.0} div")
    } else if div >= 0.95 {
        let r = (div * 10.0).round() / 10.0;
        if (r - r.round()).abs() < 0.05 {
            format!("{:.0} div", r.round())
        } else {
            format!("{r:.1} div")
        }
    } else if ex >= 10.0 {
        format!("{:.0} ex", ex.round())
    } else if ex >= 1.0 {
        format!("{ex:.1} ex")
    } else {
        format!("{ex:.2} ex")
    }
}

/// Computes the live entry cost of a single [`StaticPinnacleCheatCard`] against `Option<&EconomyDatabase>`.
#[allow(dead_code)]
pub fn compute_pinnacle_card_entry_cost(
    card: &StaticPinnacleCheatCard,
    eco: Option<&crate::trade::EconomyDatabase>,
) -> PinnacleEntryCost {
    let div_ex = eco.map(|e| e.divine_to_exalted.max(20.0)).unwrap_or(200.0);
    let mut key_breakdown = Vec::with_capacity(card.entry_keys.len());
    let mut sum_ex = 0.0_f64;
    let mut matched_keys = 0usize;

    if let Some(db) = eco {
        for &(key_name, qty) in card.entry_keys {
            let unit_div = db
                .lookup_lower(key_name)
                .filter(|it| {
                    it.primary_value_div > 0.0
                        && !it.category.to_ascii_lowercase().contains("unique")
                })
                .map(|it| it.primary_value_div);
            if let Some(d) = unit_div {
                let line_ex = d * div_ex * f64::from(qty.max(1));
                sum_ex += line_ex;
                matched_keys += 1;
                key_breakdown.push((key_name, qty, Some(line_ex)));
            } else {
                key_breakdown.push((key_name, qty, None));
            }
        }
    } else {
        for &(key_name, qty) in card.entry_keys {
            key_breakdown.push((key_name, qty, None));
        }
    }

    let splinter_alt_ex = eco.and_then(|db| {
        let (spl_name, spl_qty) = card.entry_fallback_splinters?;
        let spl_div = db
            .lookup_lower(spl_name)
            .filter(|it| {
                it.primary_value_div > 0.0 && !it.category.to_ascii_lowercase().contains("unique")
            })?
            .primary_value_div;
        Some(spl_div * div_ex * f64::from(spl_qty))
    });

    let all_primary_priced = !card.entry_keys.is_empty() && matched_keys == card.entry_keys.len();
    let (total_ex, priced) = if all_primary_priced {
        (sum_ex, true)
    } else if let Some(spl_ex) = splinter_alt_ex {
        (spl_ex, true)
    } else if matched_keys > 0 {
        (sum_ex, true)
    } else {
        (0.0, false)
    };
    let total_div = if priced { total_ex / div_ex } else { 0.0 };

    let (short_price_label, chip_label, summary_label) = if priced {
        let short_p = format_compact_ex_or_div(total_ex, div_ex);
        let chip = format!("{} · {short_p}", card.short_chip_label);
        let summary = if total_div >= 0.95 {
            format!("Entry: {:.0} ex (~{:.1} div)", total_ex.round(), total_div)
        } else if total_div >= 0.1 {
            format!("Entry: {short_p} (~{total_div:.2} div)")
        } else {
            format!("Entry: {short_p}")
        };
        (short_p, chip, summary)
    } else {
        (
            "—".to_string(),
            card.short_chip_label.to_string(),
            "Entry: Sync Market for live key cost".to_string(),
        )
    };

    PinnacleEntryCost {
        boss_id: card.boss_id,
        boss_name: card.boss_name,
        short_chip_label: card.short_chip_label,
        total_ex,
        total_div,
        key_breakdown,
        splinter_alt_ex,
        priced,
        chip_label,
        short_price_label,
        summary_label,
    }
}

/// Computes live entry key totals across all 7 [`StaticPinnacleCheatCard`] bosses (`< 20 µs`).
#[allow(dead_code)]
pub fn compute_pinnacle_entry_cost(
    eco: &crate::trade::EconomyDatabase,
) -> Vec<PinnacleEntryCost> {
    pinnacle_cheat_cards()
        .iter()
        .map(|card| compute_pinnacle_card_entry_cost(card, Some(eco)))
        .collect()
}

/// Looks up and prices a single Pinnacle Boss entry cost by `boss_id` or display `name`.
#[allow(dead_code)]
pub fn compute_pinnacle_entry_cost_for_boss(
    boss_id_or_name: &str,
    eco: Option<&crate::trade::EconomyDatabase>,
) -> Option<PinnacleEntryCost> {
    let card = lookup_pinnacle_cheat_card(boss_id_or_name)?;
    Some(compute_pinnacle_card_entry_cost(card, eco))
}

fn emotion_candidate_names(emotion_short: &str) -> [&'static str; 2] {
    match emotion_short.trim().to_ascii_lowercase().as_str() {
        "ire" => ["Diluted Liquid Ire", "Distilled Ire"],
        "guilt" => ["Diluted Liquid Guilt", "Distilled Guilt"],
        "greed" => ["Diluted Liquid Greed", "Distilled Greed"],
        "paranoia" => ["Liquid Paranoia", "Distilled Paranoia"],
        "envy" => ["Liquid Envy", "Distilled Envy"],
        "disgust" => ["Liquid Disgust", "Distilled Disgust"],
        "despair" => ["Liquid Despair", "Distilled Despair"],
        "fear" => ["Concentrated Liquid Fear", "Distilled Fear"],
        "suffering" => ["Concentrated Liquid Suffering", "Distilled Suffering"],
        "isolation" => ["Concentrated Liquid Isolation", "Distilled Isolation"],
        _ => ["", ""],
    }
}

fn offline_emotion_baseline_ex(emotion_short: &str) -> f64 {
    match emotion_short.trim().to_ascii_lowercase().as_str() {
        "ire" => 0.5,
        "guilt" => 0.8,
        "greed" => 1.2,
        "paranoia" => 2.0,
        "envy" => 4.0,
        "disgust" => 6.0,
        "despair" => 12.0,
        "fear" => 24.0,
        "suffering" => 65.0,
        "isolation" => 140.0,
        _ => 5.0,
    }
}

/// Resolves the Exalted Orb cost of a single Emotion (`"Fear"`, `"Isolation"`, etc.), supporting
/// both `"Distilled <Emotion>"` and PoE2 1.0 `"Diluted/Concentrated Liquid <Emotion>"` economy names.
/// Returns `(price_ex, is_live_from_economy)`.
#[allow(dead_code)]
pub fn emotion_price_ex(
    emotion_short: &str,
    eco: Option<&crate::trade::EconomyDatabase>,
) -> (f64, bool) {
    if let Some(db) = eco {
        let div_ex = db.divine_to_exalted.max(20.0);
        for cand in emotion_candidate_names(emotion_short) {
            if cand.is_empty() {
                continue;
            }
            if let Some(hit) = db.lookup_lower(cand).filter(|hit| {
                hit.primary_value_div > 0.0 && !hit.category.to_ascii_lowercase().contains("unique")
            }) {
                return (hit.primary_value_div * div_ex, true);
            }
        }
    }
    (offline_emotion_baseline_ex(emotion_short), false)
}

/// Live-priced & archetype-scored Amulet Anoint recommendation row.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct PricedAnointRecommendation {
    pub recipe: &'static AnointRecipe,
    pub tier: AnointBudgetTier,
    pub cost_ex: f64,
    pub cost_div: f64,
    pub is_live_priced: bool,
    pub cost_label: String,
    /// Ordered Decanter sequence `[1st · 2nd · 3rd]`, e.g. `"[1st Fear · 2nd Fear · 3rd Envy]"`.
    pub decanter_sequence: String,
    pub archetype_score: i32,
}

fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle_lower.as_bytes();
    let nlen = nb.len();
    if nlen == 0 {
        return true;
    }
    if nlen > hb.len() {
        return false;
    }
    let first = nb[0];
    let limit = hb.len() - nlen;
    let mut i = 0;
    while i <= limit {
        if hb[i].to_ascii_lowercase() == first {
            let mut j = 1;
            while j < nlen && hb[i + j].to_ascii_lowercase() == nb[j] {
                j += 1;
            }
            if j == nlen {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn recipe_contains_ci(recipe: &AnointRecipe, needle_lower: &str) -> bool {
    contains_ascii_ci(recipe.notable, needle_lower)
        || contains_ascii_ci(recipe.archetype, needle_lower)
        || recipe.stats.iter().any(|s| contains_ascii_ci(s, needle_lower))
}

/// Scores an [`AnointRecipe`] against the player's [`AnointBuildArchetype`].
#[allow(dead_code)]
pub fn score_anoint_for_archetype(
    recipe: &AnointRecipe,
    archetype: AnointBuildArchetype,
) -> i32 {
    if archetype == AnointBuildArchetype::All {
        return 50;
    }

    let keywords: &[(&str, i32)] = match archetype {
        AnointBuildArchetype::All => &[],
        AnointBuildArchetype::CasterSpell => &[
            ("caster", 40),
            ("spell", 35),
            ("cast speed", 32),
            ("mana", 24),
            ("curse", 30),
            ("ignite", 26),
            ("elemental", 22),
            ("lightning", 18),
            ("archmage", 28),
        ],
        AnointBuildArchetype::CritAttack => &[
            ("crit attack", 45),
            ("critical", 32),
            ("attack", 28),
            ("bow", 24),
            ("projectile", 24),
            ("frenzy", 28),
            ("dexterity", 20),
            ("accuracy", 20),
            ("movement speed", 18),
        ],
        AnointBuildArchetype::EsInt => &[
            ("energy shield", 42),
            ("es ", 35),
            ("es/", 35),
            ("intelligence", 36),
            ("chaos inoculation", 30),
            ("mana", 18),
            ("attribute", 20),
        ],
        AnointBuildArchetype::SlamPhys => &[
            ("slam", 45),
            ("physical", 36),
            ("heavy stun", 34),
            ("stun buildup", 32),
            ("rage", 28),
            ("melee", 28),
            ("strength", 22),
            ("hammer", 30),
        ],
        AnointBuildArchetype::MinionSpirit => &[
            ("minion", 48),
            ("allies", 40),
            ("presence", 34),
            ("spirit", 38),
            ("companion", 32),
            ("revive", 26),
        ],
        AnointBuildArchetype::HcDefense => &[
            ("hardcore", 45),
            ("defense", 40),
            ("maximum fire resistance", 36),
            ("maximum elemental resistances", 38),
            ("maximum life", 32),
            ("energy shield", 28),
            ("armour", 26),
            ("evasion", 24),
            ("stun threshold", 28),
            ("mana before life", 30),
        ],
    };

    let mut score = 0i32;
    for &(kw, weight) in keywords {
        if recipe_contains_ci(recipe, kw) {
            score += weight;
        }
    }
    if recipe_contains_ci(recipe, "universal") {
        score += 16;
    }
    score
}

/// Prices a single [`AnointRecipe`] against `Option<&EconomyDatabase>` (`< 2 µs`).
#[allow(dead_code)]
pub fn price_anoint_recipe(
    recipe: &'static AnointRecipe,
    archetype: AnointBuildArchetype,
    eco: Option<&crate::trade::EconomyDatabase>,
) -> PricedAnointRecommendation {
    let div_ex = eco.map(|e| e.divine_to_exalted.max(20.0)).unwrap_or(200.0);
    let mut cost_ex = 0.0_f64;
    let mut live_hits = 0usize;
    for emo in recipe.emotions {
        let (p_ex, is_live) = emotion_price_ex(emo, eco);
        cost_ex += p_ex;
        if is_live {
            live_hits += 1;
        }
    }
    let is_live_priced = live_hits == 3;
    let cost_div = cost_ex / div_ex;
    let tier = if cost_ex < 10.0 {
        AnointBudgetTier::Budget
    } else if cost_ex <= 80.0 {
        AnointBudgetTier::ValueMidgame
    } else {
        AnointBudgetTier::BisChase
    };
    let prefix = if is_live_priced { "" } else { "~" };
    let cost_label = format!("{prefix}{}", format_compact_ex_or_div(cost_ex, div_ex));
    let decanter_sequence = format!(
        "[1st {} · 2nd {} · 3rd {}]",
        recipe.emotions[0], recipe.emotions[1], recipe.emotions[2]
    );
    let archetype_score = score_anoint_for_archetype(recipe, archetype);

    PricedAnointRecommendation {
        recipe,
        tier,
        cost_ex,
        cost_div,
        is_live_priced,
        cost_label,
        decanter_sequence,
        archetype_score,
    }
}

fn emotion_slot_idx(emotion_short: &str) -> Option<usize> {
    match emotion_short.trim().as_bytes() {
        b"Ire" | b"ire" => Some(0),
        b"Guilt" | b"guilt" => Some(1),
        b"Greed" | b"greed" => Some(2),
        b"Paranoia" | b"paranoia" => Some(3),
        b"Envy" | b"envy" => Some(4),
        b"Disgust" | b"disgust" => Some(5),
        b"Despair" | b"despair" => Some(6),
        b"Fear" | b"fear" => Some(7),
        b"Suffering" | b"suffering" => Some(8),
        b"Isolation" | b"isolation" => Some(9),
        _ => None,
    }
}

fn build_emotion_price_table(eco: Option<&crate::trade::EconomyDatabase>) -> [(f64, bool); 10] {
    const NAMES: [&str; 10] = [
        "Ire",
        "Guilt",
        "Greed",
        "Paranoia",
        "Envy",
        "Disgust",
        "Despair",
        "Fear",
        "Suffering",
        "Isolation",
    ];
    let mut out = [(0.0, false); 10];
    let mut i = 0;
    while i < 10 {
        out[i] = emotion_price_ex(NAMES[i], eco);
        i += 1;
    }
    out
}

fn price_anoint_with_table(
    recipe: &'static AnointRecipe,
    archetype_score: i32,
    div_ex: f64,
    emo_table: &[(f64, bool); 10],
    eco: Option<&crate::trade::EconomyDatabase>,
) -> PricedAnointRecommendation {
    let mut cost_ex = 0.0_f64;
    let mut live_hits = 0usize;
    for emo in recipe.emotions {
        let (p_ex, is_live) = match emotion_slot_idx(emo) {
            Some(idx) => emo_table[idx],
            None => emotion_price_ex(emo, eco),
        };
        cost_ex += p_ex;
        if is_live {
            live_hits += 1;
        }
    }
    let is_live_priced = live_hits == 3;
    let cost_div = cost_ex / div_ex;
    let tier = if cost_ex < 10.0 {
        AnointBudgetTier::Budget
    } else if cost_ex <= 80.0 {
        AnointBudgetTier::ValueMidgame
    } else {
        AnointBudgetTier::BisChase
    };
    let prefix = if is_live_priced { "" } else { "~" };
    let cost_label = format!("{prefix}{}", format_compact_ex_or_div(cost_ex, div_ex));
    let decanter_sequence = format!(
        "[1st {} · 2nd {} · 3rd {}]",
        recipe.emotions[0], recipe.emotions[1], recipe.emotions[2]
    );
    PricedAnointRecommendation {
        recipe,
        tier,
        cost_ex,
        cost_div,
        is_live_priced,
        cost_label,
        decanter_sequence,
        archetype_score,
    }
}

/// Ranks matching [`AnointRecipe`] entries for `archetype` with live 3-Emotion `EconomyDatabase` pricing.
#[allow(dead_code)]
pub fn recommend_anoints_for_archetype(
    archetype: AnointBuildArchetype,
    eco: Option<&crate::trade::EconomyDatabase>,
) -> Vec<PricedAnointRecommendation> {
    let div_ex = eco.map(|e| e.divine_to_exalted.max(20.0)).unwrap_or(200.0);
    let emo_table = build_emotion_price_table(eco);
    let mut list: Vec<PricedAnointRecommendation> = Vec::with_capacity(anoint_recipes().len());
    for r in anoint_recipes() {
        let sc = score_anoint_for_archetype(r, archetype);
        if archetype != AnointBuildArchetype::All && sc <= 0 {
            continue;
        }
        list.push(price_anoint_with_table(r, sc, div_ex, &emo_table, eco));
    }
    list.sort_by(|a, b| {
        b.archetype_score
            .cmp(&a.archetype_score)
            .then_with(|| a.cost_ex.total_cmp(&b.cost_ex))
            .then_with(|| a.recipe.notable.cmp(b.recipe.notable))
    });
    list
}

/// 3-element array grouping Anoint recommendations into `[Budget, ValueMidgame, BisChase]`.
#[allow(dead_code)]
pub type TieredAnointRecommendations = [(AnointBudgetTier, Vec<PricedAnointRecommendation>); 3];

/// Groups top live-priced Amulet Anoint recommendations into the 3 clear budget tiers:
/// `[Budget (<10 ex), Value Midgame (10–80 ex), BiS Chase]`.
#[allow(dead_code)]
pub fn recommend_anoints_by_budget_tier(
    archetype: AnointBuildArchetype,
    eco: Option<&crate::trade::EconomyDatabase>,
    per_tier_limit: usize,
) -> TieredAnointRecommendations {
    let ranked = recommend_anoints_for_archetype(archetype, eco);
    let cap = per_tier_limit.max(1);
    let take_tier = |t: AnointBudgetTier| -> Vec<PricedAnointRecommendation> {
        ranked
            .iter()
            .filter(|r| r.tier == t)
            .take(cap)
            .cloned()
            .collect()
    };
    [
        (AnointBudgetTier::Budget, take_tier(AnointBudgetTier::Budget)),
        (
            AnointBudgetTier::ValueMidgame,
            take_tier(AnointBudgetTier::ValueMidgame),
        ),
        (
            AnointBudgetTier::BisChase,
            take_tier(AnointBudgetTier::BisChase),
        ),
    ]
}

/// Quiet single-fact meta demand & momentum insight combining `.rodata` ladder archetypes with
/// live `EconomyDatabase` liquidity (`volume_div` top 15%) and 7d sparkline trend (`|delta| >= 15%`).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct MetaDemandInsight {
    pub item_name: String,
    pub is_high_velocity: bool,
    pub is_strong_mover: bool,
    pub change_7d_pct: Option<f32>,
    pub archetypes: Option<&'static str>,
    pub why_bought: Option<&'static str>,
    /// Ready-to-render quiet 1-line callout, e.g.
    /// `"High meta demand · +24% 7d · Core on Stormweaver Spark, Invoker Monk & Deadeye"`.
    pub single_fact_line: String,
}

#[allow(dead_code)]
pub fn evaluate_meta_demand_insight(
    item_name: &str,
    eco: Option<&crate::trade::EconomyDatabase>,
) -> Option<MetaDemandInsight> {
    let primary = item_name.split(" — ").next().unwrap_or(item_name).trim();
    if primary.is_empty() {
        return None;
    }
    let static_note = lookup_unique_demand_note(primary);
    let eco_hit = eco.and_then(|db| db.find_exact(primary, None));

    let mut is_high_velocity = false;
    let mut change_7d_pct: Option<f32> = None;
    if let (Some(db), Some(hit)) = (eco, eco_hit) {
        if hit.sparkline_change.is_finite() {
            change_7d_pct = Some(hit.sparkline_change as f32);
        }
        // Top 15% liquidity check across positive-volume items in EconomyDatabase
        let mut vols: Vec<f64> = db
            .items
            .iter()
            .map(|i| i.volume_div)
            .filter(|&v| v > 0.0 && v.is_finite())
            .collect();
        if !vols.is_empty() && hit.volume_div > 0.0 {
            vols.sort_by(|a, b| a.total_cmp(b));
            let p85_idx = ((vols.len() * 85) / 100).min(vols.len() - 1);
            if hit.volume_div >= vols[p85_idx] {
                is_high_velocity = true;
            }
        }
    }

    let is_strong_mover = change_7d_pct.is_some_and(|c| c.abs() >= 15.0);
    if static_note.is_none() && !is_high_velocity && !is_strong_mover {
        return None;
    }

    let mut parts: Vec<String> = Vec::with_capacity(3);
    if is_high_velocity || static_note.is_some() {
        parts.push("High meta demand".to_string());
    } else if let Some(c) = change_7d_pct {
        if c >= 15.0 {
            parts.push("Rising league demand".to_string());
        } else {
            parts.push("Cooling league price".to_string());
        }
    }
    if let Some(c) = change_7d_pct.filter(|c| c.abs() >= 1.0) {
        parts.push(format!("{c:+.0}% 7d"));
    }
    if let Some(note) = static_note {
        parts.push(format!("Core on {}", note.archetypes));
    }

    Some(MetaDemandInsight {
        item_name: primary.to_string(),
        is_high_velocity,
        is_strong_mover,
        change_7d_pct,
        archetypes: static_note.map(|n| n.archetypes),
        why_bought: static_note.map(|n| n.why_bought),
        single_fact_line: parts.join(" · "),
    })
}

// ═══════════════════════════════════════════════════════════════════════════════
// BUILD-ARCHETYPE WAYSTONE DANGER & LETHAL MULTI-MOD SYNERGY ANALYZER
// ═══════════════════════════════════════════════════════════════════════════════

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WaystoneBuildArchetype {
    #[default]
    GeneralHardcore,
    ChaosInoculation,
    BloodMageLifeCost,
    ArmourMelee,
    EvasionEsCaster,
    ArchmageMindOverMatter,
}

#[allow(dead_code)]
impl WaystoneBuildArchetype {
    pub const ALL: &'static [WaystoneBuildArchetype] = &[
        WaystoneBuildArchetype::GeneralHardcore,
        WaystoneBuildArchetype::ChaosInoculation,
        WaystoneBuildArchetype::BloodMageLifeCost,
        WaystoneBuildArchetype::ArmourMelee,
        WaystoneBuildArchetype::EvasionEsCaster,
        WaystoneBuildArchetype::ArchmageMindOverMatter,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            WaystoneBuildArchetype::GeneralHardcore => "General Hardcore",
            WaystoneBuildArchetype::ChaosInoculation => "Chaos Inoculation (CI)",
            WaystoneBuildArchetype::BloodMageLifeCost => "Blood Mage / Life-Cost",
            WaystoneBuildArchetype::ArmourMelee => "Armour / Melee Slam",
            WaystoneBuildArchetype::EvasionEsCaster => "Evasion / ES Ranged",
            WaystoneBuildArchetype::ArchmageMindOverMatter => "Archmage / MoM Mana",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WaystoneComboKind {
    OneShotTriangle,
    StunlockBlender,
    SustainCollapse,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaystoneLethalCombo {
    pub kind: WaystoneComboKind,
    pub title: &'static str,
    pub explanation: &'static str,
    pub contributing_mods: Vec<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ArchetypeWaystoneModEval {
    pub line: String,
    pub severity: crate::map_check::ModSeverity,
    pub is_build_free: bool,
    pub reason: String,
    pub linked_wiki_id: Option<&'static str>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ArchetypeWaystoneAnalysis {
    pub archetype: WaystoneBuildArchetype,
    pub base_report: crate::map_check::WaystoneReport,
    pub overall_severity: crate::map_check::ModSeverity,
    pub mods: Vec<ArchetypeWaystoneModEval>,
    pub lethal_combos: Vec<WaystoneLethalCombo>,
    pub safe_stash_regex: String,
}

#[allow(dead_code)]
fn evaluate_mod_for_archetype(
    line: &str,
    base_sev: crate::map_check::ModSeverity,
    archetype: WaystoneBuildArchetype,
) -> ArchetypeWaystoneModEval {
    use crate::map_check::ModSeverity;
    let low = line.to_ascii_lowercase();

    // Link relevant PoE2 mechanic page automatically for 1-click explanation!
    let linked_wiki_id = if low.contains("chaos") && low.contains("damage") {
        Some("chaos-inoculation")
    } else if low.contains("poison") {
        Some("poison")
    } else if low.contains("bleed") || low.contains("corrupted blood") {
        Some("bleed")
    } else if low.contains("stun") {
        Some("heavy-stun")
    } else if low.contains("ailment") {
        Some("ailment-threshold")
    } else if low.contains("armour") {
        Some("armour-break")
    } else if low.contains("exposure") || low.contains("penetrate") {
        Some("exposure")
    } else if low.contains("critical") {
        Some("critical-weakness")
    } else if low.contains("leech") {
        Some("leech")
    } else if low.contains("burning ground") {
        Some("ignite")
    } else if low.contains("shocked ground") {
        Some("shock")
    } else if low.contains("chilled ground") {
        Some("chill")
    } else {
        None
    };

    // Build-conditional overrides!
    if archetype == WaystoneBuildArchetype::ChaosInoculation {
        if low.contains("extra chaos damage")
            || low.contains("poison on hit")
            || low.contains("bleed on hit")
        {
            return ArchetypeWaystoneModEval {
                line: line.to_string(),
                severity: ModSeverity::Good,
                is_build_free: true,
                reason: "FREE mod for Chaos Inoculation (100% immune to Chaos, Poison & Bleed!)".to_string(),
                linked_wiki_id: Some("chaos-inoculation"),
            };
        }
        if low.contains("burning ground") || low.contains("shocked ground") {
            return ArchetypeWaystoneModEval {
                line: line.to_string(),
                severity: ModSeverity::Deadly,
                is_build_free: false,
                reason: "Ground DoT/Shock interrupts Energy Shield Recharge on CI builds".to_string(),
                linked_wiki_id,
            };
        }
    }

    if archetype == WaystoneBuildArchetype::BloodMageLifeCost
        && (low.contains("less recovery rate") || low.contains("cannot leech") || low.contains("cannot regenerate"))
    {
        return ArchetypeWaystoneModEval {
            line: line.to_string(),
            severity: ModSeverity::Deadly,
            is_build_free: false,
            reason: "BRICK for Blood Mage — skills cost Life while Life recovery/leech is crippled!".to_string(),
            linked_wiki_id: Some("blood-mage"),
        };
    }

    if archetype == WaystoneBuildArchetype::ArchmageMindOverMatter
        && (low.contains("less recovery rate") || low.contains("cannot regenerate"))
    {
        return ArchetypeWaystoneModEval {
            line: line.to_string(),
            severity: ModSeverity::Deadly,
            is_build_free: false,
            reason: "BRICK for Archmage / Mind Over Matter — Mana is both your DPS pool and EHP!".to_string(),
            linked_wiki_id: Some("mind-over-matter"),
        };
    }

    if archetype == WaystoneBuildArchetype::ArmourMelee
        && (low.contains("reduced armour") || low.contains("break armour") || low.contains("stun buildup"))
    {
        return ArchetypeWaystoneModEval {
            line: line.to_string(),
            severity: ModSeverity::Deadly,
            is_build_free: false,
            reason: "Shreds Melee physical mitigation / stunlocks close-range animations".to_string(),
            linked_wiki_id,
        };
    }

    if archetype == WaystoneBuildArchetype::EvasionEsCaster
        && (low.contains("accuracy") || low.contains("additional projectiles") || low.contains("stun buildup"))
    {
        return ArchetypeWaystoneModEval {
            line: line.to_string(),
            severity: ModSeverity::Deadly,
            is_build_free: false,
            reason: "Bypasses Evasion entropy / multi-projectile volley stunlock risk".to_string(),
            linked_wiki_id,
        };
    }

    let reason = match base_sev {
        ModSeverity::Deadly => "High rip risk — severe mitigation shred, crit spike, or sustain brick".to_string(),
        ModSeverity::Caution => "Dangerous when stacked with damage or speed modifiers".to_string(),
        ModSeverity::Good => "Rewarding Waystone pack/drop bonus".to_string(),
        ModSeverity::Ignore => "Neutral modifier".to_string(),
    };

    ArchetypeWaystoneModEval {
        line: line.to_string(),
        severity: base_sev,
        is_build_free: false,
        reason,
        linked_wiki_id,
    }
}

/// Evaluate a Path of Exile 2 Waystone clipboard string with build-archetype intelligence AND
/// lethal multi-mod synergy detection (*One-Shot Triangle*, *Stunlock Blender*, *Sustain Collapse*).
#[allow(dead_code)]
pub fn analyze_waystone_for_archetype(
    raw_text: &str,
    archetype: WaystoneBuildArchetype,
) -> ArchetypeWaystoneAnalysis {
    use crate::map_check::ModSeverity;
    let base_report = crate::map_check::analyze_waystone(raw_text, &std::collections::BTreeMap::new());

    let mut mods: Vec<ArchetypeWaystoneModEval> = base_report
        .mods
        .iter()
        .map(|m| evaluate_mod_for_archetype(&m.line, m.severity, archetype))
        .collect();

    mods.sort_by_key(|m| match m.severity {
        ModSeverity::Deadly => 0,
        ModSeverity::Caution => 1,
        ModSeverity::Good => 2,
        ModSeverity::Ignore => 3,
    });

    // Detect Lethal Multi-Mod Synergies!
    let mut shred_mods: Vec<String> = Vec::new();
    let mut spike_mods: Vec<String> = Vec::new();
    let mut stun_mods: Vec<String> = Vec::new();
    let mut barrage_mods: Vec<String> = Vec::new();
    let mut anti_sustain_mods: Vec<String> = Vec::new();
    let mut pressure_mods: Vec<String> = Vec::new();

    for m in &mods {
        if m.is_build_free {
            continue;
        }
        let low = m.line.to_ascii_lowercase();
        if low.contains("maximum player resistances")
            || low.contains("elemental weakness")
            || low.contains("exposure")
            || low.contains("vulnerability")
            || low.contains("reduced armour")
        {
            shred_mods.push(m.line.clone());
        }
        if low.contains("penetrate")
            || low.contains("extra fire")
            || low.contains("extra cold")
            || low.contains("extra lightning")
            || low.contains("extra chaos")
            || low.contains("monsters deal")
            || low.contains("critical hit")
            || low.contains("critical damage")
        {
            spike_mods.push(m.line.clone());
        }
        if low.contains("stun") || low.contains("ailment threshold") {
            stun_mods.push(m.line.clone());
        }
        if low.contains("additional projectiles")
            || low.contains("attack and cast speed")
            || low.contains("movement speed")
        {
            barrage_mods.push(m.line.clone());
        }
        if low.contains("less recovery rate")
            || low.contains("cannot regenerate")
            || low.contains("cannot leech")
        {
            anti_sustain_mods.push(m.line.clone());
        }
        if low.contains("burning ground")
            || low.contains("shocked ground")
            || low.contains("temporal chains")
            || low.contains("poison on hit")
            || low.contains("bleed on hit")
        {
            pressure_mods.push(m.line.clone());
        }
    }

    let mut lethal_combos: Vec<WaystoneLethalCombo> = Vec::new();
    if !shred_mods.is_empty() && !spike_mods.is_empty() {
        let mut contributing = shred_mods;
        for s in spike_mods {
            if !contributing.contains(&s) {
                contributing.push(s);
            }
        }
        lethal_combos.push(WaystoneLethalCombo {
            kind: WaystoneComboKind::OneShotTriangle,
            title: "One-Shot Triangle (Resistance/Armour Shred + Burst Multiplier)",
            explanation: "Combining mitigation shred (-Max Res / Curse / Exposure) with Monster Penetration, Extra Damage, or Crit multiplies incoming hit spikes by 2.5×–4×!",
            contributing_mods: contributing,
        });
    }
    if !stun_mods.is_empty() && !barrage_mods.is_empty() {
        let mut contributing = stun_mods;
        for b in barrage_mods {
            if !contributing.contains(&b) {
                contributing.push(b);
            }
        }
        lethal_combos.push(WaystoneLethalCombo {
            kind: WaystoneComboKind::StunlockBlender,
            title: "Stunlock Blender (Stun/Ailment Buildup + Speed/Multi-Proj)",
            explanation: "Fast or multi-projectile monster packs with boosted Stun/Ailment buildup can chain-flinch or Freeze/Heavy Stun you before Dodge Roll recovers!",
            contributing_mods: contributing,
        });
    }
    if !anti_sustain_mods.is_empty() && !pressure_mods.is_empty() {
        let mut contributing = anti_sustain_mods;
        for p in pressure_mods {
            if !contributing.contains(&p) {
                contributing.push(p);
            }
        }
        lethal_combos.push(WaystoneLethalCombo {
            kind: WaystoneComboKind::SustainCollapse,
            title: "Sustain Collapse (Disabled Recovery + Persistent Ground/DoT)",
            explanation: "Crippled Regen/Leech/Recovery combined with Burning/Shocked Ground, Poison/Bleed, or Temporal Chains drains flasks to zero rapidly!",
            contributing_mods: contributing,
        });
    }

    let has_deadly = !lethal_combos.is_empty()
        || mods.iter().any(|m| m.severity == ModSeverity::Deadly);
    let has_caution = mods.iter().any(|m| m.severity == ModSeverity::Caution);
    let overall_severity = if has_deadly {
        ModSeverity::Deadly
    } else if has_caution {
        ModSeverity::Caution
    } else {
        ModSeverity::Good
    };

    // Archetype-tailored safe Waystone stash regex
    let mut exclude_any = vec![
        "maximum player resistances".to_string(),
        "penetrate".to_string(),
        "less recovery rate".to_string(),
        "critical hit chance".to_string(),
        "elemental weakness".to_string(),
    ];
    match archetype {
        WaystoneBuildArchetype::ChaosInoculation => {
            exclude_any.push("cannot regenerate".to_string());
            exclude_any.push("burn.*gr".to_string());
        }
        WaystoneBuildArchetype::BloodMageLifeCost => {
            exclude_any.push("cannot leech".to_string());
            exclude_any.push("cannot regenerate".to_string());
        }
        WaystoneBuildArchetype::ArchmageMindOverMatter => {
            exclude_any.push("cannot regenerate".to_string());
            exclude_any.push("extra chaos damage".to_string());
        }
        _ => {
            exclude_any.push("cannot regenerate".to_string());
            exclude_any.push("cannot leech".to_string());
            exclude_any.push("extra chaos damage".to_string());
        }
    }
    let safe_stash_regex = build_poe2_stash_regex(&StashRegexSpec {
        exclude_any,
        ..StashRegexSpec::default()
    })
    .regex;

    ArchetypeWaystoneAnalysis {
        archetype,
        base_report,
        overall_severity,
        mods,
        lethal_combos,
        safe_stash_regex,
    }
}

fn rank_and_annotate_entries(
    entries: &mut [WikiDbEntry],
    query: &str,
    tokens: &[SearchTokenGroup],
) {
    let ql = query.trim().to_ascii_lowercase();
    for e in entries.iter_mut() {
        let keep_redirect = e
            .match_reason
            .as_deref()
            .is_some_and(|r| r.starts_with("Redirected from "));
        if !keep_redirect {
            let name_exact = !ql.is_empty() && e.name.to_ascii_lowercase() == ql;
            e.match_reason = if name_exact {
                None
            } else {
                build_match_reason_snippet(e, tokens)
            };
        }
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
    fn sub_millisecond_acronym_fuzzy_reverse_stat_anoint_and_sorting_search() {
        // Warm up static index
        let counts = wiki_category_counts();
        assert_eq!(counts.len(), WikiCategory::ALL.len());
        let total_indexed: usize = counts.iter().map(|(_, c)| *c).sum();
        eprintln!(
            "[counts] total={total_indexed} | {}",
            counts
                .iter()
                .map(|(cat, c)| format!("{:?}={c}", cat))
                .collect::<Vec<_>>()
                .join(", ")
        );
        for (cat, cnt) in &counts {
            assert!(*cnt >= 5, "expected rich entries in {cat:?}, got {cnt}");
        }

        // 1) Acronym & shorthand queries hit exact top entry in #1
        for (q, expected_substr) in [
            ("hoa", "Herald of Ash"),
            ("hoi", "Herald of Ice"),
            ("hot", "Herald of Thunder"),
            ("hotg", "Hammer of the Gods"),
            ("ci", "Chaos Inoculation"),
            ("mom", "Mind Over Matter"),
            ("eb", "Eldritch Battery"),
            ("howa", "Hand of Wisdom and Action"),
            ("zo", "Zealot's Oath"),
            ("wod", "Whispers of Doom"),
            ("hpt", "Hollow Palm Technique"),
            ("coea", "Cast on Elemental Ailment"),
        ] {
            let res = search_wiki_instant(q, &WikiSearchOptions::default());
            assert!(
                !res.entries.is_empty() && res.entries[0].name.contains(expected_substr),
                "query '{q}' expected #1 '{expected_substr}', got {:?}",
                res.entries.first().map(|e| &e.name)
            );
        }

        // 2) Typo-tolerant fuzzy matching (`temporallis`, `ingenuety`, `chaos innoculation`)
        for (typo, expected) in [
            ("temporallis", "Temporalis"),
            ("ingenuety", "Ingenuity"),
            ("chaos innoculation", "Chaos Inoculation"),
            ("astramantis", "Astramentis"),
        ] {
            let res = search_wiki_instant(typo, &WikiSearchOptions::default());
            assert!(
                res.entries.iter().take(3).any(|e| e.name.contains(expected)),
                "typo '{typo}' should find '{expected}', got {:?}",
                res.entries.iter().take(3).map(|e| &e.name).collect::<Vec<_>>()
            );
        }

        // 3) Reverse stat / effect search ("spirit", "fire resistance", "culling", "ele res")
        let spirit_res = search_wiki_instant(
            "spirit",
            &WikiSearchOptions {
                limit: 80,
                ..WikiSearchOptions::default()
            },
        );
        let spirit_cats: std::collections::HashSet<WikiCategory> = spirit_res
            .entries
            .iter()
            .map(WikiDbEntry::wiki_category)
            .collect();
        for required_cat in [
            WikiCategory::Mechanic,
            WikiCategory::Unique,
            WikiCategory::Gem,
            WikiCategory::Socketable,
            WikiCategory::Ascendancy,
            WikiCategory::Quest,
            WikiCategory::ItemBase,
        ] {
            assert!(
                spirit_cats.contains(&required_cat),
                "reverse search 'spirit' must surface {required_cat:?}, got {spirit_cats:?}"
            );
        }
        assert!(
            spirit_res
                .entries
                .iter()
                .any(|e| e.name.contains("Soul Core of Azcapa") && e.match_reason.is_some()),
            "reverse search 'spirit' must include Soul Core of Azcapa with match_reason"
        );

        let ele_res = search_wiki_instant("ele res", &WikiSearchOptions::default());
        assert!(
            ele_res
                .entries
                .iter()
                .any(|e| e.name.contains("Citaqualotl") || e.name.contains("Goldrim")),
            "expected 'ele res' to match Elemental Resistance items"
        );

        let cull_res = search_wiki_instant("culling", &WikiSearchOptions::default());
        assert!(cull_res.entries.iter().any(|e| e.name.contains("Culling Strike")));
        assert!(cull_res.entries.iter().any(|e| e.name.contains("Witchhunter")));

        // 4) Ordered 3-Emotion Amulet Anoint lookup by stat OR emotion
        let ms_anoints = search_anoint_recipes("movement speed");
        assert!(ms_anoints.iter().any(|r| r.notable == "Acceleration" && r.emotions == ["Fear", "Envy", "Disgust"]));
        let iso_anoints = search_anoint_recipes("isolation");
        assert!(iso_anoints.iter().any(|r| r.notable == "Patient Barrier"));

        // 5) Category + Tradeable filter + LevelDesc sort + O(1) ID lookup
        let trade_uniques = search_wiki_instant(
            "",
            &WikiSearchOptions {
                category: Some(WikiCategory::Unique),
                tradeable_only: true,
                sort: WikiSortMode::LevelDesc,
                limit: 15,
                ..WikiSearchOptions::default()
            },
        );
        assert!(!trade_uniques.entries.is_empty());
        assert!(trade_uniques.entries.iter().all(|e| e.buyable && e.entry_kind == DbEntryKind::Unique));
        assert!(
            trade_uniques.entries[0].required_level.unwrap_or(0)
                >= trade_uniques.entries.last().unwrap().required_level.unwrap_or(0)
        );
        assert!(get_wiki_entry_by_id("soul-core-of-azcapa").is_some());
        assert!(get_wiki_entry_by_id("Simulacrum — Kosis & Omniphobia").is_some());

        // 6) Sub-millisecond latency assertion across realistic queries
        let queries = ["spirit", "hoa", "fire resistance", "ingenuity", "anoint speed", "culling"];
        let t0 = Instant::now();
        let runs = 60usize;
        for i in 0..runs {
            let r = search_wiki_instant(queries[i % queries.len()], &WikiSearchOptions::default());
            std::hint::black_box(r);
        }
        let avg_us = t0.elapsed().as_micros() as f64 / runs as f64;
        eprintln!("[bench] search_wiki_instant avg: {avg_us:.1} µs/query");
        let max_us = if cfg!(debug_assertions) { 5_000.0 } else { 500.0 };
        assert!(
            avg_us < max_us,
            "expected search latency < {max_us:.0} µs, got {avg_us:.1} µs"
        );
    }

    #[test]
    fn cargo_description_fallback_stash_regex_248_cap_and_waystone_lethal_combos() {
        // 1) Verify PoE2Wiki Cargo `items.description` fallback populates Currency/Omen stat_lines
        let cargo_rows = vec![serde_json::json!({
            "title": {
                "page": "Omen of Whittling",
                "name": "Omen of Whittling",
                "class": "Omen",
                "rarity": "Currency",
                "stat text": "",
                "description": "While this item is active in your inventory your next [[Chaos Orb]] will remove the lowest level modifier",
                "help text": "Right click this item in your inventory to set it to be active."
            }
        })];
        let parsed = parse_and_merge_cargo_rows(&cargo_rows);
        assert_eq!(parsed.len(), 1);
        assert!(
            parsed[0]
                .stat_lines
                .iter()
                .any(|l| l.contains("Chaos Orb") && l.contains("lowest level modifier")),
            "items.description must populate stat_lines when stat_text is empty: {:?}",
            parsed[0].stat_lines
        );

        // 2) Verify all Stash Regex presets & oversized specs obey PoE2's <=248-char hard cap with balanced quotes
        for &preset in StashRegexPreset::ALL {
            let rx = preset.regex();
            assert!(!rx.is_empty());
            assert!(rx.chars().count() <= POE2_STASH_REGEX_MAX_CHARS, "{preset:?} too long: {}", rx.len());
            assert_eq!(rx.chars().filter(|&c| c == '"').count() % 2, 0, "unbalanced quotes in {rx}");
        }

        let huge_spec = StashRegexSpec {
            min_waystone_tier: Some(15),
            include_all: vec!["spirit".to_string()],
            include_any: (0..25).map(|i| format!("custom_desired_modifier_token_{i}")).collect(),
            exclude_any: (0..25).map(|i| format!("deadly_brick_modifier_token_{i}")).collect(),
            max_chars: POE2_STASH_REGEX_MAX_CHARS,
        };
        let built = build_poe2_stash_regex(&huge_spec);
        assert!(built.truncated, "oversized 50-rule spec must mark truncated=true cleanly");
        assert!(built.char_len <= POE2_STASH_REGEX_MAX_CHARS, "got len {}", built.char_len);
        assert_eq!(built.regex.chars().filter(|&c| c == '"').count() % 2, 0, "quotes must stay balanced: {}", built.regex);
        assert!(built.regex.contains("\"tier: 1[56]\""));
        assert!(built.regex.contains("!\""));

        let ing = get_wiki_entry_by_id("ingenuity").unwrap();
        assert_eq!(build_stash_regex_for_entry(&ing), "\"ingenuity|utility belt\"");

        // 3) Build-Archetype Waystone Analyzer: CI marks Chaos/Poison FREE while detecting One-Shot Triangle & Stunlock Blender
        let waystone = "\
Item Class: Waystones
Rarity: Rare
Doom Core
Waystone (Tier 15)
--------
Waystone Tier: 15
Monster Level: 79
--------
Monsters deal 35% of Damage as Extra Chaos Damage
Monsters have 40% chance to Poison on Hit
Players have -12% to all Maximum Player Resistances
Monsters Penetrate 15% Elemental Resistances
Monsters cause 60% increased Stun Buildup
Monsters fire 2 additional Projectiles";

        let ci_eval = analyze_waystone_for_archetype(waystone, WaystoneBuildArchetype::ChaosInoculation);
        assert_eq!(ci_eval.overall_severity, crate::map_check::ModSeverity::Deadly);
        assert!(
            ci_eval
                .mods
                .iter()
                .any(|m| m.line.contains("Extra Chaos") && m.is_build_free),
            "Chaos Inoculation must mark Extra Chaos Damage as FREE!"
        );
        assert!(
            ci_eval
                .mods
                .iter()
                .any(|m| m.line.contains("Poison on Hit") && m.is_build_free),
            "Chaos Inoculation must mark Poison on Hit as FREE!"
        );
        assert!(
            ci_eval
                .lethal_combos
                .iter()
                .any(|c| c.kind == WaystoneComboKind::OneShotTriangle)
        );
        assert!(
            ci_eval
                .lethal_combos
                .iter()
                .any(|c| c.kind == WaystoneComboKind::StunlockBlender)
        );
        assert!(ci_eval.safe_stash_regex.chars().count() <= POE2_STASH_REGEX_MAX_CHARS);
    }

    #[test]
    fn static_wiki_catalog_integrity_and_cross_link_resolution() {
        let mut seen_ids = std::collections::HashSet::new();
        let mut unresolved = Vec::new();
        for entry in crate::wiki_data::static_wiki_entries() {
            assert!(!entry.id.trim().is_empty(), "empty id for {}", entry.name);
            assert!(!entry.name.trim().is_empty(), "empty name for {}", entry.id);
            assert!(!entry.summary.trim().is_empty(), "empty summary for {}", entry.id);
            assert!(
                seen_ids.insert(entry.id),
                "duplicate StaticWikiEntry id detected: {}",
                entry.id
            );
            if get_wiki_entry_by_id(entry.id).is_none() {
                unresolved.push(format!("self id {}", entry.id));
            }
            for &see in entry.see_also {
                if get_wiki_entry_by_id(see).is_none() {
                    unresolved.push(format!("see_also '{}' on '{}' ({})", see, entry.name, entry.id));
                }
            }
        }

        for &(alias, target_id, _cat) in crate::wiki_data::extra_wiki_link_aliases() {
            assert!(!alias.trim().is_empty());
            if get_wiki_entry_by_id(target_id).is_none() {
                unresolved.push(format!("alias '{}' -> '{}'", alias, target_id));
            }
        }

        assert!(
            unresolved.is_empty(),
            "Unresolved cross-links/aliases ({}):\n{}",
            unresolved.len(),
            unresolved.join("\n")
        );

        assert!(crate::wiki_data::anoint_recipes().len() >= 21);
        for r in crate::wiki_data::anoint_recipes() {
            assert!(!r.notable.is_empty());
            assert!(!r.stats.is_empty());
            for emo in r.emotions {
                assert!(!emo.is_empty());
            }
        }
        assert!(
            global_static_index().docs.len() <= DOC_MASK_WORDS * 64,
            "static index exceeded DocBitMask capacity!"
        );
    }

    #[test]
    fn cargo_error_json_never_swallowed_and_empty_results_never_cached() {
        // 1) MediaWiki HTTP-200 JSON error MUST return Err(...), never Ok(vec![])!
        let err_json = br#"{"error":{"code":"db_error","info":"A database query error has occurred."}}"#;
        let err = parse_cargo_response_json(err_json).expect_err("Cargo JSON error must fail");
        assert!(err.to_string().contains("db_error"), "got: {err}");

        let ok_json = br#"{"cargoquery":[{"title":{"page":"Ornate Plate","name":"Ornate Plate"}}]}"#;
        let rows = parse_cargo_response_json(ok_json).expect("valid cargoquery must parse");
        assert_eq!(rows.len(), 1);

        // 2) Verify build_cargo_where_tiered covers normal bases on TitleAndSource, Waystones/Tablets/etc.
        //    on FullTextDiscovery, excludes Hideout Decoration, and escapes curly/ASCII apostrophes!
        let w_full = build_cargo_where_tiered("Atziri’s Disdain", InfoDbFilter::All, CargoSearchTier::FullTextDiscovery, true);
        assert!(w_full.contains("Atziri\\'s"), "curly apostrophe must escape cleanly: {w_full}");
        assert!(w_full.contains("'Waystone'"), "FullTextDiscovery must include Waystone: {w_full}");
        assert!(w_full.contains("'Tablet'"), "FullTextDiscovery must include Tablet: {w_full}");
        assert!(w_full.contains("'Trial Coin'"), "FullTextDiscovery must include Trial Coin: {w_full}");
        assert!(w_full.contains("Hideout Decoration"), "must exclude Hideout Decoration: {w_full}");

        let w_title = build_cargo_where_tiered("Ornate Plate", InfoDbFilter::All, CargoSearchTier::TitleAndSource, true);
        assert!(w_title.contains("name LIKE '%Ornate%'"), "got: {w_title}");
        assert!(w_title.contains("name LIKE '%Plate%'"), "got: {w_title}");
        assert!(!w_title.contains("rarity='Unique'"), "TitleAndSource must not restrict out normal bases: {w_title}");

        // 3) Empty search cache entries must NEVER be served as hits!
        let mut client = WikiDbClient::new();
        client.search_cache.insert(
            ("ornate plate".to_string(), InfoDbFilter::All),
            (
                Instant::now(),
                WikiDbSearchResult {
                    query: "ornate plate".to_string(),
                    filter: InfoDbFilter::All,
                    entries: Vec::new(),
                    elapsed_ms: 5,
                    from_cache: false,
                },
            ),
        );
        // Searching Rewards with nonexistent query returns 0 and must NOT be inserted into search_cache
        let empty_rew = client
            .search("zzz_nonexistent_reward_xyz", InfoDbFilter::Reward)
            .expect("local reward search");
        assert!(empty_rew.entries.is_empty());
        // 4) Cargo 429 & Cloudflare challenge circuit breakers trip cleanly and short-circuit
        //    subsequent live queries in <1ms without hammering a rate-limited endpoint, while
        //    serving Trade2 ItemCatalog fallback seamlessly!
        assert!(!client.is_cargo_cooled_down());
        assert!(!client.is_wiki_cooled_down());
        let _: Result<()> = client.note_cargo_result(Err(anyhow!(
            "PoE2 Wiki is busy for a moment — please wait a second and try again."
        )));
        assert!(client.is_cargo_cooled_down());
        assert!(!client.is_wiki_cooled_down());
        let t_cb = Instant::now();
        let cb_err = client
            .cargo_query("items", None, "name", "name LIKE '%test%'", 5)
            .expect_err("cooled-down Cargo query must fail fast");
        assert!(is_rate_limit_error(&cb_err));
        assert!(
            t_cb.elapsed() < Duration::from_millis(50),
            "circuit breaker must fail fast in <50ms, took {:?}",
            t_cb.elapsed()
        );

        let _: Result<()> = client.note_wiki_result(Err(anyhow!(
            "PoE2 Wiki is temporarily rate-limiting requests (Cloudflare) — please try again in a minute."
        )));
        assert!(client.is_wiki_cooled_down());
        let mut mock_cat = crate::trade::ItemCatalog::default();
        mock_cat
            .bases_lower
            .insert("ornate plate".into(), "Ornate Plate".into());
        let fallback_res = client
            .search_with_catalog("Woe Wrap — Ornate Plate", InfoDbFilter::All, Some(&mock_cat))
            .expect("Trade2 catalog fallback must succeed even during wiki cooldown");
        assert_eq!(fallback_res.entries.len(), 1);
        assert_eq!(fallback_res.entries[0].name, "Ornate Plate");
        assert!(
            !client
                .search_cache
                .contains_key(&("woe wrap — ornate plate".to_string(), InfoDbFilter::All)),
            "degraded catalog-only fallback must NEVER poison the 10-min live search cache!"
        );

        // 5) `enrich_gem_entries` must NEVER cache empty `(None, None, None)` records during
        //    Cargo cooldown / error, AND `enrich_equipment_entries` must still target live Cargo
        //    Uniques whose `granted_skills` is empty even if they also exist in `wiki_data.rs`!
        let mut live_gem = parse_and_merge_cargo_rows(&[serde_json::json!({
            "title": {
                "page": "Hammer of the Gods",
                "name": "Hammer of the Gods",
                "class": "Skill Gem",
                "rarity": "Normal",
                "drop enabled": "0",
                "is drop restricted": "0"
            }
        })]);
        client.enrich_gem_entries(&mut live_gem);
        assert!(
            !client.gem_enrich_cache.contains_key("hammer of the gods"),
            "gem_enrich_cache must NEVER poison empty records when Cargo is cooled down / errored!"
        );

        let live_cm = parse_and_merge_cargo_rows(&[serde_json::json!({
            "title": {
                "page": "Candlemaker",
                "name": "Candlemaker",
                "class": "Gloves",
                "rarity": "Unique",
                "base item": "Sombre Gloves",
                "drop enabled": "1"
            }
        })]);
        assert!(
            !live_cm[0].is_gem_or_skill()
                && !live_cm[0].is_local_world_entry()
                && live_cm[0].granted_skills.is_empty()
                && is_equipment_item_class(&live_cm[0].item_class),
            "live Cargo Candlemaker row must remain eligible for inherent_skills enrichment!"
        );
    }

    #[test]
    fn offline_search_handles_short_prefixes_apostrophes_hyphens_and_rare_bases() {
        // 1) 1-char & 2-char prefixes must NEVER flash 0 results while typing!
        for prefix in ["h", "he", "fi", "sp", "di", "ch", "ru", "soul c", "herald of a", "heavy st"] {
            let res = search_wiki_instant(prefix, &WikiSearchOptions::default());
            assert!(
                !res.entries.is_empty(),
                "short prefix '{prefix}' must return instant hits while typing, got 0!"
            );
        }
        let soul_c = search_wiki_instant("soul c", &WikiSearchOptions::default());
        assert!(
            soul_c.entries.iter().any(|e| e.name.starts_with("Soul Core")),
            "expected 'soul c' to match Soul Core entries, got {:?}",
            soul_c.entries.iter().take(5).map(|e| &e.name).collect::<Vec<_>>()
        );
        let hoa_typing = search_wiki_instant("herald of a", &WikiSearchOptions::default());
        assert!(
            hoa_typing.entries.iter().any(|e| e.name.contains("Herald of Ash")),
            "expected 'herald of a' to match Herald of Ash, got {:?}",
            hoa_typing.entries.iter().take(5).map(|e| &e.name).collect::<Vec<_>>()
        );

        // 2) Shorthand prefixes match BOTH shorthand AND word-prefix titles (`ar`, `as`, `res`)!
        let ar = search_wiki_instant("ar", &WikiSearchOptions::default());
        assert!(
            ar.entries.iter().any(|e| e.name.contains("Arbiter") || e.name.contains("Archmage")),
            "typing 'ar' must also surface Arbiter/Archmage, got {:?}",
            ar.entries.iter().take(8).map(|e| &e.name).collect::<Vec<_>>()
        );
        let as_res = search_wiki_instant("as", &WikiSearchOptions::default());
        assert!(
            as_res.entries.iter().any(|e| e.name.contains("Astramentis") || e.name.contains("Ash")),
            "typing 'as' must also surface Astramentis/Ash, got {:?}",
            as_res.entries.iter().take(8).map(|e| &e.name).collect::<Vec<_>>()
        );
        let res_q = search_wiki_instant("res", &WikiSearchOptions::default());
        assert!(
            res_q.entries.iter().any(|e| e.name.contains("Resolute Technique")),
            "typing 'res' must also surface Resolute Technique"
        );

        // 3) Apostrophe-free & curly-apostrophe queries match exact entries cleanly!
        for (q, expected) in [
            ("giants blood", "Giant's Blood"),
            ("giant's blood", "Giant's Blood"),
            ("giant’s blood", "Giant's Blood"),
            ("zealots oath", "Zealot's Oath"),
            ("olroths resolve", "Olroth's Resolve"),
            ("unas lute", "Una's Lute"),
        ] {
            let r = search_wiki_instant(q, &WikiSearchOptions::default());
            assert!(
                r.entries.first().is_some_and(|e| e.name.contains(expected)),
                "query '{q}' expected #1 '{expected}', got {:?}",
                r.entries.iter().take(3).map(|e| &e.name).collect::<Vec<_>>()
            );
        }

        // 4) Hyphenated queries split cleanly and match!
        for (q, expected) in [
            ("heavy-stun", "Heavy Stun"),
            ("chaos-inoculation", "Chaos Inoculation"),
            ("dodge-roll", "Dodge Roll"),
            ("soul-core-of-azcapa", "Soul Core of Azcapa"),
        ] {
            let r = search_wiki_instant(q, &WikiSearchOptions::default());
            assert!(
                r.entries.iter().take(3).any(|e| e.name.contains(expected)),
                "hyphenated query '{q}' expected '{expected}', got {:?}",
                r.entries.iter().take(3).map(|e| &e.name).collect::<Vec<_>>()
            );
        }

        // 5) Rare / pasted item titles extract base cleanly and resolve offline when present!
        assert_eq!(
            extract_rare_item_base_candidate("Woe Wrap — Ornate Plate").as_deref(),
            Some("Ornate Plate")
        );
        assert_eq!(
            extract_rare_item_base_candidate("Expert Dualstring Bow").as_deref(),
            Some("Dualstring Bow")
        );
        assert_eq!(
            canonical_lookup_query_for_item(
                "Woe Wrap",
                Some("Ornate Plate"),
                Some("Rare"),
                Some("Body Armour")
            ),
            "Ornate Plate"
        );
        assert_eq!(
            canonical_lookup_query_for_item("Woe Wrap", None, Some("Rare"), Some("Body Armour")),
            "Body Armour"
        );
        assert_eq!(
            canonical_lookup_query_for_item(
                "Ingenuity — Utility Belt",
                Some("Utility Belt"),
                Some("Unique"),
                Some("Belt")
            ),
            "Ingenuity"
        );
        let rare_ring = search_wiki_instant("Woe Wrap — Breach Ring", &WikiSearchOptions::default());
        assert!(
            rare_ring.entries.first().is_some_and(|e| e.name.contains("Breach Ring")),
            "rare item title must fall back to Breach Ring, got {:?}",
            rare_ring.entries.first().map(|e| &e.name)
        );
        assert!(get_wiki_entry_by_id("Woe Wrap — Breach Ring").is_some());

        // 6) Anoint shorthand search works for `ms`, `es`, `ele res`, `crit`!
        assert!(!search_anoint_recipes("ms").is_empty());
        assert!(!search_anoint_recipes("ele res").is_empty());
        assert!(!search_anoint_recipes("crit").is_empty());
    }

    #[test]
    fn mediawiki_fallback_trade2_catalog_and_live_merge_work_end_to_end() {
        // 1) MediaWiki search JSON parser filters meta pages and keeps redirects
        let mw_json = serde_json::json!({
            "query": {
                "search": [
                    {"title": "Version 0.2.0", "snippet": "Changed Scattershot"},
                    {"title": "Multishot I", "redirecttitle": "Scattershot", "snippet": "Supports projectiles"},
                    {"title": "Viper Napuatzi", "snippet": "Viper Napuatzi is a unique boss in Act 3 Utzaal."}
                ]
            }
        });
        let hits = parse_mediawiki_search_json(&mw_json);
        assert_eq!(hits.len(), 2, "Version 0.2.0 meta page must be filtered out");
        assert_eq!(hits[0].title, "Multishot I");
        assert_eq!(hits[0].redirect_title.as_deref(), Some("Scattershot"));

        let boss_entry = build_mediawiki_fallback_entry(
            &hits[1],
            "Viper Napuatzi is a unique boss encountered in Utzaal during Act 3.",
            InfoDbFilter::All,
        )
        .expect("boss entry built");
        assert_eq!(boss_entry.entry_kind, DbEntryKind::Boss);
        assert_eq!(boss_entry.wiki_category(), WikiCategory::Boss);
        assert!(boss_entry.extra_notes.is_some());

        // 2) Official Trade2 ItemCatalog fallback finds normal bases, uniques, apostrophe-free & rare titles!
        let mut catalog = crate::trade::ItemCatalog::default();
        catalog
            .bases_lower
            .insert("ornate plate".into(), "Ornate Plate".into());
        catalog
            .bases_lower
            .insert("linen belt".into(), "Linen Belt".into());
        catalog
            .uniques_lower
            .insert("atziri's disdain".into(), "Atziri's Disdain".into());

        let cat_ornate = search_trade_item_catalog(
            &catalog,
            "Woe Wrap — Ornate Plate",
            Some("Ornate Plate"),
            InfoDbFilter::All,
            10,
        );
        assert_eq!(cat_ornate.len(), 1);
        assert_eq!(cat_ornate[0].name, "Ornate Plate");
        assert_eq!(cat_ornate[0].wiki_category(), WikiCategory::ItemBase);

        let cat_atziri = search_trade_item_catalog(
            &catalog,
            "Atziris Disdain",
            None,
            InfoDbFilter::Unique,
            10,
        );
        assert_eq!(cat_atziri.len(), 1);
        assert_eq!(cat_atziri[0].name, "Atziri's Disdain");
        assert_eq!(cat_atziri[0].entry_kind, DbEntryKind::Unique);

        // 3) `should_fetch_live_wiki` & `merge_wiki_results` keep live hits ranked #1 without wiping offline hits
        let instant_ornate = search_wiki_instant("Ornate Plate", &WikiSearchOptions::default());
        assert!(
            should_fetch_live_wiki("Ornate Plate", &instant_ornate),
            "Ornate Plate is not in static catalog so live wiki fallback MUST trigger!"
        );
        let instant_hoa = search_wiki_instant("Herald of Ash", &WikiSearchOptions::default());
        assert!(
            !should_fetch_live_wiki("Herald of Ash", &instant_hoa),
            "Exact offline hit Herald of Ash does not need unnecessary live fetch"
        );
        let merged = merge_wiki_results(
            instant_ornate.entries,
            cat_ornate,
            "Ornate Plate",
            None,
            InfoDbFilter::All,
            false,
            WikiSortMode::Relevance,
            40,
        );
        assert_eq!(merged[0].name, "Ornate Plate");
    }

    #[test]
    fn poe2_re_five_mode_regex_builder_multi_chunk_partitioner_and_archetype_prefill_work() {
        // 1) All 5 RegexToolTab modes populate verified shortest-token entries with balanced quotes
        for &tab in RegexToolTab::ALL {
            let opts = regex_mod_options_for_tab(tab);
            assert!(
                opts.len() >= 8,
                "expected >=8 curated mod options in {tab:?}, got {}",
                opts.len()
            );
            let mut builder = RegexBuilderState {
                active_tab: tab,
                ..Default::default()
            };
            for opt in &opts {
                assert!(!opt.token.is_empty() && !opt.token.contains('"'));
                let st = builder.toggle_mod(opt.id);
                assert_ne!(st, TriModState::Off);
            }
            let built = builder.build();
            assert!(!built.chunks.is_empty());
            for chunk in &built.chunks {
                assert!(
                    chunk.chars().count() <= POE2_STASH_REGEX_MAX_CHARS,
                    "chunk exceeded 248 chars ({}): {chunk}",
                    chunk.chars().count()
                );
                assert_eq!(
                    chunk.chars().filter(|&c| c == '"').count() % 2,
                    0,
                    "unbalanced quotes in chunk: {chunk}"
                );
            }
            // Zero dropped tokens: every selected option token appears in at least one chunk!
            let combined = built.chunks.join(" ");
            for opt in &opts {
                assert!(
                    combined.contains(opt.token),
                    "token '{}' for '{}' was dropped from chunks: {:?}",
                    opt.token,
                    opt.id,
                    built.chunks
                );
            }
        }

        // 2) Multi-chunk splitter partitions oversized 50-token selections across chunks without dropping ANY token!
        let inc_list: Vec<String> = (0..22).map(|i| format!("include_mod_token_{i:02}")).collect();
        let exc_list: Vec<String> = (0..22).map(|i| format!("exclude_rip_token_{i:02}")).collect();
        let spec = StashRegexSpec {
            min_waystone_tier: Some(15),
            include_all: vec!["spirit".to_string()],
            include_any: inc_list.clone(),
            exclude_any: exc_list.clone(),
            max_chars: POE2_STASH_REGEX_MAX_CHARS,
        };
        let res = build_poe2_stash_regex(&spec);
        assert!(res.truncated);
        assert!(res.chunks.len() >= 3, "expected >=3 chunks, got {}", res.chunks.len());
        for (idx, ch) in res.chunks.iter().enumerate() {
            let len = ch.chars().count();
            assert!(
                len <= POE2_STASH_REGEX_MAX_CHARS,
                "chunk #{idx} len {len} > 248: {ch}"
            );
            assert_eq!(ch.chars().filter(|&c| c == '"').count() % 2, 0);
        }
        let all_chunks_joined = res.chunks.join(" ");
        for tok in inc_list.iter().chain(exc_list.iter()) {
            assert!(
                all_chunks_joined.contains(tok),
                "multi-chunk splitter lost token '{tok}'"
            );
        }

        // 3) Build-archetype danger prefill + preset save/delete
        let mut builder = RegexBuilderState::default();
        builder.apply_archetype_prefill(WaystoneBuildArchetype::ChaosInoculation);
        assert_eq!(
            builder.state_for("ws-avoid-extra-chaos"),
            TriModState::Off,
            "CI must not exclude free Extra Chaos Damage"
        );
        assert_eq!(builder.state_for("ws-avoid-max-res"), TriModState::Exclude);
        builder.min_waystone_tier = Some(15);
        let saved = builder.save_current_preset("My CI T15+").expect("preset saved");
        assert_eq!(saved.tab, RegexToolTab::Waystones);
        assert!(saved.chunks[0].contains("tier: 1[56]"));
        assert!(builder.remove_preset(0));
    }

    #[test]
    fn unified_7_pinnacle_cheat_cards_live_entry_cost_and_50_anoints_gem_synergies_work() {
        use crate::trade::{EconomyDatabase, EconomyItem};

        // 1) Verify all 7 Unified Pinnacle Cheat Cards, audited Arbiter fixes & drop cross-links
        let cards = pinnacle_cheat_cards();
        assert_eq!(cards.len(), 7);

        let arbiter = lookup_pinnacle_cheat_card("the-arbiter-of-ash").expect("Arbiter card");
        assert_eq!(
            arbiter.entry_keys,
            &[
                ("Ancient Crisis Fragment", 1),
                ("Faded Crisis Fragment", 1),
                ("Weathered Crisis Fragment", 1),
            ]
        );
        assert!(arbiter
            .exclusive_drops
            .iter()
            .any(|d| d.name == "Sine Aequo" && d.base_type == "Grand Manchettes"));
        assert!(arbiter
            .exclusive_drops
            .iter()
            .any(|d| d.name == "Solus Ipse" && d.base_type == "Grand Visage"));
        assert_eq!(arbiter.exclusive_drops.len(), 7);

        for card in cards {
            assert!(!card.defense_checklist.is_empty());
            assert!(card.lethal_cues.len() >= 3);
            assert!(card.exclusive_drops.len() >= 4);
            let boss_entry = get_wiki_entry_by_id(card.boss_id).expect("boss entry indexed");
            assert!(boss_entry
                .boss_details
                .as_ref()
                .and_then(|bd| bd.pinnacle_card)
                .is_some());
            for drop in card.exclusive_drops {
                assert!(
                    get_wiki_entry_by_id(drop.wiki_id).is_some(),
                    "Pinnacle drop '{}' wiki_id '{}' must resolve in O(1)",
                    drop.name,
                    drop.wiki_id
                );
            }
        }

        // 2) Live Pinnacle entry cost calculator (3-fragment sum + 300-splinter fallback)
        let mk_item = |name: &str, cat: &str, div: f64, vol: f64, chg7d: f64| EconomyItem {
            name: name.to_string(),
            category: cat.to_string(),
            variant: None,
            primary_value_div: div,
            volume_div: vol,
            max_volume_currency: "div".to_string(),
            max_volume_rate: div,
            sparkline_change: chg7d,
            sparkline: vec![0.0, 5.0, 10.0, 14.0, 18.0, 20.0, chg7d],
        };
        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: 1,
            divine_to_exalted: 200.0,
            divine_to_chaos: 20.0,
            items: vec![
                mk_item("Ancient Crisis Fragment", "Fragments", 0.35, 120.0, 10.0),   // 70 ex
                mk_item("Faded Crisis Fragment", "Fragments", 0.25, 110.0, 8.0),      // 50 ex
                mk_item("Weathered Crisis Fragment", "Fragments", 0.325, 115.0, 5.0), // 65 ex -> sum = 185 ex
                mk_item("Breach Splinter", "Breach", 0.001, 400.0, 4.0),              // 0.2 ex * 300 = 60 ex fallback!
                mk_item("An Audience with the King", "Ritual", 1.5, 95.0, 18.0),      // 300 ex (1.5 div)
                mk_item("Diluted Liquid Guilt", "Delirium", 0.005, 80.0, 0.0),        // 1 ex
                mk_item("Diluted Liquid Ire", "Delirium", 0.0025, 80.0, 0.0),         // 0.5 ex
                mk_item("Liquid Disgust", "Delirium", 0.03, 70.0, 5.0),               // 6 ex
                mk_item("Distilled Fear", "Delirium", 0.12, 90.0, 12.0),              // 24 ex
                mk_item("Concentrated Liquid Suffering", "Delirium", 0.35, 60.0, 15.0), // 70 ex
                mk_item("Concentrated Liquid Isolation", "Delirium", 0.80, 75.0, 22.0), // 160 ex
                mk_item("Ingenuity", "UniqueAccessories", 18.0, 950.0, 24.0),
            ],
        };

        let all_costs = compute_pinnacle_entry_cost(&eco);
        assert_eq!(all_costs.len(), 7);
        let arb_cost = all_costs
            .iter()
            .find(|c| c.boss_id == "the-arbiter-of-ash")
            .unwrap();
        assert!(arb_cost.priced);
        assert!((arb_cost.total_ex - 185.0).abs() < 0.01);
        assert_eq!(arb_cost.chip_label, "Arbiter · 185 ex");

        // Xesht has no direct Breachstone row in `eco`, so 300x Breach Splinter fallback prices it at 60 ex!
        let xesht_cost = all_costs
            .iter()
            .find(|c| c.boss_id == "xesht-we-that-are-one")
            .unwrap();
        assert!(xesht_cost.priced);
        assert!((xesht_cost.total_ex - 60.0).abs() < 0.01);

        // 3) 51 Anoint Recipes + Live 3-Emotion Pricing & 3-Budget-Tier Advisor
        assert_eq!(anoint_recipes().len(), 51);
        let tiered = recommend_anoints_by_budget_tier(
            AnointBuildArchetype::CasterSpell,
            Some(&eco),
            5,
        );
        assert!(!tiered[0].1.is_empty(), "Budget (<10 ex) Caster anoints");
        assert!(!tiered[1].1.is_empty(), "Value Midgame (10-80 ex) Caster anoints");
        assert!(!tiered[2].1.is_empty(), "BiS Chase (>80 ex) Caster anoints");

        let open_mind = tiered[0]
            .1
            .iter()
            .find(|r| r.recipe.notable == "Open Mind")
            .expect("Open Mind in Budget tier");
        assert!(open_mind.is_live_priced);
        assert!((open_mind.cost_ex - 2.5).abs() < 0.01); // 1 + 1 + 0.5 ex
        assert_eq!(open_mind.decanter_sequence, "[1st Guilt · 2nd Guilt · 3rd Ire]");

        // 4) BiS 5-Support + 2-Spirit Gem Synergies resolve 100% through `resolve_wiki_link`
        let mut gem_count = 0usize;
        for entry in static_wiki_entries() {
            if let Some(gm) = entry.gem_meta {
                gem_count += 1;
                for &sup in gm.top_supports {
                    assert!(
                        resolve_wiki_link(sup).is_some() || get_wiki_entry_by_id(sup).is_some(),
                        "Support chip '{sup}' on gem '{}' must resolve as a clickable wiki link",
                        entry.name
                    );
                }
                for &sp in gm.paired_spirit_gems {
                    assert!(
                        resolve_wiki_link(sp).is_some() || get_wiki_entry_by_id(sp).is_some(),
                        "Spirit gem chip '{sp}' on gem '{}' must resolve as a clickable wiki link",
                        entry.name
                    );
                }
            }
        }
        assert!(gem_count >= 38);
        assert!(lookup_gem_synergies("Spark").is_some());

        // 5) Chase Unique Meta Demand single-fact line
        let insight = evaluate_meta_demand_insight("Ingenuity — Utility Belt", Some(&eco))
            .expect("Ingenuity meta insight");
        assert!(insight.is_high_velocity);
        assert!(insight.is_strong_mover);
        assert!(insight.single_fact_line.contains("High meta demand"));
        assert!(insight.single_fact_line.contains("+24% 7d"));
        assert!(insight.single_fact_line.contains("Core on Stormweaver Spark"));

        // 6) Speed gate: Pinnacle entry pricing + 50-anoint live scoring + 5-tab regex build < 1 ms
        let bench_spec = StashRegexSpec {
            min_waystone_tier: Some(15),
            include_any: (0..12).map(|i| format!("bench_inc_tok_{i}")).collect(),
            exclude_any: (0..12).map(|i| format!("bench_exc_tok_{i}")).collect(),
            ..Default::default()
        };
        let t0 = Instant::now();
        for _ in 0..100 {
            std::hint::black_box(compute_pinnacle_entry_cost(&eco));
            std::hint::black_box(recommend_anoints_by_budget_tier(
                AnointBuildArchetype::CasterSpell,
                Some(&eco),
                4,
            ));
            std::hint::black_box(build_poe2_stash_regex(&bench_spec));
        }
        let avg_us = t0.elapsed().as_micros() as f64 / 100.0;
        let max_us = if cfg!(debug_assertions) { 1_500.0 } else { 300.0 };
        assert!(
            avg_us < max_us,
            "combined Pinnacle + 50-Anoint + Multi-Chunk Regex took {avg_us:.1} µs (budget < {max_us:.0} µs)"
        );
    }

    #[test]
    #[ignore]
    fn live_poe2wiki_smoke() {
        let mut client = WikiDbClient::new();
        for (q, filter) in [
            ("Ornate Plate", InfoDbFilter::All),
            ("Woe Wrap — Ornate Plate", InfoDbFilter::All),
            ("Linen Belt", InfoDbFilter::All),
            ("Atziris Disdain", InfoDbFilter::Unique),
            ("Scattershot", InfoDbFilter::Gems),
            ("Expert Dualstring Bow", InfoDbFilter::All),
            ("Viper Napuatzi", InfoDbFilter::BossOrMob),
            ("Candlemaker", InfoDbFilter::All),
            ("The Coming Calamity", InfoDbFilter::All),
            ("Hammer of the Gods", InfoDbFilter::Gems),
        ] {
            std::thread::sleep(Duration::from_millis(1600));
            let res = client.search(q, filter).expect("live poe2wiki query failed");
            assert!(
                !res.entries.is_empty(),
                "expected matches for query={q} filter={filter:?}"
            );
            if q == "Ornate Plate" || q == "Woe Wrap — Ornate Plate" {
                assert!(
                    res.entries.iter().any(|e| e.name.eq_ignore_ascii_case("Ornate Plate")),
                    "expected Ornate Plate for '{q}', got {:?}",
                    res.entries.iter().take(5).map(|e| &e.name).collect::<Vec<_>>()
                );
            }
            if q == "Linen Belt" {
                assert!(
                    res.entries.iter().any(|e| e.name.eq_ignore_ascii_case("Linen Belt")),
                    "expected Linen Belt, got {:?}",
                    res.entries.iter().take(5).map(|e| &e.name).collect::<Vec<_>>()
                );
            }
            if q == "Atziris Disdain" || q == "Atziri's Disdain" {
                assert!(
                    res.entries.iter().any(|e| e.name.eq_ignore_ascii_case("Atziri's Disdain")),
                    "expected Atziri's Disdain for '{q}', got {:?}",
                    res.entries.iter().take(5).map(|e| &e.name).collect::<Vec<_>>()
                );
            }
            if q == "Scattershot" {
                assert!(
                    res.entries.iter().any(|e| e.name.contains("Multishot")),
                    "expected Scattershot redirect to Multishot, got {:?}",
                    res.entries.iter().take(5).map(|e| &e.name).collect::<Vec<_>>()
                );
            }
            if q == "Viper Napuatzi" {
                assert!(
                    res.entries.iter().any(|e| e.name.contains("Viper Napuatzi")),
                    "expected live boss Viper Napuatzi, got {:?}",
                    res.entries.iter().take(5).map(|e| &e.name).collect::<Vec<_>>()
                );
            }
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
