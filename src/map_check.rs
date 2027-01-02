use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::build_profile::BuildProfile;
use crate::parser::{ItemCategory, ParsedPoe2Item};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModSeverity {
    Deadly,
    Caution,
    Good,
    Ignore,
}

impl ModSeverity {
    pub fn cycle(self) -> Self {
        match self {
            ModSeverity::Ignore => ModSeverity::Caution,
            ModSeverity::Caution => ModSeverity::Deadly,
            ModSeverity::Deadly => ModSeverity::Good,
            ModSeverity::Good => ModSeverity::Ignore,
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            ModSeverity::Deadly => "DEADLY",
            ModSeverity::Caution => "CAUTION",
            ModSeverity::Good => "GOOD",
            ModSeverity::Ignore => "INFO",
        }
    }
}

/// Compact `<25 µs` 1-row Waystone / Precursor Tablet / Trial Relic verdict strip
/// designed for `Ctrl+D` minimal popups (`396×244`) and `Market -> Price Check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct QuickMapVerdict {
    pub safety: ModSeverity,
    pub lethal_summary: Option<String>,
    pub juice_score: u8,
    pub juice_summary: String,
    pub banner_text: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct EvaluatedWaystoneMod {
    pub line: String,
    pub rule_key: String,
    pub severity: ModSeverity,
    pub note: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct WaystoneReport {
    pub title: String,
    pub tier: Option<u32>,
    pub monster_level: Option<u32>,
    pub revives: Option<u32>,
    pub waystone_drop_pct: Option<u32>,
    pub pack_size_pct: Option<u32>,
    pub item_rarity_pct: Option<u32>,
    pub rare_monsters_pct: Option<u32>,
    pub magic_monsters_pct: Option<u32>,
    pub maps_in_range: Option<u32>,
    pub juice_score: u8,
    pub quick_verdict: QuickMapVerdict,
    pub overall: ModSeverity,
    pub deadly_count: usize,
    pub caution_count: usize,
    pub mods: Vec<EvaluatedWaystoneMod>,
}

/// Returns `true` when an inspected item is a PoE2 Waystone, Precursor Tablet,
/// Sekhemas Relic, Djinn Barya, or Inscribed Ultimatum eligible for a `QuickMapVerdict` strip.
#[allow(dead_code)]
pub fn is_waystone_or_tablet_item(item: &ParsedPoe2Item) -> bool {
    if item.category == ItemCategory::Waystone || item.waystone_tier.is_some() {
        return true;
    }
    let ic = item.item_class.as_deref().unwrap_or("").to_ascii_lowercase();
    if matches!(
        ic.as_str(),
        "waystones" | "tablets" | "relics" | "trial coins" | "inscribed ultimatum"
    ) {
        return true;
    }
    let bt = item.base_type.as_deref().unwrap_or("").to_ascii_lowercase();
    let nm = item.name.to_ascii_lowercase();
    bt.contains("waystone")
        || bt.contains("precursor tablet")
        || bt.contains("relic")
        || bt.contains("djinn barya")
        || bt.contains("inscribed ultimatum")
        || nm.contains("precursor tablet")
        || nm.contains("waystone (tier")
}

/// Default HC / Smith of Kitava Waystone danger matcher rules (fully customizable!).
pub fn default_waystone_rules() -> BTreeMap<String, ModSeverity> {
    let mut m = BTreeMap::new();
    // Deadly (Red) — notorious HC killers in PoE2 Waystones
    for k in [
        "maximum player resistances",
        "elemental weakness",
        "penetrate",
        "less recovery rate",
        "cannot regenerate",
        "cannot leech",
        "extra chaos damage",
        "critical hit chance",
        "critical damage bonus",
        "temporal chains",
        "monsters deal",
        "reduced armour",
        "exposure",
        "corrupted blood",
        "detonate dead",
    ] {
        m.insert(k.to_string(), ModSeverity::Deadly);
    }
    // Caution (Orange) — watch closely in HC
    for k in [
        "extra fire damage",
        "extra cold damage",
        "extra lightning damage",
        "additional projectiles",
        "attack and cast speed",
        "movement speed",
        "burning ground",
        "shocked ground",
        "chilled ground",
        "ailment threshold",
        "poison on hit",
        "bleed on hit",
        "more monster life",
        "maximum life as extra energy shield",
        "curses on",
        "enfeeble",
        "vulnerability",
    ] {
        m.insert(k.to_string(), ModSeverity::Caution);
    }
    // Good (Green) — rewarding mods across Waystones, Precursor Tablets, and Trial Relics
    for k in [
        "pack size",
        "rare monsters",
        "magic monsters",
        "rarity of items",
        "quantity of items",
        "waystone drop chance",
        "shrines",
        "strongboxes",
        "essences",
        "breach",
        "delirium",
        "ritual",
        "expedition",
        "irradiated",
        "honour resistance",
        "maximum honour",
        "sacred water",
        "merchant",
        "relics dropped",
    ] {
        m.insert(k.to_string(), ModSeverity::Good);
    }
    m
}

pub fn analyze_waystone(
    raw_text: &str,
    custom_rules: &BTreeMap<String, ModSeverity>,
) -> WaystoneReport {
    analyze_waystone_for_profile(raw_text, custom_rules, None)
}

#[allow(dead_code)]
pub fn quick_map_verdict_for_profile(
    raw_text: &str,
    custom_rules: &BTreeMap<String, ModSeverity>,
    profile: Option<&BuildProfile>,
) -> QuickMapVerdict {
    analyze_waystone_for_profile(raw_text, custom_rules, profile).quick_verdict
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EndgameMapKind {
    Waystone,
    PrecursorTablet,
    TrialRelic,
}

fn short_lethal_mod_label(lower_line: &str, first_num: Option<u32>) -> String {
    let n = first_num.unwrap_or(0);
    if lower_line.contains("maximum player resistances") {
        if n > 0 {
            format!("-{n}% Max Res")
        } else {
            "-Max Res".to_string()
        }
    } else if lower_line.contains("penetrate") {
        if n > 0 {
            format!("{n}% Ele Pen")
        } else {
            "Ele Penetration".to_string()
        }
    } else if lower_line.contains("cannot regenerate") {
        "No Regen".to_string()
    } else if lower_line.contains("cannot leech") {
        "No Leech".to_string()
    } else if lower_line.contains("less recovery rate") {
        if n > 0 {
            format!("{n}% Less Recovery")
        } else {
            "Less Recovery".to_string()
        }
    } else if lower_line.contains("elemental weakness") {
        "Ele Weakness".to_string()
    } else if lower_line.contains("extra chaos damage") {
        if n > 0 {
            format!("+{n}% Extra Chaos")
        } else {
            "Extra Chaos Dmg".to_string()
        }
    } else if lower_line.contains("critical") {
        "Monster Crit".to_string()
    } else if lower_line.contains("reduced armour") || lower_line.contains("armour break") {
        "Armour Shred".to_string()
    } else if lower_line.contains("temporal chains") {
        "Temporal Chains".to_string()
    } else if lower_line.contains("exposure") {
        "Ele Exposure".to_string()
    } else if lower_line.contains("additional projectiles") {
        if n > 0 {
            format!("+{n} Monster Proj")
        } else {
            "+Monster Proj".to_string()
        }
    } else if lower_line.contains("burning ground") {
        "Burning Ground".to_string()
    } else if lower_line.contains("shocked ground") {
        "Shocked Ground".to_string()
    } else {
        lower_line.chars().take(26).collect()
    }
}

/// Build-aware `<25 µs` Waystone / Precursor Tablet / Trial Relic analyzer:
/// - Auto-ignores pure Chaos/Poison mods when `profile.is_chaos_inoculation()` is active.
/// - Escalates `less recovery` / `no regen` / `-max res` / `penetration` / `armour break` / ground degens
///   against the build's actual defenses, keystones (`MoM`, `EB`), and uncapped resistance deficits.
/// - Computes a normalized `0..=100` **Juice Score** across Waystones, Precursor Tablets, and Trial Relics.
pub fn analyze_waystone_for_profile(
    raw_text: &str,
    custom_rules: &BTreeMap<String, ModSeverity>,
    profile: Option<&BuildProfile>,
) -> WaystoneReport {
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    let num_re = NUM_RE.get_or_init(|| Regex::new(r"([+-]?\d+)").unwrap());
    let first_u32 = |s: &str| -> Option<u32> {
        num_re
            .captures(s)
            .and_then(|c| c[1].trim_start_matches('+').trim_start_matches('-').parse::<u32>().ok())
    };

    let mut rules = default_waystone_rules();
    for (k, v) in custom_rules {
        rules.insert(k.to_lowercase(), *v);
    }

    let is_ci = profile.is_some_and(|p| p.is_chaos_inoculation());
    let is_mom_or_eb =
        profile.is_some_and(|p| p.has_mind_over_matter() || p.has_eldritch_battery());
    let baseline = profile.and_then(|p| p.baseline_stats.as_ref());
    let is_es_primary = is_ci || baseline.is_some_and(|b| b.es > b.life * 0.9 && b.es >= 500.0);
    let is_armour_tank = profile
        .is_some_and(|p| p.ascendancy.eq_ignore_ascii_case("Smith of Kitava"))
        || baseline.is_some_and(|b| b.armour >= 3000.0 && b.armour > b.evasion * 1.5);
    let has_ele_res_deficit = baseline.is_some_and(|b| {
        b.fire_res_uncapped < b.max_fire_res
            || b.cold_res_uncapped < b.max_cold_res
            || b.lightning_res_uncapped < b.max_lightning_res
    });
    let heavily_ele_overcapped = baseline.is_some_and(|b| {
        b.fire_res_uncapped >= b.max_fire_res + 25
            && b.cold_res_uncapped >= b.max_cold_res + 25
            && b.lightning_res_uncapped >= b.max_lightning_res + 25
    });

    let cleaned = raw_text.replace(['\u{200b}', '\u{feff}'], "");
    let lines: Vec<String> = cleaned
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let lower_all = cleaned.to_ascii_lowercase();

    let map_kind = if lower_all.contains("precursor tablet") || lower_all.contains("maps in range") {
        EndgameMapKind::PrecursorTablet
    } else if lower_all.contains("honour")
        || lower_all.contains("sacred water")
        || lower_all.contains("item class: relics")
        || lower_all.contains("djinn barya")
    {
        EndgameMapKind::TrialRelic
    } else {
        EndgameMapKind::Waystone
    };

    let mut title = "Waystone".to_string();
    for l in &lines {
        let ll = l.to_lowercase();
        if ll.starts_with("item class:") || ll.starts_with("rarity:") || ll == "--------" {
            continue;
        }
        title = l.clone();
        break;
    }

    let mut tier = None;
    let mut monster_level = None;
    let mut revives = None;
    let mut waystone_drop_pct = None;
    let mut pack_size_pct = None;
    let mut item_rarity_pct = None;
    let mut rare_monsters_pct = None;
    let mut magic_monsters_pct = None;
    let mut maps_in_range = None;

    // Tablet & Relic bonus accumulators for 0..=100 Juice Score
    let mut tablet_mechanic_pts: u32 = 0;
    let mut tablet_mechanic_tag: Option<&'static str> = None;
    let mut relic_honour_res_pct: u32 = 0;
    let mut relic_merchant_choices: u32 = 0;
    let mut relic_bonus_pts: u32 = 0;
    let mut waystone_extra_mechanic_pts: u32 = 0;

    let mut mods = Vec::new();

    for l in &lines {
        let ll = l.to_lowercase();
        if ll == "--------"
            || ll.starts_with("item class:")
            || ll.starts_with("rarity:")
            || ll.starts_with("item level:")
            || ll.starts_with("waystone (tier")
            || ll.starts_with("requires")
            || ll.starts_with("can be used in")
            || ll.starts_with("place into")
            || l == &title
            || ll == "corrupted"
            || ll == "unidentified"
        {
            continue;
        }
        if ll.starts_with("waystone tier:") || ll.starts_with("map tier:") {
            tier = first_u32(l);
            continue;
        }
        if ll.starts_with("monster level:") {
            monster_level = first_u32(l);
            continue;
        }
        if ll.starts_with("revives available:") {
            revives = first_u32(l);
            continue;
        }
        if ll.starts_with("waystone drop chance:") {
            waystone_drop_pct = first_u32(l);
            continue;
        }
        if ll.starts_with("pack size:") {
            pack_size_pct = first_u32(l);
            continue;
        }
        if ll.starts_with("item rarity:") {
            item_rarity_pct = first_u32(l);
            continue;
        }
        if ll.starts_with("rare monsters:") {
            rare_monsters_pct = first_u32(l);
            continue;
        }
        if ll.starts_with("magic monsters:") {
            magic_monsters_pct = first_u32(l);
            continue;
        }
        if ll.contains("maps in range") {
            maps_in_range = first_u32(l);
        }
        if l.starts_with('{') && l.ends_with('}') {
            continue;
        }

        // Accumulate semantic Juice Score signals from explicit/implicit lines
        let line_num = first_u32(l).unwrap_or(0);
        if ll.contains("pack size") && pack_size_pct.is_none() && line_num > 0 {
            pack_size_pct = Some(line_num);
        }
        if ll.contains("rare monsters") && rare_monsters_pct.is_none() && line_num > 0 {
            rare_monsters_pct = Some(line_num);
        }
        if ll.contains("rarity of items") && item_rarity_pct.is_none() && line_num > 0 {
            item_rarity_pct = Some(line_num);
        }
        if ll.contains("irradiated") {
            tablet_mechanic_pts += 18;
            if tablet_mechanic_tag.is_none() {
                tablet_mechanic_tag = Some("Irradiated");
            }
        }
        if ll.contains("breach") {
            tablet_mechanic_pts += 22;
            waystone_extra_mechanic_pts += 14;
            tablet_mechanic_tag = Some("Breach");
        }
        if ll.contains("delirium") {
            tablet_mechanic_pts += 20;
            waystone_extra_mechanic_pts += 12;
            if tablet_mechanic_tag.is_none() {
                tablet_mechanic_tag = Some("Delirium");
            }
        }
        if ll.contains("ritual") {
            tablet_mechanic_pts += 20;
            waystone_extra_mechanic_pts += 12;
            if tablet_mechanic_tag.is_none() {
                tablet_mechanic_tag = Some("Ritual");
            }
        }
        if ll.contains("expedition") {
            tablet_mechanic_pts += 20;
            waystone_extra_mechanic_pts += 12;
            if tablet_mechanic_tag.is_none() {
                tablet_mechanic_tag = Some("Expedition");
            }
        }
        if ll.contains("quantity of items") {
            tablet_mechanic_pts += line_num.clamp(8, 28);
            waystone_extra_mechanic_pts += line_num.clamp(6, 20);
        }
        if ll.contains("shrines") || ll.contains("strongboxes") || ll.contains("essences") {
            waystone_extra_mechanic_pts += 8;
            tablet_mechanic_pts += 10;
        }
        if ll.contains("honour resistance") {
            relic_honour_res_pct = relic_honour_res_pct.saturating_add(line_num);
        }
        if ll.contains("merchant") && ll.contains("choice") {
            relic_merchant_choices = relic_merchant_choices.saturating_add(line_num.max(1));
        }
        if ll.contains("relics dropped") || ll.contains("quantity of relics") {
            relic_bonus_pts += line_num.clamp(15, 45);
        }
        if ll.contains("maximum honour") || ll.contains("sacred water") || ll.contains("movement speed") {
            relic_bonus_pts += 14;
        }

        let rule_key = normalize_mod_rule_key(&ll);
        let explicit_custom_override = custom_rules
            .get(&rule_key)
            .copied()
            .or_else(|| {
                custom_rules
                    .iter()
                    .find(|(k, _)| ll.contains(&k.to_lowercase()))
                    .map(|(_, &v)| v)
            });

        let (mut severity, matched_key) = if let Some(&sev) = rules.get(&rule_key) {
            (sev, rule_key.clone())
        } else {
            let mut best = (ModSeverity::Ignore, rule_key.clone());
            for (k, &sev) in &rules {
                if ll.contains(k.as_str()) {
                    let rank = |s: ModSeverity| match s {
                        ModSeverity::Deadly => 3,
                        ModSeverity::Caution => 2,
                        ModSeverity::Good => 1,
                        ModSeverity::Ignore => 0,
                    };
                    if rank(sev) > rank(best.0) {
                        best = (sev, k.clone());
                    }
                }
            }
            best
        };

        let mut custom_note: Option<String> = None;

        // Build-aware severity adjustments (only when user didn't explicitly pin a custom override!)
        if explicit_custom_override.is_none() && profile.is_some() {
            let is_pure_chaos_or_poison = (ll.contains("extra chaos damage")
                || ll.contains("poison on hit")
                || ll.contains("chaos damage")
                || ll.contains("caustic ground"))
                && !ll.contains("physical")
                && !ll.contains("elemental");
            if is_ci && is_pure_chaos_or_poison {
                severity = ModSeverity::Ignore;
                custom_note = Some("Immune via Chaos Inoculation (CI)".to_string());
            } else if heavily_ele_overcapped && ll.contains("elemental weakness") {
                severity = ModSeverity::Caution;
                custom_note = Some("Overcapped (+25% buffer absorbs Ele Weakness)".to_string());
            } else if has_ele_res_deficit
                && (ll.contains("exposure")
                    || ll.contains("penetrate")
                    || ll.contains("extra fire damage")
                    || ll.contains("extra cold damage")
                    || ll.contains("extra lightning damage"))
            {
                severity = ModSeverity::Deadly;
                custom_note = Some("LETHAL against your uncapped elemental res deficit!".to_string());
            } else if is_mom_or_eb
                && (ll.contains("cannot regenerate")
                    || ll.contains("less recovery rate")
                    || ll.contains("mana"))
                && severity != ModSeverity::Good
            {
                severity = ModSeverity::Deadly;
                custom_note = Some("Bricks Mind Over Matter / Eldritch Battery sustain!".to_string());
            } else if is_es_primary
                && (ll.contains("burning ground")
                    || ll.contains("shocked ground")
                    || ll.contains("less recovery rate")
                    || ll.contains("energy shield"))
                && severity == ModSeverity::Caution
            {
                severity = ModSeverity::Deadly;
                custom_note = Some("Halts / cripples Energy Shield recharge!".to_string());
            } else if is_armour_tank
                && (ll.contains("reduced armour")
                    || ll.contains("armour break")
                    || ll.contains("overwhelm"))
            {
                severity = ModSeverity::Deadly;
                custom_note = Some("Shreds primary Armour mitigation!".to_string());
            }
        }

        let note = custom_note.unwrap_or_else(|| match severity {
            ModSeverity::Deadly => "High HC rip risk — reroll or skip!".to_string(),
            ModSeverity::Caution => "Watch defenses / play carefully".to_string(),
            ModSeverity::Good => "Rewarding bonus modifier".to_string(),
            ModSeverity::Ignore => "Click to mark Caution / Deadly / Good".to_string(),
        });

        mods.push(EvaluatedWaystoneMod {
            line: l.clone(),
            rule_key: matched_key,
            severity,
            note,
        });
    }

    // Sort mods: Deadly first, then Caution, then Good, then Ignore!
    mods.sort_by_key(|m| match m.severity {
        ModSeverity::Deadly => 0,
        ModSeverity::Caution => 1,
        ModSeverity::Good => 2,
        ModSeverity::Ignore => 3,
    });

    let deadly_count = mods
        .iter()
        .filter(|m| m.severity == ModSeverity::Deadly)
        .count();
    let caution_count = mods
        .iter()
        .filter(|m| m.severity == ModSeverity::Caution)
        .count();
    let overall = if deadly_count > 0 {
        ModSeverity::Deadly
    } else if caution_count > 0 {
        ModSeverity::Caution
    } else {
        ModSeverity::Good
    };

    // Normalized 0..=100 Juice Score across Waystones, Precursor Tablets, and Trial Relics!
    let (juice_score, juice_detail) = match map_kind {
        EndgameMapKind::PrecursorTablet => {
            let range_pts = maps_in_range.unwrap_or(6).saturating_mul(3).min(36);
            let pack_pts = pack_size_pct.unwrap_or(0);
            let raw_score = range_pts + tablet_mechanic_pts + pack_pts;
            let score = raw_score.clamp(0, 100) as u8;
            let mut tags = Vec::new();
            if let Some(m) = maps_in_range {
                tags.push(format!("{m} Maps"));
            }
            if let Some(mech) = tablet_mechanic_tag {
                tags.push(mech.to_string());
            }
            if let Some(p) = pack_size_pct.filter(|&p| p > 0) {
                tags.push(format!("+{p}% Pack"));
            }
            let detail = if tags.is_empty() {
                "Tablet".to_string()
            } else {
                tags.join(" · ")
            };
            (score, detail)
        }
        EndgameMapKind::TrialRelic => {
            let h_pts = (relic_honour_res_pct as f32 * 1.15).round() as u32;
            let m_pts = relic_merchant_choices.saturating_mul(22);
            let score = (h_pts + m_pts + relic_bonus_pts).clamp(0, 100) as u8;
            let mut tags = Vec::new();
            if relic_honour_res_pct > 0 {
                tags.push(format!("+{relic_honour_res_pct}% Honour Res"));
            }
            if relic_merchant_choices > 0 {
                tags.push(format!("+{relic_merchant_choices} Merchant"));
            }
            let detail = if tags.is_empty() {
                "Trial Relic".to_string()
            } else {
                tags.join(" · ")
            };
            (score, detail)
        }
        EndgameMapKind::Waystone => {
            let pack = pack_size_pct.unwrap_or(0) as f32;
            let rares = rare_monsters_pct.unwrap_or(0) as f32;
            let magic = magic_monsters_pct.unwrap_or(0) as f32;
            let wdrop = waystone_drop_pct.unwrap_or(0) as f32;
            let irar = item_rarity_pct.unwrap_or(0) as f32;
            let raw = pack * 1.35
                + rares * 0.55
                + magic * 0.20
                + wdrop * 0.11
                + irar * 0.18
                + (waystone_extra_mechanic_pts as f32);
            let score = raw.round().clamp(0.0, 100.0) as u8;
            let mut tags = Vec::new();
            if let Some(p) = pack_size_pct.filter(|&p| p > 0) {
                tags.push(format!("+{p}% Pack"));
            }
            if let Some(r) = rare_monsters_pct.filter(|&r| r > 0) {
                tags.push(format!("+{r}% Rares"));
            }
            if let Some(w) = waystone_drop_pct.filter(|&w| tags.is_empty() && w > 0) {
                tags.push(format!("+{w}% Drop"));
            }
            let detail = if tags.is_empty() {
                "Baseline".to_string()
            } else {
                tags.join(" · ")
            };
            (score, detail)
        }
    };

    let lethal_summary = mods
        .iter()
        .find(|m| m.severity == ModSeverity::Deadly)
        .map(|m| {
            let low = m.line.to_ascii_lowercase();
            let short = short_lethal_mod_label(&low, first_u32(&m.line));
            if deadly_count > 1 {
                format!("LETHAL: {short} (+{} more)", deadly_count - 1)
            } else {
                format!("LETHAL: {short}")
            }
        })
        .or_else(|| {
            mods.iter()
                .find(|m| m.severity == ModSeverity::Caution)
                .map(|m| {
                    let low = m.line.to_ascii_lowercase();
                    format!("CAUTION: {}", short_lethal_mod_label(&low, first_u32(&m.line)))
                })
        });

    let juice_summary = format!("Juice {juice_score} ({juice_detail})");
    let banner_text = match &lethal_summary {
        Some(lethal) if overall == ModSeverity::Deadly => format!("{lethal} · Juice {juice_score}"),
        Some(caut) if overall == ModSeverity::Caution => format!("{caut} · {juice_summary}"),
        _ => format!("SAFE · {juice_summary}"),
    };

    let quick_verdict = QuickMapVerdict {
        safety: overall,
        lethal_summary,
        juice_score,
        juice_summary,
        banner_text,
    };

    WaystoneReport {
        title,
        tier,
        monster_level,
        revives,
        waystone_drop_pct,
        pack_size_pct,
        item_rarity_pct,
        rare_monsters_pct,
        magic_monsters_pct,
        maps_in_range,
        juice_score,
        quick_verdict,
        overall,
        deadly_count,
        caution_count,
        mods,
    }
}

impl WaystoneReport {
    /// Quick juice/reward indicator combining Waystone Drop %, Pack Size %, and Item Rarity %.
    pub fn juice_label(&self) -> &'static str {
        let legacy_score = self.waystone_drop_pct.unwrap_or(0)
            + self.pack_size_pct.unwrap_or(0) * 3
            + self.item_rarity_pct.unwrap_or(0);
        if legacy_score >= 260 || self.juice_score >= 78 {
            "HIGH JUICE"
        } else if legacy_score >= 140 || self.juice_score >= 45 {
            "SOLID JUICE"
        } else {
            "LIGHT"
        }
    }
}

/// Build a compact Path of Exile 2 stash-compatible negative regex (`!"tok1|tok2|..."`, <=248 chars)
/// that highlights ONLY safe Waystones in your stash by excluding all `[DEADLY]` (and optionally `[CAUTION]`) mods!
pub fn build_safe_waystone_regex(
    custom_rules: &BTreeMap<String, ModSeverity>,
    include_caution: bool,
) -> String {
    let mut rules = default_waystone_rules();
    for (k, v) in custom_rules {
        rules.insert(k.to_lowercase(), *v);
    }

    let short_token = |key: &str| -> String {
        match key {
            "maximum player resistances" => "max.*res".to_string(),
            "elemental weakness" => "ele.*weak".to_string(),
            "penetrate" => "penetr".to_string(),
            "less recovery rate" => "recov".to_string(),
            "cannot regenerate" => "regen".to_string(),
            "cannot leech" => "leech".to_string(),
            "extra chaos damage" => "extra ch".to_string(),
            "critical hit chance" => "crit.*ch".to_string(),
            "critical damage bonus" => "crit.*bon".to_string(),
            "temporal chains" => "temp".to_string(),
            "monsters deal" => "extra .*dam".to_string(),
            "reduced armour" => "armour".to_string(),
            "exposure" => "expos".to_string(),
            "corrupted blood" => "corr.*bl".to_string(),
            "detonate dead" => "deton".to_string(),
            "extra fire damage" => "extra fi".to_string(),
            "extra cold damage" => "extra co".to_string(),
            "extra lightning damage" => "extra li".to_string(),
            "additional projectiles" => "proj".to_string(),
            "attack and cast speed" => "cast sp".to_string(),
            "burning ground" => "burn.*gr".to_string(),
            "shocked ground" => "shock.*gr".to_string(),
            "chilled ground" => "chill.*gr".to_string(),
            "poison on hit" => "poison".to_string(),
            "bleed on hit" => "bleed".to_string(),
            "more monster life" => "more m.*li".to_string(),
            "enfeeble" => "enfee".to_string(),
            "vulnerability" => "vulner".to_string(),
            other => other
                .split_whitespace()
                .filter(|w| w.len() >= 4 && !w.contains('#'))
                .take(2)
                .map(|w| w.chars().take(6).collect::<String>())
                .collect::<Vec<_>>()
                .join(".*"),
        }
    };

    let mut tokens: Vec<String> = Vec::new();
    for (k, sev) in &rules {
        let exclude =
            *sev == ModSeverity::Deadly || (include_caution && *sev == ModSeverity::Caution);
        if !exclude {
            continue;
        }
        let tok = short_token(k);
        if !tok.is_empty() && !tokens.contains(&tok) {
            tokens.push(tok);
        }
    }

    // PoE2 stash filter hard cap is 250 chars; stay safely <= 246 chars!
    let mut inner = String::new();
    for tok in tokens {
        let extra = if inner.is_empty() {
            tok.len()
        } else {
            tok.len() + 1
        };
        if inner.len() + extra + 3 > 246 {
            break;
        }
        if !inner.is_empty() {
            inner.push('|');
        }
        inner.push_str(&tok);
    }
    if inner.is_empty() {
        String::new()
    } else {
        format!("!\"{inner}\"")
    }
}

pub fn normalize_mod_rule_key(lower_line: &str) -> String {
    static DIGITS_RE: OnceLock<Regex> = OnceLock::new();
    let re = DIGITS_RE.get_or_init(|| Regex::new(r"\d+(?:\.\d+)?").unwrap());
    re.replace_all(lower_line.trim(), "#").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_profile::{default_universal_profile, BuildBaselineStats};
    use crate::parser::parse_poe2_item;

    #[test]
    fn flags_deadly_hc_waystone_mods_first() {
        let clip = "\
Item Class: Waystones
Rarity: Rare
Blighted Core
Waystone (Tier 12)
--------
Waystone Tier: 12
Monster Level: 76
Revives Available: 0
Waystone Drop Chance: +180%
Pack Size: +24%
--------
Players have -12% to all Maximum Player Resistances
Monsters deal 35% of Damage as Extra Chaos Damage
Monsters fire 2 additional Projectiles
Area contains 2 additional Shrines";
        let rep = analyze_waystone(clip, &BTreeMap::new());
        assert_eq!(rep.tier, Some(12));
        assert_eq!(rep.monster_level, Some(76));
        assert_eq!(rep.overall, ModSeverity::Deadly);
        assert_eq!(rep.deadly_count, 2);
        assert_eq!(rep.caution_count, 1);
        assert_eq!(rep.mods[0].severity, ModSeverity::Deadly);
        assert_eq!(rep.juice_label(), "SOLID JUICE");
        assert!(
            rep.quick_verdict
                .lethal_summary
                .as_deref()
                .unwrap_or("")
                .contains("-12% Max Res")
        );

        let rx = build_safe_waystone_regex(&BTreeMap::new(), false);
        assert!(rx.starts_with("!\""));
        assert!(rx.ends_with('"'));
        assert!(rx.len() <= 246);
        assert!(rx.contains("max.*res"));
        assert!(rx.contains("penetr"));
    }

    #[test]
    fn build_aware_ci_immunity_defense_escalation_and_tablet_relic_juice_under_1ms() {
        let chaos_waystone = "\
Item Class: Waystones
Rarity: Rare
Abyssal Path
Waystone (Tier 15)
--------
Waystone Tier: 15
Waystone Drop Chance: +290%
Pack Size: +38%
Rare Monsters: +45%
--------
Monsters deal 39% of Damage as Extra Chaos Damage
Monsters have 50% chance to Poison on Hit
Area has patches of Burning Ground";

        let mut ci_profile = default_universal_profile();
        ci_profile.keystones = vec![
            "Chaos Inoculation".to_string(),
            "Mind Over Matter".to_string(),
        ];
        ci_profile.baseline_stats = Some(BuildBaselineStats {
            life: 1.0,
            es: 6200.0,
            ..Default::default()
        });

        let rep = analyze_waystone_for_profile(chaos_waystone, &BTreeMap::new(), Some(&ci_profile));
        let iters = 100u32;
        let t0 = std::time::Instant::now();
        for _ in 0..iters {
            std::hint::black_box(analyze_waystone_for_profile(
                chaos_waystone,
                &BTreeMap::new(),
                Some(&ci_profile),
            ));
        }
        let avg_us = t0.elapsed().as_micros() as f64 / f64::from(iters);
        let budget_us = if cfg!(debug_assertions) { 10_000.0 } else { 1000.0 };
        assert!(
            avg_us < budget_us,
            "analyze_waystone_for_profile exceeded budget ({budget_us:.0} µs): {avg_us:.1} µs/call"
        );

        // Chaos & Poison mods MUST be ignored for CI, while Burning Ground escalates to Deadly for ES recharge!
        let chaos_mod = rep
            .mods
            .iter()
            .find(|m| m.line.contains("Extra Chaos"))
            .expect("chaos mod");
        assert_eq!(chaos_mod.severity, ModSeverity::Ignore);
        let poison_mod = rep
            .mods
            .iter()
            .find(|m| m.line.contains("Poison"))
            .expect("poison mod");
        assert_eq!(poison_mod.severity, ModSeverity::Ignore);
        let burn_mod = rep
            .mods
            .iter()
            .find(|m| m.line.contains("Burning Ground"))
            .expect("burning ground mod");
        assert_eq!(burn_mod.severity, ModSeverity::Deadly);
        assert!(rep.juice_score >= 75, "expected high juice score, got {}", rep.juice_score);

        // Precursor Tablet scoring & item detector
        let tablet_clip = "\
Item Class: Tablets
Rarity: Magic
Breach Precursor Tablet of the Swarm
--------
Item Level: 80
--------
10 Maps in Range (implicit)
--------
Areas in Radius contain an additional Breach
Areas in Radius are Irradiated
+18% increased Pack Size in your Maps";
        let tab_item = parse_poe2_item(tablet_clip, None);
        assert!(is_waystone_or_tablet_item(&tab_item));
        let tab_verdict = quick_map_verdict_for_profile(tablet_clip, &BTreeMap::new(), Some(&ci_profile));
        assert_eq!(tab_verdict.safety, ModSeverity::Good);
        assert!(tab_verdict.juice_score >= 70);
        assert!(tab_verdict.banner_text.starts_with("SAFE · Juice"));

        // Sekhemas Trial Relic scoring
        let relic_clip = "\
Item Class: Relics
Rarity: Magic
Honoured Amphora Relic of Choice
--------
Item Level: 78
--------
+38% to Honour Resistance
The Merchant has 2 additional Choices";
        let rel_item = parse_poe2_item(relic_clip, None);
        assert!(is_waystone_or_tablet_item(&rel_item));
        let rel_verdict = quick_map_verdict_for_profile(relic_clip, &BTreeMap::new(), None);
        assert_eq!(rel_verdict.safety, ModSeverity::Good);
        assert!(rel_verdict.juice_score >= 80);
    }
}
