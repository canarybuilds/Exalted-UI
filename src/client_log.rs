use regex::Regex;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::build_profile::EquippedGearStore;
use crate::config::{resolve_client_log_path, AppConfig};

/// Threshold (`150 MB`) above which Exalted-UI surfaces a polite non-modal hint to archive/trim `Client.txt`.
pub const CLIENT_LOG_OVERSIZE_HINT_BYTES: u64 = 150 * 1024 * 1024;

/// Character context gathered strictly from Path of Exile 2's plain-text `Client.txt` log file.
/// Zero process memory reading, zero injection, 100% ToS-compliant.
#[derive(Debug, Clone, Default)]
pub struct CharacterSnapshot {
    pub name: Option<String>,
    pub class_name: Option<String>,
    pub level: Option<u32>,
    pub league: Option<String>,
    pub zone: Option<String>,
    pub area_level: Option<u32>,
    pub sources: Vec<String>,
}

/// Incremental `Client.txt` reader — inspects a small tail once on startup, then ONLY newly
/// appended bytes on subsequent checks (<0.05ms, zero frame-time impact).
pub struct IncrementalLogReader {
    path: Option<PathBuf>,
    last_offset: u64,
    initialized: bool,
    recent_history_lines: Vec<String>,
    pub last_name: Option<String>,
    pub last_class: Option<String>,
    pub last_level: Option<u32>,
    pub last_zone: Option<String>,
    pub last_area_level: Option<u32>,
    pub is_afk: bool,
    pub last_boss_arena: Option<String>,
    pub last_boss_dialogue_kill: Option<String>,
    pub last_log_size_bytes: u64,
    party_members_in_instance: BTreeSet<String>,
    known_other_players: BTreeSet<String>,
}

