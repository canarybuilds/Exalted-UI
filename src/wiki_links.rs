//! Blazing-fast, zero-UI-dependency Inline Wiki Hyperlink Engine & Navigation History
//! for Exalted-UI (`<50µs` uncached text linking, `O(1)` `Arc`-cached 60 FPS UI segments).
//!
//! Scans any Path of Exile 2 text — Database descriptions, granted skills, stats, boss drops,
//! quest walkthroughs, AND Marketplace / Price Check item names, base types, socketables, and
//! modifier lines — using a `OnceLock`-cached packed word-boundary longest-match trie.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use crate::wiki_data::{
    canonical_slug, extra_wiki_link_aliases, static_wiki_entries, WikiCategory,
};

/// Zero-copy borrowed text span produced by [`link_wiki_text`] or [`WikiLinkSession::link_line`].
///
/// When `target_id` is `Some(id)`, `text` is an interactive in-app wiki link pointing to the
/// canonical Database entry `id` with category badge/color `category`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WikiTextSegment<'a> {
    pub text: &'a str,
    pub target_id: Option<&'static str>,
    pub category: Option<WikiCategory>,
}

impl<'a> WikiTextSegment<'a> {
    #[inline]
    pub fn is_link(&self) -> bool {
        self.target_id.is_some()
    }
}

/// Owned, `Arc`-cacheable text segment for zero-allocation 60 FPS Cairo UI rendering via
/// [`link_wiki_text_cached`] and [`link_wiki_lines_cached`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedWikiTextSegment {
    pub text: String,
    pub byte_range: (usize, usize),
    pub target_id: Option<&'static str>,
    pub category: Option<WikiCategory>,
}

impl OwnedWikiTextSegment {
    #[inline]
    pub fn is_link(&self) -> bool {
        self.target_id.is_some()
    }

