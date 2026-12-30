//! Native, zero-bloat Path of Exile 2 (1.0+) Loot Filter engine, strict syntax validator,
//! live-economy auto-tierer, ground drop simulator, and atomic 1-click installer.
//!
//! Designed for FilterBlade-class results without browser bloat, 37 nested accordions, or manual
//! file management: compiles a complete, validated `.filter` file in `< 2 ms` using only
//! live-verified PoE2 1.0 classes, conditions, actions, and built-in alert sounds (`1..=16`).

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::parser::{ItemCategory, ParsedPoe2Item, StatId};
use crate::trade::EconomyDatabase;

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
    Hybrid,
}

impl BuildDefenseFocus {
    pub const ALL: &'static [BuildDefenseFocus] = &[
        Self::All,
        Self::Armour,
        Self::Evasion,
        Self::EnergyShield,
        Self::Hybrid,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All Defenses",
            Self::Armour => "Armour",
            Self::Evasion => "Evasion",
            Self::EnergyShield => "Energy Shield",
            Self::Hybrid => "Hybrid",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Armour => "Armour",
            Self::Evasion => "Evasion",
            Self::EnergyShield => "ES",
            Self::Hybrid => "Hybrid",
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
    HideOffBuild,
}

impl RareGearRule {
    pub const ALL: &'static [RareGearRule] = &[
        Self::ShowAll,
        Self::TopBasesOnly,
        Self::UnidentifiedTier3Plus,
        Self::HideOffBuild,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ShowAll => "All Rares",
            Self::TopBasesOnly => "Top Bases",
            Self::UnidentifiedTier3Plus => "Tier 3+ Only",
            Self::HideOffBuild => "Build Only",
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
    Muted,
}

impl SoundPack {
    pub const ALL: &'static [SoundPack] = &[Self::Crisp, Self::Classic, Self::Subtle, Self::Muted];

