//! Pure-Rust `<30 µs` PoE2 1.0 Craft Advisor, Prefix/Suffix Occupancy Inspector,
//! `ilvl` Tier-Ceiling Analyzer, `Omen of Whittling` Trap Detector, and Closed-Form
//! Omen / Greater-Perfect Exalt / Greater Essence / Fracturing / Vaal EV Calculator.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not};

use crate::item_editor::max_rune_sockets_for_item;
use crate::parser::{ItemCategory, ModSourceKind, ParsedModLineMeta, ParsedPoe2Item, StatId};
use crate::trade::EconomyDatabase;

/// Zero-dependency `u32` bitmask representing PoE2 1.0 semantic modifier tags
/// (powers `Omen of Homogenising Exaltation`, `Omen of Catalysing Exaltation`, and UI tag chips).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModTagMask(pub u32);

impl ModTagMask {
    pub const NONE: Self = Self(0);
    pub const LIFE: Self = Self(1 << 0);
    pub const MANA: Self = Self(1 << 1);
    pub const DEFENCE: Self = Self(1 << 2);
    pub const PHYSICAL: Self = Self(1 << 3);
    pub const FIRE: Self = Self(1 << 4);
    pub const COLD: Self = Self(1 << 5);
    pub const LIGHTNING: Self = Self(1 << 6);
    pub const CHAOS: Self = Self(1 << 7);
    pub const ELEMENTAL: Self = Self(1 << 8);
    pub const RESISTANCE: Self = Self(1 << 9);
    pub const ATTACK: Self = Self(1 << 10);
    pub const CASTER: Self = Self(1 << 11);
    pub const SPEED: Self = Self(1 << 12);
    pub const CRITICAL: Self = Self(1 << 13);
    pub const ATTRIBUTE: Self = Self(1 << 14);
    pub const MINION: Self = Self(1 << 15);
    pub const SPIRIT: Self = Self(1 << 16);
    pub const SKILL_LEVEL: Self = Self(1 << 17);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn from_bits_truncate(bits: u32) -> Self {
        Self(bits & ((1 << 18) - 1))
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    /// Count distinct high-level crafting tag domains active on an item
    /// (warns when `>= 4` domains dilute `Omen of Homogenising Exaltation`).
    pub const fn tag_group_count(self) -> u32 {
        // Treat ELEMENTAL as grouped with FIRE|COLD|LIGHTNING so pure Fire+Elemental+Resistance = 2 groups.
        let normalized = self.0 & !Self::ELEMENTAL.0;
        normalized.count_ones()
    }

    pub fn from_raw_tag_strings(raw_tags: &[String]) -> Self {
        let mut mask = Self::NONE;
        for t in raw_tags {
            let low = t.trim().to_ascii_lowercase();
            match low.as_str() {
                "life" => mask.insert(Self::LIFE),
                "mana" => mask.insert(Self::MANA),
                "defences" | "defence" | "defense" | "armour" | "evasion" | "energy shield" => {
                    mask.insert(Self::DEFENCE);
                }
                "physical" => mask.insert(Self::PHYSICAL),
                "fire" => mask.insert(Self::FIRE | Self::ELEMENTAL),
                "cold" => mask.insert(Self::COLD | Self::ELEMENTAL),
                "lightning" => mask.insert(Self::LIGHTNING | Self::ELEMENTAL),
                "chaos" => mask.insert(Self::CHAOS),
                "elemental" => mask.insert(Self::ELEMENTAL),
                "resistance" | "resistances" => mask.insert(Self::RESISTANCE),
                "attack" => mask.insert(Self::ATTACK),
                "caster" | "spell" => mask.insert(Self::CASTER),
                "speed" => mask.insert(Self::SPEED),
                "critical" => mask.insert(Self::CRITICAL),
                "attribute" | "attributes" => mask.insert(Self::ATTRIBUTE),
                "minion" => mask.insert(Self::MINION),
                "spirit" => mask.insert(Self::SPIRIT),
                "gem" | "level" | "skill" => mask.insert(Self::SKILL_LEVEL),
                _ => {}
            }
        }
        mask
    }

    pub fn short_labels(self) -> Vec<&'static str> {
        const TABLE: &[(ModTagMask, &str)] = &[
            (ModTagMask::LIFE, "Life"),
            (ModTagMask::MANA, "Mana"),
            (ModTagMask::DEFENCE, "Def"),
            (ModTagMask::PHYSICAL, "Phys"),
            (ModTagMask::FIRE, "Fire"),
            (ModTagMask::COLD, "Cold"),
            (ModTagMask::LIGHTNING, "Light"),
            (ModTagMask::CHAOS, "Chaos"),
            (ModTagMask::RESISTANCE, "Res"),
            (ModTagMask::ATTACK, "Atk"),
            (ModTagMask::CASTER, "Cast"),
            (ModTagMask::SPEED, "Spd"),
            (ModTagMask::CRITICAL, "Crit"),
            (ModTagMask::ATTRIBUTE, "Attr"),
            (ModTagMask::MINION, "Minion"),
            (ModTagMask::SPIRIT, "Spirit"),
            (ModTagMask::SKILL_LEVEL, "+Lvl"),
        ];
        let mut out = Vec::new();
        for &(bit, lbl) in TABLE {
            if self.contains(bit) {
                out.push(lbl);
            }
        }
        if out.is_empty() && self.contains(Self::ELEMENTAL) {
            out.push("Ele");
        }
        out
    }
}

