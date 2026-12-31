use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use crate::llm::{ComparisonStatDiff, ItemComparison};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatId {
    TotalDps,
    PhysDps,
    EleDps,
    ChaosDps,
    AttacksPerSecond,
    BaseCritChance,
    Armour,
    Evasion,
    EnergyShield,
    BlockChance,
    EffectiveLife,
    MaxLife,
    Strength,
    Dexterity,
    Intelligence,
    AllAttributes,
    MaxMana,
    LifeRegen,
    ManaRegen,
    ManaFlaskRecovery,
    LifeFlaskRecovery,
    FlaskChargesGained,
    MovementSpeed,
    AttackSpeed,
    CastSpeed,
    FireRes,
    ColdRes,
    LightningRes,
    ChaosRes,
    AllEleRes,
    MaxFireRes,
    CharmSlots,
    IncPhysDmg,
    EleDamageWithAttacks,
    FireDamagePct,
    ColdDamagePct,
    LightningDamagePct,
    SpellDamage,
    CritChance,
    CritDamageBonus,
    Accuracy,
    StunBuildup,
    StunDuration,
    StunThreshold,
    ArmourBreak,
    IgniteChance,
    BleedChance,
    FreezeBuildup,
    ShockChance,
    AreaOfEffect,
    MeleeLevels,
    FireSkillLevels,
    MinionSkillLevels,
    AllSkillLevels,
    Spirit,
    ItemRarity,
    LifeOnKill,
    ManaOnKill,
    LifeOnHit,
    LifeLeech,
    ManaLeech,
    ReducedAttrReqs,
    LightRadius,
}

impl StatId {
    pub fn label(self) -> &'static str {
        match self {
            StatId::TotalDps => "Total DPS",
            StatId::PhysDps => "Phys DPS",
            StatId::EleDps => "Ele DPS",
            StatId::ChaosDps => "Chaos DPS",
            StatId::AttacksPerSecond => "Attack Speed",
            StatId::BaseCritChance => "Base Crit Chance",
            StatId::Armour => "Armour",
            StatId::Evasion => "Evasion",
            StatId::EnergyShield => "Energy Shield",
            StatId::BlockChance => "Block Chance",
            StatId::EffectiveLife => "Eff. Life (Life+2×STR)",
            StatId::MaxLife => "Maximum Life",
            StatId::Strength => "Strength",
            StatId::Dexterity => "Dexterity",
            StatId::Intelligence => "Intelligence",
            StatId::AllAttributes => "All Attributes",
            StatId::MaxMana => "Maximum Mana",
            StatId::LifeRegen => "Life Regen/s",
            StatId::ManaRegen => "Mana Regen",
            StatId::ManaFlaskRecovery => "Mana Flask Recov.",
            StatId::LifeFlaskRecovery => "Life Flask Recov.",
            StatId::FlaskChargesGained => "Flask Charges",
            StatId::MovementSpeed => "Move Speed",
            StatId::AttackSpeed => "Inc. Attack Speed",
            StatId::CastSpeed => "Cast Speed",
            StatId::FireRes => "Fire Resist",
            StatId::ColdRes => "Cold Resist",
            StatId::LightningRes => "Lightning Resist",
            StatId::ChaosRes => "Chaos Resist",
            StatId::AllEleRes => "All Ele Resist",
            StatId::MaxFireRes => "Max Fire Resist",
            StatId::CharmSlots => "Charm Slots",
            StatId::IncPhysDmg => "Inc. Phys Dmg",
            StatId::EleDamageWithAttacks => "Ele Dmg w/ Attacks",
            StatId::FireDamagePct => "Inc. Fire Dmg",
            StatId::ColdDamagePct => "Inc. Cold Dmg",
            StatId::LightningDamagePct => "Inc. Light. Dmg",
            StatId::SpellDamage => "Inc. Spell Dmg",
            StatId::CritChance => "Inc. Crit Chance",
            StatId::CritDamageBonus => "Crit Dmg Bonus",
            StatId::Accuracy => "Accuracy Rating",
            StatId::StunBuildup => "Stun Buildup",
            StatId::StunDuration => "Stun Duration",
            StatId::StunThreshold => "Stun Threshold",
            StatId::ArmourBreak => "Armour Break",
            StatId::IgniteChance => "Ignite Chance",
            StatId::BleedChance => "Bleed Chance",
            StatId::FreezeBuildup => "Freeze Buildup",
            StatId::ShockChance => "Shock Chance",
            StatId::AreaOfEffect => "Area of Effect",
            StatId::MeleeLevels => "+Melee Skill Lvls",
            StatId::FireSkillLevels => "+Fire Skill Lvls",
            StatId::MinionSkillLevels => "+Minion Skill Lvls",
            StatId::AllSkillLevels => "+All Skill Lvls",
            StatId::Spirit => "Spirit",
            StatId::ItemRarity => "Item Rarity",
            StatId::LifeOnKill => "Life on Kill",
            StatId::ManaOnKill => "Mana on Kill",
            StatId::LifeOnHit => "Life on Hit",
            StatId::LifeLeech => "Life Leech",
            StatId::ManaLeech => "Mana Leech",
            StatId::ReducedAttrReqs => "Reduced Attr Reqs",
            StatId::LightRadius => "Light Radius",
        }
    }

    pub fn format_val(self, v: f64) -> String {
        match self {
            StatId::TotalDps | StatId::PhysDps | StatId::EleDps | StatId::ChaosDps => format!("{:.1}", v),
            StatId::AttacksPerSecond => format!("{:.2}/s", v),
            StatId::BaseCritChance => format!("{:.2}%", v),
            StatId::LifeRegen => format!("{:.1}/s", v),
            StatId::LifeLeech | StatId::ManaLeech => format!("{:.1}%", v),
            StatId::BlockChance
            | StatId::ManaRegen
            | StatId::ManaFlaskRecovery
            | StatId::LifeFlaskRecovery
            | StatId::FlaskChargesGained
            | StatId::MovementSpeed
            | StatId::AttackSpeed
            | StatId::CastSpeed
            | StatId::FireRes
            | StatId::ColdRes
            | StatId::LightningRes
            | StatId::ChaosRes
            | StatId::AllEleRes
            | StatId::MaxFireRes
            | StatId::IncPhysDmg
            | StatId::EleDamageWithAttacks
            | StatId::FireDamagePct
            | StatId::ColdDamagePct
            | StatId::LightningDamagePct
            | StatId::SpellDamage
            | StatId::CritChance
            | StatId::CritDamageBonus
            | StatId::StunBuildup
            | StatId::StunDuration
            | StatId::ArmourBreak
            | StatId::IgniteChance
            | StatId::BleedChance
            | StatId::FreezeBuildup
            | StatId::ShockChance
            | StatId::AreaOfEffect
            | StatId::ItemRarity
            | StatId::ReducedAttrReqs
            | StatId::LightRadius => format!("{:.0}%", v),
            StatId::CharmSlots => format!("{:.0}", v),
            StatId::Armour | StatId::Evasion | StatId::EnergyShield => format!("{:.0}", v),
            _ => format!("+{:.0}", v),
        }
    }

    pub fn format_delta(self, diff: f64, lost_all: bool) -> String {
        let sign = if diff >= 0.0 { "+" } else { "−" };
        let abs = diff.abs();
        let core = match self {
            StatId::TotalDps | StatId::PhysDps | StatId::EleDps | StatId::ChaosDps => format!("{sign}{abs:.1} DPS"),
            StatId::AttacksPerSecond => format!("{sign}{abs:.2}/s"),
            StatId::BaseCritChance => format!("{sign}{abs:.2}%"),
            StatId::LifeRegen => format!("{sign}{abs:.1}/s"),
            StatId::LifeLeech | StatId::ManaLeech => format!("{sign}{abs:.1}%"),
            StatId::BlockChance
            | StatId::ManaRegen
            | StatId::ManaFlaskRecovery
            | StatId::LifeFlaskRecovery
            | StatId::FlaskChargesGained
            | StatId::MovementSpeed
            | StatId::AttackSpeed
            | StatId::CastSpeed
            | StatId::FireRes
            | StatId::ColdRes
            | StatId::LightningRes
            | StatId::ChaosRes
            | StatId::AllEleRes
            | StatId::MaxFireRes
            | StatId::IncPhysDmg
            | StatId::EleDamageWithAttacks
            | StatId::FireDamagePct
            | StatId::ColdDamagePct
            | StatId::LightningDamagePct
            | StatId::SpellDamage
            | StatId::CritChance
            | StatId::CritDamageBonus
            | StatId::StunBuildup
            | StatId::StunDuration
            | StatId::ArmourBreak
            | StatId::IgniteChance
            | StatId::BleedChance
            | StatId::FreezeBuildup
            | StatId::ShockChance
            | StatId::AreaOfEffect
            | StatId::ItemRarity
            | StatId::ReducedAttrReqs
            | StatId::LightRadius => format!("{sign}{abs:.0}%"),
            StatId::CharmSlots => format!("{sign}{abs:.0} Slot"),
            StatId::EffectiveLife | StatId::MaxLife => format!("{sign}{abs:.0} Life"),
            StatId::Armour => format!("{sign}{abs:.0} Armour"),
            StatId::Evasion => format!("{sign}{abs:.0} Evasion"),
            StatId::EnergyShield => format!("{sign}{abs:.0} ES"),
            StatId::ManaOnKill => format!("{sign}{abs:.0} Mana/Kill"),
            StatId::LifeOnKill => format!("{sign}{abs:.0} Life/Kill"),
            StatId::LifeOnHit => format!("{sign}{abs:.0} Life/Hit"),
            _ => format!("{sign}{abs:.0}"),
        };
        if lost_all && diff < 0.0 {
            format!("{core} (LOST)")
        } else {
            core
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ItemCategory {
    Equipment,
    QuestItem,
    Currency,
    SkillGem,
    Waystone,
    Other,
}

impl ItemCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            ItemCategory::Equipment => "EQUIPMENT",
            ItemCategory::QuestItem => "QUEST_ITEM",
            ItemCategory::Currency => "CURRENCY_OR_CRAFTING",
            ItemCategory::SkillGem => "SKILL_OR_SUPPORT_GEM",
            ItemCategory::Waystone => "WAYSTONE_OR_TABLET",
            ItemCategory::Other => "OTHER",
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ParsedPoe2Item {
    pub name: String,
    pub base_type: Option<String>,
    pub item_class: Option<String>,
    pub rarity: String,
    pub category: ItemCategory,
    pub slot: String,
    pub weapon_class: Option<String>,
    pub identified: bool,
    pub is_equipped: bool,
    pub is_corrupted: bool,
    pub from_clipboard: bool,
    pub item_level: Option<u32>,
    pub req_level: Option<u32>,
    pub gem_level: Option<u32>,
    pub sockets: Option<u32>,
    pub quality: Option<u32>,
    pub explicit_mod_count: usize,
    pub stats: BTreeMap<StatId, f64>,
    pub display_lines: Vec<String>,
    pub extra_mod_lines: Vec<String>,
    /// Optional parsed `(min, max)` roll bounds keyed by `display_lines` index when captured from
    /// `Ctrl+Alt+C` or Alt-Inspect OCR notation like `38(30-40)%`.
    pub mod_roll_bounds: HashMap<usize, (f64, f64)>,
    /// Cleaned socketed rune modifier lines `(rune)` / `(added rune)` preserved for base normalization.
    pub rune_mod_lines: Vec<String>,
    /// Parsed Waystone tier (`1..=16`) when the item is a PoE2 Waystone.
    pub waystone_tier: Option<u32>,
    /// Parsed current stack size (`14` from `Stack Size: 14/20`) for stackable currencies/items.
    pub stack_size: Option<u32>,
}

impl ParsedPoe2Item {
    pub fn display_title(&self) -> String {
        if self.rarity.is_empty()
            || self.rarity == "Unknown"
            || self
                .name
                .to_lowercase()
                .starts_with(&self.rarity.to_lowercase())
        {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.rarity)
        }
    }

    pub fn effective_life(&self) -> f64 {
        let life = self.stats.get(&StatId::MaxLife).copied().unwrap_or(0.0);
        let str_v = self.stats.get(&StatId::Strength).copied().unwrap_or(0.0);
        let all_attr = self.stats.get(&StatId::AllAttributes).copied().unwrap_or(0.0);
        life + 2.0 * (str_v + all_attr)
    }

    /// Total combined Elemental Resistance (Fire + Cold + Lightning).
    pub fn total_ele_res(&self) -> f64 {
        let f = self.stats.get(&StatId::FireRes).copied().unwrap_or(0.0);
        let c = self.stats.get(&StatId::ColdRes).copied().unwrap_or(0.0);
        let l = self.stats.get(&StatId::LightningRes).copied().unwrap_or(0.0);
        f + c + l
    }

    /// Compute the clamped `0..=100` roll percentile for a `display_lines` entry when `(min-max)`
    /// roll bounds were captured via `Ctrl+Alt+C` or Alt-Inspect OCR.
    #[allow(dead_code)]
    pub fn mod_roll_percentile(&self, display_idx: usize) -> Option<u8> {
        let &(lo, hi) = self.mod_roll_bounds.get(&display_idx)?;
        let line = self.display_lines.get(display_idx)?;
        static NUM_RE: OnceLock<Regex> = OnceLock::new();
        let re = NUM_RE.get_or_init(|| Regex::new(r"([+-]?\d+(?:\.\d+)?)").unwrap());
        let val = extract_first_f64(line, re)?;
        Some(compute_roll_percentile(val, lo, hi))
    }

    /// Concise crafting openness badge for identified Magic/Rare equipment (e.g. "2 open affixes").
    pub fn craftable_badge(&self) -> Option<String> {
        if self.category != ItemCategory::Equipment || !self.identified || self.is_corrupted {
            return None;
        }
        let max_affixes = if self.rarity.eq_ignore_ascii_case("Rare") {
            6usize
        } else if self.rarity.eq_ignore_ascii_case("Magic") {
            2usize
        } else {
            return None;
        };
        if self.explicit_mod_count == 0 || self.explicit_mod_count >= max_affixes {
            return None;
        }
        let open = max_affixes - self.explicit_mod_count;
        Some(format!(
            "{open} open affix{}",
            if open == 1 { "" } else { "es" }
        ))
    }

    /// Check deterministic weapon/offhand compatibility for the 2H Sword Warrior build.
    /// ONLY returns `Some(...)` (`NOT_FOR_BUILD`, hiding comparison) for items that CANNOT be used
    /// with the player's weapon setup (wrong weapon class like Bow/Wand/Staff/Mace/1H Sword, or
    /// Offhand/Shield/Quiver/Focus). ALL wearable armour & jewellery slots (including ES/Evasion
    /// pieces like Circlets, Robes, Hoods, etc.) return `None` so the side-by-side comparison
    /// ALWAYS displays!
    /// Check whether this item is incompatible with the active build profile's weapon/offhand rules.
    pub fn build_incompatibility_reason_for(&self, profile: &crate::build_profile::BuildProfile) -> Option<String> {
        if self.category != ItemCategory::Equipment {
            return None;
        }
        if !profile.allowed_weapons.is_empty() {
            if let Some(ref wc) = self.weapon_class {
                let allowed = profile
                    .allowed_weapons
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(wc));
                if !allowed {
                    return Some(format!(
                        "{wc} — active build uses {}",
                        profile.allowed_weapons.join(" / ")
                    ));
                }
            }
        }
        if !profile.allow_offhand && self.slot == "Shield / Offhand" {
            return Some("Offhand / Shield — active build uses no offhand".to_string());
        }
        None
    }

    #[cfg(test)]
    pub fn build_incompatibility_reason(&self) -> Option<String> {
        self.build_incompatibility_reason_for(&crate::build_profile::example_smith_of_kitava_profile())
    }
}

