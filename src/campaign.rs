//! Auto-Tracking Path of Exile 2 Campaign Navigator, Permanent Buff Checklist,
//! Irreversible Choice Ledger, Act Split Timer, and Upcoming Boss Elemental Threat Engine.
//!
//! Zero-alloc `.rodata` static tables (`<2 µs` zone/boss lookup) + per-character JSON persistence
//! (`~/.config/exalted-ui/campaign_progress.json`), 100% aligned with `widgets::POE2_ACT_REWARDS`.

#![allow(dead_code)]

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use crate::config::{config_dir, ensure_dirs};

/// Total permanent Weapon Set Passive Skill Points obtainable across the PoE2 campaign.
pub const MAX_CAMPAIGN_PASSIVES: u32 = 24;

/// Total permanent Maximum Spirit obtainable across the PoE2 campaign (`30 + 30 + 40`).
pub const MAX_CAMPAIGN_SPIRIT: u32 = 100;

/// Canonical damage elements threatened by PoE2 Act & Interlude bosses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DamageElement {
    Fire,
    Cold,
    Lightning,
    Chaos,
    PhysicalBleed,
}

impl DamageElement {
    pub const fn label(self) -> &'static str {
        match self {
            DamageElement::Fire => "Fire",
            DamageElement::Cold => "Cold",
            DamageElement::Lightning => "Lightning",
            DamageElement::Chaos => "Chaos",
            DamageElement::PhysicalBleed => "Phys / Bleed",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            DamageElement::Fire => "FIRE",
            DamageElement::Cold => "COLD",
            DamageElement::Lightning => "LIGHT",
            DamageElement::Chaos => "CHAOS",
            DamageElement::PhysicalBleed => "BLEED",
        }
    }

    /// 1-click PoE2 `Ctrl+F` Stash search hint to patch a deficit before engaging the boss.
    pub const fn stash_patch_hint(self) -> &'static str {
        match self {
            DamageElement::Fire => "Desert Rune",
            DamageElement::Cold => "Glacial Rune",
            DamageElement::Lightning => "Storm Rune",
            DamageElement::Chaos => "Amethyst Charm",
            DamageElement::PhysicalBleed => "Staunching Charm",
        }
    }
}

/// Specification for each of the 27 permanent buffs in `crate::widgets::POE2_ACT_REWARDS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CampaignBuffSpec {
    pub key: &'static str,
    pub act_id: u8,
    pub entry_idx_in_act: usize,
    pub zone: &'static str,
    pub objective: &'static str,
    pub reward: &'static str,
    pub passive_points: u32,
    pub spirit: u32,
    pub cold_res_pct: i32,
    pub lightning_res_pct: i32,
    pub fire_res_pct: i32,
    pub flat_life: u32,
    pub inc_life_pct: u32,
    pub inc_mana_pct: u32,
    pub charm_slots: u32,
    pub choice_options: &'static [&'static str],
    pub is_multi_slot_tattoo: bool,
    pub unconsumed_item_hint: Option<&'static str>,
}

/// All 27 permanent campaign rewards in exact 1-to-1 correspondence with `widgets::POE2_ACT_REWARDS`.
pub const CAMPAIGN_PERMANENT_BUFFS: [CampaignBuffSpec; 27] = [
    // ── ACT 1 (6 buffs: +4 Passives, +30 Spirit, +10% Cold Res, +20 Life, Salvage Bench) ──
    CampaignBuffSpec {
        key: "a1_clearfell_beira",
        act_id: 1,
        entry_idx_in_act: 0,
        zone: "Clearfell",
        objective: "Kill Beira of the Rotten Pack",
        reward: "+10% Cold Resistance",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 10,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: None,
    },
    CampaignBuffSpec {
        key: "a1_hunting_grounds_crowbell",
        act_id: 1,
        entry_idx_in_act: 1,
        zone: "Hunting Grounds",
        objective: "Kill The Crowbell (Pit Arena)",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Book of Specialisation in inventory (+2 Weapon Set Passives)!"),
    },
    CampaignBuffSpec {
        key: "a1_freythorn_spirit",
        act_id: 1,
        entry_idx_in_act: 2,
        zone: "Freythorn",
        objective: "Rituals & King in the Mists",
        reward: "+30 Spirit (Gembloom Skull)",
        passive_points: 0,
        spirit: 30,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Gembloom Skull in inventory (+30 Spirit)!"),
    },
    CampaignBuffSpec {
        key: "a1_ogham_farmlands_lute",
        act_id: 1,
        entry_idx_in_act: 3,
        zone: "Ogham Farmlands",
        objective: "Return Una's Lute to Una",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Claim & consume Una's Book of Specialisation (+2 Weapon Set Passives)!"),
    },
    CampaignBuffSpec {
        key: "a1_ogham_village_salvage",
        act_id: 1,
        entry_idx_in_act: 4,
        zone: "Ogham Village",
        objective: "Return Renly's Smithing Tools",
        reward: "Unlocks Salvaging Bench",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: None,
    },
    CampaignBuffSpec {
        key: "a1_ogham_manor_candlemass",
        act_id: 1,
        entry_idx_in_act: 5,
        zone: "Ogham Manor",
        objective: "Kill Candlemass, The Living Rite",
        reward: "+20 Maximum Life",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 20,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Candlemass's Essence in inventory (+20 Maximum Life)!"),
    },
    // ── ACT 2 (4 buffs: +4 Passives, +10% Lightning Res, +1 Charm & Ancient Vows choice) ──
    CampaignBuffSpec {
        key: "a2_keth_kabala",
        act_id: 2,
        entry_idx_in_act: 0,
        zone: "Keth",
        objective: "Kill Kabala, Constrictor Queen",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Book of Specialisation from Kabala (+2 Weapon Set Passives)!"),
    },
    CampaignBuffSpec {
        key: "a2_valley_titans_ancient_vows",
        act_id: 2,
        entry_idx_in_act: 1,
        zone: "Valley of the Titans",
        objective: "Ancient Vows (Clan Relics)",
        reward: "+1 Charm · +30% Charm Chg / +15% Mana",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 1,
        choice_options: &["+30% Charm Charges", "+15% Mana Flask Recov."],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: None,
    },
    CampaignBuffSpec {
        key: "a2_deshar_final_letter",
        act_id: 2,
        entry_idx_in_act: 2,
        zone: "Deshar",
        objective: "The Final Letter (Deliver to Shambrin)",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Deliver Final Letter to Shambrin & consume Book (+2 Passives)!"),
    },
    CampaignBuffSpec {
        key: "a2_spires_garukhan",
        act_id: 2,
        entry_idx_in_act: 3,
        zone: "Spires of Deshar",
        objective: "Sisters of Garukhan Shrine",
        reward: "+10% Lightning Resistance",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 10,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: None,
    },
    // ── ACT 3 (5 buffs: +4 Passives, +30 Spirit, +10% Fire Res, Irreversible Venom Draught) ──
    CampaignBuffSpec {
        key: "a3_jungle_ruins_silverfist",
        act_id: 3,
        entry_idx_in_act: 0,
        zone: "Jungle Ruins",
        objective: "Kill Mighty Silverfist",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Book of Specialisation from Silverfist (+2 Weapon Set Passives)!"),
    },
    CampaignBuffSpec {
        key: "a3_azak_bog_spirit",
        act_id: 3,
        entry_idx_in_act: 1,
        zone: "The Azak Bog",
        objective: "Kill Ignagduk, The Bog Witch",
        reward: "+30 Spirit (Gemcrust Skull)",
        passive_points: 0,
        spirit: 30,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Gemcrust Skull in inventory (+30 Spirit)!"),
    },
    CampaignBuffSpec {
        key: "a3_venom_crypts_draught",
        act_id: 3,
        entry_idx_in_act: 2,
        zone: "The Venom Crypts",
        objective: "Servi's Venom Draught",
        reward: "Pick 1: +25% Stun / +30% Ailment / +25% Mana",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &["+25% Stun Threshold", "+30% Ailment Threshold", "+25% Mana Regen"],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Turn in Corpse-Snake Venom to Servi (IRREVERSIBLE choice)!"),
    },
    CampaignBuffSpec {
        key: "a3_machinarium_blackjaw",
        act_id: 3,
        entry_idx_in_act: 3,
        zone: "Jiquani's Machinarium",
        objective: "Kill Blackjaw, The Remnant",
        reward: "+10% Fire Resistance",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 10,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Flame Core in inventory (+10% Fire Resistance)!"),
    },
    CampaignBuffSpec {
        key: "a3_aggorat_sacrificial_heart",
        act_id: 3,
        entry_idx_in_act: 4,
        zone: "Aggorat",
        objective: "Sacrificial Heart Altar",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Stab Sacrificial Heart on Aggorat Altar (+2 Weapon Set Passives)!"),
    },
    // ── ACT 4 (7 buffs: +6 Passives, +5% Mana, Goddess, Whakapanu, 3× Halls Tattoos) ──
    CampaignBuffSpec {
        key: "a4_journeys_end_omniphobia",
        act_id: 4,
        entry_idx_in_act: 0,
        zone: "Journey's End",
        objective: "Defeat Omniphobia (Dark Mists)",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Book of Specialisation from Omniphobia (+2 Passives)!"),
    },
    CampaignBuffSpec {
        key: "a4_isle_of_kin_blind_beast",
        act_id: 4,
        entry_idx_in_act: 1,
        zone: "Isle of Kin",
        objective: "Slay The Blind Beast",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Book of Specialisation from Blind Beast (+2 Passives)!"),
    },
    CampaignBuffSpec {
        key: "a4_eye_hinekora_mana",
        act_id: 4,
        entry_idx_in_act: 2,
        zone: "Eye of Hinekora",
        objective: "Reach Navali's Rest",
        reward: "+5% Increased Maximum Mana",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 5,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: None,
    },
    CampaignBuffSpec {
        key: "a4_abandoned_prison_goddess",
        act_id: 4,
        entry_idx_in_act: 3,
        zone: "Abandoned Prison",
        objective: "Goddess of Justice (Swappable)",
        reward: "+30% Life OR Mana Flask Recovery",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &["+30% Life Flask Recov.", "+30% Mana Flask Recov."],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: None,
    },
    CampaignBuffSpec {
        key: "a4_whakapanu_lesson",
        act_id: 4,
        entry_idx_in_act: 4,
        zone: "Whakapanu Island",
        objective: "Great White One (Tribal Med.)",
        reward: "Kaom (+30% AR/EV/ES) OR Rakiata (Ele/ES)",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &["Kaom (+30% Defences)", "Rakiata (Ele / ES)"],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: None,
    },
    CampaignBuffSpec {
        key: "a4_halls_of_the_dead_tattoos",
        act_id: 4,
        entry_idx_in_act: 5,
        zone: "Halls of the Dead",
        objective: "3 Ancestral Trials (Permanent)",
        reward: "3× Pick: +5 Attr OR +5% Res (F/C/L)",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[
            "Tawhoa: +5 Dex | +5% Light Res",
            "Tasalio: +5 Int | +5% Cold Res",
            "Ngamahu: +5 Str | +5% Fire Res",
        ],
        is_multi_slot_tattoo: true,
        unconsumed_item_hint: Some("Consume Ancestral Tattoos in inventory (IRREVERSIBLE choices)!"),
    },
    CampaignBuffSpec {
        key: "a4_trail_ancestors_yama",
        act_id: 4,
        entry_idx_in_act: 6,
        zone: "Trail of the Ancestors",
        objective: "Yama the White & Hinekora",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Book of Specialisation from Yama (+2 Passives)!"),
    },
    // ── INTERLUDES (5 buffs: +6 Passives, +40 Spirit, +5% Max Life) ──
    CampaignBuffSpec {
        key: "a5_wolvenhold_passives",
        act_id: 5,
        entry_idx_in_act: 0,
        zone: "Wolvenhold (Interlude 1)",
        objective: "Defeat Zone Boss",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Book of Specialisation from Oswin (+2 Passives)!"),
    },
    CampaignBuffSpec {
        key: "a5_khari_crossing_life",
        act_id: 5,
        entry_idx_in_act: 1,
        zone: "Khari Crossing (Interlude 2)",
        objective: "Molten One's Gift (Find Seals)",
        reward: "+5% Increased Maximum Life",
        passive_points: 0,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 5,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: None,
    },
    CampaignBuffSpec {
        key: "a5_howling_caves_yeti",
        act_id: 5,
        entry_idx_in_act: 2,
        zone: "Howling Caves (Interlude 3)",
        objective: "Slay The Abominable Yeti",
        reward: "+2 Weapon Set Passives",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Book of Specialisation from Abominable Yeti (+2 Passives)!"),
    },
    CampaignBuffSpec {
        key: "a5_blighted_crypt_spirit",
        act_id: 5,
        entry_idx_in_act: 3,
        zone: "Blighted Crypt / Templar",
        objective: "Complete Encounter (Gemcrust Skull)",
        reward: "+40 Maximum Spirit (100 Total)",
        passive_points: 0,
        spirit: 40,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Consume Gemcrust Skull in inventory (+40 Spirit -> 100 Total)!"),
    },
    CampaignBuffSpec {
        key: "a5_hooded_one_endgame",
        act_id: 5,
        entry_idx_in_act: 4,
        zone: "The Hooded One",
        objective: "Complete All 3 Interludes",
        reward: "+2 Weapon Set Passives + Endgame Maps",
        passive_points: 2,
        spirit: 0,
        cold_res_pct: 0,
        lightning_res_pct: 0,
        fire_res_pct: 0,
        flat_life: 0,
        inc_life_pct: 0,
        inc_mana_pct: 0,
        charm_slots: 0,
        choice_options: &[],
        is_multi_slot_tattoo: false,
        unconsumed_item_hint: Some("Talk to The Hooded One for final Book (+2 Passives -> 24 Total)!"),
    },
];

