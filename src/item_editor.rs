use crate::parser::{ParsedPoe2Item, StatId};
use crate::trade::{EconomyDatabase, TradeListing};

/// Reverse-stripped clean base vs. maxed crafted potential (`Q20% + max Iron Runes`) for
/// apples-to-apples comparisons across uncrafted drops and finished Trade2 listings.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedItemPotential {
    pub clean_base_dps: f64,
    pub current_dps: f64,
    pub max_potential_dps: f64,
    pub clean_base_def: f64,
    pub current_def: f64,
    pub max_potential_def: f64,
    pub max_sockets: usize,
    pub has_headroom: bool,
    pub summary_label: String,
}

/// PoE2 maximum standard rune socket count for an item's slot/class:
/// `2` for 2H weapons & Body Armours; `1` for 1H weapons, Helmets, Gloves, Boots, Shields/Foci.
pub fn max_rune_sockets_for_item(
    slot: &str,
    weapon_class: Option<&str>,
    item_class: Option<&str>,
    base_type: Option<&str>,
) -> usize {
    if let Some(wc) = weapon_class {
        let low = wc.to_ascii_lowercase();
        if low.contains("two hand")
            || low == "bow"
            || low == "crossbow"
            || low == "quarterstaff"
            || low == "staff"
            || low == "talisman"
        {
            return 2;
        }
        return 1;
    }
    if let Some(ic) = item_class {
        let low = ic.to_ascii_lowercase();
        if low.contains("two hand")
            || low == "bows"
            || low == "crossbows"
            || low == "quarterstaves"
            || low == "warstaves"
            || low == "staves"
            || low == "body armours"
        {
            return 2;
        }
        if low == "quivers" {
            return 0;
        }
        if low.contains("one hand")
            || matches!(
                low.as_str(),
                "daggers"
                    | "rune daggers"
                    | "claws"
                    | "spears"
                    | "flails"
                    | "wands"
                    | "sceptres"
                    | "helmets"
                    | "gloves"
                    | "boots"
                    | "shields"
                    | "bucklers"
                    | "foci"
            )
        {
            return 1;
        }
    }
    match slot {
        "Body Armour" => 2,
        "Helm" | "Gloves" | "Boots" => 1,
        "Shield / Offhand" => {
            if base_type
                .map(|b| b.to_ascii_lowercase().contains("quiver"))
                .unwrap_or(false)
            {
                0
            } else {
                1
            }
        }
        "Weapon" => {
            let bt = base_type.unwrap_or("").to_ascii_lowercase();
            if bt.contains("greatsword")
                || bt.contains("greataxe")
                || bt.contains("greatmace")
                || bt.contains("maul")
                || bt.contains("bow")
                || bt.contains("crossbow")
                || bt.contains("quarterstaff")
                || bt.contains("staff")
            {
                2
            } else {
                1
            }
        }
        _ => 0,
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct ParsedRuneBonuses {
    weapon_inc_phys_pct: f64,
    weapon_flat_ele_avg: f64,
    armour_inc_def_pct: f64,
}

fn extract_first_number(s: &str) -> Option<f64> {
    let mut started = false;
    let mut buf = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() || (ch == '.' && started && !buf.contains('.')) {
            started = true;
            buf.push(ch);
        } else if started {
            break;
        }
    }
    buf.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn extract_two_numbers_avg(s: &str) -> Option<f64> {
    let mut nums: Vec<f64> = Vec::new();
    let mut buf = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() || (ch == '.' && !buf.is_empty() && !buf.contains('.')) {
            buf.push(ch);
        } else if !buf.is_empty() {
            if let Ok(v) = buf.parse::<f64>() {
                nums.push(v);
            }
            buf.clear();
        }
    }
    if !buf.is_empty() {
        if let Ok(v) = buf.parse::<f64>() {
            nums.push(v);
        }
    }
    match nums.len() {
        0 => None,
        1 => Some(nums[0]),
        _ => Some((nums[0] + nums[1]) / 2.0),
    }
}

fn parse_rune_bonuses<S: AsRef<str>>(rune_lines: &[S]) -> ParsedRuneBonuses {
    let mut out = ParsedRuneBonuses::default();
    for raw in rune_lines {
        let low = raw.as_ref().to_ascii_lowercase();
        if low.contains("increased physical damage") {
            out.weapon_inc_phys_pct += extract_first_number(&low).unwrap_or(20.0);
        } else if low.contains("adds ")
            && (low.contains("fire damage")
                || low.contains("cold damage")
                || low.contains("lightning damage"))
        {
            if let Some(avg) = extract_two_numbers_avg(&low) {
                out.weapon_flat_ele_avg += avg;
            }
        } else if low.contains("increased armour")
            || low.contains("increased evasion")
            || low.contains("increased energy shield")
        {
            out.armour_inc_def_pct += extract_first_number(&low).unwrap_or(20.0);
        }
    }
    out
}

fn defense_kind_tag(ar: f64, ev: f64, es: f64) -> &'static str {
    let has_ar = ar > 0.5;
    let has_ev = ev > 0.5;
    let has_es = es > 0.5;
    match (has_ar, has_ev, has_es) {
        (true, false, false) => "AR",
        (false, true, false) => "EV",
        (false, false, true) => "ES",
        _ => "DEF",
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

#[allow(clippy::too_many_arguments)]
fn build_normalized_potential(
    is_weapon: bool,
    is_armour: bool,
    corrupted: bool,
    quality: u32,
    max_sockets: usize,
    existing_sockets: usize,
    cur_pdps: f64,
    cur_edps: f64,
    cur_cdps: f64,
    cur_total_dps: f64,
    aps: f64,
    total_inc_phys: f64,
    ar: f64,
    ev: f64,
    es: f64,
    rune_bonuses: ParsedRuneBonuses,
) -> Option<NormalizedItemPotential> {
    if max_sockets == 0 {
        return None;
    }
    let cur_q = (quality.min(30)) as f64;
    let q_factor = 1.0 + cur_q / 100.0;
    let target_q = if corrupted { cur_q } else { cur_q.max(20.0) };
    let target_sockets = if corrupted {
        existing_sockets.min(max_sockets)
    } else {
        max_sockets.max(existing_sockets)
    };

    if is_weapon && cur_total_dps > 1.0 {
        let effective_pdps = if cur_pdps > 0.0 {
            cur_pdps
        } else {
            (cur_total_dps - cur_edps - cur_cdps).max(0.0)
        };
        let other_inc_phys = (total_inc_phys - rune_bonuses.weapon_inc_phys_pct).max(0.0);
        let stripped_pdps = if effective_pdps > 0.0 {
            let no_q = effective_pdps / q_factor;
            no_q * (100.0 + other_inc_phys)
                / (100.0 + other_inc_phys + rune_bonuses.weapon_inc_phys_pct).max(100.0)
        } else {
            0.0
        };
        let stripped_edps = (cur_edps - rune_bonuses.weapon_flat_ele_avg * aps.max(0.5)).max(0.0);
        let clean_base_dps = (stripped_pdps + stripped_edps + cur_cdps).max(0.0);

        let proj_iron_pct = (target_sockets as f64) * 20.0;
        let proj_pdps = if stripped_pdps > 0.0 {
            stripped_pdps
                * (1.0 + target_q / 100.0)
                * (100.0 + other_inc_phys + proj_iron_pct)
                / (100.0 + other_inc_phys).max(100.0)
        } else {
            0.0
        };
        let max_potential_dps = (proj_pdps + stripped_edps + cur_cdps).max(cur_total_dps);
        let has_headroom = !corrupted
            && (max_potential_dps - cur_total_dps) >= (cur_total_dps * 0.02).max(4.0);
        let summary_label = if has_headroom {
            format!(
                "{:.0} DPS → {:.0} Potential (Q{:.0} + {}× Iron)",
                cur_total_dps.round(),
                max_potential_dps.round(),
                target_q,
                target_sockets
            )
        } else {
            format!(
                "{:.0} DPS (Base {:.0} · Q{:.0} + {}× Iron)",
                cur_total_dps.round(),
                clean_base_dps.round(),
                cur_q,
                target_sockets
            )
        };
        return Some(NormalizedItemPotential {
            clean_base_dps: round1(clean_base_dps),
            current_dps: round1(cur_total_dps),
            max_potential_dps: round1(max_potential_dps),
            clean_base_def: 0.0,
            current_def: 0.0,
            max_potential_def: 0.0,
            max_sockets,
            has_headroom,
            summary_label,
        });
    }

    let cur_def = ar + ev + es;
    if is_armour && cur_def > 1.0 {
        let stripped_def = (cur_def / q_factor)
            * (100.0 / (100.0 + rune_bonuses.armour_inc_def_pct).max(100.0));
        let proj_iron_pct = (target_sockets as f64) * 20.0;
        let max_potential_def = (stripped_def
            * (1.0 + target_q / 100.0)
            * (1.0 + proj_iron_pct / 100.0))
            .max(cur_def);
        let has_headroom = !corrupted
            && (max_potential_def - cur_def) >= (cur_def * 0.02).max(8.0);
        let tag = defense_kind_tag(ar, ev, es);
        let summary_label = if has_headroom {
            format!(
                "{:.0} {tag} → {:.0} Potential (Q{:.0} + {}× Iron)",
                cur_def.round(),
                max_potential_def.round(),
                target_q,
                target_sockets
            )
        } else {
            format!(
                "{:.0} {tag} (Base {:.0} · Q{:.0} + {}× Iron)",
                cur_def.round(),
                stripped_def.round(),
                cur_q,
                target_sockets
            )
        };
        return Some(NormalizedItemPotential {
            clean_base_dps: 0.0,
            current_dps: 0.0,
            max_potential_dps: 0.0,
            clean_base_def: stripped_def.round(),
            current_def: cur_def.round(),
            max_potential_def: max_potential_def.round(),
            max_sockets,
            has_headroom,
            summary_label,
        });
    }

    None
}

/// Strip existing socketed Iron/Elemental Runes and current quality from a hovered PoE2 item back to
/// clean base stats, then project `Q20% + max Iron Runes` crafted potential.
pub fn compute_normalized_potential(item: &ParsedPoe2Item) -> Option<NormalizedItemPotential> {
    let is_weapon = item.slot == "Weapon";
    let is_armour = matches!(
        item.slot.as_str(),
        "Body Armour" | "Helm" | "Gloves" | "Boots" | "Shield / Offhand"
    );
    if !is_weapon && !is_armour {
        return None;
    }
    let max_sockets = max_rune_sockets_for_item(
        &item.slot,
        item.weapon_class.as_deref(),
        item.item_class.as_deref(),
        item.base_type.as_deref(),
    );
    let rune_bonuses = parse_rune_bonuses(&item.rune_mod_lines);
    let cur_pdps = item.stats.get(&StatId::PhysDps).copied().unwrap_or(0.0);
    let cur_edps = item.stats.get(&StatId::EleDps).copied().unwrap_or(0.0);
    let cur_cdps = item.stats.get(&StatId::ChaosDps).copied().unwrap_or(0.0);
    let cur_total_dps = item
        .stats
        .get(&StatId::TotalDps)
        .copied()
        .unwrap_or(cur_pdps + cur_edps + cur_cdps);
    let aps = item
        .stats
        .get(&StatId::AttacksPerSecond)
        .copied()
        .unwrap_or(1.2);
    let total_inc_phys = item.stats.get(&StatId::IncPhysDmg).copied().unwrap_or(0.0);
    let ar = item.stats.get(&StatId::Armour).copied().unwrap_or(0.0);
    let ev = item.stats.get(&StatId::Evasion).copied().unwrap_or(0.0);
    let es = item.stats.get(&StatId::EnergyShield).copied().unwrap_or(0.0);

    build_normalized_potential(
        is_weapon,
        is_armour,
        item.is_corrupted,
        item.quality.unwrap_or(0),
        max_sockets,
        item.sockets.unwrap_or(0) as usize,
        cur_pdps,
        cur_edps,
        cur_cdps,
        cur_total_dps,
        aps,
        total_inc_phys,
        ar,
        ev,
        es,
        rune_bonuses,
    )
}

/// Strip existing socketed Runes & Quality from a live Trade2 listing back to clean base stats,
/// then project `Q20% + max Iron Runes` crafted potential for apples-to-apples comparisons.
#[allow(dead_code)]
pub fn compute_listing_potential(listing: &TradeListing) -> Option<NormalizedItemPotential> {
    let parsed = listing.to_parsed_item();
    let is_weapon = parsed.slot == "Weapon"
        || listing.dps.is_some_and(|d| d > 1.0)
        || listing.pdps.is_some_and(|d| d > 1.0);
    let is_armour = !is_weapon
        && (matches!(
            parsed.slot.as_str(),
            "Body Armour" | "Helm" | "Gloves" | "Boots" | "Shield / Offhand"
        ) || listing.armour.unwrap_or(0) > 0
            || listing.evasion.unwrap_or(0) > 0
            || listing.energy_shield.unwrap_or(0) > 0);
    if !is_weapon && !is_armour {
        return None;
    }

    let slot_hint = if is_weapon {
        "Weapon"
    } else if matches!(
        parsed.slot.as_str(),
        "Body Armour" | "Helm" | "Gloves" | "Boots" | "Shield / Offhand"
    ) {
        parsed.slot.as_str()
    } else {
        "Body Armour"
    };
    let max_sockets = max_rune_sockets_for_item(
        slot_hint,
        parsed.weapon_class.as_deref(),
        parsed.item_class.as_deref(),
        Some(listing.base_type.as_str()),
    );
    let rune_texts: Vec<&str> = listing.rune_mods.iter().map(|m| m.text.as_str()).collect();
    let rune_bonuses = parse_rune_bonuses(&rune_texts);

    let cur_pdps = listing
        .pdps
        .or_else(|| parsed.stats.get(&StatId::PhysDps).copied())
        .unwrap_or(0.0);
    let cur_edps = listing
        .edps
        .or_else(|| parsed.stats.get(&StatId::EleDps).copied())
        .unwrap_or(0.0);
    let cur_cdps = parsed.stats.get(&StatId::ChaosDps).copied().unwrap_or(0.0);
    let cur_total_dps = listing
        .dps
        .or_else(|| parsed.stats.get(&StatId::TotalDps).copied())
        .unwrap_or(cur_pdps + cur_edps + cur_cdps);
    let aps = parsed
        .stats
        .get(&StatId::AttacksPerSecond)
        .copied()
        .unwrap_or(1.2);
    let total_inc_phys = parsed
        .stats
        .get(&StatId::IncPhysDmg)
        .copied()
        .unwrap_or(0.0);
    let ar = listing
        .armour
        .map(|v| v as f64)
        .or_else(|| parsed.stats.get(&StatId::Armour).copied())
        .unwrap_or(0.0);
    let ev = listing
        .evasion
        .map(|v| v as f64)
        .or_else(|| parsed.stats.get(&StatId::Evasion).copied())
        .unwrap_or(0.0);
    let es = listing
        .energy_shield
        .map(|v| v as f64)
        .or_else(|| parsed.stats.get(&StatId::EnergyShield).copied())
        .unwrap_or(0.0);

    build_normalized_potential(
        is_weapon,
        is_armour,
        listing.corrupted,
        listing.quality.or(parsed.quality).unwrap_or(0),
        max_sockets,
        listing.sockets.or(parsed.sockets).unwrap_or(0) as usize,
        cur_pdps,
        cur_edps,
        cur_cdps,
        cur_total_dps,
        aps,
        total_inc_phys,
        ar,
        ev,
        es,
        rune_bonuses,
    )
}

/// Equipment slot context for PoE2 1.0 slot-specific Greater Runes & Vaal Soul Cores
/// (e.g. *Greater Iron Rune* grants `+30% Spell Damage` on Wands/Staves vs `+18% local Phys` on
/// Martial Weapons; Vaal Soul Cores vary across Helm / Body / Gloves / Boots / Focus).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SocketSlotContext {
    MartialWeapon,
    CasterWeapon,
    Helm,
    BodyArmour,
    Gloves,
    Boots,
    ShieldOrFocus,
}

#[allow(dead_code)]
impl SocketSlotContext {
    pub fn from_item(item: &ParsedPoe2Item) -> Self {
        if item.slot == "Weapon" {
            let wc = item.weapon_class.as_deref().unwrap_or("").to_ascii_lowercase();
            let ic = item.item_class.as_deref().unwrap_or("").to_ascii_lowercase();
            if matches!(wc.as_str(), "wand" | "staff" | "sceptre")
                || matches!(ic.as_str(), "wands" | "staves" | "sceptres")
            {
                Self::CasterWeapon
            } else {
                Self::MartialWeapon
            }
        } else {
            match item.slot.as_str() {
                "Helm" => Self::Helm,
                "Body Armour" => Self::BodyArmour,
                "Gloves" => Self::Gloves,
                "Boots" => Self::Boots,
                "Shield / Offhand" => Self::ShieldOrFocus,
                _ => Self::BodyArmour,
            }
        }
    }

    pub const fn is_weapon(self) -> bool {
        matches!(self, Self::MartialWeapon | Self::CasterWeapon)
    }

    pub const fn is_caster_weapon(self) -> bool {
        matches!(self, Self::CasterWeapon)
    }
}

/// Real Path of Exile 2 1.0 Runes, Greater Runes & Slot-Aware Vaal Soul Cores
/// for Exalted-UI's interactive Augment + Q20% Editor and Craft Advisor!
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AugmentKind {
    Empty,
    IronRune,       // +20% local Physical Damage (weapon) / +20% Armour/EV/ES (armour)
    DesertRune,     // Adds 7-11 Fire Damage (weapon) / +12% Fire Res (armour)
    GlacialRune,    // Adds 6-10 Cold Damage (weapon) / +12% Cold Res (armour)
    StormRune,      // Adds 1-20 Lightning Damage (weapon) / +12% Lightning Res (armour)
    BodyRune,       // 2.5% Life Leech (weapon) / +25 Max Life (armour)
    MindRune,       // 2.5% Mana Leech (weapon) / +25 Max Mana (armour)
    RebirthRune,    // +20 Life on Kill (weapon) / 0.3% Life Regen (armour)
    StoneRune,      // +25% Stun Buildup (weapon) / +40 Stun Threshold (armour)
    SoulCoreTacati, // +15% Chaos Dmg (weapon) / +7% Chaos Res (armour)
    SoulCoreCitaq,  // +30% Ele Dmg w/ Attacks (weapon) / +5% All Ele Res (armour)
    SoulCoreAzcapa, // +15 Spirit (weapon) / +10% Item Rarity (armour)
    // PoE2 1.0 Greater Runes
    GreaterIronRune,
    GreaterDesertRune,
    GreaterGlacialRune,
    GreaterStormRune,
    GreaterBodyRune,
    GreaterMindRune,
    GreaterRebirthRune,
    GreaterStoneRune,
    GreaterVisionRune,
    GreaterInspirationRune,
    // PoE2 1.0 Slot-Specific Vaal Soul Cores
    SoulCoreTopotante,
    SoulCoreQuipolatl,
    SoulCoreZalatl,
    SoulCoreHayoxi,
    SoulCoreAtmohua,
    SoulCoreAtziri,
    SoulCoreJiquani,
    SoulCorePuhuarte,
    SoulCoreTzamoto,
    SoulCoreXopec,
    SoulCoreOpiloti,
    SoulCoreCholotl,
}

#[allow(dead_code)]
impl AugmentKind {
    pub const ALL: &'static [AugmentKind] = &[
        AugmentKind::Empty,
        AugmentKind::IronRune,
        AugmentKind::DesertRune,
        AugmentKind::GlacialRune,
        AugmentKind::StormRune,
        AugmentKind::BodyRune,
        AugmentKind::MindRune,
        AugmentKind::RebirthRune,
        AugmentKind::StoneRune,
        AugmentKind::SoulCoreTacati,
        AugmentKind::SoulCoreCitaq,
        AugmentKind::SoulCoreAzcapa,
        AugmentKind::GreaterIronRune,
        AugmentKind::GreaterDesertRune,
        AugmentKind::GreaterGlacialRune,
        AugmentKind::GreaterStormRune,
        AugmentKind::GreaterBodyRune,
        AugmentKind::GreaterMindRune,
        AugmentKind::GreaterRebirthRune,
        AugmentKind::GreaterStoneRune,
        AugmentKind::GreaterVisionRune,
        AugmentKind::GreaterInspirationRune,
        AugmentKind::SoulCoreTopotante,
        AugmentKind::SoulCoreQuipolatl,
        AugmentKind::SoulCoreZalatl,
        AugmentKind::SoulCoreHayoxi,
        AugmentKind::SoulCoreAtmohua,
        AugmentKind::SoulCoreAtziri,
        AugmentKind::SoulCoreJiquani,
        AugmentKind::SoulCorePuhuarte,
        AugmentKind::SoulCoreTzamoto,
        AugmentKind::SoulCoreXopec,
        AugmentKind::SoulCoreOpiloti,
        AugmentKind::SoulCoreCholotl,
    ];

    pub fn short_label(self) -> &'static str {
        match self {
            AugmentKind::Empty => "Empty",
            AugmentKind::IronRune => "Iron Rune",
            AugmentKind::DesertRune => "Desert Rune",
            AugmentKind::GlacialRune => "Glacial Rune",
            AugmentKind::StormRune => "Storm Rune",
            AugmentKind::BodyRune => "Body Rune",
            AugmentKind::MindRune => "Mind Rune",
            AugmentKind::RebirthRune => "Rebirth Rune",
            AugmentKind::StoneRune => "Stone Rune",
            AugmentKind::SoulCoreTacati => "Tacati Core",
            AugmentKind::SoulCoreCitaq => "Citaqualotl",
            AugmentKind::SoulCoreAzcapa => "Azcapa Core",
            AugmentKind::GreaterIronRune => "Greater Iron Rune",
            AugmentKind::GreaterDesertRune => "Greater Desert Rune",
            AugmentKind::GreaterGlacialRune => "Greater Glacial Rune",
            AugmentKind::GreaterStormRune => "Greater Storm Rune",
            AugmentKind::GreaterBodyRune => "Greater Body Rune",
            AugmentKind::GreaterMindRune => "Greater Mind Rune",
            AugmentKind::GreaterRebirthRune => "Greater Rebirth Rune",
            AugmentKind::GreaterStoneRune => "Greater Stone Rune",
            AugmentKind::GreaterVisionRune => "Greater Vision Rune",
            AugmentKind::GreaterInspirationRune => "Greater Inspiration",
            AugmentKind::SoulCoreTopotante => "Topotante Core",
            AugmentKind::SoulCoreQuipolatl => "Quipolatl Core",
            AugmentKind::SoulCoreZalatl => "Zalatl Core",
            AugmentKind::SoulCoreHayoxi => "Hayoxi Core",
            AugmentKind::SoulCoreAtmohua => "Atmohua Core",
            AugmentKind::SoulCoreAtziri => "Atziri Soul Core",
            AugmentKind::SoulCoreJiquani => "Jiquani Core",
            AugmentKind::SoulCorePuhuarte => "Puhuarte Core",
            AugmentKind::SoulCoreTzamoto => "Tzamoto Core",
            AugmentKind::SoulCoreXopec => "Xopec Core",
            AugmentKind::SoulCoreOpiloti => "Opiloti Core",
            AugmentKind::SoulCoreCholotl => "Cholotl Core",
        }
    }

    /// Official PoE2 Currency Exchange / `EconomyDatabase` name for live pricing.
    pub fn canonical_item_name(self) -> &'static str {
        match self {
            AugmentKind::Empty => "",
            AugmentKind::IronRune => "Iron Rune",
            AugmentKind::DesertRune => "Desert Rune",
            AugmentKind::GlacialRune => "Glacial Rune",
            AugmentKind::StormRune => "Storm Rune",
            AugmentKind::BodyRune => "Body Rune",
            AugmentKind::MindRune => "Mind Rune",
            AugmentKind::RebirthRune => "Rebirth Rune",
            AugmentKind::StoneRune => "Stone Rune",
            AugmentKind::SoulCoreTacati => "Soul Core of Tacati",
            AugmentKind::SoulCoreCitaq => "Soul Core of Citaqualotl",
            AugmentKind::SoulCoreAzcapa => "Soul Core of Azcapa",
            AugmentKind::GreaterIronRune => "Greater Iron Rune",
            AugmentKind::GreaterDesertRune => "Greater Desert Rune",
            AugmentKind::GreaterGlacialRune => "Greater Glacial Rune",
            AugmentKind::GreaterStormRune => "Greater Storm Rune",
            AugmentKind::GreaterBodyRune => "Greater Body Rune",
            AugmentKind::GreaterMindRune => "Greater Mind Rune",
            AugmentKind::GreaterRebirthRune => "Greater Rebirth Rune",
            AugmentKind::GreaterStoneRune => "Greater Stone Rune",
            AugmentKind::GreaterVisionRune => "Greater Vision Rune",
            AugmentKind::GreaterInspirationRune => "Greater Inspiration Rune",
            AugmentKind::SoulCoreTopotante => "Soul Core of Topotante",
            AugmentKind::SoulCoreQuipolatl => "Soul Core of Quipolatl",
            AugmentKind::SoulCoreZalatl => "Soul Core of Zalatl",
            AugmentKind::SoulCoreHayoxi => "Soul Core of Hayoxi",
            AugmentKind::SoulCoreAtmohua => "Soul Core of Atmohua",
            AugmentKind::SoulCoreAtziri => "Soul Core of Atziri",
            AugmentKind::SoulCoreJiquani => "Soul Core of Jiquani",
            AugmentKind::SoulCorePuhuarte => "Soul Core of Puhuarte",
            AugmentKind::SoulCoreTzamoto => "Soul Core of Tzamoto",
            AugmentKind::SoulCoreXopec => "Soul Core of Xopec",
            AugmentKind::SoulCoreOpiloti => "Soul Core of Opiloti",
            AugmentKind::SoulCoreCholotl => "Soul Core of Cholotl",
        }
    }

    pub const fn is_soul_core(self) -> bool {
        matches!(
            self,
            AugmentKind::SoulCoreTacati
                | AugmentKind::SoulCoreCitaq
                | AugmentKind::SoulCoreAzcapa
                | AugmentKind::SoulCoreTopotante
                | AugmentKind::SoulCoreQuipolatl
                | AugmentKind::SoulCoreZalatl
                | AugmentKind::SoulCoreHayoxi
                | AugmentKind::SoulCoreAtmohua
                | AugmentKind::SoulCoreAtziri
                | AugmentKind::SoulCoreJiquani
                | AugmentKind::SoulCorePuhuarte
                | AugmentKind::SoulCoreTzamoto
                | AugmentKind::SoulCoreXopec
                | AugmentKind::SoulCoreOpiloti
                | AugmentKind::SoulCoreCholotl
        )
    }

    pub const fn is_greater_rune(self) -> bool {
        matches!(
            self,
            AugmentKind::GreaterIronRune
                | AugmentKind::GreaterDesertRune
                | AugmentKind::GreaterGlacialRune
                | AugmentKind::GreaterStormRune
                | AugmentKind::GreaterBodyRune
                | AugmentKind::GreaterMindRune
                | AugmentKind::GreaterRebirthRune
                | AugmentKind::GreaterStoneRune
                | AugmentKind::GreaterVisionRune
                | AugmentKind::GreaterInspirationRune
        )
    }

    /// Estimated market value in Exalted Orbs from `EconomyDatabase` (with offline league baseline).
    pub fn estimated_price_ex(self, eco: Option<&EconomyDatabase>) -> f64 {
        if self == AugmentKind::Empty {
            return 0.0;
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
        let cname = self.canonical_item_name();
        if let Some(db) = eco {
            if let Some(hit) = db.find_fixed_identity(cname, None, false) {
                if hit.primary_value_div > 0.0 {
                    return hit.primary_value_div * div_to_ex;
                }
            }
        }
        match self {
            AugmentKind::SoulCoreAtziri => 180.0,
            AugmentKind::SoulCoreAzcapa => 55.0,
            AugmentKind::SoulCoreCitaq => 24.0,
            AugmentKind::SoulCoreZalatl | AugmentKind::SoulCoreJiquani => 28.0,
            AugmentKind::SoulCoreQuipolatl
            | AugmentKind::SoulCorePuhuarte
            | AugmentKind::SoulCoreTzamoto
            | AugmentKind::SoulCoreXopec => 20.0,
            _ if self.is_soul_core() => 15.0,
            _ if self.is_greater_rune() => 3.0,
            _ => 0.5,
        }
    }

    /// Exact PoE2 1.0 slot-aware modifier summary across Martial Weapons, Caster Wands/Staves,
    /// Helmets, Body Armours, Gloves, Boots, and Shields/Foci.
    pub fn effect_summary_for_slot(self, slot: SocketSlotContext) -> &'static str {
        use SocketSlotContext::*;
        match (self, slot) {
            (AugmentKind::Empty, _) => "No socketed rune",
            (AugmentKind::IronRune, CasterWeapon) => "+25% increased Spell Damage",
            (AugmentKind::IronRune, MartialWeapon) => "+20% local Physical Damage",
            (AugmentKind::IronRune, _) => "+20% Armour / Evasion / ES",

            (AugmentKind::GreaterIronRune, CasterWeapon) => "+30% increased Spell Damage",
            (AugmentKind::GreaterIronRune, MartialWeapon) => "+18% local Physical Damage",
            (AugmentKind::GreaterIronRune, _) => "+18% Armour / Evasion / ES",

            (AugmentKind::DesertRune, MartialWeapon | CasterWeapon) => "Adds 7-11 Fire Damage",
            (AugmentKind::DesertRune, _) => "+12% Fire Resistance",
            (AugmentKind::GreaterDesertRune, CasterWeapon) => "Gain 10% Damage as Extra Fire",
            (AugmentKind::GreaterDesertRune, MartialWeapon) => "Adds 13-16 Fire Damage",
            (AugmentKind::GreaterDesertRune, _) => "+14% Fire Resistance",

            (AugmentKind::GlacialRune, MartialWeapon | CasterWeapon) => "Adds 6-10 Cold Damage",
            (AugmentKind::GlacialRune, _) => "+12% Cold Resistance",
            (AugmentKind::GreaterGlacialRune, CasterWeapon) => "Gain 10% Damage as Extra Cold",
            (AugmentKind::GreaterGlacialRune, MartialWeapon) => "Adds 12-15 Cold Damage",
            (AugmentKind::GreaterGlacialRune, _) => "+14% Cold Resistance",

            (AugmentKind::StormRune, MartialWeapon | CasterWeapon) => "Adds 1-20 Lightning Damage",
            (AugmentKind::StormRune, _) => "+12% Lightning Resistance",
            (AugmentKind::GreaterStormRune, CasterWeapon) => "Gain 10% Damage as Extra Lightning",
            (AugmentKind::GreaterStormRune, MartialWeapon) => "Adds 1-30 Lightning Damage",
            (AugmentKind::GreaterStormRune, _) => "+14% Lightning Resistance",

            (AugmentKind::BodyRune, MartialWeapon | CasterWeapon) => "Leeches 2.5% Phys as Life",
            (AugmentKind::BodyRune, _) => "+25 Maximum Life",
            (AugmentKind::GreaterBodyRune, CasterWeapon) => "+30 Maximum Energy Shield",
            (AugmentKind::GreaterBodyRune, MartialWeapon) => "Leeches 3% Phys as Life",
            (AugmentKind::GreaterBodyRune, _) => "+35 Maximum Life",

            (AugmentKind::MindRune, MartialWeapon | CasterWeapon) => "Leeches 2.5% Phys as Mana",
            (AugmentKind::MindRune, _) => "+25 Maximum Mana",
            (AugmentKind::GreaterMindRune, CasterWeapon) => "+40 Maximum Mana",
            (AugmentKind::GreaterMindRune, MartialWeapon) => "Leeches 3% Phys as Mana",
            (AugmentKind::GreaterMindRune, _) => "+35 Maximum Mana",

            (AugmentKind::RebirthRune, MartialWeapon | CasterWeapon) => "+20 Life per Enemy Killed",
            (AugmentKind::RebirthRune, _) => "+0.3% Life Regen/s",
            (AugmentKind::GreaterRebirthRune, CasterWeapon) => "+15% Mana Regeneration Rate",
            (AugmentKind::GreaterRebirthRune, MartialWeapon) => "+30 Life per Enemy Killed",
            (AugmentKind::GreaterRebirthRune, _) => "+0.4% Life Regen/s",

            (AugmentKind::StoneRune, MartialWeapon | CasterWeapon) => "+25% Stun Buildup",
            (AugmentKind::StoneRune, _) => "+40 Stun Threshold",
            (AugmentKind::GreaterStoneRune, CasterWeapon) => "+25% Stun Threshold",
            (AugmentKind::GreaterStoneRune, MartialWeapon) => "+30% Stun Buildup",
            (AugmentKind::GreaterStoneRune, _) => "+60 Stun Threshold",

            (AugmentKind::GreaterVisionRune, CasterWeapon) => "+16% Crit Chance for Spells",
            (AugmentKind::GreaterVisionRune, MartialWeapon) => "+110 Accuracy Rating",
            (AugmentKind::GreaterVisionRune, _) => "+10% Life & Mana Flask Recovery",

            (AugmentKind::GreaterInspirationRune, MartialWeapon | CasterWeapon) => {
                "+16% Mana Regeneration Rate"
            }
            (AugmentKind::GreaterInspirationRune, _) => "+15% Elemental Ailment Threshold",

            // Slot-specific Vaal Soul Cores
            (AugmentKind::SoulCoreTacati, MartialWeapon | CasterWeapon) => "Adds Chaos Dmg / Poison",
            (AugmentKind::SoulCoreTacati, _) => "+7% Chaos Resistance",

            (AugmentKind::SoulCoreCitaq, CasterWeapon) => "+30% Elemental Spell Damage",
            (AugmentKind::SoulCoreCitaq, MartialWeapon) => "+30% Ele Dmg w/ Attacks",
            (AugmentKind::SoulCoreCitaq, _) => "+5% All Elemental Res",

            (AugmentKind::SoulCoreAzcapa, MartialWeapon | CasterWeapon) => "+15 Spirit",
            (AugmentKind::SoulCoreAzcapa, Gloves) => "+10% Gold Found & Item Rarity",
            (AugmentKind::SoulCoreAzcapa, _) => "+10% Item Rarity",

            (AugmentKind::SoulCoreTopotante, MartialWeapon) => "+15% Elemental Penetration",
            (AugmentKind::SoulCoreTopotante, CasterWeapon) => "+25% Elemental Ailment Chance",
            (AugmentKind::SoulCoreTopotante, Boots) => "+25% Elemental Ailment Threshold",
            (AugmentKind::SoulCoreTopotante, _) => "+15% Elemental Ailment Threshold",

            (AugmentKind::SoulCoreQuipolatl, MartialWeapon) => "+5% Local Attack Speed",
            (AugmentKind::SoulCoreQuipolatl, CasterWeapon) => "+6% Cast Speed",
            (AugmentKind::SoulCoreQuipolatl, Gloves) => "+4% Attack & Cast Speed",
            (AugmentKind::SoulCoreQuipolatl, Boots) => "+5% Movement Speed",
            (AugmentKind::SoulCoreQuipolatl, _) => "-10% Slowing Potency on You",

            (AugmentKind::SoulCoreZalatl, MartialWeapon) => "+20 Mana per Enemy Killed",
            (AugmentKind::SoulCoreZalatl, CasterWeapon) => "+8% Cast Speed & +15 Mana",
            (AugmentKind::SoulCoreZalatl, Helm | BodyArmour | ShieldOrFocus) => "+2% Maximum Mana",
            (AugmentKind::SoulCoreZalatl, Gloves | Boots) => "+30 Maximum Mana",

            (AugmentKind::SoulCoreHayoxi, MartialWeapon) => "+25% Freeze Buildup",
            (AugmentKind::SoulCoreHayoxi, CasterWeapon) => "+25% Cold Exposure Magnitude",
            (AugmentKind::SoulCoreHayoxi, Helm) => "+25% Freeze Threshold",
            (AugmentKind::SoulCoreHayoxi, BodyArmour) => "5% Phys Dmg Taken as Cold",
            (AugmentKind::SoulCoreHayoxi, Gloves | Boots | ShieldOrFocus) => "+30% Freeze Threshold",

            (AugmentKind::SoulCoreAtmohua, MartialWeapon) => "Convert 20% Attr Req to STR",
            (AugmentKind::SoulCoreAtmohua, CasterWeapon) => "Convert 20% Attr Req to INT",
            (AugmentKind::SoulCoreAtmohua, _) => "Convert 20% Attribute Requirements",

            (AugmentKind::SoulCoreAtziri, MartialWeapon) => "+10% Culling Strike Threshold",
            (AugmentKind::SoulCoreAtziri, CasterWeapon) => "+1 Level of Corrupted Skill Gems",
            (AugmentKind::SoulCoreAtziri, Helm) => "+1% All Maximum Elemental Res",
            (AugmentKind::SoulCoreAtziri, BodyArmour) => "+25 to Spirit",
            (AugmentKind::SoulCoreAtziri, Gloves | Boots | ShieldOrFocus) => {
                "+8% Chaos Res & +1% Max Chaos Res"
            }

            (AugmentKind::SoulCoreJiquani, MartialWeapon) => "Recover 2% Life on Kill",
            (AugmentKind::SoulCoreJiquani, CasterWeapon) => "Recover 2% Mana on Kill",
            (AugmentKind::SoulCoreJiquani, BodyArmour) => "+3% Maximum Life",
            (AugmentKind::SoulCoreJiquani, _) => "+2% Maximum Life",

            (AugmentKind::SoulCorePuhuarte, MartialWeapon) => "+30% Chance to Ignite",
            (AugmentKind::SoulCorePuhuarte, CasterWeapon) => "+15% Fire Penetration",
            (AugmentKind::SoulCorePuhuarte, _) => "+1% Maximum Fire Resistance",

            (AugmentKind::SoulCoreTzamoto, MartialWeapon) => "+25% Freeze Buildup",
            (AugmentKind::SoulCoreTzamoto, CasterWeapon) => "+15% Cold Penetration",
            (AugmentKind::SoulCoreTzamoto, _) => "+1% Maximum Cold Resistance",

            (AugmentKind::SoulCoreXopec, MartialWeapon) => "+30% Chance to Shock",
            (AugmentKind::SoulCoreXopec, CasterWeapon) => "+15% Lightning Penetration",
            (AugmentKind::SoulCoreXopec, _) => "+1% Maximum Lightning Resistance",

            (AugmentKind::SoulCoreOpiloti, MartialWeapon) => "15% Chance to Poison & Bleed",
            (AugmentKind::SoulCoreOpiloti, CasterWeapon) => "+15% Curse Effect Duration",
            (AugmentKind::SoulCoreOpiloti, _) => "+15% Charm Charges Gained",

            (AugmentKind::SoulCoreCholotl, MartialWeapon | CasterWeapon) => "+20% Projectile Speed",
            (AugmentKind::SoulCoreCholotl, _) => "+10 to Dexterity",
        }
    }

    pub fn effect_summary(self, is_weapon: bool) -> &'static str {
        let ctx = if is_weapon {
            SocketSlotContext::MartialWeapon
        } else {
            SocketSlotContext::BodyArmour
        };
        self.effect_summary_for_slot(ctx)
    }
}