/// Deterministic Exiled-Exchange-2-style PoE2 item parser!
/// Handles BOTH:
///   1) 100%-exact PoE2 `Ctrl+C` clipboard format (`--------` sections, `Item Class:`, `Rarity:`,
///      `\u{200b}` ZWSP stripping, `"You cannot use this item..."` normalization, property-vs-mod
///      isolation so local Armour/Charm Slots are NEVER double-counted), AND
///   2) Controller / Alt-Inspect OCR tooltips (stripping `(min-max)` roll ranges, self-healing
///      clipped edge digits like `8(30-40)%` -> `38%`, and stripping `T10 / T8 / I` tiers).
pub fn parse_poe2_item(raw_text: &str, rarity_hint: Option<&str>) -> ParsedPoe2Item {
    // EE2 `itemTextToSections`: strip UTF-8 BOM and PoE2's Zero-Width Space (`\u{200b}` used for gem icons).
    let stripped_raw = raw_text.replace(['\u{200b}', '\u{feff}'], "");
    let trimmed_head = stripped_raw.trim_start();
    let is_structured_clipboard =
        trimmed_head.starts_with("Item Class: ") || trimmed_head.starts_with("Rarity: ");

    let mut sections: Vec<Vec<String>> = Vec::new();
    if is_structured_clipboard {
        let mut cur: Vec<String> = Vec::new();
        for line in stripped_raw.lines() {
            let cleaned = clean_line(line);
            if cleaned.is_empty() {
                continue;
            }
            if cleaned == "--------" {
                if !cur.is_empty() {
                    sections.push(std::mem::take(&mut cur));
                }
            } else {
                cur.push(cleaned);
            }
        }
        if !cur.is_empty() {
            sections.push(cur);
        }

        // Exact EE2 `parseClipboard` rule: if PoE2 inserts
        // "You cannot use this item. Its stats will be ignored" at the end of Section 0,
        // drop it and merge Section 0 (Item Class / Rarity) onto Section 1 (Item Name / BaseType)!
        if sections.len() >= 2 {
            let has_cannot_use = sections[0]
                .last()
                .map(|l| l.eq_ignore_ascii_case("You cannot use this item. Its stats will be ignored"))
                .unwrap_or(false);
            if has_cannot_use {
                sections[0].pop();
                let header = sections.remove(0);
                let mut merged = header;
                merged.append(&mut sections[0]);
                sections[0] = merged;
            }
        }
    }

    let lines: Vec<String> = if is_structured_clipboard {
        sections.iter().flatten().cloned().collect()
    } else {
        stripped_raw
            .lines()
            .map(clean_line)
            .filter(|l| !l.is_empty())
            .collect()
    };
    let lower_all = lines.join("\n").to_lowercase();

    let identified = if is_structured_clipboard {
        !sections.iter().skip(1).any(|sec| {
            sec.len() == 1
                && (sec[0].eq_ignore_ascii_case("unidentified")
                    || strip_prefix_ci(&sec[0], "unidentified (tier").is_some())
        })
    } else {
        !(lower_all.contains("unidentified")
            || lower_all.contains("unidentifled")
            || lower_all.contains("unidentif"))
    };

    let is_corrupted = if is_structured_clipboard {
        sections.iter().skip(1).any(|sec| {
            sec.iter().any(|l| {
                l.eq_ignore_ascii_case("corrupted") || l.eq_ignore_ascii_case("twice corrupted")
            })
        })
    } else {
        lines.iter().any(|l| l.eq_ignore_ascii_case("corrupted"))
    };

    let is_equipped = lines.iter().any(|l| {
        let t = l.to_lowercase();
        t == "equipped" || t.starts_with("equipped ") || t.ends_with(" equipped")
    });

    // Extract Section 0 metadata (exact Item Class, Rarity, Name, BaseType from clipboard!).
    let mut item_class: Option<String> = None;
    let mut rarity = String::new();
    let mut clip_name_lines: Vec<String> = Vec::new();
    if is_structured_clipboard && !sections.is_empty() {
        for l in &sections[0] {
            if let Some(rest) = strip_prefix_ci(l, "item class:") {
                item_class = Some(rest.trim().to_string());
            } else if let Some(rest) = strip_prefix_ci(l, "rarity:") {
                rarity = rest.trim().to_string();
            } else {
                clip_name_lines.push(l.clone());
            }
        }
    } else {
        for l in &lines {
            if let Some(rest) = strip_prefix_ci(l, "item class:") {
                item_class = Some(rest.trim().to_string());
            } else if let Some(rest) = strip_prefix_ci(l, "rarity:") {
                rarity = rest.trim().to_string();
            }
        }
    }
    if rarity.is_empty() {
        if let Some(h) = rarity_hint {
            rarity = h
                .split_whitespace()
                .next()
                .unwrap_or("Unknown")
                .to_string();
        }
    }

    // Authoritative classification: exact PoE2 `Item Class:` first, fallback to text heuristics.
    let (category, slot, weapon_class) = if let Some(ref ic) = item_class {
        if let Some(mapped) = map_poe2_item_class(ic) {
            mapped
        } else {
            let cat = detect_category(&lower_all, &rarity);
            let wc = detect_weapon_class(&lower_all);
            let sl = detect_slot(&lower_all, &cat, wc.as_deref());
            (cat, sl, wc)
        }
    } else {
        let cat = detect_category(&lower_all, &rarity);
        let wc = detect_weapon_class(&lower_all);
        let sl = detect_slot(&lower_all, &cat, wc.as_deref());
        (cat, sl, wc)
    };

    let (name, base_type) = if is_structured_clipboard && !clip_name_lines.is_empty() {
        if clip_name_lines.len() >= 2 {
            let base = clip_name_lines[1].clone();
            let full = format!("{} — {}", clip_name_lines[0], clip_name_lines[1]);
            (full, Some(base))
        } else {
            let single = clip_name_lines[0].clone();
            (single.clone(), Some(single))
        }
    } else {
        (extract_item_name(&lines, &slot), None)
    };

    let mut stats: BTreeMap<StatId, f64> = BTreeMap::new();
    let mut display_lines: Vec<String> = Vec::new();
    let mut extra_mod_lines: Vec<String> = Vec::new();
    let mut raw_mod_roll_bounds: HashMap<usize, (f64, f64)> = HashMap::new();
    let mut rune_mod_lines: Vec<String> = Vec::new();

    let mut item_level = None;
    let mut req_level = None;
    let mut gem_level = None;
    let mut sockets = None;
    let mut quality = None;
    let mut waystone_tier = extract_waystone_tier_from_title(&name, base_type.as_deref());
    let mut stack_size = None;
    let mut explicit_mod_count = 0usize;
    let mut phys_range: Option<(f64, f64)> = None;
    let mut ele_total_avg: f64 = 0.0;
    let mut chaos_total_avg: f64 = 0.0;

    // Track whether the item's top property block ALREADY provided total Armour / Evasion / ES / Charm Slots
    // (exact EE2 rule: prevents double-counting local `+X to Armour` or `Has 1 Charm Slot` mods!).
    let mut has_base_armour_prop = false;
    let mut has_base_evasion_prop = false;
    let mut has_base_es_prop = false;
    let mut has_base_charm_slots_prop = false;
    let mut in_requirements_block = false;
    // Track `Ctrl+Alt+C` advanced header blocks (`{ Implicit Modifier }`, `{ Enchant }`, etc.)
    // so implicits/enchants/runes/fractured mods aren't miscounted as open/filled explicit affixes.
    let mut header_non_explicit = false;
    let mut header_is_rune = false;

    static ILVL_RE: OnceLock<Regex> = OnceLock::new();
    static REQLVL_RE: OnceLock<Regex> = OnceLock::new();
    static QUAL_RE: OnceLock<Regex> = OnceLock::new();
    static RANGE_RE: OnceLock<Regex> = OnceLock::new();
    static FIRST_NUM_RE: OnceLock<Regex> = OnceLock::new();
    static ROLL_RANGE_RE: OnceLock<Regex> = OnceLock::new();

    let ilvl_re = ILVL_RE.get_or_init(|| Regex::new(r"(?i)item\s+level\s*[:\s]\s*(\d+)").unwrap());
    let reqlvl_re = REQLVL_RE
        .get_or_init(|| Regex::new(r"(?i)(?:requires(?:\s*:)?\s*)?level\s*[:\s]\s*(\d+)").unwrap());
    let qual_re = QUAL_RE.get_or_init(|| Regex::new(r"(?i)quality\s*[:\s]\s*\+?(\d+)%").unwrap());
    let range_re =
        RANGE_RE.get_or_init(|| Regex::new(r"(\d+(?:\.\d+)?)\s*[-–]\s*(\d+(?:\.\d+)?)").unwrap());
    let first_num_re = FIRST_NUM_RE.get_or_init(|| Regex::new(r"([+-]?\d+(?:\.\d+)?)").unwrap());
    // Matches PoE2 Alt-Inspect roll notation like `38(30-40)` or `+11(10-19)` or `8(30-40)` (if first digit clipped!).
    let roll_range_re = ROLL_RANGE_RE.get_or_init(|| {
        Regex::new(r"([+-]?\d+(?:\.\d+)?)\s*\(\s*(\d+(?:\.\d+)?)\s*[-–]\s*(\d+(?:\.\d+)?)\s*\)")
            .unwrap()
    });

    let add_stat = |map: &mut BTreeMap<StatId, f64>, id: StatId, val: f64| {
        *map.entry(id).or_insert(0.0) += val;
    };

    // For structured clipboard text, skip Section 0 (nameplate) when parsing properties & mods!
    let parse_lines: Vec<&String> = if is_structured_clipboard && sections.len() > 1 {
        sections[1..].iter().flatten().collect()
    } else if is_structured_clipboard {
        Vec::new()
    } else {
        lines.iter().collect()
    };

    for raw_line in parse_lines {
        let ll = raw_line.to_lowercase();

        // Track & skip Ctrl+Alt+C advanced modifier header lines like `{ Prefix Modifier "Hale" (Tier: 10) }`
        if raw_line.starts_with('{') && raw_line.ends_with('}') {
            header_is_rune = ll.contains("rune");
            header_non_explicit = ll.contains("implicit")
                || ll.contains("enchant")
                || header_is_rune
                || ll.contains("fractured");
            continue;
        }
        if ll == "equipped"
            || ll == "unidentified"
            || ll.starts_with("unidentified (tier")
            || ll == "corrupted"
            || ll == "twice corrupted"
            || ll == "mirrored"
            || ll == "sanctified"
            || ll == "fractured item"
            || ll.starts_with("item class:")
            || ll.starts_with("rarity:")
            || ll.starts_with("unequip")
            || ll.starts_with("x unequip")
            || ll.contains("alt inspect")
            || ll.starts_with("sell ")
            || ll.starts_with("use ")
            || ll.starts_with("right click ")
            || ll.starts_with("place into ")
            || ll == "--------"
        {
            in_requirements_block = false;
            header_non_explicit = false;
            header_is_rune = false;
            continue;
        }

        if let Some(c) = ilvl_re.captures(raw_line) {
            item_level = c[1].parse().ok();
            in_requirements_block = false;
            continue;
        }
        // Multi-line `Requirements:` section (classic PoE format)
        if ll == "requirements:" || ll == "requirements" {
            in_requirements_block = true;
            continue;
        }
        if in_requirements_block {
            if ll.starts_with("level:") {
                if let Some(v) = extract_first_f64(raw_line, first_num_re) {
                    req_level = Some(v as u32);
                }
                continue;
            }
            if ll.starts_with("str:")
                || ll.starts_with("dex:")
                || ll.starts_with("int:")
                || ll.starts_with("strength:")
                || ll.starts_with("dexterity:")
                || ll.starts_with("intelligence:")
            {
                continue;
            }
            in_requirements_block = false;
        }
        // PoE2 single-line `Requires: Level 5, 16 Str`
        if ll.starts_with("requires") {
            if ll.contains("level") {
                if let Some(c) = reqlvl_re.captures(raw_line) {
                    req_level = c[1].parse().ok();
                }
            }
            continue;
        }
        if let Some(c) = qual_re.captures(raw_line) {
            quality = c[1].parse().ok();
            continue;
        }
        if category == ItemCategory::SkillGem && !in_requirements_block && ll.starts_with("level:") {
            if let Some(v) = extract_first_f64(raw_line, first_num_re) {
                gem_level = Some(v as u32);
                display_lines.push(format!("Gem Level: {:.0}", v));
            }
            continue;
        }
        if ll.starts_with("sockets:") {
            let after_colon = raw_line.split_once(':').map(|(_, r)| r).unwrap_or("");
            let sc = after_colon
                .chars()
                .filter(|&ch| ch == 'S' || ch == 'R' || ch == 'G' || ch == 'B' || ch == 'W' || ch == 'O')
                .count() as u32;
            if sc > 0 {
                sockets = Some(sc);
            }
            continue;
        }
        if ll.starts_with("waystone tier:") {
            if let Some(v) = extract_first_f64(raw_line, first_num_re) {
                let t = v.round() as u32;
                if (1..=20).contains(&t) {
                    waystone_tier = Some(t);
                }
            }
            display_lines.push(strip_clipboard_mod_tags(raw_line));
            continue;
        }
        if ll.starts_with("stack size:") {
            if let Some((_, rest)) = raw_line.split_once(':') {
                let qty_part = rest.split('/').next().unwrap_or("").replace(',', "");
                if let Ok(q) = qty_part.trim().parse::<u32>() {
                    if q > 0 {
                        stack_size = Some(q);
                    }
                }
            }
            display_lines.push(strip_clipboard_mod_tags(raw_line));
            continue;
        }
        if ll.starts_with("grants skill:") {
            display_lines.push(strip_clipboard_mod_tags(raw_line));
            continue;
        }

        // Strip PoE2 Alt-Inspect column labels (`PREFIX `, `SUFFIX `, `IMPLICIT `),
        // clipboard tags like `(implicit)`, `(rune)`, `(augmented)`, AND heal any
        // OCR Alt-Inspect roll notation like `+11(10-19)` or `8(30-40)%`.
        let is_rune_line =
            header_is_rune || ll.contains("(rune)") || ll.contains("(added rune)");
        let decol = strip_inspect_column_prefix(raw_line);
        let detagged = strip_clipboard_mod_tags(&decol);
        let line_roll_bounds = extract_alt_inspect_roll_bounds_with_re(&detagged, roll_range_re);
        let norm_line = heal_alt_inspect_rolls(&detagged, roll_range_re);
        if is_rune_line {
            let cleaned_rune = strip_trailing_tier(&norm_line);
            if !cleaned_rune.is_empty() {
                rune_mod_lines.push(cleaned_rune);
            }
        }
        let pre_display_len = display_lines.len();
        let nl = norm_line.to_lowercase();

        // Base weapon Critical Hit Chance (`Critical Hit Chance: 5.00%`)
        if nl.starts_with("critical hit chance:") || nl.starts_with("eritical hit chance:") || nl.starts_with("critical strike chance:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                if (1.0..=50.0).contains(&v) {
                    stats.insert(StatId::BaseCritChance, v);
                }
            }
            continue;
        }

        // Weapon Damage properties (already include local weapon mods & quality!)
        if nl.starts_with("physical damage:") {
            if let Some(c) = range_re.captures(&norm_line) {
                if let (Ok(lo), Ok(hi)) = (c[1].parse::<f64>(), c[2].parse::<f64>()) {
                    phys_range = Some((lo, hi));
                    display_lines.push(format!("Physical Damage: {lo:.0}-{hi:.0}"));
                }
            }
            continue;
        }
        if nl.starts_with("elemental damage:")
            || nl.starts_with("fire damage:")
            || nl.starts_with("cold damage:")
            || nl.starts_with("lightning damage:")
        {
            for c in range_re.captures_iter(&norm_line) {
                if let (Ok(lo), Ok(hi)) = (c[1].parse::<f64>(), c[2].parse::<f64>()) {
                    ele_total_avg += (lo + hi) / 2.0;
                }
            }
            display_lines.push(strip_trailing_tier(&norm_line));
            continue;
        }
        if nl.starts_with("chaos damage:") {
            for c in range_re.captures_iter(&norm_line) {
                if let (Ok(lo), Ok(hi)) = (c[1].parse::<f64>(), c[2].parse::<f64>()) {
                    chaos_total_avg += (lo + hi) / 2.0;
                }
            }
            display_lines.push(strip_trailing_tier(&norm_line));
            continue;
        }
        if nl.starts_with("attacks per second") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                if (0.5..=5.0).contains(&v) {
                    stats.insert(StatId::AttacksPerSecond, v);
                    display_lines.push(format!("Attacks/s: {v:.2}"));
                }
            }
            continue;
        }

        // Armour / Evasion / Energy Shield / Block / Spirit base properties
        if nl.starts_with("armour:") || nl.starts_with("armor:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                stats.insert(StatId::Armour, v);
                has_base_armour_prop = true;
                display_lines.push(format!("Armour: {v:.0}"));
            }
            continue;
        }
        if nl.starts_with("evasion rating:") || nl.starts_with("evasion:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                stats.insert(StatId::Evasion, v);
                has_base_evasion_prop = true;
                display_lines.push(format!("Evasion: {v:.0}"));
            }
            continue;
        }
        if nl.starts_with("energy shield:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                stats.insert(StatId::EnergyShield, v);
                has_base_es_prop = true;
                display_lines.push(format!("Energy Shield: {v:.0}"));
            }
            continue;
        }
        if nl.starts_with("block chance:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                stats.insert(StatId::BlockChance, v);
                display_lines.push(format!("Block Chance: {v:.0}%"));
            }
            continue;
        }
        if nl.starts_with("spirit:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                add_stat(&mut stats, StatId::Spirit, v);
                display_lines.push(format!("Spirit: {v:.0}"));
            }
            continue;
        }

        // Charm Slots:
        //  - Clipboard property header: `Charm Slots: 1` or `Charm Slots: 2 (augmented)` -> exact TOTAL!
        //  - Tooltip/mod line: `Has 1 Charm Slot`, `Has 2 Charm Slots`, `+1 Charm Slot`
        if nl.starts_with("charm slots:") {
            let v = extract_first_f64(&norm_line, first_num_re)
                .filter(|&x| (1.0..=4.0).contains(&x))
                .unwrap_or(1.0);
            stats.insert(StatId::CharmSlots, v);
            has_base_charm_slots_prop = true;
            display_lines.push(format!(
                "Has {:.0} Charm Slot{}",
                v,
                if v > 1.0 { "s" } else { "" }
            ));
            continue;
        }
        if nl.contains("charm slot") {
            let v = extract_first_f64(&norm_line, first_num_re)
                .filter(|&x| (1.0..=4.0).contains(&x))
                .unwrap_or(1.0);
            if !has_base_charm_slots_prop {
                if nl.starts_with('+') {
                    add_stat(&mut stats, StatId::CharmSlots, v);
                } else {
                    let cur = stats.get(&StatId::CharmSlots).copied().unwrap_or(0.0);
                    stats.insert(StatId::CharmSlots, cur.max(v));
                }
                display_lines.push(format!(
                    "Has {:.0} Charm Slot{}",
                    v,
                    if v > 1.0 { "s" } else { "" }
                ));
            }
            continue;
        }

        // Core Modifiers (exact numeric extraction — guard against conditional/aura/minion/jewel/hybrid mis-parses!)
        let val_opt = extract_first_f64(&norm_line, first_num_re);
        let Some(val) = val_opt else {
            continue;
        };

        let unconditional = is_unconditional_player_mod(&nl);
        let mut matched = true;
        if unconditional && nl.contains("to maximum life") && !nl.contains('%') {
            add_stat(&mut stats, StatId::MaxLife, val);
            display_lines.push(format!("+{val:.0} to Maximum Life"));
        } else if unconditional && nl.contains("to maximum mana") && !nl.contains('%') {
            add_stat(&mut stats, StatId::MaxMana, val);
            display_lines.push(format!("+{val:.0} to Maximum Mana"));
        } else if unconditional && nl.contains("to all attributes") {
            add_stat(&mut stats, StatId::AllAttributes, val);
            display_lines.push(format!("+{val:.0} to All Attributes"));
        } else if unconditional
            && nl.contains("to strength and dexterity")
            && !nl.contains("requires")
        {
            add_stat(&mut stats, StatId::Strength, val);
            add_stat(&mut stats, StatId::Dexterity, val);
            display_lines.push(format!("+{val:.0} to Strength and Dexterity"));
        } else if unconditional
            && nl.contains("to strength and intelligence")
            && !nl.contains("requires")
        {
            add_stat(&mut stats, StatId::Strength, val);
            add_stat(&mut stats, StatId::Intelligence, val);
            display_lines.push(format!("+{val:.0} to Strength and Intelligence"));
        } else if unconditional
            && nl.contains("to dexterity and intelligence")
            && !nl.contains("requires")
        {
            add_stat(&mut stats, StatId::Dexterity, val);
            add_stat(&mut stats, StatId::Intelligence, val);
            display_lines.push(format!("+{val:.0} to Dexterity and Intelligence"));
        } else if unconditional
            && nl.contains("to strength")
            && !nl.contains("requires")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::Strength, val);
            display_lines.push(format!("+{val:.0} Strength (= +{:.0} Life)", val * 2.0));
        } else if unconditional
            && nl.contains("to dexterity")
            && !nl.contains("requires")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::Dexterity, val);
            display_lines.push(format!("+{val:.0} Dexterity"));
        } else if unconditional
            && nl.contains("to intelligence")
            && !nl.contains("requires")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::Intelligence, val);
            display_lines.push(format!("+{val:.0} Intelligence"));
        } else if unconditional && nl.contains("to maximum fire resistance") {
            add_stat(&mut stats, StatId::MaxFireRes, val);
            display_lines.push(format!("+{val:.0}% to Max Fire Res"));
        } else if unconditional && nl.contains("to all elemental resistances") {
            add_stat(&mut stats, StatId::AllEleRes, val);
            add_stat(&mut stats, StatId::FireRes, val);
            add_stat(&mut stats, StatId::ColdRes, val);
            add_stat(&mut stats, StatId::LightningRes, val);
            display_lines.push(format!("+{val:.0}% to All Elemental Res"));
        } else if unconditional && nl.contains("to fire and cold resistance") {
            add_stat(&mut stats, StatId::FireRes, val);
            add_stat(&mut stats, StatId::ColdRes, val);
            display_lines.push(format!("+{val:.0}% to Fire and Cold Res"));
        } else if unconditional && nl.contains("to fire and lightning resistance") {
            add_stat(&mut stats, StatId::FireRes, val);
            add_stat(&mut stats, StatId::LightningRes, val);
            display_lines.push(format!("+{val:.0}% to Fire and Lightning Res"));
        } else if unconditional && nl.contains("to cold and lightning resistance") {
            add_stat(&mut stats, StatId::ColdRes, val);
            add_stat(&mut stats, StatId::LightningRes, val);
            display_lines.push(format!("+{val:.0}% to Cold and Lightning Res"));
        } else if unconditional
            && nl.contains("to fire resistance")
            && !nl.contains("maximum")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::FireRes, val);
            display_lines.push(format!("+{val:.0}% to Fire Resistance"));
        } else if unconditional
            && nl.contains("to cold resistance")
            && !nl.contains("maximum")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::ColdRes, val);
            display_lines.push(format!("+{val:.0}% to Cold Resistance"));
        } else if unconditional
            && nl.contains("to lightning resistance")
            && !nl.contains("maximum")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::LightningRes, val);
            display_lines.push(format!("+{val:.0}% to Lightning Resistance"));
        } else if unconditional
            && nl.contains("to chaos resistance")
            && !nl.contains("maximum")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::ChaosRes, val);
            display_lines.push(format!("+{val:.0}% to Chaos Resistance"));
        } else if unconditional
            && nl.contains("increased movement speed")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::MovementSpeed, val);
            display_lines.push(format!("+{val:.0}% Movement Speed"));
        } else if unconditional
            && !nl.contains('%')
            && !nl.contains("maximum life")
            && !nl.contains("rate")
            && !nl.contains("mana")
            && (nl.contains("life regeneration per second")
                || (nl.contains("regenerate") && nl.contains("life per second")))
        {
            add_stat(&mut stats, StatId::LifeRegen, val);
            display_lines.push(format!("{val:.1} Life Regen/s"));
        } else if unconditional
            && nl.contains("increased mana recovery from flasks")
            && !nl.contains("life and mana")
        {
            add_stat(&mut stats, StatId::ManaFlaskRecovery, val);
            display_lines.push(format!("{val:.0}% Mana Recovery from Flasks"));
        } else if unconditional
            && nl.contains("increased life recovery from flasks")
            && !nl.contains("life and mana")
        {
            add_stat(&mut stats, StatId::LifeFlaskRecovery, val);
            display_lines.push(format!("{val:.0}% Life Recovery from Flasks"));
        } else if unconditional
            && nl.contains("increased mana regeneration")
            && !nl.contains("life and mana")
        {
            add_stat(&mut stats, StatId::ManaRegen, val);
            display_lines.push(format!("{val:.0}% Mana Regeneration"));
        } else if unconditional
            && (nl.contains("to armour") || nl.contains("to armor"))
            && !nl.contains('%')
            && !nl.contains("and ")
        {
            // ONLY add flat Armour mod if NOT already folded into an Armour piece's `Armour:` header!
            if !has_base_armour_prop {
                add_stat(&mut stats, StatId::Armour, val);
                display_lines.push(format!("+{val:.0} to Armour"));
            }
        } else if unconditional
            && nl.contains("to evasion rating")
            && !nl.contains('%')
            && !nl.contains("and ")
            && !nl.contains("convert")
        {
            if !has_base_evasion_prop {
                add_stat(&mut stats, StatId::Evasion, val);
                display_lines.push(format!("+{val:.0} to Evasion"));
            }
        } else if unconditional
            && nl.contains("to maximum energy shield")
            && !nl.contains('%')
            && !nl.contains("and ")
        {
            if !has_base_es_prop {
                add_stat(&mut stats, StatId::EnergyShield, val);
                display_lines.push(format!("+{val:.0} to Energy Shield"));
            }
        } else if unconditional
            && nl.contains("increased physical damage")
            && !nl.contains("damage taken")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::IncPhysDmg, val);
            display_lines.push(format!("{val:.0}% increased Physical Damage"));
        } else if unconditional && nl.contains("elemental damage with attacks") {
            add_stat(&mut stats, StatId::EleDamageWithAttacks, val);
            display_lines.push(format!("{val:.0}% Elemental Damage with Attacks"));
        } else if unconditional && nl.contains("increased fire damage") && !nl.contains("and ") {
            add_stat(&mut stats, StatId::FireDamagePct, val);
            display_lines.push(format!("{val:.0}% increased Fire Damage"));
        } else if unconditional && nl.contains("increased cold damage") && !nl.contains("and ") {
            add_stat(&mut stats, StatId::ColdDamagePct, val);
            display_lines.push(format!("{val:.0}% increased Cold Damage"));
        } else if unconditional && nl.contains("increased lightning damage") && !nl.contains("and ") {
            add_stat(&mut stats, StatId::LightningDamagePct, val);
            display_lines.push(format!("{val:.0}% increased Lightning Damage"));
        } else if unconditional
            && nl.contains("increased spell damage")
            && !nl.contains("with spells")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::SpellDamage, val);
            display_lines.push(format!("{val:.0}% increased Spell Damage"));
        } else if unconditional
            && nl.contains("increased attack speed")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::AttackSpeed, val);
            display_lines.push(format!("{val:.0}% increased Attack Speed"));
        } else if unconditional
            && nl.contains("increased cast speed")
            && !nl.contains("and ")
        {
            add_stat(&mut stats, StatId::CastSpeed, val);
            display_lines.push(format!("{val:.0}% increased Cast Speed"));
        } else if unconditional
            && nl.contains("increased critical damage bonus")
            && !nl.contains("for attack")
            && !nl.contains("spell")
        {
            add_stat(&mut stats, StatId::CritDamageBonus, val);
            display_lines.push(format!("{val:.0}% Critical Damage Bonus"));
        } else if unconditional
            && (nl.contains("increased critical hit chance")
                || nl.contains("increased critical strike chance"))
            && !nl.contains("for spells")
            && !nl.contains("for attacks")
            && !nl.contains("unarmed")
        {
            add_stat(&mut stats, StatId::CritChance, val);
            display_lines.push(format!("{val:.0}% increased Crit Chance"));
        } else if unconditional && nl.contains("to accuracy rating") && !nl.contains('%') {
            add_stat(&mut stats, StatId::Accuracy, val);
            display_lines.push(format!("+{val:.0} Accuracy Rating"));
        } else if unconditional
            && nl.contains("increased stun buildup")
            && !nl.contains("double")
        {
            add_stat(&mut stats, StatId::StunBuildup, val);
            display_lines.push(format!("{val:.0}% increased Stun Buildup"));
        } else if unconditional && nl.contains("increased stun duration") {
            add_stat(&mut stats, StatId::StunDuration, val);
            display_lines.push(format!("{val:.0}% increased Stun Duration"));
        } else if unconditional && nl.contains("to stun threshold") && !nl.contains('%') {
            add_stat(&mut stats, StatId::StunThreshold, val);
            display_lines.push(format!("+{val:.0} Stun Threshold"));
        } else if unconditional
            && nl.contains("armour break")
            && !nl.contains("duration")
            && !nl.contains("taken")
            && !nl.contains("level of")
        {
            add_stat(&mut stats, StatId::ArmourBreak, val);
            display_lines.push(format!("{val:.0}% increased Armour Break"));
        } else if unconditional && nl.contains("chance to ignite") {
            add_stat(&mut stats, StatId::IgniteChance, val);
            display_lines.push(format!("{val:.0}% Ignite Chance"));
        } else if unconditional
            && (nl.contains("chance to inflict bleeding") || (nl.contains("bleeding") && nl.contains("chance")))
            && !nl.contains("aggravate")
            && !nl.contains("knock back")
            && !nl.contains("when hit")
            && !nl.contains("with spells")
        {
            add_stat(&mut stats, StatId::BleedChance, val);
            display_lines.push(format!("{val:.0}% Bleed Chance"));
        } else if unconditional
            && nl.contains("increased freeze buildup")
            && !nl.contains("contributes")
        {
            add_stat(&mut stats, StatId::FreezeBuildup, val);
            display_lines.push(format!("{val:.0}% Freeze Buildup"));
        } else if unconditional && nl.contains("chance to shock") {
            add_stat(&mut stats, StatId::ShockChance, val);
            display_lines.push(format!("{val:.0}% Shock Chance"));
        } else if unconditional
            && nl.contains("increased area of effect")
            && !nl.contains("presence")
            && !nl.contains("of curses")
            && !nl.contains("for attacks")
        {
            add_stat(&mut stats, StatId::AreaOfEffect, val);
            display_lines.push(format!("{val:.0}% Area of Effect"));
        } else if unconditional
            && (nl.contains("to level of all melee skills") || nl.contains("levels to melee skills"))
        {
            add_stat(&mut stats, StatId::MeleeLevels, val);
            display_lines.push(format!("+{val:.0} to Melee Skill Levels"));
        } else if unconditional
            && (nl.contains("to level of all fire skills") || nl.contains("levels to fire skills"))
        {
            add_stat(&mut stats, StatId::FireSkillLevels, val);
            display_lines.push(format!("+{val:.0} to Fire Skill Levels"));
        } else if unconditional
            && (nl.contains("to level of all minion skills")
                || nl.contains("levels to minion skills"))
        {
            add_stat(&mut stats, StatId::MinionSkillLevels, val);
            display_lines.push(format!("+{val:.0} to Minion Skill Levels"));
        } else if unconditional
            && (nl.ends_with("to level of all skills")
                || nl.ends_with("to level of all skill gems")
                || nl.contains("to level of all skills ")
                || nl.contains("to level of all skill gems "))
        {
            add_stat(&mut stats, StatId::AllSkillLevels, val);
            display_lines.push(format!("+{val:.0} to All Skill Levels"));
        } else if unconditional && nl.contains("to spirit") && !nl.contains('%') {
            add_stat(&mut stats, StatId::Spirit, val);
            display_lines.push(format!("+{val:.0} to Spirit"));
        } else if unconditional
            && nl.contains("increased rarity of items found")
            && !nl.contains("in map")
        {
            add_stat(&mut stats, StatId::ItemRarity, val);
            display_lines.push(format!("{val:.0}% Increased Item Rarity"));
        } else if unconditional
            && (nl.contains("life per enemy killed") || nl.contains("life gained on kill"))
        {
            add_stat(&mut stats, StatId::LifeOnKill, val);
            display_lines.push(format!("+{val:.0} Life on Kill"));
        } else if unconditional
            && (nl.contains("mana per enemy killed") || nl.contains("mana gained on kill"))
        {
            add_stat(&mut stats, StatId::ManaOnKill, val);
            display_lines.push(format!("+{val:.0} Mana on Kill"));
        } else if unconditional
            && (nl.contains("life per enemy hit") || nl.contains("life gained on hit"))
        {
            add_stat(&mut stats, StatId::LifeOnHit, val);
            display_lines.push(format!("+{val:.0} Life on Hit"));
        } else if unconditional
            && nl.contains("leeched as life")
            && !nl.contains("spell")
            && !nl.contains("thorns")
            && !nl.contains("blood loss")
        {
            add_stat(&mut stats, StatId::LifeLeech, val);
            display_lines.push(format!("{val:.1}% Life Leech"));
        } else if unconditional && nl.contains("leeched as mana") {
            add_stat(&mut stats, StatId::ManaLeech, val);
            display_lines.push(format!("{val:.1}% Mana Leech"));
        } else if unconditional
            && nl.contains("increased flask charges gained")
            && !nl.contains("life flask")
            && !nl.contains("mana flask")
        {
            add_stat(&mut stats, StatId::FlaskChargesGained, val);
            display_lines.push(format!("{val:.0}% Flask Charges Gained"));
        } else if unconditional && nl.contains("reduced attribute requirements") {
            add_stat(&mut stats, StatId::ReducedAttrReqs, val);
            display_lines.push(format!("{val:.0}% Reduced Attribute Reqs"));
        } else if unconditional && nl.contains("increased light radius") {
            add_stat(&mut stats, StatId::LightRadius, val);
            display_lines.push(format!("{val:.0}% Light Radius"));
        } else {
            matched = false;
        }

        let is_non_explicit_tag = header_non_explicit
            || ll.contains("(implicit)")
            || ll.contains("(rune)")
            || ll.contains("(enchant)")
            || ll.contains("(fractured)");
        if matched && !is_non_explicit_tag {
            explicit_mod_count += 1;
        }

        if !matched
            && (nl.starts_with('+')
                || nl.contains('%')
                || nl.contains("adds ")
                || nl.contains("increased ")
                || nl.contains("reduced ")
                || nl.contains("gain ")
                || nl.contains("causes "))
            && looks_like_real_mod_line(&nl)
        {
            if !is_non_explicit_tag {
                explicit_mod_count += 1;
            }
            let cleaned = strip_trailing_tier(&norm_line);
            if cleaned.len() >= 8 {
                extra_mod_lines.push(cleaned);
            }
        }

        if let Some((_, lo, hi)) = line_roll_bounds {
            if display_lines.len() > pre_display_len {
                for idx in pre_display_len..display_lines.len() {
                    raw_mod_roll_bounds.insert(idx, (lo, hi));
                }
            }
        }
    }

    // Derived deterministic weapon DPS calculations (supports Physical, Elemental, AND pure Chaos weapons!):
    if let Some(&aps) = stats.get(&StatId::AttacksPerSecond) {
        let pdps = phys_range.map(|(lo, hi)| ((lo + hi) / 2.0) * aps).unwrap_or(0.0);
        let edps = ele_total_avg * aps;
        let cdps = chaos_total_avg * aps;
        let tdps = pdps + edps + cdps;
        if tdps > 0.0 {
            if pdps > 0.0 {
                stats.insert(StatId::PhysDps, pdps);
            }
            if edps > 0.0 {
                stats.insert(StatId::EleDps, edps);
            }
            if cdps > 0.0 {
                stats.insert(StatId::ChaosDps, cdps);
            }
            stats.insert(StatId::TotalDps, tdps);
        }
    }
    let eff_life = {
        let l = stats.get(&StatId::MaxLife).copied().unwrap_or(0.0);
        let s = stats.get(&StatId::Strength).copied().unwrap_or(0.0);
        let a = stats.get(&StatId::AllAttributes).copied().unwrap_or(0.0);
        l + 2.0 * (s + a)
    };
    if eff_life > 0.0 {
        stats.insert(StatId::EffectiveLife, eff_life);
    }

    // In PoE2, EVERY Belt inherently has at least 1 Charm Slot!
    if slot == "Belt" && !stats.contains_key(&StatId::CharmSlots) {
        stats.insert(StatId::CharmSlots, 1.0);
        display_lines.push("Has 1 Charm Slot (Belt base)".to_string());
    }

    // Deduplicate display lines while keeping order and remapping `mod_roll_bounds` indices.
    let mut seen = std::collections::HashSet::new();
    let mut dedup_display: Vec<String> = Vec::with_capacity(display_lines.len());
    let mut mod_roll_bounds: HashMap<usize, (f64, f64)> = HashMap::new();
    for (old_idx, line) in display_lines.into_iter().enumerate() {
        if seen.insert(line.clone()) {
            let new_idx = dedup_display.len();
            if let Some(&bounds) = raw_mod_roll_bounds.get(&old_idx) {
                mod_roll_bounds.insert(new_idx, bounds);
            }
            dedup_display.push(line);
        }
    }
    let mut display_lines = dedup_display;
    if display_lines.is_empty() {
        display_lines.extend(extra_mod_lines.iter().take(4).cloned());
    }

    ParsedPoe2Item {
        name,
        base_type,
        item_class,
        rarity,
        category,
        slot,
        weapon_class,
        identified,
        is_equipped,
        is_corrupted,
        from_clipboard: is_structured_clipboard,
        item_level,
        req_level,
        gem_level,
        sockets,
        quality,
        explicit_mod_count,
        stats,
        display_lines,
        extra_mod_lines,
        mod_roll_bounds,
        rune_mod_lines,
        waystone_tier,
        stack_size,
    }
}

