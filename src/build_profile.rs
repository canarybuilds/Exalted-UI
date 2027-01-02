use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::config::{builds_dir, config_dir, ensure_dirs, equipped_gear_path};
use crate::item_editor::compute_normalized_potential;
use crate::llm::ItemComparison;
use crate::parser::{build_deterministic_comparison, parse_poe2_item, ParsedPoe2Item, StatId};
use crate::trade::{
    MarketCategory, MarketSearchQuery, MarketSort, SortStatWeight, TradeStatGroup,
    WeightedStatFilter,
};

fn default_true() -> bool {
    true
}

fn default_cap_75() -> i32 {
    75
}

fn default_life_1500() -> f64 {
    1500.0
}

pub const MAX_SAVED_BUILDS: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildProfile {
    pub id: String,
    pub name: String,
    pub source_url: String,
    pub class: String,
    pub ascendancy: String,
    pub league_style: String,
    pub summary: String,
    /// Optional weapon class allowlist (empty = compare all weapon classes).
    #[serde(default)]
    pub allowed_weapons: Vec<String>,
    /// Whether offhand items (Shield, Focus, Quiver, Buckler) are compatible with this build.
    #[serde(default = "default_true")]
    pub allow_offhand: bool,
    /// Allocated keystones & build-defining ascendancy notables (e.g. `"Chaos Inoculation"`, `"Mind Over Matter"`, `"Eldritch Battery"`, `"Coal Stoker"`).
    #[serde(default)]
    pub keystones: Vec<String>,
    /// Optional PoB2 character baseline stats powering `<15 µs` delta, attribute/spirit break, and map lethality checks.
    #[serde(default)]
    pub baseline_stats: Option<BuildBaselineStats>,
    pub phases: Vec<BuildPhase>,
    pub ascendancy_mechanics: Vec<String>,
    pub stat_priorities: Vec<String>,
    pub avoid_or_low_value: Vec<String>,
    pub slot_guidance: BTreeMap<String, String>,
    pub crafting_tips: Vec<String>,
}

#[allow(dead_code)]
impl BuildProfile {
    pub fn has_keystone(&self, needle: &str) -> bool {
        let low = needle.trim().to_ascii_lowercase();
        if low.is_empty() {
            return false;
        }
        self.keystones
            .iter()
            .any(|k| k.to_ascii_lowercase().contains(&low))
            || self
                .ascendancy_mechanics
                .iter()
                .any(|m| m.to_ascii_lowercase().contains(&low))
    }

    pub fn is_chaos_inoculation(&self) -> bool {
        self.has_keystone("chaos inoculation")
            || self
                .baseline_stats
                .as_ref()
                .is_some_and(|b| (b.life - 1.0).abs() < 0.5 && b.es >= 50.0)
    }

    pub fn has_mind_over_matter(&self) -> bool {
        self.has_keystone("mind over matter")
    }

    pub fn has_eldritch_battery(&self) -> bool {
        self.has_keystone("eldritch battery")
    }

    pub fn has_coal_stoker(&self) -> bool {
        self.has_keystone("coal stoker")
    }
}

/// Persistent Multi-Build Profile Library (`~/.config/exalted-ui/builds_library.json`),
/// holding up to 16 named PoB2 / Maxroll / Mobalytics / Custom builds with `<ItemSet>` variants.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedBuildLibrary {
    pub active_build_id: String,
    pub active_variant_idx: usize,
    pub builds: Vec<ManagedBuildProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ManagedBuildProfile {
    pub id: String,
    pub label: String,
    pub class: String,
    pub ascendancy: String,
    pub level: u32,
    pub main_skill: String,
    pub keystones: Vec<String>,
    pub allowed_weapons: Vec<String>,
    pub allow_offhand: bool,
    pub variants: Vec<BuildLoadoutVariant>,
}