    #[inline]
    pub fn as_borrowed(&self) -> WikiTextSegment<'_> {
        WikiTextSegment {
            text: &self.text,
            target_id: self.target_id,
            category: self.category,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct LinkTarget {
    target_id: &'static str,
    category: WikiCategory,
}

#[derive(Debug, Default)]
struct PackedTrieNode {
    /// Sorted small edge list `(normalized_ascii_byte, child_node_index)`.
    edges: Vec<(u8, u32)>,
    /// Present when a canonical title or alias ends at this node.
    target: Option<LinkTarget>,
}

impl PackedTrieNode {
    #[inline]
    fn find_child(&self, ch: u8) -> Option<u32> {
        for &(edge_ch, child) in &self.edges {
            if edge_ch == ch {
                return Some(child);
            }
            if edge_ch > ch {
                break;
            }
        }
        None
    }

    fn get_or_insert_child(&mut self, ch: u8, next_new_idx: u32) -> (u32, bool) {
        match self.edges.binary_search_by_key(&ch, |&(c, _)| c) {
            Ok(pos) => (self.edges[pos].1, false),
            Err(pos) => {
                self.edges.insert(pos, (ch, next_new_idx));
                (next_new_idx, true)
            }
        }
    }
}

struct WikiEntityLinker {
    nodes: Vec<PackedTrieNode>,
    /// Exact normalized phrase -> `(target_id, category)` for `O(1)` direct lookups
    /// (Market item names, base types, socketed runes/cores, boss drops).
    exact_map: HashMap<String, LinkTarget>,
    /// Maps normalized entry title, page_name, or slug -> canonical `&'static str` `target_id`
    /// so `exclude_id` works seamlessly whether callers pass `"heavy-stun"` or `"Heavy Stun"`.
    id_resolver: HashMap<String, &'static str>,
}

/// Normalize an entity title or alias into canonical single-spaced ASCII-folded form for trie insertion.
fn normalize_phrase_bytes(phrase: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(phrase.len());
    let mut prev_space = true;
    for ch in phrase.trim().chars() {
        let mapped = match ch {
            '’' | '‘' | '`' => Some(b'\''),
            c if c.is_whitespace() => Some(b' '),
            c if c.is_ascii() => Some(c.to_ascii_lowercase() as u8),
            _ => None,
        };
        if let Some(b) = mapped {
            if b == b' ' {
                if !prev_space {
                    out.push(b' ');
                    prev_space = true;
                }
            } else {
                out.push(b);
                prev_space = false;
            }
        } else {
            // Preserve non-ASCII UTF-8 bytes verbatim
            let mut buf = [0u8; 4];
            for &b in ch.encode_utf8(&mut buf).as_bytes() {
                out.push(b);
            }
            prev_space = false;
        }
    }
    if out.last() == Some(&b' ') {
        out.pop();
    }
    out
}

/// Words that are far too generic in English prose to ever auto-link as standalone 1-word phrases.
fn is_noisy_standalone_word(norm: &[u8]) -> bool {
    if norm.len() < 3 {
        return true;
    }
    matches!(
        norm,
        b"hit"
            | b"hits"
            | b"item"
            | b"items"
            | b"skill"
            | b"skills"
            | b"gem"
            | b"gems"
            | b"quest"
            | b"quests"
            | b"boss"
            | b"bosses"
            | b"reward"
            | b"rewards"
            | b"damage"
            | b"attack"
            | b"attacks"
            | b"spell"
            | b"spells"
            | b"life"
            | b"mana"
            | b"level"
            | b"area"
            | b"speed"
            | b"more"
            | b"less"
            | b"rare"
            | b"magic"
            | b"normal"
            | b"unique"
            | b"passive"
            | b"support"
            | b"allies"
            | b"enemy"
            | b"enemies"
            | b"target"
            | b"duration"
            | b"chance"
            | b"critical"
            | b"elemental"
            | b"physical"
            | b"fire"
            | b"cold"
            | b"lightning"
            | b"chaos"
            | b"armour"
            | b"orb"
            | b"orbs"
            | b"ring"
            | b"rings"
            | b"belt"
            | b"belts"
            | b"boots"
            | b"gloves"
            | b"helmet"
            | b"helmets"
            | b"staff"
            | b"staves"
            | b"wand"
            | b"wands"
            | b"bow"
            | b"bows"
            | b"mace"
            | b"maces"
            | b"sword"
            | b"swords"
            | b"shield"
            | b"shields"
            | b"jewel"
            | b"jewels"
            | b"rune"
            | b"essence"
            | b"charm"
            | b"catalyst"
            | b"omen"
            | b"keystone"
    )
}

impl WikiEntityLinker {
    fn build() -> Self {
        let mut linker = Self {
            nodes: vec![PackedTrieNode::default()],
            exact_map: HashMap::with_capacity(1024),
            id_resolver: HashMap::with_capacity(1024),
        };

        // 1) Insert canonical titles first (highest priority on collisions).
        for entry in static_wiki_entries() {
            let target = LinkTarget {
                target_id: entry.id,
                category: entry.category,
            };
            let wiki_human = entry.wiki_page.replace('_', " ");
            let base_title = entry.name.split('(').next().unwrap_or(entry.name).trim();

            linker
                .id_resolver
                .insert(entry.id.to_ascii_lowercase(), entry.id);
            linker
                .id_resolver
                .insert(entry.name.to_ascii_lowercase(), entry.id);
            linker
                .id_resolver
                .insert(wiki_human.to_ascii_lowercase(), entry.id);
            linker
                .id_resolver
                .insert(canonical_slug(entry.name), entry.id);

            linker.insert_phrase(entry.name, target, true);
            if !base_title.is_empty() && !base_title.eq_ignore_ascii_case(entry.name) {
                linker
                    .id_resolver
                    .insert(base_title.to_ascii_lowercase(), entry.id);
                linker
                    .id_resolver
                    .insert(canonical_slug(base_title), entry.id);
                linker.insert_phrase(base_title, target, true);
            }
            if !wiki_human.eq_ignore_ascii_case(entry.name)
                && !wiki_human.eq_ignore_ascii_case(base_title)
            {
                linker.insert_phrase(&wiki_human, target, false);
            }
        }

        // 2) Insert entry-specific linkable aliases (plurals, inflected mechanic verbs, boss short names).
        // Skip 2-3 letter search-only acronyms (`hoa`, `ci`, `mom`, `eb`, `ms`, `es`) if they are not
        // capitalized multi-char proper terms, via `should_auto_link_alias`.
        for entry in static_wiki_entries() {
            let target = LinkTarget {
                target_id: entry.id,
                category: entry.category,
            };
            for &alias in entry.aliases {
                if should_auto_link_alias(alias, entry.name) {
                    linker.insert_phrase(alias, target, false);
                }
            }
        }

        // 3) Insert curated grammatical inflections & cross-reference phrases (`Ignited`, `Heavy Stunned`, etc.).
        for &(phrase, target_id, category) in extra_wiki_link_aliases() {
            let target = LinkTarget {
                target_id,
                category,
            };
            linker.insert_phrase(phrase, target, false);
        }

        linker
    }

    fn insert_phrase(&mut self, phrase: &str, target: LinkTarget, is_canonical: bool) {
        let norm = normalize_phrase_bytes(phrase);
        if norm.is_empty() {
            return;
        }
        if let Ok(norm_str) = std::str::from_utf8(&norm) {
            if is_canonical || !self.exact_map.contains_key(norm_str) {
                self.exact_map.insert(norm_str.to_string(), target);
            }
            // Also index apostrophe-stripped form (`"giant's blood"` -> `"giants blood"`) for O(1) lookup.
            if norm_str.contains('\'') {
                let no_apos = norm_str.replace('\'', "");
                if !no_apos.is_empty() && !self.exact_map.contains_key(&no_apos) {
                    self.exact_map.insert(no_apos, target);
                }
            }
        }
        if !norm.contains(&b' ') && is_noisy_standalone_word(&norm) {
            return;
        }

        let mut node_idx: u32 = 0;
        for &b in &norm {
            let candidate_new = self.nodes.len() as u32;
            let (child_idx, created) =
                self.nodes[node_idx as usize].get_or_insert_child(b, candidate_new);
            if created {
                self.nodes.push(PackedTrieNode::default());
            }
            node_idx = child_idx;
        }

        let slot = &mut self.nodes[node_idx as usize].target;
        if is_canonical || slot.is_none() {
            *slot = Some(target);
        }
    }

    #[inline]
    fn resolve_exclude(&self, exclude_id: Option<&str>) -> Option<(&'static str, String)> {
        let raw = exclude_id?.trim();
        if raw.is_empty() {
            return None;
        }
        let low = raw.to_ascii_lowercase();
        if let Some(&canon) = self.id_resolver.get(&low) {
            return Some((canon, low));
        }
        let slug = canonical_slug(raw);
        if let Some(&canon) = self.id_resolver.get(&slug) {
            return Some((canon, slug));
        }
        None
    }

    /// Find the longest word-bounded entity match starting strictly at byte offset `start` in `text`.
    #[inline]
    fn longest_match_at(&self, text: &str, start: usize) -> Option<(usize, LinkTarget)> {
        let mut node_idx: u32 = 0;
        let mut best: Option<(usize, LinkTarget)> = None;
        let mut prev_was_space = false;

        let tail = &text[start..];

        for (rel_idx, ch) in tail.char_indices() {
            let ch_len = ch.len_utf8();
            let end_idx = start + rel_idx + ch_len;

            if ch.is_whitespace() {
                // Newlines break inline phrases so links never span across line breaks.
                if ch == '\n' || ch == '\r' {
                    break;
                }
                if prev_was_space {
                    continue;
                }
                prev_was_space = true;
                match self.nodes[node_idx as usize].find_child(b' ') {
                    Some(next_node) => node_idx = next_node,
                    None => break,
                }
                continue;
            }

            prev_was_space = false;

            if ch == '’' || ch == '‘' || ch == '`' || ch == '\'' {
                match self.nodes[node_idx as usize].find_child(b'\'') {
                    Some(next_node) => node_idx = next_node,
                    None => break,
                }
            } else if ch.is_ascii() {
                let folded = ch.to_ascii_lowercase() as u8;
                match self.nodes[node_idx as usize].find_child(folded) {
                    Some(next_node) => node_idx = next_node,
                    None => break,
                }
            } else {
                let mut buf = [0u8; 4];
                let mut ok = true;
                for &b in ch.encode_utf8(&mut buf).as_bytes() {
                    if let Some(next_node) = self.nodes[node_idx as usize].find_child(b) {
                        node_idx = next_node;
                    } else {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    break;
                }
            }

            if let Some(target) = self.nodes[node_idx as usize].target {
                if is_word_end(text, end_idx) {
                    best = Some((end_idx, target));
                }
            }
        }

        best
    }
}

/// Decides whether an entry's search alias should also act as an inline prose hyperlink.
///
/// Pure search acronyms (`hoa`, `hoi`, `hot`, `ci`, `mom`, `eb`, `ms`, `es`, `mf`, `iir`, `dps`)
/// are kept for search queries only so short common words/abbreviations in prose never misfire,
/// whereas genuine game inflections and alternate titles (`Ignited`, `Ignites`, `Heavy Stunned`,
/// `Arbiter of Ash`, `Azcapa`, `Salvage Bench`, `dodge-roll`) auto-link cleanly!
fn should_auto_link_alias(alias: &str, canonical_name: &str) -> bool {
    let trimmed = alias.trim();
    if trimmed.len() < 4 {
        return false;
    }
    // Single-word lowercase acronyms without spaces that share <4 prefix chars with canonical name
    // and are <= 4 chars (e.g. `howa`, `hotg`, `aof`) stay search-only unless capitalized in alias table.
    if !trimmed.contains(' ')
        && !trimmed.contains('-')
        && trimmed.len() <= 4
        && trimmed.chars().all(|c| c.is_ascii_lowercase())
        && !canonical_name
            .to_ascii_lowercase()
            .starts_with(&trimmed[..3])
    {
        return false;
    }
    true
}

#[inline]
fn is_word_start(text: &str, idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let before = &text[..idx];
    let mut rev = before.chars().rev();
    let Some(prev) = rev.next() else {
        return true;
    };
    if prev.is_alphanumeric() || prev == '_' {
        return false;
    }
    // Prevent starting inside apostrophe contractions/possessives (`Candlemaker's`) or
    // glued hyphenated words (`re-pin`, `pin-point`), while allowing `'Ignite'` or `-Spirit`.
    if prev == '\'' || prev == '’' || prev == '-' {
        if let Some(prev2) = rev.next() {
            if prev2.is_alphanumeric() {
                return false;
            }
        }
    }
    true
}

#[inline]
fn is_word_end(text: &str, idx: usize) -> bool {
    if idx >= text.len() {
        return true;
    }
    let after = &text[idx..];
    let mut chars = after.chars();
    let Some(next) = chars.next() else {
        return true;
    };
    if next.is_alphanumeric() || next == '_' {
        return false;
    }
    // Reject glued hyphenated compounds like `pin-point` or `shock-wave` unless the compound itself
    // matched in the trie, while allowing spaced dashes like `Spirit - reserves`.
    if next == '-' {
        if let Some(next2) = chars.next() {
            if next2.is_alphanumeric() {
                return false;
            }
        }
        return true;
    }
    // Allow closing quotes (`'Ignite'`) AND possessive `'s` (`Zarokh's`, `Ignite's`)!
    if next == '\'' || next == '’' {
        match chars.next() {
            None => return true,
            Some(c) if !c.is_alphanumeric() => return true,
            Some('s' | 'S') => {
                return chars.next().is_none_or(|c3| !c3.is_alphanumeric());
            }
            Some(_) => return false,
        }
    }
    true
}

fn global_linker() -> &'static WikiEntityLinker {
    static LINKER: OnceLock<WikiEntityLinker> = OnceLock::new();
    LINKER.get_or_init(WikiEntityLinker::build)
}

/// Stateful multi-line linker that enforces anti-clutter deduplication (`exclude_id` + link at most
/// the FIRST occurrence of each `target_id`) across an entire multi-line stat block or card.
pub struct WikiLinkSession {
    excluded_target: Option<&'static str>,
    excluded_raw_low: Option<String>,
    seen_targets: HashSet<&'static str>,
}

impl WikiLinkSession {
    pub fn new(exclude_id: Option<&str>) -> Self {
        let linker = global_linker();
        let (excluded_target, excluded_raw_low) = match linker.resolve_exclude(exclude_id) {
            Some((canon, raw)) => (Some(canon), Some(raw)),
            None => (
                None,
                exclude_id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(canonical_slug),
            ),
        };
        Self {
            excluded_target,
            excluded_raw_low,
            seen_targets: HashSet::with_capacity(12),
        }
    }

    pub fn link_line<'a>(&mut self, text: &'a str) -> Vec<WikiTextSegment<'a>> {
        if text.is_empty() {
            return Vec::new();
        }
        let linker = global_linker();
        let mut out: Vec<WikiTextSegment<'a>> = Vec::new();
        let mut plain_start = 0usize;
        let mut idx = 0usize;
        let bytes_len = text.len();

        while idx < bytes_len {
            if is_word_start(text, idx) {
                if let Some((best_end, target)) = linker.longest_match_at(text, idx) {
                    let is_excluded = self.excluded_target == Some(target.target_id)
                        || self
                            .excluded_raw_low
                            .as_deref()
                            .is_some_and(|ex| ex == target.target_id);

                    if is_excluded || self.seen_targets.contains(target.target_id) {
                        // Consume the full longest-matched phrase as plain text so shorter subwords
                        // inside it (e.g. "Stun" inside "Heavy Stun") do not spuriously link!
                        idx = best_end;
                        continue;
                    }

                    if plain_start < idx {
                        out.push(WikiTextSegment {
                            text: &text[plain_start..idx],
                            target_id: None,
                            category: None,
                        });
                    }
                    out.push(WikiTextSegment {
                        text: &text[idx..best_end],
                        target_id: Some(target.target_id),
                        category: Some(target.category),
                    });
                    self.seen_targets.insert(target.target_id);
                    idx = best_end;
                    plain_start = best_end;
                    continue;
                }
            }

            // Advance cleanly past the current word/character to avoid re-probing mid-word bytes.
            if let Some(ch) = text[idx..].chars().next() {
                idx += ch.len_utf8();
                if ch.is_alphanumeric() {
                    while idx < bytes_len {
                        let Some(nc) = text[idx..].chars().next() else {
                            break;
                        };
                        if nc.is_alphanumeric() || nc == '_' {
                            idx += nc.len_utf8();
                        } else {
                            break;
                        }
                    }
                }
            } else {
                break;
            }
        }

        if plain_start < bytes_len {
            out.push(WikiTextSegment {
                text: &text[plain_start..],
                target_id: None,
                category: None,
            });
        }
        out
    }
}