/// Build a 100% MATHEMATICAL, ZERO-HALLUCINATION side-by-side `ItemComparison` directly in Rust!
/// Never lets an LLM invent "No charm slot" or fake `0 -> +18` numbers!
pub fn build_deterministic_comparison(
    equipped: Option<&ParsedPoe2Item>,
    equipped_fallback_label: Option<&str>,
    candidate: &ParsedPoe2Item,
) -> ItemComparison {
    let candidate_name = candidate.display_title();
    let mut candidate_stats: Vec<String> = candidate.display_lines.iter().take(7).cloned().collect();
    for extra in &candidate.extra_mod_lines {
        if candidate_stats.len() >= 7 {
            break;
        }
        candidate_stats.push(extra.clone());
    }
    if candidate_stats.is_empty() {
        candidate_stats.push("No parsed modifiers".to_string());
    }

    let Some(eq) = equipped else {
        // Honest fallback when Equipped stats are NOT yet visible/saved:
        // NEVER invent `0` or claim "No charm slot"! Show `?` and tell the user clearly.
        let eq_name = equipped_fallback_label
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Currently Equipped (not scanned yet)")
            .to_string();
        let eq_stats = vec![
            "Exact stats not visible yet".to_string(),
            "Keep PoE2 Compare open or LB+Hold on worn gear".to_string(),
        ];
        let mut gaining = Vec::new();
        let mut losing = Vec::new();
        let mut diffs = Vec::new();

        for (&stat_id, &val) in &candidate.stats {
            if matches!(stat_id, StatId::PhysDps | StatId::EleDps | StatId::MaxLife)
                && (candidate.stats.contains_key(&StatId::TotalDps)
                    || candidate.stats.contains_key(&StatId::EffectiveLife))
            {
                continue;
            }
            if diffs.len() < 7 {
                diffs.push(ComparisonStatDiff {
                    stat: stat_id.label().to_string(),
                    equipped: "?".to_string(),
                    candidate: stat_id.format_val(val),
                    delta: stat_id.format_val(val),
                    direction: "neutral".to_string(),
                });
            }
            if gaining.len() < 4 {
                gaining.push(format!("{}: {}", stat_id.label(), stat_id.format_val(val)));
            }
        }
        add_missing_build_slot_warnings(&mut losing, candidate);
        if gaining.is_empty() {
            gaining.push("Base stats only".to_string());
        }
        if losing.is_empty() {
            losing.push("Scan worn item for exact − losses".to_string());
        }

        return ItemComparison {
            equipped_name: eq_name,
            equipped_stats: eq_stats,
            candidate_name,
            candidate_stats,
            gaining,
            losing,
            diffs,
        };
    };

    // Full exact mathematical comparison between EQUIPPED and CANDIDATE!
    let equipped_name = eq.display_title();
    let mut equipped_stats: Vec<String> = eq.display_lines.iter().take(7).cloned().collect();
    for extra in &eq.extra_mod_lines {
        if equipped_stats.len() >= 7 {
            break;
        }
        equipped_stats.push(extra.clone());
    }
    if equipped_stats.is_empty() {
        equipped_stats.push("No parsed modifiers".to_string());
    }

    // Priority order of stats to compare so EVERY important mod appears cleanly.
    let ordered_stats = [
        StatId::TotalDps,
        StatId::AttacksPerSecond,
        StatId::BaseCritChance,
        StatId::EffectiveLife,
        StatId::MovementSpeed,
        StatId::FireRes,
        StatId::MaxFireRes,
        StatId::ColdRes,
        StatId::LightningRes,
        StatId::ChaosRes,
        StatId::Armour,
        StatId::CharmSlots,
        StatId::MeleeLevels,
        StatId::FireSkillLevels,
        StatId::AllSkillLevels,
        StatId::MinionSkillLevels,
        StatId::EleDamageWithAttacks,
        StatId::FireDamagePct,
        StatId::ColdDamagePct,
        StatId::LightningDamagePct,
        StatId::SpellDamage,
        StatId::CritChance,
        StatId::CritDamageBonus,
        StatId::AttackSpeed,
        StatId::CastSpeed,
        StatId::IncPhysDmg,
        StatId::StunBuildup,
        StatId::StunDuration,
        StatId::ArmourBreak,
        StatId::IgniteChance,
        StatId::BleedChance,
        StatId::FreezeBuildup,
        StatId::ShockChance,
        StatId::AreaOfEffect,
        StatId::Accuracy,
        StatId::LifeLeech,
        StatId::ManaLeech,
        StatId::LifeRegen,
        StatId::LifeOnKill,
        StatId::ManaOnKill,
        StatId::LifeOnHit,
        StatId::ManaFlaskRecovery,
        StatId::LifeFlaskRecovery,
        StatId::FlaskChargesGained,
        StatId::MaxMana,
        StatId::ManaRegen,
        StatId::Spirit,
        StatId::StunThreshold,
        StatId::Strength,
        StatId::Dexterity,
        StatId::Intelligence,
        StatId::ItemRarity,
        StatId::EnergyShield,
        StatId::Evasion,
        StatId::ReducedAttrReqs,
        StatId::LightRadius,
    ];

    let mut gaining: Vec<String> = Vec::new();
    let mut losing: Vec<String> = Vec::new();
    let mut better_diffs: Vec<ComparisonStatDiff> = Vec::new();
    let mut worse_diffs: Vec<ComparisonStatDiff> = Vec::new();

    for stat_id in ordered_stats {
        // Avoid duplicating Strength/MaxLife separately if EffectiveLife already shows Life+2xSTR
        if stat_id == StatId::Strength
            && (eq.stats.contains_key(&StatId::EffectiveLife)
                || candidate.stats.contains_key(&StatId::EffectiveLife))
            && eq.stats.get(&StatId::MaxLife) == candidate.stats.get(&StatId::MaxLife)
        {
            continue;
        }
        // On weapons with TotalDps already compared, skip local AttackSpeed/IncPhysDmg so they aren't
        // misleadingly double-shown alongside Total DPS & Attacks/s!
        if candidate.slot == "Weapon"
            && (eq.stats.contains_key(&StatId::TotalDps)
                || candidate.stats.contains_key(&StatId::TotalDps))
            && matches!(stat_id, StatId::AttackSpeed | StatId::IncPhysDmg)
        {
            continue;
        }

        let eq_v = eq.stats.get(&stat_id).copied().unwrap_or(0.0);
        let cand_v = candidate.stats.get(&stat_id).copied().unwrap_or(0.0);
        if eq_v == 0.0 && cand_v == 0.0 {
            continue;
        }

        let delta = cand_v - eq_v;
        let eps = 0.05;
        // Skip unchanged ("Same") stats so the comparison focuses purely on real gains & losses!
        if delta.abs() < eps {
            continue;
        }

        let eq_str = if eq_v == 0.0 {
            "0".to_string()
        } else {
            stat_id.format_val(eq_v)
        };
        let cand_str = if cand_v == 0.0 {
            "0".to_string()
        } else {
            stat_id.format_val(cand_v)
        };

        if delta > 0.0 {
            let ds = stat_id.format_delta(delta, false);
            if gaining.len() < 8 {
                gaining.push(format!("{} {}", ds, stat_id.label()));
            }
            if better_diffs.len() < 10 {
                better_diffs.push(ComparisonStatDiff {
                    stat: stat_id.label().to_string(),
                    equipped: eq_str,
                    candidate: cand_str,
                    delta: ds,
                    direction: "better".to_string(),
                });
            }
        } else {
            let lost_all = cand_v == 0.0;
            let ds = stat_id.format_delta(delta, lost_all);
            if losing.len() < 8 {
                losing.push(format!("{} {}", ds, stat_id.label()));
            }
            if worse_diffs.len() < 10 {
                worse_diffs.push(ComparisonStatDiff {
                    stat: stat_id.label().to_string(),
                    equipped: eq_str,
                    candidate: cand_str,
                    delta: ds,
                    direction: "worse".to_string(),
                });
            }
        }
    }

    // Catch-all for any exotic/unlisted real modifiers in `extra_mod_lines` so NO real mod is ever
    // silently dropped from the comparison! (Skips weapon-local `Adds X to Y ... Damage` lines
    // that are already accounted for in Total DPS.)
    let is_local_weapon_added_dmg = |line: &str| -> bool {
        let l = line.to_lowercase();
        candidate.slot == "Weapon" && l.starts_with("adds ") && l.contains(" damage") && !l.contains("to attacks")
    };
    let norm_extra = |s: &str| -> String { s.to_lowercase() };
    let eq_extras_norm: Vec<String> = eq
        .extra_mod_lines
        .iter()
        .filter(|l| !is_local_weapon_added_dmg(l))
        .map(|l| norm_extra(l))
        .collect();
    let cand_extras_norm: Vec<String> = candidate
        .extra_mod_lines
        .iter()
        .filter(|l| !is_local_weapon_added_dmg(l))
        .map(|l| norm_extra(l))
        .collect();

    for line in &candidate.extra_mod_lines {
        if is_local_weapon_added_dmg(line) || better_diffs.len() >= 10 {
            continue;
        }
        let nl = norm_extra(line);
        if !eq_extras_norm.iter().any(|e| e == &nl) {
            if gaining.len() < 8 {
                gaining.push(line.clone());
            }
            better_diffs.push(ComparisonStatDiff {
                stat: line.clone(),
                equipped: "—".to_string(),
                candidate: "Yes".to_string(),
                delta: "+Mod".to_string(),
                direction: "better".to_string(),
            });
        }
    }
    for line in &eq.extra_mod_lines {
        if is_local_weapon_added_dmg(line) || worse_diffs.len() >= 10 {
            continue;
        }
        let nl = norm_extra(line);
        if !cand_extras_norm.iter().any(|c| c == &nl) {
            if losing.len() < 8 {
                losing.push(format!("LOST: {line}"));
            }
            worse_diffs.push(ComparisonStatDiff {
                stat: line.clone(),
                equipped: "Yes".to_string(),
                candidate: "—".to_string(),
                delta: "LOST".to_string(),
                direction: "worse".to_string(),
            });
        }
    }

    // Segregate cleanly: ALL green gains first, then ALL red losses!
    let mut diffs = Vec::with_capacity(better_diffs.len() + worse_diffs.len());
    diffs.extend(better_diffs);
    diffs.extend(worse_diffs);

    add_missing_build_slot_warnings(&mut losing, candidate);
    if gaining.is_empty() {
        gaining.push("None".to_string());
    }
    if losing.is_empty() {
        losing.push("None (strict upgrade)".to_string());
    }

    ItemComparison {
        equipped_name,
        equipped_stats,
        candidate_name,
        candidate_stats,
        gaining,
        losing,
        diffs,
    }
}