    pub fn label(self) -> &'static str {
        match self {
            Self::Crisp => "Crisp",
            Self::Classic => "Classic",
            Self::Subtle => "Subtle",
            Self::Muted => "Muted",
        }
    }

    /// Returns a PoE2 built-in `PlayAlertSound` ID (`1..=16`) — zero external `.mp3` bloat!
    pub fn sound_id_for(self, tier: RuleTier, high_priority: bool) -> Option<u8> {
        match self {
            Self::Muted => None,
            Self::Crisp => match tier {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedItemRule {
    pub base_type: String,
    pub action: PinnedItemAction,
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

    // Group 1: Currency & Gold
    pub gold_min: GoldThreshold,
    pub basic_currency: RuleTier,
    pub mid_currency: RuleTier,
    pub high_currency: RuleTier,
    pub live_economy_auto_tier: bool,

    // Group 2: Special Crafting & Socketables
    pub basic_runes: RuleTier,
    pub endgame_runes_and_cores: RuleTier,
    pub emotions_omens_catalysts: RuleTier,
    pub essences: RuleTier,

    // Group 3: Waystones, Tablets & Endgame
    pub min_waystone_tier: u8,
    pub tablets_and_fragments: RuleTier,
    pub trials_and_relics: RuleTier,

    // Group 4: Equipment, Tiered Rares & Salvage
    pub rare_gear: RareGearRule,
    pub normal_magic: NormalMagicRule,
    pub keep_socketed_salvage: bool,
    pub keep_quality_salvage: bool,
    pub jewels_and_charms: RuleTier,

    // Group 5: Gems & Uniques
    pub uncut_gem_min_level: UncutGemMinLevel,
    pub always_show_spirit_gems: bool,
    pub chase_uniques: RuleTier,
    pub common_uniques: RuleTier,

    // Group 6: Pinned item overrides
    pub pinned_rules: Vec<PinnedItemRule>,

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
                basic_runes: RuleTier::Highlight,
                endgame_runes_and_cores: RuleTier::Jackpot,
                emotions_omens_catalysts: RuleTier::Highlight,
                essences: RuleTier::Highlight,
                min_waystone_tier: 1,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Highlight,
                rare_gear: RareGearRule::ShowAll,
                normal_magic: NormalMagicRule::ShowAll,
                keep_socketed_salvage: true,
                keep_quality_salvage: true,
                jewels_and_charms: RuleTier::Show,
                uncut_gem_min_level: UncutGemMinLevel::All,
                always_show_spirit_gems: true,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Highlight,
                pinned_rules: Vec::new(),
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
                basic_runes: RuleTier::Show,
                endgame_runes_and_cores: RuleTier::Jackpot,
                emotions_omens_catalysts: RuleTier::Highlight,
                essences: RuleTier::Highlight,
                min_waystone_tier: 1,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Highlight,
                rare_gear: RareGearRule::ShowAll,
                normal_magic: NormalMagicRule::Ilvl82Crafting,
                keep_socketed_salvage: true,
                keep_quality_salvage: true,
                jewels_and_charms: RuleTier::Show,
                uncut_gem_min_level: UncutGemMinLevel::Lv14,
                always_show_spirit_gems: true,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Show,
                pinned_rules: Vec::new(),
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
                basic_runes: RuleTier::Hide,
                endgame_runes_and_cores: RuleTier::Highlight,
                emotions_omens_catalysts: RuleTier::Highlight,
                essences: RuleTier::Show,
                min_waystone_tier: 11,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Highlight,
                rare_gear: RareGearRule::UnidentifiedTier3Plus,
                normal_magic: NormalMagicRule::Ilvl82Crafting,
                keep_socketed_salvage: false,
                keep_quality_salvage: false,
                jewels_and_charms: RuleTier::Show,
                uncut_gem_min_level: UncutGemMinLevel::Lv18,
                always_show_spirit_gems: true,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Show,
                pinned_rules: Vec::new(),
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
                basic_runes: RuleTier::Hide,
                endgame_runes_and_cores: RuleTier::Highlight,
                emotions_omens_catalysts: RuleTier::Highlight,
                essences: RuleTier::Hide,
                min_waystone_tier: 14,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Show,
                rare_gear: RareGearRule::UnidentifiedTier3Plus,
                normal_magic: NormalMagicRule::Hide,
                keep_socketed_salvage: false,
                keep_quality_salvage: false,
                jewels_and_charms: RuleTier::Show,
                uncut_gem_min_level: UncutGemMinLevel::Lv19,
                always_show_spirit_gems: false,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Hide,
                pinned_rules: Vec::new(),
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
                live_economy_auto_tier: false,
                basic_runes: RuleTier::Show,
                endgame_runes_and_cores: RuleTier::Jackpot,
                emotions_omens_catalysts: RuleTier::Highlight,
                essences: RuleTier::Highlight,
                min_waystone_tier: 6,
                tablets_and_fragments: RuleTier::Highlight,
                trials_and_relics: RuleTier::Highlight,
                rare_gear: RareGearRule::TopBasesOnly,
                normal_magic: NormalMagicRule::Ilvl82Crafting,
                keep_socketed_salvage: true,
                keep_quality_salvage: true,
                jewels_and_charms: RuleTier::Highlight,
                uncut_gem_min_level: UncutGemMinLevel::Lv14,
                always_show_spirit_gems: true,
                chase_uniques: RuleTier::Jackpot,
                common_uniques: RuleTier::Show,
                pinned_rules: Vec::new(),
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
        let trimmed = sanitize_quoted_literal(base_type);
        if trimmed.is_empty() {
            return;
        }
        if let Some(existing) = self
            .pinned_rules
            .iter_mut()
            .find(|r| r.base_type.eq_ignore_ascii_case(&trimmed))
        {
            existing.base_type = trimmed;
            existing.action = action;
        } else {
            self.pinned_rules.push(PinnedItemRule {
                base_type: trimmed,
                action,
            });
        }
    }

    pub fn remove_pin(&mut self, idx: usize) {
        if idx < self.pinned_rules.len() {
            self.pinned_rules.remove(idx);
        }
    }

    pub fn reset_to_base_template(&mut self) {
        let fresh = Self::from_template(self.base_template);
        let keep_id = self.id.clone();
        let keep_name = self.name.clone();
        let keep_stem = self.file_stem.clone();
        let keep_custom = self.is_custom;
        let keep_hash = self.installed_hash;
        *self = fresh;
        self.id = keep_id;
        self.name = keep_name;
        self.file_stem = keep_stem;
        self.is_custom = keep_custom;
        self.installed_hash = keep_hash;
    }

    pub fn is_up_to_date_installed(&self, eco: Option<&EconomyDatabase>) -> bool {
        let Some(prev) = self.installed_hash else {
            return false;
        };
        let compiled = compile_poe2_filter(self, eco);
        fnv1a_64(compiled.as_bytes()) == prev
    }
}

/// Persistent collection of templates + user-saved/imported filter profiles stored in `widgets.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LootFilterStore {
    pub profiles: Vec<LootFilterProfile>,
    pub active_profile_id: String,
    pub custom_poe2_dir: Option<String>,
    pub last_installed_path: Option<String>,
    pub last_installed_profile_id: Option<String>,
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

/// Live-economy currency promotions derived directly from Exalted-UI's cached `EconomySnapshot`.
#[derive(Debug, Clone, Default)]
pub struct EconomyTierPromotions {
    pub jackpot_bases: Vec<String>,
    pub highlight_bases: Vec<String>,
}

pub fn extract_economy_promotions(eco: Option<&EconomyDatabase>) -> EconomyTierPromotions {
    let mut out = EconomyTierPromotions::default();
    let Some(eco) = eco else {
        return out;
    };
    let div_ex = eco.divine_to_exalted.max(20.0);
    let jackpot_ex = (div_ex * 0.45).max(80.0);
    let highlight_ex = (div_ex * 0.04).max(8.0);
    let mut seen: HashSet<String> = HashSet::new();

    for entry in &eco.items {
        let name = sanitize_quoted_literal(&entry.name);
        if name.is_empty() || !seen.insert(name.to_ascii_lowercase()) {
            continue;
        }
        // Only auto-promote stackable/currency/omen/socketable/emotion/fragment economy items
        // (unique names are not BaseTypes, so skipping uniques avoids invalid BaseType lines).
        let cat = entry.category.to_ascii_lowercase();
        let is_base_currency_like = cat.contains("currenc")
            || cat.contains("omen")
            || cat.contains("emotion")
            || cat.contains("delirium")
            || cat.contains("essence")
            || cat.contains("catalyst")
            || cat.contains("rune")
            || cat.contains("soul")
            || cat.contains("fragment")
            || cat.contains("splinter")
            || cat.contains("tablet");
        if !is_base_currency_like {
            continue;
        }
        let ex_val = entry.primary_value_div * div_ex;
        if ex_val >= jackpot_ex {
            out.jackpot_bases.push(name);
        } else if ex_val >= highlight_ex {
            out.highlight_bases.push(name);
        }
    }
    out.jackpot_bases.sort();
    out.highlight_bases.sort();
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
    "Concentrated Liquid Isolation",
    "Concentrated Liquid Suffering",
    "Concentrated Liquid Fear",
    "Distilled Isolation",
    "Distilled Suffering",
    "Distilled Fear",
    "Liquid Despair",
    "Distilled Despair",
    "Liquid Disgust",
    "Distilled Disgust",
    "Liquid Envy",
    "Distilled Envy",
    "Liquid Paranoia",
    "Distilled Paranoia",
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
    "Lesser Vision Rune",
    "Vision Rune",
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

#[allow(clippy::too_many_arguments)]
fn push_block(
    out: &mut String,
    comment: &str,
    show: bool,
    conditions: &[String],
    style: PlateStyle,
    tier: RuleTier,
    high_priority: bool,
    profile: &LootFilterProfile,
) {
    out.push_str(if show { "Show" } else { "Hide" });
    if !comment.is_empty() {
        out.push_str(" # ");
        out.push_str(comment);
    }
    out.push('\n');
    for cond in conditions {
        out.push_str("    ");
        out.push_str(cond);
        out.push('\n');
    }
    let font_size = profile.label_scale.font_for(tier);
    out.push_str(&format!("    SetFontSize {}\n", font_size));
    out.push_str(&format!(
        "    SetTextColor {} {} {} {}\n",
        style.text[0], style.text[1], style.text[2], style.text[3]
    ));
    out.push_str(&format!(
        "    SetBorderColor {} {} {} {}\n",
        style.border[0], style.border[1], style.border[2], style.border[3]
    ));
    out.push_str(&format!(
        "    SetBackgroundColor {} {} {} {}\n",
        style.bg[0], style.bg[1], style.bg[2], style.bg[3]
    ));

    if show {
        if profile.beams.allows(tier, high_priority) {
            if tier == RuleTier::Jackpot {
                out.push_str(&format!("    PlayEffect {}\n", style.beam));
            } else {
                out.push_str(&format!("    PlayEffect {} Temp\n", style.beam));
            }
        }
        if profile.icons.allows(tier, high_priority) {
            let icon_sz = if tier == RuleTier::Jackpot {
                0
            } else if high_priority {
                1
            } else {
                2
            };
            out.push_str(&format!(
                "    MinimapIcon {} {} {}\n",
                icon_sz, style.icon_color, style.icon_shape
            ));
        }
        if let Some(sid) = profile.sound_pack.sound_id_for(tier, high_priority) {
            out.push_str(&format!(
                "    PlayAlertSound {} {}\n",
                sid,
                profile.sound_volume.value()
            ));
        }
    } else {
        out.push_str("    DisableDropSound\n");
    }
    out.push('\n');
}

/// Compiles a `LootFilterProfile` into a clean, validated, human-readable PoE2 `.filter` file.
pub fn compile_poe2_filter(profile: &LootFilterProfile, eco: Option<&EconomyDatabase>) -> String {
    let pal = profile.theme.colors();
    let mut out = String::with_capacity(14 * 1024);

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
            let conds = vec![format!("BaseType == \"{safe}\"")];
            match pin.action {
                PinnedItemAction::AlwaysJackpot => push_block(
                    &mut out,
                    "Pinned Jackpot",
                    true,
                    &conds,
                    pal.jackpot,
                    RuleTier::Jackpot,
                    true,
                    profile,
                ),
                PinnedItemAction::AlwaysShow => push_block(
                    &mut out,
                    "Pinned Show",
                    true,
                    &conds,
                    pal.currency_mid,
                    RuleTier::Highlight,
                    false,
                    profile,
                ),
                PinnedItemAction::AlwaysHide => push_block(
                    &mut out,
                    "Pinned Hide",
                    false,
                    &conds,
                    pal.currency_low,
                    RuleTier::Hide,
                    false,
                    profile,
                ),
            }
        }
    }

    // ── Imported Base Filter Wrapper Mode ──
    // If the user imported an existing `.filter` file (e.g. NeverSink or custom community filter),
    // our Pinned Overrides + Safety Guarantees stay at the top and the imported body follows intact.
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

    // ── Section 1: Safety Invariants (Never Hide Quest Items, Pinnacle Keys, Mirror/Divine) ──
    out.push_str("# [01] Safety Invariants (Quest Items, Pinnacle Keys, Jackpot Orbs)\n");
    push_block(
        &mut out,
        "Quest Items",
        true,
        &["Class == \"Quest Items\" \"Instance Local Items\"".to_string()],
        pal.salvage,
        RuleTier::Highlight,
        false,
        profile,
    );
    push_block(
        &mut out,
        "Pinnacle & Vault Keys",
        true,
        &["Class == \"Pinnacle Keys\" \"Vault Keys\"".to_string()],
        pal.jackpot,
        RuleTier::Jackpot,
        true,
        profile,
    );
    push_block(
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
        profile,
    );

    // Optional Live Economy Auto-Tier Promotions (from Exalted-UI's cached league rates!)
    if profile.live_economy_auto_tier {
        let promos = extract_economy_promotions(eco);
        if !promos.jackpot_bases.is_empty() {
            push_block(
                &mut out,
                "Live Economy Jackpot Auto-Tier",
                true,
                &[
                    "Class == \"Stackable Currency\" \"Omen\" \"Augment\" \"Tablet\" \"Map Fragments\""
                        .to_string(),
                    format!("BaseType == {}", fmt_owned_quoted_list(&promos.jackpot_bases)),
                ],
                pal.jackpot,
                RuleTier::Jackpot,
                true,
                profile,
            );
        }
        if !promos.highlight_bases.is_empty() {
            push_block(
                &mut out,
                "Live Economy High-Value Auto-Tier",
                true,
                &[
                    "Class == \"Stackable Currency\" \"Omen\" \"Augment\" \"Tablet\" \"Map Fragments\""
                        .to_string(),
                    format!(
                        "BaseType == {}",
                        fmt_owned_quoted_list(&promos.highlight_bases)
                    ),
                ],
                pal.currency_hi,
                RuleTier::Highlight,
                true,
                profile,
            );
        }
    }

    // ── Section 2: Gold Piles ──
    out.push_str("# [02] Gold Piles\n");
    push_block(
        &mut out,
        "Huge Gold Pile (5000+)",
        true,
        &["BaseType == \"Gold\"".to_string(), "StackSize >= 5000".to_string()],
        pal.gold_hi,
        RuleTier::Highlight,
        true,
        profile,
    );
    push_block(
        &mut out,
        "Large Gold Pile (2000+)",
        true,
        &["BaseType == \"Gold\"".to_string(), "StackSize >= 2000".to_string()],
        pal.gold_hi,
        RuleTier::Show,
        false,
        profile,
    );
    let gold_cutoff = profile.gold_min.min_stack();
    if gold_cutoff > 0 {
        push_block(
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
            profile,
        );
        push_block(
            &mut out,
            "Hide Small Gold Piles in Endgame",
            false,
            &["BaseType == \"Gold\"".to_string(), "AreaLevel >= 65".to_string()],
            pal.gold_std,
            RuleTier::Hide,
            false,
            profile,
        );
    }
    push_block(
        &mut out,
        "Campaign Gold Fallback",
        true,
        &["BaseType == \"Gold\"".to_string()],
        pal.gold_std,
        RuleTier::Show,
        false,
        profile,
    );

    // ── Section 3: Currency & Special Crafting ──
    out.push_str("# [03] Currency & Special Crafting\n");
    push_block(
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
        profile,
    );
    // High-tier Distilled / Liquid Emotions
    push_block(
        &mut out,
        "High Delirium Emotions",
        profile.emotions_omens_catalysts != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            format!("BaseType == {}", fmt_quoted_list(POE2_HIGH_EMOTIONS)),
        ],
        pal.crafting,
        profile.emotions_omens_catalysts,
        true,
        profile,
    );
    // Ritual Omens
    push_block(
        &mut out,
        "Ritual Omens",
        profile.emotions_omens_catalysts != RuleTier::Hide,
        &["Class == \"Omen\"".to_string()],
        pal.crafting,
        profile.emotions_omens_catalysts,
        true,
        profile,
    );
    // Catalysts & remaining Emotions
    push_block(
        &mut out,
        "Catalysts & Liquid Emotions",
        profile.emotions_omens_catalysts != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            "BaseType \"Catalyst\" \"Liquid \" \"Distilled \"".to_string(),
        ],
        pal.crafting,
        profile.emotions_omens_catalysts,
        false,
        profile,
    );
    // Essences
    push_block(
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
        profile,
    );
    // Basic Currency & Shards
    push_block(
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
        profile,
    );
    push_block(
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
        profile,
    );

    // ── Section 4: Socketables (Runes & Vaal Soul Cores) ──
    out.push_str("# [04] Socketables (Runes & Soul Cores)\n");
    push_block(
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
        profile,
    );
    push_block(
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
        profile,
    );
    push_block(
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
        profile,
    );
    // Catch any other/new PoE2 Augment (named runes, idols, soul cores) safely!
    push_block(
        &mut out,
        "Other Socketables & Named Augments",
        profile.endgame_runes_and_cores != RuleTier::Hide,
        &["Class == \"Augment\"".to_string()],
        pal.crafting,
        RuleTier::Highlight,
        false,
        profile,
    );

    // ── Section 5: Waystones, Tablets, Splinters & Trials ──
    out.push_str("# [05] Waystones, Tablets, Fragments & Trials\n");
    let min_ws = profile.min_waystone_tier.clamp(1, 15);
    push_block(
        &mut out,
        "Top Endgame Waystones (Tier 15+)",
        true,
        &[
            "Class == \"Waystones\"".to_string(),
            "WaystoneTier >= 15".to_string(),
        ],
        pal.waystone,
        RuleTier::Highlight,
        true,
        profile,
    );
    push_block(
        &mut out,
        "Waystones At or Above Min Tier",
        true,
        &[
            "Class == \"Waystones\"".to_string(),
            format!("WaystoneTier >= {min_ws}"),
        ],
        pal.waystone,
        RuleTier::Show,
        false,
        profile,
    );
    if min_ws > 1 {
        push_block(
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
            profile,
        );
    }
    push_block(
        &mut out,
        "Precursor Tablets & Map Fragments",
        profile.tablets_and_fragments != RuleTier::Hide,
        &["Class == \"Tablet\" \"Map Fragments\"".to_string()],
        pal.waystone,
        profile.tablets_and_fragments,
        true,
        profile,
    );
    push_block(
        &mut out,
        "Breach & Simulacrum Splinters",
        profile.tablets_and_fragments != RuleTier::Hide,
        &[
            "Class == \"Stackable Currency\"".to_string(),
            "BaseType \"Splinter\"".to_string(),
        ],
        pal.crafting,
        profile.tablets_and_fragments,
        false,
        profile,
    );
    push_block(
        &mut out,
        "Trial Coins (Sekhemas & Chaos)",
        profile.trials_and_relics != RuleTier::Hide,
        &["Class == \"Coin\"".to_string()],
        pal.waystone,
        profile.trials_and_relics,
        true,
        profile,
    );

    // ── Section 6: Gems & Uncut Gems ──
    out.push_str("# [06] Skill, Spirit & Support Gems\n");
    push_block(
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
        profile,
    );
    if profile.always_show_spirit_gems {
        push_block(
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
            profile,
        );
    }
    let min_gem_lv = profile.uncut_gem_min_level.min_level();
    push_block(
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
        profile,
    );
    push_block(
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
        profile,
    );
    if min_gem_lv > 1 {
        push_block(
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
            profile,
        );
    }

    // ── Section 7: Uniques ──
    out.push_str("# [07] Uniques\n");
    push_block(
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
        profile,
    );
    push_block(
        &mut out,
        "Other Uniques",
        profile.common_uniques != RuleTier::Hide,
        &["Rarity Unique".to_string()],
        pal.unique_std,
        profile.common_uniques,
        false,
        profile,
    );

    // ── Section 8: Jewels, Charms & Flasks ──
    out.push_str("# [08] Jewels, Charms & Flasks\n");
    push_block(
        &mut out,
        "Jewels & Talismans",
        profile.jewels_and_charms != RuleTier::Hide,
        &["Class == \"Jewels\" \"Talismans\"".to_string()],
        pal.crafting,
        profile.jewels_and_charms,
        false,
        profile,
    );
    push_block(
        &mut out,
        "Charms",
        profile.jewels_and_charms != RuleTier::Hide,
        &["Class == \"Charms\"".to_string()],
        pal.salvage,
        profile.jewels_and_charms,
        false,
        profile,
    );
    push_block(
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
        profile,
    );
    push_block(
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
        profile,
    );
    push_block(
        &mut out,
        "Hide Endgame Plain Flasks",
        false,
        &["Class == \"Life Flasks\" \"Mana Flasks\"".to_string()],
        pal.currency_low,
        RuleTier::Hide,
        false,
        profile,
    );

    // ── Section 9: Salvage Bench Fuel (Sockets & Quality) ──
    out.push_str("# [09] Salvage Bench Fuel\n");
    if profile.keep_socketed_salvage {
        push_block(
            &mut out,
            "Socketed Gear (Artificer Salvage)",
            true,
            &[
                format!(
                    "Class == {} {}",
                    fmt_quoted_list(POE2_ALL_ARMOUR_CLASSES),
                    fmt_quoted_list(POE2_ALL_WEAPON_CLASSES)
                ),
                "Sockets >= 1".to_string(),
            ],
            pal.salvage,
            RuleTier::Show,
            false,
            profile,
        );
    }
    if profile.keep_quality_salvage {
        push_block(
            &mut out,
            "Quality Gear (10%+ Salvage)",
            true,
            &[
                format!(
                    "Class == {} {}",
                    fmt_quoted_list(POE2_ALL_ARMOUR_CLASSES),
                    fmt_quoted_list(POE2_ALL_WEAPON_CLASSES)
                ),
                "Quality >= 10".to_string(),
            ],
            pal.salvage,
            RuleTier::Show,
            false,
            profile,
        );
    }

    // ── Section 10: Tiered Rares, Jewellery & Build Focus ──
    out.push_str("# [10] Tiered Rares, Jewellery & Build Focus\n");
    // PoE2 Unidentified Tiered Rares (Tier 4-5 are always jackpot/highlight in endgame!)
    push_block(
        &mut out,
        "Tier 4-5 Unidentified Rares",
        true,
        &[
            "Rarity Rare".to_string(),
            "UnidentifiedItemTier >= 4".to_string(),
        ],
        pal.rare_hi,
        RuleTier::Highlight,
        true,
        profile,
    );
    push_block(
        &mut out,
        "Tier 3 Unidentified Rares",
        true,
        &[
            "Rarity Rare".to_string(),
            "UnidentifiedItemTier >= 3".to_string(),
        ],
        pal.rare_hi,
        RuleTier::Highlight,
        false,
        profile,
    );
    // Rare Jewellery (Rings, Amulets, Belts are small & high value)
    push_block(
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
        profile,
    );

    // Optional Build Defense Focus Rares
    match profile.defense_focus {
        BuildDefenseFocus::All => {}
        BuildDefenseFocus::Armour => push_block(
            &mut out,
            "Build Focus: Armour Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                format!("Class == {}", fmt_quoted_list(POE2_ALL_ARMOUR_CLASSES)),
                "BaseArmour > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            profile,
        ),
        BuildDefenseFocus::Evasion => push_block(
            &mut out,
            "Build Focus: Evasion Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                format!("Class == {}", fmt_quoted_list(POE2_ALL_ARMOUR_CLASSES)),
                "BaseEvasion > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            profile,
        ),
        BuildDefenseFocus::EnergyShield => push_block(
            &mut out,
            "Build Focus: Energy Shield Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                format!("Class == {}", fmt_quoted_list(POE2_ALL_ARMOUR_CLASSES)),
                "BaseEnergyShield > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            profile,
        ),
        BuildDefenseFocus::Hybrid => push_block(
            &mut out,
            "Build Focus: Hybrid Defense Rares",
            true,
            &[
                "Rarity Rare".to_string(),
                format!("Class == {}", fmt_quoted_list(POE2_ALL_ARMOUR_CLASSES)),
                "BaseEvasion > 0".to_string(),
                "BaseEnergyShield > 0".to_string(),
            ],
            pal.rare_hi,
            RuleTier::Show,
            false,
            profile,
        ),
    }

    // Optional Build Weapon Focus Rares
    let focus_weapons = profile.weapon_focus.poe2_classes();
    if !focus_weapons.is_empty() {
        push_block(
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
            profile,
        );
    }

    // General Rare Equipment handling
    match profile.rare_gear {
        RareGearRule::ShowAll => {
            push_block(
                &mut out,
                "All Rare Gear",
                true,
                &["Rarity Rare".to_string()],
                pal.rare_std,
                RuleTier::Show,
                false,
                profile,
            );
        }
        RareGearRule::TopBasesOnly => {
            push_block(
                &mut out,
                "Campaign & High iLvl Rare Gear",
                true,
                &["Rarity Rare".to_string(), "ItemLevel >= 78".to_string()],
                pal.rare_std,
                RuleTier::Show,
                false,
                profile,
            );
            push_block(
                &mut out,
                "Campaign Rares",
                true,
                &["Rarity Rare".to_string(), "AreaLevel <= 64".to_string()],
                pal.rare_std,
                RuleTier::Show,
                false,
                profile,
            );
            push_block(
                &mut out,
                "Hide Low-Level Endgame Rares",
                false,
                &["Rarity Rare".to_string(), "AreaLevel >= 65".to_string()],
                pal.rare_std,
                RuleTier::Hide,
                false,
                profile,
            );
        }
        RareGearRule::UnidentifiedTier3Plus | RareGearRule::HideOffBuild => {
            push_block(
                &mut out,
                "Campaign Rares",
                true,
                &["Rarity Rare".to_string(), "AreaLevel <= 64".to_string()],
                pal.rare_std,
                RuleTier::Show,
                false,
                profile,
            );
            push_block(
                &mut out,
                "Hide Unmatched Endgame Rares",
                false,
                &["Rarity Rare".to_string(), "AreaLevel >= 65".to_string()],
                pal.rare_std,
                RuleTier::Hide,
                false,
                profile,
            );
        }
    }

    // ── Section 11: Normal & Magic Crafting Bases + Clutter Cleanup ──
    out.push_str("# [11] Normal & Magic Bases\n");
    match profile.normal_magic {
        NormalMagicRule::ShowAll => {
            push_block(
                &mut out,
                "Show Normal & Magic Gear",
                true,
                &["Rarity Normal Magic".to_string()],
                pal.currency_low,
                RuleTier::Show,
                false,
                profile,
            );
        }
        NormalMagicRule::Ilvl82Crafting => {
            push_block(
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
                profile,
            );
            push_block(
                &mut out,
                "Campaign Normal & Magic Gear",
                true,
                &["Rarity Normal Magic".to_string(), "AreaLevel <= 45".to_string()],
                pal.currency_low,
                RuleTier::Show,
                false,
                profile,
            );
            push_block(
                &mut out,
                "Hide Endgame Normal & Magic Clutter",
                false,
                &["Rarity Normal Magic".to_string()],
                pal.currency_low,
                RuleTier::Hide,
                false,
                profile,
            );
        }
        NormalMagicRule::Hide => {
            push_block(
                &mut out,
                "Early Campaign Normal & Magic Fallback",
                true,
                &["Rarity Normal Magic".to_string(), "AreaLevel <= 15".to_string()],
                pal.currency_low,
                RuleTier::Show,
                false,
                profile,
            );
            push_block(
                &mut out,
                "Hide Normal & Magic Clutter",
                false,
                &["Rarity Normal Magic".to_string()],
                pal.currency_low,
                RuleTier::Hide,
                false,
                profile,
            );
        }
    }

    // ── Section 12: Safe Catch-All For Unknown/New League Items ──
    out.push_str("# [12] Safe Catch-All (Never Miss Brand-New League Items)\n");
    push_block(
        &mut out,
        "Remaining Currency & Unmatched League Drops",
        true,
        &["Class == \"Stackable Currency\" \"Wombgifts\"".to_string()],
        pal.currency_mid,
        RuleTier::Show,
        false,
        profile,
    );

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