/// Infer currently socketed `AugmentKind` entries from an item's parsed `(rune)` modifier lines
/// so destructive Soul Core / Greater Rune overwrites can warn the player before socketing.
pub fn infer_existing_augments<S: AsRef<str>>(rune_lines: &[S]) -> Vec<AugmentKind> {
    let mut out = Vec::with_capacity(rune_lines.len());
    for raw in rune_lines {
        let low = raw.as_ref().to_ascii_lowercase();
        let val = extract_first_number(&low).unwrap_or(0.0);
        let aug = if low.contains("all maximum elemental resistances")
            || low.contains("corrupted skill gems")
            || low.contains("culling strike")
            || (low.contains("to spirit") && val >= 20.0)
        {
            AugmentKind::SoulCoreAtziri
        } else if low.contains("to spirit") || low.contains("rarity of items found") {
            AugmentKind::SoulCoreAzcapa
        } else if low.contains("all elemental resistances")
            || low.contains("elemental damage with attacks")
        {
            AugmentKind::SoulCoreCitaq
        } else if low.contains("chaos resistance") || low.contains("chaos damage") {
            AugmentKind::SoulCoreTacati
        } else if low.contains("maximum fire resistance") || low.contains("fire penetration") {
            AugmentKind::SoulCorePuhuarte
        } else if low.contains("maximum cold resistance") || low.contains("cold penetration") {
            AugmentKind::SoulCoreTzamoto
        } else if low.contains("maximum lightning resistance")
            || low.contains("lightning penetration")
        {
            AugmentKind::SoulCoreXopec
        } else if low.contains("elemental penetration")
            || low.contains("elemental ailment threshold")
        {
            AugmentKind::SoulCoreTopotante
        } else if low.contains("movement speed")
            || low.contains("attack and cast speed")
            || low.contains("slowing potency")
            || low.contains("attack speed")
        {
            AugmentKind::SoulCoreQuipolatl
        } else if low.contains("% increased maximum mana") || low.contains("cast speed") {
            AugmentKind::SoulCoreZalatl
        } else if low.contains("% increased maximum life") || low.contains("recover 2% life") {
            AugmentKind::SoulCoreJiquani
        } else if low.contains("convert") && low.contains("attribute") {
            AugmentKind::SoulCoreAtmohua
        } else if low.contains("freeze threshold") || low.contains("taken as cold") {
            AugmentKind::SoulCoreHayoxi
        } else if low.contains("increased spell damage") && val >= 28.0 {
            AugmentKind::GreaterIronRune
        } else if (low.contains("increased physical damage")
            || low.contains("increased armour")
            || low.contains("increased evasion")
            || low.contains("increased energy shield"))
            && (17.5..=19.0).contains(&val)
        {
            AugmentKind::GreaterIronRune
        } else if low.contains("increased physical damage")
            || low.contains("increased armour")
            || low.contains("increased evasion")
            || low.contains("increased energy shield")
        {
            AugmentKind::IronRune
        } else if low.contains("fire resistance") {
            if val >= 13.5 {
                AugmentKind::GreaterDesertRune
            } else {
                AugmentKind::DesertRune
            }
        } else if low.contains("cold resistance") {
            if val >= 13.5 {
                AugmentKind::GreaterGlacialRune
            } else {
                AugmentKind::GlacialRune
            }
        } else if low.contains("lightning resistance") {
            if val >= 13.5 {
                AugmentKind::GreaterStormRune
            } else {
                AugmentKind::StormRune
            }
        } else if low.contains("to maximum life") {
            if val >= 30.0 {
                AugmentKind::GreaterBodyRune
            } else {
                AugmentKind::BodyRune
            }
        } else if low.contains("to maximum mana") {
            if val >= 30.0 {
                AugmentKind::GreaterMindRune
            } else {
                AugmentKind::MindRune
            }
        } else if low.contains("stun") {
            if val >= 28.0 {
                AugmentKind::GreaterStoneRune
            } else {
                AugmentKind::StoneRune
            }
        } else {
            continue;
        };
        out.push(aug);
    }
    out
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ItemEditorState {
    pub is_weapon: bool,
    pub is_armour: bool,
    pub slot_context: SocketSlotContext,
    pub base_quality: u32,
    pub simulate_q20: bool,
    pub slots_visible: bool,
    pub picking_slot_count: bool,
    pub sockets: Vec<AugmentKind>,
    pub existing_augments: Vec<AugmentKind>,
    pub base_phys_dps: f64,
    pub base_ele_dps: f64,
    pub base_aps: f64,
    pub base_inc_phys: f64,
    pub base_armour: f64,
    pub base_evasion: f64,
    pub base_es: f64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SimulatedStats {
    pub quality: u32,
    pub phys_dps: f64,
    pub ele_dps: f64,
    pub total_dps: f64,
    pub spell_dmg_bonus_pct: f64,
    pub armour: f64,
    pub evasion: f64,
    pub energy_shield: f64,
    pub bonus_notes: Vec<String>,
    pub overwrite_warnings: Vec<String>,
}

#[allow(dead_code)]
impl ItemEditorState {
    pub fn from_item(item: &ParsedPoe2Item) -> Self {
        let is_weapon = item.slot == "Weapon";
        let is_armour = matches!(
            item.slot.as_str(),
            "Body Armour" | "Helm" | "Gloves" | "Boots" | "Shield / Offhand"
        );
        let slot_context = SocketSlotContext::from_item(item);
        let existing_augments = infer_existing_augments(&item.rune_mod_lines);
        Self {
            is_weapon,
            is_armour,
            slot_context,
            base_quality: item.quality.unwrap_or(0),
            simulate_q20: false,
            // Rune/augment slots stay hidden by default until the player chooses how many to add!
            slots_visible: false,
            picking_slot_count: false,
            sockets: Vec::new(),
            existing_augments,
            base_phys_dps: item.stats.get(&StatId::PhysDps).copied().unwrap_or(0.0),
            base_ele_dps: item.stats.get(&StatId::EleDps).copied().unwrap_or(0.0),
            base_aps: item.stats.get(&StatId::AttacksPerSecond).copied().unwrap_or(1.2),
            base_inc_phys: item.stats.get(&StatId::IncPhysDmg).copied().unwrap_or(0.0),
            base_armour: item.stats.get(&StatId::Armour).copied().unwrap_or(0.0),
            base_evasion: item.stats.get(&StatId::Evasion).copied().unwrap_or(0.0),
            base_es: item.stats.get(&StatId::EnergyShield).copied().unwrap_or(0.0),
        }
    }

    pub fn open_slot_picker(&mut self) {
        self.picking_slot_count = true;
    }

    pub fn cancel_slot_picker(&mut self) {
        self.picking_slot_count = false;
    }

    pub fn set_slot_count(&mut self, count: usize) {
        let clamped = count.min(3);
        if clamped == 0 {
            self.sockets.clear();
            self.slots_visible = false;
            self.picking_slot_count = false;
        } else {
            self.sockets.resize(clamped, AugmentKind::Empty);
            self.slots_visible = true;
            self.picking_slot_count = false;
        }
    }

    pub fn toggle_q20(&mut self) {
        self.simulate_q20 = !self.simulate_q20;
    }

    pub fn set_socket(&mut self, idx: usize, aug: AugmentKind) {
        if let Some(slot) = self.sockets.get_mut(idx) {
            *slot = aug;
        }
    }

    /// Warn when replacing an already-socketed expensive Vaal Soul Core (`>= 12 ex`) in PoE2 1.0,
    /// where overwriting a socket permanently destroys the previous socketable!
    pub fn socket_overwrite_warning(
        &self,
        slot_idx: usize,
        new_aug: AugmentKind,
        eco: Option<&EconomyDatabase>,
    ) -> Option<String> {
        let old = *self.existing_augments.get(slot_idx)?;
        if old == AugmentKind::Empty || new_aug == AugmentKind::Empty || old == new_aug {
            return None;
        }
        let price_ex = old.estimated_price_ex(eco);
        if old.is_soul_core() || price_ex >= 12.0 {
            Some(format!(
                "Replacing {} (~{:.0} ex) permanently destroys the existing socketable!",
                old.canonical_item_name(),
                price_ex.round()
            ))
        } else {
            None
        }
    }

    pub fn all_overwrite_warnings(&self, eco: Option<&EconomyDatabase>) -> Vec<String> {
        let mut out = Vec::new();
        for (idx, &new_aug) in self.sockets.iter().enumerate() {
            if let Some(w) = self.socket_overwrite_warning(idx, new_aug, eco) {
                out.push(w);
            }
        }
        out
    }

    /// Compute projected Weapon DPS or Armour/EV/ES with simulated Q20% and socketed Runes/Soul Cores!
    /// Follows PoE2's multiplicative quality formula (`base * (1 + quality/100)`).
    pub fn simulate(&self) -> SimulatedStats {
        self.simulate_with_economy(None)
    }

    pub fn simulate_with_economy(&self, eco: Option<&EconomyDatabase>) -> SimulatedStats {
        let target_q = if self.simulate_q20 {
            self.base_quality.max(20)
        } else {
            self.base_quality
        };
        let q_ratio = (1.0 + target_q as f64 / 100.0) / (1.0 + self.base_quality as f64 / 100.0);

        let mut added_local_pct = 0.0;
        let mut added_ele_avg = 0.0;
        let mut added_aps_pct = 0.0;
        let mut spell_dmg_bonus_pct = 0.0;
        let mut bonus_notes: Vec<String> = Vec::new();

        for &aug in &self.sockets {
            match (aug, self.slot_context) {
                (AugmentKind::Empty, _) => {}
                (AugmentKind::IronRune, SocketSlotContext::CasterWeapon) => {
                    spell_dmg_bonus_pct += 25.0;
                    bonus_notes.push("+25% increased Spell Damage".to_string());
                }
                (AugmentKind::IronRune, _) => added_local_pct += 20.0,
                (AugmentKind::GreaterIronRune, SocketSlotContext::CasterWeapon) => {
                    spell_dmg_bonus_pct += 30.0;
                    bonus_notes.push("+30% increased Spell Damage".to_string());
                }
                (AugmentKind::GreaterIronRune, _) => added_local_pct += 18.0,
                (AugmentKind::DesertRune, SocketSlotContext::MartialWeapon) => added_ele_avg += 9.0,
                (AugmentKind::GreaterDesertRune, SocketSlotContext::MartialWeapon) => {
                    added_ele_avg += 14.5;
                }
                (AugmentKind::GlacialRune, SocketSlotContext::MartialWeapon) => {
                    added_ele_avg += 8.0;
                }
                (AugmentKind::GreaterGlacialRune, SocketSlotContext::MartialWeapon) => {
                    added_ele_avg += 13.5;
                }
                (AugmentKind::StormRune, SocketSlotContext::MartialWeapon) => {
                    added_ele_avg += 10.5;
                }
                (AugmentKind::GreaterStormRune, SocketSlotContext::MartialWeapon) => {
                    added_ele_avg += 15.5;
                }
                (AugmentKind::SoulCoreQuipolatl, SocketSlotContext::MartialWeapon) => {
                    added_aps_pct += 5.0;
                    bonus_notes.push("+5% Local Attack Speed".to_string());
                }
                (other, ctx) => bonus_notes.push(other.effect_summary_for_slot(ctx).to_string()),
            }
        }

        let phys_mod_ratio = if added_local_pct > 0.0 && self.is_weapon {
            (100.0 + self.base_inc_phys + added_local_pct) / (100.0 + self.base_inc_phys).max(100.0)
        } else {
            1.0
        };
        let aps_mult = 1.0 + added_aps_pct / 100.0;

        let phys_dps = self.base_phys_dps * q_ratio * phys_mod_ratio * aps_mult;
        let ele_dps = (self.base_ele_dps + added_ele_avg * self.base_aps) * aps_mult;
        let total_dps = phys_dps + ele_dps;

        let def_pct = if self.is_armour { added_local_pct } else { 0.0 };
        let def_mult = q_ratio * (1.0 + def_pct / 100.0);
        let armour = (self.base_armour * def_mult).round();
        let evasion = (self.base_evasion * def_mult).round();
        let energy_shield = (self.base_es * def_mult).round();
        let overwrite_warnings = self.all_overwrite_warnings(eco);

        SimulatedStats {
            quality: target_q,
            phys_dps,
            ele_dps,
            total_dps,
            spell_dmg_bonus_pct,
            armour,
            evasion,
            energy_shield,
            bonus_notes,
            overwrite_warnings,
        }
    }
}

/// Slot-aware filter across PoE2 1.0 Runes, Greater Runes, and Vaal Soul Cores.
pub fn search_augments_for_slot(query: &str, slot: SocketSlotContext) -> Vec<AugmentKind> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return AugmentKind::ALL.to_vec();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    AugmentKind::ALL
        .iter()
        .copied()
        .filter(|&aug| {
            let extra = if aug == AugmentKind::Empty {
                "clear none remove empty no rune"
            } else if aug.is_soul_core() {
                "soul core vaal"
            } else if aug.is_greater_rune() {
                "greater rune"
            } else {
                "rune"
            };
            let hay = format!(
                "{} {} {} {}",
                aug.short_label(),
                aug.canonical_item_name(),
                aug.effect_summary_for_slot(slot),
                extra
            )
            .to_ascii_lowercase();
            tokens.iter().all(|tok| hay.contains(tok))
        })
        .collect()
}

/// Filter Runes & Soul Cores by name or stat effect (e.g. "fire", "life", "spirit", "stun", "empty").
#[cfg(test)]
pub fn search_augments(query: &str, is_weapon: bool) -> Vec<AugmentKind> {
    let ctx = if is_weapon {
        SocketSlotContext::MartialWeapon
    } else {
        SocketSlotContext::BodyArmour
    };
    search_augments_for_slot(query, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_poe2_item;

    #[test]
    fn simulates_q20_and_iron_runes_on_2h_sword() {
        let clip = "\
Item Class: Two Hand Swords
Rarity: Rare
Doom Edge
Broad Greatsword
--------
Physical Damage: 40-60
Attacks per Second: 1.20
--------
Sockets: S S
--------
Item Level: 25";
        let item = parse_poe2_item(clip, None);
        let mut ed = ItemEditorState::from_item(&item);
        assert!(!ed.slots_visible, "slots must be hidden by default");
        assert!(ed.sockets.is_empty());
        let base = ed.simulate();
        assert!((base.total_dps - 60.0).abs() < 0.1);

        ed.open_slot_picker();
        assert!(ed.picking_slot_count);
        ed.set_slot_count(2);
        assert!(ed.slots_visible);
        assert!(!ed.picking_slot_count);
        assert_eq!(ed.sockets.len(), 2);

        ed.toggle_q20();
        ed.sockets[0] = AugmentKind::IronRune;
        ed.sockets[1] = AugmentKind::IronRune;
        let proj = ed.simulate();
        // 60 * 1.20 (Q20) * 1.40 (2x Iron Rune) = 100.8 DPS!
        assert!((proj.total_dps - 100.8).abs() < 0.2, "got {}", proj.total_dps);

        // Hide slots cleanly resets sockets
        ed.set_slot_count(0);
        assert!(!ed.slots_visible);
        assert!(ed.sockets.is_empty());
    }

    #[test]
    fn searches_and_sets_augments_directly_by_name_or_stat() {
        assert_eq!(search_augments("", true).len(), AugmentKind::ALL.len());
        let fire_armour = search_augments("fire", false);
        assert_eq!(fire_armour.first(), Some(&AugmentKind::DesertRune));
        assert!(fire_armour.contains(&AugmentKind::GreaterDesertRune));
        assert!(fire_armour.contains(&AugmentKind::SoulCorePuhuarte));

        let stun_armour = search_augments("stun", false);
        assert_eq!(stun_armour.first(), Some(&AugmentKind::StoneRune));
        assert!(stun_armour.contains(&AugmentKind::GreaterStoneRune));

        assert_eq!(
            search_augments("spirit", true),
            vec![AugmentKind::SoulCoreAzcapa]
        );
        assert_eq!(search_augments("clear", true), vec![AugmentKind::Empty]);
        assert!(search_augments("soul core", false).len() >= 15);
        assert!(search_augments("greater rune", true).len() >= 10);

        let clip = "Item Class: Body Armours\nRarity: Rare\nTest Vest\nChain Mail\n--------\nArmour: 100\n--------\nItem Level: 10";
        let item = parse_poe2_item(clip, None);
        let mut ed = ItemEditorState::from_item(&item);
        ed.set_slot_count(2);
        ed.set_socket(0, AugmentKind::StoneRune);
        ed.set_socket(1, AugmentKind::IronRune);
        assert_eq!(ed.sockets[0], AugmentKind::StoneRune);
        assert_eq!(ed.sockets[1], AugmentKind::IronRune);
    }

    #[test]
    fn models_greater_runes_slot_aware_soul_cores_and_expensive_overwrite_warning() {
        // 1) Greater Iron Rune on Wand grants +30% Spell Damage vs +18% local Phys on Martial Weapon!
        let wand_clip = "\
Item Class: Wands
Rarity: Rare
Storm Weaver
Attuned Wand
--------
Item Level: 80
--------
Sockets: S
--------
+85% increased Spell Damage";
        let wand = parse_poe2_item(wand_clip, None);
        let mut wand_ed = ItemEditorState::from_item(&wand);
        assert_eq!(wand_ed.slot_context, SocketSlotContext::CasterWeapon);
        assert_eq!(
            AugmentKind::GreaterIronRune.effect_summary_for_slot(wand_ed.slot_context),
            "+30% increased Spell Damage"
        );
        assert_eq!(
            AugmentKind::GreaterIronRune.effect_summary_for_slot(SocketSlotContext::MartialWeapon),
            "+18% local Physical Damage"
        );
        wand_ed.set_slot_count(1);
        wand_ed.set_socket(0, AugmentKind::GreaterIronRune);
        let wand_sim = wand_ed.simulate();
        assert!((wand_sim.spell_dmg_bonus_pct - 30.0).abs() < 0.01);

        // 2) Vaal Soul Cores change across Helm / Body / Gloves / Boots / Focus
        assert_eq!(
            AugmentKind::SoulCoreAtziri.effect_summary_for_slot(SocketSlotContext::Helm),
            "+1% All Maximum Elemental Res"
        );
        assert_eq!(
            AugmentKind::SoulCoreAtziri.effect_summary_for_slot(SocketSlotContext::BodyArmour),
            "+25 to Spirit"
        );
        assert_eq!(
            AugmentKind::SoulCoreQuipolatl.effect_summary_for_slot(SocketSlotContext::Boots),
            "+5% Movement Speed"
        );
        assert_eq!(
            AugmentKind::SoulCoreQuipolatl.effect_summary_for_slot(SocketSlotContext::Gloves),
            "+4% Attack & Cast Speed"
        );

        // 3) Destructive overwrite warning when replacing an existing expensive Soul Core!
        let socketed_weapon = "\
Item Class: Two Hand Swords
Rarity: Rare
Apex Edge
Broad Greatsword
--------
Physical Damage: 150-250
Attacks per Second: 1.30
--------
Sockets: S S
--------
Item Level: 82
--------
+15 to Spirit (rune)
20% increased Physical Damage (rune)";
        let sw = parse_poe2_item(socketed_weapon, None);
        let mut sw_ed = ItemEditorState::from_item(&sw);
        assert_eq!(
            sw_ed.existing_augments,
            vec![AugmentKind::SoulCoreAzcapa, AugmentKind::IronRune]
        );
        sw_ed.set_slot_count(2);
        sw_ed.set_socket(0, AugmentKind::GreaterIronRune);
        sw_ed.set_socket(1, AugmentKind::GreaterIronRune);
        let sw_sim = sw_ed.simulate();
        // Overwriting Slot 0 (Soul Core of Azcapa ~55 ex) warns; Slot 1 (cheap Iron Rune) does not!
        assert_eq!(sw_sim.overwrite_warnings.len(), 1);
        assert!(sw_sim.overwrite_warnings[0].contains("Soul Core of Azcapa"));
    }

    #[test]
    fn normalizes_uncrafted_and_already_runed_weapons_and_armour() {
        // 1) Raw 0% Q, 0-rune 2H sword with 100% explicit inc phys and 320 DPS
        let raw_sword = "\
Item Class: Two Hand Swords
Rarity: Rare
Doom Edge
Broad Greatsword
--------
Physical Damage: 200-333.33
Attacks per Second: 1.20
--------
Item Level: 78
--------
100% increased Physical Damage";
        let item = parse_poe2_item(raw_sword, None);
        let pot = compute_normalized_potential(&item).expect("weapon potential");
        assert_eq!(pot.max_sockets, 2);
        assert!(pot.has_headroom);
        assert!((pot.clean_base_dps - 320.0).abs() < 1.0);
        // 320 * 1.20 (Q20) * (240/200) = 460.8 DPS!
        assert!((pot.max_potential_dps - 460.8).abs() < 1.0, "got {}", pot.max_potential_dps);
        assert!(pot.summary_label.contains("320 DPS → 461 Potential (Q20 + 2× Iron)"));

        // 2) Finished Trade2 listing ALREADY at Q20% + 2x Iron Runes (460.8 DPS) strips back to ~320 base!
        let finished = TradeListing {
            base_type: "Broad Greatsword".into(),
            rarity: "Rare".into(),
            quality: Some(20),
            sockets: Some(2),
            dps: Some(460.8),
            pdps: Some(460.8),
            properties: vec![crate::trade::ListingProperty {
                label: "Two Hand Swords".into(),
                value: String::new(),
                value_kind: 0,
            }],
            rune_mods: vec![
                crate::trade::ListingMod {
                    text: "+20% increased Physical Damage".into(),
                    tier: None,
                    stat_id: None,
                },
                crate::trade::ListingMod {
                    text: "+20% increased Physical Damage".into(),
                    tier: None,
                    stat_id: None,
                },
            ],
            explicit_mods: vec![crate::trade::ListingMod {
                text: "100% increased Physical Damage".into(),
                tier: Some("P2".into()),
                stat_id: None,
            }],
            ..Default::default()
        };
        let lpot = compute_listing_potential(&finished).expect("listing potential");
        assert!(!lpot.has_headroom, "already Q20 + 2x Iron has no headroom");
        assert!((lpot.clean_base_dps - 320.0).abs() < 1.0, "clean base was {}", lpot.clean_base_dps);
        assert!((lpot.max_potential_dps - 460.8).abs() < 1.0);

        // 3) Body Armour: 480 AR at 0% Q, 0 runes -> 480 * 1.20 * 1.40 = 806 AR (2 sockets)
        let chest = parse_poe2_item(
            "Item Class: Body Armours\nRarity: Rare\nIron Guard\nFull Plate\n--------\nArmour: 480\n--------\nItem Level: 75",
            None,
        );
        let cpot = compute_normalized_potential(&chest).expect("armour potential");
        assert_eq!(cpot.max_sockets, 2);
        assert!(cpot.has_headroom);
        assert!((cpot.clean_base_def - 480.0).abs() < 1.0);
        assert!((cpot.max_potential_def - 806.0).abs() < 2.0);
        assert!(cpot.summary_label.contains("480 AR →"));

        // 4) 1H Weapon & Helm use 1 max socket
        let helm = parse_poe2_item(
            "Item Class: Helmets\nRarity: Rare\nIron Crown\nGreathelm\n--------\nArmour: 200\n--------\nItem Level: 75",
            None,
        );
        let hpot = compute_normalized_potential(&helm).expect("helm potential");
        assert_eq!(hpot.max_sockets, 1);
        assert!((hpot.max_potential_def - 288.0).abs() < 1.0);
    }
}