/// Individual choice keys for the 3 permanent Ancestral Tattoos in Act 4 Halls of the Dead.
pub const HALLS_TATTOO_TAWHOA_KEY: &str = "a4_halls_tattoo_1_tawhoa";
pub const HALLS_TATTOO_TASALIO_KEY: &str = "a4_halls_tattoo_2_tasalio";
pub const HALLS_TATTOO_NGAMAHU_KEY: &str = "a4_halls_tattoo_3_ngamahu";

pub const HALLS_TATTOO_TAWHOA_OPTIONS: [&str; 2] = ["+5 Dexterity", "+5% Lightning Res"];
pub const HALLS_TATTOO_TASALIO_OPTIONS: [&str; 2] = ["+5 Intelligence", "+5% Cold Res"];
pub const HALLS_TATTOO_NGAMAHU_OPTIONS: [&str; 2] = ["+5 Strength", "+5% Fire Res"];

/// Look up a `CampaignBuffSpec` by its canonical key (`<1 µs`).
pub fn find_campaign_buff_spec(key: &str) -> Option<&'static CampaignBuffSpec> {
    CAMPAIGN_PERMANENT_BUFFS.iter().find(|b| b.key == key)
}

/// Look up a `CampaignBuffSpec` matching `(act_id, entry_idx_in_act)` in `widgets::POE2_ACT_REWARDS`.
pub fn find_campaign_buff_by_act_entry(
    act_id: u8,
    entry_idx_in_act: usize,
) -> Option<&'static CampaignBuffSpec> {
    CAMPAIGN_PERMANENT_BUFFS
        .iter()
        .find(|b| b.act_id == act_id && b.entry_idx_in_act == entry_idx_in_act)
}

/// Upcoming Act / Interlude Boss elemental damage & survival callout stored in `.rodata`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActBossWarning {
    pub boss_name: &'static str,
    pub primary_elements: &'static [DamageElement],
    pub target_res_pct: i32,
    pub act_penalty_note: Option<&'static str>,
    pub survival_cue: &'static str,
}

/// Zero-alloc `.rodata` per-zone campaign compass hint, permanent buff link, and boss warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneCampaignMeta {
    pub zone_codes: &'static [&'static str],
    pub zone_name: &'static str,
    pub act_id: u8,
    pub compass_hint: &'static str,
    pub permanent_buff_key: Option<&'static str>,
    pub boss_warning: Option<ActBossWarning>,
}

