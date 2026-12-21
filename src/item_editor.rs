use crate::parser::{ParsedPoe2Item, StatId};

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
}