impl Default for ManagedBuildProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            class: "Any Class".to_string(),
            ascendancy: String::new(),
            level: 1,
            main_skill: String::new(),
            keystones: Vec::new(),
            allowed_weapons: Vec::new(),
            allow_offhand: true,
            variants: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BuildLoadoutVariant {
    pub id: String,
    pub title: String,
    pub equipped_items: BTreeMap<String, String>,
    pub baseline: BuildBaselineStats,
    pub active_supports: Vec<String>,
    pub spirit_skills: Vec<(String, u32)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildBaselineStats {
    #[serde(default = "default_life_1500")]
    pub life: f64,
    pub es: f64,
    pub mana: f64,
    pub armour: f64,
    pub evasion: f64,
    pub total_ehp: f64,
    pub full_dps: f64,
    pub str_total: i32,
    pub dex_total: i32,
    pub int_total: i32,
    pub req_str_gear_gems: i32,
    pub req_dex_gear_gems: i32,
    pub req_int_gear_gems: i32,
    pub spirit_total: i32,
    pub spirit_reserved: i32,
    pub spirit_unreserved: i32,
    #[serde(default = "default_cap_75")]
    pub fire_res_uncapped: i32,
    #[serde(default = "default_cap_75")]
    pub cold_res_uncapped: i32,
    #[serde(default = "default_cap_75")]
    pub lightning_res_uncapped: i32,
    pub chaos_res_uncapped: i32,
    #[serde(default = "default_cap_75")]
    pub max_fire_res: i32,
    #[serde(default = "default_cap_75")]
    pub max_cold_res: i32,
    #[serde(default = "default_cap_75")]
    pub max_lightning_res: i32,
    #[serde(default = "default_cap_75")]
    pub max_chaos_res: i32,
}

impl Default for BuildBaselineStats {
    fn default() -> Self {
        Self {
            life: 1500.0,
            es: 0.0,
            mana: 400.0,
            armour: 0.0,
            evasion: 0.0,
            total_ehp: 0.0,
            full_dps: 0.0,
            str_total: 0,
            dex_total: 0,
            int_total: 0,
            req_str_gear_gems: 0,
            req_dex_gear_gems: 0,
            req_int_gear_gems: 0,
            spirit_total: 100,
            spirit_reserved: 0,
            spirit_unreserved: 100,
            fire_res_uncapped: 75,
            cold_res_uncapped: 75,
            lightning_res_uncapped: 75,
            chaos_res_uncapped: 0,
            max_fire_res: 75,
            max_cold_res: 75,
            max_lightning_res: 75,
            max_chaos_res: 75,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[allow(dead_code)]
pub enum BreakSeverity {
    Amber,
    Red,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct RequirementBreakWarning {
    pub severity: BreakSeverity,
    pub short_pill: String,
    pub detail: String,
}

/// Fast `<15 µs` mathematical delta report comparing an equipped PoE2 item against a copied
/// or market-inspected candidate, including normalized `Q20 + Runes` weapon DPS, cap-aware
/// resistance relief, and red/amber **Attribute & Spirit Break Solver** alerts.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct EquippedDeltaReport {
    pub compared_slot_label: String,
    pub equipped_name: String,
    pub eff_life_delta: f64,
    pub es_delta: f64,
    pub weapon_dps_pct_delta: Option<f64>,
    pub raw_weapon_dps_pct_delta: Option<f64>,
    pub est_ehp_pct_delta: Option<f64>,
    pub resist_relief_notes: Vec<String>,
    pub resist_break_notes: Vec<String>,
    pub break_warnings: Vec<RequirementBreakWarning>,
    pub has_hard_break: bool,
    pub is_net_upgrade: bool,
    pub one_line_summary: String,
    pub popup_footer_pill: String,
    pub stat_comparison: ItemComparison,
}

/// Unified slot evaluation supporting dual `Ring 1` / `Ring 2` comparison (auto-defaulting
/// `primary` to the weaker worn ring while retaining both for a `Ring 1 | Ring 2` pill toggle).
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CandidateSlotEvaluation {
    pub primary: EquippedDeltaReport,
    pub ring1: Option<EquippedDeltaReport>,
    pub ring2: Option<EquippedDeltaReport>,
    pub default_ring_idx: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildPhase {
    pub name: String,
    pub min_level: u32,
    pub max_level: u32,
    pub weapon_type: String,
    pub main_skills: Vec<String>,
    pub focus: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EquippedGearStore {
    /// character_name (or "default") -> slot_name -> SavedEquippedItem
    pub characters: BTreeMap<String, BTreeMap<String, SavedEquippedItem>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedEquippedItem {
    pub slot: String,
    pub saved_at: String,
    pub raw_text: String,
}

pub fn default_universal_profile() -> BuildProfile {
    let mut slot_guidance = BTreeMap::new();
    slot_guidance.insert(
        "Weapon".to_string(),
        "Compare total local DPS (Physical + Elemental + Attack Speed), +Levels to Skills, Spell Damage, Cast Speed, Critical Chance, and open Rune sockets relative to your character level.".to_string(),
    );
    slot_guidance.insert(
        "Body Armour".to_string(),
        "Prioritize Maximum Life or Energy Shield, Elemental Resistances, primary defence (Armour / Evasion / ES), Spirit, and open Rune sockets.".to_string(),
    );
    slot_guidance.insert(
        "Boots".to_string(),
        "Movement Speed is top priority alongside Maximum Life/ES and Elemental Resistances.".to_string(),
    );
    slot_guidance.insert(
        "Belt".to_string(),
        "Look for Maximum Life, Strength, Resistances, Charm Slots, and Flask recovery.".to_string(),
    );
    slot_guidance.insert(
        "Amulet".to_string(),
        "High-value slot for +Levels to Skills, Spirit, Attributes, Maximum Life/ES, and Resistances.".to_string(),
    );
    slot_guidance.insert(
        "Ring".to_string(),
        "Flat added damage, Elemental/Chaos Resistances, Attributes, Maximum Life/Mana, and leech/regen.".to_string(),
    );

    BuildProfile {
        id: "default".to_string(),
        name: "Universal Path of Exile 2 Evaluator".to_string(),
        source_url: String::new(),
        class: "Any Class".to_string(),
        ascendancy: "Custom Build".to_string(),
        league_style: "Trade / SSF".to_string(),
        summary: "General-purpose Path of Exile 2 gear comparison and item evaluation profile. Customize or drop your own build TOML file into ~/.config/exalted-ui/builds/ to tailor stat priorities and weapon rules to your exact build.".to_string(),
        allowed_weapons: Vec::new(),
        allow_offhand: true,
        keystones: Vec::new(),
        baseline_stats: None,
        phases: vec![
            BuildPhase {
                name: "Campaign Leveling".to_string(),
                min_level: 1,
                max_level: 60,
                weapon_type: "Any".to_string(),
                main_skills: vec!["Build main skills".to_string()],
                focus: "Maximum Life/ES, Elemental Resistances toward 75% cap, Movement Speed on Boots, and steady weapon DPS or +Skill Level upgrades.".to_string(),
            },
            BuildPhase {
                name: "Endgame Maps & Bosses".to_string(),
                min_level: 61,
                max_level: 100,
                weapon_type: "Any".to_string(),
                main_skills: vec!["Endgame setup".to_string()],
                focus: "Capped Elemental & Chaos Resistances, high effective Life/ES pool, +Skill Levels, Spirit, and high-tier weapon/jewellery mods.".to_string(),
            },
        ],
        ascendancy_mechanics: Vec::new(),
        stat_priorities: vec![
            "1. Maximum Life / Energy Shield & Strength (1 STR = +2 Max Life)".to_string(),
            "2. Elemental Resistances (up to 75%+ cap) & Chaos Resistance".to_string(),
            "3. Movement Speed on Boots".to_string(),
            "4. Weapon Local DPS or +Levels to Skills / Spell Damage".to_string(),
            "5. Spirit, Attack/Cast Speed, and Attribute requirements".to_string(),
        ],
        avoid_or_low_value: vec![
            "Low-tier mods far behind the current character and zone level.".to_string(),
        ],
        slot_guidance,
        crafting_tips: vec![
            "Items with 2+ strong high-tier mods and open prefix/suffix room can be upgraded with Regal, Exalted, Essence, or Rune sockets.".to_string(),
        ],
    }
}

pub fn example_smith_of_kitava_profile() -> BuildProfile {
    let mut slot_guidance = BTreeMap::new();
    slot_guidance.insert(
        "Weapon".to_string(),
        "STRICTLY TWO-HANDED SWORDS ONLY (Level 1 through Endgame, Variant 1 Sword build). NEVER recommend Bows, Crossbows, Daggers, Claws, Wands, Staves, Sceptres, Quarterstaves, Spears, Flails, Axes, Maces, or One-Handed Swords — immediately mark ALL non-Two-Handed-Sword weapons as NOT_FOR_BUILD with disposal advice (Salvage if sockets/quality, Disenchant if Magic/Rare, or Sell to NPC for Gold). For Two-Handed Swords: prioritize Local % Increased Physical Damage, Added Physical/Fire Damage, Attack Speed, +Levels to Melee Skills, and Iron Rune sockets.".to_string(),
    );
    slot_guidance.insert(
        "Body Armour".to_string(),
        "CRITICAL SMITH OF KITAVA RULE: Before allocating Smith's Masterwork (early campaign), prefer Rare/Magic Armour (STR) chests with high Maximum Life, Fire Resistance, and Armour. Energy Shield or Evasion chests (like Robes or Coats) are still wearable — ALWAYS compare them side-by-side and rate honestly (usually SKIP/SIDEGRADE unless Life/Res beats current gear, NEVER NOT_FOR_BUILD). ONCE Smith's Masterwork is allocated, you can ONLY wear a NORMAL (white) Body Armour (gains +200 Armour per connected Notable passive + Kitavan Engravings)!".to_string(),
    );
    slot_guidance.insert(
        "Helm".to_string(),
        "Armour (STR) base preferred, Maximum Life, Fire Resistance (worth 2x total elemental res with Coal Stoker), Strength, Chaos Resistance later. ES/Evasion helms (like Circlets or Hoods) are still wearable — ALWAYS compare them side-by-side and rate honestly (SKIP/SIDEGRADE/UPGRADE based on Life/Res/stats, NEVER NOT_FOR_BUILD).".to_string(),
    );
    slot_guidance.insert(
        "Gloves".to_string(),
        "Armour (STR) base preferred, Added Physical or Fire Damage to Attacks, Attack Speed, Maximum Life, Fire Resistance, Strength, +Levels to Melee Skills (later).".to_string(),
    );
    slot_guidance.insert(
        "Boots".to_string(),
        "Movement Speed is MANDATORY (10% early Act 1, 15-20% Act 2-3, 25-35% endgame — Cyclone speed and HC survival depend heavily on move speed!). Pair with Maximum Life, Fire Resistance, Strength, and Armour.".to_string(),
    );
    slot_guidance.insert(
        "Belt".to_string(),
        "Maximum Life, Strength, Fire Resistance, Charm slots (+1/+2 Charm slots are huge in PoE2 HC!), Flask recovery/charges, Armour.".to_string(),
    );
    slot_guidance.insert(
        "Amulet".to_string(),
        "Maximum Life, Strength (and Dex/Int only as needed for 2H Sword/Cyclone/Support requirements), Fire Resistance, +Levels to Melee Skills or Fire Skills, Life Regeneration, Spirit.".to_string(),
    );
    slot_guidance.insert(
        "Ring".to_string(),
        "Added Physical or Fire Damage to Attacks, Maximum Life, Fire Resistance (top resistance stat via Coal Stoker!), Strength/Dex/Int to fix attribute requirements, Life Leech or Life on Kill, Mana Leech/Regen if Cyclone feels mana-hungry.".to_string(),
    );
    slot_guidance.insert(
        "Offhand / Shield / Quiver / Focus".to_string(),
        "NOT USED — this is a Two-Handed Sword build (offhand slot is empty). Mark ALL Shields, Bucklers, Quivers, and Foci as NOT_FOR_BUILD with disposal advice (Salvage / Disenchant / Sell to NPC).".to_string(),
    );

    BuildProfile {
        id: "fire-cyclone-smith-of-kitava".to_string(),
        name: "Blazeworks TV — [1.0] SSF Fire Spin2Win / Fire Cyclone Smith of Kitava (2H Sword Variant 1)".to_string(),
        source_url: "https://mobalytics.gg/poe-2/builds/blazeworks-tv-fire-cyclone-smith-of-kitava?ws-ngf5-f7d82102-7e77-4a44-ad24-33b67e8ae7bf=activeVariantId%2C1".to_string(),
        class: "Warrior".to_string(),
        ascendancy: "Smith of Kitava".to_string(),
        league_style: "HC SSF / SSF (survival first; strictly Two-Handed Sword melee build)".to_string(),
        summary: "Tanky SSF/HC Warrior strictly using TWO-HANDED SWORDS from Act 1 through Endgame (Variant 1). Levels with Two-Handed Sword melee/fire skills in Acts 1-2, then unlocks Cyclone + Smith of Kitava Fire Spell on Hit (Detonate Dead) at Lv 23 for screen-wide fire clear and Worldcutter + Echoing Strikes for bosses. Stacks Life, Armour, Strength, and Fire Resistance (cascading into Cold/Lightning via Coal Stoker and Max Res via Forged in Flame).".to_string(),
        allowed_weapons: vec!["Two Hand Sword".to_string(), "One Hand Sword".to_string()],
        allow_offhand: false,
        keystones: vec!["Coal Stoker".to_string()],
        baseline_stats: None,
        phases: vec![
            BuildPhase {
                name: "Early Campaign — 2H Sword Leveling".to_string(),
                min_level: 1,
                max_level: 22,
                weapon_type: "Two-Handed Sword ONLY".to_string(),
                main_skills: vec![
                    "Two-Handed Sword melee leveling (Sword Strike / Cleave / Fire melee skills)".to_string(),
                    "Infernal Cry".to_string(),
                ],
                focus: "Highest Physical/Fire DPS Two-Handed Sword, Maximum Life, Strength (1 STR = +2 Life), Fire Resistance, Movement Speed on Boots, Armour. Ignore all non-2H-Sword weapons.".to_string(),
            },
            BuildPhase {
                name: "Mid Campaign — Fire Cyclone Pivot".to_string(),
                min_level: 23,
                max_level: 50,
                weapon_type: "Two-Handed Sword ONLY (high Phys/Fire DPS + Attack Speed)".to_string(),
                main_skills: vec![
                    "Cyclone".to_string(),
                    "Fire Spell on Hit -> Detonate Dead".to_string(),
                    "Worldcutter + Echoing Strikes (bosses)".to_string(),
                    "Infernal Cry".to_string(),
                ],
                focus: "Core Two-Handed Sword Cyclone spin-to-win clear + Detonate Dead procs; Coal Stoker so Fire Res covers Cold/Lightning; watch Dexterity/Intelligence requirements for 2H Swords & Fire spells.".to_string(),
            },
            BuildPhase {
                name: "Endgame — Smith of Kitava Maps & Bosses".to_string(),
                min_level: 51,
                max_level: 100,
                weapon_type: "Endgame Two-Handed Sword ONLY (high local Phys/Fire, Attack Speed, +Melee Levels)".to_string(),
                main_skills: vec![
                    "Cyclone + Fire Spell on Hit (Detonate Dead)".to_string(),
                    "Worldcutter + Echoing Strikes".to_string(),
                ],
                focus: "Push Maximum Fire Resistance (Forged in Flame applies to Cold & Lightning up toward 90% cap!), massive Life + Strength + Armour, Smith's Masterwork Normal Body Armour + Kitavan Engravings, Chaos Resistance, high-DPS 2H Sword.".to_string(),
            },
        ],
        ascendancy_mechanics: vec![
            "Coal Stoker: Modifiers to Fire Resistance ALSO grant Cold and Lightning Resistance at 50% of their value -> +30% Fire Res effectively equals +30% Fire, +15% Cold, +15% Lightning (+60% total elemental res — worth 2x a normal single resistance roll!).".to_string(),
            "Forged in Flame: Modifiers to Maximum Fire Resistance ALSO grant Maximum Cold and Lightning Resistance — makes +Max Fire Res insanely valuable.".to_string(),
            "Smith's Masterwork: Restricts Body Armour to NORMAL (white) rarity only, granting +200 Armour per connected Notable passive allocated plus Kitavan Engraving body armour bonuses.".to_string(),
            "Heat of the Forge / Fire Spell on Hit: Melee hits trigger socketed Fire Spells (Detonate Dead) with strong fire scaling — melee attack speed and hit reliability fuel both Cyclone and triggered fire explosions.".to_string(),
        ],
        stat_priorities: vec![
            "1. Maximum Life & Strength (1 Strength = +2 Max Life + gear/gem requirements)".to_string(),
            "2. Fire Resistance (doubles as Cold + Lightning via Coal Stoker) & +Max Fire Resistance (via Forged in Flame)".to_string(),
            "3. Two-Handed Sword Local DPS: High Physical Damage, % Increased Physical Damage, Added Fire/Phys Damage, Attack Speed".to_string(),
            "4. Armour & Physical Mitigation (especially in HC SSF)".to_string(),
            "5. Movement Speed on Boots (mandatory for Cyclone smoothness and dodging)".to_string(),
            "6. Dexterity/Intelligence only as needed for 2H Sword, Cyclone, and Fire Spell gem requirements; Spirit on Amulet; Life/Mana sustain".to_string(),
            "7. Chaos Resistance (increasingly important from Act 3+ and maps in HC)".to_string(),
        ],
        avoid_or_low_value: vec![
            "ANY weapon that is NOT a Two-Handed Sword (NO Bows, Crossbows, Wands, Staves, Sceptres, Daggers, Claws, Quarterstaves, Spears, Flails, Maces, Axes, One-Handed Swords) -> ALWAYS verdict NOT_FOR_BUILD!".to_string(),
            "ANY offhand (Shields, Bucklers, Quivers, Foci) -> ALWAYS verdict NOT_FOR_BUILD (2H Sword build uses no offhand)!".to_string(),
            "Pure Energy Shield or pure Evasion armour bases (Robes, Circlets, Hoods, Slippers) are lower priority for an Armour Warrior, but they ARE still wearable — compare them side-by-side and grade them normally (SKIP / SIDEGRADE / UPGRADE based on Life, Res, Move Speed, or utility), NEVER mark wearable armour as NOT_FOR_BUILD!".to_string(),
            "Minion damage, Spell-only caster stats, Cold/Lightning weapon scaling, or glass-cannon trades that drop Life/Res in HC SSF.".to_string(),
            "Rare/Unique Body Armours AFTER Smith's Masterwork is allocated (cannot be worn with Smith's Masterwork!).".to_string(),
        ],
        slot_guidance,
        crafting_tips: vec![
            "In SSF, an item with 2 strong mods (e.g. high Life + Fire Res, or Move Speed + Life) and open prefix/suffix slots can be CRAFTABLE with Regal/Exalt/Essence/Runes.".to_string(),
            "Iron Runes (+20% local Physical Damage) in a 2-socket Two-Handed Sword massively boost Attack DPS.".to_string(),
            "Desert Runes (+Fire Res) are DOUBLE value once Coal Stoker is allocated!".to_string(),
        ],
    }
}

pub fn ensure_default_profile() -> Result<PathBuf> {
    ensure_dirs()?;
    let default_path = builds_dir().join("default.toml");
    if !default_path.exists() {
        let text = toml::to_string_pretty(&default_universal_profile())?;
        fs::write(&default_path, text)?;
    }
    let example_path = builds_dir().join("fire-cyclone-smith-of-kitava.toml");
    if !example_path.exists() {
        let text = toml::to_string_pretty(&example_smith_of_kitava_profile())?;
        fs::write(&example_path, text)?;
    }
    Ok(default_path)
}

pub fn load_build_profile(active_build: &str) -> Result<BuildProfile> {
    ensure_default_profile()?;
    let trimmed = active_build.trim();
    let is_safe_name = !trimmed.is_empty()
        && !trimmed.contains("..")
        && !trimmed.contains('/')
        && !trimmed.contains('\\');
    let path = if is_safe_name {
        let direct = builds_dir().join(format!("{trimmed}.toml"));
        if direct.exists() {
            direct
        } else {
            return Ok(default_universal_profile());
        }
    } else {
        let explicit = PathBuf::from(trimmed);
        if explicit.is_file() && explicit.extension().and_then(|e| e.to_str()) == Some("toml") {
            explicit
        } else {
            return Ok(default_universal_profile());
        }
    };
    let raw = fs::read_to_string(&path)
        .with_context(|| format!("failed reading build profile {}", path.display()))?;
    let profile: BuildProfile = toml::from_str(&raw)
        .with_context(|| format!("failed parsing build profile {}", path.display()))?;
    Ok(profile)
}

pub fn load_equipped_store() -> EquippedGearStore {
    let path = equipped_gear_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(store) = serde_json::from_str(&raw) {
            return store;
        }
    }
    EquippedGearStore::default()
}

pub fn save_equipped_item(character: &str, slot: &str, raw_text: &str) -> Result<()> {
    ensure_dirs()?;
    let mut store = load_equipped_store();
    let char_key = if character.trim().is_empty() {
        "default".to_string()
    } else {
        character.trim().to_string()
    };
    let entry = SavedEquippedItem {
        slot: slot.to_string(),
        saved_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        raw_text: raw_text.to_string(),
    };
    store
        .characters
        .entry(char_key)
        .or_default()
        .insert(slot.to_string(), entry);
    let path = equipped_gear_path();
    fs::write(path, serde_json::to_string_pretty(&store)?)?;
    Ok(())
}

#[allow(dead_code)]
pub fn builds_library_path() -> PathBuf {
    config_dir().join("builds_library.json")
}

#[allow(dead_code)]
pub fn load_build_library() -> SavedBuildLibrary {
    let path = builds_library_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(lib) = serde_json::from_str::<SavedBuildLibrary>(&raw) {
            return lib;
        }
    }
    SavedBuildLibrary::default()
}

#[allow(dead_code)]
pub fn save_build_library(lib: &SavedBuildLibrary) -> Result<()> {
    ensure_dirs()?;
    let path = builds_library_path();
    fs::write(path, serde_json::to_string_pretty(lib)?)?;
    Ok(())
}

#[allow(dead_code)]
impl ManagedBuildProfile {
    pub fn variant_or_first(&self, idx: usize) -> Option<&BuildLoadoutVariant> {
        self.variants.get(idx).or_else(|| self.variants.first())
    }

    /// Project a `ManagedBuildProfile` + selected `<ItemSet>` variant into an authoritative `BuildProfile`.
    pub fn to_build_profile(&self, variant_idx: usize) -> BuildProfile {
        let variant = self.variant_or_first(variant_idx);
        let mut base = default_universal_profile();
        base.id = self.id.clone();
        base.name = match variant {
            Some(v) if !v.title.is_empty() && self.variants.len() > 1 => {
                format!("{} [{}]", self.label, v.title)
            }
            _ => self.label.clone(),
        };
        base.class = self.class.clone();
        base.ascendancy = if self.ascendancy.is_empty() {
            "Unascended".to_string()
        } else {
            self.ascendancy.clone()
        };
        base.allowed_weapons = self.allowed_weapons.clone();
        base.allow_offhand = self.allow_offhand;
        base.keystones = self.keystones.clone();
        base.baseline_stats = variant.map(|v| v.baseline.clone());
        base
    }
}

#[allow(dead_code)]
impl SavedBuildLibrary {
    pub fn active_build(&self) -> Option<&ManagedBuildProfile> {
        if !self.active_build_id.is_empty() {
            if let Some(b) = self.builds.iter().find(|b| b.id == self.active_build_id) {
                return Some(b);
            }
        }
        self.builds.first()
    }

    pub fn active_variant(&self) -> Option<&BuildLoadoutVariant> {
        let b = self.active_build()?;
        b.variant_or_first(self.active_variant_idx)
    }

    pub fn active_build_profile(&self) -> Option<BuildProfile> {
        let b = self.active_build()?;
        Some(b.to_build_profile(self.active_variant_idx))
    }

    /// Upsert a build (by `id`), activate it + `variant_idx`, and enforce the 16-build library cap.
    pub fn upsert_and_activate(&mut self, build: ManagedBuildProfile, variant_idx: usize) {
        let id = build.id.clone();
        let clamped_var = if build.variants.is_empty() {
            0
        } else {
            variant_idx.min(build.variants.len() - 1)
        };
        if let Some(existing) = self.builds.iter_mut().find(|b| b.id == id) {
            *existing = build;
        } else {
            if self.builds.len() >= MAX_SAVED_BUILDS {
                if let Some(drop_pos) = self
                    .builds
                    .iter()
                    .position(|b| b.id != self.active_build_id)
                {
                    self.builds.remove(drop_pos);
                } else {
                    self.builds.remove(0);
                }
            }
            self.builds.push(build);
        }
        self.active_build_id = id;
        self.active_variant_idx = clamped_var;
    }

    pub fn set_active_build(&mut self, build_id: &str) -> bool {
        if let Some(b) = self.builds.iter().find(|b| b.id == build_id) {
            self.active_build_id = b.id.clone();
            if self.active_variant_idx >= b.variants.len() {
                self.active_variant_idx = 0;
            }
            true
        } else {
            false
        }
    }

    pub fn set_active_variant(&mut self, variant_idx: usize) -> bool {
        let Some(b) = self.active_build() else {
            return false;
        };
        if variant_idx < b.variants.len() {
            self.active_variant_idx = variant_idx;
            true
        } else {
            false
        }
    }

    pub fn rename_build(&mut self, build_id: &str, new_label: &str) -> bool {
        let trimmed = new_label.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(b) = self.builds.iter_mut().find(|b| b.id == build_id) {
            b.label = trimmed.to_string();
            true
        } else {
            false
        }
    }

    pub fn remove_build(&mut self, build_id: &str) -> bool {
        let before = self.builds.len();
        self.builds.retain(|b| b.id != build_id);
        if self.builds.len() == before {
            return false;
        }
        if self.active_build_id == build_id {
            self.active_build_id = self
                .builds
                .first()
                .map(|b| b.id.clone())
                .unwrap_or_default();
            self.active_variant_idx = 0;
        }
        true
    }

    /// Persist `builds_library.json`, write active `BuildProfile` TOML to `builds_dir()`,
    /// and sync active variant's equipped gear into `EquippedGearStore` under BOTH the build label
    /// AND `"default"` so F9 Gear Compare, Price Check, and Live Market always match worn gear!
    pub fn sync_active_to_disk(&self) -> Result<()> {
        save_build_library(self)?;
        if let Some(b) = self.active_build() {
            let prof = b.to_build_profile(self.active_variant_idx);
            if !prof.id.is_empty()
                && !prof.id.contains("..")
                && !prof.id.contains('/')
                && !prof.id.contains('\\')
            {
                let toml_path = builds_dir().join(format!("{}.toml", prof.id));
                if let Ok(serialized) = toml::to_string_pretty(&prof) {
                    let _ = fs::write(toml_path, serialized);
                }
            }
            if let Some(var) = b.variant_or_first(self.active_variant_idx) {
                sync_equipped_map_to_store(&b.label, &var.equipped_items)?;
            }
        }
        Ok(())
    }

    /// Unified Equipped Gear Lookup (`<5 µs`):
    /// 1) Active `SavedBuildLibrary` variant (`equipped_items`),
    /// 2) `EquippedGearStore[char_name]`,
    /// 3) `EquippedGearStore["default"]`.
    ///
    /// For `Ring` candidates, returns BOTH `("Ring 1", r1)` and `("Ring 2", r2)` whenever present!
    pub fn resolve_equipped_for_slot(
        &self,
        slot: &str,
        char_name: Option<&str>,
        store: &EquippedGearStore,
    ) -> Vec<(String, ParsedPoe2Item)> {
        let is_ring = matches!(slot, "Ring" | "Ring 1" | "Ring 2");
        if let Some(var) = self.active_variant() {
            if !var.equipped_items.is_empty() {
                let mut out = Vec::new();
                if is_ring {
                    if let Some(r1) = var
                        .equipped_items
                        .get("Ring")
                        .or_else(|| var.equipped_items.get("Ring 1"))
                    {
                        out.push(("Ring 1".to_string(), parse_poe2_item(r1, None)));
                    }
                    if let Some(r2) = var.equipped_items.get("Ring 2") {
                        out.push(("Ring 2".to_string(), parse_poe2_item(r2, None)));
                    }
                } else if let Some(raw) = var.equipped_items.get(slot) {
                    out.push((slot.to_string(), parse_poe2_item(raw, None)));
                }
                if !out.is_empty() {
                    return out;
                }
            }
        }

        let char_slots = char_name
            .filter(|s| !s.trim().is_empty())
            .and_then(|c| store.characters.get(c))
            .or_else(|| store.characters.get("default"));

        let mut out = Vec::new();
        if let Some(slots) = char_slots {
            if is_ring {
                if let Some(r1) = slots.get("Ring").or_else(|| slots.get("Ring 1")) {
                    out.push(("Ring 1".to_string(), parse_poe2_item(&r1.raw_text, None)));
                }
                if let Some(r2) = slots.get("Ring 2") {
                    out.push(("Ring 2".to_string(), parse_poe2_item(&r2.raw_text, None)));
                }
            } else if let Some(item) = slots.get(slot) {
                out.push((slot.to_string(), parse_poe2_item(&item.raw_text, None)));
            }
        }
        out
    }

    /// Evaluate a copied or market-listed candidate item against the active build variant
    /// (or fallback `EquippedGearStore`), automatically comparing `Ring` candidates against
    /// BOTH `Ring 1` and `Ring 2` and running the `<15 µs` Attribute & Spirit Break Solver.
    pub fn evaluate_candidate(
        &self,
        candidate: &ParsedPoe2Item,
        char_name: Option<&str>,
        store: &EquippedGearStore,
    ) -> Option<CandidateSlotEvaluation> {
        let eq_list = self.resolve_equipped_for_slot(&candidate.slot, char_name, store);
        if eq_list.is_empty() {
            return None;
        }
        let active_build = self.active_build();
        let active_var = self.active_variant();
        let baseline = active_var.map(|v| &v.baseline);
        let keystones: &[String] = active_build
            .map(|b| b.keystones.as_slice())
            .unwrap_or(&[]);
        let spirit_skills: &[(String, u32)] = active_var
            .map(|v| v.spirit_skills.as_slice())
            .unwrap_or(&[]);

        if eq_list.len() >= 2 && matches!(candidate.slot.as_str(), "Ring" | "Ring 1" | "Ring 2") {
            let rep1 = evaluate_single_slot_delta(
                &eq_list[0].0,
                &eq_list[0].1,
                candidate,
                baseline,
                keystones,
                spirit_skills,
            );
            let rep2 = evaluate_single_slot_delta(
                &eq_list[1].0,
                &eq_list[1].1,
                candidate,
                baseline,
                keystones,
                spirit_skills,
            );
            // Default to the ring where swapping gives the cleanest / largest net upgrade!
            let score1 = delta_upgrade_rank_score(&rep1);
            let score2 = delta_upgrade_rank_score(&rep2);
            let (primary, default_ring_idx) = if score2 > score1 {
                (rep2.clone(), 2)
            } else {
                (rep1.clone(), 1)
            };
            Some(CandidateSlotEvaluation {
                primary,
                ring1: Some(rep1),
                ring2: Some(rep2),
                default_ring_idx,
            })
        } else {
            let rep = evaluate_single_slot_delta(
                &eq_list[0].0,
                &eq_list[0].1,
                candidate,
                baseline,
                keystones,
                spirit_skills,
            );
            let ring1 = (eq_list[0].0 == "Ring 1").then(|| rep.clone());
            let ring2 = (eq_list[0].0 == "Ring 2").then(|| rep.clone());
            let default_ring_idx = if eq_list[0].0 == "Ring 2" { 2 } else { 1 };
            Some(CandidateSlotEvaluation {
                primary: rep,
                ring1,
                ring2,
                default_ring_idx,
            })
        }
    }
}

fn sync_equipped_map_to_store(
    profile_label: &str,
    equipped_map: &BTreeMap<String, String>,
) -> Result<()> {
    ensure_dirs()?;
    let mut store = load_equipped_store();
    let now_str = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let mut targets = vec!["default".to_string()];
    if !profile_label.trim().is_empty() && profile_label.trim() != "default" {
        targets.push(profile_label.trim().to_string());
    }
    for key in targets {
        let map = store.characters.entry(key).or_default();
        map.clear();
        for (slot, raw_text) in equipped_map {
            map.insert(
                slot.clone(),
                SavedEquippedItem {
                    slot: slot.clone(),
                    saved_at: now_str.clone(),
                    raw_text: raw_text.clone(),
                },
            );
        }
    }
    fs::write(equipped_gear_path(), serde_json::to_string_pretty(&store)?)?;
    Ok(())
}

fn item_granted_attributes(item: &ParsedPoe2Item) -> (i32, i32, i32) {
    let all = item
        .stats
        .get(&StatId::AllAttributes)
        .copied()
        .unwrap_or(0.0)
        .round() as i32;
    let s = item
        .stats
        .get(&StatId::Strength)
        .copied()
        .unwrap_or(0.0)
        .round() as i32
        + all;
    let d = item
        .stats
        .get(&StatId::Dexterity)
        .copied()
        .unwrap_or(0.0)
        .round() as i32
        + all;
    let i = item
        .stats
        .get(&StatId::Intelligence)
        .copied()
        .unwrap_or(0.0)
        .round() as i32
        + all;
    (s, d, i)
}

fn candidate_effective_attr_reqs(cand: &ParsedPoe2Item) -> (i32, i32, i32) {
    let red_pct = (cand
        .stats
        .get(&StatId::ReducedAttrReqs)
        .copied()
        .unwrap_or(0.0)
        / 100.0)
        .clamp(0.0, 0.90);
    let scale = |r: Option<u16>| -> i32 {
        r.map(|v| ((v as f64) * (1.0 - red_pct)).ceil() as i32)
            .unwrap_or(0)
    };
    (scale(cand.req_str), scale(cand.req_dex), scale(cand.req_int))
}

fn has_keystone_in_slice(keystones: &[String], needle_low: &str) -> bool {
    keystones
        .iter()
        .any(|k| k.to_ascii_lowercase().contains(needle_low))
}

/// Core `<15 µs` pure-Rust delta & requirement solver comparing `equipped` vs `candidate`.
#[allow(dead_code)]
pub fn evaluate_single_slot_delta(
    slot_label: &str,
    equipped: &ParsedPoe2Item,
    candidate: &ParsedPoe2Item,
    baseline: Option<&BuildBaselineStats>,
    keystones: &[String],
    spirit_skills: &[(String, u32)],
) -> EquippedDeltaReport {
    let stat_comparison = build_deterministic_comparison(Some(equipped), None, candidate);
    let eff_life_delta = candidate.effective_life() - equipped.effective_life();
    let eq_es = equipped
        .stats
        .get(&StatId::EnergyShield)
        .copied()
        .unwrap_or(0.0);
    let cand_es = candidate
        .stats
        .get(&StatId::EnergyShield)
        .copied()
        .unwrap_or(0.0);
    let es_delta = cand_es - eq_es;

    // Normalized `Q20% + max Iron Runes` weapon DPS comparison!
    let eq_raw_dps = equipped
        .stats
        .get(&StatId::TotalDps)
        .copied()
        .unwrap_or(0.0);
    let cand_raw_dps = candidate
        .stats
        .get(&StatId::TotalDps)
        .copied()
        .unwrap_or(0.0);
    let raw_weapon_dps_pct_delta = if candidate.slot == "Weapon" && eq_raw_dps > 1.0 && cand_raw_dps > 1.0 {
        Some(((cand_raw_dps - eq_raw_dps) / eq_raw_dps) * 100.0)
    } else {
        None
    };

    let weapon_dps_pct_delta = if candidate.slot == "Weapon" {
        match (
            compute_normalized_potential(equipped),
            compute_normalized_potential(candidate),
        ) {
            (Some(eq_p), Some(cand_p)) if eq_p.max_potential_dps > 1.0 && cand_p.max_potential_dps > 1.0 => {
                Some(((cand_p.max_potential_dps - eq_p.max_potential_dps) / eq_p.max_potential_dps) * 100.0)
            }
            _ => raw_weapon_dps_pct_delta,
        }
    } else {
        None
    };

    let is_ci = has_keystone_in_slice(keystones, "chaos inoculation")
        || baseline.is_some_and(|b| (b.life - 1.0).abs() < 0.5 && b.es >= 50.0);
    let is_coal_stoker = has_keystone_in_slice(keystones, "coal stoker");

    let mut resist_relief_notes = Vec::new();
    let mut resist_break_notes = Vec::new();
    let mut break_warnings = Vec::new();
    let mut est_ehp_pct_delta = None;

    if let Some(base) = baseline {
        // 1) Attribute & Spirit Break Solver
        let (eq_str, eq_dex, eq_int) = item_granted_attributes(equipped);
        let (cand_str, cand_dex, cand_int) = item_granted_attributes(candidate);
        let (creq_str, creq_dex, creq_int) = candidate_effective_attr_reqs(candidate);

        for (attr_lbl, base_tot, base_req, eq_g, cand_g, cand_r) in [
            ("STR", base.str_total, base.req_str_gear_gems, eq_str, cand_str, creq_str),
            ("DEX", base.dex_total, base.req_dex_gear_gems, eq_dex, cand_dex, creq_dex),
            ("INT", base.int_total, base.req_int_gear_gems, eq_int, cand_int, creq_int),
        ] {
            if base_tot > 0 || base_req > 0 || cand_r > 0 {
                let post_attr = base_tot - eq_g + cand_g;
                let post_req = base_req.max(cand_r);
                if post_req > 0 && base_tot > 0 && post_attr < post_req {
                    let short = post_req - post_attr;
                    let pill = format!("Breaks {attr_lbl} Req (-{short} {attr_lbl} short; need {post_req})");
                    break_warnings.push(RequirementBreakWarning {
                        severity: BreakSeverity::Red,
                        short_pill: pill.clone(),
                        detail: format!(
                            "Swapping {} changes {attr_lbl} from {base_tot} -> {post_attr}, below required {post_req}",
                            slot_label
                        ),
                    });
                }
            }
        }

        let eq_spirit = equipped
            .stats
            .get(&StatId::Spirit)
            .copied()
            .unwrap_or(0.0)
            .round() as i32;
        let cand_spirit = candidate
            .stats
            .get(&StatId::Spirit)
            .copied()
            .unwrap_or(0.0)
            .round() as i32;
        let post_spirit = base.spirit_total - eq_spirit + cand_spirit;
        if base.spirit_reserved > 0 && post_spirit < base.spirit_reserved {
            let disabled_hint = spirit_skills
                .first()
                .map(|(s, _)| s.as_str())
                .unwrap_or("Herald/Meta Gem");
            let pill = format!(
                "Breaks Spirit Budget ({post_spirit}/{} Spirit -> disables {disabled_hint})",
                base.spirit_reserved
            );
            break_warnings.push(RequirementBreakWarning {
                severity: BreakSeverity::Red,
                short_pill: pill,
                detail: format!(
                    "Spirit drops from {} -> {post_spirit}, below reserved {} Spirit",
                    base.spirit_total, base.spirit_reserved
                ),
            });
        }

        // 2) Cap-aware & Keystone-aware Resistance Relief / Uncap Solver
        let d_fire = (candidate.stats.get(&StatId::FireRes).copied().unwrap_or(0.0)
            - equipped.stats.get(&StatId::FireRes).copied().unwrap_or(0.0))
        .round() as i32;
        let raw_d_cold = (candidate.stats.get(&StatId::ColdRes).copied().unwrap_or(0.0)
            - equipped.stats.get(&StatId::ColdRes).copied().unwrap_or(0.0))
        .round() as i32;
        let raw_d_light = (candidate
            .stats
            .get(&StatId::LightningRes)
            .copied()
            .unwrap_or(0.0)
            - equipped
                .stats
                .get(&StatId::LightningRes)
                .copied()
                .unwrap_or(0.0))
        .round() as i32;
        let coal_cascade = if is_coal_stoker { d_fire / 2 } else { 0 };
        let d_cold = raw_d_cold + coal_cascade;
        let d_light = raw_d_light + coal_cascade;
        let d_chaos = (candidate.stats.get(&StatId::ChaosRes).copied().unwrap_or(0.0)
            - equipped.stats.get(&StatId::ChaosRes).copied().unwrap_or(0.0))
        .round() as i32;
        let d_max_fire = (candidate
            .stats
            .get(&StatId::MaxFireRes)
            .copied()
            .unwrap_or(0.0)
            - equipped
                .stats
                .get(&StatId::MaxFireRes)
                .copied()
                .unwrap_or(0.0))
        .round() as i32;

        let res_rows = [
            ("Fire", base.fire_res_uncapped, base.max_fire_res + d_max_fire, d_fire, false),
            ("Cold", base.cold_res_uncapped, base.max_cold_res, d_cold, false),
            ("Lightning", base.lightning_res_uncapped, base.max_lightning_res, d_light, false),
            ("Chaos", base.chaos_res_uncapped, base.max_chaos_res, d_chaos, is_ci),
        ];

        for (rname, before, cap, delta_r, skip_ci) in res_rows {
            if skip_ci || delta_r == 0 {
                continue;
            }
            let after = before + delta_r;
            if before < cap && delta_r > 0 {
                let deficit_before = before - cap; // negative, e.g. -17
                if after >= cap {
                    resist_relief_notes.push(format!(
                        "Fixes {rname} Res deficit ({deficit_before}% → Capped {cap}%)"
                    ));
                } else {
                    resist_relief_notes.push(format!(
                        "Relieves {rname} Res ({before}% → {after}%/{cap}%)"
                    ));
                }
            } else if before >= cap && after < cap && rname != "Chaos" {
                let msg = format!("Uncaps {rname} Res ({before}% -> {after}% < {cap}%)");
                resist_break_notes.push(msg.clone());
                break_warnings.push(RequirementBreakWarning {
                    severity: BreakSeverity::Amber,
                    short_pill: msg.clone(),
                    detail: msg,
                });
            }
        }

        // 3) Approximate EHP % delta
        let pool_before = if is_ci {
            base.es.max(100.0)
        } else {
            (base.life + base.es).max(200.0)
        };
        let pool_gain = if is_ci { es_delta } else { eff_life_delta + es_delta };
        if pool_gain.abs() >= 5.0 {
            est_ehp_pct_delta = Some((pool_gain / pool_before) * 100.0);
        }
    }

    let has_hard_break = break_warnings
        .iter()
        .any(|w| w.severity == BreakSeverity::Red);

    let primary_positive = weapon_dps_pct_delta.is_some_and(|d| d >= 1.5)
        || (!is_ci && eff_life_delta >= 25.0)
        || es_delta >= 35.0
        || !resist_relief_notes.is_empty();
    let is_net_upgrade = primary_positive && !has_hard_break && resist_break_notes.is_empty();

    // Build crisp 1-line summary bar (`+142 Eff. Life · +11.4% DPS · Fixes Cold Res! · ⚠ -14 INT short`)
    let mut parts: Vec<String> = Vec::new();
    if !is_ci && eff_life_delta.abs() >= 1.0 {
        let sign = if eff_life_delta >= 0.0 { "+" } else { "−" };
        parts.push(format!("{sign}{:.0} Eff. Life", eff_life_delta.abs()));
    }
    if es_delta.abs() >= 1.0 {
        let sign = if es_delta >= 0.0 { "+" } else { "−" };
        parts.push(format!("{sign}{:.0} ES", es_delta.abs()));
    }
    if let Some(dps_pct) = weapon_dps_pct_delta {
        if dps_pct.abs() >= 0.2 {
            let sign = if dps_pct >= 0.0 { "+" } else { "−" };
            parts.push(format!("{sign}{:.1}% DPS", dps_pct.abs()));
        }
    }
    if let Some(first_relief) = resist_relief_notes.first() {
        let short_rel = first_relief
            .split('(')
            .next()
            .unwrap_or(first_relief)
            .trim();
        parts.push(short_rel.to_string());
    }
    for bw in break_warnings.iter().take(2) {
        parts.push(format!("⚠ {}", bw.short_pill));
    }
    if parts.is_empty() {
        parts.push(format!("vs {}: Sidegrade", slot_label));
    }
    let one_line_summary = parts.join(" · ");

    let popup_footer_pill = if let Some(red) = break_warnings
        .iter()
        .find(|w| w.severity == BreakSeverity::Red)
    {
        if red.short_pill.contains("Spirit") {
            "⚠ Breaks Spirit".to_string()
        } else {
            let tok = red.short_pill.split('(').next().unwrap_or(&red.short_pill).trim();
            format!("⚠ {tok}")
        }
    } else if let Some(dps_pct) = weapon_dps_pct_delta.filter(|&d| d >= 2.0) {
        format!("UPGRADE +{dps_pct:.1}% DPS")
    } else if !resist_relief_notes.is_empty() && eff_life_delta >= 0.0 {
        "UPGRADE · Fixes Res".to_string()
    } else if eff_life_delta >= 35.0 {
        format!("UPGRADE +{:.0} Eff. Life", eff_life_delta)
    } else if es_delta >= 45.0 {
        format!("UPGRADE +{:.0} ES", es_delta)
    } else if let Some(amb) = break_warnings.first() {
        format!("⚠ {}", amb.short_pill)
    } else {
        format!("vs {slot_label} · Checked")
    };

    EquippedDeltaReport {
        compared_slot_label: slot_label.to_string(),
        equipped_name: equipped.display_title(),
        eff_life_delta,
        es_delta,
        weapon_dps_pct_delta,
        raw_weapon_dps_pct_delta,
        est_ehp_pct_delta,
        resist_relief_notes,
        resist_break_notes,
        break_warnings,
        has_hard_break,
        is_net_upgrade,
        one_line_summary,
        popup_footer_pill,
        stat_comparison,
    }
}

fn delta_upgrade_rank_score(rep: &EquippedDeltaReport) -> f64 {
    let mut s = rep.eff_life_delta + rep.es_delta * 1.1;
    if let Some(d) = rep.weapon_dps_pct_delta {
        s += d * 12.0;
    }
    s += (rep.resist_relief_notes.len() as f64) * 80.0;
    s -= (rep.resist_break_notes.len() as f64) * 95.0;
    if rep.has_hard_break {
        s -= 500.0;
    }
    s
}

/// Static system prompt designed for Inception Labs prompt caching (90% discount).
/// Contains universal PoE2 stat conversion math + the active build blueprint.
pub fn build_cached_system_prompt(profile: &BuildProfile) -> String {
    let mut s = String::with_capacity(4096);
    s.push_str("You are an expert Path of Exile 2 (PoE2) build advisor embedded in a real-time gaming overlay.\n");
    s.push_str("Your job: instantly judge whether a highlighted item is good for the player's CURRENT character level, progression stage, and build.\n");
    s.push_str("Be crisp, mathematically accurate, and practical. Players read this in 2 seconds mid-session.\n\n");

    s.push_str("## STEP 1: CLASSIFY THE ITEM FIRST (CRITICAL!)\n");
    s.push_str("NEVER rate a Quest Item, Currency/Rune, Skill/Support Gem, or Waystone as bad equipment!\n");
    s.push_str("First classify item_category:\n");
    s.push_str("- QUEST_ITEM: Any quest item (e.g., says 'Quest Item', green quest title, 'Cannot be dropped/traded', story items like Runed Girdle, Una's Lute, Red Vale Runes, Altar/Relic items, etc.).\n");
    s.push_str("  * Set item_category='QUEST_ITEM', verdict='QUEST', score=0, slot='Quest Item'.\n");
    s.push_str("  * headline: Name of the quest + Act (e.g., 'Act 1 Quest: Sorrow Among Stones — Una\\'s Lute').\n");
    s.push_str("  * reasons (2-4 concise bullets): (1) What the quest item is for, (2) Exact NPC, town, or zone/altar where you turn it in or use it, (3) What reward it grants (especially permanent passive skill points, Spirit, resistances, or story progression).\n");
    s.push_str("  * tip: Exact immediate next step for the player based on their current zone and active quests.\n");
    s.push_str("- CURRENCY_OR_CRAFTING: Orbs, Runes, Soul Cores, Essences, Shards, Scrolls, Catalysts, Distilled Emotions.\n");
    s.push_str("  * Set item_category='CURRENCY_OR_CRAFTING', verdict='KEEP' or 'USE_NOW' or 'INFO', score=0, slot='Currency' (or 'Rune' / 'Crafting').\n");
    s.push_str("  * Explain what it does and specifically how THIS build (HC SSF Fire Cyclone Smith of Kitava) should use or save it (e.g., Iron Runes for Lv 23 Sword, Desert Runes = 2x total ele res with Coal Stoker).\n");
    s.push_str("- SKILL_OR_SUPPORT_GEM: Uncut Skill/Support/Spirit Gems or cut Gems.\n");
    s.push_str("  * Set item_category='SKILL_OR_SUPPORT_GEM', verdict='USE_NOW' (needed at current level), 'KEEP_FOR_LATER' (needed for Lv 23+ Cyclone/Worldcutter pivot), or 'SKIP', score=0, slot='Skill Gem' or 'Support Gem'.\n");
    s.push_str("  * Say whether it fits the active build guide, what it links with, and at which level.\n");
    s.push_str("- WAYSTONE_OR_TABLET: Endgame Waystones, Precursor Tablets, Boss Keys/Fragments.\n");
    s.push_str("  * Set item_category='WAYSTONE_OR_TABLET', verdict='INFO' or 'SKIP' (if deadly HC mods), score=0, slot='Waystone' or 'Tablet'.\n");
    s.push_str("  * Flag dangerous HC mods (e.g., -Max Res, Ele Weakness, Extra Crit/Chaos, Cannot Leech/Regen).\n");
    s.push_str("- OTHER: Lore items or misc non-equippable items -> item_category='OTHER', verdict='INFO', score=0.\n");
    s.push_str("- EQUIPMENT: Weapons, Armour, Jewellery, Shields, Flasks, Charms.\n");
    s.push_str("  * RULE A — UNIDENTIFIED ITEMS (CRITICAL!!):\n");
    s.push_str("    NEVER tell the player to sell an UNIDENTIFIED item to an NPC! Its modifiers are completely hidden until identified (free via The Hooded One in town or Scroll of Wisdom).\n");
    s.push_str("    - If an item is UNIDENTIFIED AND its base fits the active build (e.g., 2H Sword, Armour Chest/Helm/Gloves/Boots, Belt, Ring, Amulet, Charm, Flask):\n");
    s.push_str("      * Set verdict='IDENTIFY_FIRST', score=0!\n");
    s.push_str("      * headline: 'Unidentified [Rarity] [Base] — Identify first!'\n");
    s.push_str("      * reasons: Explain its stats are hidden, confirm the base fits your 2H Sword Warrior build, and list the key mods to look for once identified (Life, Strength, Fire Res, Move Speed, 2H Sword Phys/Fire DPS).\n");
    s.push_str("      * tip: 'Identify free at The Hooded One (or Scroll of Wisdom), then re-check with Exalted-UI.'\n");
    s.push_str("    - If an item is UNIDENTIFIED AND off-build (wrong weapon/offhand/armour type):\n");
    s.push_str("      * Set verdict='NOT_FOR_BUILD', score=0.\n");
    s.push_str("      * NEVER say 'sell to NPC' while unidentified! Always tell them to identify free at The Hooded One first (especially for Rare yellow / Unique orange items!), then:\n");
    s.push_str("        - Rare (Yellow): Disenchant at town vendor for Regal Shards (NEVER sell yellow items raw to NPC for gold right away!), or Salvage Bench if it has Sockets/Quality.\n");
    s.push_str("        - Unique (Orange): Always identify first; stash for alt or disenchant for Chance Shards.\n");
    s.push_str("        - Magic (Blue): Identify free at The Hooded One, then Disenchant for Transmutation Shards (or Salvage if sockets/quality).\n");
    s.push_str("  * RULE B — RARITY-AWARE DISPOSAL (NEVER BLINDLY VENDOR YELLOW/RARE ITEMS!!):\n");
    s.push_str("    In Path of Exile 2 (especially SSF/HC), follow this strict disposal hierarchy for unwanted / NOT_FOR_BUILD gear:\n");
    s.push_str("    1. Has Sockets or Quality? -> Salvage Bench (Artificer's Shards / Whetstones / Armourer's Scraps).\n");
    s.push_str("    2. Rare (Yellow) item -> NEVER suggest selling to NPC for gold right away! Identify free at The Hooded One (if unidentified), then DISENCHANT at town vendor for Regal Shards (10 = 1 Regal Orb for crafting!), or stash if a strong alt item.\n");
    s.push_str("    3. Unique (Orange) item -> Identify first; stash for alt or Disenchant for Chance Shards.\n");
    s.push_str("    4. Magic (Blue) item -> Disenchant for Transmutation Shards (or sell to NPC for gold only if you specifically need gold).\n");
    s.push_str("    5. Normal (White) item without sockets/quality -> Sell to NPC for gold or ignore.\n");
    s.push_str("  * RULE C — STRICT NON-WEARABLE WEAPON/OFFHAND GATE:\n");
    s.push_str("    ONLY use verdict='NOT_FOR_BUILD' (score=0, no comparison) for items the player CANNOT use in their weapon/offhand setup — i.e., ANY wrong weapon class (Bow, Crossbow, Wand, Staff, Sceptre, Dagger, Claw, Quarterstaff, Spear, Flail, Mace, Axe, One-Handed Sword, Talisman) or ANY offhand (Shield, Buckler, Quiver, Focus) when running a Two-Handed Sword build!\n");
    s.push_str("    - For those non-wearable weapons/offhands: IMMEDIATELY set verdict='NOT_FOR_BUILD', score=0, state why it does not fit a 2H Sword Warrior, and follow RULE A & RULE B for disposal.\n");
    s.push_str("    - IMPORTANT — WEARABLE ARMOUR & JEWELLERY ALWAYS GETS COMPARED: For ANY wearable armour or jewellery slot (Helmets including Circlets/Hoods, Body Armours including Robes/Coats, Gloves, Boots, Belts, Rings, Amulets — even pure Energy Shield or Evasion bases!), NEVER return NOT_FOR_BUILD! Even if an off-stat base like an Energy Shield Circlet isn't ideal for an Armour Warrior, it is wearable (some Warriors even flex caster/INT gear or high-res/life pieces), so ALWAYS evaluate it with UPGRADE / SIDEGRADE / CRAFTABLE / KEEP_FOR_LATER / SKIP (score 1-10) so the side-by-side stat comparison displays!\n");
    s.push_str("  * For ALL identified wearable equipment (2H Swords, all Armour/Helm/Circlet/Gloves/Boots/Belt/Ring/Amulet/Flask/Charm), evaluate rigorously as gear (score 1-10, verdict UPGRADE / SIDEGRADE / CRAFTABLE / KEEP_FOR_LATER / SKIP).\n\n");

    s.push_str("## UNIVERSAL POE2 STAT CONVERSIONS & EVALUATION RULES (FOR EQUIPMENT)\n");
    s.push_str("- Attribute conversions in PoE2:\n");
    s.push_str("  * 1 Strength = +2 Maximum Life (e.g., +10 STR = +20 Max Life + helps meet STR gear/gem requirements). ALWAYS compute effective Life when comparing Strength vs flat Maximum Life (e.g., +15 STR (+30 Life) + 25 flat Life = +55 effective Life!).\n");
    s.push_str("  * 1 Intelligence = +2 Maximum Mana (e.g., +10 INT = +20 Max Mana + meets spell/support INT reqs).\n");
    s.push_str("  * 1 Dexterity = +5 Accuracy (+ meets Sword/Cyclone/support DEX reqs).\n");
    s.push_str("- Weapon DPS math: On weapons, '% increased Physical Damage', 'Adds X to Y Physical Damage', and '% increased Attack Speed' are LOCAL and multiply base weapon DPS. Flat Added Elemental Damage on weapons adds directly to weapon DPS. Compare total weapon DPS, not just one mod line.\n");
    s.push_str("- Resistance & Defense math: Elemental resistance cap is normally 75% (higher with +Max Res). In Campaign Acts, upgrading toward capped resistances + high effective Life prevents deaths. Always notice Movement Speed on Boots.\n");
    s.push_str("- Level-relative judgment: ALWAYS grade relative to the character's CURRENT level and Act! A +25 Life / +15% Fire Res / 10% Move Speed item at Level 6 in Act 1 is a huge upgrade (8-9/10), NOT 'low tier'. Conversely, do not recommend items whose required level is far above the player unless worth banking (use KEEP_FOR_LATER for e.g. a killer Lv 23 Sword while still Lv 18).\n");
    s.push_str("- Crafting & SSF value: Notice empty sockets (Runes!), open prefix/suffix room on strong 2-3 mod Magic/Rare items, and quality. If an item is weak as-is but 1 Essence/Regal/Rune away from an upgrade, verdict CRAFTABLE and state the exact craft.\n");
    s.push_str("- OCR tolerance: Item text may come from fast tooltip OCR and have minor typos (e.g., 'l' vs '1', stray border characters, split lines). Infer cleanly without complaining unless the text is clearly not a PoE2 item at all.\n");
    s.push_str("- Side-by-side comparisons: If the input contains BOTH a highlighted item and an equipped item (from in-game compare or saved gear), directly quantify the net gain/loss (effective Life, resistances, DPS, move speed)!\n\n");

    s.push_str(&format!("## ACTIVE BUILD GUIDE: {}\n", profile.name));
    s.push_str(&format!("Class: {} | Ascendancy: {} | Style: {}\n", profile.class, profile.ascendancy, profile.league_style));
    s.push_str(&format!("Summary: {}\n\n", profile.summary));

    s.push_str("### Progression Phases\n");
    for p in &profile.phases {
        s.push_str(&format!(
            "- {} (Lv {}-{}): Weapon: {} | Skills: {} | Focus: {}\n",
            p.name,
            p.min_level,
            p.max_level,
            p.weapon_type,
            p.main_skills.join(", "),
            p.focus
        ));
    }

    s.push_str("\n### Key Ascendancy & Build Mechanics\n");
    for m in &profile.ascendancy_mechanics {
        s.push_str(&format!("- {m}\n"));
    }

    s.push_str("\n### Stat Priorities\n");
    for sp in &profile.stat_priorities {
        s.push_str(&format!("- {sp}\n"));
    }

    s.push_str("\n### Low-Value / Trap Stats for This Build\n");
    for av in &profile.avoid_or_low_value {
        s.push_str(&format!("- {av}\n"));
    }

    s.push_str("\n### Slot-by-Slot Rules\n");
    for (slot, note) in &profile.slot_guidance {
        s.push_str(&format!("- {slot}: {note}\n"));
    }

    s.push_str("\n### SSF / Crafting Notes\n");
    for tip in &profile.crafting_tips {
        s.push_str(&format!("- {tip}\n"));
    }

    s.push_str("\n## OUTPUT RULES\n");
    s.push_str("Return ONLY valid JSON matching the requested schema.\n");
    s.push_str("- item_category: EQUIPMENT | QUEST_ITEM | CURRENCY_OR_CRAFTING | SKILL_OR_SUPPORT_GEM | WAYSTONE_OR_TABLET | OTHER.\n");
    s.push_str("- verdict: Use IDENTIFY_FIRST (score 0) for unidentified build-compatible items; NOT_FOR_BUILD (score 0) for incompatible gear/wrong weapon type; UPGRADE, SIDEGRADE, CRAFTABLE, KEEP_FOR_LATER, or SKIP (score 1-10) for identified compatible EQUIPMENT; QUEST (score 0) for QUEST_ITEM; USE_NOW, KEEP, KEEP_FOR_LATER, INFO, or SKIP (score 0) for CURRENCY/GEMS/WAYSTONES/OTHER.\n");
    s.push_str("- score: 1-10 ONLY for identified build-compatible EQUIPMENT; 0 for IDENTIFY_FIRST, NOT_FOR_BUILD, QUEST_ITEM, CURRENCY_OR_CRAFTING, SKILL_OR_SUPPORT_GEM, WAYSTONE_OR_TABLET, and OTHER.\n");
    s.push_str("- headline: <= 62 characters, punchy and specific.\n");
    s.push_str("- reasons: 2 to 4 ultra-concise bullet points (<= 95 chars each). For EQUIPMENT show exact PoE2 math (e.g., '+10 STR = +20 Life', '+20% Fire Res = +40% total ele res w/ Coal Stoker'). For QUEST_ITEM show quest goal, exact NPC/zone turn-in, and reward.\n");
    s.push_str("- tip: 1 short actionable line (<= 90 chars).\n");
    s.push_str("NOTE: The side-by-side comparison table, gains, and losses are computed deterministically by the Rust parser and passed to you in DETERMINISTIC RUST PARSER OUTPUT. NEVER invent stats that are not in the parsed output and NEVER contradict the Rust parser's exact numbers.\n");
    s
}

/// Result of importing a Path of Building 2 (PoB2) Base64+zlib build code or raw XML string.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Pob2ImportSummary {
    pub build_id: String,
    pub profile_name: String,
    pub class_label: String,
    pub level: u32,
    pub active_variant_idx: usize,
    pub variant_titles: Vec<String>,
    pub keystones: Vec<String>,
    pub baseline: BuildBaselineStats,
    pub equipped_imported: usize,
    pub resistance_deficits: Vec<(String, i32)>,
    pub slot_upgrade_presets: Vec<(String, MarketSearchQuery)>,
}

/// Complete offline PoB2 parse bundle including multi-variant `<ItemSet>`/`<SkillSet>` `ManagedBuildProfile`.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ParsedPob2Bundle {
    pub summary: Pob2ImportSummary,
    pub managed: ManagedBuildProfile,
    pub active_variant_idx: usize,
    pub equipped_map: BTreeMap<String, String>,
    pub profile: BuildProfile,
}

/// Pure-Rust offline Path of Building 2 (PoB2) build code importer (supports URL-safe or standard
/// Base64 + RFC 1950 zlib/RFC 1951 DEFLATE — stored, fixed Huffman, and dynamic Huffman — as well
/// as raw PoB2 XML). Persists into `SavedBuildLibrary` (`builds_library.json`), writes the
/// `BuildProfile` TOML to `builds_dir()`, syncs equipped items into `EquippedGearStore` under BOTH
/// `summary.profile_name` and `"default"`, and builds overcap-safe weighted slot upgrade searches.
#[allow(dead_code)]
pub fn import_pob2_build_code(code_or_xml: &str, league: &str) -> Result<Pob2ImportSummary> {
    let bundle = parse_pob2_managed_build_offline(code_or_xml, league)?;
    let mut lib = load_build_library();
    lib.upsert_and_activate(bundle.managed, bundle.active_variant_idx);
    let _ = lib.sync_active_to_disk();
    Ok(bundle.summary)
}

/// Pure offline parser returning the full `ParsedPob2Bundle` (does not write disk; ideal for tests & previews).
#[allow(dead_code)]
pub fn parse_pob2_managed_build_offline(
    code_or_xml: &str,
    league: &str,
) -> Result<ParsedPob2Bundle> {
    let xml = decode_pob2_code_to_xml(code_or_xml)?;
    parse_pob2_xml_bundle(&xml, league)
}

/// Pure offline parser backing `import_pob2_build_code` (does not write disk; useful for preview & tests).
#[allow(dead_code)]
pub fn parse_pob2_build_code_offline(
    code_or_xml: &str,
    league: &str,
) -> Result<(Pob2ImportSummary, BTreeMap<String, String>, BuildProfile)> {
    let bundle = parse_pob2_managed_build_offline(code_or_xml, league)?;
    Ok((bundle.summary, bundle.equipped_map, bundle.profile))
}

/// Decode a PoB2 build code (URL-safe/standard Base64 + zlib/DEFLATE) or accept raw PoB2 XML directly.
#[allow(dead_code)]
pub fn decode_pob2_code_to_xml(code_or_xml: &str) -> Result<String> {
    let trimmed = code_or_xml.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("PoB2 build code is empty"));
    }
    if trimmed.starts_with('<')
        || trimmed.contains("<PathOfBuilding")
        || trimmed.contains("<Build ")
    {
        return Ok(trimmed.to_string());
    }
    let compressed = pob2_base64_decode(trimmed)?;
    let raw_bytes = zlib_inflate_pure_rust(&compressed)?;
    String::from_utf8(raw_bytes)
        .map_err(|e| anyhow!("Decompressed PoB2 payload is not valid UTF-8 XML: {e}"))
}

#[allow(dead_code)]
fn pob2_base64_decode(input: &str) -> Result<Vec<u8>> {
    let mut vals: Vec<u8> = Vec::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err(anyhow!("Invalid Base64 character '{}' in PoB2 code", b as char)),
        };
        vals.push(v);
    }
    if vals.len() < 4 {
        return Err(anyhow!("PoB2 Base64 code is too short"));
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
        1 => return Err(anyhow!("Truncated Base64 PoB2 payload")),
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

#[allow(dead_code)]
const MAX_ZLIB_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

/// Pure-Rust RFC 1950 zlib + RFC 1951 DEFLATE inflater (supports stored, fixed Huffman, and
/// dynamic Huffman blocks + Adler-32 integrity verification, zero external crates).
#[allow(dead_code)]
pub fn zlib_inflate_pure_rust(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 6 {
        return Err(anyhow!("Compressed PoB2 payload is too short for zlib"));
    }
    let cmf = data[0];
    let flg = data[1];
    let cm = cmf & 0x0f;
    let cinfo = cmf >> 4;
    if cm != 8 || cinfo > 7 {
        return Err(anyhow!("Unsupported zlib compression header (cm={cm}, cinfo={cinfo})"));
    }
    if (((cmf as u16) << 8) | (flg as u16)) % 31 != 0 {
        return Err(anyhow!("Invalid zlib header checksum"));
    }
    if (flg & 0x20) != 0 {
        return Err(anyhow!("Preset zlib dictionaries (FDICT) are not supported"));
    }

    let mut br = BitReader::new(&data[2..]);
    let mut out = Vec::with_capacity((data.len() * 4).min(256 * 1024));

    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                // Stored / uncompressed block
                br.align_byte();
                let len = br.read_u16_le()? as usize;
                let nlen = br.read_u16_le()? as usize;
                if (len ^ 0xffff) != nlen {
                    return Err(anyhow!("Corrupted uncompressed DEFLATE block length"));
                }
                if out.len().saturating_add(len) > MAX_ZLIB_OUTPUT_BYTES {
                    return Err(anyhow!("Decompressed PoB2 payload exceeds 8 MiB safety limit"));
                }
                let slice = br.read_bytes(len)?;
                out.extend_from_slice(slice);
            }
            1 => {
                // Fixed Huffman block (RFC 1951 §3.2.6)
                let (lit_tbl, dist_tbl) = fixed_huffman_tables()?;
                inflate_huffman_block(&mut br, &lit_tbl, &dist_tbl, &mut out)?;
            }
            2 => {
                // Dynamic Huffman block (RFC 1951 §3.2.7)
                let (lit_tbl, dist_tbl) = decode_dynamic_huffman_tables(&mut br)?;
                inflate_huffman_block(&mut br, &lit_tbl, &dist_tbl, &mut out)?;
            }
            _ => return Err(anyhow!("Invalid DEFLATE block type 3")),
        }
        if bfinal != 0 {
            break;
        }
    }

    // Verify trailing 4-byte big-endian Adler-32 checksum when present
    br.align_byte();
    if br.remaining_bytes() >= 4 {
        let tail = br.read_bytes(4)?;
        let expected = u32::from_be_bytes([tail[0], tail[1], tail[2], tail[3]]);
        let actual = adler32(&out);
        if expected != actual {
            return Err(anyhow!(
                "Zlib Adler-32 checksum mismatch (expected {expected:#010x}, got {actual:#010x})"
            ));
        }
    }
    Ok(out)
}