fn add_missing_build_slot_warnings(losing: &mut Vec<String>, candidate: &ParsedPoe2Item) {
    if losing.len() >= 5 {
        return;
    }
    if candidate.slot == "Boots" && !candidate.stats.contains_key(&StatId::MovementSpeed) {
        losing.push("Missing: Movement Speed (mandatory on Boots)".to_string());
    }
    if matches!(
        candidate.slot.as_str(),
        "Body Armour" | "Helm" | "Belt" | "Gloves"
    ) && candidate.effective_life() == 0.0
        && losing.len() < 5
    {
        losing.push("Missing: Maximum Life / Strength".to_string());
    }
    if matches!(
        candidate.slot.as_str(),
        "Body Armour" | "Helm" | "Belt" | "Boots" | "Ring" | "Amulet"
    ) && !candidate.stats.contains_key(&StatId::FireRes)
        && losing.len() < 5
    {
        losing.push("Missing: Fire Res (2× value w/ Coal Stoker)".to_string());
    }
}

/// Format parsed structured facts for Mercury 2 so it ONLY renders strategic build advice
/// and NEVER has to guess or compute raw stat diffs!
pub fn format_parsed_facts_for_llm(
    equipped: Option<&ParsedPoe2Item>,
    candidate: &ParsedPoe2Item,
    comparison: Option<&ItemComparison>,
) -> String {
    let mut s = String::new();
    s.push_str("## DETERMINISTIC RUST PARSER OUTPUT (100% AUTHORITATIVE — DO NOT CONTRADICT THESE NUMBERS!)\n");
    s.push_str(&format!(
        "- Candidate: {} | Category: {} | Slot: {} | Rarity: {} | Identified: {}\n",
        candidate.name,
        candidate.category.as_str(),
        candidate.slot,
        if candidate.rarity.is_empty() { "Unknown" } else { &candidate.rarity },
        candidate.identified
    ));
    if let Some(ref wc) = candidate.weapon_class {
        s.push_str(&format!("- Weapon Class: {wc}\n"));
    }
    if let Some(rl) = candidate.req_level {
        s.push_str(&format!("- Required Level: {rl}\n"));
    }
    if let Some(sq) = candidate.sockets {
        s.push_str(&format!("- Sockets: {sq}\n"));
    }
    if let Some(q) = candidate.quality {
        s.push_str(&format!("- Quality: {q}%\n"));
    }
    if !candidate.display_lines.is_empty() {
        s.push_str(&format!(
            "- Candidate Parsed Stats: {}\n",
            candidate.display_lines.join(" | ")
        ));
    }
    if !candidate.extra_mod_lines.is_empty() {
        s.push_str(&format!(
            "- Candidate Extra Lines: {}\n",
            candidate.extra_mod_lines.join(" | ")
        ));
    }

    if let Some(eq) = equipped {
        s.push_str(&format!(
            "- Equipped ({}): {} | Rarity: {} | Parsed Stats: {}\n",
            eq.slot,
            eq.name,
            if eq.rarity.is_empty() { "Unknown" } else { &eq.rarity },
            eq.display_lines.join(" | ")
        ));
    }
    if let Some(cmp) = comparison {
        s.push_str(&format!("- EXACT Gaining (+): {}\n", cmp.gaining.join(", ")));
        s.push_str(&format!("- EXACT Losing/Missing (−): {}\n", cmp.losing.join(", ")));
    }
    s
}