/// Zero-alloc static campaign zone catalog across PoE2 Acts 1–4 + Interludes.
pub const STATIC_CAMPAIGN_ZONES: &[ZoneCampaignMeta] = &[
    // ── ACT 1 ──
    ZoneCampaignMeta {
        zone_codes: &["G1_town", "Clearfell Encampment"],
        zone_name: "Clearfell Encampment",
        act_id: 1,
        compass_hint: "Check vendors for +10% Move Speed boots & Resistance runes before heading north",
        permanent_buff_key: None,
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_2", "Clearfell"],
        zone_name: "Clearfell",
        act_id: 1,
        compass_hint: "Sweep north-central frost camp for Beira (+10% Cold Res); Grelwood exit is north-east",
        permanent_buff_key: Some("a1_clearfell_beira"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Beira of the Rotten Pack",
            primary_elements: &[DamageElement::Cold],
            target_res_pct: 35,
            act_penalty_note: None,
            survival_cue: "Sidestep frost nova ice spikes & clear surrounding wolves first",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_3", "Mud Burrow"],
        zone_name: "Mud Burrow",
        act_id: 1,
        compass_hint: "Follow narrow worm tunnels opposite the entrance to The Devourer lair",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "The Devourer",
            primary_elements: &[DamageElement::Chaos, DamageElement::PhysicalBleed],
            target_res_pct: 0,
            act_penalty_note: None,
            survival_cue: "Stay close to dodge tail sweep & roll laterally when it emerges from mud",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_4", "The Grelwood"],
        zone_name: "The Grelwood",
        act_id: 1,
        compass_hint: "Tag Tree of Souls waypoint in center; branch to Red Vale, Grim Tangle & Brambleghast",
        permanent_buff_key: None,
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_5", "The Red Vale"],
        zone_name: "The Red Vale",
        act_id: 1,
        compass_hint: "Activate 3 Rust Obelisks in a triangle loop & slay The Rust King for runed tools",
        permanent_buff_key: None,
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_6", "The Grim Tangle"],
        zone_name: "The Grim Tangle",
        act_id: 1,
        compass_hint: "Hug outer wall past fungal pods to reach Ervig & Cemetery of the Eternals",
        permanent_buff_key: None,
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_7", "Cemetery of the Eternals"],
        zone_name: "Cemetery of the Eternals",
        act_id: 1,
        compass_hint: "Clear both Mausoleum of the Praetor & Tomb of the Consort along outer edges, then Lachlann",
        permanent_buff_key: None,
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_8", "Mausoleum of the Praetor"],
        zone_name: "Mausoleum of the Praetor",
        act_id: 1,
        compass_hint: "Follow wide stone corridor quadrants to Draven's crypt arena",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Draven, the Eternal Praetor",
            primary_elements: &[DamageElement::Fire, DamageElement::PhysicalBleed],
            target_res_pct: 35,
            act_penalty_note: None,
            survival_cue: "Roll away from spirit cavalry charges & ground spirit explosions",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_9", "Tomb of the Consort"],
        zone_name: "Tomb of the Consort",
        act_id: 1,
        compass_hint: "Loop outer sarcophagus halls to Asinia's chamber",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Asinia, the Praetor's Consort",
            primary_elements: &[DamageElement::PhysicalBleed, DamageElement::Cold],
            target_res_pct: 35,
            act_penalty_note: None,
            survival_cue: "Escape bone-cage ring immediately before delayed death rune detonates",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_11", "Hunting Grounds"],
        zone_name: "Hunting Grounds",
        act_id: 1,
        compass_hint: "Hug zone border for Freythorn & Ogham Farmlands exits; Crowbell pit is interior",
        permanent_buff_key: Some("a1_hunting_grounds_crowbell"),
        boss_warning: Some(ActBossWarning {
            boss_name: "The Crowbell",
            primary_elements: &[DamageElement::PhysicalBleed],
            target_res_pct: 35,
            act_penalty_note: None,
            survival_cue: "Dodge wide bell-swing slams in the final narrow canyon arena",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_12", "Freythorn"],
        zone_name: "Freythorn",
        act_id: 1,
        compass_hint: "Complete 3 outer Ritual Altars first, then 4th Boss Altar for Gembloom Skull (+30 Spirit)",
        permanent_buff_key: Some("a1_freythorn_spirit"),
        boss_warning: Some(ActBossWarning {
            boss_name: "The King in the Mists",
            primary_elements: &[DamageElement::Chaos, DamageElement::Cold],
            target_res_pct: 40,
            act_penalty_note: None,
            survival_cue: "Red ritual debuff = STAND STILL to break; Purple debuff = KEEP MOVING",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_13", "Ogham Farmlands"],
        zone_name: "Ogham Farmlands",
        act_id: 1,
        compass_hint: "Search central crop-circle hut for Una's Lute (+2 Passives), then continue east to Village",
        permanent_buff_key: Some("a1_ogham_farmlands_lute"),
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_14", "Ogham Village"],
        zone_name: "Ogham Village",
        act_id: 1,
        compass_hint: "Grab Renly's Smithing Tools in side workshop (Salvage Bench), then climb north to Executioner",
        permanent_buff_key: Some("a1_ogham_village_salvage"),
        boss_warning: Some(ActBossWarning {
            boss_name: "The Executioner",
            primary_elements: &[DamageElement::Fire, DamageElement::PhysicalBleed],
            target_res_pct: 45,
            act_penalty_note: None,
            survival_cue: "Roll behind him before guillotine leap slam & clear reinforcement archers",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_15", "The Manor Ramparts"],
        zone_name: "The Manor Ramparts",
        act_id: 1,
        compass_hint: "Follow outer castle battlements U-turn into Ogham Manor — prepare Cold Res for Geonor!",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Count Geonor (Upcoming in Ogham Manor)",
            primary_elements: &[DamageElement::Cold, DamageElement::PhysicalBleed],
            target_res_pct: 50,
            act_penalty_note: None,
            survival_cue: "Pre-equip ≥50% Cold Res + Thawing/Staunching Charm before descending Manor",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G1_16", "Ogham Manor"],
        zone_name: "Ogham Manor",
        act_id: 1,
        compass_hint: "Slay Candlemass on Floor 1 (+20 Max Life), then descend 3 floors via grand stairs to Geonor",
        permanent_buff_key: Some("a1_ogham_manor_candlemass"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Count Geonor",
            primary_elements: &[DamageElement::Cold, DamageElement::PhysicalBleed],
            target_res_pct: 50,
            act_penalty_note: None,
            survival_cue: "Target ≥50% Cold Res + Thawing/Staunching Charm; roll on mist verse end & dodge red blood beams",
        }),
    },
    // ── ACT 2 ──
    ZoneCampaignMeta {
        zone_codes: &["G2_town", "The Ardura Caravan"],
        zone_name: "The Ardura Caravan",
        act_id: 2,
        compass_hint: "Use Desert Map table on caravan deck to steer to each Vastiri landmark",
        permanent_buff_key: None,
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G2_1", "Vastiri Outskirts"],
        zone_name: "Vastiri Outskirts",
        act_id: 2,
        compass_hint: "Follow cliff wall north-east to Rathbreaker's ridge",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Rathbreaker",
            primary_elements: &[DamageElement::PhysicalBleed],
            target_res_pct: 50,
            act_penalty_note: None,
            survival_cue: "Fight on the upper plateau so cliff-top spear throwers don't volley you",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G2_3", "Mawdun Mine"],
        zone_name: "Mawdun Mine",
        act_id: 2,
        compass_hint: "Follow minecart rails down to Rudja, the Dread Engineer",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Rudja, the Dread Engineer",
            primary_elements: &[DamageElement::Fire],
            target_res_pct: 55,
            act_penalty_note: None,
            survival_cue: "Target ≥55% Fire Res; never kite into oil-bomb clusters when she ignites fuse",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G2_4", "Traitor's Passage"],
        zone_name: "Traitor's Passage",
        act_id: 2,
        compass_hint: "Follow glowing yellow paper seals to Balbala (drops Djinn Barya for 1st Ascendancy!)",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Balbala, the Traitor",
            primary_elements: &[DamageElement::Chaos, DamageElement::Fire],
            target_res_pct: 55,
            act_penalty_note: None,
            survival_cue: "Step onto her hidden shadow in poison gas phase immediately to cancel room DoT",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G2_6", "Keth"],
        zone_name: "Keth",
        act_id: 2,
        compass_hint: "Search circular sunken pit for Kabala (+2 Passives & Clan Relic); Lost City exit is opposite",
        permanent_buff_key: Some("a2_keth_kabala"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Kabala, Constrictor Queen",
            primary_elements: &[DamageElement::Chaos, DamageElement::PhysicalBleed],
            target_res_pct: 55,
            act_penalty_note: None,
            survival_cue: "Break bone-wall constriction gap quickly before her venom barrage fires",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G2_8", "Buried Shrines"],
        zone_name: "Buried Shrines",
        act_id: 2,
        compass_hint: "Descend main temple hall to Azarian, the Forsaken Son",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Azarian, the Forsaken Son",
            primary_elements: &[DamageElement::Fire],
            target_res_pct: 60,
            act_penalty_note: None,
            survival_cue: "Preserve corner water urns early so you have safe ground from burning floor",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G2_10", "The Bone Pits"],
        zone_name: "The Bone Pits",
        act_id: 2,
        compass_hint: "Farm Sun Clan Relic from bone raiders & slay Ekbab + Iktab evenly together",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Iktab & Ekbab",
            primary_elements: &[DamageElement::Lightning, DamageElement::PhysicalBleed],
            target_res_pct: 60,
            act_penalty_note: None,
            survival_cue: "Kill mammoth Ekbab first if melee, or whittle both together before enrage",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G2_11", "Valley of the Titans"],
        zone_name: "Valley of the Titans",
        act_id: 2,
        compass_hint: "Place both Clan Relics in central medallion (+1 Charm buff) & touch 3 seals to open Titan Grotto",
        permanent_buff_key: Some("a2_valley_titans_ancient_vows"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Zalmarath, the Colossus (Titan Grotto)",
            primary_elements: &[DamageElement::Fire, DamageElement::PhysicalBleed],
            target_res_pct: 60,
            act_penalty_note: None,
            survival_cue: "Hide behind the embedded stone dagger when his chest core glows bright orange",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G2_13", "Deshar"],
        zone_name: "Deshar",
        act_id: 2,
        compass_hint: "Loot Final Letter off fallen knight near ruined towers -> return to Shambrin (+2 Passives)",
        permanent_buff_key: Some("a2_deshar_final_letter"),
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G2_15", "Spires of Deshar", "The Spires of Deshar"],
        zone_name: "Spires of Deshar",
        act_id: 2,
        compass_hint: "Click Sisters of Garukhan Shrine (+10% Lightning Res) before fighting Torvian at summit",
        permanent_buff_key: Some("a2_spires_garukhan"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Jamanra (Upcoming on Dreadnought)",
            primary_elements: &[DamageElement::Lightning, DamageElement::PhysicalBleed],
            target_res_pct: 65,
            act_penalty_note: None,
            survival_cue: "Grab Garukhan Shrine (+10% Light Res) & push ≥65% Lightning Res before Dreadnought",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &[
            "G2_16",
            "G2_17",
            "The Dreadnought",
            "The Dreadnought Vanguard",
        ],
        zone_name: "The Dreadnought Vanguard",
        act_id: 2,
        compass_hint: "Advance straight across boarding ramps bow-to-stern to Jamanra's command carriage",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Jamanra, the Abomination",
            primary_elements: &[DamageElement::Lightning, DamageElement::PhysicalBleed],
            target_res_pct: 65,
            act_penalty_note: None,
            survival_cue: "Target ≥65% Lightning Res; stand behind Asala's shield in sandstorm & weave between lightning pylons",
        }),
    },
    // ── ACT 3 ──
    ZoneCampaignMeta {
        zone_codes: &["G3_town", "Ziggurat Encampment"],
        zone_name: "Ziggurat Encampment",
        act_id: 3,
        compass_hint: "Turn in Corpse-Snake Venom to Servi & disenchant spare rares for Regal Shards",
        permanent_buff_key: None,
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_2", "Jungle Ruins"],
        zone_name: "Jungle Ruins",
        act_id: 3,
        compass_hint: "Find Venom Crypts side entrance near waypoint & slay Mighty Silverfist (+2 Passives)",
        permanent_buff_key: Some("a3_jungle_ruins_silverfist"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Mighty Silverfist",
            primary_elements: &[DamageElement::PhysicalBleed],
            target_res_pct: 60,
            act_penalty_note: None,
            survival_cue: "Roll THROUGH his torso—never backwards—during his 3-hit stone pillar roll slam",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_3", "The Venom Crypts"],
        zone_name: "The Venom Crypts",
        act_id: 3,
        compass_hint: "Loot Corpse-Snake Venom from deep sarcophagus -> Servi grants IRREVERSIBLE Draught buff",
        permanent_buff_key: Some("a3_venom_crypts_draught"),
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_5", "The Azak Bog"],
        zone_name: "The Azak Bog",
        act_id: 3,
        compass_hint: "Hug north/east wooden totems to Ignagduk's ritual circle (+30 Spirit Gemcrust Skull)",
        permanent_buff_key: Some("a3_azak_bog_spirit"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Ignagduk, the Bog Witch",
            primary_elements: &[DamageElement::Fire, DamageElement::Chaos],
            target_res_pct: 65,
            act_penalty_note: None,
            survival_cue: "Target ≥65% Fire Res; break a bone wall segment to escape fiery broom corridor sweep",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_6", "Chimeral Wetlands"],
        zone_name: "Chimeral Wetlands",
        act_id: 3,
        compass_hint: "Tag Trial of Chaos temple door & defeat Xyclucian to enter Jiquani's Machinarium",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Xyclucian, the Chimera",
            primary_elements: &[
                DamageElement::Fire,
                DamageElement::Cold,
                DamageElement::Lightning,
            ],
            target_res_pct: 65,
            act_penalty_note: None,
            survival_cue: "Stand behind stone pillars when it perches so it crashes down stunned",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_7", "Jiquani's Machinarium"],
        zone_name: "Jiquani's Machinarium",
        act_id: 3,
        compass_hint: "Socket Small Soul Cores into side doors to reach Blackjaw (+10% Fire Res) & Sanctum",
        permanent_buff_key: Some("a3_machinarium_blackjaw"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Blackjaw, the Remnant",
            primary_elements: &[DamageElement::Fire, DamageElement::PhysicalBleed],
            target_res_pct: 65,
            act_penalty_note: None,
            survival_cue: "Target ≥65% Fire Res; stay in close melee arc to bait predictable 3-chop combo",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_10", "The Molten Vault"],
        zone_name: "The Molten Vault",
        act_id: 3,
        compass_hint: "Pull forge sluice lever & descend lift to Mektul (unlocks Reforging Bench)",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Mektul, the Forgemaster",
            primary_elements: &[DamageElement::Fire],
            target_res_pct: 70,
            act_penalty_note: None,
            survival_cue: "Cap Fire Res & burst him while he walks slowly through molten gold stream",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_12", "Temple of Kopec"],
        zone_name: "Temple of Kopec",
        act_id: 3,
        compass_hint: "Climb 3 pyramid levels sticking strictly to shadowed corners to avoid sun burn",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Ketzuli, High Priest of the Sun",
            primary_elements: &[DamageElement::Fire],
            target_res_pct: 70,
            act_penalty_note: None,
            survival_cue: "Cap Fire Res; sprint diagonally across arena during central solar beam sweep",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_13", "Utzaal"],
        zone_name: "Utzaal",
        act_id: 3,
        compass_hint: "Follow main Vaal boulevard to Viper Napuatzi's legion square, then north into Aggorat",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Viper Napuatzi",
            primary_elements: &[DamageElement::Chaos, DamageElement::Lightning],
            target_res_pct: 65,
            act_penalty_note: None,
            survival_cue: "Bring Anti-Poison Charm + ≥65% Lightning Res; watch soldier shield glows to dodge spear volleys",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_14", "Aggorat"],
        zone_name: "Aggorat",
        act_id: 3,
        compass_hint: "Farm Sacrificial Heart off Vaal cultists & stab it on blood altar (+2 Passives) before Black Chambers",
        permanent_buff_key: Some("a3_aggorat_sacrificial_heart"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Doryani (Upcoming in Black Chambers)",
            primary_elements: &[
                DamageElement::Lightning,
                DamageElement::Fire,
                DamageElement::Chaos,
            ],
            target_res_pct: 68,
            act_penalty_note: None,
            survival_cue: "Finish Sacrificial Heart (+2 Passives) & balance All Ele Res ≥68% before Black Chambers",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G3_15", "The Black Chambers"],
        zone_name: "The Black Chambers",
        act_id: 3,
        compass_hint: "Spiral inward through 3 Vaal laboratory rings to Doryani's central cradle",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Doryani, Royal Thaumaturge",
            primary_elements: &[
                DamageElement::Lightning,
                DamageElement::Fire,
                DamageElement::Chaos,
            ],
            target_res_pct: 70,
            act_penalty_note: None,
            survival_cue: "Target ≥70% All Ele Res; orbit close to mech legs during rotating tri-laser sweep",
        }),
    },
    // ── ACT 4 (-30% Elemental Resistance Penalty!) ──
    ZoneCampaignMeta {
        zone_codes: &["G4_town", "Kingsmarch"],
        zone_name: "Kingsmarch",
        act_id: 4,
        compass_hint: "NOTICE: Act 4 applies -30% Elemental Res penalty! Re-cap Fire/Cold/Light Res before sailing",
        permanent_buff_key: None,
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G4_1", "Isle of Kin"],
        zone_name: "Isle of Kin",
        act_id: 4,
        compass_hint: "Push inland ridge to slay The Blind Beast (+2 Weapon Set Passives) & enter Volcanic Warrens",
        permanent_buff_key: Some("a4_isle_of_kin_blind_beast"),
        boss_warning: Some(ActBossWarning {
            boss_name: "The Blind Beast",
            primary_elements: &[DamageElement::Lightning, DamageElement::PhysicalBleed],
            target_res_pct: 75,
            act_penalty_note: Some("Act 4 -30% Ele Res penalty active"),
            survival_cue: "Cap 75% Lightning Res after -30% penalty; dodge sonic ground shockwaves",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G4_2", "Volcanic Warrens"],
        zone_name: "Volcanic Warrens",
        act_id: 4,
        compass_hint: "Descend magma caverns to Krutog, Lord of Kin",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Krutog, Lord of Kin",
            primary_elements: &[DamageElement::Fire, DamageElement::PhysicalBleed],
            target_res_pct: 75,
            act_penalty_note: Some("Act 4 -30% Ele Res penalty active"),
            survival_cue: "Cap 75% Fire Res after -30% penalty; step clear of magma geyser fissures",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G4_3", "Journey's End"],
        zone_name: "Journey's End",
        act_id: 4,
        compass_hint: "Push through dark mist shore & defeat Omniphobia (+2 Weapon Set Passives)",
        permanent_buff_key: Some("a4_journeys_end_omniphobia"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Omniphobia",
            primary_elements: &[DamageElement::Chaos, DamageElement::PhysicalBleed],
            target_res_pct: 75,
            act_penalty_note: Some("Act 4 -30% Ele Res penalty active"),
            survival_cue: "Bring positive Chaos Res & side-roll heavy overhead fear cleave",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G4_4", "Eye of Hinekora"],
        zone_name: "Eye of Hinekora",
        act_id: 4,
        compass_hint: "Reach Navali's Rest shrine for permanent +5% Increased Maximum Mana, then enter Halls of the Dead",
        permanent_buff_key: Some("a4_eye_hinekora_mana"),
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G4_5", "Halls of the Dead"],
        zone_name: "Halls of the Dead",
        act_id: 4,
        compass_hint: "Win all 3 Ancestral Trials (Tawhoa, Tasalio, Ngamahu) for 3× permanent Attr or +5% Res Tattoos",
        permanent_buff_key: Some("a4_halls_of_the_dead_tattoos"),
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G4_6", "Trail of the Ancestors"],
        zone_name: "Trail of the Ancestors",
        act_id: 4,
        compass_hint: "Complete Yama the White & Hinekora encounter for +2 Weapon Set Passives",
        permanent_buff_key: Some("a4_trail_ancestors_yama"),
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G4_7", "Abandoned Prison"],
        zone_name: "Abandoned Prison",
        act_id: 4,
        compass_hint: "Claim Goddess of Justice (+30% Life or Mana Flask Recov.) & pull ballista bolts in Prisoner fight",
        permanent_buff_key: Some("a4_abandoned_prison_goddess"),
        boss_warning: Some(ActBossWarning {
            boss_name: "The Prisoner",
            primary_elements: &[DamageElement::Cold, DamageElement::PhysicalBleed],
            target_res_pct: 75,
            act_penalty_note: Some("Act 4 -30% Ele Res penalty active"),
            survival_cue: "Cap 75% Cold Res; fire arena ballistas when he regenerates at 50% / 25% HP",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G4_8", "Whakapanu Island"],
        zone_name: "Whakapanu Island",
        act_id: 4,
        compass_hint: "Slay Great White One on eastern reef -> pick Kaom (+30% Defences) or Rakiata Tribal Medicine",
        permanent_buff_key: Some("a4_whakapanu_lesson"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Diamora, Song of Death (Singing Caverns)",
            primary_elements: &[DamageElement::Cold, DamageElement::PhysicalBleed],
            target_res_pct: 75,
            act_penalty_note: Some("Act 4 -30% Ele Res penalty active"),
            survival_cue: "Turn away or break line-of-sight during Siren petrification gaze",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G4_10", "Ngakanu", "Heart of the Tribe"],
        zone_name: "Heart of the Tribe",
        act_id: 4,
        compass_hint: "Push straight up bloody village steps into Heart of the Tribe for Act 4 boss Tavakai",
        permanent_buff_key: None,
        boss_warning: Some(ActBossWarning {
            boss_name: "Tavakai, Chieftain",
            primary_elements: &[DamageElement::Fire, DamageElement::PhysicalBleed],
            target_res_pct: 75,
            act_penalty_note: Some("Act 4 -30% Ele Res penalty active"),
            survival_cue: "Cap 75% Fire Res AFTER -30% Act 4 penalty; roll sideways out of Tukohama jade fissure slams",
        }),
    },
    // ── INTERLUDES (TRANSITION TO ENDGAME) ──
    ZoneCampaignMeta {
        zone_codes: &["G5_1", "Wolvenhold", "Wolvenhold (Interlude 1)"],
        zone_name: "Wolvenhold (Interlude 1)",
        act_id: 5,
        compass_hint: "Ascend keep courtyard to Oswin, the Dread Warden (+2 Weapon Set Passives)",
        permanent_buff_key: Some("a5_wolvenhold_passives"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Oswin, the Dread Warden",
            primary_elements: &[
                DamageElement::Cold,
                DamageElement::Fire,
                DamageElement::PhysicalBleed,
            ],
            target_res_pct: 75,
            act_penalty_note: Some("Endgame resistance cap required"),
            survival_cue: "Cap 75% Cold & Fire Res; dodge frost-fire cross beams before closing in",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G5_2", "Khari Crossing", "Khari Crossing (Interlude 2)"],
        zone_name: "Khari Crossing (Interlude 2)",
        act_id: 5,
        compass_hint: "Collect desert seals for Molten One's Gift (+5% Increased Maximum Life)",
        permanent_buff_key: Some("a5_khari_crossing_life"),
        boss_warning: Some(ActBossWarning {
            boss_name: "Akthi & Anundr",
            primary_elements: &[DamageElement::PhysicalBleed, DamageElement::Fire],
            target_res_pct: 75,
            act_penalty_note: Some("Endgame resistance cap required"),
            survival_cue: "Equip Staunching Charm & avoid standing between twin burrow tremors",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G5_3", "Howling Caves", "Howling Caves (Interlude 3)"],
        zone_name: "Howling Caves (Interlude 3)",
        act_id: 5,
        compass_hint: "Follow frozen cavern ridge to Slay The Abominable Yeti (+2 Weapon Set Passives)",
        permanent_buff_key: Some("a5_howling_caves_yeti"),
        boss_warning: Some(ActBossWarning {
            boss_name: "The Abominable Yeti",
            primary_elements: &[DamageElement::Cold, DamageElement::PhysicalBleed],
            target_res_pct: 75,
            act_penalty_note: Some("Endgame resistance cap required"),
            survival_cue: "Cap 75% Cold Res + Thawing Charm; roll past icicle ceiling collapse",
        }),
    },
    ZoneCampaignMeta {
        zone_codes: &["G5_4", "Blighted Crypt", "Blighted Crypt / Templar"],
        zone_name: "Blighted Crypt / Templar",
        act_id: 5,
        compass_hint: "Complete corrupt altar encounter for final Gemcrust Skull (+40 Spirit -> 100 Total!)",
        permanent_buff_key: Some("a5_blighted_crypt_spirit"),
        boss_warning: None,
    },
    ZoneCampaignMeta {
        zone_codes: &["G5_town", "Ziggurat Refuge", "The Hooded One"],
        zone_name: "Ziggurat Refuge",
        act_id: 5,
        compass_hint: "Speak to The Hooded One for final +2 Passives (24/24) & open your first Endgame Waystone!",
        permanent_buff_key: Some("a5_hooded_one_endgame"),
        boss_warning: None,
    },
];

/// Resolved campaign metadata for a live `Client.txt` zone, including Cruel (`area_level >= 45`) scaling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedZoneCampaignMeta {
    pub meta: &'static ZoneCampaignMeta,
    pub is_cruel_or_lategame: bool,
    pub effective_target_res_pct: Option<i32>,
}

/// Zero-alloc `<2 µs` campaign zone metadata lookup by `zone_code` or `zone_name` + optional `area_level`.
pub fn lookup_zone_campaign_meta(
    zone_code_or_name: &str,
    area_level: Option<u32>,
) -> Option<ResolvedZoneCampaignMeta> {
    let q = zone_code_or_name.trim();
    if q.is_empty() {
        return None;
    }
    let clean_q = q
        .strip_prefix("Cruel ")
        .unwrap_or(q)
        .trim();

    let hit = STATIC_CAMPAIGN_ZONES.iter().find(|z| {
        z.zone_name.eq_ignore_ascii_case(clean_q)
            || z.zone_codes
                .iter()
                .any(|c| c.eq_ignore_ascii_case(q) || c.eq_ignore_ascii_case(clean_q))
    })?;

    let is_cruel = area_level.is_some_and(|lvl| lvl >= 45 && hit.act_id <= 3)
        || q.len() >= 6 && q[..6].eq_ignore_ascii_case("cruel ");
    let effective_target_res_pct = hit.boss_warning.map(|bw| {
        if is_cruel {
            bw.target_res_pct.max(75)
        } else {
            bw.target_res_pct
        }
    });

    Some(ResolvedZoneCampaignMeta {
        meta: hit,
        is_cruel_or_lategame: is_cruel,
        effective_target_res_pct,
    })
}

/// Computed resistance shortfall against an `ActBossWarning` when player resistances are known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BossResistDeficit {
    pub element: DamageElement,
    pub current_res_pct: i32,
    pub target_res_pct: i32,
    pub deficit_pct: i32,
    pub stash_patch_hint: &'static str,
    pub summary_line: String,
}

/// Compute elemental/chaos resistance deficits against `warning` given optional `(fire, cold, light, chaos)`
/// player resistance totals (`<1 µs`).
pub fn compute_boss_resist_deficits(
    warning: &ActBossWarning,
    effective_target_override: Option<i32>,
    player_resists: Option<(i32, i32, i32, i32)>,
) -> Vec<BossResistDeficit> {
    let Some((fire, cold, light, chaos)) = player_resists else {
        return Vec::new();
    };
    let ele_target = effective_target_override.unwrap_or(warning.target_res_pct);
    // Chaos resistance target scales realistically in PoE2 (0% early campaign, 20% mid/late campaign)
    let chaos_target = if ele_target >= 75 {
        25
    } else if ele_target >= 65 {
        10
    } else {
        0
    };

    let mut out = Vec::new();
    for &elem in warning.primary_elements {
        let (cur, tgt) = match elem {
            DamageElement::Fire => (fire, ele_target),
            DamageElement::Cold => (cold, ele_target),
            DamageElement::Lightning => (light, ele_target),
            DamageElement::Chaos => (chaos, chaos_target),
            DamageElement::PhysicalBleed => continue,
        };
        if cur < tgt {
            let deficit = tgt - cur;
            let patch = elem.stash_patch_hint();
            out.push(BossResistDeficit {
                element: elem,
                current_res_pct: cur,
                target_res_pct: tgt,
                deficit_pct: deficit,
                stash_patch_hint: patch,
                summary_line: format!(
                    "Your {} Res: {}% -> +{}% short ({})",
                    elem.label(),
                    cur,
                    deficit,
                    patch
                ),
            });
        }
    }
    out
}

/// Earned permanent buff totals for a character across all 27 campaign rewards.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EarnedBuffTotals {
    pub completed_count: usize,
    pub total_count: usize,
    pub earned_spirit: u32,
    pub max_spirit: u32,
    pub earned_passives: u32,
    pub max_passives: u32,
    pub cold_res_pct: i32,
    pub lightning_res_pct: i32,
    pub fire_res_pct: i32,
    pub flat_life: u32,
    pub inc_life_pct: u32,
    pub inc_mana_pct: u32,
    pub charm_slots: u32,
    pub salvaging_bench_unlocked: bool,
}

impl EarnedBuffTotals {
    /// Concise header summary matching `Operate` UI bar:
    /// `"Spirit: 60 / 100 · Passives: 14 / 24 · Res: Cold ✓ Light ✓ Fire ○"`
    pub fn compact_summary_bar(&self) -> String {
        let c_mark = if self.cold_res_pct >= 10 { "✓" } else { "○" };
        let l_mark = if self.lightning_res_pct >= 10 {
            "✓"
        } else {
            "○"
        };
        let f_mark = if self.fire_res_pct >= 10 { "✓" } else { "○" };
        format!(
            "Spirit: {} / {} · Passives: {} / {} · Res: Cold {c_mark} Light {l_mark} Fire {f_mark}",
            self.earned_spirit, self.max_spirit, self.earned_passives, self.max_passives
        )
    }
}

/// Per-character persistent campaign completion, irreversible choices, and Act split times.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterCampaignState {
    pub character_name: String,
    pub class_name: Option<String>,
    /// Canonical `CampaignBuffSpec::key` entries ticked complete (`0..=27`).
    pub completed_buff_keys: BTreeSet<String>,
    /// Persisted irreversible/swappable choice selections (`buff_key -> chosen_label`), including
    /// `a2_valley_titans_ancient_vows`, `a3_venom_crypts_draught`, `a4_abandoned_prison_goddess`,
    /// `a4_whakapanu_lesson`, and the 3 Halls of the Dead Tattoos (`a4_halls_tattoo_1..=3`).
    pub selected_choices: BTreeMap<String, String>,
    /// Accumulated active play time (seconds) per Act (`[Act 1, Act 2, Act 3, Act 4, Interludes]`).
    pub act_split_secs: [f64; 5],
    /// Non-modal inventory reminder when leaving a Skull/Book zone before ticking completion.
    pub unconsumed_item_reminder: Option<String>,
    /// Last detected campaign Act (`1..=5`, `0` = unknown/endgame).
    pub current_act_id: u8,
    /// Last visited campaign zone name for detecting Skull/Book town transitions.
    pub last_zone_name: Option<String>,
    /// Buff key from the most recently visited reward zone not yet marked complete.
    pub pending_consumable_buff_key: Option<String>,
}

impl CharacterCampaignState {
    pub fn is_buff_completed(&self, buff_key: &str) -> bool {
        self.completed_buff_keys.contains(buff_key)
    }

    /// Toggle completion of `buff_key`. Clears any matching `unconsumed_item_reminder` when ticked.
    pub fn toggle_buff(&mut self, buff_key: &str) -> bool {
        let now_done = if self.completed_buff_keys.contains(buff_key) {
            self.completed_buff_keys.remove(buff_key);
            false
        } else {
            self.completed_buff_keys.insert(buff_key.to_string());
            true
        };
        if now_done && self.pending_consumable_buff_key.as_deref() == Some(buff_key) {
            self.pending_consumable_buff_key = None;
            self.unconsumed_item_reminder = None;
        }
        now_done
    }

    /// Record a permanent/swappable choice for `choice_key` and automatically mark its parent buff complete
    /// (for the 3 Halls of the Dead Tattoos, marks `a4_halls_of_the_dead_tattoos` complete once all 3 are chosen).
    pub fn select_choice(&mut self, choice_key: &str, chosen_option: &str) {
        let clean = chosen_option.trim();
        if clean.is_empty() {
            self.selected_choices.remove(choice_key);
            return;
        }
        self.selected_choices
            .insert(choice_key.to_string(), clean.to_string());

        if matches!(
            choice_key,
            HALLS_TATTOO_TAWHOA_KEY | HALLS_TATTOO_TASALIO_KEY | HALLS_TATTOO_NGAMAHU_KEY
        ) {
            let t1 = self.selected_choices.get(HALLS_TATTOO_TAWHOA_KEY);
            let t2 = self.selected_choices.get(HALLS_TATTOO_TASALIO_KEY);
            let t3 = self.selected_choices.get(HALLS_TATTOO_NGAMAHU_KEY);
            let all_three_picked = t1.is_some() && t2.is_some() && t3.is_some();
            let mut parts = Vec::new();
            if let Some(v) = t1 {
                parts.push(format!("T1: {v}"));
            }
            if let Some(v) = t2 {
                parts.push(format!("T2: {v}"));
            }
            if let Some(v) = t3 {
                parts.push(format!("T3: {v}"));
            }
            self.selected_choices.insert(
                "a4_halls_of_the_dead_tattoos".to_string(),
                parts.join(" · "),
            );
            if all_three_picked {
                self.completed_buff_keys
                    .insert("a4_halls_of_the_dead_tattoos".to_string());
                if self.pending_consumable_buff_key.as_deref()
                    == Some("a4_halls_of_the_dead_tattoos")
                {
                    self.pending_consumable_buff_key = None;
                    self.unconsumed_item_reminder = None;
                }
            }
        } else if find_campaign_buff_spec(choice_key).is_some() {
            self.completed_buff_keys.insert(choice_key.to_string());
            if self.pending_consumable_buff_key.as_deref() == Some(choice_key) {
                self.pending_consumable_buff_key = None;
                self.unconsumed_item_reminder = None;
            }
        }
    }

    /// Record one of the 3 Act 4 Halls of the Dead Tattoo choices (`trial_slot` = `1..=3`).
    pub fn select_halls_tattoo(&mut self, trial_slot: u8, chosen_option: &str) {
        let key = match trial_slot {
            1 => HALLS_TATTOO_TAWHOA_KEY,
            2 => HALLS_TATTOO_TASALIO_KEY,
            3 => HALLS_TATTOO_NGAMAHU_KEY,
            _ => return,
        };
        self.select_choice(key, chosen_option);
    }

    /// Compute earned Spirit, Passives, Elemental Resistances (including +5% Res Tattoos!), and Life/Mana buffs.
    pub fn earned_totals(&self) -> EarnedBuffTotals {
        let mut tot = EarnedBuffTotals {
            completed_count: 0,
            total_count: CAMPAIGN_PERMANENT_BUFFS.len(),
            earned_spirit: 0,
            max_spirit: MAX_CAMPAIGN_SPIRIT,
            earned_passives: 0,
            max_passives: MAX_CAMPAIGN_PASSIVES,
            cold_res_pct: 0,
            lightning_res_pct: 0,
            fire_res_pct: 0,
            flat_life: 0,
            inc_life_pct: 0,
            inc_mana_pct: 0,
            charm_slots: 0,
            salvaging_bench_unlocked: false,
        };

        for spec in &CAMPAIGN_PERMANENT_BUFFS {
            if self.completed_buff_keys.contains(spec.key) {
                tot.completed_count += 1;
                tot.earned_spirit += spec.spirit;
                tot.earned_passives += spec.passive_points;
                tot.cold_res_pct += spec.cold_res_pct;
                tot.lightning_res_pct += spec.lightning_res_pct;
                tot.fire_res_pct += spec.fire_res_pct;
                tot.flat_life += spec.flat_life;
                tot.inc_life_pct += spec.inc_life_pct;
                tot.inc_mana_pct += spec.inc_mana_pct;
                tot.charm_slots += spec.charm_slots;
                if spec.key == "a1_ogham_village_salvage" {
                    tot.salvaging_bench_unlocked = true;
                }
            }
        }

        // Add any +5% Elemental Resistance Tattoos selected in Act 4 Halls of the Dead
        if self
            .selected_choices
            .get(HALLS_TATTOO_TAWHOA_KEY)
            .is_some_and(|v| v.to_ascii_lowercase().contains("light"))
        {
            tot.lightning_res_pct += 5;
        }
        if self
            .selected_choices
            .get(HALLS_TATTOO_TASALIO_KEY)
            .is_some_and(|v| v.to_ascii_lowercase().contains("cold"))
        {
            tot.cold_res_pct += 5;
        }
        if self
            .selected_choices
            .get(HALLS_TATTOO_NGAMAHU_KEY)
            .is_some_and(|v| v.to_ascii_lowercase().contains("fire"))
        {
            tot.fire_res_pct += 5;
        }

        tot
    }

    /// Return all uncompleted permanent buffs for `act_id` (`1..=5`, or `0` for all Acts).
    pub fn uncompleted_buffs_for_act(&self, act_id: u8) -> Vec<&'static CampaignBuffSpec> {
        CAMPAIGN_PERMANENT_BUFFS
            .iter()
            .filter(|b| (act_id == 0 || b.act_id == act_id) && !self.is_buff_completed(b.key))
            .collect()
    }

    /// Add elapsed seconds to `act_id` (`1..=5`) split timer.
    pub fn add_act_split_secs(&mut self, act_id: u8, secs: f64) {
        if (1..=5).contains(&act_id) && secs.is_finite() && secs > 0.0 {
            self.act_split_secs[(act_id - 1) as usize] += secs;
        }
    }

    pub fn total_campaign_split_secs(&self) -> f64 {
        self.act_split_secs.iter().sum()
    }
}

/// Multi-character Campaign Progress Store (`~/.config/exalted-ui/campaign_progress.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CampaignProgressStore {
    pub active_character: String,
    pub characters: BTreeMap<String, CharacterCampaignState>,
}

pub fn campaign_progress_path() -> PathBuf {
    config_dir().join("campaign_progress.json")
}

pub fn load_campaign_progress() -> CampaignProgressStore {
    let path = campaign_progress_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(store) = serde_json::from_str::<CampaignProgressStore>(&raw) {
            return store;
        }
    }
    CampaignProgressStore::default()
}

pub fn save_campaign_progress(store: &CampaignProgressStore) -> Result<()> {
    ensure_dirs()?;
    fs::write(
        campaign_progress_path(),
        serde_json::to_string_pretty(store)?,
    )?;
    Ok(())
}

impl CampaignProgressStore {
    fn resolve_key(&self, char_name: Option<&str>) -> String {
        let candidate = char_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let act = self.active_character.trim();
                if act.is_empty() {
                    "default"
                } else {
                    act
                }
            });
        candidate.to_string()
    }

    pub fn state_for(&self, char_name: Option<&str>) -> Option<&CharacterCampaignState> {
        let key = self.resolve_key(char_name);
        self.characters.get(&key)
    }

    pub fn state_for_mut(&mut self, char_name: Option<&str>) -> &mut CharacterCampaignState {
        let key = self.resolve_key(char_name);
        if self.active_character.trim().is_empty() && key != "default" {
            self.active_character = key.clone();
        }
        self.characters
            .entry(key.clone())
            .or_insert_with(|| CharacterCampaignState {
                character_name: key,
                ..Default::default()
            })
    }

    pub fn set_active_character(&mut self, char_name: &str, class_name: Option<&str>) {
        let clean = char_name.trim();
        if clean.is_empty() {
            return;
        }
        self.active_character = clean.to_string();
        let st = self.state_for_mut(Some(clean));
        if let Some(cls) = class_name.map(str::trim).filter(|s| !s.is_empty()) {
            st.class_name = Some(cls.to_string());
        }
    }

    /// Update campaign tracker on `Client.txt` zone transition:
    /// - Updates `current_act_id` and `last_zone_name`
    /// - Tracks pending consumable Skull/Book rewards when entering a reward zone, and triggers
    ///   `unconsumed_item_reminder` if the player returns to Town/Encampment without ticking it!
    pub fn on_zone_entered(
        &mut self,
        char_name: Option<&str>,
        zone_code_or_name: &str,
        area_level: Option<u32>,
    ) -> Option<ResolvedZoneCampaignMeta> {
        let resolved = lookup_zone_campaign_meta(zone_code_or_name, area_level);
        let st = self.state_for_mut(char_name);
        let is_town = crate::runs::is_safe_town_or_hideout(zone_code_or_name, zone_code_or_name);

        if is_town {
            if let Some(ref pending_key) = st.pending_consumable_buff_key.clone() {
                if !st.is_buff_completed(pending_key) {
                    if let Some(spec) = find_campaign_buff_spec(pending_key) {
                        if let Some(hint) = spec.unconsumed_item_hint {
                            st.unconsumed_item_reminder = Some(hint.to_string());
                        }
                    }
                }
            }
        }

        if let Some(res) = resolved {
            st.current_act_id = res.meta.act_id;
            st.last_zone_name = Some(res.meta.zone_name.to_string());
            if let Some(bkey) = res.meta.permanent_buff_key {
                if !st.is_buff_completed(bkey) {
                    if let Some(spec) = find_campaign_buff_spec(bkey) {
                        if spec.unconsumed_item_hint.is_some() {
                            st.pending_consumable_buff_key = Some(bkey.to_string());
                        }
                    }
                }
            }
        }

        resolved
    }

    pub fn dismiss_unconsumed_reminder(&mut self, char_name: Option<&str>) {
        let st = self.state_for_mut(char_name);
        st.unconsumed_item_reminder = None;
        st.pending_consumable_buff_key = None;
    }
}

/// Lightweight in-memory Act split stopwatch feeding `CharacterCampaignState::act_split_secs`.
#[derive(Debug, Clone, Default)]
pub struct CampaignSplitTimer {
    pub active_act_id: Option<u8>,
    segment_started: Option<Instant>,
    pub is_paused: bool,
}

impl CampaignSplitTimer {
    /// Flush elapsed time into `store` and switch to `next_act_id` (`1..=5`, or `None` for Endgame/AFK).
    pub fn transition_act(
        &mut self,
        store: &mut CampaignProgressStore,
        char_name: Option<&str>,
        next_act_id: Option<u8>,
    ) {
        self.flush(store, char_name);
        self.active_act_id = next_act_id.filter(|a| (1..=5).contains(a));
        if self.active_act_id.is_some() && !self.is_paused {
            self.segment_started = Some(Instant::now());
        } else {
            self.segment_started = None;
        }
    }

    pub fn set_paused(
        &mut self,
        store: &mut CampaignProgressStore,
        char_name: Option<&str>,
        paused: bool,
    ) {
        if paused && !self.is_paused {
            self.flush(store, char_name);
            self.is_paused = true;
            self.segment_started = None;
        } else if !paused && self.is_paused {
            self.is_paused = false;
            if self.active_act_id.is_some() {
                self.segment_started = Some(Instant::now());
            }
        }
    }

    pub fn flush(&mut self, store: &mut CampaignProgressStore, char_name: Option<&str>) {
        if let (Some(act_id), Some(started)) = (self.active_act_id, self.segment_started.take()) {
            let dt = started.elapsed().as_secs_f64();
            store.state_for_mut(char_name).add_act_split_secs(act_id, dt);
            if !self.is_paused {
                self.segment_started = Some(Instant::now());
            }
        }
    }

    /// Live Act split seconds (`persisted + in-flight segment`) for `act_id` (`1..=5`).
    pub fn live_act_secs(
        &self,
        store: &CampaignProgressStore,
        char_name: Option<&str>,
        act_id: u8,
    ) -> f64 {
        if !(1..=5).contains(&act_id) {
            return 0.0;
        }
        let base = store
            .state_for(char_name)
            .map(|s| s.act_split_secs[(act_id - 1) as usize])
            .unwrap_or(0.0);
        let extra = match (self.active_act_id, self.segment_started, self.is_paused) {
            (Some(cur), Some(t), false) if cur == act_id => t.elapsed().as_secs_f64(),
            _ => 0.0,
        };
        base + extra
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::POE2_ACT_REWARDS;

    #[test]
    fn all_27_permanent_buffs_align_1_to_1_with_poe2_act_rewards_and_sum_correctly() {
        let widget_count: usize = POE2_ACT_REWARDS.iter().map(|s| s.entries.len()).sum();
        assert_eq!(widget_count, 27);
        assert_eq!(CAMPAIGN_PERMANENT_BUFFS.len(), 27);

        let mut keys = BTreeSet::new();
        for sec in POE2_ACT_REWARDS {
            for (idx, entry) in sec.entries.iter().enumerate() {
                let spec = find_campaign_buff_by_act_entry(sec.id, idx)
                    .unwrap_or_else(|| panic!("missing spec for Act {} idx {}", sec.id, idx));
                assert_eq!(spec.zone, entry.zone);
                assert_eq!(spec.objective, entry.objective);
                assert_eq!(spec.reward, entry.reward);
                assert_eq!(!spec.choice_options.is_empty(), entry.is_choice);
                assert!(keys.insert(spec.key), "duplicate buff key {}", spec.key);
            }
        }

        // Verify complete totals when all 27 buffs are ticked (without optional Res tattoos)
        let mut st = CharacterCampaignState::default();
        for spec in &CAMPAIGN_PERMANENT_BUFFS {
            st.toggle_buff(spec.key);
        }
        let tot = st.earned_totals();
        assert_eq!(tot.completed_count, 27);
        assert_eq!(tot.earned_passives, 24);
        assert_eq!(tot.earned_spirit, 100);
        assert_eq!(tot.cold_res_pct, 10);
        assert_eq!(tot.lightning_res_pct, 10);
        assert_eq!(tot.fire_res_pct, 10);
        assert_eq!(tot.flat_life, 20);
        assert_eq!(tot.inc_life_pct, 5);
        assert_eq!(tot.inc_mana_pct, 5);
        assert_eq!(tot.charm_slots, 1);
        assert!(tot.salvaging_bench_unlocked);
        assert_eq!(
            tot.compact_summary_bar(),
            "Spirit: 100 / 100 · Passives: 24 / 24 · Res: Cold ✓ Light ✓ Fire ✓"
        );
    }

    #[test]
    fn irreversible_choices_and_three_halls_of_the_dead_tattoos_persist_per_character() {
        let mut store = CampaignProgressStore::default();
        store.set_active_character("ExileMonk", Some("Monk"));

        {
            let st = store.state_for_mut(Some("ExileMonk"));
            st.select_choice("a3_venom_crypts_draught", "+25% Mana Regen");
            st.select_choice("a2_valley_titans_ancient_vows", "+30% Charm Charges");
            st.select_choice("a4_whakapanu_lesson", "Kaom (+30% Defences)");
            st.select_choice("a4_abandoned_prison_goddess", "+30% Life Flask Recov.");

            // Pick 3 Ancestral Tattoos: 2 resistances + 1 attribute
            st.select_halls_tattoo(1, "+5% Lightning Res");
            st.select_halls_tattoo(2, "+5% Cold Res");
            assert!(!st.is_buff_completed("a4_halls_of_the_dead_tattoos"));
            st.select_halls_tattoo(3, "+5 Strength");
            assert!(st.is_buff_completed("a4_halls_of_the_dead_tattoos"));
        }

        // JSON roundtrip preserves every per-character choice & bonus resistance tattoo!
        let json = serde_json::to_string(&store).unwrap();
        let decoded: CampaignProgressStore = serde_json::from_str(&json).unwrap();
        let monk = decoded.state_for(Some("ExileMonk")).unwrap();
        assert_eq!(
            monk.selected_choices
                .get("a3_venom_crypts_draught")
                .map(String::as_str),
            Some("+25% Mana Regen")
        );
        let tot = monk.earned_totals();
        assert_eq!(tot.lightning_res_pct, 5);
        assert_eq!(tot.cold_res_pct, 5);
        assert_eq!(tot.fire_res_pct, 0);
    }

    #[test]
    fn zone_lookup_boss_warnings_cruel_scaling_resist_deficits_and_skull_reminders() {
        // 1) Act 1 Ogham Manor -> Count Geonor Cold + Bleed, target 50% (75% in Cruel lvl 52!)
        let normal_manor = lookup_zone_campaign_meta("Ogham Manor", Some(15)).unwrap();
        assert!(!normal_manor.is_cruel_or_lategame);
        assert_eq!(normal_manor.effective_target_res_pct, Some(50));
        let bw = normal_manor.meta.boss_warning.unwrap();
        assert_eq!(bw.boss_name, "Count Geonor");

        let deficits = compute_boss_resist_deficits(
            &bw,
            normal_manor.effective_target_res_pct,
            Some((60, 28, 45, 0)), // (fire, cold, light, chaos) -> Cold is 28% vs 50% target!
        );
        assert_eq!(deficits.len(), 1);
        assert_eq!(deficits[0].element, DamageElement::Cold);
        assert_eq!(deficits[0].deficit_pct, 22);
        assert!(deficits[0].summary_line.contains("+22% short"));

        // Cruel area_level = 52 escalates target to 75%!
        let cruel_manor = lookup_zone_campaign_meta("G1_16", Some(52)).unwrap();
        assert!(cruel_manor.is_cruel_or_lategame);
        assert_eq!(cruel_manor.effective_target_res_pct, Some(75));

        // 2) Act 4 Heart of the Tribe -> Tavakai carries -30% Act 4 penalty warning
        let tavakai = lookup_zone_campaign_meta("Heart of the Tribe", Some(62))
            .unwrap()
            .meta
            .boss_warning
            .unwrap();
        assert_eq!(tavakai.boss_name, "Tavakai, Chieftain");
        assert!(tavakai.act_penalty_note.is_some());

        // 3) Visiting Freythorn without ticking +30 Spirit then portaling to Clearfell Encampment
        // triggers the unconsumed Gembloom Skull reminder, and ticking clears it!
        let mut store = CampaignProgressStore::default();
        store.on_zone_entered(Some("Hero"), "Freythorn", Some(11));
        assert!(
            store
                .state_for(Some("Hero"))
                .unwrap()
                .unconsumed_item_reminder
                .is_none()
        );
        store.on_zone_entered(Some("Hero"), "Clearfell Encampment", Some(11));
        let rem = store
            .state_for(Some("Hero"))
            .unwrap()
            .unconsumed_item_reminder
            .clone()
            .expect("must remind player to consume Gembloom Skull");
        assert!(rem.contains("Gembloom Skull"));

        store
            .state_for_mut(Some("Hero"))
            .toggle_buff("a1_freythorn_spirit");
        assert!(
            store
                .state_for(Some("Hero"))
                .unwrap()
                .unconsumed_item_reminder
                .is_none()
        );
    }

    #[test]
    fn act_split_timer_and_uncompleted_act_buff_filter_work_cleanly() {
        let mut store = CampaignProgressStore::default();
        let mut timer = CampaignSplitTimer::default();

        store
            .state_for_mut(Some("Speedrunner"))
            .add_act_split_secs(1, 1420.0);
        store
            .state_for_mut(Some("Speedrunner"))
            .add_act_split_secs(2, 1680.0);
        timer.transition_act(&mut store, Some("Speedrunner"), Some(3));
        assert_eq!(timer.active_act_id, Some(3));
        assert!(!timer.is_paused);

        timer.set_paused(&mut store, Some("Speedrunner"), true);
        assert!(timer.is_paused);
        assert!((timer.live_act_secs(&store, Some("Speedrunner"), 1) - 1420.0).abs() < 1e-6);
        assert!(
            (store
                .state_for(Some("Speedrunner"))
                .unwrap()
                .total_campaign_split_secs()
                - 3100.0)
                .abs()
                < 1.0
        );

        // Act 1 starts with 6 uncompleted permanent buffs; ticking 2 leaves 4
        assert_eq!(
            store
                .state_for(Some("Speedrunner"))
                .unwrap()
                .uncompleted_buffs_for_act(1)
                .len(),
            6
        );
        store
            .state_for_mut(Some("Speedrunner"))
            .toggle_buff("a1_clearfell_beira");
        store
            .state_for_mut(Some("Speedrunner"))
            .toggle_buff("a1_freythorn_spirit");
        assert_eq!(
            store
                .state_for(Some("Speedrunner"))
                .unwrap()
                .uncompleted_buffs_for_act(1)
                .len(),
            4
        );
    }
}