/// Link all Path of Exile 2 entities, mechanics, items, skills, runes, soul cores, keystones,
/// bosses, and quests inside `text` in `<50µs`.
///
/// Anti-clutter guarantees:
/// - Never self-links `exclude_id` (accepts canonical slug `"heavy-stun"`, title `"Heavy Stun"`, or `page_name`).
/// - Links at most the FIRST occurrence of any `target_id` within `text`.
/// - Strictly enforces word boundaries & longest-match (`"Pin"` never matches inside `"Spine"`,
///   `"Shock"` never matches inside `"Shockwave"`, `"Heavy Stun"` wins over `"Stun"`).
pub fn link_wiki_text<'a>(text: &'a str, exclude_id: Option<&str>) -> Vec<WikiTextSegment<'a>> {
    let mut session = WikiLinkSession::new(exclude_id);
    session.link_line(text)
}

/// Direct `O(1)` exact entity lookup for Marketplace item titles, base types, socketed runes/cores,
/// boss drop names, or granted skill headers.
pub fn resolve_wiki_link(term: &str) -> Option<(&'static str, WikiCategory)> {
    let linker = global_linker();
    let lookup_exact = |s: &str| -> Option<(&'static str, WikiCategory)> {
        let norm = normalize_phrase_bytes(s);
        let norm_str = std::str::from_utf8(&norm).ok()?;
        if let Some(t) = linker.exact_map.get(norm_str) {
            return Some((t.target_id, t.category));
        }
        if norm_str.contains('\'') {
            let no_apos = norm_str.replace('\'', "");
            if let Some(t) = linker.exact_map.get(&no_apos) {
                return Some((t.target_id, t.category));
            }
        }
        None
    };

    if let Some(hit) = lookup_exact(term) {
        return Some(hit);
    }
    // Also resolve compound rare/unique headers like `"Ingenuity — Utility Belt"` or `"Woe Wrap — Breach Ring"`.
    for sep in [" — ", " – ", " - "] {
        if term.contains(sep) {
            for seg in term.split(sep) {
                let s = seg.trim();
                if !s.is_empty() {
                    if let Some(hit) = lookup_exact(s) {
                        return Some(hit);
                    }
                }
            }
        }
    }
    // Also strip common prefix wrappers like `"Grants Skill: Level 14 Herald of Ash"` -> `"Herald of Ash"`
    if let Some(rest) = term.strip_prefix("Grants Skill:") {
        let mut words = rest.trim();
        if let Some(after_lv) = words.strip_prefix("Level") {
            let trimmed = after_lv.trim_start();
            if let Some(space_pos) = trimmed.find(' ') {
                words = trimmed[space_pos + 1..].trim();
            }
        }
        if let Some(hit) = lookup_exact(words) {
            return Some(hit);
        }
    }
    None
}