fn clean_line(s: &str) -> String {
    s.trim()
        .trim_matches('|')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    s.get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|_| &s[prefix.len()..])
}

/// Strip PoE2 Alt-Inspect left-column labels (`PREFIX `, `SUFFIX `, `IMPLICIT `, `CORRUPTED `).
fn strip_inspect_column_prefix(line: &str) -> String {
    let prefixes = [
        "prefix ",
        "suffix ",
        "implicit ",
        "corrupted ",
        "enchant ",
        "desecrated ",
    ];
    for p in prefixes {
        if let Some(rest) = strip_prefix_ci(line, p) {
            return rest.trim().to_string();
        }
    }
    line.to_string()
}

fn strip_trailing_tier(s: &str) -> String {
    static TIER_RE: OnceLock<Regex> = OnceLock::new();
    let re = TIER_RE.get_or_init(|| Regex::new(r"\s+(?:T\d+|P\d+|S\d+|I|\|)$").unwrap());
    re.replace_all(s.trim(), "").trim().to_string()
}

/// Strip PoE2 clipboard parenthetical modifier/property tags such as
/// `(implicit)`, `(rune)`, `(added rune)`, `(enchant)`, `(fractured)`,
/// `(crafted)`, `(desecrated)`, `(scourge)`, `(augmented)`.
fn strip_clipboard_mod_tags(line: &str) -> String {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let re = TAG_RE.get_or_init(|| {
        Regex::new(
            r"(?i)\s*\((?:implicit|rune|added rune|enchant|fractured|crafted|desecrated|scourge|augmented|unmet)\)",
        )
        .unwrap()
    });
    re.replace_all(line, "").trim().to_string()
}

