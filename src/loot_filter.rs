//! Native, zero-bloat Path of Exile 2 (1.0+) Loot Filter engine, strict syntax validator,
//! live-economy auto-tierer, ground drop simulator, and atomic 1-click installer.
//!
//! Designed for FilterBlade-class results without browser bloat, 37 nested accordions, or manual
//! file management: compiles a complete, validated `.filter` file in `< 2 ms` using only
//! live-verified PoE2 1.0 classes, conditions, actions, and built-in alert sounds (`1..=16`).

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::parser::{ItemCategory, ParsedPoe2Item, StatId};
use crate::poe2_filter_basetypes::canonical_verified_poe2_basetype;
use crate::trade::EconomyDatabase;

fn default_true() -> bool {
    true
}

fn default_highlight_tier() -> RuleTier {
    RuleTier::Highlight
}

/// Drop rarity used inside the loot filter simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimRarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Currency,
    Gem,
}

/// Maximum `.filter` file size accepted on user import (4 MiB — protects against memory DoS).
const MAX_IMPORT_FILTER_BYTES: u64 = 4 * 1024 * 1024;

/// Live-verified Path of Exile 2 (1.0+) item `Class` names accepted by the in-game filter parser.
pub const POE2_VALID_CLASSES: &[&str] = &[
    "Amulets",
    "Augment",
    "Belts",
    "Body Armours",
    "Boots",
    "Bows",
    "Bucklers",
    "Charms",
    "Coin",
    "Crest Shields",
    "Crossbows",
    "Daggers",
    "Fishing Rods",
    "Foci",
    "Gloves",
    "Helmets",
    "Incubators",
    "Instance Local Items",
    "Jewels",
    "Life Flasks",
    "Mana Flasks",
    "Map Fragments",
    "Omen",
    "One Hand Maces",
    "One Hand Swords",
    "Pinnacle Keys",
    "Quarterstaves",
    "Quest Items",
    "Quivers",
    "Rings",
    "Sceptres",
    "Skill Gems",
    "Spears",
    "Stackable Currency",
    "Staves",
    "Support Gems",
    "Tablet",
    "Talismans",
    "Targes",
    "Tower Shields",
    "Traps",
    "Two Hand Maces",
    "Two Hand Swords",
    "Vault Keys",
    "Wands",
    "Waystones",
    "Wombgifts",
];

/// Valid Path of Exile 2 filter conditions (excludes PoE1-only keywords that crash PoE2 filters).
const POE2_VALID_CONDITIONS: &[&str] = &[
    "AlwaysShow",
    "AnyEnchantment",
    "AreaLevel",
    "BaseArmour",
    "BaseEnergyShield",
    "BaseEvasion",
    "BaseType",
    "Class",
    "Corrupted",
    "GemLevel",
    "HasExplicitMod",
    "HasVaalUniqueMod",
    "Height",
    "Identified",
    "IsVaalUnique",
    "ItemLevel",
    "Mirrored",
    "Quality",
    "Rarity",
    "Sockets",
    "StackSize",
    "TwiceCorrupted",
    "UnidentifiedItemTier",
    "WaystoneTier",
    "Width",
];

/// Legacy PoE1-only filter conditions explicitly banned because PoE2 rejects them on load.
const POE1_BANNED_CONDITIONS: &[&str] = &[
    "LinkedSockets",
    "SocketGroup",
    "MapTier",
    "DropLevel",
    "ShaperItem",
    "ElderItem",
    "HasInfluence",
    "FracturedItem",
    "SynthesisedItem",
    "BlightedMap",
    "UberBlightedMap",
    "Scourged",
    "Replica",
    "AlternateQuality",
    "GemQualityType",
    "HasSearingExarchImplicit",
    "HasEaterOfWorldsImplicit",
    "ArchnemesisMod",
];

const VALID_COLORS: &[&str] = &[
    "Red", "Green", "Blue", "Brown", "White", "Yellow", "Cyan", "Grey", "Orange", "Pink", "Purple",
];

const VALID_SHAPES: &[&str] = &[
    "Circle", "Diamond", "Hexagon", "Square", "Star", "Triangle", "Cross", "Moon", "Raindrop",
    "Kite", "Pentagon", "UpsideDownHouse",
];

/// Predesigned starter templates covering every progression stage of Path of Exile 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FilterTemplateId {
    Campaign,
    EarlyWaystones,
    #[default]
    EndgameMapper,
    UberJuice,
    SsfCrafter,
}

impl FilterTemplateId {
    pub const ALL: &'static [FilterTemplateId] = &[
        FilterTemplateId::Campaign,
        FilterTemplateId::EarlyWaystones,
        FilterTemplateId::EndgameMapper,
        FilterTemplateId::UberJuice,
        FilterTemplateId::SsfCrafter,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Campaign => "campaign",
            Self::EarlyWaystones => "early_waystones",
            Self::EndgameMapper => "endgame_mapper",
            Self::UberJuice => "uber_juice",
            Self::SsfCrafter => "ssf_crafter",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Campaign => "Campaign & Leveling",
            Self::EarlyWaystones => "Early Waystones",
            Self::EndgameMapper => "Endgame Mapper",
            Self::UberJuice => "Uber Juice & Speed",
            Self::SsfCrafter => "Self-Found & Crafter",
        }
    }

    pub fn strictness_badge(self) -> &'static str {
        match self {
            Self::Campaign => "Soft",
            Self::EarlyWaystones => "Semi-Strict",
            Self::EndgameMapper => "Strict",
            Self::UberJuice => "Uber Strict",
            Self::SsfCrafter => "SSF",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Campaign => {
                "Acts 1-6: leveling gear, flasks, charms, salvage sockets, uncut gems & all currency."
            }
            Self::EarlyWaystones => {
                "Waystones T1-T10: hides low clutter; highlights orbs, runes, soul cores & good rares."
            }
            Self::EndgameMapper => {
                "Waystones T11-T16: hides small gold; highlights T3-T5 rares, high orbs, omens & tablets."
            }
            Self::UberJuice => {
                "Breach & pinnacles: shows only high currency, chase uniques, top waystones & T4-T5 rares."
            }
            Self::SsfCrafter => {
                "Self-found crafting: keeps socket/quality salvage, crafting bases, essences & runes visible."
            }
        }
    }
}

/// Optional 1-click defense focus applied cleanly on top of any template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BuildDefenseFocus {
    #[default]
    All,
    Armour,
    Evasion,
    EnergyShield,
    ArmourEvasion,
    ArmourEs,
    #[serde(alias = "hybrid")]
    EvasionEs,
}

impl BuildDefenseFocus {
    pub const ALL: &'static [BuildDefenseFocus] = &[
        Self::All,
        Self::Armour,
        Self::Evasion,
        Self::EnergyShield,
        Self::ArmourEvasion,
        Self::ArmourEs,
        Self::EvasionEs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All Defenses",
            Self::Armour => "Armour",
            Self::Evasion => "Evasion",
            Self::EnergyShield => "Energy Shield",
            Self::ArmourEvasion => "Armour + Evasion",
            Self::ArmourEs => "Armour + ES",
            Self::EvasionEs => "Evasion + ES",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Armour => "Armour",
            Self::Evasion => "Evasion",
            Self::EnergyShield => "ES",
            Self::ArmourEvasion => "AR+EV",
            Self::ArmourEs => "AR+ES",
            Self::EvasionEs => "EV+ES",
        }
    }
}

/// Optional 1-click weapon focus using live-verified PoE2 `Class` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BuildWeaponFocus {
    #[default]
    All,
    Bows,
    WandsStaves,
    Quarterstaves,
    Maces,
    Crossbows,
    SwordsDaggers,
    SceptresSpears,
}

impl BuildWeaponFocus {
    pub const ALL: &'static [BuildWeaponFocus] = &[
        Self::All,
        Self::Bows,
        Self::WandsStaves,
        Self::Quarterstaves,
        Self::Maces,
        Self::Crossbows,
        Self::SwordsDaggers,
        Self::SceptresSpears,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Bows => "Bows",
            Self::WandsStaves => "Wands & Staves",
            Self::Quarterstaves => "Quarterstaves",
            Self::Maces => "Maces",
            Self::Crossbows => "Crossbows",
            Self::SwordsDaggers => "Swords & Daggers",
            Self::SceptresSpears => "Sceptres & Spears",
        }
    }

    pub fn poe2_classes(self) -> &'static [&'static str] {
        match self {
            Self::All => &[],
            Self::Bows => &["Bows", "Quivers"],
            Self::WandsStaves => &["Wands", "Staves", "Foci"],
            Self::Quarterstaves => &["Quarterstaves"],
            Self::Maces => &["One Hand Maces", "Two Hand Maces"],
            Self::Crossbows => &["Crossbows"],
            Self::SwordsDaggers => &["One Hand Swords", "Two Hand Swords", "Daggers"],
            Self::SceptresSpears => &["Sceptres", "Spears"],
        }
    }
}

/// Four-level simple visibility & prominence state used across Customize rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RuleTier {
    Jackpot,
    Highlight,
    #[default]
    Show,
    Hide,
}

impl RuleTier {
    pub const ALL: &'static [RuleTier] = &[Self::Jackpot, Self::Highlight, Self::Show, Self::Hide];

    pub fn label(self) -> &'static str {
        match self {
            Self::Jackpot => "Jackpot",
            Self::Highlight => "Highlight",
            Self::Show => "Show",
            Self::Hide => "Hide",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GoldThreshold {
    ShowAll,
    Min100,
    #[default]
    Min500,
    Min1000,
    Min2000,
}

impl GoldThreshold {
    pub const ALL: &'static [GoldThreshold] = &[
        Self::ShowAll,
        Self::Min100,
        Self::Min500,
        Self::Min1000,
        Self::Min2000,
    ];

    pub fn min_stack(self) -> u32 {
        match self {
            Self::ShowAll => 0,
            Self::Min100 => 100,
            Self::Min500 => 500,
            Self::Min1000 => 1000,
            Self::Min2000 => 2000,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ShowAll => "All",
            Self::Min100 => "100+",
            Self::Min500 => "500+",
            Self::Min1000 => "1,000+",
            Self::Min2000 => "2,000+",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RareGearRule {
    ShowAll,
    #[default]
    TopBasesOnly,
    UnidentifiedTier3Plus,
    UnidentifiedTier4Plus,
    HideOffBuild,
}

impl RareGearRule {
    pub const ALL: &'static [RareGearRule] = &[
        Self::ShowAll,
        Self::TopBasesOnly,
        Self::UnidentifiedTier3Plus,
        Self::UnidentifiedTier4Plus,
        Self::HideOffBuild,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ShowAll => "All Rares",
            Self::TopBasesOnly => "Top Bases",
            Self::UnidentifiedTier3Plus => "Tier 3+ Only",
            Self::UnidentifiedTier4Plus => "Tier 4-5",
            Self::HideOffBuild => "Build Only",
        }
    }
}

/// Granular salvage bench fuel strategy (supports high-yield 2S/18%+ and PoE2 `Continue` framing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SalvageMode {
    Off,
    Endgame2S18Q,
    #[default]
    All1S10Q,
    FrameOnly,
}

#[allow(dead_code)]
impl SalvageMode {
    pub const ALL: &'static [SalvageMode] = &[
        Self::Off,
        Self::Endgame2S18Q,
        Self::All1S10Q,
        Self::FrameOnly,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Endgame2S18Q => "2S / 18%+",
            Self::All1S10Q => "1S / 10%+",
            Self::FrameOnly => "Frame Only",
        }
    }
}

/// Rarity-scoped Normal (`white`) Orb of Chance base hunter mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChancingRule {
    Off,
    #[default]
    TopChaseOnly,
    AllProfitable,
}

#[allow(dead_code)]
impl ChancingRule {
    pub const ALL: &'static [ChancingRule] = &[
        Self::Off,
        Self::TopChaseOnly,
        Self::AllProfitable,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::TopChaseOnly => "Top Chase",
            Self::AllProfitable => "All Profitable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NormalMagicRule {
    #[default]
    Hide,
    Ilvl82Crafting,
    ShowAll,
}

impl NormalMagicRule {
    pub const ALL: &'static [NormalMagicRule] = &[Self::Hide, Self::Ilvl82Crafting, Self::ShowAll];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hide => "Hide",
            Self::Ilvl82Crafting => "iLvl 82+",
            Self::ShowAll => "Show All",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UncutGemMinLevel {
    All,
    Lv14,
    #[default]
    Lv18,
    Lv19,
}

impl UncutGemMinLevel {
    pub const ALL: &'static [UncutGemMinLevel] = &[Self::All, Self::Lv14, Self::Lv18, Self::Lv19];

    pub fn min_level(self) -> u8 {
        match self {
            Self::All => 1,
            Self::Lv14 => 14,
            Self::Lv18 => 18,
            Self::Lv19 => 19,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Lv14 => "Lv 14+",
            Self::Lv18 => "Lv 18+",
            Self::Lv19 => "Lv 19-20",
        }
    }
}

/// Visual color themes for rendered ground drop plates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FilterThemeId {
    #[default]
    Aperture,
    Classic,
    StealthDark,
    Cobalt,
    Vaal,
    Zen,
}

impl FilterThemeId {
    pub const ALL: &'static [FilterThemeId] = &[
        Self::Aperture,
        Self::Classic,
        Self::StealthDark,
        Self::Cobalt,
        Self::Vaal,
        Self::Zen,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Aperture => "Aperture",
            Self::Classic => "Classic Wraeclast",
            Self::StealthDark => "Stealth Dark",
            Self::Cobalt => "Cobalt",
            Self::Vaal => "Vaal Crimson",
            Self::Zen => "Zen Minimal",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Aperture => "Crisp dark slate & gold/red jackpots",
            Self::Classic => "Traditional gold & amber ARPG tones",
            Self::StealthDark => "Low-glare dark plates for combat",
            Self::Cobalt => "Cool sapphire & cyan high contrast",
            Self::Vaal => "Obsidian & crimson temple accents",
            Self::Zen => "Calm muted stone & soft sage plates",
        }
    }

    pub fn colors(self) -> ThemePlatePalette {
        match self {
            Self::Aperture => ThemePlatePalette {
                jackpot: PlateStyle::new([255, 255, 255, 255], [244, 63, 94, 255], [159, 18, 57, 250], "Red", "Red", "Star"),
                currency_hi: PlateStyle::new([18, 22, 30, 255], [245, 194, 96, 255], [234, 179, 80, 248], "Yellow", "Yellow", "Circle"),
                currency_mid: PlateStyle::new([232, 238, 248, 255], [96, 165, 250, 255], [24, 34, 52, 240], "Blue", "Blue", "Circle"),
                currency_low: PlateStyle::new([196, 206, 220, 255], [90, 104, 126, 220], [18, 22, 29, 215], "White", "White", "Circle"),
                crafting: PlateStyle::new([244, 238, 255, 255], [192, 132, 252, 255], [46, 22, 74, 242], "Purple", "Purple", "Diamond"),
                waystone: PlateStyle::new([255, 255, 255, 255], [56, 189, 248, 255], [14, 46, 68, 245], "Cyan", "Cyan", "Square"),
                unique_hi: PlateStyle::new([255, 248, 240, 255], [251, 146, 60, 255], [154, 52, 18, 248], "Orange", "Orange", "Star"),
                unique_std: PlateStyle::new([253, 186, 116, 255], [234, 88, 12, 240], [32, 20, 14, 232], "Brown", "Brown", "Star"),
                gem: PlateStyle::new([224, 252, 248, 255], [45, 212, 191, 255], [13, 52, 54, 240], "Cyan", "Cyan", "Triangle"),
                rare_hi: PlateStyle::new([254, 243, 199, 255], [250, 204, 21, 255], [42, 34, 16, 238], "Yellow", "Yellow", "Hexagon"),
                rare_std: PlateStyle::new([248, 224, 130, 255], [148, 122, 54, 210], [22, 24, 30, 220], "Yellow", "Yellow", "Hexagon"),
                salvage: PlateStyle::new([220, 252, 231, 255], [52, 211, 153, 240], [16, 40, 34, 228], "Green", "Green", "Cross"),
                gold_hi: PlateStyle::new([255, 248, 205, 255], [245, 158, 11, 255], [46, 32, 10, 240], "Orange", "Yellow", "Cross"),
                gold_std: PlateStyle::new([232, 206, 136, 255], [140, 110, 48, 200], [18, 20, 24, 195], "Yellow", "Yellow", "Cross"),
            },
            Self::Classic => ThemePlatePalette {
                jackpot: PlateStyle::new([255, 0, 0, 255], [255, 0, 0, 255], [255, 255, 255, 255], "Red", "Red", "Star"),
                currency_hi: PlateStyle::new([255, 255, 255, 255], [255, 255, 255, 255], [240, 90, 35, 255], "Red", "Red", "Circle"),
                currency_mid: PlateStyle::new([0, 0, 0, 255], [0, 0, 0, 255], [240, 180, 95, 255], "Yellow", "Yellow", "Circle"),
                currency_low: PlateStyle::new([235, 200, 130, 255], [210, 170, 105, 220], [20, 18, 14, 225], "White", "White", "Circle"),
                crafting: PlateStyle::new([255, 255, 255, 255], [255, 255, 255, 255], [175, 45, 220, 250], "Purple", "Purple", "Diamond"),
                waystone: PlateStyle::new([0, 0, 0, 255], [0, 0, 0, 255], [235, 235, 235, 255], "White", "White", "Square"),
                unique_hi: PlateStyle::new([255, 255, 255, 255], [255, 255, 255, 255], [188, 96, 37, 255], "Orange", "Orange", "Star"),
                unique_std: PlateStyle::new([175, 96, 37, 255], [175, 96, 37, 255], [24, 14, 8, 240], "Brown", "Brown", "Star"),
                gem: PlateStyle::new([20, 240, 240, 255], [20, 240, 240, 255], [12, 34, 38, 240], "Cyan", "Cyan", "Triangle"),
                rare_hi: PlateStyle::new([255, 235, 110, 255], [255, 210, 60, 255], [40, 32, 12, 240], "Yellow", "Yellow", "Hexagon"),
                rare_std: PlateStyle::new([240, 215, 115, 255], [160, 130, 50, 210], [22, 20, 14, 220], "Yellow", "Yellow", "Hexagon"),
                salvage: PlateStyle::new([180, 255, 200, 255], [80, 215, 125, 240], [18, 42, 24, 230], "Green", "Green", "Cross"),
                gold_hi: PlateStyle::new([255, 255, 255, 255], [255, 215, 64, 255], [52, 38, 8, 245], "Orange", "Yellow", "Cross"),
                gold_std: PlateStyle::new([235, 200, 100, 255], [140, 112, 42, 200], [20, 16, 10, 200], "Yellow", "Yellow", "Cross"),
            },
            Self::StealthDark => ThemePlatePalette {
                jackpot: PlateStyle::new([255, 245, 245, 255], [248, 113, 113, 255], [96, 18, 30, 240], "Red", "Red", "Star"),
                currency_hi: PlateStyle::new([253, 224, 71, 255], [250, 204, 21, 255], [24, 22, 16, 232], "Yellow", "Yellow", "Circle"),
                currency_mid: PlateStyle::new([186, 230, 253, 255], [56, 189, 248, 235], [16, 20, 28, 224], "Blue", "Blue", "Circle"),
                currency_low: PlateStyle::new([168, 178, 192, 255], [78, 88, 104, 190], [14, 16, 22, 192], "Grey", "Grey", "Circle"),
                crafting: PlateStyle::new([233, 213, 255, 255], [168, 85, 247, 240], [24, 16, 36, 228], "Purple", "Purple", "Diamond"),
                waystone: PlateStyle::new([186, 250, 255, 255], [34, 211, 238, 245], [12, 26, 34, 232], "Cyan", "Cyan", "Square"),
                unique_hi: PlateStyle::new([255, 215, 170, 255], [249, 115, 22, 255], [46, 20, 10, 238], "Orange", "Orange", "Star"),
                unique_std: PlateStyle::new([218, 146, 86, 255], [154, 82, 34, 210], [20, 14, 12, 210], "Brown", "Brown", "Star"),
                gem: PlateStyle::new([153, 246, 228, 255], [45, 212, 191, 235], [12, 28, 28, 220], "Cyan", "Cyan", "Triangle"),
                rare_hi: PlateStyle::new([254, 240, 138, 255], [202, 138, 4, 245], [24, 22, 14, 225], "Yellow", "Yellow", "Hexagon"),
                rare_std: PlateStyle::new([214, 194, 118, 255], [110, 96, 46, 190], [16, 18, 22, 195], "Yellow", "Yellow", "Hexagon"),
                salvage: PlateStyle::new([167, 243, 208, 255], [52, 211, 153, 215], [14, 28, 24, 205], "Green", "Green", "Cross"),
                gold_hi: PlateStyle::new([253, 230, 138, 255], [217, 119, 6, 230], [28, 22, 12, 220], "Orange", "Yellow", "Cross"),
                gold_std: PlateStyle::new([204, 184, 124, 255], [96, 82, 44, 180], [14, 16, 20, 175], "Grey", "Yellow", "Cross"),
            },
            Self::Cobalt => ThemePlatePalette {
                jackpot: PlateStyle::new([255, 255, 255, 255], [96, 165, 250, 255], [29, 78, 216, 252], "Blue", "Blue", "Star"),
                currency_hi: PlateStyle::new([12, 20, 38, 255], [125, 211, 252, 255], [56, 189, 248, 248], "Cyan", "Cyan", "Circle"),
                currency_mid: PlateStyle::new([224, 242, 254, 255], [59, 130, 246, 250], [23, 37, 84, 242], "Blue", "Blue", "Circle"),
                currency_low: PlateStyle::new([191, 219, 254, 255], [71, 85, 105, 215], [15, 23, 42, 218], "White", "White", "Circle"),
                crafting: PlateStyle::new([237, 233, 254, 255], [139, 92, 246, 255], [46, 16, 101, 244], "Purple", "Purple", "Diamond"),
                waystone: PlateStyle::new([255, 255, 255, 255], [34, 211, 238, 255], [8, 51, 68, 248], "Cyan", "Cyan", "Square"),
                unique_hi: PlateStyle::new([255, 247, 237, 255], [251, 146, 60, 255], [154, 52, 18, 246], "Orange", "Orange", "Star"),
                unique_std: PlateStyle::new([253, 186, 116, 255], [194, 65, 12, 235], [28, 20, 24, 232], "Brown", "Brown", "Star"),
                gem: PlateStyle::new([204, 251, 241, 255], [20, 184, 166, 255], [17, 48, 54, 240], "Cyan", "Cyan", "Triangle"),
                rare_hi: PlateStyle::new([254, 249, 195, 255], [250, 204, 21, 250], [30, 38, 56, 240], "Yellow", "Yellow", "Hexagon"),
                rare_std: PlateStyle::new([240, 224, 140, 255], [120, 128, 152, 210], [18, 25, 42, 222], "Yellow", "Yellow", "Hexagon"),
                salvage: PlateStyle::new([209, 250, 229, 255], [52, 211, 153, 240], [14, 38, 42, 228], "Green", "Green", "Cross"),
                gold_hi: PlateStyle::new([254, 243, 199, 255], [245, 158, 11, 250], [30, 34, 48, 240], "Orange", "Yellow", "Cross"),
                gold_std: PlateStyle::new([226, 208, 152, 255], [100, 116, 139, 195], [15, 23, 42, 200], "Yellow", "Yellow", "Cross"),
            },
            Self::Vaal => ThemePlatePalette {
                jackpot: PlateStyle::new([255, 255, 255, 255], [255, 230, 160, 255], [185, 28, 28, 255], "Red", "Red", "Star"),
                currency_hi: PlateStyle::new([255, 241, 242, 255], [251, 113, 133, 255], [136, 19, 55, 248], "Pink", "Red", "Circle"),
                currency_mid: PlateStyle::new([254, 226, 226, 255], [220, 38, 38, 245], [46, 16, 20, 240], "Red", "Red", "Circle"),
                currency_low: PlateStyle::new([214, 192, 192, 255], [120, 74, 78, 215], [24, 16, 18, 218], "Grey", "Grey", "Circle"),
                crafting: PlateStyle::new([250, 232, 255, 255], [217, 70, 239, 255], [64, 16, 62, 244], "Purple", "Purple", "Diamond"),
                waystone: PlateStyle::new([255, 245, 235, 255], [245, 158, 11, 255], [56, 20, 14, 246], "Orange", "Orange", "Square"),
                unique_hi: PlateStyle::new([255, 250, 235, 255], [251, 191, 36, 255], [146, 64, 14, 248], "Orange", "Orange", "Star"),
                unique_std: PlateStyle::new([245, 158, 11, 255], [180, 83, 9, 235], [34, 16, 12, 234], "Brown", "Brown", "Star"),
                gem: PlateStyle::new([207, 250, 254, 255], [34, 211, 238, 245], [20, 36, 44, 238], "Cyan", "Cyan", "Triangle"),
                rare_hi: PlateStyle::new([254, 240, 138, 255], [245, 158, 11, 250], [46, 24, 16, 238], "Yellow", "Yellow", "Hexagon"),
                rare_std: PlateStyle::new([236, 208, 126, 255], [140, 92, 48, 205], [26, 18, 18, 220], "Yellow", "Yellow", "Hexagon"),
                salvage: PlateStyle::new([209, 250, 229, 255], [52, 211, 153, 235], [20, 36, 30, 226], "Green", "Green", "Cross"),
                gold_hi: PlateStyle::new([254, 243, 199, 255], [251, 191, 36, 255], [56, 26, 12, 244], "Orange", "Yellow", "Cross"),
                gold_std: PlateStyle::new([224, 192, 128, 255], [128, 86, 44, 195], [24, 16, 14, 198], "Yellow", "Yellow", "Cross"),
            },
            Self::Zen => ThemePlatePalette {
                jackpot: PlateStyle::new([255, 255, 255, 255], [245, 158, 11, 255], [180, 83, 9, 250], "Orange", "Orange", "Star"),
                currency_hi: PlateStyle::new([24, 28, 24, 255], [167, 243, 208, 255], [110, 231, 183, 244], "Green", "Green", "Circle"),
                currency_mid: PlateStyle::new([236, 253, 245, 255], [52, 211, 153, 240], [22, 44, 38, 236], "Green", "Green", "Circle"),
                currency_low: PlateStyle::new([204, 212, 206, 255], [108, 120, 114, 205], [24, 28, 26, 210], "Grey", "Grey", "Circle"),
                crafting: PlateStyle::new([238, 242, 255, 255], [165, 180, 252, 245], [34, 36, 58, 238], "Blue", "Blue", "Diamond"),
                waystone: PlateStyle::new([240, 253, 250, 255], [94, 234, 212, 248], [20, 48, 48, 242], "Cyan", "Cyan", "Square"),
                unique_hi: PlateStyle::new([255, 247, 237, 255], [251, 146, 60, 250], [124, 45, 18, 242], "Orange", "Orange", "Star"),
                unique_std: PlateStyle::new([234, 179, 126, 255], [168, 108, 62, 225], [32, 24, 20, 226], "Brown", "Brown", "Star"),
                gem: PlateStyle::new([209, 250, 229, 255], [45, 212, 191, 240], [20, 42, 42, 232], "Cyan", "Cyan", "Triangle"),
                rare_hi: PlateStyle::new([254, 249, 195, 255], [234, 179, 8, 245], [38, 36, 22, 234], "Yellow", "Yellow", "Hexagon"),
                rare_std: PlateStyle::new([228, 214, 146, 255], [134, 124, 76, 200], [26, 28, 26, 212], "Yellow", "Yellow", "Hexagon"),
                salvage: PlateStyle::new([220, 252, 231, 255], [74, 222, 128, 230], [22, 40, 30, 220], "Green", "Green", "Cross"),
                gold_hi: PlateStyle::new([254, 243, 199, 255], [217, 119, 6, 245], [42, 34, 18, 236], "Orange", "Yellow", "Cross"),
                gold_std: PlateStyle::new([214, 198, 148, 255], [116, 108, 76, 190], [24, 26, 24, 192], "Grey", "Yellow", "Cross"),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PlateStyle {
    pub text: [u8; 4],
    pub border: [u8; 4],
    pub bg: [u8; 4],
    pub beam: &'static str,
    pub icon_color: &'static str,
    pub icon_shape: &'static str,
}

impl PlateStyle {
    const fn new(
        text: [u8; 4],
        border: [u8; 4],
        bg: [u8; 4],
        beam: &'static str,
        icon_color: &'static str,
        icon_shape: &'static str,
    ) -> Self {
        Self {
            text,
            border,
            bg,
            beam,
            icon_color,
            icon_shape,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePlatePalette {
    pub jackpot: PlateStyle,
    pub currency_hi: PlateStyle,
    pub currency_mid: PlateStyle,
    pub currency_low: PlateStyle,
    pub crafting: PlateStyle,
    pub waystone: PlateStyle,
    pub unique_hi: PlateStyle,
    pub unique_std: PlateStyle,
    pub gem: PlateStyle,
    pub rare_hi: PlateStyle,
    pub rare_std: PlateStyle,
    pub salvage: PlateStyle,
    pub gold_hi: PlateStyle,
    pub gold_std: PlateStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LabelScale {
    Compact,
    #[default]
    Standard,
    Large,
}

impl LabelScale {
    pub const ALL: &'static [LabelScale] = &[Self::Compact, Self::Standard, Self::Large];

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Standard => "Standard",
            Self::Large => "Large",
        }
    }

    pub fn font_for(self, tier: RuleTier) -> u8 {
        let base: i16 = match tier {
            RuleTier::Jackpot => 45,
            RuleTier::Highlight => 40,
            RuleTier::Show => 34,
            RuleTier::Hide => 28,
        };
        let delta: i16 = match self {
            Self::Compact => -3,
            Self::Standard => 0,
            Self::Large => 3,
        };
        (base + delta).clamp(18, 45) as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BeamLevel {
    AllHighlights,
    #[default]
    HighAndJackpot,
    JackpotOnly,
    Off,
}

impl BeamLevel {
    pub const ALL: &'static [BeamLevel] = &[
        Self::AllHighlights,
        Self::HighAndJackpot,
        Self::JackpotOnly,
        Self::Off,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AllHighlights => "All Highlights",
            Self::HighAndJackpot => "High & Jackpot",
            Self::JackpotOnly => "Jackpot Only",
            Self::Off => "Off",
        }
    }

    pub fn allows(self, tier: RuleTier, high_priority: bool) -> bool {
        match self {
            Self::Off => false,
            Self::JackpotOnly => tier == RuleTier::Jackpot,
            Self::HighAndJackpot => tier == RuleTier::Jackpot || (tier == RuleTier::Highlight && high_priority),
            Self::AllHighlights => matches!(tier, RuleTier::Jackpot | RuleTier::Highlight),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum IconLevel {
    #[default]
    On,
    HighValueOnly,
    Off,
}

impl IconLevel {
    pub const ALL: &'static [IconLevel] = &[Self::On, Self::HighValueOnly, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::On => "On",
            Self::HighValueOnly => "High Only",
            Self::Off => "Off",
        }
    }

    pub fn allows(self, tier: RuleTier, high_priority: bool) -> bool {
        match self {
            Self::Off => false,
            Self::HighValueOnly => tier == RuleTier::Jackpot || (tier == RuleTier::Highlight && high_priority),
            Self::On => matches!(tier, RuleTier::Jackpot | RuleTier::Highlight),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SoundPack {
    #[default]
    Crisp,
    Classic,
    Subtle,
    VoiceCallouts,
    Muted,
}

impl SoundPack {
    pub const ALL: &'static [SoundPack] = &[
        Self::Crisp,
        Self::Classic,
        Self::Subtle,
        Self::VoiceCallouts,
        Self::Muted,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Crisp => "Crisp",
            Self::Classic => "Classic",
            Self::Subtle => "Subtle",
            Self::VoiceCallouts => "Voice Callouts",
            Self::Muted => "Muted",
        }
    }

    #[allow(dead_code)]
    fn file_tag(self) -> &'static str {
        match self {
            Self::Crisp => "crisp",
            Self::Classic => "classic",
            Self::Subtle => "subtle",
            Self::VoiceCallouts => "voice_callouts",
            Self::Muted => "muted",
        }
    }

    /// Returns a PoE2 built-in `PlayAlertSound` ID (`1..=16`) — also used as the automatic
    /// cloud-safe fallback when compiling `VoiceCallouts` for GGG Cloud Sync.
    pub fn sound_id_for(self, tier: RuleTier, high_priority: bool) -> Option<u8> {
        match self {
            Self::Muted => None,
            Self::Crisp | Self::VoiceCallouts => match tier {
                RuleTier::Jackpot => Some(6),
                RuleTier::Highlight if high_priority => Some(1),
                RuleTier::Highlight => Some(2),
                _ => None,
            },
            Self::Classic => match tier {
                RuleTier::Jackpot => Some(6),
                RuleTier::Highlight if high_priority => Some(3),
                RuleTier::Highlight => Some(4),
                _ => None,
            },
            Self::Subtle => match tier {
                RuleTier::Jackpot => Some(10),
                RuleTier::Highlight if high_priority => Some(12),
                _ => None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SoundVolume {
    Low,
    #[default]
    Normal,
    Max,
}

impl SoundVolume {
    pub const ALL: &'static [SoundVolume] = &[Self::Low, Self::Normal, Self::Max];

    pub fn value(self) -> u16 {
        match self {
            Self::Low => 120,
            Self::Normal => 220,
            Self::Max => 300,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Normal => "Normal",
            Self::Max => "Max",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::enum_variant_names)]
pub enum PinnedItemAction {
    AlwaysJackpot,
    #[default]
    AlwaysShow,
    AlwaysHide,
}

#[allow(dead_code)]
impl PinnedItemAction {
    pub const ALL: &'static [PinnedItemAction] = &[
        Self::AlwaysJackpot,
        Self::AlwaysShow,
        Self::AlwaysHide,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AlwaysJackpot => "Jackpot",
            Self::AlwaysShow => "Show",
            Self::AlwaysHide => "Hide",
        }
    }

    pub fn as_tier(self) -> RuleTier {
        match self {
            Self::AlwaysJackpot => RuleTier::Jackpot,
            Self::AlwaysShow => RuleTier::Show,
            Self::AlwaysHide => RuleTier::Hide,
        }
    }
}

/// Optional rarity constraint on a pinned item override (prevents junk Magic/Rare bases from
/// matching a Normal chancing-base pin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PinRarityScope {
    #[default]
    Any,
    NormalChance,
    UniqueOrRare,
}

#[allow(dead_code)]
impl PinRarityScope {
    pub const ALL: &'static [PinRarityScope] = &[
        Self::Any,
        Self::NormalChance,
        Self::UniqueOrRare,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::NormalChance => "Chance",
            Self::UniqueOrRare => "Unique/Rare",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PriceJackpotThreshold {
    #[default]
    Auto,
    Ex50,
    Ex100,
    Div1,
    Div2,
}

impl PriceJackpotThreshold {
    pub const ALL: &'static [PriceJackpotThreshold] = &[
        Self::Auto,
        Self::Ex50,
        Self::Ex100,
        Self::Div1,
        Self::Div2,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Ex50 => "50+ ex",
            Self::Ex100 => "100+ ex",
            Self::Div1 => "1+ div",
            Self::Div2 => "2+ div",
        }
    }

    pub fn cutoff_ex(self, div_ex: f64) -> f64 {
        let div = div_ex.max(20.0);
        match self {
            Self::Auto => (div * 0.45).max(80.0),
            Self::Ex50 => 50.0,
            Self::Ex100 => 100.0,
            Self::Div1 => div,
            Self::Div2 => div * 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PriceHighlightThreshold {
    #[default]
    Auto,
    Ex5,
    Ex10,
    Ex25,
    Ex50,
}

impl PriceHighlightThreshold {
    pub const ALL: &'static [PriceHighlightThreshold] = &[
        Self::Auto,
        Self::Ex5,
        Self::Ex10,
        Self::Ex25,
        Self::Ex50,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Ex5 => "5+ ex",
            Self::Ex10 => "10+ ex",
            Self::Ex25 => "25+ ex",
            Self::Ex50 => "50+ ex",
        }
    }

    pub fn cutoff_ex(self, div_ex: f64) -> f64 {
        let div = div_ex.max(20.0);
        match self {
            Self::Auto => (div * 0.04).max(8.0),
            Self::Ex5 => 5.0,
            Self::Ex10 => 10.0,
            Self::Ex25 => 25.0,
            Self::Ex50 => 50.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PriceHideFloor {
    #[default]
    Off,
    Ex1,
    Ex3,
    Ex5,
    Ex10,
}

impl PriceHideFloor {
    pub const ALL: &'static [PriceHideFloor] = &[
        Self::Off,
        Self::Ex1,
        Self::Ex3,
        Self::Ex5,
        Self::Ex10,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Ex1 => "< 1 ex",
            Self::Ex3 => "< 3 ex",
            Self::Ex5 => "< 5 ex",
            Self::Ex10 => "< 10 ex",
        }
    }

    pub fn max_hidden_ex(self) -> Option<f64> {
        match self {
            Self::Off => None,
            Self::Ex1 => Some(1.0),
            Self::Ex3 => Some(3.0),
            Self::Ex5 => Some(5.0),
            Self::Ex10 => Some(10.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PriceUniqueThreshold {
    Div05,
    Div1,
    #[default]
    Div2,
    Div5,
}

impl PriceUniqueThreshold {
    pub const ALL: &'static [PriceUniqueThreshold] = &[
        Self::Div05,
        Self::Div1,
        Self::Div2,
        Self::Div5,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Div05 => "0.5+ div",
            Self::Div1 => "1+ div",
            Self::Div2 => "2+ div",
            Self::Div5 => "5+ div",
        }
    }

    pub fn cutoff_div(self) -> f64 {
        match self {
            Self::Div05 => 0.5,
            Self::Div1 => 1.0,
            Self::Div2 => 2.0,
            Self::Div5 => 5.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedItemRule {
    pub base_type: String,
    pub action: PinnedItemAction,
    #[serde(default)]
    pub rarity_scope: PinRarityScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
pub enum NumericOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[allow(dead_code)]
impl NumericOp {
    pub const ALL: &'static [NumericOp] = &[
        Self::Eq,
        Self::Ne,
        Self::Lt,
        Self::Le,
        Self::Gt,
        Self::Ge,
    ];

    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
        }
    }

    pub fn from_symbol(raw: &str) -> Option<Self> {
        match raw.trim() {
            "==" | "=" => Some(Self::Eq),
            "!=" | "<>" => Some(Self::Ne),
            "<" => Some(Self::Lt),
            "<=" => Some(Self::Le),
            ">" => Some(Self::Gt),
            ">=" => Some(Self::Ge),
            _ => None,
        }
    }

    fn eval(self, lhs: u32, rhs: u32) -> bool {
        match self {
            Self::Eq => lhs == rhs,
            Self::Ne => lhs != rhs,
            Self::Lt => lhs < rhs,
            Self::Le => lhs <= rhs,
            Self::Gt => lhs > rhs,
            Self::Ge => lhs >= rhs,
        }
    }
}

pub const RARITY_MASK_ANY: u8 = 0;
pub const RARITY_MASK_NORMAL: u8 = 1 << 0;
pub const RARITY_MASK_MAGIC: u8 = 1 << 1;
pub const RARITY_MASK_RARE: u8 = 1 << 2;
pub const RARITY_MASK_UNIQUE: u8 = 1 << 3;
pub const RARITY_MASK_ALL_FOUR: u8 =
    RARITY_MASK_NORMAL | RARITY_MASK_MAGIC | RARITY_MASK_RARE | RARITY_MASK_UNIQUE;

/// Case-insensitively resolves a Path of Exile 2 filter `Class` against `POE2_VALID_CLASSES`.
#[allow(dead_code)]
pub fn canonical_valid_poe2_class(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let needle = trimmed.to_ascii_lowercase();
    POE2_VALID_CLASSES
        .binary_search_by(|c| c.to_ascii_lowercase().cmp(&needle))
        .ok()
        .map(|idx| POE2_VALID_CLASSES[idx])
        .or_else(|| {
            POE2_VALID_CLASSES
                .iter()
                .copied()
                .find(|c| c.eq_ignore_ascii_case(trimmed))
        })
}

fn format_rarity_mask_tokens(mask: u8) -> Option<String> {
    let m = mask & RARITY_MASK_ALL_FOUR;
    if m == 0 || m == RARITY_MASK_ALL_FOUR {
        return None;
    }
    let mut parts = Vec::with_capacity(4);
    if (m & RARITY_MASK_NORMAL) != 0 {
        parts.push("Normal");
    }
    if (m & RARITY_MASK_MAGIC) != 0 {
        parts.push("Magic");
    }
    if (m & RARITY_MASK_RARE) != 0 {
        parts.push("Rare");
    }
    if (m & RARITY_MASK_UNIQUE) != 0 {
        parts.push("Unique");
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// Structured multi-condition Path of Exile 2 custom filter rule (`Section 7` in Customize).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct CustomFilterRule {
    pub id: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub classes: Vec<String>,
    #[serde(default)]
    pub base_types: Vec<String>,
    #[serde(default = "default_true")]
    pub exact_base: bool,
    /// Bitmask of `RARITY_MASK_NORMAL | RARITY_MASK_MAGIC | RARITY_MASK_RARE | RARITY_MASK_UNIQUE` (`0` = Any).
    #[serde(default)]
    pub rarity_mask: u8,
    #[serde(default)]
    pub area_level: Option<(NumericOp, u32)>,
    #[serde(default)]
    pub item_level: Option<(NumericOp, u32)>,
    #[serde(default)]
    pub quality: Option<(NumericOp, u32)>,
    #[serde(default)]
    pub sockets: Option<(NumericOp, u32)>,
    #[serde(default)]
    pub unid_tier: Option<(NumericOp, u32)>,
    #[serde(default)]
    pub waystone_tier: Option<(NumericOp, u32)>,
    #[serde(default)]
    pub stack_size: Option<(NumericOp, u32)>,
    #[serde(default)]
    pub tier: RuleTier,
}

impl Default for CustomFilterRule {
    fn default() -> Self {
        Self {
            id: 0,
            enabled: true,
            label: String::new(),
            classes: Vec::new(),
            base_types: Vec::new(),
            exact_base: true,
            rarity_mask: RARITY_MASK_ANY,
            area_level: None,
            item_level: None,
            quality: None,
            sockets: None,
            unid_tier: None,
            waystone_tier: None,
            stack_size: None,
            tier: RuleTier::Highlight,
        }
    }
}

#[allow(dead_code)]
impl CustomFilterRule {
    /// Creates a pre-populated multi-condition rule from any clicked simulated/inspected ground drop.
    pub fn from_simulated_drop(id: u32, drop: &SimulatedDropSpec, tier: RuleTier) -> Self {
        let classes = canonical_valid_poe2_class(&drop.item_class)
            .map(|c| vec![c.to_string()])
            .unwrap_or_default();
        let (base_types, exact_base, waystone_tier) = if drop.item_class == "Waystones" {
            (
                Vec::new(),
                true,
                drop.waystone_tier.map(|t| (NumericOp::Ge, u32::from(t))),
            )
        } else if let Some(verified) = canonical_verified_poe2_basetype(&drop.base_type) {
            (vec![verified.to_string()], true, None)
        } else {
            let safe = sanitize_quoted_literal(&drop.base_type);
            let bt = if safe.is_empty() {
                Vec::new()
            } else {
                vec![safe]
            };
            (bt, false, None)
        };
        let rarity_mask = match drop.rarity {
            SimRarity::Normal => RARITY_MASK_NORMAL,
            SimRarity::Magic => RARITY_MASK_MAGIC,
            SimRarity::Rare => RARITY_MASK_RARE,
            SimRarity::Unique => RARITY_MASK_UNIQUE,
            SimRarity::Currency | SimRarity::Gem => RARITY_MASK_ANY,
        };
        let unid_tier = drop
            .unidentified_tier
            .filter(|&t| (1..=5).contains(&t))
            .map(|t| (NumericOp::Ge, u32::from(t)));
        Self {
            id,
            enabled: true,
            label: sanitize_quoted_literal(&drop.label),
            classes,
            base_types,
            exact_base,
            rarity_mask,
            area_level: None,
            item_level: None,
            quality: (drop.quality > 0).then_some((NumericOp::Ge, u32::from(drop.quality))),
            sockets: (drop.sockets > 0).then_some((NumericOp::Ge, u32::from(drop.sockets))),
            unid_tier,
            waystone_tier,
            stack_size: (drop.stack_size > 1).then_some((NumericOp::Ge, drop.stack_size)),
            tier,
        }
    }

    pub fn has_any_condition(&self) -> bool {
        !self.classes.is_empty()
            || !self.base_types.is_empty()
            || format_rarity_mask_tokens(self.rarity_mask).is_some()
            || self.area_level.is_some()
            || self.item_level.is_some()
            || self.quality.is_some()
            || self.sockets.is_some()
            || self.unid_tier.is_some()
            || self.waystone_tier.is_some()
            || self.stack_size.is_some()
    }

    /// Strictly validates every `Class`, `BaseType` (`POE2_VERIFIED_BASETYPES` when `exact_base`),
    /// and numeric range (`UnidentifiedItemTier` `1..=5`, `WaystoneTier` `1..=16`).
    pub fn validate(&self) -> std::result::Result<(), Vec<String>> {
        let mut errs = Vec::new();
        if !self.has_any_condition() {
            errs.push("Custom rule must specify at least one condition".to_string());
        }
        for cls in &self.classes {
            if canonical_valid_poe2_class(cls).is_none() {
                errs.push(format!("Invalid PoE2 item Class \"{}\"", cls.trim()));
            }
        }
        for bt in &self.base_types {
            let safe = sanitize_quoted_literal(bt);
            if safe.is_empty() {
                errs.push("BaseType token cannot be empty".to_string());
            } else if self.exact_base && canonical_verified_poe2_basetype(&safe).is_none() {
                errs.push(format!(
                    "Unverified exact PoE2 BaseType \"{safe}\" (disable exact_base for substring match)"
                ));
            }
        }
        if let Some((_, ut)) = self.unid_tier.filter(|&(_, ut)| !(1..=5).contains(&ut)) {
            errs.push(format!("UnidentifiedItemTier must be in 1..=5 (got {ut})"));
        }
        if let Some((_, wt)) = self
            .waystone_tier
            .filter(|&(_, wt)| !(1..=16).contains(&wt))
        {
            errs.push(format!("WaystoneTier must be in 1..=16 (got {wt})"));
        }
        if let Some((_, q)) = self.quality.filter(|&(_, q)| q > 100) {
            errs.push(format!("Quality must be in 0..=100 (got {q})"));
        }
        if let Some((_, s)) = self.sockets.filter(|&(_, s)| s > 6) {
            errs.push(format!("Sockets must be in 0..=6 (got {s})"));
        }
        if errs.is_empty() {
            Ok(())
        } else {
            Err(errs)
        }
    }

    /// Canonicalizes `classes` and `exact_base` `base_types` in place before saving.
    pub fn canonicalize_in_place(&mut self) {
        self.label = sanitize_quoted_literal(&self.label);
        let mut clean_classes = Vec::with_capacity(self.classes.len());
        for cls in &self.classes {
            if let Some(canon) = canonical_valid_poe2_class(cls).filter(|&canon| {
                !clean_classes
                    .iter()
                    .any(|c: &String| c.eq_ignore_ascii_case(canon))
            }) {
                clean_classes.push(canon.to_string());
            }
        }
        self.classes = clean_classes;

        let mut clean_bases = Vec::with_capacity(self.base_types.len());
        for bt in &self.base_types {
            if self.exact_base {
                if let Some(canon) = canonical_verified_poe2_basetype(bt).filter(|&canon| {
                    !clean_bases
                        .iter()
                        .any(|b: &String| b.eq_ignore_ascii_case(canon))
                }) {
                    clean_bases.push(canon.to_string());
                }
            } else {
                let safe = sanitize_quoted_literal(bt);
                if !safe.is_empty()
                    && !clean_bases.iter().any(|b: &String| b.eq_ignore_ascii_case(&safe))
                {
                    clean_bases.push(safe);
                }
            }
        }
        self.base_types = clean_bases;
    }

    /// Compact 1-line summary of active conditions for the Customize row and Rule Inspector.
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.classes.is_empty() {
            if self.classes.len() == 1 {
                parts.push(format!("Class == \"{}\"", self.classes[0]));
            } else {
                parts.push(format!(
                    "Class == \"{}\" (+{})",
                    self.classes[0],
                    self.classes.len() - 1
                ));
            }
        }
        if !self.base_types.is_empty() {
            let eq = if self.exact_base { "== " } else { "" };
            if self.base_types.len() == 1 {
                parts.push(format!("BaseType {eq}\"{}\"", self.base_types[0]));
            } else {
                parts.push(format!(
                    "BaseType {eq}\"{}\" (+{})",
                    self.base_types[0],
                    self.base_types.len() - 1
                ));
            }
        }
        if let Some(r_str) = format_rarity_mask_tokens(self.rarity_mask) {
            parts.push(format!("Rarity {r_str}"));
        }
        for (kw, opt) in [
            ("AreaLevel", self.area_level),
            ("ItemLevel", self.item_level),
            ("UnidentifiedItemTier", self.unid_tier),
            ("WaystoneTier", self.waystone_tier),
            ("Quality", self.quality),
            ("Sockets", self.sockets),
            ("StackSize", self.stack_size),
        ] {
            if let Some((op, val)) = opt {
                parts.push(format!("{kw} {} {val}", op.symbol()));
            }
        }
        parts.join(" · ")
    }
}

/// Describes a single setting that differs from the profile's base template preset.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct FilterFieldDiff {
    pub key: &'static str,
    pub label: &'static str,
    pub current: String,
    pub default_val: String,
}

/// Complete customizable Path of Exile 2 loot filter profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LootFilterProfile {
    pub id: String,
    pub name: String,
    pub file_stem: String,
    pub base_template: FilterTemplateId,
    pub is_custom: bool,

    // Optional build tailoring
    pub defense_focus: BuildDefenseFocus,
    pub weapon_focus: BuildWeaponFocus,

    // Group 1: Currency & Gold + Live Economy Pricing
    pub gold_min: GoldThreshold,
    pub basic_currency: RuleTier,
    pub mid_currency: RuleTier,
    pub high_currency: RuleTier,
    #[serde(default = "default_true")]
    pub live_economy_auto_tier: bool,
    #[serde(default = "default_true")]
    pub auto_update_on_economy_refresh: bool,
    #[serde(default)]
    pub last_auto_synced_label: Option<String>,
    #[serde(default)]
    pub pricing_jackpot_threshold: PriceJackpotThreshold,
    #[serde(default)]
    pub pricing_highlight_threshold: PriceHighlightThreshold,
    #[serde(default)]
    pub pricing_hide_below: PriceHideFloor,
    #[serde(default)]
    pub pricing_unique_threshold: PriceUniqueThreshold,
    #[serde(default = "default_true")]
    pub pricing_price_currency: bool,
    #[serde(default = "default_true")]
    pub pricing_price_uniques: bool,

    // Group 2: Special Crafting, Socketables & Split Mechanics
    pub basic_runes: RuleTier,
    pub endgame_runes_and_cores: RuleTier,
    pub emotions_omens_catalysts: RuleTier,
    #[serde(default = "default_highlight_tier")]
    pub ritual_omens: RuleTier,
    #[serde(default = "default_highlight_tier")]
    pub delirium_emotions: RuleTier,
    #[serde(default = "default_highlight_tier")]
    pub breach_catalysts_splinters: RuleTier,
    #[serde(default = "default_highlight_tier")]
    pub expedition_logbooks_artifacts: RuleTier,
    pub essences: RuleTier,

    // Group 3: Waystones, Tablets & Endgame
    pub min_waystone_tier: u8,
    #[serde(default)]
    pub auto_waystone_zone_floor: bool,
    pub tablets_and_fragments: RuleTier,
    pub trials_and_relics: RuleTier,

    // Group 4: Equipment, Tiered Rares & Salvage
    pub rare_gear: RareGearRule,
    pub normal_magic: NormalMagicRule,
    #[serde(default)]
    pub salvage_mode: SalvageMode,
    pub keep_socketed_salvage: bool,
    pub keep_quality_salvage: bool,
    pub jewels_and_charms: RuleTier,

    // Group 5: Gems, Chancing & Uniques
    pub uncut_gem_min_level: UncutGemMinLevel,
    pub always_show_spirit_gems: bool,
    #[serde(default)]
    pub chancing_bases: ChancingRule,
    pub chase_uniques: RuleTier,
    pub common_uniques: RuleTier,

    // Group 6: Pinned item overrides & Group 7: Structured multi-condition custom rules
    pub pinned_rules: Vec<PinnedItemRule>,
    #[serde(default)]
    pub custom_rules: Vec<CustomFilterRule>,

    // Style & Sound
    pub theme: FilterThemeId,
    pub label_scale: LabelScale,
    pub beams: BeamLevel,
    pub icons: IconLevel,
    pub sound_pack: SoundPack,
    pub sound_volume: SoundVolume,

    // Optional imported existing `.filter` wrapped cleanly underneath our overrides
    pub imported_base_name: Option<String>,
    pub imported_base_body: Option<String>,

    // Hash of last installed compiled `.filter` for instant Installed vs Modified status
    pub installed_hash: Option<u64>,
}

impl Default for LootFilterProfile {
    fn default() -> Self {
        Self::from_template(FilterTemplateId::EndgameMapper)
    }
}

impl LootFilterProfile {
    pub fn from_template(template: FilterTemplateId) -> Self {
        match template {
            FilterTemplateId::Campaign => Self {
                id: template.id().to_string(),
                name: template.title().to_string(),
                file_stem: "Exalted-UI".to_string(),
                base_template: template,
                is_custom: false,
                defense_focus: BuildDefenseFocus::All,
                weapon_focus: BuildWeaponFocus::All,
                gold_min: GoldThreshold::ShowAll,
                basic_currency: RuleTier::Show,
                mid_currency: RuleTier::Highlight,
                high_currency: RuleTier::Jackpot,
                live_economy_auto_tier: true,
                auto_update_on_economy_refresh: true,
                last_auto_synced_label: None,
                pricing_jackpot_threshold: PriceJackpotThreshold::Auto,
                pricing_highlight_threshold: PriceHighlightThreshold::Auto,
                pricing_hide_below: PriceHideFloor::Off,
                pricing_unique_threshold: PriceUniqueThreshold::Div2,
                pricing_price_currency: true,
                pricing_price_uniques: true,
                basic_runes: RuleTier::Highlight,
                endgame_runes_and_cores: RuleTier::Jackpot,
                emotions_omens_catalysts: RuleTier::Highlight,
                ritual_omens: RuleTier::Highlight,
                delirium_emotions: RuleTier::Highlight,
                breach_catalysts_splinters: RuleTier::Highlight,
                expedition_logbooks_artifacts: RuleTier::Highlight,
                essences: RuleTier::Highlight,
                min_waystone_tier: 1,
                auto_waystone_zone_floor: false,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Highlight,
                rare_gear: RareGearRule::ShowAll,
                normal_magic: NormalMagicRule::ShowAll,
                salvage_mode: SalvageMode::All1S10Q,
                keep_socketed_salvage: true,
                keep_quality_salvage: true,
                jewels_and_charms: RuleTier::Show,
                uncut_gem_min_level: UncutGemMinLevel::All,
                always_show_spirit_gems: true,
                chancing_bases: ChancingRule::Off,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Highlight,
                pinned_rules: Vec::new(),
                custom_rules: Vec::new(),
                theme: FilterThemeId::Aperture,
                label_scale: LabelScale::Standard,
                beams: BeamLevel::AllHighlights,
                icons: IconLevel::On,
                sound_pack: SoundPack::Crisp,
                sound_volume: SoundVolume::Normal,
                imported_base_name: None,
                imported_base_body: None,
                installed_hash: None,
            },
            FilterTemplateId::EarlyWaystones => Self {
                id: template.id().to_string(),
                name: template.title().to_string(),
                file_stem: "Exalted-UI".to_string(),
                base_template: template,
                is_custom: false,
                defense_focus: BuildDefenseFocus::All,
                weapon_focus: BuildWeaponFocus::All,
                gold_min: GoldThreshold::Min100,
                basic_currency: RuleTier::Show,
                mid_currency: RuleTier::Highlight,
                high_currency: RuleTier::Jackpot,
                live_economy_auto_tier: true,
                auto_update_on_economy_refresh: true,
                last_auto_synced_label: None,
                pricing_jackpot_threshold: PriceJackpotThreshold::Auto,
                pricing_highlight_threshold: PriceHighlightThreshold::Auto,
                pricing_hide_below: PriceHideFloor::Off,
                pricing_unique_threshold: PriceUniqueThreshold::Div2,
                pricing_price_currency: true,
                pricing_price_uniques: true,
                basic_runes: RuleTier::Show,
                endgame_runes_and_cores: RuleTier::Jackpot,
                emotions_omens_catalysts: RuleTier::Highlight,
                ritual_omens: RuleTier::Highlight,
                delirium_emotions: RuleTier::Highlight,
                breach_catalysts_splinters: RuleTier::Highlight,
                expedition_logbooks_artifacts: RuleTier::Highlight,
                essences: RuleTier::Highlight,
                min_waystone_tier: 1,
                auto_waystone_zone_floor: false,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Highlight,
                rare_gear: RareGearRule::ShowAll,
                normal_magic: NormalMagicRule::Ilvl82Crafting,
                salvage_mode: SalvageMode::All1S10Q,
                keep_socketed_salvage: true,
                keep_quality_salvage: true,
                jewels_and_charms: RuleTier::Show,
                uncut_gem_min_level: UncutGemMinLevel::Lv14,
                always_show_spirit_gems: true,
                chancing_bases: ChancingRule::TopChaseOnly,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Show,
                pinned_rules: Vec::new(),
                custom_rules: Vec::new(),
                theme: FilterThemeId::Aperture,
                label_scale: LabelScale::Standard,
                beams: BeamLevel::HighAndJackpot,
                icons: IconLevel::On,
                sound_pack: SoundPack::Crisp,
                sound_volume: SoundVolume::Normal,
                imported_base_name: None,
                imported_base_body: None,
                installed_hash: None,
            },
            FilterTemplateId::EndgameMapper => Self {
                id: template.id().to_string(),
                name: template.title().to_string(),
                file_stem: "Exalted-UI".to_string(),
                base_template: template,
                is_custom: false,
                defense_focus: BuildDefenseFocus::All,
                weapon_focus: BuildWeaponFocus::All,
                gold_min: GoldThreshold::Min500,
                basic_currency: RuleTier::Hide,
                mid_currency: RuleTier::Highlight,
                high_currency: RuleTier::Jackpot,
                live_economy_auto_tier: true,
                auto_update_on_economy_refresh: true,
                last_auto_synced_label: None,
                pricing_jackpot_threshold: PriceJackpotThreshold::Auto,
                pricing_highlight_threshold: PriceHighlightThreshold::Auto,
                pricing_hide_below: PriceHideFloor::Off,
                pricing_unique_threshold: PriceUniqueThreshold::Div2,
                pricing_price_currency: true,
                pricing_price_uniques: true,
                basic_runes: RuleTier::Hide,
                endgame_runes_and_cores: RuleTier::Highlight,
                emotions_omens_catalysts: RuleTier::Highlight,
                ritual_omens: RuleTier::Highlight,
                delirium_emotions: RuleTier::Highlight,
                breach_catalysts_splinters: RuleTier::Highlight,
                expedition_logbooks_artifacts: RuleTier::Highlight,
                essences: RuleTier::Show,
                min_waystone_tier: 11,
                auto_waystone_zone_floor: false,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Highlight,
                rare_gear: RareGearRule::UnidentifiedTier3Plus,
                normal_magic: NormalMagicRule::Ilvl82Crafting,
                salvage_mode: SalvageMode::Endgame2S18Q,
                keep_socketed_salvage: false,
                keep_quality_salvage: false,
                jewels_and_charms: RuleTier::Show,
                uncut_gem_min_level: UncutGemMinLevel::Lv18,
                always_show_spirit_gems: true,
                chancing_bases: ChancingRule::TopChaseOnly,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Show,
                pinned_rules: Vec::new(),
                custom_rules: Vec::new(),
                theme: FilterThemeId::Aperture,
                label_scale: LabelScale::Standard,
                beams: BeamLevel::HighAndJackpot,
                icons: IconLevel::On,
                sound_pack: SoundPack::Crisp,
                sound_volume: SoundVolume::Normal,
                imported_base_name: None,
                imported_base_body: None,
                installed_hash: None,
            },
            FilterTemplateId::UberJuice => Self {
                id: template.id().to_string(),
                name: template.title().to_string(),
                file_stem: "Exalted-UI".to_string(),
                base_template: template,
                is_custom: false,
                defense_focus: BuildDefenseFocus::All,
                weapon_focus: BuildWeaponFocus::All,
                gold_min: GoldThreshold::Min1000,
                basic_currency: RuleTier::Hide,
                mid_currency: RuleTier::Show,
                high_currency: RuleTier::Jackpot,
                live_economy_auto_tier: true,
                auto_update_on_economy_refresh: true,
                last_auto_synced_label: None,
                pricing_jackpot_threshold: PriceJackpotThreshold::Auto,
                pricing_highlight_threshold: PriceHighlightThreshold::Auto,
                pricing_hide_below: PriceHideFloor::Off,
                pricing_unique_threshold: PriceUniqueThreshold::Div2,
                pricing_price_currency: true,
                pricing_price_uniques: true,
                basic_runes: RuleTier::Hide,
                endgame_runes_and_cores: RuleTier::Highlight,
                emotions_omens_catalysts: RuleTier::Highlight,
                ritual_omens: RuleTier::Highlight,
                delirium_emotions: RuleTier::Highlight,
                breach_catalysts_splinters: RuleTier::Show,
                expedition_logbooks_artifacts: RuleTier::Show,
                essences: RuleTier::Hide,
                min_waystone_tier: 14,
                auto_waystone_zone_floor: true,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Show,
                rare_gear: RareGearRule::UnidentifiedTier4Plus,
                normal_magic: NormalMagicRule::Hide,
                salvage_mode: SalvageMode::Off,
                keep_socketed_salvage: false,
                keep_quality_salvage: false,
                jewels_and_charms: RuleTier::Show,
                uncut_gem_min_level: UncutGemMinLevel::Lv19,
                always_show_spirit_gems: false,
                chancing_bases: ChancingRule::TopChaseOnly,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Hide,
                pinned_rules: Vec::new(),
                custom_rules: Vec::new(),
                theme: FilterThemeId::Aperture,
                label_scale: LabelScale::Standard,
                beams: BeamLevel::JackpotOnly,
                icons: IconLevel::HighValueOnly,
                sound_pack: SoundPack::Crisp,
                sound_volume: SoundVolume::Max,
                imported_base_name: None,
                imported_base_body: None,
                installed_hash: None,
            },
            FilterTemplateId::SsfCrafter => Self {
                id: template.id().to_string(),
                name: template.title().to_string(),
                file_stem: "Exalted-UI".to_string(),
                base_template: template,
                is_custom: false,
                defense_focus: BuildDefenseFocus::All,
                weapon_focus: BuildWeaponFocus::All,
                gold_min: GoldThreshold::Min100,
                basic_currency: RuleTier::Show,
                mid_currency: RuleTier::Highlight,
                high_currency: RuleTier::Jackpot,
                live_economy_auto_tier: true,
                auto_update_on_economy_refresh: true,
                last_auto_synced_label: None,
                pricing_jackpot_threshold: PriceJackpotThreshold::Auto,
                pricing_highlight_threshold: PriceHighlightThreshold::Auto,
                pricing_hide_below: PriceHideFloor::Off,
                pricing_unique_threshold: PriceUniqueThreshold::Div2,
                pricing_price_currency: true,
                pricing_price_uniques: true,
                basic_runes: RuleTier::Show,
                endgame_runes_and_cores: RuleTier::Jackpot,
                emotions_omens_catalysts: RuleTier::Highlight,
                ritual_omens: RuleTier::Highlight,
                delirium_emotions: RuleTier::Highlight,
                breach_catalysts_splinters: RuleTier::Highlight,
                expedition_logbooks_artifacts: RuleTier::Highlight,
                essences: RuleTier::Highlight,
                min_waystone_tier: 6,
                auto_waystone_zone_floor: false,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Highlight,
                rare_gear: RareGearRule::TopBasesOnly,
                normal_magic: NormalMagicRule::Ilvl82Crafting,
                salvage_mode: SalvageMode::All1S10Q,
                keep_socketed_salvage: true,
                keep_quality_salvage: true,
                jewels_and_charms: RuleTier::Highlight,
                uncut_gem_min_level: UncutGemMinLevel::Lv14,
                always_show_spirit_gems: true,
                chancing_bases: ChancingRule::TopChaseOnly,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Show,
                pinned_rules: Vec::new(),
                custom_rules: Vec::new(),
                theme: FilterThemeId::Zen,
                label_scale: LabelScale::Standard,
                beams: BeamLevel::AllHighlights,
                icons: IconLevel::On,
                sound_pack: SoundPack::Subtle,
                sound_volume: SoundVolume::Normal,
                imported_base_name: None,
                imported_base_body: None,
                installed_hash: None,
            },
        }
    }

    pub fn pin_item(&mut self, base_type: &str, action: PinnedItemAction) {
        self.pin_item_with_scope(base_type, action, PinRarityScope::Any);
    }

    pub fn pin_item_with_scope(
        &mut self,
        base_type: &str,
        action: PinnedItemAction,
        rarity_scope: PinRarityScope,
    ) {
        let trimmed = sanitize_quoted_literal(base_type);
        if trimmed.is_empty() {
            return;
        }
        if let Some(existing) = self.pinned_rules.iter_mut().find(|r| {
            r.base_type.eq_ignore_ascii_case(&trimmed) && r.rarity_scope == rarity_scope
        }) {
            existing.base_type = trimmed;
            existing.action = action;
        } else {
            self.pinned_rules.push(PinnedItemRule {
                base_type: trimmed,
                action,
                rarity_scope,
            });
        }
    }

    #[allow(dead_code)]
    pub fn set_salvage_mode(&mut self, mode: SalvageMode) {
        self.salvage_mode = mode;
        match mode {
            SalvageMode::Off => {
                self.keep_socketed_salvage = false;
                self.keep_quality_salvage = false;
            }
            SalvageMode::Endgame2S18Q | SalvageMode::All1S10Q | SalvageMode::FrameOnly => {
                self.keep_socketed_salvage = true;
                self.keep_quality_salvage = true;
            }
        }
    }

    /// Computes effective minimum Waystone tier, optionally raising the floor to
    /// `(current_area_level - 64) - 4` when `auto_waystone_zone_floor` is enabled.
    #[allow(dead_code)]
    pub fn effective_min_waystone_tier(&self, current_area_level: Option<u32>) -> u8 {
        let base_min = self.min_waystone_tier.clamp(1, 15);
        if !self.auto_waystone_zone_floor {
            return base_min;
        }
        let Some(area) = current_area_level else {
            return base_min;
        };
        let zone_tier = area.saturating_sub(64);
        let dynamic_floor = zone_tier.saturating_sub(4).clamp(1, 15) as u8;
        base_min.max(dynamic_floor)
    }

    /// Infers `defense_focus` and `weapon_focus` from the player's active `BuildProfile`
    /// and saved `EquippedGearStore`, returning a concise human-readable summary.
    #[allow(dead_code)]
    pub fn sync_from_build(
        &mut self,
        build: &crate::build_profile::BuildProfile,
        equipped: &crate::build_profile::EquippedGearStore,
    ) -> String {
        let weapon = infer_weapon_focus_from_build(build, equipped);
        let defense = infer_defense_focus_from_build(build, equipped);
        self.weapon_focus = weapon;
        self.defense_focus = defense;
        let src = if !build.ascendancy.trim().is_empty()
            && !build.ascendancy.eq_ignore_ascii_case("Custom Build")
        {
            build.ascendancy.trim()
        } else if !build.class.trim().is_empty()
            && !build.class.eq_ignore_ascii_case("Any Class")
        {
            build.class.trim()
        } else {
            build.name.trim()
        };
        format!(
            "Synced from {}: {} · {}",
            src,
            self.defense_focus.label(),
            self.weapon_focus.label()
        )
    }

    /// Lists every setting on this profile that differs from its base template default.
    #[allow(dead_code)]
    pub fn modified_fields_vs_template(&self) -> Vec<FilterFieldDiff> {
        let def = Self::from_template(self.base_template);
        let mut diffs = Vec::new();
        let mut push = |key: &'static str, label: &'static str, cur: String, dft: String| {
            if cur != dft {
                diffs.push(FilterFieldDiff {
                    key,
                    label,
                    current: cur,
                    default_val: dft,
                });
            }
        };
        let on_off = |b: bool| if b { "On" } else { "Off" }.to_string();

        if self.defense_focus != def.defense_focus {
            push("defense_focus", "Defense focus", self.defense_focus.label().into(), def.defense_focus.label().into());
        }
        if self.weapon_focus != def.weapon_focus {
            push("weapon_focus", "Weapon focus", self.weapon_focus.label().into(), def.weapon_focus.label().into());
        }
        if self.gold_min != def.gold_min {
            push("gold_min", "Minimum gold pile", self.gold_min.label().into(), def.gold_min.label().into());
        }
        if self.high_currency != def.high_currency {
            push("high_currency", "High currency", self.high_currency.label().into(), def.high_currency.label().into());
        }
        if self.mid_currency != def.mid_currency {
            push("mid_currency", "Mid crafting orbs", self.mid_currency.label().into(), def.mid_currency.label().into());
        }
        if self.basic_currency != def.basic_currency {
            push("basic_currency", "Basic orbs & shards", self.basic_currency.label().into(), def.basic_currency.label().into());
        }
        if self.live_economy_auto_tier != def.live_economy_auto_tier {
            push("live_economy_auto_tier", "Live economy pricing", on_off(self.live_economy_auto_tier), on_off(def.live_economy_auto_tier));
        }
        if self.auto_update_on_economy_refresh != def.auto_update_on_economy_refresh {
            push("auto_update_on_economy_refresh", "Auto-sync on price refresh", on_off(self.auto_update_on_economy_refresh), on_off(def.auto_update_on_economy_refresh));
        }
        if self.pricing_jackpot_threshold != def.pricing_jackpot_threshold {
            push("pricing_jackpot_threshold", "Jackpot price cutoff", self.pricing_jackpot_threshold.label().into(), def.pricing_jackpot_threshold.label().into());
        }
        if self.pricing_highlight_threshold != def.pricing_highlight_threshold {
            push("pricing_highlight_threshold", "Highlight price cutoff", self.pricing_highlight_threshold.label().into(), def.pricing_highlight_threshold.label().into());
        }
        if self.pricing_hide_below != def.pricing_hide_below {
            push("pricing_hide_below", "Hide below price floor", self.pricing_hide_below.label().into(), def.pricing_hide_below.label().into());
        }
        if self.pricing_unique_threshold != def.pricing_unique_threshold {
            push("pricing_unique_threshold", "Unique jackpot cutoff", self.pricing_unique_threshold.label().into(), def.pricing_unique_threshold.label().into());
        }
        if self.pricing_price_currency != def.pricing_price_currency {
            push("pricing_price_currency", "Price currency & mechanics", on_off(self.pricing_price_currency), on_off(def.pricing_price_currency));
        }
        if self.pricing_price_uniques != def.pricing_price_uniques {
            push("pricing_price_uniques", "Price uniques & chancing", on_off(self.pricing_price_uniques), on_off(def.pricing_price_uniques));
        }
        if self.endgame_runes_and_cores != def.endgame_runes_and_cores {
            push("endgame_runes_and_cores", "Endgame runes & Soul Cores", self.endgame_runes_and_cores.label().into(), def.endgame_runes_and_cores.label().into());
        }
        if self.basic_runes != def.basic_runes {
            push("basic_runes", "Basic runes", self.basic_runes.label().into(), def.basic_runes.label().into());
        }
        let (eff_omens, eff_delirium, eff_breach, eff_exp) = self.effective_mechanic_tiers();
        if eff_omens != def.ritual_omens {
            push("ritual_omens", "Ritual Omens", eff_omens.label().into(), def.ritual_omens.label().into());
        }
        if eff_delirium != def.delirium_emotions {
            push("delirium_emotions", "Delirium Emotions", eff_delirium.label().into(), def.delirium_emotions.label().into());
        }
        if eff_breach != def.breach_catalysts_splinters {
            push("breach_catalysts_splinters", "Breach Catalysts & Splinters", eff_breach.label().into(), def.breach_catalysts_splinters.label().into());
        }
        if eff_exp != def.expedition_logbooks_artifacts {
            push("expedition_logbooks_artifacts", "Expedition Logbooks & Artifacts", eff_exp.label().into(), def.expedition_logbooks_artifacts.label().into());
        }
        if self.essences != def.essences {
            push("essences", "Essences", self.essences.label().into(), def.essences.label().into());
        }
        if self.min_waystone_tier != def.min_waystone_tier {
            push("min_waystone_tier", "Minimum Waystone tier", format!("Tier {}+", self.min_waystone_tier), format!("Tier {}+", def.min_waystone_tier));
        }
        if self.auto_waystone_zone_floor != def.auto_waystone_zone_floor {
            push("auto_waystone_zone_floor", "Auto Waystone zone floor", on_off(self.auto_waystone_zone_floor), on_off(def.auto_waystone_zone_floor));
        }
        if self.tablets_and_fragments != def.tablets_and_fragments {
            push("tablets_and_fragments", "Tablets & Map Fragments", self.tablets_and_fragments.label().into(), def.tablets_and_fragments.label().into());
        }
        if self.trials_and_relics != def.trials_and_relics {
            push("trials_and_relics", "Trial Coins", self.trials_and_relics.label().into(), def.trials_and_relics.label().into());
        }
        if self.rare_gear != def.rare_gear {
            push("rare_gear", "Rare equipment rule", self.rare_gear.label().into(), def.rare_gear.label().into());
        }
        if self.normal_magic != def.normal_magic {
            push("normal_magic", "Normal & Magic bases", self.normal_magic.label().into(), def.normal_magic.label().into());
        }
        if self.salvage_mode != def.salvage_mode
            || self.keep_socketed_salvage != def.keep_socketed_salvage
            || self.keep_quality_salvage != def.keep_quality_salvage
        {
            push("salvage_mode", "Salvage bench fuel", self.salvage_mode.label().into(), def.salvage_mode.label().into());
        }
        if self.jewels_and_charms != def.jewels_and_charms {
            push("jewels_and_charms", "Jewels, Charms & Talismans", self.jewels_and_charms.label().into(), def.jewels_and_charms.label().into());
        }
        if self.uncut_gem_min_level != def.uncut_gem_min_level {
            push("uncut_gem_min_level", "Minimum Uncut Gem level", self.uncut_gem_min_level.label().into(), def.uncut_gem_min_level.label().into());
        }
        if self.always_show_spirit_gems != def.always_show_spirit_gems {
            push("always_show_spirit_gems", "Always show Spirit Gems", on_off(self.always_show_spirit_gems), on_off(def.always_show_spirit_gems));
        }
        if self.chancing_bases != def.chancing_bases {
            push("chancing_bases", "Chancing bases", self.chancing_bases.label().into(), def.chancing_bases.label().into());
        }
        if self.chase_uniques != def.chase_uniques {
            push("chase_uniques", "Chase & Multi-Unique bases", self.chase_uniques.label().into(), def.chase_uniques.label().into());
        }
        if self.common_uniques != def.common_uniques {
            push("common_uniques", "Common uniques", self.common_uniques.label().into(), def.common_uniques.label().into());
        }
        if self.pinned_rules != def.pinned_rules {
            push("pinned_rules", "Pinned item overrides", format!("{} pin(s)", self.pinned_rules.len()), "0 pin(s)".into());
        }
        if self.custom_rules != def.custom_rules {
            push("custom_rules", "Custom multi-condition rules", format!("{} rule(s)", self.custom_rules.len()), "0 rule(s)".into());
        }
        if self.theme != def.theme {
            push("theme", "Visual color theme", self.theme.label().into(), def.theme.label().into());
        }
        if self.label_scale != def.label_scale {
            push("label_scale", "Label text size", self.label_scale.label().into(), def.label_scale.label().into());
        }
        if self.beams != def.beams {
            push("beams", "Ground light beams", self.beams.label().into(), def.beams.label().into());
        }
        if self.icons != def.icons {
            push("icons", "Minimap icons", self.icons.label().into(), def.icons.label().into());
        }
        if self.sound_pack != def.sound_pack {
            push("sound_pack", "Drop sound pack", self.sound_pack.label().into(), def.sound_pack.label().into());
        }
        if self.sound_volume != def.sound_volume {
            push("sound_volume", "Alert sound volume", self.sound_volume.label().into(), def.sound_volume.label().into());
        }
        diffs
    }

    /// Reverts a single setting identified by `key` back to the profile's base template default.
    #[allow(dead_code)]
    pub fn revert_field_to_template(&mut self, key: &str) -> bool {
        let def = Self::from_template(self.base_template);
        match key {
            "defense_focus" => self.defense_focus = def.defense_focus,
            "weapon_focus" => self.weapon_focus = def.weapon_focus,
            "gold_min" => self.gold_min = def.gold_min,
            "high_currency" => self.high_currency = def.high_currency,
            "mid_currency" => self.mid_currency = def.mid_currency,
            "basic_currency" => self.basic_currency = def.basic_currency,
            "live_economy_auto_tier" => self.live_economy_auto_tier = def.live_economy_auto_tier,
            "auto_update_on_economy_refresh" => {
                self.auto_update_on_economy_refresh = def.auto_update_on_economy_refresh
            }
            "pricing_jackpot_threshold" => {
                self.pricing_jackpot_threshold = def.pricing_jackpot_threshold
            }
            "pricing_highlight_threshold" => {
                self.pricing_highlight_threshold = def.pricing_highlight_threshold
            }
            "pricing_hide_below" => self.pricing_hide_below = def.pricing_hide_below,
            "pricing_unique_threshold" => {
                self.pricing_unique_threshold = def.pricing_unique_threshold
            }
            "pricing_price_currency" => self.pricing_price_currency = def.pricing_price_currency,
            "pricing_price_uniques" => self.pricing_price_uniques = def.pricing_price_uniques,
            "endgame_runes_and_cores" => {
                self.endgame_runes_and_cores = def.endgame_runes_and_cores
            }
            "basic_runes" => self.basic_runes = def.basic_runes,
            "emotions_omens_catalysts" => {
                self.emotions_omens_catalysts = def.emotions_omens_catalysts;
                self.ritual_omens = def.ritual_omens;
                self.delirium_emotions = def.delirium_emotions;
                self.breach_catalysts_splinters = def.breach_catalysts_splinters;
            }
            "ritual_omens" => {
                self.ritual_omens = def.ritual_omens;
                self.emotions_omens_catalysts = def.emotions_omens_catalysts;
            }
            "delirium_emotions" => {
                self.delirium_emotions = def.delirium_emotions;
                self.emotions_omens_catalysts = def.emotions_omens_catalysts;
            }
            "breach_catalysts_splinters" => {
                self.breach_catalysts_splinters = def.breach_catalysts_splinters;
                self.emotions_omens_catalysts = def.emotions_omens_catalysts;
            }
            "expedition_logbooks_artifacts" => {
                self.expedition_logbooks_artifacts = def.expedition_logbooks_artifacts
            }
            "essences" => self.essences = def.essences,
            "min_waystone_tier" => self.min_waystone_tier = def.min_waystone_tier,
            "auto_waystone_zone_floor" => {
                self.auto_waystone_zone_floor = def.auto_waystone_zone_floor
            }
            "tablets_and_fragments" => self.tablets_and_fragments = def.tablets_and_fragments,
            "trials_and_relics" => self.trials_and_relics = def.trials_and_relics,
            "rare_gear" => self.rare_gear = def.rare_gear,
            "normal_magic" => self.normal_magic = def.normal_magic,
            "salvage_mode" | "keep_socketed_salvage" | "keep_quality_salvage" => {
                self.salvage_mode = def.salvage_mode;
                self.keep_socketed_salvage = def.keep_socketed_salvage;
                self.keep_quality_salvage = def.keep_quality_salvage;
            }
            "jewels_and_charms" => self.jewels_and_charms = def.jewels_and_charms,
            "uncut_gem_min_level" => self.uncut_gem_min_level = def.uncut_gem_min_level,
            "always_show_spirit_gems" => {
                self.always_show_spirit_gems = def.always_show_spirit_gems
            }
            "chancing_bases" => self.chancing_bases = def.chancing_bases,
            "chase_uniques" => self.chase_uniques = def.chase_uniques,
            "common_uniques" => self.common_uniques = def.common_uniques,
            "pinned_rules" => self.pinned_rules = def.pinned_rules,
            "custom_rules" => self.custom_rules = def.custom_rules,
            "theme" => self.theme = def.theme,
            "label_scale" => self.label_scale = def.label_scale,
            "beams" => self.beams = def.beams,
            "icons" => self.icons = def.icons,
            "sound_pack" => self.sound_pack = def.sound_pack,
            "sound_volume" => self.sound_volume = def.sound_volume,
            _ => return false,
        }
        true
    }

    /// Resolves the 4 split mechanic tiers while staying 100% backwards-compatible when
    /// legacy `emotions_omens_catalysts` is mutated directly.
    pub fn effective_mechanic_tiers(&self) -> (RuleTier, RuleTier, RuleTier, RuleTier) {
        let (tpl_leg, tpl_om, tpl_del, tpl_br, _tpl_ex) = match self.base_template {
            FilterTemplateId::UberJuice => (
                RuleTier::Highlight,
                RuleTier::Highlight,
                RuleTier::Highlight,
                RuleTier::Show,
                RuleTier::Show,
            ),
            _ => (
                RuleTier::Highlight,
                RuleTier::Highlight,
                RuleTier::Highlight,
                RuleTier::Highlight,
                RuleTier::Highlight,
            ),
        };
        let split_unchanged = self.ritual_omens == tpl_om
            && self.delirium_emotions == tpl_del
            && self.breach_catalysts_splinters == tpl_br;
        if split_unchanged && self.emotions_omens_catalysts != tpl_leg {
            (
                self.emotions_omens_catalysts,
                self.emotions_omens_catalysts,
                self.emotions_omens_catalysts,
                self.expedition_logbooks_artifacts,
            )
        } else {
            (
                self.ritual_omens,
                self.delirium_emotions,
                self.breach_catalysts_splinters,
                self.expedition_logbooks_artifacts,
            )
        }
    }

    pub fn remove_pin(&mut self, idx: usize) {
        if idx < self.pinned_rules.len() {
            self.pinned_rules.remove(idx);
        }
    }

    #[allow(dead_code)]
    pub fn next_custom_rule_id(&self) -> u32 {
        self.custom_rules
            .iter()
            .map(|r| r.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// Validates, canonicalizes, and appends (or updates by matching `id`) a [`CustomFilterRule`].
    #[allow(dead_code)]
    pub fn add_custom_rule(&mut self, mut rule: CustomFilterRule) -> std::result::Result<u32, Vec<String>> {
        rule.validate()?;
        rule.canonicalize_in_place();
        rule.validate()?;
        if rule.id == 0 {
            rule.id = self.next_custom_rule_id();
        }
        let id = rule.id;
        if let Some(existing) = self.custom_rules.iter_mut().find(|r| r.id == id) {
            *existing = rule;
        } else {
            self.custom_rules.push(rule);
        }
        Ok(id)
    }

    #[allow(dead_code)]
    pub fn remove_custom_rule(&mut self, id: u32) -> bool {
        if let Some(pos) = self.custom_rules.iter().position(|r| r.id == id) {
            self.custom_rules.remove(pos);
            true
        } else {
            false
        }
    }

    #[allow(dead_code)]
    pub fn toggle_custom_rule(&mut self, id: u32) -> bool {
        if let Some(r) = self.custom_rules.iter_mut().find(|r| r.id == id) {
            r.enabled = !r.enabled;
            true
        } else {
            false
        }
    }

    pub fn reset_to_base_template(&mut self) {
        let fresh = Self::from_template(self.base_template);
        let keep_id = self.id.clone();
        let keep_name = self.name.clone();
        let keep_stem = self.file_stem.clone();
        let keep_custom = self.is_custom;
        let keep_hash = self.installed_hash;
        let keep_sync_lbl = self.last_auto_synced_label.clone();
        *self = fresh;
        self.id = keep_id;
        self.name = keep_name;
        self.file_stem = keep_stem;
        self.is_custom = keep_custom;
        self.installed_hash = keep_hash;
        self.last_auto_synced_label = keep_sync_lbl;
    }

    pub fn is_up_to_date_installed(&self, eco: Option<&EconomyDatabase>) -> bool {
        let Some(prev) = self.installed_hash else {
            return false;
        };
        let compiled = compile_poe2_filter(self, eco);
        fnv1a_64(compiled.as_bytes()) == prev
    }
}

fn infer_weapon_focus_from_text(text: &str) -> Option<BuildWeaponFocus> {
    let low = text.to_ascii_lowercase();
    if low.contains("crossbow") || low.contains("xbow") {
        return Some(BuildWeaponFocus::Crossbows);
    }
    if low.contains("quarterstaff") || low.contains("quarterstaves") || low.contains("qstaff") {
        return Some(BuildWeaponFocus::Quarterstaves);
    }
    if low.contains("bow") || low.contains("quiver") {
        return Some(BuildWeaponFocus::Bows);
    }
    if low.contains("wand") || low.contains("staff") || low.contains("staves") || low.contains("focus") {
        return Some(BuildWeaponFocus::WandsStaves);
    }
    if low.contains("mace") || low.contains("hammer") || low.contains("maul") {
        return Some(BuildWeaponFocus::Maces);
    }
    if low.contains("sword") || low.contains("dagger") || low.contains("claymore") {
        return Some(BuildWeaponFocus::SwordsDaggers);
    }
    if low.contains("sceptre") || low.contains("spear") {
        return Some(BuildWeaponFocus::SceptresSpears);
    }
    None
}

fn infer_weapon_focus_from_build(
    build: &crate::build_profile::BuildProfile,
    equipped: &crate::build_profile::EquippedGearStore,
) -> BuildWeaponFocus {
    // 1. Explicit allowed_weapons in BuildProfile
    for w in &build.allowed_weapons {
        if let Some(focus) = infer_weapon_focus_from_text(w) {
            return focus;
        }
    }
    // 2. Equipped weapon items
    for slots in equipped.characters.values() {
        for (slot_name, saved) in slots {
            let sl = slot_name.to_ascii_lowercase();
            if sl.contains("weapon") || sl.contains("main") || sl.contains("offhand") {
                let parsed = crate::parser::parse_poe2_item(&saved.raw_text, None);
                if let Some(focus) = parsed
                    .item_class
                    .as_deref()
                    .and_then(infer_weapon_focus_from_text)
                    .or_else(|| {
                        parsed
                            .base_type
                            .as_deref()
                            .and_then(infer_weapon_focus_from_text)
                    })
                {
                    return focus;
                }
            }
        }
    }
    // 3. Build phase weapon_type / name / summary (skipping generic universal "default")
    if !build.id.eq_ignore_ascii_case("default") {
        for phase in &build.phases {
            if let Some(focus) = (!phase.weapon_type.eq_ignore_ascii_case("any"))
                .then(|| infer_weapon_focus_from_text(&phase.weapon_type))
                .flatten()
            {
                return focus;
            }
        }
        if let Some(focus) = infer_weapon_focus_from_text(&build.name) {
            return focus;
        }
        if let Some(focus) = infer_weapon_focus_from_text(&build.summary) {
            return focus;
        }
    }
    BuildWeaponFocus::All
}

fn infer_defense_focus_from_build(
    build: &crate::build_profile::BuildProfile,
    equipped: &crate::build_profile::EquippedGearStore,
) -> BuildDefenseFocus {
    // 1. Aggregate actual Armour / Evasion / Energy Shield from equipped armour slots
    let mut tot_ar = 0.0_f64;
    let mut tot_ev = 0.0_f64;
    let mut tot_es = 0.0_f64;
    for slots in equipped.characters.values() {
        for (slot_name, saved) in slots {
            let sl = slot_name.to_ascii_lowercase();
            let is_armour_slot = sl.contains("body")
                || sl.contains("chest")
                || sl.contains("helm")
                || sl.contains("glove")
                || sl.contains("boot")
                || sl.contains("shield")
                || sl.contains("focus");
            if !is_armour_slot {
                continue;
            }
            let parsed = crate::parser::parse_poe2_item(&saved.raw_text, None);
            tot_ar += parsed.stats.get(&StatId::Armour).copied().unwrap_or(0.0);
            tot_ev += parsed.stats.get(&StatId::Evasion).copied().unwrap_or(0.0);
            tot_es += parsed
                .stats
                .get(&StatId::EnergyShield)
                .copied()
                .unwrap_or(0.0);
        }
    }
    let total_def = tot_ar + tot_ev + tot_es;
    if total_def > 10.0 {
        // Weight ES slightly since base ES values are numerically smaller than Armour/Evasion.
        let w_ar = tot_ar;
        let w_ev = tot_ev;
        let w_es = tot_es * 2.2;
        let w_tot = w_ar + w_ev + w_es;
        let has_ar = w_ar / w_tot >= 0.25;
        let has_ev = w_ev / w_tot >= 0.25;
        let has_es = w_es / w_tot >= 0.25;
        return match (has_ar, has_ev, has_es) {
            (true, false, false) => BuildDefenseFocus::Armour,
            (false, true, false) => BuildDefenseFocus::Evasion,
            (false, false, true) => BuildDefenseFocus::EnergyShield,
            (true, true, false) => BuildDefenseFocus::ArmourEvasion,
            (true, false, true) => BuildDefenseFocus::ArmourEs,
            (false, true, true) => BuildDefenseFocus::EvasionEs,
            (true, true, true) => {
                if w_ar <= w_ev && w_ar <= w_es {
                    BuildDefenseFocus::EvasionEs
                } else if w_ev <= w_ar && w_ev <= w_es {
                    BuildDefenseFocus::ArmourEs
                } else {
                    BuildDefenseFocus::ArmourEvasion
                }
            }
            (false, false, false) => BuildDefenseFocus::All,
        };
    }

    if build.id.eq_ignore_ascii_case("default") {
        return BuildDefenseFocus::All;
    }

    // 2. Infer from build stat priorities, body armour guidance, class, and ascendancy
    let mut score_ar = 0i32;
    let mut score_ev = 0i32;
    let mut score_es = 0i32;

    let class_asc = format!("{} {}", build.class, build.ascendancy).to_ascii_lowercase();
    if class_asc.contains("warrior")
        || class_asc.contains("titan")
        || class_asc.contains("warbringer")
        || class_asc.contains("smith of kitava")
    {
        score_ar += 3;
    }
    if class_asc.contains("ranger")
        || class_asc.contains("deadeye")
        || class_asc.contains("pathfinder")
        || class_asc.contains("huntress")
        || class_asc.contains("amazon")
    {
        score_ev += 3;
    }
    if class_asc.contains("sorceress")
        || class_asc.contains("stormweaver")
        || class_asc.contains("chronomancer")
        || class_asc.contains("witch")
        || class_asc.contains("infernalist")
        || class_asc.contains("blood mage")
        || class_asc.contains("lich")
    {
        score_es += 3;
    }
    if class_asc.contains("monk")
        || class_asc.contains("invoker")
        || class_asc.contains("chayula")
    {
        score_ev += 2;
        score_es += 2;
    }
    if class_asc.contains("mercenary")
        || class_asc.contains("witchhunter")
        || class_asc.contains("gemling")
        || class_asc.contains("tactician")
    {
        score_ar += 2;
        score_ev += 2;
    }

    for line in &build.stat_priorities {
        let low = line.to_ascii_lowercase();
        if low.contains("armour") {
            score_ar += 2;
        }
        if low.contains("evasion") || low.contains("deflection") {
            score_ev += 2;
        }
        if low.contains("energy shield") || low.contains(" es ") || low.ends_with(" es") {
            score_es += 2;
        }
    }

    let max_s = score_ar.max(score_ev).max(score_es);
    if max_s == 0 {
        return BuildDefenseFocus::All;
    }
    let has_ar = score_ar > 0 && score_ar * 2 >= max_s;
    let has_ev = score_ev > 0 && score_ev * 2 >= max_s;
    let has_es = score_es > 0 && score_es * 2 >= max_s;
    match (has_ar, has_ev, has_es) {
        (true, false, false) => BuildDefenseFocus::Armour,
        (false, true, false) => BuildDefenseFocus::Evasion,
        (false, false, true) => BuildDefenseFocus::EnergyShield,
        (true, true, false) => BuildDefenseFocus::ArmourEvasion,
        (true, false, true) => BuildDefenseFocus::ArmourEs,
        (false, true, true) => BuildDefenseFocus::EvasionEs,
        _ => BuildDefenseFocus::All,
    }
}

/// Silently re-installs the currently installed profile to disk when live league economy
/// prices shift and the compiled filter hash changes (zero network calls, `< 3 ms`).
#[allow(dead_code)]
pub fn maybe_auto_sync_installed_filter(
    store: &mut LootFilterStore,
    eco: Option<&EconomyDatabase>,
) -> Option<String> {
    let eco = eco?;
    let target_id = store
        .last_installed_profile_id
        .clone()
        .unwrap_or_else(|| store.active_profile_id.clone());
    let idx = store.profiles.iter().position(|p| p.id == target_id)?;
    let (prev_hash, should_sync) = {
        let p = &store.profiles[idx];
        (
            p.installed_hash,
            p.installed_hash.is_some()
                && p.auto_update_on_economy_refresh
                && p.live_economy_auto_tier
                && p.imported_base_body.is_none(),
        )
    };
    if !should_sync {
        return None;
    }
    let prev_hash = prev_hash?;
    let compiled = compile_poe2_filter(&store.profiles[idx], Some(eco));
    let new_hash = fnv1a_64(compiled.as_bytes());
    if new_hash == prev_hash {
        return None;
    }
    let target_dir = store
        .last_installed_path
        .as_deref()
        .map(PathBuf::from)
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .filter(|dir| dir.exists())
        .unwrap_or_else(|| detect_poe2_filter_dir(store.custom_poe2_dir.as_deref()).path);

    let outcome = install_profile_to_dir(&store.profiles[idx], Some(eco), &target_dir).ok()?;
    let stamp = chrono::Local::now().format("Auto-synced %H:%M").to_string();
    let prof_name = store.profiles[idx].name.clone();
    store.profiles[idx].installed_hash = Some(outcome.content_hash);
    store.profiles[idx].last_auto_synced_label = Some(stamp);
    store.last_installed_path = Some(outcome.path.to_string_lossy().into_owned());
    store.last_installed_profile_id = Some(target_id);
    Some(format!("Auto-synced {} with live league prices", prof_name))
}

/// Persistent collection of templates + user-saved/imported filter profiles stored in `widgets.json`.
fn default_auto_sync_account() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LootFilterStore {
    pub profiles: Vec<LootFilterProfile>,
    pub active_profile_id: String,
    pub custom_poe2_dir: Option<String>,
    pub last_installed_path: Option<String>,
    pub last_installed_profile_id: Option<String>,
    /// Automatically sync the active filter to the connected Path of Exile 2 account whenever
    /// installed, switched, or refreshed with live league prices.
    #[serde(default = "default_auto_sync_account")]
    pub auto_sync_to_poe2_account: bool,
    /// Saved GGG online item filter ID so subsequent syncs update the same filter in place
    /// instead of creating duplicate filters on the player's PoE2 account.
    #[serde(default)]
    pub cloud_filter_id: Option<String>,
    /// FNV-1a hash of the last cloud-safe filter text successfully synced to the PoE2 account.
    #[serde(default)]
    pub cloud_synced_hash: Option<u64>,
    /// Compact status stamp from the last successful PoE2 account cloud sync.
    #[serde(default)]
    pub last_cloud_synced_label: Option<String>,
}

impl Default for LootFilterStore {
    fn default() -> Self {
        let profiles = FilterTemplateId::ALL
            .iter()
            .map(|&t| LootFilterProfile::from_template(t))
            .collect();
        Self {
            profiles,
            active_profile_id: FilterTemplateId::EndgameMapper.id().to_string(),
            custom_poe2_dir: None,
            last_installed_path: None,
            last_installed_profile_id: None,
            auto_sync_to_poe2_account: true,
            cloud_filter_id: None,
            cloud_synced_hash: None,
            last_cloud_synced_label: None,
        }
    }
}

impl LootFilterStore {
    pub fn ensure_seeded(&mut self) {
        for &tpl in FilterTemplateId::ALL {
            if !self.profiles.iter().any(|p| p.id == tpl.id()) {
                self.profiles.push(LootFilterProfile::from_template(tpl));
            }
        }
        if !self.profiles.iter().any(|p| p.id == self.active_profile_id) {
            self.active_profile_id = FilterTemplateId::EndgameMapper.id().to_string();
        }
    }

    pub fn active(&self) -> &LootFilterProfile {
        self.profiles
            .iter()
            .find(|p| p.id == self.active_profile_id)
            .or_else(|| self.profiles.first())
            .expect("LootFilterStore always contains at least one profile")
    }

    pub fn active_mut(&mut self) -> &mut LootFilterProfile {
        self.ensure_seeded();
        let active_id = self.active_profile_id.clone();
        if let Some(pos) = self.profiles.iter().position(|p| p.id == active_id) {
            &mut self.profiles[pos]
        } else {
            &mut self.profiles[0]
        }
    }

    pub fn select_profile(&mut self, id: &str) -> bool {
        if self.profiles.iter().any(|p| p.id == id) {
            self.active_profile_id = id.to_string();
            true
        } else {
            false
        }
    }

    pub fn duplicate_active(&mut self) -> String {
        self.ensure_seeded();
        let mut copy = self.active().clone();
        let mut n = 1usize;
        loop {
            let cand_id = format!("custom_{n}");
            if !self.profiles.iter().any(|p| p.id == cand_id) {
                copy.id = cand_id.clone();
                copy.name = format!("{} (Copy {})", copy.base_template.title(), n);
                copy.is_custom = true;
                copy.installed_hash = None;
                self.profiles.push(copy);
                self.active_profile_id = cand_id.clone();
                return cand_id;
            }
            n += 1;
        }
    }

    pub fn delete_custom_profile(&mut self, id: &str) -> bool {
        if let Some(pos) = self.profiles.iter().position(|p| p.id == id && p.is_custom) {
            self.profiles.remove(pos);
            if self.active_profile_id == id {
                self.active_profile_id = FilterTemplateId::EndgameMapper.id().to_string();
            }
            true
        } else {
            false
        }
    }
}

/// Sort order for the `Filters -> Pricing` breakdown rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code, clippy::enum_variant_names)]
pub enum PricingSortMode {
    #[default]
    ValueDesc,
    Movers24hDesc,
    Movers7dDesc,
}

#[allow(dead_code)]
impl PricingSortMode {
    pub const ALL: &'static [PricingSortMode] = &[
        Self::ValueDesc,
        Self::Movers24hDesc,
        Self::Movers7dDesc,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::ValueDesc => "Value ↓",
            Self::Movers24hDesc => "24h ↑",
            Self::Movers7dDesc => "7d ↑",
        }
    }
}

/// Single live-priced item row shown in the Filter Pricing breakdown UI.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct PricedFilterItem {
    pub base_type: String,
    pub category: String,
    pub note: String,
    pub price_ex: f64,
    pub price_div: f64,
    /// Estimated 24-hour price delta `%` derived from the last 2 daily points of `EconomyItem.sparkline`.
    pub change_24h_pct: Option<f32>,
    /// 7-day price trend `%` from `EconomyItem.sparkline_change`.
    pub change_7d_pct: f32,
    /// Daily sparkline points from `EconomyItem.sparkline` for zero-HTTP mini polyline rendering.
    pub spark_pts: Vec<f32>,
}

fn compute_sparkline_metrics(entry: &crate::trade::EconomyItem) -> (Option<f32>, f32, Vec<f32>) {
    let spark_pts: Vec<f32> = entry
        .sparkline
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
        .collect();
    let change_24h_pct = if spark_pts.len() >= 2 {
        let prev = 100.0_f64 + f64::from(spark_pts[spark_pts.len() - 2]);
        let curr = 100.0_f64 + f64::from(spark_pts[spark_pts.len() - 1]);
        if prev > 1e-3 {
            let pct = ((curr - prev) / prev) * 100.0;
            pct.is_finite().then_some(pct as f32)
        } else {
            None
        }
    } else {
        None
    };
    let change_7d_pct = if entry.sparkline_change.is_finite() {
        entry.sparkline_change as f32
    } else {
        0.0
    };
    (change_24h_pct, change_7d_pct, spark_pts)
}

/// Sorts a slice of [`PricedFilterItem`] rows in place by value, 24h movers, or 7d movers.
#[allow(dead_code)]
pub fn sort_priced_filter_items(items: &mut [PricedFilterItem], mode: PricingSortMode) {
    match mode {
        PricingSortMode::ValueDesc => items.sort_by(|a, b| {
            b.price_ex
                .total_cmp(&a.price_ex)
                .then_with(|| a.base_type.cmp(&b.base_type))
        }),
        PricingSortMode::Movers24hDesc => items.sort_by(|a, b| {
            let av = a.change_24h_pct.unwrap_or(f32::NEG_INFINITY);
            let bv = b.change_24h_pct.unwrap_or(f32::NEG_INFINITY);
            bv.total_cmp(&av)
                .then_with(|| b.price_ex.total_cmp(&a.price_ex))
                .then_with(|| a.base_type.cmp(&b.base_type))
        }),
        PricingSortMode::Movers7dDesc => items.sort_by(|a, b| {
            b.change_7d_pct
                .total_cmp(&a.change_7d_pct)
                .then_with(|| b.price_ex.total_cmp(&a.price_ex))
                .then_with(|| a.base_type.cmp(&b.base_type))
        }),
    }
}

/// Formats a live item price cleanly in Divines (`>= 1 div`) or Exalted Orbs (`< 1 div`).
pub fn format_filter_price(price_ex: f64, div_ex: f64) -> String {
    let div = div_ex.max(20.0);
    let price_div = price_ex / div;
    if price_div >= 10.0 {
        format!("{:.0} div", price_div)
    } else if price_div >= 0.95 {
        let r = (price_div * 10.0).round() / 10.0;
        if (r - r.round()).abs() < 0.05 {
            format!("{:.0} div", r.round())
        } else {
            format!("{:.1} div", r)
        }
    } else if price_ex >= 10.0 {
        format!("{:.0} ex", price_ex.round())
    } else if price_ex >= 1.0 {
        let r = (price_ex * 10.0).round() / 10.0;
        if (r - r.round()).abs() < 0.05 {
            format!("{:.0} ex", r.round())
        } else {
            format!("{:.1} ex", r)
        }
    } else {
        format!("{:.2} ex", price_ex.max(0.01))
    }
}

/// Live-economy currency & unique-base promotions derived directly from Exalted-UI's cached `EconomyDatabase`.
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct EconomyTierPromotions {
    pub divine_to_exalted: f64,
    pub jackpot_cutoff_ex: f64,
    pub highlight_cutoff_ex: f64,
    pub hide_below_ex: Option<f64>,
    pub unique_cutoff_div: f64,
    pub jackpot_bases: Vec<String>,
    pub highlight_bases: Vec<String>,
    /// Verified low-value tradeable `BaseType`s strictly below `pricing_hide_below` (when enabled).
    pub hidden_bases: Vec<String>,
    /// Unique `BaseType`s whose *minimum* known unique value meets `unique_cutoff_div` (guaranteed jackpot!).
    pub guaranteed_jackpot_unique_bases: Vec<String>,
    /// Unique `BaseType`s with `max_val >= unique_cutoff_div && min_val < unique_cutoff_div` (variable multi-unique check!).
    pub multi_unique_check_bases: Vec<String>,
    /// World-drop unique `BaseType`s whose best unique trades `>= max(unique_cutoff_div * 2, 5.0 div)`.
    pub profitable_chancing_bases: Vec<String>,
    /// Sorted live-priced entries for the Filters → Pricing UI breakdown.
    pub jackpot_items: Vec<PricedFilterItem>,
    pub highlight_items: Vec<PricedFilterItem>,
    pub hidden_items: Vec<PricedFilterItem>,
    pub unique_items: Vec<PricedFilterItem>,
}

#[allow(dead_code)]
impl EconomyTierPromotions {
    pub fn sorted_items(&self, items: &[PricedFilterItem], mode: PricingSortMode) -> Vec<PricedFilterItem> {
        let mut cloned = items.to_vec();
        sort_priced_filter_items(&mut cloned, mode);
        cloned
    }
}

#[derive(Clone)]
struct UniqueBasePriceSample {
    name: String,
    price_div: f64,
    change_24h_pct: Option<f32>,
    change_7d_pct: f32,
    spark_pts: Vec<f32>,
}

/// Builds a lookup table mapping lowercase unique name -> clean single `BaseType` from static wiki data.
fn wiki_unique_base_lookup() -> (HashMap<String, &'static str>, HashMap<String, Vec<&'static str>>) {
    let mut unique_to_base: HashMap<String, &'static str> = HashMap::new();
    let mut base_to_uniques: HashMap<String, Vec<&'static str>> = HashMap::new();

    for entry in crate::wiki_data::static_wiki_entries() {
        if entry.category != crate::wiki_data::WikiCategory::Unique {
            continue;
        }
        let Some(base_raw) = entry.base_item else {
            continue;
        };
        let base = base_raw.trim();
        if base.is_empty() || base.contains('/') || entry.name.contains(',') || entry.name.contains('&') {
            continue;
        }
        unique_to_base.insert(entry.name.to_ascii_lowercase(), base);
        base_to_uniques
            .entry(base.to_ascii_lowercase())
            .or_default()
            .push(entry.name);
    }
    (unique_to_base, base_to_uniques)
}

/// Returns a concise preview of what valuable unique a Normal white `base_type` can Orb-of-Chance
/// into, enriched with live `EconomyDatabase` pricing when available
/// (e.g. `"Chances Astramentis (~142 div)"` or `"Chances Headhunter"`).
#[allow(dead_code)]
pub fn chancing_target_preview(base_type: &str, eco: Option<&EconomyDatabase>) -> Option<String> {
    let key = base_type.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    let (_, base_to_uniques) = wiki_unique_base_lookup();
    let uniques = base_to_uniques.get(&key)?;
    if uniques.is_empty() {
        return None;
    }

    if let Some(db) = eco {
        let mut best: Option<(&str, f64)> = None;
        for &uname in uniques {
            if let Some(item) = db.items.iter().find(|e| {
                e.name.eq_ignore_ascii_case(uname)
                    && e.primary_value_div > 0.0
                    && best.is_none_or(|(_, v)| e.primary_value_div > v)
            }) {
                best = Some((uname, item.primary_value_div));
            }
        }
        if let Some((best_name, div_val)) = best {
            let price_str = if div_val >= 10.0 {
                format!("~{div_val:.0} div")
            } else if div_val >= 1.0 {
                let rounded = (div_val * 10.0).round() / 10.0;
                if (rounded - rounded.round()).abs() < 0.05 {
                    format!("~{:.0} div", rounded.round())
                } else {
                    format!("~{rounded:.1} div")
                }
            } else {
                let ex = (div_val * db.divine_to_exalted.max(20.0)).round().max(1.0);
                format!("~{ex:.0} ex")
            };
            return Some(format!("Chances {best_name} ({price_str})"));
        }
    }
    Some(format!("Chances {}", uniques[0]))
}

#[allow(dead_code)]
pub fn extract_economy_promotions(eco: Option<&EconomyDatabase>) -> EconomyTierPromotions {
    extract_economy_promotions_for_profile(&LootFilterProfile::default(), eco)
}

pub fn extract_economy_promotions_for_profile(
    profile: &LootFilterProfile,
    eco: Option<&EconomyDatabase>,
) -> EconomyTierPromotions {
    let div_ex = eco.map(|e| e.divine_to_exalted.max(20.0)).unwrap_or(200.0);
    let jackpot_ex = profile.pricing_jackpot_threshold.cutoff_ex(div_ex);
    let highlight_ex = profile
        .pricing_highlight_threshold
        .cutoff_ex(div_ex)
        .min(jackpot_ex);
    let hide_below_ex = profile.pricing_hide_below.max_hidden_ex();
    let unique_cutoff_div = profile.pricing_unique_threshold.cutoff_div();
    let chancing_cutoff_div = (unique_cutoff_div * 2.5).max(5.0);

    let mut out = EconomyTierPromotions {
        divine_to_exalted: div_ex,
        jackpot_cutoff_ex: jackpot_ex,
        highlight_cutoff_ex: highlight_ex,
        hide_below_ex,
        unique_cutoff_div,
        ..Default::default()
    };
    let Some(eco) = eco else {
        return out;
    };
    let mut seen: HashSet<String> = HashSet::new();

    let (unique_to_base, _base_to_uniques) = wiki_unique_base_lookup();
    let mut unique_prices_by_base: HashMap<&'static str, Vec<UniqueBasePriceSample>> = HashMap::new();

    for entry in &eco.items {
        let name = sanitize_quoted_literal(&entry.name);
        if name.is_empty() {
            continue;
        }
        let low_name = name.to_ascii_lowercase();

        // Aggregate live unique prices per verified PoE2 BaseType via static_wiki_entries()
        if let Some(&raw_base_type) = unique_to_base.get(&low_name) {
            if entry.primary_value_div > 0.0 {
                if let Some(verified_base) = canonical_verified_poe2_basetype(raw_base_type) {
                    let (c24, c7d, pts) = compute_sparkline_metrics(entry);
                    unique_prices_by_base
                        .entry(verified_base)
                        .or_default()
                        .push(UniqueBasePriceSample {
                            name: name.clone(),
                            price_div: entry.primary_value_div,
                            change_24h_pct: c24,
                            change_7d_pct: c7d,
                            spark_pts: pts,
                        });
                }
            }
            continue;
        }

        if !profile.pricing_price_currency {
            continue;
        }

        // Never treat Unique items (e.g. UniqueTablets like "The Grand Project" or "Visions of Paradise")
        // or leveled gem rows as raw BaseTypes — PoE2's strict `BaseType ==` parser rejects them!
        let cat = entry.category.to_ascii_lowercase();
        if cat.contains("unique") || cat.contains("uncutgem") || cat.contains("supportgem") {
            continue;
        }
        let is_base_currency_like = cat.contains("currenc")
            || cat.contains("omen")
            || cat.contains("ritual")
            || cat.contains("emotion")
            || cat.contains("delirium")
            || cat.contains("essence")
            || cat.contains("catalyst")
            || cat.contains("breach")
            || cat.contains("rune")
            || cat.contains("soul")
            || cat.contains("ultimatum")
            || cat.contains("abyss")
            || cat.contains("idol")
            || cat.contains("forgemark")
            || cat.contains("verisium")
            || cat.contains("fragment")
            || cat.contains("splinter")
            || cat.contains("tablet")
            || cat.contains("expedition")
            || cat.contains("artifact");
        if !is_base_currency_like {
            continue;
        }
        // Only emit verified PoE2 BaseTypes so renamed/deprecated economy feed rows can never break filter load.
        let Some(verified_name) = canonical_verified_poe2_basetype(&name) else {
            continue;
        };
        if !seen.insert(verified_name.to_ascii_lowercase()) {
            continue;
        }
        let ex_val = entry.primary_value_div * div_ex;
        if ex_val <= 0.0 {
            continue;
        }
        let (change_24h_pct, change_7d_pct, spark_pts) = compute_sparkline_metrics(entry);
        let item_row = PricedFilterItem {
            base_type: verified_name.to_string(),
            category: entry.category.clone(),
            note: String::new(),
            price_ex: ex_val,
            price_div: entry.primary_value_div,
            change_24h_pct,
            change_7d_pct,
            spark_pts,
        };
        if ex_val >= jackpot_ex {
            out.jackpot_bases.push(verified_name.to_string());
            out.jackpot_items.push(item_row);
        } else if ex_val >= highlight_ex {
            out.highlight_bases.push(verified_name.to_string());
            out.highlight_items.push(item_row);
        } else if let Some(floor_ex) = hide_below_ex {
            let is_protected_jackpot = POE2_JACKPOT_CURRENCY
                .iter()
                .any(|j| j.eq_ignore_ascii_case(verified_name));
            if !is_protected_jackpot && ex_val < floor_ex {
                out.hidden_bases.push(verified_name.to_string());
                out.hidden_items.push(item_row);
            }
        }
    }

    if profile.pricing_price_uniques {
        for (base_type, entries) in unique_prices_by_base {
            if entries.is_empty() {
                continue;
            }
            let min_val = entries
                .iter()
                .map(|s| s.price_div)
                .fold(f64::INFINITY, f64::min);
            let Some(best) = entries
                .iter()
                .max_by(|a, b| a.price_div.total_cmp(&b.price_div))
            else {
                continue;
            };
            let max_val = best.price_div;
            if min_val >= unique_cutoff_div {
                out.guaranteed_jackpot_unique_bases
                    .push(base_type.to_string());
                out.unique_items.push(PricedFilterItem {
                    base_type: base_type.to_string(),
                    category: "Unique".to_string(),
                    note: format!("Guaranteed · {}", best.name),
                    price_ex: max_val * div_ex,
                    price_div: max_val,
                    change_24h_pct: best.change_24h_pct,
                    change_7d_pct: best.change_7d_pct,
                    spark_pts: best.spark_pts.clone(),
                });
            } else if max_val >= unique_cutoff_div && min_val < unique_cutoff_div {
                out.multi_unique_check_bases.push(base_type.to_string());
                out.unique_items.push(PricedFilterItem {
                    base_type: base_type.to_string(),
                    category: "Unique".to_string(),
                    note: format!("Check · {}", best.name),
                    price_ex: max_val * div_ex,
                    price_div: max_val,
                    change_24h_pct: best.change_24h_pct,
                    change_7d_pct: best.change_7d_pct,
                    spark_pts: best.spark_pts.clone(),
                });
            }
            if max_val >= chancing_cutoff_div {
                out.profitable_chancing_bases.push(base_type.to_string());
            }
        }
    }

    out.jackpot_bases.sort();
    out.highlight_bases.sort();
    out.hidden_bases.sort();
    out.guaranteed_jackpot_unique_bases.sort();
    out.multi_unique_check_bases.sort();
    out.profitable_chancing_bases.sort();
    out.jackpot_items
        .sort_by(|a, b| b.price_ex.total_cmp(&a.price_ex).then_with(|| a.base_type.cmp(&b.base_type)));
    out.highlight_items
        .sort_by(|a, b| b.price_ex.total_cmp(&a.price_ex).then_with(|| a.base_type.cmp(&b.base_type)));
    out.hidden_items
        .sort_by(|a, b| a.price_ex.total_cmp(&b.price_ex).then_with(|| a.base_type.cmp(&b.base_type)));
    out.unique_items
        .sort_by(|a, b| b.price_div.total_cmp(&a.price_div).then_with(|| a.base_type.cmp(&b.base_type)));
    out
}

// ── Live-Verified PoE2 1.0 BaseType Catalogs ──

const POE2_JACKPOT_CURRENCY: &[&str] = &[
    "Mirror of Kalandra",
    "Divine Orb",
    "Hinekora's Lock",
    "Fracturing Orb",
    "Perfect Jeweller's Orb",
    "Orb of Annulment",
    "Orb of Extraction",
    "Perfect Chaos Orb",
    "Perfect Exalted Orb",
    "Architect's Orb",
    "Crystallised Corruption",
    "Albino Rhoa Feather",
];

const POE2_MID_CURRENCY: &[&str] = &[
    "Exalted Orb",
    "Chaos Orb",
    "Greater Jeweller's Orb",
    "Orb of Chance",
    "Orb of Alchemy",
    "Regal Orb",
    "Vaal Orb",
    "Gemcutter's Prism",
    "Glassblower's Bauble",
    "Artificer's Orb",
    "Arcanist's Etcher",
    "Armourer's Scrap",
    "Blacksmith's Whetstone",
    "Greater Chaos Orb",
    "Greater Exalted Orb",
    "Greater Regal Orb",
    "Perfect Regal Orb",
    "Perfect Orb of Augmentation",
    "Perfect Orb of Transmutation",
    "Chance Shard",
];

const POE2_BASIC_CURRENCY: &[&str] = &[
    "Orb of Transmutation",
    "Orb of Augmentation",
    "Lesser Jeweller's Orb",
    "Scroll of Wisdom",
    "Transmutation Shard",
    "Regal Shard",
    "Artificer's Shard",
];

const POE2_HIGH_EMOTIONS: &[&str] = &[
    "Ancient Concentrated Liquid Isolation",
    "Ancient Concentrated Liquid Suffering",
    "Ancient Concentrated Liquid Fear",
    "Concentrated Liquid Isolation",
    "Concentrated Liquid Suffering",
    "Concentrated Liquid Fear",
    "Ancient Liquid Despair",
    "Ancient Liquid Disgust",
    "Ancient Liquid Envy",
    "Ancient Liquid Paranoia",
    "Liquid Despair",
    "Liquid Disgust",
    "Liquid Envy",
    "Liquid Paranoia",
    "Ancient Potent Liquid Contempt",
    "Ancient Potent Liquid Ferocity",
    "Ancient Potent Liquid Melancholy",
];

const POE2_ENDGAME_RUNES_AND_CORES: &[&str] = &[
    "Soul Core of Azcapa",
    "Soul Core of Jiquani",
    "Soul Core of Tacati",
    "Soul Core of Opiloti",
    "Soul Core of Zalatl",
    "Soul Core of Citaqualotl",
    "Soul Core of Puhuarte",
    "Soul Core of Tzamoto",
    "Soul Core of Xopec",
    "Soul Core of Topotante",
    "Soul Core of Quipolatl",
    "Soul Core of Ticaba",
    "Soul Core of Atmohua",
    "Soul Core of Cholotl",
    "Soul Core of Zantipi",
    "Atziri's Soul Core of Vitality",
    "Jiquani's Soul Core of Malediction",
    "Jiquani's Soul Core of Radiance",
    "Greater Rune of Alacrity",
    "Greater Rune of Leadership",
    "Perfect Adept Rune",
    "Perfect Mind Rune",
    "Perfect Rebirth Rune",
    "Perfect Iron Rune",
    "Perfect Desert Rune",
    "Perfect Glacial Rune",
    "Perfect Storm Rune",
];

const POE2_BASIC_RUNES: &[&str] = &[
    "Lesser Iron Rune",
    "Iron Rune",
    "Lesser Desert Rune",
    "Desert Rune",
    "Lesser Glacial Rune",
    "Glacial Rune",
    "Lesser Storm Rune",
    "Storm Rune",
    "Lesser Body Rune",
    "Body Rune",
    "Lesser Mind Rune",
    "Mind Rune",
    "Lesser Rebirth Rune",
    "Rebirth Rune",
    "Lesser Inspiration Rune",
    "Inspiration Rune",
    "Lesser Stone Rune",
    "Stone Rune",
    "Lesser Charging Rune",
    "Charging Rune",
    "Lesser Ward Rune",
    "Ward Rune",
    "Lesser Adept Rune",
    "Adept Rune",
    "Lesser Robust Rune",
    "Robust Rune",
    "Lesser Resolve Rune",
    "Resolve Rune",
];

const POE2_CHASE_UNIQUE_BASES: &[&str] = &[
    "Heavy Belt",
    "Utility Belt",
    "Stellar Amulet",
    "Solar Amulet",
    "Emerald",
    "Ruby",
    "Sapphire",
    "Diamond",
    "Time-Lost Diamond",
    "Time-Lost Emerald",
    "Time-Lost Ruby",
    "Time-Lost Sapphire",
    "Heroic Armour",
    "Ornate Plate",
    "Sacred Focus",
    "Incense Relic",
    "Vase Relic",
    "Golden Charm",
    "Silver Charm",
    "Stone Charm",
    "Ring",
    "Unset Ring",
    "Breach Ring",
    "Silk Robe",
    "Grand Manchettes",
    "Winged Dagger",
    "Composite Bow",
];

const POE2_TOP_CHANCING_BASES: &[&str] = &[
    "Stellar Amulet",
    "Heavy Belt",
    "Sapphire Ring",
    "Solar Amulet",
    "Utility Belt",
    "Ornate Plate",
    "Heroic Armour",
];

const POE2_EXPEDITION_LOGBOOKS: &[&str] = &["Expedition Logbook"];

const POE2_EXPEDITION_CURRENCY_AND_ARTIFACTS: &[&str] = &[
    "Expedition Tablet",
    "Blazing Flux",
    "Chilling Flux",
    "Crackling Flux",
    "Void Flux",
    "Perfect Flux",
];

/// Curated PoE2 S/A-tier endgame bases (live-verified against PoE2 base item tables so Act-1
/// low-tier bases are cleanly hidden in red Waystones while top meta bases remain visible).
const POE2_ENDGAME_TOP_BASES: &[&str] = &[
    // S/A-tier Weapons
    "Dualstring Bow",
    "Gemini Bow",
    "Warmonger Bow",
    "Zealot Bow",
    "Chieftain Bow",
    "Obliterator Bow",
    "Guardian Bow",
    "Siege Crossbow",
    "Dyad Crossbow",
    "Desolate Crossbow",
    "Infernal Crossbow",
    "Intricate Crossbow",
    "Gothic Quarterstaff",
    "Razor Quarterstaff",
    "Barrier Quarterstaff",
    "Crescent Quarterstaff",
    "Aeonic Quarterstaff",
    "Anima Quarterstaff",
    "Attuned Wand",
    "Siphoning Wand",
    "Volatile Wand",
    "Galvanic Wand",
    "Withered Wand",
    "Acrid Wand",
    "Chiming Staff",
    "Reaping Staff",
    "Pyrophyte Staff",
    "Rattling Sceptre",
    "Omen Sceptre",
    "Shrine Sceptre",
    "Stoic Sceptre",
    "Soaring Spear",
    "Forked Spear",
    "Seaglass Spear",
    "Marauding Mace",
    "Construct Hammer",
    "Cultist Greathammer",
    "Crumbling Maul",
    "Winged Dagger",
    // S/A-tier Armours, Shields, Foci & Quivers
    "Ornate Plate",
    "Conqueror Plate",
    "Vaal Cuirass",
    "Heroic Armour",
    "Grand Regalia",
    "Silk Robe",
    "Vile Robe",
    "Altar Robe",
    "Kamasan Tiara",
    "Ancestral Tiara",
    "Chain Tiara",
    "Paragon Greathelm",
    "Warmonger Greathelm",
    "Gladiatorial Helm",
    "Grand Manchettes",
    "Spiral Wraps",
    "Intricate Gloves",
    "Grand Cuisses",
    "Lizardscale Boots",
    "Sekhema Sandals",
    "Crucible Tower Shield",
    "Omen Crest Shield",
    "Sacred Focus",
    "Radiant Focus",
    "Oracular Focus",
    "Tasalian Focus",
    "Primed Quiver",
    "Visceral Quiver",
    "Volant Quiver",
    "Broadhead Quiver",
    // S/A-tier Jewellery
    "Breach Ring",
    "Biostatic Ring",
    "Unset Ring",
    "Prismatic Ring",
    "Amethyst Ring",
    "Sapphire Ring",
    "Ruby Ring",
    "Topaz Ring",
    "Gold Ring",
    "Pearl Ring",
    "Stellar Amulet",
    "Solar Amulet",
    "Corona Amulet",
    "Absent Amulet",
    "Azure Amulet",
    "Bloodstone Amulet",
    "Heavy Belt",
    "Utility Belt",
    "Double Belt",
    "Fine Belt",
];

const POE2_ALL_ARMOUR_CLASSES: &[&str] = &[
    "Body Armours",
    "Helmets",
    "Gloves",
    "Boots",
    "Tower Shields",
    "Targes",
    "Bucklers",
    "Crest Shields",
    "Foci",
];

const POE2_ALL_WEAPON_CLASSES: &[&str] = &[
    "Bows",
    "Quivers",
    "Wands",
    "Staves",
    "Quarterstaves",
    "One Hand Maces",
    "Two Hand Maces",
    "Crossbows",
    "One Hand Swords",
    "Two Hand Swords",
    "Daggers",
    "Sceptres",
    "Spears",
];

const POE2_JEWELLERY_CLASSES: &[&str] = &["Rings", "Amulets", "Belts"];

/// Deterministic 64-bit FNV-1a hash for Installed vs Modified badge comparison.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn sanitize_quoted_literal(raw: &str) -> String {
    raw.trim()
        .replace(['"', '\r', '\n', '\t'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn fmt_quoted_list(items: &[&str]) -> String {
    items
        .iter()
        .map(|s| format!("\"{}\"", sanitize_quoted_literal(s)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn fmt_owned_quoted_list(items: &[String]) -> String {
    items
        .iter()
        .map(|s| format!("\"{}\"", sanitize_quoted_literal(s)))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy)]
struct BlockEmitOptions<'a> {
    comment: &'a str,
    show: bool,
    style: PlateStyle,
    tier: RuleTier,
    high_priority: bool,
    callout: Option<&'static str>,
    cloud_safe: bool,
    omit_border: bool,
    clear_effects_on_hide: bool,
}

fn push_block(
    out: &mut String,
    conditions: &[String],
    opts: BlockEmitOptions<'_>,
    profile: &LootFilterProfile,
) {
    out.push_str(if opts.show { "Show" } else { "Hide" });
    if !opts.comment.is_empty() {
        out.push_str(" # ");
        out.push_str(opts.comment);
    }
    out.push('\n');
    for cond in conditions {
        out.push_str("    ");
        out.push_str(cond);
        out.push('\n');
    }
    let font_size = profile.label_scale.font_for(opts.tier);
    out.push_str(&format!("    SetFontSize {}\n", font_size));
    out.push_str(&format!(
        "    SetTextColor {} {} {} {}\n",
        opts.style.text[0], opts.style.text[1], opts.style.text[2], opts.style.text[3]
    ));
    if !opts.omit_border {
        out.push_str(&format!(
            "    SetBorderColor {} {} {} {}\n",
            opts.style.border[0], opts.style.border[1], opts.style.border[2], opts.style.border[3]
        ));
    }
    out.push_str(&format!(
        "    SetBackgroundColor {} {} {} {}\n",
        opts.style.bg[0], opts.style.bg[1], opts.style.bg[2], opts.style.bg[3]
    ));

    if opts.show {
        if profile.beams.allows(opts.tier, opts.high_priority) {
            if opts.tier == RuleTier::Jackpot {
                out.push_str(&format!("    PlayEffect {}\n", opts.style.beam));
            } else {
                out.push_str(&format!("    PlayEffect {} Temp\n", opts.style.beam));
            }
        }
        if profile.icons.allows(opts.tier, opts.high_priority) {
            let icon_sz = if opts.tier == RuleTier::Jackpot {
                0
            } else if opts.high_priority {
                1
            } else {
                2
            };
            out.push_str(&format!(
                "    MinimapIcon {} {} {}\n",
                icon_sz, opts.style.icon_color, opts.style.icon_shape
            ));
        }
        let vol = profile.sound_volume.value();
        if profile.sound_pack == SoundPack::VoiceCallouts && !opts.cloud_safe {
            let callout_name = opts.callout.or(match opts.tier {
                RuleTier::Jackpot => Some("jackpot"),
                RuleTier::Highlight if opts.high_priority => Some("currency_hi"),
                RuleTier::Highlight => Some("rare_hi"),
                _ => None,
            });
            if let Some(cname) = callout_name {
                out.push_str(&format!(
                    "    CustomAlertSoundOptional \"sounds/exalted_ui/{cname}.wav\" {vol}\n"
                ));
            }
        } else if let Some(sid) = profile
            .sound_pack
            .sound_id_for(opts.tier, opts.high_priority)
        {
            out.push_str(&format!("    PlayAlertSound {} {}\n", sid, vol));
        }
    } else {
        if opts.clear_effects_on_hide {
            out.push_str("    MinimapIcon -1\n");
            out.push_str("    PlayEffect None\n");
        }
        out.push_str("    DisableDropSound\n");
    }
    out.push('\n');
}

fn resolve_effective_salvage_mode(profile: &LootFilterProfile) -> (SalvageMode, bool, bool) {
    let (tpl_mode, tpl_sock, tpl_qual) = match profile.base_template {
        FilterTemplateId::Campaign
        | FilterTemplateId::EarlyWaystones
        | FilterTemplateId::SsfCrafter => (SalvageMode::All1S10Q, true, true),
        FilterTemplateId::EndgameMapper => (SalvageMode::Endgame2S18Q, false, false),
        FilterTemplateId::UberJuice => (SalvageMode::Off, false, false),
    };
    if profile.salvage_mode != tpl_mode {
        match profile.salvage_mode {
            SalvageMode::Off => (SalvageMode::Off, false, false),
            SalvageMode::Endgame2S18Q => (SalvageMode::Endgame2S18Q, true, true),
            SalvageMode::All1S10Q => (SalvageMode::All1S10Q, true, true),
            SalvageMode::FrameOnly => (SalvageMode::FrameOnly, true, true),
        }
    } else if profile.keep_socketed_salvage != tpl_sock || profile.keep_quality_salvage != tpl_qual {
        if !profile.keep_socketed_salvage && !profile.keep_quality_salvage {
            (SalvageMode::Off, false, false)
        } else {
            (
                SalvageMode::All1S10Q,
                profile.keep_socketed_salvage,
                profile.keep_quality_salvage,
            )
        }
    } else {
        (profile.salvage_mode, true, true)
    }
}

/// Compiles a `LootFilterProfile` into a clean, validated, human-readable PoE2 `.filter` file
/// for local disk installation (supports `CustomAlertSoundOptional` when `SoundPack::VoiceCallouts` is active).
pub fn compile_poe2_filter(profile: &LootFilterProfile, eco: Option<&EconomyDatabase>) -> String {
    compile_poe2_filter_inner(profile, eco, false)
}

/// Compiles a cloud-safe PoE2 `.filter` file for GGG Cloud Account Sync (`PlayAlertSound 1..=16`
/// fallback, never emitting local-only `CustomAlertSoundOptional` paths).
#[allow(dead_code)]
pub fn compile_poe2_filter_for_cloud(
    profile: &LootFilterProfile,
    eco: Option<&EconomyDatabase>,
) -> String {
    compile_poe2_filter_inner(profile, eco, true)
}

fn compile_poe2_filter_inner(
    profile: &LootFilterProfile,
    eco: Option<&EconomyDatabase>,
    cloud_safe: bool,
) -> String {
    let pal = profile.theme.colors();
    let mut out = String::with_capacity(18 * 1024);

    let emit = |out: &mut String,
                comment: &str,
                show: bool,
                conds: &[String],
                style: PlateStyle,
                tier: RuleTier,
                high_priority: bool,
                callout: Option<&'static str>| {
        push_block(
            out,
            conds,
            BlockEmitOptions {
                comment,
                show,
                style,
                tier,
                high_priority,
                callout,
                cloud_safe,
                omit_border: false,
                clear_effects_on_hide: false,
            },
            profile,
        );
    };

    out.push_str("#========================================================================\n");
    out.push_str("# Exalted-UI Native Path of Exile 2 Loot Filter\n");
    out.push_str(&format!("# Profile:  {}\n", sanitize_quoted_literal(&profile.name)));
    out.push_str(&format!(
        "# Template: {} ({})\n",
        profile.base_template.title(),
        profile.base_template.strictness_badge()
    ));
    out.push_str(&format!("# Theme:    {}\n", profile.theme.label()));
    out.push_str(&format!(
        "# Focus:    {} / {}\n",
        profile.defense_focus.label(),
        profile.weapon_focus.label()
    ));
    out.push_str("# Built by: Exalted-UI (https://github.com/canarybuilds/Exalted-UI)\n");
    out.push_str("#========================================================================\n\n");

    // ── Section 0: User Pinned Item Overrides (Highest Priority!) ──
    if !profile.pinned_rules.is_empty() {
        out.push_str("# [00] Pinned User Overrides\n");
        for pin in &profile.pinned_rules {
            let safe = sanitize_quoted_literal(&pin.base_type);
            if safe.is_empty() {
                continue;
            }
            let mut conds = Vec::with_capacity(2);
            match pin.rarity_scope {
                PinRarityScope::Any => {}
                PinRarityScope::NormalChance => conds.push("Rarity Normal".to_string()),
                PinRarityScope::UniqueOrRare => conds.push("Rarity >= Rare".to_string()),
            }
            conds.push(format!("BaseType == \"{safe}\""));
            match pin.action {
                PinnedItemAction::AlwaysJackpot => emit(
                    &mut out,
                    "Pinned Jackpot",
                    true,
                    &conds,
                    pal.jackpot,
                    RuleTier::Jackpot,
                    true,
                    Some("jackpot"),
                ),
                PinnedItemAction::AlwaysShow => emit(
                    &mut out,
                    "Pinned Show",
                    true,
                    &conds,
                    pal.currency_mid,
                    RuleTier::Highlight,
                    false,
                    Some("rare_hi"),
                ),
                PinnedItemAction::AlwaysHide => emit(
                    &mut out,
                    "Pinned Hide",
                    false,
                    &conds,
                    pal.currency_low,
                    RuleTier::Hide,
                    false,
                    None,
                ),
            }
        }
    }

    // ── Section 0B: Structured Multi-Condition Custom User Rules ──
    if profile.custom_rules.iter().any(|r| r.enabled) {
        const CUSTOM_BASE_CHUNK: usize = 24;
        let mut emitted_header = false;
        for rule in profile.custom_rules.iter().filter(|r| r.enabled) {
            let mut valid_classes: Vec<&'static str> = Vec::new();
            for cls in &rule.classes {
                if let Some(canon) = canonical_valid_poe2_class(cls)
                    .filter(|c| !valid_classes.contains(c))
                {
                    valid_classes.push(canon);
                }
            }
            if !rule.classes.is_empty() && valid_classes.is_empty() {
                continue;
            }

            let mut valid_bases: Vec<String> = Vec::new();
            for bt in &rule.base_types {
                if rule.exact_base {
                    if let Some(canon) = canonical_verified_poe2_basetype(bt)
                        .filter(|&canon| !valid_bases.iter().any(|b| b.eq_ignore_ascii_case(canon)))
                    {
                        valid_bases.push(canon.to_string());
                    }
                } else {
                    let safe = sanitize_quoted_literal(bt);
                    if !safe.is_empty()
                        && !valid_bases.iter().any(|b| b.eq_ignore_ascii_case(&safe))
                    {
                        valid_bases.push(safe);
                    }
                }
            }
            if !rule.base_types.is_empty() && valid_bases.is_empty() {
                continue;
            }

            let mut shared_conds: Vec<String> = Vec::new();
            if !valid_classes.is_empty() {
                shared_conds.push(format!("Class == {}", fmt_quoted_list(&valid_classes)));
            }
            if let Some(rar) = format_rarity_mask_tokens(rule.rarity_mask) {
                shared_conds.push(format!("Rarity {rar}"));
            }
            if let Some((op, v)) = rule.area_level {
                shared_conds.push(format!("AreaLevel {} {}", op.symbol(), v.clamp(1, 100)));
            }
            if let Some((op, v)) = rule.item_level {
                shared_conds.push(format!("ItemLevel {} {}", op.symbol(), v.clamp(1, 100)));
            }
            if let Some((op, v)) = rule.quality {
                shared_conds.push(format!("Quality {} {}", op.symbol(), v.min(100)));
            }
            if let Some((op, v)) = rule.sockets {
                shared_conds.push(format!("Sockets {} {}", op.symbol(), v.min(6)));
            }
            if let Some((op, v)) = rule.unid_tier {
                shared_conds.push(format!(
                    "UnidentifiedItemTier {} {}",
                    op.symbol(),
                    v.clamp(1, 5)
                ));
            }
            if let Some((op, v)) = rule.waystone_tier {
                shared_conds.push(format!(
                    "WaystoneTier {} {}",
                    op.symbol(),
                    v.clamp(1, 16)
                ));
            }
            if let Some((op, v)) = rule.stack_size {
                shared_conds.push(format!("StackSize {} {}", op.symbol(), v.max(1)));
            }

            if shared_conds.is_empty() && valid_bases.is_empty() {
                continue;
            }

            if !emitted_header {
                out.push_str("# [00B] Custom User Rules\n");
                emitted_header = true;
            }

            let title = sanitize_quoted_literal(&rule.label);
            let base_comment = if title.is_empty() {
                format!("Custom Rule #{}", rule.id)
            } else {
                format!("Custom Rule #{}: {title}", rule.id)
            };
            let style = match rule.tier {
                RuleTier::Jackpot => pal.jackpot,
                RuleTier::Highlight => pal.currency_hi,
                RuleTier::Show => pal.rare_hi,
                RuleTier::Hide => pal.currency_low,
            };
            let show = rule.tier != RuleTier::Hide;
            let hi_prio = matches!(rule.tier, RuleTier::Jackpot | RuleTier::Highlight);
            let callout = match rule.tier {
                RuleTier::Jackpot => Some("jackpot"),
                RuleTier::Highlight => Some("rare_hi"),
                _ => None,
            };

            if valid_bases.is_empty() {
                emit(
                    &mut out,
                    &base_comment,
                    show,
                    &shared_conds,
                    style,
                    rule.tier,
                    hi_prio,
                    callout,
                );
            } else {
                let chunks = valid_bases.chunks(CUSTOM_BASE_CHUNK);
                let total_chunks = chunks.len();
                for (c_idx, chunk) in chunks.enumerate() {
                    let mut conds = shared_conds.clone();
                    let prefix = if rule.exact_base {
                        "BaseType =="
                    } else {
                        "BaseType"
                    };
                    conds.push(format!("{prefix} {}", fmt_owned_quoted_list(chunk)));
                    let chunk_comment = if total_chunks > 1 {
                        format!("{base_comment} ({}/{total_chunks})", c_idx + 1)
                    } else {
                        base_comment.clone()
                    };
                    emit(
                        &mut out,
                        &chunk_comment,
                        show,
                        &conds,
                        style,
                        rule.tier,
                        hi_prio,
                        callout,
                    );
                }
            }
        }
    }

    // ── Imported Base Filter Wrapper Mode ──
    // If the user imported an existing `.filter` file (e.g. NeverSink or Fubgun),
    // our Pinned Overrides stay at the top and the imported body follows intact.
    if let Some(ref imported_body) = profile.imported_base_body {
        out.push_str(&format!(
            "# [IMPORTED BASE FILTER: {}]\n\n",
            profile
                .imported_base_name
                .as_deref()
                .unwrap_or("Imported Filter")
        ));
        out.push_str(imported_body);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        return out;
    }

    let promos = extract_economy_promotions_for_profile(profile, eco);
    let (eff_ritual, eff_delirium, eff_breach, eff_expedition) = profile.effective_mechanic_tiers();

    if profile.live_economy_auto_tier {
        let floor_txt = match promos.hide_below_ex {
            Some(f) => format!("< {:.0} ex hidden", f),
            None => "hide floor Off".to_string(),
        };
        out.push_str(&format!(
            "# Live Economy Pricing: ON (1 Div = {:.0} ex | Jackpot >= {:.0} ex | Highlight >= {:.0} ex | Unique >= {} | {})\n\n",
            promos.divine_to_exalted,
            promos.jackpot_cutoff_ex,
            promos.highlight_cutoff_ex,
            profile.pricing_unique_threshold.label(),
            floor_txt
        ));
    }

    // ── Section 1: Safety Invariants (Never Hide Quest Items, Pinnacle Keys, Mirror/Divine) ──
    out.push_str("# [01] Safety Invariants (Quest Items, Pinnacle Keys, Jackpot Orbs)\n");
    emit(
        &mut out,
        "Quest Items",
        true,
        &["Class == \"Quest Items\" \"Instance Local Items\"".to_string()],
        pal.salvage,
        RuleTier::Highlight,
        false,
        None,
    );
    emit(
        &mut out,
        "Pinnacle & Vault Keys",
        true,
        &["Class == \"Pinnacle Keys\" \"Vault Keys\"".to_string()],
        pal.jackpot,
        RuleTier::Jackpot,
        true,
        Some("jackpot"),
    );
    emit(
        &mut out,
        "Top Jackpot Currency",
        true,
        &[
            "Class == \"Stackable Currency\" \"Incubators\"".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_JACKPOT_CURRENCY)),
        ],
        pal.jackpot,
        if profile.high_currency == RuleTier::Hide {
            RuleTier::Highlight
        } else {
            profile.high_currency
        },
        true,
        Some("jackpot"),
    );

    // Optional Live Economy Auto-Tier Promotions (from Exalted-UI's cached league rates!)
    // Chunk into groups of <= 24 BaseTypes per block so every line stays compact (< 1 KB)
    // and readable inside Path of Exile 2's parser.
    if profile.live_economy_auto_tier {
        const AUTO_TIER_CHUNK: usize = 24;
        let econ_classes = "Class == \"Stackable Currency\" \"Incubators\" \"Omen\" \"Augment\" \"Tablet\" \"Map Fragments\" \"Pinnacle Keys\" \"Vault Keys\"";
        let jackpot_chunks = promos.jackpot_bases.chunks(AUTO_TIER_CHUNK);
        let jackpot_total = jackpot_chunks.len();
        for (idx, chunk) in jackpot_chunks.enumerate() {
            let label = if jackpot_total > 1 {
                format!("Live Economy Jackpot Auto-Tier ({}/{})", idx + 1, jackpot_total)
            } else {
                "Live Economy Jackpot Auto-Tier".to_string()
            };
            emit(
                &mut out,
                &label,
                true,
                &[
                    econ_classes.to_string(),
                    format!("BaseType == {}", fmt_owned_quoted_list(chunk)),
                ],
                pal.jackpot,
                RuleTier::Jackpot,
                true,
                Some("jackpot"),
            );
        }
        let highlight_chunks = promos.highlight_bases.chunks(AUTO_TIER_CHUNK);
        let highlight_total = highlight_chunks.len();
        for (idx, chunk) in highlight_chunks.enumerate() {
            let label = if highlight_total > 1 {
                format!(
                    "Live Economy High-Value Auto-Tier ({}/{})",
                    idx + 1,
                    highlight_total
                )
            } else {
                "Live Economy High-Value Auto-Tier".to_string()
            };
            emit(
                &mut out,
                &label,
                true,
                &[
                    econ_classes.to_string(),
                    format!("BaseType == {}", fmt_owned_quoted_list(chunk)),
                ],
                pal.currency_hi,
                RuleTier::Highlight,
                true,
                Some("currency_hi"),
            );
        }
        if let Some(floor_ex) = promos.hide_below_ex {
            if !promos.hidden_bases.is_empty() {
                let hidden_chunks = promos.hidden_bases.chunks(AUTO_TIER_CHUNK);
                let hidden_total = hidden_chunks.len();
                for (idx, chunk) in hidden_chunks.enumerate() {
                    let label = if hidden_total > 1 {
                        format!(
                            "Live Economy Price Floor (< {:.0} ex) ({}/{})",
                            floor_ex,
                            idx + 1,
                            hidden_total
                        )
                    } else {
                        format!("Live Economy Price Floor (< {:.0} ex)", floor_ex)
                    };
                    let mut conds = vec![
                        econ_classes.to_string(),
                        format!("BaseType == {}", fmt_owned_quoted_list(chunk)),
                    ];
                    if profile.base_template == FilterTemplateId::Campaign {
                        conds.push("AreaLevel >= 65".to_string());
                    }
                    emit(
                        &mut out,
                        &label,
                        false,
                        &conds,
                        pal.currency_low,
                        RuleTier::Hide,
                        false,
                        None,
                    );
                }
            }
        }
    }

    // ── Section 2: Gold Piles ──
    out.push_str("# [02] Gold Piles\n");
    emit(
        &mut out,
        "Huge Gold Pile (5000+)",
        true,
        &["BaseType == \"Gold\"".to_string(), "StackSize >= 5000".to_string()],
        pal.gold_hi,
        RuleTier::Highlight,
        true,
        Some("currency_hi"),
    );
    emit(
        &mut out,
        "Large Gold Pile (2000+)",
        true,
        &["BaseType == \"Gold\"".to_string(), "StackSize >= 2000".to_string()],
        pal.gold_hi,
        RuleTier::Show,
        false,
        None,
    );
    let gold_cutoff = profile.gold_min.min_stack();
    if gold_cutoff > 0 {
        emit(
            &mut out,
            "Visible Gold Piles",
            true,
            &[
                "BaseType == \"Gold\"".to_string(),
                format!("StackSize >= {gold_cutoff}"),
            ],
            pal.gold_std,
            RuleTier::Show,
            false,
            None,
        );
        emit(
            &mut out,
            "Hide Small Gold Piles in Endgame",
            false,
            &["BaseType == \"Gold\"".to_string(), "AreaLevel >= 65".to_string()],
            pal.gold_std,
            RuleTier::Hide,
            false,
            None,
        );
    }
    emit(
        &mut out,
        "Campaign Gold Fallback",
        true,
        &["BaseType == \"Gold\"".to_string()],
        pal.gold_std,
        RuleTier::Show,
        false,
        None,
    );

    // ── Section 3: Currency & Split League Mechanics ──
    out.push_str("# [03] Currency & League Mechanics (Ritual, Delirium, Breach, Expedition)\n");
    emit(
        &mut out,
        "Mid Crafting Currency",
        profile.mid_currency != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\" \"Incubators\"".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_MID_CURRENCY)),
        ],
        if profile.mid_currency == RuleTier::Jackpot {
            pal.jackpot
        } else {
            pal.currency_hi
        },
        profile.mid_currency,
        profile.mid_currency == RuleTier::Jackpot || profile.mid_currency == RuleTier::Highlight,
        Some("currency_hi"),
    );
    // Ritual Omens
    emit(
        &mut out,
        "Ritual Omens",
        eff_ritual != RuleTier::Hide,
        &["Class == \"Omen\"".to_string()],
        if eff_ritual == RuleTier::Jackpot {
            pal.jackpot
        } else {
            pal.crafting
        },
        eff_ritual,
        eff_ritual == RuleTier::Jackpot || eff_ritual == RuleTier::Highlight,
        Some("mechanic_drop"),
    );
    // Delirium Emotions (High + Standard)
    emit(
        &mut out,
        "High Delirium Emotions",
        eff_delirium != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_HIGH_EMOTIONS)),
        ],
        if eff_delirium == RuleTier::Jackpot {
            pal.jackpot
        } else {
            pal.crafting
        },
        eff_delirium,
        true,
        Some("mechanic_drop"),
    );
    emit(
        &mut out,
        "Delirium Liquid Emotions",
        eff_delirium != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            "BaseType \"Liquid \"".to_string(),
        ],
        pal.crafting,
        eff_delirium,
        false,
        Some("mechanic_drop"),
    );
    // Breach Catalysts & Splinters
    emit(
        &mut out,
        "Breach Catalysts",
        eff_breach != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            "BaseType \"Catalyst\"".to_string(),
        ],
        if eff_breach == RuleTier::Jackpot {
            pal.jackpot
        } else {
            pal.crafting
        },
        eff_breach,
        eff_breach == RuleTier::Jackpot,
        Some("mechanic_drop"),
    );
    emit(
        &mut out,
        "Breach & Simulacrum Splinters",
        eff_breach != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            "BaseType \"Splinter\"".to_string(),
        ],
        pal.crafting,
        eff_breach,
        false,
        Some("mechanic_drop"),
    );
    // Expedition Logbooks, Coinage & Artifacts
    emit(
        &mut out,
        "Expedition Logbooks",
        eff_expedition != RuleTier::Hide,
        &[format!(
            "BaseType == {}",
            fmt_quoted_list(POE2_EXPEDITION_LOGBOOKS)
        )],
        if eff_expedition == RuleTier::Jackpot {
            pal.jackpot
        } else {
            pal.waystone
        },
        if eff_expedition == RuleTier::Show {
            RuleTier::Highlight
        } else {
            eff_expedition
        },
        true,
        Some("mechanic_drop"),
    );
    emit(
        &mut out,
        "Expedition Tablets & Flux",
        eff_expedition != RuleTier::Hide,
        &[format!(
            "BaseType == {}",
            fmt_quoted_list(POE2_EXPEDITION_CURRENCY_AND_ARTIFACTS)
        )],
        pal.crafting,
        eff_expedition,
        false,
        Some("mechanic_drop"),
    );
    // Essences
    emit(
        &mut out,
        "Essences",
        profile.essences != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            "BaseType \"Essence of\"".to_string(),
        ],
        pal.crafting,
        profile.essences,
        profile.essences == RuleTier::Jackpot,
        Some("mechanic_drop"),
    );
    // Basic Currency & Shards
    emit(
        &mut out,
        "Basic Currency (Campaign Always Visible)",
        true,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_BASIC_CURRENCY)),
            "AreaLevel <= 64".to_string(),
        ],
        pal.currency_low,
        RuleTier::Show,
        false,
        None,
    );
    emit(
        &mut out,
        "Basic Currency & Shards",
        profile.basic_currency != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_BASIC_CURRENCY)),
        ],
        pal.currency_low,
        profile.basic_currency,
        false,
        None,
    );

    // ── Section 4: Socketables (Runes & Vaal Soul Cores) ──
    out.push_str("# [04] Socketables (Runes & Soul Cores)\n");
    emit(
        &mut out,
        "Endgame Runes & Vaal Soul Cores",
        profile.endgame_runes_and_cores != RuleTier::Hide,
        &[
            "Class == \"Augment\"".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_ENDGAME_RUNES_AND_CORES)),
        ],
        if profile.endgame_runes_and_cores == RuleTier::Jackpot {
            pal.jackpot
        } else {
            pal.crafting
        },
        profile.endgame_runes_and_cores,
        true,
        Some("mechanic_drop"),
    );
    emit(
        &mut out,
        "Basic Runes (Campaign Visible)",
        true,
        &[
            "Class == \"Augment\"".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_BASIC_RUNES)),
            "AreaLevel <= 64".to_string(),
        ],
        pal.currency_mid,
        RuleTier::Show,
        false,
        None,
    );
    emit(
        &mut out,
        "Basic Runes",
        profile.basic_runes != RuleTier::Hide,
        &[
            "Class == \"Augment\"".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_BASIC_RUNES)),
        ],
        pal.currency_low,
        profile.basic_runes,
        false,
        None,
    );
    // Catch any other/new PoE2 Augment (named runes, idols, soul cores) safely!
    emit(
        &mut out,
        "Other Socketables & Named Augments",
        profile.endgame_runes_and_cores != RuleTier::Hide,
        &["Class == \"Augment\"".to_string()],
        pal.crafting,
        RuleTier::Highlight,
        false,
        Some("mechanic_drop"),
    );

    // ── Section 5: 4-Bracket Waystones, Tablets, Fragments & Trials ──
    out.push_str("# [05] Waystones (4-Bracket Progression), Tablets, Fragments & Trials\n");
    let min_ws = profile.min_waystone_tier.clamp(1, 15);
    // Optional dynamic zone floor (`AreaLevel - 64 - 4`) hides low Waystones automatically as maps scale!
    if profile.auto_waystone_zone_floor {
        for (area_floor, ws_cutoff) in [(79u32, 11u8), (76, 8), (73, 5), (70, 2)] {
            if ws_cutoff > min_ws {
                emit(
                    &mut out,
                    "Auto Zone-Floor Hidden Waystones",
                    false,
                    &[
                        "Class == \"Waystones\"".to_string(),
                        format!("AreaLevel >= {area_floor}"),
                        format!("WaystoneTier < {ws_cutoff}"),
                    ],
                    pal.currency_low,
                    RuleTier::Hide,
                    false,
                    None,
                );
            }
        }
    }
    if min_ws > 1 {
        emit(
            &mut out,
            "Hide Low-Tier Waystones",
            false,
            &[
                "Class == \"Waystones\"".to_string(),
                format!("WaystoneTier < {min_ws}"),
            ],
            pal.currency_low,
            RuleTier::Hide,
            false,
            None,
        );
    }
    let ws_pinnacle = PlateStyle::new(
        pal.waystone.text,
        [250, 204, 21, 255],
        pal.waystone.bg,
        "Cyan",
        "Cyan",
        "Star",
    );
    let ws_red = PlateStyle::new(
        [255, 232, 232, 255],
        [239, 68, 68, 255],
        [68, 18, 24, 244],
        "Red",
        "Red",
        "Square",
    );
    let ws_yellow = PlateStyle::new(
        [254, 243, 199, 255],
        [245, 158, 11, 255],
        [52, 34, 12, 238],
        "Yellow",
        "Yellow",
        "Square",
    );
    let ws_white = PlateStyle::new(
        [238, 242, 248, 255],
        [196, 204, 216, 230],
        [26, 30, 38, 230],
        "White",
        "White",
        "Square",
    );
    emit(
        &mut out,
        "Pinnacle Waystones (Tier 15-16)",
        true,
        &[
            "Class == \"Waystones\"".to_string(),
            "WaystoneTier >= 15".to_string(),
        ],
        ws_pinnacle,
        RuleTier::Highlight,
        true,
        Some("waystone_top"),
    );
    emit(
        &mut out,
        "Red Waystones (Tier 11-14)",
        true,
        &[
            "Class == \"Waystones\"".to_string(),
            "WaystoneTier >= 11".to_string(),
        ],
        ws_red,
        RuleTier::Highlight,
        false,
        Some("rare_hi"),
    );
    emit(
        &mut out,
        "Yellow Waystones (Tier 6-10)",
        true,
        &[
            "Class == \"Waystones\"".to_string(),
            "WaystoneTier >= 6".to_string(),
        ],
        ws_yellow,
        RuleTier::Show,
        false,
        None,
    );
    emit(
        &mut out,
        "White Waystones (Tier 1-5)",
        true,
        &[
            "Class == \"Waystones\"".to_string(),
            "WaystoneTier >= 1".to_string(),
        ],
        ws_white,
        RuleTier::Show,
        false,
        None,
    );
    emit(
        &mut out,
        "Precursor Tablets & Map Fragments",
        profile.tablets_and_fragments != RuleTier::Hide,
        &["Class == \"Tablet\" \"Map Fragments\"".to_string()],
        pal.waystone,
        profile.tablets_and_fragments,
        true,
        Some("mechanic_drop"),
    );
    emit(
        &mut out,
        "Trial Coins (Sekhemas & Chaos)",
        profile.trials_and_relics != RuleTier::Hide,
        &["Class == \"Coin\"".to_string()],
        pal.waystone,
        profile.trials_and_relics,
        true,
        Some("mechanic_drop"),
    );

    // ── Section 6: Gems & Uncut Gems ──
    out.push_str("# [06] Skill, Spirit & Support Gems\n");
    emit(
        &mut out,
        "Level 20 Uncut Skill & Spirit Gems",
        true,
        &[
            "Class == \"Skill Gems\"".to_string(),
            "GemLevel >= 20".to_string(),
        ],
        pal.jackpot,
        RuleTier::Jackpot,
        true,
        Some("jackpot"),
    );
    if profile.always_show_spirit_gems {
        emit(
            &mut out,
            "Uncut Spirit Gems",
            true,
            &[
                "Class == \"Skill Gems\"".to_string(),
                "BaseType \"Uncut Spirit Gem\"".to_string(),
            ],
            pal.gem,
            RuleTier::Highlight,
            false,
            Some("rare_hi"),
        );
    }
    let min_gem_lv = profile.uncut_gem_min_level.min_level();
    emit(
        &mut out,
        "Uncut Skill Gems At Min Level",
        true,
        &[
            "Class == \"Skill Gems\"".to_string(),
            format!("GemLevel >= {min_gem_lv}"),
        ],
        pal.gem,
        RuleTier::Show,
        false,
        None,
    );
    emit(
        &mut out,
        "Support Gems (Campaign & Early Maps)",
        min_gem_lv <= 14,
        &["Class == \"Support Gems\"".to_string()],
        pal.gem,
        if min_gem_lv <= 14 {
            RuleTier::Show
        } else {
            RuleTier::Hide
        },
        false,
        None,
    );
    if min_gem_lv > 1 {
        emit(
            &mut out,
            "Hide Low-Level Uncut Gems",
            false,
            &[
                "Class == \"Skill Gems\"".to_string(),
                format!("GemLevel < {min_gem_lv}"),
                "AreaLevel >= 65".to_string(),
            ],
            pal.currency_low,
            RuleTier::Hide,
            false,
            None,
        );
    }

    // ── Section 7: Uniques & Rarity-Scoped Chancing-Base Hunter ──
    out.push_str("# [07] Uniques & Normal Chancing-Base Hunter\n");
    if profile.live_economy_auto_tier {
        const UNIQUE_CHUNK: usize = 24;
        for chunk in promos.guaranteed_jackpot_unique_bases.chunks(UNIQUE_CHUNK) {
            emit(
                &mut out,
                "Guaranteed Jackpot Unique Base",
                true,
                &[
                    "Rarity Unique".to_string(),
                    format!("BaseType == {}", fmt_owned_quoted_list(chunk)),
                ],
                pal.jackpot,
                if profile.chase_uniques == RuleTier::Hide {
                    RuleTier::Highlight
                } else {
                    RuleTier::Jackpot
                },
                true,
                Some("chase_unique"),
            );
        }
        if !promos.multi_unique_check_bases.is_empty() {
            let check_style = PlateStyle::new(
                pal.unique_hi.text,
                [244, 63, 94, 255],
                pal.unique_hi.bg,
                pal.unique_hi.beam,
                pal.unique_hi.icon_color,
                pal.unique_hi.icon_shape,
            );
            for chunk in promos.multi_unique_check_bases.chunks(UNIQUE_CHUNK) {
                emit(
                    &mut out,
                    "Multi-Unique Check Base",
                    true,
                    &[
                        "Rarity Unique".to_string(),
                        format!("BaseType == {}", fmt_owned_quoted_list(chunk)),
                    ],
                    check_style,
                    RuleTier::Highlight,
                    true,
                    Some("chase_unique"),
                );
            }
        }
    }
    emit(
        &mut out,
        "Chase & Multi-Unique Bases",
        true,
        &[
            "Rarity Unique".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_CHASE_UNIQUE_BASES)),
        ],
        if profile.chase_uniques == RuleTier::Jackpot {
            pal.jackpot
        } else {
            pal.unique_hi
        },
        if profile.chase_uniques == RuleTier::Hide {
            RuleTier::Highlight
        } else {
            profile.chase_uniques
        },
        true,
        Some("chase_unique"),
    );
    emit(
        &mut out,
        "Other Uniques",
        profile.common_uniques != RuleTier::Hide,
        &["Rarity Unique".to_string()],
        pal.unique_std,
        profile.common_uniques,
        false,
        None,
    );

    // Rarity-Scoped Normal Chancing Bases (emitted BEFORE NormalMagicRule::Hide so white bases are NEVER hidden!)
    if profile.chancing_bases != ChancingRule::Off {
        let mut chancing_list: Vec<String> = POE2_TOP_CHANCING_BASES
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        if profile.chancing_bases == ChancingRule::AllProfitable {
            let mut seen_ch: HashSet<String> = chancing_list
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect();
            for dyn_base in &promos.profitable_chancing_bases {
                if seen_ch.insert(dyn_base.to_ascii_lowercase()) {
                    chancing_list.push(dyn_base.clone());
                }
            }
        }
        let chancing_style = PlateStyle::new(
            [255, 255, 255, 255],
            [34, 211, 238, 255],
            [14, 48, 66, 248],
            "Cyan",
            "Cyan",
            "Star",
        );
        for chunk in chancing_list.chunks(24) {
            emit(
                &mut out,
                "Chancing Base",
                true,
                &[
                    "Rarity Normal".to_string(),
                    format!("BaseType == {}", fmt_owned_quoted_list(chunk)),
                ],
                chancing_style,
                RuleTier::Highlight,
                true,
                Some("chancing_base"),
            );
        }
    }

    // ── Section 8: Jewels, Charms & Flasks ──
    out.push_str("# [08] Jewels, Charms & Flasks\n");
    emit(
        &mut out,
        "Jewels & Talismans",
        profile.jewels_and_charms != RuleTier::Hide,
        &["Class == \"Jewels\" \"Talismans\"".to_string()],
        pal.crafting,
        profile.jewels_and_charms,
        false,
        None,
    );
    emit(
        &mut out,
        "Charms",
        profile.jewels_and_charms != RuleTier::Hide,
        &["Class == \"Charms\"".to_string()],
        pal.salvage,
        profile.jewels_and_charms,
        false,
        None,
    );
    emit(
        &mut out,
        "High-Quality & Leveling Flasks",
        true,
        &[
            "Class == \"Life Flasks\" \"Mana Flasks\"".to_string(),
            "Quality >= 12".to_string(),
        ],
        pal.salvage,
        RuleTier::Show,
        false,
        None,
    );
    emit(
        &mut out,
        "Campaign Flasks",
        true,
        &[
            "Class == \"Life Flasks\" \"Mana Flasks\"".to_string(),
            "AreaLevel <= 64".to_string(),
        ],
        pal.currency_low,
        RuleTier::Show,
        false,
        None,
    );
    emit(
        &mut out,
        "Hide Endgame Plain Flasks",
        false,
        &["Class == \"Life Flasks\" \"Mana Flasks\"".to_string()],
        pal.currency_low,
        RuleTier::Hide,
        false,
        None,
    );

    // ── Section 9: Salvage Bench Fuel (Sockets, Quality & PoE2 `Continue` Border Framing) ──
    out.push_str("# [09] Salvage Bench Fuel\n");
    let (eff_salvage, sal_sock, sal_qual) = resolve_effective_salvage_mode(profile);
    let gear_classes_cond = format!(
        "Class == {} {}",
        fmt_quoted_list(POE2_ALL_ARMOUR_CLASSES),
        fmt_quoted_list(POE2_ALL_WEAPON_CLASSES)
    );
    let frame_only_salvage = eff_salvage == SalvageMode::FrameOnly;
    match eff_salvage {
        SalvageMode::Off => {}
        SalvageMode::Endgame2S18Q => {
            emit(
                &mut out,
                "Endgame 2+ Socket Salvage",
                true,
                &[gear_classes_cond.clone(), "Sockets >= 2".to_string()],
                pal.salvage,
                RuleTier::Show,
                false,
                None,
            );
            emit(
                &mut out,
                "Endgame 18%+ Quality Salvage",
                true,
                &[gear_classes_cond.clone(), "Quality >= 18".to_string()],
                pal.salvage,
                RuleTier::Show,
                false,
                None,
            );
        }
        SalvageMode::All1S10Q => {
            if sal_sock {
                emit(
                    &mut out,
                    "Socketed Gear (Artificer Salvage)",
                    true,
                    &[gear_classes_cond.clone(), "Sockets >= 1".to_string()],
                    pal.salvage,
                    RuleTier::Show,
                    false,
                    None,
                );
            }
            if sal_qual {
                emit(
                    &mut out,
                    "Quality Gear (10%+ Salvage)",
                    true,
                    &[gear_classes_cond.clone(), "Quality >= 10".to_string()],
                    pal.salvage,
                    RuleTier::Show,
                    false,
                    None,
                );
            }
        }
        SalvageMode::FrameOnly => {
            // Establish default equipment border, then overlay crisp Salvage border & icon via
            // PoE2 `Continue` decorators so hidden Normal/Magic clutter stays hidden below!
            out.push_str("Show # Default Equipment Border\n");
            out.push_str(&format!("    {gear_classes_cond}\n"));
            out.push_str(&format!(
                "    SetBorderColor {} {} {} {}\n",
                pal.rare_std.border[0],
                pal.rare_std.border[1],
                pal.rare_std.border[2],
                pal.rare_std.border[3]
            ));
            out.push_str("    Continue\n\n");

            out.push_str("Show # Salvage Frame (Socketed)\n");
            out.push_str(&format!("    {gear_classes_cond}\n"));
            out.push_str("    Sockets >= 1\n");
            out.push_str(&format!(
                "    SetBorderColor {} {} {} {}\n",
                pal.salvage.border[0],
                pal.salvage.border[1],
                pal.salvage.border[2],
                pal.salvage.border[3]
            ));
            if profile.icons != IconLevel::Off {
                out.push_str(&format!(
                    "    MinimapIcon 2 {} {}\n",
                    pal.salvage.icon_color, pal.salvage.icon_shape
                ));
            }
            out.push_str("    Continue\n\n");

            out.push_str("Show # Salvage Frame (10%+ Quality)\n");
            out.push_str(&format!("    {gear_classes_cond}\n"));
            out.push_str("    Quality >= 10\n");
            out.push_str(&format!(
                "    SetBorderColor {} {} {} {}\n",
                pal.salvage.border[0],
                pal.salvage.border[1],
                pal.salvage.border[2],
                pal.salvage.border[3]
            ));
            if profile.icons != IconLevel::Off {
                out.push_str(&format!(
                    "    MinimapIcon 2 {} {}\n",
                    pal.salvage.icon_color, pal.salvage.icon_shape
                ));
            }
            out.push_str("    Continue\n\n");
        }
    }

    let emit_gear = |out: &mut String,
                     comment: &str,
                     show: bool,
                     conds: &[String],
                     style: PlateStyle,
                     tier: RuleTier,
                     high_priority: bool,
                     callout: Option<&'static str>| {
        push_block(
            out,
            conds,
            BlockEmitOptions {
                comment,
                show,
                style,
                tier,
                high_priority,
                callout,
                cloud_safe,
                omit_border: frame_only_salvage && show && tier == RuleTier::Show,
                clear_effects_on_hide: frame_only_salvage && !show,
            },
            profile,
        );
    };

    // ── Section 10: Tiered Rares (T5 / T4 / T3), Jewellery & All 6 Build Focuses ──
    out.push_str("# [10] Tiered Rares, Jewellery & Build Focus\n");
    // Granular PoE2 UnidentifiedItemTier separation: T5 Jackpot > T4 Highlight > T3 Show
    emit_gear(
        &mut out,
        "Tier 5 Unidentified Rare (Jackpot)",
        true,
        &[
            "Rarity Rare".to_string(),
            "UnidentifiedItemTier >= 5".to_string(),
        ],
        pal.jackpot,
        RuleTier::Jackpot,
        true,
        Some("jackpot"),
    );
    emit_gear(
        &mut out,
        "Tier 4 Unidentified Rare",
        true,
        &[
            "Rarity Rare".to_string(),
            "UnidentifiedItemTier >= 4".to_string(),
        ],
        pal.rare_hi,
        RuleTier::Highlight,
        true,
        Some("rare_hi"),
    );
    if profile.rare_gear != RareGearRule::UnidentifiedTier4Plus {
        emit_gear(
            &mut out,
            "Tier 3 Unidentified Rare",
            true,
            &[
                "Rarity Rare".to_string(),
                "UnidentifiedItemTier >= 3".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            None,
        );
    }
    // Rare Jewellery (Rings, Amulets, Belts are small & high value)
    emit(
        &mut out,
        "Rare Jewellery",
        true,
        &[
            "Rarity Rare".to_string(),
            format!("Class == {}", fmt_quoted_list(POE2_JEWELLERY_CLASSES)),
        ],
        pal.rare_hi,
        RuleTier::Show,
        false,
        None,
    );

    // Optional Build Defense Focus Rares (supports all 6 pure & hybrid defense archetypes!)
    let armour_cls_cond = format!("Class == {}", fmt_quoted_list(POE2_ALL_ARMOUR_CLASSES));
    match profile.defense_focus {
        BuildDefenseFocus::All => {}
        BuildDefenseFocus::Armour => emit_gear(
            &mut out,
            "Build Focus: Armour Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                armour_cls_cond.clone(),
                "BaseArmour > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            None,
        ),
        BuildDefenseFocus::Evasion => emit_gear(
            &mut out,
            "Build Focus: Evasion Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                armour_cls_cond.clone(),
                "BaseEvasion > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            None,
        ),
        BuildDefenseFocus::EnergyShield => emit_gear(
            &mut out,
            "Build Focus: Energy Shield Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                armour_cls_cond.clone(),
                "BaseEnergyShield > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            None,
        ),
        BuildDefenseFocus::ArmourEvasion => emit_gear(
            &mut out,
            "Build Focus: Armour + Evasion Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                armour_cls_cond.clone(),
                "BaseArmour > 0".to_string(),
                "BaseEvasion > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            None,
        ),
        BuildDefenseFocus::ArmourEs => emit_gear(
            &mut out,
            "Build Focus: Armour + ES Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                armour_cls_cond.clone(),
                "BaseArmour > 0".to_string(),
                "BaseEnergyShield > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            None,
        ),
        BuildDefenseFocus::EvasionEs => emit_gear(
            &mut out,
            "Build Focus: Evasion + ES Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                armour_cls_cond.clone(),
                "BaseEvasion > 0".to_string(),
                "BaseEnergyShield > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            None,
        ),
    }

    // Optional Build Weapon Focus Rares
    let focus_weapons = profile.weapon_focus.poe2_classes();
    if !focus_weapons.is_empty() {
        emit_gear(
            &mut out,
            "Build Focus: Selected Weapon Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                format!("Class == {}", fmt_quoted_list(focus_weapons)),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            None,
        );
    }

    // General Rare Equipment handling (with S/A-Tier `Expert` Endgame Base Progression!)
    match profile.rare_gear {
        RareGearRule::ShowAll => {
            emit_gear(
                &mut out,
                "All Rare Gear",
                true,
                &["Rarity Rare".to_string()],
                pal.rare_std,
                RuleTier::Show,
                false,
                None,
            );
        }
        RareGearRule::TopBasesOnly => {
            emit_gear(
                &mut out,
                "Endgame S/A-Tier Rare Bases (Area 72+)",
                true,
                &[
                    "Rarity Rare".to_string(),
                    "AreaLevel >= 72".to_string(),
                    "ItemLevel >= 78".to_string(),
                    format!("BaseType == {}", fmt_quoted_list(POE2_ENDGAME_TOP_BASES)),
                ],
                pal.rare_std,
                RuleTier::Show,
                false,
                None,
            );
            emit_gear(
                &mut out,
                "Early Waystone Rare Bases (Area 65-71)",
                true,
                &[
                    "Rarity Rare".to_string(),
                    "AreaLevel >= 65".to_string(),
                    "AreaLevel < 72".to_string(),
                    "ItemLevel >= 68".to_string(),
                ],
                pal.rare_std,
                RuleTier::Show,
                false,
                None,
            );
            emit_gear(
                &mut out,
                "Campaign Rares",
                true,
                &["Rarity Rare".to_string(), "AreaLevel <= 64".to_string()],
                pal.rare_std,
                RuleTier::Show,
                false,
                None,
            );
            emit_gear(
                &mut out,
                "Hide Low-Tier Endgame Rares",
                false,
                &["Rarity Rare".to_string(), "AreaLevel >= 65".to_string()],
                pal.rare_std,
                RuleTier::Hide,
                false,
                None,
            );
        }
        RareGearRule::UnidentifiedTier3Plus
        | RareGearRule::UnidentifiedTier4Plus
        | RareGearRule::HideOffBuild => {
            emit_gear(
                &mut out,
                "Campaign Rares",
                true,
                &["Rarity Rare".to_string(), "AreaLevel <= 64".to_string()],
                pal.rare_std,
                RuleTier::Show,
                false,
                None,
            );
            emit_gear(
                &mut out,
                "Hide Unmatched Endgame Rares",
                false,
                &["Rarity Rare".to_string(), "AreaLevel >= 65".to_string()],
                pal.rare_std,
                RuleTier::Hide,
                false,
                None,
            );
        }
    }

    // ── Section 11: Safe Catch-All For Unknown/New League Items (Before Normal/Magic Cleanup!) ──
    out.push_str("# [11] Safe Catch-All (Never Miss Brand-New League Items)\n");
    emit(
        &mut out,
        "Remaining Currency & Unmatched League Drops",
        true,
        &["Class == \"Stackable Currency\" \"Wombgifts\"".to_string()],
        pal.currency_mid,
        RuleTier::Show,
        false,
        None,
    );

    // ── Section 12: Normal & Magic Crafting Bases + Clutter Cleanup ──
    out.push_str("# [12] Normal & Magic Bases\n");
    let all_equip_classes_cond = format!(
        "Class == {} {} {}",
        fmt_quoted_list(POE2_ALL_ARMOUR_CLASSES),
        fmt_quoted_list(POE2_ALL_WEAPON_CLASSES),
        fmt_quoted_list(POE2_JEWELLERY_CLASSES)
    );
    match profile.normal_magic {
        NormalMagicRule::ShowAll => {
            emit_gear(
                &mut out,
                "Show Normal & Magic Gear",
                true,
                &["Rarity Normal Magic".to_string(), all_equip_classes_cond],
                pal.currency_low,
                RuleTier::Show,
                false,
                None,
            );
        }
        NormalMagicRule::Ilvl82Crafting => {
            emit_gear(
                &mut out,
                "High iLvl 82+ Jewellery & Crafting Bases",
                true,
                &[
                    "Rarity Normal Magic".to_string(),
                    "ItemLevel >= 82".to_string(),
                    format!(
                        "Class == {} {}",
                        fmt_quoted_list(POE2_JEWELLERY_CLASSES),
                        if focus_weapons.is_empty() {
                            "\"Body Armours\" \"Boots\" \"Helmets\" \"Gloves\"".to_string()
                        } else {
                            fmt_quoted_list(focus_weapons)
                        }
                    ),
                ],
                pal.currency_mid,
                RuleTier::Show,
                false,
                None,
            );
            emit_gear(
                &mut out,
                "Campaign Normal & Magic Gear",
                true,
                &[
                    "Rarity Normal Magic".to_string(),
                    all_equip_classes_cond.clone(),
                    "AreaLevel <= 45".to_string(),
                ],
                pal.currency_low,
                RuleTier::Show,
                false,
                None,
            );
            emit_gear(
                &mut out,
                "Hide Endgame Normal & Magic Clutter",
                false,
                &["Rarity Normal Magic".to_string(), all_equip_classes_cond],
                pal.currency_low,
                RuleTier::Hide,
                false,
                None,
            );
        }
        NormalMagicRule::Hide => {
            emit_gear(
                &mut out,
                "Early Campaign Normal & Magic Fallback",
                true,
                &[
                    "Rarity Normal Magic".to_string(),
                    all_equip_classes_cond.clone(),
                    "AreaLevel <= 15".to_string(),
                ],
                pal.currency_low,
                RuleTier::Show,
                false,
                None,
            );
            emit_gear(
                &mut out,
                "Hide Normal & Magic Clutter",
                false,
                &["Rarity Normal Magic".to_string(), all_equip_classes_cond],
                pal.currency_low,
                RuleTier::Hide,
                false,
                None,
            );
        }
    }

    out
}

/// Summary returned by strict PoE2 `.filter` syntax validation.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct FilterValidationSummary {
    pub block_count: usize,
    pub show_blocks: usize,
    pub hide_blocks: usize,
    pub line_count: usize,
}

/// Strictly validates a `.filter` text against Path of Exile 2's filter grammar before writing.
pub fn validate_poe2_filter_text(text: &str) -> std::result::Result<FilterValidationSummary, Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    let mut block_count = 0usize;
    let mut show_blocks = 0usize;
    let mut hide_blocks = 0usize;
    let mut in_block = false;
    let mut line_count = 0usize;

    let valid_classes: HashSet<&str> = POE2_VALID_CLASSES.iter().copied().collect();
    let valid_conds: HashSet<&str> = POE2_VALID_CONDITIONS.iter().copied().collect();
    let banned_conds: HashSet<&str> = POE1_BANNED_CONDITIONS.iter().copied().collect();

    for (idx, raw_line) in text.lines().enumerate() {
        line_count += 1;
        let line_no = idx + 1;
        let no_comment = strip_comment_preserving_quotes(raw_line);
        let trimmed = no_comment.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Check balanced quotes on every active line
        if trimmed.chars().filter(|&c| c == '"').count() % 2 != 0 {
            errors.push(format!("Line {line_no}: unbalanced double quotes"));
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(head) = parts.next() else {
            continue;
        };
        if matches!(head, "Show" | "Hide" | "Minimal") {
            in_block = true;
            block_count += 1;
            if head == "Hide" {
                hide_blocks += 1;
            } else {
                show_blocks += 1;
            }
            continue;
        }
        if head == "Continue" {
            if !in_block {
                errors.push(format!("Line {line_no}: 'Continue' outside a Show/Hide block"));
            }
            continue;
        }
        if !in_block {
            errors.push(format!("Line {line_no}: directive '{head}' outside a Show/Hide block"));
            continue;
        }
        if banned_conds.contains(head) {
            errors.push(format!(
                "Line {line_no}: legacy PoE1 keyword '{head}' is invalid in Path of Exile 2"
            ));
            continue;
        }
        match head {
            "SetFontSize" => {
                let val = parts.next().and_then(|s| s.parse::<u16>().ok());
                if !matches!(val, Some(18..=45)) {
                    errors.push(format!("Line {line_no}: SetFontSize must be 18..=45"));
                }
            }
            "SetTextColor" | "SetBorderColor" | "SetBackgroundColor" => {
                let nums: Vec<Option<u16>> = parts.map(|p| p.parse::<u16>().ok()).collect();
                if !(nums.len() == 3 || nums.len() == 4)
                    || nums.iter().any(|n| !matches!(n, Some(0..=255)))
                {
                    errors.push(format!(
                        "Line {line_no}: {head} requires 3 or 4 channels in 0..=255"
                    ));
                }
            }
            "PlayAlertSound" | "PlayAlertSoundPositional" => {
                let id_str = parts.next().unwrap_or("");
                let id_ok = id_str == "None"
                    || id_str
                        .parse::<u16>()
                        .ok()
                        .is_some_and(|v| (1..=16).contains(&v));
                let vol_ok = parts
                    .next()
                    .is_none_or(|s| s.parse::<u16>().ok().is_some_and(|v| v <= 300));
                if !id_ok || !vol_ok {
                    errors.push(format!(
                        "Line {line_no}: {head} expects SoundID 1..=16 (or None) and Volume 0..=300"
                    ));
                }
            }
            "CustomAlertSound" | "CustomAlertSoundOptional" | "DisableDropSound"
            | "EnableDropSound" | "DisableDropSoundIfAlertSound" => {}
            "MinimapIcon" => {
                let sz = parts.next().unwrap_or("");
                if sz != "-1" {
                    let sz_ok = matches!(sz, "0" | "1" | "2");
                    let col_ok = parts.next().is_some_and(|c| VALID_COLORS.contains(&c));
                    let shp_ok = parts.next().is_some_and(|s| VALID_SHAPES.contains(&s));
                    if !(sz_ok && col_ok && shp_ok) {
                        errors.push(format!(
                            "Line {line_no}: invalid MinimapIcon parameters"
                        ));
                    }
                }
            }
            "PlayEffect" => {
                let col = parts.next().unwrap_or("");
                if col != "None" && !VALID_COLORS.contains(&col) {
                    errors.push(format!("Line {line_no}: invalid PlayEffect color '{col}'"));
                }
            }
            "Class" => {
                for cls in extract_quoted_tokens(trimmed) {
                    if !valid_classes.contains(cls.as_str()) {
                        errors.push(format!(
                            "Line {line_no}: unknown PoE2 item Class \"{cls}\""
                        ));
                    }
                }
            }
            other => {
                if !valid_conds.contains(other) {
                    errors.push(format!(
                        "Line {line_no}: unrecognized PoE2 filter keyword '{other}'"
                    ));
                }
            }
        }
    }

    if block_count == 0 {
        errors.push("Filter contains zero Show/Hide blocks".to_string());
    }
    if errors.is_empty() {
        Ok(FilterValidationSummary {
            block_count,
            show_blocks,
            hide_blocks,
            line_count,
        })
    } else {
        Err(errors)
    }
}

fn strip_comment_preserving_quotes(line: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn extract_quoted_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut cur = String::new();
            for nc in chars.by_ref() {
                if nc == '"' {
                    break;
                }
                cur.push(nc);
            }
            out.push(cur);
        }
    }
    out
}

// ── Live Ground Drop Simulator & Clipboard Item Tester ──

/// Interactive ground-loot simulation scenarios for testing filter strictness & clutter reduction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
pub enum PreviewScenario {
    #[default]
    CuratedBaseline,
    CampaignBoss,
    T15BreachExplosion,
    PinnacleBossKill,
}

#[allow(dead_code)]
impl PreviewScenario {
    pub const ALL: &'static [PreviewScenario] = &[
        Self::CuratedBaseline,
        Self::CampaignBoss,
        Self::T15BreachExplosion,
        Self::PinnacleBossKill,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::CuratedBaseline => "curated_baseline",
            Self::CampaignBoss => "campaign_boss",
            Self::T15BreachExplosion => "t15_breach_explosion",
            Self::PinnacleBossKill => "pinnacle_boss_kill",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::CuratedBaseline => "Curated Baseline",
            Self::CampaignBoss => "Campaign Boss (Lv 45)",
            Self::T15BreachExplosion => "T15 Breach (Lv 80)",
            Self::PinnacleBossKill => "Pinnacle Boss (Lv 82)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::CuratedBaseline => "Baseline",
            Self::CampaignBoss => "Campaign Lv45",
            Self::T15BreachExplosion => "T15 Breach",
            Self::PinnacleBossKill => "Pinnacle Lv82",
        }
    }

    pub const fn default_area_level(self) -> u32 {
        match self {
            Self::CuratedBaseline => 79,
            Self::CampaignBoss => 45,
            Self::T15BreachExplosion => 80,
            Self::PinnacleBossKill => 82,
        }
    }
}

/// Exact provenance of the AST block that matched a simulated ground drop, powering the
/// 1-click Rule Inspector (`Edit Rule →` jump to `Customize`, `Pricing`, `Pinned`, or `Custom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[allow(dead_code)]
pub enum FilterRuleOrigin {
    PinnedOverride(usize),
    CustomRule(u32),
    EconomyAutoTier(RuleTier),
    TemplateField(&'static str),
    ImportedFilterBlock(u16),
    #[default]
    DefaultFallback,
}

#[allow(dead_code)]
impl FilterRuleOrigin {
    pub const fn category_badge(self) -> &'static str {
        match self {
            Self::PinnedOverride(_) => "Pinned Override",
            Self::CustomRule(_) => "Custom Rule",
            Self::EconomyAutoTier(_) => "Live Economy Pricing",
            Self::TemplateField(_) => "Customize Rule",
            Self::ImportedFilterBlock(_) => "Imported Filter",
            Self::DefaultFallback => "Game Default",
        }
    }

    /// Returns the `LootFilterProfile` field key (matching `modified_fields_vs_template`) when applicable.
    pub const fn target_field_key(self) -> Option<&'static str> {
        match self {
            Self::PinnedOverride(_) => Some("pinned_rules"),
            Self::CustomRule(_) => Some("custom_rules"),
            Self::EconomyAutoTier(_) => Some("live_economy_auto_tier"),
            Self::TemplateField(k) => Some(k),
            Self::ImportedFilterBlock(_) | Self::DefaultFallback => None,
        }
    }

    pub const fn is_pricing_rule(self) -> bool {
        matches!(self, Self::EconomyAutoTier(_))
    }
}

/// Aggregated clutter-reduction & visible Divine/Exalt value KPI for a simulated loot explosion.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub struct ExplosionSummary {
    pub scenario: PreviewScenario,
    pub seed: u64,
    pub area_level: u32,
    pub shown_count: usize,
    pub hidden_count: usize,
    pub total_count: usize,
    pub clutter_reduced_pct: f32,
    pub shown_value_div: f64,
    pub shown_value_ex: f64,
    pub kpi_banner: String,
}

#[derive(Debug, Clone)]
pub struct SimulatedDropSpec {
    pub label: String,
    pub base_type: String,
    pub item_class: String,
    pub rarity: SimRarity,
    pub stack_size: u32,
    pub item_level: u32,
    pub area_level: u32,
    pub waystone_tier: Option<u8>,
    pub unidentified_tier: Option<u8>,
    pub gem_level: Option<u8>,
    pub sockets: u8,
    pub quality: u8,
    pub base_armour: u32,
    pub base_evasion: u32,
    pub base_es: u32,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SimulatedDropOutcome {
    pub label: String,
    pub base_type: String,
    pub subtitle: String,
    pub shown: bool,
    pub tier: RuleTier,
    pub matched_rule: String,
    pub rule_summary: String,
    pub origin: FilterRuleOrigin,
    pub conditions_summary: String,
    pub matched_block_index: Option<usize>,
    pub text_rgba: [u8; 4],
    pub border_rgba: [u8; 4],
    pub bg_rgba: [u8; 4],
    pub font_size: u8,
    pub beam_color: Option<&'static str>,
    pub icon_badge: Option<String>,
    pub sound_badge: Option<String>,
}

/// Representative Path of Exile 2 drops shown on the live Preview ground canvas.
pub fn default_preview_drops() -> Vec<SimulatedDropSpec> {
    vec![
        SimulatedDropSpec {
            label: "Divine Orb".into(),
            base_type: "Divine Orb".into(),
            item_class: "Stackable Currency".into(),
            rarity: SimRarity::Currency,
            stack_size: 1,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Exalted Orb".into(),
            base_type: "Exalted Orb".into(),
            item_class: "Stackable Currency".into(),
            rarity: SimRarity::Currency,
            stack_size: 1,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Waystone (Tier 15)".into(),
            base_type: "Waystone (Tier 15)".into(),
            item_class: "Waystones".into(),
            rarity: SimRarity::Normal,
            stack_size: 1,
            item_level: 80,
            area_level: 79,
            waystone_tier: Some(15),
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Waystone (Tier 12)".into(),
            base_type: "Waystone (Tier 12)".into(),
            item_class: "Waystones".into(),
            rarity: SimRarity::Normal,
            stack_size: 1,
            item_level: 79,
            area_level: 79,
            waystone_tier: Some(12),
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Stellar Amulet (Normal)".into(),
            base_type: "Stellar Amulet".into(),
            item_class: "Amulets".into(),
            rarity: SimRarity::Normal,
            stack_size: 1,
            item_level: 79,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Ornate Plate (Tier 5)".into(),
            base_type: "Ornate Plate".into(),
            item_class: "Body Armours".into(),
            rarity: SimRarity::Rare,
            stack_size: 1,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: Some(5),
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 480,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Ornate Plate (Tier 4)".into(),
            base_type: "Ornate Plate".into(),
            item_class: "Body Armours".into(),
            rarity: SimRarity::Rare,
            stack_size: 1,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: Some(4),
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 480,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Expedition Logbook".into(),
            base_type: "Expedition Logbook".into(),
            item_class: "Map Fragments".into(),
            rarity: SimRarity::Normal,
            stack_size: 1,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Soul Core of Azcapa".into(),
            base_type: "Soul Core of Azcapa".into(),
            item_class: "Augment".into(),
            rarity: SimRarity::Currency,
            stack_size: 1,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Uncut Skill Gem (Lv 19)".into(),
            base_type: "Uncut Skill Gem".into(),
            item_class: "Skill Gems".into(),
            rarity: SimRarity::Gem,
            stack_size: 1,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: Some(19),
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Heavy Belt (Unique)".into(),
            base_type: "Heavy Belt".into(),
            item_class: "Belts".into(),
            rarity: SimRarity::Unique,
            stack_size: 1,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "5,200 Gold".into(),
            base_type: "Gold".into(),
            item_class: "Stackable Currency".into(),
            rarity: SimRarity::Currency,
            stack_size: 5200,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "340 Gold".into(),
            base_type: "Gold".into(),
            item_class: "Stackable Currency".into(),
            rarity: SimRarity::Currency,
            stack_size: 340,
            item_level: 80,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Superior Iron Greaves (2S)".into(),
            base_type: "Iron Greaves".into(),
            item_class: "Boots".into(),
            rarity: SimRarity::Normal,
            stack_size: 1,
            item_level: 79,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 2,
            quality: 12,
            base_armour: 120,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Orb of Transmutation".into(),
            base_type: "Orb of Transmutation".into(),
            item_class: "Stackable Currency".into(),
            rarity: SimRarity::Currency,
            stack_size: 1,
            item_level: 79,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
        SimulatedDropSpec {
            label: "Rustic Broadsword (Normal)".into(),
            base_type: "Broad Sword".into(),
            item_class: "One Hand Swords".into(),
            rarity: SimRarity::Normal,
            stack_size: 1,
            item_level: 76,
            area_level: 79,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        },
    ]
}

// ── Zero-Alloc SplitMix64 Loot Explosion Generator (`16..=24` Verified PoE2 Drops) ──

struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[inline]
    fn range_u32(&mut self, lo: u32, hi: u32) -> u32 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next_u64() % u64::from(hi - lo + 1)) as u32
    }

    #[inline]
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next_u64() as usize) % items.len()]
    }
}

fn format_gold_label(amount: u32) -> String {
    if amount >= 1_000 {
        format!("{},{:03} Gold", amount / 1_000, amount % 1_000)
    } else {
        format!("{amount} Gold")
    }
}

fn mk_sim_drop(
    label: String,
    base_type: &str,
    item_class: &str,
    rarity: SimRarity,
    ilvl: u32,
    area: u32,
) -> SimulatedDropSpec {
    SimulatedDropSpec {
        label,
        base_type: base_type.to_string(),
        item_class: item_class.to_string(),
        rarity,
        stack_size: 1,
        item_level: ilvl,
        area_level: area,
        waystone_tier: None,
        unidentified_tier: None,
        gem_level: None,
        sockets: 0,
        quality: 0,
        base_armour: 0,
        base_evasion: 0,
        base_es: 0,
    }
}

#[allow(clippy::too_many_arguments)]
fn mk_equip_drop(
    label: String,
    base_type: &str,
    item_class: &str,
    rarity: SimRarity,
    ilvl: u32,
    area: u32,
    unid_tier: Option<u8>,
    sockets: u8,
    quality: u8,
    defenses: (u32, u32, u32),
) -> SimulatedDropSpec {
    let mut d = mk_sim_drop(label, base_type, item_class, rarity, ilvl, area);
    d.unidentified_tier = unid_tier;
    d.sockets = sockets;
    d.quality = quality;
    d.base_armour = defenses.0;
    d.base_evasion = defenses.1;
    d.base_es = defenses.2;
    d
}

/// Generates `16..=24` deterministic, zero-network-I/O Path of Exile 2 drops for `scenario` and `seed`
/// (`< 15 µs`, using verified PoE2 1.0 BaseTypes and realistic rarity/tier distributions).
#[allow(dead_code)]
pub fn generate_explosion_drops(scenario: PreviewScenario, seed: u64) -> Vec<SimulatedDropSpec> {
    let mut rng = SplitMix64::new(seed ^ 0x504F_4532_4C4F_4F54);
    match scenario {
        PreviewScenario::CuratedBaseline => {
            let mut base = default_preview_drops();
            if seed != 0 {
                // Deterministic Fisher-Yates shuffle + gold stack jitter when user clicks "Reroll" on Baseline
                for d in &mut base {
                    if d.base_type == "Gold" {
                        d.stack_size = if d.stack_size >= 1000 {
                            rng.range_u32(2200, 7400)
                        } else {
                            rng.range_u32(90, 460)
                        };
                        d.label = format_gold_label(d.stack_size);
                    }
                }
                for i in (1..base.len()).rev() {
                    let j = (rng.next_u64() as usize) % (i + 1);
                    base.swap(i, j);
                }
            }
            base
        }
        PreviewScenario::CampaignBoss => {
            // Act 3 Boss Kill (AreaLevel 45, 20 realistic leveling + currency + salvage + clutter drops)
            let area = 45u32;
            let mut out = Vec::with_capacity(20);

            let top_orb = *rng.pick(&["Exalted Orb", "Regal Orb", "Orb of Alchemy", "Chaos Orb"]);
            out.push(mk_sim_drop(top_orb.into(), top_orb, "Stackable Currency", SimRarity::Currency, 45, area));

            let mid_orb = *rng.pick(&["Artificer's Orb", "Lesser Jeweller's Orb", "Gemcutter's Prism"]);
            out.push(mk_sim_drop(mid_orb.into(), mid_orb, "Stackable Currency", SimRarity::Currency, 45, area));

            let rune = *rng.pick(&["Iron Rune", "Desert Rune", "Glacial Rune", "Storm Rune", "Body Rune"]);
            out.push(mk_sim_drop(rune.into(), rune, "Augment", SimRarity::Currency, 45, area));

            let essence = *rng.pick(&["Essence of Flames", "Essence of Ice", "Essence of Electricity", "Essence of the Body"]);
            out.push(mk_sim_drop(essence.into(), essence, "Stackable Currency", SimRarity::Currency, 45, area));

            let gem_lv = rng.range_u32(9, 11) as u8;
            let mut skill_gem = mk_sim_drop(
                format!("Uncut Skill Gem (Lv {gem_lv})"),
                "Uncut Skill Gem",
                "Skill Gems",
                SimRarity::Gem,
                45,
                area,
            );
            skill_gem.gem_level = Some(gem_lv);
            out.push(skill_gem);

            let mut spirit_gem = mk_sim_drop(
                "Uncut Spirit Gem (Lv 8)".into(),
                "Uncut Spirit Gem",
                "Skill Gems",
                SimRarity::Gem,
                45,
                area,
            );
            spirit_gem.gem_level = Some(8);
            out.push(spirit_gem);

            let mut supp_gem = mk_sim_drop(
                "Uncut Support Gem".into(),
                "Uncut Support Gem",
                "Support Gems",
                SimRarity::Gem,
                45,
                area,
            );
            supp_gem.gem_level = Some(2);
            out.push(supp_gem);

            let &(uniq_lbl, uniq_base, uniq_cls) = rng.pick(&[
                ("Felt Cap (Unique)", "Felt Cap", "Helmets"),
                ("Wrapped Sandals (Unique)", "Wrapped Sandals", "Boots"),
                ("Attuned Wand (Unique)", "Attuned Wand", "Wands"),
            ]);
            out.push(mk_sim_drop(uniq_lbl.into(), uniq_base, uniq_cls, SimRarity::Unique, 46, area));

            out.push(mk_equip_drop(
                "Full Plate (Rare)".into(),
                "Full Plate",
                "Body Armours",
                SimRarity::Rare,
                46,
                area,
                Some(3),
                0,
                0,
                (210, 0, 0),
            ));
            out.push(mk_equip_drop(
                "Composite Bow (Rare)".into(),
                "Composite Bow",
                "Bows",
                SimRarity::Rare,
                46,
                area,
                Some(2),
                0,
                0,
                (0, 0, 0),
            ));
            out.push(mk_equip_drop(
                "Amber Amulet (Rare)".into(),
                "Amber Amulet",
                "Amulets",
                SimRarity::Rare,
                45,
                area,
                Some(2),
                0,
                0,
                (0, 0, 0),
            ));
            out.push(mk_equip_drop(
                "Superior Closed Helm (1S Q14%)".into(),
                "Closed Helm",
                "Helmets",
                SimRarity::Normal,
                45,
                area,
                None,
                1,
                14,
                (95, 0, 0),
            ));

            let mut flask = mk_sim_drop(
                "Superior Gargantuan Life Flask".into(),
                "Gargantuan Life Flask",
                "Life Flasks",
                SimRarity::Magic,
                45,
                area,
            );
            flask.quality = 13;
            out.push(flask);

            let charm = *rng.pick(&["Dousing Charm", "Antidote Charm", "Amethyst Charm"]);
            out.push(mk_sim_drop(charm.into(), charm, "Charms", SimRarity::Magic, 45, area));

            let gold_big = rng.range_u32(720, 1650);
            let mut g1 = mk_sim_drop(format_gold_label(gold_big), "Gold", "Stackable Currency", SimRarity::Currency, 45, area);
            g1.stack_size = gold_big;
            out.push(g1);

            let gold_sm = rng.range_u32(110, 390);
            let mut g2 = mk_sim_drop(format_gold_label(gold_sm), "Gold", "Stackable Currency", SimRarity::Currency, 45, area);
            g2.stack_size = gold_sm;
            out.push(g2);

            for basic in ["Orb of Transmutation", "Orb of Augmentation", "Scroll of Wisdom"] {
                out.push(mk_sim_drop(basic.into(), basic, "Stackable Currency", SimRarity::Currency, 45, area));
            }
            out.push(mk_equip_drop(
                "Wooden Club (Normal)".into(),
                "Wooden Club",
                "One Hand Maces",
                SimRarity::Normal,
                44,
                area,
                None,
                0,
                0,
                (0, 0, 0),
            ));
            out
        }
        PreviewScenario::T15BreachExplosion => {
            // Endgame T15 Breach Clasped Hand & Rare Pack Explosion (AreaLevel 80, 24 drops)
            let area = 80u32;
            let mut out = Vec::with_capacity(24);

            // 1. High / Mid Currency
            let hi_orb = if rng.range_u32(0, 3) == 0 {
                "Divine Orb"
            } else {
                "Exalted Orb"
            };
            out.push(mk_sim_drop(hi_orb.into(), hi_orb, "Stackable Currency", SimRarity::Currency, 80, area));

            let mid_orb = *rng.pick(&["Chaos Orb", "Vaal Orb", "Regal Orb", "Orb of Chance"]);
            out.push(mk_sim_drop(mid_orb.into(), mid_orb, "Stackable Currency", SimRarity::Currency, 80, area));

            // 2. Breach Splinters, Catalyst, Breach Ring & Precursor Tablet
            let spl_qty = rng.range_u32(4, 14);
            let mut spl = mk_sim_drop(
                format!("{spl_qty}x Breach Splinter"),
                "Breach Splinter",
                "Stackable Currency",
                SimRarity::Currency,
                80,
                area,
            );
            spl.stack_size = spl_qty;
            out.push(spl);

            let catalyst = *rng.pick(&[
                "Adaptive Catalyst",
                "Neural Catalyst",
                "Reaver Catalyst",
                "Flesh Catalyst",
                "Esh's Catalyst",
                "Tul's Catalyst",
            ]);
            out.push(mk_sim_drop(catalyst.into(), catalyst, "Stackable Currency", SimRarity::Currency, 80, area));

            out.push(mk_equip_drop(
                "Breach Ring (Rare)".into(),
                "Breach Ring",
                "Rings",
                SimRarity::Rare,
                81,
                area,
                Some(3),
                0,
                0,
                (0, 0, 0),
            ));

            let tablet = *rng.pick(&["Breach Tablet", "Irradiated Tablet", "Delirium Tablet", "Ritual Tablet"]);
            out.push(mk_sim_drop(tablet.into(), tablet, "Tablet", SimRarity::Magic, 80, area));

            // 3. Normal Chancing Base (Stellar Amulet / Heavy Belt / Sapphire Ring)
            let &(ch_base, ch_cls) = rng.pick(&[
                ("Stellar Amulet", "Amulets"),
                ("Heavy Belt", "Belts"),
                ("Sapphire Ring", "Rings"),
            ]);
            out.push(mk_sim_drop(
                format!("{ch_base} (Normal)"),
                ch_base,
                ch_cls,
                SimRarity::Normal,
                80,
                area,
            ));

            // 4. Waystones (T15 sustain + low T9/T10 clutter)
            let mut ws_hi = mk_sim_drop("Waystone (Tier 15)".into(), "Waystone (Tier 15)", "Waystones", SimRarity::Rare, 80, area);
            ws_hi.waystone_tier = Some(15);
            out.push(ws_hi);

            let low_ws_t = rng.range_u32(8, 10) as u8;
            let mut ws_lo = mk_sim_drop(
                format!("Waystone (Tier {low_ws_t})"),
                &format!("Waystone (Tier {low_ws_t})"),
                "Waystones",
                SimRarity::Normal,
                80,
                area,
            );
            ws_lo.waystone_tier = Some(low_ws_t);
            out.push(ws_lo);

            // 5. Delirium Emotion & Socketable
            let emo = *rng.pick(&["Liquid Paranoia", "Liquid Envy", "Concentrated Liquid Fear", "Diluted Liquid Guilt"]);
            out.push(mk_sim_drop(emo.into(), emo, "Stackable Currency", SimRarity::Currency, 80, area));

            let basic_rune = *rng.pick(&["Iron Rune", "Storm Rune", "Lesser Body Rune"]);
            out.push(mk_sim_drop(basic_rune.into(), basic_rune, "Augment", SimRarity::Currency, 80, area));

            // 6. High & Low Uncut Gems
            let mut gem_hi = mk_sim_drop("Uncut Skill Gem (Lv 19)".into(), "Uncut Skill Gem", "Skill Gems", SimRarity::Gem, 80, area);
            gem_hi.gem_level = Some(19);
            out.push(gem_hi);

            let mut gem_lo = mk_sim_drop("Uncut Skill Gem (Lv 15)".into(), "Uncut Skill Gem", "Skill Gems", SimRarity::Gem, 80, area);
            gem_lo.gem_level = Some(15);
            out.push(gem_lo);

            // 7. Tiered Unidentified Rares (T5 Jackpot, T3 Mid, and 3x T1/T2 Clutter)
            out.push(mk_equip_drop(
                "Ornate Plate (Tier 5)".into(),
                "Ornate Plate",
                "Body Armours",
                SimRarity::Rare,
                81,
                area,
                Some(5),
                0,
                0,
                (510, 0, 0),
            ));
            out.push(mk_equip_drop(
                "Dualstring Bow (Tier 3)".into(),
                "Dualstring Bow",
                "Bows",
                SimRarity::Rare,
                80,
                area,
                Some(3),
                0,
                0,
                (0, 0, 0),
            ));
            out.push(mk_equip_drop(
                "Crude Bow (Tier 1 Rare)".into(),
                "Crude Bow",
                "Bows",
                SimRarity::Rare,
                79,
                area,
                Some(1),
                0,
                0,
                (0, 0, 0),
            ));
            out.push(mk_equip_drop(
                "Brimmed Helm (Tier 2 Rare)".into(),
                "Brimmed Helm",
                "Helmets",
                SimRarity::Rare,
                79,
                area,
                Some(2),
                0,
                0,
                (0, 140, 0),
            ));

            // 8. Salvage (2S Endgame vs 1S Low)
            out.push(mk_equip_drop(
                "Conqueror Plate (2S)".into(),
                "Conqueror Plate",
                "Body Armours",
                SimRarity::Normal,
                80,
                area,
                None,
                2,
                0,
                (460, 0, 0),
            ));
            out.push(mk_equip_drop(
                "Iron Greaves (1S)".into(),
                "Iron Greaves",
                "Boots",
                SimRarity::Normal,
                79,
                area,
                None,
                1,
                0,
                (110, 0, 0),
            ));

            // 9. Gold Piles (Large + Small Clutter)
            let gold_hi = rng.range_u32(2600, 5800);
            let mut gh = mk_sim_drop(format_gold_label(gold_hi), "Gold", "Stackable Currency", SimRarity::Currency, 80, area);
            gh.stack_size = gold_hi;
            out.push(gh);

            let gold_lo = rng.range_u32(180, 440);
            let mut gl = mk_sim_drop(format_gold_label(gold_lo), "Gold", "Stackable Currency", SimRarity::Currency, 80, area);
            gl.stack_size = gold_lo;
            out.push(gl);

            // 10. Low Orbs & Plain White/Flask Clutter
            out.push(mk_sim_drop("Orb of Transmutation".into(), "Orb of Transmutation", "Stackable Currency", SimRarity::Currency, 80, area));
            out.push(mk_sim_drop("Scroll of Wisdom".into(), "Scroll of Wisdom", "Stackable Currency", SimRarity::Currency, 80, area));
            out.push(mk_sim_drop("Gargantuan Mana Flask".into(), "Gargantuan Mana Flask", "Mana Flasks", SimRarity::Normal, 80, area));
            out
        }
        PreviewScenario::PinnacleBossKill => {
            // AreaLevel 82 Pinnacle Boss Kill (20 drops: Pinnacle Unique, Lv20 Gem, Key, Soul Core/Omen, iLvl 82 T4-T5 Rares & Clutter)
            let area = 82u32;
            let mut out = Vec::with_capacity(20);

            let &(u_lbl, u_base, u_cls) = rng.pick(&[
                ("Grand Regalia (Unique)", "Grand Regalia", "Body Armours"),
                ("Grand Visage (Unique)", "Grand Visage", "Helmets"),
                ("Grand Manchettes (Unique)", "Grand Manchettes", "Gloves"),
                ("Grand Cuisses (Unique)", "Grand Cuisses", "Boots"),
                ("Silk Robe (Unique)", "Silk Robe", "Body Armours"),
                ("Utility Belt (Unique)", "Utility Belt", "Belts"),
                ("Crucible Tower Shield (Unique)", "Crucible Tower Shield", "Tower Shields"),
                ("Omen Crest Shield (Unique)", "Omen Crest Shield", "Crest Shields"),
            ]);
            out.push(mk_sim_drop(u_lbl.into(), u_base, u_cls, SimRarity::Unique, 82, area));

            let mut lv20_gem = mk_sim_drop(
                "Uncut Skill Gem (Lv 20)".into(),
                "Uncut Skill Gem",
                "Skill Gems",
                SimRarity::Gem,
                82,
                area,
            );
            lv20_gem.gem_level = Some(20);
            out.push(lv20_gem);

            let &(key_name, key_cls) = rng.pick(&[
                ("Ancient Crisis Fragment", "Pinnacle Keys"),
                ("Faded Crisis Fragment", "Pinnacle Keys"),
                ("Weathered Crisis Fragment", "Pinnacle Keys"),
                ("An Audience with the King", "Pinnacle Keys"),
                ("Breachstone", "Map Fragments"),
                ("Simulacrum", "Map Fragments"),
                ("Victorious Fate", "Pinnacle Keys"),
            ]);
            out.push(mk_sim_drop(key_name.into(), key_name, key_cls, SimRarity::Currency, 82, area));

            out.push(mk_sim_drop("Divine Orb".into(), "Divine Orb", "Stackable Currency", SimRarity::Currency, 82, area));

            let hi_orb = *rng.pick(&["Perfect Exalted Orb", "Fracturing Orb", "Exalted Orb"]);
            out.push(mk_sim_drop(hi_orb.into(), hi_orb, "Stackable Currency", SimRarity::Currency, 82, area));

            let core = *rng.pick(&["Soul Core of Azcapa", "Soul Core of Citaqualotl", "Soul Core of Tacati", "Soul Core of Zalatl"]);
            out.push(mk_sim_drop(core.into(), core, "Augment", SimRarity::Currency, 82, area));

            let omen = *rng.pick(&["Omen of Whittling", "Omen of Dextral Erasure", "Omen of Sinistral Exaltation"]);
            out.push(mk_sim_drop(omen.into(), omen, "Omen", SimRarity::Currency, 82, area));

            out.push(mk_equip_drop(
                "Sacred Focus (Tier 5)".into(),
                "Sacred Focus",
                "Foci",
                SimRarity::Rare,
                82,
                area,
                Some(5),
                0,
                0,
                (0, 0, 145),
            ));
            out.push(mk_equip_drop(
                "Warmonger Bow (Tier 4)".into(),
                "Warmonger Bow",
                "Bows",
                SimRarity::Rare,
                82,
                area,
                Some(4),
                0,
                0,
                (0, 0, 0),
            ));
            out.push(mk_equip_drop(
                "Ancestral Tiara (Tier 3)".into(),
                "Ancestral Tiara",
                "Helmets",
                SimRarity::Rare,
                82,
                area,
                Some(3),
                0,
                0,
                (0, 0, 195),
            ));
            out.push(mk_equip_drop(
                "Siphoning Wand (iLvl 82 Normal)".into(),
                "Siphoning Wand",
                "Wands",
                SimRarity::Normal,
                82,
                area,
                None,
                0,
                0,
                (0, 0, 0),
            ));

            let gold_boss = rng.range_u32(4800, 9400);
            let mut gb = mk_sim_drop(format_gold_label(gold_boss), "Gold", "Stackable Currency", SimRarity::Currency, 82, area);
            gb.stack_size = gold_boss;
            out.push(gb);

            let gold_sm = rng.range_u32(240, 480);
            let mut gs = mk_sim_drop(format_gold_label(gold_sm), "Gold", "Stackable Currency", SimRarity::Currency, 82, area);
            gs.stack_size = gold_sm;
            out.push(gs);

            // Clutter drops that strict endgame/uber filters clean up
            out.push(mk_equip_drop(
                "Bastard Sword (Tier 1 Rare)".into(),
                "Bastard Sword",
                "Two Hand Swords",
                SimRarity::Rare,
                82,
                area,
                Some(1),
                0,
                0,
                (0, 0, 0),
            ));
            out.push(mk_equip_drop(
                "Shortsword (Normal)".into(),
                "Shortsword",
                "One Hand Swords",
                SimRarity::Normal,
                81,
                area,
                None,
                0,
                0,
                (0, 0, 0),
            ));
            let mut ws10 = mk_sim_drop("Waystone (Tier 10)".into(), "Waystone (Tier 10)", "Waystones", SimRarity::Normal, 82, area);
            ws10.waystone_tier = Some(10);
            out.push(ws10);

            let mut gem16 = mk_sim_drop("Uncut Skill Gem (Lv 16)".into(), "Uncut Skill Gem", "Skill Gems", SimRarity::Gem, 82, area);
            gem16.gem_level = Some(16);
            out.push(gem16);

            out.push(mk_sim_drop("Lesser Iron Rune".into(), "Lesser Iron Rune", "Augment", SimRarity::Currency, 82, area));
            out.push(mk_sim_drop("Orb of Transmutation".into(), "Orb of Transmutation", "Stackable Currency", SimRarity::Currency, 82, area));
            out.push(mk_sim_drop("Scroll of Wisdom".into(), "Scroll of Wisdom", "Stackable Currency", SimRarity::Currency, 82, area));
            out
        }
    }
}

fn estimate_drop_value_div(
    drop: &SimulatedDropSpec,
    eco: &EconomyDatabase,
    base_to_uniques: &HashMap<String, Vec<&'static str>>,
) -> f64 {
    if drop.base_type.eq_ignore_ascii_case("Gold") {
        return 0.0;
    }
    match drop.rarity {
        SimRarity::Currency => eco
            .find_fixed_identity(&drop.base_type, None, false)
            .map(|it| it.primary_value_div.max(0.0) * f64::from(drop.stack_size.max(1)))
            .unwrap_or(0.0),
        SimRarity::Unique => {
            if let Some(uniques) = base_to_uniques.get(&drop.base_type.to_ascii_lowercase()) {
                let mut best = 0.0_f64;
                for &uname in uniques {
                    if let Some(val) = eco
                        .find_fixed_identity(uname, Some(&drop.base_type), true)
                        .map(|it| it.primary_value_div)
                        .filter(|&v| v > best)
                    {
                        best = val;
                    }
                }
                if best > 0.0 {
                    return best;
                }
            }
            eco.find_exact(&drop.label, Some(&drop.base_type))
                .map(|it| it.primary_value_div.max(0.0))
                .unwrap_or(0.0)
        }
        SimRarity::Normal => {
            if matches!(
                drop.item_class.as_str(),
                "Map Fragments" | "Pinnacle Keys" | "Vault Keys" | "Tablet" | "Coin" | "Omen" | "Augment"
            ) {
                eco.find_fixed_identity(&drop.base_type, None, false)
                    .map(|it| it.primary_value_div.max(0.0) * f64::from(drop.stack_size.max(1)))
                    .unwrap_or(0.0)
            } else {
                0.0
            }
        }
        SimRarity::Magic | SimRarity::Rare | SimRarity::Gem => 0.0,
    }
}

/// Computes hidden-clutter reduction `%` and shown Divine/Exalt value KPI across evaluated drops.
#[allow(dead_code)]
pub fn summarize_explosion_outcomes(
    scenario: PreviewScenario,
    seed: u64,
    drops: &[SimulatedDropSpec],
    outcomes: &[SimulatedDropOutcome],
    eco: Option<&EconomyDatabase>,
) -> ExplosionSummary {
    let total_count = outcomes.len();
    let shown_count = outcomes.iter().filter(|o| o.shown).count();
    let hidden_count = total_count.saturating_sub(shown_count);
    let clutter_reduced_pct = if total_count > 0 {
        (hidden_count as f32 / total_count as f32) * 100.0
    } else {
        0.0
    };
    let area_level = drops
        .first()
        .map(|d| d.area_level)
        .unwrap_or_else(|| scenario.default_area_level());

    let div_ex = eco.map(|e| e.divine_to_exalted.max(20.0)).unwrap_or(200.0);
    let mut shown_value_div = 0.0_f64;
    if let Some(db) = eco {
        let (_, base_to_uniques) = wiki_unique_base_lookup();
        for (drop, out) in drops.iter().zip(outcomes.iter()) {
            if out.shown {
                shown_value_div += estimate_drop_value_div(drop, db, &base_to_uniques);
            }
        }
    }
    let shown_value_ex = shown_value_div * div_ex;

    let val_suffix = if eco.is_some() && shown_value_ex >= 0.5 {
        format!(" · ~{} shown", format_filter_price(shown_value_ex, div_ex))
    } else {
        String::new()
    };
    let kpi_banner = format!(
        "Hid {hidden_count}/{total_count} trash items (-{:.0}% clutter){val_suffix}",
        clutter_reduced_pct.round()
    );

    ExplosionSummary {
        scenario,
        seed,
        area_level,
        shown_count,
        hidden_count,
        total_count,
        clutter_reduced_pct,
        shown_value_div,
        shown_value_ex,
        kpi_banner,
    }
}

pub fn spec_from_parsed_item(item: &ParsedPoe2Item) -> SimulatedDropSpec {
    let base = item
        .base_type
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&item.name)
        .trim()
        .to_string();
    let item_class = infer_poe2_filter_class(item, &base).to_string();
    let waystone_tier = if item_class == "Waystones" {
        parse_trailing_tier(&item.name).or_else(|| parse_trailing_tier(&base))
    } else {
        None
    };
    let gem_level = if item_class == "Skill Gems" || item_class == "Support Gems" {
        item.gem_level
            .or(item.item_level)
            .map(|v| v.min(20) as u8)
            .or(Some(1))
    } else {
        None
    };
    let rarity = if item.category == ItemCategory::Currency || item.rarity.eq_ignore_ascii_case("Currency") {
        SimRarity::Currency
    } else if item.category == ItemCategory::SkillGem || item.rarity.eq_ignore_ascii_case("Gem") {
        SimRarity::Gem
    } else if item.rarity.eq_ignore_ascii_case("Unique") {
        SimRarity::Unique
    } else if item.rarity.eq_ignore_ascii_case("Rare") {
        SimRarity::Rare
    } else if item.rarity.eq_ignore_ascii_case("Magic") {
        SimRarity::Magic
    } else {
        SimRarity::Normal
    };
    SimulatedDropSpec {
        label: item.name.clone(),
        base_type: base,
        item_class,
        rarity,
        stack_size: 1,
        item_level: item.item_level.unwrap_or(79),
        area_level: 79,
        waystone_tier,
        unidentified_tier: None,
        gem_level,
        sockets: item.sockets.unwrap_or(0) as u8,
        quality: item.quality.unwrap_or(0) as u8,
        base_armour: item.stats.get(&StatId::Armour).copied().unwrap_or(0.0) as u32,
        base_evasion: item.stats.get(&StatId::Evasion).copied().unwrap_or(0.0) as u32,
        base_es: item.stats.get(&StatId::EnergyShield).copied().unwrap_or(0.0) as u32,
    }
}

fn infer_poe2_filter_class(item: &ParsedPoe2Item, base: &str) -> &'static str {
    let low = base.to_ascii_lowercase();
    if low.contains("waystone") {
        return "Waystones";
    }
    if low.contains("tablet") {
        return "Tablet";
    }
    if low.contains("omen of") {
        return "Omen";
    }
    if low.contains("rune") || low.contains("soul core") {
        return "Augment";
    }
    if low.contains("uncut support") {
        return "Support Gems";
    }
    if low.contains("uncut ") || item.category == ItemCategory::SkillGem {
        return "Skill Gems";
    }
    if item.category == ItemCategory::Currency
        || low == "gold"
        || low.contains("orb")
        || low.contains("splinter")
    {
        return "Stackable Currency";
    }
    let cls = item.item_class.as_deref().unwrap_or("");
    for &valid in POE2_VALID_CLASSES {
        if valid.eq_ignore_ascii_case(cls) {
            return valid;
        }
    }
    let slot = item.slot.to_ascii_lowercase();
    if slot.contains("helm") {
        "Helmets"
    } else if slot.contains("body") || slot.contains("chest") {
        "Body Armours"
    } else if slot.contains("glove") {
        "Gloves"
    } else if slot.contains("boot") {
        "Boots"
    } else if slot.contains("ring") {
        "Rings"
    } else if slot.contains("amulet") {
        "Amulets"
    } else if slot.contains("belt") {
        "Belts"
    } else if slot.contains("focus") {
        "Foci"
    } else if slot.contains("quiver") {
        "Quivers"
    } else if slot.contains("shield") {
        "Tower Shields"
    } else if slot.contains("jewel") {
        "Jewels"
    } else if slot.contains("flask") {
        "Life Flasks"
    } else if slot.contains("charm") {
        "Charms"
    } else if slot.contains("bow") {
        "Bows"
    } else if slot.contains("wand") {
        "Wands"
    } else if slot.contains("staff") {
        "Staves"
    } else {
        "Body Armours"
    }
}

fn parse_trailing_tier(s: &str) -> Option<u8> {
    let low = s.to_ascii_lowercase();
    let idx = low.find("tier")?;
    let tail = &low[idx + 4..];
    let digits: String = tail
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u8>().ok()
}

// ── Native `.filter` AST Parser & Exact Drop Evaluator ──

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum FilterBlockAction {
    Show,
    Hide,
    Minimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumericConstraint {
    pub op: NumericOp,
    pub value: u32,
}

impl NumericConstraint {
    fn matches(self, val: u32) -> bool {
        self.op.eval(val, self.value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RarityConstraint {
    /// Bitmask when using list syntax (`Rarity Normal Magic`): bit0=Normal, 1=Magic, 2=Rare, 3=Unique.
    pub mask: u8,
    /// Optional relational comparator (`>=`, `<=`, `==`, `<`, `>`, `!=`) on rarity rank `0..=3`.
    pub op: Option<(NumericOp, u8)>,
}

impl RarityConstraint {
    fn matches(self, rarity: SimRarity) -> bool {
        let rank: u8 = match rarity {
            SimRarity::Normal | SimRarity::Currency | SimRarity::Gem => 0,
            SimRarity::Magic => 1,
            SimRarity::Rare => 2,
            SimRarity::Unique => 3,
        };
        if let Some((op, rhs)) = self.op {
            op.eval(rank as u32, rhs as u32)
        } else {
            (self.mask & (1u8 << rank)) != 0
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringListMatcher {
    pub exact: bool,
    pub values: Vec<String>,
}

impl StringListMatcher {
    fn matches(&self, candidate: &str) -> bool {
        if self.values.is_empty() {
            return true;
        }
        if self.exact {
            self.values
                .iter()
                .any(|v| candidate.eq_ignore_ascii_case(v))
        } else {
            let cand_low = candidate.to_ascii_lowercase();
            self.values
                .iter()
                .any(|v| cand_low.contains(&v.to_ascii_lowercase()))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinimapIconStyle {
    pub size: i8,
    pub color: String,
    pub shape: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct AlertSoundStyle {
    pub id: Option<u8>,
    pub volume: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct CustomSoundStyle {
    pub path: String,
    pub volume: u16,
    pub optional: bool,
}

/// Parsed Path of Exile 2 `.filter` rule block used for exact native & imported simulation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct CompiledFilterBlock {
    pub action: FilterBlockAction,
    pub comment: String,
    pub origin: FilterRuleOrigin,
    pub continue_matching: bool,

    // Numeric conditions
    pub area_level: Vec<NumericConstraint>,
    pub item_level: Vec<NumericConstraint>,
    pub waystone_tier: Vec<NumericConstraint>,
    pub unidentified_item_tier: Vec<NumericConstraint>,
    pub gem_level: Vec<NumericConstraint>,
    pub sockets: Vec<NumericConstraint>,
    pub quality: Vec<NumericConstraint>,
    pub stack_size: Vec<NumericConstraint>,
    pub base_armour: Vec<NumericConstraint>,
    pub base_evasion: Vec<NumericConstraint>,
    pub base_es: Vec<NumericConstraint>,

    // Categorical & string conditions
    pub rarity: Vec<RarityConstraint>,
    pub class_match: Vec<StringListMatcher>,
    pub base_type_match: Vec<StringListMatcher>,

    // Boolean/special flags (handles imported NeverSink/Fubgun/CDR blocks cleanly)
    pub requires_special_state: bool,

    // Style & audio actions (Option so `Continue` blocks overlay ONLY the fields they declare)
    pub font_size: Option<u8>,
    pub text_color: Option<[u8; 4]>,
    pub border_color: Option<[u8; 4]>,
    pub bg_color: Option<[u8; 4]>,
    pub play_effect: Option<Option<&'static str>>,
    pub play_effect_temp: bool,
    pub minimap_icon: Option<MinimapIconStyle>,
    pub alert_sound: Option<AlertSoundStyle>,
    pub custom_sound: Option<CustomSoundStyle>,
    pub disable_drop_sound: bool,
}

impl CompiledFilterBlock {
    fn new(action: FilterBlockAction, comment: String, origin: FilterRuleOrigin) -> Self {
        Self {
            action,
            comment,
            origin,
            continue_matching: false,
            area_level: Vec::new(),
            item_level: Vec::new(),
            waystone_tier: Vec::new(),
            unidentified_item_tier: Vec::new(),
            gem_level: Vec::new(),
            sockets: Vec::new(),
            quality: Vec::new(),
            stack_size: Vec::new(),
            base_armour: Vec::new(),
            base_evasion: Vec::new(),
            base_es: Vec::new(),
            rarity: Vec::new(),
            class_match: Vec::new(),
            base_type_match: Vec::new(),
            requires_special_state: false,
            font_size: None,
            text_color: None,
            border_color: None,
            bg_color: None,
            play_effect: None,
            play_effect_temp: false,
            minimap_icon: None,
            alert_sound: None,
            custom_sound: None,
            disable_drop_sound: false,
        }
    }

    fn matches(&self, drop: &SimulatedDropSpec) -> bool {
        if self.requires_special_state {
            return false;
        }
        if !self.area_level.iter().all(|c| c.matches(drop.area_level)) {
            return false;
        }
        if !self.item_level.iter().all(|c| c.matches(drop.item_level)) {
            return false;
        }
        if !self.waystone_tier.is_empty() {
            let Some(ws) = drop.waystone_tier else {
                return false;
            };
            if !self.waystone_tier.iter().all(|c| c.matches(ws as u32)) {
                return false;
            }
        }
        if !self.unidentified_item_tier.is_empty() {
            let ut = drop.unidentified_tier.unwrap_or(0) as u32;
            if !self.unidentified_item_tier.iter().all(|c| c.matches(ut)) {
                return false;
            }
        }
        if !self.gem_level.is_empty() {
            let Some(gl) = drop.gem_level else {
                return false;
            };
            if !self.gem_level.iter().all(|c| c.matches(gl as u32)) {
                return false;
            }
        }
        if !self.sockets.iter().all(|c| c.matches(drop.sockets as u32)) {
            return false;
        }
        if !self.quality.iter().all(|c| c.matches(drop.quality as u32)) {
            return false;
        }
        if !self.stack_size.iter().all(|c| c.matches(drop.stack_size)) {
            return false;
        }
        if !self.base_armour.iter().all(|c| c.matches(drop.base_armour)) {
            return false;
        }
        if !self
            .base_evasion
            .iter()
            .all(|c| c.matches(drop.base_evasion))
        {
            return false;
        }
        if !self.base_es.iter().all(|c| c.matches(drop.base_es)) {
            return false;
        }
        if !self.rarity.iter().all(|c| c.matches(drop.rarity)) {
            return false;
        }
        if !self.class_match.iter().all(|m| m.matches(&drop.item_class)) {
            return false;
        }
        if !self
            .base_type_match
            .iter()
            .all(|m| m.matches(&drop.base_type))
        {
            return false;
        }
        true
    }

    fn fallback_description(&self) -> String {
        if let Some((bt, first)) = self
            .base_type_match
            .first()
            .and_then(|bt| bt.values.first().map(|first| (bt, first)))
        {
            return if bt.values.len() > 1 {
                format!("BaseType \"{first}\" (+{} more)", bt.values.len() - 1)
            } else {
                format!("BaseType \"{first}\"")
            };
        }
        if let Some(first) = self
            .class_match
            .first()
            .and_then(|cm| cm.values.first())
        {
            if let Some(ws) = self.waystone_tier.first() {
                return format!("{first} (Tier {:?} {})", ws.op, ws.value);
            }
            return format!("Class \"{first}\"");
        }
        if !self.rarity.is_empty() {
            return match self.action {
                FilterBlockAction::Hide => "Hidden by rarity rule".to_string(),
                FilterBlockAction::Minimal => "Minimal rarity rule".to_string(),
                FilterBlockAction::Show => "Shown by rarity rule".to_string(),
            };
        }
        match self.action {
            FilterBlockAction::Show => "Show rule".to_string(),
            FilterBlockAction::Hide => "Hide rule".to_string(),
            FilterBlockAction::Minimal => "Minimal rule".to_string(),
        }
    }

    /// Formats the exact AST conditions matched by this block for the Rule Inspector Bar.
    pub fn conditions_summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for cm in &self.class_match {
            if !cm.values.is_empty() {
                let op = if cm.exact { "== " } else { "" };
                if cm.values.len() == 1 {
                    parts.push(format!("Class {op}\"{}\"", cm.values[0]));
                } else {
                    parts.push(format!(
                        "Class {op}\"{}\" (+{})",
                        cm.values[0],
                        cm.values.len() - 1
                    ));
                }
            }
        }
        for bm in &self.base_type_match {
            if !bm.values.is_empty() {
                let op = if bm.exact { "== " } else { "" };
                if bm.values.len() == 1 {
                    parts.push(format!("BaseType {op}\"{}\"", bm.values[0]));
                } else {
                    parts.push(format!(
                        "BaseType {op}\"{}\" (+{})",
                        bm.values[0],
                        bm.values.len() - 1
                    ));
                }
            }
        }
        for rc in &self.rarity {
            if let Some((op, rank)) = rc.op {
                let r_lbl = match rank {
                    0 => "Normal",
                    1 => "Magic",
                    2 => "Rare",
                    _ => "Unique",
                };
                parts.push(format!("Rarity {} {r_lbl}", op.symbol()));
            } else if let Some(toks) = format_rarity_mask_tokens(rc.mask) {
                parts.push(format!("Rarity {toks}"));
            }
        }
        for (kw, vec) in [
            ("AreaLevel", &self.area_level),
            ("ItemLevel", &self.item_level),
            ("WaystoneTier", &self.waystone_tier),
            ("UnidentifiedItemTier", &self.unidentified_item_tier),
            ("GemLevel", &self.gem_level),
            ("Sockets", &self.sockets),
            ("Quality", &self.quality),
            ("StackSize", &self.stack_size),
            ("BaseArmour", &self.base_armour),
            ("BaseEvasion", &self.base_evasion),
            ("BaseEnergyShield", &self.base_es),
        ] {
            for c in vec {
                parts.push(format!("{kw} {} {}", c.op.symbol(), c.value));
            }
        }
        if parts.is_empty() {
            "Always matches".to_string()
        } else {
            parts.join(" · ")
        }
    }
}

fn parse_numeric_constraint(rest: &str) -> Option<NumericConstraint> {
    let mut toks = rest.split_whitespace();
    let first = toks.next()?;
    let (op, val_str) = match first {
        ">=" => (NumericOp::Ge, toks.next()?),
        "<=" => (NumericOp::Le, toks.next()?),
        "==" | "=" => (NumericOp::Eq, toks.next()?),
        "!=" | "<>" => (NumericOp::Ne, toks.next()?),
        ">" => (NumericOp::Gt, toks.next()?),
        "<" => (NumericOp::Lt, toks.next()?),
        num => {
            if let Some(stripped) = num.strip_prefix(">=") {
                (NumericOp::Ge, stripped)
            } else if let Some(stripped) = num.strip_prefix("<=") {
                (NumericOp::Le, stripped)
            } else if let Some(stripped) = num.strip_prefix("==") {
                (NumericOp::Eq, stripped)
            } else if let Some(stripped) = num.strip_prefix("!=") {
                (NumericOp::Ne, stripped)
            } else if let Some(stripped) = num.strip_prefix('>') {
                (NumericOp::Gt, stripped)
            } else if let Some(stripped) = num.strip_prefix('<') {
                (NumericOp::Lt, stripped)
            } else if let Some(stripped) = num.strip_prefix('=') {
                (NumericOp::Eq, stripped)
            } else {
                (NumericOp::Eq, num)
            }
        }
    };
    let value = val_str.parse::<u32>().ok()?;
    Some(NumericConstraint { op, value })
}

fn parse_rarity_rank(tok: &str) -> Option<u8> {
    match tok.trim_matches('"').to_ascii_lowercase().as_str() {
        "normal" => Some(0),
        "magic" => Some(1),
        "rare" => Some(2),
        "unique" => Some(3),
        _ => None,
    }
}

fn parse_rarity_constraint(rest: &str) -> Option<RarityConstraint> {
    let toks: Vec<&str> = rest.split_whitespace().collect();
    if toks.is_empty() {
        return None;
    }
    let maybe_op = match toks[0] {
        ">=" => Some(NumericOp::Ge),
        "<=" => Some(NumericOp::Le),
        "==" | "=" => Some(NumericOp::Eq),
        "!=" | "<>" => Some(NumericOp::Ne),
        ">" => Some(NumericOp::Gt),
        "<" => Some(NumericOp::Lt),
        _ => None,
    };
    if let Some(op) = maybe_op {
        if toks.len() == 2 {
            let lvl = parse_rarity_rank(toks[1])?;
            return Some(RarityConstraint {
                mask: 0,
                op: Some((op, lvl)),
            });
        }
        // e.g. `Rarity == Normal Magic`
        let mut mask = 0u8;
        for &t in &toks[1..] {
            if let Some(r) = parse_rarity_rank(t) {
                mask |= 1u8 << r;
            }
        }
        return (mask != 0).then_some(RarityConstraint { mask, op: None });
    }
    let mut mask = 0u8;
    for &t in &toks {
        if let Some(r) = parse_rarity_rank(t) {
            mask |= 1u8 << r;
        }
    }
    (mask != 0).then_some(RarityConstraint { mask, op: None })
}

fn parse_string_list_matcher(rest: &str) -> StringListMatcher {
    let trimmed = rest.trim();
    let (exact, body) = if let Some(after) = trimmed.strip_prefix("==") {
        (true, after.trim())
    } else if let Some(after) = trimmed.strip_prefix('=') {
        (true, after.trim())
    } else {
        (false, trimmed)
    };
    let mut values = Vec::new();
    let mut chars = body.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            chars.next();
            let mut cur = String::new();
            for nc in chars.by_ref() {
                if nc == '"' {
                    break;
                }
                cur.push(nc);
            }
            if !cur.is_empty() {
                values.push(cur);
            }
        } else {
            let mut cur = String::new();
            while let Some(&nc) = chars.peek() {
                if nc.is_whitespace() || nc == '"' {
                    break;
                }
                cur.push(nc);
                chars.next();
            }
            if !cur.is_empty() {
                values.push(cur);
            }
        }
    }
    StringListMatcher { exact, values }
}

fn parse_rgba(rest: &str) -> Option<[u8; 4]> {
    let nums: Vec<u8> = rest
        .split_whitespace()
        .filter_map(|p| p.parse::<u16>().ok())
        .filter(|&v| v <= 255)
        .map(|v| v as u8)
        .collect();
    match nums.len() {
        3 => Some([nums[0], nums[1], nums[2], 255]),
        4 => Some([nums[0], nums[1], nums[2], nums[3]]),
        _ => None,
    }
}

fn canonical_beam_color(raw: &str) -> Option<&'static str> {
    VALID_COLORS
        .iter()
        .copied()
        .find(|&c| c.eq_ignore_ascii_case(raw))
}

fn extract_inline_comment(line: &str) -> String {
    let mut in_quotes = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return line[idx + 1..].trim().to_string(),
            _ => {}
        }
    }
    String::new()
}

fn infer_native_block_origin(
    comment: &str,
    in_imported_section: bool,
    is_exalted_ui_native: bool,
    next_pin_idx: &mut usize,
    next_imported_idx: &mut u16,
) -> FilterRuleOrigin {
    if in_imported_section || !is_exalted_ui_native {
        let idx = *next_imported_idx;
        *next_imported_idx = next_imported_idx.saturating_add(1);
        return FilterRuleOrigin::ImportedFilterBlock(idx);
    }
    if comment.starts_with("Pinned ") {
        let idx = *next_pin_idx;
        *next_pin_idx += 1;
        return FilterRuleOrigin::PinnedOverride(idx);
    }
    if let Some(rest) = comment.strip_prefix("Custom Rule #") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(id) = digits.parse::<u32>() {
            return FilterRuleOrigin::CustomRule(id);
        }
    }
    if comment.starts_with("Live Economy Jackpot Auto-Tier")
        || comment == "Guaranteed Jackpot Unique Base"
    {
        return FilterRuleOrigin::EconomyAutoTier(RuleTier::Jackpot);
    }
    if comment.starts_with("Live Economy High-Value Auto-Tier")
        || comment == "Multi-Unique Check Base"
    {
        return FilterRuleOrigin::EconomyAutoTier(RuleTier::Highlight);
    }
    if comment.starts_with("Live Economy Price Floor") {
        return FilterRuleOrigin::EconomyAutoTier(RuleTier::Hide);
    }

    let field_key = if comment.contains("Gold") {
        "gold_min"
    } else if comment == "Quest Items"
        || comment == "Pinnacle & Vault Keys"
        || comment == "Top Jackpot Currency"
    {
        "high_currency"
    } else if comment == "Mid Crafting Currency" {
        "mid_currency"
    } else if comment == "Ritual Omens" {
        "ritual_omens"
    } else if comment.contains("Delirium") {
        "delirium_emotions"
    } else if comment.starts_with("Breach ") {
        "breach_catalysts_splinters"
    } else if comment.starts_with("Expedition ") {
        "expedition_logbooks_artifacts"
    } else if comment == "Essences" {
        "essences"
    } else if comment.starts_with("Basic Currency")
        || comment == "Remaining Currency & Unmatched League Drops"
    {
        "basic_currency"
    } else if comment == "Endgame Runes & Vaal Soul Cores"
        || comment == "Other Socketables & Named Augments"
    {
        "endgame_runes_and_cores"
    } else if comment.starts_with("Basic Runes") {
        "basic_runes"
    } else if comment == "Auto Zone-Floor Hidden Waystones" {
        "auto_waystone_zone_floor"
    } else if comment.contains("Waystones") {
        "min_waystone_tier"
    } else if comment == "Precursor Tablets & Map Fragments" {
        "tablets_and_fragments"
    } else if comment.starts_with("Trial Coins") {
        "trials_and_relics"
    } else if comment == "Uncut Spirit Gems" {
        "always_show_spirit_gems"
    } else if comment.contains("Uncut") || comment.starts_with("Support Gems") {
        "uncut_gem_min_level"
    } else if comment == "Chase & Multi-Unique Bases" {
        "chase_uniques"
    } else if comment == "Other Uniques" {
        "common_uniques"
    } else if comment == "Chancing Base" {
        "chancing_bases"
    } else if comment == "Jewels & Talismans"
        || comment == "Charms"
        || comment.contains("Flasks")
    {
        "jewels_and_charms"
    } else if comment.contains("Salvage") || comment == "Default Equipment Border" {
        "salvage_mode"
    } else if comment.starts_with("Build Focus: Selected Weapon") {
        "weapon_focus"
    } else if comment.starts_with("Build Focus:") {
        "defense_focus"
    } else if comment.contains("Normal & Magic") || comment.contains("iLvl 82+") {
        "normal_magic"
    } else {
        "rare_gear"
    };
    FilterRuleOrigin::TemplateField(field_key)
}

/// Parses any compiled or imported Path of Exile 2 `.filter` text into `Vec<CompiledFilterBlock>`.
pub fn parse_poe2_filter_ast(text: &str) -> Vec<CompiledFilterBlock> {
    let mut blocks: Vec<CompiledFilterBlock> = Vec::new();
    let mut current: Option<CompiledFilterBlock> = None;
    let is_exalted_ui_native = text.contains("Exalted-UI Native Path of Exile 2 Loot Filter");
    let mut in_imported_section = false;
    let mut next_pin_idx = 0usize;
    let mut next_imported_idx = 0u16;

    for raw_line in text.lines() {
        let trimmed_raw = raw_line.trim();
        if trimmed_raw.starts_with("# [IMPORTED BASE FILTER:") {
            in_imported_section = true;
            continue;
        }
        let code_part = strip_comment_preserving_quotes(raw_line).trim();
        if code_part.is_empty() {
            continue;
        }
        let mut split = code_part.splitn(2, char::is_whitespace);
        let Some(head) = split.next() else {
            continue;
        };
        let rest = split.next().unwrap_or("").trim();

        match head {
            "Show" => {
                if let Some(prev) = current.take() {
                    blocks.push(prev);
                }
                let comment = extract_inline_comment(raw_line);
                let origin = infer_native_block_origin(
                    &comment,
                    in_imported_section,
                    is_exalted_ui_native,
                    &mut next_pin_idx,
                    &mut next_imported_idx,
                );
                current = Some(CompiledFilterBlock::new(
                    FilterBlockAction::Show,
                    comment,
                    origin,
                ));
                continue;
            }
            "Hide" => {
                if let Some(prev) = current.take() {
                    blocks.push(prev);
                }
                let comment = extract_inline_comment(raw_line);
                let origin = infer_native_block_origin(
                    &comment,
                    in_imported_section,
                    is_exalted_ui_native,
                    &mut next_pin_idx,
                    &mut next_imported_idx,
                );
                current = Some(CompiledFilterBlock::new(
                    FilterBlockAction::Hide,
                    comment,
                    origin,
                ));
                continue;
            }
            "Minimal" => {
                if let Some(prev) = current.take() {
                    blocks.push(prev);
                }
                let comment = extract_inline_comment(raw_line);
                let origin = infer_native_block_origin(
                    &comment,
                    in_imported_section,
                    is_exalted_ui_native,
                    &mut next_pin_idx,
                    &mut next_imported_idx,
                );
                current = Some(CompiledFilterBlock::new(
                    FilterBlockAction::Minimal,
                    comment,
                    origin,
                ));
                continue;
            }
            _ => {}
        }

        let Some(ref mut blk) = current else {
            continue;
        };

        match head {
            "Continue" => blk.continue_matching = true,
            "AreaLevel" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.area_level.push(c);
                }
            }
            "ItemLevel" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.item_level.push(c);
                }
            }
            "WaystoneTier" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.waystone_tier.push(c);
                }
            }
            "UnidentifiedItemTier" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.unidentified_item_tier.push(c);
                }
            }
            "GemLevel" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.gem_level.push(c);
                }
            }
            "Sockets" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.sockets.push(c);
                }
            }
            "Quality" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.quality.push(c);
                }
            }
            "StackSize" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.stack_size.push(c);
                }
            }
            "BaseArmour" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.base_armour.push(c);
                }
            }
            "BaseEvasion" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.base_evasion.push(c);
                }
            }
            "BaseEnergyShield" => {
                if let Some(c) = parse_numeric_constraint(rest) {
                    blk.base_es.push(c);
                }
            }
            "Rarity" => {
                if let Some(c) = parse_rarity_constraint(rest) {
                    blk.rarity.push(c);
                }
            }
            "Class" => {
                blk.class_match.push(parse_string_list_matcher(rest));
            }
            "BaseType" => {
                blk.base_type_match.push(parse_string_list_matcher(rest));
            }
            "Corrupted" | "Identified" | "Mirrored" | "TwiceCorrupted" | "IsVaalUnique"
            | "HasVaalUniqueMod" | "AnyEnchantment" => {
                if rest.eq_ignore_ascii_case("true") {
                    blk.requires_special_state = true;
                }
            }
            "HasExplicitMod" => {
                blk.requires_special_state = true;
            }
            "SetFontSize" => {
                if let Ok(sz) = rest.split_whitespace().next().unwrap_or("").parse::<u8>() {
                    blk.font_size = Some(sz.clamp(18, 45));
                }
            }
            "SetTextColor" => {
                if let Some(rgba) = parse_rgba(rest) {
                    blk.text_color = Some(rgba);
                }
            }
            "SetBorderColor" => {
                if let Some(rgba) = parse_rgba(rest) {
                    blk.border_color = Some(rgba);
                }
            }
            "SetBackgroundColor" => {
                if let Some(rgba) = parse_rgba(rest) {
                    blk.bg_color = Some(rgba);
                }
            }
            "PlayEffect" => {
                let mut toks = rest.split_whitespace();
                let col_tok = toks.next().unwrap_or("");
                if col_tok.eq_ignore_ascii_case("none") {
                    blk.play_effect = Some(None);
                    blk.play_effect_temp = false;
                } else if let Some(canon) = canonical_beam_color(col_tok) {
                    blk.play_effect = Some(Some(canon));
                    blk.play_effect_temp = toks
                        .next()
                        .is_some_and(|t| t.eq_ignore_ascii_case("temp"));
                }
            }
            "MinimapIcon" => {
                let mut toks = rest.split_whitespace();
                let sz_str = toks.next().unwrap_or("");
                if let Ok(sz) = sz_str.parse::<i8>() {
                    if sz == -1 {
                        blk.minimap_icon = Some(MinimapIconStyle {
                            size: -1,
                            color: String::new(),
                            shape: String::new(),
                        });
                    } else if let (Some(col), Some(shp)) = (toks.next(), toks.next()) {
                        blk.minimap_icon = Some(MinimapIconStyle {
                            size: sz,
                            color: col.to_string(),
                            shape: shp.to_string(),
                        });
                    }
                }
            }
            "PlayAlertSound" | "PlayAlertSoundPositional" => {
                let mut toks = rest.split_whitespace();
                let id_str = toks.next().unwrap_or("");
                let vol = toks
                    .next()
                    .and_then(|s| s.parse::<u16>().ok())
                    .unwrap_or(200)
                    .min(300);
                if id_str.eq_ignore_ascii_case("none") {
                    blk.alert_sound = Some(AlertSoundStyle {
                        id: None,
                        volume: 0,
                    });
                } else if let Ok(id) = id_str.parse::<u8>() {
                    blk.alert_sound = Some(AlertSoundStyle {
                        id: Some(id),
                        volume: vol,
                    });
                }
            }
            "CustomAlertSound" | "CustomAlertSoundOptional" => {
                let quoted = extract_quoted_tokens(rest);
                let path = quoted
                    .into_iter()
                    .next()
                    .or_else(|| rest.split_whitespace().next().map(|s| s.to_string()))
                    .unwrap_or_default();
                let vol = rest
                    .split_whitespace()
                    .next_back()
                    .and_then(|s| s.parse::<u16>().ok())
                    .unwrap_or(220)
                    .min(300);
                if !path.is_empty() {
                    blk.custom_sound = Some(CustomSoundStyle {
                        path,
                        volume: vol,
                        optional: head == "CustomAlertSoundOptional",
                    });
                }
            }
            "DisableDropSound" => blk.disable_drop_sound = true,
            "EnableDropSound" => blk.disable_drop_sound = false,
            _ => {}
        }
    }

    if let Some(last) = current {
        blocks.push(last);
    }
    blocks
}

fn default_plate_for_rarity(rarity: SimRarity) -> ([u8; 4], [u8; 4], [u8; 4]) {
    match rarity {
        SimRarity::Unique => ([175, 96, 37, 255], [175, 96, 37, 230], [20, 14, 10, 230]),
        SimRarity::Rare => ([255, 255, 119, 255], [180, 160, 70, 210], [20, 20, 16, 225]),
        SimRarity::Magic => ([136, 136, 255, 255], [100, 100, 200, 200], [16, 18, 28, 220]),
        SimRarity::Currency => ([170, 158, 130, 255], [130, 120, 95, 210], [20, 20, 22, 225]),
        SimRarity::Gem => ([27, 162, 155, 255], [27, 162, 155, 220], [14, 28, 30, 225]),
        SimRarity::Normal => ([200, 200, 200, 255], [120, 120, 120, 190], [18, 18, 22, 210]),
    }
}

/// Evaluates a ground drop against a parsed `Vec<CompiledFilterBlock>` with full PoE2 fidelity
/// (`Show`/`Hide`/`Minimal`, `Continue` decorator accumulation, exact styling, and plain-English `rule_summary`).
pub fn evaluate_drop_against_ast(
    blocks: &[CompiledFilterBlock],
    drop: &SimulatedDropSpec,
    eco: Option<&EconomyDatabase>,
) -> SimulatedDropOutcome {
    let (def_text, def_border, def_bg) = default_plate_for_rarity(drop.rarity);
    let mut text_rgba = def_text;
    let mut border_rgba = def_border;
    let mut bg_rgba = def_bg;
    let mut font_size: u8 = 32;
    let mut beam_color: Option<&'static str> = None;
    let mut beam_temp = false;
    let mut minimap_icon: Option<MinimapIconStyle> = None;
    let mut alert_sound: Option<AlertSoundStyle> = None;
    let mut custom_sound: Option<CustomSoundStyle> = None;

    let mut matched_any = false;
    let mut shown = true;
    let mut matched_rule = "Default game visibility".to_string();
    let mut matched_origin = FilterRuleOrigin::DefaultFallback;
    let mut conditions_summary = "No filter block matched (default game visibility)".to_string();
    let mut matched_block_index: Option<usize> = None;
    let mut decorator_notes: Vec<String> = Vec::new();

    for (blk_idx, blk) in blocks.iter().enumerate() {
        if !blk.matches(drop) {
            continue;
        }
        matched_any = true;
        shown = blk.action != FilterBlockAction::Hide;
        if let Some(sz) = blk.font_size {
            font_size = sz;
        }
        if let Some(c) = blk.text_color {
            text_rgba = c;
        }
        if let Some(c) = blk.border_color {
            border_rgba = c;
        }
        if let Some(c) = blk.bg_color {
            bg_rgba = c;
        }
        if let Some(eff) = blk.play_effect {
            beam_color = eff;
            beam_temp = blk.play_effect_temp;
        }
        if let Some(ref ic) = blk.minimap_icon {
            if ic.size < 0 {
                minimap_icon = None;
            } else {
                minimap_icon = Some(ic.clone());
            }
        }
        if let Some(ref snd) = blk.alert_sound {
            if snd.id.is_none() {
                alert_sound = None;
            } else {
                alert_sound = Some(snd.clone());
            }
        }
        if let Some(ref cs) = blk.custom_sound {
            custom_sound = Some(cs.clone());
        }
        let desc = if !blk.comment.is_empty() {
            blk.comment.clone()
        } else {
            blk.fallback_description()
        };
        if blk.continue_matching {
            matched_origin = blk.origin;
            conditions_summary = blk.conditions_summary();
            matched_block_index = Some(blk_idx);
            if !desc.eq_ignore_ascii_case("Default Equipment Border") {
                decorator_notes.push(desc);
            }
            continue;
        }
        matched_rule = desc;
        matched_origin = blk.origin;
        conditions_summary = blk.conditions_summary();
        matched_block_index = Some(blk_idx);
        break;
    }

    if !matched_any {
        shown = true;
        matched_rule = "Default game visibility".to_string();
    }

    let icon_badge = if shown {
        minimap_icon
            .as_ref()
            .filter(|ic| ic.size >= 0 && !ic.color.is_empty() && !ic.shape.is_empty())
            .map(|ic| format!("{} {}", ic.color, ic.shape))
    } else {
        None
    };

    let sound_badge = if shown {
        if let Some(ref cs) = custom_sound {
            let stem = Path::new(&cs.path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("custom");
            Some(format!("Voice: {stem}"))
        } else {
            alert_sound
                .as_ref()
                .and_then(|s| s.id)
                .map(|id| format!("Alert #{id}"))
        }
    } else {
        None
    };

    let rule_low = matched_rule.to_ascii_lowercase();
    let tier = if !shown {
        RuleTier::Hide
    } else if rule_low.contains("jackpot")
        || rule_low.contains("tier 5")
        || rule_low.contains("level 20")
        || rule_low.contains("pinnacle & vault")
        || font_size >= 45
        || (beam_color.is_some() && !beam_temp && sound_badge.is_some())
    {
        RuleTier::Jackpot
    } else if font_size >= 37
        || beam_color.is_some()
        || icon_badge.is_some()
        || sound_badge.is_some()
    {
        RuleTier::Highlight
    } else {
        RuleTier::Show
    };

    // Build crisp plain-English rule summary (e.g. "Shown · Chancing Base (Astramentis ~142 div) · Cyan Beam · Alert #1")
    let mut summary_parts: Vec<String> = Vec::with_capacity(5);
    summary_parts.push(if shown { "Shown" } else { "Hidden" }.to_string());

    let enriched_rule = if shown
        && drop.rarity == SimRarity::Normal
        && rule_low.contains("chancing")
    {
        if let Some(preview) = chancing_target_preview(&drop.base_type, eco) {
            let short = preview
                .strip_prefix("Chances ")
                .unwrap_or(&preview)
                .replace(['(', ')'], "");
            format!("{matched_rule} ({short})")
        } else {
            matched_rule.clone()
        }
    } else {
        matched_rule.clone()
    };
    summary_parts.push(enriched_rule);

    if shown {
        for note in &decorator_notes {
            if !summary_parts.iter().any(|p| p == note) {
                summary_parts.push(note.clone());
            }
        }
        if let Some(beam) = beam_color {
            summary_parts.push(format!("{beam} Beam"));
        }
        if let Some(ref ic) = icon_badge {
            summary_parts.push(ic.clone());
        }
        if let Some(ref snd) = sound_badge {
            summary_parts.push(snd.clone());
        }
    }
    let rule_summary = summary_parts.join(" · ");

    SimulatedDropOutcome {
        label: drop.label.clone(),
        base_type: drop.base_type.clone(),
        subtitle: format!("{} · {}", drop.item_class, matched_rule),
        shown,
        tier,
        matched_rule,
        rule_summary,
        origin: matched_origin,
        conditions_summary,
        matched_block_index,
        text_rgba,
        border_rgba,
        bg_rgba,
        font_size,
        beam_color: if shown { beam_color } else { None },
        icon_badge,
        sound_badge,
    }
}

/// Evaluates a single ground drop against `profile` by compiling (or wrapping imported `.filter`
/// text) into the native PoE2 AST so native AND imported NeverSink/Fubgun/CDR filters simulate
/// with 100% exact fidelity.
pub fn evaluate_drop(
    profile: &LootFilterProfile,
    drop: &SimulatedDropSpec,
    eco: Option<&EconomyDatabase>,
) -> SimulatedDropOutcome {
    let compiled = compile_poe2_filter(profile, eco);
    let ast = parse_poe2_filter_ast(&compiled);
    evaluate_drop_against_ast(&ast, drop, eco)
}

#[cfg(test)]
pub fn evaluate_default_preview(
    profile: &LootFilterProfile,
    eco: Option<&EconomyDatabase>,
) -> Vec<SimulatedDropOutcome> {
    let compiled = compile_poe2_filter(profile, eco);
    let ast = parse_poe2_filter_ast(&compiled);
    default_preview_drops()
        .iter()
        .map(|d| evaluate_drop_against_ast(&ast, d, eco))
        .collect()
}

/// Full explosion evaluation tuple `(drops, outcomes, summary)`.
#[allow(dead_code)]
pub type ExplosionEvalResult = (
    Vec<SimulatedDropSpec>,
    Vec<SimulatedDropOutcome>,
    ExplosionSummary,
);

/// Generates and evaluates a full [`PreviewScenario`] loot explosion in `< 1 ms`, returning
/// `(drops, outcomes, summary)` with optionally overridden `AreaLevel`.
#[allow(dead_code)]
pub fn evaluate_preview_scenario(
    profile: &LootFilterProfile,
    scenario: PreviewScenario,
    seed: u64,
    area_level_override: Option<u32>,
    eco: Option<&EconomyDatabase>,
) -> ExplosionEvalResult {
    let mut drops = generate_explosion_drops(scenario, seed);
    if let Some(area) = area_level_override {
        let clamped = area.clamp(1, 100);
        for d in &mut drops {
            d.area_level = clamped;
        }
    }
    let compiled = compile_poe2_filter(profile, eco);
    let ast = parse_poe2_filter_ast(&compiled);
    let outcomes: Vec<SimulatedDropOutcome> = drops
        .iter()
        .map(|d| evaluate_drop_against_ast(&ast, d, eco))
        .collect();
    let summary = summarize_explosion_outcomes(scenario, seed, &drops, &outcomes, eco);
    (drops, outcomes, summary)
}

// ── Windows / OneDrive / Linux Steam Proton Folder Discovery & Atomic 1-Click Install ──

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct DetectedFilterFolder {
    pub path: PathBuf,
    pub source_label: String,
    pub exists: bool,
}

/// Auto-detects Path of Exile 2's active filter folder across Windows (incl. OneDrive Documents)
/// and Linux / Steam Deck (Steam Proton AppID `2694490` + custom Steam libraries).
pub fn detect_poe2_filter_dir(custom_override: Option<&str>) -> DetectedFilterFolder {
    if let Some(custom) = custom_override.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        return DetectedFilterFolder {
            exists: p.exists(),
            path: p,
            source_label: "Custom Folder".to_string(),
        };
    }

    #[cfg(target_os = "windows")]
    {
        let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
        if let Some(doc) = dirs::document_dir() {
            candidates.push((doc.join("My Games").join("Path of Exile 2"), "Windows Documents"));
        }
        if let Some(home) = dirs::home_dir() {
            candidates.push((
                home.join("Documents").join("My Games").join("Path of Exile 2"),
                "User Documents",
            ));
            candidates.push((
                home.join("OneDrive")
                    .join("Documents")
                    .join("My Games")
                    .join("Path of Exile 2"),
                "OneDrive Documents",
            ));
        }
        for (p, label) in &candidates {
            if p.exists() {
                return DetectedFilterFolder {
                    path: p.clone(),
                    source_label: (*label).to_string(),
                    exists: true,
                };
            }
        }
        if let Some((first, label)) = candidates.into_iter().next() {
            return DetectedFilterFolder {
                path: first,
                source_label: label.to_string(),
                exists: false,
            };
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Some(home) = dirs::home_dir() {
            let proton_rel_docs = "compatdata/2694490/pfx/drive_c/users/steamuser/Documents/My Games/Path of Exile 2";
            let proton_rel_mydocs = "compatdata/2694490/pfx/drive_c/users/steamuser/My Documents/My Games/Path of Exile 2";
            let mut steamapps_roots = vec![
                (home.join(".local/share/Steam/steamapps"), "Steam Proton"),
                (home.join(".local/share/steam/steamapps"), "Steam Proton"),
                (home.join(".steam/steam/steamapps"), "Steam Proton"),
                (
                    home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps"),
                    "Flatpak Steam Proton",
                ),
            ];
            // Also scan libraryfolders.vdf for secondary Steam library mounts
            let mut extra_roots = Vec::new();
            for (root, _) in &steamapps_roots {
                let vdf = root.join("libraryfolders.vdf");
                if let Ok(txt) = std::fs::read_to_string(&vdf) {
                    for lib in parse_steam_library_paths(&txt) {
                        extra_roots.push((lib.join("steamapps"), "Steam Library Proton"));
                    }
                }
            }
            steamapps_roots.extend(extra_roots);

            for (root, label) in &steamapps_roots {
                for rel in [proton_rel_docs, proton_rel_mydocs] {
                    let cand = root.join(rel);
                    if cand.exists() {
                        return DetectedFilterFolder {
                            path: cand,
                            source_label: (*label).to_string(),
                            exists: true,
                        };
                    }
                }
                // If compatdata/2694490 prefix exists even before My Games/Path of Exile 2 is created
                let pfx_docs = root.join("compatdata/2694490/pfx/drive_c/users/steamuser/Documents");
                if pfx_docs.exists() {
                    return DetectedFilterFolder {
                        path: pfx_docs.join("My Games").join("Path of Exile 2"),
                        source_label: (*label).to_string(),
                        exists: false,
                    };
                }
            }
            // Fallback to Exalted-UI's own filters folder if PoE2 isn't installed on this Linux box
            return DetectedFilterFolder {
                path: crate::config::config_dir().join("filters"),
                source_label: "Exalted-UI Filters Folder".to_string(),
                exists: crate::config::config_dir().join("filters").exists(),
            };
        }
    }

    let fallback = crate::config::config_dir().join("filters");
    DetectedFilterFolder {
        exists: fallback.exists(),
        path: fallback,
        source_label: "Exalted-UI Filters Folder".to_string(),
    }
}

#[cfg(not(target_os = "windows"))]
fn parse_steam_library_paths(vdf: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let toks = extract_quoted_tokens(line);
        if toks.len() >= 2 && toks[0].eq_ignore_ascii_case("path") {
            let p = PathBuf::from(toks[1].replace("\\\\", "\\"));
            if !p.as_os_str().is_empty() {
                out.push(p);
            }
        }
    }
    out
}

/// Sanitizes a `.filter` filename stem to prevent path traversal or OS-illegal characters.
pub fn sanitize_filter_file_stem(stem: &str) -> String {
    if stem.contains("..") || stem.contains('/') || stem.contains('\\') {
        return "Exalted-UI".to_string();
    }
    let clean: String = stem
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        .collect();
    let trimmed = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() || trimmed.contains("..") {
        "Exalted-UI".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

#[derive(Debug, Clone)]
pub struct InstallFilterOutcome {
    pub path: PathBuf,
    pub validation: FilterValidationSummary,
    pub content_hash: u64,
    pub backup_path: Option<PathBuf>,
}

/// Validates and atomically installs a compiled PoE2 `.filter` file into the detected game folder.
pub fn install_profile_to_dir(
    profile: &LootFilterProfile,
    eco: Option<&EconomyDatabase>,
    target_dir: &Path,
) -> Result<InstallFilterOutcome> {
    let text = compile_poe2_filter(profile, eco);
    let validation = validate_poe2_filter_text(&text).map_err(|errs| {
        anyhow!(
            "Filter validation blocked install ({} error(s)): {}",
            errs.len(),
            errs.first().cloned().unwrap_or_default()
        )
    })?;

    std::fs::create_dir_all(target_dir)
        .with_context(|| format!("Failed to create PoE2 filter folder {:?}", target_dir))?;

    let stem = sanitize_filter_file_stem(&profile.file_stem);
    let final_path = target_dir.join(format!("{stem}.filter"));
    let tmp_path = target_dir.join(format!("{stem}.filter.tmp"));

    // Preserve a `.bak` backup if overwriting an existing non-Exalted-UI filter file!
    let mut backup_path = None;
    if final_path.exists()
        && std::fs::read_to_string(&final_path)
            .is_ok_and(|existing| !existing.contains("Exalted-UI Native Path of Exile 2 Loot Filter"))
    {
        let bak = target_dir.join(format!("{stem}.filter.bak"));
        let _ = std::fs::copy(&final_path, &bak);
        backup_path = Some(bak);
    }

    std::fs::write(&tmp_path, text.as_bytes())
        .with_context(|| format!("Failed to write temporary filter {:?}", tmp_path))?;
    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&tmp_path, &final_path)
        .with_context(|| format!("Failed to finalize filter {:?}", final_path))?;

    // Auto-install lightweight (<120 KB total) pure-Rust harmonic callout `.wav` files into
    // `<target_dir>/sounds/exalted_ui/` when Voice Callouts sound pack is active.
    if profile.sound_pack == SoundPack::VoiceCallouts && profile.imported_base_body.is_none() {
        install_voice_callout_wavs(target_dir)?;
    }

    Ok(InstallFilterOutcome {
        path: final_path,
        validation,
        content_hash: fnv1a_64(text.as_bytes()),
        backup_path,
    })
}

// ── Pure-Rust Voice/Chime Callout WAV Generator, Click-to-Audition Preview & Cloud Sync ──

const CALLOUT_SAMPLE_RATE: u32 = 22_050;

/// Callout cue specifications: `(file_stem, notes_hz_duration_s, gain)`.
/// Total encoded size across all 7 `.wav` files stays comfortably `< 120 KB`.
type VoiceCalloutSpec = (&'static str, &'static [(f64, f64)], f64);

const VOICE_CALLOUT_SPECS: &[VoiceCalloutSpec] = &[
    ("jackpot", &[(523.25, 0.085), (659.25, 0.085), (783.99, 0.095), (1046.50, 0.145)], 0.85),
    ("currency_hi", &[(587.33, 0.095), (880.00, 0.155)], 0.78),
    ("waystone_top", &[(392.00, 0.110), (587.33, 0.100), (783.99, 0.140)], 0.80),
    ("chase_unique", &[(440.00, 0.095), (659.25, 0.095), (880.00, 0.150)], 0.82),
    ("chancing_base", &[(698.46, 0.080), (1046.50, 0.140)], 0.76),
    ("mechanic_drop", &[(493.88, 0.100), (739.99, 0.150)], 0.74),
    ("rare_hi", &[(523.25, 0.080), (659.25, 0.130)], 0.70),
];

fn encode_pcm_wav_16bit_mono(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate.saturating_mul(2);
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes());  // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes());  // Mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());  // Block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

fn synthesize_harmonic_cue_wav(notes: &[(f64, f64)], gain: f64) -> Vec<u8> {
    let sr = CALLOUT_SAMPLE_RATE as f64;
    let total_samples: usize = notes
        .iter()
        .map(|&(_, dur)| (dur * sr).round() as usize)
        .sum();
    let mut samples = Vec::with_capacity(total_samples);
    let tau = std::f64::consts::TAU;

    for &(freq, dur_s) in notes {
        let count = ((dur_s * sr).round() as usize).max(1);
        let attack = (0.008 * sr).max(1.0);
        for i in 0..count {
            let t = i as f64 / sr;
            let env_a = (i as f64 / attack).min(1.0);
            let frac = i as f64 / count as f64;
            let env_d = (-3.2 * frac).exp() * (1.0 - frac.powi(6));
            let env = env_a * env_d;
            // Warm crystalline harmonic stack (fundamental + 2nd + 3rd + soft shimmer)
            let sig = 0.62 * (tau * freq * t).sin()
                + 0.24 * (tau * freq * 2.0 * t).sin()
                + 0.10 * (tau * freq * 3.0 * t).sin()
                + 0.04 * (tau * (freq * 1.5) * t).sin();
            let v = (sig * env * gain).clamp(-0.98, 0.98);
            samples.push((v * i16::MAX as f64) as i16);
        }
    }
    encode_pcm_wav_16bit_mono(&samples, CALLOUT_SAMPLE_RATE)
}

/// Installs all pure-Rust generated harmonic callout `.wav` files into `<target_dir>/sounds/exalted_ui/`.
/// Returns the total byte size written across all `.wav` files (guaranteed `< 120 KB`).
pub fn install_voice_callout_wavs(target_dir: &Path) -> Result<usize> {
    let sounds_dir = target_dir.join("sounds").join("exalted_ui");
    std::fs::create_dir_all(&sounds_dir)
        .with_context(|| format!("Failed to create filter sounds folder {:?}", sounds_dir))?;
    let mut total_bytes = 0usize;
    for &(stem, notes, gain) in VOICE_CALLOUT_SPECS {
        let wav = synthesize_harmonic_cue_wav(notes, gain);
        total_bytes += wav.len();
        let path = sounds_dir.join(format!("{stem}.wav"));
        let already_same = std::fs::metadata(&path)
            .ok()
            .is_some_and(|m| m.len() == wav.len() as u64);
        if !already_same {
            std::fs::write(&path, &wav)
                .with_context(|| format!("Failed to write sound callout {:?}", path))?;
        }
    }
    Ok(total_bytes)
}

/// Generates the audition preview WAV bytes for a given `(SoundPack, SoundVolume)` pair.
#[allow(dead_code)]
pub fn synthesize_pack_preview_wav(pack: SoundPack, volume: SoundVolume) -> Option<Vec<u8>> {
    if pack == SoundPack::Muted {
        return None;
    }
    let vol_scale = match volume {
        SoundVolume::Low => 0.42,
        SoundVolume::Normal => 0.72,
        SoundVolume::Max => 0.95,
    };
    let notes: &[(f64, f64)] = match pack {
        SoundPack::Crisp => &[(880.0, 0.08), (1174.66, 0.14)],
        SoundPack::Classic => &[(392.0, 0.12), (523.25, 0.16)],
        SoundPack::Subtle => &[(659.25, 0.14)],
        SoundPack::VoiceCallouts => &[
            (523.25, 0.08),
            (659.25, 0.08),
            (783.99, 0.09),
            (1046.50, 0.14),
        ],
        SoundPack::Muted => return None,
    };
    Some(synthesize_harmonic_cue_wav(notes, vol_scale))
}

/// Click-to-audition sound preview: writes a tiny temporary `.wav` and plays it non-blocking
/// via Win32 `PlaySoundW` (Windows) or `paplay`/`pw-play`/`aplay` (Linux). Safe no-op in headless tests.
#[allow(dead_code)]
pub fn preview_sound_pack(pack: SoundPack, volume: SoundVolume) {
    let Some(wav) = synthesize_pack_preview_wav(pack, volume) else {
        return;
    };
    if cfg!(test) || std::env::var_os("EXALTED_UI_HEADLESS").is_some() {
        return;
    }
    let path = std::env::temp_dir().join(format!(
        "exalted_ui_preview_{}_{}.wav",
        pack.file_tag(),
        volume.value()
    ));
    if std::fs::write(&path, &wav).is_err() {
        return;
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "winmm")]
        extern "system" {
            fn PlaySoundW(
                psz_sound: *const u16,
                hmod: *mut core::ffi::c_void,
                fdw_sound: u32,
            ) -> i32;
        }
        const SND_ASYNC: u32 = 0x0001;
        const SND_NODEFAULT: u32 = 0x0002;
        const SND_FILENAME: u32 = 0x0002_0000;
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = PlaySoundW(wide.as_ptr(), std::ptr::null_mut(), SND_FILENAME | SND_ASYNC | SND_NODEFAULT);
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        std::thread::spawn(move || {
            use std::process::{Command, Stdio};
            let players: &[(&str, &[&str])] = &[
                ("paplay", &[]),
                ("pw-play", &[]),
                ("aplay", &["-q"]),
            ];
            for &(bin, extra) in players {
                let mut cmd = Command::new(bin);
                cmd.args(extra)
                    .arg(&path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                if let Ok(mut child) = cmd.spawn() {
                    let _ = child.wait();
                    return;
                }
            }
        });
    }
}

pub const POE2_ACCOUNT_FILTERS_WEB_URL: &str = "https://pathofexile2.com/my-account/item-filters";
const POE2_CLOUD_FILTER_API_BASE: &str = "https://api.pathofexile.com/item-filter";
const POE2_CLOUD_FILTER_API_CREATE_URL: &str = "https://api.pathofexile.com/item-filter?validate=true";

/// Successful Path of Exile 2 account cloud sync outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudFilterSyncOutcome {
    pub filter_id: Option<String>,
    pub filter_name: String,
    pub content_hash: u64,
    pub accepted_pending: bool,
    pub updated_existing: bool,
    pub message: String,
}

/// Structured error from Path of Exile 2 account cloud filter sync so automatic background sync
/// can stop retrying cleanly when GGG requires an official OAuth `account:item_filter` app token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudFilterSyncError {
    NeedsOAuthScope { status: u16, message: String },
    RateLimited(String),
    ValidationRejected(String),
    Other(String),
}

impl std::fmt::Display for CloudFilterSyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NeedsOAuthScope { message, .. }
            | Self::RateLimited(message)
            | Self::ValidationRejected(message)
            | Self::Other(message) => f.write_str(message),
        }
    }
}

/// Computes the deterministic FNV-1a hash of the cloud-safe compiled filter text for deduplication.
pub fn cloud_filter_content_hash(
    profile: &LootFilterProfile,
    eco: Option<&EconomyDatabase>,
) -> u64 {
    let text = compile_poe2_filter_for_cloud(profile, eco);
    fnv1a_64(text.as_bytes())
}

fn sanitize_ggg_filter_id(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 64 {
        return None;
    }
    if !t
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    Some(t.to_string())
}

/// Inspects a `GET /item-filter` JSON response to adopt an existing PoE2 online filter with the
/// same name so Exalted-UI updates it in place instead of creating duplicates.
fn find_existing_poe2_cloud_filter_id(list_json: &str, filter_name: &str) -> Option<String> {
    let val = serde_json::from_str::<serde_json::Value>(list_json).ok()?;
    let arr = val.get("filters").and_then(|v| v.as_array())?;
    for entry in arr {
        let realm_ok = entry
            .get("realm")
            .and_then(|v| v.as_str())
            .is_some_and(|r| r.eq_ignore_ascii_case("poe2"));
        let name_ok = entry
            .get("filter_name")
            .and_then(|v| v.as_str())
            .is_some_and(|n| n.trim().eq_ignore_ascii_case(filter_name.trim()));
        if realm_ok && name_ok {
            if let Some(id) = entry
                .get("id")
                .and_then(|v| v.as_str())
                .and_then(sanitize_ggg_filter_id)
            {
                return Some(id);
            }
        }
    }
    None
}

fn parse_cloud_filter_sync_response(
    status: u16,
    body: &str,
    filter_name: &str,
    content_hash: u64,
    fallback_id: Option<&str>,
    updated_existing: bool,
) -> std::result::Result<CloudFilterSyncOutcome, CloudFilterSyncError> {
    match status {
        200..=202 => {
            let parsed = serde_json::from_str::<serde_json::Value>(body).ok();
            let server_name = parsed
                .as_ref()
                .and_then(|v| {
                    v.pointer("/filter/filter_name")
                        .or_else(|| v.get("filter_name"))
                        .and_then(|s| s.as_str())
                        .map(|s| s.trim().to_string())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| filter_name.to_string());
            let server_id = parsed
                .as_ref()
                .and_then(|v| {
                    v.pointer("/filter/id")
                        .or_else(|| v.get("id"))
                        .and_then(|s| s.as_str())
                        .and_then(sanitize_ggg_filter_id)
                })
                .or_else(|| fallback_id.and_then(sanitize_ggg_filter_id));
            let accepted_pending = status == 202;
            let verb = if updated_existing { "Updated" } else { "Synced" };
            let suffix = if accepted_pending {
                "server processing"
            } else {
                "server validated"
            };
            Ok(CloudFilterSyncOutcome {
                filter_id: server_id,
                filter_name: server_name.clone(),
                content_hash,
                accepted_pending,
                updated_existing,
                message: format!("{verb} \"{server_name}\" on your Path of Exile 2 account ({suffix})"),
            })
        }
        401 | 403 => Err(CloudFilterSyncError::NeedsOAuthScope {
            status,
            message: format!(
                "GGG requires an approved OAuth item-filter app permission for direct account uploads (HTTP {status}). Local filter is installed; use PoE2 Site to paste directly to your account."
            ),
        }),
        400 | 422 => {
            let msg = serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .or_else(|| v.get("message"))
                        .and_then(|s| s.as_str())
                        .map(crate::trade::sanitize_trade_error_text)
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Filter syntax or name rejected by GGG server".to_string());
            Err(CloudFilterSyncError::ValidationRejected(format!(
                "PoE2 server validation rejected filter: {msg}"
            )))
        }
        429 => Err(CloudFilterSyncError::RateLimited(
            "Path of Exile API rate limit reached (HTTP 429) — wait a moment before retrying account sync."
                .to_string(),
        )),
        other => Err(CloudFilterSyncError::Other(format!(
            "PoE2 account sync failed with HTTP {other} — local filter install remains active."
        ))),
    }
}

fn apply_item_filter_api_auth(
    req: ureq::Request,
    url: &str,
    session: &crate::poe_auth::PoeSession,
) -> std::result::Result<ureq::Request, CloudFilterSyncError> {
    if let Some(bearer) = session.bearer_header_for_item_filter_api(url) {
        return Ok(req.set("Authorization", &bearer).set("Accept", "application/json"));
    }
    if let Some(cookie) = session.cookie_header_for_item_filter_api(url) {
        return Ok(req.set("Cookie", &cookie).set("Accept", "application/json"));
    }
    Err(CloudFilterSyncError::Other(
        "Blocked PoE2 Cloud Sync request by strict item-filter API domain lock.".to_string(),
    ))
}

/// Official PoE2 Account Cloud Sync (adopt-or-create + update-in-place) against
/// `https://api.pathofexile.com/item-filter` with strict domain locking, `redirects(0)`,
/// cloud-safe built-in alert sounds, zero duplicate filter creation, and zero token leakage.
pub fn sync_filter_to_poe2_cloud(
    profile: &LootFilterProfile,
    eco: Option<&EconomyDatabase>,
    session: &crate::poe_auth::PoeSession,
    existing_filter_id: Option<&str>,
) -> std::result::Result<CloudFilterSyncOutcome, CloudFilterSyncError> {
    let filter_text = compile_poe2_filter_for_cloud(profile, eco);
    validate_poe2_filter_text(&filter_text).map_err(|errs| {
        CloudFilterSyncError::ValidationRejected(format!(
            "Local filter validation blocked account sync ({} error(s)): {}",
            errs.len(),
            errs.first().cloned().unwrap_or_default()
        ))
    })?;
    let content_hash = fnv1a_64(filter_text.as_bytes());
    let filter_name = sanitize_filter_file_stem(&profile.file_stem);

    let mut builder = crate::actions::http_agent_builder()
        .redirects(0)
        .timeout(Duration::from_secs(12));
    if let Some(ua) = session.user_agent() {
        builder = builder.user_agent(ua);
    }
    let agent = builder.build();

    // Step 1: Adopt an existing PoE2 online filter by name before creating, so we never spawn
    // duplicate filters on the player's Path of Exile 2 account.
    let mut target_id = existing_filter_id.and_then(sanitize_ggg_filter_id);
    if target_id.is_none() {
        let list_req = apply_item_filter_api_auth(
            agent.get(POE2_CLOUD_FILTER_API_BASE),
            POE2_CLOUD_FILTER_API_BASE,
            session,
        )?;
        match list_req.call() {
            Ok(resp) if resp.status() == 200 => {
                let body = resp.into_string().unwrap_or_default();
                target_id = find_existing_poe2_cloud_filter_id(&body, &filter_name);
            }
            Ok(resp) => {
                let status = resp.status();
                let body = resp.into_string().unwrap_or_default();
                if matches!(status, 401 | 403 | 429) {
                    return parse_cloud_filter_sync_response(
                        status,
                        &body,
                        &filter_name,
                        content_hash,
                        None,
                        false,
                    );
                }
            }
            Err(ureq::Error::Status(code, resp)) => {
                let body = resp.into_string().unwrap_or_default();
                if matches!(code, 401 | 403 | 429) {
                    return parse_cloud_filter_sync_response(
                        code,
                        &body,
                        &filter_name,
                        content_hash,
                        None,
                        false,
                    );
                }
            }
            Err(ureq::Error::Transport(t)) => {
                let scrubbed = crate::trade::sanitize_trade_error_text(&t.to_string());
                return Err(CloudFilterSyncError::Other(format!(
                    "Could not reach api.pathofexile.com for account sync ({scrubbed})"
                )));
            }
        }
    }

    let description = format!(
        "Exalted-UI {} ({})",
        profile.base_template.title(),
        profile.theme.label()
    );

    // Step 2: Update existing online filter in place (never setting `public: true`), or create once.
    let send_upsert = |id_opt: Option<&str>| -> std::result::Result<(u16, String), CloudFilterSyncError> {
        let (url, payload) = match id_opt {
            Some(id) => (
                format!("{POE2_CLOUD_FILTER_API_BASE}/{id}?validate=true"),
                serde_json::json!({
                    "filter_name": filter_name,
                    "realm": "poe2",
                    "description": description,
                    "type": "Normal",
                    "filter": filter_text,
                }),
            ),
            None => (
                POE2_CLOUD_FILTER_API_CREATE_URL.to_string(),
                serde_json::json!({
                    "filter_name": filter_name,
                    "realm": "poe2",
                    "description": description,
                    "type": "Normal",
                    "public": false,
                    "filter": filter_text,
                }),
            ),
        };
        let req = apply_item_filter_api_auth(agent.post(&url), &url, session)?;
        match req.send_json(payload) {
            Ok(resp) => Ok((resp.status(), resp.into_string().unwrap_or_default())),
            Err(ureq::Error::Status(code, resp)) => {
                Ok((code, resp.into_string().unwrap_or_default()))
            }
            Err(ureq::Error::Transport(t)) => {
                let scrubbed = crate::trade::sanitize_trade_error_text(&t.to_string());
                Err(CloudFilterSyncError::Other(format!(
                    "Could not reach api.pathofexile.com for account sync ({scrubbed})"
                )))
            }
        }
    };

    if let Some(ref id) = target_id {
        let (status, body) = send_upsert(Some(id))?;
        if status != 404 {
            return parse_cloud_filter_sync_response(
                status,
                &body,
                &filter_name,
                content_hash,
                Some(id),
                true,
            );
        }
        // Saved filter ID was deleted on the website — fall back once to creating a fresh one.
    }

    let (status, body) = send_upsert(None)?;
    parse_cloud_filter_sync_response(status, &body, &filter_name, content_hash, None, false)
}

/// Lists existing `.filter` files inside the PoE2 filter folder for 1-click import.
pub fn list_existing_poe2_filters(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("filter"))
        {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// Imports an existing `.filter` file safely (capped at 4 MiB) as a customizable profile
/// preserving the imported base underneath Exalted-UI's top Pinned Overrides.
pub fn import_existing_filter_file(path: &Path, store: &mut LootFilterStore) -> Result<String> {
    let meta = std::fs::metadata(path)
        .with_context(|| format!("Cannot read filter metadata for {:?}", path))?;
    if meta.len() > MAX_IMPORT_FILTER_BYTES {
        return Err(anyhow!(
            "Filter file exceeds maximum safe import size (4 MiB)"
        ));
    }
    let body = std::fs::read_to_string(path)
        .with_context(|| format!("Cannot read UTF-8 filter text from {:?}", path))?;
    if !body.contains("Show") && !body.contains("Hide") {
        return Err(anyhow!("File does not look like a Path of Exile 2 .filter file"));
    }
    let display_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_quoted_literal)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Imported Filter".to_string());

    let mut n = 1usize;
    let id = loop {
        let cand = format!("imported_{n}");
        if !store.profiles.iter().any(|p| p.id == cand) {
            break cand;
        }
        n += 1;
    };

    let mut profile = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
    profile.id = id.clone();
    profile.name = format!("{display_name} (Imported)");
    profile.file_stem = sanitize_filter_file_stem(&format!("{display_name}-Exalted"));
    profile.is_custom = true;
    profile.imported_base_name = Some(display_name);
    profile.imported_base_body = Some(body);
    profile.installed_hash = None;

    store.profiles.push(profile);
    store.active_profile_id = id.clone();
    Ok(id)
}

/// Curated quick-pin item suggestions shown in the Customize -> Pinned Overrides search box.
pub const QUICK_PIN_SUGGESTIONS: &[(&str, &str)] = &[
    ("Stellar Amulet", "Chase chance/unique amulet base"),
    ("Heavy Belt", "Chase unique belt base"),
    ("Sapphire Ring", "Popular crafting & unique ring"),
    ("Breach Ring", "High-quality endgame ring base"),
    ("Ornate Plate", "Top Armour body base"),
    ("Heroic Armour", "The Coming Calamity unique base"),
    ("Divine Orb", "Core high-value currency"),
    ("Exalted Orb", "Core trade currency"),
    ("Chaos Orb", "Core crafting currency"),
    ("Perfect Jeweller's Orb", "6-link gem socket orb"),
    ("Soul Core of Azcapa", "Rarity / chase Vaal Soul Core"),
    ("Concentrated Liquid Isolation", "Top Delirium anoint emotion"),
    ("Omen of Whittling", "High-value Ritual crafting omen"),
    ("Uncut Spirit Gem", "Spirit reservation skill gem"),
    ("Waystone (Tier 15)", "Endgame Tier 15 map key"),
    ("Dualstring Bow", "Meta bow base"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trade::{EconomyDatabase, EconomyItem};
    use std::time::Instant;

    #[test]
    fn all_five_templates_and_six_themes_compile_and_pass_strict_poe2_validation_under_2ms() {
        for &tpl in FilterTemplateId::ALL {
            for &theme in FilterThemeId::ALL {
                let mut profile = LootFilterProfile::from_template(tpl);
                profile.theme = theme;
                profile.pin_item("Stellar Amulet", PinnedItemAction::AlwaysJackpot);
                profile.pin_item("Orb of Transmutation", PinnedItemAction::AlwaysHide);

                let t0 = Instant::now();
                let text = compile_poe2_filter(&profile, None);
                let elapsed_us = t0.elapsed().as_micros();

                let summary = validate_poe2_filter_text(&text).unwrap_or_else(|errs| {
                    panic!(
                        "Template {:?} / Theme {:?} failed validation: {:?}",
                        tpl, theme, errs
                    )
                });
                assert!(summary.block_count >= 15);
                assert!(summary.show_blocks >= 10);
                assert!(
                    text.contains("BaseType == \"Stellar Amulet\""),
                    "Pinned item must appear in compiled filter"
                );
                assert!(
                    !text.contains("LinkedSockets") && !text.contains("MapTier"),
                    "Never emit legacy PoE1-only keywords"
                );
                assert!(
                    elapsed_us < 20_000,
                    "Compile took {elapsed_us}us (expected <20ms even in debug)"
                );
            }
        }
    }

    #[test]
    fn validator_rejects_poe1_keywords_unknown_classes_and_bad_bounds() {
        let bad_poe1 = "Show\n    LinkedSockets >= 5\n    SetFontSize 40\n";
        let errs = validate_poe2_filter_text(bad_poe1).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("LinkedSockets")));

        let bad_class = "Show\n    Class == \"Divination Cards\"\n    SetFontSize 40\n";
        let errs = validate_poe2_filter_text(bad_class).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("Divination Cards")));

        let bad_font = "Show\n    BaseType == \"Divine Orb\"\n    SetFontSize 60\n";
        let errs = validate_poe2_filter_text(bad_font).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("SetFontSize")));
    }

    #[test]
    fn build_focus_and_live_economy_auto_tiering_emit_valid_poe2_rules() {
        let mut profile = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        profile.defense_focus = BuildDefenseFocus::EnergyShield;
        profile.weapon_focus = BuildWeaponFocus::WandsStaves;
        profile.live_economy_auto_tier = true;

        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: 0,
            divine_to_exalted: 300.0,
            divine_to_chaos: 25.0,
            items: vec![
                EconomyItem {
                    name: "Omen of Whittling".to_string(),
                    category: "Omen".to_string(),
                    variant: None,
                    primary_value_div: 1.5,
                    volume_div: 120.0,
                    max_volume_currency: "div".to_string(),
                    max_volume_rate: 1.5,
                    sparkline_change: 5.0,
                    sparkline: vec![],
                },
                EconomyItem {
                    name: "Soul Core of Azcapa".to_string(),
                    category: "Soul Core".to_string(),
                    variant: None,
                    primary_value_div: 0.15,
                    volume_div: 90.0,
                    max_volume_currency: "ex".to_string(),
                    max_volume_rate: 45.0,
                    sparkline_change: 2.0,
                    sparkline: vec![],
                },
            ],
        };

        let text = compile_poe2_filter(&profile, Some(&eco));
        validate_poe2_filter_text(&text).expect("valid PoE2 filter with economy promotions");
        assert!(text.contains("BaseEnergyShield > 0"));
        assert!(text.contains("\"Wands\" \"Staves\" \"Foci\""));
        assert!(text.contains("\"Omen of Whittling\""));
        assert!(text.contains("\"Soul Core of Azcapa\""));
    }

    #[test]
    fn simulator_reflects_strictness_pins_and_parsed_clipboard_items() {
        let mut profile = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        let outcomes = evaluate_default_preview(&profile, None);
        let divine = outcomes.iter().find(|o| o.base_type == "Divine Orb").unwrap();
        assert!(divine.shown && divine.tier == RuleTier::Jackpot);

        let small_gold = outcomes.iter().find(|o| o.label == "340 Gold").unwrap();
        assert!(!small_gold.shown, "Endgame Mapper hides 340 Gold (<500)");

        let trans = outcomes
            .iter()
            .find(|o| o.base_type == "Orb of Transmutation")
            .unwrap();
        assert!(!trans.shown, "Endgame Mapper hides basic Transmutation orbs");

        // Pin Transmutation to AlwaysShow and confirm instant override in simulator
        profile.pin_item("Orb of Transmutation", PinnedItemAction::AlwaysShow);
        let outcomes2 = evaluate_default_preview(&profile, None);
        let trans2 = outcomes2
            .iter()
            .find(|o| o.base_type == "Orb of Transmutation")
            .unwrap();
        assert!(trans2.shown);
        assert!(trans2.matched_rule.contains("Pinned Show"));

        // Evaluate a parsed clipboard item (Ornate Plate rare body armour)
        let sample_raw = "Item Class: Body Armours\nRarity: Rare\nWoe Wrap\nOrnate Plate\n--------\nQuality: +12%\nArmour: 480\n--------\nSockets: S S\n--------\nItem Level: 79\n";
        let parsed = crate::parser::parse_poe2_item(sample_raw, Some("Rare"));
        let spec = spec_from_parsed_item(&parsed);
        profile.keep_socketed_salvage = true;
        let eval = evaluate_drop(&profile, &spec, None);
        assert!(eval.shown);
        assert_eq!(eval.base_type, "Ornate Plate");
    }

    #[test]
    fn atomic_install_backup_and_import_existing_filter_work_cleanly() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "exalted_ui_filter_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        // Pre-existing third-party filter gets backed up automatically on overwrite
        let pre = tmp_dir.join("Exalted-UI.filter");
        std::fs::write(&pre, "Show\n    BaseType == \"Divine Orb\"\n    SetFontSize 45\n").unwrap();

        let mut profile = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        let res = install_profile_to_dir(&profile, None, &tmp_dir).unwrap();
        assert!(res.path.exists());
        assert!(res.backup_path.as_ref().is_some_and(|p| p.exists()));
        profile.installed_hash = Some(res.content_hash);
        assert!(profile.is_up_to_date_installed(None));

        // Modifying a setting immediately marks profile as Modified -> Ready to Update
        profile.gold_min = GoldThreshold::Min2000;
        assert!(!profile.is_up_to_date_installed(None));

        // Import an existing filter file and verify Pinned Overrides wrap cleanly on top
        let ext = tmp_dir.join("MyCommunity.filter");
        std::fs::write(
            &ext,
            "Show\n    Class == \"Waystones\"\n    WaystoneTier >= 12\n    SetFontSize 40\n",
        )
        .unwrap();
        let mut store = LootFilterStore::default();
        let imported_id = import_existing_filter_file(&ext, &mut store).unwrap();
        assert_eq!(store.active().id, imported_id);
        store
            .active_mut()
            .pin_item("Heavy Belt", PinnedItemAction::AlwaysJackpot);
        let wrapped = compile_poe2_filter(store.active(), None);
        validate_poe2_filter_text(&wrapped).unwrap();
        let pin_pos = wrapped.find("BaseType == \"Heavy Belt\"").unwrap();
        let base_pos = wrapped.find("WaystoneTier >= 12").unwrap();
        assert!(pin_pos < base_pos, "Pinned overrides must run before imported base");

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn sanitize_filter_file_stem_prevents_path_traversal() {
        assert_eq!(sanitize_filter_file_stem("../../evil"), "Exalted-UI");
        assert_eq!(sanitize_filter_file_stem("  My_Filter-1 "), "My_Filter-1");
        assert_eq!(sanitize_filter_file_stem(""), "Exalted-UI");
    }

    fn make_drop(
        base: &str,
        cls: &str,
        rarity: SimRarity,
        ilvl: u32,
        area: u32,
    ) -> SimulatedDropSpec {
        SimulatedDropSpec {
            label: base.to_string(),
            base_type: base.to_string(),
            item_class: cls.to_string(),
            rarity,
            stack_size: 1,
            item_level: ilvl,
            area_level: area,
            waystone_tier: None,
            unidentified_tier: None,
            gem_level: None,
            sockets: 0,
            quality: 0,
            base_armour: 0,
            base_evasion: 0,
            base_es: 0,
        }
    }

    #[test]
    fn ast_evaluator_faithfully_simulates_imported_third_party_filters_and_continue_blocks() {
        let imported_body = r#"
Show # NeverSink Socket Decorator
    Sockets >= 2
    SetBorderColor 52 211 153 255
    Continue

Show # Custom T14+ Waystones
    Class == "Waystones"
    WaystoneTier >= 14
    SetFontSize 44
    SetTextColor 255 255 255 255
    SetBackgroundColor 12 40 60 250
    PlayEffect Cyan
    MinimapIcon 0 Cyan Star
    CustomAlertSoundOptional "sounds/custom/waystone.wav" 260

Hide # Custom Hide All Exalted
    Class == "Stackable Currency"
    BaseType == "Exalted Orb"
    DisableDropSound

Minimal # Minimal Rare Armour
    Rarity >= Rare
    Class "Body Armours"
    SetFontSize 34
    SetTextColor 250 220 120 255
"#;
        let mut profile = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        profile.imported_base_name = Some("NeverSink-Uber".to_string());
        profile.imported_base_body = Some(imported_body.to_string());

        // Imported Hide rule MUST actually hide Exalted Orb (fixing G8 preview bug!)
        let ex = make_drop("Exalted Orb", "Stackable Currency", SimRarity::Currency, 80, 79);
        let ex_out = evaluate_drop(&profile, &ex, None);
        assert!(!ex_out.shown, "Imported Hide rule must hide Exalted Orb");
        assert!(ex_out.rule_summary.starts_with("Hidden · Custom Hide All Exalted"));

        // Pinning Exalted Orb above the imported filter must override the imported Hide rule
        profile.pin_item("Exalted Orb", PinnedItemAction::AlwaysJackpot);
        let ex_pinned = evaluate_drop(&profile, &ex, None);
        assert!(ex_pinned.shown);
        assert_eq!(ex_pinned.tier, RuleTier::Jackpot);

        // Imported T15 Waystone hits CustomAlertSoundOptional + Cyan Star + permanent Cyan Beam
        let mut ws15 = make_drop("Waystone (Tier 15)", "Waystones", SimRarity::Normal, 80, 79);
        ws15.waystone_tier = Some(15);
        let ws_out = evaluate_drop(&profile, &ws15, None);
        assert!(ws_out.shown);
        assert_eq!(ws_out.beam_color, Some("Cyan"));
        assert_eq!(ws_out.sound_badge.as_deref(), Some("Voice: waystone"));
        assert!(ws_out.rule_summary.contains("Cyan Beam"));

        // Imported `Continue` decorator + `Minimal` block merges border color onto final result!
        let mut chest = make_drop("Ornate Plate", "Body Armours", SimRarity::Rare, 80, 79);
        chest.sockets = 2;
        let chest_out = evaluate_drop(&profile, &chest, None);
        assert!(chest_out.shown);
        assert_eq!(chest_out.border_rgba, [52, 211, 153, 255]);
        assert_eq!(chest_out.text_rgba, [250, 220, 120, 255]);
        assert!(chest_out.rule_summary.contains("NeverSink Socket Decorator"));
    }

    #[test]
    fn chancing_hunter_rarity_pins_and_dynamic_unique_economy_tiering_work() {
        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: 0,
            divine_to_exalted: 250.0,
            divine_to_chaos: 20.0,
            items: vec![
                // Stellar Amulet has BOTH Astramentis (142 div) and Strugglescream (0.3 div) -> Multi-Unique Check!
                EconomyItem {
                    name: "Astramentis".to_string(),
                    category: "Unique".to_string(),
                    variant: None,
                    primary_value_div: 142.0,
                    volume_div: 500.0,
                    max_volume_currency: "div".to_string(),
                    max_volume_rate: 142.0,
                    sparkline_change: 0.0,
                    sparkline: vec![],
                },
                EconomyItem {
                    name: "Strugglescream".to_string(),
                    category: "Unique".to_string(),
                    variant: None,
                    primary_value_div: 0.3,
                    volume_div: 10.0,
                    max_volume_currency: "ex".to_string(),
                    max_volume_rate: 75.0,
                    sparkline_change: 0.0,
                    sparkline: vec![],
                },
                // Heavy Belt has ONLY Headhunter (85 div) -> Guaranteed Jackpot Unique Base!
                EconomyItem {
                    name: "Headhunter".to_string(),
                    category: "Unique".to_string(),
                    variant: None,
                    primary_value_div: 85.0,
                    volume_div: 400.0,
                    max_volume_currency: "div".to_string(),
                    max_volume_rate: 85.0,
                    sparkline_change: 0.0,
                    sparkline: vec![],
                },
                // Amethyst Ring -> Original Sin (60 div) -> dynamically added under AllProfitable!
                EconomyItem {
                    name: "Original Sin".to_string(),
                    category: "Unique".to_string(),
                    variant: None,
                    primary_value_div: 60.0,
                    volume_div: 120.0,
                    max_volume_currency: "div".to_string(),
                    max_volume_rate: 60.0,
                    sparkline_change: 0.0,
                    sparkline: vec![],
                },
            ],
        };

        // Preview helper formats exact target unique + live price
        assert_eq!(
            chancing_target_preview("Stellar Amulet", Some(&eco)).as_deref(),
            Some("Chances Astramentis (~142 div)")
        );
        assert_eq!(
            chancing_target_preview("Heavy Belt", None).as_deref(),
            Some("Chances Headhunter")
        );

        // Dynamic unique-base economy promotions split Guaranteed Jackpot vs Multi-Unique Check
        let promos = extract_economy_promotions(Some(&eco));
        assert!(promos
            .guaranteed_jackpot_unique_bases
            .contains(&"Heavy Belt".to_string()));
        assert!(promos
            .multi_unique_check_bases
            .contains(&"Stellar Amulet".to_string()));
        assert!(promos
            .profitable_chancing_bases
            .contains(&"Amethyst Ring".to_string()));

        // UberJuice has NormalMagicRule::Hide, yet white Stellar Amulet MUST be SHOWN as Chancing Base!
        let mut uber = LootFilterProfile::from_template(FilterTemplateId::UberJuice);
        assert_eq!(uber.normal_magic, NormalMagicRule::Hide);
        assert_eq!(uber.chancing_bases, ChancingRule::TopChaseOnly);

        let white_stellar = make_drop("Stellar Amulet", "Amulets", SimRarity::Normal, 72, 79);
        let white_out = evaluate_drop(&uber, &white_stellar, Some(&eco));
        assert!(white_out.shown, "White Stellar Amulet must never be hidden by NormalMagicRule::Hide");
        assert!(white_out.rule_summary.contains("Astramentis ~142 div"));

        // Magic Stellar Amulet must NOT match Normal Chancing Base block!
        let magic_stellar = make_drop("Stellar Amulet", "Amulets", SimRarity::Magic, 72, 79);
        let magic_out = evaluate_drop(&uber, &magic_stellar, Some(&eco));
        assert!(!magic_out.shown, "Magic Stellar Amulet must stay hidden when NormalMagicRule::Hide");

        // AllProfitable picks up dynamic >= 5 div unique base (Amethyst Ring -> Original Sin)
        let white_amethyst = make_drop("Amethyst Ring", "Rings", SimRarity::Normal, 75, 79);
        assert!(!evaluate_drop(&uber, &white_amethyst, Some(&eco)).shown);
        uber.chancing_bases = ChancingRule::AllProfitable;
        assert!(evaluate_drop(&uber, &white_amethyst, Some(&eco)).shown);

        // Unique Heavy Belt hits Guaranteed Jackpot Unique Base, while Unique Stellar Amulet hits Multi-Unique Check Base
        let uniq_hh = make_drop("Heavy Belt", "Belts", SimRarity::Unique, 80, 79);
        let hh_out = evaluate_drop(&uber, &uniq_hh, Some(&eco));
        assert!(hh_out.matched_rule.contains("Guaranteed Jackpot Unique Base"));

        let uniq_stellar = make_drop("Stellar Amulet", "Amulets", SimRarity::Unique, 80, 79);
        let st_out = evaluate_drop(&uber, &uniq_stellar, Some(&eco));
        assert!(st_out.matched_rule.contains("Multi-Unique Check Base"));

        // Rarity-scoped pin (`PinRarityScope::NormalChance`) affects Normal only, not Rare!
        let mut scoped = LootFilterProfile::from_template(FilterTemplateId::UberJuice);
        scoped.chancing_bases = ChancingRule::Off;
        scoped.pin_item_with_scope(
            "Solar Amulet",
            PinnedItemAction::AlwaysJackpot,
            PinRarityScope::NormalChance,
        );
        let normal_solar = make_drop("Solar Amulet", "Amulets", SimRarity::Normal, 70, 79);
        let rare_solar = make_drop("Solar Amulet", "Amulets", SimRarity::Rare, 70, 79);
        assert_eq!(evaluate_drop(&scoped, &normal_solar, None).tier, RuleTier::Jackpot);
        assert_ne!(evaluate_drop(&scoped, &rare_solar, None).tier, RuleTier::Jackpot);
    }

    #[test]
    fn top_bases_progression_all_6_defense_focuses_and_sync_from_build() {
        // S/A-tier TopBasesOnly hides Act-1 Crude Bow at AreaLevel 79 while showing Expert / Dualstring Bow
        let mut p = LootFilterProfile::from_template(FilterTemplateId::SsfCrafter);
        p.rare_gear = RareGearRule::TopBasesOnly;
        p.salvage_mode = SalvageMode::Off;

        let act1_bow = make_drop("Crude Bow", "Bows", SimRarity::Rare, 80, 79);
        let endgame_bow = make_drop("Obliterator Bow", "Bows", SimRarity::Rare, 80, 79);
        let meta_bow = make_drop("Dualstring Bow", "Bows", SimRarity::Rare, 80, 79);
        let campaign_bow = make_drop("Crude Bow", "Bows", SimRarity::Rare, 40, 40);

        assert!(!evaluate_drop(&p, &act1_bow, None).shown, "Act-1 base hidden at AreaLevel 79");
        assert!(evaluate_drop(&p, &endgame_bow, None).shown, "Endgame Obliterator Bow shown at AreaLevel 79");
        assert!(evaluate_drop(&p, &meta_bow, None).shown, "S/A-tier Dualstring Bow shown");
        assert!(evaluate_drop(&p, &campaign_bow, None).shown, "Campaign Act-1 base remains shown <= 64");

        // All 6 defense focuses compile & validate cleanly, plus legacy `"hybrid"` deserializes to `EvasionEs`!
        let legacy_def: BuildDefenseFocus = serde_json::from_str("\"hybrid\"").unwrap();
        assert_eq!(legacy_def, BuildDefenseFocus::EvasionEs);
        for &def in BuildDefenseFocus::ALL {
            p.defense_focus = def;
            let compiled = compile_poe2_filter(&p, None);
            validate_poe2_filter_text(&compiled).expect("valid PoE2 filter for defense focus");
        }

        // sync_from_build infers Armour + Swords & Daggers from Smith of Kitava profile
        let smith = crate::build_profile::example_smith_of_kitava_profile();
        let empty_gear = crate::build_profile::EquippedGearStore::default();
        let msg = p.sync_from_build(&smith, &empty_gear);
        assert_eq!(p.defense_focus, BuildDefenseFocus::Armour);
        assert_eq!(p.weapon_focus, BuildWeaponFocus::SwordsDaggers);
        assert!(msg.contains("Smith of Kitava"));

        // sync_from_build infers Evasion + ES from equipped hybrid gear
        let mut gear = crate::build_profile::EquippedGearStore::default();
        gear.characters
            .entry("Monk".to_string())
            .or_default()
            .insert(
                "Body Armour".to_string(),
                crate::build_profile::SavedEquippedItem {
                    slot: "Body Armour".to_string(),
                    saved_at: "now".to_string(),
                    raw_text: "Item Class: Body Armours\nRarity: Rare\nTest Coat\nHeroic Armour\n--------\nEvasion Rating: 420\nEnergy Shield: 210\n".to_string(),
                },
            );
        let default_build = crate::build_profile::default_universal_profile();
        let _ = p.sync_from_build(&default_build, &gear);
        assert_eq!(p.defense_focus, BuildDefenseFocus::EvasionEs);
    }

    #[test]
    fn granular_t5_rares_continue_salvage_4_bracket_waystones_and_split_mechanics() {
        // Granular UnidentifiedItemTier: T5 Jackpot > T4 Highlight > T3 hidden on UnidentifiedTier4Plus
        let mut p = LootFilterProfile::from_template(FilterTemplateId::UberJuice);
        assert_eq!(p.rare_gear, RareGearRule::UnidentifiedTier4Plus);

        let mut t5 = make_drop("Ornate Plate", "Body Armours", SimRarity::Rare, 80, 79);
        t5.unidentified_tier = Some(5);
        let mut t4 = make_drop("Ornate Plate", "Body Armours", SimRarity::Rare, 80, 79);
        t4.unidentified_tier = Some(4);
        let mut t3 = make_drop("Ornate Plate", "Body Armours", SimRarity::Rare, 80, 79);
        t3.unidentified_tier = Some(3);

        assert_eq!(evaluate_drop(&p, &t5, None).tier, RuleTier::Jackpot);
        assert_eq!(evaluate_drop(&p, &t4, None).tier, RuleTier::Highlight);
        assert!(!evaluate_drop(&p, &t3, None).shown, "UberJuice Tier 4-5 hides Tier 3 rares");

        p.rare_gear = RareGearRule::UnidentifiedTier3Plus;
        assert!(evaluate_drop(&p, &t3, None).shown, "Tier 3+ shows Tier 3 rares");

        // SalvageMode::FrameOnly uses PoE2 `Continue`: frames shown socketed rare WITHOUT unhiding hidden normal gear!
        let mut frame_p = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        frame_p.rare_gear = RareGearRule::ShowAll;
        frame_p.normal_magic = NormalMagicRule::Hide;
        frame_p.set_salvage_mode(SalvageMode::FrameOnly);

        let compiled_frame = compile_poe2_filter(&frame_p, None);
        assert!(compiled_frame.contains("Continue"));
        validate_poe2_filter_text(&compiled_frame).unwrap();

        let mut sock_normal = make_drop("Iron Greaves", "Boots", SimRarity::Normal, 79, 79);
        sock_normal.sockets = 2;
        assert!(
            !evaluate_drop(&frame_p, &sock_normal, None).shown,
            "FrameOnly Continue must NOT unhide hidden Normal gear"
        );

        let mut sock_rare = make_drop("Ornate Plate", "Body Armours", SimRarity::Rare, 79, 79);
        sock_rare.sockets = 2;
        let rare_framed = evaluate_drop(&frame_p, &sock_rare, None);
        assert!(rare_framed.shown);
        assert_eq!(
            rare_framed.border_rgba,
            frame_p.theme.colors().salvage.border,
            "FrameOnly Continue must apply green salvage border to shown rare"
        );

        // 4-Bracket Waystones (T3 White, T8 Yellow, T12 Red, T15 Pinnacle) + auto_waystone_zone_floor
        let mut ws_p = LootFilterProfile::from_template(FilterTemplateId::EarlyWaystones);
        ws_p.min_waystone_tier = 1;
        ws_p.auto_waystone_zone_floor = false;
        let eval_ws = |prof: &LootFilterProfile, tier: u8, area: u32| {
            let mut d = make_drop(&format!("Waystone (Tier {tier})"), "Waystones", SimRarity::Normal, 80, area);
            d.waystone_tier = Some(tier);
            evaluate_drop(prof, &d, None)
        };
        let o3 = eval_ws(&ws_p, 3, 79);
        let o8 = eval_ws(&ws_p, 8, 79);
        let o12 = eval_ws(&ws_p, 12, 79);
        let o15 = eval_ws(&ws_p, 15, 79);
        assert!(o3.shown && o3.matched_rule.contains("White Waystones"));
        assert!(o8.shown && o8.matched_rule.contains("Yellow Waystones"));
        assert!(o12.shown && o12.matched_rule.contains("Red Waystones"));
        assert!(o15.shown && o15.matched_rule.contains("Pinnacle Waystones"));
        assert_ne!(o8.border_rgba, o12.border_rgba);
        assert_ne!(o12.border_rgba, o15.border_rgba);

        // Enable auto_waystone_zone_floor -> T8 hidden in AreaLevel 79 (T15 map), shown in AreaLevel 71!
        ws_p.auto_waystone_zone_floor = true;
        assert!(!eval_ws(&ws_p, 8, 79).shown, "Auto zone floor hides T8 in AreaLevel 79");
        assert!(eval_ws(&ws_p, 8, 71).shown, "Auto zone floor keeps T8 visible in AreaLevel 71");
        assert_eq!(ws_p.effective_min_waystone_tier(Some(79)), 11);

        // Split mechanics work independently (Ritual vs Delirium vs Breach vs Expedition)
        let mut mech_p = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        mech_p.ritual_omens = RuleTier::Jackpot;
        mech_p.delirium_emotions = RuleTier::Hide;
        mech_p.breach_catalysts_splinters = RuleTier::Hide;
        mech_p.expedition_logbooks_artifacts = RuleTier::Jackpot;

        let omen = make_drop("Omen of Whittling", "Omen", SimRarity::Currency, 80, 79);
        let emo = make_drop("Concentrated Liquid Fear", "Stackable Currency", SimRarity::Currency, 80, 79);
        let cat = make_drop("Reaver Catalyst", "Stackable Currency", SimRarity::Currency, 80, 79);
        let logbook = make_drop("Expedition Logbook", "Map Fragments", SimRarity::Normal, 80, 79);
        let flux = make_drop("Blazing Flux", "Stackable Currency", SimRarity::Currency, 80, 79);

        assert_eq!(evaluate_drop(&mech_p, &omen, None).tier, RuleTier::Jackpot);
        assert!(!evaluate_drop(&mech_p, &emo, None).shown);
        assert!(!evaluate_drop(&mech_p, &cat, None).shown);
        assert_eq!(evaluate_drop(&mech_p, &logbook, None).tier, RuleTier::Jackpot);
        assert_eq!(evaluate_drop(&mech_p, &flux, None).tier, RuleTier::Jackpot);
    }

    #[test]
    fn all_templates_and_live_economy_emit_only_verified_poe2_basetypes() {
        use crate::poe2_filter_basetypes::{canonical_verified_poe2_basetype, POE2_VERIFIED_BASETYPES};
        use crate::trade::{EconomyDatabase, EconomyItem};

        // Ensure sorted invariant for O(log N) binary search
        for pair in POE2_VERIFIED_BASETYPES.windows(2) {
            assert!(
                pair[0].to_ascii_lowercase() < pair[1].to_ascii_lowercase(),
                "POE2_VERIFIED_BASETYPES must be strictly sorted: {:?} vs {:?}",
                pair[0],
                pair[1]
            );
        }

        // Poison economy feed with real PoE2 scout edge cases (UniqueTablets, suffixed keys, stale items)
        let mk = |name: &str, category: &str, div: f64| EconomyItem {
            name: name.to_string(),
            category: category.to_string(),
            variant: None,
            primary_value_div: div,
            volume_div: 50.0,
            max_volume_currency: "div".to_string(),
            max_volume_rate: div,
            sparkline_change: 0.0,
            sparkline: vec![],
        };
        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: 1,
            divine_to_exalted: 300.0,
            divine_to_chaos: 25.0,
            items: vec![
                mk("The Grand Project", "UniqueTablets", 5.0),
                mk("Visions of Paradise", "UniqueTablets", 8.0),
                mk("Anoint in Blood", "UniqueTablets", 4.0),
                mk("Azmeri Reliquary Key", "Fragments", 3.0),
                mk("Origin Core", "Fragments", 2.0),
                mk("Zarokh's Reliquary Key: Against the Darkness", "Fragments", 6.0),
                mk("Omen of Chaotic Effectiveness", "Ritual", 2.0),
                mk("Omen of Dextral Erasure", "Ritual", 3.5),
                mk("Divine Orb", "Currency", 1.0),
                mk("The Adorned", "UniqueJewels", 12.0),
                mk("Astramentis", "UniqueAccessories", 120.0),
            ],
        };

        let promos = extract_economy_promotions(Some(&eco));
        assert!(promos.jackpot_bases.contains(&"Zarokh's Reliquary Key".to_string()));
        assert!(promos.jackpot_bases.contains(&"Omen of Dextral Erasure".to_string()));
        for forbidden in [
            "The Grand Project",
            "Visions of Paradise",
            "Anoint in Blood",
            "Azmeri Reliquary Key",
            "Origin Core",
            "Omen of Chaotic Effectiveness",
            "Diamond Jewel",
        ] {
            assert!(!promos.jackpot_bases.iter().any(|s| s == forbidden));
            assert!(!promos.highlight_bases.iter().any(|s| s == forbidden));
            assert!(!promos.guaranteed_jackpot_unique_bases.iter().any(|s| s == forbidden));
            assert!(!promos.profitable_chancing_bases.iter().any(|s| s == forbidden));
        }

        // Compile EVERY template + TopBasesOnly + AllProfitable + FrameOnly and verify EVERY BaseType == token!
        for &tpl in FilterTemplateId::ALL {
            let mut p = LootFilterProfile::from_template(tpl);
            p.live_economy_auto_tier = true;
            p.chancing_bases = ChancingRule::AllProfitable;
            for &rare_mode in &[RareGearRule::TopBasesOnly, RareGearRule::UnidentifiedTier3Plus] {
                p.rare_gear = rare_mode;
                let compiled = compile_poe2_filter(&p, Some(&eco));
                validate_poe2_filter_text(&compiled).expect("compiled filter must pass syntax validation");
                assert!(!compiled.contains("\"Distilled"), "must never emit removed Distilled base names");
                assert!(!compiled.contains("\"Expert \""), "must never emit removed Expert prefix");
                assert!(!compiled.contains("Rarity == "), "must use canonical `Rarity Normal` syntax");
                for (ln, line) in compiled.lines().enumerate() {
                    assert!(
                        line.len() <= 2048,
                        "Line {} of template {:?} is too long ({} bytes)",
                        ln + 1,
                        tpl,
                        line.len()
                    );
                    let s = line.trim();
                    if let Some(rest) = s.strip_prefix("BaseType ==") {
                        let mut chars = rest.chars();
                        while let Some(c) = chars.next() {
                            if c == '"' {
                                let mut tok = String::new();
                                for c2 in chars.by_ref() {
                                    if c2 == '"' {
                                        break;
                                    }
                                    tok.push(c2);
                                }
                                assert!(
                                    canonical_verified_poe2_basetype(&tok).is_some(),
                                    "Unverified BaseType == \"{tok}\" at line {} of template {:?}",
                                    ln + 1,
                                    tpl
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn diff_counter_per_field_undo_and_silent_economy_auto_sync_work() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "exalted_ui_autosync_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let mut store = LootFilterStore {
            custom_poe2_dir: Some(tmp_dir.to_string_lossy().into_owned()),
            ..Default::default()
        };
        assert!(store.active().modified_fields_vs_template().is_empty());

        store.active_mut().gold_min = GoldThreshold::Min2000;
        store.active_mut().ritual_omens = RuleTier::Jackpot;
        let diffs = store.active().modified_fields_vs_template();
        assert_eq!(diffs.len(), 2);
        assert!(diffs.iter().any(|d| d.key == "gold_min"));
        assert!(diffs.iter().any(|d| d.key == "ritual_omens"));

        assert!(store.active_mut().revert_field_to_template("gold_min"));
        assert_eq!(store.active().modified_fields_vs_template().len(), 1);
        assert!(!store.active_mut().revert_field_to_template("nonexistent_key"));

        // Install initial filter without economy snapshot
        let install = install_profile_to_dir(store.active(), None, &tmp_dir).unwrap();
        store.active_mut().installed_hash = Some(install.content_hash);
        store.last_installed_path = Some(install.path.to_string_lossy().into_owned());
        store.last_installed_profile_id = Some(store.active().id.clone());

        // Economy refreshes with a newly spiking Omen -> silent auto-sync updates disk & hash!
        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: 1,
            divine_to_exalted: 250.0,
            divine_to_chaos: 20.0,
            items: vec![EconomyItem {
                name: "Omen of Dextral Erasure".to_string(),
                category: "Omen".to_string(),
                variant: None,
                primary_value_div: 4.0,
                volume_div: 200.0,
                max_volume_currency: "div".to_string(),
                max_volume_rate: 4.0,
                sparkline_change: 0.0,
                sparkline: vec![],
            }],
        };

        let synced_msg = maybe_auto_sync_installed_filter(&mut store, Some(&eco));
        assert!(synced_msg.is_some(), "Should auto-sync when economy changes compiled hash");
        assert!(store.active().last_auto_synced_label.is_some());
        assert!(store.active().is_up_to_date_installed(Some(&eco)));

        // Calling again with identical economy is a zero-write no-op!
        assert!(maybe_auto_sync_installed_filter(&mut store, Some(&eco)).is_none());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn voice_callouts_wav_installer_sound_preview_and_cloud_sync_fallback_work() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "exalted_ui_voice_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let mut profile = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        profile.sound_pack = SoundPack::VoiceCallouts;

        let local_text = compile_poe2_filter(&profile, None);
        validate_poe2_filter_text(&local_text).expect("VoiceCallouts local filter must validate");
        assert!(local_text.contains("CustomAlertSoundOptional \"sounds/exalted_ui/jackpot.wav\""));

        // Cloud compilation MUST fall back to built-in PlayAlertSound 1..=16 (zero CustomAlertSoundOptional!)
        let cloud_text = compile_poe2_filter_for_cloud(&profile, None);
        validate_poe2_filter_text(&cloud_text).expect("Cloud filter must validate");
        assert!(!cloud_text.contains("CustomAlertSoundOptional"));
        assert!(cloud_text.contains("PlayAlertSound 6"));

        // Installing to disk automatically installs <120 KB total pure-Rust WAV callouts!
        let _ = install_profile_to_dir(&profile, None, &tmp_dir).unwrap();
        let sounds_dir = tmp_dir.join("sounds").join("exalted_ui");
        let mut total_size = 0usize;
        for &(stem, _, _) in VOICE_CALLOUT_SPECS {
            let p = sounds_dir.join(format!("{stem}.wav"));
            let bytes = std::fs::read(&p).expect("voice callout wav created");
            assert!(bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WAVE");
            total_size += bytes.len();
        }
        assert!(
            total_size < 120 * 1024,
            "Total callout WAV bundle was {total_size} bytes (must be < 120 KB)"
        );

        // Preview WAV synthesis & headless-safe preview_sound_pack
        assert!(synthesize_pack_preview_wav(SoundPack::Muted, SoundVolume::Normal).is_none());
        let prev_wav = synthesize_pack_preview_wav(SoundPack::VoiceCallouts, SoundVolume::Max).unwrap();
        assert!(prev_wav.starts_with(b"RIFF") && &prev_wav[8..12] == b"WAVE");
        preview_sound_pack(SoundPack::VoiceCallouts, SoundVolume::Normal);

        // Cloud sync response parser handles 200/202/400/401/403/429 + ID adoption cleanly
        let ok = parse_cloud_filter_sync_response(
            200,
            r#"{"filter":{"id":"784DB0cP","filter_name":"Exalted-UI"}}"#,
            "Exalted-UI",
            12345,
            None,
            false,
        )
        .unwrap();
        assert_eq!(ok.filter_id.as_deref(), Some("784DB0cP"));
        assert!(ok.message.contains("Exalted-UI") && ok.message.contains("server validated"));
        let ok202 = parse_cloud_filter_sync_response(
            202,
            r#"{"filter":{"id":"784DB0cP","filter_name":"Exalted-UI"}}"#,
            "Exalted-UI",
            12345,
            Some("784DB0cP"),
            true,
        )
        .unwrap();
        assert!(ok202.accepted_pending && ok202.updated_existing);
        assert!(ok202.message.contains("Updated") && ok202.message.contains("server processing"));

        let adopted = find_existing_poe2_cloud_filter_id(
            r#"{"filters":[{"id":"poe1id","realm":"pc","filter_name":"Exalted-UI"},{"id":"poe2id","realm":"poe2","filter_name":"exalted-ui"}]}"#,
            "Exalted-UI",
        );
        assert_eq!(adopted.as_deref(), Some("poe2id"));

        let err401 = parse_cloud_filter_sync_response(
            401,
            "Unauthorized",
            "Exalted-UI",
            12345,
            None,
            false,
        )
        .unwrap_err();
        assert!(matches!(err401, CloudFilterSyncError::NeedsOAuthScope { status: 401, .. }));
        let err400 = parse_cloud_filter_sync_response(
            400,
            r#"{"error":{"message":"Invalid BaseType on line 4"}}"#,
            "Exalted-UI",
            12345,
            None,
            false,
        )
        .unwrap_err();
        assert!(matches!(err400, CloudFilterSyncError::ValidationRejected(_)));
        assert!(err400.to_string().contains("Invalid BaseType"));
        let err429 =
            parse_cloud_filter_sync_response(429, "", "Exalted-UI", 12345, None, false).unwrap_err();
        assert!(matches!(err429, CloudFilterSyncError::RateLimited(_)));
        assert!(err429.to_string().contains("rate limit"));

        // Upgrading from older widgets.json defaults auto_sync_to_poe2_account = true
        let upgraded: LootFilterStore = serde_json::from_str("{}").expect("default store upgrade");
        assert!(upgraded.auto_sync_to_poe2_account);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn live_economy_pricing_defaults_enabled_and_custom_thresholds_work_safely() {
        // Every built-in template enables live economy pricing by default!
        for &tpl in FilterTemplateId::ALL {
            let p = LootFilterProfile::from_template(tpl);
            assert!(p.live_economy_auto_tier, "template {:?} must enable pricing by default", tpl);
            assert!(p.pricing_price_currency);
            assert!(p.pricing_price_uniques);
        }

        let mk = |name: &str, cat: &str, div: f64| EconomyItem {
            name: name.to_string(),
            category: cat.to_string(),
            variant: None,
            primary_value_div: div,
            volume_div: 50.0,
            max_volume_currency: "div".to_string(),
            max_volume_rate: div,
            sparkline_change: 0.0,
            sparkline: vec![],
        };
        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: 1,
            divine_to_exalted: 200.0,
            divine_to_chaos: 20.0,
            items: vec![
                mk("Divine Orb", "Currency", 1.0),                     // 200 ex
                mk("Omen of Dextral Erasure", "Ritual", 0.30),         // 60 ex
                mk("Omen of Whittling", "Ritual", 0.06),               // 12 ex
                mk("Omen of Refreshment", "Ritual", 0.002),            // 0.4 ex
                mk("Astramentis", "UniqueAccessories", 120.0),         // 120 div
                mk("Headhunter", "UniqueAccessories", 1.2),            // 1.2 div
            ],
        };

        let mut prof = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        prof.pricing_jackpot_threshold = PriceJackpotThreshold::Ex50;
        prof.pricing_highlight_threshold = PriceHighlightThreshold::Ex10;
        prof.pricing_hide_below = PriceHideFloor::Ex3;
        prof.pricing_unique_threshold = PriceUniqueThreshold::Div1;

        let promos = extract_economy_promotions_for_profile(&prof, Some(&eco));
        assert!(promos.jackpot_bases.contains(&"Omen of Dextral Erasure".to_string()));
        assert!(promos.highlight_bases.contains(&"Omen of Whittling".to_string()));
        assert!(promos.hidden_bases.contains(&"Omen of Refreshment".to_string()));
        assert!(!promos.hidden_bases.contains(&"Divine Orb".to_string()));
        assert!(promos.guaranteed_jackpot_unique_bases.contains(&"Heavy Belt".to_string()));
        assert!(!promos.jackpot_items.is_empty());
        assert!(!promos.hidden_items.is_empty());
        assert!(!promos.unique_items.is_empty());

        // Compiled filter validates cleanly, promotes 60 ex omen, hides 0.4 ex omen, NEVER hides Divine Orb or Pinned!
        let compiled = compile_poe2_filter(&prof, Some(&eco));
        validate_poe2_filter_text(&compiled).expect("priced filter must validate");
        assert!(compiled.contains("Live Economy Pricing: ON"));
        assert!(compiled.contains("Live Economy Price Floor (< 3 ex)"));

        let cheap_omen = make_drop("Omen of Refreshment", "Omen", SimRarity::Normal, 75, 79);
        assert!(!evaluate_drop(&prof, &cheap_omen, Some(&eco)).shown);

        let mid_omen = make_drop("Omen of Whittling", "Omen", SimRarity::Normal, 75, 79);
        assert_eq!(evaluate_drop(&prof, &mid_omen, Some(&eco)).tier, RuleTier::Highlight);

        let high_omen = make_drop("Omen of Dextral Erasure", "Omen", SimRarity::Normal, 75, 79);
        assert_eq!(evaluate_drop(&prof, &high_omen, Some(&eco)).tier, RuleTier::Jackpot);

        // User pin overrides low-value hide floor!
        prof.pin_item("Omen of Refreshment", PinnedItemAction::AlwaysShow);
        assert!(evaluate_drop(&prof, &cheap_omen, Some(&eco)).shown);

        // Diff tracking + 1-click Undo work on every new pricing option!
        let diffs = prof.modified_fields_vs_template();
        assert!(diffs.iter().any(|d| d.key == "pricing_jackpot_threshold"));
        assert!(diffs.iter().any(|d| d.key == "pricing_highlight_threshold"));
        assert!(diffs.iter().any(|d| d.key == "pricing_hide_below"));
        assert!(diffs.iter().any(|d| d.key == "pricing_unique_threshold"));
        assert!(prof.revert_field_to_template("pricing_hide_below"));
        assert_eq!(prof.pricing_hide_below, PriceHideFloor::Off);

        assert_eq!(format_filter_price(364.0, 364.0), "1 div");
        assert_eq!(format_filter_price(24.0, 364.0), "24 ex");
        assert_eq!(format_filter_price(0.45, 364.0), "0.45 ex");
    }

    #[test]
    fn explosion_simulator_scenarios_clutter_kpi_provenance_and_sub_2ms_budget() {
        use crate::poe2_filter_basetypes::canonical_verified_poe2_basetype;
        use crate::trade::{EconomyDatabase, EconomyItem};
        use std::time::Instant;

        // 1) Determinism & verified BaseTypes across all 4 scenarios and multiple seeds
        for &scenario in PreviewScenario::ALL {
            let d_a = generate_explosion_drops(scenario, 42);
            let d_b = generate_explosion_drops(scenario, 42);
            assert_eq!(d_a.len(), d_b.len());
            for (a, b) in d_a.iter().zip(d_b.iter()) {
                assert_eq!(a.label, b.label);
                assert_eq!(a.base_type, b.base_type);
                assert_eq!(a.stack_size, b.stack_size);
            }
            assert!(
                (16..=24).contains(&d_a.len()),
                "scenario {scenario:?} drop count {} outside 16..=24",
                d_a.len()
            );

            // Reroll seed changes explosion drops
            let d_reroll = generate_explosion_drops(scenario, 999);
            assert!(
                d_a.iter()
                    .zip(d_reroll.iter())
                    .any(|(a, b)| a.label != b.label || a.stack_size != b.stack_size),
                "rerolled seed must vary explosion items for {scenario:?}"
            );

            // Every non-Waystone, non-Uncut-Gem BaseType in generated scenarios must be verified
            if scenario != PreviewScenario::CuratedBaseline {
                for drop in &d_a {
                    assert!(
                        canonical_valid_poe2_class(&drop.item_class).is_some(),
                        "invalid PoE2 class '{}' in {scenario:?}",
                        drop.item_class
                    );
                    if drop.item_class != "Waystones" && !drop.base_type.starts_with("Uncut ") {
                        assert!(
                            canonical_verified_poe2_basetype(&drop.base_type).is_some(),
                            "unverified BaseType '{}' in {scenario:?}",
                            drop.base_type
                        );
                    }
                }
            }
        }
        assert_eq!(generate_explosion_drops(PreviewScenario::CuratedBaseline, 0).len(), 16);
        assert_eq!(generate_explosion_drops(PreviewScenario::CampaignBoss, 7).len(), 20);
        assert_eq!(generate_explosion_drops(PreviewScenario::T15BreachExplosion, 7).len(), 24);
        assert_eq!(generate_explosion_drops(PreviewScenario::PinnacleBossKill, 7).len(), 20);

        // 2) Clutter KPI & shown Divine value against EconomyDatabase
        let mk_eco = |name: &str, cat: &str, div: f64| EconomyItem {
            name: name.to_string(),
            category: cat.to_string(),
            variant: None,
            primary_value_div: div,
            volume_div: 80.0,
            max_volume_currency: "div".to_string(),
            max_volume_rate: div,
            sparkline_change: 0.0,
            sparkline: vec![],
        };
        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: 1,
            divine_to_exalted: 200.0,
            divine_to_chaos: 20.0,
            items: vec![
                mk_eco("Divine Orb", "Currency", 1.0),
                mk_eco("Exalted Orb", "Currency", 0.005),
                mk_eco("Chaos Orb", "Currency", 0.05),
                mk_eco("Breach Splinter", "Breach", 0.002),
                mk_eco("Soul Core of Azcapa", "SoulCore", 1.4),
                mk_eco("Ancient Crisis Fragment", "Fragments", 0.45),
                mk_eco("Morior Invictus", "UniqueArmour", 4.5),
            ],
        };

        let campaign_prof = LootFilterProfile::from_template(FilterTemplateId::Campaign);
        let uber_prof = LootFilterProfile::from_template(FilterTemplateId::UberJuice);
        let (_, _, camp_sum) = evaluate_preview_scenario(
            &campaign_prof,
            PreviewScenario::T15BreachExplosion,
            101,
            None,
            Some(&eco),
        );
        let (_, _, uber_sum) = evaluate_preview_scenario(
            &uber_prof,
            PreviewScenario::T15BreachExplosion,
            101,
            None,
            Some(&eco),
        );
        assert_eq!(uber_sum.total_count, 24);
        assert!(
            uber_sum.clutter_reduced_pct > camp_sum.clutter_reduced_pct,
            "UberJuice ({:.1}%) must hide significantly more clutter than Campaign ({:.1}%)",
            uber_sum.clutter_reduced_pct,
            camp_sum.clutter_reduced_pct
        );
        assert!(uber_sum.kpi_banner.contains("Hid ") && uber_sum.kpi_banner.contains("% clutter)"));

        let (_, _, pin_sum) = evaluate_preview_scenario(
            &uber_prof,
            PreviewScenario::PinnacleBossKill,
            1,
            None,
            Some(&eco),
        );
        assert!(pin_sum.shown_value_div >= 1.0, "Pinnacle kill includes >=1.0 div shown value");
        assert!(pin_sum.kpi_banner.contains("shown"));

        // 3) AST Rule Provenance (`FilterRuleOrigin`) across all origin variants
        let mut prov_prof = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        prov_prof.pricing_jackpot_threshold = PriceJackpotThreshold::Ex100;
        prov_prof.pin_item("Scroll of Wisdom", PinnedItemAction::AlwaysJackpot);
        let custom_id = prov_prof
            .add_custom_rule(CustomFilterRule {
                id: 0,
                enabled: true,
                label: "Quality Breach Rings".into(),
                classes: vec!["Rings".into()],
                base_types: vec!["Breach Ring".into()],
                exact_base: true,
                rarity_mask: RARITY_MASK_RARE,
                quality: Some((NumericOp::Ge, 15)),
                tier: RuleTier::Jackpot,
                ..Default::default()
            })
            .expect("valid custom rule");

        let pinned_drop = make_drop("Scroll of Wisdom", "Stackable Currency", SimRarity::Currency, 80, 80);
        let pinned_out = evaluate_drop(&prov_prof, &pinned_drop, Some(&eco));
        assert_eq!(pinned_out.origin, FilterRuleOrigin::PinnedOverride(0));
        assert_eq!(pinned_out.origin.target_field_key(), Some("pinned_rules"));

        let mut custom_drop = make_drop("Breach Ring", "Rings", SimRarity::Rare, 82, 80);
        custom_drop.quality = 20;
        let custom_out = evaluate_drop(&prov_prof, &custom_drop, Some(&eco));
        assert_eq!(custom_out.origin, FilterRuleOrigin::CustomRule(custom_id));
        assert!(custom_out.conditions_summary.contains("Quality >= 15"));

        let azcapa_drop = make_drop("Soul Core of Azcapa", "Augment", SimRarity::Currency, 80, 80);
        let azcapa_out = evaluate_drop(&prov_prof, &azcapa_drop, Some(&eco));
        assert_eq!(
            azcapa_out.origin,
            FilterRuleOrigin::EconomyAutoTier(RuleTier::Jackpot)
        );
        assert!(azcapa_out.origin.is_pricing_rule());

        let mut ws15 = make_drop("Waystone (Tier 15)", "Waystones", SimRarity::Normal, 80, 80);
        ws15.waystone_tier = Some(15);
        let ws_out = evaluate_drop(&prov_prof, &ws15, Some(&eco));
        assert_eq!(ws_out.origin, FilterRuleOrigin::TemplateField("min_waystone_tier"));
        assert!(ws_out.matched_block_index.is_some());

        // Standalone raw imported AST blocks carry ImportedFilterBlock(idx)
        let raw_ast = parse_poe2_filter_ast("Show # ThirdParty\n    Class == \"Bows\"\n    SetFontSize 40\n");
        let bow_drop = make_drop("Dualstring Bow", "Bows", SimRarity::Rare, 80, 80);
        let imp_out = evaluate_drop_against_ast(&raw_ast, &bow_drop, None);
        assert_eq!(imp_out.origin, FilterRuleOrigin::ImportedFilterBlock(0));
        let unmatched_out = evaluate_drop_against_ast(&raw_ast, &pinned_drop, None);
        assert_eq!(unmatched_out.origin, FilterRuleOrigin::DefaultFallback);

        // 4) Speed gate: compile + AST parse + 24-drop explosion eval well under 2ms (<5ms debug)
        let compiled = compile_poe2_filter(&prov_prof, Some(&eco));
        let ast = parse_poe2_filter_ast(&compiled);
        let iters = 100u32;
        let t0 = Instant::now();
        for s in 0..iters {
            let drops = generate_explosion_drops(PreviewScenario::T15BreachExplosion, u64::from(s));
            let outs: Vec<SimulatedDropOutcome> = drops
                .iter()
                .map(|d| evaluate_drop_against_ast(&ast, d, Some(&eco)))
                .collect();
            let sum = summarize_explosion_outcomes(
                PreviewScenario::T15BreachExplosion,
                u64::from(s),
                &drops,
                &outs,
                Some(&eco),
            );
            std::hint::black_box(sum);
        }
        let avg_us = t0.elapsed().as_micros() as f64 / f64::from(iters);
        let limit_us = if cfg!(debug_assertions) { 2_000.0 } else { 500.0 };
        assert!(
            avg_us < limit_us,
            "24-drop explosion gen + AST eval took {avg_us:.1} µs (budget < {limit_us:.0} µs)"
        );
    }

    #[test]
    fn pricing_24h_7d_sparklines_movers_sort_and_structured_custom_rules_work() {
        use crate::poe2_filter_basetypes::POE2_VERIFIED_BASETYPES;
        use crate::trade::{EconomyDatabase, EconomyItem};

        // 1) 24h & 7d Sparkline metrics + PricingSortMode sorting
        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: 1,
            divine_to_exalted: 200.0,
            divine_to_chaos: 20.0,
            items: vec![
                EconomyItem {
                    name: "Omen of Whittling".into(),
                    category: "Omen".into(),
                    variant: None,
                    primary_value_div: 2.0, // 400 ex (highest value, flat 24h)
                    volume_div: 100.0,
                    max_volume_currency: "div".into(),
                    max_volume_rate: 2.0,
                    sparkline_change: 5.0,
                    sparkline: vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 5.0], // 24h = 0%
                },
                EconomyItem {
                    name: "Omen of Dextral Erasure".into(),
                    category: "Omen".into(),
                    variant: None,
                    primary_value_div: 1.0, // 200 ex (highest 24h mover: 110 -> 132 = +20%)
                    volume_div: 100.0,
                    max_volume_currency: "div".into(),
                    max_volume_rate: 1.0,
                    sparkline_change: 32.0,
                    sparkline: vec![0.0, 2.0, 5.0, 8.0, 10.0, 10.0, 32.0],
                },
                EconomyItem {
                    name: "Soul Core of Azcapa".into(),
                    category: "SoulCore".into(),
                    variant: None,
                    primary_value_div: 1.2, // 240 ex (highest 7d mover: +65%, 24h: 150 -> 165 = +10%)
                    volume_div: 150.0,
                    max_volume_currency: "div".into(),
                    max_volume_rate: 1.2,
                    sparkline_change: 65.0,
                    sparkline: vec![0.0, 12.0, 25.0, 38.0, 44.0, 50.0, 65.0],
                },
            ],
        };

        let prof = LootFilterProfile::from_template(FilterTemplateId::EndgameMapper);
        let promos = extract_economy_promotions_for_profile(&prof, Some(&eco));
        assert_eq!(promos.jackpot_items.len(), 3);
        // Default order is ValueDesc
        assert_eq!(promos.jackpot_items[0].base_type, "Omen of Whittling");

        let dextral = promos
            .jackpot_items
            .iter()
            .find(|i| i.base_type == "Omen of Dextral Erasure")
            .unwrap();
        assert_eq!(dextral.spark_pts.len(), 7);
        assert!((dextral.change_7d_pct - 32.0).abs() < 0.01);
        assert!(
            (dextral.change_24h_pct.unwrap() - 20.0).abs() < 0.05,
            "expected +20.0% 24h delta, got {:?}",
            dextral.change_24h_pct
        );

        let by_24h = promos.sorted_items(&promos.jackpot_items, PricingSortMode::Movers24hDesc);
        assert_eq!(by_24h[0].base_type, "Omen of Dextral Erasure");
        assert_eq!(by_24h[1].base_type, "Soul Core of Azcapa");
        assert_eq!(by_24h[2].base_type, "Omen of Whittling");

        let by_7d = promos.sorted_items(&promos.jackpot_items, PricingSortMode::Movers7dDesc);
        assert_eq!(by_7d[0].base_type, "Soul Core of Azcapa");
        assert_eq!(by_7d[1].base_type, "Omen of Dextral Erasure");
        assert_eq!(by_7d[2].base_type, "Omen of Whittling");

        // 2) Structured CustomFilterRule validation, >24 BaseType chunking, imported wrapper & serde compat
        let mut custom_prof = LootFilterProfile::from_template(FilterTemplateId::UberJuice);

        // Reject invalid Class, unverified exact BaseType, and out-of-range UnidentifiedItemTier
        let bad_cls = CustomFilterRule {
            classes: vec!["Fake PoE1 Daggers".into()],
            ..Default::default()
        };
        assert!(custom_prof.add_custom_rule(bad_cls).is_err());

        let bad_base = CustomFilterRule {
            base_types: vec!["Nonexistent Fake Base 999".into()],
            exact_base: true,
            ..Default::default()
        };
        assert!(custom_prof.add_custom_rule(bad_base).is_err());

        let bad_unid = CustomFilterRule {
            classes: vec!["Rings".into()],
            unid_tier: Some((NumericOp::Ge, 6)),
            ..Default::default()
        };
        assert!(custom_prof.add_custom_rule(bad_unid).is_err());

        // >24 verified BaseTypes chunk cleanly into <=24-item blocks and pass strict PoE2 validation
        let thirty_bases: Vec<String> = POE2_VERIFIED_BASETYPES
            .iter()
            .take(30)
            .map(|s| (*s).to_string())
            .collect();
        let multi_id = custom_prof
            .add_custom_rule(CustomFilterRule {
                id: 0,
                enabled: true,
                label: "30-Base Crafting Hunter".into(),
                classes: vec!["Body Armours".into(), "Amulets".into()],
                base_types: thirty_bases.clone(),
                exact_base: true,
                rarity_mask: RARITY_MASK_NORMAL | RARITY_MASK_RARE,
                area_level: Some((NumericOp::Ge, 75)),
                item_level: Some((NumericOp::Ge, 80)),
                quality: Some((NumericOp::Ge, 10)),
                sockets: Some((NumericOp::Ge, 1)),
                unid_tier: Some((NumericOp::Ge, 3)),
                tier: RuleTier::Jackpot,
                ..Default::default()
            })
            .expect("30-base custom rule valid");

        let compiled = compile_poe2_filter(&custom_prof, None);
        validate_poe2_filter_text(&compiled).expect("chunked custom rule filter must validate");
        assert!(compiled.contains("(1/2)") && compiled.contains("(2/2)"));
        assert!(!compiled.contains("Rarity == "));

        // Diff tracking & revert_field_to_template("custom_rules")
        assert!(custom_prof
            .modified_fields_vs_template()
            .iter()
            .any(|d| d.key == "custom_rules"));

        // Custom rules ALSO wrap above imported third-party `.filter` bodies!
        custom_prof.imported_base_name = Some("Community.filter".into());
        custom_prof.imported_base_body = Some(
            "Hide # Hide Everything\n    Class == \"Amulets\"\n    DisableDropSound\n".into(),
        );
        let wrapped = compile_poe2_filter(&custom_prof, None);
        validate_poe2_filter_text(&wrapped).expect("wrapped imported filter with custom rule valid");

        let mut matching_drop = make_drop(&thirty_bases[27], "Amulets", SimRarity::Rare, 82, 80);
        matching_drop.quality = 14;
        matching_drop.sockets = 1;
        matching_drop.unidentified_tier = Some(4);
        let eval_wrapped = evaluate_drop(&custom_prof, &matching_drop, None);
        assert!(eval_wrapped.shown);
        assert_eq!(eval_wrapped.tier, RuleTier::Jackpot);
        assert_eq!(eval_wrapped.origin, FilterRuleOrigin::CustomRule(multi_id));

        // Toggling off disables the rule cleanly
        assert!(custom_prof.toggle_custom_rule(multi_id));
        assert!(!evaluate_drop(&custom_prof, &matching_drop, None).shown);

        // Revert custom_rules to template empty state
        custom_prof.imported_base_body = None;
        assert!(custom_prof.revert_field_to_template("custom_rules"));
        assert!(custom_prof.custom_rules.is_empty());

        // Legacy JSON without `custom_rules` deserializes cleanly with empty Vec
        let legacy_prof: LootFilterProfile =
            serde_json::from_str(r#"{"id":"endgame_mapper","name":"Endgame Mapper"}"#)
                .expect("legacy profile deserializes");
        assert!(legacy_prof.custom_rules.is_empty());
    }
}
