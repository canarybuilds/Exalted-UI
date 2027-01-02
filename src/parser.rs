use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use crate::llm::{ComparisonStatDiff, ItemComparison};

/// Source classification of each parsed modifier line on a PoE2 item so socketed Runes,
/// Enchants, Fractured mods, Desecrated mods, and Implicits are cleanly separated from
/// natural un-runed `base_stats`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(dead_code)]
pub enum ModSourceKind {
    Explicit,
    Implicit,
    Fractured,
    Desecrated,
    Rune,
    Enchant,
}

/// Rich per-modifier metadata captured from PoE2 `Ctrl+Alt+C` blocks
/// (`{ Prefix Modifier "Stalwart" (Tier: 2) — Life }`), standard `Ctrl+C`, or Trade2 listings.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub struct ParsedModLineMeta {
    pub raw_line: String,
    pub clean_line: String,
    pub source: ModSourceKind,
    /// `Some(true)` = Prefix, `Some(false)` = Suffix, `None` = Implicit/Enchant/Rune or unlabelled `Ctrl+C`.
    pub is_prefix: Option<bool>,
    pub mod_name: Option<String>,
    pub tier: Option<u8>,
    pub raw_tags: Vec<String>,
    pub roll_bounds: Option<(f64, f64)>,
    pub roll_pct: Option<u8>,
}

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
    pub req_str: Option<u16>,
    pub req_dex: Option<u16>,
    pub req_int: Option<u16>,
    pub gem_level: Option<u32>,
    pub sockets: Option<u32>,
    pub quality: Option<u32>,
    pub explicit_mod_count: usize,
    pub stats: BTreeMap<StatId, f64>,
    /// Natural un-runed, un-enchanted item stats (`Explicit | Implicit | Fractured | Desecrated` + properties).
    pub base_stats: BTreeMap<StatId, f64>,
    /// Stat deltas contributed exclusively by socketed `(rune)` and `(enchant)` lines.
    pub rune_stats: BTreeMap<StatId, f64>,
    pub display_lines: Vec<String>,
    pub mod_sources: Vec<ModSourceKind>,
    pub extra_mod_lines: Vec<String>,
    /// Optional parsed `(min, max)` roll bounds keyed by `display_lines` index when captured from
    /// `Ctrl+Alt+C` or Alt-Inspect OCR notation like `38(30-40)%`.
    pub mod_roll_bounds: HashMap<usize, (f64, f64)>,
    /// Cleaned socketed rune modifier lines `(rune)` / `(added rune)` preserved for base normalization.
    pub rune_mod_lines: Vec<String>,
    /// Cleaned enchantment modifier lines `(enchant)` / `{ Enchant Modifier }` separated from natural rolls.
    pub enchant_mod_lines: Vec<String>,
    /// Structured modifier list preserving `Ctrl+Alt+C` Prefix/Suffix, Tier, Name, Tags, and source kind.
    pub parsed_mods: Vec<ParsedModLineMeta>,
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

    /// Natural un-runed / un-enchanted Elemental Resistance (never inflated by socketed runes or enchants).
    #[allow(dead_code)]
    pub fn base_total_ele_res(&self) -> f64 {
        let f = self.base_stats.get(&StatId::FireRes).copied().unwrap_or(0.0);
        let c = self.base_stats.get(&StatId::ColdRes).copied().unwrap_or(0.0);
        let l = self
            .base_stats
            .get(&StatId::LightningRes)
            .copied()
            .unwrap_or(0.0);
        f + c + l
    }

    /// Natural un-runed / un-enchanted Total Resistance (Elemental + Chaos).
    #[allow(dead_code)]
    pub fn base_total_res(&self) -> f64 {
        self.base_total_ele_res()
            + self
                .base_stats
                .get(&StatId::ChaosRes)
                .copied()
                .unwrap_or(0.0)
    }

    /// Natural un-runed / un-enchanted Effective Life (`MaxLife + 2 * (Strength + AllAttributes)`).
    #[allow(dead_code)]
    pub fn base_effective_life(&self) -> f64 {
        let life = self.base_stats.get(&StatId::MaxLife).copied().unwrap_or(0.0);
        let str_v = self
            .base_stats
            .get(&StatId::Strength)
            .copied()
            .unwrap_or(0.0);
        let all_attr = self
            .base_stats
            .get(&StatId::AllAttributes)
            .copied()
            .unwrap_or(0.0);
        life + 2.0 * (str_v + all_attr)
    }

    /// Natural un-runed / un-enchanted total Attributes (`Str + Dex + Int + 3 * AllAttributes`).
    #[allow(dead_code)]
    pub fn base_total_attributes(&self) -> f64 {
        let s = self
            .base_stats
            .get(&StatId::Strength)
            .copied()
            .unwrap_or(0.0);
        let d = self
            .base_stats
            .get(&StatId::Dexterity)
            .copied()
            .unwrap_or(0.0);
        let i = self
            .base_stats
            .get(&StatId::Intelligence)
            .copied()
            .unwrap_or(0.0);
        let a = self
            .base_stats
            .get(&StatId::AllAttributes)
            .copied()
            .unwrap_or(0.0);
        s + d + i + 3.0 * a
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
    let first_non_empty = trimmed_head.lines().map(clean_line).find(|l| !l.is_empty());
    let is_structured_clipboard = first_non_empty.as_deref().is_some_and(|first| {
        strip_localized_header(first, ITEM_CLASS_HEADERS).is_some()
            || strip_localized_header(first, RARITY_HEADERS).is_some()
    });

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
                .map(|l| is_localized_cannot_use_line(l))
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
            sec.len() == 1 && is_localized_unidentified_line(&sec[0])
        })
    } else {
        !(lines.iter().any(|l| is_localized_unidentified_line(l))
            || lower_all.contains("unidentified")
            || lower_all.contains("unidentifled")
            || lower_all.contains("unidentif"))
    };

    let is_corrupted = if is_structured_clipboard {
        sections
            .iter()
            .skip(1)
            .any(|sec| sec.iter().any(|l| is_localized_corrupted_line(l)))
    } else {
        lines.iter().any(|l| is_localized_corrupted_line(l))
    };

    let is_equipped = lines.iter().any(|l| {
        let t = l.to_lowercase();
        t == "equipped" || t.starts_with("equipped ") || t.ends_with(" equipped")
    });

    // Extract Section 0 metadata (exact Item Class, Rarity, Name, BaseType across 10+ client languages!).
    let mut item_class: Option<String> = None;
    let mut rarity = String::new();
    let mut clip_name_lines: Vec<String> = Vec::new();
    let mut single_section_mod_start: Option<usize> = None;
    if is_structured_clipboard && !sections.is_empty() {
        let is_single_sec = sections.len() == 1;
        for (idx, l) in sections[0].iter().enumerate() {
            if let Some(rest) = strip_localized_header(l, ITEM_CLASS_HEADERS) {
                item_class = Some(rest.trim().to_string());
            } else if let Some(rest) = strip_localized_header(l, RARITY_HEADERS) {
                rarity = normalize_localized_rarity(rest.trim());
            } else if is_single_sec && is_dividerless_prop_or_mod_line(l) {
                single_section_mod_start = Some(idx);
                break;
            } else {
                clip_name_lines.push(l.clone());
            }
        }
    } else {
        for l in &lines {
            if let Some(rest) = strip_localized_header(l, ITEM_CLASS_HEADERS) {
                item_class = Some(rest.trim().to_string());
            } else if let Some(rest) = strip_localized_header(l, RARITY_HEADERS) {
                rarity = normalize_localized_rarity(rest.trim());
            }
        }
    }
    if rarity.is_empty() {
        if let Some(h) = rarity_hint {
            rarity = normalize_localized_rarity(h.split_whitespace().next().unwrap_or("Unknown"));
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

    let mut stats = DualStatAccumulator::default();
    let mut display_lines: Vec<String> = Vec::new();
    let mut raw_mod_sources: Vec<ModSourceKind> = Vec::new();
    let mut extra_mod_lines: Vec<String> = Vec::new();
    let mut raw_mod_roll_bounds: HashMap<usize, (f64, f64)> = HashMap::new();
    let mut rune_mod_lines: Vec<String> = Vec::new();
    let mut enchant_mod_lines: Vec<String> = Vec::new();
    let mut parsed_mods: Vec<ParsedModLineMeta> = Vec::new();

    let mut item_level = None;
    let mut req_level = None;
    let mut req_str: Option<u16> = None;
    let mut req_dex: Option<u16> = None;
    let mut req_int: Option<u16> = None;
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
    // Track `Ctrl+Alt+C` advanced header blocks (`{ Prefix Modifier "Stalwart" (Tier: 2) — Life }`, etc.)
    let mut active_header: Option<CtrlAltHeaderInfo> = None;
    let mut header_non_explicit = false;
    let mut header_is_rune = false;

    static ILVL_RE: OnceLock<Regex> = OnceLock::new();
    static QUAL_RE: OnceLock<Regex> = OnceLock::new();
    static RANGE_RE: OnceLock<Regex> = OnceLock::new();
    static FIRST_NUM_RE: OnceLock<Regex> = OnceLock::new();
    static ROLL_RANGE_RE: OnceLock<Regex> = OnceLock::new();

    let ilvl_re = ILVL_RE.get_or_init(|| Regex::new(r"(?i)item\s+level\s*[:\s]\s*(\d+)").unwrap());
    let qual_re = QUAL_RE.get_or_init(|| Regex::new(r"(?i)quality\s*[:\s]\s*\+?(\d+)%").unwrap());
    let range_re =
        RANGE_RE.get_or_init(|| Regex::new(r"(\d+(?:\.\d+)?)\s*[-–]\s*(\d+(?:\.\d+)?)").unwrap());
    let first_num_re = FIRST_NUM_RE.get_or_init(|| Regex::new(r"([+-]?\d+(?:\.\d+)?)").unwrap());
    // Matches PoE2 Alt-Inspect roll notation like `38(30-40)` or `+11(10-19)` or `8(30-40)` (if first digit clipped!).
    let roll_range_re = ROLL_RANGE_RE.get_or_init(|| {
        Regex::new(r"([+-]?\d+(?:\.\d+)?)\s*\(\s*(\d+(?:\.\d+)?)\s*[-–]\s*(\d+(?:\.\d+)?)\s*\)")
            .unwrap()
    });

    let add_stat = |map: &mut DualStatAccumulator, id: StatId, val: f64| {
        map.add_mod_stat(id, val);
    };

    // For structured clipboard text, skip Section 0 (nameplate) when parsing properties & mods!
    // If a divider-less PoB2 item (`Rarity: Rare\nName\nBase\n+35% to Fire Resistance`) had only 1 section,
    // parse everything from `single_section_mod_start` onward instead of dropping its stats!
    let parse_lines: Vec<&String> = if is_structured_clipboard && sections.len() > 1 {
        sections[1..].iter().flatten().collect()
    } else if is_structured_clipboard {
        match (sections.first(), single_section_mod_start) {
            (Some(sec), Some(start_idx)) => sec[start_idx..].iter().collect(),
            _ => Vec::new(),
        }
    } else {
        lines.iter().collect()
    };

    for raw_line in parse_lines {
        let ll = raw_line.to_lowercase();
        stats.route_to_rune = false;

        // Parse & track Ctrl+Alt+C advanced modifier header lines like
        // `{ Prefix Modifier "Stalwart" (Tier: 2) — Life }`
        if raw_line.starts_with('{') && raw_line.ends_with('}') {
            let hdr = parse_ctrl_alt_c_header(raw_line);
            header_is_rune = hdr.source == ModSourceKind::Rune;
            header_non_explicit = matches!(
                hdr.source,
                ModSourceKind::Implicit
                    | ModSourceKind::Enchant
                    | ModSourceKind::Rune
                    | ModSourceKind::Fractured
            );
            active_header = Some(hdr);
            continue;
        }
        if ll == "equipped"
            || is_localized_unidentified_line(raw_line)
            || is_localized_corrupted_line(raw_line)
            || ll == "mirrored"
            || ll == "sanctified"
            || ll == "fractured item"
            || strip_localized_header(raw_line, ITEM_CLASS_HEADERS).is_some()
            || strip_localized_header(raw_line, RARITY_HEADERS).is_some()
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
            active_header = None;
            header_non_explicit = false;
            header_is_rune = false;
            continue;
        }

        if let Some(rest) = strip_localized_header(raw_line, ITEM_LEVEL_HEADERS) {
            if let Some(v) = extract_first_f64(rest, first_num_re) {
                item_level = Some(v as u32);
                in_requirements_block = false;
                continue;
            }
        }
        if let Some(c) = ilvl_re.captures(raw_line) {
            item_level = c[1].parse().ok();
            in_requirements_block = false;
            continue;
        }
        // Multi-line `Requirements:` section (classic PoE & localized formats)
        if is_requirements_section_header(raw_line) {
            in_requirements_block = true;
            continue;
        }
        if in_requirements_block {
            if parse_requirements_fragment(
                raw_line,
                &mut req_level,
                &mut req_str,
                &mut req_dex,
                &mut req_int,
            ) {
                continue;
            }
            in_requirements_block = false;
        }
        // PoE2 single-line `Requires: Level 78, 155 Str, 42 Dex` (and localized equivalents)
        if let Some(req_body) = strip_localized_requires_line(raw_line) {
            let _ = parse_requirements_fragment(
                req_body,
                &mut req_level,
                &mut req_str,
                &mut req_dex,
                &mut req_int,
            );
            continue;
        }
        if let Some(rest) = strip_localized_header(raw_line, QUALITY_HEADERS) {
            if let Some(v) = extract_first_f64(rest, first_num_re) {
                quality = Some(v.abs().round() as u32);
                continue;
            }
        }
        if let Some(c) = qual_re.captures(raw_line) {
            quality = c[1].parse().ok();
            continue;
        }
        if category == ItemCategory::SkillGem && !in_requirements_block && ll.starts_with("level:") {
            if let Some(v) = extract_first_f64(raw_line, first_num_re) {
                gem_level = Some(v as u32);
                display_lines.push(format!("Gem Level: {:.0}", v));
                raw_mod_sources.push(ModSourceKind::Implicit);
            }
            continue;
        }
        if let Some(after_colon) = strip_localized_header(raw_line, SOCKETS_HEADERS) {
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
            raw_mod_sources.push(ModSourceKind::Implicit);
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
            raw_mod_sources.push(ModSourceKind::Implicit);
            continue;
        }
        if ll.starts_with("grants skill:") {
            display_lines.push(strip_clipboard_mod_tags(raw_line));
            raw_mod_sources.push(ModSourceKind::Implicit);
            continue;
        }

        // Determine exact modifier source kind (Explicit, Implicit, Fractured, Desecrated, Rune, Enchant)
        // and any OCR column prefix (`PREFIX `, `SUFFIX `) before stripping tags.
        let ocr_is_prefix = if strip_prefix_ci(raw_line, "prefix ").is_some() {
            Some(true)
        } else if strip_prefix_ci(raw_line, "suffix ").is_some() {
            Some(false)
        } else {
            None
        };
        let is_rune_line =
            header_is_rune || ll.contains("(rune)") || ll.contains("(added rune)");
        let is_enchant_line = active_header
            .as_ref()
            .is_some_and(|h| h.source == ModSourceKind::Enchant)
            || ll.contains("(enchant)")
            || strip_prefix_ci(raw_line, "enchant ").is_some();
        let line_source = if is_rune_line {
            ModSourceKind::Rune
        } else if is_enchant_line {
            ModSourceKind::Enchant
        } else if ll.contains("(fractured)") {
            ModSourceKind::Fractured
        } else if ll.contains("(desecrated)")
            || strip_prefix_ci(raw_line, "desecrated ").is_some()
        {
            ModSourceKind::Desecrated
        } else if ll.contains("(implicit)")
            || strip_prefix_ci(raw_line, "implicit ").is_some()
        {
            ModSourceKind::Implicit
        } else if let Some(ref hdr) = active_header {
            hdr.source
        } else {
            ModSourceKind::Explicit
        };

        let decol = strip_inspect_column_prefix(raw_line);
        let detagged = strip_clipboard_mod_tags(&decol);
        let line_roll_bounds = extract_alt_inspect_roll_bounds_with_re(&detagged, roll_range_re);
        let norm_line = heal_alt_inspect_rolls(&detagged, roll_range_re);
        let cleaned_mod_line = strip_trailing_tier(&norm_line);
        let ocr_trailing_tier = extract_trailing_ocr_tier(&norm_line);

        if is_rune_line && !cleaned_mod_line.is_empty() {
            rune_mod_lines.push(cleaned_mod_line.clone());
        }
        if is_enchant_line && !cleaned_mod_line.is_empty() {
            enchant_mod_lines.push(cleaned_mod_line.clone());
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
                    raw_mod_sources.push(ModSourceKind::Implicit);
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
            raw_mod_sources.push(ModSourceKind::Implicit);
            continue;
        }
        if nl.starts_with("chaos damage:") {
            for c in range_re.captures_iter(&norm_line) {
                if let (Ok(lo), Ok(hi)) = (c[1].parse::<f64>(), c[2].parse::<f64>()) {
                    chaos_total_avg += (lo + hi) / 2.0;
                }
            }
            display_lines.push(strip_trailing_tier(&norm_line));
            raw_mod_sources.push(ModSourceKind::Implicit);
            continue;
        }
        if nl.starts_with("attacks per second") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                if (0.5..=5.0).contains(&v) {
                    stats.insert(StatId::AttacksPerSecond, v);
                    display_lines.push(format!("Attacks/s: {v:.2}"));
                    raw_mod_sources.push(ModSourceKind::Implicit);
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
                raw_mod_sources.push(ModSourceKind::Implicit);
            }
            continue;
        }
        if nl.starts_with("evasion rating:") || nl.starts_with("evasion:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                stats.insert(StatId::Evasion, v);
                has_base_evasion_prop = true;
                display_lines.push(format!("Evasion: {v:.0}"));
                raw_mod_sources.push(ModSourceKind::Implicit);
            }
            continue;
        }
        if nl.starts_with("energy shield:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                stats.insert(StatId::EnergyShield, v);
                has_base_es_prop = true;
                display_lines.push(format!("Energy Shield: {v:.0}"));
                raw_mod_sources.push(ModSourceKind::Implicit);
            }
            continue;
        }
        if nl.starts_with("block chance:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                stats.insert(StatId::BlockChance, v);
                display_lines.push(format!("Block Chance: {v:.0}%"));
                raw_mod_sources.push(ModSourceKind::Implicit);
            }
            continue;
        }
        if nl.starts_with("spirit:") {
            if let Some(v) = extract_first_f64(&norm_line, first_num_re) {
                add_stat(&mut stats, StatId::Spirit, v);
                display_lines.push(format!("Spirit: {v:.0}"));
                raw_mod_sources.push(ModSourceKind::Implicit);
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
            raw_mod_sources.push(ModSourceKind::Implicit);
            continue;
        }
        stats.route_to_rune = matches!(line_source, ModSourceKind::Rune | ModSourceKind::Enchant);
        if nl.contains("charm slot") {
            let v = extract_first_f64(&norm_line, first_num_re)
                .filter(|&x| (1.0..=4.0).contains(&x))
                .unwrap_or(1.0);
            if !has_base_charm_slots_prop {
                if nl.starts_with('+') {
                    add_stat(&mut stats, StatId::CharmSlots, v);
                } else {
                    let cur = stats.get(&StatId::CharmSlots).copied().unwrap_or(0.0);
                    stats.insert_routed(StatId::CharmSlots, cur.max(v));
                }
                display_lines.push(format!(
                    "Has {:.0} Charm Slot{}",
                    v,
                    if v > 1.0 { "s" } else { "" }
                ));
                raw_mod_sources.push(line_source);
            }
            if !cleaned_mod_line.is_empty() {
                push_parsed_mod_meta(
                    &mut parsed_mods,
                    raw_line,
                    &cleaned_mod_line,
                    line_source,
                    ocr_is_prefix,
                    active_header.as_ref(),
                    ocr_trailing_tier,
                    line_roll_bounds,
                );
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

        while raw_mod_sources.len() < display_lines.len() {
            raw_mod_sources.push(line_source);
        }

        let is_non_explicit_tag = header_non_explicit
            || ll.contains("(implicit)")
            || ll.contains("(rune)")
            || ll.contains("(enchant)")
            || ll.contains("(fractured)");
        if matched && !is_non_explicit_tag {
            explicit_mod_count += 1;
        }

        let is_extra_real_mod = !matched
            && (nl.starts_with('+')
                || nl.contains('%')
                || nl.contains("adds ")
                || nl.contains("increased ")
                || nl.contains("reduced ")
                || nl.contains("gain ")
                || nl.contains("causes "))
            && looks_like_real_mod_line(&nl);

        if is_extra_real_mod {
            if !is_non_explicit_tag {
                explicit_mod_count += 1;
            }
            if cleaned_mod_line.len() >= 8 {
                extra_mod_lines.push(cleaned_mod_line.clone());
            }
        }

        if (matched
            || is_extra_real_mod
            || active_header.is_some()
            || is_rune_line
            || is_enchant_line)
            && !cleaned_mod_line.is_empty()
        {
            push_parsed_mod_meta(
                &mut parsed_mods,
                raw_line,
                &cleaned_mod_line,
                line_source,
                ocr_is_prefix,
                active_header.as_ref(),
                ocr_trailing_tier,
                line_roll_bounds,
            );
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
        let l = stats.total.get(&StatId::MaxLife).copied().unwrap_or(0.0);
        let s = stats.total.get(&StatId::Strength).copied().unwrap_or(0.0);
        let a = stats
            .total
            .get(&StatId::AllAttributes)
            .copied()
            .unwrap_or(0.0);
        l + 2.0 * (s + a)
    };
    if eff_life > 0.0 {
        stats.total.insert(StatId::EffectiveLife, eff_life);
    }
    let base_eff_life = {
        let l = stats.base.get(&StatId::MaxLife).copied().unwrap_or(0.0);
        let s = stats.base.get(&StatId::Strength).copied().unwrap_or(0.0);
        let a = stats
            .base
            .get(&StatId::AllAttributes)
            .copied()
            .unwrap_or(0.0);
        l + 2.0 * (s + a)
    };
    if base_eff_life > 0.0 {
        stats.base.insert(StatId::EffectiveLife, base_eff_life);
    }
    let rune_eff_life = {
        let l = stats.rune.get(&StatId::MaxLife).copied().unwrap_or(0.0);
        let s = stats.rune.get(&StatId::Strength).copied().unwrap_or(0.0);
        let a = stats
            .rune
            .get(&StatId::AllAttributes)
            .copied()
            .unwrap_or(0.0);
        l + 2.0 * (s + a)
    };
    if rune_eff_life > 0.0 {
        stats.rune.insert(StatId::EffectiveLife, rune_eff_life);
    }

    // In PoE2, EVERY Belt inherently has at least 1 Charm Slot!
    if slot == "Belt" && !stats.contains_key(&StatId::CharmSlots) {
        stats.insert(StatId::CharmSlots, 1.0);
        display_lines.push("Has 1 Charm Slot (Belt base)".to_string());
        raw_mod_sources.push(ModSourceKind::Implicit);
    }

    // Deduplicate display lines while keeping order and remapping `mod_roll_bounds` & `mod_sources`.
    let mut seen = std::collections::HashSet::new();
    let mut dedup_display: Vec<String> = Vec::with_capacity(display_lines.len());
    let mut mod_sources: Vec<ModSourceKind> = Vec::with_capacity(display_lines.len());
    let mut mod_roll_bounds: HashMap<usize, (f64, f64)> = HashMap::new();
    for (old_idx, line) in display_lines.into_iter().enumerate() {
        if seen.insert(line.clone()) {
            let new_idx = dedup_display.len();
            if let Some(&bounds) = raw_mod_roll_bounds.get(&old_idx) {
                mod_roll_bounds.insert(new_idx, bounds);
            }
            let src = raw_mod_sources
                .get(old_idx)
                .copied()
                .unwrap_or(ModSourceKind::Explicit);
            mod_sources.push(src);
            dedup_display.push(line);
        }
    }
    let mut display_lines = dedup_display;
    if display_lines.is_empty() {
        for extra in extra_mod_lines.iter().take(4) {
            display_lines.push(extra.clone());
            mod_sources.push(ModSourceKind::Explicit);
        }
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
        req_str,
        req_dex,
        req_int,
        gem_level,
        sockets,
        quality,
        explicit_mod_count,
        stats: stats.total,
        base_stats: stats.base,
        rune_stats: stats.rune,
        display_lines,
        mod_sources,
        extra_mod_lines,
        mod_roll_bounds,
        rune_mod_lines,
        enchant_mod_lines,
        parsed_mods,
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

#[derive(Default)]
struct DualStatAccumulator {
    total: BTreeMap<StatId, f64>,
    base: BTreeMap<StatId, f64>,
    rune: BTreeMap<StatId, f64>,
    route_to_rune: bool,
}

impl DualStatAccumulator {
    fn insert(&mut self, id: StatId, val: f64) {
        self.total.insert(id, val);
        self.base.insert(id, val);
    }

    fn insert_routed(&mut self, id: StatId, val: f64) {
        self.total.insert(id, val);
        if self.route_to_rune {
            self.rune.insert(id, val);
        } else {
            self.base.insert(id, val);
        }
    }

    fn add_mod_stat(&mut self, id: StatId, val: f64) {
        *self.total.entry(id).or_insert(0.0) += val;
        if self.route_to_rune {
            *self.rune.entry(id).or_insert(0.0) += val;
        } else {
            *self.base.entry(id).or_insert(0.0) += val;
        }
    }

    fn get(&self, id: &StatId) -> Option<&f64> {
        self.total.get(id)
    }

    fn contains_key(&self, id: &StatId) -> bool {
        self.total.contains_key(id)
    }
}

#[derive(Debug, Clone)]
struct CtrlAltHeaderInfo {
    source: ModSourceKind,
    is_prefix: Option<bool>,
    mod_name: Option<String>,
    tier: Option<u8>,
    raw_tags: Vec<String>,
}

/// Fast single-pass parser (`<1 µs`) for PoE2 `Ctrl+Alt+C` modifier headers:
/// `{ Prefix Modifier "Stalwart" (Tier: 2) — Life }`
/// `{ Fractured Suffix Modifier "of Tzteosh" (Tier: 1) — Elemental, Fire, Resistance }`
/// `{ Desecrated Suffix Modifier "of the Abyss" (Tier: 1) — Chaos, Resistance }`
fn parse_ctrl_alt_c_header(header_line: &str) -> CtrlAltHeaderInfo {
    let inner = header_line
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .trim();
    let low = inner.to_lowercase();

    let (head_part, tags_part) = if let Some((h, t)) = inner.split_once(" — ") {
        (h.trim(), Some(t.trim()))
    } else if let Some((h, t)) = inner.split_once(" - ") {
        (h.trim(), Some(t.trim()))
    } else {
        (inner, None)
    };
    let head_low = head_part.to_lowercase();

    let source = if head_low.contains("rune") {
        ModSourceKind::Rune
    } else if head_low.contains("enchant") {
        ModSourceKind::Enchant
    } else if head_low.contains("implicit") {
        ModSourceKind::Implicit
    } else if head_low.contains("fractured") {
        ModSourceKind::Fractured
    } else if head_low.contains("desecrated") {
        ModSourceKind::Desecrated
    } else {
        ModSourceKind::Explicit
    };

    let is_prefix = if head_low.contains("prefix") || head_low.contains("präfix") || head_low.contains("préfixe") {
        Some(true)
    } else if head_low.contains("suffix") || head_low.contains("sufijo") || head_low.contains("sufixo") {
        Some(false)
    } else {
        None
    };

    let mod_name = extract_quoted_mod_name(head_part);
    let tier = extract_header_tier(&low);
    let raw_tags = tags_part
        .map(|t| {
            t.split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();

    CtrlAltHeaderInfo {
        source,
        is_prefix,
        mod_name,
        tier,
        raw_tags,
    }
}

fn extract_quoted_mod_name(s: &str) -> Option<String> {
    for (open_q, close_q) in [('"', '"'), ('«', '»'), ('「', '」')] {
        if let Some(start) = s.find(open_q) {
            let after = &s[start + open_q.len_utf8()..];
            if let Some(end) = after.find(close_q) {
                let name = after[..end].trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

fn extract_header_tier(low_header: &str) -> Option<u8> {
    for marker in [
        "tier:",
        "stufe:",
        "palier :",
        "palier:",
        "nivel:",
        "nível:",
        "уровень:",
        "poziom:",
        "ระดับ:",
        "ティア:",
        "등급:",
        "階級:",
        "阶级:",
    ] {
        if let Some(pos) = low_header.find(marker) {
            let after = low_header[pos + marker.len()..].trim_start();
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(t) = digits.parse::<u8>() {
                if t > 0 {
                    return Some(t);
                }
            }
        }
    }
    None
}

fn extract_trailing_ocr_tier(s: &str) -> Option<u8> {
    let last_tok = s.split_whitespace().next_back()?;
    let digits = last_tok
        .strip_prefix('T')
        .or_else(|| last_tok.strip_prefix('P'))
        .or_else(|| last_tok.strip_prefix('S'))?;
    digits.parse::<u8>().ok().filter(|&t| (1..=15).contains(&t))
}

#[allow(clippy::too_many_arguments)]
fn push_parsed_mod_meta(
    out: &mut Vec<ParsedModLineMeta>,
    raw_line: &str,
    clean_line: &str,
    source: ModSourceKind,
    ocr_is_prefix: Option<bool>,
    header: Option<&CtrlAltHeaderInfo>,
    ocr_tier: Option<u8>,
    roll_bounds_val: Option<(f64, f64, f64)>,
) {
    let is_prefix = header.and_then(|h| h.is_prefix).or(ocr_is_prefix);
    let mod_name = header.and_then(|h| h.mod_name.clone());
    let tier = header.and_then(|h| h.tier).or(ocr_tier);
    let raw_tags = header.map(|h| h.raw_tags.clone()).unwrap_or_default();
    let (roll_bounds, roll_pct) = match roll_bounds_val {
        Some((val, lo, hi)) => (
            Some((lo, hi)),
            Some(compute_roll_percentile(val, lo, hi)),
        ),
        None => (None, None),
    };
    out.push(ParsedModLineMeta {
        raw_line: raw_line.to_string(),
        clean_line: clean_line.to_string(),
        source,
        is_prefix,
        mod_name,
        tier,
        raw_tags,
        roll_bounds,
        roll_pct,
    });
}

// 10+ Language PoE2 Client Header Alias Tables (`EN`, `DE`, `FR`, `ES`, `PT`, `RU`, `PL`, `TH`, `JA`, `KO`, `ZH`)
const ITEM_CLASS_HEADERS: &[&str] = &[
    "item class",
    "gegenstandsklasse",
    "classe d'objet",
    "classe d’objet",
    "clase de objeto",
    "classe do item",
    "класс предмета",
    "klasa przedmiotu",
    "ประเภทไอเทม",
    "アイテムクラス",
    "아이템 종류",
    "物品類別",
    "物品类别",
];

const RARITY_HEADERS: &[&str] = &[
    "rarity",
    "seltenheit",
    "rareté",
    "rareza",
    "raridade",
    "редкость",
    "rzadkość",
    "ความหายาก",
    "レアリティ",
    "아이템 희귀도",
    "희귀도",
    "稀有度",
];

const ITEM_LEVEL_HEADERS: &[&str] = &[
    "item level",
    "gegenstandsstufe",
    "niveau de l'objet",
    "niveau de l’objet",
    "nivel de objeto",
    "nível do item",
    "уровень предмета",
    "poziom przedmiotu",
    "เลเวลไอเทม",
    "アイテムレベル",
    "아이템 레벨",
    "物品等級",
    "物品等级",
];

const QUALITY_HEADERS: &[&str] = &[
    "quality",
    "qualität",
    "qualité",
    "calidad",
    "qualidade",
    "качество",
    "jakość",
    "คุณภาพ",
    "品質",
    "퀄리티",
    "品质",
];

const SOCKETS_HEADERS: &[&str] = &[
    "sockets",
    "fassungen",
    "châsses",
    "engarces",
    "encaixes",
    "гнёзда",
    "гнезда",
    "gniazda",
    "รู",
    "ソケット",
    "홈",
    "插槽",
];

const REQUIREMENTS_SECTION_HEADERS: &[&str] = &[
    "requirements",
    "anforderungen",
    "prérequis",
    "requisitos",
    "требования",
    "wymagania",
    "ความต้องการ",
    "必要条件",
    "요구사항",
    "요구 사항",
    "需求",
];

const REQUIRES_LINE_PREFIXES: &[&str] = &[
    "requires",
    "erfordert",
    "requiert",
    "requiere",
    "requer",
    "требуется",
    "wymaga",
    "ต้องการ",
    "必要条件",
    "요구사항",
    "요구 사항",
    "需求",
];

const UNIDENTIFIED_ALIASES: &[&str] = &[
    "unidentified",
    "nicht identifiziert",
    "non identifié",
    "sin identificar",
    "não identificado",
    "неопознано",
    "niezidentyfikowany",
    "ยังไม่ได้ตรวจสอบ",
    "未鑑定",
    "미확인",
    "未鉴定",
];

const CORRUPTED_ALIASES: &[&str] = &[
    "corrupted",
    "twice corrupted",
    "verderbt",
    "corrompu",
    "corrupto",
    "corrompido",
    "осквернено",
    "splugawiony",
    "คอร์รัปต์",
    "コラプト状態",
    "타락",
    "已污染",
    "已腐化",
];

fn strip_localized_header<'a>(line: &'a str, aliases: &[&str]) -> Option<&'a str> {
    let trimmed = line.trim();
    let (head, rest) = trimmed
        .split_once(':')
        .or_else(|| trimmed.split_once('：'))?;
    let head_low = head.trim().to_lowercase();
    if aliases.iter().any(|&a| head_low == a) {
        Some(rest.trim())
    } else {
        None
    }
}

fn is_localized_unidentified_line(line: &str) -> bool {
    let low = line.trim().to_lowercase();
    UNIDENTIFIED_ALIASES
        .iter()
        .any(|&a| low == a || low.starts_with(&format!("{a} (")))
}

fn is_localized_corrupted_line(line: &str) -> bool {
    let low = line.trim().to_lowercase();
    CORRUPTED_ALIASES.contains(&low.as_str())
}

fn is_localized_cannot_use_line(line: &str) -> bool {
    let low = line.trim().to_lowercase();
    low == "you cannot use this item. its stats will be ignored"
        || low.starts_with("ihr könnt diesen gegenstand nicht benutzen")
        || low.starts_with("vous ne pouvez pas utiliser cet objet")
        || low.starts_with("no puedes usar este objeto")
        || low.starts_with("você não pode usar este item")
        || low.starts_with("вы не можете использовать этот предмет")
        || low.starts_with("nie możesz użyć tego przedmiotu")
        || low.contains("このアイテムを使用できません")
        || low.contains("아이템을 사용할 수 없습니다")
}

fn normalize_localized_rarity(raw: &str) -> String {
    let low = raw.trim().to_lowercase();
    match low.as_str() {
        "normal" | "normale" | "обычный" | "zwykły" | "ปกติ" | "ノーマル" | "일반" | "普通" => {
            "Normal".to_string()
        }
        "magic" | "magisch" | "magique" | "mágico" | "волшебный" | "magiczny" | "เมจิก"
        | "マジック" | "마법" | "魔法" => "Magic".to_string(),
        "rare" | "selten" | "raro" | "редкий" | "rzadki" | "แรร์" | "レア" | "희귀"
        | "稀有" => "Rare".to_string(),
        "unique" | "einzigartig" | "único" | "уникальный" | "unikatowy" | "ยูนิค"
        | "ユニーク" | "고유" | "傳奇" | "传奇" => "Unique".to_string(),
        "currency" | "währung" | "monnaie" | "moneda" | "moeda" | "валюта" | "waluta"
        | "เงินตรา" | "カレンシー" | "화폐" | "通貨" | "通货" => {
            "Currency".to_string()
        }
        "gem" | "gemme" | "gema" | "камень" | "klejnot" | "เจ็ม" | "ジェム" | "젬" | "寶石"
        | "宝石" => "Gem".to_string(),
        "quest" | "questgegenstand" | "quête" | "misión" | "missão" | "задание" | "퀘스트" => {
            "Quest".to_string()
        }
        _ => raw.trim().to_string(),
    }
}

fn is_requirements_section_header(line: &str) -> bool {
    let low = line
        .trim()
        .trim_end_matches(':')
        .trim_end_matches('：')
        .trim()
        .to_lowercase();
    REQUIREMENTS_SECTION_HEADERS.contains(&low.as_str())
}

fn strip_localized_requires_line(line: &str) -> Option<&str> {
    if let Some(rest) = strip_localized_header(line, REQUIRES_LINE_PREFIXES) {
        if !rest.is_empty() {
            return Some(rest);
        }
    }
    let trimmed = line.trim();
    let low = trimmed.to_lowercase();
    for &prefix in REQUIRES_LINE_PREFIXES {
        if low.starts_with(prefix) {
            let rest = trimmed.get(prefix.len()..)?.trim();
            let rest = rest
                .strip_prefix(':')
                .or_else(|| rest.strip_prefix('：'))
                .unwrap_or(rest)
                .trim();
            if !rest.is_empty() {
                return Some(rest);
            }
        }
    }
    None
}

/// Parse single-line (`Level 78, 155 Str, 42 Dex`) or multi-line (`Str: 155`) requirement tokens
/// across English and localized PoE2 clients. Returns `true` if at least one requirement matched.
fn parse_requirements_fragment(
    raw_fragment: &str,
    req_level: &mut Option<u32>,
    req_str: &mut Option<u16>,
    req_dex: &mut Option<u16>,
    req_int: &mut Option<u16>,
) -> bool {
    let cleaned = strip_clipboard_mod_tags(raw_fragment);
    let mut matched_any = false;

    for part in cleaned.split([',', '、', '，']) {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let low = p.to_lowercase();
        let Some(num) = extract_first_u32_in_str(&low) else {
            continue;
        };

        if contains_req_keyword(
            &low,
            &[
                "level", "lvl", "stufe", "niveau", "nivel", "nível", "уровень", "poziom",
                "เลเวล", "レベル", "레벨", "等級", "等级",
            ],
        ) {
            *req_level = Some(num);
            matched_any = true;
        } else if contains_req_keyword(
            &low,
            &[
                "strength", "str", "stärke", "for", "fuerza", "força", "сил", "siła", "筋力",
                "힘", "力量",
            ],
        ) {
            *req_str = Some(num.min(u16::MAX as u32) as u16);
            matched_any = true;
        } else if contains_req_keyword(
            &low,
            &[
                "dexterity",
                "dex",
                "geschick",
                "dext",
                "destreza",
                "ловк",
                "zręcz",
                "器用さ",
                "민첩",
                "敏捷",
            ],
        ) {
            *req_dex = Some(num.min(u16::MAX as u32) as u16);
            matched_any = true;
        } else if contains_req_keyword(
            &low,
            &[
                "intelligence",
                "int",
                "intelligenz",
                "inteligencia",
                "inteligência",
                "интел",
                "知성",
                "知性",
                "지능",
                "智慧",
            ],
        ) {
            *req_int = Some(num.min(u16::MAX as u32) as u16);
            matched_any = true;
        }
    }
    matched_any
}

fn extract_first_u32_in_str(s: &str) -> Option<u32> {
    let digits: String = s
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u32>().ok()
    }
}

fn contains_req_keyword(hay_low: &str, keywords: &[&str]) -> bool {
    keywords.iter().any(|&kw| hay_low.contains(kw))
}

fn is_dividerless_prop_or_mod_line(line: &str) -> bool {
    let t = line.trim();
    if t.starts_with('+')
        || t.starts_with('-')
        || t.starts_with('{')
        || t.contains('%')
        || t.chars().next().is_some_and(|c| c.is_ascii_digit())
    {
        return true;
    }
    let low = t.to_lowercase();
    strip_localized_header(t, ITEM_LEVEL_HEADERS).is_some()
        || strip_localized_header(t, QUALITY_HEADERS).is_some()
        || strip_localized_header(t, SOCKETS_HEADERS).is_some()
        || is_requirements_section_header(t)
        || strip_localized_requires_line(t).is_some()
        || is_localized_unidentified_line(t)
        || is_localized_corrupted_line(t)
        || low.starts_with("armour:")
        || low.starts_with("armor:")
        || low.starts_with("evasion")
        || low.starts_with("energy shield:")
        || low.starts_with("physical damage:")
        || low.starts_with("elemental damage:")
        || low.starts_with("fire damage:")
        || low.starts_with("cold damage:")
        || low.starts_with("lightning damage:")
        || low.starts_with("chaos damage:")
        || low.starts_with("critical hit chance:")
        || low.starts_with("attacks per second")
        || low.starts_with("block chance:")
        || low.starts_with("spirit:")
        || low.starts_with("charm slots:")
        || low.starts_with("level:")
        || low.starts_with("waystone tier:")
        || low.starts_with("stack size:")
        || low.starts_with("adds ")
        || low.starts_with("gain ")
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

/// Exact 100%-authoritative PoE2 `Item Class:` mapping across English + localized PoE2 clients.
fn map_poe2_item_class(raw_class: &str) -> Option<(ItemCategory, String, Option<String>)> {
    let c = raw_class.trim().to_lowercase();
    let res = match c.as_str() {
        "two hand swords" | "zweihandschwerter" | "épées à deux mains" | "espadas a dos manos"
        | "espadas de duas mãos" | "двуручные мечи" | "miecze dwuręczne" | "両手剣"
        | "양손 검" => (ItemCategory::Equipment, "Weapon", Some("Two Hand Sword")),
        "one hand swords" | "einhandschwerter" | "épées à une main" | "espadas a una mano"
        | "espadas de uma mão" | "одноручные мечи" | "miecze jednoręczne" | "片手剣"
        | "한손 검" => (ItemCategory::Equipment, "Weapon", Some("One Hand Sword")),
        "two hand maces" | "zweihandstreitkolben" | "masses à deux mains" | "mazas a dos manos"
        | "maças de duas mãos" | "двуручные булавы" | "buzdygany dwuręczne" | "両手メイス"
        | "양손 철퇴" => (ItemCategory::Equipment, "Weapon", Some("Two Hand Mace")),
        "one hand maces" | "einhandstreitkolben" | "masses à une main" | "mazas a una mano"
        | "maças de uma mão" | "одноручные булавы" | "buzdygany jednoręczne" | "片手メイス"
        | "한손 철퇴" => (ItemCategory::Equipment, "Weapon", Some("One Hand Mace")),
        "two hand axes" | "zweihandäxte" | "haches à deux mains" | "hachas a dos manos"
        | "machados de duas mãos" | "двуручные топоры" | "topory dwuręczne" | "両手斧"
        | "양손 도끼" => (ItemCategory::Equipment, "Weapon", Some("Two Hand Axe")),
        "one hand axes" | "einhandäxte" | "haches à une main" | "hachas a una mano"
        | "machados de uma mão" | "одноручные топоры" | "topory jednoręczne" | "片手斧"
        | "한손 도끼" => (ItemCategory::Equipment, "Weapon", Some("One Hand Axe")),
        "bows" | "bögen" | "arcs" | "arcos" | "луки" | "łuki" | "ธนู" | "弓" | "활" => {
            (ItemCategory::Equipment, "Weapon", Some("Bow"))
        }
        "crossbows" | "armbrüste" | "arbalètes" | "ballestas" | "bestas" | "арбалеты"
        | "kusze" | "หน้าไม้" | "クロスボウ" | "석궁" => {
            (ItemCategory::Equipment, "Weapon", Some("Crossbow"))
        }
        "quarterstaves" | "warstaves" | "kampfstäbe" | "bâtons de combat" | "bastones de guerra"
        | "bordões" | "боевые посохи" | "kije bojowe" | "クォータースタッフ" | "육척봉" => {
            (ItemCategory::Equipment, "Weapon", Some("Quarterstaff"))
        }
        "staves" | "stäbe" | "bâtons" | "bastones" | "cajados" | "посохи" | "kostury"
        | "スタッフ" | "지팡이" => (ItemCategory::Equipment, "Weapon", Some("Staff")),
        "wands" | "zauberstäbe" | "baguettes" | "varitas" | "varinhas" | "жезлы" | "różdżki"
        | "ワンド" | "마법봉" => (ItemCategory::Equipment, "Weapon", Some("Wand")),
        "sceptres" | "zepter" | "cetros" | "скипетры" | "berła" | "セプター" | "셉터" => {
            (ItemCategory::Equipment, "Weapon", Some("Sceptre"))
        }
        "daggers" | "rune daggers" | "dolche" | "dagues" | "dagas" | "adagas" | "кинжалы"
        | "sztylety" | "ダガー" | "단검" => (ItemCategory::Equipment, "Weapon", Some("Dagger")),
        "claws" | "klauen" | "griffes" | "garras" | "когти" | "szpony" | "クロー" | "클로" => {
            (ItemCategory::Equipment, "Weapon", Some("Claw"))
        }
        "spears" | "speere" | "lances" | "lanzas" | "lanças" | "копья" | "włócznie"
        | "スピア" | "창" => (ItemCategory::Equipment, "Weapon", Some("Spear")),
        "flails" | "flegel" | "fléaux" | "mayales" | "manguais" | "цепы" | "korbacze"
        | "フレイル" | "도리깨" => (ItemCategory::Equipment, "Weapon", Some("Flail")),
        "talismans" => (ItemCategory::Equipment, "Weapon", Some("Talisman")),
        "body armours" | "körperrüstungen" | "armures" | "armaduras corporales" | "peitorais"
        | "нательные доспехи" | "napierśniki" | "เสื้อเกราะ" | "鎧" | "갑옷" | "胸甲" => {
            (ItemCategory::Equipment, "Body Armour", None)
        }
        "helmets" | "helme" | "casques" | "cascos" | "elmos" | "шлемы" | "hełmy" | "หมวก"
        | "兜" | "투구" | "頭盔" => (ItemCategory::Equipment, "Helm", None),
        "gloves" | "handschuhe" | "gants" | "guantes" | "luvas" | "перчатки" | "rękawice"
        | "ถุงมือ" | "手袋" | "장갑" | "手套" => (ItemCategory::Equipment, "Gloves", None),
        "boots" | "stiefel" | "bottes" | "botas" | "сапоги" | "buty" | "รองเท้า" | "靴"
        | "장화" | "鞋子" => (ItemCategory::Equipment, "Boots", None),
        "belts" | "gürtel" | "ceintures" | "cinturones" | "cintos" | "cinturões" | "пояса"
        | "pasy" | "เข็มขัด" | "ベルト" | "허리띠" | "腰帶" => {
            (ItemCategory::Equipment, "Belt", None)
        }
        "amulets" | "amulette" | "amulettes" | "amuletos" | "амулеты" | "amulety" | "สร้อย"
        | "アミュレット" | "목걸이" | "項鍊" => (ItemCategory::Equipment, "Amulet", None),
        "rings" | "ringe" | "bagues" | "anillos" | "anéis" | "кольца" | "pierścienie"
        | "แหวน" | "指輪" | "반지" | "戒指" => (ItemCategory::Equipment, "Ring", None),
        "shields" | "bucklers" | "foci" | "quivers" | "schilde" | "fokuse" | "köcher"
        | "boucliers" | "carquois" | "escudos" | "carcajes" | "aljavas" | "щиты" | "фокусы"
        | "колчаны" | "tarcze" | "kołczany" | "盾" | "フォーカス" | "矢筒" | "방패" | "집중구"
        | "화살통" => (ItemCategory::Equipment, "Shield / Offhand", None),
        "life flasks" | "mana flasks" | "utility flasks" | "flasks" | "fläschchen" | "flacons"
        | "frascos" | "флаконы" | "flaszki" | "フラスコ" | "플라스크" => {
            (ItemCategory::Equipment, "Flask", None)
        }
        "charms" | "талисманы" | "チャーム" | "호신부" => {
            (ItemCategory::Equipment, "Charm", None)
        }
        "jewels" | "juwelen" | "joyaux" | "joyas" | "joias" | "самоцветы" | "klejnoty"
        | "ジュエル" | "주얼" => (ItemCategory::Equipment, "Jewel", None),
        "quest items" | "questgegenstände" | "objets de quête" | "objetos de misión"
        | "itens de missão" | "предметы заданий" | "クエストアイテム" | "퀘스트 아이템" => {
            (ItemCategory::QuestItem, "Quest Item", None)
        }
        "stackable currency"
        | "currency"
        | "socketable"
        | "augments"
        | "runes"
        | "soul cores"
        | "omens"
        | "omen"
        | "stapelbare währung"
        | "objets monétaires empilables"
        | "moneda apilable"
        | "moeda empilhável"
        | "валюта"
        | "スタック可能カレンシー"
        | "중첩 가능 화폐" => (ItemCategory::Currency, "Currency", None),
        "skill gems"
        | "support gems"
        | "meta gems"
        | "spirit gems"
        | "uncut skill gems"
        | "uncut support gems"
        | "uncut spirit gems"
        | "active skill gems"
        | "fertigkeitengemmen"
        | "gemmes d'aptitude"
        | "gemas de habilidad"
        | "камни умений"
        | "スキルジェム"
        | "스킬 젬" => (ItemCategory::SkillGem, "Skill Gem", None),
        "waystones"
        | "tablets"
        | "map fragments"
        | "maps"
        | "inscribed ultimatum"
        | "trial coins"
        | "relics"
        | "wegsteine"
        | "tafeln"
        | "pierres de passage"
        | "piedras de camino"
        | "pedras de caminho"
        | "путевые камни"
        | "kamienie drogi"
        | "ウェイストーン"
        | "경로석" => (ItemCategory::Waystone, "Waystone", None),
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
        if (val.abs() < lo || val.abs() > hi)
            && (0.0..10.0).contains(&val)
            && lo >= 10.0
            && hi < 100.0
        {
            let tens_lo = (lo / 10.0).floor() * 10.0;
            let cand1 = tens_lo + val;
            if (lo..=hi).contains(&cand1) {
                val = cand1;
            } else {
                let tens_hi = (hi / 10.0).floor() * 10.0;
                let cand2 = tens_hi + val;
                if (lo..=hi).contains(&cand2) {
                    val = cand2;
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

    #[test]
    fn parses_ctrl_alt_c_headers_attribute_reqs_rune_separation_and_10_languages() {
        let ctrl_alt_clip = "\
Item Class: Body Armours
Rarity: Rare
Aegis Shroud
Expert Vaal Cuirass
--------
Quality: +20% (augmented)
Armour: 980 (augmented)
--------
Requires: Level 78, 155 Str, 42 (unmet) Dex, 64 Int
--------
Sockets: S S
--------
Item Level: 82
--------
{ Enchant Modifier }
+15% to Fire Resistance (enchant)
--------
{ Rune Modifier }
+12% to Cold Resistance (rune)
{ Rune Modifier }
+25 to Maximum Life (rune)
--------
{ Fractured Prefix Modifier \"Stalwart\" (Tier: 1) — Life }
+165(150-179) to maximum Life (fractured)
{ Prefix Modifier \"Impervious\" (Tier: 2) — Defences }
104(92-109)% increased Armour
{ Suffix Modifier \"of Tzteosh\" (Tier: 1) — Elemental, Fire, Resistance }
+44(41-45)% to Fire Resistance
{ Desecrated Suffix Modifier \"of the Abyss\" (Tier: 2) — Chaos, Resistance }
+27(25-30)% to Chaos Resistance";

        // Warmup OnceLock<Regex> DFAs, then assert `<1ms` averaged per-item parse latency
        let item = parse_poe2_item(ctrl_alt_clip, None);
        let iters = 100u32;
        let t0 = std::time::Instant::now();
        for _ in 0..iters {
            std::hint::black_box(parse_poe2_item(ctrl_alt_clip, None));
        }
        let avg_us = t0.elapsed().as_micros() as f64 / f64::from(iters);
        let budget_us = if cfg!(debug_assertions) { 10_000.0 } else { 1000.0 };
        assert!(
            avg_us < budget_us,
            "parse_poe2_item exceeded budget ({budget_us:.0} µs): {avg_us:.1} µs/call"
        );

        // Single-line attribute requirements
        assert_eq!(item.req_level, Some(78));
        assert_eq!(item.req_str, Some(155));
        assert_eq!(item.req_dex, Some(42));
        assert_eq!(item.req_int, Some(64));

        // Rune & Enchant stat separation:
        // Total stats include runes/enchants (+44 + +15 Fire = 59, +12 Cold, +165 + +25 Life = 190)
        assert_eq!(item.stats.get(&StatId::FireRes), Some(&59.0));
        assert_eq!(item.stats.get(&StatId::ColdRes), Some(&12.0));
        assert_eq!(item.stats.get(&StatId::MaxLife), Some(&190.0));
        assert_eq!(item.total_ele_res(), 71.0);

        // `base_stats` strips both `(rune)` and `(enchant)` inflation!
        assert_eq!(item.base_stats.get(&StatId::FireRes), Some(&44.0));
        assert_eq!(item.base_stats.get(&StatId::ColdRes), None);
        assert_eq!(item.base_stats.get(&StatId::MaxLife), Some(&165.0));
        assert_eq!(item.base_total_ele_res(), 44.0);
        assert_eq!(item.base_total_res(), 71.0); // 44 Fire + 27 Chaos
        assert_eq!(item.base_effective_life(), 165.0);

        // `rune_stats` & `enchant_mod_lines` capture removed augment values
        assert_eq!(item.rune_stats.get(&StatId::FireRes), Some(&15.0));
        assert_eq!(item.rune_stats.get(&StatId::ColdRes), Some(&12.0));
        assert_eq!(item.rune_stats.get(&StatId::MaxLife), Some(&25.0));
        assert_eq!(item.enchant_mod_lines.len(), 1);
        assert_eq!(item.rune_mod_lines.len(), 2);
        assert_eq!(item.mod_sources.len(), item.display_lines.len());

        // Verify Ctrl+Alt+C parsed_mods headers
        let frac = item
            .parsed_mods
            .iter()
            .find(|m| m.source == ModSourceKind::Fractured)
            .expect("fractured prefix");
        assert_eq!(frac.is_prefix, Some(true));
        assert_eq!(frac.mod_name.as_deref(), Some("Stalwart"));
        assert_eq!(frac.tier, Some(1));
        assert_eq!(frac.raw_tags, vec!["Life".to_string()]);

        let desec = item
            .parsed_mods
            .iter()
            .find(|m| m.source == ModSourceKind::Desecrated)
            .expect("desecrated suffix");
        assert_eq!(desec.is_prefix, Some(false));
        assert_eq!(desec.tier, Some(2));
        assert!(desec.raw_tags.contains(&"Chaos".to_string()));

        // Multi-line PoB2/PoE1 Requirements block
        let multi_req = "\
Item Class: Wands
Rarity: Rare
Mind Weaver
Attuned Wand
--------
Requirements:
Level: 72
Str: 25
Dex: 38
Int: 178
--------
Item Level: 80";
        let mw = parse_poe2_item(multi_req, None);
        assert_eq!(mw.req_level, Some(72));
        assert_eq!(mw.req_str, Some(25));
        assert_eq!(mw.req_dex, Some(38));
        assert_eq!(mw.req_int, Some(178));

        // 10-Language localized clipboard headers (DE, FR, ES, PT, RU, PL, TH, JA, KO, ZH)
        let samples = [
            ("Gegenstandsklasse: Stiefel\nSeltenheit: Einzigartig\nWanderlust\nWollstiefel\n--------\nQualität: +18%\nFassungen: S\n--------\nGegenstandsstufe: 65\n--------\nNicht identifiziert\n--------\nVerderbt", "Boots", "Unique", Some(65), Some(18), Some(1), false, true),
            ("Classe d'objet: Amulettes\nRareté: Rare\nCoeur Solaire\nAmulette d'or\n--------\nNiveau de l'objet: 81", "Amulet", "Rare", Some(81), None, None, true, false),
            ("Clase de objeto: Anillos\nRareza: Mágico\nAnillo Rubí\n--------\nNivel de objeto: 54\n--------\nCorrupto", "Ring", "Magic", Some(54), None, None, true, true),
            ("Classe do Item: Cinturões\nRaridade: Raro\nCinto Pesado\n--------\nNível do Item: 75", "Belt", "Rare", Some(75), None, None, true, false),
            ("Класс предмета: Нательные доспехи\nРедкость: Уникальный\nКаом\nЛаты\n--------\nУровень предмета: 80\n--------\nНеопознано", "Body Armour", "Unique", Some(80), None, None, false, false),
            ("Klasa przedmiotu: Hełmy\nRzadkość: Rzadki\nŻelazna Korona\nWielki Hełm\n--------\nPoziom przedmiotu: 70", "Helm", "Rare", Some(70), None, None, true, false),
            ("ประเภทไอเทม: แหวน\nความหายาก: แรร์\nแหวนเหล็ก\n--------\nเลเวลไอเทม: 62", "Ring", "Rare", Some(62), None, None, true, false),
            ("アイテムクラス: 靴\nレアリティ: ユニーク\nワンダーラスト\nウールの靴\n--------\n品質: +20%\nソケット: S\n--------\nアイテムレベル: 79\n--------\n未鑑定\n--------\nコラプト状態", "Boots", "Unique", Some(79), Some(20), Some(1), false, true),
            ("아이템 종류: 장갑\n아이템 희귀도: 희귀\n폭풍 손아귀\n강철 건틀릿\n--------\n퀄리티: +15%\n홈: S\n--------\n아이템 레벨: 82\n--------\n미확인\n--------\n타락", "Gloves", "Rare", Some(82), Some(15), Some(1), false, true),
            ("物品類別: 胸甲\n稀有度: 傳奇\n烈炎之心\n重裝板甲\n--------\n物品等級: 84\n--------\n未鑑定", "Body Armour", "Unique", Some(84), None, None, false, false),
        ];

        for (raw, exp_slot, exp_rarity, exp_ilvl, exp_q, exp_s, exp_id, exp_corr) in samples {
            let p = parse_poe2_item(raw, None);
            assert!(p.from_clipboard, "failed clipboard detection for: {raw}");
            assert_eq!(p.slot, exp_slot, "slot mismatch for: {raw}");
            assert_eq!(p.rarity, exp_rarity, "rarity mismatch for: {raw}");
            assert_eq!(p.item_level, exp_ilvl, "ilvl mismatch for: {raw}");
            assert_eq!(p.quality, exp_q, "quality mismatch for: {raw}");
            assert_eq!(p.sockets, exp_s, "sockets mismatch for: {raw}");
            assert_eq!(p.identified, exp_id, "identified mismatch for: {raw}");
            assert_eq!(p.is_corrupted, exp_corr, "corrupted mismatch for: {raw}");
        }
    }
}