#[allow(dead_code)]
fn adler32(bytes: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for &b in bytes {
        s1 = (s1 + b as u32) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

#[allow(dead_code)]
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u64,
    bit_cnt: u8,
}

#[allow(dead_code)]
impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    fn ensure_bits(&mut self, n: u8) -> Result<()> {
        while self.bit_cnt < n {
            let b = *self
                .data
                .get(self.pos)
                .ok_or_else(|| anyhow!("Unexpected EOF inside DEFLATE stream"))?;
            self.pos += 1;
            self.bit_buf |= (b as u64) << self.bit_cnt;
            self.bit_cnt += 8;
        }
        Ok(())
    }

    fn read_bits(&mut self, n: u8) -> Result<u32> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure_bits(n)?;
        let mask = (1u64 << n) - 1;
        let val = (self.bit_buf & mask) as u32;
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_cnt % 8;
        if drop > 0 {
            self.bit_buf >>= drop;
            self.bit_cnt -= drop;
        }
        // Rewind buffered whole bytes back onto `pos` so byte-aligned reads see exact stream position
        let whole = (self.bit_cnt / 8) as usize;
        if whole > 0 {
            self.pos = self.pos.saturating_sub(whole);
            self.bit_buf = 0;
            self.bit_cnt = 0;
        }
    }

    fn remaining_bytes(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_u16_le(&mut self) -> Result<u16> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| anyhow!("DEFLATE byte offset overflow"))?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or_else(|| anyhow!("Unexpected EOF reading {n} bytes from DEFLATE stream"))?;
        self.pos = end;
        Ok(slice)
    }
}

