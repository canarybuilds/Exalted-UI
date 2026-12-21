//! Lightweight live Path of Exile 2 item database client backed by `poe2wiki.net` Cargo API.
//!
//! Fetches structured item metadata, exact drop sources (bosses, monsters/mobs, quests, NPCs,
//! zones, league mechanics, and global drop levels) with zero bundled database bloat and an
//! in-memory query + detail cache.

use anyhow::{anyhow, Result};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::actions::url_encode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InfoDbFilter {
    All,
    Unique,
    Quest,
    BossOrMob,
    Gems,
    Currency,
}

impl InfoDbFilter {
    pub const ALL: &'static [InfoDbFilter] = &[
        InfoDbFilter::All,
        InfoDbFilter::Unique,
        InfoDbFilter::Quest,
        InfoDbFilter::BossOrMob,
        InfoDbFilter::Gems,
        InfoDbFilter::Currency,
    ];

    pub fn label(self) -> &'static str {
        match self {
            InfoDbFilter::All => "All",
            InfoDbFilter::Unique => "Unique",
            InfoDbFilter::Quest => "Quest",
            InfoDbFilter::BossOrMob => "Boss / Mob",
            InfoDbFilter::Gems => "Gems",
            InfoDbFilter::Currency => "Currency",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            InfoDbFilter::All => "all",
            InfoDbFilter::Unique => "unique",
            InfoDbFilter::Quest => "quest",
            InfoDbFilter::BossOrMob => "boss_mob",
            InfoDbFilter::Gems => "gems",
            InfoDbFilter::Currency => "currency",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "unique" => InfoDbFilter::Unique,
            "quest" => InfoDbFilter::Quest,
            "boss_mob" => InfoDbFilter::BossOrMob,
            "gems" => InfoDbFilter::Gems,
            "currency" => InfoDbFilter::Currency,
            _ => InfoDbFilter::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceCategory {
    Quest,
    MobOrBoss,
    Mechanic,
    GlobalDrop,
    VendorOrSpecial,
}

impl SourceCategory {
    pub fn badge(self) -> &'static str {
        match self {
            SourceCategory::Quest => "QUEST",
            SourceCategory::MobOrBoss => "MOB / BOSS",
            SourceCategory::Mechanic => "ACTIVITY",
            SourceCategory::GlobalDrop => "WORLD DROP",
            SourceCategory::VendorOrSpecial => "SPECIAL",
        }
    }
}

#[derive(Debug, Clone)]
pub struct WikiDbEntry {
    pub page_name: String,
    pub name: String,
    pub item_class: String,
    pub rarity: String,
    pub base_item: Option<String>,
    pub required_level: Option<u32>,
    pub drop_level: Option<u32>,
    pub source_category: SourceCategory,
    pub source_short: String,
    pub where_to_find: Vec<String>,
    pub stat_lines: Vec<String>,
    pub help_text: Option<String>,
    pub icon_url: Option<String>,
    pub icon_cache_key: Option<String>,
    pub wiki_url: String,
    pub poe2db_url: String,
    pub extra_notes: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WikiDbSearchResult {
    pub query: String,
    pub filter: InfoDbFilter,
    pub entries: Vec<WikiDbEntry>,
    pub elapsed_ms: u64,
    pub from_cache: bool,
}

pub struct WikiDbClient {
    http: ureq::Agent,
    search_cache: HashMap<(String, InfoDbFilter), (Instant, WikiDbSearchResult)>,
    detail_cache: HashMap<String, (Instant, String)>,
}

impl WikiDbClient {
    pub fn new() -> Self {
        let http = crate::actions::http_agent_builder()
            .timeout(Duration::from_secs(10))
            .user_agent(&format!(
                "Exalted-UI/{} (https://github.com/canarybuilds/Exalted-UI)",
                env!("CARGO_PKG_VERSION")
            ))
            .build();
        Self {
            http,
            search_cache: HashMap::new(),
            detail_cache: HashMap::new(),
        }
    }

