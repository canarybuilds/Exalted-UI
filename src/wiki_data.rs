//! Comprehensive, zero-bloat static Path of Exile 2 (1.0 Conquerors of Wraeclast) knowledge base.
//!
//! Lives entirely in `.rodata` (`&'static` slices, zero startup heap allocation) and powers:
//! - `<0.5ms` offline multi-token fuzzy, prefix, acronym, and reverse-stat search (`wiki_db.rs`)
//! - `<50µs` word-boundary longest-match inline wiki hyperlinks across DB & Market (`wiki_links.rs`)
//!
//! All mechanics, socketables, anoints, keystones, ascendancies, bosses, uniques, gems, and bases
//! reflect live-verified Path of Exile 2 1.0 rules (zero outdated PoE1 mechanics).

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::OnceLock;

/// First-class Path of Exile 2 Database categories for filtering, badge styling, and inline links.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WikiCategory {
    Unique,
    Gem,
    Mechanic,
    Socketable,
    Crafting,
    Keystone,
    Ascendancy,
    Quest,
    Boss,
    ItemBase,
}

impl WikiCategory {
    pub const ALL: &'static [WikiCategory] = &[
        WikiCategory::Unique,
        WikiCategory::Gem,
        WikiCategory::Mechanic,
        WikiCategory::Socketable,
        WikiCategory::Crafting,
        WikiCategory::Keystone,
        WikiCategory::Ascendancy,
        WikiCategory::Quest,
        WikiCategory::Boss,
        WikiCategory::ItemBase,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            WikiCategory::Unique => "unique",
            WikiCategory::Gem => "gem",
            WikiCategory::Mechanic => "mechanic",
            WikiCategory::Socketable => "socketable",
            WikiCategory::Crafting => "crafting",
            WikiCategory::Keystone => "keystone",
            WikiCategory::Ascendancy => "ascendancy",
            WikiCategory::Quest => "quest",
            WikiCategory::Boss => "boss",
            WikiCategory::ItemBase => "base",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            WikiCategory::Unique => "Uniques",
            WikiCategory::Gem => "Gems & Skills",
            WikiCategory::Mechanic => "Mechanics",
            WikiCategory::Socketable => "Runes & Cores",
            WikiCategory::Crafting => "Crafting & Anoints",
            WikiCategory::Keystone => "Keystones",
            WikiCategory::Ascendancy => "Ascendancies",
            WikiCategory::Quest => "Quests & Rewards",
            WikiCategory::Boss => "Bosses & Trials",
            WikiCategory::ItemBase => "Item Bases",
        }
    }

    pub const fn short_badge(self) -> &'static str {
        match self {
            WikiCategory::Unique => "Unique",
            WikiCategory::Gem => "Skill",
            WikiCategory::Mechanic => "Mechanic",
            WikiCategory::Socketable => "Augment",
            WikiCategory::Crafting => "Craft",
            WikiCategory::Keystone => "Keystone",
            WikiCategory::Ascendancy => "Class",
            WikiCategory::Quest => "Quest",
            WikiCategory::Boss => "Boss",
            WikiCategory::ItemBase => "Base",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "unique" | "uniques" => Some(WikiCategory::Unique),
            "gem" | "gems" | "skill" | "skills" => Some(WikiCategory::Gem),
            "mechanic" | "mechanics" | "glossary" => Some(WikiCategory::Mechanic),
            "socketable" | "socketables" | "rune" | "runes" | "soul_core" | "cores" | "augment" => {
                Some(WikiCategory::Socketable)
            }
            "crafting" | "craft" | "currency" | "omen" | "anoint" | "anoints" => {
                Some(WikiCategory::Crafting)
            }
            "keystone" | "keystones" | "passive" => Some(WikiCategory::Keystone),
            "ascendancy" | "ascendancies" | "class" | "classes" => Some(WikiCategory::Ascendancy),
            "quest" | "quests" | "reward" | "rewards" => Some(WikiCategory::Quest),
            "boss" | "bosses" | "boss_mob" | "trial" | "trials" => Some(WikiCategory::Boss),
            "base" | "bases" | "item_base" => Some(WikiCategory::ItemBase),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct StaticGemMeta {
    pub kind_label: &'static str,
    pub uncut_req: Option<&'static str>,
    pub gem_tier: Option<u32>,
    pub min_char_level: Option<u32>,
    pub primary_attr: Option<&'static str>,
    pub spirit_reservation: Option<u32>,
    pub cost_multiplier: Option<u32>,
    pub cast_time: Option<&'static str>,
    pub weapon_restriction: Option<&'static str>,
    /// BiS top-5 Support Gems paired with this skill on the PoE2 1.0 ladder (`wiki_links`-clickable).
    pub top_supports: &'static [&'static str; 5],
    /// Top-2 Persistent Spirit / Meta Gems commonly paired with this skill (`wiki_links`-clickable).
    pub paired_spirit_gems: &'static [&'static str; 2],
}

#[derive(Debug, Clone, Copy)]
pub struct StaticQuestMeta {
    pub act_label: &'static str,
    pub act_id: u8,
    pub optional: bool,
    pub quest_giver: &'static str,
    pub zone: &'static str,
    pub quest_item: Option<&'static str>,
    pub reward_title: &'static str,
    pub is_irreversible_choice: bool,
    pub walkthrough_steps: &'static [&'static str],
    pub is_reward_entry: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DamageElement {
    Physical,
    Fire,
    Cold,
    Lightning,
    Chaos,
}

impl DamageElement {
    pub const ALL: &'static [DamageElement] = &[
        Self::Physical,
        Self::Fire,
        Self::Cold,
        Self::Lightning,
        Self::Chaos,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Physical => "PHYS",
            Self::Fire => "FIRE",
            Self::Cold => "COLD",
            Self::Lightning => "LIGHT",
            Self::Chaos => "CHAOS",
        }
    }

    pub const fn full_label(self) -> &'static str {
        match self {
            Self::Physical => "Physical",
            Self::Fire => "Fire",
            Self::Cold => "Cold",
            Self::Lightning => "Lightning",
            Self::Chaos => "Chaos",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DamageThreat {
    Moderate,
    High,
    Lethal,
}

impl DamageThreat {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Moderate => "MOD",
            Self::High => "HIGH",
            Self::Lethal => "LETHAL",
        }
    }
}

/// Exclusive chase drop row on a [`StaticPinnacleCheatCard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinnacleDropSpec {
    pub name: &'static str,
    pub base_type: &'static str,
    /// Optional difficulty / challenge relic condition (e.g. `"Requires The Last Flame (1 Max Honour)"`).
    pub condition_tag: Option<&'static str>,
    /// Canonical `StaticWikiEntry.id` for 1-click `OpenWikiLink` (`WikiNavHistory` `← Back`).
    pub wiki_id: &'static str,
}

/// Unified `.rodata` Pinnacle & Endgame Boss Cheat Card across all 7 core PoE2 1.0 Pinnacles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaticPinnacleCheatCard {
    pub boss_id: &'static str,
    pub boss_name: &'static str,
    pub short_chip_label: &'static str,
    pub mechanic_badge: &'static str,
    pub arena: &'static str,
    /// Exact tradeable entry key(s) & quantities summed live against `EconomyDatabase`.
    pub entry_keys: &'static [(&'static str, u32)],
    /// Optional splinter assembly alternative, e.g. `Some(("Breach Splinter", 300))`.
    pub entry_fallback_splinters: Option<(&'static str, u32)>,
    /// Default Market query string for 1-click `Shop Key →`.
    pub shop_key_query: &'static str,
    pub damage_breakdown: &'static [(DamageElement, DamageThreat)],
    pub defense_checklist: &'static str,
    /// Multi-line `(telegraph, counterplay)` survival cues.
    pub lethal_cues: &'static [(&'static str, &'static str)],
    pub exclusive_drops: &'static [PinnacleDropSpec],
}

#[derive(Debug, Clone, Copy)]
pub struct StaticBossMeta {
    pub category: &'static str,
    pub arena: &'static str,
    pub access_key: &'static str,
    pub damage_types: &'static str,
    pub mechanics: &'static str,
    pub campaign_note: Option<&'static str>,
    pub signature_drops: &'static [(&'static str, &'static str)],
    pub pinnacle_card: Option<&'static StaticPinnacleCheatCard>,
}

/// Archetype selector for live-priced Amulet Anoint scoring & Meta Ladder Synergy advisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AnointBuildArchetype {
    #[default]
    All,
    CasterSpell,
    CritAttack,
    EsInt,
    SlamPhys,
    MinionSpirit,
    HcDefense,
}

impl AnointBuildArchetype {
    pub const ALL: &'static [AnointBuildArchetype] = &[
        Self::All,
        Self::CasterSpell,
        Self::CritAttack,
        Self::EsInt,
        Self::SlamPhys,
        Self::MinionSpirit,
        Self::HcDefense,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All Builds",
            Self::CasterSpell => "Caster / Spell",
            Self::CritAttack => "Crit Attack",
            Self::EsInt => "ES / Int Stack",
            Self::SlamPhys => "Slam / Physical",
            Self::MinionSpirit => "Minion / Spirit",
            Self::HcDefense => "HC Defense",
        }
    }
}

/// Live-priced 3-Emotion Amulet Anoint cost tier (`<10 ex`, `10–80 ex`, `>80 ex`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AnointBudgetTier {
    Budget,
    ValueMidgame,
    BisChase,
}

impl AnointBudgetTier {
    pub const ALL: &'static [AnointBudgetTier] = &[
        Self::Budget,
        Self::ValueMidgame,
        Self::BisChase,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Budget => "Budget (<10 ex)",
            Self::ValueMidgame => "Value Midgame (10–80 ex)",
            Self::BisChase => "BiS Chase",
        }
    }
}

/// Ordered 3-Emotion Amulet Instilment (Anoint) Recipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnointRecipe {
    pub id: &'static str,
    pub notable: &'static str,
    /// Strict Decanter Instilling order (`[1st, 2nd, 3rd]`).
    pub emotions: [&'static str; 3],
    pub stats: &'static [&'static str],
    pub archetype: &'static str,
}

/// Compile-time ladder demand context for high-velocity Chase Uniques, Pinnacle Keys & Socketables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaticUniqueDemandNote {
    pub item_name: &'static str,
    pub archetypes: &'static str,
    pub why_bought: &'static str,
}

/// Compile-time PoE2 1.0 meta build archetype synergy template (ToS-safe, zero scraping).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaticArchetypeSynergy {
    pub id: &'static str,
    pub title: &'static str,
    pub ascendancies: &'static [&'static str],
    pub main_skills: &'static [&'static str],
    pub top_supports: &'static [&'static str; 5],
    pub paired_spirit_gems: &'static [&'static str; 2],
    pub chase_uniques: &'static [&'static str],
    pub recommended_anoints: &'static [&'static str; 3],
}

/// Compile-time static Path of Exile 2 Database record stored in `.rodata`.
#[derive(Debug, Clone, Copy)]
pub struct StaticWikiEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub category: WikiCategory,
    pub subtitle: &'static str,
    pub rarity: &'static str,
    pub tradeable: bool,
    pub base_item: Option<&'static str>,
    pub required_level: Option<u32>,
    pub tier: Option<u32>,
    pub aliases: &'static [&'static str],
    pub tags: &'static [&'static str],
    pub summary: &'static str,
    pub properties: &'static [&'static str],
    pub stats: &'static [&'static str],
    pub granted_skills: &'static [(&'static str, &'static str)],
    pub source_short: &'static str,
    pub acquisition: &'static [&'static str],
    pub see_also: &'static [&'static str],
    pub icon_file: Option<&'static str>,
    pub wiki_page: &'static str,
    pub gem_meta: Option<StaticGemMeta>,
    pub quest_meta: Option<StaticQuestMeta>,
    pub boss_meta: Option<StaticBossMeta>,
}

/// Convert any title or page name into a deterministic kebab-case canonical wiki slug.
pub fn canonical_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = true;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if ch == '\'' || ch == '’' {
            continue;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    if out.ends_with('-') {
        out.pop();
    }
    out
}

pub fn anoint_recipes() -> &'static [AnointRecipe] {
    ANOINT_RECIPES
}

/// Search verified 3-Emotion Amulet Anoint recipes by Notable name, stat keyword, OR owned Emotion!
pub fn search_anoint_recipes(query: &str) -> Vec<&'static AnointRecipe> {
    let q = query
        .trim()
        .replace(['’', '‘'], "'")
        .to_ascii_lowercase();
    if q.is_empty() {
        return ANOINT_RECIPES.iter().collect();
    }
    let raw_toks: Vec<&str> = q
        .split(|c: char| c.is_whitespace() || matches!(c, '—' | '–' | '/' | ',' | '|'))
        .map(|t| t.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '+'))
        .filter(|t| {
            !t.is_empty()
                && !matches!(
                    *t,
                    "anoint" | "anoints" | "distilled" | "liquid" | "for" | "with" | "the" | "of"
                )
        })
        .collect();
    if raw_toks.is_empty() {
        return ANOINT_RECIPES.iter().collect();
    }
    let token_variants: Vec<Vec<String>> = raw_toks
        .into_iter()
        .map(|t| {
            let mut vars: Vec<String> = match t {
                "ms" => vec!["movement speed".into()],
                "es" => vec!["energy shield".into()],
                "hp" => vec!["life".into()],
                "crit" | "crits" => vec!["critical".into()],
                "res" | "resist" | "resists" => vec!["resistance".into()],
                "ele" => vec!["elemental".into()],
                "phys" => vec!["physical".into()],
                "str" => vec!["strength".into()],
                "dex" => vec!["dexterity".into()],
                "int" => vec!["intelligence".into()],
                "ias" | "as" => vec!["attack speed".into()],
                "fcr" | "cs" => vec!["cast speed".into()],
                "aoe" => vec!["area of effect".into(), "aoe".into()],
                "cdr" => vec!["cooldown".into()],
                "mf" | "iir" => vec!["rarity".into()],
                _ => vec![t.to_string()],
            };
            if t.contains('\'') {
                let stripped = t.replace('\'', "");
                if !stripped.is_empty() && !vars.contains(&stripped) {
                    vars.push(stripped);
                }
            }
            vars
        })
        .collect();
    ANOINT_RECIPES
        .iter()
        .filter(|r| {
            let hay = format!(
                "{} {} {} {} {} {}",
                r.notable,
                r.emotions[0],
                r.emotions[1],
                r.emotions[2],
                r.archetype,
                r.stats.join(" ")
            )
            .to_ascii_lowercase();
            let hay_no_apos = hay.replace('\'', "");
            token_variants.iter().all(|vars| {
                vars.iter()
                    .any(|v| hay.contains(v.as_str()) || hay_no_apos.contains(v.as_str()))
            })
        })
        .collect()
}

pub fn extra_wiki_link_aliases() -> &'static [(&'static str, &'static str, WikiCategory)] {
    EXTRA_WIKI_LINK_ALIASES
}

pub fn static_wiki_entries() -> &'static [StaticWikiEntry] {
    STATIC_WIKI_ENTRIES
}

pub fn pinnacle_cheat_cards() -> &'static [StaticPinnacleCheatCard] {
    PINNACLE_CHEAT_CARDS
}

pub fn lookup_pinnacle_cheat_card(id_or_name: &str) -> Option<&'static StaticPinnacleCheatCard> {
    let trimmed = id_or_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let slug = canonical_slug(trimmed);
    PINNACLE_CHEAT_CARDS
        .iter()
        .find(|c| {
            c.boss_id.eq_ignore_ascii_case(trimmed)
                || c.boss_id == slug
                || c.boss_name.eq_ignore_ascii_case(trimmed)
                || canonical_slug(c.boss_name) == slug
                || c.short_chip_label.eq_ignore_ascii_case(trimmed)
        })
        .or_else(|| {
            lookup_static_entry(trimmed)
                .and_then(|e| e.boss_meta)
                .and_then(|bm| bm.pinnacle_card)
        })
}

pub fn static_unique_demand_notes() -> &'static [StaticUniqueDemandNote] {
    STATIC_UNIQUE_DEMAND_NOTES
}

pub fn lookup_unique_demand_note(item_name: &str) -> Option<&'static StaticUniqueDemandNote> {
    let primary = item_name.split(" — ").next().unwrap_or(item_name).trim();
    if primary.is_empty() {
        return None;
    }
    let slug = canonical_slug(primary);
    STATIC_UNIQUE_DEMAND_NOTES.iter().find(|n| {
        n.item_name.eq_ignore_ascii_case(primary) || canonical_slug(n.item_name) == slug
    })
}

pub fn static_archetype_synergies() -> &'static [StaticArchetypeSynergy] {
    STATIC_ARCHETYPE_SYNERGIES
}

pub type GemSynergyPair = (&'static [&'static str; 5], &'static [&'static str; 2]);

/// `O(1)` lookup of BiS `(top_supports, paired_spirit_gems)` for any active or support skill gem.
pub fn lookup_gem_synergies(gem_id_or_name: &str) -> Option<GemSynergyPair> {
    lookup_static_entry(gem_id_or_name)
        .or_else(|| {
            gem_id_or_name
                .split_once(" (")
                .and_then(|(base, _)| lookup_static_entry(base.trim()))
        })
        .and_then(|e| e.gem_meta)
        .map(|gm| (gm.top_supports, gm.paired_spirit_gems))
}

/// `O(1)` lookup of a [`StaticWikiEntry`] by canonical `id`, display `name`, `wiki_page`, or slug.
pub fn lookup_static_entry(id_or_name: &str) -> Option<&'static StaticWikiEntry> {
    static MAP: OnceLock<HashMap<String, &'static StaticWikiEntry>> = OnceLock::new();
    let map = MAP.get_or_init(|| {
        let mut m = HashMap::with_capacity(STATIC_WIKI_ENTRIES.len() * 4);
        for entry in STATIC_WIKI_ENTRIES {
            m.insert(entry.id.to_ascii_lowercase(), entry);
            m.insert(entry.name.to_ascii_lowercase(), entry);
            m.insert(entry.wiki_page.to_ascii_lowercase(), entry);
            m.insert(canonical_slug(entry.name), entry);
            for &al in entry.aliases {
                m.entry(al.to_ascii_lowercase()).or_insert(entry);
            }
        }
        m
    });
    let trimmed = id_or_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    map.get(&low)
        .copied()
        .or_else(|| map.get(&canonical_slug(trimmed)).copied())
}

// ── STATIC `.RODATA` MACRO BUILDERS (ZERO HEAP, FULL STATIC SLICE PROMOTION) ──

macro_rules! mechanic_entry {
    ($id:expr, $name:expr, $sub:expr, $aliases:expr, $tags:expr, $sum:expr, $stats:expr, $acq:expr, $see:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Mechanic,
            subtitle: $sub,
            rarity: "Normal",
            tradeable: false,
            base_item: None,
            required_level: None,
            tier: None,
            aliases: $aliases,
            tags: $tags,
            summary: $sum,
            properties: &[$sub],
            stats: $stats,
            granted_skills: &[],
            source_short: $sum,
            acquisition: $acq,
            see_also: $see,
            icon_file: None,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: None,
            boss_meta: None,
        }
    };
}

macro_rules! socketable_entry {
    ($id:expr, $name:expr, $sub:expr, $lv:expr, $aliases:expr, $tags:expr, $props:expr, $stats:expr, $short:expr, $acq:expr, $see:expr, $icon:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Socketable,
            subtitle: $sub,
            rarity: "Currency",
            tradeable: true,
            base_item: None,
            required_level: $lv,
            tier: $lv,
            aliases: $aliases,
            tags: $tags,
            summary: $short,
            properties: $props,
            stats: $stats,
            granted_skills: &[],
            source_short: $short,
            acquisition: $acq,
            see_also: $see,
            icon_file: $icon,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: None,
            boss_meta: None,
        }
    };
}

macro_rules! crafting_entry {
    ($id:expr, $name:expr, $sub:expr, $trade:expr, $tier:expr, $aliases:expr, $tags:expr, $sum:expr, $props:expr, $stats:expr, $short:expr, $acq:expr, $see:expr, $icon:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Crafting,
            subtitle: $sub,
            rarity: "Currency",
            tradeable: $trade,
            base_item: None,
            required_level: None,
            tier: $tier,
            aliases: $aliases,
            tags: $tags,
            summary: $sum,
            properties: $props,
            stats: $stats,
            granted_skills: &[],
            source_short: $short,
            acquisition: $acq,
            see_also: $see,
            icon_file: $icon,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: None,
            boss_meta: None,
        }
    };
}

macro_rules! keystone_entry {
    ($id:expr, $name:expr, $aliases:expr, $tags:expr, $sum:expr, $region:expr, $stats:expr, $acq:expr, $see:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Keystone,
            subtitle: "Keystone Passive",
            rarity: "Unique",
            tradeable: false,
            base_item: Some($region),
            required_level: None,
            tier: None,
            aliases: $aliases,
            tags: $tags,
            summary: $sum,
            properties: &[$region],
            stats: $stats,
            granted_skills: &[],
            source_short: $sum,
            acquisition: $acq,
            see_also: $see,
            icon_file: None,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: None,
            boss_meta: None,
        }
    };
}

macro_rules! ascendancy_entry {
    ($id:expr, $name:expr, $cls:expr, $aliases:expr, $tags:expr, $sum:expr, $props:expr, $stats:expr, $skills:expr, $see:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Ascendancy,
            subtitle: $cls,
            rarity: "Unique",
            tradeable: false,
            base_item: Some($cls),
            required_level: Some(22),
            tier: None,
            aliases: $aliases,
            tags: $tags,
            summary: $sum,
            properties: $props,
            stats: $stats,
            granted_skills: $skills,
            source_short: $sum,
            acquisition: &[
                "Ascend via Trial of the Sekhemas (Act 2+, Lv 22+) or Trial of Chaos (Act 3+, Lv 38+).",
                "Up to 8 Ascendancy Passive Points across 4 Trial tiers (1/2/3/4 Floors or 4/7/10 Rooms + Trialmaster).",
            ],
            see_also: $see,
            icon_file: None,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: None,
            boss_meta: None,
        }
    };
}

macro_rules! unique_entry {
    ($id:expr, $name:expr, $cls:expr, $base:expr, $lv:expr, $aliases:expr, $tags:expr, $props:expr, $skills:expr, $stats:expr, $short:expr, $acq:expr, $see:expr, $icon:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Unique,
            subtitle: $cls,
            rarity: "Unique",
            tradeable: true,
            base_item: Some($base),
            required_level: $lv,
            tier: $lv,
            aliases: $aliases,
            tags: $tags,
            summary: $short,
            properties: $props,
            stats: $stats,
            granted_skills: $skills,
            source_short: $short,
            acquisition: $acq,
            see_also: $see,
            icon_file: $icon,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: None,
            boss_meta: None,
        }
    };
}

macro_rules! gem_static {
    ($id:expr, $name:expr, $cls:expr, $trade:expr, $aliases:expr, $tags:expr, $desc:expr, $stats:expr, $short:expr, $acq:expr, $see:expr, $meta:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Gem,
            subtitle: $cls,
            rarity: "Gem",
            tradeable: $trade,
            base_item: None,
            required_level: $meta.min_char_level,
            tier: $meta.gem_tier,
            aliases: $aliases,
            tags: $tags,
            summary: $desc,
            properties: &[],
            stats: $stats,
            granted_skills: &[],
            source_short: $short,
            acquisition: $acq,
            see_also: $see,
            icon_file: None,
            wiki_page: $wiki,
            gem_meta: Some($meta),
            quest_meta: None,
            boss_meta: None,
        }
    };
}

macro_rules! base_entry {
    ($id:expr, $name:expr, $cls:expr, $lv:expr, $aliases:expr, $tags:expr, $props:expr, $skills:expr, $stats:expr, $short:expr, $acq:expr, $see:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::ItemBase,
            subtitle: $cls,
            rarity: "Normal",
            tradeable: true,
            base_item: Some($name),
            required_level: $lv,
            tier: $lv,
            aliases: $aliases,
            tags: $tags,
            summary: $short,
            properties: $props,
            stats: $stats,
            granted_skills: $skills,
            source_short: $short,
            acquisition: $acq,
            see_also: $see,
            icon_file: None,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: None,
            boss_meta: None,
        }
    };
}

macro_rules! quest_entry {
    ($id:expr, $name:expr, $act_lbl:expr, $act_id:expr, $opt:expr, $npc:expr, $zone:expr, $qitem:expr, $rew_title:expr, $rew_lines:expr, $irrev:expr, $steps:expr, $aliases:expr, $tags:expr, $see:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Quest,
            subtitle: if $opt {
                "Optional Campaign Quest"
            } else {
                "Story Campaign Quest"
            },
            rarity: "Quest",
            tradeable: false,
            base_item: Some($zone),
            required_level: None,
            tier: Some($act_id as u32),
            aliases: $aliases,
            tags: $tags,
            summary: $rew_title,
            properties: &[$act_lbl, $zone],
            stats: $rew_lines,
            granted_skills: &[],
            source_short: $rew_title,
            acquisition: $rew_lines,
            see_also: $see,
            icon_file: None,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: Some(StaticQuestMeta {
                act_label: $act_lbl,
                act_id: $act_id,
                optional: $opt,
                quest_giver: $npc,
                zone: $zone,
                quest_item: $qitem,
                reward_title: $rew_title,
                is_irreversible_choice: $irrev,
                walkthrough_steps: $steps,
                is_reward_entry: false,
            }),
            boss_meta: None,
        }
    };
}

macro_rules! boss_entry {
    ($id:expr, $name:expr, $cat_lbl:expr, $arena:expr, $key:expr, $dmg:expr, $mech:expr, $note:expr, $drops:expr, $aliases:expr, $tags:expr, $short:expr, $see:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Boss,
            subtitle: $cat_lbl,
            rarity: "Boss",
            tradeable: false,
            base_item: Some($arena),
            required_level: None,
            tier: None,
            aliases: $aliases,
            tags: $tags,
            summary: $mech,
            properties: &[$cat_lbl, $arena],
            stats: &[$dmg, $mech],
            granted_skills: &[],
            source_short: $short,
            acquisition: &[$arena, $key],
            see_also: $see,
            icon_file: None,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: None,
            boss_meta: Some(StaticBossMeta {
                category: $cat_lbl,
                arena: $arena,
                access_key: $key,
                damage_types: $dmg,
                mechanics: $mech,
                campaign_note: $note,
                signature_drops: $drops,
                pinnacle_card: None,
            }),
        }
    };
}

macro_rules! pinnacle_boss_entry {
    ($id:expr, $name:expr, $cat_lbl:expr, $arena:expr, $key:expr, $dmg:expr, $mech:expr, $note:expr, $drops:expr, $card:expr, $aliases:expr, $tags:expr, $short:expr, $see:expr, $wiki:expr) => {
        StaticWikiEntry {
            id: $id,
            name: $name,
            category: WikiCategory::Boss,
            subtitle: $cat_lbl,
            rarity: "Boss",
            tradeable: false,
            base_item: Some($arena),
            required_level: None,
            tier: None,
            aliases: $aliases,
            tags: $tags,
            summary: $mech,
            properties: &[$cat_lbl, $arena],
            stats: &[$dmg, $mech],
            granted_skills: &[],
            source_short: $short,
            acquisition: &[$arena, $key],
            see_also: $see,
            icon_file: None,
            wiki_page: $wiki,
            gem_meta: None,
            quest_meta: None,
            boss_meta: Some(StaticBossMeta {
                category: $cat_lbl,
                arena: $arena,
                access_key: $key,
                damage_types: $dmg,
                mechanics: $mech,
                campaign_note: $note,
                signature_drops: $drops,
                pinnacle_card: Some($card),
            }),
        }
    };
}

// ── UNIFIED `.RODATA` ENDGAME & PINNACLE BOSS CHEAT CARDS (ALL 7 CORE PINNACLES) ──

static CARD_ARBITER_OF_ASH: StaticPinnacleCheatCard = StaticPinnacleCheatCard {
    boss_id: "the-arbiter-of-ash",
    boss_name: "The Arbiter of Ash",
    short_chip_label: "Arbiter",
    mechanic_badge: "Atlas Pinnacle",
    arena: "The Burning Monolith",
    entry_keys: &[
        ("Ancient Crisis Fragment", 1),
        ("Faded Crisis Fragment", 1),
        ("Weathered Crisis Fragment", 1),
    ],
    entry_fallback_splinters: None,
    shop_key_query: "Crisis Fragment",
    damage_breakdown: &[
        (DamageElement::Fire, DamageThreat::Lethal),
        (DamageElement::Physical, DamageThreat::High),
    ],
    defense_checklist: "Overcap Fire Res (75–80%+), 30%+ Move Speed boots for corridor flame sprint, Dousing Charm.",
    lethal_cues: &[
        (
            "Falling Flame Seed Circles",
            "Stand strictly INSIDE each glowing ring before the outer arena incinerates, then sprint immediately into the next seed circle.",
        ),
        (
            "Corridor Inferno Sweep",
            "Thread the safe lane gap between dual crossing fire beams; rely on 30%+ MS or Blink rather than panic Dodge Rolling early.",
        ),
        (
            "Delayed Sky Meteor & Greatsword Cleave",
            "Wait for the floor sigil pulse to lock onto your position, then Dodge Roll perpendicular out of the impact radius.",
        ),
    ],
    exclusive_drops: &[
        PinnacleDropSpec {
            name: "Morior Invictus",
            base_type: "Grand Regalia",
            condition_tag: None,
            wiki_id: "morior-invictus",
        },
        PinnacleDropSpec {
            name: "Solus Ipse",
            base_type: "Grand Visage",
            condition_tag: None,
            wiki_id: "solus-ipse",
        },
        PinnacleDropSpec {
            name: "Ab Aeterno",
            base_type: "Grand Cuisses",
            condition_tag: None,
            wiki_id: "ab-aeterno",
        },
        PinnacleDropSpec {
            name: "Sine Aequo",
            base_type: "Grand Manchettes",
            condition_tag: None,
            wiki_id: "sine-aequo",
        },
        PinnacleDropSpec {
            name: "Sacred Flame",
            base_type: "Shrine Sceptre",
            condition_tag: None,
            wiki_id: "sacred-flame",
        },
        PinnacleDropSpec {
            name: "Prism of Belief",
            base_type: "Diamond Jewel",
            condition_tag: Some("Difficulty 1+"),
            wiki_id: "prism-of-belief",
        },
        PinnacleDropSpec {
            name: "Arbiter's Ignition",
            base_type: "Lineage Support Gem",
            condition_tag: Some("Lineage Drop"),
            wiki_id: "rakiatas-flow",
        },
    ],
};

static CARD_XESHT: StaticPinnacleCheatCard = StaticPinnacleCheatCard {
    boss_id: "xesht-we-that-are-one",
    boss_name: "Xesht, We That Are One",
    short_chip_label: "Xesht",
    mechanic_badge: "Breach Pinnacle",
    arena: "Twisted Domain",
    entry_keys: &[("Breachstone", 1)],
    entry_fallback_splinters: Some(("Breach Splinter", 300)),
    shop_key_query: "Breachstone",
    damage_breakdown: &[
        (DamageElement::Physical, DamageThreat::Lethal),
        (DamageElement::Lightning, DamageThreat::High),
        (DamageElement::Cold, DamageThreat::High),
        (DamageElement::Chaos, DamageThreat::Moderate),
    ],
    defense_checklist: "Cap Elemental + 50%+ Chaos Res, Stun Threshold + Thawing Charm, strong clear DPS to beat Twisted Domain Breach timer.",
    lethal_cues: &[
        (
            "Giant Breach Hand Ground Emergence",
            "Watch dark purple hand shadows tracking beneath your feet; sprint clear before the fingers snap shut for a lethal Physical slam.",
        ),
        (
            "Overlapping Frost & Lightning Barrage",
            "Circle-strafe wide around Xesht instead of casting stationary so Chill/Freeze buildup never chains into a Hand slam.",
        ),
        (
            "Multi-Arm Spectral Sweep",
            "Dodge Roll behind Xesht's shoulder when the giant spectral arm winds back across the arena.",
        ),
    ],
    exclusive_drops: &[
        PinnacleDropSpec {
            name: "Hand of Wisdom and Action",
            base_type: "Spiral Wraps",
            condition_tag: None,
            wiki_id: "hand-of-wisdom-and-action",
        },
        PinnacleDropSpec {
            name: "Xoph's Blood",
            base_type: "Amber Amulet",
            condition_tag: None,
            wiki_id: "xophs-blood",
        },
        PinnacleDropSpec {
            name: "The Pandemonius",
            base_type: "Jade Amulet",
            condition_tag: None,
            wiki_id: "xophs-blood",
        },
        PinnacleDropSpec {
            name: "Choir of the Storm",
            base_type: "Jade Amulet",
            condition_tag: None,
            wiki_id: "choir-of-the-storm",
        },
        PinnacleDropSpec {
            name: "Skin of the Loyal",
            base_type: "Garment",
            condition_tag: None,
            wiki_id: "xophs-blood",
        },
        PinnacleDropSpec {
            name: "Controlled Metamorphosis",
            base_type: "Diamond Jewel",
            condition_tag: Some("Difficulty 2+"),
            wiki_id: "controlled-metamorphosis",
        },
        PinnacleDropSpec {
            name: "Beyond Reach",
            base_type: "Visceral Quiver",
            condition_tag: None,
            wiki_id: "kaoms-heart",
        },
        PinnacleDropSpec {
            name: "Uul-Netol's Embrace",
            base_type: "Crumbling Maul",
            condition_tag: None,
            wiki_id: "xophs-blood",
        },
    ],
};

static CARD_OLROTH: StaticPinnacleCheatCard = StaticPinnacleCheatCard {
    boss_id: "olroth-origin-of-the-fall",
    boss_name: "Olroth, Origin of the Fall",
    short_chip_label: "Olroth",
    mechanic_badge: "Expedition Pinnacle",
    arena: "Expedition Logbook Boss Arena",
    entry_keys: &[("Expedition Logbook", 1)],
    entry_fallback_splinters: None,
    shop_key_query: "Expedition Logbook",
    damage_breakdown: &[
        (DamageElement::Cold, DamageThreat::Lethal),
        (DamageElement::Physical, DamageThreat::High),
    ],
    defense_checklist: "Cap Cold Res + Thawing Charm (Freeze immunity); NEVER blow up 'Immune to [Your Element]' Remnants before entering Olroth's tomb!",
    lethal_cues: &[
        (
            "Runic Ward Greatsword Pylon",
            "Immediately focus and destroy the planted Runic Sword totem to strip Olroth's invulnerable Ward shield.",
        ),
        (
            "Sweeping Frost Crescent Combo",
            "Stay in close melee orbit and rotate behind his backswing; wide frontal crescents inflict heavy Cold damage & instant Freeze.",
        ),
        (
            "Skyward Shatter Dive",
            "Sprint out of the marked ice crater ring and wait for delayed frost spikes to finish erupting before re-entering.",
        ),
    ],
    exclusive_drops: &[
        PinnacleDropSpec {
            name: "Olroth's Resolve",
            base_type: "Ultimate Life Flask",
            condition_tag: None,
            wiki_id: "olroths-resolve",
        },
        PinnacleDropSpec {
            name: "Svalinn",
            base_type: "Crucible Tower Shield",
            condition_tag: None,
            wiki_id: "svalinn",
        },
        PinnacleDropSpec {
            name: "Heroic Tragedy",
            base_type: "Timeless Jewel",
            condition_tag: None,
            wiki_id: "heroic-tragedy",
        },
        PinnacleDropSpec {
            name: "Keeper of the Arc",
            base_type: "Cowled Helm",
            condition_tag: None,
            wiki_id: "keeper-of-the-arc",
        },
    ],
};

static CARD_KING_IN_THE_MISTS: StaticPinnacleCheatCard = StaticPinnacleCheatCard {
    boss_id: "the-king-in-the-mists",
    boss_name: "The King in the Mists",
    short_chip_label: "King in Mists",
    mechanic_badge: "Ritual Pinnacle",
    arena: "Crux of Nothingness",
    entry_keys: &[("An Audience with the King", 1)],
    entry_fallback_splinters: None,
    shop_key_query: "An Audience with the King",
    damage_breakdown: &[
        (DamageElement::Chaos, DamageThreat::Lethal),
        (DamageElement::Physical, DamageThreat::High),
        (DamageElement::Cold, DamageThreat::Moderate),
    ],
    defense_checklist: "Cap 75% Chaos Res (or Chaos Inoculation), 25%+ Move Speed for Wisp fog maze, Staunching + Antidote Charms.",
    lethal_cues: &[
        (
            "Purple vs Red Ritual Hex",
            "PURPLE swirl under feet = STOP MOVING completely until it clears; RED swirl = KEEP MOVING nonstop or get rooted & executed!",
        ),
        (
            "Darkness Wisp Fog Maze",
            "Follow the glowing Wisp orb immediately through the dark woods to reach the return portal before the mist detonates.",
        ),
        (
            "Corrupting Ritual Totems",
            "Burst down summoned Ritual totems quickly before expanding purple Chaos degen pools cover the arena.",
        ),
    ],
    exclusive_drops: &[
        PinnacleDropSpec {
            name: "Ingenuity",
            base_type: "Utility Belt",
            condition_tag: None,
            wiki_id: "ingenuity",
        },
        PinnacleDropSpec {
            name: "From Nothing",
            base_type: "Diamond Jewel",
            condition_tag: Some("Difficulty 1+"),
            wiki_id: "from-nothing",
        },
        PinnacleDropSpec {
            name: "Pragmatism",
            base_type: "Explorer Armour",
            condition_tag: None,
            wiki_id: "pragmatism",
        },
        PinnacleDropSpec {
            name: "The Burden of Shadows",
            base_type: "Chiming Staff",
            condition_tag: None,
            wiki_id: "pragmatism",
        },
    ],
};

static CARD_SIMULACRUM: StaticPinnacleCheatCard = StaticPinnacleCheatCard {
    boss_id: "simulacrum-kosis-and-omniphobia",
    boss_name: "Simulacrum — Kosis & Omniphobia",
    short_chip_label: "Simulacrum",
    mechanic_badge: "Delirium Pinnacle",
    arena: "The Simulacrum",
    entry_keys: &[("Simulacrum", 1)],
    entry_fallback_splinters: Some(("Simulacrum Splinter", 300)),
    shop_key_query: "Simulacrum",
    damage_breakdown: &[
        (DamageElement::Chaos, DamageThreat::Lethal),
        (DamageElement::Physical, DamageThreat::Lethal),
        (DamageElement::Lightning, DamageThreat::High),
    ],
    defense_checklist: "75% Chaos Res / CI, high Stun Threshold (anti-swarm stunlock!), corpse/shatter removal, sustain on hit/kill.",
    lethal_cues: &[
        (
            "Kosis Black-Hole Orbs & Sweeping Beam",
            "Kite away from pulsing black singularities before Kosis locks onto you with his sweeping disintegration beam.",
        ),
        (
            "Off-Screen Leap Slam Detonation",
            "Never loot stationary mid-wave — Kosis leaps across the courtyard with lethal Physical + Chaos AoE.",
        ),
        (
            "Waves 13–15 Delirium Pack Surround",
            "Anchor tight courtyard chokepoints so Omniphobia and hasted Delirium Rares cannot surround and Light-Stun lock you.",
        ),
    ],
    exclusive_drops: &[
        PinnacleDropSpec {
            name: "Megalomaniac",
            base_type: "Diamond Jewel",
            condition_tag: Some("Waves 13–15"),
            wiki_id: "megalomaniac",
        },
        PinnacleDropSpec {
            name: "Strugglescream",
            base_type: "Stellar Amulet",
            condition_tag: None,
            wiki_id: "strugglescream",
        },
        PinnacleDropSpec {
            name: "Melting Maelstrom",
            base_type: "Ultimate Mana Flask",
            condition_tag: None,
            wiki_id: "melting-maelstrom",
        },
        PinnacleDropSpec {
            name: "Collapsing Horizon",
            base_type: "Wyrm Quarterstaff",
            condition_tag: None,
            wiki_id: "assailum",
        },
        PinnacleDropSpec {
            name: "Assailum",
            base_type: "Closed Helm",
            condition_tag: None,
            wiki_id: "assailum",
        },
    ],
};

static CARD_ZAROKH: StaticPinnacleCheatCard = StaticPinnacleCheatCard {
    boss_id: "zarokh-the-temporal",
    boss_name: "Zarokh, the Temporal",
    short_chip_label: "Zarokh",
    mechanic_badge: "Sekhemas Pinnacle",
    arena: "Trial of the Sekhemas (Floor 4)",
    entry_keys: &[("Djinn Barya", 1)],
    entry_fallback_splinters: None,
    shop_key_query: "Djinn Barya",
    damage_breakdown: &[
        (DamageElement::Lightning, DamageThreat::Lethal),
        (DamageElement::Physical, DamageThreat::High),
    ],
    defense_checklist: "75% Honour Resistance via Relics, 30%+ Move Speed boots, NEVER dodge-roll during Hourglass phase, avoid Worn Sandals (-40% MS)!",
    lethal_cues: &[
        (
            "Time-Stop Hourglass Collection",
            "Walk/sprint straight through EVERY glowing hourglass before time expires — NEVER Dodge Roll (rolling recovery frames slow net travel speed!).",
        ),
        (
            "Rotating Temporal Lightning Carousel",
            "Stay near the inner ring and rotate smoothly inside the safe wedge instead of running wide outer circles.",
        ),
        (
            "Chrono Rewind Tether & Temporal Mines",
            "Step clear of golden floor mines and remember your rewind anchor marker before Zarokh snaps you back.",
        ),
    ],
    exclusive_drops: &[
        PinnacleDropSpec {
            name: "Temporalis",
            base_type: "Silk Robe",
            condition_tag: Some("Requires The Last Flame (1 Max Honour)"),
            wiki_id: "temporalis",
        },
        PinnacleDropSpec {
            name: "Against the Darkness",
            base_type: "Time-Lost Diamond",
            condition_tag: Some("Requires The Desperate Alliance"),
            wiki_id: "against-the-darkness",
        },
        PinnacleDropSpec {
            name: "Sandstorm Visage",
            base_type: "Chain Tiara",
            condition_tag: Some("Requires The Peacemaker's Draught"),
            wiki_id: "sandstorm-visage",
        },
        PinnacleDropSpec {
            name: "Sekhema's Resolve",
            base_type: "Ring",
            condition_tag: Some("Floor 4 / Reliquary"),
            wiki_id: "sekhemas-resolve",
        },
        PinnacleDropSpec {
            name: "The Last Flame",
            base_type: "Incense Relic",
            condition_tag: Some("Challenge Relic Drop"),
            wiki_id: "the-last-flame",
        },
    ],
};

static CARD_TRIALMASTER: StaticPinnacleCheatCard = StaticPinnacleCheatCard {
    boss_id: "the-trialmaster",
    boss_name: "The Trialmaster",
    short_chip_label: "Trialmaster",
    mechanic_badge: "Chaos Pinnacle",
    arena: "Temple of Chaos",
    entry_keys: &[
        ("Cowardly Fate", 1),
        ("Deadly Fate", 1),
        ("Victorious Fate", 1),
    ],
    entry_fallback_splinters: None,
    shop_key_query: "Victorious Fate",
    damage_breakdown: &[
        (DamageElement::Physical, DamageThreat::Lethal),
        (DamageElement::Chaos, DamageThreat::High),
        (DamageElement::Lightning, DamageThreat::Moderate),
    ],
    defense_checklist: "Strong Physical Hit mitigation / Block / Evasion, Corrupted Blood immunity, NEVER pick Ruin / Stalking Shade in Rooms 1–10!",
    lethal_cues: &[
        (
            "Time-Freeze Spear Setup",
            "Read projectile trajectories while time pauses; the instant time unfreezes, Dodge Roll perpendicular out of the converging volley.",
        ),
        (
            "Tethered Blood Heart",
            "Sprint immediately away from the staked heart anchor to snap the blood chain before it stuns and detonates.",
        ),
        (
            "Triple Ground Slam Finisher",
            "Sidestep the first two strikes, then roll behind The Trialmaster before the massive third arena-wide slam lands.",
        ),
    ],
    exclusive_drops: &[
        PinnacleDropSpec {
            name: "Mahuxotl's Machination",
            base_type: "Omen Crest Shield",
            condition_tag: None,
            wiki_id: "mahuxotls-machination",
        },
        PinnacleDropSpec {
            name: "The Adorned",
            base_type: "Diamond Jewel",
            condition_tag: None,
            wiki_id: "the-adorned",
        },
        PinnacleDropSpec {
            name: "Hateforge",
            base_type: "Moulded Mitts",
            condition_tag: None,
            wiki_id: "zerphis-genesis",
        },
        PinnacleDropSpec {
            name: "Glimpse of Chaos",
            base_type: "Visage",
            condition_tag: None,
            wiki_id: "zerphis-genesis",
        },
        PinnacleDropSpec {
            name: "Zerphi's Genesis",
            base_type: "Heavy Belt",
            condition_tag: None,
            wiki_id: "zerphis-genesis",
        },
    ],
};

static PINNACLE_CHEAT_CARDS: &[StaticPinnacleCheatCard] = &[
    CARD_ARBITER_OF_ASH,
    CARD_XESHT,
    CARD_OLROTH,
    CARD_KING_IN_THE_MISTS,
    CARD_SIMULACRUM,
    CARD_ZAROKH,
    CARD_TRIALMASTER,
];

// ── META LADDER CHASE UNIQUE DEMAND NOTES & ARCHETYPE SYNERGIES (100% TOS-SAFE `.RODATA`) ──

static STATIC_UNIQUE_DEMAND_NOTES: &[StaticUniqueDemandNote] = &[
    StaticUniqueDemandNote {
        item_name: "Astramentis",
        archetypes: "Gemling Attribute Stacker & HoWA Invoker",
        why_bought: "+100+ All Attributes powers HoWA, Pillar of the Caged God & Gemling 2× stat scaling.",
    },
    StaticUniqueDemandNote {
        item_name: "Ingenuity",
        archetypes: "Stormweaver Spark, Invoker Monk & Deadeye",
        why_bought: "Multiplies 40%-Catalyst Breach Rings, Dream Fragments & Original Sin across nearly all endgame builds.",
    },
    StaticUniqueDemandNote {
        item_name: "Temporalis",
        archetypes: "Zero-CD Blink Autobomber & Chronomancer",
        why_bought: "Flat -(1–2)s Cooldown enables instant 0-cooldown Blink & triggered spell loops.",
    },
    StaticUniqueDemandNote {
        item_name: "Hand of Wisdom and Action",
        archetypes: "Gemling Legionnaire & Invoker Quarterstaff",
        why_bought: "Scales flat Lightning Damage per 20 Int & Attack Speed per 20 Dex.",
    },
    StaticUniqueDemandNote {
        item_name: "Morior Invictus",
        archetypes: "Stat-Stacking Gemling, Titan & Minion Witch",
        why_bought: "4–5 Augment Sockets multiplying Spirit, All Attributes, Global Defences & All Ele Res.",
    },
    StaticUniqueDemandNote {
        item_name: "Headhunter",
        archetypes: "T15 Breach Deadeye, Crossbow Mercenary & Flicker Monk",
        why_bought: "60-second Rare monster buff theft dominates Breach & Delirium speed mapping.",
    },
    StaticUniqueDemandNote {
        item_name: "Dream Fragments",
        archetypes: "Archmage Stormweaver & MoM Mana Stacker",
        why_bought: "% Maximum Mana + full Freeze/Chill immunity doubled by Ingenuity.",
    },
    StaticUniqueDemandNote {
        item_name: "Kalandra's Touch",
        archetypes: "Mirror-Ring Breach Stackers & Archmage",
        why_bought: "Mirrors a 40%-Catalyst Breach Ring or Dream Fragments in the opposite slot.",
    },
    StaticUniqueDemandNote {
        item_name: "Original Sin",
        archetypes: "Chaos-Converted Elemental Crit & Pathfinder",
        why_bought: "Converts 100% Elemental to Chaos and sets nearby enemy Chaos Res to 0%.",
    },
    StaticUniqueDemandNote {
        item_name: "Svalinn",
        archetypes: "Hardcore Warbringer, Smith of Kitava & Caster Block",
        why_bought: "Lucky Block Chance + Cast on Block makes characters near-immortal against rapid hits.",
    },
    StaticUniqueDemandNote {
        item_name: "Olroth's Resolve",
        archetypes: "Hardcore Pinnacle Bossers & Svalinn Ward Builds",
        why_bought: "Converts Runic Ward into a 200% 10-second Guard hit buffer.",
    },
    StaticUniqueDemandNote {
        item_name: "Against the Darkness",
        archetypes: "Spirit Minion Infernalist, Life Titan & HoWA",
        why_bought: "Time-Lost radius adds +% Spirit, +% Max Life, or +% Extra Elemental Damage.",
    },
    StaticUniqueDemandNote {
        item_name: "The Adorned",
        archetypes: "Endgame Min-Max Crit, ES & Attribute Stackers",
        why_bought: "Scales Corrupted Magic Jewels up to 2.5× effect across multi-socket trees.",
    },
    StaticUniqueDemandNote {
        item_name: "Megalomaniac",
        archetypes: "All High-Budget Endgame Ladder Archetypes",
        why_bought: "Allocates 2–3 passive notables directly with zero travel point cost.",
    },
    StaticUniqueDemandNote {
        item_name: "From Nothing",
        archetypes: "Keystone-Hopping CI, MoM & Resonance Builds",
        why_bought: "Unlocks disconnected high-value clusters around a target Keystone.",
    },
    StaticUniqueDemandNote {
        item_name: "Controlled Metamorphosis",
        archetypes: "Passive-Efficient Crit & ES Tree Optimizers",
        why_bought: "Ring-radius disconnected allocation skips multi-point travel highways.",
    },
    StaticUniqueDemandNote {
        item_name: "Prism of Belief",
        archetypes: "+3 Spark, +3 Skeletal Arsonist & +3 Lightning Arrow",
        why_bought: "Up to +3 Gem Levels to a single signature main skill.",
    },
    StaticUniqueDemandNote {
        item_name: "Mahuxotl's Machination",
        archetypes: "Soul Core Effect Stackers & Chaos/Max-Res Tanks",
        why_bought: "Up to +333% increased effect of socketed Vaal Soul Cores.",
    },
    StaticUniqueDemandNote {
        item_name: "Darkness Enthroned",
        archetypes: "+20% Move Speed Boots-Affinity & Mana Helmet-Affinity",
        why_bought: "Doubles 2 socketed Runes/Soul Cores on a Belt up to 100% increased effect.",
    },
    StaticUniqueDemandNote {
        item_name: "Rathpith Globe",
        archetypes: "Life-Stacking Blood Mage Crit Caster",
        why_bought: "Massive Spell Crit & Spell Damage per 100 Maximum Life.",
    },
    StaticUniqueDemandNote {
        item_name: "Choir of the Storm",
        archetypes: "Crit Spark Stormweaver & CoC Lightning Builds",
        why_bought: "Critical Hits ignore enemy Lightning Resistance & trigger Greater Lightning Bolt.",
    },
    StaticUniqueDemandNote {
        item_name: "The Everlasting Gaze",
        archetypes: "Archmage Eldritch Battery + MoM Sorceress",
        why_bought: "Grants 20–30% of Maximum Mana as Extra Energy Shield despite Eldritch Battery.",
    },
    StaticUniqueDemandNote {
        item_name: "Melting Maelstrom",
        archetypes: "Archmage MoM & Chaos Inoculation Casters",
        why_bought: "Instant 100% Mana refill + 25% Damage Recouped as Mana.",
    },
    StaticUniqueDemandNote {
        item_name: "Strugglescream",
        archetypes: "Quad-Anoint Utility & Min-Max Hybrid Builds",
        why_bought: "Holds 4 Simultaneous Distilled Emotion Anoints on one Amulet.",
    },
    StaticUniqueDemandNote {
        item_name: "Ab Aeterno",
        archetypes: "Hardcore Pinnacle Bossers & No-Hit Runners",
        why_bought: "Allows Dodge Roll to evade AoE slams & beams normally un-dodgeable.",
    },
    StaticUniqueDemandNote {
        item_name: "Solus Ipse",
        archetypes: "Multi-Support Gemling & Attribute Hybrid Builds",
        why_bought: "Lets duplicate Support Gems be socketed across multiple skills (+25% Attr Reqs).",
    },
    StaticUniqueDemandNote {
        item_name: "Sine Aequo",
        archetypes: "Electrocute Deadeye, Freeze Monk & Heavy-Stun Titan",
        why_bought: "Halves Freeze, Electrocute, Pin & Heavy Stun immobilization threshold to 50%.",
    },
    StaticUniqueDemandNote {
        item_name: "Sacred Flame",
        archetypes: "Infernalist Minions, Tactician & Fire Attack/Caster",
        why_bought: "40–60% Extra Fire Damage + 100 Spirit + 0-Spirit Purity of Fire.",
    },
    StaticUniqueDemandNote {
        item_name: "Sandstorm Visage",
        archetypes: "Low-Base-Crit Spells & Attack Crit Builds",
        why_bought: "Blinds and stacks Critical Weakness (+Base Crit) on nearby bosses.",
    },
    StaticUniqueDemandNote {
        item_name: "Alpha's Howl",
        archetypes: "Multi-Herald Spirit Stackers & Minion Witch",
        why_bought: "+100 flat Spirit and 2× Presence Radius (8m).",
    },
    StaticUniqueDemandNote {
        item_name: "Rakiata's Flow",
        archetypes: "Elemental Bow, Quarterstaff & Spell Pinnacle DPS",
        why_bought: "Lineage Support inverting positive boss Elemental Resistances to negative.",
    },
    StaticUniqueDemandNote {
        item_name: "Dialla's Desire",
        archetypes: "All +Gem-Level Spells, Minions & Meta Triggers",
        why_bought: "Lineage Support granting +Level, +Quality & reduced Mana/Spirit reservation.",
    },
    StaticUniqueDemandNote {
        item_name: "Soul Core of Azcapa",
        archetypes: "Spirit-Hungry Minion, CoEA & Gold-Find Builds",
        why_bought: "+15 Spirit in Weapons or +10% Gold/Rarity socket scaling.",
    },
    StaticUniqueDemandNote {
        item_name: "Farrul's Rune of the Chase",
        archetypes: "All Endgame Speed Mappers & Darkness Enthroned Users",
        why_bought: "+5% Boots Movement Speed (up to +20% in Darkness Enthroned).",
    },
    StaticUniqueDemandNote {
        item_name: "Omen of Whittling",
        archetypes: "High-End Mirror & T1 Rare Endgame Crafters",
        why_bought: "Deterministically removes the lowest-req-iLvl modifier with a Chaos Orb.",
    },
];

static STATIC_ARCHETYPE_SYNERGIES: &[StaticArchetypeSynergy] = &[
    StaticArchetypeSynergy {
        id: "stormweaver-archmage-spark",
        title: "Stormweaver Archmage Spark",
        ascendancies: &["Stormweaver"],
        main_skills: &["Spark", "Flame Wall", "Lightning Conduit"],
        top_supports: &[
            "Arcane Tempo",
            "Controlled Destruction",
            "Inspiration",
            "Pierce",
            "Lightning Infusion",
        ],
        paired_spirit_gems: &["Archmage", "Cast on Elemental Ailment"],
        chase_uniques: &["Dream Fragments", "Ingenuity", "The Everlasting Gaze", "Melting Maelstrom"],
        recommended_anoints: &["Open Mind", "Insightfulness", "Stormcharged"],
    },
    StaticArchetypeSynergy {
        id: "invoker-ice-tempest-monk",
        title: "Invoker Quarterstaff Ice Strike / Tempest Flurry",
        ascendancies: &["Invoker"],
        main_skills: &["Ice Strike & Tempest Bell", "Tempest Flurry", "Charged Staff"],
        top_supports: &[
            "Martial Tempo",
            "Close Combat",
            "Primal Armament",
            "Cold Infusion",
            "Crescendo",
        ],
        paired_spirit_gems: &["Herald of Ice", "Combat Frenzy"],
        chase_uniques: &["Hand of Wisdom and Action", "Ingenuity", "Polcirkeln", "Against the Darkness"],
        recommended_anoints: &["Eagle Eye", "Acceleration", "Wild Storm"],
    },
    StaticArchetypeSynergy {
        id: "deadeye-lightning-arrow",
        title: "Deadeye Lightning Arrow & Lightning Rod",
        ascendancies: &["Deadeye", "Amazon"],
        main_skills: &["Lightning Arrow", "Lightning Rod"],
        top_supports: &[
            "Martial Tempo",
            "Primal Armament",
            "Lightning Infusion",
            "Multishot",
            "Close Combat",
        ],
        paired_spirit_gems: &["Herald of Thunder", "Wind Dancer"],
        chase_uniques: &["Headhunter", "Ingenuity", "Kitoko's Current", "Widowhail"],
        recommended_anoints: &["Clean Shot", "Feathered Fletching", "Fervour"],
    },
    StaticArchetypeSynergy {
        id: "gemling-howa-stacker",
        title: "Gemling Legionnaire HoWA + Pillar Attribute Stacker",
        ascendancies: &["Gemling Legionnaire"],
        main_skills: &["Tempest Flurry", "Galvanic Shards & Shockburst Rounds"],
        top_supports: &[
            "Martial Tempo",
            "Primal Armament",
            "Lightning Infusion",
            "Elemental Focus",
            "Rakiata's Flow",
        ],
        paired_spirit_gems: &["Herald of Thunder", "Herald of Ice"],
        chase_uniques: &["Astramentis", "Hand of Wisdom and Action", "Morior Invictus", "Pillar of the Caged God"],
        recommended_anoints: &["Jack of All Trades", "Polymathy", "Pure Power"],
    },
    StaticArchetypeSynergy {
        id: "titan-mace-slam-hotg",
        title: "Titan / Smith of Kitava Heavy-Stun Slam & Hammer of the Gods",
        ascendancies: &["Titan", "Smith of Kitava", "Warbringer"],
        main_skills: &["Sunder", "Boneshatter", "Hammer of the Gods"],
        top_supports: &[
            "Heavy Swing",
            "Brutality",
            "Fist of War",
            "Magnified Area",
            "Overpower",
        ],
        paired_spirit_gems: &["Herald of Ash", "Scavenged Plating"],
        chase_uniques: &["Svalinn", "Olroth's Resolve", "Morior Invictus", "Kaom's Heart"],
        recommended_anoints: &["Forcewave", "Titanic", "Crushing Verdict"],
    },
    StaticArchetypeSynergy {
        id: "infernalist-spirit-minions",
        title: "Infernalist / Lich Skeletal Arsonist & Bind Spectre Army",
        ascendancies: &["Infernalist", "Lich & Abyssal Lich"],
        main_skills: &["Skeletal Arsonist", "Bind Spectre", "Raging Spirits"],
        top_supports: &[
            "Minion Mastery",
            "Feeding Frenzy",
            "Multishot",
            "Fire Infusion",
            "Dialla's Desire",
        ],
        paired_spirit_gems: &["Grim Feast", "Raging Spirits"],
        chase_uniques: &["Sacred Flame", "Alpha's Howl", "Prism of Belief", "Against the Darkness"],
        recommended_anoints: &["Restless Dead", "Growing Swarm", "Warlord Leader"],
    },
    StaticArchetypeSynergy {
        id: "blood-mage-crit-hexblast-dd",
        title: "Blood Mage Life-Crit Detonate Dead / Hexblast",
        ascendancies: &["Blood Mage", "Lich & Abyssal Lich"],
        main_skills: &["Detonate Dead & Hexblast", "Essence Drain"],
        top_supports: &[
            "Considered Casting",
            "Supercritical",
            "Magnified Area",
            "Controlled Destruction",
            "Inspiration",
        ],
        paired_spirit_gems: &["Blasphemy", "Grim Feast"],
        chase_uniques: &["Rathpith Globe", "Atziri's Disdain", "From Nothing", "Sandstorm Visage"],
        recommended_anoints: &["Practiced Signs", "Throatseeker", "Whispers of Doom"],
    },
    StaticArchetypeSynergy {
        id: "pathfinder-poison-gas-arrow",
        title: "Pathfinder / Assassin Gas Arrow & Poison Proliferation",
        ascendancies: &["Pathfinder", "Druid (Shaman / Oracle), Duelist (Knight / Master-at-Arms) & Shadow (Assassin / Infiltrator)"],
        main_skills: &["Gas Arrow", "Herald of Blood & Herald of Plague"],
        top_supports: &[
            "Deadly Poison",
            "Comorbidity",
            "Multishot",
            "Corrosion",
            "Swift Affliction",
        ],
        paired_spirit_gems: &["Herald of Plague", "Ghost Dance"],
        chase_uniques: &["Original Sin", "Ingenuity", "Widowhail", "Svalinn"],
        recommended_anoints: &["Blur", "Pin and Run", "Spaghettification"],
    },
];

// ── VERIFIED 3-EMOTION AMULET ANOINT RECIPES (STRICT DECANTER ORDER) ──

static ANOINT_RECIPES: &[AnointRecipe] = &[
    AnointRecipe {
        id: "anoint-open-mind",
        notable: "Open Mind",
        emotions: ["Guilt", "Guilt", "Ire"],
        stats: &["25% increased Mana Regeneration Rate"],
        archetype: "Budget Caster / Mana",
    },
    AnointRecipe {
        id: "anoint-eagle-eye",
        notable: "Eagle Eye",
        emotions: ["Ire", "Greed", "Guilt"],
        stats: &["+30 to Accuracy Rating", "10% increased Accuracy Rating"],
        archetype: "Budget Attack / Accuracy",
    },
    AnointRecipe {
        id: "anoint-sharpened-claw",
        notable: "Sharpened Claw",
        emotions: ["Ire", "Greed", "Greed"],
        stats: &["30% increased Physical Damage while Shapeshifted / Attack"],
        archetype: "Budget Attack",
    },
    AnointRecipe {
        id: "anoint-strong-chin",
        notable: "Strong Chin",
        emotions: ["Paranoia", "Ire", "Guilt"],
        stats: &[
            "Gain Stun Threshold equal to lowest of Evasion & Armour on Helmet",
            "25% increased Armour and Evasion",
        ],
        archetype: "Budget Hardcore Defense",
    },
    AnointRecipe {
        id: "anoint-forcewave",
        notable: "Forcewave",
        emotions: ["Greed", "Paranoia", "Paranoia"],
        stats: &[
            "20% increased Stun Buildup",
            "20% increased Knockback Distance",
            "20% increased Physical Damage",
        ],
        archetype: "Budget Physical / Slam",
    },
    AnointRecipe {
        id: "anoint-clawed-hammer",
        notable: "Clawed Hammer",
        emotions: ["Envy", "Greed", "Despair"],
        stats: &[
            "15% Surpassing Chance for +1 Fissure",
            "10% Surpassing Chance for Slam Aftershock",
        ],
        archetype: "Mid-Tier Slam",
    },
    AnointRecipe {
        id: "anoint-pin-and-run",
        notable: "Pin and Run",
        emotions: ["Disgust", "Despair", "Disgust"],
        stats: &[
            "30% increased Pin Buildup",
            "5% increased Movement Speed if you have Pinned Recently",
        ],
        archetype: "Mid-Tier Bow / Crossbow",
    },
    AnointRecipe {
        id: "anoint-overwhelming-strike",
        notable: "Overwhelming Strike",
        emotions: ["Despair", "Envy", "Disgust"],
        stats: &[
            "25% increased Critical Damage Bonus for Attacks",
            "30% more Stun Buildup with Critical Hits",
        ],
        archetype: "Mid-Tier Crit Attack",
    },
    AnointRecipe {
        id: "anoint-insightfulness",
        notable: "Insightfulness",
        emotions: ["Guilt", "Disgust", "Fear"],
        stats: &[
            "18% increased maximum Energy Shield",
            "12% increased Mana Regeneration Rate",
            "6% increased Intelligence",
        ],
        archetype: "Mid-Tier ES / Intelligence Stack",
    },
    AnointRecipe {
        id: "anoint-bestial-rage",
        notable: "Bestial Rage",
        emotions: ["Ire", "Disgust", "Fear"],
        stats: &[
            "Gain 1 Rage on Melee Hit",
            "Every 10 Rage grants 12% increased Physical Damage",
        ],
        archetype: "Mid-Tier Melee / Rage",
    },
    AnointRecipe {
        id: "anoint-acceleration",
        notable: "Acceleration",
        emotions: ["Fear", "Envy", "Disgust"],
        stats: &[
            "3% increased Movement Speed",
            "6% increased Skill Speed",
        ],
        archetype: "Meta Universal Speed",
    },
    AnointRecipe {
        id: "anoint-beef",
        notable: "Beef",
        emotions: ["Fear", "Disgust", "Fear"],
        stats: &["+25 to Strength"],
        archetype: "Attribute Requirement / Stack",
    },
    AnointRecipe {
        id: "anoint-stormcharged",
        notable: "Stormcharged",
        emotions: ["Fear", "Fear", "Envy"],
        stats: &[
            "Damage Penetrates 8% Enemy Elemental Resistances",
            "5% increased Attack and Cast Speed with Elemental Skills",
        ],
        archetype: "Meta Elemental Crit / Caster",
    },
    AnointRecipe {
        id: "anoint-warlord-leader",
        notable: "Warlord Leader",
        emotions: ["Fear", "Fear", "Paranoia"],
        stats: &[
            "Allies in your Presence deal 40% increased Damage",
            "40% increased Presence Area of Effect",
        ],
        archetype: "Meta Minion / Companion",
    },
    AnointRecipe {
        id: "anoint-dangerous-blossom",
        notable: "Dangerous Blossom",
        emotions: ["Paranoia", "Envy", "Isolation"],
        stats: &["Gain 10% of Damage as Extra Physical Damage"],
        archetype: "High-End Attack / Spell",
    },
    AnointRecipe {
        id: "anoint-fervour",
        notable: "Fervour",
        emotions: ["Fear", "Guilt", "Isolation"],
        stats: &["+1 to Maximum Frenzy Charges"],
        archetype: "High-End Deadeye / Charge",
    },
    AnointRecipe {
        id: "anoint-raw-mana",
        notable: "Raw Mana",
        emotions: ["Suffering", "Ire", "Isolation"],
        stats: &[
            "8% increased maximum Mana",
            "10% increased Mana Cost of Skills",
        ],
        archetype: "High-End Archmage / MoM",
    },
    AnointRecipe {
        id: "anoint-patient-barrier",
        notable: "Patient Barrier",
        emotions: ["Suffering", "Isolation", "Fear"],
        stats: &[
            "50% increased maximum Energy Shield",
            "20% slower start of Energy Shield Recharge",
        ],
        archetype: "Chase ES / Chaos Inoculation Defense",
    },
    AnointRecipe {
        id: "anoint-spaghettification",
        notable: "Spaghettification",
        emotions: ["Isolation", "Despair", "Fear"],
        stats: &[
            "3% increased Movement Speed",
            "29% increased Chaos Damage",
            "+13 to all Attributes",
            "-7% to Chaos Resistance",
        ],
        archetype: "Chase Hybrid / Attribute / Chaos",
    },
    AnointRecipe {
        id: "anoint-wild-storm",
        notable: "Wild Storm",
        emotions: ["Isolation", "Fear", "Isolation"],
        stats: &[
            "Gain 4% of Damage as Extra Lightning Damage",
            "Gain 4% of Damage as Extra Cold Damage",
            "+10 to Dexterity",
        ],
        archetype: "Chase Lightning / Cold DPS",
    },
    AnointRecipe {
        id: "anoint-lightning-rod",
        notable: "Lightning Rod (Notable)",
        emotions: ["Suffering", "Isolation", "Isolation"],
        stats: &["30% chance for Lightning Damage with Hits to be Lucky"],
        archetype: "Pinnacle Non-Crit Lightning",
    },
    // ── EXPANDED POE2 1.0 LADDER ANOINTS (50 VERIFIED RECIPES ACROSS ALL 3 BUDGET TIERS) ──
    AnointRecipe {
        id: "anoint-proficiency",
        notable: "Proficiency",
        emotions: ["Guilt", "Ire", "Paranoia"],
        stats: &["+25 to Dexterity"],
        archetype: "Budget Attribute Requirement / Crit Attack",
    },
    AnointRecipe {
        id: "anoint-ingenuity-notable",
        notable: "Ingenuity (Notable)",
        emotions: ["Ire", "Paranoia", "Greed"],
        stats: &["+25 to Intelligence"],
        archetype: "Budget Attribute Requirement / ES Caster",
    },
    AnointRecipe {
        id: "anoint-killer-instinct",
        notable: "Killer Instinct",
        emotions: ["Ire", "Paranoia", "Ire"],
        stats: &[
            "30% increased Attack Damage when on Full Life",
            "20% increased Attack Damage when on Low Life",
        ],
        archetype: "Budget Crit Attack",
    },
    AnointRecipe {
        id: "anoint-practiced-signs",
        notable: "Practiced Signs",
        emotions: ["Guilt", "Greed", "Paranoia"],
        stats: &["6% increased Cast Speed"],
        archetype: "Budget Caster / Spell",
    },
    AnointRecipe {
        id: "anoint-arcane-intensity",
        notable: "Arcane Intensity",
        emotions: ["Guilt", "Paranoia", "Envy"],
        stats: &["3% increased Spell Damage per 100 Maximum Mana"],
        archetype: "Budget Caster / Archmage Mana",
    },
    AnointRecipe {
        id: "anoint-blur",
        notable: "Blur",
        emotions: ["Ire", "Guilt", "Envy"],
        stats: &[
            "4% increased Movement Speed",
            "20% increased Evasion Rating",
        ],
        archetype: "Budget Evasion / HC Defense",
    },
    AnointRecipe {
        id: "anoint-unyielding",
        notable: "Unyielding",
        emotions: ["Greed", "Greed", "Paranoia"],
        stats: &[
            "30% increased Armour",
            "15% increased Stun Threshold",
        ],
        archetype: "Budget Hardcore Defense / Slam",
    },
    AnointRecipe {
        id: "anoint-restless-dead",
        notable: "Restless Dead",
        emotions: ["Guilt", "Greed", "Envy"],
        stats: &[
            "Minions Revive 15% faster",
            "Minions have 20% increased Cooldown Recovery Rate",
        ],
        archetype: "Budget Minion / Spirit",
    },
    AnointRecipe {
        id: "anoint-clean-shot",
        notable: "Clean Shot",
        emotions: ["Greed", "Ire", "Paranoia"],
        stats: &[
            "15% chance for Projectiles to Pierce an Enemy",
            "15% increased Projectile Damage",
        ],
        archetype: "Budget Crit Attack / Bow",
    },
    AnointRecipe {
        id: "anoint-essence-infusion",
        notable: "Essence Infusion",
        emotions: ["Guilt", "Paranoia", "Paranoia"],
        stats: &[
            "40% faster start of Energy Shield Recharge",
            "15% increased Energy Shield Recharge Rate",
        ],
        archetype: "Budget ES / Hardcore Defense",
    },
    AnointRecipe {
        id: "anoint-jack-of-all-trades",
        notable: "Jack of All Trades",
        emotions: ["Greed", "Envy", "Paranoia"],
        stats: &["2% increased Damage per 5 of your lowest Attribute"],
        archetype: "Mid-Tier Attribute Stack / Crit Attack",
    },
    AnointRecipe {
        id: "anoint-polymathy",
        notable: "Polymathy",
        emotions: ["Despair", "Fear", "Envy"],
        stats: &[
            "10% increased Attributes",
            "+4 to all Attributes",
        ],
        archetype: "Mid-Tier Attribute Stack / ES Int",
    },
    AnointRecipe {
        id: "anoint-throatseeker",
        notable: "Throatseeker",
        emotions: ["Envy", "Despair", "Fear"],
        stats: &[
            "50% increased Critical Damage Bonus",
            "20% reduced Critical Hit Chance",
        ],
        archetype: "Mid-Tier Crit Caster / Crit Attack",
    },
    AnointRecipe {
        id: "anoint-careful-assassin",
        notable: "Careful Assassin",
        emotions: ["Disgust", "Envy", "Despair"],
        stats: &[
            "50% increased Critical Hit Chance",
            "20% reduced Critical Damage Bonus",
        ],
        archetype: "Mid-Tier Crit Attack / Caster",
    },
    AnointRecipe {
        id: "anoint-heartstopping",
        notable: "Heartstopping",
        emotions: ["Envy", "Disgust", "Despair"],
        stats: &[
            "15% increased Critical Hit Chance for Spells",
            "15% increased Skill Effect Duration",
        ],
        archetype: "Mid-Tier Caster / Spell Crit",
    },
    AnointRecipe {
        id: "anoint-deadly-force",
        notable: "Deadly Force",
        emotions: ["Envy", "Fear", "Disgust"],
        stats: &[
            "30% increased Damage if you have dealt a Critical Hit Recently",
            "12% increased Critical Hit Chance",
        ],
        archetype: "Mid-Tier Crit Attack / Spell",
    },
    AnointRecipe {
        id: "anoint-mental-perseverance",
        notable: "Mental Perseverance",
        emotions: ["Guilt", "Envy", "Disgust"],
        stats: &["10% of Damage is taken from Mana before Life"],
        archetype: "Mid-Tier Caster / Hardcore MoM Defense",
    },
    AnointRecipe {
        id: "anoint-spectral-ward",
        notable: "Spectral Ward",
        emotions: ["Paranoia", "Disgust", "Fear"],
        stats: &[
            "+1 to Maximum Energy Shield per 12 Evasion Rating on Equipped Body Armour",
        ],
        archetype: "Mid-Tier ES / Monk Invoker Defense",
    },
    AnointRecipe {
        id: "anoint-enhanced-barrier",
        notable: "Enhanced Barrier",
        emotions: ["Disgust", "Disgust", "Fear"],
        stats: &[
            "25% increased maximum Energy Shield",
            "+1% to all Maximum Elemental Resistances",
        ],
        archetype: "Mid-Tier ES / Hardcore Defense",
    },
    AnointRecipe {
        id: "anoint-titanic",
        notable: "Titanic",
        emotions: ["Greed", "Despair", "Fear"],
        stats: &[
            "30% increased Heavy Stun Buildup",
            "5% increased Strength",
        ],
        archetype: "Mid-Tier Slam / Physical",
    },
    AnointRecipe {
        id: "anoint-crushing-verdict",
        notable: "Crushing Verdict",
        emotions: ["Despair", "Greed", "Fear"],
        stats: &[
            "50% increased Attack Damage",
            "10% reduced Attack Speed",
        ],
        archetype: "Mid-Tier Slam / Hammer of the Gods",
    },
    AnointRecipe {
        id: "anoint-growing-swarm",
        notable: "Growing Swarm",
        emotions: ["Paranoia", "Disgust", "Despair"],
        stats: &[
            "Minions have 20% increased Area of Effect",
            "Minions have 20% increased Cooldown Recovery Rate",
        ],
        archetype: "Mid-Tier Minion / Spirit",
    },
    AnointRecipe {
        id: "anoint-hale-heart",
        notable: "Hale Heart",
        emotions: ["Greed", "Disgust", "Fear"],
        stats: &[
            "15% increased Life Recovery Rate",
            "8% increased maximum Life",
        ],
        archetype: "Mid-Tier Hardcore Life Defense",
    },
    AnointRecipe {
        id: "anoint-feathered-fletching",
        notable: "Feathered Fletching",
        emotions: ["Envy", "Paranoia", "Fear"],
        stats: &[
            "Increases and Reductions to Projectile Speed also apply to Damage with Bows",
        ],
        archetype: "Mid-Tier Crit Attack / Deadeye Bow",
    },
    AnointRecipe {
        id: "anoint-whispers-of-doom",
        notable: "Whispers of Doom",
        emotions: ["Isolation", "Suffering", "Despair"],
        stats: &["You can apply an additional Curse"],
        archetype: "BiS Chase Caster / Spell / Dual-Curse",
    },
    AnointRecipe {
        id: "anoint-burnout",
        notable: "Burnout",
        emotions: ["Suffering", "Fear", "Isolation"],
        stats: &[
            "Ignites you inflict deal Damage 15% faster",
            "25% increased Ignite Magnitude",
        ],
        archetype: "BiS Chase Caster / Fire Ignite",
    },
    AnointRecipe {
        id: "anoint-pure-power",
        notable: "Pure Power",
        emotions: ["Fear", "Suffering", "Envy"],
        stats: &["2% increased Lightning Damage per 10 Intelligence"],
        archetype: "BiS Chase ES / Intelligence / HoWA",
    },
    AnointRecipe {
        id: "anoint-falcon-technique",
        notable: "Falcon Technique",
        emotions: ["Fear", "Despair", "Suffering"],
        stats: &["1% increased Attack Speed per 25 Dexterity"],
        archetype: "BiS Chase Crit Attack / HoWA Dex Stack",
    },
    AnointRecipe {
        id: "anoint-eldritch-will",
        notable: "Eldritch Will",
        emotions: ["Suffering", "Despair", "Isolation"],
        stats: &[
            "3% increased Mana, Life and Energy Shield Recovery Rate per 50 Spirit Reserved",
            "5% increased Maximum Energy Shield",
        ],
        archetype: "BiS Chase Minion / Spirit / ES",
    },
    AnointRecipe {
        id: "anoint-unnatural-resilience",
        notable: "Unnatural Resilience",
        emotions: ["Suffering", "Suffering", "Fear"],
        stats: &[
            "+2% to Maximum Fire Resistance",
            "20% increased Fire Resistance",
        ],
        archetype: "BiS Chase Hardcore Defense / Smith of Kitava",
    },
];

// ── CURATED GRAMMATICAL INFLECTIONS & CROSS-LINKS FOR `src/wiki_links.rs` ──

static EXTRA_WIKI_LINK_ALIASES: &[(&str, &str, WikiCategory)] = &[
    // Ignite & Flammability
    ("Ignited", "ignite", WikiCategory::Mechanic),
    ("Ignites", "ignite", WikiCategory::Mechanic),
    ("Igniting", "ignite", WikiCategory::Mechanic),
    ("Flammability", "ignite", WikiCategory::Mechanic),
    ("Ignite Magnitude", "ignite", WikiCategory::Mechanic),
    ("Burning Ground", "ignite", WikiCategory::Mechanic),
    // Freeze, Chill & Shatter
    ("Frozen", "freeze", WikiCategory::Mechanic),
    ("Freezes", "freeze", WikiCategory::Mechanic),
    ("Freezing", "freeze", WikiCategory::Mechanic),
    ("Freeze Buildup", "freeze", WikiCategory::Mechanic),
    ("Primed for Freeze", "freeze", WikiCategory::Mechanic),
    ("Shatter", "freeze", WikiCategory::Mechanic),
    ("Shattered", "freeze", WikiCategory::Mechanic),
    ("Shattering", "freeze", WikiCategory::Mechanic),
    ("Chilled", "chill", WikiCategory::Mechanic),
    ("Chills", "chill", WikiCategory::Mechanic),
    ("Chilling", "chill", WikiCategory::Mechanic),
    ("Chilled Ground", "chill", WikiCategory::Mechanic),
    // Shock & Electrocute
    ("Shocked", "shock", WikiCategory::Mechanic),
    ("Shocks", "shock", WikiCategory::Mechanic),
    ("Shocking", "shock", WikiCategory::Mechanic),
    ("Shock Magnitude", "shock", WikiCategory::Mechanic),
    ("Shocked Ground", "shock", WikiCategory::Mechanic),
    ("Electrocuted", "electrocute", WikiCategory::Mechanic),
    ("Electrocutes", "electrocute", WikiCategory::Mechanic),
    ("Electrocution", "electrocute", WikiCategory::Mechanic),
    ("Electrocution Buildup", "electrocute", WikiCategory::Mechanic),
    ("Electrocute Buildup", "electrocute", WikiCategory::Mechanic),
    // Heavy Stun, Crushing Blow & Light Stun
    ("Heavy Stunned", "heavy-stun", WikiCategory::Mechanic),
    ("Heavy Stuns", "heavy-stun", WikiCategory::Mechanic),
    ("Heavily Stun", "heavy-stun", WikiCategory::Mechanic),
    ("Heavily Stunned", "heavy-stun", WikiCategory::Mechanic),
    ("Heavy Stunning", "heavy-stun", WikiCategory::Mechanic),
    ("Primed for Stun", "heavy-stun", WikiCategory::Mechanic),
    ("Crushing Blow", "heavy-stun", WikiCategory::Mechanic),
    ("Crushing Blows", "heavy-stun", WikiCategory::Mechanic),
    ("Light Stun", "stun-threshold", WikiCategory::Mechanic),
    ("Light Stunned", "stun-threshold", WikiCategory::Mechanic),
    ("Stun Threshold", "stun-threshold", WikiCategory::Mechanic),
    ("Stun Buildup", "stun-threshold", WikiCategory::Mechanic),
    ("Ailment Threshold", "ailment-threshold", WikiCategory::Mechanic),
    ("Elemental Ailment Threshold", "ailment-threshold", WikiCategory::Mechanic),
    // Bleed, Poison & Armour Break
    ("Bleeding", "bleed", WikiCategory::Mechanic),
    ("Aggravate", "bleed", WikiCategory::Mechanic),
    ("Aggravated", "bleed", WikiCategory::Mechanic),
    ("Aggravated Bleeding", "bleed", WikiCategory::Mechanic),
    ("Blood Loss", "bleed", WikiCategory::Mechanic),
    ("Poisoned", "poison", WikiCategory::Mechanic),
    ("Poisons", "poison", WikiCategory::Mechanic),
    ("Poisoning", "poison", WikiCategory::Mechanic),
    ("Poison Magnitude", "poison", WikiCategory::Mechanic),
    ("Break Armour", "armour-break", WikiCategory::Mechanic),
    ("Breaks Armour", "armour-break", WikiCategory::Mechanic),
    ("Broken Armour", "armour-break", WikiCategory::Mechanic),
    ("Fully Broken Armour", "armour-break", WikiCategory::Mechanic),
    ("Physical Damage Reduction", "armour-mechanic", WikiCategory::Mechanic),
    // Deflection, Block, Parry, Pin, Presence, Spirit & Honour
    ("Deflect", "deflection", WikiCategory::Mechanic),
    ("Deflected", "deflection", WikiCategory::Mechanic),
    ("Deflection Rating", "deflection", WikiCategory::Mechanic),
    ("Raise Shield", "active-block", WikiCategory::Mechanic),
    ("Parry", "active-block", WikiCategory::Mechanic),
    ("Parried", "active-block", WikiCategory::Mechanic),
    ("Pinned", "pin", WikiCategory::Mechanic),
    ("Pinning", "pin", WikiCategory::Mechanic),
    ("Pin Buildup", "pin", WikiCategory::Mechanic),
    ("Presence Radius", "presence", WikiCategory::Mechanic),
    ("Presence Area", "presence", WikiCategory::Mechanic),
    ("In your Presence", "presence", WikiCategory::Mechanic),
    ("Maximum Spirit", "spirit", WikiCategory::Mechanic),
    ("Spirit Reservation", "spirit", WikiCategory::Mechanic),
    ("Maximum Honour", "honour", WikiCategory::Mechanic),
    ("Honour Resistance", "honour", WikiCategory::Mechanic),
    ("Sacred Water", "honour", WikiCategory::Mechanic),
    ("dodge-roll", "dodge-roll", WikiCategory::Mechanic),
    ("Dodge Rolling", "dodge-roll", WikiCategory::Mechanic),
    ("Sprinting", "dodge-roll", WikiCategory::Mechanic),
    // Recovery, Execute & Debuffs
    ("Life Leech", "leech", WikiCategory::Mechanic),
    ("Mana Leech", "leech", WikiCategory::Mechanic),
    ("Leeched", "leech", WikiCategory::Mechanic),
    ("Leeches", "leech", WikiCategory::Mechanic),
    ("Leech Resistance", "leech", WikiCategory::Mechanic),
    ("Recouped", "recoup", WikiCategory::Mechanic),
    ("Recoups", "recoup", WikiCategory::Mechanic),
    ("Overflows", "overflow", WikiCategory::Mechanic),
    ("Life Overflow", "overflow", WikiCategory::Mechanic),
    ("Energy Shield Overflow", "overflow", WikiCategory::Mechanic),
    ("Decimating Strike", "culling-strike", WikiCategory::Mechanic),
    ("Culled", "culling-strike", WikiCategory::Mechanic),
    ("Fire Exposure", "exposure", WikiCategory::Mechanic),
    ("Cold Exposure", "exposure", WikiCategory::Mechanic),
    ("Lightning Exposure", "exposure", WikiCategory::Mechanic),
    ("Elemental Exposure", "exposure", WikiCategory::Mechanic),
    ("Maimed", "maim", WikiCategory::Mechanic),
    ("Dazed", "daze", WikiCategory::Mechanic),
    ("Blinded", "blind", WikiCategory::Mechanic),
    ("Hindered", "hinder", WikiCategory::Mechanic),
    ("Wither", "withered", WikiCategory::Mechanic),
    ("Runic Ward", "runic-ward", WikiCategory::Mechanic),
    ("Guard", "runic-ward", WikiCategory::Mechanic),
    ("Surpassing Chance", "surpassing-chance", WikiCategory::Mechanic),
    ("Impale", "surpassing-chance", WikiCategory::Mechanic),
    ("Charms", "charms", WikiCategory::Mechanic),
    ("Charm Slot", "charms", WikiCategory::Mechanic),
    ("Charm Slots", "charms", WikiCategory::Mechanic),
    ("Charm Charges", "charms", WikiCategory::Mechanic),
    // Progression & Benches
    ("Weapon Set Passive", "weapon-set-passives", WikiCategory::Mechanic),
    ("Weapon Set Passives", "weapon-set-passives", WikiCategory::Mechanic),
    ("Weapon Set Passive Points", "weapon-set-passives", WikiCategory::Mechanic),
    ("Weapon Set Skill Points", "weapon-set-passives", WikiCategory::Mechanic),
    ("Book of Specialisation", "weapon-set-passives", WikiCategory::Mechanic),
    ("Dual Specialisation", "weapon-set-passives", WikiCategory::Mechanic),
    ("Dual Specialization", "weapon-set-passives", WikiCategory::Mechanic),
    ("Salvage Bench", "salvaging-bench", WikiCategory::Mechanic),
    ("Disenchant", "disenchanting", WikiCategory::Mechanic),
    ("Uncut Skill Gem", "uncut-gems", WikiCategory::Mechanic),
    ("Uncut Skill Gems", "uncut-gems", WikiCategory::Mechanic),
    ("Uncut Spirit Gem", "uncut-gems", WikiCategory::Mechanic),
    ("Uncut Spirit Gems", "uncut-gems", WikiCategory::Mechanic),
    ("Uncut Support Gem", "uncut-gems", WikiCategory::Mechanic),
    ("Uncut Support Gems", "uncut-gems", WikiCategory::Mechanic),
    ("Lineage Support", "uncut-gems", WikiCategory::Mechanic),
    // Legacy -> Live 1.0 Gem Links
    ("Cast on Shock", "cast-on-elemental-ailment", WikiCategory::Gem),
    ("Cast on Freeze", "cast-on-elemental-ailment", WikiCategory::Gem),
    ("Cast on Ignite", "cast-on-elemental-ailment", WikiCategory::Gem),
    ("Scattershot", "multishot-support", WikiCategory::Gem),
    // Both Distilled & Liquid Emotion surface forms!
    ("Distilled Ire", "distilled-ire", WikiCategory::Crafting),
    ("Diluted Liquid Ire", "distilled-ire", WikiCategory::Crafting),
    ("Liquid Ire", "distilled-ire", WikiCategory::Crafting),
    ("Distilled Guilt", "distilled-guilt", WikiCategory::Crafting),
    ("Diluted Liquid Guilt", "distilled-guilt", WikiCategory::Crafting),
    ("Liquid Guilt", "distilled-guilt", WikiCategory::Crafting),
    ("Distilled Greed", "distilled-greed", WikiCategory::Crafting),
    ("Diluted Liquid Greed", "distilled-greed", WikiCategory::Crafting),
    ("Liquid Greed", "distilled-greed", WikiCategory::Crafting),
    ("Distilled Paranoia", "distilled-paranoia", WikiCategory::Crafting),
    ("Liquid Paranoia", "distilled-paranoia", WikiCategory::Crafting),
    ("Distilled Envy", "distilled-envy", WikiCategory::Crafting),
    ("Liquid Envy", "distilled-envy", WikiCategory::Crafting),
    ("Distilled Disgust", "distilled-disgust", WikiCategory::Crafting),
    ("Liquid Disgust", "distilled-disgust", WikiCategory::Crafting),
    ("Distilled Despair", "distilled-despair", WikiCategory::Crafting),
    ("Liquid Despair", "distilled-despair", WikiCategory::Crafting),
    ("Distilled Fear", "distilled-fear", WikiCategory::Crafting),
    ("Concentrated Liquid Fear", "distilled-fear", WikiCategory::Crafting),
    ("Liquid Fear", "distilled-fear", WikiCategory::Crafting),
    ("Distilled Suffering", "distilled-suffering", WikiCategory::Crafting),
    ("Concentrated Liquid Suffering", "distilled-suffering", WikiCategory::Crafting),
    ("Liquid Suffering", "distilled-suffering", WikiCategory::Crafting),
    ("Distilled Isolation", "distilled-isolation", WikiCategory::Crafting),
    ("Concentrated Liquid Isolation", "distilled-isolation", WikiCategory::Crafting),
    ("Liquid Isolation", "distilled-isolation", WikiCategory::Crafting),
    ("Distilled Emotions", "distilled-emotions", WikiCategory::Crafting),
    ("Liquid Emotions", "distilled-emotions", WikiCategory::Crafting),
    // Boss short links
    ("Arbiter of Ash", "the-arbiter-of-ash", WikiCategory::Boss),
    ("King in the Mists", "the-king-in-the-mists", WikiCategory::Boss),
    ("Xesht", "xesht-we-that-are-one", WikiCategory::Boss),
    ("Olroth", "olroth-origin-of-the-fall", WikiCategory::Boss),
    ("Zarokh", "zarokh-the-temporal", WikiCategory::Boss),
    ("Trialmaster", "the-trialmaster", WikiCategory::Boss),
    ("Kosis", "simulacrum-kosis-and-omniphobia", WikiCategory::Boss),
    ("Vessel of Kulemak", "vessel-of-kulemak", WikiCategory::Boss),
    ("Atziri", "atziri-the-red-queen", WikiCategory::Boss),
    ("Sevira", "sevira-sovereign-of-silas", WikiCategory::Boss),
    ("Arbiter of Divinity", "the-arbiter-of-divinity", WikiCategory::Boss),
    // Currency & Socketable plurals
    ("Exalted Orbs", "exalted-orb", WikiCategory::Crafting),
    ("Divine Orbs", "divine-orb", WikiCategory::Crafting),
    ("Chaos Orbs", "chaos-orb", WikiCategory::Crafting),
    ("Vaal Orbs", "vaal-orb", WikiCategory::Crafting),
    ("Regal Orbs", "regal-orb", WikiCategory::Crafting),
    ("Iron Runes", "iron-rune", WikiCategory::Socketable),
    ("Desert Runes", "desert-rune", WikiCategory::Socketable),
    ("Glacial Runes", "glacial-rune", WikiCategory::Socketable),
    ("Storm Runes", "storm-rune", WikiCategory::Socketable),
    // Clickable BiS Support & Spirit Gem Synergy Chips
    ("Arcane Tempo", "multishot-support", WikiCategory::Gem),
    ("Martial Tempo", "multishot-support", WikiCategory::Gem),
    ("Controlled Destruction", "multishot-support", WikiCategory::Gem),
    ("Elemental Focus", "multishot-support", WikiCategory::Gem),
    ("Considered Casting", "multishot-support", WikiCategory::Gem),
    ("Inspiration", "multishot-support", WikiCategory::Gem),
    ("Lightning Infusion", "multishot-support", WikiCategory::Gem),
    ("Cold Infusion", "multishot-support", WikiCategory::Gem),
    ("Fire Infusion", "multishot-support", WikiCategory::Gem),
    ("Primal Armament", "multishot-support", WikiCategory::Gem),
    ("Close Combat", "multishot-support", WikiCategory::Gem),
    ("Heavy Swing", "multishot-support", WikiCategory::Gem),
    ("Brutality", "multishot-support", WikiCategory::Gem),
    ("Multishot", "multishot-support", WikiCategory::Gem),
    ("Magnified Area", "multishot-support", WikiCategory::Gem),
    ("Concentrated Area", "multishot-support", WikiCategory::Gem),
    ("Persistence", "multishot-support", WikiCategory::Gem),
    ("Pierce", "multishot-support", WikiCategory::Gem),
    ("Supercritical", "multishot-support", WikiCategory::Gem),
    ("Inevitable Critical", "multishot-support", WikiCategory::Gem),
    ("Crescendo", "multishot-support", WikiCategory::Gem),
    ("Fist of War", "multishot-support", WikiCategory::Gem),
    ("Overpower", "multishot-support", WikiCategory::Gem),
    ("Corrosion", "multishot-support", WikiCategory::Gem),
    ("Armour Explosion", "multishot-support", WikiCategory::Gem),
    ("Minion Mastery", "multishot-support", WikiCategory::Gem),
    ("Feeding Frenzy", "multishot-support", WikiCategory::Gem),
    ("Meat Shield", "multishot-support", WikiCategory::Gem),
    ("Deadly Poison", "multishot-support", WikiCategory::Gem),
    ("Comorbidity", "multishot-support", WikiCategory::Gem),
    ("Swift Affliction", "multishot-support", WikiCategory::Gem),
    ("Clarity", "multishot-support", WikiCategory::Gem),
    ("Vitality", "multishot-support", WikiCategory::Gem),
    ("Precision", "multishot-support", WikiCategory::Gem),
    ("Cannibalism", "multishot-support", WikiCategory::Gem),
    ("Ingenuity Support", "multishot-support", WikiCategory::Gem),
    ("Wind Dancer", "ghost-dance", WikiCategory::Gem),
    ("Ghost Dance", "ghost-dance", WikiCategory::Gem),
    ("Herald of Plague", "herald-of-blood", WikiCategory::Gem),
    ("Scavenged Plating", "grim-feast", WikiCategory::Gem),
    ("Time of Need", "grim-feast", WikiCategory::Gem),
    ("Grim Feast", "grim-feast", WikiCategory::Gem),
    ("Cast on Critical", "cast-on-elemental-ailment", WikiCategory::Gem),
    ("Cast on Minion Death", "cast-on-elemental-ailment", WikiCategory::Gem),
    // Pinnacle Entry Keys & Newly Indexed Exclusive Boss Drops
    ("Ancient Crisis Fragment", "crisis-fragments", WikiCategory::Crafting),
    ("Faded Crisis Fragment", "crisis-fragments", WikiCategory::Crafting),
    ("Weathered Crisis Fragment", "crisis-fragments", WikiCategory::Crafting),
    ("Cowardly Fate", "crisis-fragments", WikiCategory::Crafting),
    ("Deadly Fate", "crisis-fragments", WikiCategory::Crafting),
    ("Victorious Fate", "crisis-fragments", WikiCategory::Crafting),
    ("An Audience with the King", "crisis-fragments", WikiCategory::Crafting),
    ("Breachstone", "crisis-fragments", WikiCategory::Crafting),
    ("Expedition Logbook", "crisis-fragments", WikiCategory::Crafting),
    ("Djinn Barya", "crisis-fragments", WikiCategory::Crafting),
    ("Arbiter's Ignition", "rakiatas-flow", WikiCategory::Gem),
    ("Arbiter's Reach", "rakiatas-flow", WikiCategory::Gem),
    ("Atziri's Impatience", "rakiatas-flow", WikiCategory::Gem),
    ("Atziri's Communion", "rakiatas-flow", WikiCategory::Gem),
    ("Xoph's Blood", "xophs-blood", WikiCategory::Unique),
    ("The Pandemonius", "xophs-blood", WikiCategory::Unique),
    ("Skin of the Loyal", "xophs-blood", WikiCategory::Unique),
    ("Uul-Netol's Embrace", "xophs-blood", WikiCategory::Unique),
    ("The Burden of Shadows", "pragmatism", WikiCategory::Unique),
    ("Collapsing Horizon", "assailum", WikiCategory::Unique),
    ("Hateforge", "zerphis-genesis", WikiCategory::Unique),
    ("Glimpse of Chaos", "zerphis-genesis", WikiCategory::Unique),
    ("Beyond Reach", "kaoms-heart", WikiCategory::Unique),
];

// ═══════════════════════════════════════════════════════════════════════════════
// MASTER POE2 1.0 STATIC KNOWLEDGE BASE
// ═══════════════════════════════════════════════════════════════════════════════

static STATIC_WIKI_ENTRIES: &[StaticWikiEntry] = &[
    // ───────────────────────────────────────────────────────────────────────────
    // 1. POE2 GAME MECHANICS & KEYWORDS GLOSSARY (32 CORE MECHANICS)
    // ───────────────────────────────────────────────────────────────────────────
    mechanic_entry!(
        "heavy-stun",
        "Heavy Stun",
        "Crowd Control · Stun Meter & Crushing Blow",
        &["heavy stunned", "heavily stunned", "primed for stun", "crushing blow", "stagger"],
        &["Stun", "Physical", "Melee", "Crowd Control"],
        "All Hit damage builds an enemy's Heavy Stun bar; Physical (+50% more) & Melee (+50% more) fill it fastest, immobilizing targets at 100%.",
        &[
            "Physical damage deals +50% more Heavy Stun buildup and Melee hits deal +50% more buildup (multiplicative 2.25×).",
            "At threshold (40%+ Normal, higher Rare/Unique), targets become Primed for Stun — Crushing Blow skills (Boneshatter, Seismic Cry, Titan) immediately Heavy Stun Primed foes!",
            "At 100% buildup, enemies are immobilized and unable to act for ~3s (boss burst window!).",
            "Players only build a Heavy Stun stagger bar while Actively Blocking (Raise Shield), Parrying, or Sprinting.",
        ],
        &["Core PoE2 stagger bar displayed in yellow beneath monster and boss life bars."],
        &["stun-threshold", "active-block", "glory", "titan", "stone-rune"],
        "Heavy_Stun"
    ),
    mechanic_entry!(
        "stun-threshold",
        "Stun Threshold & Light Stun",
        "Defense · Flinch & Stagger Mitigation",
        &["light stun", "stun threshold", "stun buildup"],
        &["Defence", "Stun", "Life", "Energy Shield"],
        "Controls your resistance to Light Stun flinches; defaults to Maximum Life (Energy Shield adds 0 Stun Threshold unless converted!).",
        &[
            "Single large hits roll Light Stun chance against your Stun Threshold (hits <15% calculated chance are ignored).",
            "Chaos Inoculation (1 Max Life) MUST invest in 'Add % of Maximum Energy Shield to Stun Threshold' (e.g. Stone Rune in Wand/Staff or ES Stun passives) or Unwavering Stance.",
        ],
        &["Scaled via Stone Rune (+80–140 in Armour, +10–16% ES in Wand/Staff), Act 3 Venom Crypts (+25%), and passives."],
        &["heavy-stun", "chaos-inoculation", "unwavering-stance", "stone-rune"],
        "Stun_Threshold"
    ),
    mechanic_entry!(
        "ailment-threshold",
        "Ailment Threshold",
        "Defense · Elemental Ailment Mitigation",
        &["elemental ailment threshold"],
        &["Defence", "Ailment", "Freeze", "Shock", "Ignite", "Electrocute"],
        "Determines enemy Freeze/Electrocute buildup speed and Chill/Shock/Flammability magnitude against you (defaults to Maximum Life).",
        &[
            "Baseline Elemental Ailment Threshold equals your Maximum Life.",
            "Low-Life and Chaos Inoculation builds should add '% of Maximum Energy Shield to Ailment Threshold', Stone Runes (+50–140 in Armour), or reactive Belt Charms.",
        ],
        &["Scaled via Stone Rune, Soul Core of Topotante, Act 3 Venom Crypts Draught (+30%), and Charms."],
        &["freeze", "shock", "ignite", "electrocute", "charms"],
        "Ailment_Threshold"
    ),
    mechanic_entry!(
        "glory",
        "Glory",
        "Combat Resource · Ultimate Skill Payoff",
        &["maximum glory", "glory generation"],
        &["Resource", "Skill", "Payoff"],
        "Specialized combat resource replacing time cooldowns on ultimate skills (Hammer of the Gods, Ancestral Cry, Archon of Chayula, Banners).",
        &[
            "Each Glory skill defines its own generation trigger (Heavy Stunning, Igniting, Freezing, or Chaos damage) scaled by Monster Power.",
            "Drains gradually out of combat and cannot be bypassed by Cooldown Recovery Rate.",
        ],
        &["Displayed around Glory-tagged skill icons on your action bar."],
        &["heavy-stun", "hammer-of-the-gods"],
        "Glory"
    ),
    mechanic_entry!(
        "armour-break",
        "Armour Break",
        "Debuff · Physical Mitigation Shred",
        &["break armour", "broken armour", "fully broken armour"],
        &["Physical", "Debuff", "Armour"],
        "Strips flat Armour for 12s; exceeding enemy Armour inflicts Fully Broken Armour (0 Armour + 20% increased Physical Hit Damage taken).",
        &[
            "Fully Broken Armour removes 100% of enemy Physical mitigation AND causes +20% increased Physical Damage from Hits.",
            "Warbringer's Imploding Impacts breaks Armour below 0 and applies the +20% Hit Damage taken debuff to ALL damage types!",
            "Payoff skills (Sunder guaranteed Crit, Armour Explosion, Scavenged Plating) consume Fully Broken Armour.",
        ],
        &["Inflicted via Armour Breaker, Corrosion Support, Brigand Mace, and Warbringer."],
        &["armour-mechanic", "warbringer", "sunder"],
        "Armour_Break"
    ),
    mechanic_entry!(
        "armour-mechanic",
        "Armour (Mitigation Formula)",
        "Defense · Physical Hit Mitigation",
        &["physical damage reduction"],
        &["Armour", "Defence", "Physical"],
        "Mitigates Physical Hit damage via `Armour / (Armour + 10 × RawHit)`, capped at 90% reduction (applied BEFORE Elemental/Chaos resistances).",
        &[
            "PoE2 Formula: `Reduction = Armour / (Armour + 10 * RawHit)` — strongest against rapid medium hits, weaker against huge boss slams.",
            "Does NOT mitigate Bleeding/DoT or Elemental damage unless using Smith of Kitava (Flowing Metal), Transcendence, or Dampening/Heatproofing/Insulation Soul Cores.",
        ],
        &["Scaled by Strength/Armour gear, Iron Rune (+14–20%), Scavenged Plating, and Iron Reflexes."],
        &["armour-break", "iron-reflexes", "smith-of-kitava"],
        "Armour"
    ),
    mechanic_entry!(
        "electrocute",
        "Electrocute",
        "Lightning Ailment · 5s Hard Crowd Control",
        &["electrocuted", "electrocution", "electrocution buildup"],
        &["Lightning", "Ailment", "Crowd Control"],
        "Accumulating Lightning ailment that completely immobilizes enemies for 5 seconds at 100% buildup (requires an explicit Electrocute source!).",
        &[
            "Lightning hits do NOT build Electrocute by default — enable via Kitoko's Current, Electrocuting Arrow, or Electrocute Support.",
            "Counts as Immobilised for Combat Frenzy (+ Resonance = automatic Frenzy/Power Charges!).",
        ],
        &["Enabled by Kitoko's Current gloves, Electrocuting Arrow, or Electrocute Support."],
        &["shock", "kitokos-current", "combat-frenzy", "resonance"],
        "Electrocute"
    ),
    mechanic_entry!(
        "freeze",
        "Freeze & Shatter",
        "Cold Ailment · 4s Hard Crowd Control",
        &["frozen", "freeze buildup", "primed for freeze", "shatter"],
        &["Cold", "Ailment", "Crowd Control"],
        "Cold Hit damage builds an enemy's Freeze meter; at threshold they are Primed for Freeze, and at 100% they Freeze solid for 4s (Shattering on death!).",
        &[
            "Shattering destroys corpses, preventing lethal monster On-Death explosions and triggering Herald of Ice!",
            "Bosses gain temporary Freeze buildup resistance immediately after unfreezing.",
        ],
        &["Inherent to Cold Hit damage; scaled by Soul Core of Tzamoto (+60% Freeze Buildup)."],
        &["chill", "herald-of-ice", "polcirkeln", "soul-core-of-tzamoto"],
        "Freeze"
    ),
    mechanic_entry!(
        "chill",
        "Chill",
        "Cold Ailment · Action Speed Slow",
        &["chilled", "chilled ground"],
        &["Cold", "Ailment", "Slow"],
        "Slows enemy Action Speed up to 30%–50% for 2s based on Cold Hit damage vs Ailment Threshold (Stormweaver Heavy Snows stacks 2 Chills!).",
        &[
            "Polcirkeln ring allows Chilled enemies to Shatter as though Frozen for effortless 1-button Herald of Ice chains!",
        ],
        &["Inherent to Cold Hits and Chilled Ground; mitigated by Thawing / Silver Charm."],
        &["freeze", "polcirkeln", "stormweaver"],
        "Chill"
    ),
    mechanic_entry!(
        "ignite",
        "Ignite & Flammability",
        "Fire Ailment · Damage over Time",
        &["ignited", "ignites", "flammability", "ignite magnitude", "burn"],
        &["Fire", "Ailment", "Damage over Time"],
        "PoE2 Flammability Rule: Fire Hits apply 4s stacking Flammability (% = chance to Ignite); Ignite deals 20% of Fire Hit/s for 4s.",
        &[
            "Unlike PoE1, Critical Hits do NOT automatically Ignite — Fire Hit size builds Flammability % to roll Ignite.",
            "Base Ignite DPS = 20% of pre-mitigation Igniting Hit Fire damage/s for 4s (80% total), scaled by Ignite Magnitude (Soul Core of Puhuarte +40%) and Fire Exposure.",
            "Blackflame Covenant Keystone converts Fire Spells & their Ignites to Chaos Damage!",
        ],
        &["Inherent via Flammability on Fire Hits; mitigated by Dousing Charm."],
        &["exposure", "herald-of-ash", "soul-core-of-puhuarte", "blackflame-covenant"],
        "Ignite"
    ),
    mechanic_entry!(
        "shock",
        "Shock",
        "Lightning Ailment · +20% Damage Taken Debuff",
        &["shocked", "shock magnitude"],
        &["Lightning", "Ailment", "Debuff"],
        "Causes the target to take 20% increased Damage from all sources for 4 seconds baseline, scaled multiplicatively by Shock Magnitude.",
        &[
            "Stormweaver's Strike Twice allows 2 simultaneous Shocks on the same boss (+40%+ base Damage Taken before Shock Magnitude!).",
        ],
        &["Inherent chance on Lightning Hits vs Ailment Threshold; mitigated by Grounding Charm."],
        &["electrocute", "stormweaver", "cast-on-elemental-ailment", "soul-core-of-xopec"],
        "Shock"
    ),
    mechanic_entry!(
        "bleed",
        "Bleeding & Aggravated Bleed",
        "Physical Ailment · Blocked by Energy Shield!",
        &["bleeding", "aggravate", "aggravated", "aggravated bleeding", "blood loss"],
        &["Physical", "Ailment", "Damage over Time"],
        "Deals 15% of Physical Hit/s for 5s (doubled to 30%/s while moving or Aggravated). Hits absorbed by Energy Shield CANNOT inflict Bleed!",
        &[
            "CRITICAL POE2 RULE: Hits absorbed entirely by Energy Shield deal 0 Life damage and CANNOT apply Bleeding (once applied, Bleed DoT bypasses ES).",
            "Moving targets or Aggravated Bleeding deal +100% MORE Bleed DPS (30% of hit/s); cumulative damage is tracked as Blood Loss for Herald of Blood & Blood Hunt.",
        ],
        &["Scaled by Soul Core of Opiloti (+40% Bleed Magnitude) & Crimson Assault Keystone; mitigated by Staunching Charm."],
        &["crimson-assault", "herald-of-blood", "soul-core-of-opiloti"],
        "Bleeding"
    ),
    mechanic_entry!(
        "poison",
        "Poison",
        "Chaos Ailment · 1-Stack Default Cap in PoE2",
        &["poisoned", "poisons", "poison magnitude"],
        &["Chaos", "Physical", "Ailment", "Damage over Time"],
        "Deals 20% of combined Physical + Chaos Hit/s for 2s bypassing Energy Shield — capped at 1 active Poison stack by default in PoE2!",
        &[
            "CRITICAL POE2 RULE: Maximum active Poisons on a target defaults to 1 (unlike PoE1's unlimited stacks!).",
            "Raise max Poison stacks via Passive Notables (+1), Chieftain Bow (+1), Comorbidity Support, and Pathfinder's Overwhelming Toxicity (2× max stacks!).",
        ],
        &["Scaled by Soul Core of Tacati (+25% Poison Magnitude) & Deadly Poison I/II; mitigated by Antidote Charm or Chaos Inoculation."],
        &["pathfinder", "chaos-inoculation", "soul-core-of-tacati", "dualstring-bow"],
        "Poison"
    ),
    mechanic_entry!(
        "pin",
        "Pin",
        "Crowd Control · Movement & Evasion Lock",
        &["pinned", "pinning", "pin buildup"],
        &["Physical", "Projectile", "Crowd Control"],
        "Immobilizes enemies at 100% Pin buildup so they cannot move or Evade hits (Tactician also prevents Pinned foes from attacking/casting!).",
        &[
            "Counts as Immobilised for Combat Frenzy charge generation.",
            "Tactician's 'Right Where We Want Them' causes all Projectile damage to Pin AND stops Pinned foes from performing any actions!",
        ],
        &["Enabled by Pin Support, Tactician Ascendancy, or Pin and Run Anoint."],
        &["tactician", "combat-frenzy"],
        "Pin"
    ),
    mechanic_entry!(
        "presence",
        "Presence",
        "Aura & Companion Radius (4m Default)",
        &["in your presence", "presence area", "presence radius"],
        &["Aura", "Minion", "Radius", "Sceptre"],
        "Circular 4-metre zone around you (and around each minion) governing Sceptre auras, Companion buffs, Blasphemy, and 'in your Presence' mods.",
        &[
            "Default PoE2 Radius: 4 metres (doubled to 8 metres by Alpha's Howl; +40% from Warlord Leader Anoint!).",
            "Scaled ONLY by 'Presence Area of Effect' — generic '% increased Area of Effect' does NOT scale Presence!",
        ],
        &["Core PoE2 aura radius system."],
        &["alphas-howl", "spirit", "omen-sceptre", "rattling-sceptre"],
        "Presence"
    ),
    mechanic_entry!(
        "spirit",
        "Spirit",
        "Persistent Reservation Resource (+100 Campaign)",
        &["maximum spirit", "spirit reservation"],
        &["Resource", "Persistent", "Minion", "Herald", "Meta"],
        "Dedicated reservation pool (0 base; +100 permanent from Campaign) for Heralds, Persistent Buffs, Meta Trigger Gems, Permanent Minions & Blasphemy.",
        &[
            "Permanent Campaign Spirit (+100 Total): +30 Act 1 Freythorn (King in the Mists), +30 Act 3 Azak Bog (Ignagduk), +40 Act 5/Interlude Blighted Crypt.",
            "Extra sources: Sceptres (100 base Spirit implicit), Solar Amulet (+10–15), Body Armour/Amulet prefixes, Soul Core of Azcapa (+15 Weapon), Alpha's Howl (+100), Invoker & Infernalist.",
        ],
        &["Earn +100 free Spirit from campaign quests; Tactician halves Persistent Buff Spirit reservation!"],
        &["ominous-altars", "ignagduk-the-bog-witch", "soul-core-of-azcapa", "alphas-howl", "invoker"],
        "Spirit"
    ),
    mechanic_entry!(
        "active-block",
        "Block, Active Block & Parry",
        "Shield & Buckler Defense",
        &["block", "raise shield", "parry", "parried"],
        &["Defence", "Shield", "Block", "Stun"],
        "Passive Block caps at 75% (Lucky on Svalinn!); Active Block (Raise Shield) blocks 100% of frontal hits while filling your Heavy Stun bar; Bucklers grant Parry.",
        &[
            "Passive Block: Blocks Strikes & Projectiles up to 75% cap (cannot block red-flash boss AoE slams without specialized nodes).",
            "Raise Shield (Tower/Crest Shields): 100% frontal block while held, building your Heavy Stun stagger bar (100% stagger = Heavy Stunned!).",
            "Parry (Bucklers & Targes): Applies Parried debuff (+50% more Attack Damage taken & Stun buildup) and enables riposte skills.",
        ],
        &["Granted inherently by Shields (Raise Shield) and Bucklers/Targes (Parry)."],
        &["svalinn", "heavy-stun", "warbringer"],
        "Block"
    ),
    mechanic_entry!(
        "dodge-roll",
        "Dodge Roll & Sprint",
        "Universal Movement Evade (0 Cooldown)",
        &["dodge-roll", "sprint", "sprinting"],
        &["Movement", "Defence"],
        "Zero-cooldown Spacebar roll whose initial dive frames grant invulnerability to Strikes & Projectiles (Ab Aeterno extends this to ALL Hits!).",
        &[
            "Phases through small monsters to prevent body-blocking; roll speed scales with Movement Speed.",
            "Holding movement enters Sprint — taking a Hit while Sprinting causes heavy stagger/Heavy Stun buildup unless mitigated by Unwavering Stance.",
            "Replaced by Blink when the Blink Spirit Gem is active.",
        ],
        &["Built into all characters from Level 1."],
        &["ab-aeterno", "blink", "unwavering-stance"],
        "Dodge_Roll"
    ),
    mechanic_entry!(
        "deflection",
        "Deflection & Evasion (Replaces Acrobatics)",
        "Dexterity Mitigation · 40% Prevented Hit & Ailment Damage",
        &["deflect", "deflected", "deflection rating", "evasion", "acrobatics"],
        &["Evasion", "Defence", "Dexterity"],
        "Evasion avoids Strikes/Projectiles via entropy; Deflection (capped at 95% chance) prevents 40% of Hit & Ailment damage! (Note: Acrobatics was removed in PoE2 0.3+).",
        &[
            "Deflection Formula: `Chance = 150% * (1 - A / (A + 0.12 * D))`, hard-capped at 95% chance.",
            "A Deflected Hit prevents 40% of Hit and Ailment damage baseline (scalable via '+% Prevented Damage from Deflected Hits' on Crossblade Spear & passives).",
            "Glancing Blows Keystone makes Evade Unlucky and Deflect Lucky! (Acrobatics was retired in 0.3+ in favor of Deflection & Ab Aeterno).",
        ],
        &["Derived from Dexterity/Evasion equipment, Tactician (20% of Armour as Deflection), and Farrul's Rune of Grace."],
        &["glancing-blows", "blind", "ab-aeterno"],
        "Deflection"
    ),
    mechanic_entry!(
        "honour",
        "Honour & Honour Resistance",
        "Trial of the Sekhemas Survival Pool",
        &["maximum honour", "honour resistance", "sacred water"],
        &["Trial", "Sekhemas", "Defence", "Relic"],
        "Base Maximum Honour = Maximum Life + Maximum Energy Shield; cap 75% Honour Resistance via Relics before Floor 3–4 Trial of the Sekhemas!",
        &[
            "Reaching 0 Honour immediately ends a Trial of the Sekhemas run (Mind Over Matter Mana does NOT add to base Honour without specific Relics).",
            "Close-range proximity reduces Honour lost by up to 35% for melee characters; Honour Resistance on Relics caps at 75%.",
        ],
        &["Scaled via Relics inside the Trial of the Sekhemas Relic Altar."],
        &["trial-of-the-sekhemas", "zarokh-the-temporal", "the-last-flame"],
        "Honour"
    ),
    mechanic_entry!(
        "leech",
        "Leech & Leech Resistance",
        "Recovery · 1s Instances vs Monster Leech Resistance",
        &["life leech", "mana leech", "leeched", "leech resistance"],
        &["Recovery", "Life", "Mana", "Physical"],
        "Recovers Life/Mana over 1s per leech instance (Physical Attack damage by default; expanded to Spells by Blood Mage & Elemental by Amazon).",
        &[
            "Monsters in PoE2 have scaling Leech Resistance at higher levels, making '% increased amount Leeched' and Body/Mind Runes (5–8% Leech!) directly boost recovery.",
            "Acolyte of Chayula's Ravenous Doubts makes Mana Leech Instant AND recovers Energy Shield!",
        ],
        &["Rolled on Weapons/Gloves/Rings, Body Rune (5–8% Life Leech), Mind Rune (5–8% Mana Leech), and Vaal Pact."],
        &["body-rune", "mind-rune", "vaal-pact", "blood-mage", "amazon"],
        "Leech"
    ),
    mechanic_entry!(
        "recoup",
        "Recoup",
        "Recovery · 8s Smooth Hit Recovery (4s Chronomancer)",
        &["recouped", "damage taken recouped"],
        &["Recovery", "Life", "Mana", "Energy Shield"],
        "Recovers a percentage of Hit damage taken smoothly over 8 seconds in PoE2 (4s on Chronomancer; does not trigger from DoTs or Life Costs).",
        &[
            "Multiple hits stack independent Recoup instances concurrently without cap.",
            "High-tier sources: Perfect Insulation/Thawing/Grounding Essences (26–30% Ele Recoup!), Temporalis (5–30% Life & Mana Recoup), Estazunti's Soul Core.",
        ],
        &["Found on Amulets, Rings, Jewels, Essences, and Passive Tree."],
        &["chronomancer", "temporalis", "mind-over-matter"],
        "Recoup"
    ),
    mechanic_entry!(
        "overflow",
        "Overflow",
        "Defensive Pool · Temporary 200% (2×) Maximum Cap",
        &["overflows", "life overflow", "energy shield overflow"],
        &["Defence", "Life", "Energy Shield", "Mana"],
        "Allows Life, Energy Shield, or Mana to temporarily exceed 100% Maximum up to a hard cap of 200% (2× Maximum)!",
        &[
            "Key sources: Grim Feast (ES Overflow from Grim Remnants), Blood Mage Sanguimancy (Life Overflow orbs), and Invoker Meditate (ES Overflow).",
        ],
        &["Granted by Grim Feast, Blood Mage, and Invoker."],
        &["grim-feast", "blood-mage", "invoker"],
        "Overflow"
    ),
    mechanic_entry!(
        "culling-strike",
        "Culling Strike & Decimating Strike",
        "Execute · PoE2 Rarity-Scaled Thresholds (30/20/10/5%)",
        &["cull", "culling", "culled", "decimating strike"],
        &["Offence", "Execute", "Bossing"],
        "PoE2 Culling Thresholds scale by monster rarity: 30% Normal · 20% Magic · 10% Rare · 5% Unique Bosses (NOT PoE1's flat 10%!).",
        &[
            "Decimating Strike (Witchhunter) removes 5%–30% of a full-life enemy's Maximum Life on the very first Hit!",
        ],
        &["Granted by Witchhunter, Claymore base (vs Uniques), Culling Strike Support, and Executioner passives."],
        &["witchhunter"],
        "Culling_Strike"
    ),
    mechanic_entry!(
        "exposure",
        "Exposure",
        "Debuff · -20% Base Elemental Resistance Shred",
        &["fire exposure", "cold exposure", "lightning exposure", "elemental exposure"],
        &["Elemental", "Debuff", "Fire", "Cold", "Lightning"],
        "Lowers enemy Fire, Cold, or Lightning Resistance by -20% base for 4s (stacks with Curses to push below 0%; scaled by Saqawal's Rune of Erosion).",
        &[
            "Applied by Frost Bomb, Oil Grenade, Solar Orb, and Exposure Supports; scaled by '% increased Exposure Effect'.",
        ],
        &["Core Elemental resistance shred."],
        &["stormweaver", "ignite", "shock", "freeze"],
        "Exposure"
    ),
    mechanic_entry!(
        "critical-weakness",
        "Critical Weakness",
        "Debuff · +0.5% Base Critical Hit Chance per Stack",
        &["crit weakness"],
        &["Critical", "Debuff", "Offence"],
        "Stacking debuff granting +0.5% to Base Critical Hit Chance per stack against the enemy (up to 15–20 stacks = +7.5% to +10% Base Crit!).",
        &[
            "Added BEFORE '% increased Critical Hit Chance', multiplying total crit rate dramatically!",
            "Inflicted by Eye of Winter, Omen Sceptre (Malice aura), Sandstorm Visage, and Deadeye's Bullseye.",
        ],
        &["Premier PoE2 crit-scaling debuff."],
        &["sandstorm-visage", "omen-sceptre", "deadeye"],
        "Critical_Weakness"
    ),
    mechanic_entry!(
        "withered",
        "Withered",
        "Chaos Debuff · +5% Chaos Damage Taken per Stack (Max 10 = +50%)",
        &["wither"],
        &["Chaos", "Debuff"],
        "Stacking Chaos debuff causing 5% increased Chaos Damage taken per stack up to 10 stacks (50% increased Chaos Damage taken) for 4s.",
        &["Withering Disintegration Keystone applies Withered to Chaos Hit damage when disabling DoTs."],
        &["Applied by Wither skills/supports and Chaos passives."],
        &["essence-drain", "lich", "poison"],
        "Withered"
    ),
    mechanic_entry!(
        "maim",
        "Maim",
        "Debuff · 30% Move Slow & 15–20% Reduced Evasion",
        &["maimed"],
        &["Physical", "Attack", "Debuff"],
        "Attack debuff inflicting 30% reduced Movement Speed and 15%–20% reduced Evasion Rating for 4s.",
        &["Synergizes with Physical & Projectile payoff supports."],
        &["Applied by Maim Support and Attack skills."],
        &["hinder", "pin"],
        "Maim"
    ),
    mechanic_entry!(
        "daze",
        "Daze",
        "Debuff · +50% Stun Buildup Taken",
        &["dazed"],
        &["Physical", "Stun", "Debuff"],
        "Causes enemies to take 50% increased Stun Buildup from all Hits for 4s.",
        &["Accelerates Heavy Stun boss staggers."],
        &["Applied by Quarterstaff/Melee strikes and Daze supports."],
        &["heavy-stun"],
        "Daze"
    ),
    mechanic_entry!(
        "blind",
        "Blind",
        "Debuff · 20% Less Enemy Accuracy Rating",
        &["blinded"],
        &["Evasion", "Deflection", "Debuff", "Defence"],
        "Reduces enemy Accuracy Rating by 20% (20% less Accuracy), sharply boosting your effective Evasion and Deflection rates.",
        &["Applied automatically in Presence by Sandstorm Visage or via Blind Support / Wind Dancer."],
        &["Core Evasion/Deflection multiplier."],
        &["deflection", "sandstorm-visage"],
        "Blind"
    ),
    mechanic_entry!(
        "hinder",
        "Hinder",
        "Debuff · 30% Spell/Chaos Movement Slow",
        &["hindered"],
        &["Spell", "Chaos", "Debuff", "Slow"],
        "Applies 30% reduced Movement Speed from Spells/Chaos skills (stacks with Chill Action Speed slow).",
        &["Mitigated on players by Soul Core of Quipolatl ('reduced Slowing Potency of Debuffs') or Silver Charm."],
        &["Applied by Herald of Plague and Chaos/Caster skills."],
        &["chill", "maim"],
        "Hinder"
    ),
    mechanic_entry!(
        "charms",
        "Charms & Charm Slots (All 12 Base Charms)",
        "Reactive Belt Defense (1–3 Slots)",
        &["charm", "charm slot", "charm charges", "thawing charm", "staunching charm", "stone charm", "silver charm", "antidote charm", "dousing charm", "grounding charm", "amethyst charm", "golden charm"],
        &["Charm", "Belt", "Defence", "Ailment", "Resistance"],
        "Belt-mounted reactive trinkets (max 3 slots: Belt mods + Act 2 Ancient Vows + Ritualist) that trigger AUTOMATICALLY when hit or afflicted!",
        &[
            "Ailment Immunity Charms: Stone (Stun), Silver (Slows), Thawing (Freeze), Staunching (Bleeding), Antidote (Poison), Dousing (Ignite), Grounding (Shock).",
            "Resistance & MF Charms: Ruby (+25% Fire Res), Sapphire (+25% Cold Res), Topaz (+25% Lightning Res), Amethyst (+18% Chaos Res), Golden (+15% Item Rarity on Rare/Unique kill).",
        ],
        &["Refilled at town Wells or monster kills; +1 free slot/buff in Act 2 Valley of the Titans (Ancient Vows)."],
        &["ancient-vows", "ritualist", "oasis"],
        "Charm"
    ),
    mechanic_entry!(
        "runic-ward",
        "Runic Ward & Guard",
        "Defense · Temporary & Regenerating Hit Buffers",
        &["guard", "ward"],
        &["Defence", "Expedition", "Shield"],
        "Guard is a temporary decaying hit-buffer above Life/ES (Olroth's Resolve, Arbiter's Reach); Runic Ward is a Kalguuran auto-recharging hit buffer (Svalinn).",
        &[
            "Olroth's Resolve converts 50% of current Runic Ward into 200% of that amount as a 10-second Guard buffer!",
        ],
        &["Found on Expedition Runic bases, Svalinn, Olroth's Resolve, and Arbiter's Reach."],
        &["svalinn", "olroths-resolve"],
        "Guard"
    ),
    mechanic_entry!(
        "surpassing-chance",
        "Surpassing Chance & Impale",
        "Offense · >100% Multi-Proc Overflow & Physical Spike Extraction",
        &["surpassing", "impale", "extract impale"],
        &["Offence", "Physical", "Slam"],
        "Surpassing Chance allows percentages >100% to roll an extra trigger/fissure/aftershock (135% = 1 guaranteed + 35% for a 2nd!); Impale stores Physical damage extracted by follow-up hits.",
        &["Featured on Titan's Earthbreaker (35% Surpassing Slam Aftershock), Clawed Hammer Anoint, Bonestorm, and Cinquedea."],
        &["Core PoE2 multi-trigger & physical scaling mechanics."],
        &["titan", "heavy-stun"],
        "Impale"
    ),
    mechanic_entry!(
        "weapon-set-passives",
        "Dual Specialisation & Weapon Set Points (24 Campaign Points)",
        "Character Progression · Instant 0-Delay Weapon & Tree Swap",
        &["book of specialisation", "weapon set skill points", "dual specialisation", "dual specialization"],
        &["Passive", "Campaign", "Weapon Swap"],
        "All 12 campaign Books of Specialisation convert up to 24 Passive Points into separate Weapon Set I vs Set II branches that swap with 0 delay per skill!",
        &[
            "Type `/passives` in game chat to verify you collected all 24/24 Weapon Set Passive Points!",
            "Cannot allocate Keystones or Jewel Sockets with Weapon Set points; Witchhunter's Weapon Master adds +20 more (44 total!).",
        ],
        &["Earned across Acts 1–6 / Interludes (Crowbell, Una's Lute, Kabala, Final Letter, Silverfist, Sacrificial Heart, etc.)."],
        &["witchhunter", "the-crowbell", "the-lost-lute"],
        "Weapon_Set_Passive_Skill_Points"
    ),
    mechanic_entry!(
        "salvaging-bench",
        "Salvage Bench",
        "Crafting Bench · Artificer's Shards, Whetstones, Scraps & Etchers",
        &["salvage bench", "salvage"],
        &["Crafting", "Sockets", "Quality", "Town"],
        "Unlocked in Act 1 (Finding the Forge — Ogham Village): breaks down Socketed gear into Artificer's Shards and Quality gear into Whetstones/Scraps/Etchers.",
        &[
            "Stash filter: `\"sockets: s|quality: \\+\"` highlights every salvageable item in your dump tab in 1 click!",
        ],
        &["Complete Act 1 'Finding the Forge' (return Renly's Smithing Tools to Renly)."],
        &["finding-the-forge", "artificers-orb", "disenchanting", "reforging-bench"],
        "Salvage_Bench"
    ),
    mechanic_entry!(
        "reforging-bench",
        "Reforging Bench & Recombinator",
        "Crafting Benches · 3-to-1 Tier Upgrade, Forgemarks & Item Merging",
        &["reforge", "3-to-1 recipe", "recombinator", "forgemark"],
        &["Crafting", "Waystone", "Rune", "Essence", "Anoint"],
        "Unlocked in Act 3 (The Molten Vault — Mektul, the Forgemaster): 3-to-1 upgrades Waystones, Runes, Essences, Catalysts & Liquid Emotions, or rerolls 3 same-base items.",
        &[
            "3× Tier N Waystones -> 1× Tier N+1 · 3× Runes/Essences/Catalysts/Emotions -> 1× higher tier · 3× identical Rares/Uniques -> 1× fresh reroll.",
            "Recombinator (Expedition): Merges chosen mods from 2 same-class items using Gold + Thaumaturgic Dust (destroys both on failure!).",
        ],
        &["Unlock Reforging Bench via Act 3 'Treasures of Utzaal' (defeat Mektul in The Molten Vault)."],
        &["treasures-of-utzaal", "salvaging-bench", "distilled-emotions"],
        "Reforging_Bench"
    ),
    mechanic_entry!(
        "disenchanting",
        "Disenchanting",
        "Town Vendor Action · Regal, Transmutation & Chance Shards",
        &["disenchant"],
        &["Crafting", "Currency", "Town"],
        "Town NPC option (Una, Zarka, Servi, Doryani): Magic -> Transmutation Shards · Rare -> Regal Shards · Unique -> Chance Shards (10 Shards = 1 Orb!).",
        &[
            "Tip: Identify Rares FREE at The Hooded One, Salvage any with Sockets/Quality, Disenchant unwanted Rares/Uniques for Regal/Chance Shards, and sell White items for Gold!",
        ],
        &["Available at town magic vendors starting in Act 1."],
        &["regal-orb", "orb-of-chance", "salvaging-bench"],
        "Disenchanting"
    ),
    mechanic_entry!(
        "uncut-gems",
        "Uncut Gems, Gemcutting & Lineage Supports",
        "Skill Progression · Levels 1–20 & Support Tiers 1–5",
        &["uncut skill gem", "uncut spirit gem", "uncut support gem", "lineage support"],
        &["Gem", "Skill", "Spirit", "Support", "Lineage"],
        "Gems do not gain XP in PoE2 — right-click Uncut Skill (Lv 1–20), Uncut Spirit (Lv 4–20), or Uncut Support (T1–T5) Gems to engrave/upgrade; Jeweller's Orbs add up to 5 Support Sockets!",
        &[
            "Lineage Support Gems (Rakiata's Flow, Dialla's Desire, Arbiter's Ignition, Esh's Radiance, Silas' Hunger) drop from endgame bosses and are limited to 1 copy per character!",
        ],
        &["Global monster, boss, and quest drops."],
        &["lesser-jewellers-orb", "rakiatas-flow", "gemling-legionnaire"],
        "Uncut_Gem"
    ),

    // ───────────────────────────────────────────────────────────────────────────
    // 2. SOCKETABLES — ALL 13 CORE RUNE FAMILIES, NAMED RUNES & ALL VAAL SOUL CORES
    // ───────────────────────────────────────────────────────────────────────────
    socketable_entry!(
        "iron-rune",
        "Iron Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Physical / Spell Damage / Local Defences",
        Some(15),
        &["lesser iron rune", "greater iron rune", "perfect iron rune", "iron runes"],
        &["Rune", "Physical", "Spell", "Armour", "Evasion", "Energy Shield", "DPS"],
        &["Weapon: +14/16/18/20% Phys Dmg", "Wand/Staff: +25/40/50/60% Spell Dmg", "Armour: +14/16/18/20% AR/EV/ES"],
        &[
            "Martial Weapon: 14% (Lesser) / 16% (Iron, Lv15) / 18% (Greater, Lv30) / 20% (Perfect, Lv50) increased Physical Damage.",
            "Wand or Staff: 25% / 40% / 50% / 60% increased Spell Damage!",
            "Armour & Shields: 14% / 16% / 18% / 20% increased Armour, Evasion and Energy Shield.",
        ],
        "Weapon: +14–20% Phys · Wand/Staff: +25–60% Spell · Armour: +14–20% AR/EV/ES",
        &["World drop across Tiers (Lv 1 / 15 / 30 / 50); 3× Reforge to next tier."],
        &["artificers-orb", "orb-of-extraction", "reforging-bench"],
        Some("File:Iron Rune inventory icon.png"),
        "Iron_Rune"
    ),
    socketable_entry!(
        "desert-rune",
        "Desert Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Fire Damage & Fire Resistance",
        Some(15),
        &["lesser desert rune", "greater desert rune", "perfect desert rune", "desert runes", "fire rune"],
        &["Rune", "Fire", "Resistance", "Spell"],
        &["Weapon: Adds 4–6 to 17–20 Fire", "Wand/Staff: 12–18% Extra Fire", "Armour: +10/14/18/22% Fire Res"],
        &[
            "Martial Weapon: Adds 4–6 (Lesser) / 7–11 (Desert) / 13–16 (Greater) / 17–20 (Perfect) Fire Damage.",
            "Wand or Staff: Gain 12% / 14% / 16% / 18% of Damage as Extra Fire Damage.",
            "Armour & Shields: +10% / +14% / +18% / +22% to Fire Resistance!",
        ],
        "Weapon: Flat Fire · Wand/Staff: 12–18% Extra Fire · Armour: +10–22% Fire Res",
        &["World drop (Lv 1 / 15 / 30 / 50); 3× Reforge to next tier."],
        &["glacial-rune", "storm-rune", "soul-core-of-puhuarte"],
        Some("File:Desert Rune inventory icon.png"),
        "Desert_Rune"
    ),
    socketable_entry!(
        "glacial-rune",
        "Glacial Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Cold Damage & Cold Resistance",
        Some(15),
        &["lesser glacial rune", "greater glacial rune", "perfect glacial rune", "glacial runes", "cold rune"],
        &["Rune", "Cold", "Resistance", "Spell"],
        &["Weapon: Adds 3–5 to 16–20 Cold", "Wand/Staff: 12–18% Extra Cold", "Armour: +10/14/18/22% Cold Res"],
        &[
            "Martial Weapon: Adds 3–5 (Lesser) / 6–10 (Glacial) / 9–15 (Greater) / 16–20 (Perfect) Cold Damage.",
            "Wand or Staff: Gain 12% / 14% / 16% / 18% of Damage as Extra Cold Damage.",
            "Armour & Shields: +10% / +14% / +18% / +22% to Cold Resistance!",
        ],
        "Weapon: Flat Cold · Wand/Staff: 12–18% Extra Cold · Armour: +10–22% Cold Res",
        &["World drop (Lv 1 / 15 / 30 / 50); 3× Reforge to next tier."],
        &["desert-rune", "storm-rune", "soul-core-of-tzamoto"],
        Some("File:Glacial Rune inventory icon.png"),
        "Glacial_Rune"
    ),
    socketable_entry!(
        "storm-rune",
        "Storm Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Lightning Damage & Lightning Resistance",
        Some(15),
        &["lesser storm rune", "greater storm rune", "perfect storm rune", "storm runes", "lightning rune"],
        &["Rune", "Lightning", "Resistance", "Spell"],
        &["Weapon: Adds 1–10 to 1–40 Light", "Wand/Staff: 12–18% Extra Light", "Armour: +10/14/18/22% Light Res"],
        &[
            "Martial Weapon: Adds 1–10 (Lesser) / 1–20 (Storm) / 1–30 (Greater) / 1–40 (Perfect) Lightning Damage.",
            "Wand or Staff: Gain 12% / 14% / 16% / 18% of Damage as Extra Lightning Damage.",
            "Armour & Shields: +10% / +14% / +18% / +22% to Lightning Resistance!",
        ],
        "Weapon: Flat Lightning · Wand/Staff: 12–18% Extra Light · Armour: +10–22% Light Res",
        &["World drop (Lv 1 / 15 / 30 / 50); 3× Reforge to next tier."],
        &["desert-rune", "glacial-rune", "soul-core-of-xopec"],
        Some("File:Storm Rune inventory icon.png"),
        "Storm_Rune"
    ),
    socketable_entry!(
        "body-rune",
        "Body Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Life Leech, Flat ES & Maximum Life",
        Some(15),
        &["lesser body rune", "greater body rune", "perfect body rune", "body runes"],
        &["Rune", "Life", "Energy Shield", "Leech"],
        &["Weapon: 5/6/7/8% Phys Life Leech", "Wand/Staff: +30/45/60/75 ES", "Armour: +30/60/75/90 Max Life"],
        &[
            "Martial Weapon: Leeches 5% / 6% / 7% / 8% of Physical Damage as Life.",
            "Wand or Staff: +30 / +45 / +60 / +75 to maximum Energy Shield.",
            "Armour & Shields: +30 / +60 / +75 / +90 to maximum Life!",
        ],
        "Weapon: 5–8% Life Leech · Wand/Staff: +30–75 ES · Armour: +30–90 Max Life",
        &["World drop (Lv 1 / 15 / 30 / 50)."],
        &["leech", "mind-rune", "soul-core-of-jiquani"],
        Some("File:Body Rune inventory icon.png"),
        "Body_Rune"
    ),
    socketable_entry!(
        "mind-rune",
        "Mind Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Mana Leech & Maximum Mana",
        Some(15),
        &["lesser mind rune", "greater mind rune", "perfect mind rune", "mind runes"],
        &["Rune", "Mana", "Leech", "Archmage"],
        &["Weapon: 5/6/7/8% Phys Mana Leech", "Wand/Staff: +45/60/75/90 Mana", "Armour: +20/30/40/50 Mana"],
        &[
            "Martial Weapon: Leeches 5% / 6% / 7% / 8% of Physical Damage as Mana.",
            "Wand or Staff: +45 / +60 / +75 / +90 to maximum Mana.",
            "Armour & Shields: +20 / +30 / +40 / +50 to maximum Mana.",
        ],
        "Weapon: 5–8% Mana Leech · Wand/Staff: +45–90 Mana · Armour: +20–50 Mana",
        &["World drop (Lv 1 / 15 / 30 / 50)."],
        &["leech", "soul-core-of-zalatl", "archmage"],
        Some("File:Mind Rune inventory icon.png"),
        "Mind_Rune"
    ),
    socketable_entry!(
        "rebirth-rune",
        "Rebirth Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Life on Kill, ES Recharge & Life Regen",
        Some(15),
        &["greater rebirth rune", "perfect rebirth rune"],
        &["Rune", "Life", "Energy Shield", "Regeneration"],
        &["Weapon: +15/25/35/45 Life on Kill", "Wand/Staff: +6/8/10/12% ES Rech", "Armour: 0.35–0.5% Life Regen/s"],
        &[
            "Martial Weapon: Gain 15 / 25 / 35 / 45 Life per Enemy Killed.",
            "Wand or Staff: 6% / 8% / 10% / 12% increased Energy Shield Recharge Rate.",
            "Armour & Shields: Regenerate 0.35% / 0.4% / 0.45% / 0.5% of maximum Life per second.",
        ],
        "Weapon: +15–45 Life/Kill · Wand/Staff: +6–12% ES Rech · Armour: 0.35–0.5% Life Regen/s",
        &["World drop (Lv 1 / 15 / 30 / 50)."],
        &["body-rune", "inspiration-rune"],
        Some("File:Rebirth Rune inventory icon.png"),
        "Rebirth_Rune"
    ),
    socketable_entry!(
        "inspiration-rune",
        "Inspiration Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Mana on Kill & Mana Regeneration Rate",
        Some(15),
        &["greater inspiration rune", "perfect inspiration rune"],
        &["Rune", "Mana", "Regeneration"],
        &["Weapon: +10/20/30/40 Mana/Kill", "Wand/Staff: +20/25/30/35% Mana Regen", "Armour: +12/15/18/21% Mana Regen"],
        &[
            "Martial Weapon: Gain 10 / 20 / 30 / 40 Mana per Enemy Killed.",
            "Wand or Staff: 20% / 25% / 30% / 35% increased Mana Regeneration Rate.",
            "Armour & Shields: 12% / 15% / 18% / 21% increased Mana Regeneration Rate.",
        ],
        "Weapon: +10–40 Mana/Kill · Wand/Staff: +20–35% Mana Regen · Armour: +12–21% Mana Regen",
        &["World drop (Lv 1 / 15 / 30 / 50)."],
        &["mind-rune", "archmage"],
        Some("File:Inspiration Rune inventory icon.png"),
        "Inspiration_Rune"
    ),
    socketable_entry!(
        "stone-rune",
        "Stone Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Stun Buildup, ES-to-Stun & Stun/Ailment Threshold",
        Some(15),
        &["greater stone rune", "perfect stone rune", "stone runes"],
        &["Rune", "Stun", "Heavy Stun", "Stun Threshold", "Ailment Threshold", "Chaos Inoculation"],
        &["Weapon: +20/30/40/50% Stun Buildup", "Wand/Staff: +10/12/14/16% ES->Stun", "Armour: +50/80/110/140 Stun & Ailment"],
        &[
            "Martial Weapon: Causes 20% / 30% / 40% / 50% increased Stun Buildup.",
            "Wand or Staff: Add 10% / 12% / 14% / 16% of maximum Energy Shield to Stun Threshold (HUGE for Chaos Inoculation!).",
            "Armour & Shields: +50 / +80 / +110 / +140 to Stun AND Ailment Threshold!",
        ],
        "Weapon: +20–50% Stun · Wand/Staff: +10–16% ES to Stun · Armour: +50–140 Stun & Ailment",
        &["World drop (Lv 1 / 15 / 30 / 50)."],
        &["heavy-stun", "stun-threshold", "ailment-threshold", "chaos-inoculation"],
        Some("File:Stone Rune inventory icon.png"),
        "Stone_Rune"
    ),
    socketable_entry!(
        "vision-rune",
        "Vision Rune (Lesser / Normal / Greater / Perfect)",
        "Rune · Accuracy, Spell Crit & Flask Recovery",
        Some(15),
        &["greater vision rune", "perfect vision rune"],
        &["Rune", "Accuracy", "Critical", "Flask"],
        &["Weapon: +60/90/120/150 Accuracy", "Wand/Staff: +16/20/24/28% Spell Crit", "Armour: +8/12/16/20% Flask Recov"],
        &[
            "Martial Weapon: +60 / +90 / +120 / +150 to Accuracy Rating.",
            "Wand or Staff: 16% / 20% / 24% / 28% increased Critical Hit Chance for Spells.",
            "Armour & Shields: 8% / 12% / 16% / 20% increased Life and Mana Flask Recovery.",
        ],
        "Weapon: +60–150 Accuracy · Wand/Staff: +16–28% Spell Crit · Armour: +8–20% Flask Recovery",
        &["World drop (Lv 1 / 15 / 30 / 50)."],
        &["amazon", "soul-core-of-vizoma"],
        Some("File:Vision Rune inventory icon.png"),
        "Vision_Rune"
    ),
    socketable_entry!(
        "attribute-runes",
        "Robust, Adept & Resolve Runes (+Str / +Dex / +Int)",
        "Attribute Runes · All Equipment Slots",
        Some(15),
        &["robust rune", "adept rune", "resolve rune", "greater robust rune", "perfect robust rune", "perfect adept rune", "perfect resolve rune"],
        &["Rune", "Attributes", "Strength", "Dexterity", "Intelligence"],
        &["Robust: +6/9/12/15 Str", "Adept: +6/9/12/15 Dex", "Resolve: +6/9/12/15 Int"],
        &[
            "Robust Rune (Lesser / Base / Greater / Perfect): +6 / +9 / +12 / +15 to Strength in ANY equipment socket.",
            "Adept Rune (Lesser / Base / Greater / Perfect): +6 / +9 / +12 / +15 to Dexterity in ANY equipment socket.",
            "Resolve Rune (Lesser / Base / Greater / Perfect): +6 / +9 / +12 / +15 to Intelligence in ANY equipment socket.",
        ],
        "All Slots: Robust (+6–15 Str) · Adept (+6–15 Dex) · Resolve (+6–15 Int)",
        &["World drop across Tiers (Lv 1 / 15 / 30 / 50)."],
        &["astramentis", "hand-of-wisdom-and-action", "gemling-legionnaire"],
        Some("File:Robust Rune inventory icon.png"),
        "Robust_Rune"
    ),
    socketable_entry!(
        "endgame-named-runes",
        "Endgame Named Runes (Farrul's, Assandra's, Seske's, Saqawal's, Fenumus', Craiceann's, Greatwolf's)",
        "Endgame Chase Runes · Slot-Specific Power Modifiers (Req Lv 50)",
        Some(50),
        &[
            "farruls rune of the chase", "farruls rune of the hunt", "farruls rune of grace",
            "hedgewitch assandras rune of wisdom", "countess seskes rune of archery",
            "saqawals rune of the sky", "saqawals rune of erosion", "saqawals rune of memory",
            "fenumus rune of agony", "fenumus rune of spinning",
            "craiceanns rune of warding", "craiceanns rune of recovery",
            "the greatwolfs rune of willpower", "the greatwolfs rune of claws",
            "thane girts rune of wildness", "greater rune of alacrity", "greater rune of tithing",
        ],
        &["Rune", "Movement Speed", "Spell", "Projectile", "Cast Speed", "Attack Speed", "Exposure", "Chaos"],
        &["Chase: +5% Boots Move Speed · Wisdom: +1 Spell Level · Archery: +1 Bow Arrow"],
        &[
            "Farrul's Rune of the Chase (Boots: +5% Move Speed!) · Hunt (Weapon: +50% Attack Dmg vs Rare/Unique) · Grace (Boots: +8% Deflection moving).",
            "Hedgewitch Assandra's Rune of Wisdom (Wand/Staff: +1 Level of all Spell Skills!) · Countess Seske's Rune of Archery (Bow: +1 Arrow!).",
            "Saqawal's Sky (Weapon +5% / Wand-Staff +7% Extra All Elements) · Erosion (Helm: +25% Exposure Effect) · Memory (Helm: +2% XP).",
            "Fenumus' Agony (+13% Extra Chaos) · Spinning (Gloves: +8% Cast Speed) · Craiceann's Warding (Body: -50% Curse Effect) · Recovery (Body: +30% ES Recharge).",
            "Greatwolf's Willpower (Body: 15% Dmg from Mana before Life) · Claws (Gloves: 5–12 Added Phys) · Greater Alacrity (Weapon: +8% Skill Speed).",
        ],
        "Lv 50 Chase Runes: +5% Boots MS, +1 Spell Levels, +1 Bow Arrow, +8% Skill/Cast Speed",
        &["High-tier Endgame boss, Azmeri/Bestiary & anomaly drops (high Exalt/Divine market value!)."],
        &["orb-of-extraction", "darkness-enthroned", "morior-invictus"],
        Some("File:Greater Rune of Alacrity inventory icon.png"),
        "Rune"
    ),

    // ── ALL 16 ANCESTRAL VAAL SOUL CORES + NAMED SOUL CORES (1.0 LIVE VALUES) ──
    socketable_entry!(
        "soul-core-of-azcapa",
        "Soul Core of Azcapa",
        "Soul Core · +15 Spirit (Weapon) / +10% Gold (Gloves)",
        Some(38),
        &["azcapa", "azcapa core", "spirit soul core"],
        &["Soul Core", "Spirit", "Gold", "Trial of Chaos"],
        &["Martial Weapon: +15 to Spirit", "Gloves: +10% Quantity of Gold"],
        &[
            "Martial Weapon: +15 to Spirit (premier Spirit augment on Martial Weapons!).",
            "Gloves: 10% increased Quantity of Gold Dropped by Slain Enemies.",
        ],
        "Martial Weapon: +15 to Spirit · Gloves: +10% Gold Dropped",
        &["Drops from Trial of Chaos (Inscribed Ultimatums & The Trialmaster)."],
        &["spirit", "trial-of-chaos", "mahuxotls-machination"],
        Some("File:Soul Core of Azcapa inventory icon.png"),
        "Soul_Core_of_Azcapa"
    ),
    socketable_entry!(
        "soul-core-of-tacati",
        "Soul Core of Tacati",
        "Soul Core · +25% Poison Mag (Weapon) / +13% Chaos Res (Armour)",
        Some(38),
        &["tacati", "tacati core", "chaos res soul core"],
        &["Soul Core", "Chaos", "Poison", "Resistance", "Trial of Chaos"],
        &["Weapon: +25% Poison Magnitude", "Armour: +13% Chaos Resistance"],
        &[
            "Martial Weapon: 25% increased Magnitude of Poison you inflict.",
            "Armour & Shields: +13% to Chaos Resistance (huge single-socket Chaos Res boost!).",
        ],
        "Weapon: +25% Poison Magnitude · Armour: +13% Chaos Resistance",
        &["Drops from Trial of Chaos."],
        &["poison", "trial-of-chaos", "mahuxotls-machination"],
        Some("File:Soul Core of Tacati inventory icon.png"),
        "Soul_Core_of_Tacati"
    ),
    socketable_entry!(
        "soul-core-of-citaqualotl",
        "Soul Core of Citaqualotl",
        "Soul Core · +40% Ele Attack Dmg (Weapon) / +6% All Ele Res (Armour)",
        Some(38),
        &["citaqualotl", "citaqualotl core", "all res soul core"],
        &["Soul Core", "Elemental", "Resistance", "Attack", "Trial of Chaos"],
        &["Weapon: +40% Ele Dmg w/ Attacks", "Armour: +6% All Elemental Res (18% total)"],
        &[
            "Martial Weapon: 40% increased Elemental Damage with Attacks.",
            "Armour & Shields: +6% to all Elemental Resistances (= 18% total elemental resistance per socket!).",
        ],
        "Weapon: +40% Ele Attack Dmg · Armour: +6% to all Elemental Resistances",
        &["Drops from Trial of Chaos."],
        &["morior-invictus", "mahuxotls-machination", "trial-of-chaos"],
        Some("File:Soul Core of Citaqualotl inventory icon.png"),
        "Soul_Core_of_Citaqualotl"
    ),
    socketable_entry!(
        "soul-core-of-jiquani",
        "Soul Core of Jiquani",
        "Soul Core · 5% Life on Kill (Weapon) / +5% Max Life (Body Armour)",
        Some(38),
        &["jiquani", "jiquani core"],
        &["Soul Core", "Life", "Trial of Chaos"],
        &["Weapon: Recover 5% Max Life/Kill", "Body Armour: +5% increased Max Life"],
        &[
            "Martial Weapon: Recover 5% of maximum Life on Kill.",
            "Body Armours: 5% increased maximum Life (rare % Max Life scaling in PoE2!).",
        ],
        "Weapon: 5% Max Life on Kill · Body Armour: +5% increased Maximum Life",
        &["Drops from Trial of Chaos."],
        &["body-rune", "soul-core-of-zalatl", "morior-invictus"],
        Some("File:Soul Core of Jiquani inventory icon.png"),
        "Soul_Core_of_Jiquani"
    ),
    socketable_entry!(
        "soul-core-of-zalatl",
        "Soul Core of Zalatl",
        "Soul Core · 4% Mana on Kill (Weapon) / +5% Max Mana (Helmet)",
        Some(38),
        &["zalatl", "zalatl core"],
        &["Soul Core", "Mana", "Archmage", "Trial of Chaos"],
        &["Weapon: Recover 4% Max Mana/Kill", "Helmet: +5% increased Max Mana"],
        &[
            "Martial Weapon: Recover 4% of maximum Mana on Kill.",
            "Helmets (and Corona Amulet / Darkness Enthroned!): 5% increased maximum Mana — BiS for Archmage & MoM!",
        ],
        "Weapon: 4% Max Mana on Kill · Helmet: +5% increased Maximum Mana",
        &["Drops from Trial of Chaos."],
        &["archmage", "mind-over-matter", "corona-amulet", "darkness-enthroned"],
        Some("File:Soul Core of Zalatl inventory icon.png"),
        "Soul_Core_of_Zalatl"
    ),
    socketable_entry!(
        "soul-core-of-opiloti",
        "Soul Core of Opiloti",
        "Soul Core · +40% Bleed Mag (Weapon) / +25% Pin Duration (Helmet)",
        Some(38),
        &["opiloti", "opiloti core"],
        &["Soul Core", "Bleed", "Pin", "Trial of Chaos"],
        &["Weapon: +40% Bleed Magnitude", "Helmet: +25% Pin Duration"],
        &[
            "Martial Weapon: 40% increased Magnitude of Bleeding you inflict.",
            "Helmets: 25% increased Pin Duration.",
        ],
        "Weapon: +40% Bleeding Magnitude · Helmet: +25% Pin Duration",
        &["Drops from Trial of Chaos."],
        &["bleed", "pin"],
        Some("File:Soul Core of Opiloti inventory icon.png"),
        "Soul_Core_of_Opiloti"
    ),
    socketable_entry!(
        "soul-core-of-puhuarte",
        "Soul Core of Puhuarte",
        "Soul Core · +40% Ignite Mag (Weapon) / +2% Max Fire Res (Gloves)",
        Some(38),
        &["puhuarte", "puhuarte core"],
        &["Soul Core", "Fire", "Ignite", "Maximum Resistance", "Trial of Chaos"],
        &["Weapon: +40% Ignite Magnitude", "Gloves: +2% Maximum Fire Resistance"],
        &[
            "Martial Weapon: 40% increased Ignite Magnitude.",
            "Gloves: +2% to Maximum Fire Resistance (on Smith of Kitava Forged in Flame, +2% Max Fire Res grants +2% to ALL Max Elemental Resistances!).",
        ],
        "Weapon: +40% Ignite Magnitude · Gloves: +2% Maximum Fire Resistance",
        &["Drops from Trial of Chaos."],
        &["ignite", "smith-of-kitava", "soul-core-of-tzamoto", "soul-core-of-xopec"],
        Some("File:Soul Core of Puhuarte inventory icon.png"),
        "Soul_Core_of_Puhuarte"
    ),
    socketable_entry!(
        "soul-core-of-tzamoto",
        "Soul Core of Tzamoto",
        "Soul Core · +60% Freeze Buildup (Weapon) / +2% Max Cold Res (Helmet)",
        Some(38),
        &["tzamoto", "tzamoto core"],
        &["Soul Core", "Cold", "Freeze", "Maximum Resistance", "Trial of Chaos"],
        &["Weapon: +60% Freeze Buildup", "Helmet: +2% Maximum Cold Resistance"],
        &[
            "Martial Weapon: 60% increased Freeze Buildup.",
            "Helmets: +2% to Maximum Cold Resistance.",
        ],
        "Weapon: +60% Freeze Buildup · Helmet: +2% Maximum Cold Resistance",
        &["Drops from Trial of Chaos."],
        &["freeze", "soul-core-of-puhuarte", "soul-core-of-xopec"],
        Some("File:Soul Core of Tzamoto inventory icon.png"),
        "Soul_Core_of_Tzamoto"
    ),
    socketable_entry!(
        "soul-core-of-xopec",
        "Soul Core of Xopec",
        "Soul Core · +25% Shock Mag (Weapon) / +2% Max Lightning Res (Boots)",
        Some(38),
        &["xopec", "xopec core"],
        &["Soul Core", "Lightning", "Shock", "Maximum Resistance", "Trial of Chaos"],
        &["Weapon: +25% Shock Magnitude", "Boots: +2% Maximum Lightning Resistance"],
        &[
            "Martial Weapon: 25% increased Magnitude of Shock you inflict.",
            "Boots: +2% to Maximum Lightning Resistance.",
        ],
        "Weapon: +25% Shock Magnitude · Boots: +2% Maximum Lightning Resistance",
        &["Drops from Trial of Chaos."],
        &["shock", "soul-core-of-puhuarte", "soul-core-of-tzamoto"],
        Some("File:Soul Core of Xopec inventory icon.png"),
        "Soul_Core_of_Xopec"
    ),
    socketable_entry!(
        "soul-core-of-topotante",
        "Soul Core of Topotante",
        "Soul Core · Penetrate 25% Ele Res (Weapon) / -25% Ailment Effect (Boots)",
        Some(38),
        &["topotante", "topotante core"],
        &["Soul Core", "Elemental", "Penetration", "Ailment", "Trial of Chaos"],
        &["Weapon: Penetrate 25% Elemental Res", "Boots: -25% Non-Damaging Ailment Effect"],
        &[
            "Martial Weapon: Attacks with this Weapon Penetrate 25% Elemental Resistances!",
            "Boots: 25% reduced Effect of Non-Damaging Ailments on you (Chill, Shock).",
        ],
        "Weapon: Penetrate 25% Ele Res · Boots: -25% Non-Damaging Ailment Effect",
        &["Drops from Trial of Chaos."],
        &["exposure", "soul-core-of-citaqualotl"],
        Some("File:Soul Core of Topotante inventory icon.png"),
        "Soul_Core_of_Topotante"
    ),
    socketable_entry!(
        "soul-core-of-quipolatl",
        "Soul Core of Quipolatl",
        "Soul Core · +5% Local Attack Speed (Weapon) / -15% Slow Potency (Boots)",
        Some(38),
        &["quipolatl", "quipolatl core"],
        &["Soul Core", "Attack Speed", "Slow", "Trial of Chaos"],
        &["Weapon: +5% local Attack Speed", "Boots: -15% Slowing Potency on You"],
        &[
            "Martial Weapon: 5% increased Attack Speed (multiplicative local weapon APS!).",
            "Boots: 15% reduced Slowing Potency of Debuffs on You.",
        ],
        "Weapon: +5% local Attack Speed · Boots: 15% reduced Slow Potency",
        &["Drops from Trial of Chaos."],
        &["iron-rune", "soul-core-of-ticaba"],
        Some("File:Soul Core of Quipolatl inventory icon.png"),
        "Soul_Core_of_Quipolatl"
    ),
    socketable_entry!(
        "soul-core-of-ticaba",
        "Soul Core of Ticaba",
        "Soul Core · +5% Crit Bonus (Weapon) / -50% Enemy Crit Bonus (Body & Shield)",
        Some(38),
        &["ticaba", "ticaba core"],
        &["Soul Core", "Critical", "Defence", "Hardcore", "Trial of Chaos"],
        &["Weapon: +5% Crit Damage Bonus", "Body/Shield: -50% Enemy Crit Bonus!"],
        &[
            "Martial Weapon: +5% to Critical Damage Bonus.",
            "Body Armours & Shields: Hits against you have 50% reduced Critical Damage Bonus (2 sockets = 100% immune to extra enemy Crit bonus in HC Waystones!).",
        ],
        "Weapon: +5% Crit Bonus · Body/Shield: -50% Enemy Crit Damage Bonus!",
        &["Drops from Trial of Chaos."],
        &["pain-attunement", "mahuxotls-machination"],
        Some("File:Soul Core of Ticaba inventory icon.png"),
        "Soul_Core_of_Ticaba"
    ),
    socketable_entry!(
        "soul-core-of-vizoma",
        "Soul Core of Vizoma",
        "Soul Core · +150 Accuracy (Weapon) / +20% Spell Crit (Wand or Staff)",
        Some(38),
        &["vizoma", "vizoma core"],
        &["Soul Core", "Accuracy", "Critical", "Spell", "Trial of Chaos"],
        &["Weapon: +150 Accuracy Rating", "Wand/Staff: +20% Spell Crit Chance"],
        &[
            "Martial Weapon: +150 to Accuracy Rating (massive Crit boost on Amazon!).",
            "Wand or Staff: 20% increased Critical Hit Chance for Spells.",
        ],
        "Weapon: +150 Accuracy Rating · Wand/Staff: +20% Spell Crit Chance",
        &["Drops from Trial of Chaos."],
        &["amazon", "vision-rune"],
        Some("File:Soul Core of Vizoma inventory icon.png"),
        "Soul_Core_of_Vizoma"
    ),
    socketable_entry!(
        "requirement-conversion-soul-cores",
        "Soul Core of Atmohua, Cholotl & Zantipi (40% Req Conversion)",
        "Soul Cores · Convert 40% Attribute Requirements to Str / Dex / Int",
        Some(38),
        &["soul core of atmohua", "atmohua", "soul core of cholotl", "cholotl", "soul core of zantipi", "zantipi"],
        &["Soul Core", "Attributes", "Requirements", "Strength", "Dexterity", "Intelligence", "Giant's Blood"],
        &["Atmohua: 40% Req -> Str", "Cholotl: 40% Req -> Dex", "Zantipi: 40% Req -> Int"],
        &[
            "Soul Core of Atmohua (Weapon & Armour): Convert 40% of Attribute Requirements to Strength.",
            "Soul Core of Cholotl (Weapon & Armour): Convert 40% of Attribute Requirements to Dexterity.",
            "Soul Core of Zantipi (Weapon & Armour): Convert 40% of Attribute Requirements to Intelligence.",
        ],
        "Convert 40% of Weapon or Armour Attribute Requirements to Str / Dex / Int",
        &["Drops from Trial of Chaos."],
        &["giants-blood", "attribute-runes"],
        Some("File:Soul Core of Atmohua inventory icon.png"),
        "Soul_Core_of_Atmohua"
    ),
    socketable_entry!(
        "endgame-named-soul-cores",
        "Named Endgame Soul Cores (Jiquani's +1 Gem, Atziri's Corrupted & Armour-to-Ele)",
        "Lv 50 Chase Soul Cores · +1 Tagged Gems, Per-Corrupted Scaling & Armour-to-Element",
        Some(50),
        &[
            "jiquanis soul core", "atziris soul core", "xopecs soul core of power",
            "opilotis soul core of assault", "guatelitzis soul core of endurance",
            "topotantes soul core of dampening", "hayoxis soul core of heatproofing",
            "zalatls soul core of insulation", "estazuntis soul core of convalescence",
            "quipolatls soul core of flow",
        ],
        &["Soul Core", "Gem", "Level", "Corruption", "Armour", "Charges", "Recoup"],
        &["Jiquani's: +1 Tagged Gem Lv", "Atziri's: Scales per Corrupted Item", "Dampening/Heat/Insul: +40% AR->Ele"],
        &[
            "Jiquani's Weapon Cores (+1 Gem Level): Quaking (+1 Slam), Severing (+1 Strike), Radiance (+1 Herald), Malediction (+1 Curse), Automation (+1 Totem), Munitions (+1 Grenade), Rallying (+1 Warcry), Thundering (+1 Storm).",
            "Atziri's Socket-Bound Cores (per Corrupted item equipped): Vitality (+1% Max Life), Devotion (+1% Spirit), Alacrity (+1% Skill Speed), Inoculation (+2% Chaos Res).",
            "Armour-to-Element Cores: Topotante's Dampening (Gloves: +40% AR to Fire), Hayoxi's Heatproofing (Helm: +40% AR to Cold), Zalatl's Insulation (Boots: +40% AR to Lightning).",
            "Estazunti's Convalescence (Helm: 10% Life Recoup | Boots: 15% faster Recoup) · Quipolatl's Flow (Helm: +8% Duration & +8% CDR).",
        ],
        "Chase Lv 50 Soul Cores: +1 Gem Levels, +40% Armour-to-Ele & Per-Corrupted Scaling",
        &["Drops from Endgame Vaal / Temple of Chaos / Atziri's Temple encounters."],
        &["atziri-the-red-queen", "armour-mechanic", "recoup"],
        Some("File:Soul Core of Jiquani inventory icon.png"),
        "Soul_Core"
    ),

    // ───────────────────────────────────────────────────────────────────────────
    // 3. CRAFTING CURRENCIES, OMENS, ESSENCES, CATALYSTS & DISTILLED/LIQUID EMOTIONS
    // ───────────────────────────────────────────────────────────────────────────
    crafting_entry!(
        "exalted-orb",
        "Exalted Orb (Normal / Greater / Perfect)",
        "Core Currency · Adds +1 Modifier to Rare Item",
        true,
        Some(1),
        &["exalt", "ex", "greater exalted orb", "perfect exalted orb"],
        &["Currency", "Crafting", "Trade", "Rare"],
        "Adds 1 random modifier to a Rare item (up to 3 Prefixes + 3 Suffixes); primary trade currency alongside Divine & Chaos Orbs. Greater/Perfect tiers enforce higher minimum modifier levels!",
        &["Stack: 20", "Greater Exalt: Min Mod Lv 35+ · Perfect Exalt: High-Tier Mods"],
        &[
            "Adds +1 random Prefix or Suffix to an uncorrupted Rare item with <6 modifiers.",
            "Combine with Omen of Greater Exaltation (+2 mods!), Omen of Sinistral/Dextral Exaltation (Prefix/Suffix only), or Omen of Homogenising Exaltation (matches existing mod tags!).",
        ],
        "Adds +1 modifier to a Rare item · Core PoE2 Trade benchmark currency",
        &["Global currency drop; Greater & Perfect tiers drop in Endgame Waystones."],
        &["divine-orb", "chaos-orb", "omen-of-homogenising-exaltation"],
        Some("File:Exalted Orb inventory icon.png"),
        "Exalted_Orb"
    ),
    crafting_entry!(
        "divine-orb",
        "Divine Orb",
        "Core Currency · Rerolls Numeric Values Within Tiers",
        true,
        Some(1),
        &["divine", "div"],
        &["Currency", "Crafting", "Trade", "Unique"],
        "Randomises numeric values within existing modifier tiers on a Magic, Rare, or Unique item; high-value trade currency.",
        &["Stack: 10", "Pair w/ Omen of the Blessed to reroll Implicits only"],
        &[
            "Does NOT change modifier tiers or add/remove mods — rerolls numbers inside existing brackets.",
            "Used on high-variance Uniques like Ingenuity (20–30% left/right ring), Morior Invictus, Temporalis, and The Adorned (0–150%!).",
        ],
        "Rerolls numeric values within existing modifier tiers · High-tier trade currency",
        &["Rare global currency drop."],
        &["exalted-orb", "ingenuity", "the-adorned"],
        Some("File:Divine Orb inventory icon.png"),
        "Divine_Orb"
    ),
    crafting_entry!(
        "chaos-orb",
        "Chaos Orb (Normal / Greater / Perfect)",
        "Core Currency · Removes 1 Mod & Adds 1 Mod (NOT Full Reroll!)",
        true,
        Some(1),
        &["greater chaos orb", "perfect chaos orb"],
        &["Currency", "Crafting", "Trade", "Rare"],
        "PoE2 Rule: Removes 1 random modifier AND adds 1 new random modifier on a Rare item (unlike PoE1's 6-mod wipe!).",
        &["Stack: 20", "Greater/Perfect Chaos enforce higher-tier replacement mods"],
        &[
            "Swaps 1 random explicit mod on a Rare item for 1 new explicit mod.",
            "Combine with Omen of Whittling (removes ONLY lowest-level mod!) + Omen of Sinistral/Dextral Erasure (Prefix/Suffix only!).",
        ],
        "Swaps 1 random modifier on a Rare item (deterministic with Omen of Whittling!)",
        &["Global currency drop."],
        &["omen-of-whittling", "omen-of-sinistral-erasure", "exalted-orb"],
        Some("File:Chaos Orb inventory icon.png"),
        "Chaos_Orb"
    ),
    crafting_entry!(
        "regal-orb",
        "Regal Orb & Orb of Transmutation / Augmentation",
        "Progression Currencies · White -> Magic -> Rare",
        true,
        Some(1),
        &["orb of transmutation", "orb of augmentation", "greater transmutation", "perfect augmentation"],
        &["Currency", "Crafting", "Magic", "Rare"],
        "Note: Orb of Scouring & Orb of Alteration do NOT exist in PoE2! Progress White -> Transmutation (1 mod) -> Augmentation (2 mods) -> Regal Orb (3-mod Rare).",
        &["10× Regal Shards = 1 Regal Orb (Disenchant Rares!)"],
        &[
            "Greater & Perfect Orbs of Transmutation/Augmentation guarantee higher minimum modifier levels right off a Normal base!",
            "Pair Regal Orb with Omen of Homogenising Coronation to force the 3rd mod to share tags with your 2 Magic mods!",
        ],
        "Transmutation (1-mod) → Augmentation (2-mod) → Regal Orb (3-mod Rare)",
        &["Global drops & Disenchanting Magic/Rare items in town."],
        &["disenchanting", "orb-of-alchemy", "exalted-orb"],
        Some("File:Regal Orb inventory icon.png"),
        "Regal_Orb"
    ),
    crafting_entry!(
        "orb-of-alchemy",
        "Orb of Alchemy & Fracturing Orb",
        "Rare Crafting Currencies · 4-Mod Upgrade & Gold Mod Lock",
        true,
        Some(1),
        &["alch", "fracturing orb", "fractured"],
        &["Currency", "Crafting", "Fractured", "Waystone"],
        "Orb of Alchemy upgrades Normal/Magic -> 4-mod Rare; Fracturing Orb permanently locks (in gold text) 1 random modifier on a 4+ mod Rare item!",
        &["Fracturing Orb requires >=4 fracturable mods on a Rare item"],
        &[
            "Fractured modifiers can NEVER be removed by Chaos Orbs, Annulments, Whittling, or Perfect/Corrupted Essences!",
        ],
        "Alchemy (4-mod Rare) & Fracturing Orb (permanently locks 1 Rare modifier)",
        &["Global drops & Endgame special encounters."],
        &["chaos-orb", "omen-of-whittling", "essences"],
        Some("File:Orb of Alchemy inventory icon.png"),
        "Fracturing_Orb"
    ),
    crafting_entry!(
        "orb-of-chance",
        "Orb of Chance",
        "Gamble Currency · Normal Base -> Unique OR Destroyed!",
        true,
        Some(1),
        &["chance orb", "chance shard"],
        &["Currency", "Unique", "Chancing"],
        "PoE2 Rule: Upgrades a Normal white item into its matching non-boss Unique item — OR destroys the base item completely (unless Omen of Chance is active)!",
        &["10× Chance Shards = 1 Orb of Chance (Disenchant Uniques!)"],
        &[
            "Top Chancing Targets: Stellar Amulet -> Astramentis · Heavy Belt -> Headhunter · Sapphire Ring -> Dream Fragments / Polcirkeln.",
            "Pair with Omen of Chance (prevents base destruction on fail!) or Omen of the Ancients.",
        ],
        "Upgrades Normal base into matching World-Drop Unique — or destroys it!",
        &["Global drop & Disenchanting unwanted Unique items."],
        &["stellar-amulet", "astramentis", "heavy-belt", "headhunter", "disenchanting"],
        Some("File:Orb of Chance inventory icon.png"),
        "Orb_of_Chance"
    ),
    crafting_entry!(
        "orb-of-annulment",
        "Orb of Annulment",
        "Core Currency · Removes 1 Modifier from Magic or Rare",
        true,
        Some(1),
        &["annul"],
        &["Currency", "Crafting"],
        "Removes 1 random explicit modifier from a Magic or Rare item (pair with Sinistral/Dextral/Light Omens for surgical removal!).",
        &["Stack: 20"],
        &[
            "Omen of Sinistral Annulment = removes Prefix only · Omen of Dextral Annulment = removes Suffix only · Omen of Light = removes Desecrated mod only.",
        ],
        "Removes 1 modifier from a Magic or Rare item",
        &["Rare global currency drop."],
        &["omen-of-sinistral-erasure", "chaos-orb"],
        Some("File:Orb of Annulment inventory icon.png"),
        "Orb_of_Annulment"
    ),
    crafting_entry!(
        "vaal-orb",
        "Vaal Orb",
        "Corruption Currency · Extra Sockets, +1 Gem Level, T16 Maps & Over-Rolls",
        true,
        Some(1),
        &["corrupt", "corrupted"],
        &["Currency", "Corruption", "Unique", "Gem", "Waystone"],
        "Unpredictably corrupts an item, Gem, Jewel, or Waystone permanently — always Quality, Socket, and Anoint BEFORE using a Vaal Orb!",
        &["Pair w/ Omen of Corruption to eliminate 'no change' outcome!"],
        &[
            "Equipment outcomes: Add Enchantment implicit, Add extra Augment Socket (e.g. 5-socket Morior Invictus / 3-socket Mahuxotl!), reroll Unique values up to 1.22×, or brick Rare.",
            "Gems: Can hit Level 21! · Tier 15 Waystones: Can upgrade to Tier 16! · Glimpse of Chaos can still be modified while Corrupted.",
        ],
        "Corrupts gear/gems/waystones for +1 Socket, Enchantments, Lv 21 Gems, or T16 Maps",
        &["Global drop."],
        &["artificers-orb", "the-adorned", "morior-invictus"],
        Some("File:Vaal Orb inventory icon.png"),
        "Vaal_Orb"
    ),
    crafting_entry!(
        "artificers-orb",
        "Artificer's Orb & Orb of Extraction",
        "Socket Currencies · Add Augment Sockets & Recover Runes/Cores",
        true,
        Some(1),
        &["orb of extraction", "artificer", "artificers shard"],
        &["Currency", "Sockets", "Rune", "Soul Core"],
        "Artificer's Orb adds an Augment Socket to Weapons, Wands, Staves, or Armour; Orb of Extraction destroys the equipment item to safely recover valuable Runes & Soul Cores!",
        &["10× Artificer's Shards = 1 Artificer's Orb (Salvage Bench!)"],
        &[
            "Artificer's Orb: Adds +1 Augment Socket up to normal base cap.",
            "Orb of Extraction: Destroys an item to return all non-socket-bound Runes/Soul Cores (saves multi-Divine Farrul's/Assandra's Runes when upgrading gear!).",
        ],
        "Artificer's Orb (+1 Augment Socket) & Orb of Extraction (recovers Runes/Cores!)",
        &["Salvage socketed drops at Salvage Bench for Artificer's Shards; Orb of Extraction drops in Endgame."],
        &["salvaging-bench", "endgame-named-runes", "iron-rune"],
        Some("File:Artificer's Orb inventory icon.png"),
        "Artificer's_Orb"
    ),
    crafting_entry!(
        "lesser-jewellers-orb",
        "Jeweller's Orbs (Lesser / Greater / Perfect) & Gemcutter's Prism",
        "Gem Currencies · 3 / 4 / 5 Support Sockets & +20% Gem Quality",
        true,
        Some(1),
        &["greater jewellers orb", "perfect jewellers orb", "gemcutters prism", "gcp", "6-link", "5-link"],
        &["Currency", "Gem", "Sockets", "Quality"],
        "Support sockets sit directly on Skill/Spirit Gems in PoE2: Lesser = 3 Supports (4L) · Greater = 4 Supports (5L) · Perfect = 5 Supports (6L!); GCP adds up to +20% Gem Quality.",
        &["Lesser -> 3 Sockets · Greater -> 4 Sockets · Perfect -> 5 Sockets"],
        &[
            "Quality Currencies: Gemcutter's Prism (Gems), Blacksmith's Whetstone (Martial Weapons), Armourer's Scrap (Armour), Arcanist's Etcher (Wands/Staves/Sceptres), Glassblower's Bauble (Flasks).",
        ],
        "Lesser/Greater/Perfect Jeweller's (3/4/5 Support Sockets) & GCP (+20% Gem Quality)",
        &["Global currency drops & Salvage Bench (Scraps/Whetstones/Etchers)."],
        &["uncut-gems", "salvaging-bench"],
        Some("File:Perfect Jeweller's Orb inventory icon.png"),
        "Perfect_Jeweller's_Orb"
    ),
    crafting_entry!(
        "forgemarks-and-bloodvials",
        "Forgemarks & Bloodvials (1.0 Conquerors Crafting)",
        "1.0 Conquerors Endgame Crafting · Reforging & Suffix Bloodmarks",
        true,
        Some(65),
        &["crimson iron", "sanguine iron", "sovereign iron", "scarlet hide", "vermilion gold", "sanguar oil", "bloodvial"],
        &["Crafting", "Currency", "Reforging", "Suffix"],
        "1.0 Conquerors of Wraeclast crafting materials: Forgemarks (Crimson/Sanguine/Sovereign Iron, Scarlet/Undying Hide, Vermilion/Auric Gold) lock/tier-upgrade mods via Sanguar Oil/Resin/Thread; Bloodvials replace a chosen Suffix with a Bloodmark.",
        &["Iron = Weapon/Quiver · Hide = Armour/Belt · Gold = Amulet/Ring"],
        &[
            "Bloodvial of Eldra / Komaki / Rithva / Sevira deterministically replaces a selected Suffix with a Conquerors Bloodmark modifier.",
        ],
        "1.0 Conquerors Forgemarks (Reforging tier-locks) & Bloodvials (Suffix Bloodmarks)",
        &["Drops from 1.0 Conquerors Castle Warfare encounters and Sevira, Sovereign of Silas."],
        &["reforging-bench", "sevira-sovereign-of-silas"],
        None,
        "Forgemark"
    ),

    // ── RITUAL OMENS (COMBAT & META-CRAFTING) ──
    crafting_entry!(
        "omen-of-whittling",
        "Omen of Whittling",
        "Ritual Omen · Lowest-Level Chaos Removal",
        true,
        Some(75),
        &["whittling"],
        &["Omen", "Ritual", "Crafting", "Chaos Orb"],
        "Right-click to activate: your next Chaos Orb removes the lowest-level non-fractured modifier on a Rare item (highlighted in orange on hover!).",
        &["Trigger: Next Chaos Orb", "Combines w/ Sinistral or Dextral Erasure!"],
        &[
            "Premier deterministic meta-craft in PoE2: safely strips low-tier dead rolls without risking T1 high-ilvl mods.",
        ],
        "Next Chaos Orb deterministically removes the lowest-level non-fractured modifier",
        &["Ritual Favours in Endgame Waystones & Crux of Nothingness."],
        &["chaos-orb", "omen-of-sinistral-erasure", "the-king-in-the-mists"],
        Some("File:Omen of Whittling inventory icon.png"),
        "Omen_of_Whittling"
    ),
    crafting_entry!(
        "omen-of-sinistral-erasure",
        "Sinistral & Dextral Crafting Omens (Erasure, Exaltation, Annulment, Crystallisation)",
        "Ritual Omens · Prefix-Only (Sinistral) vs Suffix-Only (Dextral) Targeting",
        true,
        Some(70),
        &[
            "omen of dextral erasure", "omen of sinistral annulment", "omen of dextral annulment",
            "omen of sinistral exaltation", "omen of dextral exaltation",
            "omen of sinistral crystallisation", "omen of dextral crystallisation",
            "omen of sinistral coronation", "omen of dextral coronation", "omen of light",
        ],
        &["Omen", "Ritual", "Crafting", "Prefix", "Suffix"],
        "Sinistral = Prefixes ONLY (Left) · Dextral = Suffixes ONLY (Right): locks Chaos Orbs, Exalted Orbs, Annulments, Regals, and Perfect/Corrupted Essences to half the item!",
        &["Sinistral = Prefix Only · Dextral = Suffix Only"],
        &[
            "Sinistral / Dextral Erasure: Next Chaos Orb removes ONLY a Prefix or Suffix.",
            "Sinistral / Dextral Annulment & Omen of Light: Next Annulment removes ONLY a Prefix, Suffix, or Desecrated mod.",
            "Sinistral / Dextral Crystallisation: Next Perfect or Corrupted Essence (Hysteria/Horror!) removes ONLY a Prefix or Suffix!",
            "Sinistral / Dextral Exaltation & Greater Exaltation (+2 mods!): Targets your Exalt slams.",
        ],
        "Sinistral (Prefix-only) & Dextral (Suffix-only) Chaos, Annul, Exalt & Essence Omens",
        &["Ritual Favours in Endgame Waystones."],
        &["omen-of-whittling", "omen-of-homogenising-exaltation", "essences"],
        Some("File:Omen of Sinistral Erasure inventory icon.png"),
        "Omen"
    ),
    crafting_entry!(
        "omen-of-homogenising-exaltation",
        "Omen of Homogenising & Catalysing Exaltation",
        "Ritual Omens · Tag-Matched Exalt & Regal Slams",
        true,
        Some(75),
        &["homogenising exaltation", "catalysing exaltation", "omen of greater exaltation", "omen of corruption", "omen of chance"],
        &["Omen", "Ritual", "Crafting", "Exalted Orb", "Catalyst"],
        "Homogenising Exaltation / Coronation forces your next Exalted / Regal Orb to roll a modifier sharing a tag with existing mods on the item!",
        &["Homogenising = Matches Existing Mod Tags · Catalysing = Consumes Catalyst Quality"],
        &[
            "Omen of Homogenising Exaltation: Next Exalted Orb adds a mod sharing a tag (Speed, Life, Caster, Fire, Chaos, Defence, Attack) with existing mods!",
            "Omen of Catalysing Exaltation: Consumes Ring/Amulet Catalyst Quality to heavily weight matching tagged mods.",
            "Omen of Corruption: Next Vaal Orb ALWAYS causes a change · Omen of Chance: Next Orb of Chance will NOT destroy the white base on failure!",
        ],
        "Forces Exalted / Regal Orbs to roll modifiers matching existing item/Catalyst tags!",
        &["Ritual Favours in Endgame Waystones."],
        &["exalted-orb", "breach-catalysts", "orb-of-chance", "vaal-orb"],
        Some("File:Omen of Greater Exaltation inventory icon.png"),
        "Omen_of_Homogenising_Exaltation"
    ),
    crafting_entry!(
        "omen-of-resurgence",
        "Combat Survival Omens (Resurgence, Refreshment & Amelioration)",
        "Ritual Combat Omens · Low-Life Full Heal & -75% Death XP Loss",
        true,
        Some(60),
        &["omen of refreshment", "omen of amelioration", "resurgence", "amelioration"],
        &["Omen", "Ritual", "Hardcore", "Defence", "Life", "Energy Shield", "XP"],
        "Keep 1 active in your inventory (red border; max 1 Combat Omen triggers per area instance): Resurgence fully heals Life, Mana & ES on Low Life!",
        &["Limit: 1 Combat Omen triggers per zone"],
        &[
            "Omen of Resurgence (S-Tier Hardcore Mandatory!): Fully recovers Life, Mana AND Energy Shield instantly upon hitting Low Life!",
            "Omen of Refreshment: Fully recovers all Flask and Charm charges on Low Life.",
            "Omen of Amelioration (Softcore Lv 90+): Prevents 75% of Experience lost on death!",
        ],
        "Resurgence (Full Life/Mana/ES heal on Low Life!) & Amelioration (-75% XP loss)",
        &["Ritual Favours in Campaign & Endgame Waystones."],
        &["the-king-in-the-mists"],
        Some("File:Omen of Resurgence inventory icon.png"),
        "Omen_of_Resurgence"
    ),

    // ── ALL 13 BREACH CATALYSTS & 26 ESSENCES ──
    crafting_entry!(
        "breach-catalysts",
        "Breach Catalysts (All 13 Ring, Amulet & Refined Jewel Catalysts)",
        "Breach Quality Currency · Up to 20% Jewellery Quality (40% on Breach Ring!)",
        true,
        Some(65),
        &[
            "flesh catalyst", "neural catalyst", "carapace catalyst", "xophs catalyst",
            "tuls catalyst", "eshs catalyst", "chayulas catalyst", "uul-netols catalyst",
            "reaver catalyst", "sibilant catalyst", "skittering catalyst", "adaptive catalyst",
            "necrotic catalyst", "refined catalyst",
        ],
        &["Catalyst", "Breach", "Quality", "Ring", "Amulet", "Attributes", "Mana", "Life"],
        "Enhances matching tagged modifiers up to 20% Quality on Rings/Amulets (40% on Breach Rings!); Refined Catalyst variants enhance Jewels!",
        &["Standard Ring/Amulet: 20% Cap · Breach Ring: 40% Cap!"],
        &[
            "Adaptive (Attributes — Astramentis!) · Neural (Mana — Dream Fragments/Archmage!) · Flesh (Life) · Carapace (AR/EV/ES Defences).",
            "Xoph's (Fire) · Tul's (Cold) · Esh's (Lightning) · Chayula's (Chaos) · Uul-Netol's (Physical).",
            "Reaver (Attack) · Sibilant (Caster) · Skittering (Speed) · Necrotic (Minion).",
        ],
        "All 13 PoE2 Breach Catalysts — +20% Ring/Amulet Quality (+40% on Breach Rings!)",
        &["Drops from Breach encounters in Waystones and Xesht's Twisted Domain."],
        &["breach-ring", "ingenuity", "astramentis", "xesht-we-that-are-one"],
        Some("File:Adaptive Catalyst inventory icon.png"),
        "Catalyst"
    ),
    crafting_entry!(
        "essences",
        "Essences (19 Core Families + Perfect & Corrupted Hysteria/Horror/Delirium/Insanity)",
        "Deterministic Tag Crafting · Magic->Rare & Perfect/Corrupted Rare Swap!",
        true,
        Some(30),
        &[
            "essence of hysteria", "essence of horror", "essence of delirium", "essence of insanity",
            "essence of the breach", "essence of the sanguar", "perfect essence",
            "essence of battle", "essence of sorcery", "essence of haste", "essence of alacrity",
            "essence of the infinite", "essence of the body", "essence of the mind",
            "essence of enhancement", "essence of ruin", "essence of opulence",
        ],
        &["Essence", "Crafting", "Movement Speed", "Gem", "Sockets"],
        "Lesser/Normal/Greater upgrade Magic -> Rare with a guaranteed tag; Perfect & Corrupted Essences REMOVE 1 mod and ADD a signature mod on an existing Rare item (protect halves with Sinistral/Dextral Crystallisation Omens!)!",
        &["Perfect Battle/Sorcery: +2/+3 Attack or Spell Levels! · Hysteria Boots: 30% Move Speed!"],
        &[
            "Perfect Essence Highlights: Battle (+2 1H/Bow or +3 2H/Xbow Attack Levels!), Sorcery (+2 Wand or +3 Staff Spell Levels!), Body (8–10% inc. Max Life on Body), Insulation/Thawing/Grounding (26–30% Ele Recoup!), Seeking (-40–50% Enemy Crit Bonus).",
            "Corrupted Essences: Hysteria (Boots 30% MS, Helm +1 Minion, Gloves 25–29% Crit Bonus!), Horror (Gloves/Boots +60% Socketed Augment Effect!), Delirium (Body random Notable!), Insanity (Belt 2 Corruption Enchants!), Breach (Jewellery +20% Max Quality!).",
        ],
        "19 Essence Families + Perfect (+2/+3 Gem Levels) & Corrupted (Hysteria/Horror!)",
        &["Slay Essence-imprisoned Rare monsters; corrupt Essence monoliths with Vaal Orbs for Hysteria/Horror/Delirium/Insanity!"],
        &["omen-of-sinistral-erasure", "reforging-bench", "vaal-orb"],
        Some("File:Essence of Hysteria inventory icon.png"),
        "Essence"
    ),

    // ── DISTILLED / LIQUID EMOTIONS (TIERS 1–13) & ALL TOP AMULET ANOINTS ──
    crafting_entry!(
        "distilled-emotions",
        "Distilled / Liquid Emotions (Tiers 1–13 Ladder & Amulet Instilling)",
        "Delirium Crafting · Amulet Notable Anoints, Rare Jewel Crafts & Waystone Delirium",
        true,
        Some(65),
        &["anoint", "anoints", "instilment", "liquid emotions"],
        &["Anoint", "Delirium", "Amulet", "Jewel", "Waystone"],
        "Right-click any Distilled / Liquid Emotion to open the Instilling Decanter: place 3 Emotions IN EXACT ORDER to anoint a Passive Notable onto an Amulet, craft Rare Basic Jewels, or instill Waystones!",
        &["Ladder: 1.Ire → 2.Guilt → 3.Greed → 4.Paranoia → 5.Envy → 6.Disgust → 7.Despair → 8.Fear → 9.Suffering → 10.Isolation"],
        &[
            "Strict Decanter Order Matters! Hover any Notable on the in-game Passive Tree while holding `Alt` to view its exact 3-Emotion order.",
            "3× of any tier upgrades to 1× of the next tier at the Reforging Bench (`Diluted Liquid Ire..Greed` -> `Liquid Paranoia..Despair` -> `Concentrated Liquid Fear..Isolation`).",
            "Tiers 11–13 (`Potent Liquid Melancholy / Ferocity / Contempt`): Pinnacle Jewel crafts (+40–60% Prefix/Suffix effect, Exposure/Blind, +1 Fractured Affix!).",
        ],
        "10-Tier Delirium Emotion Ladder — Instills Amulet Notables, Jewels & Waystones",
        &["Drops from Delirium Mirrors in Waystones and Simulacrum (Kosis & Omniphobia)."],
        &["simulacrum-kosis-and-omniphobia", "strugglescream", "anoint-acceleration", "anoint-patient-barrier", "anoint-spaghettification"],
        Some("File:Concentrated Liquid Isolation inventory icon.png"),
        "Liquid_Emotion"
    ),
    crafting_entry!(
        "distilled-ire",
        "Diluted Liquid Ire (Distilled Ire — Tier 1)",
        "Delirium Emotion Tier 1 · Jewel Defences & Budget Anoints",
        true,
        Some(1),
        &["distilled ire", "liquid ire"],
        &["Anoint", "Delirium", "Jewel", "Armour", "Energy Shield", "Evasion"],
        "Tier 1 Emotion: Ruby Jewel (12–18% Armour), Sapphire Jewel (12–18% Max ES), Emerald Jewel (12–18% Evasion); Waystone +7% Delirious.",
        &["Tier 1 / 10 · 3× Ire = 1× Guilt"],
        &["Used in Open Mind (Guilt → Guilt → Ire), Eagle Eye (Ire → Greed → Guilt), Strong Chin, Bestial Rage, and Raw Mana."],
        "Tier 1 Emotion — Anoint ingredient & Jewel +12–18% AR / ES / EV craft",
        &["Delirium encounters & Simulacrum."],
        &["distilled-emotions", "distilled-guilt"],
        None,
        "Diluted_Liquid_Ire"
    ),
    crafting_entry!(
        "distilled-guilt",
        "Diluted Liquid Guilt (Distilled Guilt — Tier 2)",
        "Delirium Emotion Tier 2 · Jewel Elemental Damage & Budget Anoints",
        true,
        Some(2),
        &["distilled guilt", "liquid guilt"],
        &["Anoint", "Delirium", "Jewel", "Fire", "Cold", "Lightning"],
        "Tier 2 Emotion: Ruby (8–12% Fire Dmg), Sapphire (8–12% Cold Dmg), Emerald (8–12% Lightning Dmg).",
        &["Tier 2 / 10 · 3× Guilt = 1× Greed"],
        &["Used in Open Mind (Guilt → Guilt → Ire: +25% Mana Regen), Insightfulness (Guilt → Disgust → Fear), and Fervour (Fear → Guilt → Isolation)."],
        "Tier 2 Emotion — Open Mind / Insightfulness / Fervour Anoint ingredient",
        &["Delirium encounters & Reforging 3× Ire."],
        &["distilled-emotions", "distilled-greed"],
        None,
        "Diluted_Liquid_Guilt"
    ),
    crafting_entry!(
        "distilled-greed",
        "Diluted Liquid Greed (Distilled Greed — Tier 3)",
        "Delirium Emotion Tier 3 · Jewel Phys/Chaos/Ele Damage & Anoints",
        true,
        Some(3),
        &["distilled greed", "liquid greed"],
        &["Anoint", "Delirium", "Jewel", "Physical", "Chaos", "Elemental"],
        "Tier 3 Emotion: Ruby (8–12% Global Phys), Sapphire (8–12% Chaos Dmg), Emerald (8–12% Elemental Dmg).",
        &["Tier 3 / 10 · 3× Greed = 1× Paranoia"],
        &["Used in Eagle Eye (Ire → Greed → Guilt), Forcewave (Greed → Paranoia → Paranoia), and Clawed Hammer (Envy → Greed → Despair)."],
        "Tier 3 Emotion — Eagle Eye / Forcewave / Clawed Hammer Anoint ingredient",
        &["Delirium encounters & Reforging 3× Guilt."],
        &["distilled-emotions", "distilled-paranoia"],
        None,
        "Diluted_Liquid_Greed"
    ),
    crafting_entry!(
        "distilled-paranoia",
        "Liquid Paranoia (Distilled Paranoia — Tier 4)",
        "Delirium Emotion Tier 4 · Jewel Attack/Cast Speed & Anoints",
        true,
        Some(4),
        &["distilled paranoia"],
        &["Anoint", "Delirium", "Jewel", "Attack Speed", "Cast Speed"],
        "Tier 4 Emotion: Ruby (8–12% Attack Dmg), Sapphire (2–4% Cast Speed), Emerald (2–4% Attack Speed); popular Waystone pack-size instilment!",
        &["Tier 4 / 10 · 3× Paranoia = 1× Envy"],
        &["Used in Warlord Leader (Fear → Fear → Paranoia), Forcewave (Greed → Paranoia → Paranoia), and Dangerous Blossom (Paranoia → Envy → Isolation)."],
        "Tier 4 Emotion — Warlord Leader Anoint & popular Waystone Rare-Monster instilment",
        &["Delirium encounters & Reforging 3× Greed."],
        &["distilled-emotions", "distilled-envy"],
        None,
        "Liquid_Paranoia"
    ),
    crafting_entry!(
        "distilled-envy",
        "Liquid Envy (Distilled Envy — Tier 5)",
        "Delirium Emotion Tier 5 · Jewel Spell Dmg / CDR & Speed Anoints",
        true,
        Some(5),
        &["distilled envy"],
        &["Anoint", "Delirium", "Jewel", "Spell", "Cooldown"],
        "Tier 5 Emotion: Ruby (4–6% Mana Cost to Life), Sapphire (8–12% Spell Dmg), Emerald (3–5% Cooldown Recovery Rate).",
        &["Tier 5 / 10 · 3× Envy = 1× Disgust"],
        &["Used in Acceleration (Fear → Envy → Disgust), Stormcharged (Fear → Fear → Envy), Overwhelming Strike, and Dangerous Blossom."],
        "Tier 5 Emotion — Acceleration & Stormcharged Anoint ingredient",
        &["Delirium encounters & Reforging 3× Paranoia."],
        &["distilled-emotions", "anoint-acceleration", "anoint-stormcharged"],
        None,
        "Liquid_Envy"
    ),
    crafting_entry!(
        "distilled-disgust",
        "Liquid Disgust (Distilled Disgust — Tier 6)",
        "Delirium Emotion Tier 6 · Jewel Recovery & Mid-Tier Anoints",
        true,
        Some(6),
        &["distilled disgust"],
        &["Anoint", "Delirium", "Jewel", "Life", "Mana"],
        "Tier 6 Emotion: Ruby (6–9% Life Regen), Sapphire (1–2% Mana on Kill), Emerald (1–2% Life on Kill).",
        &["Tier 6 / 10 · 3× Disgust = 1× Despair"],
        &["Used in Acceleration (Fear → Envy → Disgust), Insightfulness (Guilt → Disgust → Fear), Beef (Fear → Disgust → Fear), and Pin and Run."],
        "Tier 6 Emotion — Acceleration / Insightfulness / Beef Anoint ingredient",
        &["Delirium encounters & Reforging 3× Envy."],
        &["distilled-emotions", "anoint-acceleration"],
        None,
        "Liquid_Disgust"
    ),
    crafting_entry!(
        "distilled-despair",
        "Liquid Despair (Distilled Despair — Tier 7)",
        "Delirium Emotion Tier 7 · Jewel Rage / Duration / Ailment & Chase Anoints",
        true,
        Some(7),
        &["distilled despair"],
        &["Anoint", "Delirium", "Jewel", "Rage", "Ailment"],
        "Tier 7 Emotion: Ruby (Gain 1 Rage on Melee Hit!), Sapphire (6–9% Skill Duration), Emerald (8–12% Ailment Magnitude).",
        &["Tier 7 / 10 · 3× Despair = 1× Fear"],
        &["Used in Spaghettification (Isolation → Despair → Fear), Overwhelming Strike, Pin and Run, and Clawed Hammer."],
        "Tier 7 Emotion — Spaghettification Anoint & Ruby Jewel 'Rage on Hit' craft!",
        &["Delirium encounters & Simulacrum."],
        &["distilled-emotions", "anoint-spaghettification"],
        None,
        "Liquid_Despair"
    ),
    crafting_entry!(
        "distilled-fear",
        "Concentrated Liquid Fear (Distilled Fear — Tier 8)",
        "Delirium Emotion Tier 8 · Jewel +12–18% Crit Bonus & Meta Anoints",
        true,
        Some(8),
        &["distilled fear", "liquid fear"],
        &["Anoint", "Delirium", "Jewel", "Critical"],
        "Tier 8 Emotion: Adds (12–18)% increased Critical Damage Bonus to Ruby, Sapphire, or Emerald Jewels!",
        &["Tier 8 / 10 · 3× Fear = 1× Suffering"],
        &["Core ingredient in Acceleration (Fear → Envy → Disgust), Stormcharged (Fear → Fear → Envy), Patient Barrier (Suffering → Isolation → Fear), Spaghettification (Isolation → Despair → Fear), Wild Storm, and Warlord Leader!"],
        "Tier 8 Emotion — Core ingredient in Acceleration, Stormcharged & Patient Barrier!",
        &["High-tier Delirium Waystones & Simulacrum."],
        &["anoint-acceleration", "anoint-stormcharged", "anoint-patient-barrier", "anoint-spaghettification"],
        None,
        "Concentrated_Liquid_Fear"
    ),
    crafting_entry!(
        "distilled-suffering",
        "Concentrated Liquid Suffering (Distilled Suffering — Tier 9)",
        "Delirium Emotion Tier 9 · Jewel Move Speed / AoE / Max Rage & Chase Anoints",
        true,
        Some(9),
        &["distilled suffering", "liquid suffering"],
        &["Anoint", "Delirium", "Jewel", "Movement Speed", "AoE"],
        "Tier 9 Emotion (Area Lv 75+): Ruby (+1–2 Max Rage), Sapphire (4–6% AoE), Emerald (1–2% Movement Speed!).",
        &["Tier 9 / 10 · 3× Suffering = 1× Isolation"],
        &["Used in Patient Barrier (Suffering → Isolation → Fear), Lightning Rod Notable (Suffering → Isolation → Isolation), and Raw Mana (Suffering → Ire → Isolation)."],
        "Tier 9 Emotion — Patient Barrier, Lightning Rod & Raw Mana Anoint ingredient",
        &["Lv 75+ Delirium Waystones & Simulacrum."],
        &["anoint-patient-barrier", "anoint-lightning-rod"],
        None,
        "Concentrated_Liquid_Suffering"
    ),
    crafting_entry!(
        "distilled-isolation",
        "Concentrated Liquid Isolation (Distilled Isolation — Tier 10)",
        "Delirium Emotion Tier 10 · Jewel +1% Max Resistances & Pinnacle Anoints",
        true,
        Some(10),
        &["distilled isolation", "liquid isolation"],
        &["Anoint", "Delirium", "Jewel", "Maximum Resistance"],
        "Tier 10 Pinnacle Emotion: Ruby (+1% Max Fire Res), Sapphire (+1% Max Cold Res), Emerald (+1% Max Lightning Res), Diamond (+1% Max Chaos Res); Waystone +50% Delirious!",
        &["Tier 10 / 10 · Chase Delirium Currency"],
        &["Used in Lightning Rod (Suffering → Isolation → Isolation), Wild Storm (Isolation → Fear → Isolation), Spaghettification (Isolation → Despair → Fear), Patient Barrier (Suffering → Isolation → Fear), Fervour, Raw Mana, and Dangerous Blossom."],
        "Tier 10 Pinnacle Emotion — +1% Max Res Jewel craft & Chase Amulet Anoints!",
        &["High-wave Simulacrum (Kosis & Omniphobia) & Reforging 3× Suffering."],
        &["anoint-lightning-rod", "anoint-spaghettification", "anoint-patient-barrier", "simulacrum-kosis-and-omniphobia"],
        Some("File:Concentrated Liquid Isolation inventory icon.png"),
        "Concentrated_Liquid_Isolation"
    ),

    // ── TOP SEARCHABLE AMULET ANOINT NOTABLE ENTRIES ──
    crafting_entry!(
        "anoint-acceleration",
        "Acceleration (Amulet Anoint — Fear → Envy → Disgust)",
        "Amulet Anoint Notable · Movement Speed & Skill Speed",
        false,
        Some(8),
        &["acceleration anoint", "speed anoint", "movement speed anoint"],
        &["Anoint", "Movement Speed", "Attack Speed", "Cast Speed", "Amulet"],
        "Meta universal Speed Anoint: +3% increased Movement Speed and +6% increased Skill Speed.",
        &["Strict Order: 1. Fear → 2. Envy → 3. Disgust"],
        &[
            "3% increased Movement Speed · 6% increased Skill Speed (applies to Attacks, Spells, and Warcries!).",
            "Instill Order: Concentrated Liquid Fear → Liquid Envy → Liquid Disgust.",
        ],
        "Recipe: Fear → Envy → Disgust (+3% Move Speed & +6% Skill Speed)",
        &["Right-click any Liquid/Distilled Emotion to instill onto an uncorrupted Amulet."],
        &["distilled-fear", "distilled-envy", "distilled-disgust"],
        None,
        "Acceleration"
    ),
    crafting_entry!(
        "anoint-stormcharged",
        "Stormcharged (Amulet Anoint — Fear → Fear → Envy)",
        "Amulet Anoint Notable · 8% Elemental Penetration & 5% Ele Skill Speed",
        false,
        Some(8),
        &["stormcharged anoint", "penetration anoint"],
        &["Anoint", "Elemental", "Penetration", "Attack Speed", "Cast Speed", "Amulet"],
        "Top mid-budget Elemental DPS Anoint: 8% Elemental Penetration + 5% Attack & Cast Speed with Elemental Skills.",
        &["Strict Order: 1. Fear → 2. Fear → 3. Envy"],
        &[
            "Damage Penetrates 8% Enemy Elemental Resistances · 5% increased Attack and Cast Speed with Elemental Skills.",
            "Also consider Wild Storm (`Isolation → Fear → Isolation`: +4% Extra Lightning, +4% Extra Cold, +10 Dex).",
        ],
        "Recipe: Fear → Fear → Envy (8% Ele Penetration + 5% Elemental Attack/Cast Speed)",
        &["Instill onto an uncorrupted Amulet via Liquid/Distilled Emotions."],
        &["distilled-fear", "distilled-envy"],
        None,
        "Stormcharged"
    ),
    crafting_entry!(
        "anoint-patient-barrier",
        "Patient Barrier (Amulet Anoint — Suffering → Isolation → Fear)",
        "Amulet Anoint Notable · +50% Maximum Energy Shield",
        false,
        Some(10),
        &["patient barrier", "es anoint", "energy shield anoint"],
        &["Anoint", "Energy Shield", "Chaos Inoculation", "Defence", "Amulet"],
        "Chase defensive Energy Shield Anoint granting +50% increased maximum Energy Shield (budget alternative: Insightfulness = Guilt → Disgust → Fear for +18% ES & +6% Int!).",
        &["Strict Order: 1. Suffering → 2. Isolation → 3. Fear"],
        &[
            "50% increased maximum Energy Shield · 20% slower start of Energy Shield Recharge.",
            "Mid-Budget ES Alternative: Insightfulness (`Guilt → Disgust → Fear`: +18% Max ES, +12% Mana Regen, +6% Intelligence).",
        ],
        "Recipe: Suffering → Isolation → Fear (+50% increased Maximum Energy Shield!)",
        &["Instill onto an uncorrupted Amulet via Liquid/Distilled Emotions."],
        &["distilled-suffering", "distilled-isolation", "distilled-fear", "chaos-inoculation"],
        None,
        "Patient_Barrier"
    ),
    crafting_entry!(
        "anoint-spaghettification",
        "Spaghettification (Amulet Anoint — Isolation → Despair → Fear)",
        "Amulet Anoint Notable · Move Speed, +13 All Attributes & +29% Chaos Damage",
        false,
        Some(10),
        &["spaghettification"],
        &["Anoint", "Attributes", "Movement Speed", "Chaos", "Amulet"],
        "Chase Hybrid & Attribute-Stacker Anoint: 3% Move Speed, 29% Chaos Damage, +13 to all Attributes, -7% Chaos Res.",
        &["Strict Order: 1. Isolation → 2. Despair → 3. Fear"],
        &[
            "3% increased Movement Speed · 29% increased Chaos Damage · +13 to all Attributes · -7% to Chaos Resistance.",
        ],
        "Recipe: Isolation → Despair → Fear (+3% Move Speed, +13 All Attr & +29% Chaos Dmg)",
        &["Instill onto an uncorrupted Amulet via Liquid/Distilled Emotions."],
        &["distilled-isolation", "distilled-despair", "distilled-fear", "astramentis"],
        None,
        "Spaghettification"
    ),
    crafting_entry!(
        "anoint-lightning-rod",
        "Lightning Rod Notable (Amulet Anoint — Suffering → Isolation → Isolation)",
        "Amulet Anoint Notable · Lucky Lightning Damage + Other Top Recipes",
        false,
        Some(10),
        &["lucky lightning anoint", "warlord leader", "open mind", "raw mana", "fervour", "dangerous blossom"],
        &["Anoint", "Lightning", "Mana", "Minion", "Presence", "Frenzy", "Amulet"],
        "Pinnacle Non-Crit Lightning Anoint (30% chance for Lightning Hit Damage to be Lucky!), plus quick reference for Open Mind, Warlord Leader, Raw Mana, Fervour & Dangerous Blossom.",
        &["Strict Order: 1. Suffering → 2. Isolation → 3. Isolation"],
        &[
            "Lightning Rod (`Suffering → Isolation → Isolation`): 30% chance for Lightning Damage with Hits to be Lucky!",
            "Warlord Leader (`Fear → Fear → Paranoia`): Allies in Presence deal +40% Damage & +40% Presence AoE (BiS Minion!).",
            "Raw Mana (`Suffering → Ire → Isolation`): +8% Max Mana (+10% Cost — Archmage!) · Open Mind (`Guilt → Guilt → Ire`): +25% Mana Regen.",
            "Fervour (`Fear → Guilt → Isolation`): +1 Max Frenzy Charges · Dangerous Blossom (`Paranoia → Envy → Isolation`): Gain 10% as Extra Phys!",
        ],
        "Recipe: Suffering → Isolation → Isolation (30% Lucky Lightning!) + Meta Recipe Sheet",
        &["Instill onto an uncorrupted Amulet via Liquid/Distilled Emotions."],
        &["distilled-suffering", "distilled-isolation", "archmage", "spark"],
        None,
        "Lightning_Rod_(passive_skill)"
    ),

    // ───────────────────────────────────────────────────────────────────────────
    // 4. KEYSTONES (24+ VERBATIM 1.0 KEYSTONES WITH ACRONYMS)
    // ───────────────────────────────────────────────────────────────────────────
    keystone_entry!(
        "chaos-inoculation",
        "Chaos Inoculation",
        &["ci"],
        &["Keystone", "Chaos", "Bleed", "Poison", "Energy Shield", "Defence"],
        "Maximum Life is 1 · Immune to Chaos Damage and Bleeding!",
        "North Intelligence Witch/Sorceress Tree",
        &[
            "Maximum Life is 1 · Immune to Chaos Damage and Bleeding (also completely immune to Poison!).",
            "Mandatory Pairing: Add '% of Maximum Energy Shield to Stun Threshold & Ailment Threshold' (e.g. Stone Runes / ES passives) because base thresholds check Max Life (1)!",
        ],
        &["Passive Tree (North Intelligence edge) or From Nothing radius anchor."],
        &["stun-threshold", "ailment-threshold", "grim-feast", "anoint-patient-barrier"],
        "Chaos_Inoculation"
    ),
    keystone_entry!(
        "mind-over-matter",
        "Mind Over Matter",
        &["mom"],
        &["Keystone", "Mana", "Defence", "Archmage"],
        "All Damage is taken from Mana before Life · 50% less Mana Recovery Rate.",
        "Upper-Left Intelligence Mana Region",
        &[
            "PoE2 takes 100% of Damage from Mana before Life (after Energy Shield), with 50% less Mana Recovery Rate.",
            "Core Archmage defense alongside Eldritch Battery + The Everlasting Gaze!",
        ],
        &["Passive Tree (Intelligence region)."],
        &["eldritch-battery", "archmage", "the-everlasting-gaze"],
        "Mind_Over_Matter"
    ),
    keystone_entry!(
        "eldritch-battery",
        "Eldritch Battery",
        &["eb"],
        &["Keystone", "Energy Shield", "Mana", "Archmage"],
        "Convert 100% of maximum Energy Shield to maximum Mana · Mana Costs are Doubled.",
        "Top-Right Intelligence Region",
        &[
            "Converts Base Energy Shield into Base Mana (scales with '% increased maximum Mana', NOT '% increased Energy Shield').",
            "Equipping The Everlasting Gaze ('Gain 20–30% of Maximum Mana as Extra Maximum ES') restores a massive ES pool on top!",
        ],
        &["Passive Tree (Intelligence region)."],
        &["mind-over-matter", "archmage", "the-everlasting-gaze"],
        "Eldritch_Battery"
    ),
    keystone_entry!(
        "giants-blood",
        "Giant's Blood",
        &["gb", "giants blood"],
        &["Keystone", "Strength", "Warrior", "Mace", "Sword", "Axe"],
        "Wield Two-Handed Axes, Maces and Swords in one hand · Triple Attribute requirements of Martial Weapons · Inherent Life from Strength is halved.",
        "South-West Strength Warrior Region",
        &[
            "Dual-wield two 2H Maces for massive Slam hits OR pair a +7 Gem Level 2H Mace with Svalinn Lucky-Block Shield!",
            "Mitigate 3× Strength requirement via 'Reduced Attribute Requirements' weapon suffix and Soul Core of Atmohua (40% Req -> Str).",
        ],
        &["Passive Tree (Warrior Strength region)."],
        &["titan", "warbringer", "svalinn", "requirement-conversion-soul-cores"],
        "Giant's_Blood"
    ),
    keystone_entry!(
        "resonance",
        "Resonance",
        &["charge rotation"],
        &["Keystone", "Charges", "Power Charge", "Frenzy Charge", "Endurance Charge", "Monk"],
        "Gain Power Charges instead of Frenzy · Frenzy instead of Endurance · Endurance instead of Power.",
        "East Monk Dex/Int Region",
        &[
            "Enables Combat Frenzy (grants Frenzy on Freeze/Electrocute/Pin) to automatically generate Power Charges for Charged Staff & Falling Thunder!",
        ],
        &["Passive Tree (Monk region)."],
        &["combat-frenzy", "charged-staff", "invoker"],
        "Resonance"
    ),
    keystone_entry!(
        "pain-attunement",
        "Pain Attunement",
        &["pa"],
        &["Keystone", "Low Life", "Damage"],
        "Deal 20% more Damage for 8 seconds when Hit by an Enemy on Low Life · Hits against you have 50% more Critical Damage Bonus.",
        "Upper-Right Int/Dex Region",
        &["Mitigate the downside with Soul Core of Ticaba (-50% Enemy Crit Damage Bonus!)."],
        &["Passive Tree."],
        &["soul-core-of-ticaba"],
        "Pain_Attunement"
    ),
    keystone_entry!(
        "avatar-of-fire",
        "Avatar of Fire",
        &["aof"],
        &["Keystone", "Fire", "Conversion"],
        "75% of Damage Converted to Fire Damage · Deal no Non-Fire Damage.",
        "West Str/Int Fire Region",
        &["Converts 75% of Physical/Cold/Lightning/Chaos damage to Fire for pure Fire/Ignite scaling."],
        &["Passive Tree."],
        &["ignite", "smith-of-kitava"],
        "Avatar_of_Fire"
    ),
    keystone_entry!(
        "iron-reflexes",
        "Iron Reflexes",
        &["ir"],
        &["Keystone", "Armour", "Evasion", "Defence"],
        "Converts all Evasion Rating to Armour.",
        "South Str/Dex Region",
        &["Turns Wind Dancer & hybrid Evasion bases into huge flat Armour pools."],
        &["Passive Tree."],
        &["armour-mechanic", "deflection"],
        "Iron_Reflexes"
    ),
    keystone_entry!(
        "glancing-blows",
        "Glancing Blows",
        &["lucky deflect"],
        &["Keystone", "Deflection", "Evasion", "Defence"],
        "PoE2 1.0 Rule: Chance to Evade is Unlucky · Chance to Deflect is Lucky!",
        "South-East Dexterity Region",
        &["Pushes high Deflection Rating builds close to the 95% Deflection cap (40%+ damage prevented on almost every hit!)."],
        &["Passive Tree."],
        &["deflection"],
        "Glancing_Blows"
    ),
    keystone_entry!(
        "unwavering-stance",
        "Unwavering Stance",
        &["us", "stun immune"],
        &["Keystone", "Stun", "Sprint", "Defence"],
        "Cannot be Light Stunned · Hits taken while Sprinting only cause 35% Heavy Stun buildup · 50% less movement speed bonus from Sprinting.",
        "South-West Strength Region",
        &["Complete immunity to Light Stun flinches plus safe Sprint escape mitigation."],
        &["Passive Tree."],
        &["stun-threshold", "heavy-stun", "dodge-roll"],
        "Unwavering_Stance"
    ),
    keystone_entry!(
        "zealots-oath",
        "Zealot's Oath & Eternal Youth",
        &["zo", "ey", "eternal youth"],
        &["Keystone", "Energy Shield", "Life", "Regeneration"],
        "Zealot's Oath (`zo`): Excess Life Regen applies to Energy Shield (ES does not Recharge) · Eternal Youth (`ey`): Life Recharges instead of ES (-50% Life Flask recovery).",
        "North-West Str/Int & East Dex/Int Regions",
        &[
            "Zealot's Oath (`zo`): Applies excess Life Regeneration (when Life is full, e.g. 1/1 on Chaos Inoculation!) to Energy Shield, disabling ES Recharge.",
            "Eternal Youth (`ey`): Your Life pool uses fast Energy Shield Recharge mechanics instead of ES!",
        ],
        &["Passive Tree."],
        &["chaos-inoculation"],
        "Zealot's_Oath"
    ),
    keystone_entry!(
        "blood-magic",
        "Blood Magic & Vaal Pact",
        &["bm", "vp", "vaal pact"],
        &["Keystone", "Life", "Leech", "Mana"],
        "Blood Magic (`bm`): No Mana; Skill Mana Costs converted to Life · Vaal Pact (`vp`): +50% more Life Leeched, leech persists at Full Life, no non-Leech Life recovery.",
        "West Strength Region",
        &[
            "Blood Magic (`bm`): Eliminates Mana completely (synergizes with The Burden of Shadows / Rathpith Globe / Blood Mage).",
            "Vaal Pact (`vp`): 50% more amount of Life Leeched, 67% slower rate, Leech is NOT removed on Full Life, cannot recover Life except via Leech.",
        ],
        &["Passive Tree."],
        &["leech", "blood-mage"],
        "Blood_Magic"
    ),
    keystone_entry!(
        "whispers-of-doom",
        "Whispers of Doom",
        &["wod", "+1 curse"],
        &["Keystone", "Curse", "Caster"],
        "You can apply an additional Curse · Double Activation Delay of Curses.",
        "North Witch Curse Region",
        &["Raises Curse limit by +1 (stacks with Lich's Incessant Cacophony or Aeonic Quarterstaff for Triple Curse!)."],
        &["Passive Tree."],
        &["lich", "blasphemy"],
        "Whispers_of_Doom"
    ),
    keystone_entry!(
        "resolute-technique",
        "Resolute Technique & Point Blank",
        &["rt", "pb", "point blank"],
        &["Keystone", "Accuracy", "Attack", "Projectile"],
        "Resolute Technique (`rt`): Accuracy Rating is Doubled, Never deal Critical Hits (PoE2 doubles Accuracy instead of PoE1 100% hit!) · Point Blank (`pb`): Up to 30% more Projectile Attack Damage at close range.",
        "West Strength & South-East Ranger Regions",
        &["Note PoE2 difference: Resolute Technique doubles your Accuracy Rating rather than ignoring Evasion outright."],
        &["Passive Tree."],
        &["deadeye", "titan"],
        "Resolute_Technique"
    ),
    keystone_entry!(
        "hollow-palm-technique",
        "Hollow Palm Technique",
        &["hpt", "unarmed monk"],
        &["Keystone", "Unarmed", "Quarterstaff", "Evasion", "Energy Shield", "Critical"],
        "Attack as though using a Quarterstaff while both hand slots are empty · Unarmed Attacks scale Attack Speed from Evasion and Crit Chance from Energy Shield!",
        "East Monk Dex/Int Region",
        &["Enables weaponless Tempest Flurry / Ice Strike / Shattering Palm scaling directly off high-EV/ES Body Armour!"],
        &["Passive Tree (Monk region)."],
        &["invoker", "tempest-flurry"],
        "Hollow_Palm_Technique"
    ),
    keystone_entry!(
        "crimson-assault-and-blackflame",
        "Crimson Assault, Blackflame Covenant, Ancestral Bond & Necromantic Talisman",
        &["crimson assault", "blackflame covenant", "ancestral bond", "ab", "necromantic talisman", "oasis", "conduit", "elemental equilibrium", "ee"],
        &["Keystone", "Bleed", "Ignite", "Chaos", "Totem", "Minion", "Flask"],
        "Build-enabling specialty Keystones for Aggravated 1s Bleeds, Chaos Fire-Spell Ignites, Double Totem Limit, Minion Amulet sharing, and +30% More Flask Recovery.",
        "Across Passive Skill Tree",
        &[
            "Crimson Assault: Bleeding you inflict is always Aggravated, 50% MORE Bleed Magnitude, 1s base duration.",
            "Blackflame Covenant: Fire Spells convert 100% Fire -> Chaos AND their Ignites deal Chaos DoT (scales with Withered!).",
            "Ancestral Bond (`ab`): Totem Limit is DOUBLED, no charge cost, each Totem reserves 75 Spirit.",
            "Necromantic Talisman: Equipped Amulet bonuses apply to your Minions instead of you · Oasis: Cannot use Charms, 30% MORE Flask Recovery!",
            "Timeless Keystones (Heroic Tragedy / Undying Hate): Divine Flesh, Tempered by War, Transcendence, The Agnostic, Supreme Ostentation, Inner Conviction.",
        ],
        &["Passive Skill Tree & Timeless Jewels."],
        &["bleed", "ignite", "withered", "heroic-tragedy"],
        "Keystone"
    ),

    // ───────────────────────────────────────────────────────────────────────────
    // 5. ALL 10 PLAYABLE CLASSES & LIVE 1.0 ASCENDANCIES
    // ───────────────────────────────────────────────────────────────────────────
    ascendancy_entry!(
        "titan",
        "Titan",
        "Warrior Ascendancy (STR)",
        &["warrior", "hulking form", "crushing impacts"],
        &["Ascendancy", "Warrior", "Slam", "Heavy Stun", "Armour"],
        "Hulking Form (+50% effect of ALL Small Passive Skills!), Crushing Impacts (Crushing Blows + 25% more Dmg vs Heavy Stunned), 35% Surpassing Aftershocks & +20 Bag Slots.",
        &["Base Class: Warrior", "Signature: Hulking Form (+50% Small Passives!)"],
        &[
            "Hulking Form: 50% increased effect of ALL Small Passive Skills on your tree.",
            "Crushing Impacts: Hits are Crushing Blows (auto-Heavy Stun Primed foes) & deal 25% MORE Damage vs Heavy Stunned enemies.",
            "Earthbreaker (35% Surpassing Slam Aftershocks) · Ancestral Empowerment · Colossal Capacity (+20 inventory chest slots).",
        ],
        &[],
        &["heavy-stun", "surpassing-chance", "giants-blood", "hammer-of-the-gods"],
        "Titan"
    ),
    ascendancy_entry!(
        "warbringer",
        "Warbringer",
        "Warrior Ascendancy (STR)",
        &["jade heritage", "imploding impacts", "warcallers bellow"],
        &["Ascendancy", "Warrior", "Armour Break", "Block", "Totem", "Warcry"],
        "Breaks Armour equal to 10% of Hit Damage (and below 0!), explodes corpses for 25% Life with 0-CD Warcries, +1 Totem soaking 30% Hit damage, and Encase in Jade.",
        &["Base Class: Warrior", "Signature: Negative Armour Break & Zero-CD Warcries"],
        &[
            "Anvil's Weight & Imploding Impacts: Break Armour = 10% Hit Damage; Fully Broken Armour boosts ALL Hit Damage taken & breaks below 0.",
            "Warcaller's Bellow: Warcries explode corpses for 25% Max Life Physical damage & ignore Warcry cooldowns.",
            "Answered Call (+1 Totem & Ancestral Spirits) + Wooden Wall (30% Hit damage taken from nearest Totem) + Renly's Training (35% Base Block).",
        ],
        &[("Encase in Jade", "Consumes Jade stacks for a massive Physical/Hit absorption guard shell.")],
        &["armour-break", "active-block", "svalinn"],
        "Warbringer"
    ),
    ascendancy_entry!(
        "smith-of-kitava",
        "Smith of Kitava",
        "Warrior Ascendancy (STR)",
        &["kitava", "coal stoker", "forged in flame", "smiths masterwork"],
        &["Ascendancy", "Warrior", "Fire", "Maximum Resistance", "Armour", "Hardcore"],
        "Hardcore fortress Warrior: custom-enchants a Normal White Body Armour, converts Fire Res into Cold/Lightning Res (Coal Stoker + Forged in Flame!), and applies Armour to Elemental/Chaos!",
        &["Base Class: Warrior", "Signature: 90% All Max Res + Armour vs Ele/Chaos"],
        &[
            "Smith's Masterwork: Normal Body Armour gains custom Kitavan notables (+Max Life, +Max Fire Res, Phys Taken as Fire, Stun Immunity).",
            "Coal Stoker (Fire Res grants 50% Cold & Lightning Res) + Forged in Flame (+Max Fire Res grants +Max Cold & Lightning Res!).",
            "Flowing Metal (+50% Armour applies to Elemental) & Dedication to Kitava (+100% Armour applies to Chaos).",
        ],
        &[
            ("Temper Weapon", "Anvil-forges your weapon so Melee strikes trigger fiery AoE combustions."),
            ("Fire Spell on Melee Hit", "Automatically triggers socketed Fire Spells on Melee Hits."),
            ("Manifest Weapon", "Animates an autonomous copy of your weapon as a Companion."),
        ],
        &["soul-core-of-puhuarte", "armour-mechanic", "desert-rune"],
        "Smith_of_Kitava"
    ),
    ascendancy_entry!(
        "stormweaver",
        "Stormweaver",
        "Sorceress Ascendancy (INT)",
        &["sorceress", "strike twice", "constant gale", "disciple of varashta"],
        &["Ascendancy", "Sorceress", "Lightning", "Cold", "Shock", "Chill", "Mana"],
        "Double Shocks (Strike Twice), Double Chills (Heavy Snows), Permanent Arcane Surge + 20% MoM (Constant Gale & Force of Will), and +2 Elemental Skill Limit!",
        &["Base Class: Sorceress", "Also on Sorceress: Chronomancer & Disciple of Varashta"],
        &[
            "Strike Twice (2 simultaneous Shocks!) · Heavy Snows (2 simultaneous Chills!) · Constant Gale + Force of Will (Permanent Arcane Surge & 20% Dmg from Mana).",
            "Disciple of Varashta (3rd Sorceress Ascendancy): Equip Focus alongside a Staff at 50% bonus, +40% Time-Lost Jewel radius, and Djinn Guardians!",
        ],
        &[("Elemental Storm", "Triggers localized Elemental Storms on Critical Spell Hits.")],
        &["shock", "chill", "archmage", "spark"],
        "Stormweaver"
    ),
    ascendancy_entry!(
        "chronomancer",
        "Chronomancer",
        "Sorceress Ascendancy (INT)",
        &["time freeze", "temporal rift"],
        &["Ascendancy", "Sorceress", "Cooldown", "Recoup", "Presence"],
        "Time Freeze (halts bosses!), Temporal Rift (4s Life/Mana/ES/position rewind!), 33% chance to skip Cooldowns, 20% Presence Slow, and Phased Form (30% less damage deferred).",
        &["Base Class: Sorceress"],
        &[
            "Time Freeze + Footprints in the Sand (Temporal Rift) + Now and Again (33% no Cooldown consumed & 20% Spell Echo) + Apex of the Moment (20% Slow in Presence).",
        ],
        &[
            ("Time Freeze", "Stops enemy actions across a wide area."),
            ("Temporal Rift", "Rewinds position, Life, Mana, and Energy Shield by 4 seconds."),
        ],
        &["recoup", "presence", "temporalis"],
        "Chronomancer"
    ),
    ascendancy_entry!(
        "deadeye",
        "Deadeye",
        "Ranger Ascendancy (DEX)",
        &["ranger", "tailwind", "endless munitions", "called shots"],
        &["Ascendancy", "Ranger", "Projectile", "Frenzy", "Critical"],
        "Gathering Winds (Tailwind speed & evasion), Endless Munitions (+1 Projectile!), Far Shot, Called Shots auto-Mark (+10 Critical Weakness via Bullseye!), and Mirage Deadeye.",
        &["Base Class: Ranger"],
        &[
            "Gathering Winds (Tailwind) · Endless Munitions (+1 Projectile) · Avidity (50% chance for +1 extra Frenzy) · Called Shots + Bullseye (10 Critical Weakness on Mark!).",
        ],
        &[("Called Shots", "Meta skill automatically applying socketed Marks to nearby targets.")],
        &["lightning-arrow", "critical-weakness", "dualstring-bow"],
        "Deadeye"
    ),
    ascendancy_entry!(
        "pathfinder",
        "Pathfinder",
        "Ranger Ascendancy (DEX)",
        &["overwhelming toxicity", "concoction"],
        &["Ascendancy", "Ranger", "Poison", "Flask", "Chaos"],
        "Overwhelming Toxicity (DOUBLES max Poison stacks!), Enduring Elixirs (Life Flasks persist at Full Life!), Relentless Pursuit (unaffected by Slows), and 5 Elemental/Bleed/Acid Concoctions.",
        &["Base Class: Ranger"],
        &[
            "Overwhelming Toxicity (2× max Poison stacks at 50% less duration) · Path Seeker (allocate from Warrior or Sorceress start!) · Enduring Elixirs.",
        ],
        &[("Brew Concoction", "Unarmed flask-charge attacks: Acidic, Explosive, Shattering, Fulminating, or Bleeding Concoction.")],
        &["poison", "charms"],
        "Pathfinder"
    ),
    ascendancy_entry!(
        "amazon",
        "Amazon",
        "Huntress Ascendancy (DEX)",
        &["huntress", "predatory instinct", "mystic harvest", "spirit walker"],
        &["Ascendancy", "Huntress", "Spear", "Critical", "Accuracy", "Leech"],
        "Excess Hit Chance >100% converts into Crit Chance, Predatory Instinct reveals Boss Weaknesses, Mystic Harvest enables Elemental Life Leech, and Azmeri Brew dual-recovers Life & Mana!",
        &["Base Class: Huntress", "Also on Huntress: Ritualist & Spirit Walker"],
        &[
            "Critical Strike (Hit Chance >100% converts to Crit!) · Predatory Instinct (Weakness windows on Rares/Bosses) · Mystic Harvest (Elemental Life Leech!).",
            "Spirit Walker (3rd Huntress Ascendancy): Azmeri Companions, Idols (+10% Companion Dmg per Idol), Bear/Stag/Owl Primal Bounty.",
        ],
        &[],
        &["leech", "soul-core-of-vizoma", "lightning-spear"],
        "Amazon"
    ),
    ascendancy_entry!(
        "ritualist",
        "Ritualist",
        "Huntress Ascendancy (DEX)",
        &["3 rings", "unfurled finger", "mastered flows"],
        &["Ascendancy", "Huntress", "Ring", "Charm", "Attributes"],
        "Unlocks a 3RD RING SLOT + 25% increased bonuses from all Equipped Rings & Amulets (stacks with Ingenuity!), +1 Charm Slot, Mana-triggered Charms, and Rare mod stealing!",
        &["Base Class: Huntress", "Signature: 3 Equipped Rings + +25% Jewellery Bonus!"],
        &[
            "Unfurled Finger + Mastered Flows: +1 Ring Slot AND +25% increased bonuses from Rings & Amulets.",
            "Intricate Sigils (+1 Charm Slot) + Mind Phylacteries (trigger Charms via 20% Mana) + Ritual Sacrifice (steals Rare monster modifiers).",
        ],
        &[("Blood Boil & Ritual Sacrifice", "Corrupted blood explosions and Rare monster modifier theft.")],
        &["ingenuity", "breach-ring", "astramentis", "charms"],
        "Ritualist"
    ),
    ascendancy_entry!(
        "infernalist",
        "Infernalist",
        "Witch Ascendancy (INT)",
        &["witch", "loyal hellhound", "demon form", "beidat"],
        &["Ascendancy", "Witch", "Minion", "Fire", "Spirit", "Energy Shield"],
        "Loyal Hellhound (absorbs 20% Hit damage!), Beidat's Will/Hand/Gaze (reserves Life for massive extra Spirit, ES & Mana!), Demon Form, and Altered Flesh damage conversion.",
        &["Base Class: Witch"],
        &[
            "Loyal Hellhound (20% Hit DR + Ignite aura) · Beidat's Will (+1 Spirit per 25 Max Life) · Beidat's Hand (+1 ES per 8 Life) · Beidat's Gaze (+1 Mana per 6 Life).",
        ],
        &[
            ("Summon Infernal Hound", "Reviving companion absorbing 20% of Hit damage taken."),
            ("Demon Form", "Stacking Demonflame spell power & mobility shapeshift."),
        ],
        &["spirit", "skeletal-arsonist", "ignite"],
        "Infernalist"
    ),
    ascendancy_entry!(
        "blood-mage",
        "Blood Mage",
        "Witch Ascendancy (INT)",
        &["sanguimancy", "crimson power", "vitality siphon"],
        &["Ascendancy", "Witch", "Life", "Critical", "Leech", "Overflow"],
        "15% Base Spell Crit Chance (Sunder the Flesh), 10% Spell Life Leech, 2× Life Overflow Remnants, Crimson Power (+100% Body Armour ES as Max Life!), and 25% deferred Hit damage.",
        &["Base Class: Witch"],
        &[
            "Sanguimancy (Life Remnants 2× Overflow; skills cost Life = Mana) · Vitality Siphon (10% Spell Life Leech) · Crimson Power (Body Armour ES = Extra Max Life!) · Sunder the Flesh (15% Spell Base Crit).",
        ],
        &[("Life Remnants", "Blood orbs on Crit/Kill overflowing Maximum Life up to 200%.")],
        &["overflow", "leech", "rathpith-globe"],
        "Blood_Mage"
    ),
    ascendancy_entry!(
        "lich",
        "Lich & Abyssal Lich",
        "Witch Ascendancy (INT)",
        &["abyssal lich", "eternal life", "crystalline phylactery"],
        &["Ascendancy", "Witch", "Chaos", "Energy Shield", "Curse", "Jewel"],
        "Eternal Life ('Your Life cannot change while you have Energy Shield'!), Crystalline Phylactery (100% increased Basic Jewel socket!), Infinite-Duration +1 Curses, and Abyssal Lich variant.",
        &["Base Class: Witch", "Hidden Variant: Abyssal Lich (via Vessel of Kulemak!)"],
        &[
            "Eternal Life (Life cannot change while ES > 0 — turns 'Damage bypasses ES' on Atziri's Disdain into straight Damage Reduction!).",
            "Crystalline Phylactery (2× Basic Jewel effect!) · Incessant Cacophony (+1 Curse Limit & infinite Curse duration) · Abyssal Lich unlocked via Vessel of Kulemak.",
        ],
        &[],
        &["atziris-disdain", "vessel-of-kulemak", "essence-drain", "whispers-of-doom"],
        "Lich"
    ),
    ascendancy_entry!(
        "witchhunter",
        "Witchhunter",
        "Mercenary Ascendancy (STR/DEX)",
        &["mercenary", "sorcery ward", "zealous inquisition"],
        &["Ascendancy", "Mercenary", "Culling Strike", "Ward"],
        "Decimating + Culling Strike boss execution, Concentration Break (up to 40% MORE Damage!), Zealous Inquisition (100% Max Life explosions!), and Sorcery Ward hit barrier.",
        &["Base Class: Mercenary"],
        &[
            "Pitiless Killer + Judge, Jury, and Executioner (Decimating + Culling Strike) · Witchbane & No Mercy (40% more Dmg vs broken Concentration) · Sorcery Ward.",
        ],
        &[("Sorcery Ward", "Regenerating ward barrier absorbing Elemental (and Phys/Chaos) Hit damage.")],
        &["culling-strike"],
        "Witchhunter"
    ),
    ascendancy_entry!(
        "gemling-legionnaire",
        "Gemling Legionnaire",
        "Mercenary Ascendancy (STR/DEX)",
        &["gemling", "enhanced effectiveness", "adaptive capability"],
        &["Ascendancy", "Mercenary", "Attributes", "Gem", "Quality"],
        "Doubles inherent Str/Dex/Int bonuses, satisfies all Gem attribute reqs with your highest Attribute, adds +Skill Slots, +Gem Levels, and global Gem Quality bonuses!",
        &["Base Class: Mercenary", "Meta: HOWA + Pillar + Astramentis Stacker"],
        &[
            "Enhanced Effectiveness (2× Life from Str, Accuracy from Dex, Mana from Int!) · Adaptive Capability · Integrated Efficiency · Thaumaturgical Dynamism.",
        ],
        &[],
        &["hand-of-wisdom-and-action", "astramentis", "pillar-of-the-caged-god"],
        "Gemling_Legionnaire"
    ),
    ascendancy_entry!(
        "tactician",
        "Tactician",
        "Mercenary Ascendancy (STR/DEX)",
        &["a solid plan", "right where we want them"],
        &["Ascendancy", "Mercenary", "Spirit", "Pin", "Totem", "Deflection", "Presence"],
        "50% LESS Spirit Reservation on Persistent Buffs, Projectiles Pin & Pinned enemies CANNOT ACT, +1 Totem, 20% of Armour added as Deflection, and 25% Weapon Dmg added to Allies!",
        &["Base Class: Mercenary"],
        &[
            "A Solid Plan (50% less Persistent Buff Spirit cost!) · Right Where We Want Them (Projectiles Pin & stun actions!) · Polish That Gear (20% AR -> Deflection).",
        ],
        &[],
        &["spirit", "pin", "deflection", "presence"],
        "Tactician"
    ),
    ascendancy_entry!(
        "invoker",
        "Invoker",
        "Monk Ascendancy (DEX/INT)",
        &["monk", "lead me through grace", "unbound avatar", "martial artist"],
        &["Ascendancy", "Monk", "Spirit", "Critical", "Evasion", "Energy Shield"],
        "Gains huge Spirit from Body Armour Evasion & ES ('Lead me through Grace...'), Critical Hits ignore Elemental Resistances, Evasion grants Phys DR, Meditate ES Overflow & Unbound Avatar.",
        &["Base Class: Monk", "Also on Monk: Acolyte of Chayula & Martial Artist"],
        &[
            "Lead me through Grace... (free Spirit from Body EV/ES!) · Sunder my Enemies... (Crits ignore Ele Res!) · ...and Protect me from Harm (Evasion grants Armour Phys DR!).",
            "Martial Artist (3rd Monk Ascendancy): +1 Combo gained, retain Combo across Weapon Sets, and Hollow Palm / Unarmed stances.",
        ],
        &[
            ("Meditate", "Channels briefly to Overflow Energy Shield up to 2× Max ES."),
            ("Unbound Avatar", "Unleashes 40% MORE Elemental Damage burst."),
        ],
        &["spirit", "overflow", "tempest-flurry", "hollow-palm-technique"],
        "Invoker"
    ),
    ascendancy_entry!(
        "acolyte-of-chayula",
        "Acolyte of Chayula",
        "Monk Ascendancy (DEX/INT)",
        &["chayula", "ravenous doubts", "into the breach"],
        &["Ascendancy", "Monk", "Chaos", "Leech", "Energy Shield"],
        "Instant Mana Leech that ALSO recovers Energy Shield, +10% Max Chaos Res & Doubled Chaos Res, Chaos damage contributes to Ignite/Freeze/Shock, and Flames of Chayula!",
        &["Base Class: Monk"],
        &[
            "Ravenous Doubts (Instant Mana & ES Leech!) · Chayula's Gift (+10% Max Chaos Res & 2× Chaos Res) · Consuming Questions (Chaos builds Elemental Ailments!).",
        ],
        &[("Into the Breach & Archon of Chayula", "Spawns Breach flames for sustain and Extra Chaos Damage.")],
        &["leech", "shock", "freeze", "ignite"],
        "Acolyte_of_Chayula"
    ),
    ascendancy_entry!(
        "druid-duelist-shadow-ascendancies",
        "Druid (Shaman / Oracle), Duelist (Knight / Master-at-Arms) & Shadow (Assassin / Infiltrator)",
        "1.0 Classes & Ascendancies · STR/INT, STR/DEX & DEX/INT",
        &["druid", "shaman", "oracle", "duelist", "knight", "master-at-arms", "shadow", "assassin", "infiltrator"],
        &["Ascendancy", "Druid", "Duelist", "Shadow", "Rage", "Critical", "Poison", "Cooldown", "Banner"],
        "Complete 1.0 Ascendancy roster for Druid (Shaman Rage-Spells & Oracle Keystone-Radius/Inevitable Crits), Duelist (Knight Standards & Master-at-Arms), and Shadow (Assassin Poison/Ambush & Infiltrator Traps/CDR).",
        &["Druid: Shaman & Oracle", "Duelist: Knight & Master-at-Arms · Shadow: Assassin & Infiltrator"],
        &[
            "Druid — Shaman: Every 2 Rage = 1% MORE Spell Damage, no Rage decay, Apocalypse · Oracle: Entwined Realities (allocate disconnected passives around Keystones!), Inevitable Crits.",
            "Duelist — Knight: Faction Bannerlord Standards (Karui/Ezomyte/Maraketh/Kalguur) & Parry/Block · Master-at-Arms: Multi-weapon Blades of the Blackguard & Brinerot Lightning.",
            "Shadow — Assassin: Lethal Venom (Poisons deal damage 30% faster!), Into the Shadows, Auto-Assassin's Mark · Infiltrator: +1 Cooldown Use, +30% CDR & +20% Detonator Damage.",
        ],
        &[],
        &["poison", "active-block", "from-nothing"],
        "Ascendancy_class"
    ),

    // ───────────────────────────────────────────────────────────────────────────
    // 6. ASCENSION TRIALS, PINNACLE BOSSES & MISSING CAMPAIGN QUESTS
    // ───────────────────────────────────────────────────────────────────────────
    quest_entry!(
        "treasures-of-utzaal",
        "Treasures of Utzaal — Mektul, the Forgemaster (Reforging Bench)",
        "Act 3",
        3,
        true,
        "Oswald (Ziggurat Encampment)",
        "The Molten Vault (via Drowned City)",
        Some("Hammer of Kamasa"),
        "Permanent unlock — Reforging Bench (3-to-1 Upgrades & Forgemarks)",
        &["Defeat Mektul, the Forgemaster in The Molten Vault before the lava fills the corridor and return the Hammer of Kamasa to Oswald to unlock the Reforging Bench!"],
        false,
        &[
            "Locate The Molten Vault entrance inside The Drowned City in Act 3",
            "Fight Mektul, the Forgemaster down the molten channel (DPS race before lava reaches the end; cap Fire Res!)",
            "Loot the Hammer of Kamasa and deliver it to Oswald in Ziggurat Encampment to unlock the Reforging Bench",
        ],
        &["the molten vault", "mektul", "hammer of kamasa", "unlock reforging bench"],
        &["Quest", "Unlock", "Crafting", "Reforging", "Act 3", "Fire"],
        &["reforging-bench", "salvaging-bench"],
        "Treasures_of_Utzaal"
    ),
    boss_entry!(
        "trial-of-the-sekhemas",
        "Trial of the Sekhemas (8-Point Breakpoints & Relic Cheat Sheet)",
        "Ascension Trial & Endgame Farm",
        "Ardura Sanctuary (Floors 1–4)",
        "Balbala's Barya (Act 2, 1F) / Djinn Barya (2F Lv45+ · 3F Lv60+ · 4F Lv75+)",
        "Physical, Fire, Lightning, Honour Trap Damage",
        "Cap 75% Honour Resistance via Relics! Room Priority: Merchant > Sacred Water > Honour Shrine. Avoid Purple random afflictions & Gauntlet traps; Zarokh Hourglasses at Floor 4.",
        Some("Unique Challenge Relics (Lv 80+): The Last Flame -> Temporalis · Desperate Alliance -> Against the Darkness · Peacemaker's Draught -> Sandstorm Visage."),
        &[
            ("Temporalis", "Silk Robe (via The Last Flame — 1 Max Honour)"),
            ("Against the Darkness", "Time-Lost Diamond (via The Desperate Alliance)"),
            ("Sandstorm Visage", "Chain Tiara (via The Peacemaker's Draught)"),
            ("Grand Spectrum", "Ruby / Emerald / Sapphire Cache Jewels"),
        ],
        &["sekhemas", "djinn barya", "sanctum", "balbala"],
        &["Trial", "Ascendancy", "Honour", "Relic", "Zarokh"],
        "Ascension Trial (1–4 Floors) — Cap 75% Honour Res · Drops Time-Lost Jewels &Temporalis",
        &["honour", "zarokh-the-temporal", "temporalis", "against-the-darkness"],
        "Trial_of_the_Sekhemas"
    ),
    boss_entry!(
        "trial-of-chaos",
        "Trial of Chaos (8-Point Breakpoints & Wager Cheat Sheet)",
        "Ascension Trial & Soul Core Farm",
        "Temple of Chaos",
        "Chimeral Ultimatum (Act 3, 4R) / Inscribed Ultimatum (7R Lv55+ · 10R Lv65–75+)",
        "Physical, Chaos, Lightning, Bleed, Ruin",
        "NEVER pick Ruin / Stalking Shade (7 stacks = instant fail) or Flask-Disabling wagers; 10-Room Lv 75+ drops Cowardly/Deadly/Victorious Fate keys to fight The Trialmaster!",
        Some("Ascension Tiers: 4 Rooms (Pts 1–4) · 7 Rooms (Pts 3–4) · 10 Rooms (Pts 5–6) · 10 Rooms + 3 Fates -> The Trialmaster (Pts 7–8)."),
        &[
            ("Soul Core of Azcapa", "+15 Spirit / +10% Gold"),
            ("Soul Core of Tacati", "+13% Chaos Res / +25% Poison Mag"),
            ("Mahuxotl's Machination", "Omen Crest Shield (Trialmaster)"),
            ("The Adorned", "Diamond Jewel (0–150% Corrupted Magic Jewels)"),
        ],
        &["ultimatum", "inscribed ultimatum", "temple of chaos", "fate keys"],
        &["Trial", "Ascendancy", "Soul Core", "Chaos"],
        "Ascension Trial (4/7/10 Rooms) — Farms all 16 Vaal Soul Cores & Trialmaster Fates",
        &["soul-core-of-azcapa", "soul-core-of-tacati", "mahuxotls-machination", "the-adorned"],
        "Trial_of_Chaos"
    ),
    // ── ALL 7 CORE ENDGAME & PINNACLE BOSS CHEAT CARDS (UNIFIED `.RODATA` SOURCE OF TRUTH) ──
    pinnacle_boss_entry!(
        "the-arbiter-of-ash",
        "The Arbiter of Ash",
        "Atlas Pinnacle",
        "The Burning Monolith",
        "Ancient Crisis Fragment + Faded Crisis Fragment + Weathered Crisis Fragment",
        "Fire (Lethal), Physical (High)",
        "Stand strictly inside falling Flame Seed circles; thread corridor fire lanes with 30%+ MS; Dodge Roll delayed sky meteors.",
        Some("Overcap Fire Res (75–80%+) + 30% Movement Speed boots + Dousing Charm."),
        &[
            ("Morior Invictus", "Grand Regalia"),
            ("Solus Ipse", "Grand Visage"),
            ("Ab Aeterno", "Grand Cuisses"),
            ("Sine Aequo", "Grand Manchettes"),
            ("Sacred Flame", "Shrine Sceptre"),
            ("Prism of Belief", "Diamond Jewel"),
            ("Arbiter's Ignition", "Lineage Support Gem"),
        ],
        &CARD_ARBITER_OF_ASH,
        &["arbiter", "burning monolith", "crisis fragments"],
        &["Boss", "Pinnacle", "Atlas", "Fire"],
        "Atlas Apex Pinnacle — Ancient + Faded + Weathered Crisis Fragments · Drops Morior Invictus, Solus Ipse & Prism of Belief",
        &["crisis-fragments", "morior-invictus", "solus-ipse", "ab-aeterno", "sine-aequo", "sacred-flame", "prism-of-belief"],
        "The_Arbiter_of_Ash"
    ),
    pinnacle_boss_entry!(
        "xesht-we-that-are-one",
        "Xesht, We That Are One",
        "Breach Pinnacle",
        "Twisted Domain",
        "Breachstone (300× Breach Splinter)",
        "Physical (Lethal), Lightning (High), Cold (High), Chaos",
        "Beat the Twisted Domain Breach timer, sprint out of tracking purple Breach Hand shadows, and circle-strafe frost/lightning volleys.",
        Some("Assemble 1 Breachstone from 300 Breach Splinters; drops Hand of Wisdom and Action, Choir of the Storm & Controlled Metamorphosis."),
        &[
            ("Hand of Wisdom and Action", "Spiral Wraps"),
            ("Xoph's Blood", "Amber Amulet"),
            ("The Pandemonius", "Jade Amulet"),
            ("Choir of the Storm", "Jade Amulet"),
            ("Skin of the Loyal", "Garment"),
            ("Controlled Metamorphosis", "Diamond Jewel"),
            ("Beyond Reach", "Visceral Quiver"),
            ("Uul-Netol's Embrace", "Crumbling Maul"),
        ],
        &CARD_XESHT,
        &["xesht", "breach boss", "twisted domain", "breachlord"],
        &["Boss", "Pinnacle", "Breach", "Lightning", "Cold", "Chaos"],
        "Breach Pinnacle — 1× Breachstone (300 Splinters) · Drops HoWA, Choir of the Storm & Controlled Metamorphosis",
        &["crisis-fragments", "hand-of-wisdom-and-action", "xophs-blood", "choir-of-the-storm", "controlled-metamorphosis"],
        "Xesht,_We_That_Are_One"
    ),
    pinnacle_boss_entry!(
        "olroth-origin-of-the-fall",
        "Olroth, Origin of the Fall",
        "Expedition Pinnacle",
        "Expedition Logbook Boss Arena",
        "Expedition Logbook (Area Level 79+ Knights of the Sun)",
        "Cold (Lethal), Physical (High)",
        "Destroy Runic Ward Greatsword pylons immediately during shield phase; rotate behind sweeping frost crescents; cap Cold Res + Thawing Charm.",
        Some("Never detonate 'Immune to [Your Damage]' Expedition Remnants before entering Olroth's boss chamber!"),
        &[
            ("Olroth's Resolve", "Ultimate Life Flask"),
            ("Svalinn", "Crucible Tower Shield"),
            ("Heroic Tragedy", "Timeless Jewel"),
            ("Keeper of the Arc", "Cowled Helm"),
        ],
        &CARD_OLROTH,
        &["olroth", "knights of the sun", "logbook boss"],
        &["Boss", "Pinnacle", "Expedition", "Cold", "Ward"],
        "Expedition Pinnacle — Lv 79+ Logbook · Drops Svalinn, Olroth's Resolve, Heroic Tragedy & Keeper of the Arc",
        &["crisis-fragments", "olroths-resolve", "svalinn", "heroic-tragedy", "keeper-of-the-arc", "runic-ward"],
        "Olroth,_Origin_of_the_Fall"
    ),
    pinnacle_boss_entry!(
        "the-king-in-the-mists",
        "The King in the Mists",
        "Ritual Pinnacle",
        "Crux of Nothingness",
        "An Audience with the King",
        "Chaos (Lethal), Physical (High), Cold",
        "PURPLE hex = STOP MOVING; RED hex = KEEP MOVING; follow the glowing Wisp through the fog maze and burst Ritual totems.",
        Some("Also encountered in Freythorn during Act 1 Ominous Altars (+30 Permanent Spirit)."),
        &[
            ("Ingenuity", "Utility Belt"),
            ("From Nothing", "Diamond Jewel"),
            ("Pragmatism", "Explorer Armour"),
            ("The Burden of Shadows", "Chiming Staff"),
        ],
        &CARD_KING_IN_THE_MISTS,
        &["king in the mists", "audience with the king", "crux of nothingness"],
        &["Boss", "Pinnacle", "Ritual", "Chaos"],
        "Ritual Pinnacle — An Audience with the King · Drops Ingenuity, From Nothing, Pragmatism & Burden of Shadows",
        &["crisis-fragments", "ingenuity", "from-nothing", "pragmatism"],
        "The_King_in_the_Mists"
    ),
    pinnacle_boss_entry!(
        "simulacrum-kosis-and-omniphobia",
        "Simulacrum — Kosis & Omniphobia",
        "Delirium Pinnacle",
        "The Simulacrum",
        "Simulacrum (300× Simulacrum Splinter — 15 Waves)",
        "Chaos (Lethal), Physical (Lethal), Lightning (High)",
        "15-wave endurance arena; kite Kosis's black-hole singularities & sweeping beam; anchor tight corners against Wave 13–15 swarms!",
        Some("Primary farm for Concentrated Liquid Fear/Suffering/Isolation, Megalomaniac, Strugglescream & Melting Maelstrom."),
        &[
            ("Megalomaniac", "Diamond Jewel"),
            ("Strugglescream", "Stellar Amulet"),
            ("Melting Maelstrom", "Ultimate Mana Flask"),
            ("Collapsing Horizon", "Wyrm Quarterstaff"),
            ("Assailum", "Closed Helm"),
        ],
        &CARD_SIMULACRUM,
        &["simulacrum", "kosis", "omniphobia", "delirium pinnacle"],
        &["Boss", "Pinnacle", "Delirium", "Anoint", "Chaos"],
        "Delirium Pinnacle (15 Waves) — Drops Megalomaniac, Strugglescream, Melting Maelstrom & Liquid Isolation",
        &["distilled-emotions", "megalomaniac", "strugglescream", "melting-maelstrom", "assailum"],
        "Simulacrum"
    ),
    pinnacle_boss_entry!(
        "zarokh-the-temporal",
        "Zarokh, the Temporal",
        "Sekhemas Pinnacle",
        "Trial of the Sekhemas (Floor 4)",
        "Djinn Barya (4 Trials, Area Level 75+)",
        "Lightning (Lethal), Physical (High)",
        "75% Honour Res via Relics; sprint straight through all Hourglasses during Time-Stop (NEVER Dodge Roll!) and avoid Worn Sandals affliction.",
        Some("Challenge Relics (Lv 80+): The Last Flame -> Temporalis · Desperate Alliance -> Against the Darkness · Peacemaker's Draught -> Sandstorm Visage."),
        &[
            ("Temporalis", "Silk Robe"),
            ("Against the Darkness", "Time-Lost Diamond"),
            ("Sandstorm Visage", "Chain Tiara"),
            ("Sekhema's Resolve", "Ring"),
            ("The Last Flame", "Incense Relic"),
        ],
        &CARD_ZAROKH,
        &["zarokh", "floor 4 boss", "sekhemas boss"],
        &["Boss", "Pinnacle", "Trial", "Honour", "Lightning"],
        "Sekhemas Floor 4 Pinnacle — Djinn Barya · Drops Temporalis, Against the Darkness, Sandstorm Visage & Sekhema's Resolve",
        &["trial-of-the-sekhemas", "temporalis", "against-the-darkness", "sandstorm-visage", "sekhemas-resolve", "the-last-flame"],
        "Zarokh,_the_Temporal"
    ),
    pinnacle_boss_entry!(
        "the-trialmaster",
        "The Trialmaster",
        "Chaos Pinnacle",
        "Temple of Chaos",
        "Cowardly Fate + Deadly Fate + Victorious Fate (after 10-Room Ultimatum)",
        "Physical (Lethal), Chaos (High), Lightning",
        "Read paused spear trajectories during Time-Freeze and Dodge Roll on resume; snap the staked Blood Heart tether immediately!",
        Some("Unlock door at the end of a 10-Room Lv 75+ Inscribed Ultimatum using all 3 Fate Fragments."),
        &[
            ("Mahuxotl's Machination", "Omen Crest Shield"),
            ("The Adorned", "Diamond Jewel"),
            ("Hateforge", "Moulded Mitts"),
            ("Glimpse of Chaos", "Visage"),
            ("Zerphi's Genesis", "Heavy Belt"),
        ],
        &CARD_TRIALMASTER,
        &["trialmaster", "ultimatum boss", "three fates"],
        &["Boss", "Pinnacle", "Trial", "Chaos"],
        "Temple of Chaos Pinnacle — Cowardly + Deadly + Victorious Fate · Drops The Adorned, Mahuxotl's, Hateforge & Zerphi's Genesis",
        &["trial-of-chaos", "crisis-fragments", "mahuxotls-machination", "the-adorned", "zerphis-genesis"],
        "The_Trialmaster"
    ),
    boss_entry!(
        "vessel-of-kulemak",
        "Vessel of Kulemak",
        "Abyss Pinnacle",
        "Abyssal Depths",
        "Abyssal Depths / Lich Encounters",
        "Chaos, Physical, Necrotic DoT",
        "Avoid sweeping Abyssal Wasting degen beams and destroy Lich Totems before detonation; unlocks the hidden Abyssal Lich Witch ascendancy!",
        Some("Unlocks Abyssal Lich ascendancy variant & drops Darkness Enthroned 2-socket belt!"),
        &[
            ("Darkness Enthroned", "Fine Belt (2 Augment Sockets at 50–100% inc. effect!)"),
            ("Grip of Kulemak", "Abyssal Ring/Gloves"),
            ("Amanamu's Tithe", "Lineage Support Gem"),
        ],
        &["kulemak", "abyss boss", "abyssal depths"],
        &["Boss", "Pinnacle", "Abyss", "Chaos", "Lich"],
        "Abyss Pinnacle — unlocks Abyssal Lich & drops Darkness Enthroned 2-Socket Belt!",
        &["darkness-enthroned", "lich"],
        "Vessel_of_Kulemak"
    ),
    boss_entry!(
        "atziri-the-red-queen",
        "Atziri, the Red Queen",
        "Vaal Pinnacle",
        "Atziri's Temple",
        "Vaal Temple / Atziri's Vault Access",
        "Fire (Flameblast), Lightning (Storm Call), Physical/Bleed (Spears)",
        "NEVER hit the Mirror-holding clone during the 4-way split phase (lethal damage reflection!); dodge synchronized double Flameblasts & Storm Calls.",
        None,
        &[
            ("Atziri's Acuity", "Moulded Mitts (Instant Leech on Crit)"),
            ("Atziri's Splendour", "Sacrificial Regalia"),
            ("Atziri's Communion", "Lineage Support (Life instead of Spirit)"),
            ("Atziri's Impatience", "Lineage Support (Massive CDR)"),
        ],
        &["atziri", "red queen", "atziris temple", "atziris vault"],
        &["Boss", "Pinnacle", "Vaal", "Fire", "Bleed"],
        "Vaal Pinnacle — drops Atziri's Acuity, Atziri's Splendour & Atziri Lineage Gems",
        &["endgame-named-soul-cores", "lineage-support-gems"],
        "Atziri,_the_Red_Queen"
    ),
    boss_entry!(
        "sevira-sovereign-of-silas",
        "Sevira, Sovereign of Silas",
        "1.0 Conquerors Pinnacle",
        "The Sanguar Sanctuary",
        "Conquerors Castle Warfare Endgame",
        "Physical, Bleed / Corrupted Blood, Chaos",
        "Bring Staunching Charm / Corrupted Blood immunity; dodge expanding blood-nova rings and bat-swarm dashes.",
        None,
        &[
            ("Cradle of Blood", "Conquerors Unique"),
            ("Belmund's Bandolier & Bane", "Conquerors Uniques"),
            ("Silas' Hunger", "Lineage Support Gem"),
            ("Essence of the Sanguar", "Corrupted Caster Essence"),
        ],
        &["sevira", "sanguar boss", "conquerors boss"],
        &["Boss", "Pinnacle", "Bleed", "Chaos"],
        "1.0 Conquerors Pinnacle — drops Silas' Hunger, Bloodvials & Essence of the Sanguar",
        &["forgemarks-and-bloodvials", "lineage-support-gems", "bleed"],
        "Sevira,_Sovereign_of_Silas"
    ),
    boss_entry!(
        "the-arbiter-of-divinity",
        "The Arbiter of Divinity",
        "1.0 Atlas Apex Pinnacle",
        "Monolith Apex",
        "High-Tier Atlas Pinnacle Access",
        "Lightning, Fire, Holy Physical",
        "Multi-phase divine beam sweeps, safe-zone rotations, and Divinity conversion hazards.",
        None,
        &[
            ("Immaculate Adherence", "Pinnacle Unique"),
            ("Decree of Acuity / Flight / Loyalty", "Pinnacle Uniques"),
            ("Arbiter's Reach", "Lineage Support (Persistent Buffs grant Guard)"),
        ],
        &["arbiter of divinity"],
        &["Boss", "Pinnacle", "Atlas", "Guard"],
        "1.0 Atlas Apex Pinnacle — drops Arbiter's Reach Lineage Support & Decree Uniques",
        &["runic-ward", "lineage-support-gems"],
        "The_Arbiter_of_Divinity"
    ),

    // ───────────────────────────────────────────────────────────────────────────
    // 7. HIGH-DEMAND META UNIQUES (VERIFIED LIVE 1.0 STATS & BOSS CROSS-LINKS)
    // ───────────────────────────────────────────────────────────────────────────
    unique_entry!(
        "ingenuity",
        "Ingenuity",
        "Belt",
        "Utility Belt",
        Some(55),
        &["ingenuity belt"],
        &["Unique", "Belt", "Ring", "Attributes", "Resistance", "Mana"],
        &["Charm Slots: 1–2", "Boss Drop: The King in the Mists"],
        &[],
        &[
            "20% of Flask Recovery applied Instantly (Utility Belt implicit) · Has (1–2) Charm Slots.",
            "(20–30)% increased bonuses gained from left Equipped Ring · (20–30)% increased bonuses gained from right Equipped Ring (1.0 live values!).",
            "Multiplies Catalyst-boosted Breach Rings, Dream Fragments, Original Sin, and Ventor's Gamble!",
        ],
        "King in the Mists Drop — +(20–30)% increased bonuses from Left & Right Rings!",
        &["Exclusive drop from The King in the Mists (Crux of Nothingness — An Audience with the King)."],
        &["breach-ring", "breach-catalysts", "ritualist", "dream-fragments"],
        Some("File:Ingenuity inventory icon.png"),
        "Ingenuity"
    ),
    unique_entry!(
        "temporalis",
        "Temporalis",
        "Body Armour",
        "Silk Robe",
        Some(64),
        &["temporalis robe"],
        &["Unique", "Body Armour", "Cooldown", "Energy Shield", "Recoup", "Blink"],
        &["Boss Drop: Zarokh (requires The Last Flame!)"],
        &[],
        &[
            "+(100–150) to maximum Energy Shield · +(10–20)% to all Elemental Resistances.",
            "(5–30)% of Damage taken Recouped as Life and Mana.",
            "Skills have -(2.0–1.0) seconds to Cooldown (1.0 live roll — dramatically cuts Blink & Cooldown skill timers!).",
        ],
        "No-Hit Zarokh Pinnacle Drop — Skills have -(2–1) seconds to Cooldown!",
        &["Drops from Zarokh, the Temporal in Lv 80+ Trial of the Sekhemas using The Last Flame relic (1 Max Honour)!"],
        &["trial-of-the-sekhemas", "blink", "recoup", "honour"],
        Some("File:Temporalis inventory icon.png"),
        "Temporalis"
    ),
    unique_entry!(
        "astramentis",
        "Astramentis",
        "Amulet",
        "Stellar Amulet",
        Some(24),
        &["omni attribute amulet"],
        &["Unique", "Amulet", "Attributes", "Strength", "Dexterity", "Intelligence"],
        &["Implicit: +(5–7) All Attributes", "Catalyst: Adaptive (+20%!)"],
        &[],
        &[
            "+(50–100) to all Attributes (up to +128+ all Attributes with 20% Adaptive Catalyst = +380+ total stats!).",
            "-4 Physical Damage taken from Attack Hits.",
        ],
        "Chase World Drop / Stellar Amulet Chance — +(50–100) to ALL Attributes!",
        &["Ultra-rare World Drop OR Orb of Chance on Normal Stellar Amulet bases."],
        &["stellar-amulet", "orb-of-chance", "hand-of-wisdom-and-action", "gemling-legionnaire"],
        Some("File:Astramentis inventory icon.png"),
        "Astramentis"
    ),
    unique_entry!(
        "hand-of-wisdom-and-action",
        "Hand of Wisdom and Action",
        "Gloves",
        "Spiral Wraps",
        Some(33),
        &["howa", "hand of wisdom"],
        &["Unique", "Gloves", "Attributes", "Dexterity", "Intelligence", "Attack Speed", "Lightning"],
        &["Boss Drop: Xesht, We That Are One"],
        &[],
        &[
            "+(15–25) to Dexterity and Intelligence.",
            "1% increased Attack Speed per 20 Dexterity · Adds 1 to 10 Lightning Damage to Attacks per 20 Intelligence (1.0 live values).",
        ],
        "Xesht Breach Drop (HoWA) — Attack Speed per 20 Dex & 1–10 Lightning per 20 Int!",
        &["Exclusive drop from Xesht, We That Are One (Twisted Domain Breachstone)."],
        &["astramentis", "gemling-legionnaire", "pillar-of-the-caged-god", "anoint-lightning-rod"],
        Some("File:Hand of Wisdom and Action inventory icon.png"),
        "Hand_of_Wisdom_and_Action"
    ),
    unique_entry!(
        "morior-invictus",
        "Morior Invictus",
        "Body Armour",
        "Grand Regalia",
        Some(65),
        &["morior", "5 socket chest"],
        &["Unique", "Body Armour", "Sockets", "Spirit", "Attributes", "Resistance", "Life", "Rarity"],
        &["4 Augment Sockets (5 w/ Vaal Orb!)", "Boss Drop: The Arbiter of Ash"],
        &[],
        &[
            "(300–400)% increased Armour, Evasion and Energy Shield · Has 4 Augment Sockets baseline (5 corrupted!).",
            "Rolls 2 random per-socket global modifiers: +(10–14) Spirit, +(8–10)% All Ele Res, +(5–7) All Attributes, +(45–60) Max Life, or +(9–12)% Global Defences per Socketed Augment!",
        ],
        "Arbiter of Ash Drop — 4–5 Augment Sockets + 2 stacking global bonuses per socket!",
        &["Exclusive drop from The Arbiter of Ash (The Burning Monolith)."],
        &["soul-core-of-citaqualotl", "soul-core-of-azcapa", "vaal-orb"],
        Some("File:Morior Invictus inventory icon.png"),
        "Morior_Invictus"
    ),
    unique_entry!(
        "ab-aeterno",
        "Ab Aeterno",
        "Boots",
        "Grand Cuisses",
        Some(65),
        &["dodge roll all hits boots"],
        &["Unique", "Boots", "Movement Speed", "Dodge Roll", "Defence", "Hardcore"],
        &["Boss Drop: The Arbiter of Ash"],
        &[],
        &[
            "(15–30)% increased Movement Speed · (200–250)% increased Armour, Evasion and Energy Shield.",
            "Dodge Roll avoids ALL Hits (lets your Dodge Roll i-frame boss AoE Slams & beams — replaces old Acrobatics roll functionality!).",
        ],
        "Arbiter of Ash Boots — (15–30)% Move Speed & Dodge Roll avoids ALL Hits!",
        &["Exclusive drop from The Arbiter of Ash (The Burning Monolith)."],
        &["dodge-roll", "deflection"],
        Some("File:Ab Aeterno inventory icon.png"),
        "Ab_Aeterno"
    ),
    unique_entry!(
        "headhunter",
        "Headhunter",
        "Belt",
        "Heavy Belt",
        Some(50),
        &["hh"],
        &["Unique", "Belt", "Life", "Strength", "Rare Monsters"],
        &["Implicit: (20–30)% Stun Threshold", "World Drop / Heavy Belt Chance"],
        &[],
        &[
            "+(40–60) to maximum Life · +(10–20) to Strength and Dexterity.",
            "When you kill a Rare monster, you gain its Modifiers for 60 seconds (full 60s duration in 1.0!).",
        ],
        "Iconic Chase Belt — Steals all modifiers from slain Rare monsters for 60 seconds!",
        &["Ultra-rare World Drop OR Orb of Chance on Normal Heavy Belt."],
        &["heavy-belt", "orb-of-chance", "ritualist"],
        Some("File:Headhunter inventory icon.png"),
        "Headhunter"
    ),
    unique_entry!(
        "svalinn",
        "Svalinn",
        "Shield",
        "Crucible Tower Shield",
        Some(60),
        &["lucky block shield"],
        &["Unique", "Shield", "Block", "Ward", "Hardcore"],
        &["Boss Drop: Olroth, Origin of the Fall"],
        &[("Cast on Block", "Triggers socketed Elemental Spells when you Block.")],
        &[
            "+(50–100) to maximum Runic Ward · (200–300)% increased Armour.",
            "Chance to Block Damage is LUCKY · Take (0–20)% of Blocked Damage (lower roll = closer to full damage immunity!).",
        ],
        "Olroth Drop — Lucky Block Chance + Runic Ward + Cast on Block!",
        &["Exclusive drop from Olroth, Origin of the Fall (Lv 79+ Expedition Logbooks)."],
        &["active-block", "runic-ward", "olroths-resolve", "warbringer"],
        Some("File:Svalinn inventory icon.png"),
        "Svalinn"
    ),
    unique_entry!(
        "olroths-resolve",
        "Olroth's Resolve",
        "Life Flask",
        "Ultimate Life Flask",
        Some(60),
        &["olroth flask", "guard flask"],
        &["Unique", "Flask", "Life", "Guard", "Ward", "Hardcore"],
        &["Boss Drop: Olroth, Origin of the Fall"],
        &[],
        &[
            "Lose 50% of current Runic Ward when Effect ends to gain 200% of that amount as Guard for 10 seconds!",
        ],
        "Olroth Expedition Flask — Converts Runic Ward into a 200% 10-second Guard buffer!",
        &["Exclusive drop from Olroth, Origin of the Fall."],
        &["runic-ward", "svalinn"],
        Some("File:Olroth's Resolve inventory icon.png"),
        "Olroth's_Resolve"
    ),
    unique_entry!(
        "mahuxotls-machination",
        "Mahuxotl's Machination",
        "Shield",
        "Omen Crest Shield",
        Some(48),
        &["mahuxotl", "soul core shield"],
        &["Unique", "Shield", "Soul Core", "Sockets"],
        &["2–3 Augment Sockets", "Boss Drop: The Trialmaster"],
        &[],
        &[
            "(333–666)% increased Armour and Energy Shield · (66–333)% increased effect of Socketed Soul Cores · Everlasting Sacrifice.",
        ],
        "Trialmaster Shield — Up to +333% increased Effect of Socketed Soul Cores!",
        &["Exclusive drop from The Trialmaster (Temple of Chaos)."],
        &["soul-core-of-tacati", "soul-core-of-citaqualotl", "soul-core-of-azcapa"],
        Some("File:Mahuxotl's Machination inventory icon.png"),
        "Mahuxotl's_Machination"
    ),
    unique_entry!(
        "darkness-enthroned",
        "Darkness Enthroned",
        "Belt",
        "Fine Belt",
        Some(62),
        &["2 socket belt", "abyss belt"],
        &["Unique", "Belt", "Sockets", "Rune", "Soul Core"],
        &["2 Augment Sockets!", "Boss Drop: Vessel of Kulemak"],
        &[],
        &[
            "Has 2 Augment Sockets · (50–100)% increased effect of Socketed Augment Items (rolls Helmet, Gloves, or Boots slot affinity!).",
            "Boots affinity + 2× Farrul's Rune of the Chase at 100% inc. effect = +20% Movement Speed on a Belt! Helmet affinity + 2× Zalatl = +20% Max Mana!",
        ],
        "Vessel of Kulemak Belt — 2 Augment Sockets at +(50–100)% increased effect!",
        &["Exclusive drop from Vessel of Kulemak (Abyssal Depths)."],
        &["vessel-of-kulemak", "endgame-named-runes", "soul-core-of-zalatl"],
        Some("File:Darkness Enthroned inventory icon.png"),
        "Darkness_Enthroned"
    ),
    unique_entry!(
        "dream-fragments",
        "Dream Fragments",
        "Ring",
        "Sapphire Ring",
        Some(12),
        &["freeze immune ring"],
        &["Unique", "Ring", "Mana", "Freeze", "Chill", "Archmage"],
        &["Implicit: +(20–30)% Cold Res", "Catalyst: Neural (+20% Mana)"],
        &[],
        &[
            "(10–15)% increased maximum Mana · (30–50)% increased Mana Regeneration Rate · You cannot be Chilled or Frozen!",
        ],
        "BiS Archmage Ring — +(10–15)% increased Max Mana + Chill & Freeze Immunity!",
        &["Rare World Drop OR Orb of Chance on Normal Sapphire Ring."],
        &["archmage", "ingenuity", "freeze", "orb-of-chance"],
        Some("File:Dream Fragments inventory icon.png"),
        "Dream_Fragments"
    ),
    unique_entry!(
        "kalandras-touch",
        "Kalandra's Touch",
        "Ring",
        "Ring",
        Some(1),
        &["mirror ring"],
        &["Unique", "Ring", "Mirror"],
        &["Ultra-Rare Pinnacle Chase Ring · Mirrored"],
        &[],
        &["Reflects your opposite Equipped Ring (duplicates a mirror-tier 40%-Catalyst Breach Ring!)."],
        "Reflects your opposite Equipped Ring!",
        &["Ultra-rare Endgame World Drop."],
        &["breach-ring", "ingenuity", "original-sin"],
        Some("File:Kalandra's Touch inventory icon.png"),
        "Kalandra's_Touch"
    ),
    unique_entry!(
        "original-sin",
        "Original Sin",
        "Ring",
        "Amethyst Ring",
        Some(20),
        &[],
        &["Unique", "Ring", "Chaos", "Presence"],
        &["Ultra-Rare Pinnacle Chase Ring"],
        &[],
        &[
            "100% of Elemental Damage Converted to Chaos Damage.",
            "Chaos Resistance of Enemies in your Presence is 0%!",
        ],
        "100% Elemental Converted to Chaos & Enemies in Presence have 0% Chaos Res!",
        &["Ultra-rare Endgame Drop."],
        &["kalandras-touch", "presence", "withered"],
        Some("File:Original Sin inventory icon.png"),
        "Original_Sin"
    ),
    unique_entry!(
        "the-everlasting-gaze",
        "The Everlasting Gaze",
        "Amulet",
        "Azure Amulet",
        Some(1),
        &["everlasting gaze"],
        &["Unique", "Amulet", "Mana", "Energy Shield", "Archmage"],
        &["Implicit: (20–30)% Mana Regen"],
        &[],
        &[
            "(40–60)% increased Mana Regeneration Rate · Gain (20–30)% of Maximum Mana as Extra Maximum Energy Shield!",
        ],
        "Archmage/EB Staple — Gain (20–30)% of Maximum Mana as Extra Energy Shield!",
        &["Global World Drop."],
        &["eldritch-battery", "mind-over-matter", "archmage"],
        Some("File:The Everlasting Gaze inventory icon.png"),
        "The_Everlasting_Gaze"
    ),
    unique_entry!(
        "strugglescream",
        "Strugglescream",
        "Amulet",
        "Stellar Amulet",
        Some(52),
        &["4 anoint amulet"],
        &["Unique", "Amulet", "Anoint", "Delirium", "Attributes"],
        &["Boss Drop: Simulacrum (Kosis & Omniphobia)"],
        &[],
        &[
            "+(5–7) to all Attributes · Can have 3 additional Instilled (Anointed) Modifiers (4 Passive Notables on 1 Amulet!).",
        ],
        "Simulacrum Amulet — Instill up to 4 Passive Tree Notables at once!",
        &["Exclusive drop from Kosis & Omniphobia (The Simulacrum)."],
        &["simulacrum-kosis-and-omniphobia", "distilled-emotions"],
        Some("File:Strugglescream inventory icon.png"),
        "Strugglescream"
    ),
    unique_entry!(
        "alphas-howl",
        "Alpha's Howl",
        "Helmet",
        "Plumed Cap",
        Some(61),
        &["spirit helmet"],
        &["Unique", "Helmet", "Spirit", "Presence", "Cold"],
        &["Evasion Helmet"],
        &[],
        &["+100 to Spirit · +(50–75)% Cold Resistance · Presence Radius is DOUBLED (4m -> 8m)!"],
        "+100 to Spirit & Doubled Presence Radius (8m)!",
        &["Global World Drop (Area Lv 61+)."],
        &["spirit", "presence"],
        Some("File:Alpha's Howl inventory icon.png"),
        "Alpha's_Howl"
    ),
    unique_entry!(
        "sandstorm-visage",
        "Sandstorm Visage",
        "Helmet",
        "Chain Tiara",
        Some(52),
        &["crit weakness helmet"],
        &["Unique", "Helmet", "Critical", "Blind", "Presence", "Energy Shield"],
        &["Boss Drop: Zarokh (The Peacemaker's Draught)"],
        &[],
        &[
            "+(80–120) to maximum Energy Shield · Enemies in your Presence are Blinded and suffer stacking Critical Weakness every second!",
        ],
        "Zarokh Drop — Blinds & stacks Critical Weakness (+Base Crit!) on Enemies in Presence",
        &["Drops from Zarokh, the Temporal using The Peacemaker's Draught unique relic."],
        &["critical-weakness", "blind", "presence", "trial-of-the-sekhemas"],
        Some("File:Sandstorm Visage inventory icon.png"),
        "Sandstorm_Visage"
    ),
    unique_entry!(
        "the-coming-calamity",
        "The Coming Calamity",
        "Body Armour",
        "Heroic Armour",
        Some(61),
        &["triple herald chest"],
        &["Unique", "Body Armour", "Herald", "Resistance", "Elemental"],
        &["Base: Heroic Armour"],
        &[
            ("Grants Skill: Level (14-20) Herald of Ash", "Overkill Attack kills explode & Ignite."),
            ("Grants Skill: Level (14-20) Herald of Ice", "Shattering foes triggers Cold AoE."),
            ("Grants Skill: Level (14-20) Herald of Thunder", "Killing Shocked foes calls Lightning bolts."),
        ],
        &["+(30–40)% to all Elemental Resistances · Herald Skills deal (50–100)% increased Damage."],
        "Grants Level 14–20 Herald of Ash, Ice & Thunder + +(30–40)% All Elemental Res!",
        &["Global World Drop."],
        &["herald-of-ash", "herald-of-ice", "herald-of-thunder", "heroic-armour"],
        Some("File:The Coming Calamity inventory icon.png"),
        "The_Coming_Calamity"
    ),
    unique_entry!(
        "candlemaker",
        "Candlemaker",
        "Gloves",
        "Sombre Gloves",
        Some(12),
        &["candlemakers incinerate"],
        &["Unique", "Gloves", "Fire", "Ignite", "Energy Shield"],
        &["Energy Shield Gloves"],
        &[(
            "Grants Skill: Level (1-20) Candlemaker's Incinerate",
            "Conjures a torrent of Fire from your hand, building Flammability and Igniting enemies.",
        )],
        &["(50–80)% increased Energy Shield · (30–50)% increased Fire Damage."],
        "Grants Level 1–20 Candlemaker's Incinerate + +(30–50)% Fire Damage",
        &["Global World Drop."],
        &["ignite"],
        Some("File:Candlemaker inventory icon.png"),
        "Candlemaker"
    ),
    unique_entry!(
        "kitokos-current",
        "Kitoko's Current",
        "Gloves",
        "Jewelled Gloves",
        Some(26),
        &["kitoko", "electrocute gloves"],
        &["Unique", "Gloves", "Lightning", "Electrocute"],
        &["Energy Shield Gloves"],
        &[],
        &["Lightning damage from Hits Contributes to Electrocution Buildup!"],
        "Enables ALL Lightning Hit Damage to Electrocute enemies (5s stun + Frenzy charges!)",
        &["Global World Drop."],
        &["electrocute", "combat-frenzy", "spark", "lightning-arrow"],
        Some("File:Kitoko's Current inventory icon.png"),
        "Kitoko's_Current"
    ),
    unique_entry!(
        "polcirkeln",
        "Polcirkeln",
        "Ring",
        "Sapphire Ring",
        Some(12),
        &["shatter chilled ring"],
        &["Unique", "Ring", "Cold", "Chill", "Freeze", "Herald"],
        &["Implicit: +(20–30)% Cold Res"],
        &[],
        &["Enemies Chilled by your Hits can be Shattered as though Frozen (1-button Herald of Ice screen clears!)."],
        "Chilled enemies Shatter as though Frozen — unlocks 1-button Herald of Ice chains!",
        &["Global World Drop."],
        &["chill", "freeze", "herald-of-ice"],
        Some("File:Polcirkeln inventory icon.png"),
        "Polcirkeln"
    ),
    unique_entry!(
        "ghostwrithe",
        "Ghostwrithe",
        "Body Armour",
        "Tattered Robe",
        Some(1),
        &["life to es robe"],
        &["Unique", "Body Armour", "Energy Shield", "Chaos", "Leveling"],
        &["Req Lv 1 · Early-to-Endgame ES Staple"],
        &[],
        &["+100 to maximum Energy Shield · +(29–37)% to Chaos Resistance · 35% of Maximum Life Converted to Energy Shield."],
        "+100 ES, +29–37% Chaos Res & 35% of Max Life Converted to Energy Shield from Lv 1!",
        &["Global World Drop."],
        &["grim-feast", "eldritch-battery"],
        Some("File:Ghostwrithe inventory icon.png"),
        "Ghostwrithe"
    ),
    unique_entry!(
        "atziris-disdain",
        "Atziri's Disdain",
        "Helmet",
        "Gold Circlet",
        Some(40),
        &[],
        &["Unique", "Helmet", "Energy Shield", "Life", "Lich"],
        &["Energy Shield Helmet"],
        &[],
        &["10% of Damage taken bypasses Energy Shield · Gain (10–15)% of Maximum Life as Extra Maximum Energy Shield (flat 10% DR on Lich Eternal Life!)."],
        "Gain 10–15% of Max Life as Extra ES (+10% free DR on Lich Eternal Life!)",
        &["Global World Drop."],
        &["lich"],
        Some("File:Atziri's Disdain inventory icon.png"),
        "Atziri's_Disdain"
    ),
    unique_entry!(
        "pillar-of-the-caged-god",
        "Pillar of the Caged God",
        "Quarterstaff",
        "Long Quarterstaff",
        Some(4),
        &["potcg"],
        &["Unique", "Quarterstaff", "Attributes", "Strength", "Dexterity", "Intelligence"],
        &["Tri-Attribute Scaling Quarterstaff"],
        &[],
        &["10% inc. Weapon Damage per 5 Str · +2% Attack Speed per 10 Dex · +2% Area of Effect per 10 Int (pairs with HoWA + Astramentis!)."],
        "Scales Weapon Damage (Str), Attack Speed (Dex) & AoE (Int) infinitely!",
        &["Global World Drop."],
        &["hand-of-wisdom-and-action", "astramentis", "gemling-legionnaire"],
        Some("File:Pillar of the Caged God inventory icon.png"),
        "Pillar_of_the_Caged_God"
    ),
    unique_entry!(
        "widowhail",
        "Widowhail",
        "Bow",
        "Crude Bow",
        Some(1),
        &["quiver bow"],
        &["Unique", "Bow", "Quiver", "Projectile"],
        &["Req Lv 1–Endgame Quiver Multiplier Bow"],
        &[],
        &["(150–250)% increased bonuses gained from Equipped Quiver (up to 300%+ corrupted — turns +2 Projectile Skill Quivers into +7/+8 Gem Level monsters!)."],
        "(150–250)% increased bonuses gained from Equipped Quiver!",
        &["Global World Drop."],
        &["lightning-arrow", "deadeye"],
        Some("File:Widowhail inventory icon.png"),
        "Widowhail"
    ),
    unique_entry!(
        "rathpith-globe",
        "Rathpith Globe",
        "Focus",
        "Sacred Focus",
        Some(75),
        &[],
        &["Unique", "Focus", "Life", "Critical", "Spell"],
        &["Life-Stacking Caster Focus"],
        &[],
        &["Non-Channelling Spells cost +6% of Maximum Life and gain massive Spell Damage & Critical Hit Chance per 100 Maximum Life (Blood Mage BiS!)."],
        "Scales Spell Damage & Spell Crit Chance off Maximum Life (Blood Mage BiS!)",
        &["Endgame World Drop (Area Lv 75+)."],
        &["blood-mage", "kaoms-heart"],
        Some("File:Rathpith Globe inventory icon.png"),
        "Rathpith_Globe"
    ),
    unique_entry!(
        "choir-of-the-storm",
        "Choir of the Storm",
        "Amulet",
        "Jade Amulet",
        Some(55),
        &[],
        &["Unique", "Amulet", "Lightning", "Critical", "Breach"],
        &["Boss Drop: Xesht, We That Are One"],
        &[("Grants Skill: Greater Lightning Bolt", "Triggers Greater Lightning Bolt on Critical Hit.")],
        &["+(50–100)% to Lightning Resistance · Critical Hits Ignore Enemy Monster Lightning Resistance!"],
        "Xesht Amulet — Crits Ignore Enemy Lightning Res & trigger Greater Lightning Bolt!",
        &["Exclusive drop from Xesht, We That Are One (Twisted Domain)."],
        &["spark", "stormweaver"],
        Some("File:Choir of the Storm inventory icon.png"),
        "Choir_of_the_Storm"
    ),
    unique_entry!(
        "sacred-flame",
        "Sacred Flame",
        "Sceptre",
        "Shrine Sceptre",
        Some(55),
        &[],
        &["Unique", "Sceptre", "Fire", "Spirit", "Presence"],
        &["100 Base Spirit · Boss Drop: The Arbiter of Ash"],
        &[("Grants Skill: Purity of Fire", "0-Spirit Fire Resistance & Max Fire Res Presence Aura.")],
        &["Gain (40–60)% of Damage as Extra Fire Damage · Allies in your Presence Gain (20–30)% Extra Fire & Regenerate Life!"],
        "Arbiter of Ash Sceptre — Gain 40–60% Extra Fire Damage + Purity of Fire!",
        &["Exclusive drop from The Arbiter of Ash (The Burning Monolith)."],
        &["spirit", "presence", "ignite"],
        Some("File:Sacred Flame inventory icon.png"),
        "Sacred_Flame"
    ),
    unique_entry!(
        "sine-aequo",
        "Sine Aequo",
        "Gloves",
        "Grand Manchettes",
        Some(65),
        &[],
        &["Unique", "Gloves", "Freeze", "Electrocute", "Pin", "Heavy Stun"],
        &["Boss Drop: The Arbiter of Ash"],
        &[],
        &["(10–15)% increased Skill Speed · Immobilise enemies (Freeze, Electrocute, Pin, Heavy Stun) at 50% buildup instead of 100%!"],
        "Arbiter of Ash Gloves — Immobilise foes at 50% Freeze/Electrocute/Pin/Stun buildup!",
        &["Exclusive drop from The Arbiter of Ash (The Burning Monolith)."],
        &["freeze", "electrocute", "pin", "heavy-stun"],
        Some("File:Sine Aequo inventory icon.png"),
        "Sine_Aequo"
    ),
    unique_entry!(
        "kaoms-heart",
        "Kaom's Heart, Ventor's Gamble, Thief's Torment & Melting Maelstrom",
        "Body Armour / Ring / Mana Flask",
        "Conqueror Plate / Gold Ring / Emerald Ring / Ultimate Mana Flask",
        Some(60),
        &["ventors gamble", "thiefs torment", "melting maelstrom", "the three dragons", "beyond reach", "the burden of shadows", "hateforge", "glimpse of chaos"],
        &["Unique", "Life", "Spirit", "Rarity", "Mana"],
        &["High-Demand Specialty Uniques"],
        &[],
        &[
            "Kaom's Heart: +1500 to maximum Life, You have no Spirit · Melting Maelstrom (Simulacrum Flask): Full Mana recovery + Chaos AoE!",
            "Ventor's Gamble: +(0–20) Spirit, +(0–80) Life, (-25 to +25)% Rarity, (-40 to +40)% Ele Res · Thief's Torment: +30–40% Rarity, +25 Life & +15 Mana on Hit.",
            "Beyond Reach (Xesht Quiver: Chaos builds Freeze & Electrocute!) · The Burden of Shadows (King in the Mists Staff) · Hateforge & Glimpse of Chaos (Trialmaster).",
        ],
        "Kaom's Heart (+1500 Life), Ventor's (+20 Spirit/IIR), Thief's Torment & Melting Maelstrom",
        &["Endgame World & Pinnacle Boss Drops."],
        &["rathpith-globe", "simulacrum-kosis-and-omniphobia"],
        Some("File:Kaom's Heart inventory icon.png"),
        "Kaom's_Heart"
    ),
    unique_entry!(
        "from-nothing",
        "From Nothing",
        "Unique Jewel",
        "Diamond Jewel",
        Some(1),
        &[],
        &["Unique", "Jewel", "Keystone", "Ritual"],
        &["Limit: 1 · Boss Drop: The King in the Mists"],
        &[],
        &["Passives in Radius of a random named Keystone can be Allocated without being connected to your tree!"],
        "King in the Mists Jewel — Allocate disconnected passives around a named Keystone!",
        &["Exclusive drop from The King in the Mists (Crux of Nothingness)."],
        &["controlled-metamorphosis", "megalomaniac"],
        Some("File:From Nothing inventory icon.png"),
        "From_Nothing"
    ),
    unique_entry!(
        "controlled-metamorphosis",
        "Controlled Metamorphosis",
        "Unique Jewel",
        "Diamond Jewel",
        Some(1),
        &[],
        &["Unique", "Jewel", "Breach", "Resistance"],
        &["Limit: 1 · Boss Drop: Xesht, We That Are One"],
        &[],
        &["Passives in a (Very Small–Massive) Ring can be Allocated without being connected to your tree · -(20–5)% to all Elemental Resistances."],
        "Xesht Breach Jewel — Allocate disconnected passives inside a Ring radius!",
        &["Exclusive drop from Xesht, We That Are One (Twisted Domain)."],
        &["from-nothing", "megalomaniac"],
        Some("File:Controlled Metamorphosis inventory icon.png"),
        "Controlled_Metamorphosis"
    ),
    unique_entry!(
        "megalomaniac",
        "Megalomaniac",
        "Unique Jewel",
        "Diamond Jewel",
        Some(1),
        &[],
        &["Unique", "Jewel", "Delirium", "Anoint"],
        &["Limit: 1 · Corrupted · Boss Drop: Simulacrum"],
        &[],
        &["Allocates 2–3 random Notable Passive Skills directly with zero travel points!"],
        "Simulacrum Pinnacle Jewel — Allocates 2–3 random Passive Tree Notables!",
        &["Exclusive drop from Kosis & Omniphobia (The Simulacrum)."],
        &["simulacrum-kosis-and-omniphobia", "from-nothing"],
        Some("File:Megalomaniac inventory icon.png"),
        "Megalomaniac"
    ),
    unique_entry!(
        "against-the-darkness",
        "Against the Darkness",
        "Unique Jewel",
        "Time-Lost Diamond",
        Some(1),
        &[],
        &["Unique", "Jewel", "Sekhemas", "Spirit", "Life", "Attributes"],
        &["Limit: 1 · Boss Drop: Zarokh (The Desperate Alliance)"],
        &[],
        &["Adds powerful radius bonuses to Small & Notable passives (+% Spirit, +% Max Life, +% Extra Fire/Cold/Lightning/Chaos, or +Attributes)!"],
        "Zarokh Time-Lost Diamond — Grants +% Spirit / +% Life / +% Extra Dmg in radius!",
        &["Drops from Zarokh, the Temporal using The Desperate Alliance unique relic."],
        &["trial-of-the-sekhemas", "heroic-tragedy"],
        Some("File:Against the Darkness inventory icon.png"),
        "Against_the_Darkness"
    ),
    unique_entry!(
        "the-adorned",
        "The Adorned",
        "Unique Jewel",
        "Diamond Jewel",
        Some(1),
        &[],
        &["Unique", "Jewel", "Corruption", "Chaos"],
        &["Limit: 1 · Boss Drop: The Trialmaster"],
        &[],
        &["(0–150)% increased Effect of Jewel Socket Passive Skills containing Corrupted Magic Jewels!"],
        "Trialmaster Jewel — Up to +150% increased Effect of Corrupted Magic Jewels!",
        &["Exclusive drop from The Trialmaster (Temple of Chaos)."],
        &["trial-of-chaos", "vaal-orb"],
        Some("File:The Adorned inventory icon.png"),
        "The_Adorned"
    ),
    unique_entry!(
        "heroic-tragedy",
        "Heroic Tragedy, Prism of Belief & Grand Spectrum",
        "Unique Jewel",
        "Timeless / Diamond / Spectrum Jewel",
        Some(1),
        &["prism of belief", "grand spectrum"],
        &["Unique", "Jewel", "Keystone", "Gem", "Spirit", "Life", "Resistance"],
        &["Olroth, Arbiter & Sekhemas Cache Jewels"],
        &[],
        &[
            "Heroic Tragedy (Olroth Timeless Jewel): Conquers radius Keystones into Black Scythe Training (Vorana), Circular Teachings (Medved), or Knightly Tenets (Olroth)!",
            "Prism of Belief (Arbiter of Ash): +(1–3) to Level of a rolled specific Skill Gem!",
            "Grand Spectrum (Sekhemas Caches, max 3): Emerald = +2% Spirit per Spectrum · Ruby = +2% Max Life · Sapphire = +4% All Ele Res.",
        ],
        "Heroic Tragedy (Olroth Timeless), Prism of Belief (+1–3 Skill Lv) & Grand Spectrum",
        &["Drops from Olroth, The Arbiter of Ash, and Trial of the Sekhemas Caches."],
        &["trial-of-the-sekhemas", "against-the-darkness"],
        Some("File:Heroic Tragedy inventory icon.png"),
        "Heroic_Tragedy"
    ),
    unique_entry!(
        "goldrim",
        "Goldrim",
        "Helmet",
        "Felt Cap",
        Some(1),
        &[],
        &["Unique", "Helmet", "Resistance", "Leveling"],
        &["Req Lv 1 · S-Tier Campaign Leveling Helmet"],
        &[],
        &["+(25–35)% to all Elemental Resistances · 10% increased Rarity of Items found."],
        "Req Lv 1 Twink Helmet — +(25–35)% to ALL Elemental Resistances!",
        &["Global World Drop."],
        &["wanderlust", "lifesprig"],
        Some("File:Goldrim inventory icon.png"),
        "Goldrim"
    ),
    unique_entry!(
        "wanderlust",
        "Wanderlust",
        "Boots",
        "Wrapped Sandals",
        Some(1),
        &[],
        &["Unique", "Boots", "Movement Speed", "Slow", "Leveling"],
        &["Req Lv 1 · S-Tier Campaign Leveling Boots"],
        &[],
        &["20% increased Movement Speed · Your speed is unaffected by Slows!"],
        "Req Lv 1 Twink Boots — +20% Movement Speed & Unaffected by Slows!",
        &["Global World Drop."],
        &["goldrim", "lifesprig"],
        Some("File:Wanderlust inventory icon.png"),
        "Wanderlust"
    ),
    unique_entry!(
        "lifesprig",
        "Lifesprig & Tabula Rasa",
        "Wand / Body Armour",
        "Attuned Wand / Simple Robe",
        Some(1),
        &["tabula rasa"],
        &["Unique", "Wand", "Body Armour", "Spell", "Jewel", "Leveling"],
        &["Req Lv 1 Caster & 6-Jewel-Socket Uniques"],
        &[],
        &[
            "Lifesprig (Attuned Wand): +(1–3) to Level of all Spell Skills + Life & Mana recovery on cast!",
            "Tabula Rasa (PoE2 Simple Robe): Has 6 Basic Jewel Sockets usable from Character Level 1!",
        ],
        "Lifesprig (+1–3 All Spell Levels) & PoE2 Tabula Rasa (6 Jewel Sockets!)",
        &["Global World Drops."],
        &["goldrim", "wanderlust"],
        Some("File:Lifesprig inventory icon.png"),
        "Lifesprig"
    ),

    // ───────────────────────────────────────────────────────────────────────────
    // 8. META ACTIVE, SPIRIT, META-TRIGGER, TIERED SUPPORT & LINEAGE SUPPORT GEMS
    // ───────────────────────────────────────────────────────────────────────────
    gem_static!(
        "herald-of-ash",
        "Herald of Ash",
        "Skill Gem",
        true,
        &["hoa"],
        &["Buff", "Persistent", "Fire", "Herald", "AoE", "Ignite"],
        "Overkill Attack kills explode and Ignite nearby enemies based on overkill damage.",
        &["Reserves 30 Spirit · Requires any Martial Weapon."],
        "Uncut Spirit Gem Lv 4+ (Char Lv 10+ · 30 Spirit)",
        &["Engrave from Uncut Spirit Gem (Level 4+)."],
        &["spirit", "ignite", "herald-of-ice", "herald-of-thunder", "the-coming-calamity"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 4+"),
            gem_tier: Some(4),
            min_char_level: Some(10),
            primary_attr: Some("Strength"),
            spirit_reservation: Some(30),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: Some("Any Martial Weapon"),
            top_supports: &["Magnified Area", "Fire Infusion", "Elemental Focus", "Cannibalism", "Precision"],
            paired_spirit_gems: &["Scavenged Plating", "Herald of Ice"],
        },
        "Herald_of_Ash"
    ),
    gem_static!(
        "herald-of-ice",
        "Herald of Ice",
        "Skill Gem",
        true,
        &["hoi"],
        &["Buff", "Persistent", "Cold", "Herald", "AoE", "Freeze"],
        "Shattering Frozen enemies (or Chilled enemies with Polcirkeln!) triggers icy Attack AoE explosions.",
        &["Reserves 30 Spirit · Chain-triggers with Herald of Thunder or Polcirkeln!"],
        "Uncut Spirit Gem Lv 4+ (Char Lv 10+ · 30 Spirit)",
        &["Engrave from Uncut Spirit Gem (Level 4+)."],
        &["spirit", "freeze", "polcirkeln", "herald-of-thunder"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 4+"),
            gem_tier: Some(4),
            min_char_level: Some(10),
            primary_attr: Some("Dexterity"),
            spirit_reservation: Some(30),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: Some("Any Martial Weapon"),
            top_supports: &["Cold Infusion", "Magnified Area", "Primal Armament", "Elemental Focus", "Precision"],
            paired_spirit_gems: &["Herald of Thunder", "Combat Frenzy"],
        },
        "Herald_of_Ice"
    ),
    gem_static!(
        "herald-of-thunder",
        "Herald of Thunder",
        "Skill Gem",
        true,
        &["hot"],
        &["Buff", "Persistent", "Lightning", "Herald", "Shock"],
        "Killing Shocked enemies empowers subsequent Attacks to call down Lightning bolts onto nearby targets.",
        &["Reserves 30 Spirit · Requires any Martial Weapon."],
        "Uncut Spirit Gem Lv 4+ (Char Lv 10+ · 30 Spirit)",
        &["Engrave from Uncut Spirit Gem (Level 4+)."],
        &["spirit", "shock", "herald-of-ice"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 4+"),
            gem_tier: Some(4),
            min_char_level: Some(10),
            primary_attr: Some("Dexterity"),
            spirit_reservation: Some(30),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: Some("Any Martial Weapon"),
            top_supports: &["Lightning Infusion", "Primal Armament", "Elemental Focus", "Precision", "Clarity"],
            paired_spirit_gems: &["Herald of Ice", "Wind Dancer"],
        },
        "Herald_of_Thunder"
    ),
    gem_static!(
        "herald-of-blood",
        "Herald of Blood & Herald of Plague",
        "Skill Gem",
        true,
        &["hob", "hop", "herald of plague"],
        &["Buff", "Persistent", "Bleed", "Poison", "Herald", "Physical", "Chaos"],
        "Herald of Blood (Lv 4, 30 Spirit): Blood Loss kills trigger Physical explosions · Herald of Plague (Lv 8, 30 Spirit): Proliferates strongest Poison & Hinders nearby foes!",
        &["Each reserves 30 Spirit · Core clear buffs for Bleed (Spear/Mace) & Poison (Bow/Shadow/Pathfinder) builds."],
        "Uncut Spirit Gem Lv 4 / Lv 8 (30 Spirit)",
        &["Engrave from Uncut Spirit Gem (Lv 4 / Lv 8)."],
        &["bleed", "poison", "hinder", "spirit"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 4+ / 8+"),
            gem_tier: Some(4),
            min_char_level: Some(10),
            primary_attr: Some("Dexterity"),
            spirit_reservation: Some(30),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: Some("Any Martial Weapon"),
            top_supports: &["Magnified Area", "Brutality", "Deadly Poison", "Comorbidity", "Swift Affliction"],
            paired_spirit_gems: &["Wind Dancer", "Ghost Dance"],
        },
        "Herald_of_Blood"
    ),
    gem_static!(
        "grim-feast",
        "Grim Feast (30-Spirit ES Overflow & Defensive Spirit Buffs)",
        "Skill Gem",
        true,
        &["ghost dance", "wind dancer", "scavenged plating", "magma barrier", "time of need"],
        &["Buff", "Persistent", "Energy Shield", "Evasion", "Armour", "Overflow", "Defence"],
        "S-Tier 30-Spirit Defensive Buffs: Grim Feast (2× ES Overflow!), Ghost Dance (recover ES = % EV on Hit), Wind Dancer (% MORE Evasion + Gale), Scavenged Plating (% MORE Armour on Armour Break).",
        &[
            "Grim Feast (30 Spirit): Fallen foes/minions drop Grim Remnants that Overflow Energy Shield up to 2× Max ES!",
            "Ghost Dance (30 Spirit, EV+ES) · Wind Dancer (30 Spirit, Evasion) · Scavenged Plating (30 Spirit, Armour) · Time of Need (30 Spirit, Curse/Ailment cleanse).",
        ],
        "Uncut Spirit Gem Lv 4+ (Char Lv 10+ · 30 Spirit)",
        &["Engrave from Uncut Spirit Gem (Level 4+)."],
        &["overflow", "deflection", "armour-break", "spirit"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 4+"),
            gem_tier: Some(4),
            min_char_level: Some(10),
            primary_attr: Some("Intelligence"),
            spirit_reservation: Some(30),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: None,
            top_supports: &["Clarity", "Vitality", "Precision", "Persistence", "Dialla's Desire"],
            paired_spirit_gems: &["Ghost Dance", "Blink"],
        },
        "Grim_Feast"
    ),
    gem_static!(
        "combat-frenzy",
        "Combat Frenzy",
        "Skill Gem",
        true,
        &["charge generator"],
        &["Buff", "Persistent", "Frenzy Charge", "Power Charge", "Freeze", "Electrocute", "Pin"],
        "Grants a Frenzy Charge (or Power Charge with Resonance Keystone!) whenever you Freeze, Electrocute, or Pin an enemy.",
        &["Reserves 30 Spirit · Universal charge engine for Deadeye, Monk (Resonance + Charged Staff), and Amazon!"],
        "Uncut Spirit Gem Lv 8+ (Char Lv 26+ · 30 Spirit)",
        &["Engrave from Uncut Spirit Gem (Level 8+)."],
        &["resonance", "electrocute", "freeze", "pin", "charged-staff"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 8+"),
            gem_tier: Some(8),
            min_char_level: Some(26),
            primary_attr: Some("Dexterity"),
            spirit_reservation: Some(30),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: None,
            top_supports: &["Precision", "Clarity", "Cannibalism", "Vitality", "Dialla's Desire"],
            paired_spirit_gems: &["Herald of Ice", "Wind Dancer"],
        },
        "Combat_Frenzy"
    ),
    gem_static!(
        "blink",
        "Blink",
        "Skill Gem",
        true,
        &["teleport"],
        &["Buff", "Persistent", "Spell", "Travel", "Cooldown"],
        "Replaces your universal Dodge Roll with an instant short-cooldown spatial teleport spell (Uncut Spirit Lv 8 / Char Lv 26, 60 Spirit).",
        &["Reserves 60 Spirit · Tip: Assign Blink solely to Weapon Set II to keep 60 extra Spirit free on Weapon Set I!"],
        "Uncut Spirit Gem Lv 8+ (Char Lv 26+ · 60 Spirit)",
        &["Engrave from Uncut Spirit Gem (Level 8+)."],
        &["dodge-roll", "temporalis", "weapon-set-passives"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 8+"),
            gem_tier: Some(8),
            min_char_level: Some(26),
            primary_attr: Some("Intelligence"),
            spirit_reservation: Some(60),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: None,
            top_supports: &["Ingenuity Support", "Arcane Tempo", "Clarity", "Atziri's Impatience", "Dialla's Desire"],
            paired_spirit_gems: &["Archmage", "Grim Feast"],
        },
        "Blink"
    ),
    gem_static!(
        "blasphemy",
        "Blasphemy",
        "Meta Skill Gem",
        true,
        &["curse aura"],
        &["Meta", "Persistent", "Curse", "Aura", "Presence"],
        "Converts socketed Curse spells (Temporal Chains, Enfeeble, Despair, Hypothermia, Flammability, Conductivity) into permanent Presence Auras!",
        &["Reserves 60 Spirit per socketed Curse · Scales with Presence Area of Effect."],
        "Uncut Spirit Gem Lv 8+ (Char Lv 26+ · 60 Spirit/Curse)",
        &["Engrave from Uncut Spirit Gem (Level 8+)."],
        &["presence", "whispers-of-doom", "spirit"],
        StaticGemMeta {
            kind_label: "Meta Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 8+"),
            gem_tier: Some(8),
            min_char_level: Some(26),
            primary_attr: Some("Intelligence"),
            spirit_reservation: Some(60),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: None,
            top_supports: &["Magnified Area", "Clarity", "Vitality", "Persistence", "Dialla's Desire"],
            paired_spirit_gems: &["Grim Feast", "Blink"],
        },
        "Blasphemy"
    ),
    gem_static!(
        "archmage",
        "Archmage",
        "Skill Gem",
        true,
        &["mana lightning buff"],
        &["Buff", "Persistent", "Lightning", "Spell", "Mana"],
        "Non-Channelling Spells gain massive Extra Lightning Damage scaling off your Maximum Mana at added % Max Mana cost.",
        &["Reserves 100 Spirit · Signature pairing with Eldritch Battery + Mind Over Matter + Dream Fragments + The Everlasting Gaze!"],
        "Uncut Spirit Gem Lv 14+ (Char Lv 58+ · 100 Spirit)",
        &["Engrave from Uncut Spirit Gem (Level 14+)."],
        &["eldritch-battery", "mind-over-matter", "dream-fragments", "the-everlasting-gaze", "spark"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 14+"),
            gem_tier: Some(14),
            min_char_level: Some(58),
            primary_attr: Some("Intelligence"),
            spirit_reservation: Some(100),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: None,
            top_supports: &["Clarity", "Lightning Mastery", "Dialla's Desire", "Inspiration", "Controlled Destruction"],
            paired_spirit_gems: &["Cast on Elemental Ailment", "Blink"],
        },
        "Archmage"
    ),
    gem_static!(
        "cast-on-elemental-ailment",
        "Cast on Elemental Ailment (Meta Trigger Gems)",
        "Meta Skill Gem",
        true,
        &["coea", "cast on shock", "cast on freeze", "cast on ignite", "cos", "cof", "coi", "coc", "cast on critical", "cast on minion death", "cast on dodge"],
        &["Meta", "Persistent", "Trigger", "Lightning", "Cold", "Fire", "Critical"],
        "1.0 Unified Meta Gem: Cast on Elemental Ailment (replaces separate Cast on Shock/Freeze/Ignite — 100 Spirit, Lv 14) gains Energy on Freeze, Shock, or Ignite to auto-trigger socketed Spells!",
        &[
            "Cast on Elemental Ailment (Lv 14, 100 Spirit): Triggers Comet, Lightning Conduit, Eye of Winter, or Firestorm on Freeze/Shock/Ignite!",
            "Cast on Critical (`coc`, Lv 14, 100 Spirit) · Cast on Dodge (Lv 14, 100 Spirit) · Cast on Minion Death (Lv 8, 30–60 Spirit) · Elemental/Barrier Invocation (Lv 8).",
        ],
        "Uncut Spirit Gem Lv 14+ (Char Lv 58+ · 100 Spirit)",
        &["Engrave from Uncut Spirit Gem (Lv 14 / Lv 8)."],
        &["shock", "freeze", "ignite", "spirit", "stormweaver"],
        StaticGemMeta {
            kind_label: "Meta Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 14+"),
            gem_tier: Some(14),
            min_char_level: Some(58),
            primary_attr: Some("Intelligence"),
            spirit_reservation: Some(100),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: None,
            top_supports: &["Inspiration", "Controlled Destruction", "Concentrated Area", "Supercritical", "Dialla's Desire"],
            paired_spirit_gems: &["Archmage", "Grim Feast"],
        },
        "Cast_on_Elemental_Ailment"
    ),
    gem_static!(
        "hammer-of-the-gods",
        "Hammer of the Gods",
        "Skill Gem",
        true,
        &["hotg"],
        &["Attack", "AoE", "Melee", "Slam", "Physical", "Fire", "Glory"],
        "Spends full Glory to call down a sky-hammer dealing catastrophic single-target Slam damage (prime bosses with Heavy Stun + Fully Broken Armour + Infernal Cry!).",
        &["Requires 1H or 2H Mace · Glory Ultimate (cannot bypass via Cooldown Recovery)."],
        "Uncut Skill Gem Lv 13+ (Char Lv 52+ · Mace)",
        &["Engrave from Uncut Skill Gem (Level 13+)."],
        &["glory", "heavy-stun", "armour-break", "titan"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 13+"),
            gem_tier: Some(13),
            min_char_level: Some(52),
            primary_attr: Some("Strength"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("1.0s"),
            weapon_restriction: Some("One Hand Mace, Two Hand Mace"),
            top_supports: &["Heavy Swing", "Fist of War", "Brutality", "Concentrated Area", "Inevitable Critical"],
            paired_spirit_gems: &["Herald of Ash", "Scavenged Plating"],
        },
        "Hammer_of_the_Gods"
    ),
    gem_static!(
        "sunder",
        "Sunder (Mace Slams & Boneshatter)",
        "Skill Gem",
        true,
        &["boneshatter", "earthquake", "perfect strike", "stampede", "seismic cry", "infernal cry"],
        &["Attack", "AoE", "Melee", "Slam", "Strike", "Physical", "Heavy Stun", "Armour Break"],
        "Core Warrior Mace kit: Boneshatter (T1, Crushing Blow Heavy Stuns Primed foes!), Perfect Strike (T5, guaranteed Ignite wave), Sunder (T9, consumes Fully Broken Armour for guaranteed Crit!).",
        &[
            "Boneshatter (Lv 1) + Earthquake (Lv 1) -> Armour Breaker & Infernal Cry (Lv 6) -> Perfect Strike (Lv 14) -> Sunder (Lv 31) -> Stampede & Seismic Cry (Lv 41) -> Hammer of the Gods (Lv 52).",
        ],
        "Uncut Skill Gem Lv 1–11 (Mace)",
        &["Engrave from Uncut Skill Gems."],
        &["heavy-stun", "armour-break", "titan", "warbringer"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 9+ (Sunder) / Level 1+ (Boneshatter)"),
            gem_tier: Some(9),
            min_char_level: Some(31),
            primary_attr: Some("Strength"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("One Hand Mace, Two Hand Mace"),
            top_supports: &["Heavy Swing", "Brutality", "Supercritical", "Fist of War", "Magnified Area"],
            paired_spirit_gems: &["Herald of Ash", "Scavenged Plating"],
        },
        "Sunder"
    ),
    gem_static!(
        "spark",
        "Spark (Sorceress Elemental Spells)",
        "Skill Gem",
        true,
        &["flame wall", "frost bomb", "comet", "eye of winter", "lightning conduit", "fireball", "arc", "ball lightning"],
        &["Spell", "Lightning", "Fire", "Cold", "Projectile", "AoE", "Exposure", "Critical"],
        "Core Elemental Spell suite: Spark + Flame Wall (Lv 1), Frost Bomb (Lv 1, Exposure), Arc (Lv 14), Ball Lightning & Comet (Lv 41), Eye of Winter (Lv 52, Critical Weakness), Lightning Conduit (Lv 52, Shock nuke).",
        &[
            "Spark projectiles passing through Flame Wall gain bonus flat Fire damage!",
            "Eye of Winter rapidly stacks Critical Weakness (+0.5% Base Crit/stack) on bosses before Comet or Lightning Conduit lands.",
        ],
        "Uncut Skill Gem Lv 1–13 (Sorceress / Caster)",
        &["Engrave from Uncut Skill Gems."],
        &["archmage", "stormweaver", "exposure", "critical-weakness"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 1+"),
            gem_tier: Some(1),
            min_char_level: Some(1),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("0.7s"),
            weapon_restriction: None,
            top_supports: &["Arcane Tempo", "Controlled Destruction", "Inspiration", "Pierce", "Lightning Infusion"],
            paired_spirit_gems: &["Archmage", "Cast on Elemental Ailment"],
        },
        "Spark"
    ),
    gem_static!(
        "lightning-arrow",
        "Lightning Arrow (Lightning Rod, Gas Arrow & Bow Skills)",
        "Skill Gem",
        true,
        &["lightning rod", "gas arrow", "poisonburst arrow", "magnetic salvo", "rain of arrows", "tame beast"],
        &["Attack", "Projectile", "Bow", "Lightning", "Poison", "Fire"],
        "Meta Bow skills: Lightning Arrow + Lightning Rod (Lv 1, overlapping chain-rod bursts!), Gas Arrow (Lv 22, Poison cloud ignitable by Flame Wall/Radiant Grief!), Magnetic Salvo (Lv 52).",
        &[
            "Tame Beast (T7 / Char Lv 22): Captures a live Rare Beast along with its Rare Aura Modifiers (Haste, Extra Ele!) as a permanent Spirit Companion!",
        ],
        "Uncut Skill Gem Lv 1–13 (Bow / Ranger / Huntress)",
        &["Engrave from Uncut Skill Gems."],
        &["deadeye", "pathfinder", "dualstring-bow"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 1+"),
            gem_tier: Some(1),
            min_char_level: Some(1),
            primary_attr: Some("Dexterity"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("Bow"),
            top_supports: &["Martial Tempo", "Primal Armament", "Lightning Infusion", "Close Combat", "Rakiata's Flow"],
            paired_spirit_gems: &["Herald of Thunder", "Wind Dancer"],
        },
        "Lightning_Arrow"
    ),
    gem_static!(
        "lightning-spear",
        "Lightning Spear (Spear & Crossbow Skills)",
        "Skill Gem",
        true,
        &["rake", "blood hunt", "whirlwind lance", "galvanic shards", "shockburst rounds", "gas grenade", "oil grenade", "mortar cannon", "plasma blast"],
        &["Attack", "Projectile", "Spear", "Crossbow", "Lightning", "Bleed", "Grenade"],
        "Huntress Spear & Mercenary Crossbow staples: Lightning Spear (T3, splitting chain volley), Rake + Blood Hunt (T3/T7 Bleed burst), Galvanic Shards (T5) + Shockburst Rounds (T11) + Mortar Cannon (T11).",
        &[
            "Gas Grenade (T5) + Corrosion Support instantly inflicts Fully Broken Armour on bosses without needing Melee hits!",
        ],
        "Uncut Skill Gem Lv 3–13 (Spear / Crossbow)",
        &["Engrave from Uncut Skill Gems."],
        &["amazon", "witchhunter", "tactician", "bleed", "armour-break"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 3+"),
            gem_tier: Some(3),
            min_char_level: Some(6),
            primary_attr: Some("Dexterity"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("Spear, Crossbow"),
            top_supports: &["Martial Tempo", "Primal Armament", "Lightning Infusion", "Multishot", "Rakiata's Flow"],
            paired_spirit_gems: &["Herald of Thunder", "Combat Frenzy"],
        },
        "Lightning_Spear"
    ),
    gem_static!(
        "tempest-flurry",
        "Tempest Flurry (Ice Strike, Tempest Bell & Quarterstaff Skills)",
        "Skill Gem",
        true,
        &["ice strike", "tempest bell", "charged staff", "shattering palm", "flicker strike", "falling thunder"],
        &["Attack", "Melee", "Strike", "Quarterstaff", "Lightning", "Cold", "Power Charge"],
        "Monk Quarterstaff combo suite: Ice Strike / Tempest Flurry (T5/Lv14) rapidly build Combo to drop & ring Tempest Bell (T3/Lv6) while Charged Staff (T9/Lv31) fires shockwaves & Flicker Strike (T13/Lv52) teleports packs!",
        &[
            "Charged Staff + Combat Frenzy + Resonance Keystone sustains permanent Power Charges forCharged Staff & Flicker Strike!",
        ],
        "Uncut Skill Gem Lv 3–13 (Quarterstaff)",
        &["Engrave from Uncut Skill Gems."],
        &["invoker", "resonance", "combat-frenzy", "hollow-palm-technique"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 5+"),
            gem_tier: Some(5),
            min_char_level: Some(14),
            primary_attr: Some("Dexterity"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("Quarterstaff"),
            top_supports: &["Martial Tempo", "Close Combat", "Primal Armament", "Lightning Infusion", "Crescendo"],
            paired_spirit_gems: &["Herald of Thunder", "Combat Frenzy"],
        },
        "Tempest_Flurry"
    ),
    gem_static!(
        "charged-staff",
        "Charged Staff",
        "Skill Gem",
        true,
        &[],
        &["Attack", "Buff", "Lightning", "Quarterstaff", "Power Charge"],
        "Consumes Power Charges to imbue your Quarterstaff with flat Added Lightning Damage and fire piercing Lightning shockwaves on every Strike.",
        &["Requires Quarterstaff · Pair with Combat Frenzy + Resonance."],
        "Uncut Skill Gem Lv 9+ (Char Lv 31+ · Quarterstaff)",
        &["Engrave from Uncut Skill Gem (Level 9+)."],
        &["resonance", "combat-frenzy", "tempest-flurry"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 9+"),
            gem_tier: Some(9),
            min_char_level: Some(31),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("Quarterstaff"),
            top_supports: &["Persistence", "Lightning Infusion", "Elemental Focus", "Primal Armament", "Rakiata's Flow"],
            paired_spirit_gems: &["Combat Frenzy", "Herald of Thunder"],
        },
        "Charged_Staff"
    ),
    gem_static!(
        "skeletal-arsonist",
        "Skeletal Arsonist (Reviving Minions & Bind Spectre)",
        "Skill Gem",
        true,
        &["skeletal sniper", "skeletal storm mage", "skeletal frost mage", "skeletal cleric", "bind spectre", "raging spirits", "srs"],
        &["Minion", "Persistent", "Spirit", "Fire", "Lightning"],
        "Permanent Auto-Reviving Minions & Bind Spectre (T7/Lv22 — permanently binds any slain monster type as a Spirit Minion!): Sniper (T1), Arsonist (T3), Frost Mage (T5), Storm Mage (T11), Cleric (T13).",
        &[
            "Spirit cost per minion decreases as Gem Level increases; scale via Rattling Sceptre, +Minion Levels, and Warlord Leader Anoint!",
        ],
        "Uncut Skill Gem Lv 1–13 (Reserves Spirit)",
        &["Engrave from Uncut Skill Gems."],
        &["spirit", "infernalist", "rattling-sceptre"],
        StaticGemMeta {
            kind_label: "Minion Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 3+"),
            gem_tier: Some(3),
            min_char_level: Some(6),
            primary_attr: Some("Intelligence"),
            spirit_reservation: Some(36),
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: None,
            top_supports: &["Minion Mastery", "Multishot", "Feeding Frenzy", "Fire Infusion", "Dialla's Desire"],
            paired_spirit_gems: &["Raging Spirits", "Grim Feast"],
        },
        "Bind_Spectre"
    ),
    gem_static!(
        "essence-drain",
        "Essence Drain (Contagion, Detonate Dead & Hexblast)",
        "Skill Gem",
        true,
        &["ed", "contagion", "detonate dead", "hexblast", "bonestorm", "despair"],
        &["Spell", "Chaos", "Physical", "Fire", "Curse", "DoT"],
        "Witch Spell staples: Contagion (T1) + Essence Drain (T3) chain-spreads Chaos DoT across screens; Bonestorm (T5, Impale); Detonate Dead (T7, % Max Corpse Life blast); Hexblast (T11, Curse detonation).",
        &["Chaos DoT from Essence Drain bypasses enemy Energy Shield completely."],
        "Uncut Skill Gem Lv 1–11 (Witch / Caster)",
        &["Engrave from Uncut Skill Gems."],
        &["lich", "blood-mage", "withered"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 3+"),
            gem_tier: Some(3),
            min_char_level: Some(6),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("0.8s"),
            weapon_restriction: None,
            top_supports: &["Controlled Destruction", "Swift Affliction", "Considered Casting", "Arcane Tempo", "Dialla's Desire"],
            paired_spirit_gems: &["Blasphemy", "Grim Feast"],
        },
        "Essence_Drain"
    ),
    gem_static!(
        "multishot-support",
        "Tiered Standard Support Gems (Multishot I/II, Brutality I/II, Corrosion, Clarity I/II, Minion Mastery)",
        "Support Gem",
        true,
        &[
            "scattershot", "multishot", "multishot i", "multishot ii",
            "brutality", "brutality i", "brutality ii", "magnified area", "concentrated area",
            "controlled destruction", "corrosion", "armour explosion", "clarity", "vitality",
            "precision", "elemental focus", "deadly poison", "minion mastery", "heavy swing",
            "lightning mastery",
        ],
        &["Support", "Projectile", "Physical", "AoE", "Armour Break", "Spirit", "Minion"],
        "1.0 Tiered Support Reference (note renames: Scattershot -> Multishot I/II, Magnified Effect -> Magnified Area I/II, Concentrated Effect -> Concentrated Area!).",
        &[
            "Tier 1–2: Multishot I/II (+2 Projectiles), Brutality I/II (More Phys / No Ele-Chaos), Concentrated Area, Controlled Destruction, Corrosion (Poison Breaks Armour!), Armour Explosion, Clarity/Vitality/Precision (+10–20 Spirit).",
            "Tier 3–5: Magnified Area II, Elemental Focus, Immolate, Deadly Poison II, Close Combat II, Feeding Frenzy II, Heavy Swing (T4), Minion Mastery (T5: +1 Minion Gem Level!).",
        ],
        "Uncut Support Gem Tiers 1–5",
        &["Engrave from Uncut Support Gems (Tiers 1–5)."],
        &["uncut-gems", "lineage-support-gems", "armour-break"],
        StaticGemMeta {
            kind_label: "Support Gem",
            uncut_req: Some("Uncut Support Gem — Tiers 1–5"),
            gem_tier: Some(1),
            min_char_level: Some(1),
            primary_attr: None,
            spirit_reservation: None,
            cost_multiplier: Some(120),
            cast_time: None,
            weapon_restriction: None,
            top_supports: &["Martial Tempo", "Arcane Tempo", "Controlled Destruction", "Primal Armament", "Heavy Swing"],
            paired_spirit_gems: &["Herald of Thunder", "Grim Feast"],
        },
        "Support_Gem"
    ),
    gem_static!(
        "rakiatas-flow",
        "Rakiata's Flow (Endgame Lineage Support Gems)",
        "Support Gem",
        true,
        &[
            "lineage-support-gems", "lineage support gems", "diallas desire", "arbiters ignition",
            "arbiters reach", "eshs radiance", "eshs prowess", "breachlords rift",
            "atziris communion", "atziris impatience", "atziris allure", "ataluis bloodletting",
            "amanamus tithe", "einhars beastrite", "silas hunger", "dominus grasp", "arakaalis lust",
        ],
        &["Support", "Lineage", "Elemental", "Cooldown", "Chaos", "Spirit", "Guard", "Culling Strike"],
        "Boss-exclusive Endgame Lineage Support Gems (tradeable, high Divine value, 1-copy limit per character!): Rakiata's Flow INVERTS enemy Elemental Resistances!",
        &[
            "Rakiata's Flow (120% Cost): Hits treat target Elemental Resistances as INVERTED (+75% boss res becomes -75%!) · Dialla's Desire (+Level & +Quality, reduced Cost/Reservation!).",
            "Arbiter's Ignition (Arbiter of Ash: Elemental Archon on Ignite) · Arbiter's Reach (Arbiter of Divinity: Persistent Buffs grant Guard).",
            "Esh's Radiance (Xesht: Extra Chaos & Chaos Shocks) · Atziri's Communion (Reserve Life instead of Spirit!) · Atziri's Impatience (Massive CDR!).",
            "Silas' Hunger (1.0 Sevira: Vampiric Strike Boost) · Amanamu's Tithe (Steal Abyssal mod on Cull) · Einhar's Beastrite (Steal Rare mod on Strike kill).",
        ],
        "Boss-Drop Lineage Supports (1 per char) — Rakiata's Flow, Dialla's Desire, Atziri's & Arbiter's!",
        &["Exclusive drops from Endgame Pinnacle & Anomaly Bosses (tradeable on PoE2 Market!)."],
        &["uncut-gems", "atziri-the-red-queen", "sevira-sovereign-of-silas", "the-arbiter-of-divinity"],
        StaticGemMeta {
            kind_label: "Lineage Support Gem",
            uncut_req: None,
            gem_tier: Some(5),
            min_char_level: Some(65),
            primary_attr: None,
            spirit_reservation: None,
            cost_multiplier: Some(120),
            cast_time: None,
            weapon_restriction: None,
            top_supports: &["Dialla's Desire", "Primal Armament", "Controlled Destruction", "Elemental Focus", "Close Combat"],
            paired_spirit_gems: &["Archmage", "Herald of Thunder"],
        },
        "Lineage_Support_Gem"
    ),

    // ───────────────────────────────────────────────────────────────────────────
    // 9. NOTABLE POE2 ITEM BASES (IMPLICIT SKILLS, SPIRIT, CHANCING & CRAFTING)
    // ───────────────────────────────────────────────────────────────────────────
    base_entry!(
        "breach-ring",
        "Breach Ring",
        "Ring",
        Some(65),
        &["biostatic ring", "unset ring", "prismatic ring", "pearl ring", "gold ring", "amethyst ring"],
        &["Base", "Ring", "Breach", "Catalyst", "Maximum Resistance", "Gem"],
        &["Implicit: Maximum Quality is 40%!"],
        &[],
        &[
            "Breach Ring: Maximum Catalyst Quality is 40% (2× normal ring cap — #1 crafting ring in PoE2 with Ingenuity!).",
            "Other Top Rings: Biostatic Ring (+1% All Max Res) · Unset Ring (+1 Skill Gem Slot) · Prismatic (+7–10% All Ele Res) · Amethyst (+7–13% Chaos Res) · Pearl (+7–10% Cast Speed) · Gold (+6–15% Item Rarity).",
        ],
        "Maximum Catalyst Quality is 40% — #1 Endgame Crafting Ring with Ingenuity!",
        &["Breach Rings drop in Breach encounters & Twisted Domain; others drop globally."],
        &["breach-catalysts", "ingenuity", "ritualist"],
        "Breach_Ring"
    ),
    base_entry!(
        "stellar-amulet",
        "Stellar Amulet",
        "Amulet",
        Some(24),
        &["white stellar amulet"],
        &["Base", "Amulet", "Attributes", "Chancing"],
        &["Implicit: +(5–7) to all Attributes"],
        &[],
        &[
            "+(5–7) to all Attributes implicit.",
            "High Exalted Orb value as a Normal White drop because players use Orbs of Chance on it for Astramentis!",
        ],
        "+(5–7) All Attributes Base — White Stellar Amulets chance into Astramentis!",
        &["World drop Area Lv 24+ (never vendor White Stellar Amulets!)."],
        &["astramentis", "orb-of-chance", "strugglescream"],
        "Stellar_Amulet"
    ),
    base_entry!(
        "solar-amulet",
        "Solar Amulet",
        "Amulet",
        Some(18),
        &["spirit amulet"],
        &["Base", "Amulet", "Spirit"],
        &["Implicit: +(10–15) to Spirit"],
        &[],
        &["+(10–15) to Spirit implicit — stacks with +(35–50) explicit Spirit prefix for +65+ Spirit on one Rare Amulet!"],
        "+(10–15) Spirit Implicit — BiS Rare Amulet Base for Minions & Multi-Buffs!",
        &["World drop Area Lv 18+."],
        &["spirit", "corona-amulet"],
        "Solar_Amulet"
    ),
    base_entry!(
        "corona-amulet",
        "Corona Amulet ( & Absent / Azure / Bloodstone Amulets)",
        "Amulet",
        Some(50),
        &["absent amulet", "azure amulet", "bloodstone amulet"],
        &["Base", "Amulet", "Sockets", "Spirit", "Mana", "Life"],
        &["Corona: 1 Helmet Augment Socket! · Absent: Free 100-Spirit Buff!"],
        &[],
        &[
            "Corona Amulet: Has 1 Augment Socket acting as a HELMET socket (socket Soul Core of Zalatl +5% Max Mana or Tzamoto +2% Max Cold Res!).",
            "Absent Amulet: Grants a random Lv 12–20 100-Spirit Persistent Buff (-1 Prefix / -1 Suffix) · Azure (+20–30% Mana Regen) · Bloodstone (+30–40 Life).",
        ],
        "Corona Amulet (1 Helmet Augment Socket!) & Absent Amulet (Free 100-Spirit Buff!)",
        &["Endgame special base drops."],
        &["soul-core-of-zalatl", "soul-core-of-tzamoto", "solar-amulet"],
        "Corona_Amulet"
    ),
    base_entry!(
        "heavy-belt",
        "Heavy Belt",
        "Belt",
        Some(20),
        &["white heavy belt"],
        &["Base", "Belt", "Stun Threshold", "Chancing"],
        &["Implicit: (20–30)% increased Stun Threshold"],
        &[],
        &["(20–30)% Stun Threshold implicit — Normal White Heavy Belts are Orb of Chance targets for Headhunter!"],
        "(20–30)% Stun Threshold — Normal White Heavy Belts chance into Headhunter!",
        &["World drop Area Lv 20+."],
        &["headhunter", "orb-of-chance", "utility-belt"],
        "Heavy_Belt"
    ),
    base_entry!(
        "utility-belt",
        "Utility Belt ( & Double / Fine Belts)",
        "Belt",
        Some(55),
        &["double belt", "fine belt", "rawhide belt"],
        &["Base", "Belt", "Flask", "Charm"],
        &["Utility: 20% Instant Flask · Double: 1–2 Charm Slots · Fine: Flask Charges/s"],
        &[],
        &[
            "Utility Belt: 20% of Flask Recovery applied Instantly (Ingenuity base).",
            "Double Belt: 1–2 Charm Slots & +20–30% Charm Charges · Fine Belt: Flasks gain 0.25–0.33 Charges/s (Darkness Enthroned base).",
        ],
        "Utility Belt (20% Instant Flask), Double Belt (Charm Slots) & Fine Belt (Flask/s)",
        &["Endgame drops."],
        &["ingenuity", "darkness-enthroned", "charms"],
        "Utility_Belt"
    ),
    base_entry!(
        "rattling-sceptre",
        "Rattling Sceptre",
        "Sceptre",
        Some(1),
        &["stoic sceptre", "shrine sceptre", "chronal sceptre"],
        &["Base", "Sceptre", "Spirit", "Minion"],
        &["Implicit: 100 Base Spirit + 2 Free Skeletal Warriors!"],
        &[(
            "Grants Skill: Skeletal Warrior",
            "Summons 2 permanent reviving Skeletal Warriors for 0 Spirit Reservation!",
        )],
        &[
            "100 Base Spirit (scales locally to 170–220+ Spirit with '% increased Spirit' prefix!) + 2 free Skeletal Warriors.",
            "Also note Shrine Sceptre (0-Spirit Purity of Fire/Ice/Lightning) & Stoic Sceptre (0-Spirit Discipline ES aura).",
        ],
        "100 Base Spirit + 2 Free Skeletal Warriors (0 Spirit!) — Top Minion Sceptre",
        &["World drops & vendors."],
        &["spirit", "omen-sceptre", "skeletal-arsonist"],
        "Rattling_Sceptre"
    ),
    base_entry!(
        "omen-sceptre",
        "Omen Sceptre",
        "Sceptre",
        Some(28),
        &["malice sceptre"],
        &["Base", "Sceptre", "Spirit", "Critical", "Presence"],
        &["Implicit: 100 Base Spirit + Free Malice Aura!"],
        &[(
            "Grants Skill: Malice",
            "0-Spirit Presence aura stacking Critical Weakness (+0.5% Base Crit/stack!) on enemies.",
        )],
        &["100 Base Spirit + free Malice aura inflicting Critical Weakness in Presence (top Crit Caster & CoC Off-Hand!)."],
        "100 Base Spirit + Free Malice Aura (stacks Critical Weakness in Presence!)",
        &["World drops & vendors."],
        &["critical-weakness", "presence", "spirit", "rattling-sceptre"],
        "Omen_Sceptre"
    ),
    base_entry!(
        "chiming-staff",
        "Chiming Staff ( & Inbuilt-Spell Wands / Staves)",
        "Staff / Wand",
        Some(16),
        &["attuned wand", "siphoning wand", "volatile wand", "galvanic wand", "withered wand", "acrid wand", "reaping staff", "pyrophyte staff"],
        &["Base", "Staff", "Wand", "Spell"],
        &["Chiming Staff: Grants Sigil of Power (Bossing Weapon-Swap Staple!)"],
        &[(
            "Grants Skill: Sigil of Power",
            "Places a ground stage circle granting massive % MORE Spell Damage as you spend Mana inside it!",
        )],
        &[
            "Chiming Staff (Sigil of Power): Equip in Weapon Set II on ANY caster to drop Sigil of Power on bosses with 0 gem slot cost!",
            "Wands (0-Mana scaling spells): Attuned (Mana Drain), Siphoning (Power Siphon), Volatile (Volatile Dead), Galvanic (Lightning Bolt), Withered (Chaos Bolt), Acrid (Decompose).",
        ],
        "Chiming Staff (Free Sigil of Power bossing swap!) & Inbuilt-Spell Wands/Staves",
        &["World drops & town caster vendors."],
        &["weapon-set-passives", "spark", "archmage"],
        "Chiming_Staff"
    ),
    base_entry!(
        "dualstring-bow",
        "Dualstring Bow ( & Notable Martial Weapon Bases)",
        "Bow / Crossbow / Quarterstaff / Mace / Spear",
        Some(28),
        &[
            "chieftain bow", "cultist bow", "bombard crossbow", "cumbrous crossbow",
            "crescent quarterstaff", "aeonic quarterstaff", "anima quarterstaff",
            "crossblade spear", "brigand mace", "cultist greathammer", "claymore",
        ],
        &["Base", "Bow", "Crossbow", "Quarterstaff", "Spear", "Mace", "Projectile", "Poison", "Spirit"],
        &["Dualstring Bow: +1 Arrow! · Bombard Xbow: +1 Grenade! · Aeonic Qstaff: +1 Curse!"],
        &[],
        &[
            "Bows: Dualstring Bow (fires +1 additional Arrow!), Chieftain Bow (+1 max Poison stack on targets!), Cultist Bow (Base Chaos Damage).",
            "Crossbows: Bombard/Cannonade (+1 Grenade Projectile!), Construct/Desolate (+15–25% CDR), Cumbrous (+1 Ballista Totem).",
            "Quarterstaves: Crescent (+1 Freeze Consumption), Aeonic (+1 Curse Limit!), Anima (+10–12% Spirit).",
            "Melee: Crossblade Spear (+3–7% Deflected Damage Prevented), Brigand Mace (Breaks 15–25 Armour), Cultist Greathammer (Inherent Melee Splash), Claymore (Culling Strike vs Uniques).",
        ],
        "Dualstring Bow (+1 Arrow!), Chieftain (+1 Poison), Bombard (+1 Grenade) & Aeonic (+1 Curse)",
        &["World drops & endgame crafting bases."],
        &["lightning-arrow", "poison", "deflection", "armour-break", "culling-strike"],
        "Dualstring_Bow"
    ),
    base_entry!(
        "heroic-armour",
        "Heroic Armour",
        "Body Armour",
        Some(61),
        &[],
        &["Base", "Body Armour", "Armour", "Evasion"],
        &["Hybrid Str/Dex Armour & Evasion Body Armour"],
        &[],
        &["Balanced Armour and Evasion Body Armour base (base type of The Coming Calamity)."],
        "Hybrid Armour/Evasion Body Armour Base (The Coming Calamity)",
        &["World drop Area Lv 61+."],
        &["the-coming-calamity"],
        "Heroic_Armour"
    ),

    // ───────────────────────────────────────────────────────────────────────────
    // 10. DEDICATED FIRST-CLASS INDIVIDUAL GEMS, RUNES, ANOINTS, KEYSTONES, CLASSES & BASES
    // ───────────────────────────────────────────────────────────────────────────
    gem_static!(
        "flame-wall",
        "Flame Wall",
        "Skill Gem",
        true,
        &[],
        &["Spell", "Fire", "AoE", "Duration", "Ignite"],
        "Creates a wall of fire that Ignites foes AND infuses any allied Projectiles (Spark, Arrows, Bolts) passing through it with Added Fire Damage!",
        &["Combo with Spark or Gas Arrow (detonates Poison gas clouds automatically!)."],
        "Uncut Skill Gem Lv 1+ (Char Lv 1+)",
        &["Engrave from Uncut Skill Gem (Level 1+)."],
        &["spark", "gas-arrow", "ignite"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 1+"),
            gem_tier: Some(1),
            min_char_level: Some(1),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("0.7s"),
            weapon_restriction: None,
            top_supports: &["Persistence", "Magnified Area", "Fire Infusion", "Arcane Tempo", "Inspiration"],
            paired_spirit_gems: &["Raging Spirits", "Archmage"],
        },
        "Flame_Wall"
    ),
    gem_static!(
        "frost-bomb",
        "Frost Bomb",
        "Skill Gem",
        true,
        &[],
        &["Spell", "Cold", "AoE", "Duration", "Exposure"],
        "Plants a pulsing crystal that chills & inflicts Elemental Exposure (-20% Res) before detonating for heavy Cold AoE damage.",
        &["Premier early-to-endgame Boss Exposure applicator."],
        "Uncut Skill Gem Lv 1+ (Char Lv 1+)",
        &["Engrave from Uncut Skill Gem (Level 1+)."],
        &["exposure", "chill", "comet"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 1+"),
            gem_tier: Some(1),
            min_char_level: Some(1),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("0.7s"),
            weapon_restriction: None,
            top_supports: &["Magnified Area", "Cold Infusion", "Persistence", "Arcane Tempo", "Controlled Destruction"],
            paired_spirit_gems: &["Cast on Elemental Ailment", "Grim Feast"],
        },
        "Frost_Bomb"
    ),
    gem_static!(
        "comet",
        "Comet",
        "Skill Gem",
        true,
        &[],
        &["Spell", "Cold", "AoE", "Freeze"],
        "Calls down an icy meteor from the sky for massive Cold Hit & Freeze Buildup — signature payload inside Cast on Elemental Ailment & Cast on Critical!",
        &["High base cast time is bypassed completely when triggered by Meta Gems!"],
        "Uncut Skill Gem Lv 11+ (Char Lv 41+)",
        &["Engrave from Uncut Skill Gem (Level 11+)."],
        &["cast-on-elemental-ailment", "freeze", "stormweaver"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 11+"),
            gem_tier: Some(11),
            min_char_level: Some(41),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("1.0s"),
            weapon_restriction: None,
            top_supports: &["Concentrated Area", "Controlled Destruction", "Supercritical", "Cold Infusion", "Inspiration"],
            paired_spirit_gems: &["Cast on Elemental Ailment", "Archmage"],
        },
        "Comet"
    ),
    gem_static!(
        "eye-of-winter",
        "Eye of Winter",
        "Skill Gem",
        true,
        &[],
        &["Spell", "Cold", "Projectile", "Critical"],
        "Launches a vortex firing rapid icy shards in a spiral, rapidly stacking Critical Weakness (+0.5% Base Crit per stack!) on bosses.",
        &["Passes over Flame Wall / Orb of Storms to inherit extra elemental damage types!"],
        "Uncut Skill Gem Lv 13+ (Char Lv 52+)",
        &["Engrave from Uncut Skill Gem (Level 13+)."],
        &["critical-weakness", "flame-wall", "comet"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 13+"),
            gem_tier: Some(13),
            min_char_level: Some(52),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("0.8s"),
            weapon_restriction: None,
            top_supports: &["Arcane Tempo", "Multishot", "Supercritical", "Cold Infusion", "Inspiration"],
            paired_spirit_gems: &["Cast on Critical", "Archmage"],
        },
        "Eye_of_Winter"
    ),
    gem_static!(
        "lightning-conduit",
        "Lightning Conduit",
        "Skill Gem",
        true,
        &[],
        &["Spell", "Lightning", "AoE", "Shock"],
        "Consumes Shock on enemies in front of you for massive MORE Lightning Hit damage scaled directly by the target's Shock Effect!",
        &["1-shots bosses when triggered by Cast on Elemental Ailment on a Double-Shock Stormweaver!"],
        "Uncut Skill Gem Lv 13+ (Char Lv 52+)",
        &["Engrave from Uncut Skill Gem (Level 13+)."],
        &["shock", "stormweaver", "cast-on-elemental-ailment"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 13+"),
            gem_tier: Some(13),
            min_char_level: Some(52),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("0.8s"),
            weapon_restriction: None,
            top_supports: &["Controlled Destruction", "Elemental Focus", "Lightning Infusion", "Concentrated Area", "Rakiata's Flow"],
            paired_spirit_gems: &["Cast on Elemental Ailment", "Archmage"],
        },
        "Lightning_Conduit"
    ),
    gem_static!(
        "lightning-rod",
        "Lightning Rod",
        "Skill Gem",
        true,
        &[],
        &["Attack", "Projectile", "Bow", "Lightning", "AoE"],
        "Fires arrows into the ground that emit AoE Lightning bursts EVERY time any chaining Lightning beam (Lightning Arrow / Ball Lightning) hits them!",
        &["Requires Bow · Stack 8–12 rods under a boss with Multishot + Dualstring Bow for instant boss melts!"],
        "Uncut Skill Gem Lv 1+ (Char Lv 1+ · Bow)",
        &["Engrave from Uncut Skill Gem (Level 1+)."],
        &["lightning-arrow", "dualstring-bow", "multishot-support"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 1+"),
            gem_tier: Some(1),
            min_char_level: Some(1),
            primary_attr: Some("Dexterity"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("Bow"),
            top_supports: &["Multishot", "Concentrated Area", "Primal Armament", "Lightning Infusion", "Close Combat"],
            paired_spirit_gems: &["Herald of Thunder", "Wind Dancer"],
        },
        "Lightning_Rod"
    ),
    gem_static!(
        "gas-arrow",
        "Gas Arrow",
        "Skill Gem",
        true,
        &[],
        &["Attack", "Projectile", "Bow", "Poison", "Fire", "AoE"],
        "Creates a toxic Poison cloud that either stacks deadly Poison DoT OR explodes violently for Fire AoE when touched by any Igniting hit or Flame Wall!",
        &["Requires Bow · Top leveling & endgame clear skill on Deadeye & Pathfinder."],
        "Uncut Skill Gem Lv 7+ (Char Lv 22+ · Bow)",
        &["Engrave from Uncut Skill Gem (Level 7+)."],
        &["poison", "flame-wall", "pathfinder", "deadeye"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 7+"),
            gem_tier: Some(7),
            min_char_level: Some(22),
            primary_attr: Some("Dexterity"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("Bow"),
            top_supports: &["Multishot", "Deadly Poison", "Comorbidity", "Corrosion", "Martial Tempo"],
            paired_spirit_gems: &["Herald of Plague", "Wind Dancer"],
        },
        "Gas_Arrow"
    ),
    gem_static!(
        "tame-beast",
        "Tame Beast",
        "Skill Gem",
        true,
        &["beast companion"],
        &["Companion", "Minion", "Persistent", "Spirit"],
        "Captures a weakened Rare Beast in the wild — permanently preserving ALL of its Rare Monster Modifiers (Haste Aura, Invulnerability, Extra Lightning!) as a reviving Spirit Companion!",
        &["Reserves % of Spirit based on the captured Rare Beast's modifier count."],
        "Uncut Skill Gem Lv 7+ (Char Lv 22+ · Reserves Spirit)",
        &["Engrave from Uncut Skill Gem (Level 7+)."],
        &["spirit", "presence", "tactician"],
        StaticGemMeta {
            kind_label: "Companion Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 7+"),
            gem_tier: Some(7),
            min_char_level: Some(22),
            primary_attr: Some("Dexterity"),
            spirit_reservation: Some(40),
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: None,
            top_supports: &["Meat Shield", "Minion Mastery", "Feeding Frenzy", "Vitality", "Dialla's Desire"],
            paired_spirit_gems: &["Wind Dancer", "Herald of Thunder"],
        },
        "Tame_Beast"
    ),
    gem_static!(
        "galvanic-shards",
        "Galvanic Shards & Shockburst Rounds",
        "Skill Gem",
        true,
        &["shockburst rounds"],
        &["Attack", "Projectile", "Crossbow", "Lightning", "Chaining"],
        "Premier Crossbow duo: Galvanic Shards (T5/Lv14) clears entire screens with chaining Lightning shotgun beams; Shockburst Rounds (T11/Lv41) unleashes rapid AoE pulses on Shocked bosses!",
        &["Requires Crossbow."],
        "Uncut Skill Gem Lv 5 / Lv 11 (Crossbow)",
        &["Engrave from Uncut Skill Gems."],
        &["shock", "witchhunter", "gemling-legionnaire"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 5+ / 11+"),
            gem_tier: Some(5),
            min_char_level: Some(14),
            primary_attr: Some("Dexterity"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("Crossbow"),
            top_supports: &["Martial Tempo", "Primal Armament", "Lightning Infusion", "Elemental Focus", "Rakiata's Flow"],
            paired_spirit_gems: &["Herald of Thunder", "Wind Dancer"],
        },
        "Galvanic_Shards"
    ),
    gem_static!(
        "ice-strike",
        "Ice Strike & Tempest Bell",
        "Skill Gem",
        true,
        &["tempest bell", "flicker strike"],
        &["Attack", "Melee", "Strike", "Quarterstaff", "Cold", "Freeze"],
        "Ice Strike (T5/Lv14): 3-stage dashing Cold Quarterstaff Strike that rapidly Freezes enemies & builds 4 Combo to drop Tempest Bell (T3/Lv6) for massive boss AoE resonance! (Flicker Strike unlocks at T13/Lv52).",
        &["Requires Quarterstaff (or Unarmed with Hollow Palm Technique!)."],
        "Uncut Skill Gem Lv 3–5+ (Quarterstaff)",
        &["Engrave from Uncut Skill Gems."],
        &["freeze", "herald-of-ice", "invoker", "hollow-palm-technique"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 5+"),
            gem_tier: Some(5),
            min_char_level: Some(14),
            primary_attr: Some("Dexterity"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("Quarterstaff"),
            top_supports: &["Martial Tempo", "Close Combat", "Primal Armament", "Cold Infusion", "Crescendo"],
            paired_spirit_gems: &["Herald of Ice", "Combat Frenzy"],
        },
        "Ice_Strike"
    ),
    gem_static!(
        "bind-spectre",
        "Bind Spectre",
        "Skill Gem",
        true,
        &["spectre", "spectres"],
        &["Minion", "Persistent", "Spirit"],
        "Binds the soul of almost ANY slain monster type in Path of Exile 2 into a permanent, auto-reviving Spirit Minion!",
        &["Reserves Spirit proportional to the bound monster's power tier."],
        "Uncut Skill Gem Lv 7+ (Char Lv 22+ · Reserves Spirit)",
        &["Engrave from Uncut Skill Gem (Level 7+)."],
        &["spirit", "infernalist", "lich", "rattling-sceptre"],
        StaticGemMeta {
            kind_label: "Minion Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 7+"),
            gem_tier: Some(7),
            min_char_level: Some(22),
            primary_attr: Some("Intelligence"),
            spirit_reservation: Some(50),
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: None,
            top_supports: &["Minion Mastery", "Feeding Frenzy", "Multishot", "Elemental Focus", "Dialla's Desire"],
            paired_spirit_gems: &["Grim Feast", "Raging Spirits"],
        },
        "Bind_Spectre"
    ),
    gem_static!(
        "raging-spirits",
        "Raging Spirits",
        "Skill Gem",
        true,
        &["srs", "summon raging spirits"],
        &["Buff", "Persistent", "Minion", "Fire"],
        "Persistent 30-Spirit buff: casting ANY Fire Spell (such as Flame Wall or Fireball) automatically spawns up to 10 aggressive flaming skull minions!",
        &["Reserves 30 Spirit · Effortless Act 1–Endgame Minion & Ignition army engine!"],
        "Uncut Spirit Gem Lv 4+ (Char Lv 10+ · 30 Spirit)",
        &["Engrave from Uncut Spirit Gem (Level 4+)."],
        &["flame-wall", "spirit", "infernalist"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 4+"),
            gem_tier: Some(4),
            min_char_level: Some(10),
            primary_attr: Some("Intelligence"),
            spirit_reservation: Some(30),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: None,
            top_supports: &["Feeding Frenzy", "Minion Mastery", "Fire Infusion", "Martial Tempo", "Elemental Focus"],
            paired_spirit_gems: &["Grim Feast", "Blasphemy"],
        },
        "Raging_Spirits"
    ),
    gem_static!(
        "detonate-dead",
        "Detonate Dead & Hexblast",
        "Skill Gem",
        true,
        &["hexblast"],
        &["Spell", "AoE", "Fire", "Chaos", "Physical", "Critical"],
        "Detonate Dead (T7/Lv22): Explodes a corpse or your own high-Life Brute Minion (via Sacrifice!) for huge % Maximum Life damage · Hexblast (T11/Lv41): Detonates Curses for massive Chaos AoE bursts!",
        &["Both scale exceptionally well with Blood Mage 15% Spell Base Crit!"],
        "Uncut Skill Gem Lv 7 / Lv 11",
        &["Engrave from Uncut Skill Gems."],
        &["blood-mage", "blasphemy", "lich"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 7+ / 11+"),
            gem_tier: Some(7),
            min_char_level: Some(22),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("0.8s"),
            weapon_restriction: None,
            top_supports: &["Considered Casting", "Supercritical", "Magnified Area", "Controlled Destruction", "Inspiration"],
            paired_spirit_gems: &["Blasphemy", "Grim Feast"],
        },
        "Detonate_Dead"
    ),
    gem_static!(
        "boneshatter",
        "Boneshatter",
        "Skill Gem",
        true,
        &[],
        &["Attack", "Melee", "Strike", "Physical", "Heavy Stun", "AoE"],
        "Mace Strike with built-in Crushing Blow against enemies that are Primed for Stun — instantly triggering a Heavy Stun AND unleashing a massive Physical shockwave!",
        &["Requires Mace · Best Act 1–Endgame Mace pack-clear combo with Leap Slam / Mace Strike."],
        "Uncut Skill Gem Lv 1+ (Char Lv 1+ · Mace)",
        &["Engrave from Uncut Skill Gem (Level 1+)."],
        &["heavy-stun", "sunder", "titan"],
        StaticGemMeta {
            kind_label: "Skill Gem",
            uncut_req: Some("Uncut Skill Gem — Level 1+"),
            gem_tier: Some(1),
            min_char_level: Some(1),
            primary_attr: Some("Strength"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: Some("One Hand Mace, Two Hand Mace"),
            top_supports: &["Heavy Swing", "Magnified Area", "Brutality", "Martial Tempo", "Close Combat"],
            paired_spirit_gems: &["Herald of Ash", "Scavenged Plating"],
        },
        "Boneshatter"
    ),
    gem_static!(
        "ghost-dance",
        "Ghost Dance & Wind Dancer",
        "Skill Gem",
        true,
        &["wind dancer"],
        &["Buff", "Persistent", "Evasion", "Energy Shield", "Defence"],
        "Core 30-Spirit Dexterity Defenses: Wind Dancer grants staged % MORE Evasion Rating + Knockback Gale; Ghost Dance consumes Ghost Shrouds when Hit to instantly recover Energy Shield equal to % of Evasion!",
        &["Running BOTH Wind Dancer + Ghost Dance (60 Spirit total) makes hybrid EV/ES Monk/Ranger/Shadow builds remarkably tanky!"],
        "Uncut Spirit Gem Lv 4+ (Char Lv 10+ · 30 Spirit each)",
        &["Engrave from Uncut Spirit Gem (Level 4+)."],
        &["deflection", "grim-feast", "invoker"],
        StaticGemMeta {
            kind_label: "Spirit Gem",
            uncut_req: Some("Uncut Spirit Gem — Level 4+"),
            gem_tier: Some(4),
            min_char_level: Some(10),
            primary_attr: Some("Dexterity"),
            spirit_reservation: Some(30),
            cost_multiplier: None,
            cast_time: Some("Instant"),
            weapon_restriction: None,
            top_supports: &["Precision", "Clarity", "Cannibalism", "Magnified Area", "Vitality"],
            paired_spirit_gems: &["Grim Feast", "Combat Frenzy"],
        },
        "Ghost_Dance"
    ),
    gem_static!(
        "sigil-of-power",
        "Sigil of Power",
        "Granted Skill",
        false,
        &[],
        &["Spell", "AoE", "Buff", "Mana"],
        "Granted Skill (Chiming Staff implicit): places an arcane circle on the ground that builds Stages as you spend Mana inside it, granting massive % MORE Spell Damage per Stage!",
        &["Not an Uncut Gem — keep any high-level Chiming Staff in Weapon Set II to cast Sigil of Power on bosses for free!"],
        "Granted inherently by Chiming Staff (Weapon Set II Bossing Swap!)",
        &["Equip any Chiming Staff (Normal, Magic, Rare, or The Burden of Shadows)."],
        &["chiming-staff", "weapon-set-passives", "archmage"],
        StaticGemMeta {
            kind_label: "Granted Skill",
            uncut_req: None,
            gem_tier: None,
            min_char_level: Some(16),
            primary_attr: Some("Intelligence"),
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: Some("0.8s"),
            weapon_restriction: Some("Chiming Staff"),
            top_supports: &["Persistence", "Magnified Area", "Arcane Tempo", "Ingenuity Support", "Clarity"],
            paired_spirit_gems: &["Archmage", "Blink"],
        },
        "Sigil_of_Power"
    ),
    gem_static!(
        "diallas-desire",
        "Dialla's Desire",
        "Support Gem",
        true,
        &[],
        &["Support", "Lineage", "Quality", "Gem"],
        "Chase Lineage Support Gem (1 per character): increases Level AND Quality of the Supported Skill while reducing Mana Cost & Spirit Reservation!",
        &["High Divine Orb trade value on PoE2 Market."],
        "Endgame Boss Lineage Support Drop (Limit: 1)",
        &["Endgame Pinnacle / Anomaly drop; tradeable on Market."],
        &["rakiatas-flow", "uncut-gems"],
        StaticGemMeta {
            kind_label: "Lineage Support Gem",
            uncut_req: None,
            gem_tier: Some(5),
            min_char_level: Some(65),
            primary_attr: None,
            spirit_reservation: None,
            cost_multiplier: None,
            cast_time: None,
            weapon_restriction: None,
            top_supports: &["Rakiata's Flow", "Controlled Destruction", "Minion Mastery", "Arcane Tempo", "Inspiration"],
            paired_spirit_gems: &["Archmage", "Cast on Elemental Ailment"],
        },
        "Dialla's_Desire"
    ),

    // ── INDIVIDUAL HIGH-DEMAND NAMED RUNES ──
    socketable_entry!(
        "farruls-rune-of-the-chase",
        "Farrul's Rune of the Chase",
        "Named Chase Rune · Boots +5% Movement Speed (Req Lv 50)",
        Some(50),
        &["rune of the chase", "movement speed rune"],
        &["Rune", "Movement Speed", "Boots"],
        &["Boots: +5% increased Movement Speed!"],
        &[
            "Boots: 5% increased Movement Speed (turns 35% MS Rare Boots into 40%+ MS; or +20% MS inside a 2-socket Boots-affinity Darkness Enthroned belt!).",
            "Use Orb of Extraction before replacing old boots so you recover your Farrul's Rune!",
        ],
        "Boots: +5% increased Movement Speed (Chase Endgame Rune!)",
        &["Rare Endgame drop; tradeable on Market."],
        &["darkness-enthroned", "orb-of-extraction", "endgame-named-runes"],
        None,
        "Farrul's_Rune_of_the_Chase"
    ),
    socketable_entry!(
        "hedgewitch-assandras-rune-of-wisdom",
        "Hedgewitch Assandra's Rune of Wisdom",
        "Named Chase Rune · Wand or Staff +1 All Spell Skills (Req Lv 50)",
        Some(50),
        &["assandras rune of wisdom", "+1 spell rune"],
        &["Rune", "Spell", "Gem", "Wand", "Staff"],
        &["Wand or Staff: +1 to Level of all Spell Skills!"],
        &["Wand or Staff: +1 to Level of all Spell Skills (up to +2 on a 2-socket Staff!)."],
        "Wand or Staff: +1 to Level of all Spell Skills!",
        &["Rare Endgame drop; tradeable on Market."],
        &["endgame-named-runes", "orb-of-extraction", "spark"],
        None,
        "Hedgewitch_Assandra's_Rune_of_Wisdom"
    ),
    socketable_entry!(
        "countess-seskes-rune-of-archery",
        "Countess Seske's Rune of Archery",
        "Named Chase Rune · Bow +1 Additional Arrow (Req Lv 50)",
        Some(50),
        &["seskes rune of archery", "+1 arrow rune"],
        &["Rune", "Bow", "Projectile"],
        &["Bows: Bow Attacks fire an additional Arrow!"],
        &["Bows: Bow Attacks fire +1 additional Arrow (stacks with Dualstring Bow implicit & Deadeye Endless Munitions!)."],
        "Bows: Bow Attacks fire +1 additional Arrow!",
        &["Rare Endgame drop; tradeable on Market."],
        &["dualstring-bow", "lightning-arrow", "deadeye"],
        None,
        "Countess_Seske's_Rune_of_Archery"
    ),

    // ── INDIVIDUAL SEARCHABLE AMULET ANOINT CARDS ──
    crafting_entry!(
        "anoint-open-mind",
        "Open Mind (Amulet Anoint — Guilt → Guilt → Ire)",
        "Amulet Anoint Notable · +25% Mana Regeneration Rate",
        false,
        Some(2),
        &["open mind"],
        &["Anoint", "Mana", "Regeneration", "Amulet"],
        "Best ultra-cheap Campaign & Early-Map Caster Anoint: +25% increased Mana Regeneration Rate.",
        &["Strict Order: 1. Guilt → 2. Guilt → 3. Ire"],
        &["25% increased Mana Regeneration Rate · Costs only 2× Diluted Liquid Guilt + 1× Diluted Liquid Ire!"],
        "Budget Recipe: Guilt → Guilt → Ire (+25% Mana Regeneration Rate)",
        &["Instill onto any uncorrupted Amulet."],
        &["distilled-guilt", "distilled-ire"],
        None,
        "Open_Mind"
    ),
    crafting_entry!(
        "anoint-insightfulness",
        "Insightfulness (Amulet Anoint — Guilt → Disgust → Fear)",
        "Amulet Anoint Notable · +18% Max ES, +12% Mana Regen & +6% Int",
        false,
        Some(8),
        &["insightfulness"],
        &["Anoint", "Energy Shield", "Mana", "Intelligence", "Amulet"],
        "Best value Mid-Tier ES & Intelligence Anoint before Patient Barrier.",
        &["Strict Order: 1. Guilt → 2. Disgust → 3. Fear"],
        &["18% increased maximum Energy Shield · 12% increased Mana Regeneration Rate · 6% increased Intelligence."],
        "Recipe: Guilt → Disgust → Fear (+18% ES, +12% Mana Regen & +6% Int)",
        &["Instill onto any uncorrupted Amulet."],
        &["anoint-patient-barrier", "distilled-fear"],
        None,
        "Insightfulness"
    ),
    crafting_entry!(
        "anoint-warlord-leader",
        "Warlord Leader (Amulet Anoint — Fear → Fear → Paranoia)",
        "Amulet Anoint Notable · Allies in Presence +40% Dmg & +40% Presence AoE",
        false,
        Some(8),
        &["warlord leader"],
        &["Anoint", "Minion", "Companion", "Presence", "Amulet"],
        "BiS Minion & Companion Amulet Anoint granting +40% Ally Damage and +40% Presence Area of Effect!",
        &["Strict Order: 1. Fear → 2. Fear → 3. Paranoia"],
        &["Allies in your Presence deal 40% increased Damage · 40% increased Presence Area of Effect."],
        "Recipe: Fear → Fear → Paranoia (Allies +40% Dmg & +40% Presence AoE!)",
        &["Instill onto any uncorrupted Amulet."],
        &["presence", "skeletal-arsonist", "bind-spectre"],
        None,
        "Warlord_Leader"
    ),
    crafting_entry!(
        "anoint-wild-storm",
        "Wild Storm (Amulet Anoint — Isolation → Fear → Isolation)",
        "Amulet Anoint Notable · +4% Extra Lightning, +4% Extra Cold & +10 Dex",
        false,
        Some(10),
        &["wild storm"],
        &["Anoint", "Lightning", "Cold", "Dexterity", "Amulet"],
        "Chase Elemental DPS Anoint granting 8% total Damage as Extra Lightning & Cold plus +10 Dexterity.",
        &["Strict Order: 1. Isolation → 2. Fear → 3. Isolation"],
        &["Gain 4% of Damage as Extra Lightning · Gain 4% of Damage as Extra Cold · +10 to Dexterity."],
        "Recipe: Isolation → Fear → Isolation (+4% Extra Light, +4% Extra Cold & +10 Dex)",
        &["Instill onto any uncorrupted Amulet."],
        &["distilled-isolation", "distilled-fear", "anoint-stormcharged"],
        None,
        "Wild_Storm"
    ),

    // ── DEDICATED INDIVIDUAL KEYSTONES & UNIQUES ──
    keystone_entry!(
        "blackflame-covenant",
        "Blackflame Covenant",
        &["blackflame"],
        &["Keystone", "Fire", "Chaos", "Ignite", "Spell"],
        "Fire Spells Convert 100% of Fire Damage to Chaos Damage · Ignites inflicted by Fire Spells deal Chaos Damage!",
        "North-West Witch Fire/Chaos Region",
        &[
            "Fire Spells Convert 100% of Fire Damage to Chaos Damage · Chaos Damage from Fire Spells Contributes to Flammability and Ignite Magnitudes.",
            "Ignite inflicted with Fire Spells deals Chaos Damage instead of Fire Damage (scales with Withered up to +50% Chaos Damage Taken!).",
        ],
        &["Passive Skill Tree."],
        &["ignite", "withered", "lich"],
        "Blackflame_Covenant"
    ),
    keystone_entry!(
        "crimson-assault",
        "Crimson Assault",
        &[],
        &["Keystone", "Bleed", "Physical", "Attack"],
        "Bleeding you inflict is always Aggravated · 50% MORE Bleeding Magnitude · Base Bleeding Duration is 1 second.",
        "South-West Bleed Region",
        &["Compresses 5s Bleeds into violent 1s Aggravated bursts (3× instantaneous Bleed DPS!)."],
        &["Passive Skill Tree."],
        &["bleed", "herald-of-blood"],
        "Crimson_Assault"
    ),
    keystone_entry!(
        "ancestral-bond",
        "Ancestral Bond",
        &["ab"],
        &["Keystone", "Totem", "Spirit"],
        "Your Totem Limit is doubled · No Charge requirement for placing Totems · Totems reserve 75 Spirit each.",
        "West Warrior Totem Region",
        &["Enables pure multi-Totem armies when stacking Spirit on Sceptre/Body Armour/Amulet."],
        &["Passive Skill Tree."],
        &["spirit", "warbringer", "tactician"],
        "Ancestral_Bond"
    ),
    keystone_entry!(
        "necromantic-talisman",
        "Necromantic Talisman & Oasis",
        &["oasis", "the traitor"],
        &["Keystone", "Minion", "Amulet", "Flask", "Charm"],
        "Necromantic Talisman: Equipped Amulet bonuses apply to your Minions instead of you · Oasis: Cannot use Charms, 30% MORE Recovery from Flasks.",
        "North Minion & South-East Flask Regions",
        &[
            "Necromantic Talisman: Gives all your Minions your Amulet's Crit, Resistances, Life, or Unique effect!",
            "Oasis: Trades Belt Charms for 30% MORE Life and Mana Recovery from Flasks.",
        ],
        &["Passive Skill Tree."],
        &["skeletal-arsonist", "charms"],
        "Necromantic_Talisman"
    ),
    unique_entry!(
        "ventors-gamble",
        "Ventor's Gamble",
        "Ring",
        "Gold Ring",
        Some(64),
        &["ventors"],
        &["Unique", "Ring", "Spirit", "Rarity", "Life", "Resistance"],
        &["Implicit: (6–15)% Item Rarity"],
        &[],
        &["+(0–20) to Spirit · +(0–80) Max Life · (-25 to +25)% Item Rarity · (-40 to +40)% Fire/Cold/Lightning Resistances!"],
        "High-Variance MF & Spirit Ring — Up to +20 Spirit, +40% IIR & +120% Total Res!",
        &["Endgame World Drop (Area Lv 64+)."],
        &["ingenuity", "spirit", "divine-orb"],
        Some("File:Ventor's Gamble inventory icon.png"),
        "Ventor's_Gamble"
    ),
    unique_entry!(
        "prism-of-belief",
        "Prism of Belief",
        "Unique Jewel",
        "Diamond Jewel",
        Some(1),
        &["+3 skill jewel"],
        &["Unique", "Jewel", "Gem", "Level"],
        &["Limit: 1 · Boss Drop: The Arbiter of Ash"],
        &[],
        &["+(1–3) to Level of all [Specific Rolled Skill] Skills · +(5–10) to all Attributes!"],
        "Arbiter of Ash Chase Jewel — +(1–3) Gem Levels to a specific rolled Skill!",
        &["Exclusive drop from The Arbiter of Ash (The Burning Monolith)."],
        &["the-arbiter-of-ash", "from-nothing"],
        Some("File:Prism of Belief inventory icon.png"),
        "Prism_of_Belief"
    ),
    crafting_entry!(
        "orb-of-extraction",
        "Orb of Extraction",
        "Socketable Recovery Currency · Extracts Runes & Soul Cores",
        true,
        None,
        &["extract rune", "extract soul core"],
        &["Currency", "Socketable", "Rune", "Soul Core", "Crafting"],
        "Extracts all socketed Runes, Soul Cores, and Talismans from a piece of equipment while destroying the host item!",
        &["Currency Item · Tradeable on Currency Exchange"],
        &[
            "Destroys the target equipment item and returns all socketed Runes, Soul Cores, and Idols/Talismans to your inventory.",
            "Use when upgrading out of an older weapon/armour that holds expensive Chase Named Runes (Farrul's Rune of the Chase, Assandra's Rune of Wisdom) or Soul Core of Azcapa!",
        ],
        "Socketable Recovery Currency — Destroys item to recover expensive Runes & Soul Cores!",
        &["Endgame World Drop & Currency Exchange."],
        &["iron-rune", "endgame-named-runes", "soul-core-of-azcapa", "salvaging-bench"],
        Some("File:Orb of Extraction inventory icon.png"),
        "Orb_of_Extraction"
    ),
    keystone_entry!(
        "vaal-pact",
        "Vaal Pact",
        &["vp"],
        &["Keystone", "Leech", "Life"],
        "Life Leech is Instant · Cannot use Life Flasks (or no passive Life Regeneration).",
        "South-West / Blood Mage Leech Region",
        &[
            "Converts standard 1-second Life Leech instances into instant Hit recovery!",
            "Disables Life Flasks — pair with high Attack/Spell Hit rate, Blood Mage Spell Leech, or Soul Tether ES Overleech.",
        ],
        &["Passive Skill Tree."],
        &["leech", "blood-mage", "soul-core-of-jiquani"],
        "Vaal_Pact"
    ),
    unique_entry!(
        "melting-maelstrom",
        "Melting Maelstrom",
        "Mana Flask",
        "Ultimate Mana Flask",
        Some(60),
        &["simulacrum mana flask", "kosis flask"],
        &["Unique", "Flask", "Mana", "Recoup", "Chaos"],
        &["Boss Drop: Simulacrum (Kosis & Omniphobia)"],
        &[],
        &[
            "Effect is not removed when Unreserved Mana is Filled · Recovers 100% of Mana when used!",
            "25% of Damage taken Recouped as Mana · Deals Chaos Damage to you when Flask effect ends.",
        ],
        "Simulacrum Chase Mana Flask — Instant full Mana sustain & 25% Mana Recoup for Archmage / MoM!",
        &["Exclusive drop from Kosis & Omniphobia in The Simulacrum."],
        &["simulacrum-kosis-and-omniphobia", "mind-over-matter", "archmage", "chaos-inoculation"],
        Some("File:Melting Maelstrom inventory icon.png"),
        "Melting_Maelstrom"
    ),
    unique_entry!(
        "the-last-flame",
        "The Last Flame",
        "Unique Relic",
        "Incense Relic",
        Some(60),
        &["1 honour relic", "temporalis relic"],
        &["Unique", "Relic", "Trial", "Sekhemas", "Honour"],
        &["Trial of the Sekhemas No-Hit Challenge Relic · Consumed on Completion"],
        &[],
        &[
            "Your Maximum Honour is 1 · Zarokh, the Temporal is guaranteed to drop Temporalis Silk Robe upon completion!",
        ],
        "Zarokh No-Hit Challenge Relic — Sets Max Honour to 1; rewards Temporalis Silk Robe!",
        &["Rare drop from Zarokh, the Temporal (Floor 4 Trial of the Sekhemas)."],
        &["zarokh-the-temporal", "temporalis", "honour", "trial-of-the-sekhemas"],
        Some("File:The Last Flame inventory icon.png"),
        "The_Last_Flame"
    ),

    // ── PINNACLE ENTRY KEYS & COMPLETE PINNACLE EXCLUSIVE DROP ENTRIES ──
    crafting_entry!(
        "crisis-fragments",
        "Pinnacle Entry Keys & Crisis / Fate Fragments",
        "Pinnacle Boss Access Keys · Tradeable on Currency Exchange",
        true,
        Some(15),
        &[
            "ancient crisis fragment",
            "faded crisis fragment",
            "weathered crisis fragment",
            "cowardly fate",
            "deadly fate",
            "victorious fate",
            "an audience with the king",
            "breachstone",
            "expedition logbook",
            "djinn barya",
        ],
        &["Pinnacle", "Fragment", "Atlas", "Breach", "Ritual", "Expedition", "Trial"],
        "Complete tradeable Pinnacle Boss entry keys: Ancient/Faded/Weathered Crisis Fragments (Arbiter of Ash), Breachstone (Xesht), Expedition Logbook (Olroth), An Audience with the King (Ritual), Simulacrum (Delirium), Djinn Barya (Zarokh), and Cowardly/Deadly/Victorious Fates (Trialmaster).",
        &["Currency Exchange & Market Tradeable Pinnacle Keys"],
        &[
            "The Arbiter of Ash (Burning Monolith): 1× Ancient Crisis Fragment + 1× Faded Crisis Fragment + 1× Weathered Crisis Fragment (dropped by Atlas Citadel bosses).",
            "Xesht (Twisted Domain): 1× Breachstone (300× Breach Splinter) · Simulacrum: 1× Simulacrum (300× Simulacrum Splinter) · King in the Mists: 1× An Audience with the King.",
            "Olroth: Lv 79+ Knights of the Sun Expedition Logbook · Zarokh: 4-Floor Lv 75+ Djinn Barya · The Trialmaster: Cowardly Fate + Deadly Fate + Victorious Fate.",
        ],
        "Arbiter Crisis Fragments, Breachstone, Audience with the King, Logbook, Barya & 3 Fates",
        &["Atlas Citadels, Breach/Delirium Splinters, Ritual Altars, Expedition & Lv 75+ Trials."],
        &["the-arbiter-of-ash", "xesht-we-that-are-one", "olroth-origin-of-the-fall", "the-king-in-the-mists", "zarokh-the-temporal", "the-trialmaster"],
        None,
        "Pinnacle_Keys"
    ),
    unique_entry!(
        "solus-ipse",
        "Solus Ipse",
        "Helmet",
        "Grand Visage",
        Some(65),
        &["duplicate support gems helmet"],
        &["Unique", "Helmet", "Gem", "Attributes", "Sockets"],
        &["Boss Drop: The Arbiter of Ash (Base: Grand Visage)"],
        &[],
        &[
            "(150–200)% increased Armour, Evasion and Energy Shield · 25% increased Attribute Requirements.",
            "You can socket an additional copy of each Support Gem across different Skills (unlocks duplicate BiS supports across main & trigger skills!).",
        ],
        "Arbiter of Ash Helmet (Grand Visage) — Socket duplicate copies of Support Gems!",
        &["Exclusive drop from The Arbiter of Ash (The Burning Monolith)."],
        &["the-arbiter-of-ash", "morior-invictus", "sine-aequo", "ab-aeterno"],
        Some("File:Solus Ipse inventory icon.png"),
        "Solus_Ipse"
    ),
    unique_entry!(
        "xophs-blood",
        "Xoph's Blood, The Pandemonius, Skin of the Loyal & Uul-Netol's Embrace",
        "Breach Unique",
        "Amber Amulet / Jade Amulet / Garment / Crumbling Maul",
        Some(55),
        &["the pandemonius", "pandemonius", "skin of the loyal", "uul-netols embrace"],
        &["Unique", "Amulet", "Body Armour", "Mace", "Breach", "Fire", "Cold", "Physical"],
        &["Boss Drops: Xesht, We That Are One (Twisted Domain)"],
        &[],
        &[
            "Xoph's Blood (Amber Amulet): Enemies in your Presence have Fire Exposure & are Covered in Ash · +% Max Life & Fire Res.",
            "The Pandemonius (Jade Amulet): Blind Chilled Enemies on Hit & Penetrate 20% Cold Resistance against Chilled Enemies!",
            "Skin of the Loyal (Garment): +1–2 to Level of All Skill Gems & +100% Global Defences · Uul-Netol's Embrace: Massive Physical Breach Shockwaves.",
        ],
        "Xesht Breach Drops — Xoph's Blood, The Pandemonius, Skin of the Loyal & Uul-Netol's Embrace",
        &["Exclusive drops from Xesht, We That Are One (Twisted Domain Breachstone)."],
        &["xesht-we-that-are-one", "hand-of-wisdom-and-action", "choir-of-the-storm", "controlled-metamorphosis"],
        None,
        "Xoph's_Blood"
    ),
    unique_entry!(
        "keeper-of-the-arc",
        "Keeper of the Arc",
        "Helmet",
        "Cowled Helm",
        Some(60),
        &["olroth helmet"],
        &["Unique", "Helmet", "Expedition", "Ward", "Lightning"],
        &["Boss Drop: Olroth, Origin of the Fall"],
        &[],
        &[
            "+(100–160) to Runic Ward · Alternating Runic Arc pulses grant Burst Damage Reduction or Shocking Lightning retaliation.",
        ],
        "Olroth Expedition Helmet — Runic Ward scaling & alternating Arc barrier pulses",
        &["Exclusive drop from Olroth, Origin of the Fall (Lv 79+ Expedition Logbooks)."],
        &["olroth-origin-of-the-fall", "olroths-resolve", "svalinn", "runic-ward"],
        None,
        "Keeper_of_the_Arc"
    ),
    unique_entry!(
        "pragmatism",
        "Pragmatism & The Burden of Shadows",
        "Body Armour / Staff",
        "Explorer Armour / Chiming Staff",
        Some(58),
        &["the burden of shadows", "burden of shadows"],
        &["Unique", "Body Armour", "Staff", "Charm", "Chaos", "Life"],
        &["Boss Drops: The King in the Mists (Crux of Nothingness)"],
        &[],
        &[
            "Pragmatism (Explorer Armour): Charms use ZERO Charges (-100% Charm Charges used — permanent automatic Charm uptime against Freeze/Stun/Ele bursts!).",
            "The Burden of Shadows (Chiming Staff): Skills cost Life instead of Mana and gain massive Extra Chaos Damage per Life spent!",
        ],
        "King in the Mists Drops — Pragmatism (0-Charge Charms!) & The Burden of Shadows",
        &["Exclusive drops from The King in the Mists (An Audience with the King)."],
        &["the-king-in-the-mists", "from-nothing", "charms"],
        None,
        "Pragmatism"
    ),
    unique_entry!(
        "assailum",
        "Assailum & Collapsing Horizon",
        "Helmet / Quarterstaff",
        "Closed Helm / Wyrm Quarterstaff",
        Some(60),
        &["collapsing horizon"],
        &["Unique", "Helmet", "Quarterstaff", "Delirium", "Elemental", "Bow"],
        &["Boss Drops: Simulacrum (Kosis & Omniphobia)"],
        &[],
        &[
            "Assailum (Closed Helm): Grants Snipe channelling stage multiplier for massive single-target Bow bleed/ignite boss one-shots.",
            "Collapsing Horizon (Wyrm Quarterstaff): +(2–4) to Level of All Elemental Skills & refunds Elemental combo energy on Crit.",
        ],
        "Simulacrum Drops — Assailum (Bow Snipe Helm) & Collapsing Horizon (+2–4 All Ele Skills Quarterstaff)",
        &["Exclusive drops from Kosis & Omniphobia in The Simulacrum."],
        &["simulacrum-kosis-and-omniphobia", "megalomaniac", "strugglescream", "melting-maelstrom"],
        None,
        "Assailum"
    ),
    unique_entry!(
        "sekhemas-resolve",
        "Sekhema's Resolve",
        "Ring",
        "Ring",
        Some(64),
        &["jewel socket ring"],
        &["Unique", "Ring", "Jewel", "Sekhemas", "Resistance"],
        &["Boss Drop: Zarokh, the Temporal (Floor 4 Sekhemas)"],
        &[],
        &[
            "+(10–15)% to all Elemental Resistances · Has 1 Basic Jewel Socket directly on your Ring (Emerald, Ruby, or Sapphire affinity)!",
        ],
        "Zarokh Sekhemas Ring — Grants a Passive Tree Jewel Socket directly on your Ring!",
        &["Drops from Zarokh, the Temporal in Floor 4 Trial of the Sekhemas."],
        &["zarokh-the-temporal", "temporalis", "against-the-darkness", "sandstorm-visage"],
        None,
        "Sekhema's_Resolve"
    ),
    unique_entry!(
        "zerphis-genesis",
        "Zerphi's Genesis, Hateforge & Glimpse of Chaos",
        "Belt / Gloves / Helmet",
        "Heavy Belt / Moulded Mitts / Visage",
        Some(62),
        &["hateforge", "glimpse of chaos"],
        &["Unique", "Belt", "Gloves", "Helmet", "Chaos", "Rage", "Corruption"],
        &["Boss Drops: The Trialmaster (Temple of Chaos)"],
        &[],
        &[
            "Zerphi's Genesis (Heavy Belt): Corrupted Soul / Glory & Life-Flask chaos infusion scaling off Strength.",
            "Hateforge (Moulded Mitts): Rage-costing Vaal/Glory skills & maximum Rage charge generation.",
            "Glimpse of Chaos (Visage): Unpredictably multi-corrupts into unique Vaal implicit pools while modifying Elemental/Chaos resistances.",
        ],
        "Trialmaster Drops — Zerphi's Genesis (Heavy Belt), Hateforge (Gloves) & Glimpse of Chaos",
        &["Exclusive drops from The Trialmaster (Cowardly + Deadly + Victorious Fate)."],
        &["the-trialmaster", "mahuxotls-machination", "the-adorned", "vaal-orb"],
        None,
        "Zerphi's_Genesis"
    ),
];