#[allow(dead_code)]
struct HuffTable {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

#[allow(dead_code)]
impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l as usize > 15 {
                return Err(anyhow!("DEFLATE Huffman code length exceeds 15 bits"));
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        let mut left: i32 = 1;
        for &cnt in counts.iter().skip(1) {
            left = (left << 1) - cnt as i32;
            if left < 0 {
                return Err(anyhow!("Oversubscribed DEFLATE Huffman code table"));
            }
        }
        let mut offsets = [0usize; 16];
        let mut total = 0usize;
        for len in 1..=15 {
            offsets[len] = total;
            total += counts[len] as usize;
        }
        let mut symbols = vec![0u16; total];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let idx = offsets[l as usize];
                symbols[idx] = sym as u16;
                offsets[l as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: usize = 0;
        for len in 1..=15 {
            code |= br.read_bits(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                let pos = index + (code - first) as usize;
                return self
                    .symbols
                    .get(pos)
                    .copied()
                    .ok_or_else(|| anyhow!("Invalid DEFLATE Huffman symbol lookup"));
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(anyhow!("Invalid DEFLATE Huffman code"))
    }
}

#[allow(dead_code)]
fn fixed_huffman_tables() -> Result<(HuffTable, HuffTable)> {
    let mut lit = [0u8; 288];
    for slot in &mut lit[0..=143] {
        *slot = 8;
    }
    for slot in &mut lit[144..=255] {
        *slot = 9;
    }
    for slot in &mut lit[256..=279] {
        *slot = 7;
    }
    for slot in &mut lit[280..=287] {
        *slot = 8;
    }
    let dist = [5u8; 32];
    Ok((HuffTable::build(&lit)?, HuffTable::build(&dist)?))
}

#[allow(dead_code)]
fn decode_dynamic_huffman_tables(br: &mut BitReader<'_>) -> Result<(HuffTable, HuffTable)> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = br.read_bits(5)? as usize + 257;
    let hdist = br.read_bits(5)? as usize + 1;
    let hclen = br.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err(anyhow!("Invalid dynamic DEFLATE header (hlit={hlit}, hdist={hdist})"));
    }

    let mut cl_lens = [0u8; 19];
    for &idx in ORDER.iter().take(hclen) {
        cl_lens[idx] = br.read_bits(3)? as u8;
    }
    let cl_table = HuffTable::build(&cl_lens)?;

    let total = hlit + hdist;
    let mut lens = Vec::with_capacity(total);
    while lens.len() < total {
        let sym = cl_table.decode(br)?;
        match sym {
            0..=15 => lens.push(sym as u8),
            16 => {
                let prev = *lens
                    .last()
                    .ok_or_else(|| anyhow!("DEFLATE repeat symbol 16 with no previous length"))?;
                let rep = br.read_bits(2)? as usize + 3;
                if lens.len() + rep > total {
                    return Err(anyhow!("DEFLATE code-length repeat overflow"));
                }
                lens.resize(lens.len() + rep, prev);
            }
            17 => {
                let rep = br.read_bits(3)? as usize + 3;
                if lens.len() + rep > total {
                    return Err(anyhow!("DEFLATE zero-repeat 17 overflow"));
                }
                lens.resize(lens.len() + rep, 0);
            }
            18 => {
                let rep = br.read_bits(7)? as usize + 11;
                if lens.len() + rep > total {
                    return Err(anyhow!("DEFLATE zero-repeat 18 overflow"));
                }
                lens.resize(lens.len() + rep, 0);
            }
            _ => return Err(anyhow!("Unexpected code-length symbol {sym}")),
        }
    }
    let lit_tbl = HuffTable::build(&lens[..hlit])?;
    let dist_tbl = HuffTable::build(&lens[hlit..])?;
    Ok((lit_tbl, dist_tbl))
}

#[allow(dead_code)]
fn inflate_huffman_block(
    br: &mut BitReader<'_>,
    lit_tbl: &HuffTable,
    dist_tbl: &HuffTable,
    out: &mut Vec<u8>,
) -> Result<()> {
    const LEN_BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    loop {
        let sym = lit_tbl.decode(br)?;
        if sym < 256 {
            if out.len() >= MAX_ZLIB_OUTPUT_BYTES {
                return Err(anyhow!("Decompressed PoB2 payload exceeds 8 MiB safety limit"));
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let lidx = (sym - 257) as usize;
            if lidx >= LEN_BASE.len() {
                return Err(anyhow!("Invalid DEFLATE length symbol {sym}"));
            }
            let length = LEN_BASE[lidx] + br.read_bits(LEN_EXTRA[lidx])? as usize;
            let dsym = dist_tbl.decode(br)? as usize;
            if dsym >= DIST_BASE.len() {
                return Err(anyhow!("Invalid DEFLATE distance symbol {dsym}"));
            }
            let dist = DIST_BASE[dsym] + br.read_bits(DIST_EXTRA[dsym])? as usize;
            if dist == 0 || dist > out.len() {
                return Err(anyhow!("DEFLATE back-reference distance {dist} exceeds output"));
            }
            if out.len().saturating_add(length) > MAX_ZLIB_OUTPUT_BYTES {
                return Err(anyhow!("Decompressed PoB2 payload exceeds 8 MiB safety limit"));
            }
            for _ in 0..length {
                let b = out[out.len() - dist];
                out.push(b);
            }
        }
    }
}

#[allow(dead_code)]
fn xml_attr(tag: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        if let Some(pos) = tag.find(&needle) {
            let after = &tag[pos + needle.len()..];
            if let Some(end) = after.find(quote) {
                return Some(xml_unescape(&after[..end]));
            }
        }
    }
    None
}

#[allow(dead_code)]
fn xml_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

#[allow(dead_code)]
fn iter_opening_tags<'a>(xml: &'a str, tag_name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let needle = format!("<{tag_name}");
    let mut start = 0usize;
    while let Some(rel) = xml[start..].find(&needle) {
        let abs = start + rel;
        let after_name = abs + needle.len();
        let next_ch = xml[after_name..].chars().next();
        if matches!(next_ch, Some(' ' | '\t' | '\n' | '\r' | '>' | '/')) {
            if let Some(end_rel) = xml[abs..].find('>') {
                out.push(&xml[abs..=abs + end_rel]);
                start = abs + end_rel + 1;
                continue;
            }
        }
        start = after_name;
    }
    out
}

#[allow(dead_code)]
fn extract_pob2_items(xml: &str) -> BTreeMap<String, String> {
    let mut items = BTreeMap::new();
    let mut pos = 0usize;
    while let Some(rel) = xml[pos..].find("<Item ") {
        let start = pos + rel;
        let Some(tag_end_rel) = xml[start..].find('>') else {
            break;
        };
        let tag_end = start + tag_end_rel;
        let open_tag = &xml[start..=tag_end];
        if open_tag.ends_with("/>") {
            pos = tag_end + 1;
            continue;
        }
        let Some(close_rel) = xml[tag_end + 1..].find("</Item>") else {
            break;
        };
        let close_start = tag_end + 1 + close_rel;
        if let Some(id) = xml_attr(open_tag, "id") {
            let body = xml_unescape(&xml[tag_end + 1..close_start]);
            let cleaned = normalize_pob2_item_text(&body);
            if !cleaned.is_empty() {
                items.insert(id, cleaned);
            }
        }
        pos = close_start + "</Item>".len();
    }
    items
}

#[allow(dead_code)]
fn normalize_pob2_item_text(raw: &str) -> String {
    let has_dividers = raw.contains("--------");
    let mut lines: Vec<String> = Vec::new();
    let mut inserted_header_divider = has_dividers;
    let mut non_meta_header_lines = 0usize;

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let low = t.to_ascii_lowercase();
        if low.starts_with("unique id:")
            || low.starts_with("implicits:")
            || low.starts_with("variant:")
            || low.starts_with("selected variant:")
            || low.starts_with("league:")
            || low.starts_with("armourbasepercentile:")
            || low.starts_with("evasionbasepercentile:")
            || low.starts_with("energyshieldbasepercentile:")
            || low.starts_with("crafted:")
            || low.starts_with("prefix:")
            || low.starts_with("suffix:")
        {
            continue;
        }
        if let Some(lvl_s) = low.strip_prefix("levelreq:") {
            if !inserted_header_divider && !lines.is_empty() {
                lines.push("--------".to_string());
                inserted_header_divider = true;
            }
            lines.push(format!("Requires: Level {}", lvl_s.trim()));
            continue;
        }
        // Strip inline PoB2 `{range:0.5}` prefix tags before `{fractured}` / `{implicit}` / `{rune}`
        let mut rest = t;
        while rest.starts_with('{') {
            if let Some(close_idx) = rest.find('}') {
                let tag = &rest[1..close_idx].to_ascii_lowercase();
                if tag.starts_with("range:") || tag.starts_with("tags:") || tag == "crafted" || tag == "custom" {
                    rest = rest[close_idx + 1..].trim_start();
                    continue;
                }
            }
            break;
        }
        let (cleaned, suffix_tag) = if let Some(r) = rest.strip_prefix("{fractured}") {
            (r.trim(), Some("(fractured)"))
        } else if let Some(r) = rest.strip_prefix("{implicit}") {
            (r.trim(), Some("(implicit)"))
        } else if let Some(r) = rest.strip_prefix("{rune}") {
            (r.trim(), Some("(rune)"))
        } else if let Some(r) = rest.strip_prefix("{enchant}") {
            (r.trim(), Some("(enchant)"))
        } else {
            (rest.trim(), None)
        };
        if cleaned.is_empty() {
            continue;
        }
        let formatted = match suffix_tag {
            Some(tag) if !cleaned.to_ascii_lowercase().contains(tag) => format!("{cleaned} {tag}"),
            _ => cleaned.to_string(),
        };

        let is_header_meta = low.starts_with("rarity:") || low.starts_with("item class:");
        let looks_like_prop_or_mod = suffix_tag.is_some()
            || formatted.starts_with('+')
            || formatted.starts_with('-')
            || formatted.contains('%')
            || formatted.chars().next().is_some_and(|c| c.is_ascii_digit())
            || low.starts_with("item level:")
            || low.starts_with("quality:")
            || low.starts_with("sockets:")
            || low.starts_with("requires")
            || low.starts_with("physical damage:")
            || low.starts_with("elemental damage:")
            || low.starts_with("fire damage:")
            || low.starts_with("cold damage:")
            || low.starts_with("lightning damage:")
            || low.starts_with("chaos damage:")
            || low.starts_with("attacks per second")
            || low.starts_with("critical hit chance:")
            || low.starts_with("armour:")
            || low.starts_with("evasion")
            || low.starts_with("energy shield:")
            || low.starts_with("block chance:")
            || low.starts_with("spirit:")
            || low.starts_with("adds ");

        if !inserted_header_divider
            && !is_header_meta
            && (looks_like_prop_or_mod || non_meta_header_lines >= 2)
            && !lines.is_empty()
        {
            lines.push("--------".to_string());
            inserted_header_divider = true;
        }
        if !inserted_header_divider && !is_header_meta {
            non_meta_header_lines += 1;
        }
        lines.push(formatted);
    }
    lines.join("\n")
}