    /// Query the live `poe2wiki.net` Cargo items database by item name, base type, quest, mob, or boss!
    pub fn search(&mut self, raw_query: &str, filter: InfoDbFilter) -> Result<WikiDbSearchResult> {
        let q = raw_query.trim();
        let cache_key = (q.to_ascii_lowercase(), filter);
        if let Some((ts, cached)) = self.search_cache.get(&cache_key) {
            if ts.elapsed() < Duration::from_secs(600) {
                let mut res = cached.clone();
                res.from_cache = true;
                res.elapsed_ms = 0;
                return Ok(res);
            }
        }

        let t0 = Instant::now();
        let where_clause = build_cargo_where(q, filter);
        let fields = "_pageName=page,name,class,rarity,base_item,drop_enabled,is_drop_restricted,drop_level,required_level,drop_text,help_text,stat_text,flavour_text,inventory_icon";
        let url = format!(
            "https://www.poe2wiki.net/w/api.php?action=cargoquery&tables=items&fields={}&where={}&limit=40&format=json",
            url_encode(fields),
            url_encode(&where_clause),
        );

        let resp = self
            .http
            .get(&url)
            .call()
            .map_err(|e| anyhow!("Could not reach PoE2 Wiki database: {e}"))?;
        let mut raw_body = Vec::with_capacity(32 * 1024);
        resp.into_reader()
            .take(2 * 1024 * 1024)
            .read_to_end(&mut raw_body)
            .map_err(|e| anyhow!("Failed reading PoE2 Wiki response: {e}"))?;
        let val: Value = serde_json::from_slice(&raw_body)
            .map_err(|e| anyhow!("Invalid PoE2 Wiki JSON response: {e}"))?;

        let raw_rows = val
            .get("cargoquery")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut entries = parse_and_merge_cargo_rows(&raw_rows);
        sort_entries_by_relevance(&mut entries, q);
        entries.truncate(24);

        let result = WikiDbSearchResult {
            query: q.to_string(),
            filter,
            entries,
            elapsed_ms: t0.elapsed().as_millis() as u64,
            from_cache: false,
        };
        if self.search_cache.len() >= 48 {
            self.search_cache.clear();
        }
        self.search_cache
            .insert(cache_key, (Instant::now(), result.clone()));
        Ok(result)
    }

    /// Lazily fetch concise quest / acquisition / usage notes from the item's wiki page when selected.
    pub fn fetch_page_notes(&mut self, page_name: &str) -> Option<String> {
        let key = page_name.trim().to_string();
        if key.is_empty() {
            return None;
        }
        if let Some((ts, cached)) = self.detail_cache.get(&key) {
            if ts.elapsed() < Duration::from_secs(900) {
                return if cached.is_empty() {
                    None
                } else {
                    Some(cached.clone())
                };
            }
        }

        let url = format!(
            "https://www.poe2wiki.net/w/api.php?action=query&titles={}&prop=extracts&explaintext=1&exsectionformat=plain&exchars=900&format=json",
            url_encode(&key),
        );
        let resp = self.http.get(&url).call().ok()?;
        let mut raw_body = Vec::with_capacity(8 * 1024);
        resp.into_reader()
            .take(512 * 1024)
            .read_to_end(&mut raw_body)
            .ok()?;
        let val: Value = serde_json::from_slice(&raw_body).ok()?;
        let pages = val.get("query")?.get("pages")?.as_object()?;
        let raw_ext = pages
            .values()
            .next()
            .and_then(|p| p.get("extract"))
            .and_then(|e| e.as_str())
            .unwrap_or("");
        let cleaned = extract_concise_wiki_notes(raw_ext);
        if self.detail_cache.len() >= 64 {
            self.detail_cache.clear();
        }
        self.detail_cache
            .insert(key, (Instant::now(), cleaned.clone()));
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned)
        }
    }
}

fn escape_cargo_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\'' | '"' | '\\' | '%' | '_' | ';' => {
                if ch == '\'' {
                    out.push_str("\\'");
                } else if ch == ' ' {
                    out.push(' ');
                }
            }
            c if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