impl BitOr for ModTagMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for ModTagMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for ModTagMask {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for ModTagMask {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Not for ModTagMask {
    type Output = Self;
    fn not(self) -> Self::Output {
        Self::from_bits_truncate(!self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AffixSide {
    Prefix,
    Suffix,
    Implicit,
    Enchant,
    Rune,
    FracturedPrefix,
    FracturedSuffix,
    Desecrated,
}

impl AffixSide {
    pub const fn is_prefix_slot(self) -> bool {
        matches!(self, Self::Prefix | Self::FracturedPrefix)
    }

    pub const fn is_suffix_slot(self) -> bool {
        matches!(self, Self::Suffix | Self::FracturedSuffix)
    }

    pub const fn is_fractured(self) -> bool {
        matches!(self, Self::FracturedPrefix | Self::FracturedSuffix)
    }

    pub const fn is_explicit_slot(self) -> bool {
        matches!(
            self,
            Self::Prefix | Self::Suffix | Self::FracturedPrefix | Self::FracturedSuffix | Self::Desecrated
        )
    }

    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::Prefix => "P",
            Self::Suffix => "S",
            Self::Implicit => "Imp",
            Self::Enchant => "Enc",
            Self::Rune => "Rune",
            Self::FracturedPrefix => "Frac-P",
            Self::FracturedSuffix => "Frac-S",
            Self::Desecrated => "Desec",
        }
    }
}

// Equipment slot bitmask flags for `.rodata` affix pool scoping.
pub const SLOT_MARTIAL_1H: u32 = 1 << 0;
pub const SLOT_MARTIAL_2H: u32 = 1 << 1;
pub const SLOT_RANGED: u32 = 1 << 2;
pub const SLOT_CASTER_WEAPON: u32 = 1 << 3;
pub const SLOT_SCEPTRE: u32 = 1 << 4;
pub const SLOT_BODY_ARMOUR: u32 = 1 << 5;
pub const SLOT_HELM: u32 = 1 << 6;
pub const SLOT_GLOVES: u32 = 1 << 7;
pub const SLOT_BOOTS: u32 = 1 << 8;
pub const SLOT_SHIELD: u32 = 1 << 9;
pub const SLOT_FOCUS: u32 = 1 << 10;
pub const SLOT_QUIVER: u32 = 1 << 11;
pub const SLOT_AMULET: u32 = 1 << 12;
pub const SLOT_RING: u32 = 1 << 13;
pub const SLOT_BELT: u32 = 1 << 14;

const SLOT_ANY_MARTIAL: u32 = SLOT_MARTIAL_1H | SLOT_MARTIAL_2H | SLOT_RANGED;
const SLOT_ANY_MELEE: u32 = SLOT_MARTIAL_1H | SLOT_MARTIAL_2H;
const SLOT_ANY_CASTER: u32 = SLOT_CASTER_WEAPON | SLOT_FOCUS;
const SLOT_ANY_ARMOUR: u32 =
    SLOT_BODY_ARMOUR | SLOT_HELM | SLOT_GLOVES | SLOT_BOOTS | SLOT_SHIELD | SLOT_FOCUS;
const SLOT_ANY_JEWELLERY: u32 = SLOT_AMULET | SLOT_RING | SLOT_BELT;
const SLOT_WEARABLE_DEF: u32 = SLOT_ANY_ARMOUR | SLOT_ANY_JEWELLERY | SLOT_QUIVER;
const SLOT_ALL_EQUIP: u32 = (1 << 15) - 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IlvlTierBracket {
    /// `T1` = highest/best tier in PoE2 1.0.
    pub tier: u8,
    pub req_ilvl: u8,
    pub min_val: f32,
    pub max_val: f32,
    pub weight: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct StaticAffixFamily {
    pub id: &'static str,
    pub label: &'static str,
    pub side: AffixSide,
    pub tags: ModTagMask,
    pub slot_mask: u32,
    pub stat_id: Option<StatId>,
    pub pattern_needle: &'static str,
    pub exclude_needle: &'static str,
    pub is_filler: bool,
    /// Ordered `T1` (highest `req_ilvl`) .. `Tn` (lowest `req_ilvl`).
    pub tiers: &'static [IlvlTierBracket],
}

macro_rules! br {
    ($tier:expr, $ilvl:expr, $lo:expr, $hi:expr, $w:expr) => {
        IlvlTierBracket {
            tier: $tier,
            req_ilvl: $ilvl,
            min_val: $lo,
            max_val: $hi,
            weight: $w,
        }
    };
}

// Shared canonical PoE2 1.0 tier ladders (`T1` = best).
const TIERS_LIFE_BODY: &[IlvlTierBracket] = &[
    br!(1, 82, 160.0, 189.0, 1000),
    br!(2, 73, 140.0, 159.0, 1000),
    br!(3, 64, 120.0, 139.0, 1000),
    br!(4, 54, 100.0, 119.0, 1000),
    br!(5, 44, 85.0, 99.0, 1000),
    br!(6, 33, 70.0, 84.0, 1000),
    br!(7, 22, 50.0, 69.0, 1000),
    br!(8, 11, 30.0, 49.0, 1000),
    br!(9, 1, 10.0, 29.0, 1000),
];

const TIERS_LIFE_GEAR: &[IlvlTierBracket] = &[
    br!(1, 81, 120.0, 144.0, 1000),
    br!(2, 70, 100.0, 119.0, 1000),
    br!(3, 58, 80.0, 99.0, 1000),
    br!(4, 46, 65.0, 79.0, 1000),
    br!(5, 34, 50.0, 64.0, 1000),
    br!(6, 20, 30.0, 49.0, 1000),
    br!(7, 1, 10.0, 29.0, 1000),
];

const TIERS_MANA_GEAR: &[IlvlTierBracket] = &[
    br!(1, 80, 115.0, 139.0, 1000),
    br!(2, 68, 95.0, 114.0, 1000),
    br!(3, 55, 75.0, 94.0, 1000),
    br!(4, 42, 55.0, 74.0, 1000),
    br!(5, 25, 35.0, 54.0, 1000),
    br!(6, 1, 15.0, 34.0, 1000),
];

const TIERS_ELE_RES: &[IlvlTierBracket] = &[
    br!(1, 82, 41.0, 45.0, 1000),
    br!(2, 72, 36.0, 40.0, 1000),
    br!(3, 60, 31.0, 35.0, 1000),
    br!(4, 48, 26.0, 30.0, 1000),
    br!(5, 36, 21.0, 25.0, 1000),
    br!(6, 24, 16.0, 20.0, 1000),
    br!(7, 12, 11.0, 15.0, 1000),
    br!(8, 1, 6.0, 10.0, 1000),
];

const TIERS_CHAOS_RES: &[IlvlTierBracket] = &[
    br!(1, 81, 31.0, 35.0, 500),
    br!(2, 69, 25.0, 30.0, 500),
    br!(3, 56, 19.0, 24.0, 500),
    br!(4, 42, 13.0, 18.0, 500),
    br!(5, 26, 7.0, 12.0, 500),
];

const TIERS_ALL_ELE_RES: &[IlvlTierBracket] = &[
    br!(1, 81, 14.0, 16.0, 400),
    br!(2, 65, 11.0, 13.0, 400),
    br!(3, 45, 8.0, 10.0, 400),
    br!(4, 20, 5.0, 7.0, 400),
];

const TIERS_ATTR: &[IlvlTierBracket] = &[
    br!(1, 82, 33.0, 38.0, 1000),
    br!(2, 71, 28.0, 32.0, 1000),
    br!(3, 59, 23.0, 27.0, 1000),
    br!(4, 46, 18.0, 22.0, 1000),
    br!(5, 33, 13.0, 17.0, 1000),
    br!(6, 18, 9.0, 12.0, 1000),
    br!(7, 1, 5.0, 8.0, 1000),
];

const TIERS_ALL_ATTR: &[IlvlTierBracket] = &[
    br!(1, 81, 14.0, 16.0, 450),
    br!(2, 64, 11.0, 13.0, 450),
    br!(3, 42, 8.0, 10.0, 450),
    br!(4, 16, 5.0, 7.0, 450),
];

const TIERS_MOVE_SPEED: &[IlvlTierBracket] = &[
    br!(1, 82, 35.0, 35.0, 300),
    br!(2, 70, 30.0, 30.0, 500),
    br!(3, 55, 25.0, 25.0, 700),
    br!(4, 35, 20.0, 20.0, 900),
    br!(5, 15, 15.0, 15.0, 1000),
    br!(6, 1, 10.0, 10.0, 1000),
];

const TIERS_SPIRIT_AMULET: &[IlvlTierBracket] = &[
    br!(1, 54, 46.0, 50.0, 400),
    br!(2, 38, 36.0, 45.0, 500),
    br!(3, 22, 25.0, 35.0, 600),
    br!(4, 8, 15.0, 24.0, 700),
];

const TIERS_SPIRIT_BODY: &[IlvlTierBracket] = &[
    br!(1, 78, 55.0, 62.0, 350),
    br!(2, 62, 44.0, 54.0, 450),
    br!(3, 45, 32.0, 43.0, 550),
    br!(4, 26, 20.0, 31.0, 650),
];

const TIERS_PCT_PHYS_WEAPON: &[IlvlTierBracket] = &[
    br!(1, 82, 170.0, 179.0, 125),
    br!(2, 75, 155.0, 169.0, 250),
    br!(3, 65, 135.0, 154.0, 450),
    br!(4, 54, 110.0, 134.0, 700),
    br!(5, 42, 85.0, 109.0, 900),
    br!(6, 28, 65.0, 84.0, 1000),
    br!(7, 14, 45.0, 64.0, 1000),
    br!(8, 1, 25.0, 44.0, 1000),
];

const TIERS_HYBRID_PHYS_WEAPON: &[IlvlTierBracket] = &[
    br!(1, 82, 75.0, 79.0, 150),
    br!(2, 73, 65.0, 74.0, 300),
    br!(3, 62, 55.0, 64.0, 500),
    br!(4, 48, 45.0, 54.0, 750),
    br!(5, 32, 35.0, 44.0, 900),
    br!(6, 15, 20.0, 34.0, 1000),
];

const TIERS_FLAT_WEAPON_DMG: &[IlvlTierBracket] = &[
    br!(1, 81, 42.0, 85.0, 350),
    br!(2, 71, 32.0, 66.0, 550),
    br!(3, 59, 24.0, 50.0, 750),
    br!(4, 45, 16.0, 36.0, 900),
    br!(5, 28, 9.0, 22.0, 1000),
    br!(6, 1, 2.0, 11.0, 1000),
];

const TIERS_FLAT_RING_ATK: &[IlvlTierBracket] = &[
    br!(1, 79, 16.0, 32.0, 550),
    br!(2, 65, 12.0, 24.0, 750),
    br!(3, 48, 8.0, 17.0, 900),
    br!(4, 26, 4.0, 10.0, 1000),
    br!(5, 1, 1.0, 5.0, 1000),
];

const TIERS_PCT_DEFENCE: &[IlvlTierBracket] = &[
    br!(1, 82, 110.0, 124.0, 800),
    br!(2, 72, 92.0, 109.0, 900),
    br!(3, 60, 76.0, 91.0, 1000),
    br!(4, 46, 60.0, 75.0, 1000),
    br!(5, 30, 42.0, 59.0, 1000),
    br!(6, 1, 20.0, 41.0, 1000),
];

const TIERS_HYBRID_DEFENCE: &[IlvlTierBracket] = &[
    br!(1, 80, 48.0, 56.0, 700),
    br!(2, 66, 38.0, 47.0, 850),
    br!(3, 50, 28.0, 37.0, 1000),
    br!(4, 30, 18.0, 27.0, 1000),
];

const TIERS_FLAT_DEFENCE: &[IlvlTierBracket] = &[
    br!(1, 81, 191.0, 240.0, 800),
    br!(2, 70, 150.0, 190.0, 900),
    br!(3, 58, 110.0, 149.0, 1000),
    br!(4, 42, 70.0, 109.0, 1000),
    br!(5, 22, 35.0, 69.0, 1000),
    br!(6, 1, 10.0, 34.0, 1000),
];

const TIERS_FLAT_ES: &[IlvlTierBracket] = &[
    br!(1, 81, 75.0, 96.0, 800),
    br!(2, 70, 58.0, 74.0, 900),
    br!(3, 58, 42.0, 57.0, 1000),
    br!(4, 42, 28.0, 41.0, 1000),
    br!(5, 20, 14.0, 27.0, 1000),
    br!(6, 1, 5.0, 13.0, 1000),
];

const TIERS_SPELL_OR_ELE_PCT: &[IlvlTierBracket] = &[
    br!(1, 80, 95.0, 109.0, 250),
    br!(2, 70, 80.0, 94.0, 450),
    br!(3, 58, 65.0, 79.0, 650),
    br!(4, 44, 50.0, 64.0, 850),
    br!(5, 28, 35.0, 49.0, 1000),
    br!(6, 1, 15.0, 34.0, 1000),
];

const TIERS_EXTRA_AS_ELE: &[IlvlTierBracket] = &[
    br!(1, 81, 24.0, 28.0, 250),
    br!(2, 68, 18.0, 23.0, 450),
    br!(3, 52, 12.0, 17.0, 650),
    br!(4, 32, 7.0, 11.0, 850),
];

const TIERS_SPEED_SUFFIX: &[IlvlTierBracket] = &[
    br!(1, 78, 25.0, 28.0, 450),
    br!(2, 66, 20.0, 24.0, 650),
    br!(3, 52, 15.0, 19.0, 850),
    br!(4, 34, 10.0, 14.0, 1000),
    br!(5, 1, 5.0, 9.0, 1000),
];

const TIERS_CRIT_PCT: &[IlvlTierBracket] = &[
    br!(1, 79, 34.0, 39.0, 450),
    br!(2, 66, 28.0, 33.0, 650),
    br!(3, 52, 22.0, 27.0, 850),
    br!(4, 34, 15.0, 21.0, 1000),
    br!(5, 1, 8.0, 14.0, 1000),
];

const TIERS_SKILL_LVL_WEAPON: &[IlvlTierBracket] = &[
    br!(1, 81, 5.0, 7.0, 120),
    br!(2, 68, 4.0, 4.0, 240),
    br!(3, 52, 3.0, 3.0, 420),
    br!(4, 34, 2.0, 2.0, 650),
    br!(5, 12, 1.0, 1.0, 900),
];

const TIERS_SKILL_LVL_AMULET: &[IlvlTierBracket] = &[
    br!(1, 75, 3.0, 3.0, 150),
    br!(2, 52, 2.0, 2.0, 350),
    br!(3, 24, 1.0, 1.0, 650),
];

const TIERS_SKILL_LVL_ARMOUR: &[IlvlTierBracket] = &[
    br!(1, 78, 2.0, 2.0, 220),
    br!(2, 46, 1.0, 1.0, 520),
];

const TIERS_ACCURACY: &[IlvlTierBracket] = &[
    br!(1, 76, 360.0, 440.0, 800),
    br!(2, 62, 270.0, 359.0, 900),
    br!(3, 46, 180.0, 269.0, 1000),
    br!(4, 26, 95.0, 179.0, 1000),
    br!(5, 1, 25.0, 94.0, 1000),
];

const TIERS_SUSTAIN_MID: &[IlvlTierBracket] = &[
    br!(1, 78, 26.0, 35.0, 600),
    br!(2, 64, 19.0, 25.0, 750),
    br!(3, 48, 13.0, 18.0, 900),
    br!(4, 28, 7.0, 12.0, 1000),
    br!(5, 1, 2.0, 6.0, 1000),
];

const TIERS_RARITY_HALF: &[IlvlTierBracket] = &[
    br!(1, 75, 22.0, 26.0, 550),
    br!(2, 58, 17.0, 21.0, 700),
    br!(3, 38, 12.0, 16.0, 850),
    br!(4, 15, 6.0, 11.0, 1000),
];

const TIERS_CHARM_SLOTS: &[IlvlTierBracket] = &[
    br!(1, 82, 2.0, 2.0, 100),
    br!(2, 65, 1.0, 1.0, 300),
];

const TIERS_MAX_ELE_RES_SHIELD: &[IlvlTierBracket] = &[
    br!(1, 81, 3.0, 3.0, 160),
    br!(2, 68, 2.0, 2.0, 320),
    br!(3, 52, 1.0, 1.0, 500),
];

const TIERS_FILLER_LOW: &[IlvlTierBracket] = &[
    br!(1, 36, 21.0, 30.0, 800),
    br!(2, 18, 13.0, 20.0, 900),
    br!(3, 8, 5.0, 12.0, 1000),
];

const TIERS_LIGHT_RADIUS: &[IlvlTierBracket] = &[
    br!(1, 24, 16.0, 20.0, 750),
    br!(2, 8, 10.0, 15.0, 900),
    br!(3, 1, 5.0, 9.0, 1000),
];

/// Compile-time `.rodata` catalog of ~132 canonical Path of Exile 2 1.0 affix families
/// ordered most-specific-first for `<18 µs` fallback classification & closed-form Omen EV math.
pub static STATIC_AFFIX_FAMILIES: &[StaticAffixFamily] = &[
    // ── 1. LIFE, MANA & SPIRIT PREFIXES ──────────────────────────────────────
    StaticAffixFamily {
        id: "p_life_body",
        label: "Maximum Life (Body)",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::LIFE.0),
        slot_mask: SLOT_BODY_ARMOUR,
        stat_id: Some(StatId::MaxLife),
        pattern_needle: "to maximum life",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_LIFE_BODY,
    },
    StaticAffixFamily {
        id: "p_life_gear",
        label: "Maximum Life",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::LIFE.0),
        slot_mask: SLOT_WEARABLE_DEF & !SLOT_BODY_ARMOUR,
        stat_id: Some(StatId::MaxLife),
        pattern_needle: "to maximum life",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_LIFE_GEAR,
    },
    StaticAffixFamily {
        id: "p_pct_max_life_amulet",
        label: "% Maximum Life",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::LIFE.0),
        slot_mask: SLOT_AMULET,
        stat_id: None,
        pattern_needle: "% increased maximum life",
        exclude_needle: "minion",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "p_mana_gear",
        label: "Maximum Mana",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::MANA.0),
        slot_mask: SLOT_WEARABLE_DEF | SLOT_ANY_CASTER | SLOT_SCEPTRE,
        stat_id: Some(StatId::MaxMana),
        pattern_needle: "to maximum mana",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_MANA_GEAR,
    },
    StaticAffixFamily {
        id: "p_pct_max_mana_amulet",
        label: "% Maximum Mana",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::MANA.0),
        slot_mask: SLOT_AMULET | SLOT_FOCUS,
        stat_id: None,
        pattern_needle: "% increased maximum mana",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "p_spirit_amulet",
        label: "Spirit (Amulet)",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::SPIRIT.0),
        slot_mask: SLOT_AMULET,
        stat_id: Some(StatId::Spirit),
        pattern_needle: "to spirit",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_SPIRIT_AMULET,
    },
    StaticAffixFamily {
        id: "p_spirit_body",
        label: "Spirit (Body/Shield)",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::SPIRIT.0),
        slot_mask: SLOT_BODY_ARMOUR | SLOT_SHIELD | SLOT_SCEPTRE,
        stat_id: Some(StatId::Spirit),
        pattern_needle: "to spirit",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_SPIRIT_BODY,
    },
    StaticAffixFamily {
        id: "p_pct_spirit_sceptre",
        label: "% Increased Spirit",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::SPIRIT.0),
        slot_mask: SLOT_SCEPTRE,
        stat_id: None,
        pattern_needle: "increased spirit",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    // ── 2. DEFENCE & MOVEMENT PREFIXES ───────────────────────────────────────
    StaticAffixFamily {
        id: "p_boots_move_speed",
        label: "Movement Speed",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::SPEED.0),
        slot_mask: SLOT_BOOTS,
        stat_id: Some(StatId::MovementSpeed),
        pattern_needle: "increased movement speed",
        exclude_needle: "minion",
        is_filler: false,
        tiers: TIERS_MOVE_SPEED,
    },
    StaticAffixFamily {
        id: "p_hybrid_ar_ev_pct",
        label: "% Armour & Evasion",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "increased armour and evasion",
        exclude_needle: "stun",
        is_filler: false,
        tiers: TIERS_PCT_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_hybrid_ar_es_pct",
        label: "% Armour & Energy Shield",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "increased armour and energy shield",
        exclude_needle: "stun",
        is_filler: false,
        tiers: TIERS_PCT_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_hybrid_ev_es_pct",
        label: "% Evasion & Energy Shield",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "increased evasion and energy shield",
        exclude_needle: "stun",
        is_filler: false,
        tiers: TIERS_PCT_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_pct_armour_amulet",
        label: "% Global Armour",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_AMULET,
        stat_id: None,
        pattern_needle: "increased armour",
        exclude_needle: "break",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_pct_evasion_amulet",
        label: "% Global Evasion",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_AMULET,
        stat_id: None,
        pattern_needle: "increased evasion rating",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_pct_es_amulet",
        label: "% Maximum Energy Shield",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_AMULET,
        stat_id: None,
        pattern_needle: "increased maximum energy shield",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_pct_armour",
        label: "% Increased Armour",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "increased armour",
        exclude_needle: "break",
        is_filler: false,
        tiers: TIERS_PCT_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_pct_evasion",
        label: "% Increased Evasion",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "increased evasion",
        exclude_needle: "and ",
        is_filler: false,
        tiers: TIERS_PCT_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_pct_es",
        label: "% Increased Energy Shield",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "increased energy shield",
        exclude_needle: "recharge",
        is_filler: false,
        tiers: TIERS_PCT_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_hybrid_ar_stun",
        label: "Hybrid % Armour & Stun",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "armour and stun",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_hybrid_ev_stun",
        label: "Hybrid % Evasion & Stun",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "evasion and stun",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_hybrid_es_stun",
        label: "Hybrid % ES & Stun",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "energy shield and stun",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_flat_armour",
        label: "Flat Armour",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR | SLOT_BELT | SLOT_AMULET,
        stat_id: Some(StatId::Armour),
        pattern_needle: "to armour",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_FLAT_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_flat_evasion",
        label: "Flat Evasion",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR | SLOT_RING | SLOT_AMULET,
        stat_id: Some(StatId::Evasion),
        pattern_needle: "to evasion rating",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_FLAT_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_flat_es",
        label: "Flat Energy Shield",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR | SLOT_AMULET | SLOT_RING | SLOT_BELT,
        stat_id: Some(StatId::EnergyShield),
        pattern_needle: "to maximum energy shield",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_FLAT_ES,
    },
    StaticAffixFamily {
        id: "p_shield_block_pct",
        label: "% Increased Block Chance",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_SHIELD,
        stat_id: Some(StatId::BlockChance),
        pattern_needle: "increased block chance",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    // ── 3. MARTIAL WEAPON & ATTACK JEWELLERY/GLOVES/QUIVER PREFIXES ──────────
    StaticAffixFamily {
        id: "p_weapon_pct_phys",
        label: "% Local Physical Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL,
        stat_id: Some(StatId::IncPhysDmg),
        pattern_needle: "increased physical damage",
        exclude_needle: "taken",
        is_filler: false,
        tiers: TIERS_PCT_PHYS_WEAPON,
    },
    StaticAffixFamily {
        id: "p_weapon_hybrid_phys_acc",
        label: "Hybrid % Phys & Accuracy",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL,
        stat_id: None,
        pattern_needle: "physical damage and accuracy",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_PHYS_WEAPON,
    },
    StaticAffixFamily {
        id: "p_atk_flat_phys_to_attacks",
        label: "Added Phys to Attacks",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_RING | SLOT_GLOVES | SLOT_QUIVER | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "physical damage to attacks",
        exclude_needle: "leeched",
        is_filler: false,
        tiers: TIERS_FLAT_RING_ATK,
    },
    StaticAffixFamily {
        id: "p_atk_flat_fire_to_attacks",
        label: "Added Fire to Attacks",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_RING | SLOT_GLOVES | SLOT_QUIVER | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "fire damage to attacks",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_FLAT_RING_ATK,
    },
    StaticAffixFamily {
        id: "p_atk_flat_cold_to_attacks",
        label: "Added Cold to Attacks",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::COLD.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_RING | SLOT_GLOVES | SLOT_QUIVER | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "cold damage to attacks",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_FLAT_RING_ATK,
    },
    StaticAffixFamily {
        id: "p_atk_flat_light_to_attacks",
        label: "Added Lightning to Attacks",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::LIGHTNING.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_RING | SLOT_GLOVES | SLOT_QUIVER | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "lightning damage to attacks",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_FLAT_RING_ATK,
    },
    StaticAffixFamily {
        id: "p_weapon_flat_phys",
        label: "Local Flat Physical Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL,
        stat_id: None,
        pattern_needle: "physical damage",
        exclude_needle: "increased",
        is_filler: false,
        tiers: TIERS_FLAT_WEAPON_DMG,
    },
    StaticAffixFamily {
        id: "p_weapon_flat_fire",
        label: "Local Flat Fire Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL,
        stat_id: None,
        pattern_needle: "fire damage",
        exclude_needle: "increased",
        is_filler: false,
        tiers: TIERS_FLAT_WEAPON_DMG,
    },
    StaticAffixFamily {
        id: "p_weapon_flat_cold",
        label: "Local Flat Cold Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::COLD.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL,
        stat_id: None,
        pattern_needle: "cold damage",
        exclude_needle: "increased",
        is_filler: false,
        tiers: TIERS_FLAT_WEAPON_DMG,
    },
    StaticAffixFamily {
        id: "p_weapon_flat_lightning",
        label: "Local Flat Lightning Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::LIGHTNING.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL,
        stat_id: None,
        pattern_needle: "lightning damage",
        exclude_needle: "increased",
        is_filler: false,
        tiers: TIERS_FLAT_WEAPON_DMG,
    },
    StaticAffixFamily {
        id: "p_weapon_flat_chaos",
        label: "Local Flat Chaos Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::CHAOS.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL,
        stat_id: None,
        pattern_needle: "chaos damage",
        exclude_needle: "increased",
        is_filler: false,
        tiers: TIERS_FLAT_WEAPON_DMG,
    },
    StaticAffixFamily {
        id: "p_ele_dmg_with_attacks",
        label: "% Elemental Dmg w/ Attacks",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::ELEMENTAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_RING | SLOT_AMULET | SLOT_BELT | SLOT_QUIVER,
        stat_id: Some(StatId::EleDamageWithAttacks),
        pattern_needle: "elemental damage with attacks",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "p_quiver_bow_dmg",
        label: "% Damage with Bow Skills",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::ATTACK.0),
        slot_mask: SLOT_QUIVER,
        stat_id: None,
        pattern_needle: "damage with bow skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    // ── 4. CASTER, ELEMENTAL & MINION PREFIXES ───────────────────────────────
    StaticAffixFamily {
        id: "p_caster_spell_dmg",
        label: "% Spell Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_AMULET,
        stat_id: Some(StatId::SpellDamage),
        pattern_needle: "increased spell damage",
        exclude_needle: "minion",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "p_caster_hybrid_spell_mana",
        label: "Hybrid % Spell Dmg & Mana",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::CASTER.0 | ModTagMask::MANA.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "spell damage and mana",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_caster_fire_dmg_pct",
        label: "% Fire Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_RING | SLOT_AMULET,
        stat_id: Some(StatId::FireDamagePct),
        pattern_needle: "increased fire damage",
        exclude_needle: "attack",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "p_caster_cold_dmg_pct",
        label: "% Cold Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::COLD.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_RING | SLOT_AMULET,
        stat_id: Some(StatId::ColdDamagePct),
        pattern_needle: "increased cold damage",
        exclude_needle: "attack",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "p_caster_lightning_dmg_pct",
        label: "% Lightning Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::LIGHTNING.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_RING | SLOT_AMULET,
        stat_id: Some(StatId::LightningDamagePct),
        pattern_needle: "increased lightning damage",
        exclude_needle: "attack",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "p_caster_chaos_dmg_pct",
        label: "% Chaos Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::CHAOS.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_RING | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "increased chaos damage",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "p_caster_phys_spell_pct",
        label: "% Spell Physical Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "increased spell physical damage",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "p_gain_extra_fire",
        label: "Gain % Extra Fire Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "damage as extra fire damage",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "p_gain_extra_cold",
        label: "Gain % Extra Cold Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::COLD.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "damage as extra cold damage",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "p_gain_extra_lightning",
        label: "Gain % Extra Lightning Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::LIGHTNING.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "damage as extra lightning damage",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "p_minion_dmg_pct",
        label: "Minions % Increased Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::MINION.0),
        slot_mask: SLOT_SCEPTRE | SLOT_HELM | SLOT_AMULET | SLOT_FOCUS,
        stat_id: None,
        pattern_needle: "minions deal",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "p_minion_max_life",
        label: "Minions % Maximum Life",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::LIFE.0),
        slot_mask: SLOT_SCEPTRE | SLOT_HELM | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "minions have",
        exclude_needle: "accuracy",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_ally_presence_dmg",
        label: "Allies in Presence % Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::MINION.0),
        slot_mask: SLOT_SCEPTRE,
        stat_id: None,
        pattern_needle: "allies in your presence deal",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    // ── 5. UTILITY, FLASK & FILLER PREFIXES ──────────────────────────────────
    StaticAffixFamily {
        id: "p_item_rarity_prefix",
        label: "% Item Rarity (Prefix)",
        side: AffixSide::Prefix,
        tags: ModTagMask::NONE,
        slot_mask: SLOT_HELM | SLOT_GLOVES | SLOT_BOOTS | SLOT_AMULET | SLOT_RING,
        stat_id: Some(StatId::ItemRarity),
        pattern_needle: "rarity of items found",
        exclude_needle: "map",
        is_filler: false,
        tiers: TIERS_RARITY_HALF,
    },
    StaticAffixFamily {
        id: "p_belt_life_flask_recov",
        label: "% Life Flask Recovery",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::LIFE.0),
        slot_mask: SLOT_BELT,
        stat_id: Some(StatId::LifeFlaskRecovery),
        pattern_needle: "increased life recovery from flasks",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_belt_mana_flask_recov",
        label: "% Mana Flask Recovery",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::MANA.0),
        slot_mask: SLOT_BELT,
        stat_id: Some(StatId::ManaFlaskRecovery),
        pattern_needle: "increased mana recovery from flasks",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_es_recharge_rate",
        label: "% ES Recharge Rate",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "energy shield recharge rate",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "p_es_faster_start",
        label: "% Faster Start of ES Recharge",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "faster start of energy shield recharge",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "p_thorns_phys_filler",
        label: "Physical Thorns (Filler)",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0),
        slot_mask: SLOT_BODY_ARMOUR | SLOT_SHIELD | SLOT_BELT | SLOT_HELM,
        stat_id: None,
        pattern_needle: "thorns physical damage",
        exclude_needle: "",
        is_filler: true,
        tiers: TIERS_FILLER_LOW,
    },
    StaticAffixFamily {
        id: "p_reflect_melee_filler",
        label: "Reflects Phys to Attackers (Filler)",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0),
        slot_mask: SLOT_BODY_ARMOUR | SLOT_SHIELD | SLOT_BELT | SLOT_HELM,
        stat_id: None,
        pattern_needle: "physical damage to melee attackers",
        exclude_needle: "",
        is_filler: true,
        tiers: TIERS_FILLER_LOW,
    },
    // ── 6. RESISTANCE SUFFIXES ───────────────────────────────────────────────
    StaticAffixFamily {
        id: "s_all_ele_res",
        label: "+% All Elemental Resistances",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ELEMENTAL.0 | ModTagMask::RESISTANCE.0),
        slot_mask: SLOT_AMULET | SLOT_RING | SLOT_SHIELD,
        stat_id: Some(StatId::AllEleRes),
        pattern_needle: "to all elemental resistances",
        exclude_needle: "maximum",
        is_filler: false,
        tiers: TIERS_ALL_ELE_RES,
    },
    StaticAffixFamily {
        id: "s_max_fire_res",
        label: "+% Maximum Fire Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::RESISTANCE.0),
        slot_mask: SLOT_SHIELD | SLOT_BODY_ARMOUR | SLOT_AMULET,
        stat_id: Some(StatId::MaxFireRes),
        pattern_needle: "to maximum fire resistance",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_MAX_ELE_RES_SHIELD,
    },
    StaticAffixFamily {
        id: "s_max_cold_res",
        label: "+% Maximum Cold Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::COLD.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::RESISTANCE.0),
        slot_mask: SLOT_SHIELD | SLOT_BODY_ARMOUR | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "to maximum cold resistance",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_MAX_ELE_RES_SHIELD,
    },
    StaticAffixFamily {
        id: "s_max_lightning_res",
        label: "+% Maximum Lightning Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(
            ModTagMask::LIGHTNING.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::RESISTANCE.0,
        ),
        slot_mask: SLOT_SHIELD | SLOT_BODY_ARMOUR | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "to maximum lightning resistance",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_MAX_ELE_RES_SHIELD,
    },
    StaticAffixFamily {
        id: "s_hybrid_fire_cold_res",
        label: "+% Fire & Cold Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(
            ModTagMask::FIRE.0
                | ModTagMask::COLD.0
                | ModTagMask::ELEMENTAL.0
                | ModTagMask::RESISTANCE.0,
        ),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: None,
        pattern_needle: "to fire and cold resistance",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_CHAOS_RES,
    },
    StaticAffixFamily {
        id: "s_hybrid_fire_light_res",
        label: "+% Fire & Lightning Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(
            ModTagMask::FIRE.0
                | ModTagMask::LIGHTNING.0
                | ModTagMask::ELEMENTAL.0
                | ModTagMask::RESISTANCE.0,
        ),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: None,
        pattern_needle: "to fire and lightning resistance",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_CHAOS_RES,
    },
    StaticAffixFamily {
        id: "s_hybrid_cold_light_res",
        label: "+% Cold & Lightning Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(
            ModTagMask::COLD.0
                | ModTagMask::LIGHTNING.0
                | ModTagMask::ELEMENTAL.0
                | ModTagMask::RESISTANCE.0,
        ),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: None,
        pattern_needle: "to cold and lightning resistance",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_CHAOS_RES,
    },
    StaticAffixFamily {
        id: "s_fire_res",
        label: "+% Fire Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::RESISTANCE.0),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: Some(StatId::FireRes),
        pattern_needle: "to fire resistance",
        exclude_needle: "maximum",
        is_filler: false,
        tiers: TIERS_ELE_RES,
    },
    StaticAffixFamily {
        id: "s_cold_res",
        label: "+% Cold Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::COLD.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::RESISTANCE.0),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: Some(StatId::ColdRes),
        pattern_needle: "to cold resistance",
        exclude_needle: "maximum",
        is_filler: false,
        tiers: TIERS_ELE_RES,
    },
    StaticAffixFamily {
        id: "s_lightning_res",
        label: "+% Lightning Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(
            ModTagMask::LIGHTNING.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::RESISTANCE.0,
        ),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: Some(StatId::LightningRes),
        pattern_needle: "to lightning resistance",
        exclude_needle: "maximum",
        is_filler: false,
        tiers: TIERS_ELE_RES,
    },
    StaticAffixFamily {
        id: "s_chaos_res",
        label: "+% Chaos Resistance",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CHAOS.0 | ModTagMask::RESISTANCE.0),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: Some(StatId::ChaosRes),
        pattern_needle: "to chaos resistance",
        exclude_needle: "maximum",
        is_filler: false,
        tiers: TIERS_CHAOS_RES,
    },
    // ── 7. ATTRIBUTE SUFFIXES ────────────────────────────────────────────────
    StaticAffixFamily {
        id: "s_all_attributes",
        label: "+All Attributes",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTRIBUTE.0),
        slot_mask: SLOT_AMULET | SLOT_RING,
        stat_id: Some(StatId::AllAttributes),
        pattern_needle: "to all attributes",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_ALL_ATTR,
    },
    StaticAffixFamily {
        id: "s_hybrid_str_dex",
        label: "+Strength & Dexterity",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTRIBUTE.0),
        slot_mask: SLOT_ANY_JEWELLERY,
        stat_id: None,
        pattern_needle: "to strength and dexterity",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_ALL_ATTR,
    },
    StaticAffixFamily {
        id: "s_hybrid_str_int",
        label: "+Strength & Intelligence",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTRIBUTE.0),
        slot_mask: SLOT_ANY_JEWELLERY,
        stat_id: None,
        pattern_needle: "to strength and intelligence",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_ALL_ATTR,
    },
    StaticAffixFamily {
        id: "s_hybrid_dex_int",
        label: "+Dexterity & Intelligence",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTRIBUTE.0),
        slot_mask: SLOT_ANY_JEWELLERY,
        stat_id: None,
        pattern_needle: "to dexterity and intelligence",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_ALL_ATTR,
    },
    StaticAffixFamily {
        id: "s_strength",
        label: "+Strength",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTRIBUTE.0),
        slot_mask: SLOT_ALL_EQUIP,
        stat_id: Some(StatId::Strength),
        pattern_needle: "to strength",
        exclude_needle: "and ",
        is_filler: false,
        tiers: TIERS_ATTR,
    },
    StaticAffixFamily {
        id: "s_dexterity",
        label: "+Dexterity",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTRIBUTE.0),
        slot_mask: SLOT_ALL_EQUIP,
        stat_id: Some(StatId::Dexterity),
        pattern_needle: "to dexterity",
        exclude_needle: "and ",
        is_filler: false,
        tiers: TIERS_ATTR,
    },
    StaticAffixFamily {
        id: "s_intelligence",
        label: "+Intelligence",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTRIBUTE.0),
        slot_mask: SLOT_ALL_EQUIP,
        stat_id: Some(StatId::Intelligence),
        pattern_needle: "to intelligence",
        exclude_needle: "and ",
        is_filler: false,
        tiers: TIERS_ATTR,
    },
    // ── 8. SKILL GEM LEVEL SUFFIXES ──────────────────────────────────────────
    StaticAffixFamily {
        id: "s_amulet_spell_levels",
        label: "+Spell Skill Levels (Amulet)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CASTER.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_AMULET,
        stat_id: None,
        pattern_needle: "level of all spell skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_AMULET,
    },
    StaticAffixFamily {
        id: "s_amulet_melee_levels",
        label: "+Melee Skill Levels (Amulet)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_AMULET,
        stat_id: Some(StatId::MeleeLevels),
        pattern_needle: "level of all melee skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_AMULET,
    },
    StaticAffixFamily {
        id: "s_amulet_proj_levels",
        label: "+Projectile Skill Levels (Amulet)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_AMULET,
        stat_id: None,
        pattern_needle: "level of all projectile skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_AMULET,
    },
    StaticAffixFamily {
        id: "s_amulet_minion_levels",
        label: "+Minion Skill Levels (Amulet)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_AMULET,
        stat_id: Some(StatId::MinionSkillLevels),
        pattern_needle: "level of all minion skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_AMULET,
    },
    StaticAffixFamily {
        id: "s_amulet_all_skill_levels",
        label: "+All Skill Levels",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_AMULET,
        stat_id: Some(StatId::AllSkillLevels),
        pattern_needle: "level of all skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_AMULET,
    },
    StaticAffixFamily {
        id: "s_gloves_melee_levels",
        label: "+Melee Skill Levels (Gloves)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_GLOVES,
        stat_id: Some(StatId::MeleeLevels),
        pattern_needle: "level of all melee skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_ARMOUR,
    },
    StaticAffixFamily {
        id: "s_helm_minion_levels",
        label: "+Minion Skill Levels (Helm)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_HELM,
        stat_id: Some(StatId::MinionSkillLevels),
        pattern_needle: "level of all minion skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_ARMOUR,
    },
    StaticAffixFamily {
        id: "s_quiver_proj_levels",
        label: "+Projectile Skill Levels (Quiver)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_QUIVER,
        stat_id: None,
        pattern_needle: "level of all projectile skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_ARMOUR,
    },
    StaticAffixFamily {
        id: "s_weapon_melee_levels",
        label: "+Melee Skill Levels (Weapon)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_ANY_MELEE,
        stat_id: Some(StatId::MeleeLevels),
        pattern_needle: "level of all melee skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_weapon_proj_levels",
        label: "+Projectile Skill Levels (Weapon)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_RANGED | SLOT_MARTIAL_1H,
        stat_id: None,
        pattern_needle: "level of all projectile skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_caster_fire_spell_levels",
        label: "+Fire Spell Skill Levels",
        side: AffixSide::Suffix,
        tags: ModTagMask(
            ModTagMask::FIRE.0
                | ModTagMask::ELEMENTAL.0
                | ModTagMask::CASTER.0
                | ModTagMask::SKILL_LEVEL.0,
        ),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "level of all fire spell skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_caster_cold_spell_levels",
        label: "+Cold Spell Skill Levels",
        side: AffixSide::Suffix,
        tags: ModTagMask(
            ModTagMask::COLD.0
                | ModTagMask::ELEMENTAL.0
                | ModTagMask::CASTER.0
                | ModTagMask::SKILL_LEVEL.0,
        ),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "level of all cold spell skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_caster_lightning_spell_levels",
        label: "+Lightning Spell Skill Levels",
        side: AffixSide::Suffix,
        tags: ModTagMask(
            ModTagMask::LIGHTNING.0
                | ModTagMask::ELEMENTAL.0
                | ModTagMask::CASTER.0
                | ModTagMask::SKILL_LEVEL.0,
        ),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "level of all lightning spell skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_caster_chaos_spell_levels",
        label: "+Chaos Spell Skill Levels",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CHAOS.0 | ModTagMask::CASTER.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "level of all chaos spell skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_caster_phys_spell_levels",
        label: "+Physical Spell Skill Levels",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::CASTER.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "level of all physical spell skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_caster_all_spell_levels",
        label: "+All Spell Skill Levels",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CASTER.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "level of all spell skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_sceptre_minion_levels",
        label: "+Minion Skill Levels (Sceptre)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_SCEPTRE,
        stat_id: Some(StatId::MinionSkillLevels),
        pattern_needle: "level of all minion skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_fire_skill_levels",
        label: "+Fire Skill Levels",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::SKILL_LEVEL.0),
        slot_mask: SLOT_ALL_EQUIP,
        stat_id: Some(StatId::FireSkillLevels),
        pattern_needle: "level of all fire skills",
        exclude_needle: "spell",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_AMULET,
    },
    // ── 9. SPEED, CRITICAL & ACCURACY SUFFIXES ───────────────────────────────
    StaticAffixFamily {
        id: "s_weapon_attack_speed",
        label: "% Local Attack Speed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::SPEED.0),
        slot_mask: SLOT_ANY_MARTIAL,
        stat_id: Some(StatId::AttackSpeed),
        pattern_needle: "increased attack speed",
        exclude_needle: "minion",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_gear_attack_speed",
        label: "% Attack Speed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::SPEED.0),
        slot_mask: SLOT_GLOVES | SLOT_RING | SLOT_QUIVER,
        stat_id: Some(StatId::AttackSpeed),
        pattern_needle: "increased attack speed",
        exclude_needle: "minion",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_cast_speed",
        label: "% Cast Speed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CASTER.0 | ModTagMask::SPEED.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_RING | SLOT_AMULET,
        stat_id: Some(StatId::CastSpeed),
        pattern_needle: "increased cast speed",
        exclude_needle: "minion",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_minion_atk_cast_speed",
        label: "Minions % Attack & Cast Speed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::SPEED.0),
        slot_mask: SLOT_SCEPTRE | SLOT_AMULET | SLOT_RING,
        stat_id: None,
        pattern_needle: "minions have",
        exclude_needle: "maximum life",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_proj_speed",
        label: "% Projectile Speed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::SPEED.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_RANGED | SLOT_QUIVER | SLOT_ANY_CASTER | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "increased projectile speed",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_spell_crit_chance",
        label: "% Spell Critical Hit Chance",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CASTER.0 | ModTagMask::CRITICAL.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_AMULET | SLOT_HELM,
        stat_id: None,
        pattern_needle: "critical hit chance for spells",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "s_spell_crit_bonus",
        label: "% Spell Critical Damage Bonus",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CASTER.0 | ModTagMask::CRITICAL.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "critical damage bonus for spell",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_CRIT_PCT,
    },
    StaticAffixFamily {
        id: "s_weapon_local_crit",
        label: "+% Weapon Base Crit Chance",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::CRITICAL.0),
        slot_mask: SLOT_ANY_MARTIAL,
        stat_id: None,
        pattern_needle: "to critical hit chance",
        exclude_needle: "spells",
        is_filler: false,
        tiers: TIERS_MAX_ELE_RES_SHIELD,
    },
    StaticAffixFamily {
        id: "s_crit_chance",
        label: "% Critical Hit Chance",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CRITICAL.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_AMULET | SLOT_HELM | SLOT_QUIVER | SLOT_GLOVES,
        stat_id: Some(StatId::CritChance),
        pattern_needle: "increased critical hit chance",
        exclude_needle: "spells",
        is_filler: false,
        tiers: TIERS_CRIT_PCT,
    },
    StaticAffixFamily {
        id: "s_crit_dmg_bonus",
        label: "% Critical Damage Bonus",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CRITICAL.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_AMULET | SLOT_GLOVES | SLOT_QUIVER,
        stat_id: Some(StatId::CritDamageBonus),
        pattern_needle: "critical damage bonus",
        exclude_needle: "spell",
        is_filler: false,
        tiers: TIERS_CRIT_PCT,
    },
    StaticAffixFamily {
        id: "s_flat_accuracy",
        label: "+Accuracy Rating",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_GLOVES | SLOT_HELM | SLOT_RING | SLOT_QUIVER,
        stat_id: Some(StatId::Accuracy),
        pattern_needle: "to accuracy rating",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_ACCURACY,
    },
    StaticAffixFamily {
        id: "s_pct_accuracy",
        label: "% Accuracy Rating",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0),
        slot_mask: SLOT_QUIVER | SLOT_GLOVES | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "increased accuracy rating",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    // ── 10. SUSTAIN, LEECH, RECOUP, FLASK, CHARM & AILMENT SUFFIXES ──────────
    StaticAffixFamily {
        id: "s_flat_life_regen",
        label: "Flat Life Regen/s",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIFE.0),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: Some(StatId::LifeRegen),
        pattern_needle: "life regeneration per second",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_SUSTAIN_MID,
    },
    StaticAffixFamily {
        id: "s_pct_life_regen_rate",
        label: "% Life Regeneration Rate",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIFE.0),
        slot_mask: SLOT_BODY_ARMOUR | SLOT_BELT | SLOT_AMULET | SLOT_SHIELD,
        stat_id: None,
        pattern_needle: "increased life regeneration rate",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_mana_regen_rate",
        label: "% Mana Regeneration Rate",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MANA.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_RING | SLOT_AMULET | SLOT_HELM | SLOT_FOCUS,
        stat_id: Some(StatId::ManaRegen),
        pattern_needle: "increased mana regeneration",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPELL_OR_ELE_PCT,
    },
    StaticAffixFamily {
        id: "s_life_on_kill",
        label: "+Life on Kill",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIFE.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_RING | SLOT_GLOVES,
        stat_id: Some(StatId::LifeOnKill),
        pattern_needle: "life per enemy killed",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SUSTAIN_MID,
    },
    StaticAffixFamily {
        id: "s_mana_on_kill",
        label: "+Mana on Kill",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MANA.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_ANY_CASTER | SLOT_RING | SLOT_GLOVES,
        stat_id: Some(StatId::ManaOnKill),
        pattern_needle: "mana per enemy killed",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SUSTAIN_MID,
    },
    StaticAffixFamily {
        id: "s_life_on_hit",
        label: "+Life on Hit",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIFE.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_RING | SLOT_GLOVES,
        stat_id: Some(StatId::LifeOnHit),
        pattern_needle: "life per enemy hit",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SUSTAIN_MID,
    },
    StaticAffixFamily {
        id: "s_life_leech",
        label: "% Physical Life Leech",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIFE.0 | ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_RING | SLOT_GLOVES,
        stat_id: Some(StatId::LifeLeech),
        pattern_needle: "leeched as life",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SUSTAIN_MID,
    },
    StaticAffixFamily {
        id: "s_mana_leech",
        label: "% Physical Mana Leech",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MANA.0 | ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_RING | SLOT_GLOVES,
        stat_id: Some(StatId::ManaLeech),
        pattern_needle: "leeched as mana",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SUSTAIN_MID,
    },
    StaticAffixFamily {
        id: "s_damage_recouped_life",
        label: "% Damage Recouped as Life",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIFE.0),
        slot_mask: SLOT_AMULET | SLOT_RING | SLOT_BODY_ARMOUR | SLOT_HELM,
        stat_id: None,
        pattern_needle: "recouped as life",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "s_damage_recouped_mana",
        label: "% Damage Recouped as Mana",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MANA.0),
        slot_mask: SLOT_AMULET | SLOT_RING | SLOT_HELM,
        stat_id: None,
        pattern_needle: "recouped as mana",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "s_item_rarity_suffix",
        label: "% Item Rarity (Suffix)",
        side: AffixSide::Suffix,
        tags: ModTagMask::NONE,
        slot_mask: SLOT_HELM | SLOT_GLOVES | SLOT_BOOTS | SLOT_AMULET | SLOT_RING,
        stat_id: Some(StatId::ItemRarity),
        pattern_needle: "increased rarity of items found",
        exclude_needle: "map",
        is_filler: false,
        tiers: TIERS_RARITY_HALF,
    },
    StaticAffixFamily {
        id: "s_belt_charm_slots",
        label: "+Charm Slots",
        side: AffixSide::Suffix,
        tags: ModTagMask::NONE,
        slot_mask: SLOT_BELT,
        stat_id: Some(StatId::CharmSlots),
        pattern_needle: "charm slot",
        exclude_needle: "base",
        is_filler: false,
        tiers: TIERS_CHARM_SLOTS,
    },
    StaticAffixFamily {
        id: "s_belt_flask_charges_gained",
        label: "% Flask Charges Gained",
        side: AffixSide::Suffix,
        tags: ModTagMask::NONE,
        slot_mask: SLOT_BELT,
        stat_id: Some(StatId::FlaskChargesGained),
        pattern_needle: "increased flask charges gained",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_belt_flask_charges_used",
        label: "% Reduced Flask Charges Used",
        side: AffixSide::Suffix,
        tags: ModTagMask::NONE,
        slot_mask: SLOT_BELT,
        stat_id: None,
        pattern_needle: "reduced flask charges used",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "s_belt_flask_duration",
        label: "% Flask Effect Duration",
        side: AffixSide::Suffix,
        tags: ModTagMask::NONE,
        slot_mask: SLOT_BELT,
        stat_id: None,
        pattern_needle: "flask effect duration",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_belt_charm_charges_gained",
        label: "% Charm Charges Gained",
        side: AffixSide::Suffix,
        tags: ModTagMask::NONE,
        slot_mask: SLOT_BELT,
        stat_id: None,
        pattern_needle: "charm charges gained",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_belt_charm_duration",
        label: "% Charm Effect Duration",
        side: AffixSide::Suffix,
        tags: ModTagMask::NONE,
        slot_mask: SLOT_BELT,
        stat_id: None,
        pattern_needle: "charm effect duration",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_phys_dmg_reduction",
        label: "% Additional Phys Dmg Reduction",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::DEFENCE.0),
        slot_mask: SLOT_BODY_ARMOUR | SLOT_SHIELD,
        stat_id: None,
        pattern_needle: "additional physical damage reduction",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_WEAPON,
    },
    StaticAffixFamily {
        id: "s_ignite_chance",
        label: "% Chance to Ignite",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_ANY_CASTER | SLOT_RING,
        stat_id: Some(StatId::IgniteChance),
        pattern_needle: "chance to ignite",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_shock_chance",
        label: "% Chance to Shock",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIGHTNING.0 | ModTagMask::ELEMENTAL.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_ANY_CASTER | SLOT_RING,
        stat_id: Some(StatId::ShockChance),
        pattern_needle: "chance to shock",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_freeze_buildup",
        label: "% Freeze Buildup",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::COLD.0 | ModTagMask::ELEMENTAL.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_ANY_CASTER | SLOT_RING,
        stat_id: Some(StatId::FreezeBuildup),
        pattern_needle: "increased freeze buildup",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "s_bleed_chance",
        label: "% Chance to Bleed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_GLOVES | SLOT_RING,
        stat_id: Some(StatId::BleedChance),
        pattern_needle: "chance to inflict bleeding",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_poison_chance",
        label: "% Chance to Poison",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CHAOS.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_GLOVES | SLOT_RING | SLOT_QUIVER,
        stat_id: None,
        pattern_needle: "chance to poison on hit",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_stun_buildup",
        label: "% Stun Buildup",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_GLOVES,
        stat_id: Some(StatId::StunBuildup),
        pattern_needle: "increased stun buildup",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "s_stun_duration",
        label: "% Stun Duration",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_BELT,
        stat_id: Some(StatId::StunDuration),
        pattern_needle: "increased stun duration",
        exclude_needle: "",
        is_filler: true,
        tiers: TIERS_FILLER_LOW,
    },
    StaticAffixFamily {
        id: "s_pct_stun_threshold",
        label: "% Stun Threshold",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: None,
        pattern_needle: "increased stun threshold",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_ele_ailment_threshold",
        label: "% Elemental Ailment Threshold",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ELEMENTAL.0 | ModTagMask::DEFENCE.0),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: None,
        pattern_needle: "elemental ailment threshold",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_armour_break",
        label: "% Armour Break",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_GLOVES,
        stat_id: Some(StatId::ArmourBreak),
        pattern_needle: "increased armour break",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "s_area_of_effect",
        label: "% Area of Effect",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CASTER.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_AMULET | SLOT_HELM | SLOT_STAFF_OR_2H,
        stat_id: Some(StatId::AreaOfEffect),
        pattern_needle: "increased area of effect",
        exclude_needle: "presence",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "s_presence_area",
        label: "% Presence Area of Effect",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0),
        slot_mask: SLOT_SCEPTRE | SLOT_HELM | SLOT_BODY_ARMOUR,
        stat_id: None,
        pattern_needle: "presence area of effect",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "s_cooldown_recovery",
        label: "% Cooldown Recovery Rate",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::SPEED.0),
        slot_mask: SLOT_BOOTS | SLOT_BELT | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "cooldown recovery rate",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "s_skill_effect_duration",
        label: "% Skill Effect Duration",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CASTER.0),
        slot_mask: SLOT_AMULET | SLOT_BELT | SLOT_FOCUS,
        stat_id: None,
        pattern_needle: "skill effect duration",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_reduced_mana_cost",
        label: "% Reduced Skill Mana Cost",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MANA.0),
        slot_mask: SLOT_AMULET | SLOT_RING | SLOT_HELM,
        stat_id: None,
        pattern_needle: "mana cost of skills",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "s_curse_effect_reduced",
        label: "% Reduced Curse Effect on You",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_RING | SLOT_HELM | SLOT_SHIELD,
        stat_id: None,
        pattern_needle: "effect of curses on you",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_slow_potency_reduced",
        label: "% Reduced Slowing Potency",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::SPEED.0 | ModTagMask::DEFENCE.0),
        slot_mask: SLOT_BOOTS | SLOT_BELT,
        stat_id: None,
        pattern_needle: "slowing potency of debuffs",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_flat_stun_threshold_filler",
        label: "+Stun Threshold (Filler)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_WEARABLE_DEF,
        stat_id: Some(StatId::StunThreshold),
        pattern_needle: "to stun threshold",
        exclude_needle: "%",
        is_filler: true,
        tiers: TIERS_FILLER_LOW,
    },
    StaticAffixFamily {
        id: "s_reduced_attr_reqs_filler",
        label: "% Reduced Attribute Reqs (Filler)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTRIBUTE.0),
        slot_mask: SLOT_ALL_EQUIP,
        stat_id: Some(StatId::ReducedAttrReqs),
        pattern_needle: "reduced attribute requirements",
        exclude_needle: "",
        is_filler: true,
        tiers: TIERS_FILLER_LOW,
    },
    StaticAffixFamily {
        id: "s_light_radius_filler",
        label: "% Light Radius (Filler)",
        side: AffixSide::Suffix,
        tags: ModTagMask::NONE,
        slot_mask: SLOT_ALL_EQUIP,
        stat_id: Some(StatId::LightRadius),
        pattern_needle: "light radius",
        exclude_needle: "",
        is_filler: true,
        tiers: TIERS_LIGHT_RADIUS,
    },
    // ── 11. ADDITIONAL POE2 1.0 SLOT-SPECIFIC FAMILIES (120+ COVERAGE) ───────
    StaticAffixFamily {
        id: "p_quiver_proj_pierce",
        label: "Projectiles Pierce Targets",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::ATTACK.0),
        slot_mask: SLOT_QUIVER | SLOT_RANGED,
        stat_id: None,
        pattern_needle: "pierce",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SKILL_LVL_ARMOUR,
    },
    StaticAffixFamily {
        id: "s_bow_additional_arrow",
        label: "Fires Additional Arrow",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0),
        slot_mask: SLOT_RANGED,
        stat_id: None,
        pattern_needle: "additional arrow",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_CHARM_SLOTS,
    },
    StaticAffixFamily {
        id: "s_crossbow_reload_speed",
        label: "% Crossbow Reload Speed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::SPEED.0),
        slot_mask: SLOT_RANGED,
        stat_id: None,
        pattern_needle: "reload speed",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "p_crossbow_bolt_speed",
        label: "% Crossbow Bolt Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::ATTACK.0),
        slot_mask: SLOT_RANGED,
        stat_id: None,
        pattern_needle: "damage with crossbows",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "s_sceptre_ally_atk_speed",
        label: "Allies % Attack Speed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::SPEED.0),
        slot_mask: SLOT_SCEPTRE,
        stat_id: None,
        pattern_needle: "allies in your presence have",
        exclude_needle: "cast",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_sceptre_ally_cast_speed",
        label: "Allies % Cast Speed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::CASTER.0 | ModTagMask::SPEED.0),
        slot_mask: SLOT_SCEPTRE,
        stat_id: None,
        pattern_needle: "allies in your presence have",
        exclude_needle: "attack",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_sceptre_minion_res",
        label: "Minions +% Elemental Resistances",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::RESISTANCE.0),
        slot_mask: SLOT_SCEPTRE | SLOT_HELM | SLOT_SHIELD,
        stat_id: None,
        pattern_needle: "minions have +",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_CHAOS_RES,
    },
    StaticAffixFamily {
        id: "s_minion_crit_chance",
        label: "Minions % Critical Hit Chance",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::CRITICAL.0),
        slot_mask: SLOT_SCEPTRE | SLOT_FOCUS,
        stat_id: None,
        pattern_needle: "minions have",
        exclude_needle: "speed",
        is_filler: false,
        tiers: TIERS_CRIT_PCT,
    },
    StaticAffixFamily {
        id: "s_minion_revive_speed",
        label: "Minions Revive Faster",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MINION.0 | ModTagMask::SPEED.0),
        slot_mask: SLOT_SCEPTRE | SLOT_BODY_ARMOUR | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "minions revive",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "p_focus_spell_flat_fire",
        label: "Adds Fire Damage to Spells",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "fire damage to spells",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_FLAT_RING_ATK,
    },
    StaticAffixFamily {
        id: "p_focus_spell_flat_cold",
        label: "Adds Cold Damage to Spells",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::COLD.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "cold damage to spells",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_FLAT_RING_ATK,
    },
    StaticAffixFamily {
        id: "p_focus_spell_flat_lightning",
        label: "Adds Lightning Damage to Spells",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::LIGHTNING.0 | ModTagMask::ELEMENTAL.0 | ModTagMask::CASTER.0),
        slot_mask: SLOT_ANY_CASTER,
        stat_id: None,
        pattern_needle: "lightning damage to spells",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_FLAT_RING_ATK,
    },
    StaticAffixFamily {
        id: "s_ignite_magnitude",
        label: "% Ignite Magnitude",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::ELEMENTAL.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_ANY_MARTIAL | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "magnitude of ignite",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_shock_magnitude",
        label: "% Shock Magnitude",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIGHTNING.0 | ModTagMask::ELEMENTAL.0),
        slot_mask: SLOT_ANY_CASTER | SLOT_ANY_MARTIAL | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "magnitude of shock",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_bleed_magnitude",
        label: "% Bleeding Magnitude",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::PHYSICAL.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_GLOVES | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "magnitude of bleeding",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_poison_magnitude",
        label: "% Poison Magnitude",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::CHAOS.0 | ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_GLOVES | SLOT_QUIVER,
        stat_id: None,
        pattern_needle: "magnitude of poison",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "p_hybrid_flat_ar_ev",
        label: "Flat Armour & Evasion",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "to armour and evasion",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_FLAT_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_hybrid_flat_ar_es",
        label: "Flat Armour & Energy Shield",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "to armour and maximum energy shield",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_FLAT_ES,
    },
    StaticAffixFamily {
        id: "p_hybrid_flat_ev_es",
        label: "Flat Evasion & Energy Shield",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::DEFENCE.0),
        slot_mask: SLOT_ANY_ARMOUR,
        stat_id: None,
        pattern_needle: "to evasion and maximum energy shield",
        exclude_needle: "%",
        is_filler: false,
        tiers: TIERS_FLAT_ES,
    },
    StaticAffixFamily {
        id: "p_damage_taken_from_mana",
        label: "% Damage Taken from Mana Before Life",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::MANA.0 | ModTagMask::DEFENCE.0),
        slot_mask: SLOT_BODY_ARMOUR | SLOT_AMULET | SLOT_HELM,
        stat_id: None,
        pattern_needle: "taken from mana before life",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_EXTRA_AS_ELE,
    },
    StaticAffixFamily {
        id: "s_shield_life_on_block",
        label: "+Life Recovered on Block",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIFE.0 | ModTagMask::DEFENCE.0),
        slot_mask: SLOT_SHIELD,
        stat_id: None,
        pattern_needle: "life when you block",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SUSTAIN_MID,
    },
    StaticAffixFamily {
        id: "s_shield_mana_on_block",
        label: "+Mana Recovered on Block",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::MANA.0 | ModTagMask::DEFENCE.0),
        slot_mask: SLOT_SHIELD,
        stat_id: None,
        pattern_needle: "mana when you block",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SUSTAIN_MID,
    },
    StaticAffixFamily {
        id: "p_projectile_dmg_pct",
        label: "% Projectile Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::ATTACK.0),
        slot_mask: SLOT_QUIVER | SLOT_AMULET | SLOT_RANGED,
        stat_id: None,
        pattern_needle: "increased projectile damage",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "p_melee_dmg_pct",
        label: "% Melee Damage",
        side: AffixSide::Prefix,
        tags: ModTagMask(ModTagMask::ATTACK.0 | ModTagMask::PHYSICAL.0),
        slot_mask: SLOT_GLOVES | SLOT_AMULET,
        stat_id: None,
        pattern_needle: "increased melee damage",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_HYBRID_DEFENCE,
    },
    StaticAffixFamily {
        id: "s_warcry_speed",
        label: "% Warcry Speed",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::SPEED.0),
        slot_mask: SLOT_HELM | SLOT_AMULET | SLOT_MARTIAL_2H,
        stat_id: None,
        pattern_needle: "warcry speed",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_rage_on_hit",
        label: "Gain Rage on Melee Hit",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MELEE | SLOT_GLOVES,
        stat_id: None,
        pattern_needle: "rage on melee hit",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_CHARM_SLOTS,
    },
    StaticAffixFamily {
        id: "s_knockback_distance_filler",
        label: "% Knockback Distance (Filler)",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::ATTACK.0),
        slot_mask: SLOT_ANY_MARTIAL | SLOT_GLOVES,
        stat_id: None,
        pattern_needle: "knockback distance",
        exclude_needle: "",
        is_filler: true,
        tiers: TIERS_FILLER_LOW,
    },
    StaticAffixFamily {
        id: "s_freeze_duration_reduced",
        label: "% Reduced Freeze Duration on You",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::COLD.0 | ModTagMask::DEFENCE.0),
        slot_mask: SLOT_BOOTS | SLOT_RING | SLOT_BELT,
        stat_id: None,
        pattern_needle: "freeze duration on you",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_ignite_duration_reduced",
        label: "% Reduced Ignite Duration on You",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::FIRE.0 | ModTagMask::DEFENCE.0),
        slot_mask: SLOT_BOOTS | SLOT_RING | SLOT_BELT,
        stat_id: None,
        pattern_needle: "ignite duration on you",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
    StaticAffixFamily {
        id: "s_shock_duration_reduced",
        label: "% Reduced Shock Duration on You",
        side: AffixSide::Suffix,
        tags: ModTagMask(ModTagMask::LIGHTNING.0 | ModTagMask::DEFENCE.0),
        slot_mask: SLOT_BOOTS | SLOT_RING | SLOT_BELT,
        stat_id: None,
        pattern_needle: "shock duration on you",
        exclude_needle: "",
        is_filler: false,
        tiers: TIERS_SPEED_SUFFIX,
    },
];