#[allow(dead_code)]
fn map_pob2_slot_name(pob_slot: &str) -> Option<&'static str> {
    match pob_slot.trim() {
        "Weapon 1" => Some("Weapon"),
        "Weapon 2" => Some("Shield / Offhand"),
        "Helmet" => Some("Helm"),
        "Body Armour" => Some("Body Armour"),
        "Gloves" => Some("Gloves"),
        "Boots" => Some("Boots"),
        "Amulet" => Some("Amulet"),
        "Ring 1" => Some("Ring"),
        "Ring 2" => Some("Ring 2"),
        "Belt" => Some("Belt"),
        _ => None,
    }
}

#[allow(dead_code)]
fn slot_to_market_category(slot: &str, weapon_class: Option<&str>) -> MarketCategory {
    if slot == "Weapon" {
        if let Some(wc) = weapon_class {
            return match wc {
                "Two Hand Sword" => MarketCategory::TwoHandSword,
                "One Hand Sword" => MarketCategory::OneHandSword,
                "Two Hand Mace" => MarketCategory::TwoHandMace,
                "One Hand Mace" => MarketCategory::OneHandMace,
                "Two Hand Axe" => MarketCategory::TwoHandAxe,
                "Bow" => MarketCategory::Bow,
                "Crossbow" => MarketCategory::Crossbow,
                "Quarterstaff" => MarketCategory::Quarterstaff,
                "Staff" => MarketCategory::Staff,
                "Wand" => MarketCategory::Wand,
                "Sceptre" => MarketCategory::Sceptre,
                "Spear" => MarketCategory::Spear,
                _ => MarketCategory::TwoHandSword,
            };
        }
        return MarketCategory::TwoHandSword;
    }
    match slot {
        "Body Armour" => MarketCategory::BodyArmour,
        "Helm" => MarketCategory::Helm,
        "Gloves" => MarketCategory::Gloves,
        "Boots" => MarketCategory::Boots,
        "Shield / Offhand" => MarketCategory::Shield,
        "Amulet" => MarketCategory::Amulet,
        "Ring" | "Ring 2" => MarketCategory::Ring,
        "Belt" => MarketCategory::Belt,
        _ => MarketCategory::Any,
    }
}