impl IncrementalLogReader {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            last_offset: 0,
            initialized: false,
            recent_history_lines: Vec::new(),
            last_name: None,
            last_class: None,
            last_level: None,
            last_zone: None,
            last_area_level: None,
            is_afk: false,
            last_boss_arena: None,
            last_boss_dialogue_kill: None,
            last_log_size_bytes: 0,
            party_members_in_instance: BTreeSet::new(),
            known_other_players: BTreeSet::new(),
        }
    }

    #[allow(dead_code)]
    pub fn is_log_oversized(&self) -> bool {
        self.last_log_size_bytes > CLIENT_LOG_OVERSIZE_HINT_BYTES
    }

    #[allow(dead_code)]
    pub fn log_oversize_hint(&self) -> Option<String> {
        if !self.is_log_oversized() {
            return None;
        }
        let mb = self.last_log_size_bytes / (1024 * 1024);
        Some(format!(
            "Client.txt is {mb} MB — consider archiving or trimming it for instant startup"
        ))
    }

    #[allow(dead_code)]
    pub fn party_members_in_instance(&self) -> &BTreeSet<String> {
        &self.party_members_in_instance
    }

    /// Take relevant whisper/trade lines captured from the startup tail of `Client.txt`
    /// so trade chat history can silently warm up without popping up stale deals on boot.
    pub fn take_recent_history_lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.recent_history_lines)
    }

    pub fn refresh(&mut self) {
        let _ = self.refresh_new_lines();
    }

    /// Incrementally read newly appended lines from `Client.txt`.
    /// On the very first read after startup, parses the last 512 KB ONLY for character level/zone
    /// and returns an empty `Vec` so old historical trade whispers are never replayed on launch.
    pub fn refresh_new_lines(&mut self) -> Vec<String> {
        let Some(ref path) = self.path else {
            return Vec::new();
        };
        let Ok(meta) = std::fs::metadata(path) else {
            return Vec::new();
        };
        let len = meta.len();
        self.last_log_size_bytes = len;

        // Handle log rotation / truncation.
        if len < self.last_offset {
            self.last_offset = 0;
        }
        // Fast path: single stat() syscall (<3us) when no new bytes were written!
        if self.initialized && len == self.last_offset {
            return Vec::new();
        }
        let Ok(mut file) = File::open(path) else {
            return Vec::new();
        };
        let is_initial = !self.initialized;
        // First read: only inspect the last 512 KB once so startup is instant even on large logs.
        let start = if is_initial {
            len.saturating_sub(512 * 1024)
        } else {
            self.last_offset
        };
        if start >= len {
            self.initialized = true;
            self.last_offset = len;
            return Vec::new();
        }
        if file.seek(SeekFrom::Start(start)).is_err() {
            return Vec::new();
        }
        let mut buf = Vec::with_capacity((len - start) as usize);
        if file.read_to_end(&mut buf).is_err() {
            return Vec::new();
        }

        // Keep `last_offset` aligned to the last newline on incremental reads so a half-flushed
        // log line is never split across two reads.
        let usable_len = if is_initial {
            buf.len()
        } else if let Some(pos) = buf.iter().rposition(|&b| b == b'\n') {
            pos + 1
        } else {
            return Vec::new();
        };

        self.last_offset = start + usable_len as u64;
        self.initialized = true;

        let chunk = String::from_utf8_lossy(&buf[..usable_len]);
        self.parse_chunk(&chunk);

        if is_initial {
            // Silently remember recent whisper & trade-status lines from the startup tail so
            // active session conversations preserve history across restarts without auto-popping!
            self.recent_history_lines = chunk
                .lines()
                .map(|l| l.trim_end_matches('\r'))
                .filter(|l| {
                    l.contains("] @")
                        || l.contains("] %")
                        || l.contains("] : Failed to send whisper")
                        || l.contains("] : Trade accepted.")
                        || l.contains("] : Trade cancelled.")
                        || l.contains(" is not online.")
                        || l.contains(" has joined the area.")
                        || l.contains(" has left the area.")
                        || l.contains(" party.")
                        || l.contains("friend")
                        || l.contains("invited you")
                })
                .map(|l| l.to_string())
                .collect();
            Vec::new()
        } else {
            chunk
                .lines()
                .map(|l| l.trim_end_matches('\r').to_string())
                .filter(|l| !l.is_empty())
                .collect()
        }
    }

    fn parse_chunk(&mut self, text: &str) {
        static LEVEL_RE: OnceLock<Regex> = OnceLock::new();
        static AREA_RE: OnceLock<Regex> = OnceLock::new();
        static SCENE_RE: OnceLock<Regex> = OnceLock::new();
        static CHAR_JOIN_RE: OnceLock<Regex> = OnceLock::new();
        static CHAR_LEAVE_RE: OnceLock<Regex> = OnceLock::new();
        static SLAIN_RE: OnceLock<Regex> = OnceLock::new();
        static WHISPER_PEER_RE: OnceLock<Regex> = OnceLock::new();

        let level_re = LEVEL_RE.get_or_init(|| {
            Regex::new(r":\s*([^\s:]+)\s*\(([^)]+)\)\s+is now level\s+(\d+)").unwrap()
        });
        let area_re = AREA_RE.get_or_init(|| {
            Regex::new(r#"Generating level (\d+) area "([^"]+)""#).unwrap()
        });
        let scene_re = SCENE_RE
            .get_or_init(|| Regex::new(r"\[SCENE\] Set Source \[([^\]]+)\]").unwrap());
        let join_re = CHAR_JOIN_RE
            .get_or_init(|| Regex::new(r"\] :\s*([^\s:]+)\s+has joined the area\.").unwrap());
        let leave_re = CHAR_LEAVE_RE
            .get_or_init(|| Regex::new(r"\] :\s*([^\s:]+)\s+has left the area\.").unwrap());
        let slain_re = SLAIN_RE
            .get_or_init(|| Regex::new(r"\] :\s*([^\s:]+)\s+has been slain\.").unwrap());
        let whisper_re = WHISPER_PEER_RE
            .get_or_init(|| Regex::new(r"\] @(?:From|To)\s+(?:<[^>]+>\s*)?([^\s:]+):").unwrap());

        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.contains("] : AFK mode is now ON.") {
                self.is_afk = true;
                continue;
            }
            if line.contains("] : AFK mode is now OFF.") {
                self.is_afk = false;
                continue;
            }

            if line.contains(" has joined the area.") {
                if let Some(caps) = join_re.captures(line) {
                    if let Some(m) = caps.get(1) {
                        let visitor = m.as_str().to_ascii_lowercase();
                        self.party_members_in_instance.insert(visitor.clone());
                        self.known_other_players.insert(visitor);
                    }
                }
                continue;
            }

            if line.contains(" has left the area.") {
                if let Some(caps) = leave_re.captures(line) {
                    if let Some(m) = caps.get(1) {
                        let visitor = m.as_str().to_ascii_lowercase();
                        self.party_members_in_instance.remove(&visitor);
                        self.known_other_players.insert(visitor);
                    }
                }
                continue;
            }

            if line.contains("] @") {
                if let Some(caps) = whisper_re.captures(line) {
                    if let Some(m) = caps.get(1) {
                        self.known_other_players
                            .insert(m.as_str().to_ascii_lowercase());
                    }
                }
                continue;
            }

            if let Some(caps) = level_re.captures(line) {
                let candidate = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let cand_low = candidate.to_ascii_lowercase();
                let is_other = self.party_members_in_instance.contains(&cand_low)
                    || self.known_other_players.contains(&cand_low);
                if !candidate.is_empty() && !is_other {
                    self.last_name = Some(candidate.to_string());
                    if let Some(m) = caps.get(2) {
                        self.last_class = Some(m.as_str().to_string());
                    }
                    if let Some(m) = caps.get(3) {
                        if let Ok(lvl) = m.as_str().parse::<u32>() {
                            self.last_level = Some(lvl);
                        }
                    }
                }
            } else if let Some(caps) = area_re.captures(line) {
                self.party_members_in_instance.clear();
                self.last_boss_arena = None;
                if let Some(m) = caps.get(1) {
                    if let Ok(alvl) = m.as_str().parse::<u32>() {
                        self.last_area_level = Some(alvl);
                    }
                }
                if let Some(m) = caps.get(2) {
                    self.last_zone = Some(m.as_str().to_string());
                }
            } else if let Some(caps) = scene_re.captures(line) {
                if let Some(m) = caps.get(1) {
                    let scene = m.as_str().trim();
                    if !crate::runs::is_ignored_scene_name(scene) {
                        self.last_zone = Some(scene.to_string());
                        if let Some(boss) = crate::runs::detect_boss_arena_scene(scene) {
                            self.last_boss_arena = Some(boss.to_string());
                        }
                    }
                }
            } else if line.contains(" has been slain.") {
                if let Some(caps) = slain_re.captures(line) {
                    if let Some(m) = caps.get(1) {
                        let victim = m.as_str();
                        let victim_low = victim.to_ascii_lowercase();
                        // High-level mappers (Lv 92+) often haven't leveled up within the 512 KB startup
                        // window. When solo (`party_members_in_instance` is empty) and `victim` is not a
                        // known visitor/trader, learn `last_name` so deaths & gear slots bind accurately!
                        if !victim.eq_ignore_ascii_case("You")
                            && self.last_name.is_none()
                            && self.party_members_in_instance.is_empty()
                            && !self.known_other_players.contains(&victim_low)
                        {
                            self.last_name = Some(victim.to_string());
                        }
                    }
                }
            } else if let Some(boss) = crate::runs::detect_boss_death_dialogue(line) {
                self.last_boss_dialogue_kill = Some(boss.to_string());
            }
        }
    }
}