pub fn build_cargo_where(query: &str, filter: InfoDbFilter) -> String {
    let mut parts: Vec<String> = vec![
        "is_in_game=1".to_string(),
        "class != 'Cosmetic Item'".to_string(),
        "class != 'Microtransaction'".to_string(),
        "class != 'Hideout Doodad'".to_string(),
    ];

    match filter {
        InfoDbFilter::All => {}
        InfoDbFilter::Unique => parts.push("rarity='Unique'".to_string()),
        InfoDbFilter::Quest => parts.push(
            "(class='Quest Item' OR drop_text LIKE '%quest%' OR drop_text LIKE '%Obtained from%' OR drop_text LIKE '%speaking to%')"
                .to_string(),
        ),
        InfoDbFilter::BossOrMob => parts.push(
            "(drop_text LIKE '%Drops from%' OR drop_text LIKE '%drop randomly from%' OR drop_text LIKE '%defeating%' OR is_drop_restricted=1)"
                .to_string(),
        ),
        InfoDbFilter::Gems => {
            parts.push("(class='Skill Gem' OR class='Support Gem')".to_string())
        }
        InfoDbFilter::Currency => parts.push(
            "(class='Currency Item' OR class='Augment' OR class='Omen' OR class='Socketable')"
                .to_string(),
        ),
    }

    let safe_q = escape_cargo_like(query);
    if !safe_q.is_empty() {
        parts.push(format!(
            "(name LIKE '%{safe_q}%' OR base_item LIKE '%{safe_q}%' OR drop_text LIKE '%{safe_q}%')"
        ));
    } else if filter == InfoDbFilter::All {
        // Default discovery when clicking Search with empty query: show notable drop-restricted & quest items!
        parts.push("(drop_text IS NOT NULL AND drop_text != '')".to_string());
    }

    parts.join(" AND ")
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// Strip MediaWiki hoverboxes, `[[File:...]]`, HTML spans, and wiki links into clean plain text.
pub fn clean_poe2wiki_markup(raw: &str) -> String {
    static HOVER_DISPLAY_RE: OnceLock<Regex> = OnceLock::new();
    static FILE_LINK_RE: OnceLock<Regex> = OnceLock::new();
    static WIKI_PIPE_RE: OnceLock<Regex> = OnceLock::new();
    static WIKI_SIMPLE_RE: OnceLock<Regex> = OnceLock::new();
    static BR_RE: OnceLock<Regex> = OnceLock::new();
    static HTML_TAG_RE: OnceLock<Regex> = OnceLock::new();

    let mut text = decode_html_entities(raw);

    // Remove verbose item hoverbox tooltips embedded inside drop_text (keep only activator item name!)
    let hover_re = HOVER_DISPLAY_RE.get_or_init(|| {
        Regex::new(r#"(?s)<span[^>]*class="[^"]*hoverbox__display[^"]*"[^>]*>.*?</span>\s*</span>\s*</span>"#)
            .unwrap()
    });
    text = hover_re.replace_all(&text, "").into_owned();

    // If any hoverbox__display still remains up to the next File icon inside hoverbox, strip cleanly
    if let Some(pos) = text.find("hoverbox__display") {
        if let Some(tag_start) = text[..pos].rfind('<') {
            if let Some(after) = text[pos..].find("</span></span></span>") {
                text.replace_range(tag_start..pos + after + "</span></span></span>".len(), "");
            } else if let Some(after) = text[pos..].find("class=\"item-icon\"") {
                if let Some(end_sp) = text[pos + after..].find("</span>") {
                    text.replace_range(tag_start..pos + after + end_sp + 7, "");
                }
            }
        }
    }

    let br_re = BR_RE.get_or_init(|| {
        Regex::new(r#"(?i)<br\s*/?>|<span[^>]*item-stat-separator[^>]*></span>"#).unwrap()
    });
    text = br_re.replace_all(&text, "\n").into_owned();

    let file_re = FILE_LINK_RE.get_or_init(|| Regex::new(r"\[\[File:[^\]]+\]\]").unwrap());
    text = file_re.replace_all(&text, "").into_owned();

    let pipe_re = WIKI_PIPE_RE.get_or_init(|| Regex::new(r"\[\[[^\]|]+\|([^\]]+)\]\]").unwrap());
    text = pipe_re.replace_all(&text, "$1").into_owned();

    let simple_re = WIKI_SIMPLE_RE.get_or_init(|| Regex::new(r"\[\[([^\]]+)\]\]").unwrap());
    text = simple_re.replace_all(&text, "$1").into_owned();

    let tag_re = HTML_TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    text = tag_re.replace_all(&text, "").into_owned();

    // Collapse horizontal whitespace while preserving intentional newlines
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n")
}

fn classify_source(
    drop_text: &str,
    item_class: &str,
    drop_enabled: bool,
    is_drop_restricted: bool,
    drop_level: Option<u32>,
) -> (SourceCategory, String, Vec<String>) {
    let dt = drop_text.trim();
    let low = dt.to_ascii_lowercase();

    if !dt.is_empty() {
        let cat = if low.contains("quest")
            || low.contains("speaking to")
            || (low.contains("obtained from") && !low.contains("defeating"))
        {
            SourceCategory::Quest
        } else if low.contains("drops from")
            || low.contains("drop randomly from")
            || low.contains("drops randomly from")
            || low.contains("chance to drop from")
            || low.contains("defeating")
            || low.contains("boss")
            || low.contains("enemies")
            || low.contains("monster")
        {
            SourceCategory::MobOrBoss
        } else if low.contains("trial of")
            || low.contains("ritual")
            || low.contains("breach")
            || low.contains("delirium")
            || low.contains("expedition")
            || low.contains("strongbox")
            || low.contains("simulacrum")
            || low.contains("abyss")
        {
            SourceCategory::Mechanic
        } else if item_class.eq_ignore_ascii_case("Quest Item") {
            SourceCategory::Quest
        } else {
            SourceCategory::VendorOrSpecial
        };

        let short = summarize_source_line(dt);
        let mut lines = vec![dt.to_string()];
        if let Some(dl) = drop_level.filter(|&v| v > 1) {
            lines.push(format!("Minimum drop area level: {dl}"));
        }
        return (cat, short, lines);
    }

    if item_class.eq_ignore_ascii_case("Quest Item") {
        return (
            SourceCategory::Quest,
            "Campaign quest item".to_string(),
            vec!["Obtained during the Path of Exile 2 campaign questline.".to_string()],
        );
    }

    if item_class.eq_ignore_ascii_case("Skill Gem") || item_class.eq_ignore_ascii_case("Support Gem")
    {
        let lv_note = drop_level
            .filter(|&v| v > 1)
            .map(|v| format!(" (Area Level {v}+)"))
            .unwrap_or_default();
        return (
            SourceCategory::GlobalDrop,
            format!("Uncut Gem / World Drop{lv_note}"),
            vec![format!(
                "Engrave from an Uncut {} dropped anywhere from enemies, bosses, or quest rewards{lv_note}.",
                item_class
            )],
        );
    }

    if drop_enabled && !is_drop_restricted {
        let short = match drop_level.filter(|&v| v > 1) {
            Some(dl) => format!("World drop (Area Lv {dl}+)"),
            None => "World drop (anywhere)".to_string(),
        };
        let detail = match drop_level.filter(|&v| v > 1) {
            Some(dl) => format!(
                "Global drop — can drop randomly from any monster, chest, or boss starting at Area Level {dl}+."
            ),
            None => "Global drop — can drop randomly from any monster, chest, or boss anywhere."
                .to_string(),
        };
        return (SourceCategory::GlobalDrop, short, vec![detail]);
    }

    (
        SourceCategory::VendorOrSpecial,
        "Restricted / Special source".to_string(),
        vec![
            "Restricted acquisition — obtained via specific boss, quest, vendor, or league activity."
                .to_string(),
        ],
    )
}

fn summarize_source_line(dt: &str) -> String {
    let first = dt.split('.').next().unwrap_or(dt).trim();
    let trimmed = first
        .trim_start_matches("Drops from ")
        .trim_start_matches("Drops randomly from ")
        .trim_start_matches("Can drop randomly from ")
        .trim_start_matches("Has a chance to drop from ")
        .trim_start_matches("Can appear as a reward in ")
        .trim_start_matches("Obtained from ")
        .trim_start_matches("Obtained by ");
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > 46 {
        format!("{}…", chars[..45].iter().collect::<String>())
    } else {
        trimmed.to_string()
    }
}

/// Pure-Rust RFC 1321 MD5 digest used strictly to compute MediaWiki's hashed static image path
/// (`/images/<h0>/<h01>/<Filename>`), avoiding dynamic `Special:FilePath` redirects.
fn mediawiki_md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_le_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (i, slot) in m.iter_mut().enumerate() {
            *slot = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let tmp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = String::with_capacity(32);
    for w in [a0, b0, c0, d0] {
        for byte in w.to_le_bytes() {
            use std::fmt::Write as _;
            let _ = write!(out, "{byte:02x}");
        }
    }
    out
}

/// Build direct `poe2wiki.net` static image URL (`/images/<h0>/<h01>/<Filename>`) with HTML
/// entities properly decoded (fixes apostrophes like `Alchemist&#039;s Boon` and avoids redirects).
pub fn poe2wiki_static_icon_url(raw_icon: &str) -> Option<String> {
    let decoded = decode_html_entities(raw_icon);
    let trimmed = decoded.trim();
    let stripped = trimmed
        .strip_prefix("File:")
        .or_else(|| trimmed.strip_prefix("file:"))
        .unwrap_or(trimmed)
        .trim();
    if stripped.is_empty() {
        return None;
    }
    let underscored = stripped.replace(' ', "_");
    let mut chars = underscored.chars();
    let first = chars.next()?;
    let canonical = format!("{}{}", first.to_uppercase(), chars.as_str());
    let h = mediawiki_md5_hex(canonical.as_bytes());
    Some(format!(
        "https://www.poe2wiki.net/images/{}/{}/{}",
        &h[0..1],
        &h[0..2],
        url_encode(&canonical)
    ))
}

/// Candidate direct `poe2wiki.net` static PNG URLs for a canonical PoE2 item or base name.
pub fn poe2wiki_fallback_icon_urls(primary_name: Option<&str>, base_type: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_name = |nm: &str| {
        let trimmed = nm.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(u) = poe2wiki_static_icon_url(&format!("{trimmed} inventory icon.png")) {
            if !out.contains(&u) {
                out.push(u);
            }
        }
    };
    if let Some(p) = primary_name {
        push_name(p);
    }
    if let Some(b) = base_type {
        push_name(b);
    }
    out
}

fn icon_url_and_key(raw_icon: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(raw) = raw_icon.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, None);
    };
    let Some(url) = poe2wiki_static_icon_url(raw) else {
        return (None, None);
    };
    let decoded = decode_html_entities(raw);
    let filename = decoded
        .trim()
        .strip_prefix("File:")
        .or_else(|| decoded.trim().strip_prefix("file:"))
        .unwrap_or(decoded.trim())
        .trim();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in filename.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let key = format!("wiki_{h:016x}");
    (Some(url), Some(key))
}

fn parse_and_merge_cargo_rows(rows: &[Value]) -> Vec<WikiDbEntry> {
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<WikiDbEntry> = Vec::new();

    for row in rows {
        let Some(t) = row.get("title").and_then(|v| v.as_object()) else {
            continue;
        };
        let get_s = |k: &str| -> String {
            t.get(k)
                .and_then(|v| v.as_str())
                .map(decode_html_entities)
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let name = get_s("name");
        if name.is_empty() {
            continue;
        }
        let page_name = {
            let p = get_s("page");
            if p.is_empty() { name.clone() } else { p }
        };
        let item_class = {
            let c = get_s("class");
            if c.is_empty() { "Item".to_string() } else { c }
        };
        let rarity = {
            let r = get_s("rarity");
            if r.is_empty() { "Normal".to_string() } else { r }
        };
        let base_item = {
            let b = get_s("base item");
            if b.is_empty() || b.eq_ignore_ascii_case(&name) {
                None
            } else {
                Some(b)
            }
        };
        let drop_enabled = get_s("drop enabled") == "1";
        let is_drop_restricted = get_s("is drop restricted") == "1";
        let drop_level = get_s("drop level").parse::<u32>().ok();
        let required_level = get_s("required level").parse::<u32>().ok().filter(|&v| v > 1);
        let raw_drop = t
            .get("drop text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let clean_drop = clean_poe2wiki_markup(raw_drop);
        let (source_category, source_short, where_to_find) = classify_source(
            &clean_drop,
            &item_class,
            drop_enabled,
            is_drop_restricted,
            drop_level,
        );

        let merge_key = format!(
            "{}::{}",
            name.to_ascii_lowercase(),
            item_class.to_ascii_lowercase()
        );
        if let Some(&existing_idx) = by_key.get(&merge_key) {
            // Merge alternate quest/boss sources onto the same item card (e.g. Book of Specialisation!)
            if !clean_drop.is_empty() {
                let dst = &mut out[existing_idx];
                if !dst.where_to_find.iter().any(|l| l == &clean_drop) {
                    dst.where_to_find.push(clean_drop);
                }
            }
            continue;
        }

        let stat_lines: Vec<String> = t
            .get("stat text")
            .and_then(|v| v.as_str())
            .map(clean_poe2wiki_markup)
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .take(12)
            .collect();
        let help_text = t
            .get("help text")
            .and_then(|v| v.as_str())
            .map(clean_poe2wiki_markup)
            .filter(|s| !s.is_empty());
        let raw_icon_str = t
            .get("inventory icon")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let synthesized_icon = if raw_icon_str.is_none() {
            Some(format!("{name} inventory icon.png"))
        } else {
            None
        };
        let (icon_url, icon_cache_key) =
            icon_url_and_key(raw_icon_str.or(synthesized_icon.as_deref()));

        let wiki_slug = page_name.replace(' ', "_");
        let wiki_url = format!("https://www.poe2wiki.net/wiki/{}", url_encode(&wiki_slug));
        let poe2db_slug = name.replace(' ', "_");
        let poe2db_url = format!("https://poe2db.tw/us/{}", url_encode(&poe2db_slug));

        let idx = out.len();
        by_key.insert(merge_key, idx);
        out.push(WikiDbEntry {
            page_name,
            name,
            item_class,
            rarity,
            base_item,
            required_level,
            drop_level,
            source_category,
            source_short,
            where_to_find,
            stat_lines,
            help_text,
            icon_url,
            icon_cache_key,
            wiki_url,
            poe2db_url,
            extra_notes: None,
        });
    }

    out
}

fn sort_entries_by_relevance(entries: &mut [WikiDbEntry], query: &str) {
    fn rank<'a>(e: &'a WikiDbEntry, ql: &str) -> (u8, usize, &'a str) {
        let nl = e.name.to_ascii_lowercase();
        let r = if !ql.is_empty() && nl == ql {
            0
        } else if !ql.is_empty() && nl.starts_with(ql) {
            1
        } else if !ql.is_empty() && nl.contains(ql) {
            2
        } else if e.rarity.eq_ignore_ascii_case("unique") {
            3
        } else {
            4
        };
        (r, e.name.len(), e.name.as_str())
    }
    let ql = query.trim().to_ascii_lowercase();
    entries.sort_by(|a, b| rank(a, &ql).cmp(&rank(b, &ql)));
}

fn strip_inline_wiki_tooltip_blob(line: &str) -> String {
    // MediaWiki `explaintext=1` flattens inline PoE2 item hoverboxes right into prose, e.g.:
    // "Pragmatism is a unique Maji PlatemailMaji PlatemailArmour: 303Evasion: 276...Requires Level 65."
    const MARKERS: &[&str] = &[
        "Armour:",
        "Evasion:",
        "Energy Shield:",
        "Physical Damage:",
        "Elemental Damage:",
        "Critical Hit Chance:",
        "Attacks per Second:",
        "Quality:",
        "Block chance:",
        "Movement Speed:",
        "Requires Level",
        "Charm Slots:",
        "Item Level:",
    ];
    let mut earliest: Option<usize> = None;
    for marker in MARKERS {
        if let Some(pos) = line.find(marker) {
            if pos > 12 && line[..pos].ends_with(|c: char| c.is_ascii_alphanumeric() || c == ')') {
                earliest = Some(earliest.map_or(pos, |e| e.min(pos)));
            }
        }
    }
    let Some(pos) = earliest else {
        return line.to_string();
    };
    let mut before = line[..pos].trim_end();
    // Strip duplicated hoverbox header glued onto the base item name ("Maji PlatemailMaji Platemail").
    let max_half = (before.len() / 2).min(48);
    for len in (3..=max_half).rev() {
        let mid = before.len() - len;
        let start = mid - len;
        if !before.is_char_boundary(start) || !before.is_char_boundary(mid) {
            continue;
        }
        let starts_at_word = start == 0
            || before[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace());
        if starts_at_word && before[start..mid].eq_ignore_ascii_case(&before[mid..]) {
            before = before[..mid].trim_end();
            break;
        }
    }
    if before.is_empty() {
        return String::new();
    }
    if before.ends_with(['.', '!', '?']) {
        before.to_string()
    } else {
        format!("{before}.")
    }
}

fn extract_concise_wiki_notes(raw_extract: &str) -> String {
    let mut picked: Vec<String> = Vec::new();
    for raw_line in raw_extract.lines().map(str::trim) {
        if raw_line.is_empty() {
            continue;
        }
        let low = raw_line.to_ascii_lowercase();
        if low == "version history"
            || low == "references"
            || low == "see also"
            || low == "gallery"
            || low == "patch notes"
        {
            break;
        }
        if low == "item acquisition" || low == "mechanics" {
            continue;
        }
        let line = strip_inline_wiki_tooltip_blob(raw_line);
        if line.is_empty() {
            continue;
        }
        if line.len() > 260 {
            let trimmed: String = line.chars().take(240).collect();
            picked.push(format!("{trimmed}…"));
        } else {
            picked.push(line);
        }
        if picked.len() >= 3 {
            break;
        }
    }
    picked.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_poe2wiki_hoverboxes_and_classifies_quest_and_boss_drops() {
        let raw = r#"Drops from [[Zarokh, the Temporal]] when completing a Level 80+ [[Trial of the Sekhemas]] run using &lt;span class=&quot;hoverbox c-item-hoverbox&quot;&gt;&lt;span class=&quot;hoverbox__activator&quot;&gt;[[File:The Last Flame.png|16px]][[The Last Flame|The Last Flame]]&lt;/span&gt;&lt;span class=&quot;hoverbox__display&quot;&gt;&lt;span class=&quot;item-box&quot;&gt;NOISY TOOLTIP&lt;/span&gt;&lt;/span&gt;&lt;/span&gt;."#;
        let clean = clean_poe2wiki_markup(raw);
        assert!(clean.contains("Zarokh, the Temporal"), "got: {clean}");
        assert!(clean.contains("The Last Flame"), "got: {clean}");
        assert!(!clean.contains("NOISY TOOLTIP"), "must strip hoverbox display: {clean}");
        assert!(!clean.contains("[["), "must strip wiki brackets: {clean}");

        let (cat, short, _) = classify_source(&clean, "Body Armour", true, true, Some(80));
        assert_eq!(cat, SourceCategory::MobOrBoss);
        assert!(short.contains("Zarokh"));

        let quest_raw = "Obtained from [[Servi]] as a possible quest reward for completing [[The Slithering Dead]].";
        let qclean = clean_poe2wiki_markup(quest_raw);
        let (qcat, _, _) = classify_source(&qclean, "Quest Item", false, true, Some(1));
        assert_eq!(qcat, SourceCategory::Quest);

        let mob_raw = "Can drop randomly from [[Sun Clan Scavenger]] enemies in [[The Bone Pits]].";
        let mclean = clean_poe2wiki_markup(mob_raw);
        let (mcat, _, _) = classify_source(&mclean, "Quest Item", true, true, Some(1));
        assert_eq!(mcat, SourceCategory::MobOrBoss);
    }

    #[test]
    fn merges_multiple_quest_sources_for_same_item() {
        let rows = vec![
            serde_json::json!({
                "title": {
                    "page": "Book of Specialisation",
                    "name": "Book of Specialisation",
                    "class": "Quest Item",
                    "rarity": "Normal",
                    "drop enabled": "0",
                    "is drop restricted": "1",
                    "drop text": "Obtained by defeating [[The Abominable Yeti]] then speaking to [[Hilda]]."
                }
            }),
            serde_json::json!({
                "title": {
                    "page": "Book of Specialisation",
                    "name": "Book of Specialisation",
                    "class": "Quest Item",
                    "rarity": "Normal",
                    "drop enabled": "0",
                    "is drop restricted": "1",
                    "drop text": "Obtained from [[The Hooded One]] at [[Kingsmarch]] after completing all three [[Interlude]] areas."
                }
            }),
        ];
        let merged = parse_and_merge_cargo_rows(&rows);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].where_to_find.len(), 2);
        assert!(merged[0].where_to_find[0].contains("The Abominable Yeti"));
        assert!(merged[0].where_to_find[1].contains("The Hooded One"));
    }

    #[test]
    fn builds_direct_mediawiki_static_icon_url_and_decodes_entities() {
        assert_eq!(
            poe2wiki_static_icon_url("File:Ab Aeterno inventory icon.png").as_deref(),
            Some("https://www.poe2wiki.net/images/c/cd/Ab_Aeterno_inventory_icon.png")
        );
        assert_eq!(
            poe2wiki_static_icon_url("File:Alchemist&#039;s Boon inventory icon.png").as_deref(),
            Some("https://www.poe2wiki.net/images/7/7a/Alchemist%27s_Boon_inventory_icon.png")
        );
        let noisy = "Pragmatism is a unique Maji PlatemailMaji PlatemailArmour: 303Evasion: 276Movement Speed: -4.0%Requires Level 65, 67 Str, 67 Dex.\nGrants Wildwood Empowerment Bonuses based on your Charms.";
        let cleaned = extract_concise_wiki_notes(noisy);
        assert!(cleaned.starts_with("Pragmatism is a unique Maji Platemail."), "got: {cleaned}");
        assert!(!cleaned.contains("PlatemailMaji"), "got: {cleaned}");
        assert!(cleaned.contains("Wildwood Empowerment"), "got: {cleaned}");
    }

    #[test]
    #[ignore]
    fn live_poe2wiki_smoke() {
        let mut client = WikiDbClient::new();
        for (q, filter) in [
            ("Ingenuity", InfoDbFilter::All),
            ("Sacrificial Heart", InfoDbFilter::All),
            ("Venom Draught", InfoDbFilter::Quest),
            ("Book of Specialisation", InfoDbFilter::Quest),
            ("Lesser Jeweller's Orb", InfoDbFilter::Currency),
        ] {
            let res = client.search(q, filter).expect("live poe2wiki query failed");
            assert!(
                !res.entries.is_empty(),
                "expected matches for query={q} filter={filter:?}"
            );
            let top = &res.entries[0];
            eprintln!(
                "[LIVE] {q} -> {} [{}] ({}ms): {:?}",
                top.name,
                top.source_category.badge(),
                res.elapsed_ms,
                top.where_to_find
            );
        }
    }
}
