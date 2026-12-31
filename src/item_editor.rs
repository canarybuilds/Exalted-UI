use crate::parser::{ParsedPoe2Item, StatId};
use crate::trade::TradeListing;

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

/// Real Path of Exile 2 Runes & Soul Cores for Exiled Exchange 2's interactive Augment + Q20% Editor!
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
}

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
        }
    }

    pub fn effect_summary(self, is_weapon: bool) -> &'static str {
        match (self, is_weapon) {
            (AugmentKind::Empty, _) => "No socketed rune",
            (AugmentKind::IronRune, true) => "+20% local Physical Damage",
            (AugmentKind::IronRune, false) => "+20% Armour / Evasion / ES",
            (AugmentKind::DesertRune, true) => "Adds 7-11 Fire Damage",
            (AugmentKind::DesertRune, false) => "+12% Fire Resistance",
            (AugmentKind::GlacialRune, true) => "Adds 6-10 Cold Damage",
            (AugmentKind::GlacialRune, false) => "+12% Cold Resistance",
            (AugmentKind::StormRune, true) => "Adds 1-20 Lightning Damage",
            (AugmentKind::StormRune, false) => "+12% Lightning Resistance",
            (AugmentKind::BodyRune, true) => "Leeches 2.5% Phys as Life",
            (AugmentKind::BodyRune, false) => "+25 Maximum Life",
            (AugmentKind::MindRune, true) => "Leeches 2.5% Phys as Mana",
            (AugmentKind::MindRune, false) => "+25 Maximum Mana",
            (AugmentKind::RebirthRune, true) => "+20 Life per Enemy Killed",
            (AugmentKind::RebirthRune, false) => "+0.3% Life Regen/s",
            (AugmentKind::StoneRune, true) => "+25% Stun Buildup",
            (AugmentKind::StoneRune, false) => "+40 Stun Threshold",
            (AugmentKind::SoulCoreTacati, true) => "Adds Chaos Dmg / Poison",
            (AugmentKind::SoulCoreTacati, false) => "+7% Chaos Resistance",
            (AugmentKind::SoulCoreCitaq, true) => "+30% Ele Dmg w/ Attacks",
            (AugmentKind::SoulCoreCitaq, false) => "+5% All Elemental Res",
            (AugmentKind::SoulCoreAzcapa, true) => "+15 Spirit",
            (AugmentKind::SoulCoreAzcapa, false) => "+10% Item Rarity",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ItemEditorState {
    pub is_weapon: bool,
    pub is_armour: bool,
    pub base_quality: u32,
    pub simulate_q20: bool,
    pub slots_visible: bool,
    pub picking_slot_count: bool,
    pub sockets: Vec<AugmentKind>,
    pub base_phys_dps: f64,
    pub base_ele_dps: f64,
    pub base_aps: f64,
    pub base_inc_phys: f64,
    pub base_armour: f64,
    pub base_evasion: f64,
    pub base_es: f64,
}

#[derive(Debug, Clone)]
pub struct SimulatedStats {
    pub quality: u32,
    pub phys_dps: f64,
    pub ele_dps: f64,
    pub total_dps: f64,
    pub armour: f64,
    pub evasion: f64,
    pub energy_shield: f64,
    pub bonus_notes: Vec<String>,
}

impl ItemEditorState {
    pub fn from_item(item: &ParsedPoe2Item) -> Self {
        let is_weapon = item.slot == "Weapon";
        let is_armour = matches!(
            item.slot.as_str(),
            "Body Armour" | "Helm" | "Gloves" | "Boots" | "Shield / Offhand"
        );
        Self {
            is_weapon,
            is_armour,
            base_quality: item.quality.unwrap_or(0),
            simulate_q20: false,
            // Rune/augment slots stay hidden by default until the player chooses how many to add!
            slots_visible: false,
            picking_slot_count: false,
            sockets: Vec::new(),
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

    /// Compute projected Weapon DPS or Armour/EV/ES with simulated Q20% and socketed Runes/Soul Cores!
    /// Follows PoE2's multiplicative quality formula (`base * (1 + quality/100)`).
    pub fn simulate(&self) -> SimulatedStats {
        let target_q = if self.simulate_q20 {
            self.base_quality.max(20)
        } else {
            self.base_quality
        };
        let q_ratio = (1.0 + target_q as f64 / 100.0) / (1.0 + self.base_quality as f64 / 100.0);

        let mut added_local_pct = 0.0;
        let mut added_ele_avg = 0.0;
        let mut bonus_notes: Vec<String> = Vec::new();

        for &aug in &self.sockets {
            match (aug, self.is_weapon) {
                (AugmentKind::Empty, _) => {}
                (AugmentKind::IronRune, true) => added_local_pct += 20.0,
                (AugmentKind::IronRune, false) => added_local_pct += 20.0,
                (AugmentKind::DesertRune, true) => added_ele_avg += 9.0,
                (AugmentKind::GlacialRune, true) => added_ele_avg += 8.0,
                (AugmentKind::StormRune, true) => added_ele_avg += 10.5,
                (other, is_w) => bonus_notes.push(other.effect_summary(is_w).to_string()),
            }
        }

        let phys_mod_ratio = if added_local_pct > 0.0 {
            (100.0 + self.base_inc_phys + added_local_pct) / (100.0 + self.base_inc_phys).max(100.0)
        } else {
            1.0
        };

        let phys_dps = self.base_phys_dps * q_ratio * phys_mod_ratio;
        let ele_dps = self.base_ele_dps + added_ele_avg * self.base_aps;
        let total_dps = phys_dps + ele_dps;

        let def_mult = q_ratio * (1.0 + added_local_pct / 100.0);
        let armour = (self.base_armour * def_mult).round();
        let evasion = (self.base_evasion * def_mult).round();
        let energy_shield = (self.base_es * def_mult).round();

        SimulatedStats {
            quality: target_q,
            phys_dps,
            ele_dps,
            total_dps,
            armour,
            evasion,
            energy_shield,
            bonus_notes,
        }
    }
}

/// Filter Runes & Soul Cores by name or stat effect (e.g. "fire", "life", "spirit", "stun", "empty").
pub fn search_augments(query: &str, is_weapon: bool) -> Vec<AugmentKind> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return AugmentKind::ALL.to_vec();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    AugmentKind::ALL
        .iter()
        .copied()
        .filter(|&aug| {
            let extra = match aug {
                AugmentKind::Empty => "clear none remove empty no rune",
                AugmentKind::SoulCoreTacati
                | AugmentKind::SoulCoreCitaq
                | AugmentKind::SoulCoreAzcapa => "soul core",
                _ => "rune",
            };
            let hay = format!(
                "{} {} {}",
                aug.short_label(),
                aug.effect_summary(is_weapon),
                extra
            )
            .to_ascii_lowercase();
            tokens.iter().all(|tok| hay.contains(tok))
        })
        .collect()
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
        assert_eq!(search_augments("fire", false), vec![AugmentKind::DesertRune]);
        assert_eq!(search_augments("stun", false), vec![AugmentKind::StoneRune]);
        assert_eq!(search_augments("spirit", true), vec![AugmentKind::SoulCoreAzcapa]);
        assert_eq!(search_augments("clear", true), vec![AugmentKind::Empty]);
        assert_eq!(search_augments("soul core", false).len(), 3);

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