/// On-demand character context provider backed exclusively by Path of Exile 2's `Client.txt`.
pub struct ClientLogTracker {
    log_reader: IncrementalLogReader,
    cached: Option<(Instant, CharacterSnapshot)>,
}

impl ClientLogTracker {
    pub fn new(cfg: &AppConfig) -> Self {
        let log_path = resolve_client_log_path(cfg);
        Self {
            log_reader: IncrementalLogReader::new(log_path),
            cached: None,
        }
    }

    pub fn fetch_snapshot(&mut self, force: bool) -> CharacterSnapshot {
        if !force {
            if let Some((ts, ref snap)) = self.cached {
                if ts.elapsed() < Duration::from_secs(2) {
                    return snap.clone();
                }
            }
        }

        self.log_reader.refresh();

        let mut snap = CharacterSnapshot::default();
        if self.log_reader.last_name.is_some()
            || self.log_reader.last_level.is_some()
            || self.log_reader.last_zone.is_some()
        {
            snap.name = self.log_reader.last_name.clone();
            snap.class_name = self.log_reader.last_class.clone();
            snap.level = self.log_reader.last_level;
            snap.zone = self.log_reader.last_zone.clone();
            snap.area_level = self.log_reader.last_area_level;
            snap.sources.push("Client.txt (incremental)".to_string());
        }

        self.cached = Some((Instant::now(), snap.clone()));
        snap
    }

    pub fn last_character_name(&self) -> Option<String> {
        self.log_reader.last_name.clone()
    }

    /// Ultra-fast (<0.05ms) incremental `Client.txt` read for live XP & Zone Level tracking.
    pub fn refresh_log_only(&mut self) -> (Option<u32>, Option<u32>, Option<String>) {
        let (lvl, alvl, zone, _) = self.refresh_log_with_lines();
        (lvl, alvl, zone)
    }