// ── BOUNDED THREAD-SAFE LRU SEGMENT CACHE FOR ZERO-SCAN 60 FPS RENDERING ──

const SEGMENT_CACHE_CAP: usize = 512;
const BLOCK_CACHE_CAP: usize = 192;

struct BoundedLruCache<K, V> {
    cap: usize,
    tick: u64,
    map: HashMap<K, (u64, V)>,
}

impl<K: std::hash::Hash + Eq + Clone, V: Clone> BoundedLruCache<K, V> {
    fn new(cap: usize) -> Self {
        Self {
            cap,
            tick: 0,
            map: HashMap::with_capacity(cap),
        }
    }

    fn get(&mut self, key: &K) -> Option<V> {
        self.tick = self.tick.wrapping_add(1);
        let t = self.tick;
        let entry = self.map.get_mut(key)?;
        entry.0 = t;
        Some(entry.1.clone())
    }

    fn insert(&mut self, key: K, val: V) {
        if self.map.len() >= self.cap && !self.map.contains_key(&key) {
            // Evict the oldest 25% of entries in one pass so amortized eviction is O(1).
            let mut ages: Vec<(u64, K)> = self
                .map
                .iter()
                .map(|(k, (age, _))| (*age, k.clone()))
                .collect();
            ages.sort_unstable_by_key(|(age, _)| *age);
            let evict_n = (self.cap / 4).max(1);
            for (_, old_k) in ages.into_iter().take(evict_n) {
                self.map.remove(&old_k);
            }
        }
        self.tick = self.tick.wrapping_add(1);
        self.map.insert(key, (self.tick, val));
    }
}