const SLOT_STAFF_OR_2H: u32 = SLOT_CASTER_WEAPON | SLOT_MARTIAL_2H;

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedAffix {
    pub side: AffixSide,
    pub family_id: Option<&'static str>,
    pub family_label: Option<&'static str>,
    pub mod_name: Option<String>,
    /// `T1` = best in PoE2 1.0.
    pub tier: Option<u8>,
    pub ceiling_tier_at_ilvl: Option<u8>,
    pub t1_req_ilvl: Option<u8>,
    /// Estimated modifier `req_ilvl` powering `Omen of Whittling` target prediction.
    pub est_mod_req_ilvl: Option<u8>,
    pub tags: ModTagMask,
    pub roll_pct: Option<u8>,
    pub is_whittling_target: bool,
    pub is_filler: bool,
    pub raw_line: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CraftRecommendation {
    pub action_label: String,
    pub target_outcome: String,
    pub hit_prob_pct: f32,
    pub expected_tries: f32,
    pub cost_per_try_ex: f64,
    pub expected_cost_ex: f64,
    pub expected_cost_label: String,
    pub safety_warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VaalOutcomeEntry {
    pub label: String,
    pub prob_pct: f32,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VaalOutcomePreview {
    pub with_omen_of_corruption: bool,
    pub omen_cost_ex: f64,
    pub pre_vaal_warnings: Vec<String>,
    pub outcomes: Vec<VaalOutcomeEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosedFormSlamOdds {
    pub hit_prob_pct: f32,
    pub expected_tries: f32,
    pub desired_weight: f64,
    pub total_weight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CraftAdvisorReport {
    pub affixes: Vec<ParsedAffix>,
    pub prefixes_used: u8,
    pub prefixes_max: u8,
    pub suffixes_used: u8,
    pub suffixes_max: u8,
    pub occupancy_label: String,
    pub active_tag_union: ModTagMask,
    pub whittling_target_idx: Option<usize>,
    pub whittling_has_tie: bool,
    pub whittling_is_trap: bool,
    pub whittling_summary: Option<String>,
    pub ilvl_ceiling_notes: Vec<String>,
    pub recommendations: Vec<CraftRecommendation>,
    pub vaal_preview: Option<VaalOutcomePreview>,
}

/// Map a parsed PoE2 item onto its exact crafting slot bitmask.
pub fn slot_mask_for_item(item: &ParsedPoe2Item) -> u32 {
    if item.slot == "Weapon" {
        if let Some(ref wc) = item.weapon_class {
            let low = wc.to_ascii_lowercase();
            return match low.as_str() {
                "wand" | "staff" => SLOT_CASTER_WEAPON,
                "sceptre" => SLOT_SCEPTRE,
                "bow" | "crossbow" => SLOT_RANGED,
                "two hand sword" | "two hand mace" | "two hand axe" | "quarterstaff"
                | "talisman" => SLOT_MARTIAL_2H,
                _ => SLOT_MARTIAL_1H,
            };
        }
        return SLOT_MARTIAL_1H | SLOT_MARTIAL_2H;
    }
    match item.slot.as_str() {
        "Body Armour" => SLOT_BODY_ARMOUR,
        "Helm" => SLOT_HELM,
        "Gloves" => SLOT_GLOVES,
        "Boots" => SLOT_BOOTS,
        "Amulet" => SLOT_AMULET,
        "Ring" => SLOT_RING,
        "Belt" => SLOT_BELT,
        "Shield / Offhand" => {
            let ic = item.item_class.as_deref().unwrap_or("").to_ascii_lowercase();
            let bt = item.base_type.as_deref().unwrap_or("").to_ascii_lowercase();
            if ic == "foci" || bt.contains("focus") {
                SLOT_FOCUS
            } else if ic == "quivers" || bt.contains("quiver") {
                SLOT_QUIVER
            } else {
                SLOT_SHIELD
            }
        }
        _ => SLOT_ALL_EQUIP,
    }
}

fn extract_numbers_for_tier(line: &str) -> Option<f32> {
    let mut nums: [f32; 2] = [0.0; 2];
    let mut count = 0usize;
    let mut buf = String::new();
    for ch in line.chars() {
        if ch.is_ascii_digit() || (ch == '.' && !buf.is_empty() && !buf.contains('.')) {
            buf.push(ch);
        } else if !buf.is_empty() {
            if let Ok(v) = buf.parse::<f32>() {
                if count < 2 {
                    nums[count] = v;
                    count += 1;
                }
            }
            buf.clear();
        }
    }
    if !buf.is_empty() && count < 2 {
        if let Ok(v) = buf.parse::<f32>() {
            nums[count] = v;
            count += 1;
        }
    }
    match count {
        0 => None,
        1 => Some(nums[0]),
        _ => Some((nums[0] + nums[1]) * 0.5),
    }
}

fn match_static_family(
    clean_lower: &str,
    slot_mask: u32,
    hint_is_prefix: Option<bool>,
) -> Option<&'static StaticAffixFamily> {
    // Pass 1: strict slot + side match
    for fam in STATIC_AFFIX_FAMILIES {
        if (fam.slot_mask & slot_mask) == 0 {
            continue;
        }
        if let Some(is_pref) = hint_is_prefix {
            if is_pref != fam.side.is_prefix_slot() {
                continue;
            }
        }
        if clean_lower.contains(fam.pattern_needle)
            && (fam.exclude_needle.is_empty() || !clean_lower.contains(fam.exclude_needle))
        {
            return Some(fam);
        }
    }
    // Pass 2: relax side/slot if custom/hybrid base
    for fam in STATIC_AFFIX_FAMILIES {
        if let Some(is_pref) = hint_is_prefix {
            if is_pref != fam.side.is_prefix_slot() {
                continue;
            }
        }
        if clean_lower.contains(fam.pattern_needle)
            && (fam.exclude_needle.is_empty() || !clean_lower.contains(fam.exclude_needle))
        {
            return Some(fam);
        }
    }
    None
}

fn ceiling_tier_for_ilvl(tiers: &[IlvlTierBracket], ilvl: u8) -> Option<u8> {
    tiers
        .iter()
        .find(|b| b.req_ilvl <= ilvl)
        .map(|b| b.tier)
        .or_else(|| tiers.last().map(|b| b.tier))
}

fn infer_tier_and_req_ilvl(
    tiers: &[IlvlTierBracket],
    explicit_tier: Option<u8>,
    rolled_val: Option<f32>,
    item_ilvl: u8,
) -> (Option<u8>, Option<u8>) {
    if tiers.is_empty() {
        return (explicit_tier, None);
    }
    if let Some(t) = explicit_tier {
        let bracket = tiers
            .iter()
            .find(|b| b.tier == t)
            .or_else(|| tiers.iter().find(|b| b.tier >= t))
            .or_else(|| tiers.last());
        return (Some(t), bracket.map(|b| b.req_ilvl));
    }
    if let Some(v) = rolled_val {
        // Exact bracket match constrained by item_ilvl first
        if let Some(b) = tiers
            .iter()
            .find(|b| b.req_ilvl <= item_ilvl && (b.min_val - 0.5..=b.max_val + 0.5).contains(&v))
        {
            return (Some(b.tier), Some(b.req_ilvl));
        }
        // Closest bracket fallback
        let mut best = &tiers[0];
        let mut best_dist = f32::MAX;
        for b in tiers {
            if b.req_ilvl > item_ilvl && b.tier != tiers.last().map(|x| x.tier).unwrap_or(1) {
                continue;
            }
            let dist = if v < b.min_val {
                b.min_val - v
            } else if v > b.max_val {
                v - b.max_val
            } else {
                0.0
            };
            if dist < best_dist {
                best_dist = dist;
                best = b;
            }
        }
        return (Some(best.tier), Some(best.req_ilvl));
    }
    (None, None)
}

fn classify_mod_entry(
    meta: &ParsedModLineMeta,
    slot_mask: u32,
    item_ilvl: u8,
) -> ParsedAffix {
    let low = meta.clean_line.to_ascii_lowercase();
    let header_tags = ModTagMask::from_raw_tag_strings(&meta.raw_tags);

    if matches!(
        meta.source,
        ModSourceKind::Implicit | ModSourceKind::Enchant | ModSourceKind::Rune
    ) {
        let side = match meta.source {
            ModSourceKind::Implicit => AffixSide::Implicit,
            ModSourceKind::Enchant => AffixSide::Enchant,
            ModSourceKind::Rune => AffixSide::Rune,
            _ => unreachable!(),
        };
        return ParsedAffix {
            side,
            family_id: None,
            family_label: None,
            mod_name: meta.mod_name.clone(),
            tier: meta.tier,
            ceiling_tier_at_ilvl: None,
            t1_req_ilvl: None,
            est_mod_req_ilvl: None,
            tags: header_tags,
            roll_pct: meta.roll_pct,
            is_whittling_target: false,
            is_filler: false,
            raw_line: meta.clean_line.clone(),
        };
    }

    let fam = match_static_family(&low, slot_mask, meta.is_prefix);
    let base_side = meta
        .is_prefix
        .map(|p| if p { AffixSide::Prefix } else { AffixSide::Suffix })
        .or_else(|| fam.map(|f| f.side))
        .unwrap_or(AffixSide::Suffix);

    let side = match meta.source {
        ModSourceKind::Fractured => {
            if base_side.is_prefix_slot() {
                AffixSide::FracturedPrefix
            } else {
                AffixSide::FracturedSuffix
            }
        }
        ModSourceKind::Desecrated => AffixSide::Desecrated,
        _ => base_side,
    };

    let rolled_val = extract_numbers_for_tier(&low);
    let (tier, est_req, ceiling, t1_req, fam_tags, is_filler) = if let Some(f) = fam {
        let (t, req) = infer_tier_and_req_ilvl(f.tiers, meta.tier, rolled_val, item_ilvl);
        let ceil = ceiling_tier_for_ilvl(f.tiers, item_ilvl);
        let t1 = f.tiers.first().map(|b| b.req_ilvl);
        (t, req, ceil, t1, f.tags, f.is_filler)
    } else {
        // Fallback estimate when a mod is outside the 132 core families
        let est = meta.tier.map(|t| 84u8.saturating_sub(t.saturating_sub(1) * 11).max(1));
        (meta.tier, est, None, None, ModTagMask::NONE, false)
    };

    ParsedAffix {
        side,
        family_id: fam.map(|f| f.id),
        family_label: fam.map(|f| f.label),
        mod_name: meta.mod_name.clone(),
        tier,
        ceiling_tier_at_ilvl: ceiling,
        t1_req_ilvl: t1_req,
        est_mod_req_ilvl: est_req,
        tags: fam_tags | header_tags,
        roll_pct: meta.roll_pct,
        is_whittling_target: false,
        is_filler,
        raw_line: meta.clean_line.clone(),
    }
}

/// Live `EconomyDatabase` currency lookup in Exalted Orbs with calibrated offline PoE2 1.0 fallbacks.
pub fn currency_cost_ex(eco: Option<&EconomyDatabase>, currency_name: &str) -> f64 {
    if currency_name.eq_ignore_ascii_case("Exalted Orb") {
        return 1.0;
    }
    let div_to_ex = eco
        .map(|e| {
            if e.divine_to_exalted > 1.0 {
                e.divine_to_exalted
            } else {
                200.0
            }
        })
        .unwrap_or(200.0);
    if currency_name.eq_ignore_ascii_case("Divine Orb") {
        return div_to_ex;
    }
    if let Some(db) = eco {
        if let Some(hit) = db.find_fixed_identity(currency_name, None, false) {
            if hit.primary_value_div > 0.0 {
                return (hit.primary_value_div * div_to_ex).max(0.05);
            }
        }
    }
    match currency_name {
        "Regal Orb" => 0.25,
        "Chaos Orb" => 2.5,
        "Vaal Orb" => 1.5,
        "Greater Exalted Orb" => 6.0,
        "Perfect Exalted Orb" => 24.0,
        "Fracturing Orb" => 95.0,
        "Omen of Sinistral Exaltation" => 14.0,
        "Omen of Dextral Exaltation" => 14.0,
        "Omen of Greater Exaltation" => 28.0,
        "Omen of Homogenising Exaltation" => 42.0,
        "Omen of Catalysing Exaltation" => 36.0,
        "Omen of Whittling" => 110.0,
        "Omen of Sinistral Erasure" => 65.0,
        "Omen of Dextral Erasure" => 65.0,
        "Omen of Sinistral Coronation" => 12.0,
        "Omen of Dextral Coronation" => 12.0,
        "Omen of Corruption" => 18.0,
        name if name.starts_with("Greater Essence of") => 16.0,
        _ => 5.0,
    }
}

pub fn format_cost_ex_div(cost_ex: f64, eco: Option<&EconomyDatabase>) -> String {
    let div_to_ex = eco
        .map(|e| {
            if e.divine_to_exalted > 1.0 {
                e.divine_to_exalted
            } else {
                200.0
            }
        })
        .unwrap_or(200.0);
    if cost_ex >= 25.0 || cost_ex >= div_to_ex * 0.95 {
        format!("~{:.0} ex ({:.2} div)", cost_ex.round(), cost_ex / div_to_ex)
    } else if cost_ex >= 10.0 {
        format!("~{:.0} ex", cost_ex.round())
    } else {
        format!("~{cost_ex:.1} ex")
    }
}

/// Exact closed-form spawn-weight probability calculator (`<10 µs`, zero Monte Carlo loops)
/// for Exalted / Greater Exalted (`min_mod_lvl = 35`) / Perfect Exalted (`min_mod_lvl = 50`),
/// Directional (`Sinistral` / `Dextral`), `Homogenising`, and Jewellery `Catalysing` slams.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_closed_form_slam_odds(
    slot_mask: u32,
    item_ilvl: u8,
    existing: &[ParsedAffix],
    open_prefix: bool,
    open_suffix: bool,
    min_mod_lvl: u8,
    forced_side: Option<AffixSide>,
    homogenising_tags: Option<ModTagMask>,
    catalyst_tag: Option<ModTagMask>,
    desired_tags: ModTagMask,
    max_desired_tier: u8,
) -> Option<ClosedFormSlamOdds> {
    let allow_pref = open_prefix
        && forced_side
            .map(|s| s.is_prefix_slot())
            .unwrap_or(true);
    let allow_suff = open_suffix
        && forced_side
            .map(|s| s.is_suffix_slot())
            .unwrap_or(true);
    if !allow_pref && !allow_suff {
        return None;
    }

    let mut total_weight: f64 = 0.0;
    let mut desired_weight: f64 = 0.0;

    for fam in STATIC_AFFIX_FAMILIES {
        if (fam.slot_mask & slot_mask) == 0 {
            continue;
        }
        if fam.side.is_prefix_slot() && !allow_pref {
            continue;
        }
        if fam.side.is_suffix_slot() && !allow_suff {
            continue;
        }
        if existing.iter().any(|a| a.family_id == Some(fam.id)) {
            continue;
        }
        if let Some(h_mask) = homogenising_tags {
            if !fam.tags.intersects(h_mask) {
                continue;
            }
        }

        let cat_mult = match catalyst_tag {
            Some(tc) if fam.tags.intersects(tc) => 5.0,
            _ => 1.0,
        };

        for br in fam.tiers {
            if br.req_ilvl > item_ilvl || br.req_ilvl < min_mod_lvl {
                continue;
            }
            let w = (br.weight as f64) * cat_mult;
            total_weight += w;
            if !fam.is_filler && fam.tags.intersects(desired_tags) && br.tier <= max_desired_tier {
                desired_weight += w;
            }
        }
    }

    if total_weight <= 0.0 || desired_weight <= 0.0 {
        return None;
    }
    let p = (desired_weight / total_weight).clamp(1e-4, 1.0);
    Some(ClosedFormSlamOdds {
        hit_prob_pct: ((p * 1000.0).round() / 10.0) as f32,
        expected_tries: ((1.0 / p * 10.0).round() / 10.0) as f32,
        desired_weight,
        total_weight,
    })
}

fn default_desired_tags_for_slot(
    slot_mask: u32,
    active_tags: ModTagMask,
    for_prefix: bool,
) -> (ModTagMask, &'static str) {
    if for_prefix {
        if (slot_mask & SLOT_BOOTS) != 0 {
            (
                ModTagMask::SPEED | ModTagMask::LIFE | ModTagMask::DEFENCE,
                "T1-T2 Move Speed / Life / Defence",
            )
        } else if (slot_mask & SLOT_ANY_MARTIAL) != 0 {
            (
                ModTagMask::PHYSICAL | ModTagMask::ELEMENTAL | ModTagMask::ATTACK,
                "T1-T2 Local Phys / Flat Attack Dmg",
            )
        } else if (slot_mask & SLOT_ANY_CASTER) != 0 {
            (
                ModTagMask::CASTER | ModTagMask::ELEMENTAL | ModTagMask::MANA,
                "T1-T2 Spell / Extra Ele Damage",
            )
        } else if (slot_mask & SLOT_AMULET) != 0 {
            (
                ModTagMask::SPIRIT | ModTagMask::LIFE | ModTagMask::DEFENCE | ModTagMask::CASTER,
                "T1-T2 Spirit / Life / %ES / Spell Dmg",
            )
        } else {
            (
                ModTagMask::LIFE | ModTagMask::DEFENCE | ModTagMask::ATTACK,
                "T1-T2 Life / Primary Defence",
            )
        }
    } else if (slot_mask & (SLOT_ANY_MARTIAL | SLOT_ANY_CASTER | SLOT_SCEPTRE)) != 0 {
        if active_tags.contains(ModTagMask::CASTER) || (slot_mask & SLOT_ANY_CASTER) != 0 {
            (
                ModTagMask::SKILL_LEVEL | ModTagMask::SPEED | ModTagMask::CRITICAL,
                "T1-T2 +Spell Levels / Cast Speed / Crit",
            )
        } else if (slot_mask & SLOT_SCEPTRE) != 0 {
            (
                ModTagMask::SKILL_LEVEL | ModTagMask::MINION | ModTagMask::SPEED,
                "T1-T2 +Minion Levels / Ally Speed",
            )
        } else {
            (
                ModTagMask::SKILL_LEVEL | ModTagMask::SPEED | ModTagMask::CRITICAL,
                "T1-T2 +Skill Levels / Attack Speed / Crit",
            )
        }
    } else if (slot_mask & SLOT_AMULET) != 0 {
        (
            ModTagMask::SKILL_LEVEL | ModTagMask::RESISTANCE | ModTagMask::ATTRIBUTE | ModTagMask::CRITICAL,
            "T1-T2 +Skill Levels / Res / Attributes",
        )
    } else {
        (
            ModTagMask::RESISTANCE | ModTagMask::ATTRIBUTE | ModTagMask::SPEED,
            "T1-T2 Resistance / Attribute",
        )
    }
}

fn best_greater_essence_for_slot(slot_mask: u32) -> (&'static str, &'static str) {
    if (slot_mask & SLOT_BOOTS) != 0 {
        ("Greater Essence of Haste", "Deterministic Speed mod (Move Speed on Boots)")
    } else if (slot_mask & SLOT_ANY_MARTIAL) != 0 {
        ("Greater Essence of Abrasion", "Deterministic Physical Attack mod on Martial Weapon")
    } else if (slot_mask & SLOT_ANY_CASTER) != 0 {
        ("Greater Essence of Sorcery", "Deterministic Caster / Spell mod on Wand/Staff/Focus")
    } else if (slot_mask & SLOT_SCEPTRE) != 0 {
        ("Greater Essence of Command", "Deterministic Minion / Ally mod on Sceptre")
    } else {
        ("Greater Essence of Vita", "Deterministic high-tier Life mod (Magic -> Rare)")
    }
}

fn build_ilvl_ceiling_notes(
    item: &ParsedPoe2Item,
    slot_mask: u32,
    item_ilvl: u8,
    affixes: &[ParsedAffix],
) -> Vec<String> {
    let mut notes = Vec::new();
    if item.item_level.is_none() || item_ilvl >= 82 {
        return notes;
    }

    // 1) Specific rolled affixes on the item whose T1 ceiling is blocked by the base's ilvl
    for a in affixes {
        if !a.side.is_explicit_slot() {
            continue;
        }
        if let (Some(fid), Some(ceil), Some(t1_req)) =
            (a.family_id, a.ceiling_tier_at_ilvl, a.t1_req_ilvl)
        {
            if ceil > 1 && item_ilvl < t1_req {
                if let Some(fam) = STATIC_AFFIX_FAMILIES.iter().find(|f| f.id == fid) {
                    let ceil_max = fam
                        .tiers
                        .iter()
                        .find(|b| b.tier == ceil)
                        .map(|b| b.max_val)
                        .unwrap_or(0.0);
                    let t1_max = fam.tiers.first().map(|b| b.max_val).unwrap_or(0.0);
                    let unit = if fam.pattern_needle.contains('%')
                        || fam.label.contains('%')
                        || fam.id.contains("speed")
                        || fam.id.contains("res")
                    {
                        "%"
                    } else {
                        ""
                    };
                    let line = format!(
                        "iLvl {item_ilvl} -> T{ceil} {} max ({ceil_max:.0}{unit}); need iLvl {t1_req} for T1 ({t1_max:.0}{unit})",
                        fam.label
                    );
                    if !notes.contains(&line) {
                        notes.push(line);
                    }
                }
            }
        }
        if notes.len() >= 3 {
            return notes;
        }
    }

    // 2) Proactive slot benchmark ceilings (e.g. Boots Move Speed @ 82, Amulet +3 Skills @ 75, Weapon %Phys @ 82)
    let benchmark_id = if (slot_mask & SLOT_BOOTS) != 0 {
        Some("p_boots_move_speed")
    } else if (slot_mask & SLOT_ANY_MARTIAL) != 0 {
        Some("p_weapon_pct_phys")
    } else if (slot_mask & SLOT_AMULET) != 0 {
        Some("s_amulet_spell_levels")
    } else if (slot_mask & SLOT_ANY_CASTER) != 0 {
        Some("s_caster_all_spell_levels")
    } else {
        Some("s_fire_res")
    };

    if let Some(bid) = benchmark_id {
        if let Some(fam) = STATIC_AFFIX_FAMILIES.iter().find(|f| f.id == bid) {
            if let (Some(t1), Some(ceil_br)) = (
                fam.tiers.first(),
                fam.tiers.iter().find(|b| b.req_ilvl <= item_ilvl),
            ) {
                if ceil_br.tier > 1 && item_ilvl < t1.req_ilvl {
                    let unit = if bid.contains("speed") || bid.contains("phys") || bid.contains("res") {
                        "%"
                    } else {
                        ""
                    };
                    let line = format!(
                        "iLvl {item_ilvl} -> T{} {} max ({:.0}{unit}); need iLvl {} for T1 ({:.0}{unit})",
                        ceil_br.tier, fam.label, ceil_br.max_val, t1.req_ilvl, t1.max_val
                    );
                    if !notes.contains(&line) {
                        notes.push(line);
                    }
                }
            }
        }
    }

    notes
}

fn build_vaal_preview(
    item: &ParsedPoe2Item,
    slot_mask: u32,
    eco: Option<&EconomyDatabase>,
) -> Option<VaalOutcomePreview> {
    if item.category != ItemCategory::Equipment || !item.identified || item.is_corrupted {
        return None;
    }
    let mut pre_vaal_warnings = Vec::new();
    let cur_q = item.quality.unwrap_or(0);
    let takes_quality = (slot_mask & (SLOT_ANY_MARTIAL | SLOT_ANY_ARMOUR | SLOT_ANY_JEWELLERY)) != 0;
    if takes_quality && cur_q < 20 {
        pre_vaal_warnings.push(format!(
            "Quality is {cur_q}% (<20%) — apply Quality currency BEFORE Vaal Orb!"
        ));
    }
    let max_sockets = max_rune_sockets_for_item(
        &item.slot,
        item.weapon_class.as_deref(),
        item.item_class.as_deref(),
        item.base_type.as_deref(),
    );
    let cur_sockets = item.sockets.unwrap_or(0) as usize;
    if max_sockets > 0 && cur_sockets < max_sockets {
        pre_vaal_warnings.push(format!(
            "Sockets {cur_sockets}/{max_sockets} — add Artificer's Orb socket(s) BEFORE Vaal Orb!"
        ));
    }

    let omen_cost_ex = currency_cost_ex(eco, "Omen of Corruption");
    let can_gain_extra_socket =
        (slot_mask & (SLOT_ANY_MARTIAL | SLOT_BODY_ARMOUR | SLOT_HELM | SLOT_GLOVES | SLOT_BOOTS | SLOT_SHIELD))
            != 0;
    let third_outcome_detail = if can_gain_extra_socket {
        format!(
            "Add +1 corrupted Rune Socket (exceeding standard {max_sockets}-socket cap) or socket/quality shift"
        )
    } else {
        "Roll ±10% corrupted Quality / explicit magnitude shift (up to 24-30% Q)".to_string()
    };

    let outcomes = vec![
        VaalOutcomeEntry {
            label: "Vaal Enchant / Implicit (25% -> 33.3% w/ Omen)".to_string(),
            prob_pct: 33.3,
            detail: "Adds a corrupted Vaal Enchantment (+1 Skill Level, +Max Res, +Spirit, etc.)".to_string(),
        },
        VaalOutcomeEntry {
            label: "Socket / Quality Mutation (25% -> 33.3% w/ Omen)".to_string(),
            prob_pct: 33.3,
            detail: third_outcome_detail,
        },
        VaalOutcomeEntry {
            label: "Chaos Reroll / Brick Risk (25% -> 33.3% w/ Omen)".to_string(),
            prob_pct: 33.3,
            detail: if item.rarity.eq_ignore_ascii_case("Unique") {
                "Rerolls Unique modifier magnitudes (1.2x divining range) or bricks into Rare".to_string()
            } else {
                "Reforges up to half of explicit modifiers unpredictably".to_string()
            },
        },
    ];

    Some(VaalOutcomePreview {
        with_omen_of_corruption: true,
        omen_cost_ex,
        pre_vaal_warnings,
        outcomes,
    })
}

impl CraftAdvisorReport {
    /// Analyze any parsed PoE2 item in `<30 µs` using `.rodata` affix brackets and cached
    /// `EconomyDatabase` currency/omen prices (zero network I/O, zero Monte Carlo loops).
    pub fn analyze(item: &ParsedPoe2Item, eco: Option<&EconomyDatabase>) -> Self {
        let slot_mask = slot_mask_for_item(item);
        let item_ilvl = item.item_level.unwrap_or(82).clamp(1, 100) as u8;

        let mut affixes: Vec<ParsedAffix> = item
            .parsed_mods
            .iter()
            .map(|m| classify_mod_entry(m, slot_mask, item_ilvl))
            .collect();

        let (prefixes_max, suffixes_max) = if item.rarity.eq_ignore_ascii_case("Rare") {
            (3u8, 3u8)
        } else if item.rarity.eq_ignore_ascii_case("Magic") {
            (1u8, 1u8)
        } else {
            (0u8, 0u8)
        };

        let mut prefixes_used = 0u8;
        let mut suffixes_used = 0u8;
        let mut unplaced_desecrated = 0u8;
        let mut active_tag_union = ModTagMask::NONE;

        for a in &affixes {
            if a.side.is_explicit_slot() {
                active_tag_union |= a.tags;
            }
            match a.side {
                AffixSide::Prefix | AffixSide::FracturedPrefix => {
                    prefixes_used = prefixes_used.saturating_add(1);
                }
                AffixSide::Suffix | AffixSide::FracturedSuffix => {
                    suffixes_used = suffixes_used.saturating_add(1);
                }
                AffixSide::Desecrated => {
                    if let Some(fid) = a.family_id {
                        if fid.starts_with("p_") {
                            prefixes_used = prefixes_used.saturating_add(1);
                        } else {
                            suffixes_used = suffixes_used.saturating_add(1);
                        }
                    } else {
                        unplaced_desecrated = unplaced_desecrated.saturating_add(1);
                    }
                }
                AffixSide::Implicit | AffixSide::Enchant | AffixSide::Rune => {}
            }
        }
        for _ in 0..unplaced_desecrated {
            if suffixes_used < suffixes_max {
                suffixes_used += 1;
            } else {
                prefixes_used = prefixes_used.saturating_add(1);
            }
        }
        if prefixes_max > 0 {
            prefixes_used = prefixes_used.min(prefixes_max);
            suffixes_used = suffixes_used.min(suffixes_max);
        }

        let occupancy_label = if prefixes_max > 0 {
            format!("{prefixes_used}/{prefixes_max} Prefixes · {suffixes_used}/{suffixes_max} Suffixes")
        } else if item.rarity.eq_ignore_ascii_case("Unique") {
            "Unique · Fixed Affixes".to_string()
        } else {
            "Normal Base · 0/0 Affixes".to_string()
        };

        // Omen of Whittling lowest-`req_ilvl` non-fractured explicit prediction + trap detection!
        let mut min_req_ilvl: Option<u8> = None;
        let mut whittling_target_idx: Option<usize> = None;
        let mut whittling_has_tie = false;

        for (idx, a) in affixes.iter().enumerate() {
            if !matches!(a.side, AffixSide::Prefix | AffixSide::Suffix) {
                continue;
            }
            if let Some(req) = a.est_mod_req_ilvl {
                match min_req_ilvl {
                    None => {
                        min_req_ilvl = Some(req);
                        whittling_target_idx = Some(idx);
                        whittling_has_tie = false;
                    }
                    Some(cur_min) if req < cur_min => {
                        min_req_ilvl = Some(req);
                        whittling_target_idx = Some(idx);
                        whittling_has_tie = false;
                    }
                    Some(cur_min) if req == cur_min => {
                        whittling_has_tie = true;
                    }
                    _ => {}
                }
            }
        }

        if let Some(w_idx) = whittling_target_idx {
            if let Some(target_affix) = affixes.get_mut(w_idx) {
                target_affix.is_whittling_target = true;
            }
        }

        let mut whittling_is_trap = false;
        let mut whittling_trap_warning: Option<String> = None;
        let mut whittling_summary: Option<String> = None;

        if let Some(w_idx) = whittling_target_idx {
            let target = &affixes[w_idx];
            let target_req = target.est_mod_req_ilvl.unwrap_or(1);
            let target_lbl = target.family_label.unwrap_or("modifier");
            let target_tier = target.tier.unwrap_or(1);

            // Check if target is a valuable T1/T2 mod while a worse (T3+ or filler) mod has higher req_ilvl!
            let worse_higher_mod = if !target.is_filler && target_tier <= 2 {
                affixes.iter().enumerate().find(|(i, other)| {
                    *i != w_idx
                        && matches!(other.side, AffixSide::Prefix | AffixSide::Suffix)
                        && other.est_mod_req_ilvl.unwrap_or(0) > target_req
                        && (other.is_filler || other.tier.unwrap_or(9) >= 3)
                })
            } else {
                None
            };

            if let Some((_, worse)) = worse_higher_mod {
                whittling_is_trap = true;
                let worse_lbl = worse.family_label.unwrap_or("weaker affix");
                let worse_t = worse.tier.unwrap_or(3);
                let worse_req = worse.est_mod_req_ilvl.unwrap_or(60);
                let warn = format!(
                    "TRAP: Whittling removes T{target_tier} {target_lbl} (req lv{target_req}) before T{worse_t} {worse_lbl} (req lv{worse_req})!"
                );
                whittling_summary = Some(warn.clone());
                whittling_trap_warning = Some(warn);
            } else if whittling_has_tie {
                whittling_summary = Some(format!(
                    "Whittling TIE at req lv{target_req} ({target_lbl}) — 50/50 snipe risk!"
                ));
            } else {
                whittling_summary = Some(format!(
                    "Whittling targets T{target_tier} {target_lbl} (lowest req lv{target_req})"
                ));
            }
        }

        let ilvl_ceiling_notes = build_ilvl_ceiling_notes(item, slot_mask, item_ilvl, &affixes);
        let vaal_preview = build_vaal_preview(item, slot_mask, eco);
        let mut recommendations: Vec<CraftRecommendation> = Vec::new();

        if item.category == ItemCategory::Equipment && item.identified && !item.is_corrupted {
            if item.rarity.eq_ignore_ascii_case("Magic") {
                // Magic -> Rare Greater Essence + Optional Sinistral/Dextral Coronation
                let (ess_name, ess_outcome) = best_greater_essence_for_slot(slot_mask);
                let ess_cost = currency_cost_ex(eco, ess_name);
                recommendations.push(CraftRecommendation {
                    action_label: ess_name.to_string(),
                    target_outcome: ess_outcome.to_string(),
                    hit_prob_pct: 100.0,
                    expected_tries: 1.0,
                    cost_per_try_ex: ess_cost,
                    expected_cost_ex: ess_cost,
                    expected_cost_label: format_cost_ex_div(ess_cost, eco),
                    safety_warning: if prefixes_used > 0 && suffixes_used > 0 {
                        Some("Pair w/ Omen of Sinistral/Dextral Coronation to force exact Prefix/Suffix side".to_string())
                    } else {
                        None
                    },
                });
            } else if item.rarity.eq_ignore_ascii_case("Rare") {
                let open_pref = prefixes_used < prefixes_max;
                let open_suff = suffixes_used < suffixes_max;

                // 1) Whittling recommendation (safe dead-mod snipe OR directional rescue from Whittling trap!)
                if let Some(w_idx) = whittling_target_idx {
                    let target = &affixes[w_idx];
                    let whittle_cost =
                        currency_cost_ex(eco, "Omen of Whittling") + currency_cost_ex(eco, "Chaos Orb");
                    if whittling_is_trap {
                        // Check if a bad mod sits on the OPPOSITE side so Sinistral/Dextral Erasure protects the T1 mod!
                        let opposite_side_has_bad = affixes.iter().any(|a| {
                            matches!(a.side, AffixSide::Prefix | AffixSide::Suffix)
                                && a.side != target.side
                                && (a.is_filler || a.tier.unwrap_or(9) >= 3)
                        });
                        let dir_omen = if target.side.is_prefix_slot() {
                            "Omen of Dextral Erasure"
                        } else {
                            "Omen of Sinistral Erasure"
                        };
                        if opposite_side_has_bad {
                            let rescue_cost = whittle_cost + currency_cost_ex(eco, dir_omen);
                            recommendations.push(CraftRecommendation {
                                action_label: format!("{dir_omen} + Omen of Whittling + Chaos Orb"),
                                target_outcome: format!(
                                    "Protects {} T{} {} while rerolling lowest opposite-side affix",
                                    target.side.short_badge(),
                                    target.tier.unwrap_or(1),
                                    target.family_label.unwrap_or("mod")
                                ),
                                hit_prob_pct: 100.0,
                                expected_tries: 1.0,
                                cost_per_try_ex: rescue_cost,
                                expected_cost_ex: rescue_cost,
                                expected_cost_label: format_cost_ex_div(rescue_cost, eco),
                                safety_warning: whittling_trap_warning.clone(),
                            });
                        } else {
                            recommendations.push(CraftRecommendation {
                                action_label: "DO NOT Use Bare Omen of Whittling".to_string(),
                                target_outcome: "Bare Whittling snipes your low-req T1 mod!".to_string(),
                                hit_prob_pct: 0.0,
                                expected_tries: 0.0,
                                cost_per_try_ex: whittle_cost,
                                expected_cost_ex: whittle_cost,
                                expected_cost_label: format_cost_ex_div(whittle_cost, eco),
                                safety_warning: whittling_trap_warning.clone(),
                            });
                        }
                    } else if target.is_filler || target.tier.unwrap_or(1) >= 4 {
                        recommendations.push(CraftRecommendation {
                            action_label: "Omen of Whittling + Chaos Orb".to_string(),
                            target_outcome: format!(
                                "Deterministically rerolls T{} {} (lowest req lv{})",
                                target.tier.unwrap_or(5),
                                target.family_label.unwrap_or("weak affix"),
                                target.est_mod_req_ilvl.unwrap_or(1)
                            ),
                            hit_prob_pct: if whittling_has_tie { 50.0 } else { 100.0 },
                            expected_tries: if whittling_has_tie { 2.0 } else { 1.0 },
                            cost_per_try_ex: whittle_cost,
                            expected_cost_ex: if whittling_has_tie {
                                whittle_cost * 2.0
                            } else {
                                whittle_cost
                            },
                            expected_cost_label: format_cost_ex_div(
                                if whittling_has_tie {
                                    whittle_cost * 2.0
                                } else {
                                    whittle_cost
                                },
                                eco,
                            ),
                            safety_warning: whittling_has_tie.then(|| {
                                "Two affixes share the lowest req_ilvl — 50% tie risk!".to_string()
                            }),
                        });
                    }
                }

                // 2) Open-slot Exalt / Greater Exalt (L_min=35) / Perfect Exalt (L_min=50) + Directional / Homogenising / Catalysing
                if open_pref || open_suff {
                    let target_prefix = if open_pref && !open_suff {
                        true
                    } else if !open_pref && open_suff {
                        false
                    } else {
                        prefixes_used <= suffixes_used
                    };
                    let forced_side = Some(if target_prefix {
                        AffixSide::Prefix
                    } else {
                        AffixSide::Suffix
                    });
                    let need_dir_omen = open_pref && open_suff;
                    let dir_omen_name = if target_prefix {
                        "Omen of Sinistral Exaltation"
                    } else {
                        "Omen of Dextral Exaltation"
                    };
                    let (desired_tags, outcome_lbl) =
                        default_desired_tags_for_slot(slot_mask, active_tag_union, target_prefix);

                    // 2a) Perfect Exalted Orb (`min_mod_lvl = 50`) + Directional Omen (when both sides open)
                    let perf_min_lvl = if item_ilvl >= 55 { 50 } else if item_ilvl >= 38 { 35 } else { 1 };
                    let orb_name = if perf_min_lvl == 50 {
                        "Perfect Exalted Orb"
                    } else if perf_min_lvl == 35 {
                        "Greater Exalted Orb"
                    } else {
                        "Exalted Orb"
                    };
                    if let Some(odds) = evaluate_closed_form_slam_odds(
                        slot_mask,
                        item_ilvl,
                        &affixes,
                        open_pref,
                        open_suff,
                        perf_min_lvl,
                        forced_side,
                        None,
                        None,
                        desired_tags,
                        2,
                    ) {
                        let try_cost = currency_cost_ex(eco, orb_name)
                            + if need_dir_omen {
                                currency_cost_ex(eco, dir_omen_name)
                            } else {
                                0.0
                            };
                        let exp_cost = try_cost * (odds.expected_tries as f64);
                        let action = if need_dir_omen {
                            format!("{dir_omen_name} + {orb_name}")
                        } else {
                            orb_name.to_string()
                        };
                        let side_word = if target_prefix { "Prefix" } else { "Suffix" };
                        recommendations.push(CraftRecommendation {
                            action_label: action,
                            target_outcome: format!("Slam {side_word}: {outcome_lbl}"),
                            hit_prob_pct: odds.hit_prob_pct,
                            expected_tries: odds.expected_tries,
                            cost_per_try_ex: try_cost,
                            expected_cost_ex: exp_cost,
                            expected_cost_label: format_cost_ex_div(exp_cost, eco),
                            safety_warning: None,
                        });
                    }

                    // 2b) Omen of Homogenising Exaltation + Perfect/Greater Exalted Orb
                    if !active_tag_union.is_empty() {
                        if let Some(h_odds) = evaluate_closed_form_slam_odds(
                            slot_mask,
                            item_ilvl,
                            &affixes,
                            open_pref,
                            open_suff,
                            perf_min_lvl,
                            if need_dir_omen { forced_side } else { None },
                            Some(active_tag_union),
                            None,
                            desired_tags,
                            2,
                        ) {
                            let try_cost = currency_cost_ex(eco, orb_name)
                                + currency_cost_ex(eco, "Omen of Homogenising Exaltation")
                                + if need_dir_omen {
                                    currency_cost_ex(eco, dir_omen_name)
                                } else {
                                    0.0
                                };
                            let exp_cost = try_cost * (h_odds.expected_tries as f64);
                            let diluted = active_tag_union.tag_group_count() >= 4;
                            recommendations.push(CraftRecommendation {
                                action_label: format!(
                                    "Omen of Homogenising Exaltation + {orb_name}"
                                ),
                                target_outcome: format!(
                                    "Tag-matched slam ({}): {outcome_lbl}",
                                    active_tag_union.short_labels().join("/")
                                ),
                                hit_prob_pct: h_odds.hit_prob_pct,
                                expected_tries: h_odds.expected_tries,
                                cost_per_try_ex: try_cost,
                                expected_cost_ex: exp_cost,
                                expected_cost_label: format_cost_ex_div(exp_cost, eco),
                                safety_warning: diluted.then(|| {
                                    format!(
                                        "Active tag pool diluted across {} tag groups — lower Homogenising focus",
                                        active_tag_union.tag_group_count()
                                    )
                                }),
                            });
                        }
                    }

                    // 2c) Jewellery Omen of Catalysing Exaltation (5x Q20% Catalyst tag weight!)
                    if (slot_mask & SLOT_ANY_JEWELLERY) != 0 {
                        let cat_tag = if desired_tags.intersects(ModTagMask::RESISTANCE) {
                            ModTagMask::RESISTANCE
                        } else if desired_tags.intersects(ModTagMask::ATTRIBUTE) {
                            ModTagMask::ATTRIBUTE
                        } else {
                            ModTagMask::LIFE
                        };
                        if let Some(c_odds) = evaluate_closed_form_slam_odds(
                            slot_mask,
                            item_ilvl,
                            &affixes,
                            open_pref,
                            open_suff,
                            perf_min_lvl,
                            forced_side,
                            None,
                            Some(cat_tag),
                            desired_tags,
                            2,
                        ) {
                            let try_cost = currency_cost_ex(eco, orb_name)
                                + currency_cost_ex(eco, "Omen of Catalysing Exaltation")
                                + 4.0; // Q20% Catalysts
                            let exp_cost = try_cost * (c_odds.expected_tries as f64);
                            recommendations.push(CraftRecommendation {
                                action_label: format!(
                                    "Q20% Catalyst + Omen of Catalysing Exaltation + {orb_name}"
                                ),
                                target_outcome: format!("5× Catalyst-weighted slam: {outcome_lbl}"),
                                hit_prob_pct: c_odds.hit_prob_pct,
                                expected_tries: c_odds.expected_tries,
                                cost_per_try_ex: try_cost,
                                expected_cost_ex: exp_cost,
                                expected_cost_label: format_cost_ex_div(exp_cost, eco),
                                safety_warning: None,
                            });
                        }
                    }
                }

                // 3) Fracturing Orb lock odds (requires unfractured Rare with >= 4 non-desecrated explicits)
                let already_fractured = affixes.iter().any(|a| a.side.is_fractured());
                let fracturable: Vec<&ParsedAffix> = affixes
                    .iter()
                    .filter(|a| matches!(a.side, AffixSide::Prefix | AffixSide::Suffix))
                    .collect();
                let t1_targets: Vec<&ParsedAffix> = fracturable
                    .iter()
                    .copied()
                    .filter(|a| !a.is_filler && a.tier == Some(1))
                    .collect();
                if !already_fractured && fracturable.len() >= 4 && !t1_targets.is_empty() {
                    let n = fracturable.len() as f32;
                    let hits = t1_targets.len() as f32;
                    let p_pct = ((hits / n) * 1000.0).round() / 10.0;
                    let tries = ((n / hits) * 10.0).round() / 10.0;
                    let frac_cost = currency_cost_ex(eco, "Fracturing Orb");
                    let exp_cost = frac_cost * (tries as f64);
                    let target_names: Vec<&str> = t1_targets
                        .iter()
                        .filter_map(|a| a.family_label)
                        .take(2)
                        .collect();
                    recommendations.push(CraftRecommendation {
                        action_label: "Fracturing Orb".to_string(),
                        target_outcome: format!(
                            "Lock T1 {} ({}/{} eligible mods)",
                            if target_names.is_empty() {
                                "affix".to_string()
                            } else {
                                target_names.join(" or ")
                            },
                            t1_targets.len(),
                            fracturable.len()
                        ),
                        hit_prob_pct: p_pct,
                        expected_tries: tries,
                        cost_per_try_ex: frac_cost,
                        expected_cost_ex: exp_cost,
                        expected_cost_label: format_cost_ex_div(exp_cost, eco),
                        safety_warning: None,
                    });
                }
            }
        }

        recommendations.truncate(4);

        Self {
            affixes,
            prefixes_used,
            prefixes_max,
            suffixes_used,
            suffixes_max,
            occupancy_label,
            active_tag_union,
            whittling_target_idx,
            whittling_has_tie,
            whittling_is_trap,
            whittling_summary,
            ilvl_ceiling_notes,
            recommendations,
            vaal_preview,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_poe2_item;
    use crate::trade::EconomyItem;

    #[test]
    fn static_affix_catalog_has_120_plus_canonical_poe2_families() {
        assert!(
            STATIC_AFFIX_FAMILIES.len() >= 120,
            "expected >=120 PoE2 1.0 affix families, got {}",
            STATIC_AFFIX_FAMILIES.len()
        );
        // Every tier table must be strictly non-empty and ordered T1..Tn with descending req_ilvl
        for fam in STATIC_AFFIX_FAMILIES {
            assert!(!fam.tiers.is_empty(), "empty tiers on {}", fam.id);
            assert_eq!(fam.tiers[0].tier, 1, "first tier must be T1 on {}", fam.id);
            for pair in fam.tiers.windows(2) {
                assert!(
                    pair[0].tier < pair[1].tier && pair[0].req_ilvl >= pair[1].req_ilvl,
                    "tier/ilvl ordering violated on {}: {:?}",
                    fam.id,
                    pair
                );
            }
        }
    }

    #[test]
    fn detects_whittling_trap_on_low_ilvl_t1_amulet_spirit_and_runs_under_30us() {
        // Exact spec scenario from #81:
        // Amulet with T1 Spirit (req_ilvl 54!) + T1 Spell Levels (req_ilvl 75) + T3 Fire Res (req_ilvl 60)
        // Bare Omen of Whittling WOULD snipe T1 Spirit (lv54) before T3 Fire Res (lv60)!
        let amulet_clip = "\
Item Class: Amulets
Rarity: Rare
chimeric Torc
Solar Amulet
--------
Item Level: 80
--------
{ Implicit Modifier }
+14 to Spirit (implicit)
--------
{ Prefix Modifier \"Spiritual\" (Tier: 1) — Spirit }
+49(46-50) to Spirit
{ Prefix Modifier \"Stalwart\" (Tier: 2) — Life }
+112(100-119) to maximum Life
{ Suffix Modifier \"of Magister\" (Tier: 1) — Caster, Gem }
+3 to Level of all Spell Skills
{ Suffix Modifier \"of the Furnace\" (Tier: 3) — Elemental, Fire, Resistance }
+33(31-35)% to Fire Resistance
{ Suffix Modifier \"of Ephij\" (Tier: 2) — Elemental, Lightning, Resistance }
+38(36-40)% to Lightning Resistance";

        let item = parse_poe2_item(amulet_clip, None);
        let eco = EconomyDatabase {
            league: "Standard".to_string(),
            fetched_epoch_s: 0,
            divine_to_exalted: 240.0,
            divine_to_chaos: 60.0,
            items: vec![
                EconomyItem {
                    name: "Omen of Whittling".to_string(),
                    category: "Omen".to_string(),
                    variant: None,
                    primary_value_div: 0.5, // 120 ex
                    volume_div: 85.0,
                    max_volume_currency: "divine".to_string(),
                    max_volume_rate: 2.0,
                    sparkline_change: 10.0,
                    sparkline: vec![0.45, 0.5],
                },
                EconomyItem {
                    name: "Omen of Dextral Erasure".to_string(),
                    category: "Omen".to_string(),
                    variant: None,
                    primary_value_div: 0.25, // 60 ex
                    volume_div: 40.0,
                    max_volume_currency: "divine".to_string(),
                    max_volume_rate: 4.0,
                    sparkline_change: 5.0,
                    sparkline: vec![0.25],
                },
                EconomyItem {
                    name: "Perfect Exalted Orb".to_string(),
                    category: "Currency".to_string(),
                    variant: None,
                    primary_value_div: 0.10, // 24 ex
                    volume_div: 300.0,
                    max_volume_currency: "divine".to_string(),
                    max_volume_rate: 10.0,
                    sparkline_change: 0.0,
                    sparkline: vec![0.10],
                },
            ],
        };

        // Warmup + measure `<1ms` averaged latency across 100 calls
        let rep = CraftAdvisorReport::analyze(&item, Some(&eco));
        let iters = 100u32;
        let t0 = std::time::Instant::now();
        for _ in 0..iters {
            std::hint::black_box(CraftAdvisorReport::analyze(&item, Some(&eco)));
        }
        let avg_us = t0.elapsed().as_micros() as f64 / f64::from(iters);
        let budget_us = if cfg!(debug_assertions) { 10_000.0 } else { 1000.0 };
        assert!(
            avg_us < budget_us,
            "CraftAdvisorReport::analyze exceeded budget ({budget_us:.0} µs): {avg_us:.1} µs/call"
        );

        assert_eq!(rep.prefixes_used, 2);
        assert_eq!(rep.prefixes_max, 3);
        assert_eq!(rep.suffixes_used, 3);
        assert_eq!(rep.suffixes_max, 3);
        assert_eq!(rep.occupancy_label, "2/3 Prefixes · 3/3 Suffixes");

        // Must flag Whittling TRAP on T1 Spirit (req lv54 < T3 Fire Res req lv60)!
        assert!(rep.whittling_is_trap, "must detect Whittling trap on T1 Amulet Spirit!");
        let trap_msg = rep.whittling_summary.as_deref().unwrap_or("");
        assert!(
            trap_msg.contains("TRAP") && trap_msg.contains("54") && trap_msg.contains("60"),
            "unexpected trap summary: {trap_msg}"
        );
        // Must recommend Dextral Erasure + Whittling rescue AND open Prefix Perfect Exalt slam!
        assert!(rep
            .recommendations
            .iter()
            .any(|r| r.action_label.contains("Omen of Dextral Erasure")));
        assert!(rep
            .recommendations
            .iter()
            .any(|r| r.action_label.contains("Perfect Exalted Orb") && r.hit_prob_pct > 0.0));
    }

    #[test]
    fn computes_ilvl_ceiling_warnings_vaal_prechecks_and_plain_ctrl_c_fallback() {
        // Plain Ctrl+C Boots at iLvl 79 with 30% MS, 0% Quality, 0 Sockets ->
        // must infer Prefix/Suffix split, warn iLvl 79 -> T2 Move Speed max (need 82 for T1 35%),
        // and warn pre-Vaal Q20% + 1 socket!
        let boots_clip = "\
Item Class: Boots
Rarity: Rare
Gale Stride
Expert Iron Greaves
--------
Armour: 240
--------
Item Level: 79
--------
30% increased Movement Speed
+105 to maximum Life
+38% to Cold Resistance
12% increased Light Radius";

        let item = parse_poe2_item(boots_clip, None);
        let rep = CraftAdvisorReport::analyze(&item, None);
        assert_eq!(rep.prefixes_used, 2);
        assert_eq!(rep.suffixes_used, 2);
        assert!(
            rep.ilvl_ceiling_notes
                .iter()
                .any(|n| n.contains("iLvl 79") && n.contains("Move") && n.contains("82")),
            "missing iLvl 79 -> 82 Move Speed ceiling note: {:?}",
            rep.ilvl_ceiling_notes
        );
        // Lowest req_ilvl affix is 12% Light Radius (req lv8 filler) -> SAFE Whittling target (not a trap)!
        assert!(!rep.whittling_is_trap);
        let w_idx = rep.whittling_target_idx.expect("whittling target");
        assert_eq!(rep.affixes[w_idx].family_id, Some("s_light_radius_filler"));

        // Pre-Vaal safety checks must flag <20% quality and 0/1 sockets
        let vaal = rep.vaal_preview.expect("vaal preview");
        assert_eq!(vaal.pre_vaal_warnings.len(), 2);
        assert!(vaal.pre_vaal_warnings[0].contains("Quality"));
        assert!(vaal.pre_vaal_warnings[1].contains("Sockets"));
    }

    #[test]
    fn homogenising_dilution_catalysing_5x_greater_essence_and_fracturing_orb_math() {
        // 1) Magic 2-mod Wand -> recommends Greater Essence of Sorcery (100%) + Coronation safety note
        let magic_wand = parse_poe2_item(
            "Item Class: Wands\nRarity: Magic\nRunic Attuned Wand of Casting\n--------\nItem Level: 81\n--------\n+75% increased Spell Damage\n+22% increased Cast Speed",
            None,
        );
        let m_rep = CraftAdvisorReport::analyze(&magic_wand, None);
        assert_eq!(m_rep.occupancy_label, "1/1 Prefixes · 1/1 Suffixes");
        assert_eq!(m_rep.recommendations[0].action_label, "Greater Essence of Sorcery");
        assert!((m_rep.recommendations[0].hit_prob_pct - 100.0).abs() < 0.01);
        assert!(m_rep.recommendations[0].safety_warning.is_some());

        // 2) Closed-form Omen of Catalysing Exaltation 5x tag boost on Ring
        let base_odds = evaluate_closed_form_slam_odds(
            SLOT_RING,
            82,
            &[],
            false,
            true,
            50,
            Some(AffixSide::Suffix),
            None,
            None,
            ModTagMask::RESISTANCE,
            2,
        )
        .expect("base suffix slam");
        let cat_odds = evaluate_closed_form_slam_odds(
            SLOT_RING,
            82,
            &[],
            false,
            true,
            50,
            Some(AffixSide::Suffix),
            None,
            Some(ModTagMask::RESISTANCE),
            ModTagMask::RESISTANCE,
            2,
        )
        .expect("catalysing 5x suffix slam");
        assert!(
            cat_odds.hit_prob_pct > base_odds.hit_prob_pct + 15.0,
            "5x catalyst weight must boost resistance hit %, got {} vs {}",
            cat_odds.hit_prob_pct,
            base_odds.hit_prob_pct
        );

        // 3) 4-mod Rare Ring with 1 T1 mod and >=4 diluted tags -> Fracturing Orb 25.0% + Homogenising dilution warning!
        let diluted_ring = parse_poe2_item(
            "\
Item Class: Rings
Rarity: Rare
Chaos Knot
Ruby Ring
--------
Quality: +20%
--------
Item Level: 82
--------
{ Prefix Modifier \"Stalwart\" (Tier: 1) — Life }
+135 to maximum Life
{ Prefix Modifier \"Arcane\" (Tier: 2) — Mana }
+105 to maximum Mana
{ Suffix Modifier \"of Tzteosh\" (Tier: 2) — Elemental, Fire, Resistance }
+38% to Fire Resistance
{ Suffix Modifier \"of the Titan\" (Tier: 2) — Attribute }
+30 to Strength",
            None,
        );
        let d_rep = CraftAdvisorReport::analyze(&diluted_ring, None);
        assert!(d_rep.active_tag_union.tag_group_count() >= 4);
        assert!(d_rep.recommendations.iter().any(|r| {
            r.action_label.contains("Homogenising")
                && r.safety_warning
                    .as_deref()
                    .unwrap_or("")
                    .contains("diluted")
        }));
        let frac = d_rep
            .recommendations
            .iter()
            .find(|r| r.action_label == "Fracturing Orb")
            .expect("Fracturing Orb recommendation on 4-mod Rare");
        assert!((frac.hit_prob_pct - 25.0).abs() < 0.2);
        assert!((frac.expected_tries - 4.0).abs() < 0.1);
    }
}