    /// Ultra-fast (<0.05ms) incremental `Client.txt` read returning live character info AND
    /// any newly appended lines (never replaying historical lines from before startup).
    pub fn refresh_log_with_lines(
        &mut self,
    ) -> (Option<u32>, Option<u32>, Option<String>, Vec<String>) {
        let lines = self.log_reader.refresh_new_lines();
        (
            self.log_reader.last_level,
            self.log_reader.last_area_level,
            self.log_reader.last_zone.clone(),
            lines,
        )
    }

    pub fn take_recent_history_lines(&mut self) -> Vec<String> {
        self.log_reader.take_recent_history_lines()
    }

    #[allow(dead_code)]
    pub fn is_afk(&self) -> bool {
        self.log_reader.is_afk
    }

    #[allow(dead_code)]
    pub fn last_boss_arena(&self) -> Option<&str> {
        self.log_reader.last_boss_arena.as_deref()
    }

    #[allow(dead_code)]
    pub fn client_log_oversize_hint(&self) -> Option<String> {
        self.log_reader.log_oversize_hint()
    }
}

pub fn normalize_slot_name(slot: &str) -> String {
    match slot.to_lowercase().replace([' ', '_', '-'], "").as_str() {
        "bodyarmour" | "bodyarmor" | "chest" => "Body Armour".to_string(),
        "weapon" | "mainhand" => "Weapon".to_string(),
        "offhand" | "shield" => "Shield / Offhand".to_string(),
        "helm" | "helmet" => "Helm".to_string(),
        "gloves" => "Gloves".to_string(),
        "boots" => "Boots".to_string(),
        "belt" => "Belt".to_string(),
        "ring" | "ring1" | "ring2" => "Ring".to_string(),
        "amulet" => "Amulet".to_string(),
        "flask" => "Flask".to_string(),
        "charm" => "Charm".to_string(),
        _ => slot.to_string(),
    }
}