/// Exact 100%-authoritative PoE2 `Item Class:` mapping (mirrors Exiled Exchange 2 `meta.ts`).
fn map_poe2_item_class(raw_class: &str) -> Option<(ItemCategory, String, Option<String>)> {
    let c = raw_class.trim().to_lowercase();
    let res = match c.as_str() {
        "two hand swords" => (ItemCategory::Equipment, "Weapon", Some("Two Hand Sword")),
        "one hand swords" => (ItemCategory::Equipment, "Weapon", Some("One Hand Sword")),
        "two hand maces" => (ItemCategory::Equipment, "Weapon", Some("Two Hand Mace")),
        "one hand maces" => (ItemCategory::Equipment, "Weapon", Some("One Hand Mace")),
        "two hand axes" => (ItemCategory::Equipment, "Weapon", Some("Two Hand Axe")),
        "one hand axes" => (ItemCategory::Equipment, "Weapon", Some("One Hand Axe")),
        "bows" => (ItemCategory::Equipment, "Weapon", Some("Bow")),
        "crossbows" => (ItemCategory::Equipment, "Weapon", Some("Crossbow")),
        "quarterstaves" | "warstaves" => (ItemCategory::Equipment, "Weapon", Some("Quarterstaff")),
        "staves" => (ItemCategory::Equipment, "Weapon", Some("Staff")),
        "wands" => (ItemCategory::Equipment, "Weapon", Some("Wand")),
        "sceptres" => (ItemCategory::Equipment, "Weapon", Some("Sceptre")),
        "daggers" | "rune daggers" => (ItemCategory::Equipment, "Weapon", Some("Dagger")),
        "claws" => (ItemCategory::Equipment, "Weapon", Some("Claw")),
        "spears" => (ItemCategory::Equipment, "Weapon", Some("Spear")),
        "flails" => (ItemCategory::Equipment, "Weapon", Some("Flail")),
        "talismans" => (ItemCategory::Equipment, "Weapon", Some("Talisman")),
        "body armours" => (ItemCategory::Equipment, "Body Armour", None),
        "helmets" => (ItemCategory::Equipment, "Helm", None),
        "gloves" => (ItemCategory::Equipment, "Gloves", None),
        "boots" => (ItemCategory::Equipment, "Boots", None),
        "belts" => (ItemCategory::Equipment, "Belt", None),
        "amulets" => (ItemCategory::Equipment, "Amulet", None),
        "rings" => (ItemCategory::Equipment, "Ring", None),
        "shields" | "bucklers" | "foci" | "quivers" => {
            (ItemCategory::Equipment, "Shield / Offhand", None)
        }
        "life flasks" | "mana flasks" | "utility flasks" | "flasks" => {
            (ItemCategory::Equipment, "Flask", None)
        }
        "charms" => (ItemCategory::Equipment, "Charm", None),
        "jewels" => (ItemCategory::Equipment, "Jewel", None),
        "quest items" => (ItemCategory::QuestItem, "Quest Item", None),
        "stackable currency"
        | "currency"
        | "socketable"
        | "augments"
        | "runes"
        | "soul cores"
        | "omens"
        | "omen" => (ItemCategory::Currency, "Currency", None),
        "skill gems"
        | "support gems"
        | "meta gems"
        | "spirit gems"
        | "uncut skill gems"
        | "uncut support gems"
        | "uncut spirit gems"
        | "active skill gems" => (ItemCategory::SkillGem, "Skill Gem", None),
        "waystones"
        | "tablets"
        | "map fragments"
        | "maps"
        | "inscribed ultimatum"
        | "trial coins"
        | "relics" => (ItemCategory::Waystone, "Waystone", None),
        _ => return None,
    };
    Some((res.0, res.1.to_string(), res.2.map(|w| w.to_string())))
}

/// Compute a clamped `0..=100` roll-perfection percentile for `val` inside `[min, max]`.
pub fn compute_roll_percentile(val: f64, min: f64, max: f64) -> u8 {
    let lo = min.min(max);
    let hi = min.max(max);
    let span = hi - lo;
    if !val.is_finite() || !lo.is_finite() || !hi.is_finite() {
        return 0;
    }
    if span.abs() < 1e-6 {
        return 100;
    }
    (((val - lo) / span) * 100.0).round().clamp(0.0, 100.0) as u8
}

/// Extract `(healed_value, min, max)` from PoE2 `Ctrl+Alt+C` / Alt-Inspect roll notation such as
/// `+38(30-40)% to Fire Resistance` or clipped OCR `8(30-40)%` (`-> (38.0, 30.0, 40.0)`).
/// When a line carries two ranges (e.g. `Adds 12(10-15) to 28(20-30)`), returns their averages.
pub fn extract_alt_inspect_roll_bounds(line: &str) -> Option<(f64, f64, f64)> {
    static ROLL_RE: OnceLock<Regex> = OnceLock::new();
    let re = ROLL_RE.get_or_init(|| {
        Regex::new(r"([+-]?\d+(?:\.\d+)?)\s*\(\s*(\d+(?:\.\d+)?)\s*[-–]\s*(\d+(?:\.\d+)?)\s*\)")
            .unwrap()
    });
    extract_alt_inspect_roll_bounds_with_re(line, re)
}

fn extract_alt_inspect_roll_bounds_with_re(line: &str, re: &Regex) -> Option<(f64, f64, f64)> {
    let mut vals: Vec<(f64, f64, f64)> = Vec::new();
    for caps in re.captures_iter(line) {
        let raw_val = &caps[1];
        let lo: f64 = caps[2].parse().ok()?;
        let hi: f64 = caps[3].parse().ok()?;
        let mut val: f64 = raw_val.parse().ok()?;
        if val.abs() < lo || val.abs() > hi {
            if (0.0..10.0).contains(&val) && lo >= 10.0 && hi < 100.0 {
                let tens_lo = (lo / 10.0).floor() * 10.0;
                let cand1 = tens_lo + val;
                if cand1 >= lo && cand1 <= hi {
                    val = cand1;
                } else {
                    let tens_hi = (hi / 10.0).floor() * 10.0;
                    let cand2 = tens_hi + val;
                    if cand2 >= lo && cand2 <= hi {
                        val = cand2;
                    }
                }
            }
        }
        vals.push((val.abs(), lo.min(hi), lo.max(hi)));
    }
    match vals.len() {
        0 => None,
        1 => Some(vals[0]),
        _ => {
            let n = vals.len() as f64;
            let avg_v = vals.iter().map(|x| x.0).sum::<f64>() / n;
            let avg_lo = vals.iter().map(|x| x.1).sum::<f64>() / n;
            let avg_hi = vals.iter().map(|x| x.2).sum::<f64>() / n;
            Some((avg_v, avg_lo, avg_hi))
        }
    }
}

fn extract_waystone_tier_from_title(name: &str, base_type: Option<&str>) -> Option<u32> {
    static TIER_RE: OnceLock<Regex> = OnceLock::new();
    let re = TIER_RE.get_or_init(|| Regex::new(r"(?i)waystone\s*\(\s*tier\s+(\d+)\s*\)").unwrap());
    for hay in base_type.into_iter().chain(std::iter::once(name)) {
        if let Some(c) = re.captures(hay) {
            if let Ok(t) = c[1].parse::<u32>() {
                if (1..=20).contains(&t) {
                    return Some(t);
                }
            }
        }
    }
    None
}

/// Convert PoE2 Alt-Inspect roll notation like `+11(10-19)` -> `+11`,
/// and self-heal single clipped leading digits on left tooltip edges like `8(30-40)` -> `38`!
fn heal_alt_inspect_rolls(line: &str, re: &Regex) -> String {
    re.replace_all(line, |caps: &regex::Captures| {
        let raw_val = &caps[1];
        let lo: f64 = caps[2].parse().unwrap_or(0.0);
        let hi: f64 = caps[3].parse().unwrap_or(0.0);
        let val: f64 = raw_val.parse().unwrap_or(0.0);
        let sign = if raw_val.starts_with('+') { "+" } else { "" };

        if val.abs() >= lo && val.abs() <= hi {
            return raw_val.to_string();
        }
        // Self-heal clipped leading digit (e.g. `8(30-40)` -> `38`, because 30+8=38 is inside [30, 40]!).
        if (0.0..10.0).contains(&val) && lo >= 10.0 && hi < 100.0 {
            let tens_lo = (lo / 10.0).floor() * 10.0;
            let cand1 = tens_lo + val;
            if cand1 >= lo && cand1 <= hi {
                return format!("{sign}{:.0}", cand1);
            }
            let tens_hi = (hi / 10.0).floor() * 10.0;
            let cand2 = tens_hi + val;
            if cand2 >= lo && cand2 <= hi {
                return format!("{sign}{:.0}", cand2);
            }
        }
        raw_val.to_string()
    })
    .to_string()
}

fn extract_first_f64(s: &str, re: &Regex) -> Option<f64> {
    let caps = re.captures(s)?;
    caps[1].parse::<f64>().ok()
}

fn detect_category(lower: &str, rarity: &str) -> ItemCategory {
    if rarity.eq_ignore_ascii_case("quest")
        || lower.contains("quest item")
        || lower.contains("cannot be dropped")
        || lower.contains("cannot be traded")
    {
        return ItemCategory::QuestItem;
    }
    if lower.contains("uncut skill gem")
        || lower.contains("uncut support gem")
        || lower.contains("uncut spirit gem")
        || lower.contains("skill gem")
        || lower.contains("support gem")
        || lower.contains("spirit gem")
    {
        return ItemCategory::SkillGem;
    }
    if lower.contains("waystone") || lower.contains("precursor tablet") {
        return ItemCategory::Waystone;
    }
    if rarity.eq_ignore_ascii_case("currency")
        || lower.contains("stack size")
        || lower.contains("scroll of wisdom")
        || lower.contains("orb of ")
        || lower.contains("regal orb")
        || lower.contains("exalted orb")
        || lower.contains("artificer")
        || lower.contains("soul core")
        || (lower.contains("rune") && !lower.contains("runed girdle"))
        || lower.contains("essence of")
    {
        return ItemCategory::Currency;
    }
    ItemCategory::Equipment
}

fn detect_weapon_class(lower: &str) -> Option<String> {
    // 1) Check explicit PoE2 weapon-class labels FIRST (never let a base name override them!).
    let explicit: &[(&[&str], &str)] = &[
        (&["two hand sword", "two-hand sword"], "Two Hand Sword"),
        (&["one hand sword", "one-hand sword"], "One Hand Sword"),
        (&["two hand mace", "two-hand mace"], "Two Hand Mace"),
        (&["one hand mace", "one-hand mace"], "One Hand Mace"),
        (&["two hand axe", "two-hand axe"], "Two Hand Axe"),
        (&["one hand axe", "one-hand axe"], "One Hand Axe"),
    ];
    for (needles, label) in explicit {
        if needles.iter().any(|n| lower.contains(n)) {
            return Some((*label).to_string());
        }
    }

    // 2) Base-type keyword fallback (note: in PoE2, Broadsword is a One Hand Sword!).
    let map: &[(&[&str], &str)] = &[
        (&["greatsword", "longsword", "claymore"], "Two Hand Sword"),
        (&["broadsword", "broad sword", "shortsword", "rapier", "sabre", "cutlass"], "One Hand Sword"),
        (&["greatclub", "maul", "warhammer"], "Two Hand Mace"),
        (&["club", "mace", "hammer"], "One Hand Mace"),
        (&["greataxe"], "Two Hand Axe"),
        (&["hatchet", "axe"], "One Hand Axe"),
        (&["crossbow"], "Crossbow"),
        (&["shortbow", "longbow", "recurve bow", "composite bow", "bow"], "Bow"),
        (&["quarterstaff"], "Quarterstaff"),
        (&["wand"], "Wand"),
        (&["sceptre"], "Sceptre"),
        (&["staff"], "Staff"),
        (&["dagger"], "Dagger"),
        (&["claw"], "Claw"),
        (&["spear"], "Spear"),
        (&["flail"], "Flail"),
    ];
    for (needles, label) in map {
        if needles.iter().any(|n| lower.contains(n)) {
            return Some((*label).to_string());
        }
    }
    None
}

fn detect_slot(lower: &str, category: &ItemCategory, weapon_class: Option<&str>) -> String {
    match category {
        ItemCategory::QuestItem => return "Quest Item".to_string(),
        ItemCategory::Currency => return "Currency".to_string(),
        ItemCategory::SkillGem => return "Skill Gem".to_string(),
        ItemCategory::Waystone => return "Waystone".to_string(),
        ItemCategory::Other => return "Other".to_string(),
        ItemCategory::Equipment => {}
    }
    if weapon_class.is_some() {
        return "Weapon".to_string();
    }
    let checks: &[(&[&str], &str)] = &[
        (&["body armour", "cuirass", "fur plate", "iron plate", "chain mail", "vestments", "brigandine", "raiment", "robe", "garb", "doublet", "jacket", "tunic", "mantle", "shroud", "silks", "regalia", "jerkin", "hauberk", "lamellar", "vest", "cloak"], "Body Armour"),
        (&["helmet", "helm", "greathelm", "hood", "crown", "cap", "mask", "circlet", "tiara", "diadem", "coronet", "veil", "cowl", "visor", "bascinet", "sallet", "tricorn", "burgonet", "coif", "casque", "barbute"], "Helm"),
        (&["gloves", "gauntlets", "mitts", "bracers", "wraps", "cuffs", "handwraps", "armguards"], "Gloves"),
        (&["boots", "greaves", "shoes", "slippers", "sabatons", "leggings", "sandals", "treads", "striders"], "Boots"),
        (&["belt", "sash", "strap", "girdle"], "Belt"),
        (&["amulet", "talisman", "pendant"], "Amulet"),
        (&["ring"], "Ring"),
        (&["shield", "buckler", "focus", "quiver"], "Shield / Offhand"),
        (&["flask"], "Flask"),
        (&["charm"], "Charm"),
    ];
    for (needles, slot) in checks {
        if needles.iter().any(|n| lower.contains(n)) {
            return (*slot).to_string();
        }
    }
    "Equipment".to_string()
}