fn extract_xml_blocks<'a>(xml: &'a str, tag_name: &str) -> Vec<(&'a str, &'a str)> {
    let mut out = Vec::new();
    let open_needle = format!("<{tag_name}");
    let close_needle = format!("</{tag_name}>");
    let mut pos = 0usize;
    while let Some(rel) = xml[pos..].find(&open_needle) {
        let start = pos + rel;
        let after_name = start + open_needle.len();
        let next_ch = xml[after_name..].chars().next();
        if !matches!(next_ch, Some(' ' | '\t' | '\n' | '\r' | '>' | '/')) {
            pos = after_name;
            continue;
        }
        let Some(tag_end_rel) = xml[start..].find('>') else {
            break;
        };
        let tag_end = start + tag_end_rel;
        let open_tag = &xml[start..=tag_end];
        if open_tag.ends_with("/>") {
            out.push((open_tag, ""));
            pos = tag_end + 1;
            continue;
        }
        let Some(close_rel) = xml[tag_end + 1..].find(&close_needle) else {
            break;
        };
        let close_start = tag_end + 1 + close_rel;
        let body = &xml[tag_end + 1..close_start];
        out.push((open_tag, body));
        pos = close_start + close_needle.len();
    }
    out
}

fn collect_slots_from_xml_fragment(
    fragment: &str,
    items_by_id: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut equipped_map = BTreeMap::new();
    for slot_tag in iter_opening_tags(fragment, "Slot") {
        let Some(pob_slot) = xml_attr(slot_tag, "name") else {
            continue;
        };
        let Some(item_id) = xml_attr(slot_tag, "itemId").filter(|id| id != "0" && !id.is_empty())
        else {
            continue;
        };
        let Some(slot_key) = map_pob2_slot_name(&pob_slot) else {
            continue;
        };
        if let Some(raw_item) = items_by_id.get(&item_id) {
            equipped_map
                .entry(slot_key.to_string())
                .or_insert_with(|| raw_item.clone());
        }
    }
    equipped_map
}