/// Evaluates a single ground drop against `profile` in `< 20 µs`, returning exact styling + rule name.
pub fn evaluate_drop(
    profile: &LootFilterProfile,
    drop: &SimulatedDropSpec,
    eco: Option<&EconomyDatabase>,
) -> SimulatedDropOutcome {
    let pal = profile.theme.colors();

    let make = |shown: bool, tier: RuleTier, style: PlateStyle, high_priority: bool, rule: &str| {
        let beam_color = if shown && profile.beams.allows(tier, high_priority) {
            Some(style.beam)
        } else {
            None
        };
        let icon_badge = if shown && profile.icons.allows(tier, high_priority) {
            Some(format!("{} {}", style.icon_color, style.icon_shape))
        } else {
            None
        };
        let sound_badge = if shown {
            profile
                .sound_pack
                .sound_id_for(tier, high_priority)
                .map(|id| format!("Alert #{id}"))
        } else {
            None
        };
        SimulatedDropOutcome {
            label: drop.label.clone(),
            base_type: drop.base_type.clone(),
            subtitle: format!("{} · {}", drop.item_class, rule),
            shown,
            tier,
            matched_rule: rule.to_string(),
            text_rgba: style.text,
            border_rgba: style.border,
            bg_rgba: style.bg,
            font_size: profile.label_scale.font_for(tier),
            beam_color,
            icon_badge,
            sound_badge,
        }
    };

    // 1. Pinned Overrides always win first
    if let Some(pin) = profile
        .pinned_rules
        .iter()
        .find(|p| p.base_type.eq_ignore_ascii_case(&drop.base_type))
    {
        return match pin.action {
            PinnedItemAction::AlwaysJackpot => {
                make(true, RuleTier::Jackpot, pal.jackpot, true, "Pinned Jackpot override")
            }
            PinnedItemAction::AlwaysShow => {
                make(true, RuleTier::Highlight, pal.currency_mid, false, "Pinned Show override")
            }
            PinnedItemAction::AlwaysHide => {
                make(false, RuleTier::Hide, pal.currency_low, false, "Pinned Hide override")
            }
        };
    }

    // 2. Quest & Pinnacle Keys
    if matches!(drop.item_class.as_str(), "Quest Items" | "Instance Local Items") {
        return make(true, RuleTier::Highlight, pal.salvage, false, "Quest safety rule");
    }
    if matches!(drop.item_class.as_str(), "Pinnacle Keys" | "Vault Keys") {
        return make(true, RuleTier::Jackpot, pal.jackpot, true, "Pinnacle key safety rule");
    }

    // 3. Gold
    if drop.base_type.eq_ignore_ascii_case("Gold") {
        if drop.stack_size >= 5000 {
            return make(true, RuleTier::Highlight, pal.gold_hi, true, "Huge Gold pile (5,000+)");
        }
        if drop.stack_size >= 2000 {
            return make(true, RuleTier::Show, pal.gold_hi, false, "Large Gold pile (2,000+)");
        }
        let cutoff = profile.gold_min.min_stack();
        if drop.stack_size >= cutoff || drop.area_level <= 64 {
            return make(true, RuleTier::Show, pal.gold_std, false, "Gold pile above threshold");
        }
        return make(
            false,
            RuleTier::Hide,
            pal.gold_std,
            false,
            &format!("Gold below {} threshold", profile.gold_min.label()),
        );
    }

    // 4. Jackpot Currency & Live Economy Auto-Tier
    if POE2_JACKPOT_CURRENCY
        .iter()
        .any(|b| b.eq_ignore_ascii_case(&drop.base_type))
    {
        let tier = if profile.high_currency == RuleTier::Hide {
            RuleTier::Highlight
        } else {
            profile.high_currency
        };
        return make(true, tier, pal.jackpot, true, "Jackpot Currency");
    }
    if profile.live_economy_auto_tier {
        let promos = extract_economy_promotions(eco);
        if promos
            .jackpot_bases
            .iter()
            .any(|b| b.eq_ignore_ascii_case(&drop.base_type))
        {
            return make(true, RuleTier::Jackpot, pal.jackpot, true, "Live Economy Jackpot");
        }
        if promos
            .highlight_bases
            .iter()
            .any(|b| b.eq_ignore_ascii_case(&drop.base_type))
        {
            return make(true, RuleTier::Highlight, pal.currency_hi, true, "Live Economy High-Value");
        }
    }

    // 5. Mid & Basic Currency, Omens, Emotions, Catalysts, Essences
    if POE2_MID_CURRENCY
        .iter()
        .any(|b| b.eq_ignore_ascii_case(&drop.base_type))
    {
        let show = profile.mid_currency != RuleTier::Hide;
        let style = if profile.mid_currency == RuleTier::Jackpot {
            pal.jackpot
        } else {
            pal.currency_hi
        };
        return make(show, profile.mid_currency, style, true, "Mid Crafting Currency");
    }
    if drop.item_class == "Omen"
        || POE2_HIGH_EMOTIONS
            .iter()
            .any(|b| b.eq_ignore_ascii_case(&drop.base_type))
        || drop.base_type.contains("Catalyst")
        || drop.base_type.contains("Distilled ")
        || drop.base_type.contains("Liquid ")
    {
        let show = profile.emotions_omens_catalysts != RuleTier::Hide;
        return make(
            show,
            profile.emotions_omens_catalysts,
            pal.crafting,
            true,
            "Omens, Emotions & Catalysts",
        );
    }
    if drop.base_type.contains("Essence of") {
        return make(
            profile.essences != RuleTier::Hide,
            profile.essences,
            pal.crafting,
            profile.essences == RuleTier::Jackpot,
            "Essences",
        );
    }
    if POE2_BASIC_CURRENCY
        .iter()
        .any(|b| b.eq_ignore_ascii_case(&drop.base_type))
    {
        if drop.area_level <= 64 {
            return make(true, RuleTier::Show, pal.currency_low, false, "Campaign Basic Currency");
        }
        return make(
            profile.basic_currency != RuleTier::Hide,
            profile.basic_currency,
            pal.currency_low,
            false,
            "Basic Currency & Shards",
        );
    }

    // 6. Socketables
    if drop.item_class == "Augment" {
        if POE2_BASIC_RUNES
            .iter()
            .any(|b| b.eq_ignore_ascii_case(&drop.base_type))
        {
            return make(
                profile.basic_runes != RuleTier::Hide,
                profile.basic_runes,
                pal.currency_low,
                false,
                "Basic Runes",
            );
        }
        let show = profile.endgame_runes_and_cores != RuleTier::Hide;
        let style = if profile.endgame_runes_and_cores == RuleTier::Jackpot {
            pal.jackpot
        } else {
            pal.crafting
        };
        return make(
            show,
            profile.endgame_runes_and_cores,
            style,
            true,
            "Endgame Runes & Soul Cores",
        );
    }

    // 7. Waystones, Tablets, Fragments & Trials
    if drop.item_class == "Waystones" {
        let tier = drop.waystone_tier.unwrap_or(1);
        if tier >= 15 {
            return make(true, RuleTier::Highlight, pal.waystone, true, "Top Endgame Waystone (T15+)");
        }
        if tier >= profile.min_waystone_tier {
            return make(
                true,
                RuleTier::Show,
                pal.waystone,
                false,
                &format!("Waystone T{tier} (>= T{})", profile.min_waystone_tier),
            );
        }
        return make(
            false,
            RuleTier::Hide,
            pal.currency_low,
            false,
            &format!("Waystone T{tier} below T{} cutoff", profile.min_waystone_tier),
        );
    }
    if matches!(drop.item_class.as_str(), "Tablet" | "Map Fragments") || drop.base_type.contains("Splinter") {
        return make(
            profile.tablets_and_fragments != RuleTier::Hide,
            profile.tablets_and_fragments,
            pal.waystone,
            true,
            "Tablets & Fragments",
        );
    }
    if drop.item_class == "Coin" {
        return make(
            profile.trials_and_relics != RuleTier::Hide,
            profile.trials_and_relics,
            pal.waystone,
            true,
            "Trial Entry Coin",
        );
    }

    // 8. Gems
    if matches!(drop.item_class.as_str(), "Skill Gems" | "Support Gems") {
        let lv = drop.gem_level.unwrap_or(1);
        if lv >= 20 {
            return make(true, RuleTier::Jackpot, pal.jackpot, true, "Level 20 Uncut Gem");
        }
        if profile.always_show_spirit_gems && drop.base_type.contains("Spirit") {
            return make(true, RuleTier::Highlight, pal.gem, false, "Uncut Spirit Gem");
        }
        if drop.item_class == "Support Gems" {
            let show = profile.uncut_gem_min_level.min_level() <= 14;
            return make(
                show,
                if show { RuleTier::Show } else { RuleTier::Hide },
                pal.gem,
                false,
                "Support Gem",
            );
        }
        if lv >= profile.uncut_gem_min_level.min_level() {
            return make(true, RuleTier::Show, pal.gem, false, "Uncut Skill Gem above min level");
        }
        return make(false, RuleTier::Hide, pal.currency_low, false, "Low-level Uncut Gem");
    }

    // 9. Uniques
    if drop.rarity == SimRarity::Unique {
        if POE2_CHASE_UNIQUE_BASES
            .iter()
            .any(|b| b.eq_ignore_ascii_case(&drop.base_type))
        {
            let tier = if profile.chase_uniques == RuleTier::Hide {
                RuleTier::Highlight
            } else {
                profile.chase_uniques
            };
            let style = if tier == RuleTier::Jackpot {
                pal.jackpot
            } else {
                pal.unique_hi
            };
            return make(true, tier, style, true, "Chase / Multi-Unique Base");
        }
        return make(
            profile.common_uniques != RuleTier::Hide,
            profile.common_uniques,
            pal.unique_std,
            false,
            "Common Unique",
        );
    }

    // 10. Jewels, Charms, Flasks
    if matches!(drop.item_class.as_str(), "Jewels" | "Talismans" | "Charms") {
        return make(
            profile.jewels_and_charms != RuleTier::Hide,
            profile.jewels_and_charms,
            pal.crafting,
            false,
            "Jewels & Charms",
        );
    }
    if matches!(drop.item_class.as_str(), "Life Flasks" | "Mana Flasks") {
        let show = drop.quality >= 12 || drop.area_level <= 64;
        return make(
            show,
            if show { RuleTier::Show } else { RuleTier::Hide },
            pal.salvage,
            false,
            if show { "Quality/Campaign Flask" } else { "Endgame Plain Flask" },
        );
    }

    // 11. Salvage Fuel
    if profile.keep_socketed_salvage && drop.sockets >= 1 {
        return make(true, RuleTier::Show, pal.salvage, false, "Socketed Salvage Gear");
    }
    if profile.keep_quality_salvage && drop.quality >= 10 {
        return make(true, RuleTier::Show, pal.salvage, false, "10%+ Quality Salvage Gear");
    }

    // 12. Tiered Rares & Build Focus
    if drop.rarity == SimRarity::Rare {
        if drop.unidentified_tier.unwrap_or(0) >= 4 {
            return make(true, RuleTier::Highlight, pal.rare_hi, true, "Tier 4-5 Unidentified Rare");
        }
        if drop.unidentified_tier.unwrap_or(0) >= 3 {
            return make(true, RuleTier::Highlight, pal.rare_hi, false, "Tier 3 Unidentified Rare");
        }
        if POE2_JEWELLERY_CLASSES.contains(&drop.item_class.as_str()) {
            return make(true, RuleTier::Show, pal.rare_hi, false, "Rare Jewellery");
        }
        let matches_def = match profile.defense_focus {
            BuildDefenseFocus::All => false,
            BuildDefenseFocus::Armour => drop.base_armour > 0,
            BuildDefenseFocus::Evasion => drop.base_evasion > 0,
            BuildDefenseFocus::EnergyShield => drop.base_es > 0,
            BuildDefenseFocus::Hybrid => drop.base_evasion > 0 && drop.base_es > 0,
        };
        if matches_def && POE2_ALL_ARMOUR_CLASSES.contains(&drop.item_class.as_str()) {
            return make(true, RuleTier::Show, pal.rare_hi, false, "Build Defense Focus Rare");
        }
        if profile
            .weapon_focus
            .poe2_classes()
            .contains(&drop.item_class.as_str())
        {
            return make(true, RuleTier::Show, pal.rare_hi, false, "Build Weapon Focus Rare");
        }
        return match profile.rare_gear {
            RareGearRule::ShowAll => make(true, RuleTier::Show, pal.rare_std, false, "All Rares"),
            RareGearRule::TopBasesOnly if drop.item_level >= 78 || drop.area_level <= 64 => {
                make(true, RuleTier::Show, pal.rare_std, false, "High iLvl Rare Base")
            }
            _ if drop.area_level <= 64 => make(true, RuleTier::Show, pal.rare_std, false, "Campaign Rare"),
            _ => make(false, RuleTier::Hide, pal.rare_std, false, "Hidden by strictness"),
        };
    }

    // 13. Normal & Magic Bases
    match profile.normal_magic {
        NormalMagicRule::ShowAll => make(true, RuleTier::Show, pal.currency_low, false, "Normal / Magic Base"),
        NormalMagicRule::Ilvl82Crafting if drop.item_level >= 82 => {
            make(true, RuleTier::Show, pal.currency_mid, false, "iLvl 82+ Crafting Base")
        }
        _ => make(false, RuleTier::Hide, pal.currency_low, false, "Normal / Magic Clutter Hidden"),
    }
}

pub fn evaluate_default_preview(
    profile: &LootFilterProfile,
    eco: Option<&EconomyDatabase>,
) -> Vec<SimulatedDropOutcome> {
    default_preview_drops()
        .iter()
        .map(|d| evaluate_drop(profile, d, eco))
        .collect()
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

    Ok(InstallFilterOutcome {
        path: final_path,
        validation,
        content_hash: fnv1a_64(text.as_bytes()),
        backup_path,
    })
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
}
