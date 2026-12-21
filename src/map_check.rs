use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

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
    pub overall: ModSeverity,
    pub deadly_count: usize,
    pub caution_count: usize,
    pub mods: Vec<EvaluatedWaystoneMod>,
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
    // Good (Green) — rewarding mods
    for k in [
        "pack size",
        "rare monsters",
        "magic monsters",
        "rarity of items",
        "waystone drop chance",
        "shrines",
        "strongboxes",
        "essences",
        "breach",
        "delirium",
        "ritual",
        "expedition",
    ] {
        m.insert(k.to_string(), ModSeverity::Good);
    }
    m
}

pub fn analyze_waystone(
    raw_text: &str,
    custom_rules: &BTreeMap<String, ModSeverity>,
) -> WaystoneReport {
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    let num_re = NUM_RE.get_or_init(|| Regex::new(r"([+-]?\d+)").unwrap());
    let first_u32 = |s: &str| -> Option<u32> {
        num_re
            .captures(s)
            .and_then(|c| c[1].trim_start_matches('+').parse::<u32>().ok())
    };

    let mut rules = default_waystone_rules();
    for (k, v) in custom_rules {
        rules.insert(k.to_lowercase(), *v);
    }

    let cleaned = raw_text.replace(['\u{200b}', '\u{feff}'], "");
    let lines: Vec<String> = cleaned
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();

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
        if l.starts_with('{') && l.ends_with('}') {
            continue;
        }

        // Normalize rule key by replacing numbers with `#` so clicking a mod saves the general rule!
        let rule_key = normalize_mod_rule_key(&ll);

        // Check exact normalized rule key override first, then keyword matchers!
        let (severity, matched_key) = if let Some(&sev) = rules.get(&rule_key) {
            (sev, rule_key.clone())
        } else {
            let mut best = (ModSeverity::Ignore, rule_key.clone());
            for (k, &sev) in &rules {
                if ll.contains(k.as_str()) {
                    // Deadly overrides Caution overrides Good overrides Ignore.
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

        let note = match severity {
            ModSeverity::Deadly => "High HC rip risk — reroll or skip!".to_string(),
            ModSeverity::Caution => "Watch defenses / play carefully".to_string(),
            ModSeverity::Good => "Rewarding bonus modifier".to_string(),
            ModSeverity::Ignore => "Click to mark Caution / Deadly / Good".to_string(),
        };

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
        overall,
        deadly_count,
        caution_count,
        mods,
    }
}

impl WaystoneReport {
    /// Quick juice/reward indicator combining Waystone Drop %, Pack Size %, and Item Rarity %.
    pub fn juice_label(&self) -> &'static str {
        let score = self.waystone_drop_pct.unwrap_or(0)
            + self.pack_size_pct.unwrap_or(0) * 3
            + self.item_rarity_pct.unwrap_or(0);
        if score >= 260 {
            "HIGH JUICE"
        } else if score >= 140 {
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
        let exclude = *sev == ModSeverity::Deadly || (include_caution && *sev == ModSeverity::Caution);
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
        let extra = if inner.is_empty() { tok.len() } else { tok.len() + 1 };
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

        let rx = build_safe_waystone_regex(&BTreeMap::new(), false);
        assert!(rx.starts_with("!\""));
        assert!(rx.ends_with('"'));
        assert!(rx.len() <= 246);
        assert!(rx.contains("max.*res"));
        assert!(rx.contains("penetr"));
    }
}
