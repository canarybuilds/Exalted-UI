use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::config::{builds_dir, ensure_dirs, equipped_gear_path};
use crate::parser::parse_poe2_item;
use crate::trade::{
    MarketCategory, MarketSearchQuery, MarketSort, SortStatWeight, TradeStatGroup,
    WeightedStatFilter,
};

fn default_true() -> bool {
    true
}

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
    pub phases: Vec<BuildPhase>,
    pub ascendancy_mechanics: Vec<String>,
    pub stat_priorities: Vec<String>,
    pub avoid_or_low_value: Vec<String>,
    pub slot_guidance: BTreeMap<String, String>,
    pub crafting_tips: Vec<String>,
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
    pub profile_name: String,
    pub class_label: String,
    pub level: u32,
    pub equipped_imported: usize,
    pub resistance_deficits: Vec<(String, i32)>,
    pub slot_upgrade_presets: Vec<(String, MarketSearchQuery)>,
}

/// Pure-Rust offline Path of Building 2 (PoB2) build code importer (supports URL-safe or standard
/// Base64 + RFC 1950 zlib/RFC 1951 DEFLATE — stored, fixed Huffman, and dynamic Huffman — as well
/// as raw PoB2 XML). Extracts build identity, saves equipped items straight into `EquippedGearStore`,
/// computes uncapped Fire/Cold/Lightning/Chaos resistance deficits, and builds weighted slot upgrade
/// searches ready for Live Market.
#[allow(dead_code)]
pub fn import_pob2_build_code(code_or_xml: &str, league: &str) -> Result<Pob2ImportSummary> {
    let (summary, equipped_map, _profile) = parse_pob2_build_code_offline(code_or_xml, league)?;
    for (slot, raw_text) in &equipped_map {
        let _ = save_equipped_item(&summary.profile_name, slot, raw_text);
    }
    Ok(summary)
}

/// Pure offline parser backing `import_pob2_build_code` (does not write disk; useful for preview & tests).
#[allow(dead_code)]
pub fn parse_pob2_build_code_offline(
    code_or_xml: &str,
    league: &str,
) -> Result<(Pob2ImportSummary, BTreeMap<String, String>, BuildProfile)> {
    let xml = decode_pob2_code_to_xml(code_or_xml)?;
    parse_pob2_xml(&xml, league)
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
    let mut lines: Vec<String> = Vec::new();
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
        {
            continue;
        }
        let cleaned = t
            .strip_prefix("{crafted}")
            .or_else(|| t.strip_prefix("{fractured}"))
            .or_else(|| t.strip_prefix("{implicit}"))
            .or_else(|| t.strip_prefix("{rune}"))
            .unwrap_or(t)
            .trim();
        if !cleaned.is_empty() {
            lines.push(cleaned.to_string());
        }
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

#[allow(dead_code)]
fn parse_pob2_xml(
    xml: &str,
    league: &str,
) -> Result<(Pob2ImportSummary, BTreeMap<String, String>, BuildProfile)> {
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

    // Detect main skill from <Skill ...> / <Gem ...>
    let main_skill = iter_opening_tags(xml, "Gem")
        .into_iter()
        .filter(|t| {
            xml_attr(t, "enabled")
                .map(|e| !e.eq_ignore_ascii_case("false"))
                .unwrap_or(true)
        })
        .find_map(|t| {
            let name = xml_attr(t, "nameSpec").or_else(|| xml_attr(t, "skillId"))?;
            let low = name.to_ascii_lowercase();
            (!low.contains("support") && !name.trim().is_empty()).then_some(name)
        })
        .unwrap_or_else(|| "Main Skill".to_string());

    // Extract items + active slot bindings
    let items_by_id = extract_pob2_items(xml);
    let mut equipped_map: BTreeMap<String, String> = BTreeMap::new();
    let mut detected_weapon_class: Option<String> = None;
    let mut has_offhand = false;

    for slot_tag in iter_opening_tags(xml, "Slot") {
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
            if slot_key == "Weapon" && detected_weapon_class.is_none() {
                let parsed = parse_poe2_item(raw_item, None);
                detected_weapon_class = parsed.weapon_class;
            }
            if slot_key == "Shield / Offhand" {
                has_offhand = true;
            }
            equipped_map
                .entry(slot_key.to_string())
                .or_insert_with(|| raw_item.clone());
        }
    }

    // Resistance deficits relative to PoE2's 75% cap
    let mut resistance_deficits: Vec<(String, i32)> = Vec::new();
    for (stat_key, label) in [
        ("FireResist", "Fire Resistance"),
        ("ColdResist", "Cold Resistance"),
        ("LightningResist", "Lightning Resistance"),
        ("ChaosResist", "Chaos Resistance"),
    ] {
        if let Some(&val) = player_stats.get(stat_key) {
            let rounded = val.round() as i32;
            if rounded < 75 {
                resistance_deficits.push((label.to_string(), 75 - rounded));
            }
        }
    }

    let life_pool = player_stats.get("Life").copied().unwrap_or(1500.0);
    let es_pool = player_stats.get("EnergyShield").copied().unwrap_or(0.0);
    let prefers_es = es_pool > life_pool * 0.9;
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

    // Build weighted slot upgrade search presets for Live Market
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

        slot_upgrade_presets.push((slot.to_string(), q));
    }

    let mut profile = default_universal_profile();
    profile.id = format!(
        "pob2-{}",
        class_name.to_ascii_lowercase().replace(' ', "-")
    );
    profile.name = profile_name.clone();
    profile.class = class_name;
    profile.ascendancy = if ascendancy.is_empty() {
        "Unascended".to_string()
    } else {
        ascendancy
    };
    profile.allowed_weapons = detected_weapon_class.into_iter().collect();
    profile.allow_offhand = has_offhand;

    let summary = Pob2ImportSummary {
        profile_name,
        class_label,
        level,
        equipped_imported: equipped_map.len(),
        resistance_deficits,
        slot_upgrade_presets,
    };

    Ok((summary, equipped_map, profile))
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
}