/// Guard against conditional, minion, ally, enemy, monster, jewel-radius, per-socket,
/// weapon-restricted, or negative-conversion mods polluting direct player `StatId` buckets
/// (so Price Check resolves their exact official Trade2 stat ID via template lookup instead).
fn is_unconditional_player_mod(nl: &str) -> bool {
    const DISQUALIFIERS: &[&str] = &[
        "minions ",
        "minions' ",
        "minion's ",
        "allies ",
        "monsters ",
        "enemies ",
        "in your presence",
        "in radius",
        "conquered ",
        "per socket",
        "per charm",
        "per level",
        "per rune",
        "per charge",
        "per frenzy",
        "per power",
        "per endurance",
        "per rage",
        "per soul",
        "per 10 ",
        "per 20 ",
        "per 25 ",
        "per 100 ",
        "per undead",
        "per equipped",
        "per red ",
        "per green ",
        "per blue ",
        "per maximum",
        "for each",
        "for every",
        "while ",
        "when on ",
        "when hit",
        "if you",
        "during ",
        "penalty",
        "do not apply",
        "cannot ",
        "instead",
        "in map",
        "in this area",
        "abyssal wasting",
        "every rage",
        "every 4 seconds",
        "triggered spells",
        "non-channelling",
        "with bows",
        "with crossbows",
        "with quarterstaves",
        "with spears",
        "with maces",
        "with daggers",
        "with claws",
        "with swords",
        "with axes",
        "with wands",
        "with staves",
        "with flails",
        "with ambushing",
        "warcry skills",
        "curse skills",
        "banner skills",
        "spell skills have",
        "sand disks",
        "totems ",
        "expedition ",
        "on parried",
        "against heavy stunned",
        "reduced critical",
        "no critical",
        "no life regeneration",
        "overflow",
        "is doubled",
        "is instant",
    ];
    !DISQUALIFIERS.iter().any(|d| nl.contains(d))
}

/// Reject vendor gold/button OCR gibberish (like `+ a2 Wom aN . re x`) from extra_mod_lines.
fn looks_like_real_mod_line(nl: &str) -> bool {
    const MOD_KEYWORDS: &[&str] = &[
        "life", "mana", "damage", "resistance", "armour", "armor", "evasion", "energy shield",
        "speed", "strength", "dexterity", "intelligence", "attributes", "critical", "accuracy",
        "spirit", "flask", "charm", "regen", "leech", "rarity", "level", "socket", "block",
        "stun", "ignite", "freeze", "shock", "bleed", "poison", "chaos", "fire", "cold",
        "lightning", "physical", "attack", "spell", "minion", "duration", "area", "projectile",
        "thorns", "recoup", "ailment", "elemental", "charge", "rage", "chill", "burn", "curse",
        "light radius", "cooldown", "skill", "gem", "ward",
    ];
    MOD_KEYWORDS.iter().any(|kw| nl.contains(kw))
}

/// Clean an OCR item title line and reject garbage border/artwork noise like
/// `hi i ' i" mee twas) | a` or `y = _gGQ a } 4` or `i - . e` or `Eee`.
fn clean_title_candidate(raw: &str) -> Option<String> {
    // Reject lines containing obvious non-title OCR garbage symbols.
    if raw.chars().any(|c| matches!(c, '|' | '{' | '}' | '=' | '_' | '\\' | '/' | '*' | '~' | '[' | ']')) {
        return None;
    }
    // Strip stray leading/trailing non-alphabetic noise and tiny 1-2 char filigree tokens on ends.
    let trimmed = raw
        .trim_start_matches(|c: char| !c.is_alphabetic())
        .trim_end_matches(|c: char| !c.is_alphabetic())
        .trim();
    if trimmed.len() < 4 {
        return None;
    }
    let total_chars = trimmed.chars().count();
    let good_chars = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphabetic() || *c == ' ' || *c == '\'' || *c == '-' || *c == ',')
        .count();
    if good_chars * 100 < total_chars * 85 {
        return None;
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    // Require at least one genuine >= 4-letter word (rejects `Eee`, `i - . e`, `aN`, etc.).
    let has_solid_word = words
        .iter()
        .any(|w| w.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 4);
    if !has_solid_word {
        return None;
    }
    // Drop single stray OCR noise characters at the start/end of a real item name (e.g. `Ge DIRE BEAK aN`).
    let mut start = 0usize;
    let mut end = words.len();
    if end - start >= 2 {
        let first = words[start];
        if first.len() <= 2 && first.chars().any(|c| c.is_lowercase()) && words[start + 1].chars().all(|c| !c.is_lowercase()) {
            start += 1;
        }
    }
    if end - start >= 2 {
        let last = words[end - 1];
        if last.len() <= 2 && last.chars().any(|c| c.is_lowercase()) && words[end - 2].chars().all(|c| !c.is_lowercase()) {
            end -= 1;
        }
    }
    let joined = words[start..end].join(" ");
    if joined.len() >= 4 { Some(joined) } else { None }
}