pub fn format_character_context(
    snap: &CharacterSnapshot,
    equipped_store: &EquippedGearStore,
    inferred_slot: &str,
) -> String {
    let mut s = String::new();
    s.push_str("## CURRENT CHARACTER STATE (FROM CLIENT.TXT)\n");
    s.push_str(&format!(
        "- Character: {} | Class: {} | Level: {} | League: {}\n",
        snap.name.as_deref().unwrap_or("Unknown"),
        snap.class_name.as_deref().unwrap_or("Unknown"),
        snap.level
            .map(|l| l.to_string())
            .unwrap_or_else(|| "Unknown".to_string()),
        snap.league.as_deref().unwrap_or("Standard"),
    ));
    if let Some(ref z) = snap.zone {
        let alvl = snap
            .area_level
            .map(|a| format!(" (area level {a})"))
            .unwrap_or_default();
        s.push_str(&format!("- Current Zone: {z}{alvl}\n"));
    }

    // Attach locally saved full-mod equipped item for this slot if available.
    let char_key = snap.name.as_deref().unwrap_or("default");
    let norm_slot = normalize_slot_name(inferred_slot);
    let saved_slot = equipped_store
        .characters
        .get(char_key)
        .or_else(|| equipped_store.characters.get("default"))
        .and_then(|slots| slots.get(&norm_slot).or_else(|| slots.get(inferred_slot)));
    if let Some(saved) = saved_slot {
        s.push_str(&format!(
            "\n## PLAYER'S SAVED CURRENTLY EQUIPPED {} (saved {})\n{}\n",
            saved.slot, saved.saved_at, saved.raw_text
        ));
    } else if inferred_slot != "Unknown" {
        s.push_str(&format!(
            "\n## CURRENTLY EQUIPPED {}\nNot saved yet (user can press F10 or LB+Hold on worn gear, or open in-game Compare tooltip).\n",
            inferred_slot.to_uppercase()
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_poe2_client_log_level_and_zone() {
        let mut r = IncrementalLogReader::new(None);
        let sample = "\
2026/01/15 18:02:17 288222356 3ef23181 [INFO Client 256] : ExileWarrior (Warrior) is now level 6
2026/01/15 18:32:32 290037717 2caa05ff [DEBUG Client 256] Generating level 4 area \"G1_4\" with seed 3822635379";
        r.parse_chunk(sample);
        assert_eq!(r.last_name.as_deref(), Some("ExileWarrior"));
        assert_eq!(r.last_class.as_deref(), Some("Warrior"));
        assert_eq!(r.last_level, Some(6));
        assert_eq!(r.last_zone.as_deref(), Some("G1_4"));
        assert_eq!(r.last_area_level, Some(4));
    }

    #[test]
    fn incremental_reader_skips_historical_lines_and_emits_live_appends() {
        use std::io::Write;
        let tmp = std::env::temp_dir().join(format!(
            "exalted_ui_client_log_test_{}.txt",
            std::process::id()
        ));
        {
            let mut f = File::create(&tmp).unwrap();
            writeln!(
                f,
                "2026/01/15 18:02:17 1 1 [INFO Client 1] : ExileWarrior (Warrior) is now level 12"
            )
            .unwrap();
            writeln!(
                f,
                "2026/01/15 18:02:18 2 2 [INFO Client 1] @From OldBuyer: Hi, I would like to buy your Old Sword listed for 5 exalted in Standard (stash tab \"Sell\"; position: left 1, top 1)"
            )
            .unwrap();
        }
        let mut r = IncrementalLogReader::new(Some(tmp.clone()));
        // Startup read parses level but MUST NOT emit historical whispers!
        let initial = r.refresh_new_lines();
        assert!(initial.is_empty());
        assert_eq!(r.last_level, Some(12));

        // Append a new live whisper -> MUST be emitted cleanly!
        {
            let mut f = std::fs::OpenOptions::new().append(true).open(&tmp).unwrap();
            writeln!(
                f,
                "2026/01/15 18:05:00 3 3 [INFO Client 1] @From LiveBuyer: Hi, I would like to buy your Brass Ring listed for 2 divine in Standard (stash tab \"Rings\"; position: left 3, top 5)"
            )
            .unwrap();
        }
        let live = r.refresh_new_lines();
        assert_eq!(live.len(), 1);
        assert!(live[0].contains("LiveBuyer"));

        // No further writes -> empty!
        assert!(r.refresh_new_lines().is_empty());
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn high_level_solo_death_learns_identity_while_ignoring_party_visitors_and_detects_afk_boss_oversize() {
        let mut r = IncrementalLogReader::new(None);
        // Visitor joins hideout & dies later or levels up -> MUST NOT hijack player's last_name!
        let hideout_chunk = "\
2027/01/02 09:00:00 1 1 [DEBUG Client 1] Generating level 65 area \"HideoutFelled\" with seed 1
2027/01/02 09:00:05 2 2 [INFO Client 1] : TradeVisitor has joined the area.
2027/01/02 09:00:06 3 3 [INFO Client 1] : TradeVisitor (Ranger) is now level 91
2027/01/02 09:00:10 4 4 [INFO Client 1] : AFK mode is now ON.";
        r.parse_chunk(hideout_chunk);
        assert!(r.last_name.is_none(), "visitor level-up must not overwrite solo player name");
        assert!(r.is_afk);

        // Player returns from AFK, opens solo Crux of Nothingness, and dies at Lv 96 without prior level-up
        let map_chunk = "\
2027/01/02 09:05:00 5 5 [INFO Client 1] : AFK mode is now OFF.
2027/01/02 09:05:05 6 6 [DEBUG Client 1] Generating level 82 area \"MapUberBoss\" with seed 777
2027/01/02 09:05:06 7 7 [INFO Client 1] [SCENE] Set Source [Crux of Nothingness]
2027/01/02 09:06:12 8 8 [INFO Client 1] : HighLevelMapper has been slain.
2027/01/02 09:07:30 9 9 [INFO Client 1] The Arbiter of Ash: Impossible... the cinders are extinguished...";
        r.parse_chunk(map_chunk);
        assert!(!r.is_afk);
        assert_eq!(r.last_name.as_deref(), Some("HighLevelMapper"));
        assert_eq!(r.last_boss_arena.as_deref(), Some("The Arbiter of Ash"));
        assert_eq!(
            r.last_boss_dialogue_kill.as_deref(),
            Some("The Arbiter of Ash")
        );

        // Oversize Client.txt (> 150 MB) check
        r.last_log_size_bytes = 140 * 1024 * 1024;
        assert!(!r.is_log_oversized());
        assert!(r.log_oversize_hint().is_none());
        r.last_log_size_bytes = 165 * 1024 * 1024;
        assert!(r.is_log_oversized());
        assert!(r.log_oversize_hint().unwrap().contains("165 MB"));
    }
}
