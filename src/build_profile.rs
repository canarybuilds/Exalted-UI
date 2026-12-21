use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::config::{builds_dir, ensure_dirs, equipped_gear_path};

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
}
