use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::hash::Hash;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::Agent;

use crate::actions::{trade_site_url, url_encode};
use crate::config::{config_dir, ensure_dirs};
use crate::item_editor::{
    compute_normalized_potential, ItemEditorState, NormalizedItemPotential,
};
use crate::parser::{
    compute_roll_percentile, extract_alt_inspect_roll_bounds, parse_poe2_item, ItemCategory,
    ParsedPoe2Item, StatId,
};

/// Official PoE2 Trade2 stat lookup index (`"<group>:<normalized template>" -> "<trade2 stat id>"`).
#[allow(dead_code)]
pub type StatIndex = HashMap<String, String>;

const USER_AGENT: &str = "exalted-ui/0.1 (native-rust-poe2)";

/// Hard response-body ceilings preventing memory-exhaustion DoS on malformed or hostile HTTP payloads.
pub const MAX_TRADE_JSON_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_CATALOG_JSON_BYTES: usize = 12 * 1024 * 1024;

const META_OUTLIER_FLAG: &str = "_meta.outlier_flag";
const META_OUTLIER_REASON: &str = "_meta.outlier_code";
const META_OUTLIER_DISCOUNT_PCT: &str = "_meta.outlier_discount_pct";
const META_OUTLIER_CLUSTER_COUNT: &str = "_meta.outlier_cluster_count";
const META_OPEN_PREFIXES: &str = "_meta.open_prefixes";
const META_OPEN_SUFFIXES: &str = "_meta.open_suffixes";
const META_REQ_STR: &str = "_meta.req_str";
const META_REQ_DEX: &str = "_meta.req_dex";
const META_REQ_INT: &str = "_meta.req_int";
const META_DIV_TO_EX: &str = "_meta.div_to_ex";
const META_DIV_TO_CHAOS: &str = "_meta.div_to_chaos";
const META_ROLL_MIN_PREFIX: &str = "_meta.roll_min.";
const META_ROLL_MAX_PREFIX: &str = "_meta.roll_max.";
const META_ROLL_PCT_PREFIX: &str = "_meta.roll_pct.";
const META_MOD_ROLL_MIN_PREFIX: &str = "_meta.mod_roll_min.";
const META_MOD_ROLL_MAX_PREFIX: &str = "_meta.mod_roll_max.";
const META_MOD_ROLL_PCT_PREFIX: &str = "_meta.mod_roll_pct.";

/// Strict `https://` + Path of Exile / PoE2 economy / CDN domain allowlist validator.
/// Rejects `http://`, userinfo (`@`), control bytes, backslashes, path traversal (`..`),
/// non-443 ports, and any unapproved external host.
pub fn is_allowed_trade_network_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };
    if rest.is_empty()
        || trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || rest.contains('\\')
        || rest.contains("..")
    {
        return false;
    }
    let (authority, _path) = match rest.split_once('/') {
        Some((a, p)) => (a, p),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return false;
        }
        h
    } else {
        authority
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "www.pathofexile.com"
            | "pathofexile.com"
            | "poe2scout.com"
            | "www.poe2scout.com"
            | "api.poe2scout.com"
            | "poe.ninja"
            | "www.poe.ninja"
            | "api.exiledexchange2.dev"
            | "web.poecdn.com"
            | "cdn.poecdn.com"
            | "www.poe2wiki.net"
    )
}

/// Validate an outbound network URL against the strict HTTPS + PoE2 domain allowlist.
pub fn validate_outbound_trade_url(url: &str) -> Result<&str> {
    let trimmed = url.trim();
    if is_allowed_trade_network_url(trimmed) {
        Ok(trimmed)
    } else {
        Err(anyhow!("Blocked outbound trade request to non-allowlisted URL"))
    }
}

/// Ensure a browser-launchable Trade2 URL strictly targets official `https://www.pathofexile.com/trade2`
/// (or `https://pathofexile.com/trade2`).
#[allow(dead_code)]
pub fn sanitize_trade_site_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if !is_allowed_trade_network_url(trimmed) {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("https://www.pathofexile.com/trade2")
        || low.starts_with("https://pathofexile.com/trade2")
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Scrub `POESESSID`, `cf_clearance`, `Cookie`, `Set-Cookie`, `hideout_token`, and JWT-like tokens
/// so session credentials can NEVER leak into error messages, UI banners, logs, or panics.
pub fn sanitize_trade_error_text(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let mut out = raw.to_string();
    for needle in ["poesessid", "cf_clearance", "hideout_token"] {
        let mut search_from = 0usize;
        while search_from < out.len() {
            let low = out[search_from..].to_ascii_lowercase();
            let Some(rel) = low.find(needle) else {
                break;
            };
            let pos = search_from + rel;
            let after_key = pos + needle.len();
            let tail = &out[after_key..];
            let sep_trimmed = tail.trim_start_matches([' ', '\t', '"', '\'']);
            let replacement = "[REDACTED_CREDENTIAL]";
            if let Some(rest) = sep_trimmed
                .strip_prefix('=')
                .or_else(|| sep_trimmed.strip_prefix(':'))
            {
                let val_start_offset = out.len() - rest.len();
                let val_trimmed = rest.trim_start_matches([' ', '\t', '"', '\'']);
                let skip_ws_quotes = rest.len() - val_trimmed.len();
                let val_end_len = val_trimmed
                    .find([';', ',', ' ', '\t', '\r', '\n', '"', '\'', '}', ')'])
                    .unwrap_or(val_trimmed.len());
                let replace_end = (val_start_offset + skip_ws_quotes + val_end_len).min(out.len());
                out.replace_range(pos..replace_end, replacement);
            } else {
                out.replace_range(pos..after_key, replacement);
            }
            search_from = pos + replacement.len();
        }
    }
    // Redact raw `Cookie:` / `Set-Cookie:` header lines if a transport layer ever echoes request headers.
    for hdr in ["set-cookie:", "cookie:"] {
        let mut search_from = 0usize;
        while search_from < out.len() {
            let low = out[search_from..].to_ascii_lowercase();
            let Some(rel) = low.find(hdr) else {
                break;
            };
            let pos = search_from + rel;
            let line_end = out[pos..]
                .find(['\r', '\n'])
                .map(|i| pos + i)
                .unwrap_or(out.len());
            let marker = "[REDACTED_COOKIE_HEADER]";
            out.replace_range(pos..line_end, marker);
            search_from = pos + marker.len();
        }
    }
    // Redact any 3-segment base64url JWT (`eyJ...`) such as signed hideout tokens.
    let mut cursor = 0usize;
    while cursor < out.len() {
        let Some(rel) = out[cursor..].find("eyJ") else {
            break;
        };
        let start = cursor + rel;
        let slice = &out[start..];
        let end_len = slice
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
            .unwrap_or(slice.len());
        let token_cand = &slice[..end_len];
        if token_cand.len() >= 24 && token_cand.matches('.').count() >= 2 {
            out.replace_range(start..start + end_len, "[REDACTED_TOKEN]");
            cursor = start + "[REDACTED_TOKEN]".len();
        } else {
            cursor = start + 3;
        }
    }
    out
}

fn read_bounded_utf8(resp: ureq::Response, max_bytes: usize) -> Result<String> {
    let mut buf = Vec::with_capacity(max_bytes.min(32_768));
    resp.into_reader()
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| anyhow!(sanitize_trade_error_text(&e.to_string())))?;
    if buf.len() > max_bytes {
        return Err(anyhow!(
            "Response from PoE2 Trade exceeded maximum safe payload size"
        ));
    }
    String::from_utf8(buf).map_err(|_| anyhow!("Invalid UTF-8 payload from PoE2 Trade"))
}

fn read_bounded_json(resp: ureq::Response, max_bytes: usize) -> Result<Value> {
    let text = read_bounded_utf8(resp, max_bytes)?;
    serde_json::from_str(&text)
        .map_err(|e| anyhow!(sanitize_trade_error_text(&e.to_string())))
}

/// Bounded, thread-safe TTL + true LRU cache (O(1) lookup, bounded capacity, deterministic expiry).
pub struct TtlLruCache<K, V> {
    capacity: usize,
    ttl: Duration,
    entries: HashMap<K, (Instant, V)>,
    order: VecDeque<K>,
}

impl<K: Eq + Hash + Clone, V: Clone> TtlLruCache<K, V> {
    pub fn new(capacity: usize, ttl: Duration) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            ttl,
            entries: HashMap::with_capacity(cap),
            order: VecDeque::with_capacity(cap),
        }
    }

    pub fn get(&mut self, key: &K) -> Option<V> {
        let now = Instant::now();
        self.get_at(key, now)
    }

    pub fn get_at(&mut self, key: &K, now: Instant) -> Option<V> {
        let expired = match self.entries.get(key) {
            Some((inserted, _)) => now.saturating_duration_since(*inserted) >= self.ttl,
            None => return None,
        };
        if expired {
            self.entries.remove(key);
            self.order.retain(|k| k != key);
            return None;
        }
        self.touch_key(key);
        self.entries.get(key).map(|(_, v)| v.clone())
    }

    pub fn insert(&mut self, key: K, value: V) {
        self.insert_at(key, value, Instant::now());
    }

    pub fn insert_at(&mut self, key: K, value: V, now: Instant) {
        self.purge_expired(now);
        if self.entries.contains_key(&key) {
            self.entries.insert(key.clone(), (now, value));
            self.touch_key(&key);
            return;
        }
        while self.entries.len() >= self.capacity {
            if let Some(oldest_key) = self.order.pop_front() {
                self.entries.remove(&oldest_key);
            } else {
                break;
            }
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, (now, value));
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn touch_key(&mut self, key: &K) {
        if self.order.back().is_some_and(|back| back == key) {
            return;
        }
        self.order.retain(|k| k != key);
        self.order.push_back(key.clone());
    }

    fn purge_expired(&mut self, now: Instant) {
        while let Some(front) = self.order.front() {
            let expired = self
                .entries
                .get(front)
                .map(|(ts, _)| now.saturating_duration_since(*ts) >= self.ttl)
                .unwrap_or(true);
            if expired {
                let k = self.order.pop_front().unwrap();
                self.entries.remove(&k);
            } else {
                break;
            }
        }
    }
}

type SharedInFlightOutcome = std::result::Result<TradeSearchResult, String>;
type InFlightSlot = Arc<(Mutex<Option<SharedInFlightOutcome>>, Condvar)>;

/// Coalesces identical concurrent Trade2 search payloads into a single HTTP round-trip so rapid
/// double-taps on `Ctrl+D` or `Search` never burn duplicate rate-limit quota.
pub struct InFlightDeduplicator {
    active: Mutex<HashMap<String, InFlightSlot>>,
}

impl InFlightDeduplicator {
    pub fn new() -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
        }
    }

    pub fn run_or_join<F>(&self, key: &str, work: F) -> SharedInFlightOutcome
    where
        F: FnOnce() -> SharedInFlightOutcome,
    {
        let (slot, is_leader) = {
            let Ok(mut map) = self.active.lock() else {
                return work();
            };
            if let Some(existing) = map.get(key) {
                (Arc::clone(existing), false)
            } else {
                let created = Arc::new((Mutex::new(None), Condvar::new()));
                map.insert(key.to_string(), Arc::clone(&created));
                (created, true)
            }
        };

        if !is_leader {
            let (lock, cvar) = &*slot;
            let Ok(mut guard) = lock.lock() else {
                return Err("Search synchronization interrupted.".to_string());
            };
            let deadline = Instant::now() + Duration::from_secs(15);
            while guard.is_none() {
                let now = Instant::now();
                if now >= deadline {
                    return Err("Concurrent PoE2 Trade search timed out.".to_string());
                }
                let Ok((next_guard, _)) = cvar.wait_timeout(guard, deadline - now) else {
                    return Err("Search synchronization interrupted.".to_string());
                };
                guard = next_guard;
            }
            return match guard.as_ref() {
                Some(Ok(res)) => {
                    let mut cloned = res.clone();
                    cloned.cached = true;
                    Ok(cloned)
                }
                Some(Err(e)) => Err(e.clone()),
                None => Err("Concurrent PoE2 Trade search did not complete.".to_string()),
            };
        }

        struct LeaderCleanup<'a> {
            dedup: &'a InFlightDeduplicator,
            key: String,
            slot: InFlightSlot,
            completed: bool,
        }
        impl Drop for LeaderCleanup<'_> {
            fn drop(&mut self) {
                if let Ok(mut map) = self.dedup.active.lock() {
                    map.remove(&self.key);
                }
                if !self.completed {
                    let (lock, cvar) = &*self.slot;
                    if let Ok(mut g) = lock.lock() {
                        *g = Some(Err("PoE2 Trade search aborted.".to_string()));
                    }
                    cvar.notify_all();
                }
            }
        }

        let mut cleanup = LeaderCleanup {
            dedup: self,
            key: key.to_string(),
            slot: Arc::clone(&slot),
            completed: false,
        };
        let outcome = work();
        {
            let (lock, cvar) = &*slot;
            if let Ok(mut g) = lock.lock() {
                *g = Some(outcome.clone());
            }
            cvar.notify_all();
        }
        cleanup.completed = true;
        outcome
    }
}

fn global_search_cache() -> &'static Mutex<TtlLruCache<String, TradeSearchResult>> {
    static CACHE: OnceLock<Mutex<TtlLruCache<String, TradeSearchResult>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(TtlLruCache::new(128, Duration::from_secs(120))))
}

fn global_listing_cache() -> &'static Mutex<TtlLruCache<String, TradeListing>> {
    static CACHE: OnceLock<Mutex<TtlLruCache<String, TradeListing>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(TtlLruCache::new(1024, Duration::from_secs(180))))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct EconomyIndexFingerprint {
    len: usize,
    fetched_epoch_s: u64,
    div_ex_bits: u64,
    head_hash: u64,
    tail_hash: u64,
}

type EconomyLowerMap = std::rc::Rc<HashMap<String, usize>>;

thread_local! {
    static ECONOMY_LOWER_INDEX: std::cell::RefCell<VecDeque<(EconomyIndexFingerprint, EconomyLowerMap)>> =
        std::cell::RefCell::new(VecDeque::with_capacity(8));
}

fn fnv1a_lower64(s: &str, val_bits: u64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ val_bits;
    for b in s.trim().bytes() {
        h ^= u64::from(b.to_ascii_lowercase());
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn global_search_dedup() -> &'static InFlightDeduplicator {
    static DEDUP: OnceLock<InFlightDeduplicator> = OnceLock::new();
    DEDUP.get_or_init(InFlightDeduplicator::new)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomyItem {
    pub name: String,
    pub category: String,
    pub variant: Option<String>,
    pub primary_value_div: f64,
    pub volume_div: f64,
    pub max_volume_currency: String,
    pub max_volume_rate: f64,
    pub sparkline_change: f64,
    pub sparkline: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomyDatabase {
    pub league: String,
    pub fetched_epoch_s: u64,
    pub divine_to_exalted: f64,
    pub divine_to_chaos: f64,
    pub items: Vec<EconomyItem>,
}

impl EconomyDatabase {
    pub fn is_fresh(&self, league: &str) -> bool {
        if !self.league.eq_ignore_ascii_case(league) || self.items.is_empty() {
            return false;
        }
        let now = now_epoch_s();
        now.saturating_sub(self.fetched_epoch_s) < 31 * 60
    }

    pub fn format_price(&self, div_val: f64, core_currency: &str) -> String {
        if div_val >= 0.95 {
            format!("{div_val:.2} div")
        } else if core_currency.eq_ignore_ascii_case("chaos") && self.divine_to_chaos > 1.0 {
            let c = div_val * self.divine_to_chaos;
            if c >= 10.0 {
                format!("{c:.0} chaos")
            } else {
                format!("{c:.1} chaos")
            }
        } else if self.divine_to_exalted > 1.0 {
            let ex = div_val * self.divine_to_exalted;
            if ex >= 10.0 {
                format!("{ex:.0} ex")
            } else {
                format!("{ex:.1} ex")
            }
        } else {
            format!("{div_val:.3} div")
        }
    }

    fn index_fingerprint(&self) -> EconomyIndexFingerprint {
        let head_hash = self
            .items
            .first()
            .map(|it| fnv1a_lower64(&it.name, it.primary_value_div.to_bits()))
            .unwrap_or(0);
        let tail_hash = self
            .items
            .last()
            .map(|it| fnv1a_lower64(&it.name, it.primary_value_div.to_bits()))
            .unwrap_or(0);
        EconomyIndexFingerprint {
            len: self.items.len(),
            fetched_epoch_s: self.fetched_epoch_s,
            div_ex_bits: self.divine_to_exalted.to_bits(),
            head_hash,
            tail_hash,
        }
    }

    fn lower_index_map(&self) -> EconomyLowerMap {
        let fp = self.index_fingerprint();
        ECONOMY_LOWER_INDEX.with(|cell| {
            let mut cache = cell.borrow_mut();
            if let Some((_, map)) = cache.iter().rev().find(|(k, _)| *k == fp) {
                return std::rc::Rc::clone(map);
            }
            let mut built = HashMap::with_capacity(self.items.len());
            for (idx, it) in self.items.iter().enumerate() {
                let key = it.name.trim().to_ascii_lowercase();
                if key.is_empty() {
                    continue;
                }
                match built.get(&key).copied() {
                    None => {
                        built.insert(key, idx);
                    }
                    Some(prev_idx) => {
                        let prev = &self.items[prev_idx];
                        // Prefer variant-free canonical commodity entry, or higher volume on tie.
                        let prefer_new = (prev.variant.is_some() && it.variant.is_none())
                            || (prev.variant.is_none() == it.variant.is_none()
                                && it.volume_div > prev.volume_div);
                        if prefer_new {
                            built.insert(key, idx);
                        }
                    }
                }
            }
            let rc = std::rc::Rc::new(built);
            if cache.len() >= 8 {
                cache.pop_front();
            }
            cache.push_back((fp, std::rc::Rc::clone(&rc)));
            rc
        })
    }

    /// Fast `O(1)` zero-heap-alloc case-insensitive item lookup against the cached lowercase index.
    #[allow(dead_code)]
    pub fn lookup_lower(&self, name: &str) -> Option<&EconomyItem> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let map = self.lower_index_map();
        if trimmed.bytes().all(|b| !b.is_ascii_uppercase()) {
            let idx = *map.get(trimmed)?;
            return self.items.get(idx);
        }
        let bytes = trimmed.as_bytes();
        if trimmed.is_ascii() && bytes.len() <= 96 {
            let mut buf = [0u8; 96];
            for (dst, &src) in buf[..bytes.len()].iter_mut().zip(bytes.iter()) {
                *dst = src.to_ascii_lowercase();
            }
            if let Ok(low_str) = std::str::from_utf8(&buf[..bytes.len()]) {
                let idx = *map.get(low_str)?;
                return self.items.get(idx);
            }
        }
        let key = trimmed.to_lowercase();
        let idx = *map.get(key.as_str())?;
        self.items.get(idx)
    }

    /// Fast `O(1)` Divine-equivalent unit value lookup by item name.
    #[allow(dead_code)]
    pub fn price_div(&self, name: &str) -> Option<f64> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(hit) = self.lookup_lower(trimmed) {
            return Some(hit.primary_value_div);
        }
        if trimmed.eq_ignore_ascii_case("Divine Orb") {
            return Some(1.0);
        }
        if trimmed.eq_ignore_ascii_case("Exalted Orb") && self.divine_to_exalted > 0.0 {
            return Some(1.0 / self.divine_to_exalted);
        }
        if trimmed.eq_ignore_ascii_case("Chaos Orb") && self.divine_to_chaos > 0.0 {
            return Some(1.0 / self.divine_to_chaos);
        }
        None
    }

    /// Fast `O(1)` Exalted-equivalent unit value lookup by item name.
    #[allow(dead_code)]
    pub fn price_ex(&self, name: &str) -> Option<f64> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let ex_rate = self.divine_to_exalted.max(1.0);
        if trimmed.eq_ignore_ascii_case("Exalted Orb") {
            return Some(1.0);
        }
        if trimmed.eq_ignore_ascii_case("Divine Orb") {
            return Some(ex_rate);
        }
        self.price_div(trimmed).map(|div| div * ex_rate)
    }

    /// Fast `O(1)` 7-day sparkline points & total `%` change lookup by item name.
    #[allow(dead_code)]
    pub fn sparkline_7d(&self, name: &str) -> Option<(&[f64], f64)> {
        let hit = self.lookup_lower(name)?;
        Some((hit.sparkline.as_slice(), hit.sparkline_change))
    }

    /// Fast `O(1)` 24h Divine-equivalent market volume lookup by item name.
    #[allow(dead_code)]
    pub fn volume_div(&self, name: &str) -> Option<f64> {
        self.lookup_lower(name).map(|it| it.volume_div)
    }

    /// Exact or close name lookup for Currency, Uniques, Gems, Fragments, Runes, Soul Cores, Tablets.
    pub fn find_exact(&self, name: &str, base_type: Option<&str>) -> Option<&EconomyItem> {
        let primary = name.split(" — ").next().unwrap_or(name).trim().to_lowercase();
        let base = base_type
            .map(|b| b.trim().to_lowercase())
            .or_else(|| name.split(" — ").nth(1).map(|b| b.trim().to_lowercase()));

        if let Some(ref b) = base {
            if let Some(hit) = self.items.iter().find(|it| {
                it.name.to_lowercase() == primary
                    && it
                        .variant
                        .as_deref()
                        .is_some_and(|v| v.trim().eq_ignore_ascii_case(b))
            }) {
                return Some(hit);
            }
        }
        if let Some(hit) = self.lookup_lower(&primary) {
            return Some(hit);
        }
        if let Some(hit) = self
            .items
            .iter()
            .find(|it| it.name.to_lowercase() == primary)
        {
            return Some(hit);
        }
        if let Some(ref b) = base {
            if let Some(hit) = self.lookup_lower(b) {
                return Some(hit);
            }
            if let Some(hit) = self.items.iter().find(|it| it.name.to_lowercase() == *b) {
                return Some(hit);
            }
        }
        None
    }

    /// Strict fixed-identity economy lookup that never confuses a plain equipment base type
    /// (e.g. `"Heavy Belt"` or `"Linen Belt"`) with a Unique item on that base.
    pub fn find_fixed_identity(
        &self,
        primary_name: &str,
        base_variant: Option<&str>,
        allow_uniques: bool,
    ) -> Option<&EconomyItem> {
        let primary = primary_name.trim().to_ascii_lowercase();
        if primary.is_empty() {
            return None;
        }
        let base_low = base_variant
            .map(|b| b.trim().to_ascii_lowercase())
            .filter(|b| !b.is_empty());

        let is_unique_cat = |cat: &str| cat.to_ascii_lowercase().contains("unique");

        if let Some(ref b) = base_low {
            if let Some(hit) = self.items.iter().find(|it| {
                (allow_uniques || !is_unique_cat(&it.category))
                    && it.name.eq_ignore_ascii_case(&primary)
                    && it
                        .variant
                        .as_deref()
                        .is_some_and(|v| v.trim().eq_ignore_ascii_case(b))
            }) {
                return Some(hit);
            }
        }
        if let Some(hit) = self
            .lookup_lower(&primary)
            .filter(|hit| allow_uniques || !is_unique_cat(&hit.category))
        {
            return Some(hit);
        }
        self.items.iter().find(|it| {
            (allow_uniques || !is_unique_cat(&it.category))
                && it.name.eq_ignore_ascii_case(&primary)
        })
    }

    /// Fast fuzzy search across all cached PoE2 items (powers Exiled Exchange 2 Item Search widget!).
    pub fn fuzzy_search(&self, query: &str, limit: usize) -> Vec<&EconomyItem> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            // Show top high-volume currencies & popular items when search box is empty.
            let mut top: Vec<&EconomyItem> = self.items.iter().collect();
            top.sort_by(|a, b| {
                b.volume_div
                    .partial_cmp(&a.volume_div)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            top.truncate(limit);
            return top;
        }
        let terms: Vec<&str> = q.split_whitespace().collect();
        let mut scored: Vec<(i32, &EconomyItem)> = self
            .items
            .iter()
            .filter_map(|it| {
                let nl = it.name.to_lowercase();
                let cl = it.category.to_lowercase();
                if !terms.iter().all(|t| nl.contains(t) || cl.contains(t)) {
                    return None;
                }
                let mut score = 0i32;
                if nl == q {
                    score += 1000;
                } else if nl.starts_with(&q) {
                    score += 500;
                } else if nl.contains(&q) {
                    score += 250;
                }
                score += (it.volume_div.min(500.0) as i32) / 5;
                Some((score, it))
            })
            .collect();
        scored.sort_by_key(|b| std::cmp::Reverse(b.0));
        scored.into_iter().take(limit).map(|(_, it)| it).collect()
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TradeStatFilter {
    pub label: String,
    pub trade_stat_id: Option<String>,
    pub rolled_value: f64,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
    pub enabled: bool,
    pub is_custom: bool,
    /// Optional rolled tier lower bound parsed from `Ctrl+Alt+C` or Alt-Inspect OCR (`38(30-40)%`).
    pub roll_min: Option<f64>,
    /// Optional rolled tier upper bound parsed from `Ctrl+Alt+C` or Alt-Inspect OCR (`38(30-40)%`).
    pub roll_max: Option<f64>,
    /// Clamped `0..=100` roll-perfection percentile when `(min-max)` bounds are present.
    pub roll_pct: Option<u8>,
}

#[allow(dead_code)]
impl TradeStatFilter {
    /// Quiet perfection badge (e.g. `"94%"`) when roll bounds were captured on the hovered item.
    pub fn roll_perfection_badge(&self) -> Option<String> {
        self.roll_pct.map(|p| format!("{p}%"))
    }

    /// True when the hovered affix sits in the top 10% (`>= 90%`) of its roll bracket.
    pub fn is_top_roll(&self) -> bool {
        self.roll_pct.is_some_and(|p| p >= 90)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorruptedFilter {
    Any,
    No,
    Yes,
}

impl CorruptedFilter {
    pub fn cycle(self) -> Self {
        match self {
            CorruptedFilter::Any => CorruptedFilter::No,
            CorruptedFilter::No => CorruptedFilter::Yes,
            CorruptedFilter::Yes => CorruptedFilter::Any,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CorruptedFilter::Any => "Corr: Any",
            CorruptedFilter::No => "Corr: No",
            CorruptedFilter::Yes => "Corr: Yes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterPreset {
    Smart,
    Strict,
    BaseOnly,
    Clear,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub struct ListingOutlier {
    pub listing_id: String,
    pub is_price_outlier: bool,
    pub outlier_reason: Option<String>,
    pub normalized_ex: f64,
    pub discount_pct: f64,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct PriceEstimate {
    pub median_div: f64,
    pub median_label: String,
    pub range_label: String,
    pub confidence: &'static str,
    pub price_fixer_suspected: bool,
    pub sample_count: usize,
    pub histogram: Vec<u32>,
    /// Chronological price trend points over the last 7 days (oldest -> newest) for line graph display.
    pub trend_points: Vec<f64>,
    /// Optional 7-day directional change percentage (+ going higher, - going lower).
    pub trend_pct: Option<f64>,
    /// Manipulation-resistant fair value in Divine Orbs & Exalted Orbs.
    pub fair_value_div: f64,
    pub fair_value_ex: f64,
    pub q1_div: f64,
    pub q3_div: f64,
    pub iqr_div: f64,
    pub outlier_count: usize,
    pub outliers: Vec<ListingOutlier>,
}

fn price_estimate_meta_key(sample_count: usize, median_div: f64, q1_div: f64, q3_div: f64) -> u64 {
    let mut h = (sample_count as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= median_div.to_bits().rotate_left(13);
    h ^= q1_div.to_bits().rotate_left(29);
    h ^= q3_div.to_bits().rotate_left(47);
    h
}

fn price_estimate_buyout_store() -> &'static Mutex<VecDeque<(u64, f32)>> {
    static STORE: OnceLock<Mutex<VecDeque<(u64, f32)>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(VecDeque::with_capacity(128)))
}

fn record_price_estimate_buyout_ratio(key: u64, buyout_ratio: f32) {
    let Ok(mut guard) = price_estimate_buyout_store().lock() else {
        return;
    };
    if let Some(slot) = guard.iter_mut().find(|(k, _)| *k == key) {
        slot.1 = buyout_ratio;
        return;
    }
    if guard.len() >= 128 {
        guard.pop_front();
    }
    guard.push_back((key, buyout_ratio));
}

#[allow(dead_code)]
impl PriceEstimate {
    /// Interquartile spread percentage (`((iqr_div / median_div) * 100.0).round() as u16`).
    pub fn spread_pct(&self) -> u16 {
        if self.median_div > 1e-9 && self.iqr_div.is_finite() && self.iqr_div >= 0.0 {
            ((self.iqr_div / self.median_div) * 100.0)
                .round()
                .clamp(0.0, f64::from(u16::MAX)) as u16
        } else {
            0
        }
    }

    /// Fraction (`0.0..=1.0`) of seller-deduplicated listings offering Instant Buyout via Merchant Tab.
    pub fn buyout_ratio(&self) -> f32 {
        let key = price_estimate_meta_key(
            self.sample_count,
            self.median_div,
            self.q1_div,
            self.q3_div,
        );
        let Ok(guard) = price_estimate_buyout_store().lock() else {
            return 0.0;
        };
        guard
            .iter()
            .rev()
            .find(|(k, _)| *k == key)
            .map(|&(_, ratio)| ratio)
            .unwrap_or(0.0)
    }

    /// Compute Instant Buyout fraction (`0.0..=1.0`) directly against a listing slice.
    pub fn buyout_ratio_for_listings(&self, listings: &[TradeListing]) -> f32 {
        let valid: Vec<&TradeListing> = listings
            .iter()
            .filter(|l| l.price_div.is_finite() && l.price_div > 0.0)
            .collect();
        if valid.is_empty() {
            return self.buyout_ratio();
        }
        let buyouts = valid.iter().filter(|l| l.instant_buyout).count();
        ((buyouts as f32) / (valid.len() as f32)).clamp(0.0, 1.0)
    }

    /// Compact `Operate` semantic confidence + spread pill text (`"HIGH · ±14%"`, `"MED · ±38%"`, `"LOW · Volatile"`).
    pub fn confidence_badge_label(&self) -> String {
        if self.confidence.eq_ignore_ascii_case("HIGH") {
            format!("HIGH · ±{}%", self.spread_pct())
        } else if self.confidence.eq_ignore_ascii_case("MED") {
            format!("MED · ±{}%", self.spread_pct())
        } else {
            "LOW · Volatile".to_string()
        }
    }
}

/// Parsed roll bounds & clamped `0..=100` roll-perfection percentile for a fetched Trade2 affix.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(dead_code)]
pub struct ModRollMeta {
    pub roll_min: Option<f64>,
    pub roll_max: Option<f64>,
    pub roll_pct: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingMod {
    pub text: String,
    pub tier: Option<String>,
    #[allow(dead_code)]
    pub stat_id: Option<String>,
}

#[allow(dead_code)]
impl ListingMod {
    /// True when Trade2's normalized rank is top-tier (`P1` or `S1`).
    pub fn is_top_tier(&self) -> bool {
        self.tier
            .as_deref()
            .map(str::trim)
            .is_some_and(|t| t.eq_ignore_ascii_case("P1") || t.eq_ignore_ascii_case("S1"))
    }

    /// True when the modifier is top-tier (`P1`/`S1`). Use `is_top_roll_with_pct` or
    /// `TradeListing::is_mod_top_roll` when checking roll-range percentiles (`>= 90%`).
    pub fn is_top_roll(&self) -> bool {
        self.is_top_tier()
    }

    /// True when top-tier (`P1`/`S1`) OR roll perfection is `>= 90%`.
    pub fn is_top_roll_with_pct(&self, roll_pct: Option<u8>) -> bool {
        self.is_top_tier() || roll_pct.is_some_and(|p| p >= 90)
    }

    /// Normalized tier badge (e.g. `"P1"`, `"S2"`). Combine with roll percentile via
    /// `tier_perfection_badge_with_roll` or `TradeListing::mod_tier_perfection_badge`.
    pub fn tier_perfection_badge(&self) -> Option<String> {
        self.tier_perfection_badge_with_roll(None)
    }

    /// Format a quiet normalized tier + roll-perfection badge:
    /// `"P1 · 94%"`, `"S1 · 100%"`, `"92%"` (roll bounds without tier), or `"P2"` (tier only).
    pub fn tier_perfection_badge_with_roll(&self, roll_pct: Option<u8>) -> Option<String> {
        let tier_clean = self
            .tier
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match (tier_clean, roll_pct) {
            (Some(t), Some(pct)) => Some(format!("{} · {}%", t.to_ascii_uppercase(), pct.min(100))),
            (Some(t), None) => Some(t.to_ascii_uppercase()),
            (None, Some(pct)) => Some(format!("{}%", pct.min(100))),
            (None, None) => None,
        }
    }
}

type WeightedEval = (f64, Vec<(String, f64)>, Vec<f64>);

#[derive(Debug, Clone, PartialEq)]
pub struct ListingSortBadge {
    pub headline: String,
    pub breakdown: Vec<(String, f64)>,
    pub breakdown_weights: Vec<f64>,
    pub is_value_metric: bool,
}

impl ListingSortBadge {
    pub fn weight_at(&self, idx: usize) -> f64 {
        self.breakdown_weights
            .get(idx)
            .copied()
            .map(sanitize_weight)
            .unwrap_or(1.0)
    }

    #[allow(dead_code)]
    pub fn inline_row_text(&self) -> String {
        if self.breakdown.is_empty() {
            return self.headline.clone();
        }
        if !self.is_value_metric && self.breakdown.len() == 1 {
            return self.headline.clone();
        }
        let parts: Vec<String> = self
            .breakdown
            .iter()
            .enumerate()
            .take(3)
            .map(|(i, (lbl, val))| {
                format!(
                    "{} {}",
                    compact_chip_word(lbl),
                    format_weighted_val(*val, self.weight_at(i))
                )
            })
            .collect();
        if parts.is_empty() {
            self.headline.clone()
        } else {
            format!("{} · {}", self.headline, parts.join(" · "))
        }
    }

    /// Compact row readout for tight listing widths:
    /// - Weighted combos: `"Score 144 (52+46×2)"`
    /// - Value metrics: `"880/div (43/45)"` or `"1.4k/div (52/46×2)"` (uses `/` instead of `+` on ratios)
    #[allow(dead_code)]
    pub fn compact_row_text(&self) -> Option<String> {
        if self.breakdown.len() < 2 {
            return None;
        }
        let parts: Vec<String> = self
            .breakdown
            .iter()
            .enumerate()
            .take(3)
            .map(|(i, (_, val))| format_weighted_val(*val, self.weight_at(i)))
            .collect();
        let sep = if self.is_value_metric { "/" } else { "+" };
        Some(format!("{} ({})", self.headline, parts.join(sep)))
    }

    /// Detailed breakdown strip for the Listing Inspector right of `headline`
    /// (e.g. `"·  Str 52  ·  Fire Res 46×2"`).
    #[allow(dead_code)]
    pub fn inspector_detail_text(&self) -> Option<String> {
        if self.breakdown.is_empty() || (!self.is_value_metric && self.breakdown.len() <= 1) {
            return None;
        }
        let parts: Vec<String> = self
            .breakdown
            .iter()
            .enumerate()
            .take(4)
            .map(|(i, (lbl, val))| format!("{lbl} {}", format_weighted_val(*val, self.weight_at(i))))
            .collect();
        if parts.is_empty() {
            None
        } else {
            Some(format!("·  {}", parts.join("  ·  ")))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingProperty {
    pub label: String,
    pub value: String,
    /// PoE2 value color kind: 0=normal, 1=augmented blue, 4=fire, 5=cold, 6=lightning, 7=chaos
    pub value_kind: u8,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TradeListing {
    pub id: String,
    pub price_amount: f64,
    pub price_currency: String,
    pub price_div: f64,
    pub seller_ign: String,
    pub seller_account: String,
    pub indexed_ago: String,
    pub indexed_epoch_s: Option<i64>,
    pub online: bool,
    pub afk: bool,
    pub instant_buyout: bool,
    pub gold_fee: Option<u64>,
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub item_level: u32,
    pub req_level: Option<u32>,
    pub quality: Option<u32>,
    pub sockets: Option<u32>,
    pub corrupted: bool,
    pub fractured: bool,
    pub identified: bool,
    pub dps: Option<f64>,
    pub pdps: Option<f64>,
    pub edps: Option<f64>,
    pub armour: Option<u32>,
    pub evasion: Option<u32>,
    pub energy_shield: Option<u32>,
    pub properties: Vec<ListingProperty>,
    pub enchant_mods: Vec<ListingMod>,
    pub rune_mods: Vec<ListingMod>,
    pub implicit_mods: Vec<ListingMod>,
    pub fractured_mods: Vec<ListingMod>,
    pub explicit_mods: Vec<ListingMod>,
    pub whisper: Option<String>,
    /// Server-signed Path of Exile 2 hideout pass returned on authenticated Instant Buyout fetches.
    pub hideout_token: Option<String>,
    /// Official PoE2 CDN PNG icon URL (`item.icon`) for rendering crisp uncropped item art.
    pub icon_url: Option<String>,
    /// Deterministic rolled stat totals indexed by official Trade2 stat ID (exact + pseudo totals).
    pub stat_values: HashMap<String, f64>,
}

impl Default for TradeListing {
    fn default() -> Self {
        Self {
            id: String::new(),
            price_amount: 0.0,
            price_currency: "ex".to_string(),
            price_div: 0.0,
            seller_ign: String::new(),
            seller_account: String::new(),
            indexed_ago: String::new(),
            indexed_epoch_s: None,
            online: true,
            afk: false,
            instant_buyout: false,
            gold_fee: None,
            item_name: String::new(),
            base_type: String::new(),
            rarity: "Rare".to_string(),
            item_level: 0,
            req_level: None,
            quality: None,
            sockets: None,
            corrupted: false,
            fractured: false,
            identified: true,
            dps: None,
            pdps: None,
            edps: None,
            armour: None,
            evasion: None,
            energy_shield: None,
            properties: Vec::new(),
            enchant_mods: Vec::new(),
            rune_mods: Vec::new(),
            implicit_mods: Vec::new(),
            fractured_mods: Vec::new(),
            explicit_mods: Vec::new(),
            whisper: None,
            hideout_token: None,
            icon_url: None,
            stat_values: HashMap::new(),
        }
    }
}

impl TradeListing {
    /// Normalized Exalt-equivalent price using live league `divine_to_exalted` and `divine_to_chaos` rates.
    pub fn normalized_exalt_price(&self, div_to_ex: f64, div_to_chaos: f64) -> f64 {
        if self.price_amount > 0.0 && !self.price_currency.is_empty() && self.price_currency != "?" {
            listing_to_exalted(self.price_amount, &self.price_currency, div_to_ex, div_to_chaos)
        } else if self.price_div.is_finite() && self.price_div > 0.0 {
            self.price_div * div_to_ex.max(1.0)
        } else {
            0.0
        }
    }

    /// Stamp live league `(divine_to_exalted, divine_to_chaos)` rates onto this listing and refresh
    /// `price_div` so `sort_badge` and `sort_market_listings_locally` stay 100% consistent with live rank order.
    pub fn stamp_league_rates(&mut self, div_to_ex: f64, div_to_chaos: f64) {
        if div_to_ex.is_finite() && div_to_ex > 0.0 {
            self.stat_values
                .insert(META_DIV_TO_EX.to_string(), div_to_ex.max(1.0));
        }
        if div_to_chaos.is_finite() && div_to_chaos > 0.0 {
            self.stat_values
                .insert(META_DIV_TO_CHAOS.to_string(), div_to_chaos.max(1.0));
        }
        if self.price_amount > 0.0 && !self.price_currency.is_empty() && self.price_currency != "?" {
            let (ex_rate, c_rate) = self.effective_league_rates();
            self.price_div =
                listing_to_divines(self.price_amount, &self.price_currency, ex_rate, c_rate);
        }
    }

    /// Effective `(divine_to_exalted, divine_to_chaos)` league rates stamped on this listing,
    /// falling back to `(300.0, 25.0)` only when constructed manually in offline tests.
    pub fn effective_league_rates(&self) -> (f64, f64) {
        let ex_rate = self
            .stat_values
            .get(META_DIV_TO_EX)
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(300.0);
        let c_rate = self
            .stat_values
            .get(META_DIV_TO_CHAOS)
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(25.0);
        (ex_rate, c_rate)
    }

    /// True if `annotate_price_outliers` marked this listing as a suspected price-fixer / lowball bait outlier.
    pub fn is_price_outlier(&self) -> bool {
        self.stat_values
            .get(META_OUTLIER_FLAG)
            .copied()
            .unwrap_or(0.0)
            >= 0.5
    }

    /// Human-readable reason explaining why this listing was flagged as a price outlier.
    pub fn outlier_reason(&self) -> Option<String> {
        if !self.is_price_outlier() {
            return None;
        }
        let cluster_cnt = self
            .stat_values
            .get(META_OUTLIER_CLUSTER_COUNT)
            .copied()
            .unwrap_or(0.0)
            .round() as usize;
        let code = self
            .stat_values
            .get(META_OUTLIER_REASON)
            .copied()
            .unwrap_or(1.0)
            .round() as i32;
        let pct = self
            .stat_values
            .get(META_OUTLIER_DISCOUNT_PCT)
            .copied()
            .unwrap_or(0.0)
            .round()
            .clamp(1.0, 99.0);
        let base = match code {
            1 => format!(
                "Whisper-only listing {pct:.0}% below Instant Buyout floor (likely price-fixer)"
            ),
            2 => format!(
                "Stale whisper-only listing ({pct:.0}% below fair value, listed {})",
                if self.indexed_ago.is_empty() {
                    ">24h ago"
                } else {
                    &self.indexed_ago
                }
            ),
            3 => format!(
                "Severe lowball whisper outlier ({pct:.0}% below market cluster & Q1 − 1.5×IQR)"
            ),
            4 => format!(
                "Deeply underpriced Instant Buyout ({pct:.0}% below cluster — snipe candidate or low roll)"
            ),
            5 => format!(
                "{cluster_cnt}x lowball listings from 1 acct ({pct:.0}% below fair floor)"
            ),
            _ => format!("Lowball price outlier ({pct:.0}% below market median)"),
        };
        if cluster_cnt >= 2 && code != 5 {
            Some(format!(
                "{cluster_cnt}x lowball listings from 1 acct · {base}"
            ))
        } else {
            Some(base)
        }
    }

    pub fn set_outlier_marker(&mut self, is_outlier: bool, code: u8, discount_pct: f64) {
        if is_outlier {
            self.stat_values.insert(META_OUTLIER_FLAG.to_string(), 1.0);
            self.stat_values
                .insert(META_OUTLIER_REASON.to_string(), code as f64);
            self.stat_values
                .insert(META_OUTLIER_DISCOUNT_PCT.to_string(), discount_pct);
        } else {
            self.stat_values.remove(META_OUTLIER_FLAG);
            self.stat_values.remove(META_OUTLIER_REASON);
            self.stat_values.remove(META_OUTLIER_DISCOUNT_PCT);
            self.stat_values.remove(META_OUTLIER_CLUSTER_COUNT);
        }
    }

    /// Look up parsed `(roll_min, roll_max, roll_pct)` metadata for a modifier by domain & index
    /// (populated with zero extra HTTP calls from `/api/trade2/fetch`'s `extended.mods.magnitudes`).
    #[allow(dead_code)]
    pub fn mod_roll_meta_at(&self, domain: &str, idx: usize) -> Option<ModRollMeta> {
        let min_key = format!("{META_MOD_ROLL_MIN_PREFIX}{domain}.{idx}");
        let max_key = format!("{META_MOD_ROLL_MAX_PREFIX}{domain}.{idx}");
        let pct_key = format!("{META_MOD_ROLL_PCT_PREFIX}{domain}.{idx}");
        let roll_min = self.stat_values.get(&min_key).copied();
        let roll_max = self.stat_values.get(&max_key).copied();
        let roll_pct = self
            .stat_values
            .get(&pct_key)
            .map(|v| v.round().clamp(0.0, 100.0) as u8);
        if roll_min.is_some() || roll_max.is_some() || roll_pct.is_some() {
            Some(ModRollMeta {
                roll_min,
                roll_max,
                roll_pct,
            })
        } else {
            None
        }
    }

    /// Look up parsed `(roll_min, roll_max, roll_pct)` metadata for any `ListingMod` on this listing.
    #[allow(dead_code)]
    pub fn mod_roll_meta(&self, lm: &ListingMod) -> Option<ModRollMeta> {
        if let Some(ref sid) = lm.stat_id {
            let roll_min = self
                .stat_values
                .get(&format!("{META_ROLL_MIN_PREFIX}{sid}"))
                .copied();
            let roll_max = self
                .stat_values
                .get(&format!("{META_ROLL_MAX_PREFIX}{sid}"))
                .copied();
            let roll_pct = self
                .stat_values
                .get(&format!("{META_ROLL_PCT_PREFIX}{sid}"))
                .map(|v| v.round().clamp(0.0, 100.0) as u8);
            if roll_min.is_some() || roll_max.is_some() || roll_pct.is_some() {
                return Some(ModRollMeta {
                    roll_min,
                    roll_max,
                    roll_pct,
                });
            }
        }
        let domains: [(&str, &[ListingMod]); 5] = [
            ("explicit", &self.explicit_mods),
            ("fractured", &self.fractured_mods),
            ("implicit", &self.implicit_mods),
            ("enchant", &self.enchant_mods),
            ("rune", &self.rune_mods),
        ];
        for (domain, list) in domains {
            if let Some(idx) = list.iter().position(|m| m == lm) {
                if let Some(meta) = self.mod_roll_meta_at(domain, idx) {
                    return Some(meta);
                }
            }
        }
        None
    }

    /// Quiet normalized tier + roll-perfection badge for a listing affix
    /// (e.g. `"P1 · 94%"`, `"S1 · 100%"`, `"92%"`, or `"P2"`).
    #[allow(dead_code)]
    pub fn mod_tier_perfection_badge(&self, lm: &ListingMod) -> Option<String> {
        let pct = self.mod_roll_meta(lm).and_then(|m| m.roll_pct);
        lm.tier_perfection_badge_with_roll(pct)
    }

    /// True when this listing affix is top-tier (`P1`/`S1`) or rolled `>= 90%` of its range.
    #[allow(dead_code)]
    pub fn is_mod_top_roll(&self, lm: &ListingMod) -> bool {
        let pct = self.mod_roll_meta(lm).and_then(|m| m.roll_pct);
        lm.is_top_roll_with_pct(pct)
    }

    /// Open prefix slots remaining on an identified Rare (`max 3`) or Magic (`max 1`) item.
    #[allow(dead_code)]
    pub fn open_prefixes(&self) -> Option<u32> {
        if let Some(&v) = self
            .stat_values
            .get(META_OPEN_PREFIXES)
            .or_else(|| self.stat_values.get("pseudo.pseudo_number_of_empty_prefix_mods"))
        {
            return Some(v.max(0.0).round() as u32);
        }
        None
    }

    /// Open suffix slots remaining on an identified Rare (`max 3`) or Magic (`max 1`) item.
    #[allow(dead_code)]
    pub fn open_suffixes(&self) -> Option<u32> {
        if let Some(&v) = self
            .stat_values
            .get(META_OPEN_SUFFIXES)
            .or_else(|| self.stat_values.get("pseudo.pseudo_number_of_empty_suffix_mods"))
        {
            return Some(v.max(0.0).round() as u32);
        }
        None
    }

    #[allow(dead_code)]
    pub fn req_str(&self) -> Option<u32> {
        self.stat_values
            .get(META_REQ_STR)
            .map(|v| v.max(0.0).round() as u32)
    }

    #[allow(dead_code)]
    pub fn req_dex(&self) -> Option<u32> {
        self.stat_values
            .get(META_REQ_DEX)
            .map(|v| v.max(0.0).round() as u32)
    }

    #[allow(dead_code)]
    pub fn req_int(&self) -> Option<u32> {
        self.stat_values
            .get(META_REQ_INT)
            .map(|v| v.max(0.0).round() as u32)
    }

    /// True if this weapon/armour is uncorrupted and has empty/addable rune socket upside.
    #[allow(dead_code)]
    pub fn has_empty_rune_upside(&self) -> bool {
        !self.corrupted && self.rune_mods.is_empty()
    }

    /// Estimated weapon pDPS potential after 20% Quality + Iron Runes when uncorrupted & un-runed.
    #[allow(dead_code)]
    pub fn potential_weapon_pdps(&self) -> Option<f64> {
        let cur_pdps = self.pdps.filter(|&p| p > 0.0)?;
        if self.corrupted {
            return Some(cur_pdps);
        }
        let cur_q = self.quality.unwrap_or(0).min(20) as f64;
        let q20_mult = 1.20 / (1.0 + cur_q / 100.0);
        let rune_mult = if self.rune_mods.is_empty() { 1.18 } else { 1.0 };
        Some((cur_pdps * q20_mult * rune_mult * 10.0).round() / 10.0)
    }

    /// Combined PoE2 Effective Defence / EHP composite score (`2.5*ES + AR + EV + 2.0*EffectiveLife + 10*Block`).
    pub fn combined_defense_score(&self) -> f64 {
        let ar = self.armour.unwrap_or(0) as f64;
        let ev = self.evasion.unwrap_or(0) as f64;
        let es = self.energy_shield.unwrap_or(0) as f64;
        let life = self.stat_value("pseudo.pseudo_total_life").unwrap_or(0.0);
        let block = self
            .properties
            .iter()
            .find(|p| p.label.to_ascii_lowercase().contains("block"))
            .and_then(|p| extract_mod_numeric_value(&p.value))
            .unwrap_or(0.0);
        ar + ev + 2.5 * es + 2.0 * life.max(0.0) + 10.0 * block.max(0.0)
    }

    pub fn display_title(&self) -> String {
        if !self.item_name.is_empty()
            && !self.base_type.is_empty()
            && !self.item_name.eq_ignore_ascii_case(&self.base_type)
        {
            format!("{} — {}", self.item_name, self.base_type)
        } else if !self.item_name.is_empty() {
            self.item_name.clone()
        } else if !self.base_type.is_empty() {
            self.base_type.clone()
        } else {
            "Listed Item".to_string()
        }
    }

    pub fn price_label(&self) -> String {
        if (self.price_amount - self.price_amount.round()).abs() < 0.01 {
            format!("{:.0} {}", self.price_amount, self.price_currency)
        } else {
            format!("{:.1} {}", self.price_amount, self.price_currency)
        }
    }

    pub fn seller_status_label(&self) -> String {
        let presence = if self.online { "Online" } else { "Offline" };
        if self.instant_buyout {
            if let Some(fee) = self.gold_fee {
                if fee >= 1000 {
                    format!("{presence} · Instant Buyout · {:.1}k Gold", fee as f64 / 1000.0)
                } else {
                    format!("{presence} · Instant Buyout · {fee} Gold")
                }
            } else {
                format!("{presence} · Instant Buyout")
            }
        } else if self.online && self.afk {
            "Online (AFK)".to_string()
        } else {
            presence.to_string()
        }
    }

    /// Concise one-line stat highlight for compact market listing rows.
    pub fn highlight_summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(dps) = self.dps.filter(|d| *d >= 5.0) {
            parts.push(format!("{dps:.0} DPS"));
        }
        if let Some(ar) = self.armour.filter(|v| *v > 0) {
            parts.push(format!("AR {ar}"));
        }
        if let Some(ev) = self.evasion.filter(|v| *v > 0) {
            parts.push(format!("EV {ev}"));
        }
        if let Some(es) = self.energy_shield.filter(|v| *v > 0) {
            parts.push(format!("ES {es}"));
        }
        if let Some(soc) = self.sockets.filter(|s| *s > 0) {
            parts.push(format!("{soc} soc"));
        }
        if let Some(first_mod) = self
            .fractured_mods
            .first()
            .or_else(|| self.explicit_mods.first())
            .or_else(|| self.implicit_mods.first())
        {
            if parts.len() < 2 {
                parts.push(first_mod.text.clone());
            }
        }
        if parts.is_empty() {
            format!("iLvl {}", self.item_level)
        } else {
            parts.join(" · ")
        }
    }

    /// Convert a live Trade2 listing into a `ParsedPoe2Item` so Exalted-UI can immediately run
    /// its deterministic Green/Red comparison against the player's currently equipped piece!
    pub fn to_parsed_item(&self) -> ParsedPoe2Item {
        let mut lines = Vec::new();
        if let Some(first_prop) = self.properties.first().filter(|p| p.value.is_empty()) {
            lines.push(format!("Item Class: {}", first_prop.label));
        }
        lines.push(format!("Rarity: {}", self.rarity));
        if !self.item_name.is_empty() {
            lines.push(self.item_name.clone());
        }
        if !self.base_type.is_empty()
            && !self.base_type.eq_ignore_ascii_case(&self.item_name)
        {
            lines.push(self.base_type.clone());
        }
        lines.push("--------".to_string());
        for p in &self.properties {
            if p.value.is_empty() {
                lines.push(p.label.clone());
            } else {
                lines.push(format!("{}: {}", p.label, p.value));
            }
        }
        if self.item_level > 0 {
            lines.push("--------".to_string());
            lines.push(format!("Item Level: {}", self.item_level));
        }
        if let Some(rl) = self.req_level {
            lines.push("--------".to_string());
            lines.push("Requirements:".to_string());
            lines.push(format!("Level: {rl}"));
        }
        if !self.enchant_mods.is_empty() {
            lines.push("--------".to_string());
            for m in &self.enchant_mods {
                lines.push(format!("{} (enchant)", m.text));
            }
        }
        if !self.rune_mods.is_empty() {
            lines.push("--------".to_string());
            for m in &self.rune_mods {
                lines.push(format!("{} (rune)", m.text));
            }
        }
        if !self.implicit_mods.is_empty() {
            lines.push("--------".to_string());
            for m in &self.implicit_mods {
                lines.push(format!("{} (implicit)", m.text));
            }
        }
        if !self.fractured_mods.is_empty() || !self.explicit_mods.is_empty() {
            lines.push("--------".to_string());
            for m in &self.fractured_mods {
                lines.push(m.text.clone());
            }
            for m in &self.explicit_mods {
                lines.push(m.text.clone());
            }
        }
        if self.corrupted {
            lines.push("--------".to_string());
            lines.push("Corrupted".to_string());
        }
        let mut parsed = parse_poe2_item(&lines.join("\n"), Some(&self.rarity));
        if let Some(d) = self.dps {
            parsed.stats.entry(StatId::TotalDps).or_insert(d);
        }
        if let Some(pd) = self.pdps {
            parsed.stats.entry(StatId::PhysDps).or_insert(pd);
        }
        if let Some(ed) = self.edps {
            parsed.stats.entry(StatId::EleDps).or_insert(ed);
        }
        if let Some(ar) = self.armour {
            parsed.stats.entry(StatId::Armour).or_insert(ar as f64);
        }
        if let Some(ev) = self.evasion {
            parsed.stats.entry(StatId::Evasion).or_insert(ev as f64);
        }
        if let Some(es) = self.energy_shield {
            parsed
                .stats
                .entry(StatId::EnergyShield)
                .or_insert(es as f64);
        }
        if parsed.quality.is_none() {
            parsed.quality = self.quality;
        }
        if parsed.sockets.is_none() {
            parsed.sockets = self.sockets;
        }
        parsed
    }

    /// Look up the rolled numeric value of an official Trade2 stat ID on this listing.
    /// Checks exact `stat_values`, then cross-domain `stat_<n>` suffix rollup, then deterministic
    /// `to_parsed_item()` fallback for synthetic listings without fetch hashes.
    pub fn stat_value(&self, stat_id: &str) -> Option<f64> {
        let tid = stat_id.trim();
        if tid.is_empty() {
            return None;
        }
        if let Some(&v) = self.stat_values.get(tid) {
            return Some(v);
        }
        if let Some(suffix) = stat_numeric_suffix(tid) {
            let mut sum = 0.0;
            let mut found = false;
            for (k, &v) in &self.stat_values {
                if stat_numeric_suffix(k) == Some(suffix) {
                    sum += v;
                    found = true;
                }
            }
            if found {
                return Some(sum);
            }
        }
        self.parsed_stat_value_fallback(tid)
    }

    fn parsed_stat_value_fallback(&self, tid: &str) -> Option<f64> {
        let parsed = self.to_parsed_item();
        let get = |sid: StatId| parsed.stats.get(&sid).copied().unwrap_or(0.0);
        let non_zero = |v: f64| if v.abs() > 1e-9 { Some(v) } else { None };
        let str_v = get(StatId::Strength);
        let dex_v = get(StatId::Dexterity);
        let int_v = get(StatId::Intelligence);
        let all_attr = get(StatId::AllAttributes);
        let fire_v = get(StatId::FireRes);
        let cold_v = get(StatId::ColdRes);
        let light_v = get(StatId::LightningRes);
        let chaos_v = get(StatId::ChaosRes);
        let all_ele = get(StatId::AllEleRes);

        match tid {
            "pseudo.pseudo_total_strength" => non_zero(str_v + all_attr),
            "pseudo.pseudo_total_dexterity" => non_zero(dex_v + all_attr),
            "pseudo.pseudo_total_intelligence" => non_zero(int_v + all_attr),
            "pseudo.pseudo_total_all_attributes" => non_zero(all_attr),
            "pseudo.pseudo_total_attributes" => non_zero(str_v + dex_v + int_v + 3.0 * all_attr),
            "pseudo.pseudo_total_fire_resistance" => non_zero(fire_v),
            "pseudo.pseudo_total_cold_resistance" => non_zero(cold_v),
            "pseudo.pseudo_total_lightning_resistance" => non_zero(light_v),
            "pseudo.pseudo_total_chaos_resistance" => non_zero(chaos_v),
            "pseudo.pseudo_total_all_elemental_resistances" => non_zero(all_ele),
            "pseudo.pseudo_total_elemental_resistance" => non_zero(parsed.total_ele_res()),
            "pseudo.pseudo_total_resistance" => non_zero(parsed.total_ele_res() + chaos_v),
            "pseudo.pseudo_total_life" => non_zero(parsed.effective_life()),
            "pseudo.pseudo_total_mana" => non_zero(get(StatId::MaxMana) + 2.0 * (int_v + all_attr)),
            "pseudo.pseudo_total_energy_shield" => non_zero(get(StatId::EnergyShield)),
            "pseudo.pseudo_increased_movement_speed" => non_zero(get(StatId::MovementSpeed)),
            "pseudo.pseudo_number_of_empty_prefix_mods" => {
                self.stat_values.get(META_OPEN_PREFIXES).copied()
            }
            "pseudo.pseudo_number_of_empty_suffix_mods" => {
                self.stat_values.get(META_OPEN_SUFFIXES).copied()
            }
            _ => match stat_numeric_suffix(tid) {
                Some("stat_4080418644") => non_zero(str_v),
                Some("stat_3261801346") => non_zero(dex_v),
                Some("stat_328541901") => non_zero(int_v),
                Some("stat_1379411836") => non_zero(all_attr),
                Some("stat_3372524247") => non_zero(fire_v),
                Some("stat_4220027924") => non_zero(cold_v),
                Some("stat_1671376347") => non_zero(light_v),
                Some("stat_2923486259") => non_zero(chaos_v),
                Some("stat_2901986750") => non_zero(all_ele),
                Some("stat_3299347043") => non_zero(get(StatId::MaxLife)),
                Some("stat_1050105434") => non_zero(get(StatId::MaxMana)),
                Some("stat_2250533757") => non_zero(get(StatId::MovementSpeed)),
                Some("stat_915769802") => non_zero(get(StatId::StunThreshold)),
                Some("stat_3981240776") => non_zero(get(StatId::Spirit)),
                Some("stat_2891184298") => non_zero(get(StatId::CastSpeed)),
                Some("stat_2974417149") => non_zero(get(StatId::SpellDamage)),
                Some("stat_9187492") => non_zero(get(StatId::MeleeLevels)),
                Some("stat_591105508") => non_zero(get(StatId::FireSkillLevels)),
                Some("stat_2162097452") => non_zero(get(StatId::MinionSkillLevels)),
                Some("stat_4283407333") | Some("stat_124131830") => {
                    non_zero(get(StatId::AllSkillLevels))
                }
                Some("stat_3489782002") | Some("stat_4052037485") => {
                    non_zero(get(StatId::EnergyShield))
                }
                _ => None,
            },
        }
    }

    /// Compute the quiet live score / value badge for Market Result rows and the Listing Inspector
    /// when a single-stat, weighted-combo, Defence, or Best Value sort is active.
    pub fn sort_badge(
        &self,
        sort: &MarketSort,
        active_custom_stats: &[MarketStatEntry],
    ) -> Option<ListingSortBadge> {
        let (ex_rate, c_rate) = self.effective_league_rates();
        self.sort_badge_with_rates(sort, active_custom_stats, ex_rate, c_rate)
    }

    /// Rate-aware variant of `sort_badge` so `MarketSort::BestValue` `/ex` badges on `div`- and
    /// `chaos`-priced listings always match live league currency rates and rank order.
    #[allow(dead_code)]
    pub fn sort_badge_with_rates(
        &self,
        sort: &MarketSort,
        active_custom_stats: &[MarketStatEntry],
        div_to_ex: f64,
        div_to_chaos: f64,
    ) -> Option<ListingSortBadge> {
        match sort {
            MarketSort::StatDesc {
                stat_id,
                label,
                short_label,
            }
            | MarketSort::StatAsc {
                stat_id,
                label,
                short_label,
            } => {
                let val = self.stat_value(stat_id)?;
                let short = resolve_short_label(short_label, label);
                Some(ListingSortBadge {
                    headline: format!("{short} {}", format_stat_num(val)),
                    breakdown: vec![(short, val)],
                    breakdown_weights: vec![1.0],
                    is_value_metric: false,
                })
            }
            MarketSort::WeightedCombo { entries } | MarketSort::ScoreDesc { entries } => {
                let (score, breakdown, breakdown_weights) = self.eval_weighted_entries(entries)?;
                Some(ListingSortBadge {
                    headline: format!("Score {}", format_stat_num(score)),
                    breakdown,
                    breakdown_weights,
                    is_value_metric: false,
                })
            }
            MarketSort::ComboValueDesc { entries } => {
                if !self.price_div.is_finite() || self.price_div <= 0.0 {
                    return None;
                }
                let (score, breakdown, breakdown_weights) =
                    self.eval_value_score(entries, active_custom_stats)?;
                if score <= 0.0 {
                    return None;
                }
                let ratio = score / self.price_div.max(1e-6);
                Some(ListingSortBadge {
                    headline: format_value_per_div(ratio),
                    breakdown,
                    breakdown_weights,
                    is_value_metric: true,
                })
            }
            MarketSort::BestValue { entries } => {
                let ex_rate = div_to_ex.max(1.0);
                let c_rate = div_to_chaos.max(1.0);
                let price_ex = self.normalized_exalt_price(ex_rate, c_rate);
                if !price_ex.is_finite() || price_ex <= 0.0 {
                    return None;
                }
                let (score, breakdown, breakdown_weights) =
                    self.eval_value_score(entries, active_custom_stats)?;
                if score <= 0.0 {
                    return None;
                }
                let ratio_ex = score / price_ex.max(0.05);
                Some(ListingSortBadge {
                    headline: format_value_per_ex(ratio_ex),
                    breakdown,
                    breakdown_weights,
                    is_value_metric: true,
                })
            }
            MarketSort::DefenseDesc => {
                let def = self.combined_defense_score();
                if def <= 0.0 {
                    return None;
                }
                let mut bd = Vec::new();
                let mut wts = Vec::new();
                if let Some(es) = self.energy_shield.filter(|&v| v > 0) {
                    bd.push(("ES".to_string(), es as f64));
                    wts.push(2.5);
                }
                if let Some(ar) = self.armour.filter(|&v| v > 0) {
                    bd.push(("AR".to_string(), ar as f64));
                    wts.push(1.0);
                }
                if let Some(ev) = self.evasion.filter(|&v| v > 0) {
                    bd.push(("EV".to_string(), ev as f64));
                    wts.push(1.0);
                }
                if let Some(life) = self.stat_value("pseudo.pseudo_total_life").filter(|&v| v > 0.0)
                {
                    bd.push(("Life".to_string(), life));
                    wts.push(2.0);
                }
                Some(ListingSortBadge {
                    headline: format!("Def {}", format_stat_num(def)),
                    breakdown: bd,
                    breakdown_weights: wts,
                    is_value_metric: false,
                })
            }
            _ => None,
        }
    }

    fn eval_weighted_entries(&self, entries: &[SortStatWeight]) -> Option<WeightedEval> {
        if entries.is_empty() {
            return None;
        }
        let mut total = 0.0;
        let mut any_hit = false;
        let mut breakdown = Vec::with_capacity(entries.len());
        let mut weights = Vec::with_capacity(entries.len());
        for e in entries {
            let tid = e.stat_id.trim();
            if tid.is_empty() {
                continue;
            }
            let w = sanitize_weight(e.weight);
            let v = self.stat_value(tid).unwrap_or(0.0);
            if v.abs() > 1e-9 {
                any_hit = true;
            }
            total += v * w;
            let short = resolve_short_label(&e.short_label, &e.label);
            breakdown.push((short, v));
            weights.push(w);
        }
        if any_hit {
            Some((total, breakdown, weights))
        } else {
            None
        }
    }

    fn eval_value_score(
        &self,
        entries: &[SortStatWeight],
        active_custom_stats: &[MarketStatEntry],
    ) -> Option<WeightedEval> {
        if !entries.is_empty() {
            return self.eval_weighted_entries(entries);
        }
        let enabled_custom: Vec<&MarketStatEntry> =
            active_custom_stats.iter().filter(|s| s.enabled).collect();
        if !enabled_custom.is_empty() {
            let mut total = 0.0;
            let mut any_hit = false;
            let mut breakdown = Vec::with_capacity(enabled_custom.len());
            for cs in enabled_custom {
                let v = self.stat_value(&cs.trade_stat_id).unwrap_or(0.0);
                if v.abs() > 1e-9 {
                    any_hit = true;
                }
                total += v;
                breakdown.push((shorten_stat_label(&cs.label), v));
            }
            if any_hit && total > 0.0 {
                let weights = vec![1.0; breakdown.len()];
                return Some((total, breakdown, weights));
            }
        }
        // Auto-fallback when sorting Best Value without explicit combo/stat filters:
        // rank weapons by DPS/div, or armour pieces by combined Defence (AR + EV + 2.5*ES)/div.
        if let Some(dps) = self.dps.filter(|&d| d >= 5.0) {
            return Some((dps, vec![("DPS".to_string(), dps)], vec![1.0]));
        }
        let ar = self.armour.unwrap_or(0) as f64;
        let ev = self.evasion.unwrap_or(0) as f64;
        let es = self.energy_shield.unwrap_or(0) as f64;
        let def = ar + ev + 2.5 * es;
        if def > 0.0 {
            let mut bd = Vec::new();
            if ar > 0.0 {
                bd.push(("AR".to_string(), ar));
            }
            if ev > 0.0 {
                bd.push(("EV".to_string(), ev));
            }
            if es > 0.0 {
                bd.push(("ES".to_string(), es));
            }
            let weights = vec![1.0; bd.len()];
            return Some((def, bd, weights));
        }
        None
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TradeSearchResult {
    pub league: String,
    pub total_matches: u64,
    pub query_id: String,
    pub trade_url: String,
    pub listings: Vec<TradeListing>,
    pub all_result_ids: Vec<String>,
    pub fetched_count: usize,
    pub estimate: Option<PriceEstimate>,
    pub cached: bool,
    pub elapsed_ms: u64,
    pub status_note: Option<String>,
}

impl TradeSearchResult {
    pub fn has_more(&self) -> bool {
        self.fetched_count < self.all_result_ids.len()
    }
}

/// Slot / item category selector for Exalted-UI's browser-free Live Market Shop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketCategory {
    Any,
    TwoHandSword,
    OneHandSword,
    TwoHandMace,
    OneHandMace,
    TwoHandAxe,
    Bow,
    Crossbow,
    Quarterstaff,
    Staff,
    Wand,
    Sceptre,
    Spear,
    BodyArmour,
    Helm,
    Gloves,
    Boots,
    Shield,
    Belt,
    Ring,
    Amulet,
    Jewel,
    Waystone,
    Gem,
    Currency,
}

impl MarketCategory {
    pub const ALL: &'static [MarketCategory] = &[
        MarketCategory::Any,
        MarketCategory::TwoHandSword,
        MarketCategory::OneHandSword,
        MarketCategory::TwoHandMace,
        MarketCategory::OneHandMace,
        MarketCategory::TwoHandAxe,
        MarketCategory::Bow,
        MarketCategory::Crossbow,
        MarketCategory::Quarterstaff,
        MarketCategory::Staff,
        MarketCategory::Wand,
        MarketCategory::Sceptre,
        MarketCategory::Spear,
        MarketCategory::BodyArmour,
        MarketCategory::Helm,
        MarketCategory::Gloves,
        MarketCategory::Boots,
        MarketCategory::Shield,
        MarketCategory::Belt,
        MarketCategory::Ring,
        MarketCategory::Amulet,
        MarketCategory::Jewel,
        MarketCategory::Waystone,
        MarketCategory::Gem,
        MarketCategory::Currency,
    ];

    pub fn id(self) -> &'static str {
        match self {
            MarketCategory::Any => "any",
            MarketCategory::TwoHandSword => "weapon.twosword",
            MarketCategory::OneHandSword => "weapon.onesword",
            MarketCategory::TwoHandMace => "weapon.twomace",
            MarketCategory::OneHandMace => "weapon.onemace",
            MarketCategory::TwoHandAxe => "weapon.twoaxe",
            MarketCategory::Bow => "weapon.bow",
            MarketCategory::Crossbow => "weapon.crossbow",
            MarketCategory::Quarterstaff => "weapon.warstaff",
            MarketCategory::Staff => "weapon.staff",
            MarketCategory::Wand => "weapon.wand",
            MarketCategory::Sceptre => "weapon.sceptre",
            MarketCategory::Spear => "weapon.spear",
            MarketCategory::BodyArmour => "armour.chest",
            MarketCategory::Helm => "armour.helmet",
            MarketCategory::Gloves => "armour.gloves",
            MarketCategory::Boots => "armour.boots",
            MarketCategory::Shield => "armour.shield",
            MarketCategory::Belt => "accessory.belt",
            MarketCategory::Ring => "accessory.ring",
            MarketCategory::Amulet => "accessory.amulet",
            MarketCategory::Jewel => "jewel",
            MarketCategory::Waystone => "map.waystone",
            MarketCategory::Gem => "gem",
            MarketCategory::Currency => "currency",
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|c| c.id().eq_ignore_ascii_case(id))
            .unwrap_or(MarketCategory::Any)
    }

    pub fn is_weapon(self) -> bool {
        matches!(
            self,
            MarketCategory::TwoHandSword
                | MarketCategory::OneHandSword
                | MarketCategory::TwoHandMace
                | MarketCategory::OneHandMace
                | MarketCategory::TwoHandAxe
                | MarketCategory::Bow
                | MarketCategory::Crossbow
                | MarketCategory::Quarterstaff
                | MarketCategory::Staff
                | MarketCategory::Wand
                | MarketCategory::Sceptre
                | MarketCategory::Spear
        )
    }

    pub fn trade2_option(self) -> Option<&'static str> {
        if self == MarketCategory::Any {
            None
        } else {
            Some(self.id())
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MarketCategory::Any => "Any Slot",
            MarketCategory::TwoHandSword => "2H Sword",
            MarketCategory::OneHandSword => "1H Sword",
            MarketCategory::TwoHandMace => "2H Mace",
            MarketCategory::OneHandMace => "1H Mace",
            MarketCategory::TwoHandAxe => "2H Axe",
            MarketCategory::Bow => "Bow",
            MarketCategory::Crossbow => "Crossbow",
            MarketCategory::Quarterstaff => "Quarterstaff",
            MarketCategory::Staff => "Staff",
            MarketCategory::Wand => "Wand",
            MarketCategory::Sceptre => "Sceptre",
            MarketCategory::Spear => "Spear",
            MarketCategory::BodyArmour => "Body Armour",
            MarketCategory::Helm => "Helm",
            MarketCategory::Gloves => "Gloves",
            MarketCategory::Boots => "Boots",
            MarketCategory::Shield => "Shield",
            MarketCategory::Belt => "Belt",
            MarketCategory::Ring => "Ring",
            MarketCategory::Amulet => "Amulet",
            MarketCategory::Jewel => "Jewel",
            MarketCategory::Waystone => "Waystone",
            MarketCategory::Gem => "Gem",
            MarketCategory::Currency => "Currency",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketRarityFilter {
    Any,
    Rare,
    Unique,
    Magic,
    NonUnique,
}

impl MarketRarityFilter {
    pub fn label(self) -> &'static str {
        match self {
            MarketRarityFilter::Any => "Any",
            MarketRarityFilter::Rare => "Rare",
            MarketRarityFilter::Unique => "Unique",
            MarketRarityFilter::Magic => "Magic",
            MarketRarityFilter::NonUnique => "Non-Unique",
        }
    }

    pub fn trade2_option(self) -> Option<&'static str> {
        match self {
            MarketRarityFilter::Any => None,
            MarketRarityFilter::Rare => Some("rare"),
            MarketRarityFilter::Unique => Some("unique"),
            MarketRarityFilter::Magic => Some("magic"),
            MarketRarityFilter::NonUnique => Some("nonunique"),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            MarketRarityFilter::Any => "any",
            MarketRarityFilter::Rare => "rare",
            MarketRarityFilter::Unique => "unique",
            MarketRarityFilter::Magic => "magic",
            MarketRarityFilter::NonUnique => "nonunique",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "rare" => MarketRarityFilter::Rare,
            "unique" => MarketRarityFilter::Unique,
            "magic" => MarketRarityFilter::Magic,
            "nonunique" => MarketRarityFilter::NonUnique,
            _ => MarketRarityFilter::Any,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SortStatWeight {
    pub stat_id: String,
    pub label: String,
    pub short_label: String,
    pub weight: f64,
}

impl SortStatWeight {
    #[allow(dead_code)]
    pub fn new(stat_id: impl Into<String>, label: impl Into<String>, weight: f64) -> Self {
        let label = label.into();
        let short_label = shorten_stat_label(&label);
        Self {
            stat_id: stat_id.into(),
            label,
            short_label,
            weight: sanitize_weight(weight),
        }
    }

    #[allow(dead_code)]
    pub fn cycle_weight(&mut self) {
        self.weight = if (self.weight - 1.0).abs() < 0.05 {
            2.0
        } else if (self.weight - 2.0).abs() < 0.05 {
            3.0
        } else {
            1.0
        };
    }

    #[allow(dead_code)]
    pub fn weight_label(&self) -> String {
        let w = sanitize_weight(self.weight);
        if (w - w.round()).abs() < 0.05 {
            format!("{:.0}x", w.round())
        } else {
            format!("{w:.1}x")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MarketSort {
    #[default]
    PriceAsc,
    PriceDesc,
    Newest,
    NewestFirst,
    DpsDesc,
    PdpsDesc,
    EdpsDesc,
    ArmourDesc,
    EvasionDesc,
    EsDesc,
    DefenseDesc,
    IlvlDesc,
    StatDesc {
        stat_id: String,
        label: String,
        short_label: String,
    },
    StatAsc {
        stat_id: String,
        label: String,
        short_label: String,
    },
    WeightedCombo {
        entries: Vec<SortStatWeight>,
    },
    ScoreDesc {
        entries: Vec<SortStatWeight>,
    },
    ComboValueDesc {
        entries: Vec<SortStatWeight>,
    },
    BestValue {
        entries: Vec<SortStatWeight>,
    },
}

impl MarketSort {
    #[allow(dead_code)]
    pub fn best_value(entries: Vec<SortStatWeight>) -> Self {
        MarketSort::BestValue { entries }
    }

    #[allow(dead_code)]
    pub fn score_desc(entries: Vec<SortStatWeight>) -> Self {
        MarketSort::ScoreDesc { entries }
    }

    #[allow(dead_code)]
    pub fn cycle(&self) -> Self {
        match self {
            MarketSort::PriceAsc => MarketSort::DpsDesc,
            MarketSort::DpsDesc => MarketSort::Newest,
            _ => MarketSort::PriceAsc,
        }
    }

    #[allow(dead_code)]
    pub fn is_default(&self) -> bool {
        matches!(self, MarketSort::PriceAsc)
    }

    pub fn is_custom_or_combo(&self) -> bool {
        matches!(
            self,
            MarketSort::StatDesc { .. }
                | MarketSort::StatAsc { .. }
                | MarketSort::WeightedCombo { .. }
                | MarketSort::ScoreDesc { .. }
                | MarketSort::ComboValueDesc { .. }
                | MarketSort::BestValue { .. }
        )
    }

    pub fn short_button_label(&self) -> String {
        match self {
            MarketSort::PriceAsc => "Sort: Price ↑ ▾".to_string(),
            MarketSort::PriceDesc => "Sort: Price ↓ ▾".to_string(),
            MarketSort::Newest | MarketSort::NewestFirst => "Sort: Newest ▾".to_string(),
            MarketSort::DpsDesc => "Sort: DPS ↓ ▾".to_string(),
            MarketSort::PdpsDesc => "Sort: pDPS ↓ ▾".to_string(),
            MarketSort::EdpsDesc => "Sort: eDPS ↓ ▾".to_string(),
            MarketSort::ArmourDesc => "Sort: Armour ↓ ▾".to_string(),
            MarketSort::EvasionDesc => "Sort: Evasion ↓ ▾".to_string(),
            MarketSort::EsDesc => "Sort: ES ↓ ▾".to_string(),
            MarketSort::DefenseDesc => "Sort: Defence ↓ ▾".to_string(),
            MarketSort::IlvlDesc => "Sort: iLvl ↓ ▾".to_string(),
            MarketSort::StatDesc {
                short_label, label, ..
            } => {
                let s = truncate_chars(&resolve_short_label(short_label, label), 12);
                format!("Sort: {s} ↓ ▾")
            }
            MarketSort::StatAsc {
                short_label, label, ..
            } => {
                let s = truncate_chars(&resolve_short_label(short_label, label), 12);
                format!("Sort: {s} ↑ ▾")
            }
            MarketSort::WeightedCombo { entries } | MarketSort::ScoreDesc { entries } => {
                match entries.len() {
                    0 => "Sort: Price ↑ ▾".to_string(),
                    1 => {
                        let s = truncate_chars(
                            &resolve_short_label(&entries[0].short_label, &entries[0].label),
                            12,
                        );
                        format!("Sort: {s} ↓ ▾")
                    }
                    2 => {
                        let a = compact_chip_word(&resolve_short_label(
                            &entries[0].short_label,
                            &entries[0].label,
                        ));
                        let b = compact_chip_word(&resolve_short_label(
                            &entries[1].short_label,
                            &entries[1].label,
                        ));
                        let pair = truncate_chars(&format!("{a} + {b}"), 14);
                        format!("Sort: {pair} ↓ ▾")
                    }
                    n => {
                        let a = compact_chip_word(&resolve_short_label(
                            &entries[0].short_label,
                            &entries[0].label,
                        ));
                        let head = truncate_chars(&a, 8);
                        format!("Sort: {head} +{} ↓ ▾", n - 1)
                    }
                }
            }
            MarketSort::ComboValueDesc { entries } | MarketSort::BestValue { entries } => {
                match entries.len() {
                    0 => "Sort: Value ↓ ▾".to_string(),
                    1 => {
                        let a = compact_chip_word(&resolve_short_label(
                            &entries[0].short_label,
                            &entries[0].label,
                        ));
                        format!("Sort: {} Val ▾", truncate_chars(&a, 8))
                    }
                    n => format!("Sort: Value ({n}) ▾"),
                }
            }
        }
    }

    pub fn label(&self) -> String {
        match self {
            MarketSort::PriceAsc => "Sort: Price ↑".to_string(),
            MarketSort::PriceDesc => "Sort: Price ↓".to_string(),
            MarketSort::Newest | MarketSort::NewestFirst => "Sort: Newest".to_string(),
            MarketSort::DpsDesc => "Sort: DPS ↓".to_string(),
            MarketSort::PdpsDesc => "Sort: pDPS ↓".to_string(),
            MarketSort::EdpsDesc => "Sort: eDPS ↓".to_string(),
            MarketSort::ArmourDesc => "Sort: Armour ↓".to_string(),
            MarketSort::EvasionDesc => "Sort: Evasion ↓".to_string(),
            MarketSort::EsDesc => "Sort: ES ↓".to_string(),
            MarketSort::DefenseDesc => "Sort: Defence (EHP) ↓".to_string(),
            MarketSort::IlvlDesc => "Sort: iLvl ↓".to_string(),
            MarketSort::StatDesc {
                short_label, label, ..
            } => format!("Sort: {} ↓", resolve_short_label(short_label, label)),
            MarketSort::StatAsc {
                short_label, label, ..
            } => format!("Sort: {} ↑", resolve_short_label(short_label, label)),
            MarketSort::WeightedCombo { entries } | MarketSort::ScoreDesc { entries } => {
                if entries.is_empty() {
                    "Sort: Price ↑".to_string()
                } else {
                    let joined: Vec<String> = entries
                        .iter()
                        .map(|e| resolve_short_label(&e.short_label, &e.label))
                        .collect();
                    format!("Sort: {} ↓", joined.join(" + "))
                }
            }
            MarketSort::ComboValueDesc { entries } | MarketSort::BestValue { entries } => {
                if entries.is_empty() {
                    "Sort: Best Value".to_string()
                } else {
                    let joined: Vec<String> = entries
                        .iter()
                        .map(|e| resolve_short_label(&e.short_label, &e.label))
                        .collect();
                    format!("Sort: Best Value ({})", joined.join(" + "))
                }
            }
        }
    }

    pub fn id(&self) -> String {
        match self {
            MarketSort::PriceAsc => "price".to_string(),
            MarketSort::PriceDesc => "price_desc".to_string(),
            MarketSort::Newest => "newest".to_string(),
            MarketSort::NewestFirst => "newest_first".to_string(),
            MarketSort::DpsDesc => "dps".to_string(),
            MarketSort::PdpsDesc => "pdps".to_string(),
            MarketSort::EdpsDesc => "edps".to_string(),
            MarketSort::ArmourDesc => "ar".to_string(),
            MarketSort::EvasionDesc => "ev".to_string(),
            MarketSort::EsDesc => "es".to_string(),
            MarketSort::DefenseDesc => "defense".to_string(),
            MarketSort::IlvlDesc => "ilvl".to_string(),
            MarketSort::StatDesc { stat_id, .. } => format!("stat_desc:{stat_id}"),
            MarketSort::StatAsc { stat_id, .. } => format!("stat_asc:{stat_id}"),
            MarketSort::WeightedCombo { .. } => "weighted_combo".to_string(),
            MarketSort::ScoreDesc { .. } => "score_desc".to_string(),
            MarketSort::ComboValueDesc { .. } => "combo_value".to_string(),
            MarketSort::BestValue { .. } => "best_value".to_string(),
        }
    }

    pub fn from_id(s: &str) -> Self {
        let trimmed = s.trim();
        if let Some(stat_id) = trimmed.strip_prefix("stat_desc:") {
            let sid = stat_id.trim();
            if !sid.is_empty() {
                let short = fallback_label_from_stat_id(sid);
                return MarketSort::StatDesc {
                    stat_id: sid.to_string(),
                    label: short.clone(),
                    short_label: short,
                };
            }
        }
        if let Some(stat_id) = trimmed.strip_prefix("stat_asc:") {
            let sid = stat_id.trim();
            if !sid.is_empty() {
                let short = fallback_label_from_stat_id(sid);
                return MarketSort::StatAsc {
                    stat_id: sid.to_string(),
                    label: short.clone(),
                    short_label: short,
                };
            }
        }
        match trimmed {
            "price_desc" => MarketSort::PriceDesc,
            "newest" => MarketSort::Newest,
            "newest_first" => MarketSort::NewestFirst,
            "dps" => MarketSort::DpsDesc,
            "pdps" => MarketSort::PdpsDesc,
            "edps" => MarketSort::EdpsDesc,
            "ar" | "armour" => MarketSort::ArmourDesc,
            "ev" | "evasion" => MarketSort::EvasionDesc,
            "es" => MarketSort::EsDesc,
            "defense" | "ehp" => MarketSort::DefenseDesc,
            "ilvl" => MarketSort::IlvlDesc,
            "combo_value" => MarketSort::ComboValueDesc {
                entries: Vec::new(),
            },
            "best_value" => MarketSort::BestValue {
                entries: Vec::new(),
            },
            "score_desc" => MarketSort::ScoreDesc {
                entries: Vec::new(),
            },
            _ => MarketSort::PriceAsc,
        }
    }

    pub fn combo_entries(&self) -> &[SortStatWeight] {
        match self {
            MarketSort::WeightedCombo { entries }
            | MarketSort::ScoreDesc { entries }
            | MarketSort::ComboValueDesc { entries }
            | MarketSort::BestValue { entries } => entries.as_slice(),
            _ => &[],
        }
    }

    /// True when switching from `prev` to `self` can re-rank the already-fetched listings locally
    /// with ZERO additional Trade2 API calls.
    pub fn can_resort_locally_from(&self, prev: &Self) -> bool {
        match (self, prev) {
            (
                MarketSort::Newest | MarketSort::NewestFirst,
                MarketSort::Newest | MarketSort::NewestFirst,
            ) => true,
            // Switching to Best Value (auto / active search stats) or Defence composite re-ranks locally.
            (
                MarketSort::ComboValueDesc { entries } | MarketSort::BestValue { entries },
                _,
            ) if entries.is_empty() => true,
            (MarketSort::DefenseDesc, MarketSort::PriceAsc | MarketSort::DefenseDesc | MarketSort::EsDesc | MarketSort::ArmourDesc | MarketSort::EvasionDesc) => true,
            // Toggling between a single-stat sort and a 1-entry Best Value sort on the same stat needs 0 API calls.
            (
                MarketSort::ComboValueDesc { entries } | MarketSort::BestValue { entries },
                MarketSort::StatDesc { stat_id, .. } | MarketSort::StatAsc { stat_id, .. },
            )
            | (
                MarketSort::StatDesc { stat_id, .. } | MarketSort::StatAsc { stat_id, .. },
                MarketSort::ComboValueDesc { entries } | MarketSort::BestValue { entries },
            ) => {
                let tid = stat_id.trim();
                !tid.is_empty() && entries.len() == 1 && entries[0].stat_id.trim() == tid
            }
            // Toggling between WeightedCombo/ScoreDesc and ComboValueDesc/BestValue with the exact same combo stats needs 0 API calls.
            (
                MarketSort::WeightedCombo { entries: a } | MarketSort::ScoreDesc { entries: a },
                MarketSort::ComboValueDesc { entries: b } | MarketSort::BestValue { entries: b },
            )
            | (
                MarketSort::ComboValueDesc { entries: a } | MarketSort::BestValue { entries: a },
                MarketSort::WeightedCombo { entries: b } | MarketSort::ScoreDesc { entries: b },
            ) => !a.is_empty() && same_stat_id_set(a, b),
            // Adjusting weights on the same combo without changing the primary highest-weight stat needs 0 API calls.
            (
                MarketSort::WeightedCombo { entries: a } | MarketSort::ScoreDesc { entries: a },
                MarketSort::WeightedCombo { entries: b } | MarketSort::ScoreDesc { entries: b },
            ) => {
                !a.is_empty()
                    && same_stat_id_set(a, b)
                    && primary_combo_stat_id(a) == primary_combo_stat_id(b)
            }
            (
                MarketSort::ComboValueDesc { entries: a } | MarketSort::BestValue { entries: a },
                MarketSort::ComboValueDesc { entries: b } | MarketSort::BestValue { entries: b },
            ) => !a.is_empty() && same_stat_id_set(a, b),
            _ => false,
        }
    }

    /// True when `result` already holds all matching items in memory (or `can_resort_locally_from`
    /// holds), allowing ANY sort switch (`PriceAsc`, `PriceDesc`, `BestValue`, `ScoreDesc`,
    /// `DpsDesc`, `DefenseDesc`, `NewestFirst`) to run in `<0.1ms` with 0 network calls.
    #[allow(dead_code)]
    pub fn can_resort_result_locally(&self, prev: &Self, result: &TradeSearchResult) -> bool {
        if self.can_resort_locally_from(prev) {
            return true;
        }
        !result.listings.is_empty()
            && !result.has_more()
            && (result.total_matches as usize) <= result.listings.len()
    }
}

/// 1-click PoE2 Smart Stat Weight Presets so players can apply complex weighted sums in one click
/// instead of configuring 4–8 rows manually on PoE2 Trade!
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
pub enum SmartStatPreset {
    EffectiveLife,
    TotalElementalResistance,
    AllResistancesPlusChaos,
    MoveSpeedResBoots,
    CasterGemLevelsCastSpeed,
}

#[allow(dead_code)]
pub type SmartWeightPreset = SmartStatPreset;

impl SmartStatPreset {
    #[allow(dead_code)]
    pub const ALL: [SmartStatPreset; 5] = [
        SmartStatPreset::EffectiveLife,
        SmartStatPreset::TotalElementalResistance,
        SmartStatPreset::AllResistancesPlusChaos,
        SmartStatPreset::MoveSpeedResBoots,
        SmartStatPreset::CasterGemLevelsCastSpeed,
    ];

    #[allow(dead_code)]
    pub fn id(self) -> &'static str {
        match self {
            Self::EffectiveLife => "effective_life",
            Self::TotalElementalResistance => "total_ele_res",
            Self::AllResistancesPlusChaos => "all_res_plus_chaos",
            Self::MoveSpeedResBoots => "move_speed_res_boots",
            Self::CasterGemLevelsCastSpeed => "caster_gem_levels_cast_speed",
        }
    }

    #[allow(dead_code)]
    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "effective_life" | "ehp" | "life" => Some(Self::EffectiveLife),
            "total_ele_res" | "ele_res" => Some(Self::TotalElementalResistance),
            "all_res_plus_chaos" | "all_res_chaos" => Some(Self::AllResistancesPlusChaos),
            "move_speed_res_boots" | "ms_res_boots" | "boots" => Some(Self::MoveSpeedResBoots),
            "caster_gem_levels_cast_speed" | "caster" => Some(Self::CasterGemLevelsCastSpeed),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::EffectiveLife => "Effective Life",
            Self::TotalElementalResistance => "Total Elemental Resistance",
            Self::AllResistancesPlusChaos => "All Resistances + Chaos",
            Self::MoveSpeedResBoots => "Move Speed + Res Boots",
            Self::CasterGemLevelsCastSpeed => "Caster Gem Levels + Cast Speed",
        }
    }

    #[allow(dead_code)]
    pub fn default_min_threshold(self) -> f64 {
        match self {
            Self::EffectiveLife => 100.0,
            Self::TotalElementalResistance => 70.0,
            Self::AllResistancesPlusChaos => 85.0,
            Self::MoveSpeedResBoots => 110.0,
            Self::CasterGemLevelsCastSpeed => 65.0,
        }
    }

    #[allow(dead_code)]
    pub fn to_stat_weights(self, stat_index: &HashMap<String, String>) -> Vec<SortStatWeight> {
        let find = |keys: &[&str], fallback: &str| -> String {
            for k in keys {
                if let Some(id) = stat_index.get(*k) {
                    return id.clone();
                }
            }
            fallback.to_string()
        };
        match self {
            Self::EffectiveLife => {
                // `pseudo_total_life` already sums flat Life + 2 * Strength in PoE2; combines with ES!
                let life_id = find(
                    &["pseudo:+# total maximum life", "explicit:# to maximum life"],
                    "pseudo.pseudo_total_life",
                );
                let es_id = find(
                    &[
                        "pseudo:+# total maximum energy shield",
                        "explicit:# to maximum energy shield",
                    ],
                    "pseudo.pseudo_total_energy_shield",
                );
                vec![
                    SortStatWeight::new(life_id, "+# total maximum Life", 1.0),
                    SortStatWeight::new(es_id, "+# total maximum Energy Shield", 1.0),
                ]
            }
            Self::TotalElementalResistance => {
                let fire_id = find(
                    &[
                        "pseudo:+#% total to fire resistance",
                        "explicit:#% to fire resistance",
                    ],
                    "pseudo.pseudo_total_fire_resistance",
                );
                let cold_id = find(
                    &[
                        "pseudo:+#% total to cold resistance",
                        "explicit:#% to cold resistance",
                    ],
                    "pseudo.pseudo_total_cold_resistance",
                );
                let light_id = find(
                    &[
                        "pseudo:+#% total to lightning resistance",
                        "explicit:#% to lightning resistance",
                    ],
                    "pseudo.pseudo_total_lightning_resistance",
                );
                vec![
                    SortStatWeight::new(fire_id, "+#% total to Fire Resistance", 1.0),
                    SortStatWeight::new(cold_id, "+#% total to Cold Resistance", 1.0),
                    SortStatWeight::new(light_id, "+#% total to Lightning Resistance", 1.0),
                ]
            }
            Self::AllResistancesPlusChaos => {
                let mut v = Self::TotalElementalResistance.to_stat_weights(stat_index);
                let chaos_id = find(
                    &[
                        "pseudo:+#% total to chaos resistance",
                        "explicit:#% to chaos resistance",
                    ],
                    "pseudo.pseudo_total_chaos_resistance",
                );
                v.push(SortStatWeight::new(
                    chaos_id,
                    "+#% total to Chaos Resistance",
                    1.8,
                ));
                v
            }
            Self::MoveSpeedResBoots => {
                let ms_id = find(
                    &[
                        "pseudo:#% increased movement speed",
                        "pseudo:+#% increased movement speed",
                        "explicit:#% increased movement speed",
                    ],
                    "pseudo.pseudo_increased_movement_speed",
                );
                let ele_id = find(
                    &[
                        "pseudo:+#% total elemental resistance",
                        "pseudo:+#% total to all elemental resistances",
                    ],
                    "pseudo.pseudo_total_elemental_resistance",
                );
                let life_id = find(
                    &["pseudo:+# total maximum life", "explicit:# to maximum life"],
                    "pseudo.pseudo_total_life",
                );
                vec![
                    SortStatWeight::new(ms_id, "#% increased Movement Speed", 2.5),
                    SortStatWeight::new(ele_id, "+#% total Elemental Resistance", 1.0),
                    SortStatWeight::new(life_id, "+# total maximum Life", 0.5),
                ]
            }
            Self::CasterGemLevelsCastSpeed => {
                let gem_id = find(
                    &[
                        "explicit:# to level of all spell skills",
                        "explicit:+# to level of all spell skills",
                    ],
                    "explicit.stat_124131830",
                );
                let cs_id = find(
                    &["explicit:#% increased cast speed"],
                    "explicit.stat_2891184298",
                );
                let sd_id = find(
                    &["explicit:#% increased spell damage"],
                    "explicit.stat_2974417149",
                );
                vec![
                    SortStatWeight::new(gem_id, "# to Level of all Spell Skills", 25.0),
                    SortStatWeight::new(cs_id, "#% increased Cast Speed", 1.5),
                    SortStatWeight::new(sd_id, "#% increased Spell Damage", 0.5),
                ]
            }
        }
    }

    /// Build a structured `WEIGHT` stat filter group with an optional minimum weighted sum threshold.
    #[allow(dead_code)]
    pub fn build_weight_group(
        self,
        stat_index: &HashMap<String, String>,
        min_threshold: Option<f64>,
    ) -> TradeStatGroup {
        let weights = self.to_stat_weights(stat_index);
        let filters = weights
            .into_iter()
            .map(|w| {
                WeightedStatFilter::new(w.stat_id, w.label).with_weight(w.weight)
            })
            .collect();
        TradeStatGroup::weight(
            self.label(),
            Some(min_threshold.unwrap_or_else(|| self.default_min_threshold())),
            filters,
        )
    }

    #[allow(dead_code)]
    pub fn to_score_sort(self, stat_index: &HashMap<String, String>) -> MarketSort {
        MarketSort::ScoreDesc {
            entries: self.to_stat_weights(stat_index),
        }
    }

    #[allow(dead_code)]
    pub fn to_best_value_sort(self, stat_index: &HashMap<String, String>) -> MarketSort {
        MarketSort::BestValue {
            entries: self.to_stat_weights(stat_index),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketSortPreset {
    StrFireRes,
    LifeEleRes,
    TotalEleRes,
    AllAttributes,
}

impl MarketSortPreset {
    #[allow(dead_code)]
    pub const ALL: &'static [MarketSortPreset] = &[
        MarketSortPreset::StrFireRes,
        MarketSortPreset::LifeEleRes,
        MarketSortPreset::TotalEleRes,
        MarketSortPreset::AllAttributes,
    ];

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            MarketSortPreset::StrFireRes => "Str + Fire Res",
            MarketSortPreset::LifeEleRes => "Life + Ele Res",
            MarketSortPreset::TotalEleRes => "Total Ele Res",
            MarketSortPreset::AllAttributes => "All Attributes",
        }
    }
}

/// Compact a verbose PoE2 Trade2 stat description into a clean short chip label
/// (e.g. `"+# total to Strength"` -> `"Str"`, `"+#% total to Fire Resistance"` -> `"Fire Res"`).
pub fn shorten_stat_label(label: &str) -> String {
    let stripped = label
        .trim()
        .trim_start_matches("[Imp]")
        .trim_start_matches("[Pseudo]")
        .trim();
    let low = stripped.to_ascii_lowercase();
    let exact_hit = if low.contains("all elemental resistance")
        || low.contains("total elemental resistance")
    {
        Some("Ele Res")
    } else if low == "+#% total resistance" || low == "#% total resistance" {
        Some("All Res")
    } else if low.contains("to fire resistance") {
        Some("Fire Res")
    } else if low.contains("to cold resistance") {
        Some("Cold Res")
    } else if low.contains("to lightning resistance") {
        Some("Light Res")
    } else if low.contains("to chaos resistance") {
        Some("Chaos Res")
    } else if low.contains("to all attributes")
        || low == "+# total attributes"
        || low == "# total attributes"
    {
        Some("All Attr")
    } else if low.contains("to strength and dexterity") {
        Some("Str+Dex")
    } else if low.contains("to strength and intelligence") {
        Some("Str+Int")
    } else if low.contains("to dexterity and intelligence") {
        Some("Dex+Int")
    } else if low.ends_with("to strength") {
        Some("Str")
    } else if low.ends_with("to dexterity") {
        Some("Dex")
    } else if low.ends_with("to intelligence") {
        Some("Int")
    } else if low.ends_with("maximum life") {
        Some("Life")
    } else if low.ends_with("maximum mana") {
        Some("Mana")
    } else if low.ends_with("to spirit") {
        Some("Spirit")
    } else if low.contains("increased movement speed") {
        Some("Move Spd")
    } else if low.contains("increased attack speed") {
        Some("Atk Spd")
    } else if low.contains("increased cast speed") {
        Some("Cast Spd")
    } else if low.contains("increased spell damage") {
        Some("Spell Dmg")
    } else if low.contains("increased critical hit chance") {
        Some("Crit Chance")
    } else if low.contains("increased critical damage bonus") {
        Some("Crit Dmg")
    } else if low.contains("increased energy shield") {
        Some("% ES")
    } else if low.ends_with("maximum energy shield") {
        Some("Max ES")
    } else if low.contains("to stun threshold") {
        Some("Stun Thr")
    } else if low.contains("rarity of items found") {
        Some("Rarity")
    } else if low.contains("level of all melee skills") {
        Some("+Melee Lv")
    } else if low.contains("level of all fire skills") {
        Some("+Fire Lv")
    } else if low.contains("level of all cold skills") {
        Some("+Cold Lv")
    } else if low.contains("level of all lightning skills") {
        Some("+Light Lv")
    } else if low.contains("level of all minion skills") {
        Some("+Minion Lv")
    } else if low.contains("level of all spell skills") {
        Some("+Spell Lv")
    } else if low.contains("level of all skills") {
        Some("+All Skills")
    } else {
        None
    };
    if let Some(short) = exact_hit {
        return short.to_string();
    }

    let mut clean = stripped.to_string();
    for prefix in [
        "+#% total to ",
        "+#% total ",
        "+# total to ",
        "+# total ",
        "#% total to ",
        "#% total ",
        "# total to ",
        "# total ",
        "+#% to ",
        "+# to ",
        "#% to ",
        "# to ",
        "+#% ",
        "+# ",
        "#% ",
        "# ",
    ] {
        if clean.to_ascii_lowercase().starts_with(prefix) {
            clean = clean[prefix.len()..].trim().to_string();
            break;
        }
    }
    clean = clean
        .replace("Maximum ", "")
        .replace("maximum ", "")
        .replace("Resistance", "Res")
        .replace("resistance", "Res")
        .replace("Increased ", "Inc ")
        .replace("increased ", "Inc ")
        .replace("Reduced ", "Red ")
        .replace("reduced ", "Red ")
        .replace("Elemental", "Ele")
        .replace("elemental", "Ele")
        .replace("Physical", "Phys")
        .replace("physical", "Phys")
        .replace("Damage", "Dmg")
        .replace("damage", "Dmg")
        .replace("Energy Shield", "ES")
        .replace("energy shield", "ES")
        .replace("Movement Speed", "Move Spd")
        .replace("movement speed", "Move Spd")
        .replace("Critical", "Crit")
        .replace("critical", "Crit")
        .replace("Attributes", "Attr")
        .replace("attributes", "Attr");
    let clean = clean.trim();
    if clean.is_empty() {
        return "Stat".to_string();
    }
    let mut chars = clean.chars();
    let capitalized = match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => "Stat".to_string(),
    };
    truncate_chars(&capitalized, 16)
}

/// Resolve a quick PoE2 Market sort preset against `stat_index`, falling back to verified live
/// PoE2 Trade2 stat IDs so presets work immediately even before catalog warmup completes.
pub fn resolve_sort_preset(
    preset: MarketSortPreset,
    stat_index: &HashMap<String, String>,
) -> MarketSort {
    let find = |keys: &[&str], fallback: &str| -> String {
        for k in keys {
            if let Some(id) = stat_index.get(*k) {
                return id.clone();
            }
        }
        fallback.to_string()
    };

    match preset {
        MarketSortPreset::StrFireRes => {
            let str_id = find(
                &["pseudo:+# total to strength", "explicit:+# to strength"],
                "pseudo.pseudo_total_strength",
            );
            let fire_id = find(
                &[
                    "pseudo:+#% total to fire resistance",
                    "explicit:+#% to fire resistance",
                ],
                "pseudo.pseudo_total_fire_resistance",
            );
            MarketSort::WeightedCombo {
                entries: vec![
                    SortStatWeight {
                        stat_id: str_id,
                        label: "+# total to Strength".to_string(),
                        short_label: "Str".to_string(),
                        weight: 1.0,
                    },
                    SortStatWeight {
                        stat_id: fire_id,
                        label: "+#% total to Fire Resistance".to_string(),
                        short_label: "Fire Res".to_string(),
                        weight: 1.0,
                    },
                ],
            }
        }
        MarketSortPreset::LifeEleRes => {
            let life_id = find(
                &["pseudo:+# total maximum life", "explicit:+# to maximum life"],
                "pseudo.pseudo_total_life",
            );
            let ele_id = find(
                &[
                    "pseudo:+#% total elemental resistance",
                    "pseudo:+#% total to all elemental resistances",
                ],
                "pseudo.pseudo_total_elemental_resistance",
            );
            MarketSort::WeightedCombo {
                entries: vec![
                    SortStatWeight {
                        stat_id: life_id,
                        label: "+# total maximum Life".to_string(),
                        short_label: "Life".to_string(),
                        weight: 1.0,
                    },
                    SortStatWeight {
                        stat_id: ele_id,
                        label: "+#% total Elemental Resistance".to_string(),
                        short_label: "Ele Res".to_string(),
                        weight: 1.0,
                    },
                ],
            }
        }
        MarketSortPreset::TotalEleRes => {
            let ele_id = find(
                &[
                    "pseudo:+#% total elemental resistance",
                    "pseudo:+#% total to all elemental resistances",
                ],
                "pseudo.pseudo_total_elemental_resistance",
            );
            MarketSort::StatDesc {
                stat_id: ele_id,
                label: "+#% total Elemental Resistance".to_string(),
                short_label: "Ele Res".to_string(),
            }
        }
        MarketSortPreset::AllAttributes => {
            let attr_id = find(
                &[
                    "pseudo:+# total attributes",
                    "pseudo:+# total to all attributes",
                ],
                "pseudo.pseudo_total_attributes",
            );
            MarketSort::StatDesc {
                stat_id: attr_id,
                label: "+# total Attributes".to_string(),
                short_label: "All Attr".to_string(),
            }
        }
    }
}

/// Instant `<0.1ms` zero-HTTP client-side re-sorting across loaded listings, normalizing mixed
/// Chaos / Exalted / Divine currencies against live league rates before ranking.
pub fn resort_listings_instant(
    listings: &mut [TradeListing],
    sort: &MarketSort,
    active_custom_stats: &[MarketStatEntry],
    div_to_ex: f64,
    div_to_chaos: f64,
) {
    let ex_rate = div_to_ex.max(1.0);
    let c_rate = div_to_chaos.max(1.0);
    for l in listings.iter_mut() {
        l.stamp_league_rates(ex_rate, c_rate);
    }
    sort_market_listings_with_rates(listings, sort, active_custom_stats, ex_rate, c_rate);
}

/// Instant `<0.1ms` zero-HTTP re-sort on an existing `TradeSearchResult`.
#[allow(dead_code)]
pub fn resort_search_result_locally(
    result: &mut TradeSearchResult,
    sort: &MarketSort,
    active_custom_stats: &[MarketStatEntry],
    div_to_ex: f64,
    div_to_chaos: f64,
) {
    resort_listings_instant(
        &mut result.listings,
        sort,
        active_custom_stats,
        div_to_ex,
        div_to_chaos,
    );
}

/// Deterministically re-rank fetched Market listings locally (used on initial search completion,
/// `Load +10` pagination merges, and zero-API-call local value/weight toggles).
/// Automatically honors live league rates stamped onto fetched listings (falling back to `300 ex / 25 c`
/// per Divine only when constructed manually in offline tests without stamped rates).
#[allow(dead_code)]
pub fn sort_market_listings_locally(
    listings: &mut [TradeListing],
    sort: &MarketSort,
    active_custom_stats: &[MarketStatEntry],
) {
    let (ex_rate, c_rate) = listings
        .iter()
        .find(|l| l.stat_values.contains_key(META_DIV_TO_EX))
        .map(TradeListing::effective_league_rates)
        .unwrap_or((300.0, 25.0));
    for l in listings.iter_mut() {
        if l.price_amount > 0.0 && !l.price_currency.is_empty() && l.price_currency != "?" {
            l.price_div = listing_to_divines(l.price_amount, &l.price_currency, ex_rate, c_rate);
        }
    }
    sort_market_listings_with_rates(listings, sort, active_custom_stats, ex_rate, c_rate);
}

fn sort_market_listings_with_rates(
    listings: &mut [TradeListing],
    sort: &MarketSort,
    active_custom_stats: &[MarketStatEntry],
    div_to_ex: f64,
    div_to_chaos: f64,
) {
    let ex_price = |l: &TradeListing| -> f64 { l.normalized_exalt_price(div_to_ex, div_to_chaos) };
    let cmp_price_asc = |a: &TradeListing, b: &TradeListing| {
        ex_price(a)
            .partial_cmp(&ex_price(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    };
    let cmp_opt_f64_desc = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(va), Some(vb)) => vb.partial_cmp(&va).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    };
    let cmp_opt_f64_asc = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(va), Some(vb)) => va.partial_cmp(&vb).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    };

    match sort {
        MarketSort::PriceAsc => {
            listings.sort_by(cmp_price_asc);
        }
        MarketSort::PriceDesc => {
            listings.sort_by(|a, b| {
                ex_price(b)
                    .partial_cmp(&ex_price(a))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        MarketSort::Newest | MarketSort::NewestFirst => {
            listings.sort_by(|a, b| {
                match (a.indexed_epoch_s, b.indexed_epoch_s) {
                    (Some(ta), Some(tb)) => tb.cmp(&ta),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                }
                .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::DpsDesc => {
            listings.sort_by(|a, b| {
                let da = a.dps.or(a.pdps).or(a.edps);
                let db = b.dps.or(b.pdps).or(b.edps);
                cmp_opt_f64_desc(da, db).then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::PdpsDesc => {
            listings
                .sort_by(|a, b| cmp_opt_f64_desc(a.pdps, b.pdps).then_with(|| cmp_price_asc(a, b)));
        }
        MarketSort::EdpsDesc => {
            listings
                .sort_by(|a, b| cmp_opt_f64_desc(a.edps, b.edps).then_with(|| cmp_price_asc(a, b)));
        }
        MarketSort::ArmourDesc => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_desc(a.armour.map(f64::from), b.armour.map(f64::from))
                    .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::EvasionDesc => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_desc(a.evasion.map(f64::from), b.evasion.map(f64::from))
                    .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::EsDesc => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_desc(
                    a.energy_shield.map(f64::from),
                    b.energy_shield.map(f64::from),
                )
                .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::DefenseDesc => {
            listings.sort_by(|a, b| {
                let da = Some(a.combined_defense_score()).filter(|&v| v > 0.0);
                let db = Some(b.combined_defense_score()).filter(|&v| v > 0.0);
                cmp_opt_f64_desc(da, db).then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::IlvlDesc => {
            listings.sort_by(|a, b| b.item_level.cmp(&a.item_level).then_with(|| cmp_price_asc(a, b)));
        }
        MarketSort::StatDesc { stat_id, .. } => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_desc(a.stat_value(stat_id), b.stat_value(stat_id))
                    .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::StatAsc { stat_id, .. } => {
            listings.sort_by(|a, b| {
                cmp_opt_f64_asc(a.stat_value(stat_id), b.stat_value(stat_id))
                    .then_with(|| cmp_price_asc(a, b))
            });
        }
        MarketSort::WeightedCombo { entries } | MarketSort::ScoreDesc { entries } => {
            if entries.is_empty() {
                listings.sort_by(cmp_price_asc);
            } else {
                listings.sort_by(|a, b| {
                    let sa = a.eval_weighted_entries(entries).map(|(s, _, _)| s);
                    let sb = b.eval_weighted_entries(entries).map(|(s, _, _)| s);
                    cmp_opt_f64_desc(sa, sb).then_with(|| cmp_price_asc(a, b))
                });
            }
        }
        MarketSort::ComboValueDesc { entries } | MarketSort::BestValue { entries } => {
            listings.sort_by(|a, b| {
                // Prevent flagged whisper-only price-fixer bait from hijacking BestValue rank #1!
                let bait_a = a.is_price_outlier() && !a.instant_buyout;
                let bait_b = b.is_price_outlier() && !b.instant_buyout;
                if bait_a != bait_b {
                    return bait_a.cmp(&bait_b);
                }
                let pa = ex_price(a);
                let pb = ex_price(b);
                let va = if pa.is_finite() && pa > 0.0 {
                    a.eval_value_score(entries, active_custom_stats)
                        .filter(|(s, _, _)| *s > 0.0)
                        .map(|(s, _, _)| s / pa.max(0.05))
                } else {
                    None
                };
                let vb = if pb.is_finite() && pb > 0.0 {
                    b.eval_value_score(entries, active_custom_stats)
                        .filter(|(s, _, _)| *s > 0.0)
                        .map(|(s, _, _)| s / pb.max(0.05))
                } else {
                    None
                };
                cmp_opt_f64_desc(va, vb).then_with(|| cmp_price_asc(a, b))
            });
        }
    }
}

fn sanitize_weight(w: f64) -> f64 {
    if w.is_finite() && w > 0.0 {
        w
    } else {
        1.0
    }
}

fn resolve_short_label(short_label: &str, label: &str) -> String {
    let s = short_label.trim();
    if !s.is_empty() {
        s.to_string()
    } else {
        shorten_stat_label(label)
    }
}

fn compact_chip_word(short: &str) -> String {
    match short.trim() {
        "Fire Res" => "Fire".to_string(),
        "Cold Res" => "Cold".to_string(),
        "Light Res" => "Light".to_string(),
        "Chaos Res" => "Chaos".to_string(),
        other => other.to_string(),
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let take_n = max_chars.saturating_sub(1);
    let mut out: String = s.chars().take(take_n).collect();
    out.push('…');
    out
}

fn format_stat_num(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v.round())
    } else {
        format!("{v:.1}")
    }
}

fn format_weighted_val(v: f64, w: f64) -> String {
    let base = format_stat_num(v);
    let wc = sanitize_weight(w);
    if (wc - 1.0).abs() < 0.05 {
        base
    } else if (wc - wc.round()).abs() < 0.05 {
        format!("{base}×{:.0}", wc.round())
    } else {
        format!("{base}×{wc:.1}")
    }
}

fn format_value_per_div(v: f64) -> String {
    if v >= 10_000.0 {
        format!("{:.0}k/div", v / 1000.0)
    } else if v >= 1_000.0 {
        format!("{:.1}k/div", v / 1000.0)
    } else if v >= 100.0 || (v - v.round()).abs() < 0.05 {
        format!("{:.0}/div", v.round())
    } else {
        format!("{v:.1}/div")
    }
}

fn format_value_per_ex(v: f64) -> String {
    if v >= 1_000.0 {
        format!("{:.1}k/ex", v / 1000.0)
    } else if v >= 100.0 || (v >= 10.0 && (v - v.round()).abs() < 0.05) {
        format!("{:.0}/ex", v.round())
    } else if v >= 1.0 {
        format!("{v:.1}/ex")
    } else {
        format!("{v:.2}/ex")
    }
}

fn fallback_label_from_stat_id(stat_id: &str) -> String {
    match stat_id {
        "pseudo.pseudo_total_strength" => "Str".to_string(),
        "pseudo.pseudo_total_dexterity" => "Dex".to_string(),
        "pseudo.pseudo_total_intelligence" => "Int".to_string(),
        "pseudo.pseudo_total_all_attributes" | "pseudo.pseudo_total_attributes" => {
            "All Attr".to_string()
        }
        "pseudo.pseudo_total_fire_resistance" => "Fire Res".to_string(),
        "pseudo.pseudo_total_cold_resistance" => "Cold Res".to_string(),
        "pseudo.pseudo_total_lightning_resistance" => "Light Res".to_string(),
        "pseudo.pseudo_total_chaos_resistance" => "Chaos Res".to_string(),
        "pseudo.pseudo_total_elemental_resistance"
        | "pseudo.pseudo_total_all_elemental_resistances" => "Ele Res".to_string(),
        "pseudo.pseudo_total_life" => "Life".to_string(),
        "pseudo.pseudo_total_mana" => "Mana".to_string(),
        "pseudo.pseudo_increased_movement_speed" => "Move Spd".to_string(),
        _ => "Stat".to_string(),
    }
}

fn same_stat_id_set(a: &[SortStatWeight], b: &[SortStatWeight]) -> bool {
    let mut set_a: Vec<&str> = a
        .iter()
        .map(|e| e.stat_id.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let mut set_b: Vec<&str> = b
        .iter()
        .map(|e| e.stat_id.trim())
        .filter(|s| !s.is_empty())
        .collect();
    set_a.sort_unstable();
    set_a.dedup();
    set_b.sort_unstable();
    set_b.dedup();
    set_a == set_b
}

fn primary_combo_stat_id(entries: &[SortStatWeight]) -> Option<&str> {
    let mut best: Option<(&str, f64)> = None;
    for e in entries {
        let tid = e.stat_id.trim();
        if tid.is_empty() {
            continue;
        }
        let w = sanitize_weight(e.weight);
        if best.map(|(_, bw)| w > bw).unwrap_or(true) {
            best = Some((tid, w));
        }
    }
    best.map(|(id, _)| id)
}

fn stat_numeric_suffix(stat_id: &str) -> Option<&str> {
    let tail = stat_id.rsplit('.').next()?;
    if tail.starts_with("stat_") && tail.len() > 5 {
        Some(tail)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MarketStatusFilter {
    /// Official PoE2 Trade2 default (`"available"`): Instant Buyout + Online In-Person sellers.
    #[default]
    Available,
    InstantBuyout,
    OnlineLeague,
    Online,
    Any,
}

impl MarketStatusFilter {
    pub const ALL: [Self; 5] = [
        Self::Available,
        Self::InstantBuyout,
        Self::OnlineLeague,
        Self::Online,
        Self::Any,
    ];

    pub fn trade2_option(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::InstantBuyout => "securable",
            Self::OnlineLeague => "onlineleague",
            Self::Online => "online",
            Self::Any => "any",
        }
    }

    pub fn from_trade2_option(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "available" => Some(Self::Available),
            "securable" => Some(Self::InstantBuyout),
            "onlineleague" => Some(Self::OnlineLeague),
            "online" => Some(Self::Online),
            "any" => Some(Self::Any),
            _ => None,
        }
    }

    pub fn official_label(self) -> &'static str {
        match self {
            Self::Available => "Instant Buyout and In Person",
            Self::InstantBuyout => "Instant Buyout",
            Self::OnlineLeague => "In Person (Online in League)",
            Self::Online => "In Person (Online)",
            Self::Any => "Any",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Available => "Merchant tabs + online in-person sellers",
            Self::InstantBuyout => "Merchant tabs only (buy anytime, even offline)",
            Self::OnlineLeague => "Whisper sellers online in this league",
            Self::Online => "Whisper sellers online in any league",
            Self::Any => "All listings, including offline sellers",
        }
    }

    pub fn button_label(self) -> &'static str {
        match self {
            Self::Available => "Buyout + In Person ▾",
            Self::InstantBuyout => "Instant Buyout ▾",
            Self::OnlineLeague => "Online in League ▾",
            Self::Online => "In Person (Online) ▾",
            Self::Any => "Any Status ▾",
        }
    }

    pub fn compact_button_label(self) -> &'static str {
        match self {
            Self::Available => "Buyout + Online ▾",
            Self::InstantBuyout => "Instant Buyout ▾",
            Self::OnlineLeague => "In League ▾",
            Self::Online => "In Person ▾",
            Self::Any => "Any Status ▾",
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Buyout + In Person",
            Self::InstantBuyout => "Instant Buyout",
            Self::OnlineLeague => "Online in League",
            Self::Online => "In Person (Online)",
            Self::Any => "Any Status",
        }
    }

    #[allow(dead_code)]
    pub fn cycle(self) -> Self {
        match self {
            Self::Available => Self::InstantBuyout,
            Self::InstantBuyout => Self::OnlineLeague,
            Self::OnlineLeague => Self::Online,
            Self::Online => Self::Any,
            Self::Any => Self::Available,
        }
    }
}

/// Listing freshness filter (`trade_filters.filters.indexed.option`) — eliminates stale AFK listings!
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListedAgeFilter {
    #[default]
    Any,
    UpTo1Hour,
    UpTo1Day,
    UpTo3Days,
    UpTo7Days,
}

impl ListedAgeFilter {
    #[allow(dead_code)]
    pub const ALL: [Self; 5] = [
        Self::Any,
        Self::UpTo1Hour,
        Self::UpTo1Day,
        Self::UpTo3Days,
        Self::UpTo7Days,
    ];

    pub fn trade2_option(self) -> Option<&'static str> {
        match self {
            Self::Any => None,
            Self::UpTo1Hour => Some("1hour"),
            Self::UpTo1Day => Some("1day"),
            Self::UpTo3Days => Some("3days"),
            Self::UpTo7Days => Some("1week"),
        }
    }

    #[allow(dead_code)]
    pub fn id(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::UpTo1Hour => "1h",
            Self::UpTo1Day => "1d",
            Self::UpTo3Days => "3d",
            Self::UpTo7Days => "7d",
        }
    }

    #[allow(dead_code)]
    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "any" | "" => Some(Self::Any),
            "1h" | "1hr" | "1hour" => Some(Self::UpTo1Hour),
            "1d" | "24h" | "1day" => Some(Self::UpTo1Day),
            "3d" | "3days" => Some(Self::UpTo3Days),
            "7d" | "1w" | "1week" => Some(Self::UpTo7Days),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Age: Any",
            Self::UpTo1Hour => "≤ 1h",
            Self::UpTo1Day => "≤ 1d",
            Self::UpTo3Days => "≤ 3d",
            Self::UpTo7Days => "≤ 7d",
        }
    }

    #[allow(dead_code)]
    pub fn cycle(self) -> Self {
        match self {
            Self::Any => Self::UpTo1Hour,
            Self::UpTo1Hour => Self::UpTo1Day,
            Self::UpTo1Day => Self::UpTo3Days,
            Self::UpTo3Days => Self::UpTo7Days,
            Self::UpTo7Days => Self::Any,
        }
    }
}

/// Official PoE2 Trade2 stat filter group modes (`and`, `not`, `count`, `weight`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatGroupMode {
    And,
    Not,
    Count,
    Weight,
}

impl StatGroupMode {
    pub fn trade2_type(self) -> &'static str {
        match self {
            Self::And => "and",
            Self::Not => "not",
            Self::Count => "count",
            Self::Weight => "weight",
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::And => "AND (All Required)",
            Self::Not => "NOT (Exclude Mods)",
            Self::Count => "COUNT (Min N of M)",
            Self::Weight => "WEIGHT (Weighted Sum)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeightedStatFilter {
    pub trade_stat_id: String,
    pub label: String,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
    pub weight: Option<f64>,
    pub enabled: bool,
}

impl WeightedStatFilter {
    pub fn new(trade_stat_id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            trade_stat_id: trade_stat_id.into(),
            label: label.into(),
            min_value: None,
            max_value: None,
            weight: None,
            enabled: true,
        }
    }

    #[allow(dead_code)]
    pub fn with_min(mut self, min: f64) -> Self {
        self.min_value = Some(min);
        self
    }

    #[allow(dead_code)]
    pub fn with_max(mut self, max: f64) -> Self {
        self.max_value = Some(max);
        self
    }

    pub fn with_weight(mut self, weight: f64) -> Self {
        self.weight = Some(sanitize_weight(weight));
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeStatGroup {
    pub mode: StatGroupMode,
    pub label: String,
    pub min_threshold: Option<f64>,
    pub max_threshold: Option<f64>,
    pub filters: Vec<WeightedStatFilter>,
    pub enabled: bool,
}

impl TradeStatGroup {
    #[allow(dead_code)]
    pub fn and(label: impl Into<String>, filters: Vec<WeightedStatFilter>) -> Self {
        Self {
            mode: StatGroupMode::And,
            label: label.into(),
            min_threshold: None,
            max_threshold: None,
            filters,
            enabled: true,
        }
    }

    #[allow(dead_code)]
    pub fn not(label: impl Into<String>, filters: Vec<WeightedStatFilter>) -> Self {
        Self {
            mode: StatGroupMode::Not,
            label: label.into(),
            min_threshold: None,
            max_threshold: None,
            filters,
            enabled: true,
        }
    }

    pub fn count(
        label: impl Into<String>,
        min_count: usize,
        filters: Vec<WeightedStatFilter>,
    ) -> Self {
        Self {
            mode: StatGroupMode::Count,
            label: label.into(),
            min_threshold: Some(min_count.max(1) as f64),
            max_threshold: None,
            filters,
            enabled: true,
        }
    }

    pub fn weight(
        label: impl Into<String>,
        min_sum: Option<f64>,
        filters: Vec<WeightedStatFilter>,
    ) -> Self {
        Self {
            mode: StatGroupMode::Weight,
            label: label.into(),
            min_threshold: min_sum,
            max_threshold: None,
            filters,
            enabled: true,
        }
    }

    #[allow(dead_code)]
    pub fn with_max_threshold(mut self, max_val: f64) -> Self {
        self.max_threshold = Some(max_val);
        self
    }

    /// Evaluate whether a fetched `TradeListing` locally satisfies this stat group
    /// (used to enforce exact `WEIGHT` thresholds on anonymous-safe `COUNT`-lowered searches).
    pub fn matches_listing(&self, listing: &TradeListing) -> bool {
        if !self.enabled {
            return true;
        }
        let active: Vec<&WeightedStatFilter> = self
            .filters
            .iter()
            .filter(|f| f.enabled && !f.trade_stat_id.trim().is_empty())
            .collect();
        if active.is_empty() {
            return true;
        }
        let filter_matches = |f: &WeightedStatFilter| -> Option<f64> {
            let v = listing.stat_value(&f.trade_stat_id)?;
            if let Some(mn) = f.min_value {
                if v + 1e-6 < mn {
                    return None;
                }
            }
            if let Some(mx) = f.max_value {
                if v - 1e-6 > mx {
                    return None;
                }
            }
            Some(v)
        };
        match self.mode {
            StatGroupMode::And => active.iter().all(|f| filter_matches(f).is_some()),
            StatGroupMode::Not => active.iter().all(|f| filter_matches(f).is_none()),
            StatGroupMode::Count => {
                let hits = active.iter().filter(|f| filter_matches(f).is_some()).count() as f64;
                if let Some(mn) = self.min_threshold {
                    if hits + 1e-6 < mn {
                        return false;
                    }
                }
                if let Some(mx) = self.max_threshold {
                    if hits - 1e-6 > mx {
                        return false;
                    }
                }
                true
            }
            StatGroupMode::Weight => {
                let mut sum = 0.0;
                let mut any_present = false;
                for f in &active {
                    if let Some(v) = filter_matches(f) {
                        any_present = true;
                        sum += v * sanitize_weight(f.weight.unwrap_or(1.0));
                    }
                }
                if !any_present {
                    return false;
                }
                if let Some(mn) = self.min_threshold {
                    if sum + 1e-6 < mn {
                        return false;
                    }
                }
                if let Some(mx) = self.max_threshold {
                    if sum - 1e-6 > mx {
                        return false;
                    }
                }
                true
            }
        }
    }
}

/// Arbitrary modifier filter chosen from all ~4,053 official Path of Exile 2 Trade2 stats!
#[derive(Debug, Clone)]
pub struct MarketStatEntry {
    pub trade_stat_id: String,
    pub group: String,
    pub label: String,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct MarketQuickStat {
    pub key: &'static str,
    pub label: &'static str,
    pub sid: StatId,
    pub needle: &'static str,
    pub step: f64,
    pub min_value: f64,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct MarketSearchQuery {
    pub league: String,
    pub core_currency: String,
    pub divine_to_exalted: f64,
    pub divine_to_chaos: f64,
    pub name_query: String,
    pub category: MarketCategory,
    pub rarity: MarketRarityFilter,
    /// Optional max budget `(amount, "exalted" | "divine" | "chaos" | "regal")`
    pub max_price: Option<(f64, String)>,
    pub min_price: Option<f64>,
    pub max_price_currency: String,
    /// Weapon Total DPS filter (`equipment_filters.filters.dps.min`).
    pub min_dps: Option<f64>,
    pub min_total_dps: Option<f64>,
    pub min_pdps: Option<f64>,
    pub min_edps: Option<f64>,
    pub min_aps: Option<f64>,
    pub min_crit: Option<f64>,
    /// Armour / Defence / Spirit filters (`equipment_filters.filters`).
    pub min_armour: Option<u32>,
    pub min_evasion: Option<u32>,
    pub min_es: Option<u32>,
    pub min_block: Option<u32>,
    pub min_spirit: Option<u32>,
    pub min_ilvl: Option<u32>,
    pub max_ilvl: Option<u32>,
    pub min_quality: Option<u32>,
    pub min_sockets: Option<u32>,
    pub min_rune_sockets: Option<u32>,
    pub min_open_prefixes: Option<u32>,
    pub min_open_suffixes: Option<u32>,
    /// Equippability / Character Requirement caps (`req_filters.filters`).
    pub max_req_level: Option<u32>,
    pub max_str: Option<u32>,
    pub max_dex: Option<u32>,
    pub max_int: Option<u32>,
    pub use_my_level: bool,
    pub player_level: Option<u32>,
    pub corrupted: CorruptedFilter,
    pub listed_age: ListedAgeFilter,
    pub collapse_by_account: bool,
    pub status: MarketStatusFilter,
    pub sort: MarketSort,
    pub stats: Vec<MarketQuickStat>,
    pub custom_stats: Vec<MarketStatEntry>,
    /// Explicit `NOT` stat exclusions so bricking modifiers are filtered out cleanly.
    pub excluded_stats: Vec<MarketStatEntry>,
    /// Multi-mode `AND` / `COUNT` / `WEIGHT` / `NOT` stat filter groups.
    pub stat_groups: Vec<TradeStatGroup>,
}

impl MarketSearchQuery {
    pub fn default_for(league: String, core_currency: String, player_level: Option<u32>) -> Self {
        Self {
            league,
            core_currency,
            divine_to_exalted: 300.0,
            divine_to_chaos: 25.0,
            name_query: String::new(),
            category: MarketCategory::Any,
            rarity: MarketRarityFilter::Any,
            max_price: None,
            min_price: None,
            max_price_currency: "any".to_string(),
            min_dps: None,
            min_total_dps: None,
            min_pdps: None,
            min_edps: None,
            min_aps: None,
            min_crit: None,
            min_armour: None,
            min_evasion: None,
            min_es: None,
            min_block: None,
            min_spirit: None,
            min_ilvl: None,
            max_ilvl: None,
            min_quality: None,
            min_sockets: None,
            min_rune_sockets: None,
            min_open_prefixes: None,
            min_open_suffixes: None,
            max_req_level: None,
            max_str: None,
            max_dex: None,
            max_int: None,
            use_my_level: false,
            player_level,
            corrupted: CorruptedFilter::Any,
            listed_age: ListedAgeFilter::Any,
            collapse_by_account: true,
            status: MarketStatusFilter::Available,
            sort: MarketSort::PriceAsc,
            stats: default_market_quick_stats(),
            custom_stats: Vec::new(),
            excluded_stats: Vec::new(),
            stat_groups: Vec::new(),
        }
    }

    pub fn reset_filters(&mut self) {
        self.name_query.clear();
        self.category = MarketCategory::Any;
        self.rarity = MarketRarityFilter::Any;
        self.max_price = None;
        self.min_price = None;
        self.max_price_currency = "any".to_string();
        self.min_dps = None;
        self.min_total_dps = None;
        self.min_pdps = None;
        self.min_edps = None;
        self.min_aps = None;
        self.min_crit = None;
        self.min_armour = None;
        self.min_evasion = None;
        self.min_es = None;
        self.min_block = None;
        self.min_spirit = None;
        self.min_ilvl = None;
        self.max_ilvl = None;
        self.min_quality = None;
        self.min_sockets = None;
        self.min_rune_sockets = None;
        self.min_open_prefixes = None;
        self.min_open_suffixes = None;
        self.max_req_level = None;
        self.max_str = None;
        self.max_dex = None;
        self.max_int = None;
        self.use_my_level = false;
        self.corrupted = CorruptedFilter::Any;
        self.listed_age = ListedAgeFilter::Any;
        self.collapse_by_account = true;
        self.status = MarketStatusFilter::Available;
        self.sort = MarketSort::PriceAsc;
        self.custom_stats.clear();
        self.excluded_stats.clear();
        self.stat_groups.clear();
        for s in &mut self.stats {
            s.enabled = false;
        }
    }

    pub fn effective_min_total_dps(&self) -> Option<f64> {
        self.min_total_dps
            .filter(|&v| v > 0.0)
            .or_else(|| self.min_dps.filter(|&v| v > 0.0))
    }

    pub fn effective_min_rune_sockets(&self) -> Option<u32> {
        self.min_rune_sockets
            .filter(|&v| v > 0)
            .or_else(|| self.min_sockets.filter(|&v| v > 0))
    }

    /// Set character level and attribute requirement caps in one call so un-equippable gear is never shown.
    #[allow(dead_code)]
    pub fn set_character_equippable_caps(
        &mut self,
        max_level: Option<u32>,
        max_str: Option<u32>,
        max_dex: Option<u32>,
        max_int: Option<u32>,
    ) {
        self.use_my_level = false;
        self.max_req_level = max_level.filter(|&v| v > 0);
        self.max_str = max_str.filter(|&v| v > 0);
        self.max_dex = max_dex.filter(|&v| v > 0);
        self.max_int = max_int.filter(|&v| v > 0);
    }

    /// Add a `NOT` stat exclusion filter so bricking modifiers are excluded on Trade2.
    #[allow(dead_code)]
    pub fn add_not_stat(
        &mut self,
        trade_stat_id: impl Into<String>,
        label: impl Into<String>,
        min_value: Option<f64>,
        max_value: Option<f64>,
    ) {
        let id = trade_stat_id.into();
        if let Some(existing) = self
            .excluded_stats
            .iter_mut()
            .find(|e| e.trade_stat_id == id)
        {
            existing.enabled = true;
            existing.min_value = min_value;
            existing.max_value = max_value;
            return;
        }
        let group = match id.split('.').next().unwrap_or("explicit") {
            "pseudo" => "PSEUDO",
            "implicit" => "IMPLICIT",
            _ => "EXPLICIT",
        }
        .to_string();
        self.excluded_stats.push(MarketStatEntry {
            trade_stat_id: id,
            group,
            label: label.into(),
            min_value,
            max_value,
            enabled: true,
        });
    }

    /// Add a `COUNT` (`min N of M stats`) group directly to this Market query.
    #[allow(dead_code)]
    pub fn add_count_group(
        &mut self,
        label: impl Into<String>,
        min_count: usize,
        filters: Vec<WeightedStatFilter>,
    ) {
        self.stat_groups
            .push(TradeStatGroup::count(label, min_count, filters));
    }

    /// Add a `WEIGHT` (`weighted sum >= min_sum`) group directly to this Market query.
    #[allow(dead_code)]
    pub fn add_weight_group(
        &mut self,
        label: impl Into<String>,
        min_sum: Option<f64>,
        filters: Vec<WeightedStatFilter>,
    ) {
        self.stat_groups
            .push(TradeStatGroup::weight(label, min_sum, filters));
    }

    /// Apply a 1-click PoE2 `SmartStatPreset` (adds the weighted stat group AND sets `BestValue`
    /// or `ScoreDesc` sort in one click!).
    #[allow(dead_code)]
    pub fn apply_smart_stat_preset(
        &mut self,
        preset: SmartStatPreset,
        stat_index: &HashMap<String, String>,
        min_threshold: Option<f64>,
        sort_by_best_value: bool,
    ) {
        if preset == SmartStatPreset::MoveSpeedResBoots && self.category == MarketCategory::Any {
            self.category = MarketCategory::Boots;
        }
        let group = preset.build_weight_group(stat_index, min_threshold);
        self.stat_groups
            .retain(|g| !(g.mode == StatGroupMode::Weight && g.label == group.label));
        self.stat_groups.push(group);
        self.sort = if sort_by_best_value {
            preset.to_best_value_sort(stat_index)
        } else {
            preset.to_score_sort(stat_index)
        };
    }

    /// Parse power-user shorthand syntax (e.g. `belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65`)
    /// into structured filters on `self` and store leftover item/base text in `self.name_query`.
    #[allow(dead_code)]
    pub fn apply_shorthand_query(
        &mut self,
        raw_input: &str,
        stat_index: &HashMap<String, String>,
        catalog: Option<&ItemCatalog>,
    ) -> ParsedShorthandQuery {
        let parsed = parse_market_shorthand(raw_input, stat_index, catalog);
        parsed.apply_to(self);
        parsed
    }

    pub fn cycle_budget_currency(&mut self) {
        self.max_price_currency = match self.max_price_currency.as_str() {
            "any" | "" => "divine".to_string(),
            "divine" => "exalted".to_string(),
            "exalted" => "chaos".to_string(),
            "chaos" => "regal".to_string(),
            _ => "any".to_string(),
        };
        if let Some((amt, _)) = self.max_price {
            self.max_price = Some((amt, self.max_price_currency.clone()));
        }
    }

    pub fn short_budget_currency(&self) -> &'static str {
        match self.max_price_currency.as_str() {
            "divine" => "div",
            "exalted" => "ex",
            "chaos" => "chaos",
            "regal" => "regal",
            _ => "Any",
        }
    }

    /// Count active advanced filters (equipment minimums, level/ilvl, sockets, corrupted, or stat filters).
    pub fn advanced_filter_count(&self) -> usize {
        let mut n = 0usize;
        if self.effective_min_total_dps().is_some() {
            n += 1;
        }
        if self.min_pdps.is_some_and(|v| v > 0.0) {
            n += 1;
        }
        if self.min_edps.is_some_and(|v| v > 0.0) {
            n += 1;
        }
        if self.min_aps.is_some_and(|v| v > 0.0) {
            n += 1;
        }
        if self.min_crit.is_some_and(|v| v > 0.0) {
            n += 1;
        }
        if self.min_armour.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_evasion.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_es.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_block.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_spirit.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_ilvl.is_some_and(|v| v > 0) || self.max_ilvl.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_quality.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.effective_min_rune_sockets().is_some() {
            n += 1;
        }
        if self.min_open_prefixes.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.min_open_suffixes.is_some_and(|v| v > 0) {
            n += 1;
        }
        if self.effective_max_req_level().is_some() {
            n += 1;
        }
        if self.max_str.is_some_and(|v| v > 0)
            || self.max_dex.is_some_and(|v| v > 0)
            || self.max_int.is_some_and(|v| v > 0)
        {
            n += 1;
        }
        if self.corrupted != CorruptedFilter::Any {
            n += 1;
        }
        if self.listed_age != ListedAgeFilter::Any {
            n += 1;
        }
        n += self.custom_stats.iter().filter(|s| s.enabled).count();
        n += self.excluded_stats.iter().filter(|s| s.enabled).count();
        n += self.stat_groups.iter().filter(|g| g.enabled).count();
        n += self.stats.iter().filter(|s| s.enabled).count();
        n
    }

    pub fn summary_title(&self) -> String {
        let mut parts = Vec::new();
        if !self.name_query.trim().is_empty() {
            parts.push(self.name_query.trim().to_string());
        } else if self.category != MarketCategory::Any {
            parts.push(self.category.label().to_string());
        } else {
            parts.push("All Items".to_string());
        }
        if self.rarity != MarketRarityFilter::Any {
            parts.push(self.rarity.label().to_string());
        }
        if let Some((a, ref c)) = self.max_price {
            match c.as_str() {
                "divine" => parts.push(format!("≤{a:.0} div")),
                "exalted" => parts.push(format!("≤{a:.0} ex")),
                "chaos" => parts.push(format!("≤{a:.0} c")),
                "regal" => parts.push(format!("≤{a:.0} regal")),
                _ => parts.push(format!("≤{a:.0}")),
            }
        } else {
            match self.max_price_currency.as_str() {
                "divine" => parts.push("div only".to_string()),
                "exalted" => parts.push("ex only".to_string()),
                "chaos" => parts.push("chaos only".to_string()),
                "regal" => parts.push("regal only".to_string()),
                _ => {}
            }
        }
        if let Some(lv) = self.effective_max_req_level() {
            parts.push(format!("Lv≤{lv}"));
        }
        if self.listed_age != ListedAgeFilter::Any {
            parts.push(self.listed_age.label().to_string());
        }
        let stat_cnt = self.custom_stats.iter().filter(|s| s.enabled).count()
            + self.excluded_stats.iter().filter(|s| s.enabled).count()
            + self.stat_groups.iter().filter(|g| g.enabled).count()
            + self.stats.iter().filter(|s| s.enabled).count();
        if stat_cnt > 0 {
            parts.push(format!("{stat_cnt} mod{}", if stat_cnt == 1 { "" } else { "s" }));
        }
        parts.join(" · ")
    }

    pub fn effective_max_req_level(&self) -> Option<u32> {
        if self.use_my_level {
            self.player_level.filter(|&l| l > 0)
        } else {
            self.max_req_level.filter(|&l| l > 0)
        }
    }

    /// Populate this Market search from an active Price Check item and its currently enabled filters.
    /// Returns the text to place in the Market search bar (`name_query`).
    pub fn apply_from_price_check(
        &mut self,
        pc: &PriceCheckState,
        stat_index: &HashMap<String, String>,
    ) -> String {
        self.reset_filters();

        if !pc.league.trim().is_empty() {
            self.league = pc.league.clone();
        }
        if !pc.core_currency.trim().is_empty() {
            self.core_currency = pc.core_currency.clone();
        }
        self.divine_to_exalted = pc.divine_to_exalted;
        self.divine_to_chaos = pc.divine_to_chaos;
        self.corrupted = pc.corrupted_filter;
        self.max_price_currency = pc.price_currency.clone();
        self.status = pc.status;

        if pc.filter_ilvl {
            self.min_ilvl = pc.min_ilvl.filter(|&v| v > 0);
        }
        if pc.filter_sockets {
            self.min_sockets = pc.min_sockets.filter(|&v| v > 0);
        }
        if pc.filter_dps {
            self.min_dps = pc.min_dps.filter(|&v| v > 0.0);
        }

        let mut used_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        for f in pc.stat_filters.iter().filter(|f| f.enabled) {
            if self.custom_stats.len() >= 8 {
                break;
            }
            let Some(ref tid) = f.trade_stat_id else {
                continue;
            };
            if !used_ids.insert(tid.clone()) {
                continue;
            }
            let group = match tid.split('.').next().unwrap_or("explicit") {
                "pseudo" => "PSEUDO",
                "implicit" => "IMPLICIT",
                _ => "EXPLICIT",
            }
            .to_string();

            let label = stat_index
                .iter()
                .find(|(_, v)| v.as_str() == tid.as_str())
                .and_then(|(k, _)| k.split_once(':').map(|(_, body)| prettify_stat_label(body)))
                .unwrap_or_else(|| {
                    if f.is_custom {
                        f.label.clone()
                    } else {
                        f.label
                            .split_once(": ")
                            .map(|(head, _)| head.trim().to_string())
                            .unwrap_or_else(|| f.label.clone())
                    }
                });

            self.custom_stats.push(MarketStatEntry {
                trade_stat_id: tid.clone(),
                group,
                label,
                min_value: f.min_value,
                max_value: f.max_value,
                enabled: true,
            });
        }

        let primary_name = pc
            .item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&pc.item.name)
            .trim()
            .to_string();
        let base_type = pc
            .item
            .base_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let is_unique = pc.item.rarity.eq_ignore_ascii_case("unique");
        if is_unique {
            self.rarity = MarketRarityFilter::Unique;
            self.name_query = primary_name;
        } else if matches!(pc.item.category, ItemCategory::Currency | ItemCategory::SkillGem) {
            self.name_query = primary_name;
        } else if pc.item.category == ItemCategory::Waystone {
            self.category = MarketCategory::Waystone;
            if let Some(bt) = base_type {
                self.name_query = bt;
            } else if !pc.item.rarity.eq_ignore_ascii_case("rare") {
                self.name_query = primary_name;
            }
        } else {
            let is_non_shield_offhand = pc.item.slot == "Shield / Offhand"
                && (pc.item.item_class.as_deref().is_some_and(|c| {
                    let lc = c.to_ascii_lowercase();
                    lc.contains("focus") || lc.contains("foci") || lc.contains("quiver")
                }) || base_type.as_deref().is_some_and(|b| {
                    let lb = b.to_ascii_lowercase();
                    lb.contains("focus") || lb.contains("quiver")
                }));
            let mapped_cat = if is_non_shield_offhand {
                MarketCategory::Any
            } else {
                item_to_trade2_category(&pc.item)
                    .map(MarketCategory::from_id)
                    .unwrap_or(MarketCategory::Any)
            };
            self.category = mapped_cat;

            let has_mod_or_stat_filters =
                !self.custom_stats.is_empty() || self.min_dps.is_some();

            if mapped_cat == MarketCategory::Any || !has_mod_or_stat_filters {
                if let Some(bt) = base_type {
                    self.name_query = bt;
                } else if !pc.item.rarity.eq_ignore_ascii_case("rare") {
                    self.name_query = primary_name;
                }
            }
            if has_mod_or_stat_filters {
                self.rarity = MarketRarityFilter::NonUnique;
            }
        }

        self.name_query.clone()
    }
}

/// Structured output from `parse_market_shorthand` (`belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedShorthandQuery {
    pub leftover_text: String,
    pub category: Option<MarketCategory>,
    pub rarity: Option<MarketRarityFilter>,
    pub max_price: Option<(f64, String)>,
    pub min_price: Option<f64>,
    pub min_ilvl: Option<u32>,
    pub max_ilvl: Option<u32>,
    pub min_quality: Option<u32>,
    pub max_req_level: Option<u32>,
    pub max_str: Option<u32>,
    pub max_dex: Option<u32>,
    pub max_int: Option<u32>,
    pub min_total_dps: Option<f64>,
    pub min_pdps: Option<f64>,
    pub min_edps: Option<f64>,
    pub min_aps: Option<f64>,
    pub min_crit: Option<f64>,
    pub min_armour: Option<u32>,
    pub min_evasion: Option<u32>,
    pub min_es: Option<u32>,
    pub min_block: Option<u32>,
    pub min_spirit: Option<u32>,
    pub min_rune_sockets: Option<u32>,
    pub min_open_prefixes: Option<u32>,
    pub min_open_suffixes: Option<u32>,
    pub corrupted: Option<CorruptedFilter>,
    pub listed_age: Option<ListedAgeFilter>,
    pub status: Option<MarketStatusFilter>,
    pub collapse_by_account: Option<bool>,
    pub stat_filters: Vec<ParsedShorthandStatFilter>,
    pub excluded_stats: Vec<ParsedShorthandExcludedStat>,
}

/// `(stat_id, label, short_label, min, max)` parsed from shorthand search syntax.
pub type ParsedShorthandStatFilter = (String, String, String, Option<f64>, Option<f64>);

/// `(stat_id, label, min, max)` parsed from `!excluded` shorthand syntax.
pub type ParsedShorthandExcludedStat = (String, String, Option<f64>, Option<f64>);

impl ParsedShorthandQuery {
    pub fn apply_to(&self, q: &mut MarketSearchQuery) {
        q.name_query = self.leftover_text.clone();
        if let Some(cat) = self.category {
            q.category = cat;
        }
        if let Some(rar) = self.rarity {
            q.rarity = rar;
        }
        if let Some((amt, ref cur)) = self.max_price {
            if amt > 0.0 {
                q.max_price = Some((amt, cur.clone()));
            }
            q.max_price_currency = cur.clone();
        }
        if let Some(min_p) = self.min_price {
            q.min_price = Some(min_p);
        }
        if let Some(v) = self.min_ilvl {
            q.min_ilvl = Some(v);
        }
        if let Some(v) = self.max_ilvl {
            q.max_ilvl = Some(v);
        }
        if let Some(v) = self.min_quality {
            q.min_quality = Some(v);
        }
        if let Some(v) = self.max_req_level {
            q.use_my_level = false;
            q.max_req_level = Some(v);
        }
        if let Some(v) = self.max_str {
            q.max_str = Some(v);
        }
        if let Some(v) = self.max_dex {
            q.max_dex = Some(v);
        }
        if let Some(v) = self.max_int {
            q.max_int = Some(v);
        }
        if let Some(v) = self.min_total_dps {
            q.min_dps = Some(v);
            q.min_total_dps = Some(v);
        }
        if let Some(v) = self.min_pdps {
            q.min_pdps = Some(v);
        }
        if let Some(v) = self.min_edps {
            q.min_edps = Some(v);
        }
        if let Some(v) = self.min_aps {
            q.min_aps = Some(v);
        }
        if let Some(v) = self.min_crit {
            q.min_crit = Some(v);
        }
        if let Some(v) = self.min_armour {
            q.min_armour = Some(v);
        }
        if let Some(v) = self.min_evasion {
            q.min_evasion = Some(v);
        }
        if let Some(v) = self.min_es {
            q.min_es = Some(v);
        }
        if let Some(v) = self.min_block {
            q.min_block = Some(v);
        }
        if let Some(v) = self.min_spirit {
            q.min_spirit = Some(v);
        }
        if let Some(v) = self.min_rune_sockets {
            q.min_sockets = Some(v);
            q.min_rune_sockets = Some(v);
        }
        if let Some(v) = self.min_open_prefixes {
            q.min_open_prefixes = Some(v);
        }
        if let Some(v) = self.min_open_suffixes {
            q.min_open_suffixes = Some(v);
        }
        if let Some(c) = self.corrupted {
            q.corrupted = c;
        }
        if let Some(age) = self.listed_age {
            q.listed_age = age;
        }
        if let Some(st) = self.status {
            q.status = st;
        }
        if let Some(col) = self.collapse_by_account {
            q.collapse_by_account = col;
        }
        for (id, group, label, min_v, max_v) in &self.stat_filters {
            if let Some(existing) = q
                .custom_stats
                .iter_mut()
                .find(|s| s.trade_stat_id == *id)
            {
                existing.enabled = true;
                if min_v.is_some() {
                    existing.min_value = *min_v;
                }
                if max_v.is_some() {
                    existing.max_value = *max_v;
                }
            } else {
                q.custom_stats.push(MarketStatEntry {
                    trade_stat_id: id.clone(),
                    group: group.clone(),
                    label: label.clone(),
                    min_value: *min_v,
                    max_value: *max_v,
                    enabled: true,
                });
            }
        }
        for (id, label, min_v, max_v) in &self.excluded_stats {
            q.add_not_stat(id.clone(), label.clone(), *min_v, *max_v);
        }
    }
}

fn parse_shorthand_currency_suffix(raw: &str) -> Option<(f64, String)> {
    let s = raw.trim().trim_end_matches('+');
    let split_idx = s.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    if split_idx == 0 {
        return None;
    }
    let num: f64 = s[..split_idx].parse().ok()?;
    if !num.is_finite() || num <= 0.0 {
        return None;
    }
    let cur = match s[split_idx..].trim().to_ascii_lowercase().as_str() {
        "ex" | "exa" | "exalt" | "exalts" | "exalted" => "exalted",
        "div" | "divs" | "divine" | "divines" | "d" => "divine",
        "c" | "chaos" => "chaos",
        "regal" | "regals" => "regal",
        _ => return None,
    };
    Some((num, cur.to_string()))
}

fn resolve_shorthand_stat_alias(
    alias: &str,
    stat_index: &HashMap<String, String>,
    category_hint: Option<MarketCategory>,
) -> Option<(String, String, String)> {
    let find = |keys: &[&str], fallback: &str| -> String {
        for k in keys {
            if let Some(id) = stat_index.get(*k) {
                return id.clone();
            }
        }
        fallback.to_string()
    };
    let is_weapon_cat = category_hint.is_some_and(MarketCategory::is_weapon);
    let low = alias.trim().to_ascii_lowercase();
    let hit: (&str, String, &str) = match low.as_str() {
        "life" | "hp" | "maxlife" => (
            "PSEUDO",
            find(
                &["pseudo:+# total maximum life", "explicit:# to maximum life"],
                "pseudo.pseudo_total_life",
            ),
            "+# total maximum Life",
        ),
        "res" | "eleres" | "ele_res" => (
            "PSEUDO",
            find(
                &[
                    "pseudo:+#% total elemental resistance",
                    "pseudo:+#% total to all elemental resistances",
                ],
                "pseudo.pseudo_total_elemental_resistance",
            ),
            "+#% total Elemental Resistance",
        ),
        "allres" | "totalres" => (
            "PSEUDO",
            find(
                &["pseudo:+#% total resistance"],
                "pseudo.pseudo_total_resistance",
            ),
            "+#% total Resistance",
        ),
        "fres" | "fireres" | "fire" => (
            "PSEUDO",
            find(
                &[
                    "pseudo:+#% total to fire resistance",
                    "explicit:#% to fire resistance",
                ],
                "pseudo.pseudo_total_fire_resistance",
            ),
            "+#% total to Fire Resistance",
        ),
        "cres" | "coldres" | "cold" => (
            "PSEUDO",
            find(
                &[
                    "pseudo:+#% total to cold resistance",
                    "explicit:#% to cold resistance",
                ],
                "pseudo.pseudo_total_cold_resistance",
            ),
            "+#% total to Cold Resistance",
        ),
        "lres" | "lightres" | "lightningres" | "light" => (
            "PSEUDO",
            find(
                &[
                    "pseudo:+#% total to lightning resistance",
                    "explicit:#% to lightning resistance",
                ],
                "pseudo.pseudo_total_lightning_resistance",
            ),
            "+#% total to Lightning Resistance",
        ),
        "chaosres" | "chaos" => (
            "PSEUDO",
            find(
                &[
                    "pseudo:+#% total to chaos resistance",
                    "explicit:#% to chaos resistance",
                ],
                "pseudo.pseudo_total_chaos_resistance",
            ),
            "+#% total to Chaos Resistance",
        ),
        "ms" | "movespd" | "movespeed" => (
            "PSEUDO",
            find(
                &[
                    "pseudo:#% increased movement speed",
                    "pseudo:+#% increased movement speed",
                    "explicit:#% increased movement speed",
                ],
                "pseudo.pseudo_increased_movement_speed",
            ),
            "#% increased Movement Speed",
        ),
        "str" | "strength" => (
            "PSEUDO",
            find(
                &["pseudo:+# total to strength", "explicit:# to strength"],
                "pseudo.pseudo_total_strength",
            ),
            "+# total to Strength",
        ),
        "dex" | "dexterity" => (
            "PSEUDO",
            find(
                &["pseudo:+# total to dexterity", "explicit:# to dexterity"],
                "pseudo.pseudo_total_dexterity",
            ),
            "+# total to Dexterity",
        ),
        "int" | "intelligence" => (
            "PSEUDO",
            find(
                &[
                    "pseudo:+# total to intelligence",
                    "explicit:# to intelligence",
                ],
                "pseudo.pseudo_total_intelligence",
            ),
            "+# total to Intelligence",
        ),
        "attr" | "attrs" | "attributes" => (
            "PSEUDO",
            find(
                &[
                    "pseudo:+# total attributes",
                    "pseudo:+# total to attributes",
                ],
                "pseudo.pseudo_total_attributes",
            ),
            "+# total Attributes",
        ),
        "mana" => (
            "PSEUDO",
            find(
                &["pseudo:+# total maximum mana", "explicit:# to maximum mana"],
                "pseudo.pseudo_total_mana",
            ),
            "+# total maximum Mana",
        ),
        "cs" | "cast" | "castspeed" => (
            "EXPLICIT",
            find(
                &["explicit:#% increased cast speed"],
                "explicit.stat_2891184298",
            ),
            "#% increased Cast Speed",
        ),
        "as" | "ias" | "atkspeed" => {
            if is_weapon_cat {
                (
                    "EXPLICIT",
                    find(
                        &[
                            "explicit:#% increased attack speed (local)",
                            "explicit:#% increased attack speed",
                        ],
                        "explicit.stat_210067635",
                    ),
                    "#% increased Attack Speed (Local)",
                )
            } else {
                (
                    "EXPLICIT",
                    find(
                        &["explicit:#% increased attack speed"],
                        "explicit.stat_681332047",
                    ),
                    "#% increased Attack Speed",
                )
            }
        }
        "spelldmg" | "spell" => (
            "EXPLICIT",
            find(
                &["explicit:#% increased spell damage"],
                "explicit.stat_2974417149",
            ),
            "#% increased Spell Damage",
        ),
        "spelllv" | "spellgem" | "spellskills" => (
            "EXPLICIT",
            find(
                &["explicit:# to level of all spell skills"],
                "explicit.stat_124131830",
            ),
            "# to Level of all Spell Skills",
        ),
        "meleelv" | "meleeskills" => (
            "EXPLICIT",
            find(
                &["explicit:# to level of all melee skills"],
                "explicit.stat_9187492",
            ),
            "# to Level of all Melee Skills",
        ),
        "minionlv" | "minionskills" => (
            "EXPLICIT",
            find(
                &["explicit:# to level of all minion skills"],
                "explicit.stat_2162097452",
            ),
            "# to Level of all Minion Skills",
        ),
        "rarity" | "mf" | "iir" => (
            "EXPLICIT",
            find(
                &["explicit:#% increased rarity of items found"],
                "explicit.stat_3917489142",
            ),
            "#% increased Rarity of Items found",
        ),
        "lightradius" => (
            "EXPLICIT",
            find(
                &["explicit:#% increased light radius"],
                "explicit.stat_1263695895",
            ),
            "#% increased Light Radius",
        ),
        "thorns" => (
            "EXPLICIT",
            find(
                &["explicit:# to # physical thorns damage"],
                "explicit.stat_2881298780",
            ),
            "# to # Physical Thorns damage",
        ),
        "accuracy" | "acc" => {
            if is_weapon_cat {
                (
                    "EXPLICIT",
                    find(
                        &[
                            "explicit:# to accuracy rating (local)",
                            "explicit:# to accuracy rating",
                        ],
                        "explicit.stat_691932474",
                    ),
                    "# to Accuracy Rating (Local)",
                )
            } else {
                (
                    "EXPLICIT",
                    find(
                        &["explicit:# to accuracy rating"],
                        "explicit.stat_803737631",
                    ),
                    "# to Accuracy Rating",
                )
            }
        }
        _ => return None,
    };
    Some((hit.1, hit.0.to_string(), hit.2.to_string()))
}

fn match_shorthand_category(tok: &str) -> Option<MarketCategory> {
    match tok {
        "belt" | "belts" => Some(MarketCategory::Belt),
        "ring" | "rings" => Some(MarketCategory::Ring),
        "amulet" | "amulets" | "amu" | "ammy" => Some(MarketCategory::Amulet),
        "boots" | "boot" => Some(MarketCategory::Boots),
        "gloves" | "glove" => Some(MarketCategory::Gloves),
        "helm" | "helmet" | "helms" => Some(MarketCategory::Helm),
        "chest" | "body" | "bodyarmour" => Some(MarketCategory::BodyArmour),
        "shield" | "shields" => Some(MarketCategory::Shield),
        "bow" | "bows" => Some(MarketCategory::Bow),
        "crossbow" | "xbow" => Some(MarketCategory::Crossbow),
        "wand" | "wands" => Some(MarketCategory::Wand),
        "sceptre" | "scepter" => Some(MarketCategory::Sceptre),
        "staff" => Some(MarketCategory::Staff),
        "quarterstaff" | "qstaff" | "warstaff" => Some(MarketCategory::Quarterstaff),
        "spear" | "spears" => Some(MarketCategory::Spear),
        "2hsword" | "greatsword" => Some(MarketCategory::TwoHandSword),
        "1hsword" => Some(MarketCategory::OneHandSword),
        "2hmace" | "greatmace" => Some(MarketCategory::TwoHandMace),
        "1hmace" => Some(MarketCategory::OneHandMace),
        "2haxe" | "greataxe" => Some(MarketCategory::TwoHandAxe),
        "jewel" | "jewels" => Some(MarketCategory::Jewel),
        "waystone" | "waystones" | "map" => Some(MarketCategory::Waystone),
        "gem" | "gems" => Some(MarketCategory::Gem),
        _ => None,
    }
}

/// Instant single-pass shorthand query parser!
/// Converts e.g. `"belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65"` cleanly into
/// structured `MarketSearchQuery` filters + leftover item/base text.
pub fn parse_market_shorthand(
    raw: &str,
    stat_index: &HashMap<String, String>,
    catalog: Option<&ItemCatalog>,
) -> ParsedShorthandQuery {
    let mut out = ParsedShorthandQuery::default();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return out;
    }
    // If the entire input exactly matches an official PoE2 Unique or Base Type (e.g.
    // "Waystone (Tier 15)", "Ring Mail", "Body Rune", "Practical Magic", "Essence of the Body"),
    // preserve it intact so shorthand tokenization never mangles a real item search!
    if let Some(cat_db) = catalog {
        if let Some(canon_u) = cat_db.resolve_unique(trimmed) {
            out.leftover_text = canon_u;
            return out;
        }
        if let Some(canon_b) = cat_db.bases_lower.get(&trimmed.to_ascii_lowercase()) {
            out.leftover_text = canon_b.clone();
            return out;
        }
    }

    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.is_empty() {
        return out;
    }
    let mut leftover: Vec<String> = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        let raw_tok = tokens[i].trim();
        let low = raw_tok.to_ascii_lowercase();
        let next_low_opt = tokens.get(i + 1).map(|t| t.trim().to_ascii_lowercase());
        let prev_low_opt = i
            .checked_sub(1)
            .and_then(|p| tokens.get(p))
            .map(|t| t.trim().to_ascii_lowercase());

        // 1) Two-word weapon category shorthands (`2h sword`, `1h sword`, `2h mace`, `1h mace`, `2h axe`, `body armour`)
        if i + 1 < tokens.len() && out.category.is_none() {
            let next_low = tokens[i + 1].trim().to_ascii_lowercase();
            let pair_cat = match (low.as_str(), next_low.as_str()) {
                ("2h", "sword" | "swords") => Some(MarketCategory::TwoHandSword),
                ("1h", "sword" | "swords") => Some(MarketCategory::OneHandSword),
                ("2h", "mace" | "maces") => Some(MarketCategory::TwoHandMace),
                ("1h", "mace" | "maces") => Some(MarketCategory::OneHandMace),
                ("2h", "axe" | "axes") => Some(MarketCategory::TwoHandAxe),
                ("body", "armour" | "armor") => Some(MarketCategory::BodyArmour),
                _ => None,
            };
            if let Some(cat) = pair_cat {
                out.category = Some(cat);
                i += 2;
                continue;
            }
        }

        // 2) Budget / price shorthands (`<=50ex`, `<2div`, `≤40c`, `>=10ex`, `10-50ex`)
        if let Some(rest) = low
            .strip_prefix("<=")
            .or_else(|| low.strip_prefix('<'))
            .or_else(|| raw_tok.strip_prefix('≤'))
        {
            if let Some((amt, cur)) = parse_shorthand_currency_suffix(rest) {
                out.max_price = Some((amt, cur));
                i += 1;
                continue;
            }
        }
        if let Some(rest) = low
            .strip_prefix(">=")
            .or_else(|| low.strip_prefix('>'))
            .or_else(|| raw_tok.strip_prefix('≥'))
        {
            if let Some((amt, cur)) = parse_shorthand_currency_suffix(rest) {
                out.min_price = Some(amt);
                if out.max_price.is_none() {
                    out.max_price = Some((0.0, cur));
                }
                i += 1;
                continue;
            }
        }
        if let Some((lo_s, hi_s)) = low.split_once('-') {
            if let Ok(min_p) = lo_s.parse::<f64>() {
                if let Some((max_p, cur)) = parse_shorthand_currency_suffix(hi_s) {
                    if min_p >= 0.0 && max_p >= min_p {
                        out.min_price = Some(min_p);
                        out.max_price = Some((max_p, cur));
                        i += 1;
                        continue;
                    }
                }
            }
        }

        // 3) Corruption / Rarity / Status / Collapse / Age flags & `!negation`
        match low.as_str() {
            "!corrupted" | "!corr" | "uncorrupted" | "clean" => {
                out.corrupted = Some(CorruptedFilter::No);
                i += 1;
                continue;
            }
            "corrupted" | "corr" => {
                out.corrupted = Some(CorruptedFilter::Yes);
                i += 1;
                continue;
            }
            "!unique" | "nonunique" => {
                out.rarity = Some(MarketRarityFilter::NonUnique);
                i += 1;
                continue;
            }
            "unique" => {
                out.rarity = Some(MarketRarityFilter::Unique);
                i += 1;
                continue;
            }
            "rare" => {
                out.rarity = Some(MarketRarityFilter::Rare);
                i += 1;
                continue;
            }
            "magic" if prev_low_opt.as_deref() != Some("practical") => {
                out.rarity = Some(MarketRarityFilter::Magic);
                i += 1;
                continue;
            }
            "buyout" | "instant" | "ib" | "securable" => {
                out.status = Some(MarketStatusFilter::InstantBuyout);
                i += 1;
                continue;
            }
            "online" => {
                out.status = Some(MarketStatusFilter::OnlineLeague);
                i += 1;
                continue;
            }
            "!collapse" => {
                out.collapse_by_account = Some(false);
                i += 1;
                continue;
            }
            "collapse" => {
                out.collapse_by_account = Some(true);
                i += 1;
                continue;
            }
            "1h" | "1d" | "24h" | "3d" | "7d" | "1w" => {
                if let Some(age) = ListedAgeFilter::from_id(&low) {
                    out.listed_age = Some(age);
                    i += 1;
                    continue;
                }
            }
            _ => {}
        }

        // Negated stat (`!lightradius`, `!thorns`, `!accuracy`, or `!stat_name`)
        if let Some(neg_body) = low.strip_prefix('!') {
            if !neg_body.is_empty() {
                if let Some((id, _, lbl)) =
                    resolve_shorthand_stat_alias(neg_body, stat_index, out.category)
                {
                    out.excluded_stats.push((id, lbl, None, None));
                    i += 1;
                    continue;
                }
                if let Some((id, _, lbl)) = search_stat_index(stat_index, neg_body, 1).into_iter().next() {
                    out.excluded_stats.push((id, lbl, None, None));
                    i += 1;
                    continue;
                }
            }
        }

        // `+Nspell` / `+Nmelee` / `+Nminion` gem level shorthands (e.g. `+2spell`, `+3melee`)
        if let Some(rest) = low.strip_prefix('+') {
            let digits_end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(0);
            if digits_end > 0 {
                if let Ok(lv) = rest[..digits_end].parse::<f64>() {
                    let kind = rest[digits_end..].trim();
                    let alias = match kind {
                        "spell" | "spells" => Some("spelllv"),
                        "melee" => Some("meleelv"),
                        "minion" | "minions" => Some("minionlv"),
                        _ => None,
                    };
                    if let Some(a) = alias {
                        if let Some((id, grp, lbl)) =
                            resolve_shorthand_stat_alias(a, stat_index, out.category)
                        {
                            out.stat_filters.push((id, grp, lbl, Some(lv), None));
                            i += 1;
                            continue;
                        }
                    }
                }
            }
        }

        // 4) Structured `key:val`, `key>=val`, `key<=val` tokens (`ilvl:75+`, `maxlvl:65`, `pdps:400+`, `age:1d`, `openpre:1`)
        if let Some((k_raw, v_raw, op)) = split_key_value_shorthand(&low) {
            let v_clean = v_raw.trim_end_matches('+').trim_start_matches(['<', '>', '=']);
            let mut matched_kv = true;
            match k_raw {
                "price" | "max" | "budget" => {
                    if let Some((amt, cur)) = parse_shorthand_currency_suffix(v_clean) {
                        out.max_price = Some((amt, cur));
                    } else {
                        matched_kv = false;
                    }
                }
                "age" | "listed" | "indexed" => {
                    if let Some(age) = ListedAgeFilter::from_id(v_clean) {
                        out.listed_age = Some(age);
                    } else {
                        matched_kv = false;
                    }
                }
                "corr" | "corrupted" => match v_clean {
                    "no" | "false" | "0" => out.corrupted = Some(CorruptedFilter::No),
                    "yes" | "true" | "1" => out.corrupted = Some(CorruptedFilter::Yes),
                    "any" => out.corrupted = Some(CorruptedFilter::Any),
                    _ => matched_kv = false,
                },
                "ilvl" => {
                    if let Some(( lo, hi )) = v_clean.split_once('-') {
                        out.min_ilvl = lo.parse::<u32>().ok();
                        out.max_ilvl = hi.parse::<u32>().ok();
                    } else if let Ok(n) = v_clean.parse::<u32>() {
                        if op == "<=" {
                            out.max_ilvl = Some(n);
                        } else {
                            out.min_ilvl = Some(n);
                        }
                    } else {
                        matched_kv = false;
                    }
                }
                "qual" | "quality" | "q" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.min_quality = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "maxlvl" | "reqlvl" | "lvl" | "level" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.max_req_level = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "maxstr" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.max_str = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "maxdex" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.max_dex = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "maxint" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.max_int = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "dps" | "tdps" => {
                    if let Ok(n) = v_clean.parse::<f64>() {
                        out.min_total_dps = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "pdps" => {
                    if let Ok(n) = v_clean.parse::<f64>() {
                        out.min_pdps = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "edps" => {
                    if let Ok(n) = v_clean.parse::<f64>() {
                        out.min_edps = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "aps" => {
                    if let Ok(n) = v_clean.parse::<f64>() {
                        out.min_aps = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "crit" => {
                    if let Ok(n) = v_clean.parse::<f64>() {
                        out.min_crit = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "ar" | "armour" | "armor" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.min_armour = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "ev" | "evasion" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.min_evasion = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "es" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.min_es = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "block" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.min_block = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "spirit" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.min_spirit = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "soc" | "sockets" | "runes" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.min_rune_sockets = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "openpre" | "openp" | "prefix" | "prefixes" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.min_open_prefixes = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                "opensuf" | "opens" | "suffix" | "suffixes" => {
                    if let Ok(n) = v_clean.parse::<u32>() {
                        out.min_open_suffixes = Some(n);
                    } else {
                        matched_kv = false;
                    }
                }
                other_key => {
                    if op == "<=" && matches!(other_key, "str" | "dex" | "int") {
                        if let Ok(n) = v_clean.parse::<u32>() {
                            match other_key {
                                "str" => out.max_str = Some(n),
                                "dex" => out.max_dex = Some(n),
                                _ => out.max_int = Some(n),
                            }
                        } else {
                            matched_kv = false;
                        }
                    } else if let Ok(num) = v_clean.parse::<f64>() {
                        if let Some((id, grp, lbl)) =
                            resolve_shorthand_stat_alias(other_key, stat_index, out.category)
                        {
                            if op == "<=" {
                                out.stat_filters.push((id, grp, lbl, None, Some(num)));
                            } else {
                                out.stat_filters.push((id, grp, lbl, Some(num), None));
                            }
                        } else {
                            matched_kv = false;
                        }
                    } else {
                        matched_kv = false;
                    }
                }
            }
            if matched_kv {
                i += 1;
                continue;
            }
        }

        // 5) Space-separated `<stat_or_defense> <number>` pairs (`life 80`, `res 60`, `es 150`, `spirit 40`, `pdps 400`)
        if i + 1 < tokens.len() {
            let next_clean = tokens[i + 1].trim().trim_end_matches('+');
            if let Ok(val) = next_clean.parse::<f64>() {
                if val > 0.0 {
                    let mut consumed_pair = true;
                    match low.as_str() {
                        "dps" | "tdps" => out.min_total_dps = Some(val),
                        "pdps" => out.min_pdps = Some(val),
                        "edps" => out.min_edps = Some(val),
                        "aps" => out.min_aps = Some(val),
                        "crit" => out.min_crit = Some(val),
                        "ar" | "armour" | "armor" => out.min_armour = Some(val.round() as u32),
                        "ev" | "evasion" => out.min_evasion = Some(val.round() as u32),
                        "es" => out.min_es = Some(val.round() as u32),
                        "block" => out.min_block = Some(val.round() as u32),
                        "spirit" => out.min_spirit = Some(val.round() as u32),
                        "ilvl" => out.min_ilvl = Some(val.round() as u32),
                        "maxlvl" => out.max_req_level = Some(val.round() as u32),
                        "soc" | "sockets" => out.min_rune_sockets = Some(val.round() as u32),
                        other_stat => {
                            if let Some((id, grp, lbl)) =
                                resolve_shorthand_stat_alias(other_stat, stat_index, out.category)
                            {
                                out.stat_filters.push((id, grp, lbl, Some(val), None));
                            } else {
                                consumed_pair = false;
                            }
                        }
                    }
                    if consumed_pair {
                        i += 2;
                        continue;
                    }
                }
            }
        }

        // 6) Standalone category keyword (e.g. `"belt"` in `"belt life 80 res 60"`), while preserving
        //    real PoE2 item names that contain slot words (`"Utility Belt"`, `"Waystone (Tier 15)"`,
        //    `"Ring Mail"`, `"Ring Flail"`, `"Body Rune"`, `"Essence of the Body"`, `"Shield Charge"`,
        //    `"Spear of Solaris"`, `"Belt of the Deceiver"`).
        if out.category.is_none() {
            let is_currency_or_compound_noun = (low == "body"
                && (next_low_opt.as_deref() == Some("rune")
                    || prev_low_opt.as_deref() == Some("the")
                    || leftover
                        .iter()
                        .any(|w| w.eq_ignore_ascii_case("essence") || w.eq_ignore_ascii_case("rune"))))
                || (low == "ring"
                    && matches!(next_low_opt.as_deref(), Some("mail" | "flail")))
                || (low == "waystone"
                    && next_low_opt
                        .as_deref()
                        .is_some_and(|n| n.starts_with("(tier") || n == "tier"))
                || matches!(
                    next_low_opt.as_deref(),
                    Some("of" | "charge" | "wall" | "mail" | "flail" | "rune")
                );

            if !is_currency_or_compound_noun {
                if let Some(cat) = match_shorthand_category(&low) {
                    if leftover.is_empty() {
                        out.category = Some(cat);
                        i += 1;
                        continue;
                    } else {
                        out.category = Some(cat);
                        leftover.push(raw_tok.to_string());
                        i += 1;
                        continue;
                    }
                }
            }
        }

        leftover.push(raw_tok.to_string());
        i += 1;
    }

    let joined = leftover.join(" ");
    if let Some(cat_db) = catalog {
        if let Some(canon_u) = cat_db.resolve_unique(&joined) {
            out.leftover_text = canon_u;
            return out;
        }
    }
    out.leftover_text = joined;
    out
}

fn split_key_value_shorthand(low: &str) -> Option<(&str, &str, &'static str)> {
    if let Some((k, v)) = low.split_once("<=") {
        if !k.is_empty() && !v.is_empty() {
            return Some((k, v, "<="));
        }
    }
    if let Some((k, v)) = low.split_once(">=") {
        if !k.is_empty() && !v.is_empty() {
            return Some((k, v, ">="));
        }
    }
    if let Some((k, v)) = low.split_once(':') {
        if !k.is_empty() && !v.is_empty() {
            let op = if v.starts_with("<=") || v.starts_with('<') {
                "<="
            } else {
                ">="
            };
            return Some((k, v, op));
        }
    }
    None
}

/// Fast fuzzy search over all ~4,053 official Path of Exile 2 Trade2 stats for the
/// PoE2 Market-style `+ Add Stat Filter` autocomplete box!
/// Returns `(trade_stat_id, group_badge, pretty_label)`.
pub fn search_stat_index(
    stat_index: &HashMap<String, String>,
    query: &str,
    limit: usize,
) -> Vec<(String, String, String)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() || stat_index.is_empty() {
        return Vec::new();
    }
    let mut terms: Vec<&str> = Vec::new();
    for raw in q.split_whitespace() {
        match raw {
            "str" => terms.push("strength"),
            "dex" => terms.push("dexterity"),
            "int" => terms.push("intelligence"),
            "res" => terms.push("resistance"),
            "ele" => terms.push("elemental"),
            "phys" => terms.push("physical"),
            "crit" => terms.push("critical"),
            "dmg" => terms.push("damage"),
            "spd" => terms.push("speed"),
            "hp" => terms.push("life"),
            "attr" | "attrs" => terms.push("attribute"),
            "ar" => terms.push("armour"),
            "ev" => terms.push("evasion"),
            "es" => {
                terms.push("energy");
                terms.push("shield");
            }
            "ms" => {
                terms.push("movement");
                terms.push("speed");
            }
            "cs" => {
                terms.push("cast");
                terms.push("speed");
            }
            other => terms.push(other),
        }
    }
    let mut scored: Vec<(i32, String, String, String)> = Vec::new();
    let mut seen_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();

    for (raw_key, stat_id) in stat_index {
        let Some((grp, body)) = raw_key.split_once(':') else {
            continue;
        };
        if !matches!(grp, "pseudo" | "explicit" | "implicit") {
            continue;
        }
        if !terms.iter().all(|t| body.contains(t)) {
            continue;
        }
        if !seen_ids.insert(stat_id.as_str()) {
            continue;
        }
        let mut score = match grp {
            "pseudo" => 360,
            "explicit" => 220,
            _ => 150,
        };
        // Prefer crisp direct gear modifiers over passive-tree / jewel-radius / monster lines
        if body.contains("small passive") || body.contains("notable passive") || body.contains("in radius") {
            score -= 220;
        }
        if body.contains("in your presence") || body.contains("monsters ") || body.contains("per equipped") {
            score -= 120;
        }
        if body.starts_with('#') || body.starts_with("+#") {
            score += 45;
        }
        score -= (body.len() as i32).min(120);
        let group_badge = match grp {
            "pseudo" => "PSEUDO",
            "implicit" => "IMPLICIT",
            _ => "EXPLICIT",
        }
        .to_string();
        scored.push((score, stat_id.clone(), group_badge, prettify_stat_label(body)));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.3.len().cmp(&b.3.len())));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, id, g, lbl)| (id, g, lbl))
        .collect()
}

fn prettify_stat_label(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut cap_next = true;
    for ch in body.chars() {
        if cap_next && ch.is_ascii_alphabetic() {
            for uc in ch.to_uppercase() {
                out.push(uc);
            }
            cap_next = false;
        } else {
            out.push(ch);
            if ch == ' ' {
                cap_next = false;
            }
        }
    }
    out.replace(" life", " Life")
        .replace(" mana", " Mana")
        .replace(" spirit", " Spirit")
        .replace(" fire ", " Fire ")
        .replace(" cold ", " Cold ")
        .replace(" lightning ", " Lightning ")
        .replace(" chaos ", " Chaos ")
        .replace(" physical ", " Physical ")
        .replace(" elemental ", " Elemental ")
        .replace(" resistance", " Resistance")
        .replace(" strength", " Strength")
        .replace(" dexterity", " Dexterity")
        .replace(" intelligence", " Intelligence")
        .replace(" armour", " Armour")
        .replace(" evasion", " Evasion")
        .replace(" energy shield", " Energy Shield")
        .replace(" stun threshold", " Stun Threshold")
        .replace(" stun buildup", " Stun Buildup")
        .replace(" movement speed", " Movement Speed")
        .replace(" attack speed", " Attack Speed")
        .replace(" cast speed", " Cast Speed")
        .replace(" critical ", " Critical ")
}

pub fn default_market_quick_stats() -> Vec<MarketQuickStat> {
    vec![
        MarketQuickStat {
            key: "life",
            label: "+Life",
            sid: StatId::MaxLife,
            needle: "to maximum life",
            step: 15.0,
            min_value: 60.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "fres",
            label: "+Fire Res",
            sid: StatId::FireRes,
            needle: "to fire resistance",
            step: 5.0,
            min_value: 25.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "cres",
            label: "+Cold Res",
            sid: StatId::ColdRes,
            needle: "to cold resistance",
            step: 5.0,
            min_value: 25.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "lres",
            label: "+Light Res",
            sid: StatId::LightningRes,
            needle: "to lightning resistance",
            step: 5.0,
            min_value: 25.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "ms",
            label: "+Move Spd",
            sid: StatId::MovementSpeed,
            needle: "increased movement speed",
            step: 5.0,
            min_value: 20.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "spirit",
            label: "+Spirit",
            sid: StatId::Spirit,
            needle: "to spirit",
            step: 10.0,
            min_value: 30.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "str",
            label: "+STR",
            sid: StatId::Strength,
            needle: "to strength",
            step: 5.0,
            min_value: 20.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "melee",
            label: "+Melee Lv",
            sid: StatId::MeleeLevels,
            needle: "to level of all melee skills",
            step: 1.0,
            min_value: 2.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "as",
            label: "+Atk Spd",
            sid: StatId::AttackSpeed,
            needle: "increased attack speed",
            step: 5.0,
            min_value: 15.0,
            enabled: false,
        },
        MarketQuickStat {
            key: "spell",
            label: "+Spell Dmg",
            sid: StatId::SpellDamage,
            needle: "increased spell damage",
            step: 15.0,
            min_value: 45.0,
            enabled: false,
        },
    ]
}

/// Alva / Faustus Currency Exchange dual-quote, stack multiplier & Gold-fee summary for stackables.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub struct AlvaQuoteSummary {
    pub unit_value_div: f64,
    pub stack_qty: u32,
    pub total_price_label: String,
    pub est_gold_fee: u64,
    pub liquidity_label: &'static str,
    pub is_high_liquidity: bool,
    pub bulk_note: Option<String>,
}

/// Compact Path of Exile 2 Alva Currency Exchange Gold-fee-per-unit estimator by category & tier.
#[allow(dead_code)]
pub fn estimate_alva_gold_fee_per_unit(name: &str, category: &str, unit_value_div: f64) -> u64 {
    let n = name.to_ascii_lowercase();
    let c = category.to_ascii_lowercase();
    if n.contains("mirror of kalandra") {
        return 5000;
    }
    if n.contains("mirror shard") || n.contains("hinekora") {
        return 2500;
    }
    if n.contains("divine orb") || n.contains("fracturing orb") {
        return 800;
    }
    if n.contains("annulment") || n.contains("perfect ") {
        return 600;
    }
    if n.contains("greater ") || n.contains("chance") || n.contains("chaos orb") {
        return 350;
    }
    if n.contains("exalted orb") || n.contains("vaal orb") || n.contains("regal orb") || n.contains("alchemy") {
        return 250;
    }
    if n.contains("splinter") || n.contains("shard") || n.contains("scroll") {
        return 60;
    }
    if c.contains("omen") || n.contains("omen of ") {
        return if unit_value_div >= 1.0 { 1200 } else { 650 };
    }
    if c.contains("soul core") || n.contains("soul core") {
        return if unit_value_div >= 0.5 { 750 } else { 450 };
    }
    if c.contains("emotion") || n.contains("distilled ") || n.contains("liquid ") {
        return if unit_value_div >= 0.5 { 900 } else { 400 };
    }
    if c.contains("essence") || n.contains("essence of ") {
        return if n.contains("greater") || n.contains("perfect") { 450 } else { 250 };
    }
    if c.contains("catalyst") || n.contains("catalyst") {
        return 220;
    }
    if c.contains("rune") || n.contains("rune") {
        return 180;
    }
    if c.contains("fragment") || c.contains("breachstone") || c.contains("simulacrum") || n.contains("fragment") {
        return if unit_value_div >= 0.5 { 1000 } else { 450 };
    }
    if unit_value_div >= 1.0 {
        800
    } else if unit_value_div >= 0.1 {
        400
    } else {
        200
    }
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

/// Continued-fraction simplest rational finder inside `[lo, hi]` (`<0.3 µs`, 0 heap allocations).
/// Mathematically returns the unique fraction `num / den` inside `[lo, hi]` with minimal denominator
/// and minimal numerator.
fn simplest_rational_in_interval(mut lo: f64, mut hi: f64) -> (u64, u64) {
    let mut a_terms = [0u64; 24];
    let mut depth = 0usize;
    let final_int = loop {
        let lo_ceil = lo.ceil();
        let hi_floor = hi.floor();
        if lo_ceil <= hi_floor {
            let cand = lo_ceil.max(0.0) as u64;
            break if depth == 0 { cand.max(1) } else { cand };
        }
        let a = lo.floor().max(0.0) as u64;
        if depth >= a_terms.len() {
            break (lo.round().max(1.0)) as u64;
        }
        a_terms[depth] = a;
        depth += 1;
        let rem_hi = hi - (a as f64);
        let rem_lo = lo - (a as f64);
        if rem_hi <= 1e-12 || rem_lo <= 1e-12 {
            break 1;
        }
        let next_lo = 1.0 / rem_hi;
        let next_hi = 1.0 / rem_lo;
        lo = next_lo;
        hi = next_hi;
    };

    let mut num = final_int;
    let mut den = 1u64;
    for &a in a_terms[..depth].iter().rev() {
        let next_num = a.saturating_mul(num).saturating_add(den);
        den = num;
        num = next_num;
    }
    if den == 0 {
        return (num.max(1), 1);
    }
    let g = gcd_u64(num, den).max(1);
    ((num / g).max(1), (den / g).max(1))
}

/// Continued-fraction bounded rational fallback when `max_have` is smaller than the minimal
/// denominator needed to land inside `±0.5%`.
fn best_rational_up_to_max_den(rate: f64, max_den: u32) -> (u32, u32) {
    let cap = u64::from(max_den.max(1));
    if cap <= 2048 {
        let mut best = (1u32, 1u32, f64::INFINITY);
        for d in 1..=cap {
            let n = ((rate * (d as f64)).round().max(1.0) as u64).min(u64::from(u32::MAX));
            let err = ((n as f64) / (d as f64) - rate).abs();
            if err + 1e-12 < best.2 {
                let g = gcd_u64(n, d).max(1);
                best = ((n / g) as u32, (d / g) as u32, err);
            }
        }
        return (best.0.max(1), best.1.max(1));
    }

    let mut x = rate;
    let mut p_prev = 0u64;
    let mut p_curr = 1u64;
    let mut q_prev = 1u64;
    let mut q_curr = 0u64;
    for _ in 0..24 {
        let a = x.floor().max(0.0) as u64;
        let next_q = a.saturating_mul(q_curr).saturating_add(q_prev);
        if next_q > cap {
            let k = if q_curr > 0 && cap >= q_prev {
                (cap - q_prev) / q_curr
            } else {
                0
            };
            if k > 0 {
                let sp = k.saturating_mul(p_curr).saturating_add(p_prev);
                let sq = k.saturating_mul(q_curr).saturating_add(q_prev);
                let err_curr = ((p_curr as f64) / (q_curr as f64) - rate).abs();
                let err_semi = ((sp as f64) / (sq as f64) - rate).abs();
                if sp > 0 && err_semi < err_curr {
                    p_curr = sp;
                    q_curr = sq;
                }
            }
            break;
        }
        let next_p = a.saturating_mul(p_curr).saturating_add(p_prev);
        p_prev = p_curr;
        p_curr = next_p;
        q_prev = q_curr;
        q_curr = next_q;
        let frac = x - (a as f64);
        if frac <= 1e-12 {
            break;
        }
        x = 1.0 / frac;
    }
    if q_curr == 0 {
        return (((rate.round().max(1.0)) as u32), 1);
    }
    if p_curr == 0 {
        return (1, (cap as u32).max(1));
    }
    let g = gcd_u64(p_curr, q_curr).max(1);
    (
        ((p_curr / g).min(u64::from(u32::MAX)) as u32).max(1),
        ((q_curr / g).min(u64::from(u32::MAX)) as u32).max(1),
    )
}

/// Whole-number Alva / Ange Currency Exchange ratio plan (`Want M : Have N`) computed in `<5 µs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlvaRatioPlan {
    pub target_rate: f64,
    pub want_qty: u32,
    pub have_qty: u32,
    pub effective_rate: f64,
    pub error_pct: f64,
    pub within_tolerance: bool,
    pub max_lots: u32,
    pub full_want_qty: u32,
    pub full_have_qty: u32,
    pub lot_gold_fee: u64,
    pub total_gold_fee: u64,
    pub ratio_label: String,
}

#[allow(dead_code)]
impl AlvaRatioPlan {
    /// Find the cleanest positive integer `Want M : Have N` order (`1 <= N <= max_have`) within
    /// `±0.5%` of `rate` (`Want / Have`), falling back to the closest achievable fraction when
    /// `max_have` is too small for `±0.5%`.
    pub fn compute(rate: f64, max_have: u32, gold_fee_per_unit: u64) -> Option<Self> {
        if !rate.is_finite() || rate <= 0.0 || max_have == 0 {
            return None;
        }
        let lo = rate * 0.995;
        let hi = rate * 1.005;
        let (cand_num, cand_den) = simplest_rational_in_interval(lo, hi);
        let (want_qty, have_qty) = if cand_den <= u64::from(max_have)
            && cand_num <= u64::from(u32::MAX)
            && cand_num >= 1
        {
            (cand_num as u32, cand_den as u32)
        } else {
            best_rational_up_to_max_den(rate, max_have)
        };

        let effective_rate = f64::from(want_qty) / f64::from(have_qty);
        let error_pct = ((effective_rate - rate) / rate) * 100.0;
        let within_tolerance = error_pct.abs() <= 0.500_001;
        let max_lots = (max_have / have_qty).max(1);
        let full_want_qty = want_qty.saturating_mul(max_lots);
        let full_have_qty = have_qty.saturating_mul(max_lots);
        let lot_gold_fee = gold_fee_per_unit.saturating_mul(u64::from(want_qty));
        let total_gold_fee = gold_fee_per_unit.saturating_mul(u64::from(full_want_qty));
        let sign = if error_pct >= 0.0 { "+" } else { "" };
        let ratio_label = format!(
            "Want {want_qty} : Have {have_qty} ({sign}{error_pct:.2}%) · {lot_gold_fee} Gold"
        );

        Some(Self {
            target_rate: rate,
            want_qty,
            have_qty,
            effective_rate,
            error_pct,
            within_tolerance,
            max_lots,
            full_want_qty,
            full_have_qty,
            lot_gold_fee,
            total_gold_fee,
            ratio_label,
        })
    }

    /// Net Exalted Orb yield per `10,000` Gold spent when `unit_margin_ex` is earned per `Want` unit.
    pub fn ex_per_10k_gold(&self, unit_margin_ex: f64) -> f64 {
        if self.lot_gold_fee == 0 || !unit_margin_ex.is_finite() {
            return 0.0;
        }
        let lot_profit_ex = unit_margin_ex * f64::from(self.want_qty);
        (lot_profit_ex / (self.lot_gold_fee as f64)) * 10_000.0
    }
}

/// Actionable 2-leg or 3-leg Alva Currency Exchange spread / triangular arbitrage opportunity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArbitrageLoop {
    pub item_name: String,
    pub category: String,
    /// Ordered swap path (e.g. `["Divine Orb", "Omen of Whittling", "Exalted Orb", "Divine Orb"]`).
    pub legs: Vec<String>,
    /// `2` for direct cross-book spread or `3` for closed triangular cycle.
    pub leg_count: u8,
    pub batch_qty: u32,
    pub capital_ex: f64,
    pub gross_profit_ex: f64,
    pub total_gold_fee: u64,
    pub gold_cost_ex: f64,
    pub net_profit_ex: f64,
    pub roi_pct: f64,
    pub ex_per_10k_gold: f64,
    pub volume_div: f64,
    pub ratio_plan: Option<AlvaRatioPlan>,
}

fn resolve_quote_currency_unit_ex(eco: &EconomyDatabase, raw_currency: &str) -> Option<(String, f64)> {
    let low = raw_currency.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    let div_ex = eco.divine_to_exalted.max(1.0);
    let div_c = eco.divine_to_chaos.max(1.0);
    match low.as_str() {
        "ex" | "exalted" | "exalted orb" => Some(("Exalted Orb".to_string(), 1.0)),
        "div" | "divine" | "divine orb" => Some(("Divine Orb".to_string(), div_ex)),
        "c" | "chaos" | "chaos orb" => Some(("Chaos Orb".to_string(), div_ex / div_c)),
        _ => eco
            .lookup_lower(&low)
            .map(|it| (it.name.clone(), it.primary_value_div * div_ex)),
    }
}

/// Scan cached `EconomyDatabase` pair rates in `<0.15 ms` (`O(N)` single pass) for liquid 2-leg
/// and 3-leg Alva Currency Exchange spreads whose gross spread exceeds the user's Gold valuation
/// (`net_profit_ex = gross_profit_ex - (total_gold_fee / 10_000) * ex_per_10k_gold > 0`).
#[allow(dead_code)]
pub fn scan_economy_arbitrage_loops(
    eco: &EconomyDatabase,
    min_volume_div: f64,
    ex_per_10k_gold: f64,
) -> Vec<ArbitrageLoop> {
    let div_ex = eco.divine_to_exalted.max(1.0);
    let vol_floor = min_volume_div.max(0.0);
    let gold_rate = if ex_per_10k_gold.is_finite() {
        ex_per_10k_gold.max(0.0)
    } else {
        0.0
    };
    let div_gold_fee = estimate_alva_gold_fee_per_unit("Divine Orb", "Currency", 1.0);
    let ex_gold_fee = estimate_alva_gold_fee_per_unit("Exalted Orb", "Currency", 1.0 / div_ex);

    let mut out = Vec::new();
    for it in &eco.items {
        if !it.primary_value_div.is_finite()
            || it.primary_value_div <= 0.0
            || !it.volume_div.is_finite()
            || it.volume_div < vol_floor
            || !it.max_volume_rate.is_finite()
            || it.max_volume_rate <= 0.0
        {
            continue;
        }
        let cat_low = it.category.to_ascii_lowercase();
        if cat_low.contains("unique") || cat_low.contains("armour") || cat_low.contains("weapon") {
            continue;
        }
        if it.name.eq_ignore_ascii_case("Divine Orb") || it.name.eq_ignore_ascii_case("Exalted Orb")
        {
            continue;
        }
        let Some((quote_label, quote_unit_ex)) =
            resolve_quote_currency_unit_ex(eco, &it.max_volume_currency)
        else {
            continue;
        };
        if quote_unit_ex <= 0.0 || quote_label.eq_ignore_ascii_case("Divine Orb") {
            continue;
        }

        let primary_ex = it.primary_value_div * div_ex;
        let expected_quote_per_item = primary_ex / quote_unit_ex;
        // Disambiguate `{quote}/item` (e.g. 12.0 ex/chaos) vs inverted `item/{quote}` (`0.0833` chaos/ex).
        let direct_diff = (it.max_volume_rate - expected_quote_per_item).abs();
        let inv_rate = 1.0 / it.max_volume_rate;
        let inv_diff = (inv_rate - expected_quote_per_item).abs();
        let quote_per_item = if expected_quote_per_item > 1.5 && inv_diff * 3.0 < direct_diff {
            inv_rate
        } else {
            it.max_volume_rate
        };
        let pair_ex = quote_per_item * quote_unit_ex;
        // Reject corrupt/anomalous API data (>250% dislocation) that isn't a real spread.
        let ratio_check = pair_ex / primary_ex.max(1e-9);
        if !(0.35..=2.85).contains(&ratio_check) || (pair_ex - primary_ex).abs() <= 1e-3 {
            continue;
        }

        // Normalize batch size to ~1 Divine of capital (clamped 1..=100 units) for realistic integer trades.
        let batch_qty = if it.primary_value_div >= 1.0 {
            1u32
        } else {
            (1.0 / it.primary_value_div).round().clamp(1.0, 100.0) as u32
        };
        let item_fee_unit =
            estimate_alva_gold_fee_per_unit(&it.name, &it.category, it.primary_value_div);
        let quote_fee_unit = estimate_alva_gold_fee_per_unit(
            &quote_label,
            "Currency",
            quote_unit_ex / div_ex,
        );

        let is_2_leg = it.name.eq_ignore_ascii_case(&quote_label);
        let (legs, leg_count, capital_ex, gross_profit_ex, total_gold_fee, ratio_plan) =
            if pair_ex > primary_ex {
                // Buy X on Divine book -> Sell X on Quote book (-> Convert back to Divine if 3-leg).
                let cap_ex = primary_ex * f64::from(batch_qty);
                let revenue_ex = pair_ex * f64::from(batch_qty);
                let gross_ex = revenue_ex - cap_ex;
                let quote_units_out = (quote_per_item * f64::from(batch_qty)).ceil().max(1.0) as u64;
                let leg1_gold = item_fee_unit.saturating_mul(u64::from(batch_qty));
                let leg2_gold = quote_fee_unit.saturating_mul(quote_units_out);
                if quote_label == "Exalted Orb" {
                    let div_units_back = (revenue_ex / div_ex).ceil().max(1.0) as u64;
                    let leg3_gold = div_gold_fee.saturating_mul(div_units_back);
                    let plan = AlvaRatioPlan::compute(quote_per_item, batch_qty.max(20), quote_fee_unit);
                    (
                        vec![
                            "Divine Orb".to_string(),
                            it.name.clone(),
                            "Exalted Orb".to_string(),
                            "Divine Orb".to_string(),
                        ],
                        3u8,
                        cap_ex,
                        gross_ex,
                        leg1_gold.saturating_add(leg2_gold).saturating_add(leg3_gold),
                        plan,
                    )
                } else {
                    let div_units_back = (revenue_ex / div_ex).ceil().max(1.0) as u64;
                    let leg3_gold = div_gold_fee.saturating_mul(div_units_back);
                    let plan = AlvaRatioPlan::compute(quote_per_item, batch_qty.max(20), quote_fee_unit);
                    let lc = if is_2_leg { 2u8 } else { 3u8 };
                    (
                        vec![
                            "Divine Orb".to_string(),
                            it.name.clone(),
                            quote_label.clone(),
                            "Divine Orb".to_string(),
                        ],
                        lc,
                        cap_ex,
                        gross_ex,
                        leg1_gold.saturating_add(leg2_gold).saturating_add(leg3_gold),
                        plan,
                    )
                }
            } else {
                // Buy X on Quote book (cheaper!) -> Sell X on Divine book (2-leg direct to Divine, or 3-leg back to Quote).
                let cap_ex = pair_ex * f64::from(batch_qty);
                let revenue_ex = primary_ex * f64::from(batch_qty);
                let gross_ex = revenue_ex - cap_ex;
                let leg1_gold = item_fee_unit.saturating_mul(u64::from(batch_qty));
                let div_units_out =
                    (it.primary_value_div * f64::from(batch_qty)).ceil().max(1.0) as u64;
                let leg2_gold = div_gold_fee.saturating_mul(div_units_out);
                let have_cap = ((quote_per_item * f64::from(batch_qty)).ceil().max(1.0) as u32)
                    .saturating_mul(2)
                    .max(20);
                let plan = AlvaRatioPlan::compute(1.0 / quote_per_item, have_cap, item_fee_unit);
                // 2-leg conversion (`Exalted/Quote -> X -> Divine Orb`) avoids paying a 300x Exalt output Gold tax!
                let _ = ex_gold_fee;
                (
                    vec![quote_label.clone(), it.name.clone(), "Divine Orb".to_string()],
                    2u8,
                    cap_ex,
                    gross_ex,
                    leg1_gold.saturating_add(leg2_gold),
                    plan,
                )
            };

        let gold_cost_ex = ((total_gold_fee as f64) / 10_000.0) * gold_rate;
        let net_profit_ex = gross_profit_ex - gold_cost_ex;
        if net_profit_ex <= 0.05 || capital_ex <= 0.0 {
            continue;
        }
        let roi_pct = (net_profit_ex / capital_ex) * 100.0;
        let ex_per_10k = if total_gold_fee > 0 {
            (net_profit_ex / (total_gold_fee as f64)) * 10_000.0
        } else {
            0.0
        };
        out.push(ArbitrageLoop {
            item_name: it.name.clone(),
            category: it.category.clone(),
            legs,
            leg_count,
            batch_qty,
            capital_ex: (capital_ex * 100.0).round() / 100.0,
            gross_profit_ex: (gross_profit_ex * 100.0).round() / 100.0,
            total_gold_fee,
            gold_cost_ex: (gold_cost_ex * 100.0).round() / 100.0,
            net_profit_ex: (net_profit_ex * 100.0).round() / 100.0,
            roi_pct: (roi_pct * 100.0).round() / 100.0,
            ex_per_10k_gold: (ex_per_10k * 100.0).round() / 100.0,
            volume_div: it.volume_div,
            ratio_plan,
        });
    }

    out.sort_by(|a, b| b.net_profit_ex.total_cmp(&a.net_profit_ex));
    out
}

/// True if a parsed item is a PoE2 Waystone or Precursor Tablet.
pub fn is_waystone_or_tablet_item(item: &ParsedPoe2Item) -> bool {
    if item.category == ItemCategory::Waystone {
        return true;
    }
    let check = |s: &str| {
        let low = s.to_ascii_lowercase();
        low.contains("waystone") || low.contains("tablet")
    };
    check(&item.slot)
        || check(&item.name)
        || item.item_class.as_deref().is_some_and(check)
        || item.base_type.as_deref().is_some_and(check)
}

/// True-Base vs Augmented / Corrupted-Implicit modifier evaluation mode for `PriceCheckState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BaseEvalMode {
    /// Strips socketed `(rune)` and `(enchant)` stat inflation and evaluates clean base rolls.
    #[default]
    TrueBase,
    /// Includes socketed `(rune)` and `(enchant)` modifiers in pseudo totals and stat filters.
    IncludeAugments,
    /// Evaluates corrupted items including high-value Vaal corrupted implicits (`+Skill Level`,
    /// `+Spirit`, `+Max Res`, `+Additional Arrow/Projectile`) while still stripping socketed runes.
    IncludeCorruptImplicit,
}

#[allow(dead_code)]
impl BaseEvalMode {
    pub fn cycle(self, item_is_corrupted: bool) -> Self {
        match (self, item_is_corrupted) {
            (Self::TrueBase, false) => Self::IncludeAugments,
            (Self::IncludeAugments, false) => Self::TrueBase,
            (Self::IncludeCorruptImplicit, true) => Self::TrueBase,
            (Self::TrueBase, true) => Self::IncludeAugments,
            (Self::IncludeAugments, true) => Self::IncludeCorruptImplicit,
            (Self::IncludeCorruptImplicit, false) => Self::TrueBase,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TrueBase => "True Base",
            Self::IncludeAugments => "+Runes/Ench",
            Self::IncludeCorruptImplicit => "+Vaal Implicit",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawModOrigin {
    Explicit,
    Implicit,
    Rune,
    Enchant,
    CorruptImplicit,
}

/// True when a cleaned modifier line matches a high-value Path of Exile 2 Vaal corruption outcome
/// (`+Level of all ... Skills`, `+Spirit`, `+Maximum ... Resistance`, `additional Arrow / Projectile`).
pub fn is_high_value_vaal_corrupt_mod(clean_line: &str) -> bool {
    let low = clean_line.trim().to_ascii_lowercase();
    if low.is_empty() || low.contains("reduced ") || low.contains("less ") || low.starts_with('-') {
        return false;
    }
    (low.contains("to level of all ") && low.contains("skill"))
        || low.contains("to spirit")
        || low.contains("increased spirit")
        || (low.contains("maximum ") && low.contains("resistance"))
        || low.contains("additional arrow")
        || low.contains("additional projectile")
}

fn classify_raw_mod_line(raw_line: &str, item_is_corrupted: bool) -> (String, RawModOrigin) {
    let low = raw_line.to_ascii_lowercase();
    let has_rune = low.contains("(rune)") || low.contains("(added rune)");
    let has_enchant = low.contains("(enchant)");
    let has_corrupt_tag = low.contains("(corrupt)");
    let (cleaned, is_imp) = strip_mod_line_tags(raw_line);
    if has_rune {
        return (cleaned, RawModOrigin::Rune);
    }
    if item_is_corrupted
        && (has_corrupt_tag || has_enchant || is_imp)
        && is_high_value_vaal_corrupt_mod(&cleaned)
    {
        return (cleaned, RawModOrigin::CorruptImplicit);
    }
    if has_enchant {
        return (cleaned, RawModOrigin::Enchant);
    }
    if is_imp {
        return (cleaned, RawModOrigin::Implicit);
    }
    (cleaned, RawModOrigin::Explicit)
}

fn compute_effective_stats_for_eval_mode(
    raw_text: &str,
    item: &ParsedPoe2Item,
    mode: BaseEvalMode,
) -> std::collections::BTreeMap<StatId, f64> {
    let raw_low = raw_text.to_ascii_lowercase();
    let has_augment_tags = raw_low.contains("(rune)")
        || raw_low.contains("(added rune)")
        || raw_low.contains("(enchant)")
        || raw_low.contains("{ rune")
        || raw_low.contains("{ enchant")
        || (item.is_corrupted && mode == BaseEvalMode::TrueBase && raw_low.contains("(implicit)"));

    if !has_augment_tags {
        if mode == BaseEvalMode::IncludeAugments || item.rune_mod_lines.is_empty() {
            return item.stats.clone();
        }
        let mut base_stats = item.stats.clone();
        let synth = format!(
            "Item Class: Body Armours\nRarity: Rare\nRuneProbe\nChain Mail\n--------\n{}",
            item.rune_mod_lines.join("\n")
        );
        let rune_parsed = parse_poe2_item(&synth, None);
        for (sid, rval) in rune_parsed.stats {
            if matches!(
                sid,
                StatId::Armour
                    | StatId::Evasion
                    | StatId::EnergyShield
                    | StatId::TotalDps
            ) {
                continue;
            }
            if let Some(cur) = base_stats.get_mut(&sid) {
                *cur -= rval;
                if *cur <= 1e-6 {
                    base_stats.remove(&sid);
                }
            }
        }
        return base_stats;
    }

    // Rewrite `raw_text` according to `mode` so natural rolls are 100% isolated from socketed runes/enchants.
    let mut filtered_lines: Vec<String> = Vec::new();
    let mut skip_block = false;
    let mut untag_block = false;
    for line in raw_text.lines() {
        let trimmed = line.trim();
        if trimmed == "--------" {
            skip_block = false;
            untag_block = false;
            filtered_lines.push(line.to_string());
            continue;
        }
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            let lhdr = trimmed.to_ascii_lowercase();
            let is_rune_blk = lhdr.contains("rune");
            let is_ench_blk = lhdr.contains("enchant");
            match mode {
                BaseEvalMode::IncludeAugments => {
                    skip_block = false;
                    untag_block = is_rune_blk || is_ench_blk;
                    if !untag_block {
                        filtered_lines.push(line.to_string());
                    }
                }
                BaseEvalMode::TrueBase => {
                    skip_block = is_rune_blk || is_ench_blk;
                    untag_block = false;
                    if !skip_block {
                        filtered_lines.push(line.to_string());
                    }
                }
                BaseEvalMode::IncludeCorruptImplicit => {
                    skip_block = is_rune_blk || (is_ench_blk && !item.is_corrupted);
                    untag_block = false;
                    if !skip_block {
                        filtered_lines.push(line.to_string());
                    }
                }
            }
            continue;
        }
        if skip_block {
            continue;
        }
        let llow = trimmed.to_ascii_lowercase();
        let is_rune_ln = llow.contains("(rune)") || llow.contains("(added rune)");
        let is_ench_ln = llow.contains("(enchant)");
        let is_imp_ln = llow.contains("(implicit)");
        match mode {
            BaseEvalMode::IncludeAugments => {
                if is_rune_ln || is_ench_ln || untag_block {
                    let (clean, _) = strip_mod_line_tags(trimmed);
                    if !clean.is_empty() {
                        filtered_lines.push(clean);
                    }
                } else {
                    filtered_lines.push(line.to_string());
                }
            }
            BaseEvalMode::TrueBase => {
                if is_rune_ln || is_ench_ln {
                    continue;
                }
                if item.is_corrupted && is_imp_ln {
                    let (clean, _) = strip_mod_line_tags(trimmed);
                    if is_high_value_vaal_corrupt_mod(&clean) {
                        continue;
                    }
                }
                filtered_lines.push(line.to_string());
            }
            BaseEvalMode::IncludeCorruptImplicit => {
                if is_rune_ln {
                    continue;
                }
                if is_ench_ln {
                    let (clean, _) = strip_mod_line_tags(trimmed);
                    if item.is_corrupted && is_high_value_vaal_corrupt_mod(&clean) {
                        filtered_lines.push(clean);
                    }
                    continue;
                }
                filtered_lines.push(line.to_string());
            }
        }
    }

    let reparsed = parse_poe2_item(&filtered_lines.join("\n"), None);
    let mut out = reparsed.stats;
    // Preserve header properties (e.g. DPS, Armour, Evasion, ES, CharmSlots) from `item.stats` if header was partial.
    for keep_sid in [
        StatId::TotalDps,
        StatId::Armour,
        StatId::Evasion,
        StatId::EnergyShield,
        StatId::CharmSlots,
    ] {
        if let Some(&v) = (!out.contains_key(&keep_sid))
            .then(|| item.stats.get(&keep_sid))
            .flatten()
        {
            out.insert(keep_sid, v);
        }
    }
    out
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct PriceCheckState {
    pub raw_text: String,
    pub item: ParsedPoe2Item,
    pub league: String,
    pub core_currency: String,
    pub divine_to_exalted: f64,
    pub divine_to_chaos: f64,
    pub economy_match: Option<EconomyItem>,
    pub editor: ItemEditorState,
    pub normalized_potential: Option<NormalizedItemPotential>,
    pub match_potential_dps: bool,
    pub eval_mode: BaseEvalMode,
    pub pseudo_combine: bool,
    pub effective_life_rollup: bool,
    pub filter_ilvl: bool,
    pub min_ilvl: Option<u32>,
    pub filter_sockets: bool,
    pub min_sockets: Option<u32>,
    pub filter_dps: bool,
    pub min_dps: Option<f64>,
    pub filter_armour: bool,
    pub min_armour: Option<u32>,
    pub filter_evasion: bool,
    pub min_evasion: Option<u32>,
    pub filter_es: bool,
    pub min_es: Option<u32>,
    pub filter_waystone_tier: bool,
    pub waystone_tier: Option<u32>,
    /// Selected stack multiplier for Alva Currency Exchange dual-quote (default `1`; cycles `1`, `10`, `20`, or stack size).
    pub alva_stack_qty: u32,
    pub item_stack_size: Option<u32>,
    pub corrupted_filter: CorruptedFilter,
    pub price_currency: String,
    pub status: MarketStatusFilter,
    pub active_preset: Option<FilterPreset>,
    pub stat_filters: Vec<TradeStatFilter>,
    pub trade_result: Option<TradeSearchResult>,
    pub is_searching: bool,
    pub request_id: u64,
    pub error_message: Option<String>,
    cached_stat_index: HashMap<String, String>,
}

impl PriceCheckState {
    pub fn build(
        raw_text: String,
        item: ParsedPoe2Item,
        league: String,
        core_currency: String,
        economy: Option<&EconomyDatabase>,
        stat_index: &HashMap<String, String>,
    ) -> Self {
        let raw_mod_probe = extract_raw_item_mod_lines(&raw_text);
        let has_vaal_corrupt = item.is_corrupted
            && raw_mod_probe.iter().any(|m| {
                matches!(
                    classify_raw_mod_line(m, true).1,
                    RawModOrigin::CorruptImplicit
                )
            });
        let initial_mode = if has_vaal_corrupt {
            BaseEvalMode::IncludeCorruptImplicit
        } else {
            BaseEvalMode::TrueBase
        };
        Self::build_with_options(
            raw_text,
            item,
            league,
            core_currency,
            economy,
            stat_index,
            initial_mode,
            true,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_with_options(
        raw_text: String,
        item: ParsedPoe2Item,
        league: String,
        core_currency: String,
        economy: Option<&EconomyDatabase>,
        stat_index: &HashMap<String, String>,
        eval_mode: BaseEvalMode,
        pseudo_combine: bool,
        effective_life_rollup: bool,
    ) -> Self {
        let editor = ItemEditorState::from_item(&item);
        let normalized_potential = compute_normalized_potential(&item);
        let item_stack_size = item.stack_size;
        let waystone_tier = item.waystone_tier;
        let unid_non_currency = is_unidentified_non_currency_item(&item);
        let economy_match = if unid_non_currency || !is_fixed_identity_tradeable_parsed(&item) {
            None
        } else {
            let primary = item.name.split(" — ").next().unwrap_or(&item.name).trim();
            let allow_uniques = item.rarity.eq_ignore_ascii_case("Unique");
            economy.and_then(|db| {
                db.find_fixed_identity(primary, item.base_type.as_deref(), allow_uniques)
                    .cloned()
            })
        };
        let (div_ex, div_c) = economy
            .map(|db| (db.divine_to_exalted, db.divine_to_chaos))
            .unwrap_or((300.0, 25.0));

        if unid_non_currency {
            let default_corrupted = if item.is_corrupted && eval_mode != BaseEvalMode::TrueBase {
                CorruptedFilter::Yes
            } else if item.is_corrupted {
                CorruptedFilter::Yes
            } else if matches!(
                item.category,
                ItemCategory::Currency | ItemCategory::Waystone | ItemCategory::QuestItem
            ) {
                CorruptedFilter::Any
            } else {
                CorruptedFilter::No
            };
            return Self {
                raw_text,
                min_ilvl: item.item_level,
                filter_ilvl: false,
                min_sockets: item.sockets,
                filter_sockets: false,
                filter_dps: false,
                min_dps: None,
                filter_armour: false,
                min_armour: None,
                filter_evasion: false,
                min_evasion: None,
                filter_es: false,
                min_es: None,
                filter_waystone_tier: waystone_tier.is_some(),
                waystone_tier,
                alva_stack_qty: 1,
                item_stack_size,
                corrupted_filter: default_corrupted,
                price_currency: "any".to_string(),
                status: MarketStatusFilter::Available,
                active_preset: Some(FilterPreset::BaseOnly),
                item,
                league,
                core_currency,
                divine_to_exalted: div_ex,
                divine_to_chaos: div_c,
                economy_match: None,
                editor,
                normalized_potential,
                match_potential_dps: false,
                eval_mode,
                pseudo_combine,
                effective_life_rollup,
                stat_filters: Vec::new(),
                trade_result: None,
                is_searching: false,
                request_id: 0,
                error_message: None,
                cached_stat_index: HashMap::new(),
            };
        }

        let effective_stats = compute_effective_stats_for_eval_mode(&raw_text, &item, eval_mode);
        let mut retained_index: HashMap<String, String> = HashMap::new();
        for pseudo_key in [
            "pseudo:+#% total elemental resistance",
            "pseudo:+#% total to all elemental resistances",
            "pseudo:+#% total resistance",
            "pseudo:+#% total to all resistances",
            "pseudo:+# total attributes",
            "pseudo:+# total to all attributes",
            "pseudo:+# total maximum life",
            "pseudo:+#% total to fire resistance",
            "pseudo:+#% total to cold resistance",
            "pseudo:+#% total to lightning resistance",
            "pseudo:+#% total to chaos resistance",
            "pseudo:+# total to strength",
            "pseudo:+# total to dexterity",
            "pseudo:+# total to intelligence",
            "pseudo:#% increased movement speed",
        ] {
            if let Some(v) = stat_index.get(pseudo_key) {
                retained_index.insert(pseudo_key.to_string(), v.clone());
            }
        }

        // Pre-scan raw modifier lines for Alt-Inspect / Ctrl+Alt+C `(min-max)` roll bounds
        // so both priority stats and raw explicit/implicit mod filters display exact percentiles.
        let raw_mod_lines = extract_raw_item_mod_lines(&raw_text);
        let raw_bounds_by_lower: Vec<(String, f64, f64, u8)> = raw_mod_lines
            .iter()
            .filter_map(|raw_mod| {
                let (val, lo, hi) = extract_alt_inspect_roll_bounds(raw_mod)?;
                let pct = compute_roll_percentile(val, lo, hi);
                Some((raw_mod.to_ascii_lowercase(), lo, hi, pct))
            })
            .collect();
        let find_bounds_for_needle = |needle: &str| -> (Option<f64>, Option<f64>, Option<u8>) {
            if let Some((_, lo, hi, pct)) = raw_bounds_by_lower
                .iter()
                .find(|(low, _, _, _)| low.contains(needle))
            {
                (Some(*lo), Some(*hi), Some(*pct))
            } else {
                (None, None, None)
            }
        };

        let mut stat_filters = Vec::new();
        let mut seen_stat_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut seen_templates: std::collections::HashSet<String> = std::collections::HashSet::new();
        let is_unique = item.rarity.eq_ignore_ascii_case("unique");

        let fire_res = effective_stats.get(&StatId::FireRes).copied().unwrap_or(0.0);
        let cold_res = effective_stats.get(&StatId::ColdRes).copied().unwrap_or(0.0);
        let light_res = effective_stats
            .get(&StatId::LightningRes)
            .copied()
            .unwrap_or(0.0);
        let all_ele_res = effective_stats
            .get(&StatId::AllEleRes)
            .copied()
            .unwrap_or(0.0);
        let chaos_res = effective_stats
            .get(&StatId::ChaosRes)
            .copied()
            .unwrap_or(0.0);

        // 1) Smart Pseudo Elemental Resistance Rollup (`pseudo.pseudo_total_elemental_resistance`)
        let ele_res_count = [fire_res, cold_res, light_res, all_ele_res]
            .iter()
            .filter(|&&v| v > 0.0)
            .count();
        let total_ele_val = (fire_res + cold_res + light_res + 3.0 * all_ele_res).max(
            if eval_mode == BaseEvalMode::IncludeAugments {
                item.total_ele_res()
            } else {
                fire_res + cold_res + light_res
            },
        );
        let pseudo_ele_id = if !is_unique && pseudo_combine && ele_res_count >= 2 && total_ele_val > 0.0 {
            stat_index
                .get("pseudo:+#% total elemental resistance")
                .or_else(|| stat_index.get("pseudo:+#% total to all elemental resistances"))
                .cloned()
        } else {
            None
        };
        let has_pseudo_ele_rollup = pseudo_ele_id.is_some();
        if let Some(ele_tid) = pseudo_ele_id {
            seen_stat_ids.insert(ele_tid.clone());
            let min_v = (total_ele_val * 0.80).floor().max(1.0);
            stat_filters.push(TradeStatFilter {
                label: format!("Total Ele Resist: +{total_ele_val:.0}%"),
                trade_stat_id: Some(ele_tid),
                rolled_value: total_ele_val,
                min_value: Some(min_v),
                max_value: None,
                enabled: true,
                is_custom: false,
                roll_min: None,
                roll_max: None,
                roll_pct: None,
            });
        }

        // 2) Smart Pseudo Total Resistance Rollup (`pseudo.pseudo_total_resistance` when Chaos Res > 0)
        let total_all_res = total_ele_val + chaos_res;
        let pseudo_total_res_id =
            if !is_unique && pseudo_combine && chaos_res > 0.0 && total_ele_val > 0.0 {
                stat_index
                    .get("pseudo:+#% total resistance")
                    .or_else(|| stat_index.get("pseudo:+#% total to all resistances"))
                    .cloned()
            } else {
                None
            };
        let auto_enable_total_res = pseudo_total_res_id.is_some() && !has_pseudo_ele_rollup;
        if let Some(tot_res_tid) = pseudo_total_res_id {
            seen_stat_ids.insert(tot_res_tid.clone());
            let min_v = (total_all_res * 0.80).floor().max(1.0);
            stat_filters.push(TradeStatFilter {
                label: format!("Total Resistance: +{total_all_res:.0}%"),
                trade_stat_id: Some(tot_res_tid),
                rolled_value: total_all_res,
                min_value: Some(min_v),
                max_value: None,
                enabled: auto_enable_total_res,
                is_custom: false,
                roll_min: None,
                roll_max: None,
                roll_pct: None,
            });
        }

        // 3) Smart Pseudo Total Attributes Rollup (`Str + Dex + Int + 3 * AllAttr` when >=2 attrs or AllAttr >= 10)
        let str_v = effective_stats
            .get(&StatId::Strength)
            .copied()
            .unwrap_or(0.0);
        let dex_v = effective_stats
            .get(&StatId::Dexterity)
            .copied()
            .unwrap_or(0.0);
        let int_v = effective_stats
            .get(&StatId::Intelligence)
            .copied()
            .unwrap_or(0.0);
        let all_attr = effective_stats
            .get(&StatId::AllAttributes)
            .copied()
            .unwrap_or(0.0);
        let distinct_attr_count = [str_v, dex_v, int_v]
            .iter()
            .filter(|&&v| v > 0.0)
            .count()
            + usize::from(all_attr > 0.0);
        let total_attr_val = str_v + dex_v + int_v + 3.0 * all_attr;
        let pseudo_attr_id = if !is_unique
            && pseudo_combine
            && (distinct_attr_count >= 2 || all_attr >= 10.0)
            && total_attr_val > 0.0
        {
            stat_index
                .get("pseudo:+# total attributes")
                .or_else(|| stat_index.get("pseudo:+# total to all attributes"))
                .cloned()
        } else {
            None
        };
        let has_pseudo_attr_rollup = pseudo_attr_id.is_some();

        // 4) Opt-in `Effective Life` (`MaxLife + 2 * (Str + AllAttr)` at 85% min via `pseudo.pseudo_total_life`)
        let flat_life = effective_stats
            .get(&StatId::MaxLife)
            .copied()
            .unwrap_or(0.0);
        let eff_life_val = flat_life + 2.0 * (str_v + all_attr);
        let use_eff_life = !is_unique
            && effective_life_rollup
            && eff_life_val > 0.0
            && (str_v > 0.0 || all_attr > 0.0);
        if use_eff_life {
            let life_tid = stat_index
                .get("pseudo:+# total maximum life")
                .cloned()
                .or_else(|| {
                    (!stat_index.is_empty()).then(|| "pseudo.pseudo_total_life".to_string())
                });
            if let Some(ref tid) = life_tid {
                seen_stat_ids.insert(tid.clone());
            }
            seen_templates.insert("to maximum life".to_string());
            stat_filters.push(TradeStatFilter {
                label: format!("Effective Life: +{eff_life_val:.0}"),
                trade_stat_id: life_tid,
                rolled_value: eff_life_val,
                min_value: Some((eff_life_val * 0.85).floor().max(1.0)),
                max_value: None,
                enabled: stat_filters.iter().filter(|f| f.enabled).count() < 4,
                is_custom: false,
                roll_min: None,
                roll_max: None,
                roll_pct: None,
            });
        }

        // 5) High-value aggregated stats (preferring pseudo total stats for resists/life/attributes).
        let suppress_indiv_ele = has_pseudo_ele_rollup || auto_enable_total_res;
        let priority_stats = [
            (StatId::MaxLife, "to maximum life", true),
            (StatId::FireRes, "to fire resistance", !suppress_indiv_ele),
            (StatId::ColdRes, "to cold resistance", !suppress_indiv_ele),
            (StatId::LightningRes, "to lightning resistance", !suppress_indiv_ele),
            (StatId::ChaosRes, "to chaos resistance", !auto_enable_total_res),
            (StatId::MovementSpeed, "increased movement speed", true),
            (StatId::Spirit, "to spirit", true),
            (StatId::MeleeLevels, "to level of all melee skills", true),
            (StatId::FireSkillLevels, "to level of all fire skills", true),
            (StatId::AllSkillLevels, "to level of all skills", true),
            (StatId::EleDamageWithAttacks, "increased elemental damage with attacks", true),
            (StatId::CastSpeed, "increased cast speed", true),
            (StatId::SpellDamage, "increased spell damage", true),
            (StatId::Strength, "to strength", false),
            (StatId::Dexterity, "to dexterity", false),
            (StatId::Intelligence, "to intelligence", false),
            (StatId::AttackSpeed, "increased attack speed", false),
            (StatId::CritChance, "increased critical hit chance", false),
            (StatId::CritDamageBonus, "increased critical damage bonus", false),
            (StatId::LifeRegen, "life regeneration per second", false),
            (StatId::ManaRegen, "increased mana regeneration rate", false),
            (StatId::ItemRarity, "increased rarity of items found", false),
            (StatId::StunBuildup, "increased stun buildup", false),
            (StatId::LifeOnKill, "life per enemy killed", false),
            (StatId::ManaOnKill, "mana per enemy killed", false),
        ];

        let item_scope = StatScopeHint::from_item(&item);
        for (sid, needle, default_on) in priority_stats {
            if use_eff_life && sid == StatId::MaxLife {
                continue;
            }
            if let Some(&val) = effective_stats.get(&sid) {
                if val > 0.0 {
                    let trade_id =
                        lookup_trade_stat_id_for_scope(stat_index, sid, needle, item_scope);
                    if let Some(ref tid) = trade_id {
                        seen_stat_ids.insert(tid.clone());
                        retained_index.insert(format!("explicit:# {needle}"), tid.clone());
                    }
                    seen_templates.insert(needle.to_string());
                    // Default stat range: -20% below rolled value (rounded down).
                    let min_v = ((val * 0.80).floor()).max(1.0);
                    let (roll_min, roll_max, roll_pct) = find_bounds_for_needle(needle);
                    stat_filters.push(TradeStatFilter {
                        label: format!("{}: {}", sid.label(), sid.format_val(val)),
                        trade_stat_id: trade_id,
                        rolled_value: val,
                        min_value: Some(min_v),
                        max_value: None,
                        enabled: default_on && stat_filters.iter().filter(|f| f.enabled).count() < 4,
                        is_custom: false,
                        roll_min,
                        roll_max,
                        roll_pct,
                    });
                }
            }
        }

        if let Some(attr_tid) = pseudo_attr_id {
            seen_stat_ids.insert(attr_tid.clone());
            let min_v = (total_attr_val * 0.80).floor().max(1.0);
            let enable_attr =
                has_pseudo_attr_rollup && stat_filters.iter().filter(|f| f.enabled).count() < 4;
            stat_filters.push(TradeStatFilter {
                label: format!("Total Attributes: +{total_attr_val:.0}"),
                trade_stat_id: Some(attr_tid),
                rolled_value: total_attr_val,
                min_value: Some(min_v),
                max_value: None,
                enabled: enable_attr,
                is_custom: false,
                roll_min: None,
                roll_max: None,
                roll_pct: None,
            });
        }

        // 6) Walk EVERY real modifier line on the hovered item (explicit, implicit, fractured, corrupt, rune)
        //    honoring `BaseEvalMode` so socketed `(rune)` / `(enchant)` lines NEVER inflate `TrueBase`!
        let mut pending_corrupt_indices: Vec<usize> = Vec::new();
        for raw_mod in raw_mod_lines {
            let line_roll_bounds = extract_alt_inspect_roll_bounds(&raw_mod);
            let (clean_line, origin) = classify_raw_mod_line(&raw_mod, item.is_corrupted);
            if clean_line.is_empty() {
                continue;
            }
            if matches!(origin, RawModOrigin::Rune | RawModOrigin::Enchant)
                && eval_mode != BaseEvalMode::IncludeAugments
            {
                continue;
            }

            let is_implicit = matches!(
                origin,
                RawModOrigin::Implicit | RawModOrigin::CorruptImplicit
            );
            let (template, nums) = normalize_mod_line_to_template(&clean_line);
            if template.len() < 4 {
                continue;
            }
            // Skip lines already covered by priority stats above unless this is a dedicated Vaal `[Corrupt]` implicit!
            if origin != RawModOrigin::CorruptImplicit
                && seen_templates.iter().any(|needle| {
                    template == format!("# {needle}")
                        || template == format!("#% {needle}")
                        || template == format!("+# {needle}")
                        || template == format!("+#% {needle}")
                        || (needle == "life regeneration per second"
                            && (template == "# life regeneration per second"
                                || template.starts_with("regenerate # life per second")))
                })
            {
                continue;
            }
            if origin != RawModOrigin::CorruptImplicit && seen_templates.contains(&template) {
                continue;
            }

            let (trade_id, inverted) = match lookup_exact_mod_template_for_item_with_sign(
                stat_index,
                &template,
                is_implicit,
                &item,
            )
            .or_else(|| {
                stat_index
                    .get(&format!("enchant:{template}"))
                    .or_else(|| stat_index.get(&format!("enchant:+{template}")))
                    .cloned()
                    .map(|id| (id, false))
            }) {
                Some((id, inv)) => (Some(id), inv),
                None => (None, false),
            };
            if let Some(ref tid) = trade_id {
                let dom = if is_implicit { "implicit" } else { "explicit" };
                retained_index.insert(format!("{dom}:{template}"), tid.clone());
                if origin != RawModOrigin::CorruptImplicit && seen_stat_ids.contains(tid) {
                    continue;
                }
                seen_stat_ids.insert(tid.clone());
            } else if !stat_index.is_empty() {
                // When the full Trade2 stat index is loaded, skip non-mod flavor/metadata text
                // that doesn't match any official Trade2 stat.
                continue;
            }
            seen_templates.insert(template.clone());

            let raw_rolled = if nums.len() >= 2 {
                ((nums[0] + nums[1]) / 2.0).round()
            } else if nums.len() == 1 {
                nums[0]
            } else {
                0.0
            };
            let rolled = if inverted { -raw_rolled } else { raw_rolled };
            let min_v = if origin == RawModOrigin::CorruptImplicit {
                if rolled > 0.0 {
                    Some(rolled.floor().max(1.0))
                } else {
                    None
                }
            } else if rolled > 0.0 {
                Some((rolled * 0.80).floor().max(1.0))
            } else if rolled < 0.0 {
                Some(rolled.floor())
            } else {
                None
            };
            let label = match origin {
                RawModOrigin::CorruptImplicit => {
                    let base_lbl = shorten_mod_filter_label(&clean_line, false);
                    format!("[Corrupt] {base_lbl}")
                }
                RawModOrigin::Rune => {
                    let base_lbl = shorten_mod_filter_label(&clean_line, false);
                    format!("[Rune] {base_lbl}")
                }
                RawModOrigin::Enchant => {
                    let base_lbl = shorten_mod_filter_label(&clean_line, false);
                    format!("[Ench] {base_lbl}")
                }
                _ => shorten_mod_filter_label(&clean_line, is_implicit),
            };
            // Auto-enable high-value non-implicit skill-level explicit mods on non-Uniques when < 4 priority filters are active.
            let auto_enable_skill_lvl = !is_unique
                && !is_implicit
                && rolled > 0.0
                && trade_id.is_some()
                && template.contains("to level of all ")
                && template.contains(" skill")
                && stat_filters.iter().filter(|f| f.enabled).count() < 4;
            let (roll_min, roll_max, roll_pct) = match line_roll_bounds {
                Some((v, lo, hi)) => (Some(lo), Some(hi), Some(compute_roll_percentile(v, lo, hi))),
                None => (None, None, None),
            };
            let idx_pushed = stat_filters.len();
            stat_filters.push(TradeStatFilter {
                label,
                trade_stat_id: trade_id,
                rolled_value: rolled,
                min_value: min_v,
                max_value: None,
                enabled: auto_enable_skill_lvl,
                is_custom: false,
                roll_min,
                roll_max,
                roll_pct,
            });
            if origin == RawModOrigin::CorruptImplicit {
                pending_corrupt_indices.push(idx_pushed);
            }
        }

        // Belt Charm Slots property (`Charm Slots: 2 (augmented)`): surface as a filterable stat
        // even when PoE2 prints it in the belt header instead of repeating a `Has # Charm Slots` line.
        if item.slot == "Belt" {
            if let Some(&slots) = effective_stats.get(&StatId::CharmSlots) {
                if slots >= 1.0 {
                    let already_has_charm_slot = stat_filters.iter().any(|f| {
                        let low = f.label.to_ascii_lowercase();
                        low.contains("charm slot")
                            || matches!(
                                f.trade_stat_id.as_deref(),
                                Some(
                                    "explicit.stat_2582079000"
                                        | "implicit.stat_1416292992"
                                        | "explicit.stat_554899692"
                                )
                            )
                    });
                    if !already_has_charm_slot {
                        let trade_id = lookup_exact_mod_template(
                            stat_index,
                            "has # charm slot",
                            true,
                        );
                        if let Some(ref tid) = trade_id {
                            retained_index.insert("implicit:has # charm slot".to_string(), tid.clone());
                        }
                        if trade_id.is_some() || stat_index.is_empty() {
                            stat_filters.push(TradeStatFilter {
                                label: format!(
                                    "Has {:.0} Charm Slot{}",
                                    slots,
                                    if slots > 1.0 { "s" } else { "" }
                                ),
                                trade_stat_id: trade_id,
                                rolled_value: slots,
                                min_value: Some(slots.floor()),
                                max_value: None,
                                enabled: false,
                                is_custom: false,
                                roll_min: None,
                                roll_max: None,
                                roll_pct: None,
                            });
                        }
                    }
                }
            }
        }

        // For Unique items whose value depends heavily on exact unique roll values (e.g. Ingenuity
        // 30%/30% ring bonuses and Charm Slots), auto-enable up to 3 primary positive explicit rolls.
        if is_unique && !stat_filters.iter().any(|f| f.enabled) {
            let is_drawback_label = |lbl: &str| {
                let low = lbl.to_ascii_lowercase();
                low.contains("red.")
                    || low.contains("reduced")
                    || low.contains("less ")
                    || low.contains("cannot")
                    || low.starts_with('-')
            };
            let mut enabled_unique_rolls = 0usize;
            for f in &mut stat_filters {
                if enabled_unique_rolls >= 3 {
                    break;
                }
                let is_charm_slot = f.label.to_ascii_lowercase().contains("charm slot");
                if (f.label.starts_with("[Imp]") || f.label.starts_with("[Corrupt]"))
                    && !is_charm_slot
                {
                    continue;
                }
                if is_charm_slot && f.rolled_value < 2.0 {
                    continue;
                }
                if f.trade_stat_id.is_some()
                    && f.rolled_value > 0.0
                    && !is_drawback_label(&f.label)
                {
                    f.min_value = Some(f.rolled_value.floor().max(1.0));
                    f.enabled = true;
                    enabled_unique_rolls += 1;
                }
            }
            // Fall back to positive implicits only when no explicit unique rolls matched.
            if enabled_unique_rolls == 0 {
                for f in &mut stat_filters {
                    if enabled_unique_rolls >= 2 {
                        break;
                    }
                    if f.label.starts_with("[Corrupt]") {
                        continue;
                    }
                    if f.trade_stat_id.is_some()
                        && f.rolled_value > 0.0
                        && !is_drawback_label(&f.label)
                    {
                        f.min_value = Some(f.rolled_value.floor().max(1.0));
                        f.enabled = true;
                        enabled_unique_rolls += 1;
                    }
                }
            }
        }

        // Auto-enable high-value Vaal corrupted implicit filters (`+Skill Level`, `+Spirit`, `+Max Res`,
        // `+Additional Arrow/Proj`) whenever `eval_mode == BaseEvalMode::IncludeCorruptImplicit` —
        // even on corrupted Uniques where `[Imp]` filters were previously skipped!
        if eval_mode == BaseEvalMode::IncludeCorruptImplicit {
            for idx_c in pending_corrupt_indices {
                if let Some(cf) = stat_filters
                    .get_mut(idx_c)
                    .filter(|cf| cf.trade_stat_id.is_some() || stat_index.is_empty())
                {
                    cf.enabled = true;
                }
            }
        }

        // Precursor Tablet & Waystone smart mod-value presets: auto-enable high-value endgame
        // mapping modifiers at -15% min roll!
        let is_ws_or_tablet = is_waystone_or_tablet_item(&item);
        if is_ws_or_tablet && !is_unique {
            let mut enabled_map_mods = 0usize;
            for f in &mut stat_filters {
                if enabled_map_mods >= 4 {
                    f.enabled = false;
                    continue;
                }
                if is_smart_tablet_or_waystone_filter(f) {
                    if f.rolled_value > 0.0 {
                        f.min_value = Some((f.rolled_value * 0.85).floor().max(1.0));
                    }
                    f.enabled = true;
                    enabled_map_mods += 1;
                } else {
                    f.enabled = false;
                }
            }
        }

        let dps = effective_stats.get(&StatId::TotalDps).copied();
        let filter_dps = item.slot == "Weapon" && dps.map(|d| d > 20.0).unwrap_or(false);
        let min_dps = dps.map(|d| (d * 0.85).floor());

        let default_corrupted = if item.is_corrupted {
            if eval_mode == BaseEvalMode::TrueBase && !pending_corrupt_found(&raw_text) {
                CorruptedFilter::Yes
            } else if eval_mode == BaseEvalMode::TrueBase {
                CorruptedFilter::No
            } else {
                CorruptedFilter::Yes
            }
        } else if matches!(
            item.category,
            ItemCategory::Currency | ItemCategory::Waystone | ItemCategory::QuestItem
        ) {
            CorruptedFilter::Any
        } else {
            CorruptedFilter::No
        };

        Self {
            raw_text,
            min_ilvl: item.item_level,
            filter_ilvl: false,
            min_sockets: item.sockets,
            filter_sockets: false,
            filter_dps,
            min_dps,
            filter_armour: false,
            min_armour: None,
            filter_evasion: false,
            min_evasion: None,
            filter_es: false,
            min_es: None,
            filter_waystone_tier: is_ws_or_tablet && waystone_tier.is_some(),
            waystone_tier,
            alva_stack_qty: 1,
            item_stack_size,
            corrupted_filter: default_corrupted,
            price_currency: "any".to_string(),
            status: MarketStatusFilter::Available,
            active_preset: Some(FilterPreset::Smart),
            item,
            league,
            core_currency,
            divine_to_exalted: div_ex,
            divine_to_chaos: div_c,
            economy_match,
            editor,
            normalized_potential,
            match_potential_dps: false,
            eval_mode,
            pseudo_combine,
            effective_life_rollup,
            stat_filters,
            trade_result: None,
            is_searching: false,
            request_id: 0,
            error_message: None,
            cached_stat_index: retained_index,
        }
    }

    /// Toggle "Match Potential" mode on weapons & armour:
    /// - When ON: shifts the active DPS or Armour/Evasion/ES minimum filter to `85%` of `Q20 + max Iron Runes` potential.
    /// - When OFF: restores current-stat DPS / clears synthetic potential defense floors.
    #[allow(dead_code)]
    pub fn toggle_match_potential_dps(&mut self) -> bool {
        self.match_potential_dps = !self.match_potential_dps;
        if self.match_potential_dps {
            if let Some(ref pot) = self.normalized_potential {
                if pot.max_potential_dps > 1.0 {
                    self.filter_dps = true;
                    self.min_dps = Some((pot.max_potential_dps * 0.85).floor().max(1.0));
                } else if pot.max_potential_def > 1.0 && pot.current_def > 0.0 {
                    let scale = pot.max_potential_def / pot.current_def;
                    let ar = self.item.stats.get(&StatId::Armour).copied().unwrap_or(0.0);
                    let ev = self.item.stats.get(&StatId::Evasion).copied().unwrap_or(0.0);
                    let es = self
                        .item
                        .stats
                        .get(&StatId::EnergyShield)
                        .copied()
                        .unwrap_or(0.0);
                    if ar > 1.0 {
                        self.filter_armour = true;
                        self.min_armour = Some(((ar * scale) * 0.85).floor().max(1.0) as u32);
                    }
                    if ev > 1.0 {
                        self.filter_evasion = true;
                        self.min_evasion = Some(((ev * scale) * 0.85).floor().max(1.0) as u32);
                    }
                    if es > 1.0 {
                        self.filter_es = true;
                        self.min_es = Some(((es * scale) * 0.85).floor().max(1.0) as u32);
                    }
                }
            }
        } else {
            let dps = self.item.stats.get(&StatId::TotalDps).copied();
            self.filter_dps = self.item.slot == "Weapon" && dps.map(|d| d > 20.0).unwrap_or(false);
            self.min_dps = dps.map(|d| (d * 0.85).floor());
            self.filter_armour = false;
            self.min_armour = None;
            self.filter_evasion = false;
            self.min_evasion = None;
            self.filter_es = false;
            self.min_es = None;
        }
        self.match_potential_dps
    }

    /// Available Alva Currency Exchange stack multiplier choices (`1`, `10`, `20`, plus hovered stack size if > 1).
    #[allow(dead_code)]
    pub fn alva_stack_presets(&self) -> Vec<u32> {
        let mut opts = vec![1u32, 10, 20];
        if let Some(sz) = self.item_stack_size.filter(|&n| n > 1) {
            if !opts.contains(&sz) {
                opts.push(sz);
            }
        }
        opts.sort_unstable();
        opts
    }

    /// Cycle `alva_stack_qty` cleanly across `1`, `10`, `20`, and the hovered item's stack size.
    #[allow(dead_code)]
    pub fn cycle_alva_stack_qty(&mut self) -> u32 {
        let opts = self.alva_stack_presets();
        let next = match opts.iter().position(|&q| q == self.alva_stack_qty) {
            Some(pos) => opts[(pos + 1) % opts.len()],
            None => opts[0],
        };
        self.alva_stack_qty = next;
        next
    }

    #[allow(dead_code)]
    pub fn set_alva_stack_qty(&mut self, qty: u32) {
        self.alva_stack_qty = qty.max(1);
    }

    /// Compute an Alva / Faustus Currency Exchange dual-quote (stack total, estimated Gold fee,
    /// market liquidity tier, and bulk premium hint) for stackable currencies/materials.
    #[allow(dead_code)]
    pub fn alva_quote(&self, eco: Option<&EconomyDatabase>) -> Option<AlvaQuoteSummary> {
        if is_unidentified_non_currency_item(&self.item) {
            return None;
        }
        let eco_item = self.economy_match.as_ref().or_else(|| {
            let primary = self
                .item
                .name
                .split(" — ")
                .next()
                .unwrap_or(&self.item.name)
                .trim();
            let allow_uniques = self.item.rarity.eq_ignore_ascii_case("Unique");
            eco.and_then(|db| {
                db.find_fixed_identity(primary, self.item.base_type.as_deref(), allow_uniques)
            })
        })?;
        // Only surface Alva Currency Exchange quotes for stackable / exchange-traded categories
        let cat_low = eco_item.category.to_ascii_lowercase();
        let is_exchange_cat = self.item.category == ItemCategory::Currency
            || self.item_stack_size.is_some()
            || cat_low.contains("currency")
            || cat_low.contains("rune")
            || cat_low.contains("soul core")
            || cat_low.contains("omen")
            || cat_low.contains("emotion")
            || cat_low.contains("essence")
            || cat_low.contains("catalyst")
            || cat_low.contains("fragment")
            || cat_low.contains("splinter")
            || cat_low.contains("breach")
            || cat_low.contains("delirium")
            || cat_low.contains("expedition")
            || cat_low.contains("ritual");
        if !is_exchange_cat || !eco_item.primary_value_div.is_finite() || eco_item.primary_value_div <= 0.0 {
            return None;
        }

        let div_to_ex = eco
            .map(|db| db.divine_to_exalted)
            .filter(|v| v.is_finite() && *v > 1.0)
            .unwrap_or(self.divine_to_exalted);
        let div_to_chaos = eco
            .map(|db| db.divine_to_chaos)
            .filter(|v| v.is_finite() && *v > 1.0)
            .unwrap_or(self.divine_to_chaos);

        let qty = self.alva_stack_qty.max(1);
        let unit_value_div = eco_item.primary_value_div;
        let total_div = unit_value_div * qty as f64;
        let formatted_total =
            format_div_value(total_div, &self.core_currency, div_to_ex, div_to_chaos);
        let total_price_label = if qty > 1 {
            format!("{qty}× = {formatted_total}")
        } else {
            formatted_total
        };

        let fee_per_unit =
            estimate_alva_gold_fee_per_unit(&eco_item.name, &eco_item.category, unit_value_div);
        let est_gold_fee = fee_per_unit.saturating_mul(qty as u64);

        let (liquidity_label, is_high_liquidity) = if eco_item.volume_div >= 100.0 {
            ("High Liquidity", true)
        } else if eco_item.volume_div >= 15.0 {
            ("Moderate Liquidity", true)
        } else {
            ("Thin Book — Check Trade2", false)
        };

        let bulk_note = if qty >= 10 {
            Some(format!(
                "Alva instant swap (~{} Gold) · Bulk {qty}× lots often carry +10–20% on Trade2",
                est_gold_fee
            ))
        } else if eco_item.max_volume_rate > 0.0 && !eco_item.max_volume_currency.is_empty() {
            Some(format!(
                "Top Alva pair: {:.2} {}/ea · ~{} Gold fee",
                eco_item.max_volume_rate, eco_item.max_volume_currency, est_gold_fee
            ))
        } else {
            Some(format!("Est. Alva swap fee: ~{} Gold", est_gold_fee))
        };

        Some(AlvaQuoteSummary {
            unit_value_div,
            stack_qty: qty,
            total_price_label,
            est_gold_fee,
            liquidity_label,
            is_high_liquidity,
            bulk_note,
        })
    }

    /// Rebuild stat filters when `stat_index` finishes loading after an early Ctrl+D check,
    /// preserving any custom user-added stat filters while restoring official Trade2 stat IDs
    /// and auto-enabled Unique primary roll filters. If only some filters are missing IDs
    /// (e.g. a custom stat was added before hydration), fill only the missing IDs in-place
    /// without discarding user toggles or min/max tweaks.
    pub fn hydrate_missing_stat_ids(&mut self, stat_index: &HashMap<String, String>) -> bool {
        if stat_index.is_empty() {
            return false;
        }
        let non_custom_missing = self
            .stat_filters
            .iter()
            .filter(|f| !f.is_custom && f.trade_stat_id.is_none())
            .count();
        if non_custom_missing == 0 {
            return false;
        }
        let all_non_custom_missing = self
            .stat_filters
            .iter()
            .filter(|f| !f.is_custom)
            .all(|f| f.trade_stat_id.is_none());
        let rebuilt = Self::build_with_options(
            self.raw_text.clone(),
            self.item.clone(),
            self.league.clone(),
            self.core_currency.clone(),
            None,
            stat_index,
            self.eval_mode,
            self.pseudo_combine,
            self.effective_life_rollup,
        );
        self.cached_stat_index = rebuilt.cached_stat_index.clone();
        if all_non_custom_missing {
            let custom: Vec<TradeStatFilter> = self
                .stat_filters
                .iter()
                .filter(|f| f.is_custom)
                .cloned()
                .collect();
            let mut next = custom;
            next.extend(rebuilt.stat_filters);
            self.stat_filters = next;
            return true;
        }
        let mut hydrated_any = false;
        for f in &mut self.stat_filters {
            if f.is_custom || f.trade_stat_id.is_some() {
                continue;
            }
            if let Some(src) = rebuilt
                .stat_filters
                .iter()
                .find(|r| r.label.eq_ignore_ascii_case(&f.label) && r.trade_stat_id.is_some())
            {
                f.trade_stat_id = src.trade_stat_id.clone();
                hydrated_any = true;
            }
        }
        hydrated_any
    }

    /// Re-evaluate `stat_filters` and `corrupted_filter` under `mode` (`TrueBase`, `IncludeAugments`,
    /// or `IncludeCorruptImplicit`), preserving custom user-added filters.
    #[allow(dead_code)]
    pub fn set_eval_mode(&mut self, mode: BaseEvalMode, stat_index: &HashMap<String, String>) {
        let custom: Vec<TradeStatFilter> = self
            .stat_filters
            .iter()
            .filter(|f| f.is_custom)
            .cloned()
            .collect();
        let effective_idx = if stat_index.is_empty() {
            &self.cached_stat_index
        } else {
            stat_index
        };
        let rebuilt = Self::build_with_options(
            self.raw_text.clone(),
            self.item.clone(),
            self.league.clone(),
            self.core_currency.clone(),
            None,
            effective_idx,
            mode,
            self.pseudo_combine,
            self.effective_life_rollup,
        );
        self.eval_mode = mode;
        self.corrupted_filter = if mode == BaseEvalMode::TrueBase && self.item.is_corrupted {
            CorruptedFilter::No
        } else {
            rebuilt.corrupted_filter
        };
        if !rebuilt.cached_stat_index.is_empty() {
            self.cached_stat_index.extend(rebuilt.cached_stat_index);
        }
        let mut next = custom;
        next.extend(rebuilt.stat_filters);
        self.stat_filters = next;
    }

    /// Zero-argument `BaseEvalMode` switcher using cached Trade2 stat IDs (`<15 µs`).
    #[allow(dead_code)]
    pub fn apply_eval_mode(&mut self, mode: BaseEvalMode) {
        let snap = self.cached_stat_index.clone();
        self.set_eval_mode(mode, &snap);
    }

    /// Cycle across `TrueBase` <-> `IncludeAugments` (and `IncludeCorruptImplicit` on corrupted items).
    #[allow(dead_code)]
    pub fn cycle_eval_mode(&mut self) -> BaseEvalMode {
        let next = self.eval_mode.cycle(self.item.is_corrupted);
        self.apply_eval_mode(next);
        next
    }

    /// 1-click `True Base` masthead toggle: flips between `TrueBase` (clean uncorrupted/un-runed base)
    /// and `IncludeCorruptImplicit` (on corrupted items) or `IncludeAugments` (on socketed/enchanted items).
    #[allow(dead_code)]
    pub fn toggle_true_base(&mut self) -> BaseEvalMode {
        let next = if self.eval_mode == BaseEvalMode::TrueBase {
            if self.item.is_corrupted && pending_corrupt_found(&self.raw_text) {
                BaseEvalMode::IncludeCorruptImplicit
            } else {
                BaseEvalMode::IncludeAugments
            }
        } else {
            BaseEvalMode::TrueBase
        };
        self.apply_eval_mode(next);
        next
    }

    /// Toggle opt-in `Effective Life` (`MaxLife + 2*(Str + AllAttr)` at `85%` min via `pseudo.pseudo_total_life`).
    #[allow(dead_code)]
    pub fn toggle_effective_life_rollup(&mut self) -> bool {
        self.effective_life_rollup = !self.effective_life_rollup;
        let snap = self.cached_stat_index.clone();
        self.set_eval_mode(self.eval_mode, &snap);
        self.effective_life_rollup
    }

    /// 1-click flip between `Total Ele Resist` + separate `Chaos Res` vs unified `Total Resistance` (`Ele + Chaos`).
    #[allow(dead_code)]
    pub fn toggle_total_resistance_rollup(&mut self) -> bool {
        let Some(tot_idx) = self.stat_filters.iter().position(|f| {
            f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_resistance")
                || f.label.starts_with("Total Resistance:")
        }) else {
            return false;
        };
        let next_on = !self.stat_filters[tot_idx].enabled;
        self.stat_filters[tot_idx].enabled = next_on;
        for f in &mut self.stat_filters {
            if matches!(
                f.trade_stat_id.as_deref(),
                Some(
                    "pseudo.pseudo_total_elemental_resistance"
                        | "pseudo.pseudo_total_chaos_resistance"
                )
            ) || f.label.starts_with("Total Ele Resist:")
                || f.label.starts_with("Chaos Res:")
            {
                f.enabled = !next_on;
            }
        }
        next_on
    }

    pub fn cycle_price_currency(&mut self) {
        self.price_currency = match self.price_currency.as_str() {
            "any" | "" => "divine".to_string(),
            "divine" => "exalted".to_string(),
            "exalted" => "chaos".to_string(),
            _ => "any".to_string(),
        };
    }

    pub fn short_price_currency(&self) -> &'static str {
        match self.price_currency.as_str() {
            "divine" => "div",
            "exalted" => "ex",
            "chaos" => "chaos",
            _ => "Any",
        }
    }

    pub fn adjust_filter_min(&mut self, idx: usize, delta: f64) {
        if let Some(f) = self.stat_filters.get_mut(idx) {
            if f.is_custom {
                let cur = f.min_value.unwrap_or(0.0);
                let next = cur + delta;
                if next <= 0.0 {
                    f.min_value = None;
                } else {
                    f.min_value = Some(next);
                }
            } else if f.rolled_value < 0.0 {
                let cur = f.min_value.unwrap_or(f.rolled_value);
                f.min_value = Some(cur + delta);
            } else {
                let cur = f.min_value.unwrap_or(f.rolled_value);
                f.min_value = Some((cur + delta).max(1.0));
            }
        }
    }

    /// Add a user-searched custom Path of Exile 2 stat option directly to this item's Price Check filters!
    pub fn add_custom_stat(&mut self, trade_stat_id: String, group: &str, label: String) -> usize {
        if let Some(pos) = self
            .stat_filters
            .iter()
            .position(|f| f.trade_stat_id.as_deref() == Some(trade_stat_id.as_str()))
        {
            self.stat_filters[pos].enabled = true;
            return pos;
        }
        let clean_lbl = if group.eq_ignore_ascii_case("implicit") {
            format!("[Imp] {label}")
        } else {
            label
        };
        self.stat_filters.insert(
            0,
            TradeStatFilter {
                label: clean_lbl,
                trade_stat_id: Some(trade_stat_id),
                rolled_value: 0.0,
                min_value: None,
                max_value: None,
                enabled: true,
                is_custom: true,
                roll_min: None,
                roll_max: None,
                roll_pct: None,
            },
        );
        0
    }

    pub fn remove_stat_filter(&mut self, idx: usize) {
        if idx < self.stat_filters.len() {
            self.stat_filters.remove(idx);
        }
    }

    /// 1-click filter presets: Smart (-20% top stats, -10% on Uniques), Strict (-10% / exact on Uniques), Base Only, or Clear.
    pub fn apply_preset(&mut self, preset: FilterPreset) {
        self.active_preset = Some(preset);
        let is_unique = self.item.rarity.eq_ignore_ascii_case("unique");
        let is_ws_or_tablet = is_waystone_or_tablet_item(&self.item);
        let has_ele_rollup = self.stat_filters.iter().any(|f| {
            f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_elemental_resistance")
                && !f.is_custom
        });
        match preset {
            FilterPreset::Smart => {
                self.filter_ilvl = false;
                self.filter_sockets = false;
                self.filter_waystone_tier = is_ws_or_tablet && self.waystone_tier.is_some();
                self.filter_dps =
                    self.item.slot == "Weapon" && self.min_dps.map(|d| d > 20.0).unwrap_or(false);
                let mult = if is_unique {
                    0.90
                } else if is_ws_or_tablet {
                    0.85
                } else {
                    0.80
                };
                let mut enabled_non_custom = 0usize;
                for f in self.stat_filters.iter_mut() {
                    if !f.is_custom && f.rolled_value > 0.0 {
                        f.min_value = Some((f.rolled_value * mult).floor().max(1.0));
                    }
                    let is_indiv_ele = has_ele_rollup
                        && matches!(
                            f.trade_stat_id.as_deref(),
                            Some(
                                "pseudo.pseudo_total_fire_resistance"
                                    | "pseudo.pseudo_total_cold_resistance"
                                    | "pseudo.pseudo_total_lightning_resistance"
                            )
                        );
                    if f.is_custom {
                        f.enabled = true;
                    } else if is_ws_or_tablet && !is_unique {
                        if enabled_non_custom < 4 && is_smart_tablet_or_waystone_filter(f) {
                            f.enabled = true;
                            enabled_non_custom += 1;
                        } else {
                            f.enabled = false;
                        }
                    } else if is_unique {
                        let is_charm_slot = f.label.to_ascii_lowercase().contains("charm slot");
                        let is_drawback = f.rolled_value < 0.0
                            || f.label.to_ascii_lowercase().contains("red.")
                            || f.label.to_ascii_lowercase().contains("reduced")
                            || f.label.to_ascii_lowercase().contains("less ")
                            || f.label.to_ascii_lowercase().contains("cannot");
                        let skip_imp = f.label.starts_with("[Imp]") && !is_charm_slot;
                        let skip_low_charm = is_charm_slot && f.rolled_value < 2.0;
                        if !is_indiv_ele
                            && !is_drawback
                            && !skip_imp
                            && !skip_low_charm
                            && enabled_non_custom < 3
                            && f.rolled_value > 0.0
                        {
                            f.enabled = true;
                            enabled_non_custom += 1;
                        } else {
                            f.enabled = false;
                        }
                    } else if !is_indiv_ele
                        && enabled_non_custom < 4
                        && f.rolled_value > 0.0
                        && is_smart_high_value_filter(f)
                    {
                        f.enabled = true;
                        enabled_non_custom += 1;
                    } else {
                        f.enabled = false;
                    }
                }
                // If a non-Unique rolled fewer than 2 high-value stats (e.g. a chest with only
                // 1 resist + local armour mods), enable at most 1 non-implicit explicit fallback
                // so Smart stays comparable without over-constraining into 0 matches.
                if !is_unique && enabled_non_custom < 2 {
                    for f in self.stat_filters.iter_mut() {
                        if enabled_non_custom >= 2 {
                            break;
                        }
                        if f.enabled || f.is_custom || f.rolled_value <= 0.0 {
                            continue;
                        }
                        if f.label.starts_with("[Imp]") || is_niche_low_signal_filter(f) {
                            continue;
                        }
                        let is_indiv_ele = has_ele_rollup
                            && matches!(
                                f.trade_stat_id.as_deref(),
                                Some(
                                    "pseudo.pseudo_total_fire_resistance"
                                        | "pseudo.pseudo_total_cold_resistance"
                                        | "pseudo.pseudo_total_lightning_resistance"
                                )
                            );
                        if !is_indiv_ele && f.trade_stat_id.is_some() {
                            f.enabled = true;
                            enabled_non_custom += 1;
                        }
                    }
                }
            }
            FilterPreset::Strict => {
                self.filter_ilvl = self.min_ilvl.is_some();
                self.filter_sockets = self.min_sockets.map(|s| s > 0).unwrap_or(false);
                self.filter_dps = self.item.slot == "Weapon" && self.min_dps.is_some();
                let mult = if is_unique { 1.0 } else { 0.90 };
                for f in &mut self.stat_filters {
                    if !f.is_custom && f.rolled_value > 0.0 {
                        f.min_value = Some((f.rolled_value * mult).floor().max(1.0));
                    }
                    let is_synth_rollup = !f.is_custom
                        && ((has_ele_rollup
                            && f.trade_stat_id.as_deref()
                                == Some("pseudo.pseudo_total_elemental_resistance"))
                            || matches!(
                                f.trade_stat_id.as_deref(),
                                Some(
                                    "pseudo.pseudo_total_resistance"
                                        | "pseudo.pseudo_total_attributes"
                                )
                            ));
                    f.enabled = !is_synth_rollup;
                }
            }
            FilterPreset::BaseOnly => {
                self.filter_ilvl = self.min_ilvl.is_some();
                self.filter_sockets = self.min_sockets.map(|s| s > 0).unwrap_or(false);
                self.filter_dps = false;
                for f in &mut self.stat_filters {
                    f.enabled = false;
                }
            }
            FilterPreset::Clear => {
                self.filter_ilvl = false;
                self.filter_sockets = false;
                self.filter_dps = false;
                self.corrupted_filter = CorruptedFilter::Any;
                self.price_currency = "any".to_string();
                for f in &mut self.stat_filters {
                    f.enabled = false;
                }
            }
        }
    }

    /// One-click progressive relaxation for 0-match Price Checks: loosens the tightest active
    /// constraint one step at a time and returns a plain-English summary of what was relaxed.
    #[allow(dead_code)]
    pub fn broaden_filters(&mut self) -> Option<String> {
        self.active_preset = None;
        if self.filter_ilvl || self.filter_sockets {
            let mut removed = Vec::new();
            if self.filter_ilvl {
                self.filter_ilvl = false;
                removed.push("iLvl");
            }
            if self.filter_sockets {
                self.filter_sockets = false;
                removed.push("Sockets");
            }
            return Some(format!("Removed {} filter", removed.join(" + ")));
        }
        if self.status == MarketStatusFilter::InstantBuyout
            || self.status == MarketStatusFilter::OnlineLeague
            || self.status == MarketStatusFilter::Online
        {
            self.status = MarketStatusFilter::Available;
            return Some("Switched status to Buyout + In Person".to_string());
        }
        if self.price_currency != "any" && !self.price_currency.is_empty() {
            self.price_currency = "any".to_string();
            return Some("Cleared currency filter".to_string());
        }
        let enabled_indices: Vec<usize> = self
            .stat_filters
            .iter()
            .enumerate()
            .filter(|(_, f)| f.enabled)
            .map(|(i, _)| i)
            .collect();
        if enabled_indices.len() > 2 {
            // Drop implicits / niche / lower-priority filters first so the top 2 core mods remain.
            let mut ranked = enabled_indices;
            ranked.sort_by_key(|&i| {
                let f = &self.stat_filters[i];
                let tier = if f.is_custom {
                    0u8
                } else if is_smart_high_value_filter(f) {
                    1u8
                } else if f.label.starts_with("[Imp]") || is_niche_low_signal_filter(f) {
                    3u8
                } else {
                    2u8
                };
                (tier, i)
            });
            for &drop_idx in ranked.iter().skip(2) {
                self.stat_filters[drop_idx].enabled = false;
            }
            for &keep_idx in ranked.iter().take(2) {
                let f = &mut self.stat_filters[keep_idx];
                if !f.is_custom && f.rolled_value > 0.0 {
                    f.min_value = Some((f.rolled_value * 0.70).floor().max(1.0));
                }
            }
            return Some("Kept top 2 mods at 70% minimum".to_string());
        }
        if !enabled_indices.is_empty() {
            let mut lowered = false;
            for &idx in &enabled_indices {
                let f = &mut self.stat_filters[idx];
                if !f.is_custom && f.rolled_value > 0.0 {
                    let target = (f.rolled_value * 0.65).floor().max(1.0);
                    if f.min_value.is_some_and(|cur| cur > target) {
                        f.min_value = Some(target);
                        lowered = true;
                    }
                }
            }
            if lowered {
                return Some("Lowered mod minimums to 65%".to_string());
            }
            for f in &mut self.stat_filters {
                f.enabled = false;
            }
            return Some("Cleared mod filters to search base category".to_string());
        }
        if self.corrupted_filter != CorruptedFilter::Any {
            self.corrupted_filter = CorruptedFilter::Any;
            return Some("Included corrupted & uncorrupted listings".to_string());
        }
        if self.status != MarketStatusFilter::Any {
            self.status = MarketStatusFilter::Any;
            return Some("Expanded to Any seller status (including offline)".to_string());
        }
        None
    }
}

fn is_niche_low_signal_filter(f: &TradeStatFilter) -> bool {
    let low = f.label.to_ascii_lowercase();
    low.contains("life regen")
        || low.contains("regenerate")
        || low.contains("light radius")
        || low.contains("stun threshold")
        || low.contains("life on kill")
        || low.contains("mana on kill")
        || low.contains("reduced attr")
        || low.contains("thorns")
        || low.contains("flask")
        || matches!(
            f.trade_stat_id.as_deref(),
            Some(
                "explicit.stat_3325883026"
                    | "explicit.stat_836936635"
                    | "implicit.stat_836936635"
                    | "explicit.stat_1263695895"
                    | "explicit.stat_915769802"
                    | "explicit.stat_2881298780"
            )
        )
}

fn pending_corrupt_found(raw_text: &str) -> bool {
    extract_raw_item_mod_lines(raw_text)
        .iter()
        .any(|m| classify_raw_mod_line(m, true).1 == RawModOrigin::CorruptImplicit)
}

fn is_smart_high_value_filter(f: &TradeStatFilter) -> bool {
    if f.label.starts_with("[Corrupt]") {
        return true;
    }
    if f.label.starts_with("[Imp]")
        || f.label.starts_with("[Rune]")
        || f.label.starts_with("[Ench]")
        || is_niche_low_signal_filter(f)
    {
        return false;
    }
    let tid = f.trade_stat_id.as_deref().unwrap_or("");
    if matches!(
        tid,
        "pseudo.pseudo_total_elemental_resistance"
            | "pseudo.pseudo_total_resistance"
            | "pseudo.pseudo_total_attributes"
            | "pseudo.pseudo_total_life"
            | "pseudo.pseudo_total_fire_resistance"
            | "pseudo.pseudo_total_cold_resistance"
            | "pseudo.pseudo_total_lightning_resistance"
            | "pseudo.pseudo_total_chaos_resistance"
            | "pseudo.pseudo_increased_movement_speed"
            | "explicit.stat_2250533757"
            | "explicit.stat_3981240776"
            | "explicit.stat_9187492"
            | "explicit.stat_599749213"
            | "explicit.stat_591105508"
            | "explicit.stat_4283407333"
            | "explicit.stat_124131830"
            | "explicit.stat_1202301673"
            | "explicit.stat_1545858329"
            | "explicit.stat_2254480358"
            | "explicit.stat_4226189338"
            | "explicit.stat_1600707273"
            | "explicit.stat_3035140377"
            | "explicit.stat_2162097452"
            | "explicit.stat_387439868"
            | "explicit.stat_2891184298"
            | "explicit.stat_2974417149"
    ) {
        return true;
    }
    let low = f.label.to_ascii_lowercase();
    low.contains("level of all ") && low.contains(" skill")
}

/// High-value Precursor Tablet & Waystone modifiers auto-selected at -15% min roll in Smart mode.
fn is_smart_tablet_or_waystone_filter(f: &TradeStatFilter) -> bool {
    let low = f.label.to_ascii_lowercase();
    low.contains("additional breach")
        || low.contains("breach")
        || low.contains("delirium")
        || low.contains("ritual")
        || low.contains("expedition")
        || low.contains("irradiated")
        || low.contains("quantity of items")
        || low.contains("rarity of items")
        || low.contains("rare monsters")
        || low.contains("waystone drop chance")
        || low.contains("waystones found")
        || low.contains("pack size")
}

fn build_empty_price_check_note(state: &PriceCheckState) -> String {
    let enabled_stats = state.stat_filters.iter().filter(|f| f.enabled).count();
    let mut parts: Vec<String> = Vec::new();
    if enabled_stats > 0 {
        parts.push(format!(
            "{enabled_stats} mod filter{}",
            if enabled_stats == 1 { "" } else { "s" }
        ));
    }
    if state.filter_ilvl {
        if let Some(ilvl) = state.min_ilvl {
            parts.push(format!("iLvl {ilvl}+"));
        }
    }
    if state.status == MarketStatusFilter::InstantBuyout {
        parts.push("Instant Buyout only".to_string());
    }
    if state.price_currency != "any" && !state.price_currency.is_empty() {
        parts.push(format!("{} only", state.short_price_currency()));
    }
    if parts.is_empty() {
        "No matching listings — try Base preset or switch status to Any".to_string()
    } else {
        format!(
            "No matching listings ({}) — try Smart / Base preset or uncheck a filter",
            parts.join(" + ")
        )
    }
}

/// Convert a listing amount+currency into normalized Exalted Orb equivalent using live league rates.
/// Preserves exact identity (`amount`) for `"ex"` / `"exalted"` so `50 ex` never drifts via float division.
pub fn listing_to_exalted(amount: f64, currency: &str, div_to_ex: f64, div_to_chaos: f64) -> f64 {
    if !amount.is_finite() || amount <= 0.0 {
        return 0.0;
    }
    let ex_per_div = div_to_ex.max(1.0);
    let c_per_div = div_to_chaos.max(1.0);
    match currency.trim() {
        "ex" | "exalted" => amount,
        "div" | "divine" => amount * ex_per_div,
        "c" | "chaos" => amount * (ex_per_div / c_per_div),
        other => listing_to_divines(amount, other, ex_per_div, c_per_div) * ex_per_div,
    }
}

/// Convert a listing amount+currency into Divine Orb equivalent using live league rates.
pub fn listing_to_divines(amount: f64, currency: &str, div_to_ex: f64, div_to_chaos: f64) -> f64 {
    if amount <= 0.0 {
        return 0.0;
    }
    let ex_per_div = div_to_ex.max(1.0);
    let c_per_div = div_to_chaos.max(1.0);
    match currency {
        "div" | "divine" => amount,
        "ex" | "exalted" => amount / ex_per_div,
        "c" | "chaos" => amount / c_per_div,
        "g.ex" | "greater-exalted-orb" => (amount * 5.0) / ex_per_div,
        "p.ex" | "perfect-exalted-orb" => (amount * 20.0) / ex_per_div,
        "g.c" | "greater-chaos-orb" => (amount * 4.0) / c_per_div,
        "p.c" | "perfect-chaos-orb" => (amount * 12.0) / c_per_div,
        "vaal" => (amount * 0.65) / ex_per_div,
        "chance" => (amount * 0.50) / ex_per_div,
        "alch" | "alchemy" => (amount * 0.35) / ex_per_div,
        "regal" => (amount * 0.30) / ex_per_div,
        "aug" | "augmentation" => (amount * 0.03) / ex_per_div,
        "transmute" | "transmutation" => (amount * 0.02) / ex_per_div,
        "annul" => (amount * 12.0) / ex_per_div,
        "frac" | "fracturing-orb" | "fracturing" => amount * 1.5,
        "lock" | "hinekora-lock" => amount * 40.0,
        "mir.sh" | "mirror-shard" => amount * 30.0,
        "mirror" | "mir" => amount * 600.0,
        _ => amount / ex_per_div,
    }
}

pub fn format_div_value(div_val: f64, core_currency: &str, div_to_ex: f64, div_to_chaos: f64) -> String {
    if div_val >= 0.95 {
        format!("{div_val:.2} div")
    } else if core_currency.eq_ignore_ascii_case("chaos") && div_to_chaos > 1.0 {
        let c = div_val * div_to_chaos;
        if c >= 10.0 {
            format!("{c:.0} c")
        } else {
            format!("{c:.1} c")
        }
    } else if div_to_ex > 1.0 {
        let ex = div_val * div_to_ex;
        if ex >= 10.0 {
            format!("{ex:.0} ex")
        } else {
            format!("{ex:.1} ex")
        }
    } else {
        format!("{div_val:.3} div")
    }
}

/// Instant `<0.05ms` client-side seller collapse: deduplicates listings by seller account (falling
/// back to seller IGN), keeping each seller's first/best listing in current sort order so one
/// spammer posting 12 duplicate items cannot flood Market or Price Check results.
pub fn collapse_listings_by_seller(listings: &[TradeListing]) -> Vec<TradeListing> {
    let mut seen: std::collections::HashSet<String> =
        std::collections::HashSet::with_capacity(listings.len());
    let mut out = Vec::with_capacity(listings.len());
    for l in listings {
        let key = seller_dedup_key(l);
        if key.is_empty() || seen.insert(key) {
            out.push(l.clone());
        }
    }
    out
}

fn seller_dedup_key(l: &TradeListing) -> String {
    if !l.seller_account.trim().is_empty() {
        l.seller_account.trim().to_ascii_lowercase()
    } else {
        l.seller_ign.trim().to_ascii_lowercase()
    }
}

/// Filter out listings belonging to any locally muted seller account or IGN (case-insensitive).
#[allow(dead_code)]
pub fn filter_muted_listings(
    listings: &[TradeListing],
    muted_sellers: &[String],
) -> Vec<TradeListing> {
    if muted_sellers.is_empty() {
        return listings.to_vec();
    }
    listings
        .iter()
        .filter(|l| {
            let acct = l.seller_account.trim();
            let ign = l.seller_ign.trim();
            !muted_sellers.iter().any(|m| {
                let mt = m.trim();
                !mt.is_empty()
                    && (acct.eq_ignore_ascii_case(mt) || ign.eq_ignore_ascii_case(mt))
            })
        })
        .cloned()
        .collect()
}

/// Analyze a slice of listings for price-fixer / whisper-bait lowball outliers using seller collapse,
/// Instant Buyout floor anchoring, staleness (`>24h` unsold whisper discount), log-space IQR, AND
/// single-account multi-listing lowball cluster detection (`>= 2` lowballs from 1 seller).
pub fn analyze_price_outliers(
    listings: &[TradeListing],
    div_to_ex: f64,
    div_to_chaos: f64,
) -> Vec<ListingOutlier> {
    let ex_rate = div_to_ex.max(1.0);
    let c_rate = div_to_chaos.max(1.0);
    let price_ex_of = |l: &TradeListing| -> f64 {
        let ex = l.normalized_exalt_price(ex_rate, c_rate);
        if ex > 0.0 && ex.is_finite() {
            ex
        } else if l.price_div.is_finite() && l.price_div > 0.0 {
            l.price_div * ex_rate
        } else {
            0.0
        }
    };

    let mut per_acct: HashMap<String, (&TradeListing, f64)> = HashMap::new();
    let mut valid_count = 0usize;
    for l in listings {
        let pex = price_ex_of(l);
        if pex <= 0.0 || !pex.is_finite() {
            continue;
        }
        valid_count += 1;
        let key = seller_dedup_key(l);
        per_acct
            .entry(key)
            .and_modify(|cur| {
                if pex < cur.1 {
                    *cur = (l, pex);
                }
            })
            .or_insert((l, pex));
    }

    let pool: Vec<(&TradeListing, f64)> = if per_acct.len() >= 3 {
        per_acct.into_values().collect()
    } else {
        listings
            .iter()
            .filter_map(|l| {
                let p = price_ex_of(l);
                (p > 0.0 && p.is_finite()).then_some((l, p))
            })
            .collect()
    };

    if valid_count < 4 || pool.len() < 3 {
        return listings
            .iter()
            .map(|l| ListingOutlier {
                listing_id: l.id.clone(),
                is_price_outlier: false,
                outlier_reason: None,
                normalized_ex: price_ex_of(l),
                discount_pct: 0.0,
            })
            .collect();
    }

    let mut buyout_prices: Vec<f64> = pool
        .iter()
        .filter(|(l, _)| l.instant_buyout)
        .map(|(_, p)| *p)
        .collect();
    buyout_prices.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let mut all_pool_prices: Vec<f64> = pool.iter().map(|(_, p)| *p).collect();
    all_pool_prices.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let ref_prices: &[f64] = if buyout_prices.len() >= 3 {
        &buyout_prices
    } else {
        &all_pool_prices
    };
    let n = ref_prices.len();
    let trim_lo = if n >= 8 {
        2
    } else if n >= 5 {
        1
    } else {
        0
    };
    let trim_hi = if n >= 5 { 1 } else { 0 };
    let trimmed = if n > trim_lo + trim_hi {
        &ref_prices[trim_lo..n - trim_hi]
    } else {
        ref_prices
    };
    let tn = trimmed.len();
    let median_ex = if tn % 2 == 1 {
        trimmed[tn / 2]
    } else {
        (trimmed[tn / 2 - 1] + trimmed[tn / 2]) / 2.0
    };
    let q1_ex = trimmed[tn / 4].max(1e-6);
    let q3_ex = trimmed[(tn * 3) / 4].max(q1_ex);
    let ln_q1 = q1_ex.ln();
    let ln_q3 = q3_ex.ln();
    let iqr_ln = (ln_q3 - ln_q1).max(0.18);
    let log_iqr_floor = (ln_q1 - 1.5 * iqr_ln).exp();

    let buyout_floor = if buyout_prices.len() >= 3 {
        Some(buyout_prices[1].min(median_ex))
    } else {
        None
    };

    // Detect single-account lowball clusters: count listings per seller priced strictly below fair floor.
    let cluster_floor = buyout_floor
        .map(|bf| bf * 0.65)
        .unwrap_or(median_ex * 0.62)
        .max(log_iqr_floor);
    let mut seller_lowball_counts: HashMap<String, usize> = HashMap::new();
    for l in listings {
        let pex = price_ex_of(l);
        if pex > 0.0 && pex < cluster_floor {
            let key = seller_dedup_key(l);
            if !key.is_empty() {
                *seller_lowball_counts.entry(key).or_insert(0) += 1;
            }
        }
    }

    let now_ts = now_epoch_s() as i64;
    listings
        .iter()
        .map(|l| {
            let pex = price_ex_of(l);
            if pex <= 0.0 || median_ex <= 0.0 {
                return ListingOutlier {
                    listing_id: l.id.clone(),
                    is_price_outlier: false,
                    outlier_reason: None,
                    normalized_ex: pex,
                    discount_pct: 0.0,
                };
            }
            let discount_pct = (((median_ex - pex) / median_ex) * 100.0).max(0.0);
            let age_secs = l
                .indexed_epoch_s
                .map(|ts| (now_ts - ts).max(0))
                .unwrap_or_else(|| parse_indexed_ago_approx_secs(&l.indexed_ago));

            let key = seller_dedup_key(l);
            let cluster_cnt = if pex < cluster_floor && !key.is_empty() {
                seller_lowball_counts.get(&key).copied().unwrap_or(0)
            } else {
                0
            };

            let mut code: u8 = 0;
            if !l.instant_buyout {
                if let Some(bf) = buyout_floor {
                    if pex < bf * 0.55 {
                        code = 1;
                    }
                }
                if code == 0 && age_secs >= 86_400 && pex < median_ex * 0.65 {
                    code = 2;
                }
                if code == 0 && pex < log_iqr_floor && pex < median_ex * 0.52 {
                    code = 3;
                }
                if code == 0 && cluster_cnt >= 2 {
                    code = 5;
                }
            } else if pex < log_iqr_floor && pex < median_ex * 0.35 {
                code = 4;
            } else if cluster_cnt >= 2 && pex < median_ex * 0.60 {
                code = 5;
            }

            if code > 0 {
                let mut probe = l.clone();
                probe.set_outlier_marker(true, code, discount_pct);
                if cluster_cnt >= 2 {
                    probe
                        .stat_values
                        .insert(META_OUTLIER_CLUSTER_COUNT.to_string(), cluster_cnt as f64);
                }
                ListingOutlier {
                    listing_id: l.id.clone(),
                    is_price_outlier: true,
                    outlier_reason: probe.outlier_reason(),
                    normalized_ex: pex,
                    discount_pct,
                }
            } else {
                ListingOutlier {
                    listing_id: l.id.clone(),
                    is_price_outlier: false,
                    outlier_reason: None,
                    normalized_ex: pex,
                    discount_pct,
                }
            }
        })
        .collect()
}

/// Annotate a mutable slice of `TradeListing`s in-place so `listing.is_price_outlier()` and
/// `listing.outlier_reason()` immediately reflect cluster & price-fixer analysis.
pub fn annotate_price_outliers(
    listings: &mut [TradeListing],
    div_to_ex: f64,
    div_to_chaos: f64,
) -> Vec<ListingOutlier> {
    for l in listings.iter_mut() {
        l.stamp_league_rates(div_to_ex, div_to_chaos);
    }
    let reports = analyze_price_outliers(listings, div_to_ex, div_to_chaos);
    for (listing, rep) in listings.iter_mut().zip(reports.iter()) {
        if rep.is_price_outlier {
            let reason_raw = rep.outlier_reason.as_deref().unwrap_or("");
            let reason_low = reason_raw.to_ascii_lowercase();
            let cluster_n = reason_low
                .split("x lowball listings from 1 acct")
                .next()
                .and_then(|head| head.split_whitespace().next_back())
                .and_then(|num| num.parse::<usize>().ok())
                .filter(|&n| n >= 2);
            let code = if reason_low.contains("instant buyout floor") {
                1
            } else if reason_low.contains("stale") {
                2
            } else if reason_low.contains("snipe candidate") {
                4
            } else if cluster_n.is_some() && !reason_low.contains("severe lowball") {
                5
            } else {
                3
            };
            listing.set_outlier_marker(true, code, rep.discount_pct);
            if let Some(cn) = cluster_n {
                listing
                    .stat_values
                    .insert(META_OUTLIER_CLUSTER_COUNT.to_string(), cn as f64);
            }
        } else {
            listing.set_outlier_marker(false, 0, 0.0);
        }
    }
    reports
}

fn parse_indexed_ago_approx_secs(ago: &str) -> i64 {
    let t = ago.trim().to_ascii_lowercase();
    if let Some(d) = t.strip_suffix('d').and_then(|n| n.trim().parse::<i64>().ok()) {
        d * 86_400
    } else if let Some(h) = t.strip_suffix('h').and_then(|n| n.trim().parse::<i64>().ok()) {
        h * 3_600
    } else if let Some(m) = t.strip_suffix('m').and_then(|n| n.trim().parse::<i64>().ok()) {
        m * 60
    } else {
        0
    }
}

/// Anti-price-fixer market valuation: deduplicates by seller account, prefers verified
/// Instant Buyout listings over whisper-only bait when available, trims bottom outliers,
/// flags suspected price-fixers (<55% of median or IQR/buyout-floor outlier), and builds a 6-bucket histogram.
pub fn compute_price_estimate(
    listings: &[TradeListing],
    core_currency: &str,
    div_to_ex: f64,
    div_to_chaos: f64,
) -> Option<PriceEstimate> {
    let valid: Vec<&TradeListing> = listings
        .iter()
        .filter(|l| l.price_div.is_finite() && l.price_div > 0.0)
        .collect();
    if valid.is_empty() {
        return None;
    }

    let outliers = analyze_price_outliers(listings, div_to_ex, div_to_chaos);
    let outlier_count = outliers.iter().filter(|o| o.is_price_outlier).count();

    // Deduplicate by seller account (keeping each account's lowest listing once) whenever multiple
    // sellers are present so one price-fixer spamming fake listings cannot hijack the median.
    let mut per_acct: HashMap<String, &TradeListing> = HashMap::new();
    for &l in &valid {
        let key = seller_dedup_key(l);
        per_acct
            .entry(key)
            .and_modify(|cur| {
                if l.price_div < cur.price_div {
                    *cur = l;
                }
            })
            .or_insert(l);
    }
    let pool_listings: Vec<&TradeListing> = if per_acct.len() >= 3 {
        per_acct.into_values().collect()
    } else {
        valid.clone()
    };

    // Overall lowest listing across the pool (used to detect fake 1-3 ex whisper-bait price fixers).
    let mut all_vals: Vec<f64> = pool_listings.iter().map(|l| l.price_div).collect();
    all_vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let lowest = all_vals[0];

    // Prefer Instant Buyout listings when >= 3 exist because Merchant Tab buyouts cannot be
    // price-fixed by whisper-ignoring bots.
    let buyout_vals: Vec<f64> = pool_listings
        .iter()
        .filter(|l| l.instant_buyout)
        .map(|l| l.price_div)
        .collect();
    let buyout_count = buyout_vals.len();
    let buyout_ratio = if pool_listings.is_empty() {
        0.0
    } else {
        ((buyout_count as f32) / (pool_listings.len() as f32)).clamp(0.0, 1.0)
    };
    let vals: Vec<f64> = if buyout_count >= 3 {
        let mut b = buyout_vals;
        b.sort_by(|a, c| a.partial_cmp(c).unwrap_or(std::cmp::Ordering::Equal));
        b
    } else {
        all_vals.clone()
    };
    let n = vals.len();

    // Trim bottom outliers (1 when >=5, 2 when >=8) and single top outlier so bait listings don't skew.
    let trim_lo = if n >= 8 {
        2
    } else if n >= 5 {
        1
    } else {
        0
    };
    let trim_hi = if n >= 5 { 1 } else { 0 };
    let trimmed: &[f64] = if n > trim_lo + trim_hi {
        &vals[trim_lo..n - trim_hi]
    } else {
        &vals[..]
    };
    let tn = trimmed.len();
    let median = if tn % 2 == 1 {
        trimmed[tn / 2]
    } else {
        (trimmed[tn / 2 - 1] + trimmed[tn / 2]) / 2.0
    };
    let p25 = trimmed[tn / 4];
    let p75 = trimmed[(tn * 3) / 4];
    let iqr_div = (p75 - p25).max(0.0);
    let price_fixer_suspected =
        (all_vals.len() >= 4 && lowest < median * 0.55) || outlier_count > 0;

    let spread_ratio = if median > 0.0 { (p75 - p25) / median } else { 1.0 };
    let confidence = if n >= 7 && spread_ratio <= 0.45 {
        "HIGH"
    } else if n >= 4 && spread_ratio <= 0.90 {
        "MED"
    } else {
        "LOW"
    };

    // Build 6-bucket price histogram across all listings (so price-fixer gaps show visibly on the left!)
    let mut histogram = vec![0u32; 6];
    let lo = all_vals[0];
    let hi = all_vals[all_vals.len() - 1];
    let span = (hi - lo).max(1e-9);
    for &v in &all_vals {
        let idx = (((v - lo) / span) * 5.999).clamp(0.0, 5.0) as usize;
        histogram[idx] += 1;
    }

    let median_label = format_div_value(median, core_currency, div_to_ex, div_to_chaos);
    let range_label = format!(
        "{} – {}",
        format_div_value(p25, core_currency, div_to_ex, div_to_chaos),
        format_div_value(p75, core_currency, div_to_ex, div_to_chaos)
    );

    // Build chronological last-7-days price trend points (oldest -> newest) for clear line graph!
    let now_ts = now_epoch_s() as i64;
    let seven_days_ago = now_ts - 7 * 86_400;
    let mut timed: Vec<(i64, f64)> = pool_listings
        .iter()
        .filter_map(|l| l.indexed_epoch_s.map(|ts| (ts, l.price_div)))
        .filter(|(ts, _)| *ts >= seven_days_ago)
        .collect();
    timed.sort_by_key(|(ts, _)| *ts);
    let trend_points: Vec<f64> = if timed.len() >= 2 {
        let n_buckets = timed.len().min(7);
        let t_min = timed.first().unwrap().0;
        let t_max = timed.last().unwrap().0;
        if t_max > t_min + 60 {
            let mut buckets: Vec<Vec<f64>> = vec![Vec::new(); n_buckets];
            let span_t = (t_max - t_min) as f64;
            for (ts, val) in &timed {
                let bi = (((*ts - t_min) as f64 / span_t) * ((n_buckets - 1) as f64))
                    .round()
                    .clamp(0.0, (n_buckets - 1) as f64) as usize;
                buckets[bi].push(*val);
            }
            let mut pts = Vec::with_capacity(n_buckets);
            for mut b in buckets {
                if !b.is_empty() {
                    b.sort_by(|a, c| a.partial_cmp(c).unwrap_or(std::cmp::Ordering::Equal));
                    pts.push(b[b.len() / 2]);
                }
            }
            if pts.len() >= 2 {
                pts
            } else {
                timed.iter().map(|(_, v)| *v).collect()
            }
        } else {
            timed.iter().map(|(_, v)| *v).collect()
        }
    } else if vals.len() >= 2 {
        trimmed.to_vec()
    } else {
        Vec::new()
    };
    let trend_pct = if trend_points.len() >= 2 {
        let first = trend_points[0];
        let last = *trend_points.last().unwrap();
        if first > 1e-9 {
            Some(((last - first) / first) * 100.0)
        } else {
            None
        }
    } else {
        None
    };

    record_price_estimate_buyout_ratio(
        price_estimate_meta_key(all_vals.len(), median, p25, p75),
        buyout_ratio,
    );

    Some(PriceEstimate {
        median_div: median,
        median_label,
        range_label,
        confidence,
        price_fixer_suspected,
        sample_count: all_vals.len(),
        histogram,
        trend_points,
        trend_pct,
        fair_value_div: median,
        fair_value_ex: median * div_to_ex.max(1.0),
        q1_div: p25,
        q3_div: p75,
        iqr_div,
        outlier_count,
        outliers,
    })
}

/// Canonical PoE2 item catalog loaded from `api/trade2/data/items` (cached 7 days on disk).
/// Resolves all-caps OCR names (`RUSTED GREATHELM`), noisy prefixes (`NG ROUGH GREAVES`),
/// Magic affix wrappers (`Hale Torn Gloves of Success`), AND `BaseType -> Vec<UniqueName>` graphs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemCatalog {
    pub fetched_epoch_s: u64,
    pub bases_lower: HashMap<String, String>,
    pub uniques_lower: HashMap<String, String>,
    #[serde(default)]
    pub uniques_by_base_lower: HashMap<String, Vec<String>>,
    #[serde(skip)]
    bases_by_len_desc: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
struct StaticUniqueBaseMeta {
    name: &'static str,
    min_ilvl: Option<u32>,
    drop_note: Option<&'static str>,
    is_boss_exclusive: bool,
}

type StaticUniqueBaseEntry = (&'static str, &'static str, Option<u32>, Option<&'static str>, bool);

/// Curated PoE2 1.0 chase & multi-unique base fallback table so cold starts and offline tests
/// resolve unidentified Uniques instantaneously (`<8 µs`) even before `/api/trade2/data/items` warms!
const STATIC_CHASE_UNIQUE_BASE_FALLBACKS: &[StaticUniqueBaseEntry] = &[
    ("Heavy Belt", "Headhunter", Some(50), Some("World Drop / Chanceable"), false),
    ("Heavy Belt", "Zerphi's Genesis", Some(75), Some("The Trialmaster (Chaos)"), true),
    ("Heavy Belt", "Belt of the Deceiver", None, Some("World Drop"), false),
    ("Utility Belt", "Ingenuity", Some(60), Some("King in the Mists (Ritual)"), true),
    ("Rawhide Belt", "Meginord's Girdle", None, Some("World Drop / Chanceable"), false),
    ("Raw Hide Belt", "Meginord's Girdle", None, Some("World Drop / Chanceable"), false),
    ("Fine Belt", "Ryslatha's Coil", Some(40), Some("World Drop / Chanceable"), false),
    ("Linen Belt", "Keelhaul", None, Some("World Drop"), false),
    ("Stellar Amulet", "Astramentis", Some(20), Some("World Drop / Chanceable"), false),
    ("Stellar Amulet", "Strugglescream", Some(75), Some("Simulacrum (Delirium)"), true),
    ("Stellar Amulet", "Fixation of Yix", None, Some("World Drop"), false),
    ("Solar Amulet", "Fireflower", None, Some("World Drop / Chanceable"), false),
    ("Solar Amulet", "Beacon of Azis", None, Some("World Drop / Chanceable"), false),
    ("Amber Amulet", "Xoph's Blood", Some(65), Some("Xesht (Breach Pinnacle)"), true),
    ("Amber Amulet", "Ungil's Harmony", None, Some("World Drop"), false),
    ("Jade Amulet", "Pandemonius", Some(65), Some("Xesht (Breach Pinnacle)"), true),
    ("Jade Amulet", "Choir of the Storm", Some(65), Some("Xesht (Breach Pinnacle)"), true),
    ("Jade Amulet", "Surefooted Sigil", None, Some("World Drop"), false),
    ("Gold Amulet", "Idol of Uldurn", None, Some("World Drop / Chanceable"), false),
    ("Gold Amulet", "Eye of Chayula", None, Some("World Drop / Chanceable"), false),
    ("Crimson Amulet", "Defiance of Destiny", Some(50), Some("World Drop / Chanceable"), false),
    ("Azure Amulet", "Everlasting Gaze", None, Some("World Drop / Chanceable"), false),
    ("Lapis Amulet", "Stone of Lazhwar", None, Some("World Drop"), false),
    ("Sapphire Ring", "Dream Fragments", Some(20), Some("World Drop / Chanceable"), false),
    ("Sapphire Ring", "Polcirkeln", None, Some("World Drop"), false),
    ("Sapphire Ring", "Whisper of the Brotherhood", None, Some("World Drop"), false),
    ("Amethyst Ring", "Original Sin", Some(78), Some("Sekhemas No-Hit / Pinnacle"), true),
    ("Amethyst Ring", "Ming's Heart", Some(45), Some("World Drop"), false),
    ("Amethyst Ring", "Blackflame", None, Some("World Drop"), false),
    ("Gold Ring", "Ventor's Gamble", Some(45), Some("World Drop / Chanceable"), false),
    ("Gold Ring", "Andvarius", None, Some("World Drop"), false),
    ("Emerald Ring", "Thief's Torment", Some(30), Some("World Drop / Chanceable"), false),
    ("Prismatic Ring", "Sekhema's Resolve", Some(75), Some("Zarokh (Sekhemas)"), true),
    ("Silk Robe", "Temporalis", Some(78), Some("Zarokh (Last Flame Relic)"), true),
    ("Grand Regalia", "Morior Invictus", Some(78), Some("Arbiter of Ash"), true),
    ("Garment", "Skin of the Loyal", Some(65), Some("Xesht (Breach Pinnacle)"), true),
    ("Explorer Armour", "Pragmatism", Some(65), Some("King in the Mists (Ritual)"), true),
    ("Furtive Wraps", "Hand of Wisdom and Action", Some(65), Some("Xesht (Breach Pinnacle)"), true),
    ("Grand Manchettes", "Sine Aequo", Some(78), Some("Arbiter of Ash"), true),
    ("Moulded Mitts", "Hateforge", Some(75), Some("The Trialmaster (Chaos)"), true),
    ("Moulded Mitts", "Atziri's Acuity", Some(65), Some("World Drop"), false),
    ("Grand Visage", "Solus Ipse", Some(78), Some("Arbiter of Ash"), true),
    ("Visored Helm", "Sandstorm Visage", Some(75), Some("Zarokh (Sekhemas)"), true),
    ("Grand Cuisses", "Ab Aeterno", Some(78), Some("Arbiter of Ash"), true),
    ("Wrapped Sandals", "Wanderlust", None, Some("World Drop"), false),
    ("Shrine Sceptre", "Sacred Flame", Some(78), Some("Arbiter of Ash"), true),
    ("Crude Bow", "Widowhail", None, Some("World Drop / Chanceable"), false),
    ("Ultimate Life Flask", "Olroth's Resolve", Some(75), Some("Olroth (Expedition)"), true),
    ("Ultimate Mana Flask", "Melting Maelstrom", Some(75), Some("Simulacrum (Delirium)"), true),
    ("Crucible Tower Shield", "Mahuxotl's Machination", Some(75), Some("The Trialmaster (Chaos)"), true),
    ("Steel Buckler", "Svalinn", Some(75), Some("Olroth (Expedition)"), true),
];

fn static_uniques_by_base_index() -> &'static HashMap<String, Vec<StaticUniqueBaseMeta>> {
    static INDEX: OnceLock<HashMap<String, Vec<StaticUniqueBaseMeta>>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut map: HashMap<String, Vec<StaticUniqueBaseMeta>> = HashMap::new();
        for entry in crate::wiki_data::static_wiki_entries() {
            if entry.category != crate::wiki_data::WikiCategory::Unique || !entry.tradeable {
                continue;
            }
            let Some(base_raw) = entry.base_item else {
                continue;
            };
            let base = base_raw.trim();
            if base.is_empty() || base.contains('/') || entry.name.contains('&') {
                continue;
            }
            let src = entry.source_short.trim();
            let src_low = src.to_ascii_lowercase();
            let is_boss = src_low.contains("arbiter")
                || src_low.contains("xesht")
                || src_low.contains("olroth")
                || src_low.contains("king in the mists")
                || src_low.contains("simulacrum")
                || src_low.contains("zarokh")
                || src_low.contains("trialmaster")
                || src_low.contains("pinnacle");
            let slot = map.entry(base.to_ascii_lowercase()).or_default();
            if !slot.iter().any(|m| m.name.eq_ignore_ascii_case(entry.name)) {
                slot.push(StaticUniqueBaseMeta {
                    name: entry.name,
                    min_ilvl: entry.required_level,
                    drop_note: (!src.is_empty()).then_some(src),
                    is_boss_exclusive: is_boss,
                });
            }
        }
        for &(base, uname, min_ilvl, drop_note, is_boss) in STATIC_CHASE_UNIQUE_BASE_FALLBACKS {
            let slot = map.entry(base.to_ascii_lowercase()).or_default();
            if !slot.iter().any(|m| m.name.eq_ignore_ascii_case(uname)) {
                slot.push(StaticUniqueBaseMeta {
                    name: uname,
                    min_ilvl,
                    drop_note,
                    is_boss_exclusive: is_boss,
                });
            }
        }
        map
    })
}

/// Parse official `/api/trade2/data/items` JSON into an `ItemCatalog`, preserving the complete
/// `BaseType -> Vec<UniqueName>` graph (`uniques_by_base_lower`) alongside `bases_lower` and `uniques_lower`.
pub fn parse_item_catalog_json(v: &Value) -> ItemCatalog {
    let mut cat = ItemCatalog {
        fetched_epoch_s: now_epoch_s(),
        bases_lower: HashMap::new(),
        uniques_lower: HashMap::new(),
        uniques_by_base_lower: HashMap::new(),
        bases_by_len_desc: Vec::new(),
    };
    if let Some(groups) = v.get("result").and_then(|r| r.as_array()) {
        for grp in groups {
            let Some(entries) = grp.get("entries").and_then(|e| e.as_array()) else {
                continue;
            };
            for e in entries {
                let ty_opt = e
                    .get("type")
                    .and_then(|s| s.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(ty) = ty_opt {
                    cat.bases_lower
                        .entry(ty.to_ascii_lowercase())
                        .or_insert_with(|| ty.to_string());
                }
                let is_unique = e
                    .pointer("/flags/unique")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false);
                if is_unique {
                    if let Some(nm) = e
                        .get("name")
                        .and_then(|s| s.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        cat.uniques_lower
                            .entry(nm.to_ascii_lowercase())
                            .or_insert_with(|| nm.to_string());
                        if let Some(ty) = ty_opt {
                            let list = cat
                                .uniques_by_base_lower
                                .entry(ty.to_ascii_lowercase())
                                .or_default();
                            if !list.iter().any(|existing| existing.eq_ignore_ascii_case(nm)) {
                                list.push(nm.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    if !cat.bases_lower.is_empty() {
        cat.rebuild_index();
    }
    cat
}

/// Candidate Unique outcome for an unidentified Unique item on a known PoE2 `BaseType`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnidUniqueCandidate {
    pub name: String,
    pub price_div: Option<f64>,
    pub price_ex: Option<f64>,
    pub price_label: String,
    pub drop_note: Option<String>,
    pub min_ilvl: Option<u32>,
    pub min_ilvl_ok: bool,
    pub is_boss_exclusive: bool,
}

/// Multi-candidate pricing & chase-alert resolution for an unidentified Unique item (`<8 µs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnidUniqueResolution {
    pub base_type: String,
    pub min_div: f64,
    pub max_div: f64,
    pub range_label: String,
    pub has_chase: bool,
    pub single_exact: bool,
    pub candidates: Vec<UnidUniqueCandidate>,
}

fn clean_unidentified_base_input(raw: &str) -> String {
    let head = raw.rsplit(" — ").next().unwrap_or(raw).trim();
    let mut s = clean_base_name(head).to_string();
    for suffix in ["(unique)", "(unidentified)", "unidentified"] {
        let low = s.to_ascii_lowercase();
        if let Some(stripped) = low.strip_suffix(suffix) {
            s.truncate(stripped.len());
            s = s.trim().to_string();
        }
    }
    let s_low = s.to_ascii_lowercase();
    if let Some(tier_idx) = (!s_low.starts_with("waystone"))
        .then(|| s_low.find("(tier "))
        .flatten()
    {
        s.truncate(tier_idx);
        s = s.trim().to_string();
    }
    s
}

#[allow(dead_code)]
impl UnidUniqueResolution {
    /// Resolve all possible Unique outcomes, live `Min – Max` floor/ceiling prices, and chase-unique
    /// flags for an unidentified Unique `base_type` in `<8 µs`.
    pub fn resolve(
        base_type: &str,
        item_level: Option<u32>,
        catalog: Option<&ItemCatalog>,
        economy: Option<&EconomyDatabase>,
    ) -> Option<Self> {
        let cleaned = clean_unidentified_base_input(base_type);
        if cleaned.is_empty() {
            return None;
        }
        let canon_base = catalog
            .and_then(|c| c.resolve_base(&cleaned))
            .unwrap_or_else(|| to_poe2_title_case(&cleaned));
        let base_low = canon_base.to_ascii_lowercase();

        let static_map = static_uniques_by_base_index();
        let static_list = static_map.get(&base_low);
        let cat_list = catalog.and_then(|c| c.uniques_by_base_lower.get(&base_low));

        let mut merged_names: Vec<String> = Vec::new();
        if let Some(cl) = cat_list {
            for nm in cl {
                if !merged_names.iter().any(|x| x.eq_ignore_ascii_case(nm)) {
                    merged_names.push(nm.clone());
                }
            }
        }
        if let Some(sl) = static_list {
            for sm in sl {
                if !merged_names.iter().any(|x| x.eq_ignore_ascii_case(sm.name)) {
                    merged_names.push(sm.name.to_string());
                }
            }
        }
        if merged_names.is_empty() {
            return None;
        }

        let div_ex = economy
            .map(|db| db.divine_to_exalted.max(1.0))
            .unwrap_or(300.0);
        let fmt_unid_div = |d: f64| -> String {
            if d >= 0.95 {
                let rounded_1 = (d * 10.0).round() / 10.0;
                if d >= 10.0 || (rounded_1 - rounded_1.round()).abs() < 0.05 {
                    format!("{:.0} div", d.round())
                } else {
                    format!("{rounded_1:.1} div")
                }
            } else {
                let ex = (d * div_ex).max(0.1);
                if ex >= 5.0 || (ex - ex.round()).abs() < 0.05 {
                    format!("{:.0} ex", ex.round().max(1.0))
                } else {
                    format!("{ex:.1} ex")
                }
            }
        };

        let mut candidates: Vec<UnidUniqueCandidate> = Vec::with_capacity(merged_names.len());

        for uname in merged_names {
            let sm_opt = static_list.and_then(|sl| {
                sl.iter().find(|m| m.name.eq_ignore_ascii_case(&uname))
            });
            let min_ilvl = sm_opt.and_then(|m| m.min_ilvl);
            let min_ilvl_ok =
                min_ilvl.is_none_or(|req| item_level.is_none_or(|ilvl| ilvl >= req));
            let drop_note = sm_opt.and_then(|m| m.drop_note.map(str::to_string));
            let is_boss_exclusive = sm_opt.is_some_and(|m| m.is_boss_exclusive);

            let eco_hit = economy.and_then(|db| {
                db.find_fixed_identity(&uname, Some(&canon_base), true)
                    .or_else(|| db.find_fixed_identity(&uname, None, true))
            });
            let (price_div, price_ex, price_label) = if let Some(hit) = eco_hit {
                let d = hit.primary_value_div;
                (Some(d), Some(d * div_ex), fmt_unid_div(d))
            } else {
                (None, None, "Unpriced".to_string())
            };

            candidates.push(UnidUniqueCandidate {
                name: uname,
                price_div,
                price_ex,
                price_label,
                drop_note,
                min_ilvl,
                min_ilvl_ok,
                is_boss_exclusive,
            });
        }

        // Order: eligible (`min_ilvl_ok`) first, highest live price descending, then alphabetical.
        candidates.sort_by(|a, b| {
            b.min_ilvl_ok
                .cmp(&a.min_ilvl_ok)
                .then_with(|| {
                    b.price_div
                        .unwrap_or(-1.0)
                        .total_cmp(&a.price_div.unwrap_or(-1.0))
                })
                .then_with(|| a.name.cmp(&b.name))
        });

        let eligible_count = candidates.iter().filter(|c| c.min_ilvl_ok).count();
        let single_exact = eligible_count == 1 || candidates.len() == 1;

        let priced_eligible: Vec<f64> = candidates
            .iter()
            .filter(|c| c.min_ilvl_ok)
            .filter_map(|c| c.price_div)
            .collect();
        let priced_pool: Vec<f64> = if !priced_eligible.is_empty() {
            priced_eligible
        } else {
            candidates.iter().filter_map(|c| c.price_div).collect()
        };

        let (min_div, max_div) = if priced_pool.is_empty() {
            (0.0, 0.0)
        } else {
            let mn = priced_pool
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min);
            let mx = priced_pool
                .iter()
                .copied()
                .fold(0.0_f64, f64::max);
            (mn, mx)
        };

        let has_chase = (max_div >= 5.0 && max_div > min_div * 4.0)
            || (single_exact && max_div >= 5.0);

        let range_label = if single_exact {
            let top = candidates
                .iter()
                .find(|c| c.min_ilvl_ok)
                .unwrap_or(&candidates[0]);
            if top.price_div.is_some() {
                format!("~{} · {}", top.price_label, top.name)
            } else {
                top.name.clone()
            }
        } else if !priced_pool.is_empty() {
            if (max_div - min_div).abs() < 1e-6 {
                fmt_unid_div(max_div)
            } else {
                format!("{} – {}", fmt_unid_div(min_div), fmt_unid_div(max_div))
            }
        } else {
            format!("{} possible uniques", candidates.len())
        };

        Some(Self {
            base_type: canon_base,
            min_div,
            max_div,
            range_label,
            has_chase,
            single_exact,
            candidates,
        })
    }

    /// Convenience resolver directly from a parsed unidentified Unique `ParsedPoe2Item`.
    pub fn resolve_for_item(
        item: &ParsedPoe2Item,
        catalog: Option<&ItemCatalog>,
        economy: Option<&EconomyDatabase>,
    ) -> Option<Self> {
        if !item.rarity.eq_ignore_ascii_case("Unique") || item.identified {
            return None;
        }
        let raw_base = item
            .base_type
            .as_deref()
            .filter(|b| !b.trim().is_empty())
            .unwrap_or(&item.name);
        Self::resolve(raw_base, item.item_level, catalog, economy)
    }
}

/// Build an official PoE2 Trade2 search payload querying live **Unidentified Unique** listings
/// on `base_type` so players can compare unidentified market value vs identified floor/ceiling.
#[allow(dead_code)]
pub fn build_unidentified_unique_query(base_type: &str, status_mode: MarketStatusFilter) -> Value {
    let cleaned = clean_unidentified_base_input(base_type);
    let canon_base = if cleaned.is_empty() {
        base_type.trim().to_string()
    } else {
        to_poe2_title_case(&cleaned)
    };
    json!({
        "query": {
            "status": { "option": status_mode.trade2_option() },
            "type": canon_base,
            "filters": {
                "type_filters": {
                    "filters": {
                        "rarity": { "option": "unique" }
                    }
                },
                "misc_filters": {
                    "filters": {
                        "identified": { "option": "false" }
                    }
                },
                "trade_filters": {
                    "filters": {
                        "collapse": { "option": "true" }
                    }
                }
            },
            "stats": [{ "type": "and", "filters": [] }]
        },
        "sort": { "price": "asc" }
    })
}

impl ItemCatalog {
    fn rebuild_index(&mut self) {
        let mut pairs: Vec<(String, String)> = self
            .bases_lower
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        pairs.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        self.bases_by_len_desc = pairs;
    }

    pub fn is_fresh(&self) -> bool {
        !self.bases_lower.is_empty()
            && now_epoch_s().saturating_sub(self.fetched_epoch_s) < 7 * 86_400
    }

    pub fn resolve_unique(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let low = trimmed.to_ascii_lowercase();
        if let Some(canon) = self.uniques_lower.get(&low) {
            return Some(canon.clone());
        }
        // Check segments split on " — "
        for seg in trimmed.split(" — ") {
            let s = seg.trim().to_ascii_lowercase();
            if let Some(canon) = self.uniques_lower.get(&s) {
                return Some(canon.clone());
            }
        }
        None
    }

    pub fn resolve_base(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        // 1) Exact / cleaned candidates (including split segments like "HARDWOOD TARGE — TARGE")
        let mut segments: Vec<&str> = vec![trimmed];
        for seg in trimmed.split(" — ") {
            let s = seg.trim();
            if !s.is_empty() && !segments.contains(&s) {
                segments.push(s);
            }
        }
        for seg in &segments {
            for cand in magic_base_candidates(seg) {
                let low = cand.to_ascii_lowercase();
                if let Some(canon) = self.bases_lower.get(&low) {
                    return Some(canon.clone());
                }
            }
        }
        // 2) Whole-word substring / suffix match against longest known PoE2 base types
        //    (recovers "NG ROUGH GREAVES" -> "Rough Greaves" & "Hale Torn Gloves of Success" -> "Torn Gloves")
        if !self.bases_by_len_desc.is_empty() {
            for seg in &segments {
                let cleaned = clean_base_name(seg);
                let no_suffix = strip_magic_of_suffix(cleaned);
                let hay = format!(" {} ", no_suffix.to_ascii_lowercase());
                for (low_base, canon) in &self.bases_by_len_desc {
                    if low_base.len() < 4 {
                        continue;
                    }
                    let needle = format!(" {low_base} ");
                    if hay.contains(&needle) {
                        return Some(canon.clone());
                    }
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StaticIconCache {
    fetched_epoch_s: u64,
    icons: HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RateBucketKind {
    Search,
    Fetch,
    Whisper,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HideoutTravelOutcome {
    /// Character is teleporting to the seller's hideout in Path of Exile 2 (`{"success": true}`).
    Teleported(String),
    /// Listing is in high demand (`{"success": false}` on first press); second click sends `"continue": true`.
    InDemand {
        listing_id: String,
        message: String,
    },
    /// Saved `POESESSID` was confirmed signed out / expired by `pathofexile.com`.
    SessionExpired(String),
    /// Listing was already sold, delisted, or switched to in-person whisper.
    ItemGone(String),
}

#[derive(Debug, Clone)]
pub struct HideoutTravelTarget {
    pub listing_id: String,
    pub query_id: String,
    pub league: String,
    pub seller_account: String,
    pub seller_ign: String,
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub item_level: u32,
    pub price_amount: f64,
    pub price_currency: String,
    pub fallback_token: Option<String>,
}

impl HideoutTravelTarget {
    pub fn from_listing(listing: &TradeListing, query_id: &str, league: &str) -> Self {
        Self {
            listing_id: listing.id.clone(),
            query_id: query_id.to_string(),
            league: league.to_string(),
            seller_account: listing.seller_account.clone(),
            seller_ign: listing.seller_ign.clone(),
            item_name: listing.display_title(),
            base_type: listing.base_type.clone(),
            rarity: listing.rarity.clone(),
            item_level: listing.item_level,
            price_amount: listing.price_amount,
            price_currency: listing.price_currency.clone(),
            fallback_token: listing.hideout_token.clone(),
        }
    }
}

/// Expand a shortened `TradeListing.price_currency` display tag (e.g. `"ex"`, `"div"`, `"c"`)
/// back into the canonical GGG PoE2 Trade2 currency ID (`"exalted"`, `"divine"`, `"chaos"`, ...).
pub fn expand_trade_currency(short_or_raw: &str) -> String {
    match short_or_raw.trim() {
        "ex" => "exalted".to_string(),
        "div" => "divine".to_string(),
        "c" => "chaos".to_string(),
        "g.ex" => "greater-exalted-orb".to_string(),
        "p.ex" => "perfect-exalted-orb".to_string(),
        "g.c" => "greater-chaos-orb".to_string(),
        "p.c" => "perfect-chaos-orb".to_string(),
        "frac" => "fracturing-orb".to_string(),
        "lock" => "hinekora-lock".to_string(),
        "mir.sh" => "mirror-shard".to_string(),
        "mir" => "mirror".to_string(),
        other => other.to_string(),
    }
}

/// Build a narrow single-listing search query (matching seller account, item, price, and iLvl)
/// used strictly as an authenticated fallback when an anonymous `query_id` has lapsed or did not
/// return `hideout_token`.
pub fn build_single_listing_lookup_json(target: &HideoutTravelTarget) -> Value {
    let mut query = json!({ "status": { "option": "any" } });
    let base = target.base_type.trim();
    if !base.is_empty() {
        query["type"] = json!(base);
    }
    if target.rarity.eq_ignore_ascii_case("unique") {
        let name_only = target
            .item_name
            .split(" — ")
            .next()
            .unwrap_or(&target.item_name)
            .trim();
        if !name_only.is_empty() {
            query["name"] = json!(name_only);
        }
    }
    let mut trade_filters = serde_json::Map::new();
    let seller = target.seller_account.trim();
    if !seller.is_empty() {
        trade_filters.insert("account".into(), json!({ "input": seller }));
    }
    let cur = expand_trade_currency(&target.price_currency);
    if target.price_amount > 0.0 && !cur.is_empty() && cur != "?" {
        trade_filters.insert(
            "price".into(),
            json!({
                "option": cur,
                "min": target.price_amount,
                "max": target.price_amount,
            }),
        );
    }
    let mut filters = serde_json::Map::new();
    if !trade_filters.is_empty() {
        filters.insert(
            "trade_filters".into(),
            json!({ "filters": trade_filters }),
        );
    }
    if target.item_level > 0 {
        filters.insert(
            "type_filters".into(),
            json!({
                "filters": {
                    "ilvl": {
                        "min": target.item_level,
                        "max": target.item_level,
                    }
                }
            }),
        );
    }
    if !filters.is_empty() {
        query["filters"] = Value::Object(filters);
    }
    json!({ "query": query, "sort": { "price": "asc" } })
}

/// Public calm rate-limit status snapshot so the UI can show gentle pacing / cooldown info without alarm.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct TradeRateLimitStatus {
    pub throttled: bool,
    pub cooldown_secs: u64,
    pub recommended_pace_ms: u64,
    pub search_utilization_pct: u8,
    pub fetch_utilization_pct: u8,
    pub whisper_utilization_pct: u8,
    pub calm_message: Option<String>,
}

struct TradeRateBucket {
    next_allowed_at: Instant,
    min_gap: Duration,
    last_call_at: Instant,
    /// Learned `(max_hits, period_secs)` sliding-window rules from GGG's `X-Rate-Limit-Ip`.
    rules: Vec<(usize, u64)>,
    /// Separate `(max_hits, period_secs)` rules from GGG's `X-Rate-Limit-Account` when authenticated.
    account_rules: Vec<(usize, u64)>,
    peak_utilization_pct: u8,
    /// Recent request timestamps in this process for exact sliding-window pacing.
    recent_hits: VecDeque<Instant>,
}

impl TradeRateBucket {
    fn new(min_gap: Duration, default_rules: Vec<(usize, u64)>) -> Self {
        let past = Instant::now() - Duration::from_secs(60);
        Self {
            next_allowed_at: past,
            min_gap,
            last_call_at: past,
            rules: default_rules,
            account_rules: Vec::new(),
            peak_utilization_pct: 0,
            recent_hits: VecDeque::with_capacity(64),
        }
    }

    fn prune_old(&mut self, now: Instant) {
        let max_period = self
            .rules
            .iter()
            .chain(self.account_rules.iter())
            .map(|&(_, p)| p)
            .max()
            .unwrap_or(60)
            .clamp(60, 21_600);
        let cutoff = Duration::from_secs(max_period + 5);
        while let Some(&front) = self.recent_hits.front() {
            if now.saturating_duration_since(front) > cutoff {
                self.recent_hits.pop_front();
            } else {
                break;
            }
        }
    }

    fn current_utilization_pct(&mut self, now: Instant) -> u8 {
        self.prune_old(now);
        let mut best = self.peak_utilization_pct;
        for &(max_hits, period_secs) in self.rules.iter().chain(self.account_rules.iter()) {
            if max_hits == 0 {
                continue;
            }
            let window = Duration::from_secs(period_secs);
            let cnt = self
                .recent_hits
                .iter()
                .filter(|&&t| now.saturating_duration_since(t) < window)
                .count();
            let pct = ((cnt.saturating_mul(100)) / max_hits).min(100) as u8;
            if pct > best {
                best = pct;
            }
        }
        best
    }

    fn required_wait(&mut self, now: Instant) -> Duration {
        self.prune_old(now);
        let mut wait = self.next_allowed_at.saturating_duration_since(now);
        let since_last = now.saturating_duration_since(self.last_call_at);
        if since_last < self.min_gap {
            wait = wait.max(self.min_gap - since_last);
        }
        // Enforce every IP & Account sliding window with 1 request of hard safety headroom AND
        // smooth pre-429 soft ramp when approaching 75%+ utilization!
        for &(max_hits, period_secs) in self.rules.iter().chain(self.account_rules.iter()) {
            let safe_cap = max_hits.saturating_sub(1).max(1);
            let window = Duration::from_secs(period_secs);
            let in_window: Vec<Instant> = self
                .recent_hits
                .iter()
                .copied()
                .filter(|&t| now.saturating_duration_since(t) < window)
                .collect();
            if in_window.len() >= safe_cap {
                let oldest_idx = in_window.len() - safe_cap;
                let oldest = in_window[oldest_idx];
                let expire_at = oldest + window + Duration::from_millis(350);
                if expire_at > now {
                    wait = wait.max(expire_at - now);
                }
            } else if max_hits >= 4 && in_window.len().saturating_add(2) >= max_hits {
                let soft_gap =
                    Duration::from_secs_f64(((period_secs as f64 / max_hits as f64) * 0.75).clamp(0.6, 5.0));
                if since_last < soft_gap {
                    wait = wait.max(soft_gap - since_last);
                }
            }
        }
        wait
    }

    fn recent_count_within(&self, now: Instant, window: Duration) -> usize {
        self.recent_hits
            .iter()
            .filter(|&&t| now.saturating_duration_since(t) < window)
            .count()
    }

    fn record_hit(&mut self, now: Instant) {
        self.last_call_at = now;
        self.recent_hits.push_back(now);
        self.prune_old(now);
    }

    fn update_from_headers(
        &mut self,
        is_account_scope: bool,
        limit_hdr: Option<&str>,
        state_hdr: Option<&str>,
        retry_after_hdr: Option<&str>,
    ) -> Option<u64> {
        let now = Instant::now();
        let parsed_rules = parse_ggg_rate_limit_rules(limit_hdr);
        if !parsed_rules.is_empty() {
            if is_account_scope {
                self.account_rules = parsed_rules;
            } else {
                self.rules = parsed_rules;
            }
        }
        let util = compute_ggg_header_utilization_pct(limit_hdr, state_hdr);
        if is_account_scope {
            self.peak_utilization_pct = self.peak_utilization_pct.max(util);
        } else {
            self.peak_utilization_pct = util;
        }
        let (wait, penalty_secs) =
            compute_ggg_rate_limit_wait(limit_hdr, state_hdr, retry_after_hdr);
        if !wait.is_zero() {
            let until = now + wait;
            if until > self.next_allowed_at {
                self.next_allowed_at = until;
            }
        }
        penalty_secs
    }
}

struct GlobalTradeRateLimiter {
    search: TradeRateBucket,
    fetch: TradeRateBucket,
    whisper: TradeRateBucket,
    /// Unix epoch timestamp until which ALL `pathofexile.com` requests must pause (persisted across restarts!).
    ip_cooldown_until_epoch: u64,
    last_meta_call_at: Instant,
}

impl GlobalTradeRateLimiter {
    fn new() -> Self {
        Self {
            // Live-verified 4-tier PoE2 Trade2 quotas (including 6-hour 21,600s buckets!).
            search: TradeRateBucket::new(
                Duration::from_millis(1600),
                vec![(5, 10), (15, 60), (30, 300), (600, 21_600)],
            ),
            fetch: TradeRateBucket::new(
                Duration::from_millis(650),
                vec![(12, 4), (16, 12), (50, 300), (1000, 21_600)],
            ),
            whisper: TradeRateBucket::new(
                Duration::from_millis(900),
                vec![(15, 60), (45, 300)],
            ),
            ip_cooldown_until_epoch: load_persisted_cooldown_epoch(),
            last_meta_call_at: Instant::now() - Duration::from_secs(30),
        }
    }

    fn active_ip_cooldown_secs(&mut self) -> Option<u64> {
        let now_ep = now_epoch_s();
        if self.ip_cooldown_until_epoch > now_ep {
            Some(self.ip_cooldown_until_epoch - now_ep)
        } else {
            if self.ip_cooldown_until_epoch != 0 {
                self.ip_cooldown_until_epoch = 0;
                clear_persisted_cooldown();
            }
            None
        }
    }

    fn record_ip_penalty(&mut self, secs: u64) {
        let clamped = secs.clamp(5, 3600);
        let until_epoch = now_epoch_s().saturating_add(clamped);
        if until_epoch > self.ip_cooldown_until_epoch {
            self.ip_cooldown_until_epoch = until_epoch;
            if clamped > 5 {
                save_persisted_cooldown_epoch(until_epoch);
            }
        }
        let until_inst = Instant::now() + Duration::from_secs(clamped);
        if until_inst > self.search.next_allowed_at {
            self.search.next_allowed_at = until_inst;
        }
        if until_inst > self.fetch.next_allowed_at {
            self.fetch.next_allowed_at = until_inst;
        }
        if until_inst > self.whisper.next_allowed_at {
            self.whisper.next_allowed_at = until_inst;
        }
    }

    fn snapshot(&mut self) -> TradeRateLimitStatus {
        let now = Instant::now();
        let cooldown_secs = self.active_ip_cooldown_secs().unwrap_or(0);
        let search_wait = self.search.required_wait(now);
        let fetch_wait = self.fetch.required_wait(now);
        let pace_ms = search_wait.max(fetch_wait).as_millis() as u64;
        let s_util = self.search.current_utilization_pct(now);
        let f_util = self.fetch.current_utilization_pct(now);
        let w_util = self.whisper.current_utilization_pct(now);
        let throttled = cooldown_secs > 0 || pace_ms >= 1800;
        let calm_message = if cooldown_secs > 0 {
            Some(format!(
                "PoE2 Trade cooldown active — ready again in {cooldown_secs}s."
            ))
        } else if pace_ms >= 1800 {
            Some(format!(
                "Pacing requests gently ({:.1}s) to stay safely inside PoE2 rate limits.",
                pace_ms as f64 / 1000.0
            ))
        } else {
            None
        };
        TradeRateLimitStatus {
            throttled,
            cooldown_secs,
            recommended_pace_ms: pace_ms,
            search_utilization_pct: s_util,
            fetch_utilization_pct: f_util,
            whisper_utilization_pct: w_util,
            calm_message,
        }
    }
}

/// Inspect the live shared Trade2 rate-limit guard status (utilization, smooth pacing, or active cooldown).
#[allow(dead_code)]
pub fn current_trade_rate_limit_status() -> TradeRateLimitStatus {
    match global_trade_limiter().lock() {
        Ok(mut lim) => lim.snapshot(),
        Err(_) => TradeRateLimitStatus {
            throttled: false,
            cooldown_secs: 0,
            recommended_pace_ms: 0,
            search_utilization_pct: 0,
            fetch_utilization_pct: 0,
            whisper_utilization_pct: 0,
            calm_message: None,
        },
    }
}

fn global_trade_limiter() -> &'static Mutex<GlobalTradeRateLimiter> {
    static LIMITER: OnceLock<Mutex<GlobalTradeRateLimiter>> = OnceLock::new();
    LIMITER.get_or_init(|| Mutex::new(GlobalTradeRateLimiter::new()))
}

#[cfg(not(test))]
fn cooldown_cache_path() -> PathBuf {
    config_dir().join("trade2_cooldown.json")
}

#[cfg(not(test))]
fn load_persisted_cooldown_epoch() -> u64 {
    let Ok(raw) = fs::read_to_string(cooldown_cache_path()) else {
        return 0;
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return 0;
    };
    let until = v.get("until_epoch").and_then(|x| x.as_u64()).unwrap_or(0);
    let now_ep = now_epoch_s();
    if until > now_ep && until <= now_ep + 3600 {
        until
    } else {
        let _ = fs::remove_file(cooldown_cache_path());
        0
    }
}

#[cfg(test)]
fn load_persisted_cooldown_epoch() -> u64 {
    0
}

#[cfg(not(test))]
fn save_persisted_cooldown_epoch(until_epoch: u64) {
    let _ = ensure_dirs();
    let payload = json!({ "until_epoch": until_epoch });
    let _ = fs::write(cooldown_cache_path(), payload.to_string());
}

#[cfg(test)]
fn save_persisted_cooldown_epoch(_until_epoch: u64) {}

#[cfg(not(test))]
fn clear_persisted_cooldown() {
    let _ = fs::remove_file(cooldown_cache_path());
}

#[cfg(test)]
fn clear_persisted_cooldown() {}

/// Acquire a shared process-wide Trade2 rate-limit slot.
/// Paces short waits (<= 8s) automatically without ever tripping GGG's IP ban; fails fast
/// locally (0 network calls) when a longer GGG cooldown is active!
fn acquire_trade_slot(kind: RateBucketKind, is_background: bool) -> std::result::Result<(), u64> {
    const MAX_AUTO_PACE: Duration = Duration::from_secs(8);
    loop {
        let sleep_dur = {
            let Ok(mut lim) = global_trade_limiter().lock() else {
                return Ok(());
            };
            if let Some(rem) = lim.active_ip_cooldown_secs() {
                return Err(rem);
            }
            let now = Instant::now();
            if is_background && lim.search.recent_count_within(now, Duration::from_secs(12)) >= 2 {
                // Never let background icon lookups steal search quota from interactive searches!
                return Err(12);
            }
            let bucket = match kind {
                RateBucketKind::Search => &mut lim.search,
                RateBucketKind::Fetch => &mut lim.fetch,
                RateBucketKind::Whisper => &mut lim.whisper,
            };
            let wait = bucket.required_wait(now);
            if wait.is_zero() {
                bucket.record_hit(now);
                return Ok(());
            }
            if is_background || wait > MAX_AUTO_PACE {
                return Err(wait.as_secs().max(1));
            }
            wait
        };
        std::thread::sleep(sleep_dur);
    }
}

/// Polite spacing guard for static `/api/trade2/data/*` metadata requests (never fires during a 429 cooldown).
fn acquire_metadata_slot() -> bool {
    let sleep_dur = {
        let Ok(mut lim) = global_trade_limiter().lock() else {
            return true;
        };
        if lim.active_ip_cooldown_secs().is_some() {
            return false;
        }
        let now = Instant::now();
        let gap = Duration::from_millis(450);
        let since = now.saturating_duration_since(lim.last_meta_call_at);
        if since < gap {
            gap - since
        } else {
            lim.last_meta_call_at = now;
            return true;
        }
    };
    std::thread::sleep(sleep_dur);
    if let Ok(mut lim) = global_trade_limiter().lock() {
        if lim.active_ip_cooldown_secs().is_some() {
            return false;
        }
        lim.last_meta_call_at = Instant::now();
    }
    true
}

fn update_trade_rate_headers_with_account(
    kind: RateBucketKind,
    status_code: Option<u16>,
    ip_limit_hdr: Option<&str>,
    ip_state_hdr: Option<&str>,
    acct_limit_hdr: Option<&str>,
    acct_state_hdr: Option<&str>,
    retry_after_hdr: Option<&str>,
) -> Option<u64> {
    let Ok(mut lim) = global_trade_limiter().lock() else {
        return retry_after_hdr.and_then(|s| s.trim().parse::<u64>().ok());
    };
    let bucket = match kind {
        RateBucketKind::Search => &mut lim.search,
        RateBucketKind::Fetch => &mut lim.fetch,
        RateBucketKind::Whisper => &mut lim.whisper,
    };
    let ip_pen = bucket.update_from_headers(false, ip_limit_hdr, ip_state_hdr, retry_after_hdr);
    let acct_pen = if acct_limit_hdr.is_some() || acct_state_hdr.is_some() {
        bucket.update_from_headers(true, acct_limit_hdr, acct_state_hdr, retry_after_hdr)
    } else {
        None
    };
    let mut penalty = match (ip_pen, acct_pen) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    if status_code == Some(429) {
        let pen_s = penalty.unwrap_or(30).max(5);
        if kind == RateBucketKind::Whisper && ip_pen.is_none() && acct_pen.is_some() {
            // Account-only whisper limit: hold the whisper bucket without blocking anonymous price searches.
            let until = Instant::now() + Duration::from_secs(pen_s);
            if until > bucket.next_allowed_at {
                bucket.next_allowed_at = until;
            }
        } else {
            lim.record_ip_penalty(pen_s);
        }
        penalty = Some(pen_s);
    } else if let Some(pen_s) = ip_pen {
        if pen_s > 0 {
            lim.record_ip_penalty(pen_s);
        }
    }
    penalty
}

fn update_trade_rate_headers_from_response(
    kind: RateBucketKind,
    status_code: Option<u16>,
    resp: &ureq::Response,
) -> Option<u64> {
    update_trade_rate_headers_with_account(
        kind,
        status_code,
        resp.header("x-rate-limit-ip"),
        resp.header("x-rate-limit-ip-state"),
        resp.header("x-rate-limit-account"),
        resp.header("x-rate-limit-account-state"),
        resp.header("retry-after"),
    )
}

fn compute_ggg_header_utilization_pct(limit_hdr: Option<&str>, state_hdr: Option<&str>) -> u8 {
    let (Some(lim), Some(st)) = (limit_hdr, state_hdr) else {
        return 0;
    };
    let mut peak: u8 = 0;
    for (l_part, s_part) in lim.split(',').zip(st.split(',')) {
        let l_nums: Vec<u64> = l_part
            .trim()
            .split(':')
            .filter_map(|p| p.parse::<u64>().ok())
            .collect();
        let s_nums: Vec<u64> = s_part
            .trim()
            .split(':')
            .filter_map(|p| p.parse::<u64>().ok())
            .collect();
        if l_nums.len() >= 2 && s_nums.len() >= 2 && l_nums[0] > 0 {
            let pct = ((s_nums[0].saturating_mul(100)) / l_nums[0]).min(100) as u8;
            if pct > peak {
                peak = pct;
            }
        }
    }
    peak
}

/// Parse `(max_hits, period_secs)` sliding-window rules from GGG's `X-Rate-Limit-Ip` header.
fn parse_ggg_rate_limit_rules(limit_hdr: Option<&str>) -> Vec<(usize, u64)> {
    let Some(lim) = limit_hdr else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for part in lim.split(',') {
        let nums: Vec<u64> = part
            .trim()
            .split(':')
            .filter_map(|p| p.parse::<u64>().ok())
            .collect();
        if nums.len() >= 2 && nums[0] >= 1 && nums[1] >= 1 {
            out.push((nums[0] as usize, nums[1]));
        }
    }
    out
}

/// Parse GGG's `X-Rate-Limit-Ip` / `X-Rate-Limit-Account` (`max:period:penalty,...`),
/// `X-Rate-Limit-*-State` (`cur:period:active_penalty,...`), and `Retry-After` headers
/// into `(pacing_wait, active_penalty_secs)` with smooth graduated pre-429 pacing.
fn compute_ggg_rate_limit_wait(
    limit_hdr: Option<&str>,
    state_hdr: Option<&str>,
    retry_after_hdr: Option<&str>,
) -> (Duration, Option<u64>) {
    let mut wait_secs: f64 = 0.0;
    let mut penalty_secs: Option<u64> = None;

    if let Some(ra) = retry_after_hdr {
        if let Ok(sec) = ra.trim().parse::<u64>() {
            let clamped = sec.clamp(1, 3600);
            wait_secs = wait_secs.max(clamped as f64);
            penalty_secs = Some(penalty_secs.map_or(clamped, |p| p.max(clamped)));
        }
    }
    if let (Some(lim), Some(st)) = (limit_hdr, state_hdr) {
        for (l_part, s_part) in lim.split(',').zip(st.split(',')) {
            let l_nums: Vec<u64> = l_part
                .trim()
                .split(':')
                .filter_map(|p| p.parse::<u64>().ok())
                .collect();
            let s_nums: Vec<u64> = s_part
                .trim()
                .split(':')
                .filter_map(|p| p.parse::<u64>().ok())
                .collect();
            if l_nums.len() >= 2 && s_nums.len() >= 3 {
                let max_hits = l_nums[0];
                let period_secs = l_nums[1];
                let cur_hits = s_nums[0];
                let active_penalty = s_nums[2];
                if active_penalty > 0 {
                    let clamped = active_penalty.min(3600);
                    wait_secs = wait_secs.max(clamped as f64);
                    penalty_secs = Some(penalty_secs.map_or(clamped, |p| p.max(clamped)));
                } else if max_hits >= 2 && cur_hits >= max_hits.saturating_sub(1) {
                    // Hard safety reserve: leave genuine breathing room proportional to the sliding window
                    // period so we never trip the long 60s/300s/1800s penalty bucket!
                    let pace = (period_secs as f64 / max_hits as f64).clamp(2.0, 12.0);
                    wait_secs = wait_secs.max(pace);
                } else if max_hits >= 4
                    && (cur_hits >= max_hits.saturating_sub(2)
                        || (cur_hits * 4) >= (max_hits * 3))
                {
                    // Soft pre-429 ramp: smoothly decelerate before hitting the final slot.
                    let soft = ((period_secs as f64 / max_hits as f64) * 0.75).clamp(0.8, 6.0);
                    wait_secs = wait_secs.max(soft);
                }
            }
        }
    }
    (Duration::from_secs_f64(wait_secs), penalty_secs)
}

/// Convert raw HTTP / Winsock / transport errors into clear everyday messages for players,
/// scrubbing any session cookie or token material before inspection or display.
pub fn format_friendly_trade_error(
    code: Option<u16>,
    retry_after_secs: Option<u64>,
    detail: &str,
) -> String {
    let clean_detail = sanitize_trade_error_text(detail);
    if let Some(429) = code {
        return match retry_after_secs.filter(|&s| s > 0) {
            Some(s) if s >= 60 => {
                let mins = s / 60;
                let rem = s % 60;
                let dur = if rem == 0 {
                    format!("{mins}m")
                } else {
                    format!("{mins}m {rem}s")
                };
                format!(
                    "PoE2 Trade rate limit reached — ready again in {dur}. Please wait for the timer (retrying early can extend the cooldown)."
                )
            }
            Some(s) => format!(
                "PoE2 Trade rate limit reached — ready again in {s}s. Wait for the timer before clicking Retry."
            ),
            None => "PoE2 Trade rate limit reached — please wait a moment before clicking Retry."
                .to_string(),
        };
    }
    if let Some(c @ 502..=504) = code {
        return format!(
            "PoE2 Trade servers are temporarily busy (HTTP {c}). Please click Retry in a moment."
        );
    }
    if let Some(403) = code {
        return "PoE2 Trade temporarily paused this request (HTTP 403). Please wait a few seconds and click Retry."
            .to_string();
    }
    if let Some(400) = code {
        let low = clean_detail.to_ascii_lowercase();
        if low.contains("too complex") || low.contains("reduce the amount of filters") {
            return "This search has too many combined filters for anonymous PoE2 Trade — remove one filter or combo stat and click Retry."
                .to_string();
        }
        if low.contains("unknown sort") || low.contains("invalid query") {
            return "PoE2 Trade could not run this sort or filter combination — simplify or reset filters and click Retry."
                .to_string();
        }
    }
    if let Some(c) = code {
        return format!("PoE2 Trade returned an error (HTTP {c}). Click Retry to try again.");
    }
    let low = clean_detail.to_ascii_lowercase();
    if low.contains("10060")
        || low.contains("timed out")
        || low.contains("did not properly respond")
        || low.contains("timeout")
    {
        "Connection to PoE2 Trade timed out — servers or your network responded slowly. Click Retry to try again."
            .to_string()
    } else if low.contains("dns") || low.contains("resolve") || low.contains("no such host") {
        "Could not reach PoE2 Trade — check your internet connection and click Retry.".to_string()
    } else {
        "Connection to PoE2 Trade was interrupted. Click Retry to try again.".to_string()
    }
}

/// True when an HTTP 403 body is an official GGG JSON authorization refusal (e.g.
/// `{"error":{"code":6,"message":"Forbidden"}}`) rather than a transient Cloudflare HTML challenge.
fn is_ggg_json_auth_error(body: &str) -> bool {
    let trimmed = body.trim();
    if trimmed.is_empty() || trimmed.starts_with('<') {
        return false;
    }
    serde_json::from_str::<Value>(trimmed)
        .ok()
        .and_then(|v| v.get("error").cloned())
        .is_some()
}

/// Inspect an authenticated `/api/trade2/fetch/{id}` JSON response for `listing_id`:
/// - `Ok(Ok(token))` when GGG issued a fresh `hideout_token`.
/// - `Ok(Err(SessionExpired))` when the listing is still an Instant Buyout (`fee` present) yet
///   `hideout_token` was omitted (GGG answers expired/rejected `POESESSID` cookies anonymously).
/// - `Ok(Err(ItemGone))` when the listing is missing/null or no longer an Instant Buyout.
fn classify_authenticated_fetch_hideout_token(
    body: &str,
    listing_id: &str,
) -> std::result::Result<std::result::Result<String, HideoutTravelOutcome>, String> {
    let root: Value = serde_json::from_str(body)
        .map_err(|_| "Unexpected response from PoE2 Trade2 fetch endpoint.".to_string())?;
    let Some(arr) = root.get("result").and_then(|v| v.as_array()) else {
        return Ok(Err(HideoutTravelOutcome::ItemGone(
            "Item is no longer available (already bought or unlisted).".to_string(),
        )));
    };
    let clean_id = listing_id.trim();
    let found = arr
        .iter()
        .filter(|e| !e.is_null())
        .find(|e| {
            clean_id.is_empty()
                || e.get("id")
                    .and_then(|s| s.as_str())
                    .map(|id| id == clean_id)
                    .unwrap_or(false)
        });
    let Some(entry) = found else {
        return Ok(Err(HideoutTravelOutcome::ItemGone(
            "Item is no longer available (already bought or unlisted).".to_string(),
        )));
    };
    if let Some(tok) = entry
        .pointer("/listing/hideout_token")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(Ok(tok.to_string()));
    }
    let still_buyout = entry
        .pointer("/listing/fee")
        .is_some_and(|v| v.as_u64().is_some());
    if still_buyout {
        Ok(Err(HideoutTravelOutcome::SessionExpired(
            "Your Path of Exile 2 session expired — reconnect in Settings → General.".to_string(),
        )))
    } else {
        Ok(Err(HideoutTravelOutcome::ItemGone(
            "Seller switched this listing to in-person trade — use Whisper instead.".to_string(),
        )))
    }
}

/// Classify an HTTP status + body from `POST /api/trade2/whisper`.
fn classify_whisper_http_result(
    code: u16,
    body: &str,
    retry_s: Option<u64>,
    continue_anyway: bool,
    listing_id: &str,
    seller: &str,
    item_name: &str,
) -> std::result::Result<HideoutTravelOutcome, String> {
    if (200..=299).contains(&code) {
        let succeeded = serde_json::from_str::<Value>(body.trim())
            .ok()
            .and_then(|v| v.get("success").and_then(|b| b.as_bool()))
            .unwrap_or(false);
        if succeeded {
            let who = if seller.trim().is_empty() {
                "seller".to_string()
            } else {
                format!("{seller}'s")
            };
            let label = if item_name.trim().is_empty() {
                format!("Teleporting to {who} hideout in Path of Exile 2...")
            } else {
                format!("Teleporting to {who} hideout ({item_name})...")
            };
            Ok(HideoutTravelOutcome::Teleported(label))
        } else if !continue_anyway {
            let item = if item_name.trim().is_empty() {
                "Listing"
            } else {
                item_name.trim()
            };
            Ok(HideoutTravelOutcome::InDemand {
                listing_id: listing_id.to_string(),
                message: format!(
                    "{item} is in high demand — click Teleport Anyway to travel."
                ),
            })
        } else {
            Ok(HideoutTravelOutcome::ItemGone(
                "Item is no longer available (already bought or seller left).".to_string(),
            ))
        }
    } else if code == 401 || (code == 403 && is_ggg_json_auth_error(body)) {
        Ok(HideoutTravelOutcome::SessionExpired(
            "Your Path of Exile 2 session expired — reconnect in Settings → General.".to_string(),
        ))
    } else if code == 403 {
        Err(
            "Cloudflare temporarily challenged this request (HTTP 403) — wait a moment and retry, or reconnect in Settings → General."
                .to_string(),
        )
    } else if matches!(code, 400 | 404) {
        if let Some(msg) = serde_json::from_str::<Value>(body.trim())
            .ok()
            .and_then(|v| {
                v.pointer("/error/message")
                    .and_then(|m| m.as_str())
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| !s.is_empty())
        {
            let lower = msg.to_ascii_lowercase();
            let looks_gone = lower.contains("not found")
                || lower.contains("no longer")
                || lower.contains("expired")
                || lower.contains("unavailable")
                || lower.contains("invalid token");
            if !looks_gone {
                return Err(sanitize_trade_error_text(&msg));
            }
        }
        Ok(HideoutTravelOutcome::ItemGone(
            "Item is no longer available (already bought or unlisted).".to_string(),
        ))
    } else {
        Err(format_friendly_trade_error(Some(code), retry_s, body))
    }
}

/// Official PoE2 Trade2 + Economy client with shared process-wide rate-limit throttling,
/// zero-redirect authenticated transport, bounded TTL LRU caches, and in-flight deduplication.
pub struct TradeClient {
    http: Agent,
    auth_http: Agent,
    pub leagues: Vec<String>,
    pub economy: Option<EconomyDatabase>,
    pub stat_index: HashMap<String, String>,
    pub static_icons: HashMap<String, String>,
    pub item_catalog: ItemCatalog,
    pub poe_session: Option<crate::poe_auth::PoeSession>,
    /// Short-lived (<240s) `(listing_id, hideout_token, fetched_at)` saved only when GGG responds
    /// that an item is in high demand so a second manual click can send `"continue": true`.
    pending_in_demand_hideout: Option<(String, String, Instant)>,
}

impl TradeClient {
    pub fn new() -> Self {
        let http = crate::actions::http_agent_builder()
            .timeout(Duration::from_secs(12))
            .user_agent(USER_AGENT)
            .build();
        // Zero-redirect agent for authenticated calls so `POESESSID` can never follow a 3xx redirect off-origin.
        let auth_http = crate::actions::http_agent_builder()
            .redirects(0)
            .timeout(Duration::from_secs(12))
            .user_agent(USER_AGENT)
            .build();
        let economy = load_economy_cache();
        let stat_index = load_stat_index_cache().unwrap_or_default();
        let static_icons = load_static_icons_cache()
            .map(|c| c.icons)
            .unwrap_or_default();
        let item_catalog = load_item_catalog_cache().unwrap_or_default();
        let poe_session = crate::poe_auth::load_poe_session();
        Self {
            http,
            auth_http,
            leagues: vec![
                "Conquerors of Wraeclast".to_string(),
                "HC Conquerors of Wraeclast".to_string(),
                "Standard".to_string(),
                "Hardcore".to_string(),
            ],
            economy,
            stat_index,
            static_icons,
            item_catalog,
            poe_session,
            pending_in_demand_hideout: None,
        }
    }

    #[allow(dead_code)]
    pub fn rate_limit_status(&self) -> TradeRateLimitStatus {
        current_trade_rate_limit_status()
    }

    pub fn set_poe_session(&mut self, session: Option<crate::poe_auth::PoeSession>) {
        if let Some((_, mut tok, _)) = self.pending_in_demand_hideout.take() {
            crate::poe_auth::zeroize_string(&mut tok);
        }
        self.poe_session = session;
    }

    fn attach_poe_auth_headers(&self, mut req: ureq::Request, url: &str) -> ureq::Request {
        if let Some(ref sess) = self.poe_session {
            if let Some(cookie) = sess.cookie_header_for_url(url) {
                req = req.set("Cookie", &cookie);
                if let Some(ua) = sess.user_agent() {
                    req = req.set("User-Agent", ua);
                }
            }
        }
        req
    }

    fn fetch_authenticated_hideout_token(
        &mut self,
        listing_id: &str,
        query_id: &str,
    ) -> std::result::Result<std::result::Result<String, HideoutTravelOutcome>, String> {
        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{}?query={}&realm=poe2",
            url_encode(listing_id.trim()),
            url_encode(query_id.trim())
        );
        validate_outbound_trade_url(&fetch_url)
            .map_err(|e| sanitize_trade_error_text(&e.to_string()))?;
        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Fetch, false) {
            return Err(format_friendly_trade_error(Some(429), Some(wait_s), ""));
        }
        let req = self
            .attach_poe_auth_headers(self.auth_http.get(&fetch_url), &fetch_url)
            .set("Accept", "application/json");

        match req.call() {
            Ok(resp) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(200), &resp);
                let body = read_bounded_utf8(resp, MAX_TRADE_JSON_BYTES)
                    .map_err(|e| format_friendly_trade_error(None, None, &e.to_string()))?;
                classify_authenticated_fetch_hideout_token(&body, listing_id)
            }
            Err(ureq::Error::Status(code, resp)) => {
                let retry_s =
                    update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(code), &resp);
                let body = read_bounded_utf8(resp, MAX_TRADE_JSON_BYTES).unwrap_or_default();
                match code {
                    401 => Ok(Err(HideoutTravelOutcome::SessionExpired(
                        "Your Path of Exile 2 session expired — reconnect in Settings → General."
                            .to_string(),
                    ))),
                    403 if is_ggg_json_auth_error(&body) => {
                        Ok(Err(HideoutTravelOutcome::SessionExpired(
                            "Your Path of Exile 2 session expired — reconnect in Settings → General."
                                .to_string(),
                        )))
                    }
                    400 | 404 => Ok(Err(HideoutTravelOutcome::ItemGone(
                        "Item is no longer available (already bought or unlisted).".to_string(),
                    ))),
                    _ => Err(format_friendly_trade_error(Some(code), retry_s, &body)),
                }
            }
            Err(ureq::Error::Transport(t)) => {
                Err(format_friendly_trade_error(None, None, &t.to_string()))
            }
        }
    }

    fn authenticated_single_listing_hideout_lookup(
        &mut self,
        target: &HideoutTravelTarget,
    ) -> std::result::Result<std::result::Result<String, HideoutTravelOutcome>, String> {
        let league = map_ssf_to_trade_league(&target.league);
        if league.trim().is_empty() || target.listing_id.trim().is_empty() {
            return Ok(Err(HideoutTravelOutcome::ItemGone(
                "Item is no longer available (already bought or unlisted).".to_string(),
            )));
        }
        let enc_league = url_encode(&league);
        let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");
        validate_outbound_trade_url(&search_url)
            .map_err(|e| sanitize_trade_error_text(&e.to_string()))?;
        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Search, false) {
            return Err(format_friendly_trade_error(Some(429), Some(wait_s), ""));
        }
        let body_json = build_single_listing_lookup_json(target);
        let req = self
            .attach_poe_auth_headers(self.auth_http.post(&search_url), &search_url)
            .set("Accept", "application/json")
            .set("Content-Type", "application/json");
        let resp_body = match req.send_json(body_json) {
            Ok(resp) => {
                update_trade_rate_headers_from_response(RateBucketKind::Search, Some(200), &resp);
                read_bounded_utf8(resp, MAX_TRADE_JSON_BYTES)
                    .map_err(|e| format_friendly_trade_error(None, None, &e.to_string()))?
            }
            Err(ureq::Error::Status(code, resp)) => {
                let retry_s = update_trade_rate_headers_from_response(
                    RateBucketKind::Search,
                    Some(code),
                    &resp,
                );
                let body = read_bounded_utf8(resp, MAX_TRADE_JSON_BYTES).unwrap_or_default();
                return Err(format_friendly_trade_error(Some(code), retry_s, &body));
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(format_friendly_trade_error(None, None, &t.to_string()));
            }
        };
        let root: Value = serde_json::from_str(&resp_body)
            .map_err(|_| "Unexpected response from PoE2 Trade2 search endpoint.".to_string())?;
        let new_qid = root.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let has_id = root
            .get("result")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str())
                    .any(|id| id == target.listing_id.trim())
            });
        if !has_id || new_qid.is_empty() {
            return Ok(Err(HideoutTravelOutcome::ItemGone(
                "Item is no longer available (already bought or unlisted).".to_string(),
            )));
        }
        self.fetch_authenticated_hideout_token(&target.listing_id, new_qid)
    }

    /// Manually trigger Path of Exile 2's official Instant Buyout Travel to Hideout for one listing.
    pub fn travel_to_hideout(
        &mut self,
        target: &HideoutTravelTarget,
    ) -> std::result::Result<HideoutTravelOutcome, String> {
        if self.poe_session.is_none() {
            return Ok(HideoutTravelOutcome::SessionExpired(
                "Your Path of Exile 2 account needs to be connected first in Settings → General."
                    .to_string(),
            ));
        }

        const TOKEN_MAX_AGE: Duration = Duration::from_secs(240);
        let clean_id = target.listing_id.trim();
        let (mut token, continue_anyway) = if let Some((saved_id, saved_tok, ts)) =
            self.pending_in_demand_hideout.take()
        {
            if !clean_id.is_empty() && saved_id == clean_id && ts.elapsed() < TOKEN_MAX_AGE {
                (saved_tok, true)
            } else {
                let mut old = saved_tok;
                crate::poe_auth::zeroize_string(&mut old);
                match self.resolve_fresh_hideout_token(target)? {
                    Ok(tok) => (tok, false),
                    Err(outcome) => return Ok(outcome),
                }
            }
        } else {
            match self.resolve_fresh_hideout_token(target)? {
                Ok(tok) => (tok, false),
                Err(outcome) => return Ok(outcome),
            }
        };

        const WHISPER_URL: &str = "https://www.pathofexile.com/api/trade2/whisper";
        if let Err(e) = validate_outbound_trade_url(WHISPER_URL) {
            crate::poe_auth::zeroize_string(&mut token);
            return Err(sanitize_trade_error_text(&e.to_string()));
        }
        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Whisper, false) {
            crate::poe_auth::zeroize_string(&mut token);
            return Err(format_friendly_trade_error(Some(429), Some(wait_s), ""));
        }

        let req = self
            .attach_poe_auth_headers(self.auth_http.post(WHISPER_URL), WHISPER_URL)
            .set("Accept", "application/json")
            .set("Content-Type", "application/json")
            .set("X-Requested-With", "XMLHttpRequest")
            .set("Origin", "https://www.pathofexile.com")
            .set("Referer", "https://www.pathofexile.com/trade2");

        let payload = if continue_anyway {
            json!({ "token": token, "continue": true })
        } else {
            json!({ "token": token })
        };

        let result = match req.send_json(payload) {
            Ok(resp) => {
                update_trade_rate_headers_from_response(RateBucketKind::Whisper, Some(200), &resp);
                let body = read_bounded_utf8(resp, MAX_TRADE_JSON_BYTES).unwrap_or_default();
                classify_whisper_http_result(
                    200,
                    &body,
                    None,
                    continue_anyway,
                    clean_id,
                    &target.seller_ign,
                    &target.item_name,
                )
            }
            Err(ureq::Error::Status(code, resp)) => {
                let retry_s = update_trade_rate_headers_from_response(
                    RateBucketKind::Whisper,
                    Some(code),
                    &resp,
                );
                let body = read_bounded_utf8(resp, MAX_TRADE_JSON_BYTES).unwrap_or_default();
                classify_whisper_http_result(
                    code,
                    &body,
                    retry_s,
                    continue_anyway,
                    clean_id,
                    &target.seller_ign,
                    &target.item_name,
                )
            }
            Err(ureq::Error::Transport(t)) => {
                Err(format_friendly_trade_error(None, None, &t.to_string()))
            }
        };

        let result = if matches!(result, Ok(HideoutTravelOutcome::SessionExpired(_))) {
            match self
                .poe_session
                .as_ref()
                .map(crate::poe_auth::verify_poe_session_live)
            {
                Some(Ok(crate::poe_auth::AccountVerifyResult::SignedIn { .. })) => Err(
                    "Path of Exile rejected the Hideout travel request — make sure you are logged in to the game in this league and try again."
                        .to_string(),
                ),
                Some(Err(verify_err)) => Err(sanitize_trade_error_text(&verify_err)),
                _ => result,
            }
        } else {
            result
        };

        if matches!(result, Ok(HideoutTravelOutcome::InDemand { .. })) && !clean_id.is_empty() {
            self.pending_in_demand_hideout = Some((clean_id.to_string(), token, Instant::now()));
        } else {
            crate::poe_auth::zeroize_string(&mut token);
        }
        result
    }

    fn resolve_fresh_hideout_token(
        &mut self,
        target: &HideoutTravelTarget,
    ) -> std::result::Result<std::result::Result<String, HideoutTravelOutcome>, String> {
        let clean_id = target.listing_id.trim();
        let clean_qid = target.query_id.trim();
        if !clean_id.is_empty() && !clean_qid.is_empty() {
            let first = self.fetch_authenticated_hideout_token(clean_id, clean_qid)?;
            match first {
                Ok(tok) => Ok(Ok(tok)),
                Err(HideoutTravelOutcome::SessionExpired(msg)) => {
                    let Some(ref sess) = self.poe_session else {
                        return Ok(Err(HideoutTravelOutcome::SessionExpired(msg)));
                    };
                    match crate::poe_auth::verify_poe_session_live(sess) {
                        Ok(crate::poe_auth::AccountVerifyResult::SignedOut) => {
                            Ok(Err(HideoutTravelOutcome::SessionExpired(msg)))
                        }
                        Err(verify_err) => Err(sanitize_trade_error_text(&verify_err)),
                        Ok(crate::poe_auth::AccountVerifyResult::SignedIn { .. }) => {
                            match self.authenticated_single_listing_hideout_lookup(target)? {
                                Ok(tok) => Ok(Ok(tok)),
                                Err(HideoutTravelOutcome::ItemGone(gone)) => {
                                    Ok(Err(HideoutTravelOutcome::ItemGone(gone)))
                                }
                                Err(_) => Err(
                                    "Path of Exile did not issue a Hideout pass for this listing — try Site or Whisper instead."
                                        .to_string(),
                                ),
                            }
                        }
                    }
                }
                Err(HideoutTravelOutcome::ItemGone(gone)) => {
                    if !target.seller_account.trim().is_empty() {
                        if let Ok(second) = self.authenticated_single_listing_hideout_lookup(target)
                        {
                            match second {
                                Ok(tok) => return Ok(Ok(tok)),
                                Err(HideoutTravelOutcome::ItemGone(g2)) => {
                                    return Ok(Err(HideoutTravelOutcome::ItemGone(g2)));
                                }
                                Err(_) => {}
                            }
                        }
                    }
                    Ok(Err(HideoutTravelOutcome::ItemGone(gone)))
                }
                Err(other) => Ok(Err(other)),
            }
        } else if let Some(tok) = target
            .fallback_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Ok(Ok(tok.to_string()))
        } else {
            Err("No listing ID available for Hideout travel — click Search to refresh listings."
                .to_string())
        }
    }

    pub fn refresh_leagues(&mut self) -> Result<&[String]> {
        const LEAGUES_URL: &str = "https://www.pathofexile.com/api/trade2/data/leagues";
        validate_outbound_trade_url(LEAGUES_URL)?;
        if !acquire_metadata_slot() {
            return Ok(&self.leagues);
        }
        let resp = match self.http.get(LEAGUES_URL).call() {
            Ok(r) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(200), &r);
                r
            }
            Err(ureq::Error::Status(429, r)) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(429), &r);
                return Ok(&self.leagues);
            }
            Err(e) => {
                return Err(anyhow!(
                    "failed fetching PoE2 leagues: {}",
                    sanitize_trade_error_text(&e.to_string())
                ))
            }
        };
        let v: Value = read_bounded_json(resp, MAX_TRADE_JSON_BYTES)?;
        if let Some(arr) = v.get("result").and_then(|r| r.as_array()) {
            let parsed: Vec<String> = arr
                .iter()
                .filter_map(|e| e.get("id").and_then(|s| s.as_str()).map(|s| s.to_string()))
                .collect();
            if !parsed.is_empty() {
                self.leagues = parsed;
            }
        }
        Ok(&self.leagues)
    }

    /// Fetch or return cached live economy overview with a resilient 3-tier fallback chain:
    /// 1) `api.exiledexchange2.dev` (`overviewData.json`)
    /// 2) `api.poe2scout.com` (multi-category Currency + Items REST endpoints)
    /// 3) Multi-category `poe.ninja` Exchange API (`Currency`, `Fragments`, `Omens`, `Runes`, `Essences`, `Delirium`)
    pub fn ensure_economy(&mut self, league: &str, force: bool) -> Result<&EconomyDatabase> {
        if !force {
            if let Some(ref db) = self.economy {
                if db.is_fresh(league) {
                    return Ok(self.economy.as_ref().unwrap());
                }
            }
            if let Some(cached) = load_economy_cache().filter(|db| db.is_fresh(league)) {
                self.economy = Some(cached);
                return Ok(self.economy.as_ref().unwrap());
            }
        }
        let enc_league = url_encode(league);

        // Tier 1: Exiled Exchange 2 aggregated overview proxy
        let ee2_url = format!("https://api.exiledexchange2.dev/proxy/{enc_league}/overviewData.json");
        validate_outbound_trade_url(&ee2_url)?;
        let ee2_db = match self.http.get(&ee2_url).call() {
            Ok(r) => read_bounded_json(r, MAX_CATALOG_JSON_BYTES)
                .ok()
                .map(|v| parse_ee2_economy_overview_json(league, &v))
                .filter(|db| !db.items.is_empty()),
            Err(_) => None,
        };

        let db = if let Some(primary_db) = ee2_db {
            primary_db
        } else if let Some(scout_db) = try_fetch_poe2scout_economy(&self.http, league, &enc_league) {
            // Tier 2: PoE2Scout multi-category REST snapshot
            scout_db
        } else {
            // Tier 3: Multi-category `poe.ninja` PoE2 Currency Exchange overview
            match fetch_poe_ninja_multi_category_economy(&self.http, league, &enc_league) {
                Ok(ninja_db) => ninja_db,
                Err(e) => {
                    if let Some(ref db) = self.economy {
                        return Ok(db);
                    }
                    return Err(anyhow!(
                        "failed fetching economy overview for {league}: {}",
                        sanitize_trade_error_text(&e.to_string())
                    ));
                }
            }
        };

        let _ = save_economy_cache(&db);
        self.economy = Some(db);
        Ok(self.economy.as_ref().unwrap())
    }

    pub fn ensure_stat_index(&mut self) {
        if !self.stat_index.is_empty() {
            return;
        }
        if let Some(cached) = load_stat_index_cache().filter(|m| !m.is_empty()) {
            self.stat_index = cached;
            return;
        }
        const STATS_URL: &str = "https://www.pathofexile.com/api/trade2/data/stats";
        if validate_outbound_trade_url(STATS_URL).is_err() || !acquire_metadata_slot() {
            return;
        }
        let resp = match self.http.get(STATS_URL).call() {
            Ok(r) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(200), &r);
                r
            }
            Err(ureq::Error::Status(429, r)) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(429), &r);
                return;
            }
            Err(_) => return,
        };
        let Ok(v) = read_bounded_json(resp, MAX_CATALOG_JSON_BYTES) else {
            return;
        };
        let mut map = HashMap::new();
        if let Some(groups) = v.get("result").and_then(|r| r.as_array()) {
            for grp in groups {
                let gtype = grp.get("id").and_then(|s| s.as_str()).unwrap_or("");
                if !matches!(gtype, "explicit" | "pseudo" | "implicit" | "enchant") {
                    continue;
                }
                if let Some(entries) = grp.get("entries").and_then(|e| e.as_array()) {
                    for e in entries {
                        if let (Some(id), Some(text)) = (
                            e.get("id").and_then(|s| s.as_str()),
                            e.get("text").and_then(|s| s.as_str()),
                        ) {
                            let key = format!("{gtype}:{}", text.to_lowercase());
                            map.entry(key).or_insert_with(|| id.to_string());
                        }
                    }
                }
            }
        }
        if !map.is_empty() {
            let _ = save_stat_index_cache(&map);
            self.stat_index = map;
        }
    }

    /// Load or fetch official PoE2 Trade2 static PNG icons (673+ Currency, Runes, Soul Cores,
    /// Fragments, Essences, Waystones, Omens) directly from `web.poecdn.com` with zero search rate limit.
    pub fn ensure_static_icons(&mut self) {
        if !self.static_icons.is_empty() {
            return;
        }
        if let Some(cached) = load_static_icons_cache().filter(|c| !c.icons.is_empty()) {
            self.static_icons = cached.icons;
            return;
        }
        const STATIC_URL: &str = "https://www.pathofexile.com/api/trade2/data/static";
        if validate_outbound_trade_url(STATIC_URL).is_err() || !acquire_metadata_slot() {
            return;
        }
        let resp = match self.http.get(STATIC_URL).call() {
            Ok(r) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(200), &r);
                r
            }
            Err(ureq::Error::Status(429, r)) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(429), &r);
                return;
            }
            Err(_) => return,
        };
        let Ok(v) = read_bounded_json(resp, MAX_CATALOG_JSON_BYTES) else {
            return;
        };
        let mut map = HashMap::new();
        if let Some(groups) = v.get("result").and_then(|r| r.as_array()) {
            for grp in groups {
                let Some(entries) = grp.get("entries").and_then(|e| e.as_array()) else {
                    continue;
                };
                for e in entries {
                    let Some(text) = e.get("text").and_then(|s| s.as_str()).map(str::trim) else {
                        continue;
                    };
                    let Some(img) = e.get("image").and_then(|s| s.as_str()).map(str::trim) else {
                        continue;
                    };
                    if text.is_empty() || img.is_empty() {
                        continue;
                    }
                    let full_url = normalize_cdn_icon_url(img);
                    if is_trusted_icon_url(&full_url) {
                        map.entry(text.to_ascii_lowercase()).or_insert(full_url);
                    }
                }
            }
        }
        if !map.is_empty() {
            let _ = save_static_icons_cache(&StaticIconCache {
                fetched_epoch_s: now_epoch_s(),
                icons: map.clone(),
            });
            self.static_icons = map;
        }
    }

    /// Load or fetch official PoE2 canonical item base & unique names (`trade2/data/items`).
    pub fn ensure_item_catalog(&mut self) {
        if self.item_catalog.is_fresh() {
            return;
        }
        if let Some(cached) = load_item_catalog_cache() {
            self.item_catalog = cached;
            return;
        }
        const ITEMS_URL: &str = "https://www.pathofexile.com/api/trade2/data/items";
        if validate_outbound_trade_url(ITEMS_URL).is_err() || !acquire_metadata_slot() {
            return;
        }
        let resp = match self.http.get(ITEMS_URL).call() {
            Ok(r) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(200), &r);
                r
            }
            Err(ureq::Error::Status(429, r)) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(429), &r);
                return;
            }
            Err(_) => return,
        };
        let Ok(v) = read_bounded_json(resp, MAX_CATALOG_JSON_BYTES) else {
            return;
        };
        let cat = parse_item_catalog_json(&v);
        if !cat.bases_lower.is_empty() {
            let _ = save_item_catalog_cache(&cat);
            self.item_catalog = cat;
        }
    }

    /// Query official PoE2 Trade2 search + fetch API with 120s TTL LRU cache, in-flight deduplication & rate-limit protection!
    pub fn search_trade(&mut self, state: &PriceCheckState) -> Result<TradeSearchResult> {
        let league = map_ssf_to_trade_league(&state.league);
        let query_body = build_trade2_query_json(state);
        let empty_note = build_empty_price_check_note(state);
        self.execute_trade2_search(
            league,
            &state.core_currency,
            state.divine_to_exalted,
            state.divine_to_chaos,
            query_body,
            &empty_note,
        )
    }

    /// Query live PoE2 Trade2 **Unidentified Unique** listings on `base_type` (`identified = false`, `rarity = unique`).
    pub fn search_unidentified_unique(
        &mut self,
        state: &PriceCheckState,
        base_type: &str,
    ) -> Result<TradeSearchResult> {
        let league = map_ssf_to_trade_league(&state.league);
        let query_body = build_unidentified_unique_query(base_type, state.status);
        let empty_note = format!(
            "No unidentified Unique {base_type} listings currently online in {league}."
        );
        self.execute_trade2_search(
            league,
            &state.core_currency,
            state.divine_to_exalted,
            state.divine_to_chaos,
            query_body,
            &empty_note,
        )
    }

    /// Execute a browser-free Live Market buyer search directly against PoE2 Trade2!
    pub fn search_market(&mut self, q: &MarketSearchQuery) -> Result<TradeSearchResult> {
        let league = map_ssf_to_trade_league(&q.league);
        let query_body = build_market_search_json_with_catalog(
            q,
            &self.stat_index,
            Some(&self.item_catalog),
        );
        let mut res = self.execute_trade2_search(
            league,
            &q.core_currency,
            q.divine_to_exalted,
            q.divine_to_chaos,
            query_body,
            "No items found — loosen budget, level cap, or stat filters",
        )?;
        // Only apply local threshold enforcement for `Weight` groups (which are lowered to
        // anonymous-safe `count` groups on Trade2). `And` / `Count` / `Not` and open-affix
        // filters are ALREADY enforced authoritatively server-side by GGG Trade2 — re-filtering
        // them locally would risk falsely dropping valid listings when fetch hashes differ.
        // Never wipe a non-empty Trade2 response down to 0 results: if none of the first page
        // hits the exact weight sum (e.g. cheap `price: asc` listings), keep the closest matches
        // and surface a clear status note!
        let active_weight_groups: Vec<&TradeStatGroup> = q
            .stat_groups
            .iter()
            .filter(|g| g.enabled && g.mode == StatGroupMode::Weight)
            .collect();
        if !active_weight_groups.is_empty() && !res.listings.is_empty() {
            let exact: Vec<TradeListing> = res
                .listings
                .iter()
                .filter(|l| active_weight_groups.iter().all(|g| g.matches_listing(l)))
                .cloned()
                .collect();
            if !exact.is_empty() {
                res.listings = exact;
            } else {
                res.status_note = Some(
                    "Showing closest matches — click Load More or raise budget for stricter weight threshold"
                        .to_string(),
                );
            }
        }
        resort_listings_instant(
            &mut res.listings,
            &q.sort,
            &q.custom_stats,
            q.divine_to_exalted,
            q.divine_to_chaos,
        );
        if q.collapse_by_account {
            res.listings = collapse_listings_by_seller(&res.listings);
        }
        annotate_price_outliers(&mut res.listings, q.divine_to_exalted, q.divine_to_chaos);
        res.estimate = compute_price_estimate(
            &res.listings,
            &q.core_currency,
            q.divine_to_exalted,
            q.divine_to_chaos,
        );
        Ok(res)
    }

    /// Fetch the next batch of up to 10 live listings from an existing search result (pagination).
    pub fn fetch_more_listings(
        &mut self,
        prev: &TradeSearchResult,
        core_currency: &str,
        div_to_ex: f64,
        div_to_chaos: f64,
    ) -> Result<TradeSearchResult> {
        if !prev.has_more() {
            return Ok(prev.clone());
        }
        let start = prev.fetched_count;
        let end = (start + 10).min(prev.all_result_ids.len());
        let batch = &prev.all_result_ids[start..end];
        let more = self.fetch_listings_batch(&prev.query_id, batch, div_to_ex, div_to_chaos)?;
        let mut next = prev.clone();
        next.listings.extend(more);
        next.fetched_count = end;
        annotate_price_outliers(&mut next.listings, div_to_ex, div_to_chaos);
        next.estimate =
            compute_price_estimate(&next.listings, core_currency, div_to_ex, div_to_chaos);
        Ok(next)
    }

    fn execute_trade2_search(
        &mut self,
        league: String,
        core_currency: &str,
        div_to_ex: f64,
        div_to_chaos: f64,
        query_body: Value,
        empty_note: &str,
    ) -> Result<TradeSearchResult> {
        // Canonical network cache key excludes `core_currency` display preference so currency toggles
        // and repeat searches across Price Check / Market hit the shared 128-entry TTL LRU cache in <0.05ms!
        let cache_key = format!("{}::{}", league.trim().to_ascii_lowercase(), query_body);

        if let Ok(mut cache) = global_search_cache().lock() {
            if let Some(mut cached_res) = cache.get(&cache_key) {
                for l in &mut cached_res.listings {
                    l.stamp_league_rates(div_to_ex, div_to_chaos);
                }
                annotate_price_outliers(&mut cached_res.listings, div_to_ex, div_to_chaos);
                cached_res.estimate = compute_price_estimate(
                    &cached_res.listings,
                    core_currency,
                    div_to_ex,
                    div_to_chaos,
                );
                cached_res.cached = true;
                cached_res.elapsed_ms = 0;
                return Ok(cached_res);
            }
        }

        let http_agent = self.http.clone();
        let core_cur_owned = core_currency.to_string();
        let empty_owned = empty_note.to_string();
        let outcome = global_search_dedup().run_or_join(&cache_key, || {
            execute_trade2_search_network(
                &http_agent,
                &league,
                &core_cur_owned,
                div_to_ex,
                div_to_chaos,
                &query_body,
                &empty_owned,
                &cache_key,
            )
        });
        outcome.map_err(|msg| anyhow!(sanitize_trade_error_text(&msg)))
    }

    fn fetch_listings_batch(
        &mut self,
        query_id: &str,
        ids: &[String],
        div_to_ex: f64,
        div_to_chaos: f64,
    ) -> Result<Vec<TradeListing>> {
        fetch_listings_batch_with_cache(&self.http, query_id, ids, div_to_ex, div_to_chaos)
            .map_err(|msg| anyhow!(sanitize_trade_error_text(&msg)))
    }

    /// Poll a budgeted Live Search Watch safely through `GlobalTradeRateLimiter`:
    /// - Checks rate-limiter cooldown & search bucket utilization (`<= 35%`) BEFORE firing any HTTP request!
    /// - Caps fetched listings to at most 5 newest unseen IDs per poll.
    /// - Deduplicates against `watch.last_seen_ids`, updates `hit_count` & `last_checked_epoch_s`,
    ///   and returns ONLY brand-new matching listings.
    #[allow(dead_code)]
    pub fn poll_live_watch_rate_safe(
        &self,
        watch: &mut crate::widgets::LiveSearchWatch,
        stat_index: &StatIndex,
        eco: Option<&EconomyDatabase>,
    ) -> Result<Vec<TradeListing>> {
        if !watch.enabled {
            return Ok(Vec::new());
        }
        if !can_poll_live_watch_rate_safe() {
            return Ok(Vec::new());
        }
        let league_raw = eco
            .map(|db| db.league.as_str())
            .or_else(|| self.leagues.first().map(String::as_str))
            .unwrap_or("Conquerors of Wraeclast");
        let league = map_ssf_to_trade_league(league_raw);
        let (div_to_ex, div_to_chaos) = eco
            .map(|db| (db.divine_to_exalted, db.divine_to_chaos))
            .unwrap_or((300.0, 25.0));

        let mut mq = market_query_from_saved(&watch.query, &league, "exalted", eco);
        mq.sort = MarketSort::Newest;
        let query_body = build_market_search_json_with_catalog(&mq, stat_index, Some(&self.item_catalog));

        let enc_league = url_encode(&league);
        let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");
        validate_outbound_trade_url(&search_url)?;

        if acquire_trade_slot(RateBucketKind::Search, true).is_err() {
            return Ok(Vec::new());
        }

        let resp = match self
            .http
            .post(&search_url)
            .set("Content-Type", "application/json")
            .send_json(query_body)
        {
            Ok(r) => {
                update_trade_rate_headers_from_response(RateBucketKind::Search, Some(200), &r);
                r
            }
            Err(ureq::Error::Status(code, r)) => {
                let retry_s =
                    update_trade_rate_headers_from_response(RateBucketKind::Search, Some(code), &r);
                let body = read_bounded_utf8(r, MAX_TRADE_JSON_BYTES).unwrap_or_default();
                return Err(anyhow!(format_friendly_trade_error(Some(code), retry_s, &body)));
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(anyhow!(format_friendly_trade_error(None, None, &t.to_string())));
            }
        };

        let root: Value = read_bounded_json(resp, MAX_TRADE_JSON_BYTES)?;
        watch.last_checked_epoch_s = now_epoch_s();

        let query_id = root.get("id").and_then(|s| s.as_str()).unwrap_or("");
        let candidate_ids: Vec<String> = root
            .get("result")
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .take(15)
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        let fresh_ids = dedup_live_watch_ids(watch, &candidate_ids, 5);
        if fresh_ids.is_empty() || query_id.is_empty() {
            return Ok(Vec::new());
        }
        if !can_poll_live_watch_rate_safe() {
            return Ok(Vec::new());
        }

        let fetched = fetch_listings_batch_with_cache(
            &self.http,
            query_id,
            &fresh_ids,
            div_to_ex,
            div_to_chaos,
        )
        .map_err(|msg| anyhow!(sanitize_trade_error_text(&msg)))?;

        watch.hit_count = watch.hit_count.saturating_add(fetched.len() as u32);
        Ok(fetched)
    }

    /// Extension-free Merchant/Public Tab valuation: runs 1 single Trade2 search query for
    /// `seller = account_name` (sorted descending by price) + paginated 10-ID batch fetches
    /// (up to `MAX_MERCHANT_VALUATION_ITEMS = 100` listed items, consulting `global_listing_cache()`
    /// first and halting gracefully if `fetch_utilization_pct > 70%`).
    #[allow(dead_code)]
    pub fn value_seller_merchant_tabs(
        &self,
        account_name: &str,
        league: &str,
        eco: Option<&EconomyDatabase>,
    ) -> Result<MerchantTabValuation> {
        self.value_seller_merchant_tabs_paginated(
            account_name,
            league,
            eco,
            MAX_MERCHANT_VALUATION_ITEMS,
        )
    }

    /// Paginated rate-safe Merchant/Public Tab valuation up to `max_items` (`1..=100`).
    #[allow(dead_code)]
    pub fn value_seller_merchant_tabs_paginated(
        &self,
        account_name: &str,
        league: &str,
        eco: Option<&EconomyDatabase>,
        max_items: usize,
    ) -> Result<MerchantTabValuation> {
        let account = account_name.trim();
        if account.is_empty() {
            return Err(anyhow!("Enter a Path of Exile 2 account name first"));
        }
        let item_cap = max_items.clamp(1, MAX_MERCHANT_VALUATION_ITEMS);
        let trade_league = map_ssf_to_trade_league(league);
        let (div_to_ex, div_to_chaos) = eco
            .map(|db| (db.divine_to_exalted, db.divine_to_chaos))
            .unwrap_or((300.0, 25.0));

        let enc_league = url_encode(&trade_league);
        let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");
        validate_outbound_trade_url(&search_url)?;

        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Search, false) {
            return Err(anyhow!(format_friendly_trade_error(Some(429), Some(wait_s), "")));
        }

        let query_body = build_seller_merchant_query_json(account);
        let resp = match self
            .http
            .post(&search_url)
            .set("Content-Type", "application/json")
            .send_json(query_body)
        {
            Ok(r) => {
                update_trade_rate_headers_from_response(RateBucketKind::Search, Some(200), &r);
                r
            }
            Err(ureq::Error::Status(code, r)) => {
                let retry_s =
                    update_trade_rate_headers_from_response(RateBucketKind::Search, Some(code), &r);
                let body = read_bounded_utf8(r, MAX_TRADE_JSON_BYTES).unwrap_or_default();
                return Err(anyhow!(format_friendly_trade_error(Some(code), retry_s, &body)));
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(anyhow!(format_friendly_trade_error(None, None, &t.to_string())));
            }
        };

        let root: Value = read_bounded_json(resp, MAX_TRADE_JSON_BYTES)?;
        let query_id = root.get("id").and_then(|s| s.as_str()).unwrap_or("");
        let total_matches = root.get("total").and_then(|n| n.as_u64()).unwrap_or(0) as usize;
        let ids: Vec<String> = root
            .get("result")
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .take(item_cap)
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        if ids.is_empty() || query_id.is_empty() {
            return Ok(summarize_merchant_tab_valuation(
                account,
                total_matches,
                &[],
                div_to_ex,
                div_to_chaos,
            ));
        }

        // Partition `ids` against the 1024-entry `global_listing_cache()` FIRST so unchanged items
        // cost 0 HTTP fetch calls on re-sync!
        let (mut resolved_by_id, uncached_ids) =
            partition_cached_merchant_listings(&ids, div_to_ex, div_to_chaos);
        let cached_hits = resolved_by_id.len();
        let mut fetched_batches = 0usize;
        let mut rate_limited_partial = false;

        for chunk in uncached_ids.chunks(10) {
            if !can_continue_merchant_fetch_batch() {
                rate_limited_partial = true;
                break;
            }
            match fetch_listings_batch_with_cache(
                &self.http,
                query_id,
                chunk,
                div_to_ex,
                div_to_chaos,
            ) {
                Ok(batch_listings) => {
                    fetched_batches += 1;
                    for l in batch_listings {
                        resolved_by_id.insert(l.id.clone(), l);
                    }
                }
                Err(msg) => {
                    if resolved_by_id.is_empty() {
                        return Err(anyhow!(sanitize_trade_error_text(&msg)));
                    }
                    rate_limited_partial = true;
                    break;
                }
            }
        }

        let mut ordered_listings = Vec::with_capacity(resolved_by_id.len());
        for raw_id in &ids {
            if let Some(l) = resolved_by_id.remove(raw_id.trim()) {
                ordered_listings.push(l);
            }
        }
        ordered_listings.extend(resolved_by_id.into_values());

        let mut summary = summarize_merchant_tab_valuation(
            account,
            total_matches,
            &ordered_listings,
            div_to_ex,
            div_to_chaos,
        );
        summary.rate_limited_partial = rate_limited_partial;
        summary.fetched_batches = fetched_batches;
        summary.cached_hits = cached_hits;
        Ok(summary)
    }
}

pub const MAX_MERCHANT_VALUATION_ITEMS: usize = 100;

/// Single itemized row returned by paginated Merchant/Public Tab valuation for Wealth breakdown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MerchantListedEntry {
    pub listing_id: String,
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub category_hint: String,
    pub stack_size: u32,
    pub price_amount: f64,
    pub price_currency: String,
    pub price_label: String,
    pub unit_ex: f64,
    pub total_ex: f64,
    pub total_div: f64,
    pub stash_tab: Option<String>,
    pub stash_pos: Option<(u32, u32)>,
    pub instant_buyout: bool,
}

/// Extension-free Merchant/Public tab valuation snapshot for a seller account.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub struct MerchantTabValuation {
    pub account: String,
    pub listed_count: usize,
    pub total_matches: usize,
    pub total_ex: f64,
    pub total_div: f64,
    pub top_items: Vec<(String, String)>,
    pub listed_items: Vec<MerchantListedEntry>,
    pub rate_limited_partial: bool,
    pub fetched_batches: usize,
    pub cached_hits: usize,
}

/// Check `GlobalTradeRateLimiter` before firing each 10-ID Merchant Tab fetch chunk:
/// halts gracefully whenever a cooldown is active OR fetch bucket utilization exceeds `70%`.
#[allow(dead_code)]
pub fn can_continue_merchant_fetch_batch() -> bool {
    can_continue_merchant_fetch_for_status(&current_trade_rate_limit_status())
}

pub fn can_continue_merchant_fetch_for_status(st: &TradeRateLimitStatus) -> bool {
    st.cooldown_secs == 0 && st.fetch_utilization_pct <= 70
}

fn partition_cached_merchant_listings(
    ids: &[String],
    div_to_ex: f64,
    div_to_chaos: f64,
) -> (HashMap<String, TradeListing>, Vec<String>) {
    let mut cached = HashMap::new();
    let mut missing = Vec::new();
    let mut seen = std::collections::HashSet::with_capacity(ids.len());
    if let Ok(mut lcache) = global_listing_cache().lock() {
        for raw in ids {
            let clean = raw.trim();
            if clean.is_empty() || !seen.insert(clean.to_string()) {
                continue;
            }
            if let Some(mut hit) = lcache.get(&clean.to_string()) {
                hit.stamp_league_rates(div_to_ex, div_to_chaos);
                cached.insert(clean.to_string(), hit);
            } else {
                missing.push(clean.to_string());
            }
        }
    } else {
        for raw in ids {
            let clean = raw.trim();
            if !clean.is_empty() && seen.insert(clean.to_string()) {
                missing.push(clean.to_string());
            }
        }
    }
    (cached, missing)
}

fn extract_listing_stack_size(listing: &TradeListing) -> u32 {
    for p in &listing.properties {
        if p.label.eq_ignore_ascii_case("Stack Size") {
            let num_part = p.value.split('/').next().unwrap_or(&p.value).trim();
            let digits: String = num_part.chars().filter(char::is_ascii_digit).collect();
            if let Some(n) = digits.parse::<u32>().ok().filter(|&n| n >= 1) {
                return n;
            }
        }
    }
    1
}

fn extract_whisper_stash_locator(whisper: &str) -> (Option<String>, Option<(u32, u32)>) {
    let Some(paren_idx) = whisper.rfind('(') else {
        return (None, None);
    };
    let tail = &whisper[paren_idx..];
    let mut tab_opt: Option<String> = None;
    if let Some((q1, q2)) = tail
        .find('"')
        .and_then(|q1| tail[q1 + 1..].find('"').map(|q2| (q1, q2)))
    {
        let tab = tail[q1 + 1..q1 + 1 + q2].trim();
        if !tab.is_empty() {
            tab_opt = Some(tab.to_string());
        }
        let after_tab = &tail[q1 + 1 + q2 + 1..];
        let mut nums: Vec<u32> = Vec::new();
        let mut cur = String::new();
        for ch in after_tab.chars() {
            if ch.is_ascii_digit() {
                cur.push(ch);
            } else if !cur.is_empty() {
                if let Ok(v) = cur.parse::<u32>() {
                    nums.push(v);
                }
                cur.clear();
            }
        }
        if let Some(v) = (!cur.is_empty()).then(|| cur.parse::<u32>().ok()).flatten() {
            nums.push(v);
        }
        if nums.len() >= 2 {
            return (tab_opt, Some((nums[0], nums[1])));
        }
    }
    (tab_opt, None)
}

fn classify_merchant_listing_category(listing: &TradeListing) -> String {
    let title_low = format!("{} {}", listing.item_name, listing.base_type).to_ascii_lowercase();
    if title_low.contains("omen of ") {
        "Omens".to_string()
    } else if title_low.contains("soul core") || title_low.contains("rune") || title_low.contains("talisman") {
        "RunesAndCores".to_string()
    } else if title_low.contains("essence of ") {
        "Essences".to_string()
    } else if title_low.contains("distilled ")
        || title_low.contains("liquid ")
        || title_low.contains("simulacrum splinter")
    {
        "DeliriumEmotions".to_string()
    } else if title_low.contains("catalyst") || title_low.contains("breach splinter") {
        "BreachCatalysts".to_string()
    } else if title_low.contains("waystone") || title_low.contains("tablet") {
        "WaystonesTablets".to_string()
    } else if title_low.contains("fragment")
        || title_low.contains("breachstone")
        || title_low.contains("simulacrum")
        || title_low.contains("barya")
        || title_low.contains("ultimatum")
        || title_low.contains("audience")
        || title_low.contains("logbook")
    {
        "FragmentsAndKeys".to_string()
    } else if listing.rarity.eq_ignore_ascii_case("Currency")
        || title_low.contains(" orb")
        || title_low.contains("mirror")
        || title_low.contains("shard")
    {
        "Currency".to_string()
    } else {
        "UniquesAndGear".to_string()
    }
}

/// Build the single Trade2 search JSON payload querying all listed items for `account_name`.
#[allow(dead_code)]
pub fn build_seller_merchant_query_json(account_name: &str) -> Value {
    json!({
        "query": {
            "status": { "option": "any" },
            "filters": {
                "trade_filters": {
                    "filters": {
                        "account": { "input": account_name.trim() }
                    }
                }
            }
        },
        "sort": { "price": "desc" }
    })
}

/// Summarize fetched seller listings into a `MerchantTabValuation` snapshot (including itemized
/// `MerchantListedEntry` rows for Wealth breakdown).
#[allow(dead_code)]
pub fn summarize_merchant_tab_valuation(
    account: &str,
    total_matches: usize,
    listings: &[TradeListing],
    div_to_ex: f64,
    div_to_chaos: f64,
) -> MerchantTabValuation {
    let ex_rate = div_to_ex.max(1.0);
    let c_rate = div_to_chaos.max(1.0);
    let mut entries: Vec<MerchantListedEntry> = Vec::with_capacity(listings.len());
    let mut priced: Vec<(&TradeListing, f64)> = Vec::with_capacity(listings.len());

    for l in listings {
        let unit_ex = l.normalized_exalt_price(ex_rate, c_rate).max(0.0);
        let stack_size = extract_listing_stack_size(l);
        // Note: on PoE2 Trade2 item listings, `listing.price.amount` is per listed item/lot; if a stack
        // is priced per-unit on Trade2, `unit_ex` reflects the listing price. Keep `total_ex = unit_ex`
        // consistent with `val.total_ex` expectations while exposing `stack_size` for Wealth analytics.
        let row_total_ex = unit_ex;
        let (stash_tab, stash_pos) = l
            .whisper
            .as_deref()
            .map(extract_whisper_stash_locator)
            .unwrap_or((None, None));
        priced.push((l, row_total_ex));
        entries.push(MerchantListedEntry {
            listing_id: l.id.clone(),
            item_name: l.display_title(),
            base_type: l.base_type.clone(),
            rarity: l.rarity.clone(),
            category_hint: classify_merchant_listing_category(l),
            stack_size,
            price_amount: l.price_amount,
            price_currency: l.price_currency.clone(),
            price_label: l.price_label(),
            unit_ex: (unit_ex * 100.0).round() / 100.0,
            total_ex: (row_total_ex * 100.0).round() / 100.0,
            total_div: ((row_total_ex / ex_rate) * 10_000.0).round() / 10_000.0,
            stash_tab,
            stash_pos,
            instant_buyout: l.instant_buyout,
        });
    }

    let total_ex: f64 = priced.iter().map(|(_, ex)| *ex).sum();
    let total_div = total_ex / ex_rate;
    priced.sort_by(|a, b| b.1.total_cmp(&a.1));
    entries.sort_by(|a, b| b.total_ex.total_cmp(&a.total_ex));
    let top_items: Vec<(String, String)> = priced
        .into_iter()
        .take(5)
        .map(|(l, _)| (l.display_title(), l.price_label()))
        .collect();

    MerchantTabValuation {
        account: account.trim().to_string(),
        listed_count: listings.len(),
        total_matches: total_matches.max(listings.len()),
        total_ex: (total_ex * 100.0).round() / 100.0,
        total_div: (total_div * 100.0).round() / 100.0,
        top_items,
        listed_items: entries,
        rate_limited_partial: false,
        fetched_batches: usize::from(!listings.is_empty()),
        cached_hits: 0,
    }
}

/// Check `GlobalTradeRateLimiter` BEFORE firing any background Live Search Watch request:
/// returns `false` whenever a cooldown is active OR search bucket utilization exceeds `35%`.
#[allow(dead_code)]
pub fn can_poll_live_watch_rate_safe() -> bool {
    let st = current_trade_rate_limit_status();
    st.cooldown_secs == 0 && st.search_utilization_pct <= 35
}

/// Pure helper that caps candidate listing IDs to `max_new` unseen IDs, updates `watch.last_seen_ids`
/// (bounded to the 100 most recent IDs), and returns ONLY the brand-new IDs to fetch.
#[allow(dead_code)]
pub fn dedup_live_watch_ids(
    watch: &mut crate::widgets::LiveSearchWatch,
    candidate_ids: &[String],
    max_new: usize,
) -> Vec<String> {
    let cap = max_new.max(1);
    let mut fresh = Vec::new();
    for id in candidate_ids {
        if fresh.len() >= cap {
            break;
        }
        if !id.is_empty() && !watch.last_seen_ids.iter().any(|seen| seen == id) {
            fresh.push(id.clone());
        }
    }
    for id in fresh.iter().rev() {
        watch.last_seen_ids.insert(0, id.clone());
    }
    watch.last_seen_ids.truncate(100);
    fresh
}

/// Convert a persisted `SavedMarketSearch` into a live `MarketSearchQuery`.
#[allow(dead_code)]
pub fn market_query_from_saved(
    saved: &crate::widgets::SavedMarketSearch,
    league: &str,
    core_currency: &str,
    eco: Option<&EconomyDatabase>,
) -> MarketSearchQuery {
    let mut q = MarketSearchQuery::default_for(
        league.to_string(),
        core_currency.to_string(),
        saved.max_req_level,
    );
    if let Some(db) = eco {
        q.divine_to_exalted = db.divine_to_exalted;
        q.divine_to_chaos = db.divine_to_chaos;
    }
    q.name_query = saved.name_query.clone();
    q.category = MarketCategory::from_id(&saved.category_id);
    q.rarity = MarketRarityFilter::from_id(&saved.rarity);
    if let Some(mp) = saved.max_price.filter(|&v| v > 0.0) {
        let cur = if saved.max_price_currency.trim().is_empty() {
            "exalted".to_string()
        } else {
            saved.max_price_currency.clone()
        };
        q.max_price = Some((mp, cur.clone()));
        q.max_price_currency = cur;
    }
    q.use_my_level = saved.use_my_level;
    q.max_req_level = saved.max_req_level;
    q.min_ilvl = saved.min_ilvl;
    q.min_sockets = saved.min_sockets;
    q.min_dps = saved.min_dps;
    q.min_pdps = saved.min_pdps;
    q.min_edps = saved.min_edps;
    q.min_aps = saved.min_aps;
    q.min_crit = saved.min_crit;
    q.min_armour = saved.min_armour;
    q.min_evasion = saved.min_evasion;
    q.min_es = saved.min_es;
    q.min_block = saved.min_block;
    q.min_spirit = saved.min_spirit;
    q.max_str = saved.max_str;
    q.max_dex = saved.max_dex;
    q.max_int = saved.max_int;
    q.min_open_prefixes = saved.min_open_prefixes;
    q.min_open_suffixes = saved.min_open_suffixes;
    q.listed_age = saved
        .listed_age_id
        .as_deref()
        .and_then(ListedAgeFilter::from_id)
        .unwrap_or(ListedAgeFilter::Any);
    if let Some(col) = saved.collapse_by_account {
        q.collapse_by_account = col;
    }
    q.status = saved.resolved_status();
    q.sort = saved.resolved_sort();
    for (tid, grp, lbl, mn, mx) in &saved.custom_stats {
        q.custom_stats.push(MarketStatEntry {
            trade_stat_id: tid.clone(),
            group: grp.clone(),
            label: lbl.clone(),
            min_value: *mn,
            max_value: *mx,
            enabled: true,
        });
    }
    for (tid, grp, lbl, mn, mx) in &saved.excluded_stats {
        q.excluded_stats.push(MarketStatEntry {
            trade_stat_id: tid.clone(),
            group: grp.clone(),
            label: lbl.clone(),
            min_value: *mn,
            max_value: *mx,
            enabled: true,
        });
    }
    q
}

fn parse_ee2_economy_overview_json(league: &str, v: &Value) -> EconomyDatabase {
    let div_ex = v
        .pointer("/core/rates/exalted")
        .and_then(|x| x.as_f64())
        .unwrap_or(300.0);
    let div_c = v
        .pointer("/core/rates/chaos")
        .and_then(|x| x.as_f64())
        .unwrap_or(25.0);

    let mut items = Vec::new();
    if let Some(overviews) = v.get("itemOverviews").and_then(|x| x.as_array()) {
        for ov in overviews {
            let category = ov
                .get("type")
                .and_then(|s| s.as_str())
                .unwrap_or("Item")
                .to_string();
            let Some(lines) = ov.get("lines").and_then(|x| x.as_array()) else {
                continue;
            };
            for ln in lines {
                let Some(name) = ln.get("name").and_then(|s| s.as_str()) else {
                    continue;
                };
                let primary_value_div = ln
                    .get("primaryValue")
                    .and_then(|x| x.as_f64())
                    .unwrap_or(0.0);
                if primary_value_div <= 0.0 {
                    continue;
                }
                let variant = ln
                    .get("variant")
                    .and_then(|s| s.as_str())
                    .map(|s| s.to_string());
                let volume_div = ln
                    .get("volumePrimaryValue")
                    .and_then(|x| x.as_f64())
                    .unwrap_or(0.0);
                let max_volume_currency = ln
                    .get("maxVolumeCurrency")
                    .and_then(|s| s.as_str())
                    .unwrap_or("exalted")
                    .to_string();
                let max_volume_rate = ln
                    .get("maxVolumeRate")
                    .and_then(|x| x.as_f64())
                    .unwrap_or(0.0);
                let sparkline_change = ln
                    .pointer("/sparkline/totalChange")
                    .and_then(|x| x.as_f64())
                    .unwrap_or(0.0);
                let sparkline: Vec<f64> = ln
                    .pointer("/sparkline/data")
                    .and_then(|a| a.as_array())
                    .map(|arr| arr.iter().filter_map(|x| x.as_f64()).collect())
                    .unwrap_or_default();
                items.push(EconomyItem {
                    name: name.to_string(),
                    category: category.clone(),
                    variant,
                    primary_value_div,
                    volume_div,
                    max_volume_currency,
                    max_volume_rate,
                    sparkline_change,
                    sparkline,
                });
            }
        }
    }

    EconomyDatabase {
        league: league.to_string(),
        fetched_epoch_s: now_epoch_s(),
        divine_to_exalted: div_ex,
        divine_to_chaos: div_c,
        items,
    }
}

/// Official `poe.ninja` Path of Exile 2 Currency Exchange categories queried in Tier-3 fallback.
pub const POE_NINJA_EXCHANGE_CATEGORIES: &[&str] = &[
    "Currency",
    "Fragments",
    "Omens",
    "Runes",
    "Essences",
    "Delirium",
];

fn parse_poe_ninja_exchange_category_items(category: &str, v: &Value) -> (Option<f64>, Option<f64>, Vec<EconomyItem>) {
    let div_ex = v.pointer("/core/rates/exalted").and_then(|x| x.as_f64());
    let div_c = v.pointer("/core/rates/chaos").and_then(|x| x.as_f64());

    let mut id_names: HashMap<String, String> = HashMap::new();
    if let Some(arr) = v
        .get("items")
        .or_else(|| v.pointer("/core/items"))
        .and_then(|x| x.as_array())
    {
        for it in arr {
            if let (Some(id), Some(name)) = (
                it.get("id").and_then(|s| s.as_str()),
                it.get("name").and_then(|s| s.as_str()),
            ) {
                id_names.insert(id.to_string(), name.to_string());
            }
        }
    }

    let mut items = Vec::new();
    if let Some(lines) = v.get("lines").and_then(|x| x.as_array()) {
        for ln in lines {
            let Some(id) = ln.get("id").and_then(|s| s.as_str()) else {
                continue;
            };
            let primary_value_div = ln
                .get("primaryValue")
                .and_then(|x| x.as_f64())
                .unwrap_or(0.0);
            if primary_value_div <= 0.0 {
                continue;
            }
            let name = id_names
                .get(id)
                .cloned()
                .unwrap_or_else(|| to_poe2_title_case(&id.replace('-', " ")));
            let volume_div = ln
                .get("volumePrimaryValue")
                .and_then(|x| x.as_f64())
                .unwrap_or(0.0);
            let max_volume_currency = ln
                .get("maxVolumeCurrency")
                .and_then(|s| s.as_str())
                .unwrap_or("exalted")
                .to_string();
            let max_volume_rate = ln
                .get("maxVolumeRate")
                .and_then(|x| x.as_f64())
                .unwrap_or(0.0);
            let sparkline_change = ln
                .pointer("/sparkline/totalChange")
                .and_then(|x| x.as_f64())
                .unwrap_or(0.0);
            let sparkline: Vec<f64> = ln
                .pointer("/sparkline/data")
                .and_then(|a| a.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_f64()).collect())
                .unwrap_or_default();
            items.push(EconomyItem {
                name,
                category: category.to_string(),
                variant: None,
                primary_value_div,
                volume_div,
                max_volume_currency,
                max_volume_rate,
                sparkline_change,
                sparkline,
            });
        }
    }
    (div_ex, div_c, items)
}

#[allow(dead_code)]
fn parse_poe_ninja_currency_overview_json(league: &str, v: &Value) -> EconomyDatabase {
    merge_poe_ninja_category_overviews(league, &[("Currency", v.clone())])
}

/// Merge multi-category `poe.ninja` PoE2 Exchange JSON payloads (`Currency`, `Fragments`, `Omens`,
/// `Runes`, `Essences`, `Delirium`) into a single deduplicated `EconomyDatabase`.
pub fn merge_poe_ninja_category_overviews(
    league: &str,
    payloads: &[(&str, Value)],
) -> EconomyDatabase {
    let mut div_ex = 300.0;
    let mut div_c = 25.0;
    let mut have_rates = false;
    let mut items: Vec<EconomyItem> = Vec::new();
    let mut seen_lower: HashMap<String, usize> = HashMap::new();

    for (category, val) in payloads {
        let (dx, dc, cat_items) = parse_poe_ninja_exchange_category_items(category, val);
        if !have_rates || category.eq_ignore_ascii_case("Currency") {
            if let Some(v_ex) = dx.filter(|&r| r > 0.0) {
                div_ex = v_ex;
                have_rates = true;
            }
            if let Some(v_c) = dc.filter(|&r| r > 0.0) {
                div_c = v_c;
            }
        }
        for it in cat_items {
            let key = it.name.trim().to_ascii_lowercase();
            if let Some(&idx) = seen_lower.get(&key) {
                if it.volume_div > items[idx].volume_div {
                    items[idx] = it;
                }
            } else {
                seen_lower.insert(key, items.len());
                items.push(it);
            }
        }
    }

    EconomyDatabase {
        league: league.to_string(),
        fetched_epoch_s: now_epoch_s(),
        divine_to_exalted: div_ex,
        divine_to_chaos: div_c,
        items,
    }
}

fn fetch_poe_ninja_multi_category_economy(
    http: &Agent,
    league: &str,
    enc_league: &str,
) -> Result<EconomyDatabase> {
    let mut payloads: Vec<(&str, Value)> = Vec::with_capacity(POE_NINJA_EXCHANGE_CATEGORIES.len());
    let mut first_err: Option<anyhow::Error> = None;

    for &cat in POE_NINJA_EXCHANGE_CATEGORIES {
        let ninja_url = format!(
            "https://poe.ninja/poe2/api/economy/exchange/current/overview?league={enc_league}&type={cat}"
        );
        validate_outbound_trade_url(&ninja_url)?;
        match http.get(&ninja_url).call() {
            Ok(nr) => {
                if let Ok(nv) = read_bounded_json(nr, MAX_CATALOG_JSON_BYTES) {
                    payloads.push((cat, nv));
                }
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(anyhow!(sanitize_trade_error_text(&e.to_string())));
                }
            }
        }
    }

    if payloads.is_empty() {
        return Err(first_err.unwrap_or_else(|| anyhow!("empty poe.ninja response")));
    }
    let db = merge_poe_ninja_category_overviews(league, &payloads);
    if db.items.is_empty() {
        return Err(first_err.unwrap_or_else(|| anyhow!("no economy items returned by poe.ninja")));
    }
    Ok(db)
}

/// Parse Tier-2 `api.poe2scout.com` JSON payloads (`Currencies/ByCategory` & `Items`) into an `EconomyDatabase`.
pub fn parse_poe2scout_economy_json(
    league: &str,
    payloads: &[(&str, Value)],
) -> Option<EconomyDatabase> {
    let mut raw_entries: Vec<(String, &Value)> = Vec::new();
    let mut explicit_div_ex: Option<f64> = None;
    let mut explicit_div_c: Option<f64> = None;

    for (default_cat, root) in payloads {
        if let Some(dx) = root
            .pointer("/core/rates/exalted")
            .or_else(|| root.get("divineToExalted"))
            .and_then(|v| v.as_f64())
            .filter(|&v| v > 0.0)
        {
            explicit_div_ex = Some(dx);
        }
        if let Some(dc) = root
            .pointer("/core/rates/chaos")
            .or_else(|| root.get("divineToChaos"))
            .and_then(|v| v.as_f64())
            .filter(|&v| v > 0.0)
        {
            explicit_div_c = Some(dc);
        }

        if let Some(arr) = root.as_array() {
            for elem in arr {
                if let Some(sub_items) = elem.get("items").and_then(|v| v.as_array()) {
                    let cat_name = elem
                        .get("category")
                        .or_else(|| elem.get("label"))
                        .or_else(|| elem.get("apiId"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(default_cat);
                    for it in sub_items {
                        raw_entries.push((cat_name.to_string(), it));
                    }
                } else {
                    raw_entries.push(((*default_cat).to_string(), elem));
                }
            }
        } else if let Some(obj) = root.as_object() {
            if let Some(cats) = obj.get("categories").and_then(|v| v.as_array()) {
                for cat_obj in cats {
                    let cat_name = cat_obj
                        .get("category")
                        .or_else(|| cat_obj.get("label"))
                        .or_else(|| cat_obj.get("apiId"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(default_cat);
                    if let Some(sub_items) = cat_obj.get("items").and_then(|v| v.as_array()) {
                        for it in sub_items {
                            raw_entries.push((cat_name.to_string(), it));
                        }
                    }
                }
            }
            for arr_key in ["items", "currencies", "data", "lines"] {
                if let Some(arr) = obj.get(arr_key).and_then(|v| v.as_array()) {
                    for it in arr {
                        raw_entries.push(((*default_cat).to_string(), it));
                    }
                }
            }
        }
    }

    if raw_entries.is_empty() {
        return None;
    }

    // First pass: detect Exalted-denominated Divine Orb price if `currentPrice` is in Exalts.
    let mut div_price_raw: Option<f64> = None;
    let mut ex_price_raw: Option<f64> = None;
    let mut chaos_price_raw: Option<f64> = None;
    for (_, entry) in &raw_entries {
        let nm = entry
            .get("text")
            .or_else(|| entry.get("name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        let p = entry
            .get("currentPrice")
            .or_else(|| entry.get("exaltedValue"))
            .or_else(|| entry.get("primaryValue"))
            .and_then(|v| v.as_f64())
            .filter(|&v| v > 0.0);
        if nm.eq_ignore_ascii_case("Divine Orb") && p.is_some() {
            div_price_raw = p;
        } else if nm.eq_ignore_ascii_case("Exalted Orb") && p.is_some() {
            ex_price_raw = p;
        } else if nm.eq_ignore_ascii_case("Chaos Orb") && p.is_some() {
            chaos_price_raw = p;
        }
    }

    let prices_are_exalted = div_price_raw.is_some_and(|dp| dp > 5.0)
        && ex_price_raw.is_none_or(|ep| (ep - 1.0).abs() < 0.25);
    let div_ex = explicit_div_ex
        .or_else(|| {
            if prices_are_exalted {
                div_price_raw
            } else {
                ex_price_raw.filter(|&ep| ep > 0.0 && ep < 0.5).map(|ep| 1.0 / ep)
            }
        })
        .unwrap_or(300.0);
    let div_c = explicit_div_c
        .or_else(|| {
            chaos_price_raw.and_then(|cp| {
                if prices_are_exalted && cp > 0.0 {
                    Some((div_ex / cp).max(1.0))
                } else if cp > 0.0 && cp < 1.0 {
                    Some((1.0 / cp).max(1.0))
                } else {
                    None
                }
            })
        })
        .unwrap_or(25.0);

    let mut items: Vec<EconomyItem> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (fallback_cat, entry) in raw_entries {
        let Some(name) = entry
            .get("text")
            .or_else(|| entry.get("name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let primary_value_div = if let Some(dv) = entry
            .get("divineValue")
            .or_else(|| entry.get("primaryValue"))
            .and_then(|v| v.as_f64())
            .filter(|&v| v > 0.0)
        {
            dv
        } else if let Some(ev) = entry
            .get("exaltedValue")
            .and_then(|v| v.as_f64())
            .filter(|&v| v > 0.0)
        {
            ev / div_ex.max(1.0)
        } else if let Some(cp) = entry
            .get("currentPrice")
            .and_then(|v| v.as_f64())
            .filter(|&v| v > 0.0)
        {
            if prices_are_exalted {
                cp / div_ex.max(1.0)
            } else {
                cp
            }
        } else {
            continue;
        };

        let category = entry
            .get("categoryApiId")
            .or_else(|| entry.get("category"))
            .or_else(|| entry.get("type"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(to_poe2_title_case)
            .unwrap_or(fallback_cat);
        let variant = entry
            .get("type")
            .or_else(|| entry.get("baseType"))
            .or_else(|| entry.get("variant"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(name) && !s.eq_ignore_ascii_case(&category))
            .map(str::to_string);
        let volume_div = entry
            .get("volumePrimaryValue")
            .or_else(|| entry.get("volume"))
            .and_then(|v| v.as_f64())
            .unwrap_or_else(|| {
                entry
                    .pointer("/priceLogs/0/quantity")
                    .and_then(|q| q.as_f64())
                    .map(|qty| qty * primary_value_div)
                    .unwrap_or(0.0)
            });

        let mut sparkline: Vec<f64> = entry
            .pointer("/sparkline/data")
            .and_then(|a| a.as_array())
            .map(|arr| arr.iter().filter_map(|x| x.as_f64()).collect())
            .unwrap_or_default();
        if let Some(logs) = sparkline
            .is_empty()
            .then(|| entry.get("priceLogs").and_then(|a| a.as_array()))
            .flatten()
        {
            sparkline = logs
                .iter()
                .filter_map(|pt| pt.get("price").and_then(Value::as_f64))
                .collect();
        }
        let sparkline_change = entry
            .pointer("/sparkline/totalChange")
            .and_then(|x| x.as_f64())
            .unwrap_or_else(|| {
                if sparkline.len() >= 2 && sparkline[0] > 1e-9 {
                    let last = *sparkline.last().unwrap_or(&sparkline[0]);
                    ((last - sparkline[0]) / sparkline[0]) * 100.0
                } else {
                    0.0
                }
            });
        let max_volume_currency = entry
            .get("maxVolumeCurrency")
            .and_then(|v| v.as_str())
            .unwrap_or(if primary_value_div >= 1.0 {
                "divine"
            } else {
                "exalted"
            })
            .to_string();
        let max_volume_rate = entry
            .get("maxVolumeRate")
            .and_then(|v| v.as_f64())
            .unwrap_or(if max_volume_currency == "divine" {
                primary_value_div
            } else {
                primary_value_div * div_ex
            });

        let key = format!(
            "{}::{}",
            name.to_ascii_lowercase(),
            variant.as_deref().unwrap_or("").to_ascii_lowercase()
        );
        let item = EconomyItem {
            name: name.to_string(),
            category,
            variant,
            primary_value_div,
            volume_div,
            max_volume_currency,
            max_volume_rate,
            sparkline_change,
            sparkline,
        };
        if let Some(&idx) = seen.get(&key) {
            if item.volume_div > items[idx].volume_div {
                items[idx] = item;
            }
        } else {
            seen.insert(key, items.len());
            items.push(item);
        }
    }

    if items.is_empty() {
        return None;
    }

    Some(EconomyDatabase {
        league: league.to_string(),
        fetched_epoch_s: now_epoch_s(),
        divine_to_exalted: div_ex,
        divine_to_chaos: div_c,
        items,
    })
}

fn try_fetch_poe2scout_economy(
    http: &Agent,
    league: &str,
    enc_league: &str,
) -> Option<EconomyDatabase> {
    let endpoints: [(&str, String); 2] = [
        (
            "Currency",
            format!("https://api.poe2scout.com/api/Currencies/ByCategory?league={enc_league}"),
        ),
        (
            "Unique",
            format!("https://api.poe2scout.com/api/Items?league={enc_league}"),
        ),
    ];
    let mut payloads: Vec<(&str, Value)> = Vec::new();
    for (cat, url) in &endpoints {
        if validate_outbound_trade_url(url).is_err() {
            continue;
        }
        if let Some(v) = http
            .get(url)
            .call()
            .ok()
            .and_then(|resp| read_bounded_json(resp, MAX_CATALOG_JSON_BYTES).ok())
        {
            payloads.push((*cat, v));
        }
    }
    parse_poe2scout_economy_json(league, &payloads)
}

#[allow(clippy::too_many_arguments)]
fn execute_trade2_search_network(
    http: &Agent,
    league: &str,
    core_currency: &str,
    div_to_ex: f64,
    div_to_chaos: f64,
    query_body: &Value,
    empty_note: &str,
    cache_key: &str,
) -> std::result::Result<TradeSearchResult, String> {
    let t0 = Instant::now();
    let enc_league = url_encode(league);
    let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");
    validate_outbound_trade_url(&search_url)
        .map_err(|e| sanitize_trade_error_text(&e.to_string()))?;

    if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Search, false) {
        return Err(format_friendly_trade_error(Some(429), Some(wait_s), ""));
    }

    let mut text_opt: Option<String> = None;
    for attempt in 0..2 {
        let mut req = http
            .post(&search_url)
            .set("Content-Type", "application/json");
        if attempt > 0 {
            req = req.set("Connection", "close");
        }
        match req.send_json(query_body) {
            Ok(resp) => {
                update_trade_rate_headers_from_response(RateBucketKind::Search, Some(200), &resp);
                let body = read_bounded_utf8(resp, MAX_TRADE_JSON_BYTES)
                    .map_err(|e| format_friendly_trade_error(None, None, &e.to_string()))?;
                text_opt = Some(body);
                break;
            }
            Err(ureq::Error::Status(code, resp)) => {
                let retry_s =
                    update_trade_rate_headers_from_response(RateBucketKind::Search, Some(code), &resp);
                if matches!(code, 502..=504) && attempt == 0 {
                    std::thread::sleep(Duration::from_millis(700));
                    continue;
                }
                let body = read_bounded_utf8(resp, MAX_TRADE_JSON_BYTES).unwrap_or_default();
                return Err(format_friendly_trade_error(Some(code), retry_s, &body));
            }
            Err(ureq::Error::Transport(t)) => {
                if attempt == 0 {
                    std::thread::sleep(Duration::from_millis(550));
                    continue;
                }
                return Err(format_friendly_trade_error(None, None, &t.to_string()));
            }
        }
    }
    let text = text_opt.ok_or_else(|| format_friendly_trade_error(None, None, "empty response"))?;

    let root: Value = serde_json::from_str(&text)
        .map_err(|e| format_friendly_trade_error(None, None, &e.to_string()))?;
    let query_id = root
        .get("id")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let total = root.get("total").and_then(|n| n.as_u64()).unwrap_or(0);
    let all_ids: Vec<String> = root
        .get("result")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .take(50)
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let raw_trade_url = trade_site_url(
        league,
        if query_id.is_empty() {
            None
        } else {
            Some(&query_id)
        },
    );
    let trade_url = sanitize_trade_site_url(&raw_trade_url)
        .unwrap_or_else(|| "https://www.pathofexile.com/trade2".to_string());

    if all_ids.is_empty() {
        // Never poison the 120s TTL cache with 0-match responses so clicking Retry / Search
        // always queries PoE2 Trade2 fresh instead of repeating a stale cached 0-match banner.
        return Ok(TradeSearchResult {
            league: league.to_string(),
            total_matches: total,
            query_id,
            trade_url,
            listings: Vec::new(),
            all_result_ids: Vec::new(),
            fetched_count: 0,
            estimate: None,
            cached: false,
            elapsed_ms: t0.elapsed().as_millis() as u64,
            status_note: Some(empty_note.to_string()),
        });
    }

    let mut fetched_count = all_ids.len().min(10);
    // Propagate fetch errors cleanly (429 / 5xx / timeout) instead of silently swallowing them
    // into a fake 0-listing Ok result that poisons the cache!
    let mut listings = fetch_listings_batch_with_cache(
        http,
        &query_id,
        &all_ids[..fetched_count],
        div_to_ex,
        div_to_chaos,
    )?;

    // If all 10 top listings were already sold (`null`) or unpriced while more result IDs exist,
    // automatically pull the next batch of up to 10 IDs so valid listings still surface!
    if listings.is_empty() && all_ids.len() > fetched_count {
        let next_end = (fetched_count + 10).min(all_ids.len());
        if let Ok(extra) = fetch_listings_batch_with_cache(
            http,
            &query_id,
            &all_ids[fetched_count..next_end],
            div_to_ex,
            div_to_chaos,
        ) {
            fetched_count = next_end;
            listings = extra;
        }
    }

    if query_body.pointer("/sort/price").and_then(|v| v.as_str()) == Some("asc") {
        listings.sort_by(|a, b| {
            a.price_div
                .partial_cmp(&b.price_div)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    let status_note = if listings.is_empty() {
        Some(if total > 0 {
            "Matching listings were unpriced or just sold — click Search to refresh".to_string()
        } else {
            empty_note.to_string()
        })
    } else {
        None
    };

    annotate_price_outliers(&mut listings, div_to_ex, div_to_chaos);
    let estimate = compute_price_estimate(&listings, core_currency, div_to_ex, div_to_chaos);
    let has_listings = !listings.is_empty();
    let res = TradeSearchResult {
        league: league.to_string(),
        total_matches: total,
        query_id,
        trade_url,
        listings,
        all_result_ids: all_ids,
        fetched_count,
        estimate,
        cached: false,
        elapsed_ms: t0.elapsed().as_millis() as u64,
        status_note,
    };
    if has_listings {
        if let Ok(mut cache) = global_search_cache().lock() {
            cache.insert(cache_key.to_string(), res.clone());
        }
    }
    Ok(res)
}

/// Fetch up to 10 listing IDs, first consulting the shared 512-entry TTL LRU Listing-ID Cache so
/// overlapping searches, re-sorting, or paginating over already-seen items makes **0 HTTP calls**!
fn fetch_listings_batch_with_cache(
    http: &Agent,
    query_id: &str,
    ids: &[String],
    div_to_ex: f64,
    div_to_chaos: f64,
) -> std::result::Result<Vec<TradeListing>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut resolved: HashMap<String, TradeListing> = HashMap::with_capacity(ids.len());
    let mut missing_ids: Vec<String> = Vec::new();
    if let Ok(mut lcache) = global_listing_cache().lock() {
        for raw_id in ids {
            let clean = raw_id.trim();
            if clean.is_empty() {
                continue;
            }
            if let Some(mut hit) = lcache.get(&clean.to_string()) {
                hit.stamp_league_rates(div_to_ex, div_to_chaos);
                resolved.insert(clean.to_string(), hit);
            } else {
                missing_ids.push(clean.to_string());
            }
        }
    } else {
        missing_ids = ids.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }

    if !missing_ids.is_empty() {
        let encoded_ids: Vec<String> = missing_ids.iter().map(|id| url_encode(id)).collect();
        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{}?query={}&realm=poe2",
            encoded_ids.join(","),
            url_encode(query_id)
        );
        validate_outbound_trade_url(&fetch_url)
            .map_err(|e| sanitize_trade_error_text(&e.to_string()))?;

        if let Err(wait_s) = acquire_trade_slot(RateBucketKind::Fetch, false) {
            return Err(format_friendly_trade_error(Some(429), Some(wait_s), ""));
        }

        let mut fv_opt: Option<Value> = None;
        for attempt in 0..2 {
            let mut req = http.get(&fetch_url);
            if attempt > 0 {
                req = req.set("Connection", "close");
            }
            match req.call() {
                Ok(fresp) => {
                    update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(200), &fresp);
                    let fv = read_bounded_json(fresp, MAX_TRADE_JSON_BYTES)
                        .map_err(|e| format_friendly_trade_error(None, None, &e.to_string()))?;
                    fv_opt = Some(fv);
                    break;
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let retry_s = update_trade_rate_headers_from_response(
                        RateBucketKind::Fetch,
                        Some(code),
                        &resp,
                    );
                    if matches!(code, 502..=504) && attempt == 0 {
                        std::thread::sleep(Duration::from_millis(600));
                        continue;
                    }
                    let body = read_bounded_utf8(resp, MAX_TRADE_JSON_BYTES).unwrap_or_default();
                    return Err(format_friendly_trade_error(Some(code), retry_s, &body));
                }
                Err(ureq::Error::Transport(t)) => {
                    if attempt == 0 {
                        std::thread::sleep(Duration::from_millis(500));
                        continue;
                    }
                    return Err(format_friendly_trade_error(None, None, &t.to_string()));
                }
            }
        }
        let fv = fv_opt.ok_or_else(|| format_friendly_trade_error(None, None, "empty fetch"))?;
        if let Some(arr) = fv.get("result").and_then(|r| r.as_array()) {
            let mut fresh_parsed = Vec::new();
            for entry in arr {
                if let Some(l) = parse_trade2_fetch_entry(entry, div_to_ex, div_to_chaos) {
                    fresh_parsed.push(l);
                }
            }
            if let Ok(mut lcache) = global_listing_cache().lock() {
                for l in &fresh_parsed {
                    if !l.id.is_empty() {
                        lcache.insert(l.id.clone(), l.clone());
                    }
                }
            }
            for l in fresh_parsed {
                resolved.insert(l.id.clone(), l);
            }
        }
    }

    let mut ordered = Vec::with_capacity(ids.len());
    for raw_id in ids {
        if let Some(l) = resolved.remove(raw_id.trim()) {
            ordered.push(l);
        }
    }
    ordered.extend(resolved.into_values());
    Ok(ordered)
}

/// Clean Path of Exile 2 bracket markup (`[CriticalDamageBonus|Critical Damage Bonus]` -> `Critical Damage Bonus`,
/// `[Attack]` -> `Attack`) so modifiers read identically to the in-game tooltip.
pub fn clean_poe2_mod_markup(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ']') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let display = inner.rsplit('|').next().unwrap_or(&inner);
                out.push_str(display);
                i += rel_end + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn normalize_fetch_stat_hash(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.strip_prefix("stat.").unwrap_or(trimmed).to_string())
}

/// Parse `item.extended.hashes.<domain>` (`[["explicit.stat_...", [0]], ...]`) into a map from
/// mod line index to all matching normalized Trade2 stat IDs.
fn extract_domain_hashes(item: &Value, domain: &str) -> HashMap<usize, Vec<String>> {
    let mut out: HashMap<usize, Vec<String>> = HashMap::new();
    let Some(entries) = item
        .pointer(&format!("/extended/hashes/{domain}"))
        .and_then(|v| v.as_array())
    else {
        return out;
    };
    for pair in entries {
        let Some(pair_arr) = pair.as_array() else {
            continue;
        };
        let Some(raw_id) = pair_arr.first().and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(stat_id) = normalize_fetch_stat_hash(raw_id) else {
            continue;
        };
        let Some(indices) = pair_arr.get(1).and_then(|v| v.as_array()) else {
            continue;
        };
        for idx_val in indices {
            if let Some(idx) = idx_val.as_u64().map(|n| n as usize) {
                let slot = out.entry(idx).or_default();
                if !slot.iter().any(|s| s == &stat_id) {
                    slot.push(stat_id.clone());
                }
            }
        }
    }
    out
}

/// Extract the deterministic numeric roll from a cleaned PoE2 mod line:
/// - Single signed integer/decimal (`"+42 to Strength"` -> `42.0`, `"-10% to Fire Res"` -> `-10.0`, `"Regenerate 12.5 Life"` -> `12.5`)
/// - Damage/value range (`"Adds 14 to 28 Fire Damage"` -> `21.0`)
fn extract_mod_numeric_value(cleaned_text: &str) -> Option<f64> {
    let chars: Vec<char> = cleaned_text.chars().collect();
    let mut nums: Vec<f64> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let is_neg = chars[i] == '-'
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
            && (i == 0 || !chars[i - 1].is_ascii_alphanumeric());
        if is_neg || chars[i].is_ascii_digit() {
            let start = i;
            if is_neg {
                i += 1;
            }
            let mut seen_dot = false;
            while i < chars.len() {
                if chars[i].is_ascii_digit() {
                    i += 1;
                } else if chars[i] == '.' && !seen_dot && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            let slice: String = chars[start..i].iter().collect();
            if let Ok(v) = slice.parse::<f64>() {
                if v.is_finite() {
                    nums.push(v);
                }
            }
            continue;
        }
        i += 1;
    }
    match nums.len() {
        0 => None,
        1 => Some(nums[0]),
        _ => Some((nums[0] + nums[1]) / 2.0),
    }
}

fn parse_mod_array_with_hashes(
    arr: Option<&Vec<Value>>,
    idx_hashes: &HashMap<usize, Vec<String>>,
    stat_values: &mut HashMap<String, f64>,
) -> (Vec<ListingMod>, Vec<ListingMod>) {
    let mut normal = Vec::new();
    let mut fractured = Vec::new();
    let Some(items) = arr else {
        return (normal, fractured);
    };
    for (idx, m) in items.iter().enumerate() {
        let mut all_ids: Vec<String> = Vec::new();
        let (cleaned, tier, is_frac) = if let Some(s) = m.as_str() {
            let cleaned = clean_poe2_mod_markup(s).trim().to_string();
            if cleaned.is_empty() {
                continue;
            }
            (cleaned, None, false)
        } else if let Some(obj) = m.as_object() {
            let Some(desc) = obj.get("description").and_then(|v| v.as_str()) else {
                continue;
            };
            let cleaned = clean_poe2_mod_markup(desc).trim().to_string();
            if cleaned.is_empty() {
                continue;
            }
            if let Some(hash_str) = obj.get("hash").and_then(|v| v.as_str()) {
                if let Some(norm) = normalize_fetch_stat_hash(hash_str) {
                    all_ids.push(norm);
                }
            }
            let tier = obj
                .get("mods")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|first| first.get("tier"))
                .and_then(|t| t.as_str())
                .map(|s| s.to_string());
            let is_frac = obj
                .get("domain")
                .and_then(|d| d.as_str())
                .map(|d| d.eq_ignore_ascii_case("fractured"))
                .unwrap_or(false)
                || m.pointer("/flags/fractured")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false);
            (cleaned, tier, is_frac)
        } else {
            continue;
        };

        if let Some(ext_ids) = idx_hashes.get(&idx) {
            for id in ext_ids {
                if !all_ids.iter().any(|existing| existing == id) {
                    all_ids.push(id.clone());
                }
            }
        }
        if !all_ids.is_empty() {
            if let Some(val) = extract_mod_numeric_value(&cleaned) {
                for id in &all_ids {
                    *stat_values.entry(id.clone()).or_insert(0.0) += val;
                }
            }
        }

        let lm = ListingMod {
            text: cleaned,
            tier,
            stat_id: all_ids.into_iter().next(),
        };
        if is_frac {
            fractured.push(lm);
        } else {
            normal.push(lm);
        }
    }
    (normal, fractured)
}

/// Populate verified PoE2 `pseudo.*` total stats from exact domain-level `stat_<n>` values
/// (summing across `explicit`, `implicit`, `fractured`, `rune`, `enchant`, and `desecrated`).
fn compute_pseudo_stat_totals(stat_values: &mut HashMap<String, f64>) {
    if stat_values.is_empty() {
        return;
    }
    let sum_suffix = |suffix: &str| -> f64 {
        stat_values
            .iter()
            .filter(|(k, _)| stat_numeric_suffix(k) == Some(suffix))
            .map(|(_, &v)| v)
            .sum()
    };

    let str_only = sum_suffix("stat_4080418644");
    let dex_only = sum_suffix("stat_3261801346");
    let int_only = sum_suffix("stat_328541901");
    let str_dex = sum_suffix("stat_538848803");
    let str_int = sum_suffix("stat_1535626285");
    let dex_int = sum_suffix("stat_2300185227");
    let all_attr = sum_suffix("stat_1379411836");

    let total_str = str_only + str_dex + str_int + all_attr;
    let total_dex = dex_only + str_dex + dex_int + all_attr;
    let total_int = int_only + str_int + dex_int + all_attr;
    let total_attrs = total_str + total_dex + total_int;

    let fire_only = sum_suffix("stat_3372524247");
    let cold_only = sum_suffix("stat_4220027924");
    let light_only = sum_suffix("stat_1671376347");
    let chaos_only = sum_suffix("stat_2923486259");
    let fire_cold = sum_suffix("stat_2915988346");
    let fire_light = sum_suffix("stat_3441501978");
    let cold_light = sum_suffix("stat_4277795662");
    let all_ele = sum_suffix("stat_2901986750");

    let total_fire = fire_only + fire_cold + fire_light + all_ele;
    let total_cold = cold_only + fire_cold + cold_light + all_ele;
    let total_light = light_only + fire_light + cold_light + all_ele;
    let total_ele = total_fire + total_cold + total_light;
    let total_res = total_ele + chaos_only;

    let flat_life = sum_suffix("stat_3299347043");
    let total_life = flat_life + 2.0 * total_str;
    let flat_mana = sum_suffix("stat_1050105434");
    let total_mana = flat_mana + 2.0 * total_int;

    let total_es = sum_suffix("stat_3489782002") + sum_suffix("stat_4052037485");
    let inc_es = sum_suffix("stat_2482852589");
    let inc_ms = sum_suffix("stat_2250533757");

    let mut set_nz = |key: &str, val: f64| {
        if val.abs() > 1e-9 {
            stat_values.insert(key.to_string(), val);
        }
    };
    set_nz("pseudo.pseudo_total_strength", total_str);
    set_nz("pseudo.pseudo_total_dexterity", total_dex);
    set_nz("pseudo.pseudo_total_intelligence", total_int);
    set_nz("pseudo.pseudo_total_all_attributes", all_attr);
    set_nz("pseudo.pseudo_total_attributes", total_attrs);

    set_nz("pseudo.pseudo_total_fire_resistance", total_fire);
    set_nz("pseudo.pseudo_total_cold_resistance", total_cold);
    set_nz("pseudo.pseudo_total_lightning_resistance", total_light);
    set_nz("pseudo.pseudo_total_chaos_resistance", chaos_only);
    set_nz("pseudo.pseudo_total_all_elemental_resistances", all_ele);
    set_nz("pseudo.pseudo_total_elemental_resistance", total_ele);
    set_nz("pseudo.pseudo_total_resistance", total_res);

    set_nz("pseudo.pseudo_total_life", total_life);
    set_nz("pseudo.pseudo_total_mana", total_mana);
    set_nz("pseudo.pseudo_total_energy_shield", total_es);
    set_nz("pseudo.pseudo_increased_energy_shield", inc_es);
    set_nz("pseudo.pseudo_increased_movement_speed", inc_ms);
}

fn parse_json_number_or_str(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return n.is_finite().then_some(n);
    }
    v.as_str()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|n| n.is_finite())
}

/// Extract `P#`/`S#` modifier tiers AND `magnitudes[].min`/`max` roll-perfection percentiles from
/// `item.extended.mods.{explicit, fractured, implicit, enchant, rune}` (zero extra HTTP calls!)
/// and compute open prefix/suffix counts (`pseudo_number_of_empty_prefix_mods` / `suffix_mods`).
#[allow(clippy::too_many_arguments)]
fn hydrate_extended_mod_tiers_and_open_affixes(
    item: &Value,
    rarity: &str,
    identified: bool,
    explicit_mods: &mut [ListingMod],
    fractured_mods: &mut [ListingMod],
    implicit_mods: &mut [ListingMod],
    enchant_mods: &mut [ListingMod],
    rune_mods: &mut [ListingMod],
    stat_values: &mut HashMap<String, f64>,
) {
    let mut tier_by_hash: HashMap<String, String> = HashMap::new();
    let mut bounds_by_hash: HashMap<String, Vec<(f64, f64)>> = HashMap::new();
    let mut domain_mod_bounds: HashMap<(&'static str, usize), (f64, f64)> = HashMap::new();
    let mut prefix_count = 0usize;
    let mut suffix_count = 0usize;
    let mut saw_extended_mods = false;

    for domain in ["explicit", "fractured", "implicit", "enchant", "rune"] {
        if let Some(arr) = item
            .pointer(&format!("/extended/mods/{domain}"))
            .and_then(|v| v.as_array())
        {
            if domain == "explicit" || domain == "fractured" {
                saw_extended_mods = true;
            }
            for (mod_idx, mod_obj) in arr.iter().enumerate() {
                let tier_opt = mod_obj
                    .get("tier")
                    .and_then(|t| t.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(tier) = tier_opt {
                    if domain == "explicit" || domain == "fractured" {
                        let upper = tier.to_ascii_uppercase();
                        if upper.starts_with('P') {
                            prefix_count += 1;
                        } else if upper.starts_with('S') {
                            suffix_count += 1;
                        }
                    }
                }
                if let Some(mags) = mod_obj.get("magnitudes").and_then(|m| m.as_array()) {
                    let mut mod_lo_sum = 0.0;
                    let mut mod_hi_sum = 0.0;
                    let mut mod_mag_cnt = 0usize;
                    for mag in mags {
                        let hash_opt = mag
                            .get("hash")
                            .and_then(|s| s.as_str())
                            .and_then(normalize_fetch_stat_hash);
                        if let (Some(tier), Some(ref h)) = (tier_opt, &hash_opt) {
                            tier_by_hash
                                .entry(h.clone())
                                .or_insert_with(|| tier.to_string());
                        }
                        if let (Some(lo), Some(hi)) = (
                            mag.get("min").and_then(parse_json_number_or_str),
                            mag.get("max").and_then(parse_json_number_or_str),
                        ) {
                            let (lo, hi) = (lo.min(hi), lo.max(hi));
                            mod_lo_sum += lo;
                            mod_hi_sum += hi;
                            mod_mag_cnt += 1;
                            if let Some(h) = hash_opt {
                                bounds_by_hash.entry(h).or_default().push((lo, hi));
                            }
                        }
                    }
                    if mod_mag_cnt > 0 {
                        domain_mod_bounds.insert(
                            (domain, mod_idx),
                            (
                                mod_lo_sum / mod_mag_cnt as f64,
                                mod_hi_sum / mod_mag_cnt as f64,
                            ),
                        );
                    }
                }
            }
        }
    }

    // Store roll bounds & clamped 0..=100 percentiles by stat hash
    for (hash, pairs) in &bounds_by_hash {
        if pairs.is_empty() {
            continue;
        }
        let n = pairs.len() as f64;
        let lo = pairs.iter().map(|p| p.0).sum::<f64>() / n;
        let hi = pairs.iter().map(|p| p.1).sum::<f64>() / n;
        stat_values.insert(format!("{META_ROLL_MIN_PREFIX}{hash}"), lo);
        stat_values.insert(format!("{META_ROLL_MAX_PREFIX}{hash}"), hi);
        if let Some(&rolled) = stat_values.get(hash) {
            let pct = compute_roll_percentile(rolled, lo, hi);
            stat_values.insert(format!("{META_ROLL_PCT_PREFIX}{hash}"), pct as f64);
        }
    }

    // Backfill tier & positional roll bounds/percentiles onto every mod domain
    let mut domain_lists: [(&'static str, &mut [ListingMod]); 5] = [
        ("explicit", explicit_mods),
        ("fractured", fractured_mods),
        ("implicit", implicit_mods),
        ("enchant", enchant_mods),
        ("rune", rune_mods),
    ];
    for (domain, list) in &mut domain_lists {
        for (idx, lm) in list.iter_mut().enumerate() {
            if lm.tier.is_none() {
                if let Some(ref sid) = lm.stat_id {
                    if let Some(t) = tier_by_hash.get(sid) {
                        lm.tier = Some(t.clone());
                    }
                }
            }
            let bounds = lm
                .stat_id
                .as_ref()
                .and_then(|sid| bounds_by_hash.get(sid))
                .filter(|v| !v.is_empty())
                .map(|pairs| {
                    let n = pairs.len() as f64;
                    (
                        pairs.iter().map(|p| p.0).sum::<f64>() / n,
                        pairs.iter().map(|p| p.1).sum::<f64>() / n,
                    )
                })
                .or_else(|| domain_mod_bounds.get(&(*domain, idx)).copied());
            if let Some((lo, hi)) = bounds {
                stat_values.insert(format!("{META_MOD_ROLL_MIN_PREFIX}{domain}.{idx}"), lo);
                stat_values.insert(format!("{META_MOD_ROLL_MAX_PREFIX}{domain}.{idx}"), hi);
                let rolled_opt = lm
                    .stat_id
                    .as_ref()
                    .and_then(|sid| stat_values.get(sid).copied())
                    .or_else(|| extract_mod_numeric_value(&lm.text));
                if let Some(rolled) = rolled_opt {
                    let pct = compute_roll_percentile(rolled, lo, hi);
                    stat_values.insert(
                        format!("{META_MOD_ROLL_PCT_PREFIX}{domain}.{idx}"),
                        pct as f64,
                    );
                    if let Some(ref sid) = lm.stat_id {
                        stat_values
                            .entry(format!("{META_ROLL_PCT_PREFIX}{sid}"))
                            .or_insert(pct as f64);
                    }
                }
            }
        }
    }

    // If inline object mods carried tiers without `extended.mods`, count P*/S* tiers directly from `ListingMod`.
    if !saw_extended_mods {
        for lm in domain_lists[0]
            .1
            .iter()
            .chain(domain_lists[1].1.iter())
        {
            if let Some(ref t) = lm.tier {
                let upper = t.trim().to_ascii_uppercase();
                if upper.starts_with('P') {
                    prefix_count += 1;
                } else if upper.starts_with('S') {
                    suffix_count += 1;
                }
            }
        }
    }

    if identified && (saw_extended_mods || prefix_count > 0 || suffix_count > 0) {
        let max_per_side: Option<usize> = if rarity.eq_ignore_ascii_case("rare") {
            Some(3)
        } else if rarity.eq_ignore_ascii_case("magic") {
            Some(1)
        } else {
            None
        };
        if let Some(cap) = max_per_side {
            let open_pre = cap.saturating_sub(prefix_count) as f64;
            let open_suf = cap.saturating_sub(suffix_count) as f64;
            stat_values.insert(META_OPEN_PREFIXES.to_string(), open_pre);
            stat_values.insert(META_OPEN_SUFFIXES.to_string(), open_suf);
            stat_values.insert(
                "pseudo.pseudo_number_of_empty_prefix_mods".to_string(),
                open_pre,
            );
            stat_values.insert(
                "pseudo.pseudo_number_of_empty_suffix_mods".to_string(),
                open_suf,
            );
        }
    }
}

pub fn parse_trade2_fetch_entry(
    entry: &Value,
    div_to_ex: f64,
    div_to_chaos: f64,
) -> Option<TradeListing> {
    let amount = entry
        .pointer("/listing/price/amount")
        .and_then(|n| n.as_f64())
        .unwrap_or(0.0);
    if amount <= 0.0 {
        return None;
    }
    let id = entry
        .get("id")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let currency = entry
        .pointer("/listing/price/currency")
        .and_then(|s| s.as_str())
        .unwrap_or("?")
        .to_string();
    let whisper = entry
        .pointer("/listing/whisper")
        .and_then(|s| s.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let whisper_target = whisper
        .as_deref()
        .and_then(|w| w.strip_prefix('@'))
        .and_then(|r| r.split_whitespace().next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.contains('#'));
    let raw_account = entry
        .pointer("/listing/account/name")
        .and_then(|s| s.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let seller_ign = entry
        .pointer("/listing/account/lastCharacterName")
        .and_then(|s| s.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or(whisper_target)
        .or_else(|| {
            raw_account.map(|a| a.split('#').next().unwrap_or(a).trim().to_string())
        })
        .unwrap_or_else(|| "Unknown".to_string());
    let seller_account = raw_account
        .map(|s| s.to_string())
        .unwrap_or_else(|| seller_ign.clone());
    let indexed_iso = entry.pointer("/listing/indexed").and_then(|s| s.as_str());
    let indexed_ago = indexed_iso
        .map(format_relative_iso_time)
        .unwrap_or_else(|| "now".to_string());
    let indexed_epoch_s = indexed_iso
        .and_then(|iso| chrono::DateTime::parse_from_rfc3339(iso).ok())
        .map(|dt| dt.timestamp());
    let online_val = entry.pointer("/listing/account/online");
    let online = online_val.is_some_and(|v| v.is_object() || v.as_bool() == Some(true));
    let afk = online_val
        .and_then(|v| v.get("status"))
        .and_then(|s| s.as_str())
        .map(|s| s.eq_ignore_ascii_case("afk"))
        .unwrap_or(false);
    let gold_fee = entry.pointer("/listing/fee").and_then(|n| n.as_u64());
    let hideout_token = entry
        .pointer("/listing/hideout_token")
        .and_then(|s| s.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let instant_buyout = gold_fee.is_some() || hideout_token.is_some();

    let item = entry.get("item")?;
    let item_name = clean_poe2_mod_markup(
        item.get("name").and_then(|s| s.as_str()).unwrap_or(""),
    )
    .trim()
    .to_string();
    let base_type = clean_poe2_mod_markup(
        item.get("baseType")
            .or_else(|| item.get("typeLine"))
            .and_then(|s| s.as_str())
            .unwrap_or(""),
    )
    .trim()
    .to_string();
    let rarity = item
        .get("rarity")
        .and_then(|s| s.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            match item.get("frameType").and_then(|n| n.as_u64()).unwrap_or(0) {
                1 => "Magic".to_string(),
                2 => "Rare".to_string(),
                3 => "Unique".to_string(),
                4 => "Gem".to_string(),
                5 => "Currency".to_string(),
                _ => "Normal".to_string(),
            }
        });
    let item_level = item.get("ilvl").and_then(|n| n.as_u64()).unwrap_or(0) as u32;
    let icon_url = item
        .get("icon")
        .and_then(|v| v.as_str())
        .map(normalize_cdn_icon_url)
        .filter(|s| is_trusted_icon_url(s));
    let corrupted = item
        .get("corrupted")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let fractured_flag = item
        .get("fractured")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let identified = item
        .get("identified")
        .and_then(|b| b.as_bool())
        .unwrap_or(true);
    let sockets = item
        .get("sockets")
        .and_then(|a| a.as_array())
        .map(|a| a.len() as u32)
        .filter(|&n| n > 0);

    let mut req_level: Option<u32> = None;
    let mut req_str: Option<u32> = None;
    let mut req_dex: Option<u32> = None;
    let mut req_int: Option<u32> = None;
    if let Some(reqs) = item.get("requirements").and_then(|a| a.as_array()) {
        for r in reqs {
            let rname = clean_poe2_mod_markup(r.get("name").and_then(|s| s.as_str()).unwrap_or(""));
            let rval = r
                .pointer("/values/0/0")
                .and_then(|v| v.as_str())
                .and_then(|s| {
                    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
                    digits.parse::<u32>().ok()
                });
            if rname.eq_ignore_ascii_case("level") {
                req_level = rval;
            } else if rname.eq_ignore_ascii_case("str") || rname.eq_ignore_ascii_case("strength") {
                req_str = rval;
            } else if rname.eq_ignore_ascii_case("dex") || rname.eq_ignore_ascii_case("dexterity") {
                req_dex = rval;
            } else if rname.eq_ignore_ascii_case("int")
                || rname.eq_ignore_ascii_case("intelligence")
            {
                req_int = rval;
            }
        }
    }

    let mut properties = Vec::new();
    let mut quality: Option<u32> = None;
    if let Some(props) = item.get("properties").and_then(|a| a.as_array()) {
        for p in props {
            let label = clean_poe2_mod_markup(p.get("name").and_then(|s| s.as_str()).unwrap_or(""))
                .trim()
                .to_string();
            if label.is_empty() {
                continue;
            }
            let vals = p.get("values").and_then(|a| a.as_array());
            let (val_str, kind) = if let Some(vs) = vals {
                if vs.is_empty() {
                    (String::new(), 0u8)
                } else {
                    let joined: Vec<String> = vs
                        .iter()
                        .filter_map(|pair| pair.get(0).and_then(|s| s.as_str()).map(|s| s.to_string()))
                        .collect();
                    let k = vs
                        .first()
                        .and_then(|pair| pair.get(1))
                        .and_then(|n| n.as_u64())
                        .unwrap_or(0) as u8;
                    (joined.join(", "), k)
                }
            } else {
                (String::new(), 0u8)
            };
            if label.eq_ignore_ascii_case("quality") {
                let digits: String = val_str.chars().filter(|c| c.is_ascii_digit()).collect();
                quality = digits.parse::<u32>().ok();
            }
            properties.push(ListingProperty {
                label,
                value: val_str,
                value_kind: kind,
            });
        }
    }

    let dps = item.pointer("/extended/dps").and_then(|n| n.as_f64());
    let pdps = item.pointer("/extended/pdps").and_then(|n| n.as_f64());
    let edps = item.pointer("/extended/edps").and_then(|n| n.as_f64());
    let armour = item
        .pointer("/extended/ar")
        .and_then(|n| n.as_u64())
        .map(|v| v as u32);
    let evasion = item
        .pointer("/extended/ev")
        .and_then(|n| n.as_u64())
        .map(|v| v as u32);
    let energy_shield = item
        .pointer("/extended/es")
        .and_then(|n| n.as_u64())
        .map(|v| v as u32);

    let mut stat_values: HashMap<String, f64> = HashMap::new();
    let enchant_hashes = extract_domain_hashes(item, "enchant");
    let rune_hashes = extract_domain_hashes(item, "rune");
    let implicit_hashes = extract_domain_hashes(item, "implicit");
    let fractured_hashes = extract_domain_hashes(item, "fractured");
    let explicit_hashes = extract_domain_hashes(item, "explicit");
    let desecrated_hashes = extract_domain_hashes(item, "desecrated");

    let (mut enchant_mods, _) = parse_mod_array_with_hashes(
        item.get("enchantMods").and_then(|a| a.as_array()),
        &enchant_hashes,
        &mut stat_values,
    );
    let (mut rune_mods, _) = parse_mod_array_with_hashes(
        item.get("runeMods").and_then(|a| a.as_array()),
        &rune_hashes,
        &mut stat_values,
    );
    let (mut implicit_mods, _) = parse_mod_array_with_hashes(
        item.get("implicitMods").and_then(|a| a.as_array()),
        &implicit_hashes,
        &mut stat_values,
    );
    let (mut fractured_mods, _) = parse_mod_array_with_hashes(
        item.get("fracturedMods").and_then(|a| a.as_array()),
        &fractured_hashes,
        &mut stat_values,
    );
    let (mut explicit_mods, extra_frac) = parse_mod_array_with_hashes(
        item.get("explicitMods").and_then(|a| a.as_array()),
        &explicit_hashes,
        &mut stat_values,
    );
    fractured_mods.extend(extra_frac);
    let _ = parse_mod_array_with_hashes(
        item.get("desecratedMods").and_then(|a| a.as_array()),
        &desecrated_hashes,
        &mut stat_values,
    );
    // Backfill modifier tiers (`P1`/`S2`), roll-range percentiles (`magnitudes[].min/max`), and
    // open prefixes/suffixes from `item.extended.mods` (zero extra HTTP calls)!
    hydrate_extended_mod_tiers_and_open_affixes(
        item,
        &rarity,
        identified,
        &mut explicit_mods,
        &mut fractured_mods,
        &mut implicit_mods,
        &mut enchant_mods,
        &mut rune_mods,
        &mut stat_values,
    );
    if let Some(rs) = req_str {
        stat_values.insert(META_REQ_STR.to_string(), rs as f64);
    }
    if let Some(rd) = req_dex {
        stat_values.insert(META_REQ_DEX.to_string(), rd as f64);
    }
    if let Some(ri) = req_int {
        stat_values.insert(META_REQ_INT.to_string(), ri as f64);
    }
    if div_to_ex.is_finite() && div_to_ex > 0.0 {
        stat_values.insert(META_DIV_TO_EX.to_string(), div_to_ex.max(1.0));
    }
    if div_to_chaos.is_finite() && div_to_chaos > 0.0 {
        stat_values.insert(META_DIV_TO_CHAOS.to_string(), div_to_chaos.max(1.0));
    }
    compute_pseudo_stat_totals(&mut stat_values);
    if let Some(es) = energy_shield.filter(|&v| v > 0) {
        let cur = stat_values
            .get("pseudo.pseudo_total_energy_shield")
            .copied()
            .unwrap_or(0.0);
        if (es as f64) > cur {
            stat_values.insert("pseudo.pseudo_total_energy_shield".to_string(), es as f64);
        }
    }

    let short_cur = shorten_currency(&currency);
    let price_div = listing_to_divines(amount, &short_cur, div_to_ex, div_to_chaos);
    Some(TradeListing {
        id,
        price_amount: amount,
        price_currency: short_cur,
        price_div,
        seller_ign,
        seller_account,
        indexed_ago,
        indexed_epoch_s,
        online,
        afk,
        instant_buyout,
        gold_fee,
        item_name,
        base_type,
        rarity,
        item_level,
        req_level,
        quality,
        sockets,
        corrupted,
        fractured: fractured_flag || !fractured_mods.is_empty(),
        identified,
        dps,
        pdps,
        edps,
        armour,
        evasion,
        energy_shield,
        properties,
        enchant_mods,
        rune_mods,
        implicit_mods,
        fractured_mods,
        explicit_mods,
        whisper,
        hideout_token,
        icon_url,
        stat_values,
    })
}

/// Normalize relative PoE CDN icon paths (`/gen/image/...`) to full `https://web.poecdn.com/...` URLs.
fn normalize_cdn_icon_url(raw: &str) -> String {
    let s = raw.trim();
    if s.starts_with('/') {
        format!("https://web.poecdn.com{s}")
    } else {
        s.to_string()
    }
}

/// Strip quality/prefix adjectives (`Superior`, `Exceptional`, `Synthesised`, case-insensitively).
fn clean_base_name(raw: &str) -> &str {
    let mut s = raw.trim();
    loop {
        let low = s.to_ascii_lowercase();
        let mut stripped = false;
        for pref in ["superior ", "exceptional ", "synthesised "] {
            if low.starts_with(pref) {
                s = s[pref.len()..].trim();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    s
}

fn strip_magic_of_suffix(raw: &str) -> &str {
    let low = raw.to_ascii_lowercase();
    if let Some(idx) = low.find(" of ") {
        raw[..idx].trim()
    } else {
        raw.trim()
    }
}

/// Smart PoE2 Title Case fallback for all-caps OCR base names when the item catalog isn't cached yet
/// (e.g. `RUSTED GREATHELM` -> `Rusted Greathelm`, `TOME OF THE DAMNED` -> `Tome of the Damned`).
fn to_poe2_title_case(raw: &str) -> String {
    let small = ["of", "the", "and", "in", "to", "from", "with", "for", "on", "at"];
    raw.split_whitespace()
        .enumerate()
        .map(|(i, word)| {
            let low = word.to_ascii_lowercase();
            if i > 0 && small.contains(&low.as_str()) {
                low
            } else {
                let mut chars = low.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn fnv1a_64_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Stable cache key for a non-unique item's base type (e.g. `Chain Mail` -> `b_chain_mail`).
pub fn base_icon_cache_key(base_type: &str) -> String {
    sanitize_icon_key(&format!("b_{}", clean_base_name(base_type)))
}

/// Stable filename-safe cache key for an item's official PoE2 icon PNG.
pub fn icon_cache_key(item: &ParsedPoe2Item) -> String {
    let raw = if item.rarity.eq_ignore_ascii_case("unique") {
        let primary = item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&item.name)
            .trim();
        format!("u_{primary}")
    } else {
        let base = item
            .base_type
            .as_deref()
            .unwrap_or_else(|| item.name.split(" — ").last().unwrap_or(&item.name));
        format!("b_{}", clean_base_name(base))
    };
    sanitize_icon_key(&raw)
}

/// Exact disk/memory cache key for a live Trade2 listing's official PoE2 CDN icon.
/// Hashes the exact `icon_url` whenever present so alternate arts, uniques, or different bases
/// NEVER collide with each other!
pub fn listing_icon_cache_key(listing: &TradeListing) -> String {
    if let Some(ref url) = listing.icon_url {
        return format!("url_{}", fnv1a_64_hex(url));
    }
    let raw = if listing.rarity.eq_ignore_ascii_case("unique") && !listing.item_name.is_empty() {
        format!("u_{}", listing.item_name)
    } else if !listing.base_type.is_empty() {
        format!("b_{}", clean_base_name(&listing.base_type))
    } else {
        format!("b_{}", clean_base_name(&listing.item_name))
    };
    sanitize_icon_key(&raw)
}

fn sanitize_icon_key(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

/// Candidate base-type strings for matching Magic / OCR / quality-prefixed items cleanly.
fn magic_base_candidates(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_unique = |s: &str| {
        let t = s.trim();
        if !t.is_empty() && !out.iter().any(|c: &String| c.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    };
    for seg in raw.split(" — ") {
        let cleaned = clean_base_name(seg);
        if cleaned.is_empty() {
            continue;
        }
        push_unique(cleaned);
        let no_suffix = strip_magic_of_suffix(cleaned);
        push_unique(no_suffix);
        // Strip up to 2 leading Magic/OCR prefix words (e.g. "Robust Chain Mail" -> "Chain Mail")
        let mut cur = no_suffix;
        for _ in 0..2 {
            if let Some((_, rest)) = cur.split_once(' ') {
                let rest = rest.trim();
                if rest.contains(' ') || !rest.is_empty() {
                    push_unique(rest);
                }
                cur = rest;
            } else {
                break;
            }
        }
    }
    out
}

/// Pick the EXACT matching official PoE2 CDN icon URL from live Trade2 search listings.
/// NEVER falls back to an unrelated base item's art (prevents mismatched icons!).
pub fn pick_best_icon_url(item: &ParsedPoe2Item, res: &TradeSearchResult) -> Option<String> {
    let is_unique = item.rarity.eq_ignore_ascii_case("unique");
    if is_unique {
        if !item.identified {
            let want_base = clean_base_name(
                item.base_type
                    .as_deref()
                    .unwrap_or_else(|| item.name.split(" — ").last().unwrap_or(&item.name)),
            );
            return res.listings.iter().find_map(|l| {
                if l.rarity.eq_ignore_ascii_case("unique")
                    && clean_base_name(&l.base_type).eq_ignore_ascii_case(want_base)
                {
                    l.icon_url.clone()
                } else {
                    None
                }
            });
        }
        let primary = item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&item.name)
            .trim();
        return res.listings.iter().find_map(|l| {
            if l.rarity.eq_ignore_ascii_case("unique")
                && l.item_name.eq_ignore_ascii_case(primary)
            {
                l.icon_url.clone()
            } else {
                None
            }
        });
    }
    let raw_base = item
        .base_type
        .as_deref()
        .unwrap_or_else(|| item.name.split(" — ").last().unwrap_or(&item.name));
    let mut candidates = magic_base_candidates(raw_base);
    if !item.name.eq_ignore_ascii_case(raw_base) {
        for c in magic_base_candidates(&item.name) {
            if !candidates.iter().any(|x| x.eq_ignore_ascii_case(&c)) {
                candidates.push(c);
            }
        }
    }
    if candidates.is_empty() {
        return None;
    }
    res.listings.iter().find_map(|l| {
        if l.rarity.eq_ignore_ascii_case("unique") {
            return None;
        }
        let lb = clean_base_name(&l.base_type);
        if candidates.iter().any(|c| lb.eq_ignore_ascii_case(c)) {
            l.icon_url.clone()
        } else {
            None
        }
    })
}

impl TradeClient {
    fn query_icon_by_exact_spec(
        &mut self,
        league: &str,
        unique_name: Option<&str>,
        base_type: &str,
        want_unique: bool,
    ) -> Option<String> {
        let mut query = serde_json::Map::new();
        query.insert("status".to_string(), json!({ "option": "any" }));
        if let Some(nm) = unique_name {
            query.insert("name".to_string(), json!(nm));
            if !base_type.is_empty() {
                query.insert("type".to_string(), json!(base_type));
            }
        } else {
            query.insert("type".to_string(), json!(base_type));
            query.insert(
                "filters".to_string(),
                json!({
                    "type_filters": {
                        "filters": {
                            "rarity": { "option": if want_unique { "unique" } else { "nonunique" } }
                        }
                    }
                }),
            );
        }

        let payload = json!({
            "query": Value::Object(query),
            "sort": { "price": "asc" }
        });

        let trade_league = map_ssf_to_trade_league(league);
        let enc_league = url_encode(&trade_league);
        let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");
        if validate_outbound_trade_url(&search_url).is_err()
            || acquire_trade_slot(RateBucketKind::Search, true).is_err()
        {
            return None;
        }
        let sresp = match self
            .http
            .post(&search_url)
            .set("Content-Type", "application/json")
            .send_json(payload)
        {
            Ok(r) => {
                update_trade_rate_headers_from_response(RateBucketKind::Search, Some(200), &r);
                r
            }
            Err(ureq::Error::Status(code, r)) => {
                update_trade_rate_headers_from_response(RateBucketKind::Search, Some(code), &r);
                return None;
            }
            Err(_) => return None,
        };
        let search_val: Value = read_bounded_json(sresp, MAX_TRADE_JSON_BYTES).ok()?;

        let qid = search_val.get("id")?.as_str()?;
        let ids: Vec<String> = search_val
            .get("result")
            .and_then(|v| v.as_array())?
            .iter()
            .take(2)
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect();
        if ids.is_empty() {
            return None;
        }

        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{}?query={}&realm=poe2",
            ids.join(","),
            url_encode(qid)
        );
        if validate_outbound_trade_url(&fetch_url).is_err()
            || acquire_trade_slot(RateBucketKind::Fetch, true).is_err()
        {
            return None;
        }
        let fresp = match self.http.get(&fetch_url).call() {
            Ok(r) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(200), &r);
                r
            }
            Err(ureq::Error::Status(code, r)) => {
                update_trade_rate_headers_from_response(RateBucketKind::Fetch, Some(code), &r);
                return None;
            }
            Err(_) => return None,
        };
        let fetch_val: Value = read_bounded_json(fresp, MAX_TRADE_JSON_BYTES).ok()?;
        let entries = fetch_val.get("result").and_then(|v| v.as_array())?;
        for entry in entries {
            let it = entry.get("item")?;
            let url = it
                .get("icon")
                .and_then(|v| v.as_str())
                .map(normalize_cdn_icon_url)
                .filter(|s| is_trusted_icon_url(s))?;
            let bt = it
                .get("baseType")
                .or_else(|| it.get("typeLine"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let nm = it.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(want_nm) = unique_name {
                if nm.eq_ignore_ascii_case(want_nm) {
                    return Some(url);
                }
            } else if clean_base_name(bt).eq_ignore_ascii_case(base_type) {
                return Some(url);
            }
        }
        None
    }

    /// Instant lookup in official `trade2/data/static` (`web.poecdn.com` PNG icons, 0 API calls).
    pub fn lookup_static_icon_url(&self, item: &ParsedPoe2Item) -> Option<String> {
        let primary = item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&item.name)
            .trim();
        if let Some(u) = self.static_icons.get(&primary.to_ascii_lowercase()) {
            return Some(u.clone());
        }
        if let Some(ref bt) = item.base_type {
            if let Some(u) = self.static_icons.get(&clean_base_name(bt).to_ascii_lowercase()) {
                return Some(u.clone());
            }
            if let Some(canon) = self.item_catalog.resolve_base(bt) {
                if let Some(u) = self.static_icons.get(&canon.to_ascii_lowercase()) {
                    return Some(u.clone());
                }
            }
        }
        None
    }

    /// Multi-tier guaranteed item icon resolver:
    /// 0) Official static icon catalog (`web.poecdn.com`, zero search rate limit)
    /// 1) Canonical Title-Case Trade2 lookup (fixes all-caps OCR, Magic affixes, noisy prefixes)
    /// 2) Direct `poe2wiki.net` static PNG fallback (works even if 0 listings exist or Trade2 429s)
    pub fn fetch_exact_item_icon_bytes(
        &mut self,
        league: &str,
        cache_key: &str,
        item: &ParsedPoe2Item,
    ) -> Option<Vec<u8>> {
        if let Some(cached) = load_cached_item_icon(cache_key) {
            return Some(cached);
        }
        self.ensure_static_icons();
        self.ensure_item_catalog();

        // Tier 0: Official static icon map (Currency, Runes, Soul Cores, Fragments, Waystones, etc.)
        if let Some(url) = self.lookup_static_icon_url(item) {
            if let Some(bytes) = fetch_and_cache_item_icon(cache_key, &url) {
                return Some(bytes);
            }
        }

        let is_unique = item.rarity.eq_ignore_ascii_case("unique");
        let raw_primary = item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&item.name)
            .trim();
        let raw_base = item
            .base_type
            .as_deref()
            .unwrap_or_else(|| item.name.split(" — ").last().unwrap_or(&item.name));

        let canon_unique = if is_unique && item.identified {
            self.item_catalog
                .resolve_unique(raw_primary)
                .or_else(|| self.item_catalog.resolve_unique(&item.name))
                .or_else(|| {
                    if !raw_primary.is_empty() {
                        Some(to_poe2_title_case(raw_primary))
                    } else {
                        None
                    }
                })
        } else {
            None
        };

        let canon_base = self
            .item_catalog
            .resolve_base(raw_base)
            .or_else(|| self.item_catalog.resolve_base(&item.name));

        // Reuse an already-cached canonical base/unique PNG if OCR/Magic produced a noisy cache key!
        let canon_alias = if is_unique {
            canon_unique.as_deref().map(|u| sanitize_icon_key(&format!("u_{u}")))
        } else {
            canon_base.as_deref().map(|b| sanitize_icon_key(&format!("b_{b}")))
        };
        if let Some(ref alias) = canon_alias {
            if let Some(bytes) = load_cached_item_icon(alias) {
                write_icon_cache_atomic(cache_key, &bytes);
                return Some(bytes);
            }
        }

        // Tier 1: Direct `poe2wiki.net` static PNG FIRST (ZERO Trade2 search rate-limit usage,
        // prevents Price Check artwork from ever triggering GGG HTTP 429 bans!)
        let fallback_primary = if is_unique {
            canon_unique.as_deref()
        } else {
            None
        };
        let fallback_base_owned = canon_base.clone().or_else(|| {
            let cleaned = clean_base_name(raw_base);
            if cleaned.is_empty() {
                None
            } else {
                Some(to_poe2_title_case(strip_magic_of_suffix(cleaned)))
            }
        });
        for wiki_url in crate::wiki_db::poe2wiki_fallback_icon_urls(
            fallback_primary,
            fallback_base_owned.as_deref(),
        ) {
            if let Some(bytes) = fetch_and_cache_item_icon(cache_key, &wiki_url) {
                return Some(bytes);
            }
        }

        // Tier 2: Canonical Title-Case Trade2 fallback (only if wiki didn't have the PNG)
        let trade_url = if is_unique {
            if let Some(ref u_nm) = canon_unique {
                self.query_icon_by_exact_spec(
                    league,
                    Some(u_nm),
                    canon_base.as_deref().unwrap_or(""),
                    true,
                )
            } else if let Some(ref b_nm) = canon_base {
                self.query_icon_by_exact_spec(league, None, b_nm, true)
            } else {
                None
            }
        } else if let Some(ref b_nm) = canon_base {
            self.query_icon_by_exact_spec(league, None, b_nm, false)
        } else {
            let mut found = None;
            for cand in magic_base_candidates(raw_base) {
                let titled = to_poe2_title_case(&cand);
                if let Some(u) = self.query_icon_by_exact_spec(league, None, &titled, false) {
                    found = Some(u);
                    break;
                }
            }
            found
        };

        if let Some(url) = trade_url {
            if let Some(bytes) = fetch_and_cache_item_icon(cache_key, &url) {
                return Some(bytes);
            }
        }
        None
    }
}

fn icon_cache_path(cache_key: &str) -> Option<std::path::PathBuf> {
    let base = dirs::cache_dir().or_else(dirs::config_dir)?;
    let safe_key = sanitize_icon_key(cache_key);
    Some(
        base.join("exalted-ui")
            .join("icons_v2")
            .join(format!("{safe_key}.png")),
    )
}

fn is_valid_png_bytes(bytes: &[u8]) -> bool {
    bytes.len() > 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

fn is_trusted_icon_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let Some((host, path)) = rest.split_once('/') else {
        return false;
    };
    if host.contains('@') || url.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return false;
    }
    host.eq_ignore_ascii_case("web.poecdn.com")
        || host.eq_ignore_ascii_case("cdn.poecdn.com")
        || host.eq_ignore_ascii_case("www.pathofexile.com")
        || (host.eq_ignore_ascii_case("www.poe2wiki.net")
            && (path.starts_with("images/") || path.starts_with("wiki/Special:FilePath/")))
}

/// Instant (<0.2ms) disk cache lookup for an already-cached PoE2 item PNG icon.
pub fn load_cached_item_icon(cache_key: &str) -> Option<Vec<u8>> {
    let path = icon_cache_path(cache_key)?;
    let bytes = std::fs::read(&path).ok()?;
    if is_valid_png_bytes(&bytes) {
        Some(bytes)
    } else {
        None
    }
}

fn write_icon_cache_atomic(cache_key: &str, bytes: &[u8]) {
    let Some(path) = icon_cache_path(cache_key) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!("png.tmp.{}", std::process::id()));
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Seed a secondary base-item cache alias (e.g. `b_chain_mail`) from an already-downloaded listing icon
/// so future Price Checks on that exact base type hit disk in <0.2ms with zero extra network calls.
pub fn cache_item_icon_alias(alias_key: &str, bytes: &[u8]) {
    if !is_valid_png_bytes(bytes) || load_cached_item_icon(alias_key).is_some() {
        return;
    }
    write_icon_cache_atomic(alias_key, bytes);
}

fn pace_wiki_icon_host() {
    static LAST_WIKI_ICON: std::sync::OnceLock<std::sync::Mutex<Instant>> =
        std::sync::OnceLock::new();
    let lock = LAST_WIKI_ICON
        .get_or_init(|| std::sync::Mutex::new(Instant::now() - Duration::from_secs(5)));
    if let Ok(mut last) = lock.lock() {
        let gap = Duration::from_millis(350);
        let elapsed = last.elapsed();
        if elapsed < gap {
            std::thread::sleep(gap - elapsed);
        }
        *last = Instant::now();
    }
}

fn download_png_with_retries(agent: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    let is_wiki = url.starts_with("https://www.poe2wiki.net/");
    for attempt in 0..3 {
        if is_wiki {
            pace_wiki_icon_host();
        }
        let mut req = agent.get(url).set("Accept", "image/png,*/*;q=0.8");
        if attempt > 0 {
            req = req.set("Connection", "close");
        }
        match req.call() {
            Ok(resp) => {
                let mut bytes = Vec::with_capacity(32_768);
                use std::io::Read as _;
                if resp
                    .into_reader()
                    .take(512 * 1024)
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && is_valid_png_bytes(&bytes)
                {
                    return Some(bytes);
                }
                return None;
            }
            Err(ureq::Error::Status(code, resp)) if (code == 429 || code == 503) && attempt < 2 => {
                let wait_secs = resp
                    .header("Retry-After")
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .unwrap_or(if code == 429 { 2 } else { 1 })
                    .clamp(1, 4);
                std::thread::sleep(Duration::from_secs(wait_secs));
            }
            Err(ureq::Error::Transport(_)) if attempt < 1 => {
                std::thread::sleep(Duration::from_millis(350));
            }
            Err(_) => return None,
        }
    }
    None
}

/// Download a PoE2 CDN or PoE2Wiki item icon PNG on a background worker thread and cache to disk.
pub fn fetch_and_cache_item_icon(cache_key: &str, url: &str) -> Option<Vec<u8>> {
    if let Some(cached) = load_cached_item_icon(cache_key) {
        return Some(cached);
    }
    if !is_trusted_icon_url(url) {
        return None;
    }
    static ICON_HTTP_AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    let agent = ICON_HTTP_AGENT.get_or_init(|| {
        crate::actions::http_agent_builder()
            .timeout_connect(Duration::from_secs(4))
            .timeout_read(Duration::from_secs(6))
            .timeout(Duration::from_secs(9))
            .user_agent(&format!(
                "Exalted-UI/{} (native-rust-poe2-overlay)",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
    });
    let mut bytes = download_png_with_retries(agent, url);
    // If a direct MediaWiki `/images/<h0>/<h01>/<Filename>` URL 404s (e.g. wiki file redirect),
    // fall back once to `Special:FilePath/<Filename>`.
    if bytes.is_none() {
        if let Some(rest) = url.strip_prefix("https://www.poe2wiki.net/images/") {
            if let Some(fname) = rest.rsplit('/').next().filter(|s| !s.is_empty()) {
                let fallback = format!("https://www.poe2wiki.net/wiki/Special:FilePath/{fname}");
                if is_trusted_icon_url(&fallback) {
                    bytes = download_png_with_retries(agent, &fallback);
                }
            }
        }
    }
    let bytes = bytes?;
    write_icon_cache_atomic(cache_key, &bytes);
    Some(bytes)
}

#[cfg(test)]
pub fn build_market_search_json(
    q: &MarketSearchQuery,
    stat_index: &HashMap<String, String>,
) -> Value {
    build_market_search_json_with_catalog(q, stat_index, None)
}

pub fn build_market_search_json_with_catalog(
    q: &MarketSearchQuery,
    stat_index: &HashMap<String, String>,
    catalog: Option<&ItemCatalog>,
) -> Value {
    build_market_search_json_with_options(q, stat_index, catalog, false)
}

/// Build an official PoE2 Trade2 search payload.
/// - `use_server_weight == false` (default for anonymous searches): emits anonymous-safe `and` /
///   `count` stat groups + `stat.<primary>` (or `price: asc` for Best Value) so GGG never rejects
///   anonymous searches for weight-group complexity, followed by deterministic local combo ranking.
/// - `use_server_weight == true`: emits official GGG Trade2 `stats[0]` (`and`) + `stats[1]`
///   (`"type": "weight"`, `"value": {"min": 1}`) + flat `"sort": {"statgroup.<idx>": "desc"}`
///   without clobbering existing `and` min/max filters.
#[allow(dead_code)]
pub fn build_market_search_json_with_options(
    q: &MarketSearchQuery,
    stat_index: &HashMap<String, String>,
    catalog: Option<&ItemCatalog>,
    use_server_weight: bool,
) -> Value {
    let mut query = serde_json::Map::new();
    query.insert(
        "status".to_string(),
        json!({ "option": q.status.trade2_option() }),
    );

    let term = q.name_query.trim();
    if !term.is_empty() {
        // When the query matches an exact official PoE2 Unique name (e.g. "ingenuity" -> "Ingenuity"),
        // send `"name"` just like the trade site's dropdown so Support Gems and unrelated Rares don't mix in.
        if let Some(canon_unique) = catalog.and_then(|c| c.resolve_unique(term)) {
            query.insert("name".to_string(), json!(canon_unique));
        } else {
            query.insert("term".to_string(), json!(term));
        }
    }

    let mut filters = serde_json::Map::new();
    let mut type_filters = serde_json::Map::new();
    if let Some(cat) = q.category.trade2_option() {
        type_filters.insert("category".to_string(), json!({ "option": cat }));
    }
    if let Some(rar) = q.rarity.trade2_option() {
        type_filters.insert("rarity".to_string(), json!({ "option": rar }));
    }
    let min_ilvl = q.min_ilvl.filter(|&v| v > 0);
    let max_ilvl = q.max_ilvl.filter(|&v| v > 0);
    if min_ilvl.is_some() || max_ilvl.is_some() {
        let mut ilvl_obj = serde_json::Map::new();
        if let Some(mn) = min_ilvl {
            ilvl_obj.insert("min".to_string(), json!(mn));
        }
        if let Some(mx) = max_ilvl {
            ilvl_obj.insert("max".to_string(), json!(mx));
        }
        type_filters.insert("ilvl".to_string(), Value::Object(ilvl_obj));
    }
    if let Some(qual) = q.min_quality.filter(|&v| v > 0) {
        type_filters.insert("quality".to_string(), json!({ "min": qual }));
    }
    if !type_filters.is_empty() {
        filters.insert("type_filters".to_string(), json!({ "filters": type_filters }));
    }

    let mut req_filters = serde_json::Map::new();
    if let Some(lvl) = q.effective_max_req_level() {
        req_filters.insert("lvl".to_string(), json!({ "max": lvl }));
    }
    if let Some(ms) = q.max_str.filter(|&v| v > 0) {
        req_filters.insert("str".to_string(), json!({ "max": ms }));
    }
    if let Some(md) = q.max_dex.filter(|&v| v > 0) {
        req_filters.insert("dex".to_string(), json!({ "max": md }));
    }
    if let Some(mi) = q.max_int.filter(|&v| v > 0) {
        req_filters.insert("int".to_string(), json!({ "max": mi }));
    }
    if !req_filters.is_empty() {
        filters.insert("req_filters".to_string(), json!({ "filters": req_filters }));
    }

    let mut trade_filters = serde_json::Map::new();
    if q.collapse_by_account {
        trade_filters.insert("collapse".to_string(), json!({ "option": "true" }));
    }
    if let Some(age_opt) = q.listed_age.trade2_option() {
        trade_filters.insert("indexed".to_string(), json!({ "option": age_opt }));
    }
    let mut price_obj = serde_json::Map::new();
    let cur_opt = q
        .max_price
        .as_ref()
        .map(|(_, c)| c.as_str())
        .unwrap_or(q.max_price_currency.as_str());
    if matches!(cur_opt, "divine" | "exalted" | "chaos" | "regal") {
        price_obj.insert("option".to_string(), json!(cur_opt));
    }
    if let Some(min_amt) = q.min_price.filter(|&v| v > 0.0) {
        price_obj.insert("min".to_string(), json!(min_amt));
    }
    if let Some((max_amt, _)) = q.max_price {
        if max_amt > 0.0 {
            price_obj.insert("max".to_string(), json!(max_amt));
        }
    }
    if !price_obj.is_empty() {
        trade_filters.insert("price".to_string(), Value::Object(price_obj));
    }
    if !trade_filters.is_empty() {
        filters.insert(
            "trade_filters".to_string(),
            json!({ "filters": trade_filters }),
        );
    }

    let mut equip_filters = serde_json::Map::new();
    if let Some(dps) = q.effective_min_total_dps() {
        equip_filters.insert("dps".to_string(), json!({ "min": dps }));
    }
    if let Some(pdps) = q.min_pdps.filter(|&d| d > 0.0) {
        equip_filters.insert("pdps".to_string(), json!({ "min": pdps }));
    }
    if let Some(edps) = q.min_edps.filter(|&d| d > 0.0) {
        equip_filters.insert("edps".to_string(), json!({ "min": edps }));
    }
    if let Some(aps) = q.min_aps.filter(|&d| d > 0.0) {
        equip_filters.insert("aps".to_string(), json!({ "min": aps }));
    }
    if let Some(crit) = q.min_crit.filter(|&d| d > 0.0) {
        equip_filters.insert("crit".to_string(), json!({ "min": crit }));
    }
    if let Some(ar) = q.min_armour.filter(|&v| v > 0) {
        equip_filters.insert("ar".to_string(), json!({ "min": ar }));
    }
    if let Some(ev) = q.min_evasion.filter(|&v| v > 0) {
        equip_filters.insert("ev".to_string(), json!({ "min": ev }));
    }
    if let Some(es) = q.min_es.filter(|&v| v > 0) {
        equip_filters.insert("es".to_string(), json!({ "min": es }));
    }
    if let Some(blk) = q.min_block.filter(|&v| v > 0) {
        equip_filters.insert("block".to_string(), json!({ "min": blk }));
    }
    if let Some(sp) = q.min_spirit.filter(|&v| v > 0) {
        equip_filters.insert("spirit".to_string(), json!({ "min": sp }));
    }
    if let Some(soc) = q.effective_min_rune_sockets() {
        equip_filters.insert("rune_sockets".to_string(), json!({ "min": soc }));
    }
    if !equip_filters.is_empty() {
        filters.insert(
            "equipment_filters".to_string(),
            json!({ "filters": equip_filters }),
        );
    }

    let mut misc_filters = serde_json::Map::new();
    match q.corrupted {
        CorruptedFilter::Yes => {
            misc_filters.insert("corrupted".to_string(), json!({ "option": "true" }));
        }
        CorruptedFilter::No => {
            misc_filters.insert("corrupted".to_string(), json!({ "option": "false" }));
        }
        CorruptedFilter::Any => {}
    }
    if !misc_filters.is_empty() {
        filters.insert("misc_filters".to_string(), json!({ "filters": misc_filters }));
    }

    if !filters.is_empty() {
        query.insert("filters".to_string(), Value::Object(filters));
    }

    let mut stat_entries: Vec<Value> = Vec::new();
    let mut used_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    // 1) Arbitrary custom stat filters picked from the 4,053-stat PoE2 Market search box!
    for cs in q.custom_stats.iter().filter(|s| s.enabled) {
        if used_ids.insert(cs.trade_stat_id.clone()) {
            let mut val_obj = serde_json::Map::new();
            if let Some(mn) = cs.min_value {
                val_obj.insert("min".to_string(), json!(mn));
            }
            if let Some(mx) = cs.max_value {
                val_obj.insert("max".to_string(), json!(mx));
            }
            stat_entries.push(json!({ "id": cs.trade_stat_id, "value": val_obj }));
        }
    }
    // 2) Open prefix / open suffix native PoE2 Trade2 pseudo stat filters (anonymous-safe!)
    if let Some(open_pre) = q.min_open_prefixes.filter(|&v| v > 0) {
        let id = "pseudo.pseudo_number_of_empty_prefix_mods".to_string();
        if used_ids.insert(id.clone()) {
            stat_entries.push(json!({ "id": id, "value": { "min": open_pre } }));
        }
    }
    if let Some(open_suf) = q.min_open_suffixes.filter(|&v| v > 0) {
        let id = "pseudo.pseudo_number_of_empty_suffix_mods".to_string();
        if used_ids.insert(id.clone()) {
            stat_entries.push(json!({ "id": id, "value": { "min": open_suf } }));
        }
    }
    // 3) Quick stat chips (backward compatible, slot-aware for weapon local attack speed/accuracy)
    let quick_scope = StatScopeHint::from_market_category(q.category);
    for s in q.stats.iter().filter(|s| s.enabled) {
        if let Some(id) = lookup_trade_stat_id_for_scope(stat_index, s.sid, s.needle, quick_scope) {
            if used_ids.insert(id.clone()) {
                stat_entries.push(json!({ "id": id, "value": { "min": s.min_value } }));
            }
        }
    }

    let sanitize_combo = |entries: &[SortStatWeight]| -> Vec<(String, f64)> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for e in entries {
            let tid = e.stat_id.trim();
            if tid.is_empty() || !seen.insert(tid.to_string()) {
                continue;
            }
            out.push((tid.to_string(), sanitize_weight(e.weight)));
        }
        out
    };
    let weight_num_json = |w: f64| -> Value {
        if (w - w.round()).abs() < 1e-6 {
            json!(w.round() as i64)
        } else {
            json!(w)
        }
    };

    let mut extra_groups: Vec<Value> = Vec::new();

    // 4) Explicit `NOT` stat exclusions (`q.excluded_stats`)
    let mut not_filters: Vec<Value> = Vec::new();
    let mut seen_not: std::collections::HashSet<String> = std::collections::HashSet::new();
    for ex in q.excluded_stats.iter().filter(|e| e.enabled) {
        let tid = ex.trade_stat_id.trim();
        if tid.is_empty() || !seen_not.insert(tid.to_string()) {
            continue;
        }
        let mut val_obj = serde_json::Map::new();
        if let Some(mn) = ex.min_value {
            val_obj.insert("min".to_string(), json!(mn));
        }
        if let Some(mx) = ex.max_value {
            val_obj.insert("max".to_string(), json!(mx));
        }
        not_filters.push(json!({ "id": tid, "value": val_obj }));
    }

    // 5) Structured `AND` / `NOT` / `COUNT` / `WEIGHT` groups (`q.stat_groups`)
    for grp in q.stat_groups.iter().filter(|g| g.enabled) {
        let active_f: Vec<&WeightedStatFilter> = grp
            .filters
            .iter()
            .filter(|f| f.enabled && !f.trade_stat_id.trim().is_empty())
            .collect();
        if active_f.is_empty() {
            continue;
        }
        match grp.mode {
            StatGroupMode::And => {
                for f in active_f {
                    let tid = f.trade_stat_id.trim().to_string();
                    if used_ids.insert(tid.clone()) {
                        let mut val_obj = serde_json::Map::new();
                        if let Some(mn) = f.min_value {
                            val_obj.insert("min".to_string(), json!(mn));
                        }
                        if let Some(mx) = f.max_value {
                            val_obj.insert("max".to_string(), json!(mx));
                        }
                        stat_entries.push(json!({ "id": tid, "value": val_obj }));
                    }
                }
            }
            StatGroupMode::Not => {
                for f in active_f {
                    let tid = f.trade_stat_id.trim();
                    if seen_not.insert(tid.to_string()) {
                        let mut val_obj = serde_json::Map::new();
                        if let Some(mn) = f.min_value {
                            val_obj.insert("min".to_string(), json!(mn));
                        }
                        if let Some(mx) = f.max_value {
                            val_obj.insert("max".to_string(), json!(mx));
                        }
                        not_filters.push(json!({ "id": tid, "value": val_obj }));
                    }
                }
            }
            StatGroupMode::Count => {
                let mut g_val = serde_json::Map::new();
                g_val.insert(
                    "min".to_string(),
                    json!(grp.min_threshold.unwrap_or(1.0).max(1.0).round() as u64),
                );
                if let Some(mx) = grp.max_threshold {
                    g_val.insert("max".to_string(), json!(mx.round() as u64));
                }
                let f_json: Vec<Value> = active_f
                    .iter()
                    .map(|f| {
                        let mut val_obj = serde_json::Map::new();
                        if let Some(mn) = f.min_value {
                            val_obj.insert("min".to_string(), json!(mn));
                        }
                        if let Some(mx) = f.max_value {
                            val_obj.insert("max".to_string(), json!(mx));
                        }
                        json!({ "id": f.trade_stat_id.trim(), "value": val_obj })
                    })
                    .collect();
                extra_groups.push(json!({
                    "type": StatGroupMode::Count.trade2_type(),
                    "value": Value::Object(g_val),
                    "filters": f_json
                }));
            }
            StatGroupMode::Weight => {
                if use_server_weight {
                    let mut g_val = serde_json::Map::new();
                    g_val.insert(
                        "min".to_string(),
                        weight_num_json(grp.min_threshold.unwrap_or(1.0).max(1.0)),
                    );
                    if let Some(mx) = grp.max_threshold {
                        g_val.insert("max".to_string(), weight_num_json(mx));
                    }
                    let f_json: Vec<Value> = active_f
                        .iter()
                        .map(|f| {
                            let mut val_obj = serde_json::Map::new();
                            val_obj.insert(
                                "weight".to_string(),
                                weight_num_json(sanitize_weight(f.weight.unwrap_or(1.0))),
                            );
                            if let Some(mn) = f.min_value {
                                val_obj.insert("min".to_string(), json!(mn));
                            }
                            if let Some(mx) = f.max_value {
                                val_obj.insert("max".to_string(), json!(mx));
                            }
                            json!({ "id": f.trade_stat_id.trim(), "value": val_obj })
                        })
                        .collect();
                    extra_groups.push(json!({
                        "type": StatGroupMode::Weight.trade2_type(),
                        "value": Value::Object(g_val),
                        "filters": f_json
                    }));
                } else {
                    // Anonymous-safe lowering: GGG rejects `"type": "weight"` without POESESSID
                    // (HTTP 400 code: 2), whereas `"type": "count"` succeeds anonymously!
                    // By the Pigeonhole Principle, any item with `sum(w_i * x_i) >= T` across `k`
                    // non-negative stats MUST have at least 1 stat with `x_i >= floor(T / (k * w_i))`.
                    // Applying that lossless lower bound prevents cheap 1ex low-roll junk from
                    // filling the top-10 `price: asc` batch when a Smart Stat Preset is active!
                    let k = active_f.len().max(1) as f64;
                    let threshold = grp.min_threshold.filter(|&t| t > 0.0);
                    let min_cnt = if threshold.is_some() || active_f.len() <= 2 {
                        1u64
                    } else {
                        2u64
                    };
                    let f_json: Vec<Value> = active_f
                        .iter()
                        .map(|f| {
                            let mut val_obj = serde_json::Map::new();
                            let w = sanitize_weight(f.weight.unwrap_or(1.0));
                            let derived_min = threshold.and_then(|t| {
                                let lb = (t / (k * w)).floor();
                                if lb >= 1.0 {
                                    Some(lb)
                                } else {
                                    None
                                }
                            });
                            let eff_min = match (f.min_value, derived_min) {
                                (Some(a), Some(b)) => Some(a.max(b)),
                                (Some(a), None) => Some(a),
                                (None, Some(b)) => Some(b),
                                (None, None) => None,
                            };
                            if let Some(mn) = eff_min {
                                val_obj.insert("min".to_string(), json!(mn));
                            }
                            if let Some(mx) = f.max_value {
                                val_obj.insert("max".to_string(), json!(mx));
                            }
                            json!({ "id": f.trade_stat_id.trim(), "value": val_obj })
                        })
                        .collect();
                    extra_groups.push(json!({
                        "type": "count",
                        "value": { "min": min_cnt },
                        "filters": f_json
                    }));
                }
            }
        }
    }

    if !not_filters.is_empty() {
        extra_groups.push(json!({
            "type": StatGroupMode::Not.trade2_type(),
            "filters": not_filters
        }));
    }

    let sort_obj = match &q.sort {
        MarketSort::PriceAsc | MarketSort::DefenseDesc => json!({ "price": "asc" }),
        MarketSort::PriceDesc => json!({ "price": "desc" }),
        MarketSort::Newest | MarketSort::NewestFirst => json!({ "indexed": "desc" }),
        MarketSort::DpsDesc => json!({ "dps": "desc" }),
        MarketSort::PdpsDesc => json!({ "pdps": "desc" }),
        MarketSort::EdpsDesc => json!({ "edps": "desc" }),
        MarketSort::ArmourDesc => json!({ "ar": "desc" }),
        MarketSort::EvasionDesc => json!({ "ev": "desc" }),
        MarketSort::EsDesc => json!({ "es": "desc" }),
        MarketSort::IlvlDesc => json!({ "ilvl": "desc" }),
        MarketSort::StatDesc { stat_id, .. } | MarketSort::StatAsc { stat_id, .. } => {
            let tid = stat_id.trim();
            if tid.is_empty() {
                json!({ "price": "asc" })
            } else {
                if used_ids.insert(tid.to_string()) {
                    stat_entries.push(json!({ "id": tid, "value": {} }));
                }
                let dir = if matches!(q.sort, MarketSort::StatDesc { .. }) {
                    "desc"
                } else {
                    "asc"
                };
                json!({ format!("stat.{tid}"): dir })
            }
        }
        MarketSort::WeightedCombo { entries } | MarketSort::ScoreDesc { entries } => {
            let clean = sanitize_combo(entries);
            if clean.is_empty() {
                json!({ "price": "asc" })
            } else if use_server_weight {
                let weight_filters: Vec<Value> = clean
                    .iter()
                    .map(|(id, w)| json!({ "id": id, "value": { "weight": weight_num_json(*w) } }))
                    .collect();
                let weight_idx = 1 + extra_groups.len();
                extra_groups.push(json!({
                    "type": "weight",
                    "value": { "min": 1 },
                    "filters": weight_filters
                }));
                json!({ format!("statgroup.{weight_idx}"): "desc" })
            } else if clean.len() <= 2 {
                for (id, _) in &clean {
                    if used_ids.insert(id.clone()) {
                        stat_entries.push(json!({ "id": id, "value": {} }));
                    }
                }
                let primary = primary_combo_stat_id(entries).unwrap_or(&clean[0].0);
                json!({ format!("stat.{primary}"): "desc" })
            } else {
                let count_filters: Vec<Value> = clean
                    .iter()
                    .map(|(id, _)| json!({ "id": id, "value": {} }))
                    .collect();
                extra_groups.push(json!({
                    "type": "count",
                    "value": { "min": 2 },
                    "filters": count_filters
                }));
                let primary = primary_combo_stat_id(entries).unwrap_or(&clean[0].0);
                json!({ format!("stat.{primary}"): "desc" })
            }
        }
        MarketSort::ComboValueDesc { entries } | MarketSort::BestValue { entries } => {
            let clean = sanitize_combo(entries);
            if !clean.is_empty() {
                if use_server_weight {
                    let weight_filters: Vec<Value> = clean
                        .iter()
                        .map(|(id, w)| {
                            json!({ "id": id, "value": { "weight": weight_num_json(*w) } })
                        })
                        .collect();
                    extra_groups.push(json!({
                        "type": "weight",
                        "value": { "min": 1 },
                        "filters": weight_filters
                    }));
                } else if clean.len() <= 2 {
                    for (id, _) in &clean {
                        if used_ids.insert(id.clone()) {
                            stat_entries.push(json!({ "id": id, "value": {} }));
                        }
                    }
                } else {
                    let count_filters: Vec<Value> = clean
                        .iter()
                        .map(|(id, _)| json!({ "id": id, "value": {} }))
                        .collect();
                    extra_groups.push(json!({
                        "type": "count",
                        "value": { "min": 2 },
                        "filters": count_filters
                    }));
                }
            }
            json!({ "price": "asc" })
        }
    };

    let mut stat_groups = Vec::with_capacity(1 + extra_groups.len());
    stat_groups.push(json!({ "type": "and", "filters": stat_entries }));
    stat_groups.extend(extra_groups);
    query.insert("stats".to_string(), Value::Array(stat_groups));

    json!({
        "query": Value::Object(query),
        "sort": sort_obj
    })
}

/// Map SSF league names (like "HC SSF Conquerors of Wraeclast") to their trade league counterpart
/// so price-checking still shows real market value!
pub fn map_ssf_to_trade_league(league: &str) -> String {
    let trimmed = league.trim();
    if trimmed.is_empty() {
        return "Conquerors of Wraeclast".to_string();
    }
    let cleaned = trimmed
        .replace("HC SSF ", "HC ")
        .replace("SSF ", "");
    if cleaned.eq_ignore_ascii_case("hc") {
        "Hardcore".to_string()
    } else {
        cleaned
    }
}

/// Exact Exiled Exchange 2 `CATEGORY_TO_TRADE_ID` mapping!
pub fn item_to_trade2_category(item: &ParsedPoe2Item) -> Option<&'static str> {
    if let Some(ref wc) = item.weapon_class {
        return Some(match wc.as_str() {
            "Two Hand Sword" => "weapon.twosword",
            "One Hand Sword" => "weapon.onesword",
            "Two Hand Mace" => "weapon.twomace",
            "One Hand Mace" => "weapon.onemace",
            "Two Hand Axe" => "weapon.twoaxe",
            "One Hand Axe" => "weapon.oneaxe",
            "Bow" => "weapon.bow",
            "Crossbow" => "weapon.crossbow",
            "Quarterstaff" => "weapon.warstaff",
            "Staff" => "weapon.staff",
            "Wand" => "weapon.wand",
            "Sceptre" => "weapon.sceptre",
            "Dagger" => "weapon.dagger",
            "Claw" => "weapon.claw",
            "Spear" => "weapon.spear",
            "Flail" => "weapon.flail",
            "Talisman" => "weapon.talisman",
            _ => "weapon",
        });
    }
    match item.category {
        ItemCategory::Waystone => return Some("map.waystone"),
        ItemCategory::SkillGem => return Some("gem"),
        ItemCategory::Currency => return Some("currency"),
        _ => {}
    }
    match item.slot.as_str() {
        "Body Armour" => Some("armour.chest"),
        "Helm" => Some("armour.helmet"),
        "Gloves" => Some("armour.gloves"),
        "Boots" => Some("armour.boots"),
        "Belt" => Some("accessory.belt"),
        "Amulet" => Some("accessory.amulet"),
        "Ring" => Some("accessory.ring"),
        "Flask" => Some("flask"),
        "Charm" => Some("flask.charm"),
        "Jewel" => Some("jewel"),
        "Shield / Offhand" => Some("armour.shield"),
        _ => None,
    }
}

pub fn build_trade2_query_json(state: &PriceCheckState) -> Value {
    let mut query = serde_json::Map::new();
    query.insert(
        "status".to_string(),
        json!({ "option": state.status.trade2_option() }),
    );

    let is_unique = state.item.rarity.eq_ignore_ascii_case("unique");
    if is_unique || matches!(state.item.category, ItemCategory::Currency | ItemCategory::SkillGem) {
        let primary_name = state
            .item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&state.item.name)
            .trim();
        if is_unique {
            query.insert("name".to_string(), json!(primary_name));
            if let Some(ref bt) = state.item.base_type {
                let cleaned_bt = clean_base_name(bt);
                if !cleaned_bt.is_empty() {
                    query.insert("type".to_string(), json!(cleaned_bt));
                }
            }
        } else {
            let cleaned_name = clean_base_name(primary_name);
            query.insert(
                "type".to_string(),
                json!(if cleaned_name.is_empty() {
                    primary_name
                } else {
                    cleaned_name
                }),
            );
        }
    } else if state.item.category == ItemCategory::Waystone {
        let waystone_type = state
            .item
            .base_type
            .as_deref()
            .map(clean_base_name)
            .filter(|s| s.to_ascii_lowercase().starts_with("waystone (tier "))
            .or_else(|| {
                let head = state.item.name.split(" — ").next().unwrap_or(&state.item.name);
                let cleaned = clean_base_name(head);
                cleaned
                    .to_ascii_lowercase()
                    .starts_with("waystone (tier ")
                    .then_some(cleaned)
            });
        if let Some(wt) = waystone_type {
            query.insert("type".to_string(), json!(wt));
        }
    }

    let mut filters = serde_json::Map::new();
    let mut type_filters = serde_json::Map::new();
    if let Some(cat) = item_to_trade2_category(&state.item) {
        type_filters.insert("category".to_string(), json!({ "option": cat }));
    }
    if state.filter_ilvl {
        if let Some(ilvl) = state.min_ilvl {
            type_filters.insert("ilvl".to_string(), json!({ "min": ilvl }));
        }
    }
    if state.item.category == ItemCategory::SkillGem {
        if let Some(q) = state.item.quality {
            if q > 0 {
                // Live PoE2 Trade2 places `quality` inside `type_filters.filters.quality`, not `misc_filters`!
                type_filters.insert("quality".to_string(), json!({ "min": q }));
            }
        }
    }
    if !type_filters.is_empty() {
        filters.insert("type_filters".to_string(), json!({ "filters": type_filters }));
    }

    let mut equip_filters = serde_json::Map::new();
    if state.filter_dps {
        if let Some(dps) = state.min_dps {
            equip_filters.insert("dps".to_string(), json!({ "min": dps }));
        }
    }
    if state.filter_armour {
        if let Some(ar) = state.min_armour.filter(|&v| v > 0) {
            equip_filters.insert("ar".to_string(), json!({ "min": ar }));
        }
    }
    if state.filter_evasion {
        if let Some(ev) = state.min_evasion.filter(|&v| v > 0) {
            equip_filters.insert("ev".to_string(), json!({ "min": ev }));
        }
    }
    if state.filter_es {
        if let Some(es) = state.min_es.filter(|&v| v > 0) {
            equip_filters.insert("es".to_string(), json!({ "min": es }));
        }
    }
    if state.filter_sockets {
        if let Some(s) = state.min_sockets {
            equip_filters.insert("rune_sockets".to_string(), json!({ "min": s }));
        }
    }
    if !equip_filters.is_empty() {
        filters.insert(
            "equipment_filters".to_string(),
            json!({ "filters": equip_filters }),
        );
    }

    if state.filter_waystone_tier {
        if let Some(tier) = state.waystone_tier.filter(|&t| t > 0) {
            filters.insert(
                "map_filters".to_string(),
                json!({ "filters": { "map_tier": { "min": tier } } }),
            );
        }
    }

    let mut misc_filters = serde_json::Map::new();
    match state.corrupted_filter {
        CorruptedFilter::Yes => {
            misc_filters.insert("corrupted".to_string(), json!({ "option": "true" }));
        }
        CorruptedFilter::No => {
            misc_filters.insert("corrupted".to_string(), json!({ "option": "false" }));
        }
        CorruptedFilter::Any => {}
    }
    if state.item.category == ItemCategory::SkillGem {
        if let Some(gl) = state.item.gem_level {
            misc_filters.insert("gem_level".to_string(), json!({ "min": gl }));
        }
    }
    if !misc_filters.is_empty() {
        filters.insert("misc_filters".to_string(), json!({ "filters": misc_filters }));
    }

    // Collapse duplicate listings per seller account so 1 price-fixer cannot flood Price Check.
    let mut trade_filters = serde_json::Map::new();
    trade_filters.insert("collapse".to_string(), json!({ "option": "true" }));
    if matches!(state.price_currency.as_str(), "divine" | "exalted" | "chaos") {
        trade_filters.insert(
            "price".to_string(),
            json!({ "option": state.price_currency }),
        );
    }
    filters.insert(
        "trade_filters".to_string(),
        json!({ "filters": trade_filters }),
    );

    if !filters.is_empty() {
        query.insert("filters".to_string(), Value::Object(filters));
    }

    let stat_entries: Vec<Value> = state
        .stat_filters
        .iter()
        .filter(|f| f.enabled)
        .filter_map(|f| {
            let id = f.trade_stat_id.as_ref()?;
            let mut val_obj = serde_json::Map::new();
            if let Some(mn) = f.min_value {
                val_obj.insert("min".to_string(), json!(mn));
            }
            if let Some(mx) = f.max_value {
                val_obj.insert("max".to_string(), json!(mx));
            }
            Some(json!({ "id": id, "value": val_obj }))
        })
        .collect();

    query.insert(
        "stats".to_string(),
        json!([{ "type": "and", "filters": stat_entries }]),
    );

    json!({
        "query": Value::Object(query),
        "sort": { "price": "asc" }
    })
}

/// Equipment slot context for disambiguating PoE2 Trade2 stats that exist in BOTH
/// unqualified (global) and `(Local)` / `(Jewel)` / `(Charm)` / `(Flask)` variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatScopeHint {
    Default,
    ArmourLocal,
    ShieldLocal,
    WeaponLocal,
    Jewel,
    Charm,
    Flask,
    JewelleryGlobal,
}

impl StatScopeHint {
    fn from_item(item: &ParsedPoe2Item) -> Self {
        match item.slot.as_str() {
            "Body Armour" | "Helm" | "Gloves" | "Boots" => Self::ArmourLocal,
            "Shield / Offhand" => Self::ShieldLocal,
            "Weapon" => Self::WeaponLocal,
            "Jewel" => Self::Jewel,
            "Charm" => Self::Charm,
            "Flask" => Self::Flask,
            "Ring" | "Amulet" | "Belt" => Self::JewelleryGlobal,
            _ => Self::Default,
        }
    }

    fn from_market_category(cat: MarketCategory) -> Self {
        if cat.is_weapon() {
            Self::WeaponLocal
        } else {
            match cat {
                MarketCategory::BodyArmour
                | MarketCategory::Helm
                | MarketCategory::Gloves
                | MarketCategory::Boots => Self::ArmourLocal,
                MarketCategory::Shield => Self::ShieldLocal,
                MarketCategory::Jewel => Self::Jewel,
                MarketCategory::Ring | MarketCategory::Amulet | MarketCategory::Belt => {
                    Self::JewelleryGlobal
                }
                _ => Self::Default,
            }
        }
    }

    fn prefers_local_for_template(self, cand: &str) -> bool {
        match self {
            Self::ArmourLocal => {
                cand.contains("armour")
                    || cand.contains("evasion")
                    || cand.contains("energy shield")
            }
            Self::ShieldLocal => {
                cand.contains("armour")
                    || cand.contains("evasion")
                    || cand.contains("energy shield")
                    || cand.contains("block")
            }
            Self::WeaponLocal => {
                cand.contains("attack speed") || cand.contains("accuracy")
            }
            _ => false,
        }
    }
}

#[allow(dead_code)]
fn lookup_trade_stat_id(
    stat_index: &HashMap<String, String>,
    sid: StatId,
    needle: &str,
) -> Option<String> {
    lookup_trade_stat_id_for_scope(stat_index, sid, needle, StatScopeHint::Default)
}

fn lookup_trade_stat_id_for_scope(
    stat_index: &HashMap<String, String>,
    sid: StatId,
    needle: &str,
    scope: StatScopeHint,
) -> Option<String> {
    // 1) Prefer verified PoE2 pseudo total / slot-exact stats first!
    let direct_candidates: &[&str] = match sid {
        StatId::FireRes => &["pseudo:+#% total to fire resistance"],
        StatId::ColdRes => &["pseudo:+#% total to cold resistance"],
        StatId::LightningRes => &["pseudo:+#% total to lightning resistance"],
        StatId::ChaosRes => &["pseudo:+#% total to chaos resistance"],
        StatId::MaxLife => &["pseudo:+# total maximum life"],
        StatId::Strength => &["pseudo:+# total to strength"],
        StatId::Dexterity => &["pseudo:+# total to dexterity"],
        StatId::Intelligence => &["pseudo:+# total to intelligence"],
        StatId::MovementSpeed => &[
            "pseudo:#% increased movement speed",
            "explicit:#% increased movement speed",
        ],
        StatId::LifeRegen => &[
            "explicit:# life regeneration per second",
            "implicit:# life regeneration per second",
            "explicit:regenerate # life per second",
        ],
        StatId::AttackSpeed if scope == StatScopeHint::WeaponLocal => &[
            "explicit:#% increased attack speed (local)",
            "explicit:#% increased attack speed",
        ],
        StatId::Accuracy if scope == StatScopeHint::WeaponLocal => &[
            "explicit:# to accuracy rating (local)",
            "explicit:# to accuracy rating",
        ],
        _ => &[],
    };
    for p in direct_candidates {
        if let Some(id) = stat_index.get(*p) {
            return Some(id.clone());
        }
    }

    // 2) Exact explicit template match (prevents accidentally hitting jewel radius / monster / pen / rage mods!)
    let n = needle.to_lowercase();
    for exact in [
        format!("explicit:# {n}"),
        format!("explicit:#% {n}"),
        format!("explicit:+# {n}"),
        format!("explicit:+#% {n}"),
    ] {
        if let Some(id) = stat_index.get(&exact) {
            return Some(id.clone());
        }
    }

    // Never allow vague LifeRegen fallback to hit unrelated stats like `Regenerate # Rage per second`!
    if sid == StatId::LifeRegen {
        return None;
    }

    // 3) Shortest clean explicit match (filtering out jewel radius / enemy / monster / rage / socket variants).
    let mut best: Option<(&str, &String)> = None;
    for (k, v) in stat_index {
        if !k.starts_with("explicit:") || !k.contains(&n) {
            continue;
        }
        if (k.contains("small passive") && !n.contains("passive"))
            || (k.contains("notable passive") && !n.contains("passive"))
            || (k.contains("in your presence") && !n.contains("presence"))
            || (k.contains("penetrate") && !n.contains("penetrate"))
            || (k.contains("monster") && !n.contains("monster"))
            || (k.contains("minion") && !n.contains("minion"))
            || (k.contains("allies") && !n.contains("allies"))
            || (k.contains("rage") && !n.contains("rage"))
            || (k.contains("per socket") && !n.contains("socket"))
            || (k.contains("per equipped") && !n.contains("equipped"))
            || (k.contains("while ") && !n.contains("while"))
        {
            continue;
        }
        if best.map(|(bk, _)| k.len() < bk.len()).unwrap_or(true) {
            best = Some((k.as_str(), v));
        }
    }
    best.map(|(_, v)| v.clone())
}

/// Exact lookup of any normalized mod template (e.g. `# to stun threshold`, `#% increased armour`)
/// against all ~4,000+ official Path of Exile 2 Trade2 stats, honoring equipment slot scope so
/// Armour/Evasion/ES/Block/Weapon local mods resolve to `(Local)` instead of 0-match global stats!
fn find_stat_template_for_scope(
    stat_index: &HashMap<String, String>,
    cand: &str,
    is_implicit: bool,
    scope: StatScopeHint,
) -> Option<String> {
    let prefixes = if is_implicit {
        ["implicit:", "explicit:"]
    } else {
        ["explicit:", "implicit:"]
    };
    let prefer_local = !is_implicit && scope.prefers_local_for_template(cand);
    let slot_quals_before_unqual: &[&str] = match scope {
        StatScopeHint::ArmourLocal | StatScopeHint::ShieldLocal => {
            if prefer_local {
                &["(local)", "(armour)"]
            } else {
                &["(armour)"]
            }
        }
        StatScopeHint::WeaponLocal => {
            if prefer_local {
                &["(local)", "(weapons)"]
            } else {
                &["(weapons)"]
            }
        }
        StatScopeHint::Jewel => &["(jewel)"],
        StatScopeHint::Charm => &["(charm)"],
        StatScopeHint::Flask => &["(flask)"],
        StatScopeHint::JewelleryGlobal | StatScopeHint::Default => &[],
    };

    for pref in prefixes {
        // 1) Try slot-specific `(Local)` / `(Jewel)` / `(Charm)` / `(Flask)` qualifier FIRST
        //    when the item's slot guarantees the mod is local/scoped!
        for qual in slot_quals_before_unqual {
            let q1 = format!("{pref}{cand} {qual}");
            if let Some(id) = stat_index.get(&q1) {
                return Some(id.clone());
            }
            let q2 = format!("{pref}+{cand} {qual}");
            if let Some(id) = stat_index.get(&q2) {
                return Some(id.clone());
            }
        }
        // 2) Exact unqualified match
        let k1 = format!("{pref}{cand}");
        if let Some(id) = stat_index.get(&k1) {
            return Some(id.clone());
        }
        let k2 = format!("{pref}+{cand}");
        if let Some(id) = stat_index.get(&k2) {
            return Some(id.clone());
        }
        // 3) Remaining qualifiers as fallback
        for qual in [
            "(global)",
            "(local)",
            "(armour)",
            "(weapons)",
            "(jewellery)",
            "(jewel)",
            "(charm)",
            "(flask)",
        ] {
            let q1 = format!("{pref}{cand} {qual}");
            if let Some(id) = stat_index.get(&q1) {
                return Some(id.clone());
            }
            let q2 = format!("{pref}+{cand} {qual}");
            if let Some(id) = stat_index.get(&q2) {
                return Some(id.clone());
            }
        }
    }
    None
}

fn singularize_mod_template(template: &str) -> Option<String> {
    let mut changed = false;
    let words: Vec<&str> = template
        .split(' ')
        .map(|w| {
            let next = match w {
                "slots" => "slot",
                "charges" => "charge",
                "seconds" => "second",
                "targets" => "target",
                "stacks" => "stack",
                "sockets" => "socket",
                "projectiles" => "projectile",
                "times" => "time",
                "uses" => "use",
                "levels" => "level",
                _ => w,
            };
            if next != w {
                changed = true;
            }
            next
        })
        .collect();
    if changed {
        Some(words.join(" "))
    } else {
        None
    }
}

fn invert_mod_polarity(template: &str) -> Option<String> {
    if template.contains("increased ") {
        Some(template.replacen("increased ", "reduced ", 1))
    } else if template.contains("reduced ") {
        Some(template.replacen("reduced ", "increased ", 1))
    } else if template.contains("more ") {
        Some(template.replacen("more ", "less ", 1))
    } else if template.contains("less ") {
        Some(template.replacen("less ", "more ", 1))
    } else {
        None
    }
}

fn lookup_exact_mod_template_for_scope_with_sign(
    stat_index: &HashMap<String, String>,
    template: &str,
    is_implicit: bool,
    scope: StatScopeHint,
) -> Option<(String, bool)> {
    if let Some(id) = find_stat_template_for_scope(stat_index, template, is_implicit, scope) {
        return Some((id, false));
    }
    let singular = singularize_mod_template(template);
    if let Some(ref s) = singular {
        if let Some(id) = find_stat_template_for_scope(stat_index, s, is_implicit, scope) {
            return Some((id, false));
        }
    }
    if let Some(inv) = invert_mod_polarity(template) {
        if let Some(id) = find_stat_template_for_scope(stat_index, &inv, is_implicit, scope) {
            return Some((id, true));
        }
        if let Some(inv_s) = singularize_mod_template(&inv) {
            if let Some(id) = find_stat_template_for_scope(stat_index, &inv_s, is_implicit, scope) {
                return Some((id, true));
            }
        }
    }
    None
}

/// Slot-aware Trade2 stat template matcher: resolves `(Local)` armour/evasion/ES/block/weapon
/// mods to their local Trade2 stat IDs on equipment and global IDs on jewellery.
pub fn lookup_exact_mod_template_for_item_with_sign(
    stat_index: &HashMap<String, String>,
    template: &str,
    is_implicit: bool,
    item: &ParsedPoe2Item,
) -> Option<(String, bool)> {
    lookup_exact_mod_template_for_scope_with_sign(
        stat_index,
        template,
        is_implicit,
        StatScopeHint::from_item(item),
    )
}

/// Match a normalized PoE2 modifier template against the official Trade2 stat index, handling
/// plural/singular forms (`Has 2 Charm Slots` -> `has # charm slot`), parenthetical qualifiers
/// (`(global)`, `(local)`, etc.), and polarity-inverted negative rolls (`reduced` <-> `increased`).
/// Returns `(trade_stat_id, inverted)` where `inverted == true` means the roll sign should be negated.
pub fn lookup_exact_mod_template_with_sign(
    stat_index: &HashMap<String, String>,
    template: &str,
    is_implicit: bool,
) -> Option<(String, bool)> {
    lookup_exact_mod_template_for_scope_with_sign(
        stat_index,
        template,
        is_implicit,
        StatScopeHint::Default,
    )
}

pub fn lookup_exact_mod_template(
    stat_index: &HashMap<String, String>,
    template: &str,
    is_implicit: bool,
) -> Option<String> {
    lookup_exact_mod_template_with_sign(stat_index, template, is_implicit).map(|(id, _)| id)
}

/// Extract modifier lines from raw Path of Exile 2 item text (skipping header, properties,
/// requirements, item level, sockets, corrupted/unidentified banners, and flavor text).
fn extract_raw_item_mod_lines(raw_text: &str) -> Vec<String> {
    let sections: Vec<Vec<&str>> = raw_text
        .split("--------")
        .map(|sec| {
            sec.lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|s| !s.is_empty())
        .collect();

    if sections.len() <= 1 {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (idx, sec) in sections.iter().enumerate() {
        if idx == 0 {
            // Item Class / Rarity / Name / Base section
            continue;
        }
        let first = sec[0].to_lowercase();
        if first.starts_with("requirements:")
            || first.starts_with("item level:")
            || first.starts_with("sockets:")
            || first.starts_with("armour:")
            || first.starts_with("evasion rating:")
            || first.starts_with("energy shield:")
            || first.starts_with("physical damage:")
            || first.starts_with("elemental damage:")
            || first.starts_with("chaos damage:")
            || first.starts_with("critical hit chance:")
            || first.starts_with("attacks per second:")
            || first.starts_with("quality:")
            || first.starts_with("charm slots:")
            || first.starts_with("block chance:")
            || first.starts_with("waystone tier:")
            || first.starts_with("monster level:")
            || first.starts_with("note:")
            || first == "corrupted"
            || first == "unidentified"
            || first == "mirrored"
            || first.starts_with("place into ")
            || first.starts_with("right click ")
        {
            continue;
        }
        let mut cur_block_tag: Option<&'static str> = None;
        for &line in sec {
            let l = line.trim();
            if l.starts_with('{') && l.ends_with('}') {
                let low_hdr = l.to_ascii_lowercase();
                cur_block_tag = if low_hdr.contains("rune") {
                    Some("(rune)")
                } else if low_hdr.contains("enchant") {
                    Some("(enchant)")
                } else if low_hdr.contains("implicit") {
                    Some("(implicit)")
                } else {
                    None
                };
                continue;
            }
            if l.is_empty()
                || l.eq_ignore_ascii_case("corrupted")
                || l.eq_ignore_ascii_case("unidentified")
                || l.starts_with("Item Level:")
                || l.starts_with("Requirements:")
                || l.starts_with("Note:")
                || l.starts_with('{')
            {
                continue;
            }
            let low_l = l.to_ascii_lowercase();
            if let Some(btag) = cur_block_tag {
                if !low_l.contains(btag) {
                    out.push(format!("{l} {btag}"));
                } else {
                    out.push(l.to_string());
                }
            } else {
                out.push(l.to_string());
            }
        }
    }
    out
}

/// Strip trailing PoE2 section tags (`(implicit)`, `(fractured)`, `(rune)`, `(enchant)`) and
/// optional Alt-inspect tier range parens (`+8(6-11) to Stun Threshold` -> `+8 to Stun Threshold`).
fn strip_mod_line_tags(line: &str) -> (String, bool) {
    let mut s = line.trim().to_string();
    let mut is_implicit = false;
    for tag in ["(implicit)", "(fractured)", "(enchant)", "(rune)", "(desecrated)", "(augmented)"] {
        if let Some(pos) = s.to_lowercase().rfind(tag) {
            if tag == "(implicit)" {
                is_implicit = true;
            }
            s.replace_range(pos..pos + tag.len(), "");
            s = s.trim().to_string();
        }
    }
    // Strip inline Alt-inspect numeric roll ranges like `(10-19)` or `(6-11)` attached to numbers!
    let mut cleaned = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '(' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ')') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let is_roll_range = !inner.is_empty()
                    && inner
                        .chars()
                        .all(|c| c.is_ascii_digit() || c == '-' || c == '.' || c == ' ');
                if is_roll_range && inner.contains('-') {
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        cleaned.push(chars[i]);
        i += 1;
    }
    (cleaned.trim().to_string(), is_implicit)
}

/// Convert a cleaned mod line (e.g. `+8 to Stun Threshold`, `15% increased Armour and Evasion`)
/// into its canonical lowercase Trade2 template (`# to stun threshold`, `#% increased armour and evasion`)
/// plus extracted numeric values.
pub fn normalize_mod_line_to_template(line: &str) -> (String, Vec<f64>) {
    let mut tpl = String::with_capacity(line.len());
    let mut nums = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // Drop leading `+` immediately before a digit (`+8 to ...` -> `# to ...`)
        if chars[i] == '+' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            i += 1;
            continue;
        }
        if chars[i].is_ascii_digit()
            || (chars[i] == '-' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())
        {
            let start = i;
            if chars[i] == '-' {
                i += 1;
            }
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let num_str: String = chars[start..i].iter().collect();
            if let Ok(v) = num_str.parse::<f64>() {
                nums.push(v);
            }
            tpl.push('#');
            continue;
        }
        for lc in chars[i].to_lowercase() {
            tpl.push(lc);
        }
        i += 1;
    }
    let normalized = tpl.split_whitespace().collect::<Vec<_>>().join(" ");
    (normalized, nums)
}

fn shorten_mod_filter_label(clean_line: &str, is_implicit: bool) -> String {
    let s = clean_line
        .replace("increased ", "inc. ")
        .replace("reduced ", "red. ")
        .replace("Resistance", "Res")
        .replace("Maximum ", "Max ")
        .replace("maximum ", "Max ");
    if is_implicit {
        format!("[Imp] {s}")
    } else {
        s
    }
}

fn shorten_currency(c: &str) -> String {
    match c {
        "exalted" => "ex".to_string(),
        "divine" => "div".to_string(),
        "chaos" => "c".to_string(),
        "greater-exalted-orb" => "g.ex".to_string(),
        "perfect-exalted-orb" => "p.ex".to_string(),
        "greater-chaos-orb" => "g.c".to_string(),
        "perfect-chaos-orb" => "p.c".to_string(),
        "fracturing-orb" => "frac".to_string(),
        "hinekora-lock" => "lock".to_string(),
        "mirror-shard" => "mir.sh".to_string(),
        "regal" => "regal".to_string(),
        "alch" | "alchemy" => "alch".to_string(),
        "aug" | "augmentation" => "aug".to_string(),
        "transmute" | "transmutation" => "transmute".to_string(),
        "vaal" => "vaal".to_string(),
        "chance" => "chance".to_string(),
        "annul" => "annul".to_string(),
        "mirror" | "mir" => "mir".to_string(),
        other => other.to_string(),
    }
}

fn format_relative_iso_time(iso: &str) -> String {
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(iso) {
        let secs = (chrono::Utc::now() - dt.with_timezone(&chrono::Utc))
            .num_seconds()
            .max(0);
        if secs < 60 {
            format!("{secs}s")
        } else if secs < 3600 {
            format!("{}m", secs / 60)
        } else if secs < 86400 {
            format!("{}h", secs / 3600)
        } else {
            format!("{}d", secs / 86400)
        }
    } else {
        "recent".to_string()
    }
}

fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn economy_cache_path() -> PathBuf {
    config_dir().join("economy_cache.json")
}

fn stat_index_cache_path() -> PathBuf {
    config_dir().join("trade2_stats.json")
}

fn static_icons_cache_path() -> PathBuf {
    config_dir().join("trade2_static_icons.json")
}

fn item_catalog_cache_path() -> PathBuf {
    config_dir().join("trade2_items.json")
}

pub fn load_cached_economy_snapshot() -> Option<EconomyDatabase> {
    load_economy_cache()
}

/// True when `item` is an unidentified non-currency / non-stackable item (e.g. unid Rare, Magic,
/// Unique, Waystone, Jewel, Flask, Charm). Unidentified items hide their rolled modifiers and
/// unique identity, so they must NEVER show a price badge or auto-run modifier/unique pricing.
pub fn is_unidentified_non_currency_item(item: &ParsedPoe2Item) -> bool {
    (!item.identified || has_unidentified_marker(&item.name))
        && item.category != ItemCategory::Currency
}

fn has_unidentified_marker(text: &str) -> bool {
    let low = text.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    if crate::ocr::detect_unidentified(&low) || low.contains("unidentified") {
        return true;
    }
    // PoE2 unidentified tiered gear drops carry `(Tier 1..5)` in their tooltip label
    // (e.g. `"Ornate Plate (Tier 4)"`), whereas `"Waystone (Tier 15)"` is an official Waystone base name.
    low.contains("(tier ") && !low.contains("waystone (tier ")
}

fn is_gold_item_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.eq_ignore_ascii_case("gold") {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    if let Some(prefix) = low.strip_suffix(" gold") {
        let digits_only = prefix
            .trim()
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c == '.');
        if digits_only && !prefix.trim().is_empty() {
            return true;
        }
    }
    false
}

/// Heuristic + static-catalog check rejecting plain wearable equipment base names
/// (e.g. `"Heavy Belt"`, `"Linen Belt"`, `"Ornate Plate"`, `"Stellar Amulet"`) so a plain normal
/// or unidentified base can never inherit a Unique item's price.
fn is_plain_equipment_or_waystone_base_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return true;
    }
    if let Some(st) = crate::wiki_data::lookup_static_entry(trimmed) {
        if st.category == crate::wiki_data::WikiCategory::ItemBase {
            return true;
        }
        if matches!(
            st.category,
            crate::wiki_data::WikiCategory::Unique
                | crate::wiki_data::WikiCategory::Socketable
                | crate::wiki_data::WikiCategory::Crafting
        ) && st.tradeable
        {
            return false;
        }
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("waystone")
        || low.ends_with(" (normal)")
        || low.ends_with(" (magic)")
        || low.ends_with(" (rare)")
        || low.ends_with(" (unique)")
        || (low.starts_with("superior ") && low.contains('('))
    {
        return true;
    }
    const PLAIN_BASE_EXACT: &[&str] = &[
        "linen belt",
        "heavy belt",
        "utility belt",
        "raw hide belt",
        "rawhide belt",
        "plate belt",
        "ornate belt",
        "fine belt",
        "long belt",
        "wide belt",
        "double belt",
        "mail belt",
        "stellar amulet",
        "solar amulet",
        "lunar amulet",
        "amber amulet",
        "jade amulet",
        "lapis amulet",
        "gold amulet",
        "crimson amulet",
        "azure amulet",
        "bloodstone amulet",
        "sapphire ring",
        "ruby ring",
        "topaz ring",
        "amethyst ring",
        "prismatic ring",
        "emerald ring",
        "pearl ring",
        "gold ring",
        "iron ring",
        "lazuli ring",
        "unset ring",
        "breach ring",
        "ornate plate",
        "heroic armour",
        "chain mail",
        "full plate",
        "iron greaves",
        "broad sword",
        "rustic broadsword",
        "iron greatsword",
        "expert greatsword",
        "dualstring bow",
        "sombre gloves",
    ];
    PLAIN_BASE_EXACT.contains(&low.as_str())
}

/// True when a parsed in-game item is an **identified, fixed-identity tradeable** whose market
/// value comes directly from the league economy snapshot (Currencies, Omens, Runes, Soul Cores,
/// Distilled/Liquid Emotions, Essences, Catalysts, Fragments, Splinters, Tablets, Trial Coins,
/// Uncut Gems, and **Identified** Uniques — NEVER unidentified items, quests, gold, plain normal
/// gear bases, or random Magic/Rare gear).
pub fn is_fixed_identity_tradeable_parsed(item: &ParsedPoe2Item) -> bool {
    // HARD SMART RULE 1: Unidentified items NEVER get a price.
    if !item.identified || has_unidentified_marker(&item.name) {
        return false;
    }
    // HARD SMART RULE 2: Untradeable / Quest / Gold items NEVER get a price.
    if item.category == ItemCategory::QuestItem
        || item.rarity.eq_ignore_ascii_case("Quest")
        || item.slot.eq_ignore_ascii_case("Quest Item")
        || item.item_class.as_deref().is_some_and(|c| {
            c.eq_ignore_ascii_case("Quest Items")
                || c.eq_ignore_ascii_case("Instance Local Items")
        })
    {
        return false;
    }
    let primary_name = item.name.split(" — ").next().unwrap_or(&item.name).trim();
    if primary_name.is_empty()
        || is_gold_item_name(primary_name)
        || item.base_type.as_deref().is_some_and(is_gold_item_name)
    {
        return false;
    }
    // HARD SMART RULE 3: Random Magic/Rare gear NEVER gets a static economy base price.
    if item.rarity.eq_ignore_ascii_case("Magic") || item.rarity.eq_ignore_ascii_case("Rare") {
        return false;
    }
    // Identified Uniques have fixed unique identity (as long as primary name isn't just an unid base).
    if item.rarity.eq_ignore_ascii_case("Unique") {
        return !is_plain_equipment_or_waystone_base_name(primary_name);
    }
    if item.category == ItemCategory::Currency {
        return true;
    }
    let low_name = primary_name.to_ascii_lowercase();
    let low_class = item
        .item_class
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    low_name.starts_with("uncut ")
        || low_name.contains("tablet")
        || low_name.contains("soul core")
        || low_name.contains("rune")
        || low_name.starts_with("omen of ")
        || low_name.contains("essence of ")
        || low_name.contains("distilled ")
        || low_name.contains("liquid ")
        || low_name.contains("catalyst")
        || low_name.contains("splinter")
        || low_name.contains("breachstone")
        || low_name.contains("simulacrum")
        || low_name.contains("djinn barya")
        || low_name.contains("inscribed ultimatum")
        || low_class.contains("currency")
        || low_class == "omen"
        || low_class == "augment"
        || low_class == "tablet"
        || low_class == "coin"
        || low_class == "map fragments"
        || low_class == "pinnacle keys"
        || low_class == "vault keys"
        || low_class == "incubators"
        || low_class == "talismans"
}

/// Smart inline price helper for a `ParsedPoe2Item`:
/// - **Rule 1:** If `!item.identified` (or carries an `Unidentified` / `(Tier N)` marker), ALWAYS returns `None`.
/// - **Rule 2:** Quest items, Gold, and untradeable entries ALWAYS return `None`.
/// - **Rule 3:** Identified Magic/Rare/Normal gear ONLY returns a price when an evaluated live
///   `PriceEstimate` exists (`est.range_label` or `est.median_label`); identified fixed-identity
///   tradeables (Currencies, Omens, Runes, Soul Cores, Emotions, Essences, Fragments, Tablets,
///   Trial Coins, Uncut Gems, and Identified Uniques) return `economy` formatted price when no
///   live `PriceEstimate` overrides it.
pub fn smart_inline_price_for_parsed_item(
    item: &ParsedPoe2Item,
    estimate: Option<&PriceEstimate>,
    economy: Option<&EconomyDatabase>,
    core_currency: &str,
) -> Option<String> {
    if !item.identified || has_unidentified_marker(&item.name) {
        return None;
    }
    if item.category == ItemCategory::QuestItem
        || item.rarity.eq_ignore_ascii_case("Quest")
        || item.slot.eq_ignore_ascii_case("Quest Item")
        || item.item_class.as_deref().is_some_and(|c| {
            c.eq_ignore_ascii_case("Quest Items")
                || c.eq_ignore_ascii_case("Instance Local Items")
        })
    {
        return None;
    }
    let primary_name = item.name.split(" — ").next().unwrap_or(&item.name).trim();
    if primary_name.is_empty()
        || is_gold_item_name(primary_name)
        || item.base_type.as_deref().is_some_and(is_gold_item_name)
    {
        return None;
    }

    if let Some(est) = estimate {
        let lbl = if !est.range_label.trim().is_empty() {
            est.range_label.trim()
        } else {
            est.median_label.trim()
        };
        if !lbl.is_empty() {
            return Some(lbl.to_string());
        }
    }

    if !is_fixed_identity_tradeable_parsed(item) {
        return None;
    }

    let db = economy?;
    let allow_uniques = item.rarity.eq_ignore_ascii_case("Unique");
    if let Some(eco) = db.find_fixed_identity(primary_name, item.base_type.as_deref(), allow_uniques)
    {
        return Some(db.format_price(eco.primary_value_div, core_currency));
    }
    if primary_name.eq_ignore_ascii_case("Exalted Orb")
        && core_currency.eq_ignore_ascii_case("exalted")
    {
        return Some("1 ex".to_string());
    }
    if primary_name.eq_ignore_ascii_case("Divine Orb") {
        return Some(db.format_price(1.0, core_currency));
    }
    None
}

/// Smart inline price helper by item / entry name (used across Database rows, Loot Filter
/// ground preview & Quick-Pin, and Market search history):
/// - Rejects unidentified / tiered / rarity-tagged labels (`Unidentified`, `(Tier 4)`, `(Normal)`, `(Unique)`),
///   Gold, plain normal equipment bases (`Ornate Plate`, `Stellar Amulet`, `Heavy Belt`, `Linen Belt`),
///   and non-buyable / world entries (Quests, Bosses, Zones, Mechanics, Ascendancies, Keystones).
/// - Returns `Some(formatted_price)` ONLY for eligible fixed-identity tradeables matched in `economy`.
pub fn smart_inline_price_for_name(
    name: &str,
    economy: Option<&EconomyDatabase>,
    core_currency: &str,
) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || has_unidentified_marker(trimmed) || is_gold_item_name(trimmed) {
        return None;
    }
    let primary = trimmed.split(" — ").next().unwrap_or(trimmed).trim();
    let variant = trimmed.split(" — ").nth(1).map(str::trim);
    if primary.is_empty()
        || has_unidentified_marker(primary)
        || is_gold_item_name(primary)
        || is_plain_equipment_or_waystone_base_name(primary)
    {
        return None;
    }

    // Strip optional gem-level suffix like `"Uncut Skill Gem (Lv 19)"` for lookup only when uncut gem.
    let clean_lookup = if primary.to_ascii_lowercase().starts_with("uncut ") {
        primary
            .split(" (")
            .next()
            .unwrap_or(primary)
            .trim()
    } else if primary.contains(" (") {
        // Reject labels with parenthetical qualifiers like `"Superior Iron Greaves (2S)"` or `"Bramble Bond (Rare)"`.
        return None;
    } else {
        primary
    };

    if let Some(st) = crate::wiki_data::lookup_static_entry(clean_lookup) {
        if !st.tradeable
            || matches!(
                st.category,
                crate::wiki_data::WikiCategory::Quest
                    | crate::wiki_data::WikiCategory::Boss
                    | crate::wiki_data::WikiCategory::Mechanic
                    | crate::wiki_data::WikiCategory::Keystone
                    | crate::wiki_data::WikiCategory::Ascendancy
                    | crate::wiki_data::WikiCategory::ItemBase
            )
        {
            return None;
        }
    }

    let db = economy?;
    if let Some(eco) = db.find_fixed_identity(clean_lookup, variant, true) {
        return Some(db.format_price(eco.primary_value_div, core_currency));
    }
    if clean_lookup.eq_ignore_ascii_case("Exalted Orb")
        && core_currency.eq_ignore_ascii_case("exalted")
    {
        return Some("1 ex".to_string());
    }
    if clean_lookup.eq_ignore_ascii_case("Divine Orb") {
        return Some(db.format_price(1.0, core_currency));
    }
    None
}

fn load_economy_cache() -> Option<EconomyDatabase> {
    let raw = fs::read_to_string(economy_cache_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_economy_cache(db: &EconomyDatabase) -> Result<()> {
    ensure_dirs()?;
    fs::write(economy_cache_path(), serde_json::to_string(db)?)?;
    Ok(())
}

fn load_stat_index_cache() -> Option<HashMap<String, String>> {
    let path = stat_index_cache_path();
    // Expire on-disk Trade2 stat index after 7 days so league patch stat additions/renames
    // never leave users stuck on a stale stat catalog.
    if let Ok(meta) = fs::metadata(&path) {
        if let Ok(modified) = meta.modified() {
            if let Ok(age) = SystemTime::now().duration_since(modified) {
                if age > Duration::from_secs(7 * 86_400) {
                    return None;
                }
            }
        }
    }
    let raw = fs::read_to_string(path).ok()?;
    let map: HashMap<String, String> = serde_json::from_str(&raw).ok()?;
    // Verify critical PoE2 local/regen entries exist; otherwise trigger a clean refresh.
    if map.len() < 100
        || !map.contains_key("explicit:#% increased armour (local)")
        || !map.contains_key("explicit:# to armour (local)")
        || !map.contains_key("explicit:# life regeneration per second")
    {
        return None;
    }
    Some(map)
}

fn save_stat_index_cache(map: &HashMap<String, String>) -> Result<()> {
    ensure_dirs()?;
    fs::write(stat_index_cache_path(), serde_json::to_string(map)?)?;
    Ok(())
}

fn load_static_icons_cache() -> Option<StaticIconCache> {
    let raw = fs::read_to_string(static_icons_cache_path()).ok()?;
    let parsed: StaticIconCache = serde_json::from_str(&raw).ok()?;
    if !parsed.icons.is_empty() && now_epoch_s().saturating_sub(parsed.fetched_epoch_s) < 7 * 86_400
    {
        Some(parsed)
    } else {
        None
    }
}

fn save_static_icons_cache(cache: &StaticIconCache) -> Result<()> {
    ensure_dirs()?;
    fs::write(static_icons_cache_path(), serde_json::to_string(cache)?)?;
    Ok(())
}

fn load_item_catalog_cache() -> Option<ItemCatalog> {
    let raw = fs::read_to_string(item_catalog_cache_path()).ok()?;
    let mut cat: ItemCatalog = serde_json::from_str(&raw).ok()?;
    if cat.is_fresh() && !cat.uniques_by_base_lower.is_empty() {
        cat.rebuild_index();
        Some(cat)
    } else {
        None
    }
}

fn save_item_catalog_cache(cat: &ItemCatalog) -> Result<()> {
    ensure_dirs()?;
    fs::write(item_catalog_cache_path(), serde_json::to_string(cat)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_poe2_item;

    #[test]
    fn maps_ssf_league_and_builds_trade2_query() {
        assert_eq!(
            map_ssf_to_trade_league("HC SSF Conquerors of Wraeclast"),
            "HC Conquerors of Wraeclast"
        );
        let clip = "\
Item Class: Belts
Rarity: Rare
Bramble Bond
Linen Belt
--------
Charm Slots: 1
--------
Item Level: 60
--------
+80 to Maximum Life
+35% to Fire Resistance";
        let item = parse_poe2_item(clip, None);
        let mut idx = HashMap::new();
        idx.insert(
            "pseudo:+# total maximum life".to_string(),
            "pseudo.pseudo_total_life".to_string(),
        );
        idx.insert(
            "pseudo:+#% total to fire resistance".to_string(),
            "pseudo.pseudo_total_fire_resistance".to_string(),
        );
        let state = PriceCheckState::build(
            clip.to_string(),
            item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &idx,
        );
        let q = build_trade2_query_json(&state);
        assert_eq!(
            q.pointer("/query/status/option").and_then(|v| v.as_str()),
            Some("available")
        );
        assert_eq!(
            q.pointer("/query/filters/type_filters/filters/category/option")
                .and_then(|v| v.as_str()),
            Some("accessory.belt")
        );
        let stats = q
            .pointer("/query/stats/0/filters")
            .and_then(|v| v.as_array())
            .unwrap();
        assert_eq!(stats.len(), 2);

        // Market Search must also default to PoE2's `"available"` (Instant Buyout + Online)
        // so Merchant's Tab listings like Pragmatism return the full market instead of 2 legacy hits.
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
        );
        mq.name_query = "Pragmatism".to_string();
        let mjson = build_market_search_json(&mq, &idx);
        assert_eq!(
            mjson.pointer("/query/status/option").and_then(|v| v.as_str()),
            Some("available")
        );
        assert_eq!(
            mjson.pointer("/query/term").and_then(|v| v.as_str()),
            Some("Pragmatism")
        );
    }

    #[test]
    fn economy_fuzzy_search_and_price_formatting() {
        let db = EconomyDatabase {
            league: "Conquerors of Wraeclast".to_string(),
            fetched_epoch_s: now_epoch_s(),
            divine_to_exalted: 300.0,
            divine_to_chaos: 25.0,
            items: vec![
                EconomyItem {
                    name: "Exalted Orb".to_string(),
                    category: "Currency".to_string(),
                    variant: None,
                    primary_value_div: 0.00333,
                    volume_div: 15000.0,
                    max_volume_currency: "divine".to_string(),
                    max_volume_rate: 300.0,
                    sparkline_change: -12.5,
                    sparkline: vec![0.0, -5.0, -12.5],
                },
                EconomyItem {
                    name: "Headhunter".to_string(),
                    category: "UniqueAccessories".to_string(),
                    variant: None,
                    primary_value_div: 65.0,
                    volume_div: 900.0,
                    max_volume_currency: "divine".to_string(),
                    max_volume_rate: 65.0,
                    sparkline_change: 8.2,
                    sparkline: vec![0.0, 4.0, 8.2],
                },
            ],
        };
        assert_eq!(db.format_price(65.0, "exalted"), "65.00 div");
        assert_eq!(db.format_price(0.10, "exalted"), "30 ex");
        assert_eq!(db.format_price(0.10, "chaos"), "2.5 chaos");
        let hits = db.fuzzy_search("head", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Headhunter");

        // Anti-price-fixer outlier rejection test: 1 fake 5ex listing + 6 real 95-115ex listings!
        let make_l = |ex: f64| TradeListing {
            id: "x".to_string(),
            price_amount: ex,
            price_currency: "ex".to_string(),
            price_div: listing_to_divines(ex, "ex", 300.0, 25.0),
            seller_ign: "Seller".to_string(),
            seller_account: "Seller#1234".to_string(),
            indexed_ago: "2m".to_string(),
            indexed_epoch_s: None,
            online: true,
            afk: false,
            instant_buyout: false,
            gold_fee: None,
            item_name: "Test Item".to_string(),
            base_type: "Linen Belt".to_string(),
            rarity: "Rare".to_string(),
            item_level: 75,
            req_level: Some(40),
            quality: None,
            sockets: None,
            corrupted: false,
            fractured: false,
            identified: true,
            dps: None,
            pdps: None,
            edps: None,
            armour: None,
            evasion: None,
            energy_shield: None,
            properties: Vec::new(),
            enchant_mods: Vec::new(),
            rune_mods: Vec::new(),
            implicit_mods: Vec::new(),
            fractured_mods: Vec::new(),
            explicit_mods: Vec::new(),
            whisper: None,
            hideout_token: None,
            icon_url: None,
            stat_values: HashMap::new(),
        };
        let listings = vec![
            make_l(5.0),
            make_l(95.0),
            make_l(100.0),
            make_l(100.0),
            make_l(105.0),
            make_l(110.0),
            make_l(115.0),
        ];
        let est = compute_price_estimate(&listings, "exalted", 300.0, 25.0).unwrap();
        assert!(est.price_fixer_suspected);
        assert_eq!(est.confidence, "HIGH");
        assert_eq!(est.median_label, "100 ex");
        assert_eq!(est.histogram.len(), 6);

        // Real-world PoE2 price-fixer scenario: 3 fake in-person 1-3 ex whisper-bait listings
        // + 4 real Instant Buyout 5 div listings -> must estimate 5.00 div & flag price fixer!
        let make_seller = |acct: &str, amt: f64, cur: &str, buyout: bool| {
            let mut l = make_l(amt);
            l.seller_account = acct.to_string();
            l.seller_ign = acct.to_string();
            l.price_amount = amt;
            l.price_currency = cur.to_string();
            l.price_div = listing_to_divines(amt, cur, 300.0, 25.0);
            l.instant_buyout = buyout;
            l
        };
        let bait_plus_buyout = vec![
            make_seller("FixerA#1", 1.0, "ex", false),
            make_seller("FixerA#1", 1.0, "ex", false),
            make_seller("FixerB#2", 2.0, "ex", false),
            make_seller("FixerC#3", 3.0, "ex", false),
            make_seller("Real1#10", 5.0, "div", true),
            make_seller("Real2#20", 5.0, "div", true),
            make_seller("Real3#30", 5.2, "div", true),
            make_seller("Real4#40", 5.5, "div", true),
        ];
        let est2 = compute_price_estimate(&bait_plus_buyout, "exalted", 300.0, 25.0).unwrap();
        assert!(est2.price_fixer_suspected);
        assert!(est2.median_div >= 4.9, "median_div={}", est2.median_div);
        assert!(est2.median_label.contains("div"), "label={}", est2.median_label);
    }

    #[test]
    fn cleans_poe2_mod_markup_and_parses_rich_trade2_listing_with_tiers() {
        assert_eq!(
            clean_poe2_mod_markup("+11% to [CriticalDamageBonus|Critical Damage Bonus]"),
            "+11% to Critical Damage Bonus"
        );
        assert_eq!(
            clean_poe2_mod_markup("10% increased [Attack] Speed"),
            "10% increased Attack Speed"
        );

        let sample = json!({
            "id": "abc123",
            "listing": {
                "method": "psapi",
                "fee": 14200,
                "hideout_token": "jwt_hideout_demo_token_xyz",
                "indexed": "2026-12-21T03:00:00Z",
                "price": { "amount": 45, "currency": "exalted" },
                "account": { "name": "ForgeMaster#9911", "lastCharacterName": "ForgeLord", "online": {} },
                "whisper": "@ForgeLord Hi, I would like to buy your Grim Edge listed for 45 exalted"
            },
            "item": {
                "name": "Grim Edge",
                "typeLine": "Expert Greatsword",
                "rarity": "Rare",
                "ilvl": 72,
                "identified": true,
                "fractured": true,
                "requirements": [{ "name": "Level", "values": [["58", 0]] }],
                "properties": [
                    { "name": "[Sword|Two Hand Sword]", "values": [] },
                    { "name": "[Physical] Damage", "values": [["180-310", 1]] },
                    { "name": "Quality", "values": [["+20%", 1]] }
                ],
                "extended": { "dps": 412.5, "pdps": 355.0, "edps": 57.5 },
                "explicitMods": [
                    {
                        "description": "18% increased [Attack] Speed",
                        "domain": "fractured",
                        "flags": { "fractured": true },
                        "mods": [{ "tier": "S1" }]
                    },
                    {
                        "description": "+95 to maximum [Life]",
                        "domain": "explicit",
                        "mods": [{ "tier": "P2" }]
                    }
                ]
            }
        });

        let l = parse_trade2_fetch_entry(&sample, 300.0, 25.0).expect("must parse listing");
        assert_eq!(l.seller_ign, "ForgeLord");
        assert!(l.instant_buyout);
        assert_eq!(l.gold_fee, Some(14200));
        assert_eq!(l.hideout_token.as_deref(), Some("jwt_hideout_demo_token_xyz"));
        assert_eq!(l.req_level, Some(58));
        assert_eq!(l.quality, Some(20));
        assert_eq!(l.dps, Some(412.5));
        assert_eq!(l.fractured_mods.len(), 1);
        assert_eq!(l.fractured_mods[0].text, "18% increased Attack Speed");
        assert_eq!(l.fractured_mods[0].tier.as_deref(), Some("S1"));
        assert_eq!(l.explicit_mods.len(), 1);
        assert_eq!(l.explicit_mods[0].text, "+95 to maximum Life");
        assert_eq!(l.explicit_mods[0].tier.as_deref(), Some("P2"));
        assert!(l.whisper.is_some());

        let parsed = l.to_parsed_item();
        assert_eq!(parsed.slot, "Weapon");
        assert_eq!(parsed.stats.get(&StatId::MaxLife).copied(), Some(95.0));

        // Verify browser-free MarketSearchQuery JSON generation
        let mut idx = HashMap::new();
        idx.insert(
            "pseudo:+# total maximum life".to_string(),
            "pseudo.pseudo_total_life".to_string(),
        );
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            Some(42),
        );
        mq.category = MarketCategory::Boots;
        mq.max_price = Some((50.0, "exalted".to_string()));
        mq.use_my_level = true;
        mq.stats[0].enabled = true;
        let body = build_market_search_json(&mq, &idx);
        assert_eq!(
            body.pointer("/query/filters/type_filters/filters/category/option")
                .and_then(|v| v.as_str()),
            Some("armour.boots")
        );
        assert_eq!(
            body.pointer("/query/filters/req_filters/filters/lvl/max")
                .and_then(|v| v.as_u64()),
            Some(42)
        );
        assert_eq!(
            body.pointer("/query/filters/trade_filters/filters/price/max")
                .and_then(|v| v.as_f64()),
            Some(50.0)
        );
    }

    #[test]
    fn extracts_all_item_mods_including_stun_threshold_and_local_armour() {
        let clip = "\
Item Class: Body Armours
Rarity: Rare
Apocalypse Jack
Chain Mail
--------
Armour: 29 (augmented)
Evasion Rating: 18 (augmented)
--------
Item Level: 4
--------
+11 to maximum Life
15% increased Armour and Evasion
+8 to Stun Threshold
+10% to Fire Resistance
+9% to Cold Resistance";
        let item = parse_poe2_item(clip, None);
        let mut idx = HashMap::new();
        idx.insert("pseudo:+# total maximum life".into(), "pseudo.pseudo_total_life".into());
        idx.insert("pseudo:+#% total to fire resistance".into(), "pseudo.pseudo_total_fire_resistance".into());
        idx.insert("pseudo:+#% total to cold resistance".into(), "pseudo.pseudo_total_cold_resistance".into());
        idx.insert("explicit:# to stun threshold".into(), "explicit.stat_915769802".into());
        idx.insert("explicit:#% increased armour and evasion".into(), "explicit.stat_2451402625".into());
        idx.insert("explicit:# to maximum life".into(), "explicit.stat_3299347043".into());
        idx.insert("explicit:#% to fire resistance".into(), "explicit.stat_3372524247".into());
        idx.insert("explicit:#% to cold resistance".into(), "explicit.stat_4220027924".into());

        let pc = PriceCheckState::build(
            clip.to_string(),
            item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &idx,
        );
        // Must include ALL 5 mods from Apocalypse Jack with ZERO duplicates!
        assert_eq!(pc.stat_filters.len(), 5, "filters={:?}", pc.stat_filters);
        assert!(pc
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_915769802")
                && f.rolled_value == 8.0));
        assert!(pc
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_2451402625")
                && f.rolled_value == 15.0));

        // Verify PoE2 Market-style 4,053-stat fuzzy search + full query builder!
        let hits = search_stat_index(&idx, "stun threshold", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "explicit.stat_915769802");

        let mut mq = MarketSearchQuery::default_for("Conquerors of Wraeclast".into(), "exalted".into(), Some(35));
        mq.category = MarketCategory::BodyArmour;
        mq.min_armour = Some(200);
        mq.min_sockets = Some(2);
        mq.min_ilvl = Some(30);
        mq.sort = MarketSort::Newest;
        mq.custom_stats.push(MarketStatEntry {
            trade_stat_id: "explicit.stat_915769802".into(),
            group: "EXPLICIT".into(),
            label: "# to Stun Threshold".into(),
            min_value: Some(8.0),
            max_value: Some(25.0),
            enabled: true,
        });
        let body = build_market_search_json(&mq, &idx);
        assert_eq!(body.pointer("/query/filters/equipment_filters/filters/ar/min").and_then(|v| v.as_u64()), Some(200));
        assert_eq!(body.pointer("/query/filters/equipment_filters/filters/rune_sockets/min").and_then(|v| v.as_u64()), Some(2));
        assert_eq!(body.pointer("/query/filters/type_filters/filters/ilvl/min").and_then(|v| v.as_u64()), Some(30));
        assert_eq!(body.pointer("/query/stats/0/filters/0/id").and_then(|v| v.as_str()), Some("explicit.stat_915769802"));
        assert_eq!(body.pointer("/sort/indexed").and_then(|v| v.as_str()), Some("desc"));
    }

    #[test]
    fn pick_best_icon_url_refuses_mismatched_base_types() {
        let clip = "Item Class: Body Armours
Rarity: Rare
Apocalypse Jack
Chain Mail
--------
Armour: 29
Item Level: 4";
        let item = parse_poe2_item(clip, None);
        let mk_listing = |base: &str, url: &str| TradeListing {
            id: "id".into(),
            price_amount: 1.0,
            price_currency: "exalted".into(),
            price_div: 0.01,
            seller_ign: "Seller".into(),
            seller_account: "Acc".into(),
            indexed_ago: "1m".into(),
            indexed_epoch_s: None,
            online: true,
            afk: false,
            instant_buyout: false,
            gold_fee: None,
            item_name: "Other Chest".into(),
            base_type: base.into(),
            rarity: "Rare".into(),
            item_level: 10,
            req_level: None,
            quality: None,
            sockets: None,
            corrupted: false,
            fractured: false,
            identified: true,
            armour: None,
            evasion: None,
            energy_shield: None,
            dps: None,
            pdps: None,
            edps: None,
            properties: vec![],
            implicit_mods: vec![],
            explicit_mods: vec![],
            enchant_mods: vec![],
            rune_mods: vec![],
            fractured_mods: vec![],
            whisper: None,
            hideout_token: None,
            icon_url: Some(url.into()),
            stat_values: HashMap::new(),
        };

        // Category results contain ONLY wrong bases -> MUST return None (never show wrong art!)
        let wrong_res = TradeSearchResult {
            query_id: "q1".into(),
            league: "Standard".into(),
            trade_url: String::new(),
            total_matches: 2,
            all_result_ids: vec![],
            fetched_count: 2,
            listings: vec![
                mk_listing("Linen Coat", "https://web.poecdn.com/linen_coat.png"),
                mk_listing("Waxed Jacket", "https://web.poecdn.com/waxed_jacket.png"),
            ],
            estimate: None,
            cached: false,
            elapsed_ms: 10,
            status_note: None,
        };
        assert_eq!(pick_best_icon_url(&item, &wrong_res), None);

        // Once exact Chain Mail listing exists, MUST match exact URL & hash each listing uniquely!
        let mut right_res = wrong_res.clone();
        right_res.listings.push(mk_listing(
            "Superior Chain Mail",
            "https://web.poecdn.com/chain_mail.png",
        ));
        assert_eq!(
            pick_best_icon_url(&item, &right_res).as_deref(),
            Some("https://web.poecdn.com/chain_mail.png")
        );
        assert_ne!(
            listing_icon_cache_key(&right_res.listings[0]),
            listing_icon_cache_key(&right_res.listings[2])
        );
    }

    #[test]
    fn resolves_all_caps_ocr_and_magic_base_names_via_catalog() {
        let mut cat = ItemCatalog {
            fetched_epoch_s: now_epoch_s(),
            ..ItemCatalog::default()
        };
        for base in [
            "Rusted Greathelm",
            "Hardwood Targe",
            "Rough Greaves",
            "Torn Gloves",
            "Chain Mail",
        ] {
            cat.bases_lower
                .insert(base.to_ascii_lowercase(), base.to_string());
        }
        cat.rebuild_index();

        assert_eq!(cat.resolve_base("RUSTED GREATHELM").as_deref(), Some("Rusted Greathelm"));
        assert_eq!(cat.resolve_base("HARDWOOD TARGE — TARGE").as_deref(), Some("Hardwood Targe"));
        assert_eq!(cat.resolve_base("NG ROUGH GREAVES").as_deref(), Some("Rough Greaves"));
        assert_eq!(
            cat.resolve_base("Hale Torn Gloves of Success").as_deref(),
            Some("Torn Gloves")
        );
        assert_eq!(cat.resolve_base("SUPERIOR CHAIN MAIL").as_deref(), Some("Chain Mail"));

        assert!(is_trusted_icon_url("https://web.poecdn.com/gen/image/abc.png"));
        assert!(is_trusted_icon_url("https://cdn.poecdn.com/gen/image/abc.png"));
        assert!(is_trusted_icon_url("https://www.poe2wiki.net/images/c/cd/Test.png"));
        assert!(is_trusted_icon_url("https://www.poe2wiki.net/wiki/Special:FilePath/Test.png"));
        assert!(!is_trusted_icon_url("https://evil.example/icon.png"));
    }

    #[test]
    fn parses_ggg_rate_limits_and_formats_friendly_errors() {
        // Proactive pacing right before hitting GGG's 5-per-10s bucket
        let (w1, p1) = compute_ggg_rate_limit_wait(
            Some("5:10:60,15:60:300"),
            Some("4:10:0,4:60:0"),
            None,
        );
        assert!(w1 >= Duration::from_millis(1500) && w1 <= Duration::from_secs(4));
        assert!(p1.is_none());

        // Active penalty or Retry-After header respected cleanly (including long multi-minute bans!)
        let (w2, p2) = compute_ggg_rate_limit_wait(
            Some("5:10:60"),
            Some("5:10:42"),
            Some("45"),
        );
        assert_eq!(w2, Duration::from_secs(45));
        assert_eq!(p2, Some(45));

        let (w3, p3) = compute_ggg_rate_limit_wait(None, None, Some("460"));
        assert_eq!(w3, Duration::from_secs(460));
        assert_eq!(p3, Some(460));

        // Sliding-window bucket enforces 1-request safety headroom before hitting GGG's window cap.
        let mut bucket = TradeRateBucket::new(Duration::from_millis(100), vec![(5, 10)]);
        let t0 = Instant::now();
        for _ in 0..4 {
            bucket.record_hit(t0);
        }
        assert!(bucket.required_wait(t0 + Duration::from_millis(500)) >= Duration::from_secs(9));

        // Friendly errors NEVER leak raw JSON or Windows Winsock error codes!
        let e429 = format_friendly_trade_error(Some(429), Some(18), "{\"error\":{\"code\":3}}");
        assert!(e429.contains("rate limit") && e429.contains("18s"));
        assert!(!e429.contains("code\":3"));

        let e429_long = format_friendly_trade_error(Some(429), Some(460), "");
        assert!(e429_long.contains("7m 40s") && e429_long.contains("retrying early"));

        let e10060 = format_friendly_trade_error(
            None,
            None,
            "Network Error: A connection attempt failed... (os error 10060)",
        );
        assert!(e10060.contains("timed out") && e10060.contains("Retry"));
        assert!(!e10060.contains("10060"));
    }

    #[test]
    fn market_query_handoff_from_price_check_preserves_item_and_filters() {
        let mut stat_index = HashMap::new();
        stat_index.insert(
            "pseudo:+# total maximum life".to_string(),
            "pseudo.pseudo_total_life".to_string(),
        );
        stat_index.insert(
            "pseudo:+#% total to cold resistance".to_string(),
            "pseudo.pseudo_total_cold_resistance".to_string(),
        );

        // 1) Rare armour with active stat filters + iLvl -> searches Body Armour (Non-Unique) with stats, NOT random Rare name
        let raw_rare = "Item Class: Body Armours\nRarity: Rare\nHavoc Curtain\nWyrmscale Coat\n--------\nItem Level: 82\n--------\n+120 to maximum Life\n+33% to Cold Resistance";
        let rare_item = parse_poe2_item(raw_rare, None);
        let mut pc_rare = PriceCheckState::build(
            raw_rare.to_string(),
            rare_item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &stat_index,
        );
        pc_rare.filter_ilvl = true;
        pc_rare.status = MarketStatusFilter::Online;

        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            Some(80),
        );
        let q_rare = mq.apply_from_price_check(&pc_rare, &stat_index);
        assert!(q_rare.is_empty(), "Rare stat search should not put random rare name in search bar");
        assert_eq!(mq.category, MarketCategory::BodyArmour);
        assert_eq!(mq.rarity, MarketRarityFilter::NonUnique);
        assert_eq!(mq.min_ilvl, Some(82));
        assert_eq!(mq.status, MarketStatusFilter::Online);
        assert_eq!(mq.custom_stats.len(), 2);
        assert!(mq.custom_stats.iter().all(|s| s.enabled && s.min_value.is_some()));

        // 2) Base-only preset -> puts canonical base type in Market search bar
        pc_rare.apply_preset(FilterPreset::BaseOnly);
        let q_base = mq.apply_from_price_check(&pc_rare, &stat_index);
        assert_eq!(q_base, "Wyrmscale Coat");
        assert_eq!(mq.category, MarketCategory::BodyArmour);
        assert_eq!(mq.rarity, MarketRarityFilter::Any);
        assert!(mq.custom_stats.is_empty());

        // 3) Unique item -> searches exact Unique name + Unique rarity
        let raw_unique = "Item Class: Body Armours\nRarity: Unique\nPragmatism\nMaji Platemail\n--------\nItem Level: 75\n--------\n+17% to Chaos Resistance";
        let unique_item = parse_poe2_item(raw_unique, None);
        let pc_unique = PriceCheckState::build(
            raw_unique.to_string(),
            unique_item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &stat_index,
        );
        let q_unique = mq.apply_from_price_check(&pc_unique, &stat_index);
        assert_eq!(q_unique, "Pragmatism");
        assert_eq!(mq.rarity, MarketRarityFilter::Unique);
        assert_eq!(mq.category, MarketCategory::Any);

        // 4) Non-shield offhand (Focus) -> never misclassified as Shield
        let mut focus_item = parse_poe2_item(
            "Item Class: Foci\nRarity: Rare\nMind Ward\nSiphoning Focus\n--------\nItem Level: 80",
            None,
        );
        focus_item.slot = "Shield / Offhand".to_string();
        focus_item.base_type = Some("Siphoning Focus".to_string());
        let pc_focus = PriceCheckState::build(
            String::new(),
            focus_item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &stat_index,
        );
        let q_focus = mq.apply_from_price_check(&pc_focus, &stat_index);
        assert_eq!(q_focus, "Siphoning Focus");
        assert_eq!(mq.category, MarketCategory::Any);
    }

    #[test]
    fn unique_price_check_auto_enables_primary_rolls_uncorrupted_and_collapse() {
        let raw = "\
Item Class: Belts
Rarity: Unique
Ingenuity
Utility Belt
--------
Charm Slots: 2 (augmented)
--------
Item Level: 81
--------
20% of Flask Recovery applied Instantly (implicit)
--------
12% reduced Charm Charges gained
8% increased Charm Charges used
30% increased bonuses gained from left Equipped Ring
30% increased bonuses gained from right Equipped Ring";
        let item = parse_poe2_item(raw, None);
        let mut idx = HashMap::new();
        idx.insert(
            "implicit:#% of flask recovery applied instantly".to_string(),
            "implicit.stat_462041840".to_string(),
        );
        idx.insert(
            "implicit:has # charm slot".to_string(),
            "implicit.stat_1416292992".to_string(),
        );
        idx.insert(
            "explicit:#% increased charm charges gained".to_string(),
            "explicit.stat_3585532255".to_string(),
        );
        idx.insert(
            "explicit:#% reduced charm charges used".to_string(),
            "explicit.stat_1570770415".to_string(),
        );
        idx.insert(
            "explicit:#% increased bonuses gained from left equipped ring".to_string(),
            "explicit.stat_513747733".to_string(),
        );
        idx.insert(
            "explicit:#% increased bonuses gained from right equipped ring".to_string(),
            "explicit.stat_3885501357".to_string(),
        );

        let mut pc = PriceCheckState::build(
            raw.to_string(),
            item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &idx,
        );
        // Clean uncorrupted Unique must default to Uncorrupted Only (excludes bricked 1ex copies).
        assert_eq!(pc.corrupted_filter, CorruptedFilter::No);
        // All 6 mods (implicit flask, 2 inverted charm charge mods, 2 ring bonuses, + Charm Slots) must appear!
        assert_eq!(pc.stat_filters.len(), 6, "filters={:?}", pc.stat_filters);
        let gained = pc
            .stat_filters
            .iter()
            .find(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_3585532255"))
            .expect("inverted charm charges gained matched");
        assert_eq!(gained.rolled_value, -12.0);
        assert!(!gained.enabled);
        let used = pc
            .stat_filters
            .iter()
            .find(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_1570770415"))
            .expect("inverted charm charges used matched");
        assert_eq!(used.rolled_value, -8.0);
        assert!(!used.enabled);

        // Must auto-enable exact primary explicit rolls (30% left, 30% right, 2 Charm Slots) and skip drawbacks/implicit!
        let enabled: Vec<&TradeStatFilter> =
            pc.stat_filters.iter().filter(|f| f.enabled).collect();
        assert_eq!(enabled.len(), 3, "enabled={enabled:?}");
        assert!(enabled.iter().any(|f| f.min_value == Some(30.0)));
        assert!(enabled.iter().any(|f| f.min_value == Some(2.0)));

        let q = build_trade2_query_json(&pc);
        assert_eq!(
            q.pointer("/query/filters/misc_filters/filters/corrupted/option")
                .and_then(|v| v.as_str()),
            Some("false")
        );
        assert_eq!(
            q.pointer("/query/filters/trade_filters/filters/collapse/option")
                .and_then(|v| v.as_str()),
            Some("true")
        );
        assert!(
            q.pointer("/query/filters/trade_filters/filters/price")
                .is_none()
        );
        pc.cycle_price_currency();
        assert_eq!(pc.price_currency, "divine");
        let q_div = build_trade2_query_json(&pc);
        assert_eq!(
            q_div
                .pointer("/query/filters/trade_filters/filters/price/option")
                .and_then(|v| v.as_str()),
            Some("divine")
        );

        // Market Search with item catalog resolves exact Unique name ("ingenuity" -> name: "Ingenuity")
        let mut cat = ItemCatalog::default();
        cat.uniques_lower
            .insert("ingenuity".to_string(), "Ingenuity".to_string());
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
        );
        mq.name_query = "ingenuity".to_string();
        let mjson = build_market_search_json_with_catalog(&mq, &idx, Some(&cat));
        assert_eq!(
            mjson.pointer("/query/name").and_then(|v| v.as_str()),
            Some("Ingenuity")
        );
        assert!(mjson.pointer("/query/term").is_none());
        assert_eq!(
            mjson
                .pointer("/query/filters/trade_filters/filters/collapse/option")
                .and_then(|v| v.as_str()),
            Some("true")
        );
        assert!(
            mjson
                .pointer("/query/filters/trade_filters/filters/price")
                .is_none(),
            "default Any currency with no max must omit price filter"
        );

        // Selecting Divine currency without a max budget must filter strictly to Divine listings
        mq.max_price_currency = "divine".to_string();
        let mjson_div = build_market_search_json_with_catalog(&mq, &idx, Some(&cat));
        assert_eq!(
            mjson_div
                .pointer("/query/filters/trade_filters/filters/price/option")
                .and_then(|v| v.as_str()),
            Some("divine")
        );
        assert!(
            mjson_div
                .pointer("/query/filters/trade_filters/filters/price/max")
                .is_none()
        );

        // Early Ctrl+D before stat_index loads must recover Unique roll filters once hydrated
        let empty_idx = HashMap::new();
        let mut early_pc = PriceCheckState::build(
            raw.to_string(),
            parse_poe2_item(raw, None),
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &empty_idx,
        );
        assert!(early_pc.stat_filters.iter().all(|f| !f.enabled));
        assert!(early_pc.hydrate_missing_stat_ids(&idx));
        let hydrated_enabled: Vec<&TradeStatFilter> =
            early_pc.stat_filters.iter().filter(|f| f.enabled).collect();
        assert_eq!(hydrated_enabled.len(), 3);
        assert!(hydrated_enabled.iter().any(|f| f.min_value == Some(30.0)));
    }

    #[test]
    fn classifies_hideout_fetch_and_whisper_protocol_edge_cases() {
        // 1) Authenticated fetch with hideout_token -> Ok(token)
        let ok_fetch = r#"{"result":[{"id":"abc","listing":{"fee":9500,"hideout_token":"jwt.tok.123"}}]}"#;
        assert_eq!(
            classify_authenticated_fetch_hideout_token(ok_fetch, "abc"),
            Ok(Ok("jwt.tok.123".to_string()))
        );

        // 2) Authenticated fetch where GGG ignored an expired POESESSID (fee present, hideout_token absent) -> SessionExpired!
        let lapsed_fetch = r#"{"result":[{"id":"abc","listing":{"fee":9500}}]}"#;
        assert!(matches!(
            classify_authenticated_fetch_hideout_token(lapsed_fetch, "abc"),
            Ok(Err(HideoutTravelOutcome::SessionExpired(_)))
        ));

        // 3) Null / bought listing -> ItemGone
        let gone_fetch = r#"{"result":[null]}"#;
        assert!(matches!(
            classify_authenticated_fetch_hideout_token(gone_fetch, "abc"),
            Ok(Err(HideoutTravelOutcome::ItemGone(_)))
        ));

        // 4) Whisper HTTP 200 {"success": true} -> Teleported
        assert!(matches!(
            classify_whisper_http_result(200, r#"{"success":true}"#, None, false, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::Teleported(_))
        ));

        // 5) Whisper HTTP 200 {"success": false} on 1st click -> InDemand; on 2nd click (continue:true) -> ItemGone
        assert!(matches!(
            classify_whisper_http_result(200, r#"{"success":false}"#, None, false, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::InDemand { ref listing_id, .. }) if listing_id == "abc"
        ));
        assert!(matches!(
            classify_whisper_http_result(200, r#"{"success":false}"#, None, true, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::ItemGone(_))
        ));

        // 6) GGG JSON 401/403 -> SessionExpired, whereas Cloudflare HTML 403 preserves session!
        assert!(matches!(
            classify_whisper_http_result(401, r#"{"error":{"code":8,"message":"Unauthorized"}}"#, None, false, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::SessionExpired(_))
        ));
        assert!(matches!(
            classify_whisper_http_result(403, r#"{"error":{"code":6,"message":"Forbidden"}}"#, None, false, "abc", "Exile", "Ingenuity"),
            Ok(HideoutTravelOutcome::SessionExpired(_))
        ));
        assert!(
            classify_whisper_http_result(403, "<!DOCTYPE html><title>Just a moment...</title>", None, false, "abc", "Exile", "Ingenuity").is_err(),
            "Cloudflare HTML 403 must return transient Err rather than wiping saved session"
        );

        // 7) HTTP 400 with actionable GGG game-client message surfaces directly instead of ItemGone
        let not_in_game = classify_whisper_http_result(
            400,
            r#"{"error":{"code":6,"message":"You must be logged in to the game to use this feature"}}"#,
            None,
            false,
            "abc",
            "Exile",
            "Ingenuity",
        );
        assert_eq!(
            not_in_game.err().as_deref(),
            Some("You must be logged in to the game to use this feature")
        );
        assert!(matches!(
            classify_whisper_http_result(
                404,
                r#"{"error":{"code":1,"message":"Resource not found; item is no longer available"}}"#,
                None,
                false,
                "abc",
                "Exile",
                "Ingenuity"
            ),
            Ok(HideoutTravelOutcome::ItemGone(_))
        ));

        // 8) Single-listing lookup expands short display currency tags back into Trade2 API IDs
        assert_eq!(expand_trade_currency("ex"), "exalted");
        assert_eq!(expand_trade_currency("div"), "divine");
        assert_eq!(expand_trade_currency("c"), "chaos");
        assert_eq!(expand_trade_currency("mir"), "mirror");
        assert_eq!(expand_trade_currency("exalted"), "exalted");

        let unique_target = HideoutTravelTarget {
            listing_id: "id_unique".into(),
            query_id: "q1".into(),
            league: "Conquerors of Wraeclast".into(),
            seller_account: "Exile#7756".into(),
            seller_ign: "Exile".into(),
            item_name: "Ingenuity — Utility Belt".into(),
            base_type: "Utility Belt".into(),
            rarity: "Unique".into(),
            item_level: 82,
            price_amount: 5.0,
            price_currency: "div".into(),
            fallback_token: None,
        };
        let uq = build_single_listing_lookup_json(&unique_target);
        assert_eq!(uq.pointer("/query/type").and_then(|v| v.as_str()), Some("Utility Belt"));
        assert_eq!(uq.pointer("/query/name").and_then(|v| v.as_str()), Some("Ingenuity"));
        assert_eq!(
            uq.pointer("/query/filters/trade_filters/filters/account/input").and_then(|v| v.as_str()),
            Some("Exile#7756")
        );
        assert_eq!(
            uq.pointer("/query/filters/trade_filters/filters/price/option").and_then(|v| v.as_str()),
            Some("divine")
        );
        assert_eq!(
            uq.pointer("/query/filters/type_filters/filters/ilvl/min").and_then(|v| v.as_u64()),
            Some(82)
        );

        let rare_target = HideoutTravelTarget {
            rarity: "Rare".into(),
            item_name: "Havoc Curtain — Wyrmscale Coat".into(),
            base_type: "Wyrmscale Coat".into(),
            price_currency: "ex".into(),
            ..unique_target
        };
        let rq = build_single_listing_lookup_json(&rare_target);
        assert!(rq.pointer("/query/name").is_none(), "Rare single-listing lookup must not send random rare name");
        assert_eq!(
            rq.pointer("/query/filters/trade_filters/filters/price/option").and_then(|v| v.as_str()),
            Some("exalted")
        );
    }

    #[test]
    fn market_sort_core_keys_use_verified_trade2_names() {
        let idx = HashMap::new();
        let cases: &[(MarketSort, &str, &str)] = &[
            (MarketSort::PriceAsc, "price", "asc"),
            (MarketSort::PriceDesc, "price", "desc"),
            (MarketSort::Newest, "indexed", "desc"),
            (MarketSort::DpsDesc, "dps", "desc"),
            (MarketSort::PdpsDesc, "pdps", "desc"),
            (MarketSort::EdpsDesc, "edps", "desc"),
            (MarketSort::ArmourDesc, "ar", "desc"),
            (MarketSort::EvasionDesc, "ev", "desc"),
            (MarketSort::EsDesc, "es", "desc"),
            (MarketSort::IlvlDesc, "ilvl", "desc"),
        ];
        for (sort, expected_key, expected_dir) in cases {
            let mut mq = MarketSearchQuery::default_for(
                "Conquerors of Wraeclast".into(),
                "exalted".into(),
                None,
            );
            mq.sort = sort.clone();
            let body = build_market_search_json(&mq, &idx);
            let sort_obj = body.get("sort").and_then(|v| v.as_object()).unwrap();
            assert_eq!(sort_obj.len(), 1, "sort={sort:?}");
            assert_eq!(
                sort_obj.get(*expected_key).and_then(|v| v.as_str()),
                Some(*expected_dir),
                "expected {expected_key}:{expected_dir} for {sort:?}, got {sort_obj:?}"
            );
            // Must never emit invalid Trade2 keys `"armour"` or `"evasion"`
            assert!(sort_obj.get("armour").is_none());
            assert!(sort_obj.get("evasion").is_none());
        }
    }

    #[test]
    fn market_sort_single_stat_injects_or_preserves_and_filters() {
        let idx = HashMap::new();
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
        );
        mq.sort = MarketSort::StatDesc {
            stat_id: "pseudo.pseudo_total_strength".into(),
            label: "+# total to Strength".into(),
            short_label: "Str".into(),
        };
        let body = build_market_search_json(&mq, &idx);
        assert_eq!(
            body.pointer("/sort/stat.pseudo.pseudo_total_strength")
                .and_then(|v| v.as_str()),
            Some("desc")
        );
        let and_filters = body
            .pointer("/query/stats/0/filters")
            .and_then(|v| v.as_array())
            .unwrap();
        assert_eq!(and_filters.len(), 1);
        assert_eq!(
            and_filters[0].get("id").and_then(|v| v.as_str()),
            Some("pseudo.pseudo_total_strength")
        );
        assert_eq!(
            and_filters[0].get("value").and_then(|v| v.as_object()).map(|o| o.len()),
            Some(0)
        );

        // When the stat is ALREADY filtered by the user, keep their min/max and never duplicate it!
        mq.custom_stats.push(MarketStatEntry {
            trade_stat_id: "pseudo.pseudo_total_strength".into(),
            group: "PSEUDO".into(),
            label: "+# total to Strength".into(),
            min_value: Some(30.0),
            max_value: Some(60.0),
            enabled: true,
        });
        mq.sort = MarketSort::StatAsc {
            stat_id: "pseudo.pseudo_total_strength".into(),
            label: "+# total to Strength".into(),
            short_label: "Str".into(),
        };
        let body_asc = build_market_search_json(&mq, &idx);
        assert_eq!(
            body_asc
                .pointer("/sort/stat.pseudo.pseudo_total_strength")
                .and_then(|v| v.as_str()),
            Some("asc")
        );
        let and_filters2 = body_asc
            .pointer("/query/stats/0/filters")
            .and_then(|v| v.as_array())
            .unwrap();
        assert_eq!(and_filters2.len(), 1);
        assert_eq!(
            and_filters2[0].pointer("/value/min").and_then(|v| v.as_f64()),
            Some(30.0)
        );
        assert_eq!(
            and_filters2[0].pointer("/value/max").and_then(|v| v.as_f64()),
            Some(60.0)
        );
    }

    #[test]
    fn market_sort_weighted_combo_emits_server_weight_and_anonymous_hybrid() {
        let idx = HashMap::new();
        let str_w = SortStatWeight::new("pseudo.pseudo_total_strength", "+# total to Strength", 1.0);
        let fire_w = SortStatWeight::new(
            "pseudo.pseudo_total_fire_resistance",
            "+#% total to Fire Resistance",
            2.0,
        );
        let cold_w = SortStatWeight::new(
            "pseudo.pseudo_total_cold_resistance",
            "+#% total to Cold Resistance",
            1.0,
        );

        // 1) Official server-side weighted mode WITH existing `and` min/max filters:
        //    must keep `and` at index 0 untouched, append `weight` at index 1, and sort `statgroup.1: desc`!
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
        );
        mq.custom_stats.push(MarketStatEntry {
            trade_stat_id: "pseudo.pseudo_total_life".into(),
            group: "PSEUDO".into(),
            label: "+# total maximum Life".into(),
            min_value: Some(80.0),
            max_value: None,
            enabled: true,
        });
        mq.sort = MarketSort::WeightedCombo {
            entries: vec![str_w.clone(), fire_w.clone()],
        };

        let weighted = build_market_search_json_with_options(&mq, &idx, None, true);
        assert_eq!(
            weighted.pointer("/query/stats/0/type").and_then(|v| v.as_str()),
            Some("and")
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/0/filters/0/id")
                .and_then(|v| v.as_str()),
            Some("pseudo.pseudo_total_life")
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/0/filters/0/value/min")
                .and_then(|v| v.as_f64()),
            Some(80.0)
        );
        assert_eq!(
            weighted.pointer("/query/stats/1/type").and_then(|v| v.as_str()),
            Some("weight")
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/1/value/min")
                .and_then(|v| v.as_u64()),
            Some(1)
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/1/filters/0/id")
                .and_then(|v| v.as_str()),
            Some("pseudo.pseudo_total_strength")
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/1/filters/0/value/weight")
                .and_then(|v| v.as_f64()),
            Some(1.0)
        );
        assert_eq!(
            weighted
                .pointer("/query/stats/1/filters/1/value/weight")
                .and_then(|v| v.as_f64()),
            Some(2.0)
        );
        assert_eq!(
            weighted.pointer("/sort/statgroup.1").and_then(|v| v.as_str()),
            Some("desc")
        );

        // 2) Server-side weighted mode WITHOUT existing `and` filters still indexes cleanly at statgroup.1
        let mut mq_no_and = mq.clone();
        mq_no_and.custom_stats.clear();
        let weighted_empty_and =
            build_market_search_json_with_options(&mq_no_and, &idx, None, true);
        assert_eq!(
            weighted_empty_and
                .pointer("/query/stats/0/filters")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(0)
        );
        assert_eq!(
            weighted_empty_and
                .pointer("/query/stats/1/type")
                .and_then(|v| v.as_str()),
            Some("weight")
        );
        assert_eq!(
            weighted_empty_and
                .pointer("/sort/statgroup.1")
                .and_then(|v| v.as_str()),
            Some("desc")
        );

        // 3) Default anonymous-safe mode (2-stat combo): NEVER emits `type: weight`, injects missing
        //    combo stats into `and` without clobbering existing filters, and sorts by highest-weight stat!
        mq.custom_stats.push(MarketStatEntry {
            trade_stat_id: "pseudo.pseudo_total_fire_resistance".into(),
            group: "PSEUDO".into(),
            label: "+#% total to Fire Resistance".into(),
            min_value: Some(25.0),
            max_value: None,
            enabled: true,
        });
        let anon_two = build_market_search_json(&mq, &idx);
        assert_eq!(
            anon_two
                .pointer("/query/stats")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(1)
        );
        let anon_filters = anon_two
            .pointer("/query/stats/0/filters")
            .and_then(|v| v.as_array())
            .unwrap();
        // Life >= 80, Fire Res >= 25 (preserved!), Strength {} (injected!)
        assert_eq!(anon_filters.len(), 3);
        assert!(anon_filters.iter().any(|f| {
            f.get("id").and_then(|v| v.as_str()) == Some("pseudo.pseudo_total_fire_resistance")
                && f.pointer("/value/min").and_then(|v| v.as_f64()) == Some(25.0)
        }));
        assert!(anon_filters.iter().any(|f| {
            f.get("id").and_then(|v| v.as_str()) == Some("pseudo.pseudo_total_strength")
        }));
        // Fire has weight 2.0 > Str 1.0 -> sorts by Fire Res descending!
        assert_eq!(
            anon_two
                .pointer("/sort/stat.pseudo.pseudo_total_fire_resistance")
                .and_then(|v| v.as_str()),
            Some("desc")
        );

        // 4) Default anonymous-safe mode (3-stat combo): keeps `and` at 0, appends `count` (min: 2) at 1!
        mq.sort = MarketSort::WeightedCombo {
            entries: vec![str_w, fire_w, cold_w],
        };
        let anon_three = build_market_search_json(&mq, &idx);
        assert_eq!(
            anon_three.pointer("/query/stats/0/type").and_then(|v| v.as_str()),
            Some("and")
        );
        assert_eq!(
            anon_three.pointer("/query/stats/1/type").and_then(|v| v.as_str()),
            Some("count")
        );
        assert_eq!(
            anon_three
                .pointer("/query/stats/1/value/min")
                .and_then(|v| v.as_u64()),
            Some(2)
        );
        assert_eq!(
            anon_three
                .pointer("/query/stats/1/filters")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(3)
        );
        assert_eq!(
            anon_three
                .pointer("/sort/stat.pseudo.pseudo_total_fire_resistance")
                .and_then(|v| v.as_str()),
            Some("desc")
        );
    }

    #[test]
    fn market_sort_presets_labels_shorthands_and_error_formatting() {
        let mut idx = HashMap::new();
        idx.insert(
            "pseudo:+# total to strength".into(),
            "pseudo.pseudo_total_strength".into(),
        );
        idx.insert(
            "pseudo:+#% total to fire resistance".into(),
            "pseudo.pseudo_total_fire_resistance".into(),
        );
        idx.insert(
            "pseudo:+#% total elemental resistance".into(),
            "pseudo.pseudo_total_elemental_resistance".into(),
        );
        idx.insert(
            "pseudo:+# total maximum life".into(),
            "pseudo.pseudo_total_life".into(),
        );
        idx.insert(
            "pseudo:+# total attributes".into(),
            "pseudo.pseudo_total_attributes".into(),
        );
        idx.insert(
            "explicit:#% increased movement speed".into(),
            "explicit.stat_2250533757".into(),
        );

        // Shorthand queries in search_stat_index work seamlessly
        let str_hits = search_stat_index(&idx, "str", 5);
        assert_eq!(
            str_hits.first().map(|h| h.0.as_str()),
            Some("pseudo.pseudo_total_strength")
        );
        let fire_hits = search_stat_index(&idx, "fire res", 5);
        assert_eq!(
            fire_hits.first().map(|h| h.0.as_str()),
            Some("pseudo.pseudo_total_fire_resistance")
        );
        let ele_hits = search_stat_index(&idx, "ele res", 5);
        assert_eq!(
            ele_hits.first().map(|h| h.0.as_str()),
            Some("pseudo.pseudo_total_elemental_resistance")
        );
        let ms_hits = search_stat_index(&idx, "ms", 5);
        assert_eq!(
            ms_hits.first().map(|h| h.0.as_str()),
            Some("explicit.stat_2250533757")
        );

        // Presets resolve cleanly both WITH stat_index and with an empty stat_index
        let empty = HashMap::new();
        for preset in MarketSortPreset::ALL {
            let s1 = resolve_sort_preset(*preset, &idx);
            let s2 = resolve_sort_preset(*preset, &empty);
            assert_eq!(s1, s2);
            assert!(s1.is_custom_or_combo());
        }
        let str_fire = resolve_sort_preset(MarketSortPreset::StrFireRes, &idx);
        assert_eq!(str_fire.short_button_label(), "Sort: Str + Fire ↓ ▾");
        assert_eq!(str_fire.combo_entries().len(), 2);

        // ComboValueDesc emits price: asc + stat filters and allows 0-API-call local toggle!
        let val_same = MarketSort::ComboValueDesc {
            entries: str_fire.combo_entries().to_vec(),
        };
        assert!(val_same.can_resort_locally_from(&str_fire));
        assert!(str_fire.can_resort_locally_from(&val_same));
        assert!(MarketSort::ComboValueDesc { entries: vec![] }
            .can_resort_locally_from(&MarketSort::PriceAsc));
        assert!(!val_same.can_resort_locally_from(&MarketSort::PriceAsc));
        assert!(!MarketSort::PriceDesc.can_resort_locally_from(&MarketSort::PriceAsc));

        // Single-stat <-> 1-entry ComboValueDesc with same stat_id must also re-sort locally (0 API calls)!
        let stat_str_desc = MarketSort::StatDesc {
            stat_id: "pseudo.pseudo_total_strength".into(),
            label: "+# total to Strength".into(),
            short_label: "Str".into(),
        };
        let stat_str_asc = MarketSort::StatAsc {
            stat_id: "pseudo.pseudo_total_strength".into(),
            label: "+# total to Strength".into(),
            short_label: "Str".into(),
        };
        let val_str_only = MarketSort::ComboValueDesc {
            entries: vec![SortStatWeight::new(
                "pseudo.pseudo_total_strength",
                "+# total to Strength",
                1.0,
            )],
        };
        let val_fire_only = MarketSort::ComboValueDesc {
            entries: vec![SortStatWeight::new(
                "pseudo.pseudo_total_fire_resistance",
                "+#% total to Fire Resistance",
                1.0,
            )],
        };
        assert!(val_str_only.can_resort_locally_from(&stat_str_desc));
        assert!(stat_str_desc.can_resort_locally_from(&val_str_only));
        assert!(val_str_only.can_resort_locally_from(&stat_str_asc));
        assert!(stat_str_asc.can_resort_locally_from(&val_str_only));
        assert!(!val_fire_only.can_resort_locally_from(&stat_str_desc));
        assert!(!val_same.can_resort_locally_from(&stat_str_desc));
        assert!(!stat_str_asc.can_resort_locally_from(&stat_str_desc));

        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
        );
        mq.sort = val_same;
        let val_json = build_market_search_json(&mq, &idx);
        assert_eq!(
            val_json.pointer("/sort/price").and_then(|v| v.as_str()),
            Some("asc")
        );
        assert_eq!(
            val_json
                .pointer("/query/stats/0/filters")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(2)
        );
        mq.reset_filters();
        assert_eq!(mq.sort, MarketSort::PriceAsc);

        // Weight cycling & short labels
        let mut w = SortStatWeight::new("pseudo.pseudo_total_strength", "+# total to Strength", 1.0);
        assert_eq!(w.short_label, "Str");
        assert_eq!(w.weight_label(), "1x");
        w.cycle_weight();
        assert_eq!(w.weight_label(), "2x");
        w.cycle_weight();
        assert_eq!(w.weight_label(), "3x");
        w.cycle_weight();
        assert_eq!(w.weight_label(), "1x");

        // HTTP 400 too-complex friendly error never leaks raw JSON
        let friendly = format_friendly_trade_error(
            Some(400),
            None,
            r#"{"error":{"code":2,"message":"Query is too complex. Please reduce the amount of filters used."}}"#,
        );
        assert!(friendly.contains("too many combined filters"));
        assert!(!friendly.contains("code\":2"));
    }

    #[test]
    fn fetch_entry_extracts_stat_values_pseudo_totals_badges_and_value_ranking() {
        // 1) Rich PoE2 object-style mods with `"hash": "stat.<domain>.stat_<n>"`, hybrid attributes,
        //    dual/all resists, fractured mod, and `Adds X to Y` range average!
        let rich_entry = json!({
            "id": "item_rich",
            "listing": {
                "indexed": "2026-12-23T01:00:00Z",
                "price": { "amount": 30, "currency": "exalted" },
                "account": { "name": "Crafter#1", "lastCharacterName": "Crafter", "online": {} }
            },
            "item": {
                "name": "Titan Band",
                "baseType": "Ruby Ring",
                "rarity": "Rare",
                "ilvl": 82,
                "implicitMods": [
                    {
                        "description": "+20% to [Fire] Resistance",
                        "hash": "stat.implicit.stat_3372524247"
                    }
                ],
                "explicitMods": [
                    {
                        "description": "+25 to [Strength]",
                        "hash": "stat.explicit.stat_4080418644",
                        "domain": "fractured",
                        "flags": { "fractured": true }
                    },
                    {
                        "description": "+10 to [Strength] and [Dexterity]",
                        "hash": "stat.explicit.stat_538848803"
                    },
                    {
                        "description": "+8 to all Attributes",
                        "hash": "stat.explicit.stat_1379411836"
                    },
                    {
                        "description": "+15% to [Fire] and [Cold] Resistances",
                        "hash": "stat.explicit.stat_2915988346"
                    },
                    {
                        "description": "+10% to all Elemental Resistances",
                        "hash": "stat.explicit.stat_2901986750"
                    },
                    {
                        "description": "+50 to maximum [Life]",
                        "hash": "stat.explicit.stat_3299347043"
                    },
                    {
                        "description": "Adds 14 to 28 [Fire] Damage to Attacks",
                        "hash": "stat.explicit.stat_1573130764"
                    }
                ]
            }
        });
        let rich = parse_trade2_fetch_entry(&rich_entry, 300.0, 25.0).unwrap();
        assert_eq!(
            rich.implicit_mods[0].stat_id.as_deref(),
            Some("implicit.stat_3372524247")
        );
        // Str = 25 + 10 + 8 = 43; Dex = 10 + 8 = 18; Int = 8; Total Attrs = 69
        assert_eq!(rich.stat_value("pseudo.pseudo_total_strength"), Some(43.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_dexterity"), Some(18.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_intelligence"), Some(8.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_attributes"), Some(69.0));
        // Fire = 20 (imp) + 15 (F+C) + 10 (All) = 45; Cold = 15 + 10 = 25; Light = 10; Ele = 80
        assert_eq!(rich.stat_value("pseudo.pseudo_total_fire_resistance"), Some(45.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_cold_resistance"), Some(25.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_lightning_resistance"), Some(10.0));
        assert_eq!(rich.stat_value("pseudo.pseudo_total_elemental_resistance"), Some(80.0));
        // Total Life = 50 flat + 2 * 43 Str = 136
        assert_eq!(rich.stat_value("pseudo.pseudo_total_life"), Some(136.0));
        // Adds 14 to 28 -> average 21.0
        assert_eq!(rich.stat_value("explicit.stat_1573130764"), Some(21.0));

        // 2) String-array mods with `extended.hashes` fallback (legacy/string shape)
        let string_entry = json!({
            "id": "item_whale",
            "listing": {
                "indexed": "2026-12-23T00:00:00Z",
                "price": { "amount": 5, "currency": "divine" },
                "account": { "name": "Whale#2", "lastCharacterName": "Whale", "online": {} }
            },
            "item": {
                "name": "Goliath Band",
                "baseType": "Iron Ring",
                "rarity": "Rare",
                "ilvl": 84,
                "explicitMods": [
                    "+55 to Strength",
                    "+45% to Fire Resistance"
                ],
                "extended": {
                    "hashes": {
                        "explicit": [
                            ["explicit.stat_4080418644", [0]],
                            ["explicit.stat_3372524247", [1]]
                        ]
                    }
                }
            }
        });
        let whale = parse_trade2_fetch_entry(&string_entry, 300.0, 25.0).unwrap();
        assert_eq!(whale.stat_value("pseudo.pseudo_total_strength"), Some(55.0));
        assert_eq!(whale.stat_value("pseudo.pseudo_total_fire_resistance"), Some(45.0));

        // 3) Synthetic listing with empty `stat_values` falls back cleanly via `to_parsed_item()`
        let mut synthetic = whale.clone();
        synthetic.id = "item_synth".into();
        synthetic.stat_values.clear();
        assert_eq!(synthetic.stat_value("pseudo.pseudo_total_strength"), Some(55.0));
        assert_eq!(
            synthetic.stat_value("pseudo.pseudo_total_fire_resistance"),
            Some(45.0)
        );

        // 4) WeightedCombo vs ComboValueDesc local ranking + badge readouts!
        //    `rich`: Str 43 + Fire 45 = Score 88 @ 30 ex (0.10 div) -> 880/div!
        //    `whale`: Str 55 + Fire 45 = Score 100 @ 5.00 div -> 20/div!
        let combo = resolve_sort_preset(MarketSortPreset::StrFireRes, &HashMap::new());
        let badge_rich = rich.sort_badge(&combo, &[]).unwrap();
        assert_eq!(badge_rich.headline, "Score 88");
        assert_eq!(badge_rich.inline_row_text(), "Score 88 · Str 43 · Fire 45");
        assert!(!badge_rich.is_value_metric);

        let mut list = vec![rich.clone(), whale.clone()];
        sort_market_listings_locally(&mut list, &combo, &[]);
        assert_eq!(list[0].id, "item_whale", "WeightedCombo puts Score 100 ahead of Score 88");
        assert_eq!(list[1].id, "item_rich");

        let value_sort = MarketSort::ComboValueDesc {
            entries: combo.combo_entries().to_vec(),
        };
        let val_badge = rich.sort_badge(&value_sort, &[]).unwrap();
        assert!(val_badge.is_value_metric);
        assert_eq!(val_badge.headline, "880/div");
        assert_eq!(val_badge.inline_row_text(), "880/div · Str 43 · Fire 45");
        assert_eq!(
            val_badge.compact_row_text().as_deref(),
            Some("880/div (43/45)"),
            "value metric compact mode must use `/` rather than `+`"
        );
        assert_eq!(
            val_badge.inspector_detail_text().as_deref(),
            Some("·  Str 43  ·  Fire Res 45")
        );

        // 4b) Boosted 2x weight must surface clearly (`×2`) across inline, compact, and inspector readouts!
        //     `rich`: Str 43×1 + Fire 45×2 = 133 @ 0.10 div -> 1.3k/div
        let weighted_2x = MarketSort::WeightedCombo {
            entries: vec![
                SortStatWeight::new("pseudo.pseudo_total_strength", "+# total to Strength", 1.0),
                SortStatWeight::new(
                    "pseudo.pseudo_total_fire_resistance",
                    "+#% total to Fire Resistance",
                    2.0,
                ),
            ],
        };
        let badge_2x = rich.sort_badge(&weighted_2x, &[]).unwrap();
        assert_eq!(badge_2x.headline, "Score 133");
        assert_eq!(badge_2x.breakdown_weights, vec![1.0, 2.0]);
        assert_eq!(badge_2x.inline_row_text(), "Score 133 · Str 43 · Fire 45×2");
        assert_eq!(
            badge_2x.compact_row_text().as_deref(),
            Some("Score 133 (43+45×2)")
        );
        assert_eq!(
            badge_2x.inspector_detail_text().as_deref(),
            Some("·  Str 43  ·  Fire Res 45×2")
        );

        let val_2x = MarketSort::ComboValueDesc {
            entries: weighted_2x.combo_entries().to_vec(),
        };
        let val_badge_2x = rich.sort_badge(&val_2x, &[]).unwrap();
        assert_eq!(val_badge_2x.headline, "1.3k/div");
        assert_eq!(val_badge_2x.inline_row_text(), "1.3k/div · Str 43 · Fire 45×2");
        assert_eq!(
            val_badge_2x.compact_row_text().as_deref(),
            Some("1.3k/div (43/45×2)")
        );
        assert_eq!(
            val_badge_2x.inspector_detail_text().as_deref(),
            Some("·  Str 43  ·  Fire Res 45×2")
        );

        sort_market_listings_locally(&mut list, &value_sort, &[]);
        assert_eq!(
            list[0].id, "item_rich",
            "Best Value puts 880/div bargain ahead of 20/div expensive item!"
        );
        assert_eq!(list[1].id, "item_whale");

        // 5) Best Value with empty entries falls back cleanly to active custom_stats or DPS/Defence!
        let custom_filters = vec![MarketStatEntry {
            trade_stat_id: "pseudo.pseudo_total_fire_resistance".into(),
            group: "PSEUDO".into(),
            label: "+#% total to Fire Resistance".into(),
            min_value: Some(20.0),
            max_value: None,
            enabled: true,
        }];
        let auto_val = MarketSort::ComboValueDesc { entries: vec![] };
        let auto_badge = rich.sort_badge(&auto_val, &custom_filters).unwrap();
        assert_eq!(auto_badge.headline, "450/div");
        assert!(auto_badge.is_value_metric);
    }

    #[test]
    fn market_status_filter_all_five_modes_queries_transfer_and_live_parser_fixes() {
        // 1) Official PoE2 Trade2 status order, defaults, option round-trips, labels, and 5-way cycle
        assert_eq!(MarketStatusFilter::default(), MarketStatusFilter::Available);
        assert_eq!(
            MarketStatusFilter::ALL,
            [
                MarketStatusFilter::Available,
                MarketStatusFilter::InstantBuyout,
                MarketStatusFilter::OnlineLeague,
                MarketStatusFilter::Online,
                MarketStatusFilter::Any,
            ]
        );

        let expected = [
            (
                MarketStatusFilter::Available,
                "available",
                "Instant Buyout and In Person",
                "Merchant tabs + online in-person sellers",
                "Buyout + In Person ▾",
                "Buyout + Online ▾",
                "Buyout + In Person",
                MarketStatusFilter::InstantBuyout,
            ),
            (
                MarketStatusFilter::InstantBuyout,
                "securable",
                "Instant Buyout",
                "Merchant tabs only (buy anytime, even offline)",
                "Instant Buyout ▾",
                "Instant Buyout ▾",
                "Instant Buyout",
                MarketStatusFilter::OnlineLeague,
            ),
            (
                MarketStatusFilter::OnlineLeague,
                "onlineleague",
                "In Person (Online in League)",
                "Whisper sellers online in this league",
                "Online in League ▾",
                "In League ▾",
                "Online in League",
                MarketStatusFilter::Online,
            ),
            (
                MarketStatusFilter::Online,
                "online",
                "In Person (Online)",
                "Whisper sellers online in any league",
                "In Person (Online) ▾",
                "In Person ▾",
                "In Person (Online)",
                MarketStatusFilter::Any,
            ),
            (
                MarketStatusFilter::Any,
                "any",
                "Any",
                "All listings, including offline sellers",
                "Any Status ▾",
                "Any Status ▾",
                "Any Status",
                MarketStatusFilter::Available,
            ),
        ];

        for (mode, opt, official, desc, btn, compact, lbl, next_mode) in expected {
            assert_eq!(mode.trade2_option(), opt);
            assert_eq!(MarketStatusFilter::from_trade2_option(opt), Some(mode));
            assert_eq!(
                MarketStatusFilter::from_trade2_option(&format!("  {}  ", opt.to_ascii_uppercase())),
                Some(mode)
            );
            assert_eq!(mode.official_label(), official);
            assert_eq!(mode.description(), desc);
            assert_eq!(mode.button_label(), btn);
            assert_eq!(mode.compact_button_label(), compact);
            assert_eq!(mode.label(), lbl);
            assert_eq!(mode.cycle(), next_mode);

            let serialized = serde_json::to_string(&mode).unwrap();
            let roundtrip: MarketStatusFilter = serde_json::from_str(&serialized).unwrap();
            assert_eq!(roundtrip, mode);
        }
        assert_eq!(MarketStatusFilter::from_trade2_option("unknown"), None);
        assert_eq!(MarketStatusFilter::from_trade2_option(""), None);

        // 2) All 5 modes emit exact Trade2 `query.status.option` in Price Check, Market Search,
        //    and transfer losslessly via `apply_from_price_check`.
        let raw_item = "Item Class: Belts\nRarity: Unique\nIngenuity\nUtility Belt\n--------\nItem Level: 80";
        let parsed = parse_poe2_item(raw_item, None);
        let stat_index = HashMap::new();
        let mut pc = PriceCheckState::build(
            raw_item.to_string(),
            parsed,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &stat_index,
        );
        assert_eq!(pc.status, MarketStatusFilter::Available);

        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            Some(80),
        );
        for mode in MarketStatusFilter::ALL {
            pc.status = mode;
            let pc_json = build_trade2_query_json(&pc);
            assert_eq!(
                pc_json.pointer("/query/status/option").and_then(|v| v.as_str()),
                Some(mode.trade2_option())
            );

            mq.apply_from_price_check(&pc, &stat_index);
            assert_eq!(mq.status, mode);

            let mq_json = build_market_search_json(&mq, &stat_index);
            assert_eq!(
                mq_json.pointer("/query/status/option").and_then(|v| v.as_str()),
                Some(mode.trade2_option())
            );
        }

        // 3) Live GGG API parser bug fixes:
        //    - `"online": false` must parse as offline (`false`), not `true`.
        //    - `"method": "psapi"` without `fee`/`hideout_token` must NOT set `instant_buyout = true`.
        let offline_in_person = json!({
            "id": "inperson_offline_1",
            "listing": {
                "method": "psapi",
                "fee": null,
                "indexed": "2026-12-21T03:00:00Z",
                "price": { "amount": 10, "currency": "exalted" },
                "account": {
                    "name": "OfflineExile#1111",
                    "lastCharacterName": "OfflineChar",
                    "online": false
                },
                "whisper": "@OfflineChar Hi, I would like to buy your item"
            },
            "item": {
                "name": "Pragmatism",
                "baseType": "Maji Platemail",
                "rarity": "Unique",
                "ilvl": 75,
                "identified": true
            }
        });
        let parsed_offline =
            parse_trade2_fetch_entry(&offline_in_person, 300.0, 25.0).expect("must parse offline in-person");
        assert!(!parsed_offline.online, "`online: false` must parse as offline");
        assert!(!parsed_offline.afk);
        assert!(
            !parsed_offline.instant_buyout,
            "`method: psapi` with `fee: null` and no hideout_token must NOT be instant_buyout"
        );
        assert_eq!(parsed_offline.gold_fee, None);
        assert_eq!(parsed_offline.hideout_token, None);

        // Online in-person listing (`method: "psapi"`, no `fee`, `online: {league, status: "afk"}`)
        let online_in_person_afk = json!({
            "id": "inperson_online_afk",
            "listing": {
                "method": "psapi",
                "indexed": "2026-12-21T03:00:00Z",
                "price": { "amount": 12, "currency": "exalted" },
                "account": {
                    "name": "LeagueExile#2222",
                    "lastCharacterName": "LeagueChar",
                    "online": { "league": "Conquerors of Wraeclast", "status": "afk" }
                },
                "whisper": "@LeagueChar Hi"
            },
            "item": {
                "name": "Pragmatism",
                "baseType": "Maji Platemail",
                "rarity": "Unique",
                "ilvl": 75,
                "identified": true
            }
        });
        let parsed_online_afk =
            parse_trade2_fetch_entry(&online_in_person_afk, 300.0, 25.0).expect("must parse online afk");
        assert!(parsed_online_afk.online);
        assert!(parsed_online_afk.afk);
        assert!(!parsed_online_afk.instant_buyout);

        // Instant Buyout listing with offline seller (`online: null`, `fee: 14200`, no `hideout_token`)
        let buyout_offline_seller = json!({
            "id": "buyout_anon_1",
            "listing": {
                "method": "psapi",
                "fee": 14200,
                "indexed": "2026-12-21T03:00:00Z",
                "price": { "amount": 1, "currency": "divine" },
                "account": {
                    "name": "MerchantTab#3333",
                    "lastCharacterName": "MerchantChar",
                    "online": null
                }
            },
            "item": {
                "name": "Pragmatism",
                "baseType": "Maji Platemail",
                "rarity": "Unique",
                "ilvl": 75,
                "identified": true
            }
        });
        let parsed_buyout =
            parse_trade2_fetch_entry(&buyout_offline_seller, 300.0, 25.0).expect("must parse buyout");
        assert!(!parsed_buyout.online);
        assert!(parsed_buyout.instant_buyout);
        assert_eq!(parsed_buyout.gold_fee, Some(14200));

        // 4) `classify_authenticated_fetch_hideout_token` must treat `"method": "psapi"` without
        //    a numeric `fee` (absent or `null`) as switched to in-person (`ItemGone`), NOT `SessionExpired`.
        let psapi_null_fee = r#"{"result":[{"id":"abc","listing":{"method":"psapi","fee":null}}]}"#;
        assert!(matches!(
            classify_authenticated_fetch_hideout_token(psapi_null_fee, "abc"),
            Ok(Err(HideoutTravelOutcome::ItemGone(_)))
        ));
        let psapi_no_fee = r#"{"result":[{"id":"abc","listing":{"method":"psapi"}}]}"#;
        assert!(matches!(
            classify_authenticated_fetch_hideout_token(psapi_no_fee, "abc"),
            Ok(Err(HideoutTravelOutcome::ItemGone(_)))
        ));
    }

    #[test]
    fn shorthand_query_parser_extracts_all_poe2_filters_and_preserves_base_names() {
        let idx = HashMap::new();
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            Some(80),
        );

        // 1) Exact brief canonical query: `belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65`
        let parsed = mq.apply_shorthand_query(
            "belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65",
            &idx,
            None,
        );
        assert_eq!(parsed.leftover_text, "");
        assert_eq!(mq.name_query, "");
        assert_eq!(mq.category, MarketCategory::Belt);
        assert_eq!(mq.max_price, Some((50.0, "exalted".to_string())));
        assert_eq!(mq.corrupted, CorruptedFilter::No);
        assert_eq!(mq.min_ilvl, Some(75));
        assert_eq!(mq.max_req_level, Some(65));
        assert_eq!(mq.effective_max_req_level(), Some(65));
        assert!(mq.custom_stats.iter().any(|s| {
            s.trade_stat_id == "pseudo.pseudo_total_life" && s.min_value == Some(80.0) && s.enabled
        }));
        assert!(mq.custom_stats.iter().any(|s| {
            s.trade_stat_id == "pseudo.pseudo_total_elemental_resistance"
                && s.min_value == Some(60.0)
                && s.enabled
        }));

        // 2) Multi-word base item (`Utility Belt`) keeps `"Utility Belt"` in `name_query` AND sets `Belt` category!
        mq.reset_filters();
        mq.apply_shorthand_query("Utility Belt life 90 <=2div buyout 3d", &idx, None);
        assert_eq!(mq.name_query, "Utility Belt");
        assert_eq!(mq.category, MarketCategory::Belt);
        assert_eq!(mq.max_price, Some((2.0, "divine".to_string())));
        assert_eq!(mq.status, MarketStatusFilter::InstantBuyout);
        assert_eq!(mq.listed_age, ListedAgeFilter::UpTo3Days);

        // 3) Weapon offense + attribute caps + open affixes + negated brick mod + gem level shorthand
        mq.reset_filters();
        mq.apply_shorthand_query(
            "2h sword pdps:450+ edps:120+ aps:1.45+ crit:8.5+ soc:2 maxstr:140 maxdex:90 maxint:60 openpre:1 opensuf:1 !lightradius !thorns 1h",
            &idx,
            None,
        );
        assert_eq!(mq.category, MarketCategory::TwoHandSword);
        assert_eq!(mq.min_pdps, Some(450.0));
        assert_eq!(mq.min_edps, Some(120.0));
        assert_eq!(mq.min_aps, Some(1.45));
        assert_eq!(mq.min_crit, Some(8.5));
        assert_eq!(mq.effective_min_rune_sockets(), Some(2));
        assert_eq!(mq.max_str, Some(140));
        assert_eq!(mq.max_dex, Some(90));
        assert_eq!(mq.max_int, Some(60));
        assert_eq!(mq.min_open_prefixes, Some(1));
        assert_eq!(mq.min_open_suffixes, Some(1));
        assert_eq!(mq.listed_age, ListedAgeFilter::UpTo1Hour);
        assert_eq!(mq.excluded_stats.len(), 2);

        // 4) Caster shorthand (`wand +3spell cs 20 spirit:40 <=80ex`)
        mq.reset_filters();
        mq.apply_shorthand_query("wand +3spell cs 20 spirit:40 <=80ex", &idx, None);
        assert_eq!(mq.category, MarketCategory::Wand);
        assert_eq!(mq.min_spirit, Some(40));
        assert!(mq.custom_stats.iter().any(|s| {
            s.trade_stat_id == "explicit.stat_124131830" && s.min_value == Some(3.0)
        }));
        assert!(mq.custom_stats.iter().any(|s| {
            s.trade_stat_id == "explicit.stat_2891184298" && s.min_value == Some(20.0)
        }));
    }

    #[test]
    fn trade2_stat_groups_smart_presets_equipment_equippability_and_pseudo_rollup() {
        let mut idx = HashMap::new();
        idx.insert(
            "pseudo:+#% total elemental resistance".to_string(),
            "pseudo.pseudo_total_elemental_resistance".to_string(),
        );
        idx.insert(
            "pseudo:+#% total to fire resistance".to_string(),
            "pseudo.pseudo_total_fire_resistance".to_string(),
        );
        idx.insert(
            "pseudo:+#% total to cold resistance".to_string(),
            "pseudo.pseudo_total_cold_resistance".to_string(),
        );
        idx.insert(
            "pseudo:+# total maximum life".to_string(),
            "pseudo.pseudo_total_life".to_string(),
        );

        // 1) All 5 `SmartStatPreset`s build valid weighted stat groups & sorts
        for preset in SmartStatPreset::ALL {
            assert_eq!(SmartStatPreset::from_id(preset.id()), Some(preset));
            let grp = preset.build_weight_group(&idx, None);
            assert_eq!(grp.mode, StatGroupMode::Weight);
            assert!(grp.filters.len() >= 2);
            assert!(grp.min_threshold.unwrap_or(0.0) > 0.0);
        }

        // 2) Full `AND` + `COUNT` + `WEIGHT` + `NOT` + equipment + req + open affixes + listed_age + collapse JSON
        let mut mq = MarketSearchQuery::default_for(
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            Some(72),
        );
        mq.set_character_equippable_caps(Some(68), Some(120), Some(95), Some(150));
        mq.min_total_dps = Some(500.0);
        mq.min_pdps = Some(380.0);
        mq.min_edps = Some(120.0);
        mq.min_aps = Some(1.5);
        mq.min_crit = Some(8.0);
        mq.min_armour = Some(400);
        mq.min_evasion = Some(350);
        mq.min_es = Some(200);
        mq.min_block = Some(25);
        mq.min_spirit = Some(30);
        mq.min_rune_sockets = Some(2);
        mq.min_open_prefixes = Some(1);
        mq.min_open_suffixes = Some(1);
        mq.min_ilvl = Some(75);
        mq.max_ilvl = Some(84);
        mq.min_quality = Some(20);
        mq.corrupted = CorruptedFilter::No;
        mq.listed_age = ListedAgeFilter::UpTo7Days;
        mq.collapse_by_account = false;

        mq.custom_stats.push(MarketStatEntry {
            trade_stat_id: "pseudo.pseudo_total_life".to_string(),
            group: "PSEUDO".to_string(),
            label: "+# total maximum Life".to_string(),
            min_value: Some(80.0),
            max_value: None,
            enabled: true,
        });
        mq.add_not_stat("explicit.stat_1263695895", "#% increased Light Radius", None, None);
        mq.add_count_group(
            "2 of 3 Elemental Resists",
            2,
            vec![
                WeightedStatFilter::new("pseudo.pseudo_total_fire_resistance", "Fire Res")
                    .with_min(25.0),
                WeightedStatFilter::new("pseudo.pseudo_total_cold_resistance", "Cold Res")
                    .with_min(25.0),
                WeightedStatFilter::new("pseudo.pseudo_total_lightning_resistance", "Light Res")
                    .with_min(25.0),
            ],
        );
        mq.apply_smart_stat_preset(SmartStatPreset::AllResistancesPlusChaos, &idx, Some(95.0), true);

        // Wire-exact server-weight serialization (`use_server_weight == true`)
        let wire_weight = build_market_search_json_with_options(&mq, &idx, None, true);
        // Must NEVER emit PoE1 `weapon_filters` or `armour_filters`!
        assert!(wire_weight.pointer("/query/filters/weapon_filters").is_none());
        assert!(wire_weight.pointer("/query/filters/armour_filters").is_none());
        assert_eq!(
            wire_weight.pointer("/query/filters/equipment_filters/filters/dps/min").and_then(|v| v.as_f64()),
            Some(500.0)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/equipment_filters/filters/pdps/min").and_then(|v| v.as_f64()),
            Some(380.0)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/equipment_filters/filters/edps/min").and_then(|v| v.as_f64()),
            Some(120.0)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/equipment_filters/filters/aps/min").and_then(|v| v.as_f64()),
            Some(1.5)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/equipment_filters/filters/crit/min").and_then(|v| v.as_f64()),
            Some(8.0)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/equipment_filters/filters/block/min").and_then(|v| v.as_u64()),
            Some(25)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/equipment_filters/filters/spirit/min").and_then(|v| v.as_u64()),
            Some(30)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/equipment_filters/filters/rune_sockets/min").and_then(|v| v.as_u64()),
            Some(2)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/req_filters/filters/lvl/max").and_then(|v| v.as_u64()),
            Some(68)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/req_filters/filters/str/max").and_then(|v| v.as_u64()),
            Some(120)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/req_filters/filters/dex/max").and_then(|v| v.as_u64()),
            Some(95)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/req_filters/filters/int/max").and_then(|v| v.as_u64()),
            Some(150)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/type_filters/filters/quality/min").and_then(|v| v.as_u64()),
            Some(20)
        );
        assert_eq!(
            wire_weight.pointer("/query/filters/trade_filters/filters/indexed/option").and_then(|v| v.as_str()),
            Some("1week")
        );
        assert!(
            wire_weight.pointer("/query/filters/trade_filters/filters/collapse").is_none(),
            "collapse_by_account=false must omit collapse option cleanly"
        );

        let groups = wire_weight
            .pointer("/query/stats")
            .and_then(|v| v.as_array())
            .unwrap();
        // `and` (with life + empty prefix + empty suffix), `count`, `weight` (threshold 95), `not`, + sort weight group
        assert!(groups.iter().any(|g| g.get("type").and_then(|t| t.as_str()) == Some("and")));
        assert!(groups.iter().any(|g| {
            g.get("type").and_then(|t| t.as_str()) == Some("count")
                && g.pointer("/value/min").and_then(|v| v.as_u64()) == Some(2)
        }));
        assert!(groups.iter().any(|g| {
            g.get("type").and_then(|t| t.as_str()) == Some("weight")
                && g.pointer("/value/min").and_then(|v| v.as_f64()) == Some(95.0)
        }));
        assert!(groups.iter().any(|g| {
            g.get("type").and_then(|t| t.as_str()) == Some("not")
                && g.pointer("/filters/0/id").and_then(|v| v.as_str())
                    == Some("explicit.stat_1263695895")
        }));

        // Anonymous-safe serialization (`use_server_weight == false`) lowers `weight` -> `count` while preserving `and`/`count`/`not`!
        let anon_json = build_market_search_json_with_options(&mq, &idx, None, false);
        let anon_groups = anon_json
            .pointer("/query/stats")
            .and_then(|v| v.as_array())
            .unwrap();
        assert!(
            !anon_groups
                .iter()
                .any(|g| g.get("type").and_then(|t| t.as_str()) == Some("weight")),
            "Anonymous payload must lower `weight` groups to `count` to avoid GGG HTTP 400 code:2 lockout"
        );
        assert!(anon_groups
            .iter()
            .any(|g| g.get("type").and_then(|t| t.as_str()) == Some("not")));

        // 3) Smart Pseudo Elemental Resistance Auto-Grouping in `PriceCheckState::build` & SkillGem `quality` fix!
        let dual_res_clip = "Item Class: Boots\nRarity: Rare\nStorm Stride\nWrapped Sandals\n--------\nItem Level: 76\n--------\n+85 to maximum Life\n+32% to Fire Resistance\n+28% to Cold Resistance";
        let dual_res_item = parse_poe2_item(dual_res_clip, None);
        let mut pc_dual = PriceCheckState::build(
            dual_res_clip.to_string(),
            dual_res_item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &idx,
        );
        let rollup = pc_dual
            .stat_filters
            .iter()
            .find(|f| {
                f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_elemental_resistance")
            })
            .expect("must synthesize Total Ele Resist pseudo rollup when >=2 resists roll");
        assert!(rollup.enabled);
        assert_eq!(rollup.min_value, Some(48.0));
        // Individual Fire & Cold filters stay available unchecked in Smart, and flip on in Strict!
        assert!(pc_dual.stat_filters.iter().any(|f| {
            f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_fire_resistance") && !f.enabled
        }));
        pc_dual.apply_preset(FilterPreset::Strict);
        assert!(pc_dual.stat_filters.iter().any(|f| {
            f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_fire_resistance") && f.enabled
        }));
        assert!(pc_dual.stat_filters.iter().any(|f| {
            f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_elemental_resistance")
                && !f.enabled
        }));

        // SkillGem `quality` must serialize under `type_filters.filters.quality`, NOT `misc_filters`
        let mut gem_item = parse_poe2_item("Rarity: Gem\nSpark\n--------\nQuality: +20%", Some("Gem"));
        gem_item.category = ItemCategory::SkillGem;
        gem_item.gem_level = Some(20);
        gem_item.quality = Some(20);
        let pc_gem = PriceCheckState::build(
            String::new(),
            gem_item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &idx,
        );
        let gem_q = build_trade2_query_json(&pc_gem);
        assert_eq!(
            gem_q
                .pointer("/query/filters/type_filters/filters/quality/min")
                .and_then(|v| v.as_u64()),
            Some(20)
        );
        assert!(gem_q.pointer("/query/filters/misc_filters/filters/quality").is_none());
    }

    #[test]
    fn zero_http_multi_mode_sorting_normalized_currency_extended_tiers_and_outlier_intelligence() {
        // Live PoE2 league ratio: 1 div = 327 ex = 24.39 chaos (1 chaos ≈ 13.407 ex)
        let div_to_ex = 327.0;
        let div_to_chaos = 24.39;
        assert_eq!(listing_to_exalted(50.0, "ex", div_to_ex, div_to_chaos), 50.0);
        assert_eq!(listing_to_exalted(1.0, "div", div_to_ex, div_to_chaos), 327.0);
        let twenty_c_ex = listing_to_exalted(20.0, "c", div_to_ex, div_to_chaos);
        assert!(twenty_c_ex > 267.0 && twenty_c_ex < 269.0);

        // Verify `extended.mods` tier backfill (`P1`/`S2`), open prefix/suffix counts, & attribute requirements!
        let extended_entry = json!({
            "id": "ext_rare_1",
            "listing": {
                "fee": 8800,
                "indexed": "2026-12-25T15:00:00Z",
                "price": { "amount": 40, "currency": "exalted" },
                "account": { "name": "HonestSmith#100", "lastCharacterName": "HonestSmith", "online": {} }
            },
            "item": {
                "name": "Aegis Shell",
                "baseType": "Expert Hexer Robe",
                "rarity": "Rare",
                "ilvl": 81,
                "identified": true,
                "requirements": [
                    { "name": "Level", "values": [["65", 0]] },
                    { "name": "Int", "values": [["142", 0]] },
                    { "name": "Str", "values": [["48", 0]] }
                ],
                "extended": {
                    "ar": 120,
                    "es": 410,
                    "mods": {
                        "explicit": [
                            {
                                "name": "Resplendent",
                                "tier": "P1",
                                "magnitudes": [{ "hash": "explicit.stat_4052037485", "min": 90, "max": 110 }]
                            },
                            {
                                "name": "of the Magma",
                                "tier": "S1",
                                "magnitudes": [{ "hash": "explicit.stat_3372524247", "min": 41, "max": 45 }]
                            },
                            {
                                "name": "of the Glacier",
                                "tier": "S2",
                                "magnitudes": [{ "hash": "explicit.stat_4220027924", "min": 36, "max": 40 }]
                            }
                        ]
                    },
                    "hashes": {
                        "explicit": [
                            ["explicit.stat_4052037485", [0]],
                            ["explicit.stat_3372524247", [1]],
                            ["explicit.stat_4220027924", [2]]
                        ]
                    }
                },
                "explicitMods": [
                    "+102 to maximum Energy Shield",
                    "+44% to Fire Resistance",
                    "+38% to Cold Resistance"
                ]
            }
        });
        let parsed_ext = parse_trade2_fetch_entry(&extended_entry, div_to_ex, div_to_chaos).unwrap();
        assert_eq!(parsed_ext.explicit_mods[0].tier.as_deref(), Some("P1"));
        assert_eq!(parsed_ext.explicit_mods[1].tier.as_deref(), Some("S1"));
        assert_eq!(parsed_ext.explicit_mods[2].tier.as_deref(), Some("S2"));
        // 1 Prefix (`P1`) -> 2 open prefixes; 2 Suffixes (`S1`, `S2`) -> 1 open suffix!
        assert_eq!(parsed_ext.open_prefixes(), Some(2));
        assert_eq!(parsed_ext.open_suffixes(), Some(1));
        assert_eq!(parsed_ext.req_int(), Some(142));
        assert_eq!(parsed_ext.req_str(), Some(48));

        // Build mixed-currency + price-fixer bait pool to test Outlier Intelligence, Seller Collapse & 0-HTTP Re-Sorting!
        let now_ts = now_epoch_s() as i64;
        let mk_item = |id: &str,
                       seller: &str,
                       amt: f64,
                       cur: &str,
                       buyout: bool,
                       age_s: i64,
                       ele_res: f64,
                       dps: Option<f64>,
                       es: Option<u32>| {
            let mut sv = HashMap::new();
            sv.insert("pseudo.pseudo_total_elemental_resistance".to_string(), ele_res);
            sv.insert("pseudo.pseudo_total_life".to_string(), 90.0);
            TradeListing {
                id: id.to_string(),
                price_amount: amt,
                price_currency: cur.to_string(),
                price_div: listing_to_divines(amt, cur, div_to_ex, div_to_chaos),
                seller_ign: seller.to_string(),
                seller_account: format!("{seller}#0001"),
                indexed_ago: if age_s >= 86_400 {
                    format!("{}d", age_s / 86_400)
                } else {
                    format!("{}m", (age_s / 60).max(1))
                },
                indexed_epoch_s: Some(now_ts - age_s),
                instant_buyout: buyout,
                gold_fee: buyout.then_some(9500),
                dps,
                pdps: dps,
                energy_shield: es,
                stat_values: sv,
                ..TradeListing::default()
            }
        };

        let mut pool = vec![
            // Whisper-only price-fixer spamming 2 duplicate 2-ex bait listings (far below ~260-327 ex buyout market!)
            mk_item("bait_1", "FixerBot", 2.0, "ex", false, 3 * 86_400, 115.0, Some(390.0), Some(150)),
            mk_item("bait_2", "FixerBot", 2.0, "ex", false, 3 * 86_400, 115.0, Some(390.0), Some(150)),
            // Real listings in mixed currencies: 250 ex, 20 chaos (~268.1 ex), 1.0 div (327 ex), 340 ex
            mk_item("real_ex", "ExileOne", 250.0, "ex", true, 300, 110.0, Some(420.0), Some(280)),
            mk_item("real_chaos", "ExileTwo", 20.0, "c", true, 120, 125.0, Some(460.0), Some(420)),
            mk_item("real_div", "ExileThree", 1.0, "div", true, 60, 130.0, Some(510.0), Some(360)),
            mk_item("real_high", "ExileFour", 340.0, "ex", true, 900, 105.0, Some(380.0), Some(500)),
        ];

        // 1) Seller collapse removes duplicate `FixerBot` spam instantaneously
        let collapsed = collapse_listings_by_seller(&pool);
        assert_eq!(collapsed.len(), 5);

        // 2) Outlier annotation flags whisper-only `bait_1`/`bait_2` and leaves all 4 real buyouts clean!
        let reports = annotate_price_outliers(&mut pool, div_to_ex, div_to_chaos);
        assert_eq!(reports.iter().filter(|r| r.is_price_outlier).count(), 2);
        assert!(pool[0].is_price_outlier());
        assert!(pool[0]
            .outlier_reason()
            .as_deref()
            .is_some_and(|r| r.contains("Instant Buyout floor") || r.contains("price-fixer")));
        assert!(!pool[2].is_price_outlier());
        assert!(pool[2].outlier_reason().is_none());

        let est = compute_price_estimate(&pool, "exalted", div_to_ex, div_to_chaos).unwrap();
        assert!(est.price_fixer_suspected);
        assert_eq!(est.outlier_count, 2);
        assert!(est.fair_value_ex >= 255.0 && est.fair_value_ex <= 335.0);

        // 3) Tight cluster test: a genuine 92 ex undercut among 100-104 ex buyouts must NOT false-positive!
        let tight = vec![
            mk_item("t1", "S1", 92.0, "ex", true, 60, 90.0, None, None),
            mk_item("t2", "S2", 100.0, "ex", true, 120, 90.0, None, None),
            mk_item("t3", "S3", 100.0, "ex", true, 180, 90.0, None, None),
            mk_item("t4", "S4", 102.0, "ex", true, 240, 90.0, None, None),
            mk_item("t5", "S5", 104.0, "ex", true, 300, 90.0, None, None),
        ];
        let tight_rep = analyze_price_outliers(&tight, div_to_ex, div_to_chaos);
        assert!(tight_rep.iter().all(|r| !r.is_price_outlier));

        // 4) `<0.1ms` 0-HTTP Instant Re-Sorting across all 6 modes!
        let mut work = collapse_listings_by_seller(&pool);
        annotate_price_outliers(&mut work, div_to_ex, div_to_chaos);
        let weights = vec![SortStatWeight::new(
            "pseudo.pseudo_total_elemental_resistance",
            "+#% total Elemental Resistance",
            1.0,
        )];

        let t0 = Instant::now();
        // Normalized `PriceAsc`: 2 ex < 250 ex < 20 chaos (~268.1 ex) < 1 div (327 ex) < 340 ex!
        resort_listings_instant(&mut work, &MarketSort::PriceAsc, &[], div_to_ex, div_to_chaos);
        assert_eq!(
            work.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
            vec!["bait_1", "real_ex", "real_chaos", "real_div", "real_high"]
        );

        // Normalized `PriceDesc`
        resort_listings_instant(&mut work, &MarketSort::PriceDesc, &[], div_to_ex, div_to_chaos);
        assert_eq!(work[0].id, "real_high");
        assert_eq!(work[1].id, "real_div");
        assert_eq!(work[2].id, "real_chaos");

        // `BestValue` (`Weighted Score / Normalized Exalt Price`): deprioritizes flagged `bait_1` whisper fixer
        // so `real_chaos` (125 / 268.1 = 0.466/ex) & `real_ex` (110 / 250 = 0.440/ex) beat `real_div` (130 / 327 = 0.397/ex),
        // while `bait_1` is pushed to the bottom instead of hijacking rank #1!
        let bv_sort = MarketSort::best_value(weights.clone());
        resort_listings_instant(&mut work, &bv_sort, &[], div_to_ex, div_to_chaos);
        assert_eq!(work[0].id, "real_chaos");
        assert_eq!(work[1].id, "real_ex");
        assert_eq!(work[2].id, "real_div");
        assert_eq!(work.last().unwrap().id, "bait_1");
        assert!(work[0]
            .sort_badge(&bv_sort, &[])
            .is_some_and(|b| b.headline.ends_with("/ex") && b.is_value_metric));
        // Verify `real_div` (1.0 div @ live 327.0 ex/div -> 130 / 327 = 0.40/ex) uses stamped live
        // rates in both `sort_badge` and `sort_market_listings_locally` instead of hardcoded 300 ex/div (0.43/ex)!
        let div_badge = work[2]
            .sort_badge(&bv_sort, &[])
            .expect("div listing BestValue badge");
        assert_eq!(div_badge.headline, "0.40/ex");
        assert_eq!(
            work[2]
                .sort_badge_with_rates(&bv_sort, &[], 500.0, div_to_chaos)
                .expect("explicit rate BestValue badge")
                .headline,
            "0.26/ex"
        );
        let mut local_copy = work.clone();
        local_copy.reverse();
        sort_market_listings_locally(&mut local_copy, &bv_sort, &[]);
        assert_eq!(
            local_copy.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
            vec!["real_chaos", "real_ex", "real_div", "real_high", "bait_1"]
        );

        // `ScoreDesc`
        let sc_sort = MarketSort::score_desc(weights);
        resort_listings_instant(&mut work, &sc_sort, &[], div_to_ex, div_to_chaos);
        assert_eq!(work[0].id, "real_div");

        // `DpsDesc`
        resort_listings_instant(&mut work, &MarketSort::DpsDesc, &[], div_to_ex, div_to_chaos);
        assert_eq!(work[0].id, "real_div");
        assert_eq!(work[1].id, "real_chaos");

        // `DefenseDesc` (`real_high` has ES 500 -> highest combined EHP!)
        resort_listings_instant(&mut work, &MarketSort::DefenseDesc, &[], div_to_ex, div_to_chaos);
        assert_eq!(work[0].id, "real_high");
        assert!(work[0]
            .sort_badge(&MarketSort::DefenseDesc, &[])
            .is_some_and(|b| b.headline.starts_with("Def ")));

        // `NewestFirst` (`real_div` is 60s old -> freshest!)
        resort_listings_instant(&mut work, &MarketSort::NewestFirst, &[], div_to_ex, div_to_chaos);
        assert_eq!(work[0].id, "real_div");
        assert!(
            t0.elapsed() < Duration::from_millis(2),
            "6 full client-side re-sorts must finish in sub-millisecond time: {:?}",
            t0.elapsed()
        );
    }

    #[test]
    fn ttl_lru_cache_inflight_dedup_four_tier_rate_limits_and_security_invariants() {
        // 1) True LRU eviction + TTL expiry in `TtlLruCache`
        let mut cache = TtlLruCache::new(2, Duration::from_secs(10));
        let base_t = Instant::now();
        cache.insert_at("q1".to_string(), 100u32, base_t);
        cache.insert_at("q2".to_string(), 200u32, base_t + Duration::from_secs(1));
        // Touch `q1` so `q2` becomes least-recently-used
        assert_eq!(cache.get_at(&"q1".to_string(), base_t + Duration::from_secs(2)), Some(100));
        cache.insert_at("q3".to_string(), 300u32, base_t + Duration::from_secs(3));
        assert_eq!(cache.get_at(&"q2".to_string(), base_t + Duration::from_secs(3)), None);
        assert_eq!(cache.get_at(&"q1".to_string(), base_t + Duration::from_secs(3)), Some(100));
        assert_eq!(cache.get_at(&"q3".to_string(), base_t + Duration::from_secs(3)), Some(300));
        // TTL expiry
        assert_eq!(cache.get_at(&"q1".to_string(), base_t + Duration::from_secs(11)), None);

        // 2) Listing-ID cache serves `fetch_listings_batch_with_cache` with ZERO HTTP calls!
        {
            let mut lcache = global_listing_cache().lock().unwrap();
            let l1 = TradeListing {
                id: "cached_listing_alpha".to_string(),
                price_amount: 25.0,
                price_currency: "ex".to_string(),
                ..Default::default()
            };
            let l2 = TradeListing {
                id: "cached_listing_beta".to_string(),
                price_amount: 1.0,
                price_currency: "div".to_string(),
                ..Default::default()
            };
            lcache.insert(l1.id.clone(), l1);
            lcache.insert(l2.id.clone(), l2);
        }
        let dummy_agent = crate::actions::http_agent_builder()
            .timeout(Duration::from_millis(50))
            .build();
        let cached_batch = fetch_listings_batch_with_cache(
            &dummy_agent,
            "offline_qid",
            &[
                "cached_listing_beta".to_string(),
                "cached_listing_alpha".to_string(),
            ],
            300.0,
            25.0,
        )
        .expect("100% cached listing IDs must resolve offline with 0 HTTP calls");
        assert_eq!(cached_batch.len(), 2);
        assert_eq!(cached_batch[0].id, "cached_listing_beta");
        assert_eq!(cached_batch[0].price_div, 1.0);
        assert_eq!(cached_batch[1].id, "cached_listing_alpha");

        // 3) Multi-threaded `InFlightDeduplicator` coalesces 4 simultaneous identical searches into 1 call!
        let dedup = Arc::new(InFlightDeduplicator::new());
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let barrier = Arc::new(std::sync::Barrier::new(4));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let d = Arc::clone(&dedup);
            let c = Arc::clone(&calls);
            let b = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                b.wait();
                d.run_or_join("same_payload_key", || {
                    c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(35));
                    Ok(TradeSearchResult {
                        league: "Conquerors of Wraeclast".to_string(),
                        total_matches: 7,
                        query_id: "dedup_qid".to_string(),
                        trade_url: "https://www.pathofexile.com/trade2".to_string(),
                        listings: Vec::new(),
                        all_result_ids: Vec::new(),
                        fetched_count: 0,
                        estimate: None,
                        cached: false,
                        elapsed_ms: 35,
                        status_note: None,
                    })
                })
            }));
        }
        for h in handles {
            let res = h.join().unwrap().expect("dedup join must succeed");
            assert_eq!(res.query_id, "dedup_qid");
        }
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "4 concurrent identical queries must share a single network invocation"
        );

        // 4) 4-tier GGG rate-limit header soft ramp (75% / remaining <= 2) & IP+Account parsing
        let (soft_wait, soft_pen) = compute_ggg_rate_limit_wait(
            Some("5:10:60,15:60:300,30:300:1800,600:21600:3600"),
            Some("3:10:0,12:60:0,12:300:0,20:21600:0"),
            None,
        );
        assert!(
            soft_wait >= Duration::from_millis(800),
            "75%+ utilization must trigger smooth pre-429 soft ramp: {soft_wait:?}"
        );
        assert!(soft_pen.is_none());
        let status = current_trade_rate_limit_status();
        assert!(status.search_utilization_pct <= 100);

        // 5) Strict URL allowlist & cookie/token redaction security invariants
        assert!(is_allowed_trade_network_url(
            "https://www.pathofexile.com/api/trade2/search/poe2/Standard"
        ));
        assert!(is_allowed_trade_network_url("https://pathofexile.com/trade2"));
        assert!(is_allowed_trade_network_url("https://api.poe2scout.com/poe2/Leagues"));
        assert!(is_allowed_trade_network_url("https://poe2scout.com/economy"));
        assert!(is_allowed_trade_network_url(
            "https://poe.ninja/poe2/api/economy/exchange/current/overview?league=Standard&type=Currency"
        ));
        assert!(!is_allowed_trade_network_url(
            "http://www.pathofexile.com/api/trade2/search/poe2/Standard"
        ));
        assert!(!is_allowed_trade_network_url(
            "https://www.pathofexile.com@evil.example/api/trade2"
        ));
        assert!(!is_allowed_trade_network_url(
            "https://www.pathofexile.com:8443/api/trade2"
        ));
        assert!(!is_allowed_trade_network_url(
            "https://www.pathofexile.com/api/../admin"
        ));
        assert!(!is_allowed_trade_network_url("https://attacker.invalid/steal"));
        assert!(validate_outbound_trade_url("https://attacker.invalid/steal").is_err());
        assert_eq!(
            sanitize_trade_site_url("https://www.pathofexile.com/trade2/search/poe2/Standard/abc"),
            Some("https://www.pathofexile.com/trade2/search/poe2/Standard/abc".to_string())
        );
        assert_eq!(sanitize_trade_site_url("https://evil.example/trade2"), None);

        let leaky = "Transport failed: Cookie: POESESSID=9f8e7d6c5b4a3210deadbeefcafe1234; cf_clearance=AbCdEfGhIjKlMnOpQrStUvWxYz.123456-789\r\n{\"hideout_token\":\"eyJhbGciOiJIUzI1NiJ9.eyJsaXN0aW5nIjoiMTIzIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c\"}";
        let scrubbed = sanitize_trade_error_text(leaky);
        assert!(!scrubbed.contains("9f8e7d6c5b4a3210deadbeefcafe1234"));
        assert!(!scrubbed.contains("AbCdEfGhIjKlMnOpQrStUvWxYz"));
        assert!(!scrubbed.contains("SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c"));
        let friendly_err = format_friendly_trade_error(None, None, leaky);
        assert!(!friendly_err.contains("9f8e7d6c5b4a3210deadbeefcafe1234"));
        assert!(!friendly_err.contains("POESESSID"));
        assert!(!friendly_err.contains("cf_clearance"));

        // 6) `poe.ninja` PoE2 Currency Exchange fallback parser
        let ninja_sample = json!({
            "core": {
                "items": [
                    { "id": "divine", "name": "Divine Orb" },
                    { "id": "alch", "name": "Orb of Alchemy" }
                ],
                "rates": { "exalted": 327.0, "chaos": 24.39 }
            },
            "lines": [
                {
                    "id": "alch",
                    "primaryValue": 0.003668,
                    "volumePrimaryValue": 417.6,
                    "maxVolumeCurrency": "chaos",
                    "maxVolumeRate": 11.18,
                    "sparkline": { "totalChange": 19.08, "data": [17.2, 19.08] }
                }
            ]
        });
        let ninja_db = parse_poe_ninja_currency_overview_json("Standard", &ninja_sample);
        assert_eq!(ninja_db.divine_to_exalted, 327.0);
        assert_eq!(ninja_db.divine_to_chaos, 24.39);
        assert_eq!(ninja_db.items.len(), 1);
        assert_eq!(ninja_db.items[0].name, "Orb of Alchemy");
    }

    #[test]
    #[ignore]
    fn live_icon_resolution_smoke_for_ocr_magic_and_static_items() {
        let mut client = TradeClient::new();
        client.ensure_static_icons();
        client.ensure_item_catalog();
        assert!(client.static_icons.len() > 200, "expected static icons loaded");
        assert!(client.item_catalog.bases_lower.len() > 500, "expected item catalog loaded");

        let cases = [
            ("RUSTED GREATHELM", Some("RUSTED GREATHELM"), "Normal"),
            ("HARDWOOD TARGE — TARGE", Some("HARDWOOD TARGE — TARGE"), "Magic"),
            ("VA, OBLIVION SPARK D — NG ROUGH GREAVES", Some("NG ROUGH GREAVES"), "Rare"),
            ("Hale Torn Gloves of Success", Some("Hale Torn Gloves of Success"), "Magic"),
            ("Divine Orb", Some("Divine Orb"), "Currency"),
            ("Lesser Desert Rune", Some("Lesser Desert Rune"), "Currency"),
        ];
        for (name, base, rarity) in cases {
            let mut item = parse_poe2_item(name, Some(rarity));
            item.name = name.to_string();
            item.base_type = base.map(|s| s.to_string());
            item.rarity = rarity.to_string();
            let key = icon_cache_key(&item);
            let bytes = client
                .fetch_exact_item_icon_bytes("Conquerors of Wraeclast", &key, &item)
                .unwrap_or_else(|| panic!("expected real PNG icon for {name} (base={base:?})"));
            assert!(is_valid_png_bytes(&bytes), "invalid PNG for {name}");
            eprintln!("[LIVE ICON OK] {name} -> key={key} ({} bytes)", bytes.len());
        }
    }

    #[test]
    fn woe_wrap_ornate_plate_resolves_local_armour_implicit_regen_and_never_queries_rage_regen() {
        let mut idx = HashMap::new();
        // Realistic live PoE2 Trade2 stat catalog entries (both global and (Local) pairs!)
        idx.insert("pseudo:+# total maximum life".into(), "pseudo.pseudo_total_life".into());
        idx.insert("pseudo:+#% total elemental resistance".into(), "pseudo.pseudo_total_elemental_resistance".into());
        idx.insert("pseudo:+#% total to fire resistance".into(), "pseudo.pseudo_total_fire_resistance".into());
        idx.insert("pseudo:+#% total to lightning resistance".into(), "pseudo.pseudo_total_lightning_resistance".into());
        idx.insert("pseudo:+# total to strength".into(), "pseudo.pseudo_total_strength".into());
        idx.insert("explicit:#% increased armour".into(), "explicit.stat_2866361420".into());
        idx.insert("explicit:#% increased armour (local)".into(), "explicit.stat_1062208444".into());
        idx.insert("explicit:# to armour".into(), "explicit.stat_809229260".into());
        idx.insert("explicit:# to armour (local)".into(), "explicit.stat_3484657501".into());
        idx.insert("explicit:#% increased evasion rating".into(), "explicit.stat_2106365538".into());
        idx.insert("explicit:#% increased evasion rating (local)".into(), "explicit.stat_124859000".into());
        idx.insert("explicit:# to evasion rating".into(), "explicit.stat_2144192055".into());
        idx.insert("explicit:# to evasion rating (local)".into(), "explicit.stat_53045048".into());
        idx.insert("explicit:# to maximum energy shield".into(), "explicit.stat_3489782002".into());
        idx.insert("explicit:# to maximum energy shield (local)".into(), "explicit.stat_4052037485".into());
        idx.insert("explicit:#% increased attack speed".into(), "explicit.stat_681332047".into());
        idx.insert("explicit:#% increased attack speed (local)".into(), "explicit.stat_210067635".into());
        idx.insert("explicit:# to accuracy rating".into(), "explicit.stat_803737631".into());
        idx.insert("explicit:# to accuracy rating (local)".into(), "explicit.stat_691932474".into());
        idx.insert("explicit:#% increased block chance".into(), "explicit.stat_4147897060".into());
        idx.insert("explicit:#% increased block chance (local)".into(), "explicit.stat_2481353198".into());
        idx.insert("explicit:# life regeneration per second".into(), "explicit.stat_3325883026".into());
        idx.insert("explicit:regenerate # rage per second".into(), "explicit.stat_2853314994".into());
        idx.insert("explicit:regenerate #% of maximum life per second".into(), "explicit.stat_836936635".into());
        idx.insert("implicit:regenerate #% of maximum life per second".into(), "implicit.stat_836936635".into());
        idx.insert("explicit:# to level of all skills".into(), "explicit.stat_4283407333".into());
        idx.insert("explicit:# to level of all spell skills".into(), "explicit.stat_124131830".into());
        idx.insert("explicit:# to level of all lightning spell skills".into(), "explicit.stat_1545858329".into());
        idx.insert("explicit:# to # physical thorns damage".into(), "explicit.stat_2881298780".into());

        // 1) Exact Woe Wrap — Ornate Plate (Ctrl+Alt+C advanced copy with `{ Implicit Modifier }`)
        let woe_wrap_raw = "\
Item Class: Body Armours
Rarity: Rare
Woe Wrap
Ornate Plate
--------
Quality: +7% (augmented)
Armour: 840 (augmented)
--------
Item Level: 79
--------
{ Implicit Modifier — Life }
Regenerate 1.67(1.5-2.5)% of Maximum Life per second
--------
{ Prefix Modifier \"Virile\" (Tier: 6) }
+107(100-119) to maximum Life
{ Prefix Modifier \"Encased\" (Tier: 5) }
+163(160-190) to Armour
{ Prefix Modifier \"Thickened\" (Tier: 4) }
85(80-91)% increased Armour
{ Suffix Modifier \"of the Gorilla\" (Tier: 2) }
+50(45-50) to Strength
{ Suffix Modifier \"of the Drake\" (Tier: 4) }
+26(25-29)% to Fire Resistance
{ Suffix Modifier \"of the Lightning\" (Tier: 4) }
+23(21-25)% to Lightning Resistance";

        let item = parse_poe2_item(woe_wrap_raw, None);
        assert_eq!(item.effective_life(), 207.0);
        assert_eq!(item.total_ele_res(), 49.0);
        let mut pc = PriceCheckState::build(
            woe_wrap_raw.to_string(),
            item,
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &idx,
        );

        // Must NEVER emit flat `Life Regen/s` or `Regenerate # Rage per second` (`stat_2853314994`)!
        assert!(
            !pc.stat_filters
                .iter()
                .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_2853314994")
                    || f.label.contains("Life Regen/s")),
            "Woe Wrap must never generate Rage regen or flat Life Regen/s: {:?}",
            pc.stat_filters
        );
        // Local armour mods MUST resolve to `(Local)` Trade2 IDs, NEVER global 0-hit IDs!
        let inc_ar = pc
            .stat_filters
            .iter()
            .find(|f| f.label.contains("85%"))
            .expect("85% inc Armour filter present");
        assert_eq!(
            inc_ar.trade_stat_id.as_deref(),
            Some("explicit.stat_1062208444"),
            "Body Armour % Armour must use (Local) stat_1062208444"
        );
        assert!(!inc_ar.enabled, "Smart default should not lock local armour affix");

        let flat_ar = pc
            .stat_filters
            .iter()
            .find(|f| f.label.contains("+163"))
            .expect("+163 to Armour filter present");
        assert_eq!(
            flat_ar.trade_stat_id.as_deref(),
            Some("explicit.stat_3484657501"),
            "Body Armour flat Armour must use (Local) stat_3484657501"
        );
        assert!(!flat_ar.enabled);

        // Ornate Plate implicit MUST resolve to `implicit.stat_836936635` with `[Imp]` label and stay unchecked!
        let imp_regen = pc
            .stat_filters
            .iter()
            .find(|f| f.trade_stat_id.as_deref() == Some("implicit.stat_836936635"))
            .expect("Ornate Plate % Max Life regen must resolve to implicit.stat_836936635");
        assert!(imp_regen.label.starts_with("[Imp]"));
        assert!(!imp_regen.enabled);

        // Clicking Smart preset must enable ONLY high-value Life + Total Ele Resist, never `[Imp]` or local armour!
        pc.apply_preset(FilterPreset::Smart);
        let smart_ids: Vec<&str> = pc
            .stat_filters
            .iter()
            .filter(|f| f.enabled)
            .filter_map(|f| f.trade_stat_id.as_deref())
            .collect();
        assert_eq!(
            smart_ids,
            vec![
                "pseudo.pseudo_total_elemental_resistance",
                "pseudo.pseudo_total_life"
            ]
        );

        // Progressive 1-click `broaden_filters()` relaxes iLvl -> status -> currency -> >2 mods -> mins -> clear!
        pc.apply_preset(FilterPreset::Strict);
        pc.status = MarketStatusFilter::InstantBuyout;
        pc.price_currency = "divine".to_string();
        assert!(pc.broaden_filters().unwrap().contains("iLvl"));
        assert!(!pc.filter_ilvl);
        assert!(pc.broaden_filters().unwrap().contains("Buyout + In Person"));
        assert_eq!(pc.status, MarketStatusFilter::Available);
        assert!(pc.broaden_filters().unwrap().contains("currency"));
        assert_eq!(pc.price_currency, "any");
        assert!(pc.broaden_filters().unwrap().contains("top 2"));
        assert_eq!(pc.stat_filters.iter().filter(|f| f.enabled).count(), 2);

        // 2) True flat Life Regeneration per second resolves to `explicit.stat_3325883026`, NEVER Rage regen!
        let flat_regen_raw = "Item Class: Belts\nRarity: Rare\nVital Bind\nHeavy Belt\n--------\nItem Level: 70\n--------\n18.5 Life Regeneration per second";
        let pc_regen = PriceCheckState::build(
            flat_regen_raw.to_string(),
            parse_poe2_item(flat_regen_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        assert_eq!(
            pc_regen.stat_filters[0].trade_stat_id.as_deref(),
            Some("explicit.stat_3325883026")
        );

        // 3) Jewellery flat Armour resolves to GLOBAL `explicit.stat_809229260`, NOT (Local)!
        let ring_raw = "Item Class: Rings\nRarity: Rare\nIron Loop\nIron Ring\n--------\nItem Level: 70\n--------\n+120 to Armour";
        let pc_ring = PriceCheckState::build(
            ring_raw.to_string(),
            parse_poe2_item(ring_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        assert!(pc_ring
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_809229260")));

        // 4) Weapon Attack Speed & Accuracy resolve to `(Local)`, whereas Gloves Attack Speed resolves to global!
        let sword_raw = "Item Class: Two Hand Swords\nRarity: Rare\nEdge\nBroad Greatsword\n--------\nPhysical Damage: 80-120\nAttacks per Second: 1.50\n--------\nItem Level: 75\n--------\n18% increased Attack Speed\n+220 to Accuracy Rating";
        let pc_sword = PriceCheckState::build(
            sword_raw.to_string(),
            parse_poe2_item(sword_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        assert!(pc_sword
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_210067635")));
        assert!(pc_sword
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_691932474")));

        let gloves_raw = "Item Class: Gloves\nRarity: Rare\nSwift Grip\nVelvet Gloves\n--------\nItem Level: 75\n--------\n14% increased Attack Speed";
        let pc_gloves = PriceCheckState::build(
            gloves_raw.to_string(),
            parse_poe2_item(gloves_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        assert!(pc_gloves
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_681332047")));

        // 5) Wand `+4 to Level of all Lightning Spell Skills` resolves to exact stat ID & auto-enables!
        let wand_raw = "Item Class: Wands\nRarity: Rare\nStorm Rod\nAttuned Wand\n--------\nItem Level: 81\n--------\n+4 to Level of all Lightning Spell Skills";
        let pc_wand = PriceCheckState::build(
            wand_raw.to_string(),
            parse_poe2_item(wand_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        let wand_skill = pc_wand
            .stat_filters
            .iter()
            .find(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_1545858329"))
            .expect("Wand must map to exact Lightning Spell Skills ID, NOT All Skills!");
        assert!(wand_skill.enabled);

        // 6) Shield local Block chance resolves to `(Local)` `explicit.stat_2481353198`!
        let shield_raw = "Item Class: Shields\nRarity: Rare\nAegis\nTower Shield\n--------\nBlock chance: 32%\n--------\nItem Level: 75\n--------\n25% increased Block chance";
        let pc_shield = PriceCheckState::build(
            shield_raw.to_string(),
            parse_poe2_item(shield_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        assert!(pc_shield
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_2481353198")));

        // 7) Partial `hydrate_missing_stat_ids` preserves user custom stat & fills missing IDs in-place
        let mut partial_pc = PriceCheckState::build(
            wand_raw.to_string(),
            parse_poe2_item(wand_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &HashMap::new(),
        );
        partial_pc.add_custom_stat(
            "pseudo.pseudo_total_life".into(),
            "PSEUDO",
            "+# total maximum Life".into(),
        );
        assert!(partial_pc.hydrate_missing_stat_ids(&idx));
        assert!(partial_pc
            .stat_filters
            .iter()
            .any(|f| f.is_custom && f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_life")));
        assert!(partial_pc
            .stat_filters
            .iter()
            .any(|f| f.trade_stat_id.as_deref() == Some("explicit.stat_1545858329")));

        // 8) Waystone Tier & `Superior` Unique base_type cleanup in `build_trade2_query_json`
        let waystone_raw = "Item Class: Waystones\nRarity: Rare\nBlighted Path\nWaystone (Tier 15)\n--------\nItem Level: 80";
        let pc_ws = PriceCheckState::build(
            waystone_raw.to_string(),
            parse_poe2_item(waystone_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        let ws_json = build_trade2_query_json(&pc_ws);
        assert_eq!(
            ws_json.pointer("/query/type").and_then(|v| v.as_str()),
            Some("Waystone (Tier 15)")
        );

        let sup_uniq_raw = "Item Class: Helmets\nRarity: Unique\nAtziri's Disdain\nSuperior Gold Circlet\n--------\nItem Level: 80";
        let pc_su = PriceCheckState::build(
            sup_uniq_raw.to_string(),
            parse_poe2_item(sup_uniq_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        let su_json = build_trade2_query_json(&pc_su);
        assert_eq!(
            su_json.pointer("/query/type").and_then(|v| v.as_str()),
            Some("Gold Circlet")
        );
    }

    #[test]
    fn shorthand_preserves_real_poe2_item_names_fixes_thorns_and_pigeonholes_weight_lowering() {
        let mut idx = HashMap::new();
        idx.insert("explicit:# to # physical thorns damage".into(), "explicit.stat_2881298780".into());
        idx.insert("explicit:#% increased attack speed (local)".into(), "explicit.stat_210067635".into());
        idx.insert("explicit:#% increased attack speed".into(), "explicit.stat_681332047".into());
        idx.insert("pseudo:+# total maximum life".into(), "pseudo.pseudo_total_life".into());
        idx.insert("pseudo:+# total maximum energy shield".into(), "pseudo.pseudo_total_energy_shield".into());

        // Real PoE2 item names that MUST NOT be mangled even when `catalog == None`!
        let intact_names = [
            "Waystone (Tier 15)",
            "Ring Mail",
            "Ring Flail",
            "Body Rune",
            "Greater Body Rune",
            "Essence of the Body",
            "Perfect Essence of the Body",
            "Shield Charge",
            "Shield Wall",
            "Spear of Solaris",
            "Practical Magic",
            "Belt of the Deceiver",
        ];
        for name in intact_names {
            let p = parse_market_shorthand(name, &idx, None);
            assert_eq!(p.leftover_text, name, "item name must stay intact: {name}");
            assert_eq!(p.category, None, "item name must not set wrong category: {name}");
            assert_eq!(p.rarity, None, "item name must not set wrong rarity: {name}");
        }

        // `!thorns` fallback must resolve to Physical Thorns (`stat_2881298780`), NEVER Chill Duration (`stat_3485067555`)!
        let thorns_empty = parse_market_shorthand("!thorns", &HashMap::new(), None);
        assert_eq!(thorns_empty.excluded_stats[0].0, "explicit.stat_2881298780");

        // Weapon shorthand `bow as 15` uses `(Local)` Attack Speed (`stat_210067635`),
        // whereas `gloves as 15` uses global Attack Speed (`stat_681332047`)!
        let bow_as = parse_market_shorthand("bow as 15", &idx, None);
        assert_eq!(bow_as.stat_filters[0].0, "explicit.stat_210067635");
        let gloves_as = parse_market_shorthand("gloves as 15", &idx, None);
        assert_eq!(gloves_as.stat_filters[0].0, "explicit.stat_681332047");

        // `>=10ex` sets `min_price = 10` and `max_price_currency = exalted` WITHOUT fake `max_price = 0`!
        let mut mq_min = MarketSearchQuery::default_for("Conquerors of Wraeclast".into(), "exalted".into(), None);
        mq_min.apply_shorthand_query("belt >=10ex", &idx, None);
        assert_eq!(mq_min.min_price, Some(10.0));
        assert_eq!(mq_min.max_price, None);
        assert_eq!(mq_min.max_price_currency, "exalted");

        // Pigeonhole Principle lossless lower bound on lowered `SmartStatPreset::EffectiveLife` (threshold 100, 2 stats -> >=50 each!)
        let mut mq_w = MarketSearchQuery::default_for("Conquerors of Wraeclast".into(), "exalted".into(), None);
        mq_w.apply_smart_stat_preset(SmartStatPreset::EffectiveLife, &idx, Some(100.0), true);
        let anon_body = build_market_search_json_with_options(&mq_w, &idx, None, false);
        let count_grp = anon_body
            .pointer("/query/stats")
            .and_then(|v| v.as_array())
            .unwrap()
            .iter()
            .find(|g| g.get("type").and_then(|t| t.as_str()) == Some("count"))
            .expect("lowered count group present");
        assert_eq!(count_grp.pointer("/value/min").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(
            count_grp.pointer("/filters/0/value/min").and_then(|v| v.as_f64()),
            Some(50.0)
        );
        assert_eq!(
            count_grp.pointer("/filters/1/value/min").and_then(|v| v.as_f64()),
            Some(50.0)
        );
    }

    #[test]
    #[ignore]
    fn live_trade2_woe_wrap_and_market_search_smoke() {
        let mut client = TradeClient::new();
        client.ensure_stat_index();
        client.ensure_item_catalog();
        assert!(!client.stat_index.is_empty(), "stat_index must load live");

        // 1) Exact Woe Wrap — Ornate Plate (Smart preset AND full local armour + implicit regen + iLvl 79!)
        let woe_wrap_raw = "\
Item Class: Body Armours
Rarity: Rare
Woe Wrap
Ornate Plate
--------
Quality: +7% (augmented)
Armour: 840 (augmented)
--------
Item Level: 79
--------
{ Implicit Modifier — Life }
Regenerate 1.67(1.5-2.5)% of Maximum Life per second
--------
{ Prefix Modifier \"Encased\" (Tier: 5) }
+163(160-190) to Armour
{ Prefix Modifier \"Thickened\" (Tier: 4) }
85(80-91)% increased Armour
{ Suffix Modifier \"of the Lightning\" (Tier: 4) }
+23(21-25)% to Lightning Resistance";

        let mut pc = PriceCheckState::build(
            woe_wrap_raw.to_string(),
            parse_poe2_item(woe_wrap_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &client.stat_index,
        );
        // Enable ALL 4 Woe Wrap filters + iLvl 79 (exact screenshot stress test, now with fixed IDs!)
        pc.filter_ilvl = true;
        for f in &mut pc.stat_filters {
            f.enabled = true;
        }
        let ww_res = client.search_trade(&pc).expect("Woe Wrap live Price Check must succeed");
        eprintln!(
            "[LIVE WOE WRAP] total_matches={}, listings={}, first={:?}",
            ww_res.total_matches,
            ww_res.listings.len(),
            ww_res.listings.first().map(|l| (l.display_title(), l.price_label()))
        );
        assert!(ww_res.total_matches > 0 && !ww_res.listings.is_empty());

        // 2) Market Search: Unique (`Ingenuity`)
        let mut mq_u = MarketSearchQuery::default_for("Conquerors of Wraeclast".into(), "exalted".into(), None);
        mq_u.apply_shorthand_query("Ingenuity", &client.stat_index, Some(&client.item_catalog));
        let u_res = client.search_market(&mq_u).expect("Unique Market search must succeed");
        eprintln!("[LIVE UNIQUE] Ingenuity total={}, listings={}", u_res.total_matches, u_res.listings.len());
        assert!(u_res.total_matches > 0 && !u_res.listings.is_empty());

        // 3) Market Search: Waystone (Tier 15) (previously mangled by shorthand!)
        let mut mq_ws = MarketSearchQuery::default_for("Conquerors of Wraeclast".into(), "exalted".into(), None);
        mq_ws.apply_shorthand_query("Waystone (Tier 15)", &client.stat_index, None);
        let ws_res = client.search_market(&mq_ws).expect("Waystone Market search must succeed");
        eprintln!("[LIVE WAYSTONE] total={}, listings={}", ws_res.total_matches, ws_res.listings.len());
        assert!(ws_res.total_matches > 0 && !ws_res.listings.is_empty());

        // 4) Market Search: Shorthand Rare (`belt life 80 res 60 <=50ex`)
        let mut mq_sh = MarketSearchQuery::default_for("Conquerors of Wraeclast".into(), "exalted".into(), None);
        mq_sh.apply_shorthand_query("belt life 80 res 60 <=50ex", &client.stat_index, Some(&client.item_catalog));
        let sh_res = client.search_market(&mq_sh).expect("Shorthand Market search must succeed");
        eprintln!("[LIVE SHORTHAND] total={}, listings={}", sh_res.total_matches, sh_res.listings.len());
        assert!(sh_res.total_matches > 0 && !sh_res.listings.is_empty());

        // 5) Market Search: SmartStatPreset::EffectiveLife (previously wiped to 0 by local filter!)
        let mut mq_sp = MarketSearchQuery::default_for("Conquerors of Wraeclast".into(), "exalted".into(), None);
        mq_sp.category = MarketCategory::BodyArmour;
        mq_sp.apply_smart_stat_preset(SmartStatPreset::EffectiveLife, &client.stat_index, None, true);
        let sp_res = client.search_market(&mq_sp).expect("SmartStatPreset EffectiveLife must succeed");
        eprintln!("[LIVE SMART PRESET] total={}, listings={}", sp_res.total_matches, sp_res.listings.len());
        assert!(sp_res.total_matches > 0 && !sp_res.listings.is_empty());
    }

    #[test]
    fn hydrates_roll_range_percentiles_and_tier_perfection_badges_from_fetch_magnitudes() {
        let entry = json!({
            "id": "roll_test_1",
            "listing": {
                "indexed": "2026-12-30T10:00:00Z",
                "price": { "amount": 25.0, "currency": "exalted" },
                "account": { "name": "Crafter#111", "lastCharacterName": "CrafterIGN", "online": {} },
                "fee": 4200
            },
            "item": {
                "name": "Storm Band",
                "baseType": "Ruby Ring",
                "rarity": "Rare",
                "ilvl": 82,
                "identified": true,
                "explicitMods": [
                    "+78 to maximum Life",
                    "+45% to Fire Resistance"
                ],
                "implicitMods": [
                    "+29% to Fire Resistance"
                ],
                "extended": {
                    "hashes": {
                        "explicit": [
                            ["explicit.stat_3299347043", [0]],
                            ["explicit.stat_3372524247", [1]]
                        ],
                        "implicit": [
                            ["implicit.stat_3372524247", [0]]
                        ]
                    },
                    "mods": {
                        "explicit": [
                            {
                                "tier": "P1",
                                "magnitudes": [{ "hash": "explicit.stat_3299347043", "min": "70", "max": "79" }]
                            },
                            {
                                "tier": "S1",
                                "magnitudes": [{ "hash": "explicit.stat_3372524247", "min": 41, "max": 45 }]
                            }
                        ],
                        "implicit": [
                            {
                                "magnitudes": [{ "hash": "implicit.stat_3372524247", "min": "20", "max": "30" }]
                            }
                        ]
                    }
                }
            }
        });
        let listing = parse_trade2_fetch_entry(&entry, 300.0, 25.0).expect("parsed listing");
        assert_eq!(listing.explicit_mods.len(), 2);

        // Life: 78 in [70, 79] -> 8/9 = 89%, P1 -> "P1 · 89%" & is_top_roll = true (P1!)
        let life_mod = &listing.explicit_mods[0];
        let life_meta = listing.mod_roll_meta(life_mod).expect("life roll meta");
        assert_eq!(life_meta.roll_min, Some(70.0));
        assert_eq!(life_meta.roll_max, Some(79.0));
        assert_eq!(life_meta.roll_pct, Some(89));
        assert_eq!(
            listing.mod_tier_perfection_badge(life_mod).as_deref(),
            Some("P1 · 89%")
        );
        assert!(listing.is_mod_top_roll(life_mod));

        // Fire Res: 45 in [41, 45] (numeric min/max!) -> 100%, S1 -> "S1 · 100%"
        let fire_mod = &listing.explicit_mods[1];
        let fire_meta = listing.mod_roll_meta(fire_mod).expect("fire roll meta");
        assert_eq!(fire_meta.roll_pct, Some(100));
        assert_eq!(
            listing.mod_tier_perfection_badge(fire_mod).as_deref(),
            Some("S1 · 100%")
        );
        assert!(listing.is_mod_top_roll(fire_mod));

        // Implicit without tier: 29 in [20, 30] -> 90% -> "90%" & is_top_roll = true!
        let imp_mod = &listing.implicit_mods[0];
        assert_eq!(
            listing.mod_tier_perfection_badge(imp_mod).as_deref(),
            Some("90%")
        );
        assert!(listing.is_mod_top_roll(imp_mod));
    }

    #[test]
    fn price_check_potential_toggle_tablet_presets_and_alva_quote() {
        let mut idx = StatIndex::new();
        idx.insert("implicit:# maps in range are irradiated".into(), "implicit.stat_irrad".into());
        idx.insert("explicit:#% increased quantity of items found in your maps".into(), "explicit.stat_quant".into());
        idx.insert("explicit:maps in range contain # additional breach".into(), "explicit.stat_breach".into());
        idx.insert("explicit:#% increased rarity of items found in your maps".into(), "explicit.stat_rarity".into());
        idx.insert("explicit:#% increased pack size".into(), "explicit.stat_pack".into());
        idx.insert("explicit:#% increased physical damage".into(), "explicit.stat_phys".into());

        // 1) Toggle Match Potential DPS shifts weapon filter from current 85% to potential 85% & restores
        let sword_raw = "\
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
        let mut pc_sword = PriceCheckState::build(
            sword_raw.into(),
            parse_poe2_item(sword_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        let pot = pc_sword.normalized_potential.as_ref().expect("potential");
        assert!(pot.has_headroom);
        let base_min = pc_sword.min_dps.expect("base min dps");
        assert!(base_min < 280.0);
        assert!(pc_sword.toggle_match_potential_dps());
        let pot_min = pc_sword.min_dps.expect("potential min dps");
        assert!(pot_min >= 380.0, "expected ~391 min DPS, got {pot_min}");
        assert!(!pc_sword.toggle_match_potential_dps());
        assert_eq!(pc_sword.min_dps, Some(base_min));

        // 2) Precursor Tablet smart presets auto-enable Breach, Irradiated, Quantity at -15% min roll!
        let tablet_raw = "\
Item Class: Tablets
Rarity: Magic
Breach Precursor Tablet
--------
Item Level: 79
--------
6 Maps in Range are Irradiated (implicit)
--------
Maps in Range contain 2 additional Breaches
20% increased Quantity of Items found in your Maps";
        let pc_tab = PriceCheckState::build(
            tablet_raw.into(),
            parse_poe2_item(tablet_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        let enabled_tabs: Vec<&TradeStatFilter> =
            pc_tab.stat_filters.iter().filter(|f| f.enabled).collect();
        assert!(
            enabled_tabs.len() >= 2,
            "Tablet mods must auto-enable in Smart mode, got {:?}",
            pc_tab.stat_filters
        );
        let quant = pc_tab
            .stat_filters
            .iter()
            .find(|f| f.label.to_ascii_lowercase().contains("quantity"))
            .expect("quantity filter");
        assert!(quant.enabled);
        assert_eq!(quant.min_value, Some(17.0)); // 20 * 0.85 = 17

        // Waystone tier filter serialized into map_filters.map_tier.min
        let ws_raw = "\
Item Class: Waystones
Rarity: Rare
Grim Path
Waystone (Tier 15)
--------
Waystone Tier: 15
Item Level: 80
--------
30% increased Pack Size
80% increased Rarity of Items found in your Maps";
        let pc_ws = PriceCheckState::build(
            ws_raw.into(),
            parse_poe2_item(ws_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        assert_eq!(pc_ws.waystone_tier, Some(15));
        assert!(pc_ws.filter_waystone_tier);
        let ws_q = build_trade2_query_json(&pc_ws);
        assert_eq!(
            ws_q.pointer("/query/filters/map_filters/filters/map_tier/min")
                .and_then(|v| v.as_u64()),
            Some(15)
        );
        assert!(pc_ws
            .stat_filters
            .iter()
            .any(|f| f.enabled && f.label.to_ascii_lowercase().contains("pack size")));

        // 3) Alva Currency Exchange dual-quote, stack multipliers (1, 10, 14, 20) & Gold fee
        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".into(),
            fetched_epoch_s: now_epoch_s(),
            divine_to_exalted: 300.0,
            divine_to_chaos: 25.0,
            items: vec![EconomyItem {
                name: "Chaos Orb".into(),
                category: "Currency".into(),
                variant: None,
                primary_value_div: 0.04, // 12 ex
                volume_div: 450.0,
                max_volume_currency: "exalted".into(),
                max_volume_rate: 12.0,
                sparkline_change: 4.5,
                sparkline: vec![1.0, 1.04],
            }],
        };
        let chaos_raw = "Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n--------\nStack Size: 14/20";
        let mut pc_cur = PriceCheckState::build(
            chaos_raw.into(),
            parse_poe2_item(chaos_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            Some(&eco),
            &idx,
        );
        assert_eq!(pc_cur.alva_stack_qty, 1);
        assert_eq!(pc_cur.alva_stack_presets(), vec![1, 10, 14, 20]);
        let q1 = pc_cur.alva_quote(Some(&eco)).expect("alva quote 1x");
        assert!(q1.is_high_liquidity);
        assert_eq!(q1.est_gold_fee, 350);
        assert_eq!(pc_cur.cycle_alva_stack_qty(), 10);
        let q10 = pc_cur.alva_quote(Some(&eco)).expect("alva quote 10x");
        assert_eq!(q10.stack_qty, 10);
        assert_eq!(q10.est_gold_fee, 3500);
        assert!(q10.total_price_label.starts_with("10× ="));
        assert_eq!(pc_cur.cycle_alva_stack_qty(), 14);
        pc_cur.set_alva_stack_qty(20);
        assert_eq!(pc_cur.alva_stack_qty, 20);
    }

    #[test]
    fn multi_listing_lowball_cluster_muted_sellers_live_watch_dedup_and_merchant_valuation() {
        let make = |id: &str, acct: &str, price_ex: f64, buyout: bool| TradeListing {
            id: id.into(),
            price_amount: price_ex,
            price_currency: "ex".into(),
            price_div: price_ex / 300.0,
            seller_account: acct.into(),
            seller_ign: acct.into(),
            instant_buyout: buyout,
            item_name: format!("Item {id}"),
            ..Default::default()
        };
        let mut listings = vec![
            make("b1", "PriceFixer#1", 10.0, false),
            make("b2", "PriceFixer#1", 11.0, false),
            make("b3", "PriceFixer#1", 12.0, false),
            make("ok1", "FairSellerA#1", 50.0, true),
            make("ok2", "FairSellerB#2", 52.0, true),
            make("ok3", "FairSellerC#3", 55.0, true),
            make("ok4", "FairSellerD#4", 58.0, true),
        ];
        let outliers = annotate_price_outliers(&mut listings, 300.0, 25.0);
        assert!(outliers[0].is_price_outlier);
        let reason = outliers[0].outlier_reason.as_deref().unwrap_or("");
        assert!(
            reason.contains("3x lowball listings from 1 acct"),
            "expected cluster warning, got: {reason}"
        );
        assert!(listings[0]
            .outlier_reason()
            .unwrap_or_default()
            .contains("3x lowball listings from 1 acct"));
        assert!(!outliers[3].is_price_outlier);

        // Local seller mute filters out all PriceFixer#1 listings case-insensitively
        let filtered = filter_muted_listings(&listings, &["pricefixer#1".to_string()]);
        assert_eq!(filtered.len(), 4);

        // Live watch ID dedup caps at 5 newest and returns only unseen IDs
        let mut watch = crate::widgets::LiveSearchWatch {
            id: "w1".into(),
            label: "Boots".into(),
            query: crate::widgets::SavedMarketSearch::default(),
            enabled: true,
            last_seen_ids: vec!["id2".into()],
            hit_count: 0,
            last_checked_epoch_s: 0,
        };
        let candidates: Vec<String> = (1..=10).map(|i| format!("id{i}")).collect();
        let fresh = dedup_live_watch_ids(&mut watch, &candidates, 5);
        assert_eq!(fresh, vec!["id1", "id3", "id4", "id5", "id6"]);
        let fresh_again = dedup_live_watch_ids(&mut watch, &candidates[..6], 5);
        assert!(fresh_again.is_empty());

        // Merchant tab query & valuation summary
        let mq_json = build_seller_merchant_query_json("MyAccount#42");
        assert_eq!(
            mq_json
                .pointer("/query/filters/trade_filters/filters/account/input")
                .and_then(|v| v.as_str()),
            Some("MyAccount#42")
        );
        let val = summarize_merchant_tab_valuation("MyAccount#42", 14, &filtered, 300.0, 25.0);
        assert_eq!(val.listed_count, 4);
        assert_eq!(val.total_matches, 14);
        assert!((val.total_ex - 215.0).abs() < 0.01);
        assert_eq!(val.top_items.len(), 4);
        assert_eq!(val.top_items[0].0, "Item ok4");
    }

    #[test]
    fn unidentified_unique_multi_candidate_resolver_and_unid_market_query() {
        let items_payload = json!({
            "result": [{
                "id": "accessory",
                "entries": [
                    { "name": "Astramentis", "type": "Stellar Amulet", "flags": { "unique": true } },
                    { "name": "Strugglescream", "type": "Stellar Amulet", "flags": { "unique": true } },
                    { "name": "Fixation of Yix", "type": "Stellar Amulet", "flags": { "unique": true } },
                    { "name": "Ingenuity", "type": "Utility Belt", "flags": { "unique": true } },
                    { "type": "Stellar Amulet" }
                ]
            }]
        });
        let catalog = parse_item_catalog_json(&items_payload);
        assert_eq!(
            catalog
                .uniques_by_base_lower
                .get("stellar amulet")
                .map(Vec::len),
            Some(3)
        );
        assert_eq!(
            catalog
                .uniques_by_base_lower
                .get("utility belt")
                .map(Vec::as_slice),
            Some(&["Ingenuity".to_string()][..])
        );

        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".into(),
            fetched_epoch_s: now_epoch_s(),
            divine_to_exalted: 300.0,
            divine_to_chaos: 25.0,
            items: vec![
                EconomyItem {
                    name: "Astramentis".into(),
                    category: "Unique Accessories".into(),
                    variant: Some("Stellar Amulet".into()),
                    primary_value_div: 142.0,
                    volume_div: 620.0,
                    max_volume_currency: "divine".into(),
                    max_volume_rate: 142.0,
                    sparkline_change: 6.2,
                    sparkline: vec![130.0, 136.0, 142.0],
                },
                EconomyItem {
                    name: "Strugglescream".into(),
                    category: "Unique Accessories".into(),
                    variant: Some("Stellar Amulet".into()),
                    primary_value_div: 2.5,
                    volume_div: 180.0,
                    max_volume_currency: "divine".into(),
                    max_volume_rate: 2.5,
                    sparkline_change: 1.0,
                    sparkline: vec![2.4, 2.5],
                },
                EconomyItem {
                    name: "Fixation of Yix".into(),
                    category: "Unique Accessories".into(),
                    variant: Some("Stellar Amulet".into()),
                    primary_value_div: 0.02, // 6 ex
                    volume_div: 45.0,
                    max_volume_currency: "exalted".into(),
                    max_volume_rate: 6.0,
                    sparkline_change: -3.0,
                    sparkline: vec![7.0, 6.0],
                },
                EconomyItem {
                    name: "Ingenuity".into(),
                    category: "Unique Accessories".into(),
                    variant: Some("Utility Belt".into()),
                    primary_value_div: 18.0,
                    volume_div: 950.0,
                    max_volume_currency: "divine".into(),
                    max_volume_rate: 18.0,
                    sparkline_change: 4.0,
                    sparkline: vec![17.0, 18.0],
                },
                EconomyItem {
                    name: "Headhunter".into(),
                    category: "Unique Accessories".into(),
                    variant: Some("Heavy Belt".into()),
                    primary_value_div: 48.0,
                    volume_div: 700.0,
                    max_volume_currency: "divine".into(),
                    max_volume_rate: 48.0,
                    sparkline_change: 2.0,
                    sparkline: vec![47.0, 48.0],
                },
                EconomyItem {
                    name: "Belt of the Deceiver".into(),
                    category: "Unique Accessories".into(),
                    variant: Some("Heavy Belt".into()),
                    primary_value_div: 0.01,
                    volume_div: 30.0,
                    max_volume_currency: "exalted".into(),
                    max_volume_rate: 3.0,
                    sparkline_change: 0.0,
                    sparkline: vec![3.0, 3.0],
                },
            ],
        };

        // 1) Multi-candidate chase base (`Stellar Amulet`) sorted descending by live price (<1ms!)
        let t0 = Instant::now();
        let stellar = UnidUniqueResolution::resolve(
            "Stellar Amulet",
            Some(80),
            Some(&catalog),
            Some(&eco),
        )
        .expect("Stellar Amulet resolution");
        assert!(
            t0.elapsed() < Duration::from_millis(1),
            "UnidUniqueResolution::resolve took {:?}",
            t0.elapsed()
        );
        assert!(!stellar.single_exact);
        assert!(stellar.has_chase);
        assert!((stellar.min_div - 0.02).abs() < 1e-6);
        assert!((stellar.max_div - 142.0).abs() < 1e-6);
        assert_eq!(stellar.candidates[0].name, "Astramentis");
        assert_eq!(stellar.candidates[1].name, "Strugglescream");
        assert_eq!(stellar.candidates[2].name, "Fixation of Yix");

        // 2) Single-unique chase base (`Utility Belt` -> `Ingenuity`) & cold-start offline (`catalog: None`)
        let unid_belt = parse_poe2_item(
            "Item Class: Belts\nRarity: Unique\nUtility Belt\n--------\nItem Level: 78\n--------\nUnidentified",
            None,
        );
        let util_res =
            UnidUniqueResolution::resolve_for_item(&unid_belt, None, Some(&eco))
                .expect("cold-start static Utility Belt fallback");
        assert!(util_res.single_exact);
        assert!(util_res.has_chase);
        assert_eq!(util_res.candidates[0].name, "Ingenuity");
        assert!(util_res.range_label.contains("Ingenuity"));

        let heavy_offline =
            UnidUniqueResolution::resolve("Heavy Belt (Tier 3)", Some(40), None, Some(&eco))
                .expect("cold-start Heavy Belt fallback");
        // At iLvl 40, Headhunter (min_ilvl 50) & Zerphi's Genesis (min_ilvl 75) have `min_ilvl_ok == false`.
        let hh_cand = heavy_offline
            .candidates
            .iter()
            .find(|c| c.name == "Headhunter")
            .expect("Headhunter candidate");
        assert!(!hh_cand.min_ilvl_ok);

        // 3) Live unidentified Unique market query JSON
        let q = build_unidentified_unique_query("stellar amulet", MarketStatusFilter::Available);
        assert_eq!(
            q.pointer("/query/type").and_then(Value::as_str),
            Some("Stellar Amulet")
        );
        assert_eq!(
            q.pointer("/query/filters/type_filters/filters/rarity/option")
                .and_then(Value::as_str),
            Some("unique")
        );
        assert_eq!(
            q.pointer("/query/filters/misc_filters/filters/identified/option")
                .and_then(Value::as_str),
            Some("false")
        );
        assert_eq!(
            q.pointer("/query/status/option").and_then(Value::as_str),
            Some("available")
        );
    }

    #[test]
    fn true_base_eval_mode_smart_pseudo_rollups_and_corrupted_vaal_implicits() {
        let mut idx = HashMap::new();
        idx.insert(
            "pseudo:+#% total elemental resistance".into(),
            "pseudo.pseudo_total_elemental_resistance".into(),
        );
        idx.insert(
            "pseudo:+#% total resistance".into(),
            "pseudo.pseudo_total_resistance".into(),
        );
        idx.insert(
            "pseudo:+# total attributes".into(),
            "pseudo.pseudo_total_attributes".into(),
        );
        idx.insert(
            "pseudo:+# total maximum life".into(),
            "pseudo.pseudo_total_life".into(),
        );
        idx.insert(
            "pseudo:+#% total to fire resistance".into(),
            "pseudo.pseudo_total_fire_resistance".into(),
        );
        idx.insert(
            "pseudo:+#% total to lightning resistance".into(),
            "pseudo.pseudo_total_lightning_resistance".into(),
        );
        idx.insert(
            "pseudo:+#% total to chaos resistance".into(),
            "pseudo.pseudo_total_chaos_resistance".into(),
        );
        idx.insert(
            "pseudo:+# total to strength".into(),
            "pseudo.pseudo_total_strength".into(),
        );
        idx.insert(
            "pseudo:+# total to intelligence".into(),
            "pseudo.pseudo_total_intelligence".into(),
        );
        idx.insert(
            "explicit:# to all attributes".into(),
            "explicit.stat_all_attr".into(),
        );
        idx.insert(
            "implicit:# to level of all skills".into(),
            "implicit.stat_all_skills".into(),
        );
        idx.insert(
            "explicit:#% of maximum life converted to energy shield".into(),
            "explicit.stat_unique_roll".into(),
        );

        // 1) Socketed `(rune)` and `(enchant)` resist lines MUST NOT inflate `TrueBase`!
        let runed_chest_raw = "\
Item Class: Body Armours
Rarity: Rare
Havoc Shell
Expert Iron Cuirass
--------
Sockets: S S
--------
Item Level: 80
--------
+12% to Fire Resistance (rune)
+12% to Cold Resistance (rune)
--------
+10% to Lightning Resistance (enchant)
--------
+100 to maximum Life
+32% to Fire Resistance
+28% to Lightning Resistance
+20% to Chaos Resistance
+25 to Strength
+20 to Intelligence
+12 to all Attributes";
        let mut pc = PriceCheckState::build(
            runed_chest_raw.to_string(),
            parse_poe2_item(runed_chest_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        assert_eq!(pc.eval_mode, BaseEvalMode::TrueBase);

        // Natural Ele Res is 32 + 28 = 60% (min 48), NOT rune+enchant inflated 94%!
        let ele_f = pc
            .stat_filters
            .iter()
            .find(|f| {
                f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_elemental_resistance")
            })
            .expect("Total Ele Resist filter");
        assert!(ele_f.enabled);
        assert_eq!(ele_f.rolled_value, 60.0);
        assert_eq!(ele_f.min_value, Some(48.0));

        // Total Resistance (60 Ele + 20 Chaos = 80%) synthesized & 1-click flippable!
        let tot_res_f = pc
            .stat_filters
            .iter()
            .find(|f| f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_resistance"))
            .expect("Total Resistance filter");
        assert_eq!(tot_res_f.rolled_value, 80.0);
        assert!(pc.toggle_total_resistance_rollup());
        assert!(
            pc.stat_filters
                .iter()
                .any(|f| f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_resistance")
                    && f.enabled)
        );

        // Total Attributes = 25 Str + 20 Int + 3 * 12 AllAttr = 81 (min 64)!
        let attr_f = pc
            .stat_filters
            .iter()
            .find(|f| f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_attributes"))
            .expect("Total Attributes filter");
        assert_eq!(attr_f.rolled_value, 81.0);
        assert_eq!(attr_f.min_value, Some(64.0));

        // Opt-in Effective Life = (100 + 2 * (25 + 12)) = 174 -> 85% min = 147!
        assert!(pc.toggle_effective_life_rollup());
        let eff_life_f = pc
            .stat_filters
            .iter()
            .find(|f| f.label.starts_with("Effective Life:"))
            .expect("Effective Life filter");
        assert_eq!(eff_life_f.rolled_value, 174.0);
        assert_eq!(eff_life_f.min_value, Some(147.0));

        // Switching to `IncludeAugments` folds in +24% rune + +10% enchant = 94% Total Ele Resist!
        pc.apply_eval_mode(BaseEvalMode::IncludeAugments);
        let aug_ele = pc
            .stat_filters
            .iter()
            .find(|f| {
                f.trade_stat_id.as_deref() == Some("pseudo.pseudo_total_elemental_resistance")
            })
            .expect("Augmented Total Ele Resist");
        assert_eq!(aug_ele.rolled_value, 94.0);

        // 2) Corrupted Unique with high-value Vaal implicit auto-enables `[Corrupt]` + `CorruptedFilter::Yes`,
        //    and `toggle_true_base()` flips cleanly to `CorruptedFilter::No` + disables `[Corrupt]`.
        let vaal_unique_raw = "\
Item Class: Body Armours
Rarity: Unique
Ghostwrithe
Tattered Robe
--------
Item Level: 79
--------
+1 to Level of all Skills (implicit)
--------
50% of Maximum Life converted to Energy Shield
--------
Corrupted";
        let mut pc_vaal = PriceCheckState::build(
            vaal_unique_raw.to_string(),
            parse_poe2_item(vaal_unique_raw, None),
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &idx,
        );
        assert_eq!(pc_vaal.eval_mode, BaseEvalMode::IncludeCorruptImplicit);
        assert_eq!(pc_vaal.corrupted_filter, CorruptedFilter::Yes);
        assert!(
            pc_vaal
                .stat_filters
                .iter()
                .any(|f| f.label.starts_with("[Corrupt]") && f.enabled),
            "High-value Vaal implicit must auto-enable on corrupted Uniques: {:?}",
            pc_vaal.stat_filters
        );
        assert_eq!(pc_vaal.toggle_true_base(), BaseEvalMode::TrueBase);
        assert_eq!(pc_vaal.corrupted_filter, CorruptedFilter::No);
        assert!(
            !pc_vaal
                .stat_filters
                .iter()
                .any(|f| f.label.starts_with("[Corrupt]") && f.enabled)
        );
    }

    #[test]
    fn price_confidence_spread_o1_economy_lookup_and_three_tier_fallback() {
        let mk_listing = |id: &str, acct: &str, div_v: f64, buyout: bool| TradeListing {
            id: id.into(),
            price_amount: div_v,
            price_currency: "div".into(),
            price_div: div_v,
            seller_account: acct.into(),
            seller_ign: acct.into(),
            instant_buyout: buyout,
            ..Default::default()
        };
        let pool = vec![
            mk_listing("1", "a1", 9.5, true),
            mk_listing("2", "a2", 9.8, true),
            mk_listing("3", "a3", 9.9, true),
            mk_listing("4", "a4", 10.0, true),
            mk_listing("5", "a5", 10.0, true),
            mk_listing("6", "a6", 10.2, true),
            mk_listing("7", "a7", 10.4, false),
            mk_listing("8", "a8", 10.5, true),
            mk_listing("9", "a9", 10.6, false),
            mk_listing("10", "a10", 10.8, true),
        ];
        let est = compute_price_estimate(&pool, "exalted", 300.0, 25.0).expect("estimate");
        assert_eq!(est.confidence, "HIGH");
        assert!(est.spread_pct() <= 15, "spread_pct={}", est.spread_pct());
        assert!(
            (est.buyout_ratio() - 0.80).abs() < 0.01,
            "buyout_ratio={}",
            est.buyout_ratio()
        );
        assert!(est.confidence_badge_label().starts_with("HIGH · ±"));

        // Tier-2 PoE2Scout parser
        let scout_cur = json!({
            "categories": [{
                "category": "Currency",
                "items": [
                    { "text": "Divine Orb", "currentPrice": 288.0, "volume": 9500.0 },
                    { "text": "Exalted Orb", "currentPrice": 1.0, "volume": 42000.0 },
                    {
                        "text": "Omen of Whittling",
                        "categoryApiId": "omens",
                        "currentPrice": 432.0,
                        "volume": 320.0,
                        "priceLogs": [{ "price": 400.0 }, { "price": 432.0 }]
                    }
                ]
            }]
        });
        let scout_db =
            parse_poe2scout_economy_json("Standard", &[("Currency", scout_cur)]).expect("scout db");
        assert!((scout_db.divine_to_exalted - 288.0).abs() < 1e-6);
        assert!(
            (scout_db.price_ex("omen of whittling").unwrap_or(0.0) - 432.0).abs() < 0.1
        );
        let (pts, chg) = scout_db
            .sparkline_7d("Omen of Whittling")
            .expect("sparkline_7d");
        assert_eq!(pts.len(), 2);
        assert!((chg - 8.0).abs() < 0.01);
        assert_eq!(scout_db.volume_div("OMEN OF WHITTLING"), Some(320.0));

        // O(1) lookup speed benchmark: 1,000 lookups in < 1ms
        let t_lookup = Instant::now();
        let mut acc = 0.0;
        for _ in 0..1000 {
            acc += scout_db.price_ex("omen of whittling").unwrap_or(0.0);
        }
        assert!(acc > 400_000.0);
        assert!(
            t_lookup.elapsed() < Duration::from_millis(15),
            "1000 O(1) lookups took {:?}",
            t_lookup.elapsed()
        );

        // Tier-3 Multi-category poe.ninja merger across Currency, Fragments, Omens, Runes, Essences, Delirium
        assert_eq!(POE_NINJA_EXCHANGE_CATEGORIES.len(), 6);
        let ninja_payloads = vec![
            (
                "Currency",
                json!({
                    "core": { "rates": { "exalted": 290.0, "chaos": 24.0 } },
                    "items": [{ "id": "chaos", "name": "Chaos Orb" }],
                    "lines": [{ "id": "chaos", "primaryValue": 0.04, "volumePrimaryValue": 800.0 }]
                }),
            ),
            (
                "Omens",
                json!({
                    "items": [{ "id": "omen-of-sinistral-erasure", "name": "Omen of Sinistral Erasure" }],
                    "lines": [{ "id": "omen-of-sinistral-erasure", "primaryValue": 3.2, "volumePrimaryValue": 140.0 }]
                }),
            ),
            (
                "Delirium",
                json!({
                    "items": [{ "id": "distilled-isolation", "name": "Distilled Isolation" }],
                    "lines": [{ "id": "distilled-isolation", "primaryValue": 1.8, "volumePrimaryValue": 210.0 }]
                }),
            ),
        ];
        let ninja_db = merge_poe_ninja_category_overviews("Standard", &ninja_payloads);
        assert!((ninja_db.divine_to_exalted - 290.0).abs() < 1e-6);
        assert_eq!(ninja_db.items.len(), 3);
        assert_eq!(
            ninja_db
                .lookup_lower("omen of sinistral erasure")
                .map(|i| i.category.as_str()),
            Some("Omens")
        );
        assert_eq!(
            ninja_db
                .lookup_lower("distilled isolation")
                .map(|i| i.category.as_str()),
            Some("Delirium")
        );
    }

    #[test]
    fn paginated_merchant_tab_cache_partition_utilization_guard_and_itemized_entries() {
        let test_id = "merch_cache_test_id_991";
        if let Ok(mut lcache) = global_listing_cache().lock() {
            assert!(lcache.capacity >= 1024);
            lcache.insert(
                test_id.to_string(),
                TradeListing {
                    id: test_id.to_string(),
                    item_name: "Omen of Whittling".into(),
                    rarity: "Currency".into(),
                    price_amount: 1.5,
                    price_currency: "div".into(),
                    price_div: 1.5,
                    instant_buyout: true,
                    properties: vec![ListingProperty {
                        label: "Stack Size".into(),
                        value: "3/10".into(),
                        value_kind: 0,
                    }],
                    whisper: Some(
                        r#"@Seller Hi, I would like to buy your Omen of Whittling listed for 1.5 divine in Standard (stash tab "~price 1.5 div"; position: left 7, top 3)"#
                            .into(),
                    ),
                    ..Default::default()
                },
            );
        }

        let ids: Vec<String> = std::iter::once(test_id.to_string())
            .chain((1..=25).map(|i| format!("uncached_merch_{i}")))
            .collect();
        let (cached_map, missing_ids) = partition_cached_merchant_listings(&ids, 300.0, 25.0);
        assert_eq!(cached_map.len(), 1);
        assert_eq!(missing_ids.len(), 25);

        let safe_status = TradeRateLimitStatus {
            throttled: false,
            cooldown_secs: 0,
            recommended_pace_ms: 650,
            search_utilization_pct: 20,
            fetch_utilization_pct: 70,
            whisper_utilization_pct: 0,
            calm_message: None,
        };
        assert!(can_continue_merchant_fetch_for_status(&safe_status));

        let hot_status = TradeRateLimitStatus {
            fetch_utilization_pct: 71,
            ..safe_status.clone()
        };
        assert!(!can_continue_merchant_fetch_for_status(&hot_status));

        let cd_status = TradeRateLimitStatus {
            cooldown_secs: 12,
            ..safe_status
        };
        assert!(!can_continue_merchant_fetch_for_status(&cd_status));

        let cached_vec: Vec<TradeListing> = cached_map.into_values().collect();
        let summary = summarize_merchant_tab_valuation("MySeller#1", 42, &cached_vec, 300.0, 25.0);
        assert_eq!(summary.listed_items.len(), 1);
        let row = &summary.listed_items[0];
        assert_eq!(row.category_hint, "Omens");
        assert_eq!(row.stack_size, 3);
        assert_eq!(row.stash_tab.as_deref(), Some("~price 1.5 div"));
        assert_eq!(row.stash_pos, Some((7, 3)));
        assert!((row.total_ex - 450.0).abs() < 0.01);
        assert!(row.instant_buyout);
    }

    #[test]
    fn alva_ratio_optimizer_and_gold_net_arbitrage_scanner() {
        let t0 = Instant::now();
        let p_half = AlvaRatioPlan::compute(1.5, 40, 250).expect("1.5 plan");
        assert_eq!((p_half.want_qty, p_half.have_qty), (3, 2));
        assert!(p_half.within_tolerance);
        assert_eq!(p_half.lot_gold_fee, 750);

        let p_frac = AlvaRatioPlan::compute(1.45, 50, 180).expect("1.45 plan");
        assert!(p_frac.within_tolerance);
        assert!(p_frac.error_pct.abs() <= 0.5);
        assert_eq!((p_frac.want_qty, p_frac.have_qty), (13, 9));

        let p_inv = AlvaRatioPlan::compute(0.20, 20, 800).expect("0.20 plan");
        assert_eq!((p_inv.want_qty, p_inv.have_qty), (1, 5));
        assert_eq!(p_inv.max_lots, 4);
        assert_eq!((p_inv.full_want_qty, p_inv.full_have_qty), (4, 20));
        assert!(
            t0.elapsed() < Duration::from_millis(1),
            "AlvaRatioPlan::compute latency={:?}",
            t0.elapsed()
        );

        let mut items = vec![
            // Profitable 3-leg spread: costs 1.0 Div (300 Ex) on Div book, sells for 335 Ex on Exalt book!
            EconomyItem {
                name: "Omen of Whittling".into(),
                category: "Omens".into(),
                variant: None,
                primary_value_div: 1.0,
                volume_div: 280.0,
                max_volume_currency: "exalted".into(),
                max_volume_rate: 335.0,
                sparkline_change: 5.0,
                sparkline: vec![310.0, 335.0],
            },
            // Profitable 2-leg discount: cheaper on Exalt book (26 ex each vs 0.10 div = 30 ex on Div book)
            EconomyItem {
                name: "Soul Core of Azcapa".into(),
                category: "Soul Cores".into(),
                variant: None,
                primary_value_div: 0.10,
                volume_div: 190.0,
                max_volume_currency: "exalted".into(),
                max_volume_rate: 26.0,
                sparkline_change: 2.0,
                sparkline: vec![28.0, 26.0],
            },
            // Low-liquidity trap (< 25 div volume) -> must be filtered out!
            EconomyItem {
                name: "Illiquid Talisman".into(),
                category: "Currency".into(),
                variant: None,
                primary_value_div: 0.50,
                volume_div: 4.0,
                max_volume_currency: "exalted".into(),
                max_volume_rate: 190.0,
                sparkline_change: 0.0,
                sparkline: vec![],
            },
        ];
        // Pad to 180 commodities to verify `<1ms` scan performance.
        for i in 0..177 {
            items.push(EconomyItem {
                name: format!("Rune #{i}"),
                category: "Runes".into(),
                variant: None,
                primary_value_div: 0.05,
                volume_div: 60.0,
                max_volume_currency: "exalted".into(),
                max_volume_rate: 15.0, // zero spread
                sparkline_change: 0.0,
                sparkline: vec![],
            });
        }
        let eco = EconomyDatabase {
            league: "Conquerors of Wraeclast".into(),
            fetched_epoch_s: now_epoch_s(),
            divine_to_exalted: 300.0,
            divine_to_chaos: 25.0,
            items,
        };

        let t_arb = Instant::now();
        let loops = scan_economy_arbitrage_loops(&eco, 25.0, 1.0);
        assert!(
            t_arb.elapsed() < Duration::from_millis(1),
            "scan_economy_arbitrage_loops over 180 items took {:?}",
            t_arb.elapsed()
        );
        assert_eq!(loops.len(), 2, "loops={loops:?}");
        assert!(loops[0].net_profit_ex >= loops[1].net_profit_ex);
        assert!(loops.iter().any(|l| l.item_name == "Omen of Whittling" && l.leg_count == 3));
        assert!(loops.iter().any(|l| l.item_name == "Soul Core of Azcapa" && l.leg_count == 2));
        assert!(!loops.iter().any(|l| l.item_name == "Illiquid Talisman"));
    }
}