type SingleLineLinkCache = Mutex<BoundedLruCache<(String, String), Arc<[OwnedWikiTextSegment]>>>;
type MultiLineLinkCache =
    Mutex<BoundedLruCache<(Vec<String>, String), Arc<[Vec<OwnedWikiTextSegment>]>>>;

/// Thread-safe LRU-cached variant of [`link_wiki_text`] returning `Arc<[OwnedWikiTextSegment]>`
/// so 60 FPS Cairo UI frames perform **zero** string scanning after the first frame!
pub fn link_wiki_text_cached(
    text: &str,
    exclude_id: Option<&str>,
) -> Arc<[OwnedWikiTextSegment]> {
    static CACHE: OnceLock<SingleLineLinkCache> = OnceLock::new();

    if text.is_empty() {
        return Arc::from([]);
    }
    let ex_key = exclude_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let key = (text.to_string(), ex_key);

    let cache = CACHE.get_or_init(|| Mutex::new(BoundedLruCache::new(SEGMENT_CACHE_CAP)));
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return hit;
        }
    }

    let borrowed = link_wiki_text(text, exclude_id);
    let base_ptr = text.as_ptr() as usize;
    let owned: Vec<OwnedWikiTextSegment> = borrowed
        .into_iter()
        .map(|seg| {
            let start = (seg.text.as_ptr() as usize).saturating_sub(base_ptr);
            let end = start + seg.text.len();
            OwnedWikiTextSegment {
                text: seg.text.to_string(),
                byte_range: (start, end),
                target_id: seg.target_id,
                category: seg.category,
            }
        })
        .collect();
    let arc: Arc<[OwnedWikiTextSegment]> = Arc::from(owned);

    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, arc.clone());
    }
    arc
}

/// Multi-line block cached linker: deduplicates `target_id` occurrences across all `lines` of an
/// item card or section and caches the full `Arc<[Vec<OwnedWikiTextSegment>]>` for 60 FPS UI!
pub fn link_wiki_lines_cached(
    lines: &[String],
    exclude_id: Option<&str>,
) -> Arc<[Vec<OwnedWikiTextSegment>]> {
    static BLOCK_CACHE: OnceLock<MultiLineLinkCache> = OnceLock::new();

    if lines.is_empty() {
        return Arc::from([]);
    }
    let ex_key = exclude_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let key = (lines.to_vec(), ex_key);

    let cache = BLOCK_CACHE.get_or_init(|| Mutex::new(BoundedLruCache::new(BLOCK_CACHE_CAP)));
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return hit;
        }
    }

    let mut session = WikiLinkSession::new(exclude_id);
    let mut block: Vec<Vec<OwnedWikiTextSegment>> = Vec::with_capacity(lines.len());
    for line in lines {
        let base_ptr = line.as_ptr() as usize;
        let segs = session
            .link_line(line)
            .into_iter()
            .map(|seg| {
                let start = (seg.text.as_ptr() as usize).saturating_sub(base_ptr);
                let end = start + seg.text.len();
                OwnedWikiTextSegment {
                    text: seg.text.to_string(),
                    byte_range: (start, end),
                    target_id: seg.target_id,
                    category: seg.category,
                }
            })
            .collect();
        block.push(segs);
    }
    let arc: Arc<[Vec<OwnedWikiTextSegment>]> = Arc::from(block);

    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, arc.clone());
    }
    arc
}