fn extract_item_name(lines: &[String], fallback_slot: &str) -> String {
    // Anchor on the PoE2 subtitle/stats line (`ITEM LEVEL`, `ONE HAND SWORD`, `BELT`, `PHYSICAL DAMAGE:`, etc.)
    // so any stray inventory artwork OCR ABOVE the tooltip banner is completely ignored!
    let anchor_idx = lines.iter().position(|l| {
        let ll = l.to_lowercase();
        ll.contains("item level")
            || ll.starts_with("requires")
            || ll.starts_with("armour:")
            || ll.starts_with("evasion")
            || ll.starts_with("energy shield:")
            || ll.starts_with("physical damage:")
            || ll.starts_with("one hand ")
            || ll.starts_with("two hand ")
            || ll == "belt"
            || ll == "helmet"
            || ll == "body armour"
            || ll == "gloves"
            || ll == "boots"
            || ll == "ring"
            || ll == "amulet"
            || ll.starts_with('+')
            || ll.contains('%')
            || ll.starts_with("has ")
            || ll == "equipped"
            || ll == "unidentified"
    });

    let header_slice = match anchor_idx {
        Some(idx) => &lines[..idx],
        None => &lines[..lines.len().min(4)],
    };

    // Walk BACKWARDS from just above the anchor line (taking up to 2 clean title lines: Base + Rare Name)!
    let mut rev_parts: Vec<String> = Vec::new();
    for l in header_slice.iter().rev() {
        let ll = l.to_lowercase();
        if ll.starts_with("item class:") || ll.starts_with("rarity:") || ll == "--------" {
            continue;
        }
        if let Some(clean) = clean_title_candidate(l) {
            rev_parts.push(clean);
            if rev_parts.len() == 2 {
                break;
            }
        }
    }
    rev_parts.reverse();

    if rev_parts.is_empty() {
        fallback_slot.to_string()
    } else {
        rev_parts.join(" — ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_panics_on_utf8_curly_quotes_in_ocr() {
        let ocr = "Renly’s “Tool” ‘Test’\nBelt: Item Level 5\n+15 to Maximum Life\nHas 1 Charm Slot";
        let item = parse_poe2_item(ocr, Some("Magic (Blue)"));
        assert_eq!(item.slot, "Belt");
        assert_eq!(item.stats.get(&StatId::MaxLife), Some(&15.0));
        assert_eq!(item.stats.get(&StatId::CharmSlots), Some(&1.0));
    }

    #[test]
    fn parses_ocr_equipped_belt_and_compares_accurately() {
        // Real Alt-Inspect OCR tooltip output for HALE LINEN BELT OF THE CLOUD:
        let equipped_ocr = "\
HALE LINEN BELT OF THE CLOUD
BELT: ITEM LEVEL 4
8(30-40)% INCREASED MANA RECOVERY FROM FLASKS I
HAS 1 CHARM SLOT I
+11(10-19) TO MAXIMUM LIFE T10
+8(6-10)% TO LIGHTNING RESISTANCE T8
EQUIPPED";

        let candidate_ocr = "\
RARE LINEN BELT
BELT: ITEM LEVEL 5
39(30-40)% INCREASED MANA RECOVERY FROM FLASKS I
HAS 1 CHARM SLOT I
+18(10-19) TO MAXIMUM LIFE T10";

        let eq = parse_poe2_item(equipped_ocr, Some("Magic (Blue)"));
        let cand = parse_poe2_item(candidate_ocr, Some("Rare (Yellow)"));

        // Verify self-healed `8(30-40)%` -> 38%, exact 1 Charm Slot, exact +11 Life, exact +8% Light Res!
        assert_eq!(eq.slot, "Belt");
        assert!(eq.is_equipped);
        assert_eq!(eq.stats.get(&StatId::CharmSlots), Some(&1.0));
        assert_eq!(eq.stats.get(&StatId::ManaFlaskRecovery), Some(&38.0));
        assert_eq!(eq.stats.get(&StatId::MaxLife), Some(&11.0));
        assert_eq!(eq.stats.get(&StatId::LightningRes), Some(&8.0));

        // Verify EXACT deterministic comparison:
        // - Unchanged "Same" stats (like Charm Slots 1 -> 1) are OMITTED from diffs!
        // - Green ("better") rows are cleanly segregated BEFORE red ("worse") rows!
        let cmp = build_deterministic_comparison(Some(&eq), None, &cand);
        assert!(
            cmp.diffs.iter().all(|d| d.delta != "Same" && d.direction != "neutral"),
            "unchanged 'Same' stats should be omitted from diffs"
        );
        assert!(cmp.diffs.iter().find(|d| d.stat == "Charm Slots").is_none());

        let life_idx = cmp.diffs.iter().position(|d| d.stat.contains("Life")).unwrap();
        let mana_idx = cmp.diffs.iter().position(|d| d.stat.contains("Mana Flask")).unwrap();
        let light_idx = cmp.diffs.iter().position(|d| d.stat == "Lightning Resist").unwrap();

        assert_eq!(cmp.diffs[life_idx].equipped, "+11");
        assert_eq!(cmp.diffs[life_idx].candidate, "+18");
        assert_eq!(cmp.diffs[life_idx].delta, "+7 Life");
        assert_eq!(cmp.diffs[life_idx].direction, "better");

        assert_eq!(cmp.diffs[mana_idx].direction, "better");

        assert_eq!(cmp.diffs[light_idx].equipped, "8%");
        assert_eq!(cmp.diffs[light_idx].candidate, "0");
        assert_eq!(cmp.diffs[light_idx].delta, "−8% (LOST)");
        assert_eq!(cmp.diffs[light_idx].direction, "worse");

        // All green (better) rows MUST appear strictly before red (worse) rows!
        assert!(life_idx < light_idx && mana_idx < light_idx);

        // Verify OCR border garbage (`i - . e` and `+ a2 Wom aN . re x`) is cleanly stripped!
        let noisy_ocr = "i - . e\n. HALE LINEN BELT OF THE CLOUD\nBELT: ITEM LEVEL 4\n+11 to Maximum Life\n+ a2 Wom aN . re x — - it,";
        let clean_item = parse_poe2_item(noisy_ocr, None);
        assert_eq!(clean_item.name, "HALE LINEN BELT OF THE CLOUD");
        assert!(clean_item.extra_mod_lines.is_empty());
    }

    #[test]
    fn parses_exact_ee2_clipboard_sections_without_double_counting() {
        // 1) Body Armour with `Armour: 84 (augmented)` + local `+25 to Armour` -> MUST stay 84!
        let armour_clip = "\
Item Class: Body Armours
Rarity: Rare
Blood Wrap
Fur Plate
--------
Quality: +10% (augmented)
Armour: 84 (augmented)
--------
Sockets: S S
--------
Requires: Level 4, 16 Str
--------
Item Level: 7
--------
+25 to Armour
+32 to Maximum Life
+14 to Strength
+18% to Fire Resistance";
        let chest = parse_poe2_item(armour_clip, None);
        assert!(chest.from_clipboard);
        assert_eq!(chest.name, "Blood Wrap — Fur Plate");
        assert_eq!(chest.base_type.as_deref(), Some("Fur Plate"));
        assert_eq!(chest.slot, "Body Armour");
        assert_eq!(chest.rarity, "Rare");
        assert_eq!(chest.quality, Some(10));
        assert_eq!(chest.sockets, Some(2));
        assert_eq!(chest.req_level, Some(4));
        assert_eq!(chest.item_level, Some(7));
        assert_eq!(chest.stats.get(&StatId::Armour), Some(&84.0));
        assert_eq!(chest.effective_life(), 60.0); // 32 + 2*14
        assert_eq!(chest.stats.get(&StatId::FireRes), Some(&18.0));

        // 2) Two-Handed Sword with augmented phys + fire damage + rune mod + cannot-use warning!
        let sword_clip = "\
Item Class: Two Hand Swords
Rarity: Rare
You cannot use this item. Its stats will be ignored
--------
Doom Edge
Broad Greatsword
--------
Quality: +12% (augmented)
Physical Damage: 30-50 (augmented)
Fire Damage: 6-14 (augmented)
Critical Hit Chance: 5.00%
Attacks per Second: 1.25 (augmented)
--------
Sockets: S
--------
Requires: Level 12, 34 Str
--------
Item Level: 12
--------
20% increased Physical Damage (rune)
--------
+15 to Strength
+10% increased Attack Speed";
        let sword = parse_poe2_item(sword_clip, None);
        assert!(sword.from_clipboard);
        assert_eq!(sword.name, "Doom Edge — Broad Greatsword");
        assert_eq!(sword.weapon_class.as_deref(), Some("Two Hand Sword"));
        assert!(sword.build_incompatibility_reason().is_none());
        // Phys avg = 40 * 1.25 = 50.0, Ele avg = 10 * 1.25 = 12.5, Total = 62.5
        assert_eq!(sword.stats.get(&StatId::PhysDps), Some(&50.0));
        assert_eq!(sword.stats.get(&StatId::EleDps), Some(&12.5));
        assert_eq!(sword.stats.get(&StatId::TotalDps), Some(&62.5));

        // 3) Rare Belt with `Charm Slots: 1` + implicit -> CharmSlots MUST be exactly 1 (never 2!)
        let belt_clip = "\
Item Class: Belts
Rarity: Magic
Hale Linen Belt of the Cloud
--------
Charm Slots: 1
--------
Requires: Level 4
--------
Item Level: 4
--------
38% increased Mana Recovery from Flasks (implicit)
--------
+11 to Maximum Life
+8% to Lightning Resistance";
        let belt = parse_poe2_item(belt_clip, None);
        assert_eq!(belt.slot, "Belt");
        assert_eq!(belt.stats.get(&StatId::CharmSlots), Some(&1.0));
        assert_eq!(belt.stats.get(&StatId::ManaFlaskRecovery), Some(&38.0));
        assert_eq!(belt.stats.get(&StatId::MaxLife), Some(&11.0));
        assert_eq!(belt.stats.get(&StatId::LightningRes), Some(&8.0));

        // 4) Unidentified Tiered Rare Bow -> off-build & unidentified!
        let bow_clip = "\
Item Class: Bows
Rarity: Rare
Shortbow
--------
Physical Damage: 8-14
Attacks per Second: 1.20
--------
Item Level: 6
--------
Unidentified (Tier 2)";
        let bow = parse_poe2_item(bow_clip, None);
        assert!(!bow.identified);
        assert_eq!(bow.weapon_class.as_deref(), Some("Bow"));
        assert!(bow.build_incompatibility_reason().is_some());

        // 5) Quest Item & ZWSP Skill Gem
        let quest_clip = "\
Item Class: Quest Items
Rarity: Quest
Runed Girdle
--------
Cannot be dropped or traded";
        let quest = parse_poe2_item(quest_clip, None);
        assert_eq!(quest.category, ItemCategory::QuestItem);

        let gem_clip = "\u{200b}Item Class: Uncut Skill Gems\nRarity: Currency\nUncut Skill Gem\n--------\nLevel: 3";
        let gem = parse_poe2_item(gem_clip, None);
        assert_eq!(gem.category, ItemCategory::SkillGem);

        // 6) Wearable ES Circlet MUST NOT trigger NOT_FOR_BUILD — must allow side-by-side comparison!
        let circlet_clip = "\
Item Class: Helmets
Rarity: Rare
Mind Halo
Twig Circlet
--------
Energy Shield: 24
--------
Item Level: 7
--------
+22 to Maximum Life
+14% to Fire Resistance";
        let circlet = parse_poe2_item(circlet_clip, None);
        assert_eq!(circlet.slot, "Helm");
        assert!(
            circlet.build_incompatibility_reason().is_none(),
            "Wearable Circlet must show side-by-side comparison, NOT NOT_FOR_BUILD"
        );

        let helm_clip = "\
Item Class: Helmets
Rarity: Rare
Iron Brow
Rusted Greathelm
--------
Armour: 42
--------
Item Level: 6
--------
+15 to Maximum Life";
        let eq_helm = parse_poe2_item(helm_clip, None);
        let helm_cmp = build_deterministic_comparison(Some(&eq_helm), None, &circlet);
        assert!(helm_cmp.diffs.iter().any(|d| d.stat == "Energy Shield" && d.direction == "better"));
        assert!(helm_cmp.diffs.iter().any(|d| d.stat == "Armour" && d.direction == "worse"));

        // 7) Offhand Shield IS unwearable with a 2H Sword -> MUST still trigger NOT_FOR_BUILD!
        let shield_clip = "\
Item Class: Shields
Rarity: Rare
Oak Wall
Splintered Tower Shield
--------
Block chance: 25%
Armour: 30";
        let shield = parse_poe2_item(shield_clip, None);
        assert!(shield.build_incompatibility_reason().is_some());

        // 8) Real OCR comparison sample: Humming Corroded Longsword vs Dire Beak Broadsword:
        //    MUST capture ALL gains (Total DPS, Attack Speed, Ele Dmg w/ Attacks, Stun Buildup, Mana on Kill),
        //    cleanly classify Broadsword as One Hand Sword, AND reject artwork gibberish in title!
        let eq_sword_ocr = "\
Eee
“HUMMING CORRODED LONGSWORD OF SUCCESS
TWO HAND SWORD: ITEM LEVEL 3
PHYSICAL DAMAGE: 9-14
LIGHTNING DAMAGE: 1-6
CRITICAL HIT CHANCE: 5.00%
ATTACKS PER SECOND: 1.30
PREFIX ADDS 1 TO 6(6-10) LIGHTNING DAMAGE T10
SUFFIX GAIN 6(4-6) LIFE PER ENEMY KILLED T8
EQUIPPED: WEAPON SET I";

        let new_sword_ocr = "\
hi i ' i\" mee twas) | a
y = _gGQ a } 4
Ge DIRE BEAK aN
BROADSWORD
ONE HAND SWORD: ITEM LEVEL 7
PHYSICAL DAMAGE: 11-16
LIGHTNING DAMAGE: 1-5
CRITICAL HIT CHANCE: 5.00%
ATTACKS PER SECOND: 1.50
REQUIRES: LEVEL 5, 8 STR, 9 DEX
PREFIX ADDS 2(1-2) TO 4(4-5) PHYSICAL DAMAGE T9
22(19-35)% INCREASED ELEMENTAL DAMAGE WITH ATTACKS T6
ADDS 1 TO 5(4-6) LIGHTNING DAMAGE T10
SUFFIX CAUSES 29(21-30)% INCREASED STUN BUILDUP T6
GAIN 4(4-6) LIFE PER ENEMY KILLED T8
GAIN 2(2-3) MANA PER ENEMY KILLED T8";

        let eq_s = parse_poe2_item(eq_sword_ocr, Some("Magic (Blue)"));
        let new_s = parse_poe2_item(new_sword_ocr, Some("Rare (Yellow)"));
        assert_eq!(eq_s.name, "HUMMING CORRODED LONGSWORD OF SUCCESS");
        assert_eq!(eq_s.weapon_class.as_deref(), Some("Two Hand Sword"));
        assert_eq!(new_s.name, "DIRE BEAK — BROADSWORD");
        assert_eq!(new_s.weapon_class.as_deref(), Some("One Hand Sword"));

        let wcmp = build_deterministic_comparison(Some(&eq_s), None, &new_s);
        let better_stats: Vec<&str> = wcmp
            .diffs
            .iter()
            .filter(|d| d.direction == "better")
            .map(|d| d.stat.as_str())
            .collect();
        let worse_stats: Vec<&str> = wcmp
            .diffs
            .iter()
            .filter(|d| d.direction == "worse")
            .map(|d| d.stat.as_str())
            .collect();

        assert!(better_stats.contains(&"Total DPS"), "missing Total DPS: {better_stats:?}");
        assert!(better_stats.contains(&"Attack Speed"), "missing Attack Speed: {better_stats:?}");
        assert!(better_stats.contains(&"Ele Dmg w/ Attacks"), "missing Ele Dmg w/ Attacks: {better_stats:?}");
        assert!(better_stats.contains(&"Stun Buildup"), "missing Stun Buildup: {better_stats:?}");
        assert!(better_stats.contains(&"Mana on Kill"), "missing Mana on Kill: {better_stats:?}");
        assert!(worse_stats.contains(&"Life on Kill"), "missing Life on Kill loss: {worse_stats:?}");
        // Same 5.00% Base Crit MUST NOT appear!
        assert!(!wcmp.diffs.iter().any(|d| d.stat == "Base Crit Chance"));
    }

    #[test]
    fn parses_pure_ele_weapon_dps_cast_speed_gem_level_and_open_affixes() {
        let ele_wand = "\
Item Class: Wands
Rarity: Rare
Storm Song
Attuned Wand
--------
Lightning Damage: 20-60
Attacks per Second: 1.50
--------
Item Level: 55
--------
+45% increased Spell Damage
+18% increased Cast Speed
+25% to Fire Resistance
+20% to Cold Resistance";
        let w = parse_poe2_item(ele_wand, None);
        assert_eq!(w.stats.get(&StatId::TotalDps), Some(&60.0));
        assert_eq!(w.stats.get(&StatId::CastSpeed), Some(&18.0));
        assert_eq!(w.total_ele_res(), 45.0);
        assert_eq!(w.craftable_badge().as_deref(), Some("2 open affixes"));

        let gem = "\
Item Class: Skill Gems
Rarity: Gem
Cyclone
--------
Level: 18
Quality: +20%";
        let g = parse_poe2_item(gem, None);
        assert_eq!(g.category, ItemCategory::SkillGem);
        assert_eq!(g.gem_level, Some(18));
        assert_eq!(g.quality, Some(20));
    }

    #[test]
    fn does_not_misparse_pct_life_regen_spell_skills_or_conditional_mods() {
        // 1) Exact Woe Wrap — Ornate Plate (Ctrl+Alt+C advanced tooltip with `{ Implicit Modifier }`)
        let woe_wrap = "\
Item Class: Body Armours
Rarity: Rare
Woe Wrap
Ornate Plate
--------
Quality: +7% (augmented)
Armour: 840 (augmented)
--------
Item Level: 79
--------
{ Implicit Modifier — Life }
Regenerate 1.67(1.5-2.5)% of Maximum Life per second
--------
{ Prefix Modifier \"Encased\" (Tier: 5) }
+163(160-190) to Armour
{ Prefix Modifier \"Thickened\" (Tier: 4) }
85(80-91)% increased Armour
{ Suffix Modifier \"of the Lightning\" (Tier: 4) }
+23(21-25)% to Lightning Resistance";
        let ww = parse_poe2_item(woe_wrap, None);
        assert_eq!(ww.slot, "Body Armour");
        assert_eq!(ww.item_level, Some(79));
        assert_eq!(ww.quality, Some(7));
        assert_eq!(ww.stats.get(&StatId::LightningRes), Some(&23.0));
        assert_eq!(
            ww.stats.get(&StatId::LifeRegen),
            None,
            "Regenerate 1.67% of Maximum Life/s MUST NOT populate flat LifeRegen!"
        );
        assert_eq!(
            ww.explicit_mod_count, 3,
            "Implicit under {{ Implicit Modifier }} must not count as an explicit affix"
        );

        // 2) True flat Life Regeneration per second DOES populate LifeRegen, while % rate & ally regen do NOT!
        let flat_regen_clip = "\
Item Class: Belts
Rarity: Rare
Vital Bind
Heavy Belt
--------
Item Level: 70
--------
18.5 Life Regeneration per second
15% increased Life Regeneration rate
Allies in your Presence Regenerate 12 Life per second";
        let fr = parse_poe2_item(flat_regen_clip, None);
        assert_eq!(fr.stats.get(&StatId::LifeRegen), Some(&18.5));

        // 3) +Spell / +Projectile / +Fire Spell / +Lightning Spell skills MUST NOT collapse into AllSkillLevels!
        let caster_wand = "\
Item Class: Wands
Rarity: Rare
Storm Rod
Attuned Wand
--------
Item Level: 81
--------
+4 to Level of all Lightning Spell Skills
+2 to Level of all Fire Spell Skills
+3 to Level of all Spell Skills
+4 to Level of all Projectile Skills
+25% increased Critical Hit Chance for Spells";
        let cw = parse_poe2_item(caster_wand, None);
        assert_eq!(cw.stats.get(&StatId::AllSkillLevels), None);
        assert_eq!(cw.stats.get(&StatId::FireSkillLevels), None);
        assert_eq!(cw.stats.get(&StatId::CritChance), None);
        assert!(cw
            .extra_mod_lines
            .iter()
            .any(|l| l.contains("Lightning Spell Skills")));

        // 4) True +All Skills, +Melee Skills, +Minion Skills, +Fire Skills, and hybrid Attr/Res DO parse cleanly!
        let amulet_clip = "\
Item Class: Amulets
Rarity: Rare
Solar Locket
Gold Amulet
--------
Item Level: 82
--------
+2 to Level of all Skills
+2 to Level of all Minion Skills
+18 to Strength and Dexterity
+22% to Fire and Cold Resistances
20% increased Stun Threshold";
        let am = parse_poe2_item(amulet_clip, None);
        assert_eq!(am.stats.get(&StatId::AllSkillLevels), Some(&2.0));
        assert_eq!(am.stats.get(&StatId::MinionSkillLevels), Some(&2.0));
        assert_eq!(am.stats.get(&StatId::Strength), Some(&18.0));
        assert_eq!(am.stats.get(&StatId::Dexterity), Some(&18.0));
        assert_eq!(am.stats.get(&StatId::FireRes), Some(&22.0));
        assert_eq!(am.stats.get(&StatId::ColdRes), Some(&22.0));
        assert_eq!(am.total_ele_res(), 44.0);
        assert_eq!(
            am.stats.get(&StatId::StunThreshold),
            None,
            "% increased Stun Threshold must not collide with flat +Stun Threshold"
        );
    }

    #[test]
    fn preserves_alt_inspect_roll_bounds_rune_lines_waystone_tier_and_stack_size() {
        let clip = "\
Item Class: Boots
Rarity: Rare
Storm Tread
Iron Greaves
--------
Quality: +12% (augmented)
Armour: 140 (augmented)
--------
Sockets: S
--------
Item Level: 78
--------
+12% to Fire Resistance (rune)
--------
+38(30-40)% to Cold Resistance
+8(30-40)% to Lightning Resistance
+25(20-25)% increased Movement Speed";
        let item = parse_poe2_item(clip, None);
        assert_eq!(item.rune_mod_lines.len(), 1);
        assert!(item.rune_mod_lines[0].contains("Fire Resistance"));

        // Verify exact roll bounds preserved on display_lines entries
        let cold_idx = item
            .display_lines
            .iter()
            .position(|l| l.contains("Cold Resistance"))
            .expect("cold res line");
        assert_eq!(item.mod_roll_bounds.get(&cold_idx), Some(&(30.0, 40.0)));
        assert_eq!(item.mod_roll_percentile(cold_idx), Some(80));

        // Clipped `8(30-40)` self-heals to 38 and preserves bounds (30, 40) -> 80%
        let light_idx = item
            .display_lines
            .iter()
            .position(|l| l.contains("Lightning Resistance"))
            .expect("lightning res line");
        assert_eq!(item.mod_roll_bounds.get(&light_idx), Some(&(30.0, 40.0)));
        assert_eq!(item.mod_roll_percentile(light_idx), Some(80));

        let ms_idx = item
            .display_lines
            .iter()
            .position(|l| l.contains("Movement Speed"))
            .expect("move speed line");
        assert_eq!(item.mod_roll_bounds.get(&ms_idx), Some(&(20.0, 25.0)));
        assert_eq!(item.mod_roll_percentile(ms_idx), Some(100));

        let ws = parse_poe2_item(
            "Item Class: Waystones\nRarity: Rare\nDoom Path\nWaystone (Tier 15)\n--------\nWaystone Tier: 15\nItem Level: 80",
            None,
        );
        assert_eq!(ws.waystone_tier, Some(15));

        let cur = parse_poe2_item(
            "Item Class: Stackable Currency\nRarity: Currency\nExalted Orb\n--------\nStack Size: 14/20",
            None,
        );
        assert_eq!(cur.stack_size, Some(14));
    }
}