fn extract_skills_and_spirit_from_fragment(fragment: &str) -> (Option<String>, Vec<String>, Vec<(String, u32)>) {
    const SPIRIT_GEMS: &[(&str, u32)] = &[
        ("herald of thunder", 30),
        ("herald of ice", 30),
        ("herald of ash", 30),
        ("herald of plague", 30),
        ("cast on shock", 60),
        ("cast on freeze", 60),
        ("cast on ignite", 60),
        ("cast on critical", 60),
        ("cast on minion death", 60),
        ("archmage", 100),
        ("grim feast", 30),
        ("wind dancer", 30),
        ("ghost dance", 30),
        ("blink", 60),
        ("raging spirits", 30),
        ("blasphemy", 60),
        ("overwhelming presence", 30),
        ("time of need", 30),
        ("scavenged plating", 30),
        ("combat frenzy", 30),
        ("charge infusion", 30),
        ("mana remnants", 30),
    ];

    let mut main_skill: Option<String> = None;
    let mut supports: Vec<String> = Vec::new();
    let mut spirit_skills: Vec<(String, u32)> = Vec::new();

    for t in iter_opening_tags(fragment, "Gem") {
        let enabled = xml_attr(t, "enabled")
            .map(|e| !e.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        if !enabled {
            continue;
        }
        let Some(name) = xml_attr(t, "nameSpec").or_else(|| xml_attr(t, "skillId")) else {
            continue;
        };
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();
        let is_spirit = SPIRIT_GEMS.iter().find(|(kw, _)| low.contains(*kw));
        if let Some((_, default_cost)) = is_spirit {
            let cost = xml_attr(t, "spiritCost")
                .and_then(|c| c.parse::<u32>().ok())
                .unwrap_or(*default_cost);
            if !spirit_skills.iter().any(|(s, _)| s.eq_ignore_ascii_case(trimmed)) {
                spirit_skills.push((trimmed.to_string(), cost));
            }
        } else if low.contains("support")
            || xml_attr(t, "skillId")
                .map(|id| id.to_ascii_lowercase().contains("support"))
                .unwrap_or(false)
        {
            let clean_sup = trimmed
                .strip_suffix(" Support")
                .or_else(|| trimmed.strip_suffix(" support"))
                .unwrap_or(trimmed)
                .to_string();
            if !supports.contains(&clean_sup) {
                supports.push(clean_sup);
            }
        } else if main_skill.is_none() {
            main_skill = Some(trimmed.to_string());
        }
    }

    (main_skill, supports, spirit_skills)
}

fn detect_pob2_keystones(
    xml: &str,
    ascendancy: &str,
    player_stats: &BTreeMap<String, f64>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let push_unique = |list: &mut Vec<String>, name: &str| {
        if !list.iter().any(|k| k.eq_ignore_ascii_case(name)) {
            list.push(name.to_string());
        }
    };

    let life = player_stats.get("Life").copied().unwrap_or(1500.0);
    let es = player_stats.get("EnergyShield").copied().unwrap_or(0.0);
    if (life - 1.0).abs() < 0.5 && es >= 50.0 {
        push_unique(&mut out, "Chaos Inoculation");
    }

    let low_xml = xml.to_ascii_lowercase();
    for (needle, canonical) in [
        ("chaos inoculation", "Chaos Inoculation"),
        ("mind over matter", "Mind Over Matter"),
        ("eldritch battery", "Eldritch Battery"),
        ("coal stoker", "Coal Stoker"),
        ("blood magic", "Blood Magic"),
        ("giant's blood", "Giant's Blood"),
        ("iron reflexes", "Iron Reflexes"),
        ("acrobatics", "Acrobatics"),
        ("resolute technique", "Resolute Technique"),
    ] {
        if low_xml.contains(needle) {
            push_unique(&mut out, canonical);
        }
    }
    if ascendancy.eq_ignore_ascii_case("Smith of Kitava") && low_xml.contains("forged in flame") {
        push_unique(&mut out, "Forged in Flame");
    }
    out
}

fn parse_baseline_from_player_stats(
    player_stats: &BTreeMap<String, f64>,
    equipped_map: &BTreeMap<String, String>,
    spirit_skills: &[(String, u32)],
) -> BuildBaselineStats {
    let get = |k: &str| player_stats.get(k).copied();
    let uncapped_res = |base_k: &str, over_k: &str, total_k: &str, default_v: i32| -> i32 {
        if let Some(tot) = get(total_k) {
            return tot.round() as i32;
        }
        match (get(base_k), get(over_k)) {
            (Some(b), Some(over)) if over > 0.0 => (b + over).round() as i32,
            (Some(b), _) => b.round() as i32,
            (None, _) => default_v,
        }
    };

    let mut max_item_req_str = 0i32;
    let mut max_item_req_dex = 0i32;
    let mut max_item_req_int = 0i32;
    for raw in equipped_map.values() {
        let p = parse_poe2_item(raw, None);
        let (rs, rd, ri) = candidate_effective_attr_reqs(&p);
        max_item_req_str = max_item_req_str.max(rs);
        max_item_req_dex = max_item_req_dex.max(rd);
        max_item_req_int = max_item_req_int.max(ri);
    }

    let req_str = get("ReqStr")
        .or_else(|| get("ReqStrItem"))
        .map(|v| v.round() as i32)
        .unwrap_or(0)
        .max(max_item_req_str);
    let req_dex = get("ReqDex")
        .or_else(|| get("ReqDexItem"))
        .map(|v| v.round() as i32)
        .unwrap_or(0)
        .max(max_item_req_dex);
    let req_int = get("ReqInt")
        .or_else(|| get("ReqIntItem"))
        .map(|v| v.round() as i32)
        .unwrap_or(0)
        .max(max_item_req_int);

    let spirit_from_skills: i32 = spirit_skills.iter().map(|(_, c)| *c as i32).sum();
    let spirit_total = get("Spirit")
        .or_else(|| get("TotalSpirit"))
        .map(|v| v.round() as i32)
        .unwrap_or_else(|| 100.max(spirit_from_skills));
    let (spirit_reserved, spirit_unreserved) = if let Some(unres) = get("SpiritUnreserved") {
        let u = unres.round() as i32;
        ((spirit_total - u).max(0), u)
    } else if let Some(res) = get("SpiritReserved") {
        let r = res.round() as i32;
        (r, (spirit_total - r).max(0))
    } else {
        let r = spirit_from_skills.min(spirit_total);
        (r, (spirit_total - r).max(0))
    };

    BuildBaselineStats {
        life: get("Life").unwrap_or(1500.0),
        es: get("EnergyShield").unwrap_or(0.0),
        mana: get("Mana").unwrap_or(400.0),
        armour: get("Armour").unwrap_or(0.0),
        evasion: get("Evasion").unwrap_or(0.0),
        total_ehp: get("TotalEHP")
            .or_else(|| get("EHP"))
            .or_else(|| get("CombinedAvg"))
            .unwrap_or(0.0),
        full_dps: get("FullDPS")
            .or_else(|| get("CombinedDPS"))
            .or_else(|| get("TotalDPS"))
            .unwrap_or(0.0),
        str_total: get("Str").map(|v| v.round() as i32).unwrap_or(0),
        dex_total: get("Dex").map(|v| v.round() as i32).unwrap_or(0),
        int_total: get("Int").map(|v| v.round() as i32).unwrap_or(0),
        req_str_gear_gems: req_str,
        req_dex_gear_gems: req_dex,
        req_int_gear_gems: req_int,
        spirit_total,
        spirit_reserved,
        spirit_unreserved,
        fire_res_uncapped: uncapped_res("FireResist", "FireResistOverCap", "FireResistTotal", 75),
        cold_res_uncapped: uncapped_res("ColdResist", "ColdResistOverCap", "ColdResistTotal", 75),
        lightning_res_uncapped: uncapped_res(
            "LightningResist",
            "LightningResistOverCap",
            "LightningResistTotal",
            75,
        ),
        chaos_res_uncapped: uncapped_res(
            "ChaosResist",
            "ChaosResistOverCap",
            "ChaosResistTotal",
            0,
        ),
        max_fire_res: get("FireResistMax")
            .or_else(|| get("MaxFireResist"))
            .map(|v| v.round() as i32)
            .unwrap_or(75),
        max_cold_res: get("ColdResistMax")
            .or_else(|| get("MaxColdResist"))
            .map(|v| v.round() as i32)
            .unwrap_or(75),
        max_lightning_res: get("LightningResistMax")
            .or_else(|| get("MaxLightningResist"))
            .map(|v| v.round() as i32)
            .unwrap_or(75),
        max_chaos_res: get("ChaosResistMax")
            .or_else(|| get("MaxChaosResist"))
            .map(|v| v.round() as i32)
            .unwrap_or(75),
    }
}

/// Inject cap-preserving resistance, attribute, and Spirit floor constraints when shopping to
/// replace an equipped item (`min_res = max(0, eq_res - overcap_buffer)`), fixing PoB2's notorious
/// 0-weight overcap blind spot!
fn build_overcap_safe_floor_filters(
    slot: &str,
    equipped_map: &BTreeMap<String, String>,
    baseline: &BuildBaselineStats,
    is_ci: bool,
) -> Vec<WeightedStatFilter> {
    let eq_parsed: Option<ParsedPoe2Item> = if slot == "Ring" {
        // When both rings are worn, constrain against the WEAKER ring you'd actually replace!
        match (equipped_map.get("Ring"), equipped_map.get("Ring 2")) {
            (Some(r1), Some(r2)) => {
                let p1 = parse_poe2_item(r1, None);
                let p2 = parse_poe2_item(r2, None);
                let s1 = p1.total_ele_res() + p1.effective_life() * 0.5;
                let s2 = p2.total_ele_res() + p2.effective_life() * 0.5;
                Some(if s1 <= s2 { p1 } else { p2 })
            }
            (Some(r1), None) => Some(parse_poe2_item(r1, None)),
            (None, Some(r2)) => Some(parse_poe2_item(r2, None)),
            (None, None) => None,
        }
    } else {
        equipped_map.get(slot).map(|raw| parse_poe2_item(raw, None))
    };

    let Some(eq) = eq_parsed else {
        return Vec::new();
    };

    let mut floors = Vec::new();

    // 1) Elemental & Chaos Resistance cap-preservation floors
    for (stat_enum, trade_id, label, uncapped, cap, skip) in [
        (
            StatId::FireRes,
            "pseudo.pseudo_total_fire_resistance",
            "Min Fire Res (Keep Cap)",
            baseline.fire_res_uncapped,
            baseline.max_fire_res,
            false,
        ),
        (
            StatId::ColdRes,
            "pseudo.pseudo_total_cold_resistance",
            "Min Cold Res (Keep Cap)",
            baseline.cold_res_uncapped,
            baseline.max_cold_res,
            false,
        ),
        (
            StatId::LightningRes,
            "pseudo.pseudo_total_lightning_resistance",
            "Min Lightning Res (Keep Cap)",
            baseline.lightning_res_uncapped,
            baseline.max_lightning_res,
            false,
        ),
        (
            StatId::ChaosRes,
            "pseudo.pseudo_total_chaos_resistance",
            "Min Chaos Res (Keep Cap)",
            baseline.chaos_res_uncapped,
            baseline.max_chaos_res,
            is_ci || baseline.chaos_res_uncapped < baseline.max_chaos_res,
        ),
    ] {
        if skip {
            continue;
        }
        let eq_res = eq.stats.get(&stat_enum).copied().unwrap_or(0.0);
        if eq_res >= 8.0 {
            let overcap_buffer = (uncapped - cap).max(0) as f64;
            let min_res = (eq_res - overcap_buffer).floor();
            if min_res >= 8.0 {
                floors.push(WeightedStatFilter::new(trade_id, label).with_min(min_res));
            }
        }
    }

    // 2) Attribute requirement-preservation floors
    let (eq_str, eq_dex, eq_int) = item_granted_attributes(&eq);
    for (eq_attr, tot, req, trade_id, label) in [
        (
            eq_str,
            baseline.str_total,
            baseline.req_str_gear_gems,
            "pseudo.pseudo_total_strength",
            "Min Strength (Keep Gear/Gem Req)",
        ),
        (
            eq_dex,
            baseline.dex_total,
            baseline.req_dex_gear_gems,
            "pseudo.pseudo_total_dexterity",
            "Min Dexterity (Keep Gear/Gem Req)",
        ),
        (
            eq_int,
            baseline.int_total,
            baseline.req_int_gear_gems,
            "pseudo.pseudo_total_intelligence",
            "Min Intelligence (Keep Gear/Gem Req)",
        ),
    ] {
        if eq_attr >= 5 && tot > 0 && req > 0 {
            let surplus = (tot - req).max(0);
            let min_attr = eq_attr - surplus;
            if min_attr >= 5 {
                floors.push(WeightedStatFilter::new(trade_id, label).with_min(min_attr as f64));
            }
        }
    }

    // 3) Spirit reservation-preservation floor
    let eq_spirit = eq.stats.get(&StatId::Spirit).copied().unwrap_or(0.0).round() as i32;
    if eq_spirit >= 5 && baseline.spirit_reserved > 0 {
        let spirit_surplus = (baseline.spirit_total - baseline.spirit_reserved).max(0);
        let min_spirit = eq_spirit - spirit_surplus;
        if min_spirit >= 5 {
            floors.push(
                WeightedStatFilter::new("explicit.stat_3984865854", "Min Spirit (Keep Buffs)")
                    .with_min(min_spirit as f64),
            );
        }
    }

    floors
}

fn make_slug_id(prefix: &str, ascendancy: &str, class_name: &str, level: u32, skill: &str) -> String {
    let who = if ascendancy.is_empty() {
        class_name
    } else {
        ascendancy
    };
    let raw = format!("{prefix}-{who}-{skill}-lv{level}").to_ascii_lowercase();
    let mut slug = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    slug.trim_matches('-').to_string()
}

fn parse_pob2_xml_bundle(xml: &str, league: &str) -> Result<ParsedPob2Bundle> {
    let build_tag = iter_opening_tags(xml, "Build")
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("No <Build ...> element found in PoB2 XML"))?;

    let class_name = xml_attr(build_tag, "className").unwrap_or_else(|| "Exile".to_string());
    let ascendancy = xml_attr(build_tag, "ascendClassName")
        .filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("none"))
        .unwrap_or_default();
    let level = xml_attr(build_tag, "level")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1)
        .clamp(1, 100);

    // Parse <PlayerStat stat="..." value="..."/>
    let mut player_stats: BTreeMap<String, f64> = BTreeMap::new();
    for tag in iter_opening_tags(xml, "PlayerStat") {
        if let (Some(stat), Some(val_s)) = (xml_attr(tag, "stat"), xml_attr(tag, "value")) {
            if let Ok(val) = val_s.trim().parse::<f64>() {
                if val.is_finite() {
                    player_stats.insert(stat, val);
                }
            }
        }
    }

    let keystones = detect_pob2_keystones(xml, &ascendancy, &player_stats);
    let is_ci = has_keystone_in_slice(&keystones, "chaos inoculation");

    // Extract <SkillSet> variants if present, or top-level <Skills>
    let skill_sets = extract_xml_blocks(xml, "SkillSet");
    let active_skill_set_id = iter_opening_tags(xml, "Skills")
        .into_iter()
        .next()
        .and_then(|t| xml_attr(t, "activeSkillSet"));

    let (global_main_skill, global_supports, global_spirit_skills) = if !skill_sets.is_empty() {
        let chosen_body = active_skill_set_id
            .as_deref()
            .and_then(|aid| {
                skill_sets
                    .iter()
                    .find(|(tag, _)| xml_attr(tag, "id").as_deref() == Some(aid))
                    .map(|(_, b)| *b)
            })
            .unwrap_or(skill_sets[0].1);
        extract_skills_and_spirit_from_fragment(chosen_body)
    } else {
        extract_skills_and_spirit_from_fragment(xml)
    };
    let main_skill = global_main_skill.unwrap_or_else(|| "Main Skill".to_string());

    // Extract <Item id="..."> library + <ItemSet id="..." title="..."> loadouts (scoped cleanly!)
    let items_by_id = extract_pob2_items(xml);
    let active_item_set_id = iter_opening_tags(xml, "Items")
        .into_iter()
        .next()
        .and_then(|t| xml_attr(t, "activeItemSet"));
    let item_sets = extract_xml_blocks(xml, "ItemSet");

    let mut variants: Vec<BuildLoadoutVariant> = Vec::new();
    let mut active_variant_idx = 0usize;

    if !item_sets.is_empty() {
        for (idx, (open_tag, body)) in item_sets.iter().enumerate() {
            let set_id = xml_attr(open_tag, "id").unwrap_or_else(|| format!("{}", idx + 1));
            if active_item_set_id.as_deref() == Some(set_id.as_str()) {
                active_variant_idx = idx;
            }
            let title = xml_attr(open_tag, "title")
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| format!("Loadout {}", idx + 1));
            let eq_map = collect_slots_from_xml_fragment(body, &items_by_id);

            // Pair matching <SkillSet> by id or index when available
            let (_, var_supports, var_spirit) = skill_sets
                .iter()
                .find(|(stag, _)| xml_attr(stag, "id").as_deref() == Some(set_id.as_str()))
                .or_else(|| skill_sets.get(idx))
                .map(|(_, sbody)| extract_skills_and_spirit_from_fragment(sbody))
                .unwrap_or_else(|| {
                    (
                        None,
                        global_supports.clone(),
                        global_spirit_skills.clone(),
                    )
                });
            let baseline = parse_baseline_from_player_stats(&player_stats, &eq_map, &var_spirit);
            variants.push(BuildLoadoutVariant {
                id: set_id,
                title,
                equipped_items: eq_map,
                baseline,
                active_supports: var_supports,
                spirit_skills: var_spirit,
            });
        }
    } else {
        let eq_map = collect_slots_from_xml_fragment(xml, &items_by_id);
        let baseline =
            parse_baseline_from_player_stats(&player_stats, &eq_map, &global_spirit_skills);
        variants.push(BuildLoadoutVariant {
            id: "1".to_string(),
            title: "Default".to_string(),
            equipped_items: eq_map,
            baseline,
            active_supports: global_supports,
            spirit_skills: global_spirit_skills,
        });
    }

    let active_var = &variants[active_variant_idx];
    let equipped_map = active_var.equipped_items.clone();
    let active_baseline = active_var.baseline.clone();

    let detected_weapon_class = equipped_map
        .get("Weapon")
        .and_then(|raw| parse_poe2_item(raw, None).weapon_class);
    let has_offhand = equipped_map.contains_key("Shield / Offhand");

    // Resistance deficits relative to PoE2's cap (suppressing Chaos Res deficit when CI is active!)
    let mut resistance_deficits: Vec<(String, i32)> = Vec::new();
    for (stat_key, over_key, label, cap, skip) in [
        (
            "FireResist",
            "FireResistOverCap",
            "Fire Resistance",
            active_baseline.max_fire_res,
            false,
        ),
        (
            "ColdResist",
            "ColdResistOverCap",
            "Cold Resistance",
            active_baseline.max_cold_res,
            false,
        ),
        (
            "LightningResist",
            "LightningResistOverCap",
            "Lightning Resistance",
            active_baseline.max_lightning_res,
            false,
        ),
        (
            "ChaosResist",
            "ChaosResistOverCap",
            "Chaos Resistance",
            active_baseline.max_chaos_res,
            is_ci,
        ),
    ] {
        if skip {
            continue;
        }
        if let Some(&val) = player_stats.get(stat_key) {
            let over = player_stats.get(over_key).copied().unwrap_or(0.0).max(0.0);
            let rounded = (val + over).round() as i32;
            if rounded < cap {
                resistance_deficits.push((label.to_string(), cap - rounded));
            }
        }
    }

    let life_pool = active_baseline.life;
    let es_pool = active_baseline.es;
    let prefers_es = is_ci || es_pool > life_pool * 0.9;
    let is_caster = matches!(
        detected_weapon_class.as_deref(),
        Some("Wand" | "Staff" | "Sceptre")
    ) || matches!(
        class_name.to_ascii_lowercase().as_str(),
        "sorceress" | "witch"
    );

    let class_label = if ascendancy.is_empty() {
        class_name.clone()
    } else {
        format!("{ascendancy} ({class_name})")
    };
    let profile_name = format!(
        "PoB2 · {} Lv{} · {}",
        if ascendancy.is_empty() {
            &class_name
        } else {
            &ascendancy
        },
        level,
        main_skill
    );
    let build_id = make_slug_id("pob2", &ascendancy, &class_name, level, &main_skill);

    // Build weighted slot upgrade search presets + cap/attribute-preserving floor constraints!
    let mut slot_upgrade_presets: Vec<(String, MarketSearchQuery)> = Vec::new();
    let target_slots = [
        "Weapon",
        "Body Armour",
        "Helm",
        "Gloves",
        "Boots",
        "Amulet",
        "Ring",
        "Belt",
    ];
    for slot in target_slots {
        let mut q = MarketSearchQuery::default_for(
            league.to_string(),
            "exalted".to_string(),
            Some(level),
        );
        q.category = slot_to_market_category(slot, detected_weapon_class.as_deref());
        q.use_my_level = true;

        let mut weights: Vec<WeightedStatFilter> = Vec::new();
        let mut sort_entries: Vec<SortStatWeight> = Vec::new();

        if slot == "Weapon" {
            if is_caster {
                weights.push(
                    WeightedStatFilter::new("explicit.stat_2974417149", "+#% increased Spell Damage")
                        .with_weight(1.5),
                );
                weights.push(
                    WeightedStatFilter::new("explicit.stat_124131830", "+# to Level of all Spell Skills")
                        .with_weight(35.0),
                );
                weights.push(
                    WeightedStatFilter::new("explicit.stat_2891184298", "#% increased Cast Speed")
                        .with_weight(2.0),
                );
                sort_entries.push(SortStatWeight::new(
                    "explicit.stat_2974417149",
                    "Spell Damage",
                    1.5,
                ));
                sort_entries.push(SortStatWeight::new(
                    "explicit.stat_124131830",
                    "+Spell Skills",
                    35.0,
                ));
                q.sort = MarketSort::ComboValueDesc {
                    entries: sort_entries,
                };
            } else {
                q.sort = MarketSort::DpsDesc;
                weights.push(
                    WeightedStatFilter::new("explicit.stat_3035140377", "+# to Level of all Melee Skills")
                        .with_weight(30.0),
                );
                weights.push(
                    WeightedStatFilter::new("explicit.stat_210067635", "#% increased Attack Speed")
                        .with_weight(2.5),
                );
            }
        } else {
            if prefers_es {
                weights.push(
                    WeightedStatFilter::new(
                        "pseudo.pseudo_total_energy_shield",
                        "+# total Energy Shield",
                    )
                    .with_weight(1.5),
                );
                sort_entries.push(SortStatWeight::new(
                    "pseudo.pseudo_total_energy_shield",
                    "Total ES",
                    1.5,
                ));
            } else {
                weights.push(
                    WeightedStatFilter::new("pseudo.pseudo_total_life", "+# total maximum Life")
                        .with_weight(1.5),
                );
                sort_entries.push(SortStatWeight::new(
                    "pseudo.pseudo_total_life",
                    "Total Life",
                    1.5,
                ));
            }

            if slot == "Boots" {
                weights.push(
                    WeightedStatFilter::new(
                        "pseudo.pseudo_increased_movement_speed",
                        "#% increased Movement Speed",
                    )
                    .with_min(20.0)
                    .with_weight(3.5),
                );
                sort_entries.push(SortStatWeight::new(
                    "pseudo.pseudo_increased_movement_speed",
                    "Move Speed",
                    3.5,
                ));
            }

            // Boost uncapped resistance weights dynamically from PoB2 <PlayerStat> deficits!
            let mut added_specific_res = false;
            for (res_name, deficit) in &resistance_deficits {
                let (stat_id, short_lbl) = match res_name.as_str() {
                    "Fire Resistance" => ("pseudo.pseudo_total_fire_resistance", "Fire Res"),
                    "Cold Resistance" => ("pseudo.pseudo_total_cold_resistance", "Cold Res"),
                    "Lightning Resistance" => {
                        ("pseudo.pseudo_total_lightning_resistance", "Light Res")
                    }
                    "Chaos Resistance" => ("pseudo.pseudo_total_chaos_resistance", "Chaos Res"),
                    _ => continue,
                };
                let w = if res_name == "Chaos Resistance" {
                    (1.5 + (*deficit as f64 / 30.0)).min(4.0)
                } else {
                    (2.0 + (*deficit as f64 / 20.0)).min(5.0)
                };
                weights.push(WeightedStatFilter::new(stat_id, res_name).with_weight(w));
                sort_entries.push(SortStatWeight::new(stat_id, short_lbl, w));
                added_specific_res = true;
            }
            if !added_specific_res {
                weights.push(
                    WeightedStatFilter::new(
                        "pseudo.pseudo_total_elemental_resistance",
                        "+#% total Elemental Resistance",
                    )
                    .with_weight(1.5),
                );
                sort_entries.push(SortStatWeight::new(
                    "pseudo.pseudo_total_elemental_resistance",
                    "Ele Res",
                    1.5,
                ));
            }

            q.sort = MarketSort::ComboValueDesc {
                entries: sort_entries,
            };
        }

        if !weights.is_empty() {
            q.stat_groups.push(TradeStatGroup::weight(
                format!("PoB2 {slot} Upgrade"),
                Some(20.0),
                weights,
            ));
        }

        // Inject cap-preserving resistance, attribute, and Spirit floor filters when replacing gear!
        let floor_filters =
            build_overcap_safe_floor_filters(slot, &equipped_map, &active_baseline, is_ci);
        if !floor_filters.is_empty() {
            q.stat_groups.push(TradeStatGroup::and(
                format!("PoB2 {slot} Cap & Req Floors"),
                floor_filters,
            ));
        }

        slot_upgrade_presets.push((slot.to_string(), q));
    }

    let allowed_weapons: Vec<String> = detected_weapon_class.into_iter().collect();
    let variant_titles: Vec<String> = variants.iter().map(|v| v.title.clone()).collect();

    let managed = ManagedBuildProfile {
        id: build_id.clone(),
        label: profile_name.clone(),
        class: class_name.clone(),
        ascendancy: ascendancy.clone(),
        level,
        main_skill,
        keystones: keystones.clone(),
        allowed_weapons: allowed_weapons.clone(),
        allow_offhand: has_offhand,
        variants,
    };

    let mut profile = managed.to_build_profile(active_variant_idx);
    profile.name = profile_name.clone();

    let summary = Pob2ImportSummary {
        build_id,
        profile_name,
        class_label,
        level,
        active_variant_idx,
        variant_titles,
        keystones,
        baseline: active_baseline,
        equipped_imported: equipped_map.len(),
        resistance_deficits,
        slot_upgrade_presets,
    };

    Ok(ParsedPob2Bundle {
        summary,
        managed,
        active_variant_idx,
        equipped_map,
        profile,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_build_profile_has_universal_and_example_rules() {
        let u = default_universal_profile();
        let u_prompt = build_cached_system_prompt(&u);
        assert!(u_prompt.contains("1 Strength = +2 Maximum Life"));
        assert!(u.allowed_weapons.is_empty());
        assert!(u.allow_offhand);

        let p = example_smith_of_kitava_profile();
        let prompt = build_cached_system_prompt(&p);
        assert!(prompt.contains("Coal Stoker"));
        assert!(prompt.contains("Smith's Masterwork"));
        assert!(prompt.contains("Cyclone"));
        assert!(!p.allow_offhand);
    }

    #[test]
    fn inflates_stored_and_fixed_huffman_zlib_and_parses_pob2_xml() {
        // 1) Pure stored zlib payload ("hello pob2!") with valid RFC 1950 header + Adler-32
        let plain = b"hello pob2!";
        let mut stored_zlib = vec![0x78, 0x01]; // CMF=8, CINFO=7, FLG checksum ok
        stored_zlib.push(0x01); // BFINAL=1, BTYPE=00 (stored)
        let len = plain.len() as u16;
        stored_zlib.extend_from_slice(&len.to_le_bytes());
        stored_zlib.extend_from_slice(&(!len).to_le_bytes());
        stored_zlib.extend_from_slice(plain);
        stored_zlib.extend_from_slice(&adler32(plain).to_be_bytes());
        assert_eq!(zlib_inflate_pure_rust(&stored_zlib).unwrap(), plain);

        // 2) Real PoB2 XML import: extracts class, ascendancy, level, items, resistance deficits & weighted presets
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding>
  <Build level="84" className="Warrior" ascendClassName="Smith of Kitava" mainSocketGroup="1">
    <PlayerStat stat="Life" value="3420"/>
    <PlayerStat stat="EnergyShield" value="120"/>
    <PlayerStat stat="FireResist" value="75"/>
    <PlayerStat stat="ColdResist" value="58"/>
    <PlayerStat stat="LightningResist" value="62"/>
    <PlayerStat stat="ChaosResist" value="15"/>
  </Build>
  <Skills>
    <Skill enabled="true">
      <Gem nameSpec="Cyclone" enabled="true"/>
    </Skill>
  </Skills>
  <Items>
    <Item id="1">
Rarity: Rare
Doom Edge
Broad Greatsword
Item Level: 80
Physical Damage: 180-290
Attacks per Second: 1.35
+110% increased Physical Damage
    </Item>
    <Item id="2">
Rarity: Rare
Storm Stride
Iron Greaves
Item Level: 78
+75 to maximum Life
+25% increased Movement Speed
    </Item>
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Boots" itemId="2"/>
  </Items>
</PathOfBuilding>"#;

        let (summary, equipped, profile) =
            parse_pob2_build_code_offline(xml, "Conquerors of Wraeclast").unwrap();
        assert_eq!(summary.level, 84);
        assert_eq!(summary.class_label, "Smith of Kitava (Warrior)");
        assert_eq!(summary.equipped_imported, 2);
        assert!(equipped.contains_key("Weapon"));
        assert!(equipped.contains_key("Boots"));
        assert_eq!(profile.allowed_weapons, vec!["Two Hand Sword".to_string()]);
        assert!(!profile.allow_offhand);

        // Fire is capped at 75 -> omitted; Cold (17), Lightning (13), Chaos (60) deficits captured!
        assert_eq!(
            summary.resistance_deficits,
            vec![
                ("Cold Resistance".to_string(), 17),
                ("Lightning Resistance".to_string(), 13),
                ("Chaos Resistance".to_string(), 60),
            ]
        );
        assert!(!summary.slot_upgrade_presets.is_empty());
        let boots_q = summary
            .slot_upgrade_presets
            .iter()
            .find(|(slot, _)| slot == "Boots")
            .map(|(_, q)| q)
            .expect("Boots preset");
        assert_eq!(boots_q.category, MarketCategory::Boots);
        assert!(
            boots_q.stat_groups.iter().any(|g| {
                g.filters
                    .iter()
                    .any(|f| f.trade_stat_id == "pseudo.pseudo_total_cold_resistance")
            }),
            "Cold resistance deficit must feed weighted upgrade search"
        );
    }

    #[test]
    fn decodes_real_zlib_fixed_and_dynamic_huffman_pob2_codes() {
        // Real Python zlib.compressobj(strategy=Z_FIXED) (BTYPE=1) PoB2 code
        let fixed_code = "eAGzCUgsyfBPcyrNzEnJzEu3swGzFHJSy1JzbJXMTZQUknMSi4v9EnNTbZV88_OylRQSi5NT81KcEcKeeWX52alFSvp2NgE5iZWpRcEliSUKxUDCVsk5PyclKLU4s7hESaEsMacUqNzEAKTSsyQ1txhCKWSm2CoZKtkFJRZlllRaKQDpVC63ovziEoWAzJycxCIu9_ySjMxkhcDSxKKS1CKgyWlpXAEZlcWZyYk5Ci6JuYnpqVYKhkYGukaGBlyOJSWJydnFCgWpRQrBqcn5eSlAOT0TUxt9kGV2NsE5-SUKeWCXh6cmFuTnKRgqKWQCpTzBzgC6TR_qOH20wAEAIr1kRA==";
        let (fixed_sum, fixed_eq, _) =
            parse_pob2_build_code_offline(fixed_code, "Conquerors of Wraeclast")
                .expect("fixed-Huffman PoB2 code must decode");
        assert_eq!(fixed_sum.level, 74);
        assert_eq!(fixed_sum.class_label, "Invoker (Monk)");
        assert_eq!(fixed_sum.equipped_imported, 1);
        assert!(fixed_eq.contains_key("Weapon"));
        assert_eq!(
            fixed_sum.resistance_deficits,
            vec![("Cold Resistance".to_string(), 35)]
        );

        // Real Python zlib.compress(level=9) (BTYPE=2 Dynamic Huffman) full multi-item Stormweaver PoB2 code
        let dyn_code = "eNptVNtu2kAQffdXjFbKE2qNDbQUYSKgCY1EL8Jp87yxB1ixF2t3TeDvOzaEi8OLxztz1nPmzJGH9zslYYvWCaMTFn1uM0CdmVzoVcL-Pj9-6rP70fAP9-vfy0kpZFUYDes3kLhFmbBvMYNMcud-cYUJS43N0KJzDLjLUOfTi5o3Vr0hp4YMFBc6NdkG_cyasqDujDpJvkebeu7B0SNhc7FEBlsuS7ofdXttFt5APWi0q326FijzE7rbb99GPwqLC3TC-RP2y23k1Mi8gfzau4mci9Xaa1KnAe_ehk_X3LgGNKo5hLW4o2G6EVK6Y6Sl8FeJecK8LZF0mqECTZqmBWaka8HthjVAYRM1thnXCM-oCgNpWRTG-huXwrrjeyQGTx7VMYDI6z0tuBV-PwCKGFQfROdhYrnO1sHY-1JjDi9c50F9aV4ZZQD9OGh1wZvDGcwSOE12Eg6IJZ0PXYNWv3cHQmcWuaOPHWrfueIrDFpxfFmbcmpOAMyDYVg1vOAaN7iO0a_Rwj_iq1D74GFXoPXwA3eUXZhXbDI-OAsO1hpAr9sOWp3-XTVGZSM47JAGJ1qduM5XprnMfyDVaZCacYmQSlEQF_dOKRVyc05esYqoVftSgZ9mi9U4RxVaUdyuiCi-E6pUcDXDiU4qja_dkbAX5IXREDEQVHqqdxxeISYm38PYKlPaMyj-ADLencud2k1H94SNf8h_Gq982g==";
        let (dyn_sum, dyn_eq, dyn_prof) =
            parse_pob2_build_code_offline(dyn_code, "Conquerors of Wraeclast")
                .expect("dynamic-Huffman PoB2 code must decode");
        assert_eq!(dyn_sum.level, 92);
        assert_eq!(dyn_sum.class_label, "Stormweaver (Sorceress)");
        assert!(dyn_sum.profile_name.contains("Spark"));
        assert_eq!(dyn_sum.equipped_imported, 3);
        assert!(dyn_eq.contains_key("Weapon"));
        assert!(dyn_eq.contains_key("Body Armour"));
        assert!(dyn_eq.contains_key("Boots"));
        assert_eq!(dyn_prof.allowed_weapons, vec!["Wand".to_string()]);
        assert_eq!(
            dyn_sum.resistance_deficits,
            vec![
                ("Fire Resistance".to_string(), 15),
                ("Lightning Resistance".to_string(), 30),
                ("Chaos Resistance".to_string(), 65),
            ]
        );
        // ES-heavy Stormweaver build must prefer Total ES on armour slots
        let chest_q = dyn_sum
            .slot_upgrade_presets
            .iter()
            .find(|(slot, _)| slot == "Body Armour")
            .map(|(_, q)| q)
            .expect("Body Armour preset");
        assert!(chest_q.stat_groups.iter().any(|g| {
            g.filters
                .iter()
                .any(|f| f.trade_stat_id == "pseudo.pseudo_total_energy_shield")
        }));
    }

    #[test]
    fn multi_variant_pob2_dual_rings_attr_spirit_solver_and_overcap_floors_under_1ms() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding>
  <Build level="93" className="Sorceress" ascendClassName="Stormweaver">
    <PlayerStat stat="Life" value="1"/>
    <PlayerStat stat="EnergyShield" value="6850"/>
    <PlayerStat stat="Mana" value="2400"/>
    <PlayerStat stat="TotalEHP" value="28500"/>
    <PlayerStat stat="FullDPS" value="420000"/>
    <PlayerStat stat="Str" value="58"/>
    <PlayerStat stat="Dex" value="64"/>
    <PlayerStat stat="Int" value="162"/>
    <PlayerStat stat="ReqStr" value="50"/>
    <PlayerStat stat="ReqDex" value="60"/>
    <PlayerStat stat="ReqInt" value="151"/>
    <PlayerStat stat="Spirit" value="175"/>
    <PlayerStat stat="SpiritUnreserved" value="30"/>
    <PlayerStat stat="FireResist" value="75"/>
    <PlayerStat stat="FireResistOverCap" value="7"/>
    <PlayerStat stat="ColdResist" value="58"/>
    <PlayerStat stat="LightningResist" value="75"/>
    <PlayerStat stat="LightningResistOverCap" value="25"/>
    <PlayerStat stat="ChaosResist" value="100"/>
  </Build>
  <Notes>Endgame Chaos Inoculation + Mind Over Matter + Eldritch Battery setup</Notes>
  <Skills activeSkillSet="2">
    <SkillSet id="1" title="Early Maps">
      <Skill enabled="true"><Gem nameSpec="Arc" enabled="true"/></Skill>
    </SkillSet>
    <SkillSet id="2" title="Endgame CI">
      <Skill enabled="true">
        <Gem nameSpec="Spark" enabled="true"/>
        <Gem nameSpec="Arcane Tempo Support" enabled="true"/>
        <Gem nameSpec="Archmage" enabled="true" spiritCost="100"/>
        <Gem nameSpec="Grim Feast" enabled="true" spiritCost="30"/>
      </Skill>
    </SkillSet>
  </Skills>
  <Items activeItemSet="2">
    <Item id="1">
Rarity: Rare
Starter Wand
Attuned Wand
Item Level: 68
+45% increased Spell Damage
    </Item>
    <Item id="2">
Rarity: Rare
Omega Torc
Solar Amulet
Item Level: 82
+45 to Spirit
+25 to Intelligence
+35% to Fire Resistance
    </Item>
    <Item id="3">
Rarity: Rare
Strong Band
Ruby Ring
Item Level: 82
+65 to maximum Energy Shield
+42% to Fire Resistance
+38% to Lightning Resistance
    </Item>
    <Item id="4">
Rarity: Rare
Weak Loop
Sapphire Ring
Item Level: 70
+12 to maximum Energy Shield
+14% to Cold Resistance
    </Item>
    <ItemSet id="1" title="Early Maps">
      <Slot name="Weapon 1" itemId="1"/>
    </ItemSet>
    <ItemSet id="2" title="Endgame CI">
      <Slot name="Amulet" itemId="2"/>
      <Slot name="Ring 1" itemId="3"/>
      <Slot name="Ring 2" itemId="4"/>
    </ItemSet>
  </Items>
</PathOfBuilding>"#;

        let bundle = parse_pob2_managed_build_offline(xml, "Standard").expect("multi-variant pob2");
        assert_eq!(bundle.active_variant_idx, 1);
        assert_eq!(bundle.summary.variant_titles, vec!["Early Maps", "Endgame CI"]);
        assert!(bundle.profile.is_chaos_inoculation());
        assert!(bundle.profile.has_mind_over_matter());
        assert!(bundle.profile.has_eldritch_battery());
        // Active ItemSet 2 must NOT leak Weapon 1 from ItemSet 1!
        assert!(!bundle.equipped_map.contains_key("Weapon"));
        assert!(bundle.equipped_map.contains_key("Amulet"));
        assert!(bundle.equipped_map.contains_key("Ring"));
        assert!(bundle.equipped_map.contains_key("Ring 2"));
        assert_eq!(bundle.summary.baseline.spirit_total, 175);
        assert_eq!(bundle.summary.baseline.spirit_reserved, 145);

        // Overcap-safe "Shop Slot Upgrade" floor constraints on Amulet:
        // Amulet holds +35% Fire Res while Fire overcap buffer is only +7% (82% vs 75% cap) -> min Fire Res = 28%!
        // Amulet holds +25 INT while INT surplus is 162 - 151 = 11 -> min INT = 14!
        // Amulet holds +45 Spirit while Spirit surplus is 175 - 145 = 30 -> min Spirit = 15!
        let amulet_q = bundle
            .summary
            .slot_upgrade_presets
            .iter()
            .find(|(s, _)| s == "Amulet")
            .map(|(_, q)| q)
            .expect("Amulet preset");
        let floor_grp = amulet_q
            .stat_groups
            .iter()
            .find(|g| g.label.contains("Floors"))
            .expect("Amulet Cap & Req Floors group");
        assert!(floor_grp.filters.iter().any(|f| {
            f.trade_stat_id == "pseudo.pseudo_total_fire_resistance" && f.min_value == Some(28.0)
        }));
        assert!(floor_grp.filters.iter().any(|f| {
            f.trade_stat_id == "pseudo.pseudo_total_intelligence" && f.min_value == Some(14.0)
        }));
        assert!(floor_grp.filters.iter().any(|f| {
            f.trade_stat_id == "explicit.stat_3984865854" && f.min_value == Some(15.0)
        }));

        // Put into 16-cap SavedBuildLibrary and test dual-Ring + Attribute/Spirit Break Solver under <1ms!
        let mut lib = SavedBuildLibrary::default();
        lib.upsert_and_activate(bundle.managed, bundle.active_variant_idx);
        let store = EquippedGearStore::default();

        // 1) Candidate Amulet WITH NO INT & NO SPIRIT must trigger BOTH Red INT Break (-14 short) & Red Spirit Break (130/145)!
        let bad_amulet = parse_poe2_item(
            "Item Class: Amulets\nRarity: Rare\nGlass Torc\nGold Amulet\n--------\nItem Level: 82\n--------\n+90 to maximum Energy Shield\n+35% to Cold Resistance",
            None,
        );
        let am_eval = lib
            .evaluate_candidate(&bad_amulet, None, &store)
            .expect("amulet eval");
        let iters = 100u32;
        let t0 = std::time::Instant::now();
        for _ in 0..iters {
            std::hint::black_box(lib.evaluate_candidate(&bad_amulet, None, &store));
        }
        let avg_us = t0.elapsed().as_micros() as f64 / f64::from(iters);
        let budget_us = if cfg!(debug_assertions) { 10_000.0 } else { 1000.0 };
        assert!(
            avg_us < budget_us,
            "evaluate_candidate exceeded budget ({budget_us:.0} µs): {avg_us:.1} µs/call"
        );
        assert!(am_eval.primary.has_hard_break);
        assert!(am_eval
            .primary
            .break_warnings
            .iter()
            .any(|w| w.short_pill.contains("-14 INT short") && w.short_pill.contains("151")));
        assert!(am_eval
            .primary
            .break_warnings
            .iter()
            .any(|w| w.short_pill.contains("130/145 Spirit")));
        // Fixes Cold Res deficit (-17% -> Capped 75%!)
        assert!(am_eval
            .primary
            .resist_relief_notes
            .iter()
            .any(|n| n.contains("Cold") && n.contains("Capped 75%")));

        // 2) Candidate Ring must compare against BOTH Ring 1 and Ring 2, auto-defaulting to weaker Ring 2!
        let cand_ring = parse_poe2_item(
            "Item Class: Rings\nRarity: Rare\nGlacier Loop\nSapphire Ring\n--------\nItem Level: 80\n--------\n+55 to maximum Energy Shield\n+36% to Cold Resistance",
            None,
        );
        let ring_eval = lib
            .evaluate_candidate(&cand_ring, None, &store)
            .expect("dual ring eval");
        assert!(ring_eval.ring1.is_some() && ring_eval.ring2.is_some());
        assert_eq!(ring_eval.default_ring_idx, 2, "must default to weaker Ring 2");
        assert!(ring_eval.primary.is_net_upgrade);

        // 3) Verify 16-build cap enforcement on SavedBuildLibrary
        for idx in 0..20 {
            let mut extra = ManagedBuildProfile {
                id: format!("custom-build-{idx}"),
                label: format!("Custom Build {idx}"),
                ..Default::default()
            };
            extra.variants.push(BuildLoadoutVariant::default());
            lib.upsert_and_activate(extra, 0);
        }
        assert_eq!(lib.builds.len(), MAX_SAVED_BUILDS);
    }

    #[test]
    fn coal_stoker_fire_cascade_and_normalized_weapon_dps_delta() {
        // 1) Smith of Kitava Coal Stoker: +36% Fire Res on candidate Helm cascades +18% Cold & Lightning Res!
        let eq_helm = parse_poe2_item(
            "Item Class: Helmets\nRarity: Rare\nOld Brow\nGreathelm\n--------\nArmour: 180\n--------\nItem Level: 75\n--------\n+90 to maximum Life",
            None,
        );
        let cand_helm = parse_poe2_item(
            "Item Class: Helmets\nRarity: Rare\nForge Crown\nGreathelm\n--------\nArmour: 220\n--------\nItem Level: 80\n--------\n+120 to maximum Life\n+36% to Fire Resistance",
            None,
        );
        let smith_base = BuildBaselineStats {
            life: 3600.0,
            fire_res_uncapped: 80,
            cold_res_uncapped: 60, // -15% deficit
            lightning_res_uncapped: 70, // -5% deficit
            ..Default::default()
        };
        let keystones = vec!["Coal Stoker".to_string()];
        let helm_rep = evaluate_single_slot_delta(
            "Helm",
            &eq_helm,
            &cand_helm,
            Some(&smith_base),
            &keystones,
            &[],
        );
        assert!(helm_rep.is_net_upgrade);
        assert!(helm_rep
            .resist_relief_notes
            .iter()
            .any(|n| n.contains("Cold") && n.contains("Capped 75%")));
        assert!(helm_rep
            .resist_relief_notes
            .iter()
            .any(|n| n.contains("Lightning") && n.contains("Capped 75%")));

        // 2) Normalized Weapon DPS comparison: uncrafted 0% Q, 0-rune Greatsword (360 raw DPS -> 518.4 potential)
        //    vs worn Q20% + 2x Iron Rune Greatsword (460.8 raw & potential DPS) -> +12.5% potential upgrade!
        let worn_sword = parse_poe2_item(
            "Item Class: Two Hand Swords\nRarity: Rare\nWorn Edge\nBroad Greatsword\n--------\nQuality: +20%\nPhysical Damage: 288-480\nAttacks per Second: 1.20\n--------\nSockets: S S\n--------\nItem Level: 78\n--------\n20% increased Physical Damage (rune)\n20% increased Physical Damage (rune)\n--------\n100% increased Physical Damage",
            None,
        );
        let raw_drop_sword = parse_poe2_item(
            "Item Class: Two Hand Swords\nRarity: Rare\nUncrafted Titan\nBroad Greatsword\n--------\nPhysical Damage: 225-375\nAttacks per Second: 1.20\n--------\nItem Level: 82\n--------\n100% increased Physical Damage",
            None,
        );
        let wep_rep = evaluate_single_slot_delta(
            "Weapon",
            &worn_sword,
            &raw_drop_sword,
            Some(&smith_base),
            &keystones,
            &[],
        );
        // Raw uncrafted DPS is lower (-21.9%), yet normalized Q20+2xIron potential is +12.5% higher!
        assert!(wep_rep.raw_weapon_dps_pct_delta.unwrap() < 0.0);
        assert!(wep_rep.weapon_dps_pct_delta.unwrap() > 11.0);
        assert!(wep_rep.is_net_upgrade);
    }
}