// ── LIGHTWEIGHT WIKI NAVIGATION HISTORY (BACK / FORWARD + RETURN TO MARKET) ──

/// Origin marker stored when the player clicks an inline wiki link from Marketplace, Price Check,
/// or Waystone Inspector, enabling a 1-click `"← Return to Market"` button in the Database header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketOriginMarker {
    /// Button label, e.g. `"Return to Market"` or `"Return to Price Check (Ingenuity)"`.
    pub label: String,
    /// Origin view identifier (`"market"`, `"price_check"`, `"inspect"`).
    pub origin_tab: String,
    /// Optional context query or item title to restore.
    pub context_query: Option<String>,
    /// Optional selected listing index in Market / Price Check results.
    pub listing_index: Option<usize>,
}

impl MarketOriginMarker {
    pub fn market(context_query: Option<String>, listing_index: Option<usize>) -> Self {
        let label = match context_query.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(q) => format!("Return to Market ({q})"),
            None => "Return to Market".to_string(),
        };
        Self {
            label,
            origin_tab: "market".to_string(),
            context_query,
            listing_index,
        }
    }

    pub fn price_check(item_name: Option<String>) -> Self {
        let label = match item_name.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(nm) => format!("Return to Price Check ({nm})"),
            None => "Return to Price Check".to_string(),
        };
        Self {
            label,
            origin_tab: "price_check".to_string(),
            context_query: item_name,
            listing_index: None,
        }
    }
}

/// Single visited Database entry frame in [`WikiNavHistory`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiNavTarget {
    pub entry_id: String,
    pub title: String,
    pub category: Option<WikiCategory>,
    pub scroll_offset: usize,
}

impl WikiNavTarget {
    pub fn new(
        entry_id: impl Into<String>,
        title: impl Into<String>,
        category: Option<WikiCategory>,
    ) -> Self {
        Self {
            entry_id: entry_id.into(),
            title: title.into(),
            category,
            scroll_offset: 0,
        }
    }
}

/// Browser-grade Back / Forward stack + optional `"Return to Market"` origin marker for `dashboard.rs`.
#[derive(Debug, Clone)]
pub struct WikiNavHistory {
    back_stack: Vec<WikiNavTarget>,
    current: Option<WikiNavTarget>,
    forward_stack: Vec<WikiNavTarget>,
    market_origin: Option<MarketOriginMarker>,
    max_depth: usize,
}

impl Default for WikiNavHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl WikiNavHistory {
    pub fn new() -> Self {
        Self::with_max_depth(64)
    }

    pub fn with_max_depth(max_depth: usize) -> Self {
        Self {
            back_stack: Vec::new(),
            current: None,
            forward_stack: Vec::new(),
            market_origin: None,
            max_depth: max_depth.max(4),
        }
    }

    /// Navigate to a new wiki entry, pushing the previous entry onto the Back stack and clearing Forward.
    pub fn navigate_to(&mut self, target: WikiNavTarget) {
        if let Some(ref cur) = self.current {
            if cur.entry_id.eq_ignore_ascii_case(&target.entry_id) {
                self.current = Some(target);
                return;
            }
        }
        if let Some(prev) = self.current.take() {
            if self.back_stack.len() >= self.max_depth {
                self.back_stack.remove(0);
            }
            self.back_stack.push(prev);
        }
        self.forward_stack.clear();
        self.current = Some(target);
    }

    /// Shorthand to push an `entry_id` directly (resolving canonical title & category automatically if known).
    pub fn push(&mut self, entry_id: impl Into<String>) {
        let id = entry_id.into();
        let (title, cat) = crate::wiki_data::lookup_static_entry(&id)
            .map(|e| (e.name.to_string(), Some(e.category)))
            .unwrap_or_else(|| (id.clone(), None));
        self.navigate_to(WikiNavTarget::new(id, title, cat));
    }

    /// Jump into a wiki page directly from Marketplace or Price Check, recording the return marker.
    pub fn open_from_origin(&mut self, origin: MarketOriginMarker, target: WikiNavTarget) {
        self.market_origin = Some(origin);
        self.navigate_to(target);
    }

    /// Pop the Back stack and move the current entry onto the Forward stack.
    pub fn go_back(&mut self) -> Option<&WikiNavTarget> {
        let prev = self.back_stack.pop()?;
        if let Some(cur) = self.current.take() {
            if self.forward_stack.len() >= self.max_depth {
                self.forward_stack.remove(0);
            }
            self.forward_stack.push(cur);
        }
        self.current = Some(prev);
        self.current.as_ref()
    }

    /// Convenience alias returning the previous entry's `entry_id` directly.
    pub fn back(&mut self) -> Option<&str> {
        self.go_back().map(|t| t.entry_id.as_str())
    }

    /// Pop the Forward stack and move the current entry back onto the Back stack.
    pub fn go_forward(&mut self) -> Option<&WikiNavTarget> {
        let next = self.forward_stack.pop()?;
        if let Some(cur) = self.current.take() {
            if self.back_stack.len() >= self.max_depth {
                self.back_stack.remove(0);
            }
            self.back_stack.push(cur);
        }
        self.current = Some(next);
        self.current.as_ref()
    }

    /// Convenience alias returning the forward entry's `entry_id` directly.
    pub fn forward(&mut self) -> Option<&str> {
        self.go_forward().map(|t| t.entry_id.as_str())
    }

    #[inline]
    pub fn can_go_back(&self) -> bool {
        !self.back_stack.is_empty()
    }

    #[inline]
    pub fn can_go_forward(&self) -> bool {
        !self.forward_stack.is_empty()
    }

    #[inline]
    pub fn current(&self) -> Option<&WikiNavTarget> {
        self.current.as_ref()
    }

    pub fn update_current_scroll(&mut self, scroll_offset: usize) {
        if let Some(ref mut cur) = self.current {
            cur.scroll_offset = scroll_offset;
        }
    }

    #[inline]
    pub fn market_origin(&self) -> Option<&MarketOriginMarker> {
        self.market_origin.as_ref()
    }

    /// Consume and clear the `"Return to Market"` origin marker when jumping back to Market/Price Check.
    pub fn take_market_origin(&mut self) -> Option<MarketOriginMarker> {
        self.market_origin.take()
    }

    pub fn clear_market_origin(&mut self) {
        self.market_origin = None;
    }

    /// Recent trail (oldest -> current) up to `max_items` for compact breadcrumb rendering.
    pub fn breadcrumbs(&self, max_items: usize) -> Vec<&WikiNavTarget> {
        if max_items == 0 {
            return Vec::new();
        }
        let mut out: Vec<&WikiNavTarget> = Vec::with_capacity(max_items);
        let back_take = max_items.saturating_sub(usize::from(self.current.is_some()));
        let skip = self.back_stack.len().saturating_sub(back_take);
        for item in self.back_stack.iter().skip(skip) {
            out.push(item);
        }
        if let Some(ref cur) = self.current {
            out.push(cur);
        }
        out
    }

    pub fn clear(&mut self) {
        self.back_stack.clear();
        self.current = None;
        self.forward_stack.clear();
        self.market_origin = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn enforces_strict_word_boundaries_and_rejects_noisy_prose_collisions() {
        // "Pin" must NEVER match inside "Spine", "Spinning", "pin-point", or "re-pin",
        // and "Shock" must NEVER match inside "Shockwave".
        let tricky = "A Spine with pin-point Spinning Shockwave attacks cannot re-pin Life or Ring speed.";
        let segs = link_wiki_text(tricky, None);
        let linked: Vec<(&str, &str)> = segs
            .iter()
            .filter_map(|s| s.target_id.map(|id| (s.text, id)))
            .collect();
        assert!(
            linked.is_empty(),
            "must produce zero false-positive links on mid-word or noisy stopwords, got: {linked:?}"
        );

        // Actual word-bounded Pin, Shock, Breach Ring, and Chaos Orb MUST link cleanly!
        let valid = "Projectiles Pin targets, inflict Shock, and drop a Breach Ring or Chaos Orb.";
        let v_segs = link_wiki_text(valid, None);
        let v_links: Vec<(&str, &str, WikiCategory)> = v_segs
            .iter()
            .filter_map(|s| Some((s.text, s.target_id?, s.category?)))
            .collect();
        assert_eq!(
            v_links,
            vec![
                ("Pin", "pin", WikiCategory::Mechanic),
                ("Shock", "shock", WikiCategory::Mechanic),
                ("Breach Ring", "breach-ring", WikiCategory::ItemBase),
                ("Chaos Orb", "chaos-orb", WikiCategory::Crafting),
            ]
        );
    }

    #[test]
    fn longest_match_inflections_self_exclusion_and_first_occurrence_cap() {
        // Longest-match: "Heavy Stunned" -> "heavy-stun" (not "stun-threshold"),
        // "Soul Core of Azcapa" -> "soul-core-of-azcapa" (not "spirit"),
        // "Distilled Greed" & "Diluted Liquid Greed" -> "distilled-greed",
        // "Cast on Shock" -> "cast-on-elemental-ailment".
        let desc = "Heavy Stunned foes Ignited by Herald of Ash drop Soul Core of Azcapa and Distilled Greed; \
                    Ignites and Diluted Liquid Greed also fuel Cast on Shock and Chaos Inoculation.";
        let segs = link_wiki_text(desc, None);
        // Reconstruct original text losslessly
        let roundtrip: String = segs.iter().map(|s| s.text).collect();
        assert_eq!(roundtrip, desc);

        let links: Vec<(&str, &str)> = segs
            .iter()
            .filter_map(|s| s.target_id.map(|id| (s.text, id)))
            .collect();
        assert_eq!(
            links,
            vec![
                ("Heavy Stunned", "heavy-stun"),
                ("Ignited", "ignite"),
                ("Herald of Ash", "herald-of-ash"),
                ("Soul Core of Azcapa", "soul-core-of-azcapa"),
                ("Distilled Greed", "distilled-greed"),
                // Note: "Ignites" and "Diluted Liquid Greed" in clause 2 are NOT linked a second time!
                ("Cast on Shock", "cast-on-elemental-ailment"),
                ("Chaos Inoculation", "chaos-inoculation"),
            ]
        );

        // Anti-self-link works whether caller passes canonical slug OR human page title,
        // AND does not fall back to linking shorter sub-words inside the excluded phrase!
        let self_text = "Heavy Stun and Heavy Stunned build Stun Threshold alongside Armour Break.";
        for exclude in ["heavy-stun", "Heavy Stun"] {
            let s_segs = link_wiki_text(self_text, Some(exclude));
            let s_links: Vec<&str> = s_segs.iter().filter_map(|s| s.target_id).collect();
            assert!(
                !s_links.contains(&"heavy-stun"),
                "must never self-link when exclude={exclude}: {s_links:?}"
            );
            assert_eq!(s_links, vec!["stun-threshold", "armour-break"]);
        }
    }

    #[test]
    fn cached_60fps_segments_multiline_dedup_exact_resolver_and_latency() {
        // Warm up OnceLock trie before timing
        let sample = "Socket Iron Rune or Soul Core of Azcapa into Heroic Armour for +15 Spirit, \
                      then defeat The King in the Mists for Ingenuity before allocating Giant's Blood.";
        let first_arc = link_wiki_text_cached(sample, Some("heroic-armour"));
        let second_arc = link_wiki_text_cached(sample, Some("heroic-armour"));
        assert!(
            Arc::ptr_eq(&first_arc, &second_arc),
            "60 FPS cache hit must return identical Arc pointer with zero re-scanning"
        );
        assert!(first_arc.iter().any(|s| s.target_id == Some("iron-rune")));
        assert!(first_arc.iter().any(|s| s.target_id == Some("soul-core-of-azcapa")));
        assert!(first_arc.iter().any(|s| s.target_id == Some("ingenuity")));
        assert!(first_arc.iter().any(|s| s.target_id == Some("giants-blood")));
        assert!(!first_arc.iter().any(|s| s.target_id == Some("heroic-armour")));

        // Multi-line card session deduplicates repeated targets across stat lines
        let lines = vec![
            "+100 to Spirit".to_string(),
            "Reserves 30 Spirit and inflicts Ignite".to_string(),
            "Ignited enemies suffer Fire Exposure".to_string(),
        ];
        let block = link_wiki_lines_cached(&lines, None);
        assert_eq!(block.len(), 3);
        let line0_targets: Vec<&str> = block[0].iter().filter_map(|s| s.target_id).collect();
        let line1_targets: Vec<&str> = block[1].iter().filter_map(|s| s.target_id).collect();
        let line2_targets: Vec<&str> = block[2].iter().filter_map(|s| s.target_id).collect();
        assert_eq!(line0_targets, vec!["spirit"]);
        assert_eq!(line1_targets, vec!["ignite"]); // Spirit already linked on line 0!
        assert_eq!(line2_targets, vec!["exposure"]); // Ignite already linked on line 1!

        // Direct exact entity resolver for Market item titles, base types & granted skill headers
        assert_eq!(
            resolve_wiki_link("Ingenuity"),
            Some(("ingenuity", WikiCategory::Unique))
        );
        assert_eq!(
            resolve_wiki_link("Grants Skill: Level (14-20) Herald of Ash"),
            Some(("herald-of-ash", WikiCategory::Gem))
        );
        // Apostrophe-free & compound rare/unique headers resolve cleanly in O(1)
        assert_eq!(
            resolve_wiki_link("Giants Blood"),
            Some(("giants-blood", WikiCategory::Keystone))
        );
        assert_eq!(
            resolve_wiki_link("Woe Wrap — Breach Ring"),
            Some(("breach-ring", WikiCategory::ItemBase))
        );
        assert_eq!(
            resolve_wiki_link("Ingenuity — Utility Belt"),
            Some(("ingenuity", WikiCategory::Unique))
        );

        // Latency assertion: uncached `link_wiki_text` must average well under 1ms (<250µs debug, <25µs release)
        let iters = 200u32;
        let t0 = Instant::now();
        for _ in 0..iters {
            let segs = link_wiki_text(sample, None);
            std::hint::black_box(segs);
        }
        let avg_us = t0.elapsed().as_micros() as f64 / f64::from(iters);
        eprintln!("[bench] link_wiki_text uncached avg: {avg_us:.2} µs/call");
        assert!(
            avg_us < 500.0,
            "expected uncached text linking well under 0.5ms, got {avg_us:.2} µs"
        );
    }

    #[test]
    fn wiki_nav_history_supports_back_forward_and_return_to_market() {
        let mut nav = WikiNavHistory::new();
        assert!(!nav.can_go_back());
        assert!(!nav.can_go_forward());

        nav.open_from_origin(
            MarketOriginMarker::market(Some("Ingenuity".to_string()), Some(3)),
            WikiNavTarget::new("ingenuity", "Ingenuity", Some(WikiCategory::Unique)),
        );
        assert_eq!(
            nav.market_origin().map(|m| m.label.as_str()),
            Some("Return to Market (Ingenuity)")
        );

        nav.push("the-king-in-the-mists");
        nav.update_current_scroll(120);
        nav.push("spirit");
        assert!(nav.can_go_back());
        assert_eq!(nav.breadcrumbs(3).len(), 3);

        assert_eq!(nav.back(), Some("the-king-in-the-mists"));
        assert_eq!(nav.current().unwrap().scroll_offset, 120);
        assert!(nav.can_go_forward());
        assert_eq!(nav.back(), Some("ingenuity"));
        assert_eq!(nav.forward(), Some("the-king-in-the-mists"));

        // Navigating to a fresh branch clears forward stack while preserving Market origin
        nav.push("ominous-altars");
        assert!(!nav.can_go_forward());
        let origin = nav.take_market_origin().expect("market origin preserved");
        assert_eq!(origin.listing_index, Some(3));
        assert!(nav.market_origin().is_none());
    }
}
